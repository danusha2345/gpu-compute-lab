//! `#![no_std]` GLSL 450 compute shader to NVIDIA PTX 7.8 (`sm_75`) translator.
//!
//! Supports simple elementwise compute kernels:
//! - `layout(local_size_x = N, local_size_y = M, local_size_z = K) in;`
//! - `layout(std430, binding = K) [readonly|writeonly] buffer Name { float arr[]; };`
//! - `uint idx = gl_GlobalInvocationID.x;`
//! - Optional bounds check `if (idx >= N) return;`
//! - Local float variables `float tmp = <expr>;`
//! - Elementwise SSBO stores `out[idx] = <expr>;` with `+`, `-`, `*`, `/`, unary `-`,
//!   parentheses, float/int literals, `clamp(x, lo, hi)`, `min(a, b)`, `max(a, b)`,
//!   `abs(x)`, `sqrt(x)`.

use core::fmt::{self, Write};

pub const MAX_COMPUTE_BINDINGS: usize = 16;
const MAX_LOCAL_VARS: usize = 16;
const MAX_IDENT_LEN: usize = 48;
const MAX_TOKENS: usize = 512;

/// Metadata extracted from a translated GLSL 450 compute shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclGlComputeMetadata {
    pub local_size_x: u32,
    pub local_size_y: u32,
    pub local_size_z: u32,
    pub binding_count: u32,
    pub bindings: [u32; MAX_COMPUTE_BINDINGS],
}

impl GclGlComputeMetadata {
    pub const fn empty() -> Self {
        Self {
            local_size_x: 1,
            local_size_y: 1,
            local_size_z: 1,
            binding_count: 0,
            bindings: [0; MAX_COMPUTE_BINDINGS],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranslateError {
    EmptySource,
    TooManyTokens,
    TooManyBindings,
    DuplicateBinding,
    InvalidSyntax,
    UnknownIdentifier,
    UnsupportedConstruct,
    OutputTooSmall,
    NoStoreStatement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokKind {
    Ident,
    Number,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Dot,
    Eq,
    Plus,
    Minus,
    Star,
    Slash,
    Gt,
    Ge,
    Lt,
    Le,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: TokKind,
    start: usize,
    end: usize,
}

impl Token {
    const fn empty() -> Self {
        Self {
            kind: TokKind::Semi,
            start: 0,
            end: 0,
        }
    }

    fn text<'a>(&self, src: &'a [u8]) -> &'a [u8] {
        &src[self.start..self.end]
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn tokenize(src: &[u8], out: &mut [Token; MAX_TOKENS]) -> Result<usize, TranslateError> {
    let mut n = 0usize;
    let mut i = 0usize;
    let len = src.len();

    while i < len {
        let b = src[i];
        // Whitespace
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Preprocessor directives (#version, #extension, etc.) - skip line
        if b == b'#' {
            while i < len && src[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Line comment //
        if b == b'/' && i + 1 < len && src[i + 1] == b'/' {
            i += 2;
            while i < len && src[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment /* ... */
        if b == b'/' && i + 1 < len && src[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(src[i] == b'*' && src[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }

        if n >= MAX_TOKENS {
            return Err(TranslateError::TooManyTokens);
        }

        if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < len && is_ident_cont(src[i]) {
                i += 1;
            }
            out[n] = Token {
                kind: TokKind::Ident,
                start,
                end: i,
            };
            n += 1;
            continue;
        }

        if b.is_ascii_digit() || (b == b'.' && i + 1 < len && src[i + 1].is_ascii_digit()) {
            let start = i;
            let mut seen_dot = b == b'.';
            i += 1;
            while i < len {
                let c = src[i];
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == b'.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else if (c == b'e' || c == b'E') && i + 1 < len {
                    i += 1;
                    if i < len && (src[i] == b'+' || src[i] == b'-') {
                        i += 1;
                    }
                } else if c == b'f' || c == b'F' || c == b'u' || c == b'U' {
                    i += 1;
                    break;
                } else {
                    break;
                }
            }
            out[n] = Token {
                kind: TokKind::Number,
                start,
                end: i,
            };
            n += 1;
            continue;
        }

        let start = i;
        let kind = match b {
            b'(' => { i += 1; TokKind::LParen }
            b')' => { i += 1; TokKind::RParen }
            b'{' => { i += 1; TokKind::LBrace }
            b'}' => { i += 1; TokKind::RBrace }
            b'[' => { i += 1; TokKind::LBracket }
            b']' => { i += 1; TokKind::RBracket }
            b',' => { i += 1; TokKind::Comma }
            b';' => { i += 1; TokKind::Semi }
            b'.' => { i += 1; TokKind::Dot }
            b'=' => { i += 1; TokKind::Eq }
            b'+' => { i += 1; TokKind::Plus }
            b'-' => { i += 1; TokKind::Minus }
            b'*' => { i += 1; TokKind::Star }
            b'/' => { i += 1; TokKind::Slash }
            b'>' => {
                if i + 1 < len && src[i + 1] == b'=' {
                    i += 2;
                    TokKind::Ge
                } else {
                    i += 1;
                    TokKind::Gt
                }
            }
            b'<' => {
                if i + 1 < len && src[i + 1] == b'=' {
                    i += 2;
                    TokKind::Le
                } else {
                    i += 1;
                    TokKind::Lt
                }
            }
            _ => return Err(TranslateError::InvalidSyntax),
        };
        out[n] = Token { kind, start, end: i };
        n += 1;
    }

    Ok(n)
}

fn parse_u32(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() {
        return None;
    }
    let mut val = 0u32;
    let mut any = false;
    for &b in bytes {
        if b == b'u' || b == b'U' {
            break;
        }
        if !b.is_ascii_digit() {
            return None;
        }
        any = true;
        val = val.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    if any { Some(val) } else { None }
}

fn parse_f32(bytes: &[u8]) -> Option<f32> {
    if bytes.is_empty() {
        return None;
    }
    let mut s = bytes;
    if let Some(&last) = s.last() {
        if last == b'f' || last == b'F' || last == b'u' || last == b'U' {
            s = &s[..s.len() - 1];
        }
    }
    let mut i = 0usize;
    let mut neg = false;
    if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
        neg = s[i] == b'-';
        i += 1;
    }
    let mut int_part = 0.0f64;
    let mut any_digit = false;
    while i < s.len() && s[i].is_ascii_digit() {
        any_digit = true;
        int_part = int_part * 10.0 + (s[i] - b'0') as f64;
        i += 1;
    }
    let mut frac_part = 0.0f64;
    let mut frac_scale = 1.0f64;
    if i < s.len() && s[i] == b'.' {
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            any_digit = true;
            frac_part = frac_part * 10.0 + (s[i] - b'0') as f64;
            frac_scale *= 10.0;
            i += 1;
        }
    }
    if !any_digit {
        return None;
    }
    let mut val = int_part + frac_part / frac_scale;
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        i += 1;
        let mut exp_neg = false;
        if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
            exp_neg = s[i] == b'-';
            i += 1;
        }
        let mut exp = 0i32;
        let mut any_exp = false;
        while i < s.len() && s[i].is_ascii_digit() {
            any_exp = true;
            exp = exp.saturating_mul(10).saturating_add((s[i] - b'0') as i32);
            i += 1;
        }
        if !any_exp {
            return None;
        }
        let mut pow10 = 1.0f64;
        let mut e = exp.min(300);
        while e > 0 {
            pow10 *= 10.0;
            e -= 1;
        }
        if exp_neg {
            val /= pow10;
        } else {
            val *= pow10;
        }
    }
    if i != s.len() {
        return None;
    }
    if neg {
        val = -val;
    }
    Some(val as f32)
}

#[derive(Clone, Copy)]
struct IdentBuf {
    buf: [u8; MAX_IDENT_LEN],
    len: usize,
}

impl IdentBuf {
    const fn empty() -> Self {
        Self {
            buf: [0; MAX_IDENT_LEN],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> Result<Self, TranslateError> {
        if s.is_empty() || s.len() > MAX_IDENT_LEN {
            return Err(TranslateError::InvalidSyntax);
        }
        let mut out = Self::empty();
        out.buf[..s.len()].copy_from_slice(s);
        out.len = s.len();
        Ok(out)
    }

    fn as_slice(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

#[derive(Clone, Copy)]
struct SsboDecl {
    binding: u32,
    param_idx: usize,
    array_name: IdentBuf,
}

impl SsboDecl {
    const fn empty() -> Self {
        Self {
            binding: 0,
            param_idx: 0,
            array_name: IdentBuf::empty(),
        }
    }
}

#[derive(Clone, Copy)]
struct LocalVar {
    name: IdentBuf,
    freg: u32,
}

impl LocalVar {
    const fn empty() -> Self {
        Self {
            name: IdentBuf::empty(),
            freg: 0,
        }
    }
}

struct BufWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
    overflow: bool,
}

impl<'a> BufWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            overflow: false,
        }
    }

    fn push_bytes(&mut self, bytes: &[u8]) {
        if self.overflow || self.pos + bytes.len() > self.buf.len() {
            self.overflow = true;
            return;
        }
        self.buf[self.pos..self.pos + bytes.len()].copy_from_slice(bytes);
        self.pos += bytes.len();
    }
}

impl<'a> Write for BufWriter<'a> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.push_bytes(s.as_bytes());
        if self.overflow {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

struct Parser<'a, 'b> {
    src: &'a [u8],
    toks: &'a [Token],
    pos: usize,
    meta: GclGlComputeMetadata,
    ssbos: [SsboDecl; MAX_COMPUTE_BINDINGS],
    ssbo_count: usize,
    idx_var: IdentBuf,
    has_idx_var: bool,
    locals: [LocalVar; MAX_LOCAL_VARS],
    local_count: usize,
    next_freg: u32,
    next_rdreg: u32,
    store_count: usize,
    body: BufWriter<'b>,
}

impl<'a, 'b> Parser<'a, 'b> {
    fn new(src: &'a [u8], toks: &'a [Token], body_buf: &'b mut [u8]) -> Self {
        Self {
            src,
            toks,
            pos: 0,
            meta: GclGlComputeMetadata::empty(),
            ssbos: [SsboDecl::empty(); MAX_COMPUTE_BINDINGS],
            ssbo_count: 0,
            idx_var: IdentBuf::empty(),
            has_idx_var: false,
            locals: [LocalVar::empty(); MAX_LOCAL_VARS],
            local_count: 0,
            next_freg: 0,
            next_rdreg: 1, // %rd0 is reserved for byte offset (idx * 4)
            store_count: 0,
            body: BufWriter::new(body_buf),
        }
    }

    fn peek(&self) -> Option<Token> {
        self.toks.get(self.pos).copied()
    }

    fn peek_text(&self) -> Option<&'a [u8]> {
        self.peek().map(|t| t.text(self.src))
    }

    fn bump(&mut self) -> Option<Token> {
        let t = self.peek()?;
        self.pos += 1;
        Some(t)
    }

    fn expect_kind(&mut self, kind: TokKind) -> Result<Token, TranslateError> {
        let t = self.bump().ok_or(TranslateError::InvalidSyntax)?;
        if t.kind == kind {
            Ok(t)
        } else {
            Err(TranslateError::InvalidSyntax)
        }
    }

    fn expect_ident_eq(&mut self, expected: &[u8]) -> Result<(), TranslateError> {
        let t = self.expect_kind(TokKind::Ident)?;
        if t.text(self.src) == expected {
            Ok(())
        } else {
            Err(TranslateError::InvalidSyntax)
        }
    }

    fn alloc_freg(&mut self) -> u32 {
        let r = self.next_freg;
        self.next_freg += 1;
        r
    }

    fn alloc_rdreg(&mut self) -> u32 {
        let r = self.next_rdreg;
        self.next_rdreg += 1;
        r
    }

    fn find_ssbo(&self, name: &[u8]) -> Option<SsboDecl> {
        for i in 0..self.ssbo_count {
            if self.ssbos[i].array_name.as_slice() == name {
                return Some(self.ssbos[i]);
            }
        }
        None
    }

    fn find_local(&self, name: &[u8]) -> Option<u32> {
        for i in 0..self.local_count {
            if self.locals[i].name.as_slice() == name {
                return Some(self.locals[i].freg);
            }
        }
        None
    }

    fn parse_top_level(&mut self) -> Result<(), TranslateError> {
        let mut parsed_main = false;
        while let Some(tok) = self.peek() {
            if tok.kind == TokKind::Ident && tok.text(self.src) == b"layout" {
                self.parse_layout_decl()?;
            } else if tok.kind == TokKind::Ident && tok.text(self.src) == b"void" {
                self.parse_main()?;
                parsed_main = true;
            } else if tok.kind == TokKind::Semi {
                self.bump();
            } else {
                return Err(TranslateError::UnsupportedConstruct);
            }
        }
        if !parsed_main {
            return Err(TranslateError::InvalidSyntax);
        }
        if self.store_count == 0 {
            return Err(TranslateError::NoStoreStatement);
        }
        Ok(())
    }

    fn parse_layout_decl(&mut self) -> Result<(), TranslateError> {
        self.expect_ident_eq(b"layout")?;
        self.expect_kind(TokKind::LParen)?;

        let mut is_local_size = false;
        let mut binding_opt: Option<u32> = None;

        loop {
            let key_tok = self.expect_kind(TokKind::Ident)?;
            let key = key_tok.text(self.src);
            if key == b"local_size_x" || key == b"local_size_y" || key == b"local_size_z" {
                is_local_size = true;
                self.expect_kind(TokKind::Eq)?;
                let val_tok = self.expect_kind(TokKind::Number)?;
                let val = parse_u32(val_tok.text(self.src)).ok_or(TranslateError::InvalidSyntax)?;
                if val == 0 {
                    return Err(TranslateError::InvalidSyntax);
                }
                if key == b"local_size_x" {
                    self.meta.local_size_x = val;
                } else if key == b"local_size_y" {
                    self.meta.local_size_y = val;
                } else {
                    self.meta.local_size_z = val;
                }
            } else if key == b"binding" {
                self.expect_kind(TokKind::Eq)?;
                let val_tok = self.expect_kind(TokKind::Number)?;
                let val = parse_u32(val_tok.text(self.src)).ok_or(TranslateError::InvalidSyntax)?;
                if (val as usize) >= MAX_COMPUTE_BINDINGS {
                    return Err(TranslateError::TooManyBindings);
                }
                binding_opt = Some(val);
            } else if key == b"std430" || key == b"std140" {
                // accepted layout qualifier
            } else {
                // Skip unknown optional `= value`
                if self.peek().map(|t| t.kind) == Some(TokKind::Eq) {
                    self.bump();
                    self.bump();
                }
            }

            match self.peek().map(|t| t.kind) {
                Some(TokKind::Comma) => {
                    self.bump();
                }
                Some(TokKind::RParen) => {
                    self.bump();
                    break;
                }
                _ => return Err(TranslateError::InvalidSyntax),
            }
        }

        if is_local_size {
            self.expect_ident_eq(b"in")?;
            self.expect_kind(TokKind::Semi)?;
            return Ok(());
        }

        // Skip optional memory qualifiers: readonly, writeonly, coherent, restrict, volatile
        while let Some(txt) = self.peek_text() {
            if txt == b"readonly"
                || txt == b"writeonly"
                || txt == b"coherent"
                || txt == b"restrict"
                || txt == b"volatile"
            {
                self.bump();
            } else {
                break;
            }
        }

        self.expect_ident_eq(b"buffer")?;
        // Block name (e.g. BufA)
        self.expect_kind(TokKind::Ident)?;
        self.expect_kind(TokKind::LBrace)?;
        // Expect `float <name>[];`
        self.expect_ident_eq(b"float")?;
        let arr_tok = self.expect_kind(TokKind::Ident)?;
        let arr_name = IdentBuf::from_slice(arr_tok.text(self.src))?;
        self.expect_kind(TokKind::LBracket)?;
        // Optional fixed size inside []
        if self.peek().map(|t| t.kind) == Some(TokKind::Number) {
            self.bump();
        }
        self.expect_kind(TokKind::RBracket)?;
        self.expect_kind(TokKind::Semi)?;
        self.expect_kind(TokKind::RBrace)?;
        // Optional instance name before `;`
        if self.peek().map(|t| t.kind) == Some(TokKind::Ident) {
            self.bump();
        }
        self.expect_kind(TokKind::Semi)?;

        let binding = binding_opt.ok_or(TranslateError::InvalidSyntax)?;
        if self.ssbo_count >= MAX_COMPUTE_BINDINGS {
            return Err(TranslateError::TooManyBindings);
        }
        for i in 0..self.ssbo_count {
            if self.ssbos[i].binding == binding {
                return Err(TranslateError::DuplicateBinding);
            }
        }
        let param_idx = self.ssbo_count;
        self.ssbos[self.ssbo_count] = SsboDecl {
            binding,
            param_idx,
            array_name: arr_name,
        };
        self.meta.bindings[self.ssbo_count] = binding;
        self.ssbo_count += 1;
        self.meta.binding_count = self.ssbo_count as u32;
        Ok(())
    }

    fn parse_main(&mut self) -> Result<(), TranslateError> {
        self.expect_ident_eq(b"void")?;
        self.expect_ident_eq(b"main")?;
        self.expect_kind(TokKind::LParen)?;
        self.expect_kind(TokKind::RParen)?;
        self.expect_kind(TokKind::LBrace)?;

        // Compute global 1D invocation index into %r3 and byte offset into %rd0
        let _ = writeln!(self.body, "    mov.u32 %r0, %ctaid.x;");
        let _ = writeln!(self.body, "    mov.u32 %r1, %ntid.x;");
        let _ = writeln!(self.body, "    mov.u32 %r2, %tid.x;");
        let _ = writeln!(self.body, "    mad.lo.u32 %r3, %r0, %r1, %r2;");
        let _ = writeln!(self.body, "    mul.wide.u32 %rd0, %r3, 4;");

        while let Some(tok) = self.peek() {
            if tok.kind == TokKind::RBrace {
                self.bump();
                break;
            }
            if tok.kind == TokKind::Semi {
                self.bump();
                continue;
            }
            self.parse_statement()?;
        }

        let _ = writeln!(self.body, "GCL_EXIT:");
        let _ = writeln!(self.body, "    ret;");
        Ok(())
    }

    fn parse_global_invocation_x(&mut self) -> Result<(), TranslateError> {
        // Accept `gl_GlobalInvocationID.x` or `uint(gl_GlobalInvocationID.x)`
        if self.peek_text() == Some(b"uint") || self.peek_text() == Some(b"int") {
            self.bump();
            self.expect_kind(TokKind::LParen)?;
            self.expect_ident_eq(b"gl_GlobalInvocationID")?;
            self.expect_kind(TokKind::Dot)?;
            self.expect_ident_eq(b"x")?;
            self.expect_kind(TokKind::RParen)?;
            return Ok(());
        }
        self.expect_ident_eq(b"gl_GlobalInvocationID")?;
        self.expect_kind(TokKind::Dot)?;
        self.expect_ident_eq(b"x")?;
        Ok(())
    }

    fn parse_index_expr(&mut self) -> Result<(), TranslateError> {
        let tok = self.peek().ok_or(TranslateError::InvalidSyntax)?;
        if tok.kind == TokKind::Ident {
            let txt = tok.text(self.src);
            if self.has_idx_var && txt == self.idx_var.as_slice() {
                self.bump();
                return Ok(());
            }
            if txt == b"gl_GlobalInvocationID" {
                return self.parse_global_invocation_x();
            }
        }
        Err(TranslateError::UnsupportedConstruct)
    }

    fn parse_statement(&mut self) -> Result<(), TranslateError> {
        let tok = self.peek().ok_or(TranslateError::InvalidSyntax)?;
        if tok.kind != TokKind::Ident {
            return Err(TranslateError::InvalidSyntax);
        }
        let txt = tok.text(self.src);

        // `uint idx = gl_GlobalInvocationID.x;`
        if txt == b"uint" || txt == b"int" {
            self.bump();
            let name_tok = self.expect_kind(TokKind::Ident)?;
            self.idx_var = IdentBuf::from_slice(name_tok.text(self.src))?;
            self.has_idx_var = true;
            self.expect_kind(TokKind::Eq)?;
            self.parse_global_invocation_x()?;
            self.expect_kind(TokKind::Semi)?;
            return Ok(());
        }

        // `if (idx >= N) return;` or `if (idx >= N) { return; }`
        if txt == b"if" {
            self.bump();
            self.expect_kind(TokKind::LParen)?;
            self.parse_index_expr()?;
            let cmp = self.bump().ok_or(TranslateError::InvalidSyntax)?;
            let bound_tok = self.expect_kind(TokKind::Number)?;
            let bound = parse_u32(bound_tok.text(self.src)).ok_or(TranslateError::InvalidSyntax)?;
            self.expect_kind(TokKind::RParen)?;
            if self.peek().map(|t| t.kind) == Some(TokKind::LBrace) {
                self.bump();
                self.expect_ident_eq(b"return")?;
                self.expect_kind(TokKind::Semi)?;
                self.expect_kind(TokKind::RBrace)?;
            } else {
                self.expect_ident_eq(b"return")?;
                self.expect_kind(TokKind::Semi)?;
            }
            let pred_op = match cmp.kind {
                TokKind::Ge => "ge",
                TokKind::Gt => "gt",
                _ => return Err(TranslateError::UnsupportedConstruct),
            };
            let _ = writeln!(self.body, "    setp.{}.u32 %p0, %r3, {};", pred_op, bound);
            let _ = writeln!(self.body, "    @%p0 bra GCL_EXIT;");
            return Ok(());
        }

        // `float tmp = <expr>;`
        if txt == b"float" {
            self.bump();
            let name_tok = self.expect_kind(TokKind::Ident)?;
            let var_name = IdentBuf::from_slice(name_tok.text(self.src))?;
            self.expect_kind(TokKind::Eq)?;
            let val_reg = self.parse_expr()?;
            self.expect_kind(TokKind::Semi)?;
            if self.local_count >= MAX_LOCAL_VARS {
                return Err(TranslateError::UnsupportedConstruct);
            }
            self.locals[self.local_count] = LocalVar {
                name: var_name,
                freg: val_reg,
            };
            self.local_count += 1;
            return Ok(());
        }

        // `out[idx] = <expr>;`
        let target_tok = self.bump().ok_or(TranslateError::InvalidSyntax)?;
        let ssbo = self
            .find_ssbo(target_tok.text(self.src))
            .ok_or(TranslateError::UnknownIdentifier)?;
        self.expect_kind(TokKind::LBracket)?;
        self.parse_index_expr()?;
        self.expect_kind(TokKind::RBracket)?;
        self.expect_kind(TokKind::Eq)?;
        let val_reg = self.parse_expr()?;
        self.expect_kind(TokKind::Semi)?;

        let ptr_reg = self.alloc_rdreg();
        let addr_reg = self.alloc_rdreg();
        let _ = writeln!(self.body, "    ld.param.u64 %rd{}, [p{}];", ptr_reg, ssbo.param_idx);
        let _ = writeln!(self.body, "    add.u64 %rd{}, %rd{}, %rd0;", addr_reg, ptr_reg);
        let _ = writeln!(self.body, "    st.global.f32 [%rd{}], %f{};", addr_reg, val_reg);
        self.store_count += 1;
        Ok(())
    }

    fn parse_expr(&mut self) -> Result<u32, TranslateError> {
        let mut lhs = self.parse_term()?;
        while let Some(tok) = self.peek() {
            match tok.kind {
                TokKind::Plus => {
                    self.bump();
                    let rhs = self.parse_term()?;
                    let dst = self.alloc_freg();
                    let _ = writeln!(self.body, "    add.f32 %f{}, %f{}, %f{};", dst, lhs, rhs);
                    lhs = dst;
                }
                TokKind::Minus => {
                    self.bump();
                    let rhs = self.parse_term()?;
                    let dst = self.alloc_freg();
                    let _ = writeln!(self.body, "    sub.f32 %f{}, %f{}, %f{};", dst, lhs, rhs);
                    lhs = dst;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<u32, TranslateError> {
        let mut lhs = self.parse_unary()?;
        while let Some(tok) = self.peek() {
            match tok.kind {
                TokKind::Star => {
                    self.bump();
                    let rhs = self.parse_unary()?;
                    let dst = self.alloc_freg();
                    let _ = writeln!(self.body, "    mul.f32 %f{}, %f{}, %f{};", dst, lhs, rhs);
                    lhs = dst;
                }
                TokKind::Slash => {
                    self.bump();
                    let rhs = self.parse_unary()?;
                    let dst = self.alloc_freg();
                    let _ = writeln!(self.body, "    div.rn.f32 %f{}, %f{}, %f{};", dst, lhs, rhs);
                    lhs = dst;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<u32, TranslateError> {
        if let Some(tok) = self.peek() {
            if tok.kind == TokKind::Minus {
                self.bump();
                let operand = self.parse_unary()?;
                let dst = self.alloc_freg();
                let _ = writeln!(self.body, "    neg.f32 %f{}, %f{};", dst, operand);
                return Ok(dst);
            }
            if tok.kind == TokKind::Plus {
                self.bump();
                return self.parse_unary();
            }
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<u32, TranslateError> {
        let tok = self.bump().ok_or(TranslateError::InvalidSyntax)?;
        match tok.kind {
            TokKind::LParen => {
                let r = self.parse_expr()?;
                self.expect_kind(TokKind::RParen)?;
                Ok(r)
            }
            TokKind::Number => {
                let val = parse_f32(tok.text(self.src)).ok_or(TranslateError::InvalidSyntax)?;
                let bits = val.to_bits();
                let dst = self.alloc_freg();
                let _ = writeln!(self.body, "    mov.f32 %f{}, 0f{:08X};", dst, bits);
                Ok(dst)
            }
            TokKind::Ident => {
                let name = tok.text(self.src);
                // Built-in function call
                if self.peek().map(|t| t.kind) == Some(TokKind::LParen) {
                    self.bump();
                    if name == b"clamp" {
                        let x = self.parse_expr()?;
                        self.expect_kind(TokKind::Comma)?;
                        let lo = self.parse_expr()?;
                        self.expect_kind(TokKind::Comma)?;
                        let hi = self.parse_expr()?;
                        self.expect_kind(TokKind::RParen)?;
                        let tmp = self.alloc_freg();
                        let dst = self.alloc_freg();
                        let _ = writeln!(self.body, "    max.f32 %f{}, %f{}, %f{};", tmp, x, lo);
                        let _ = writeln!(self.body, "    min.f32 %f{}, %f{}, %f{};", dst, tmp, hi);
                        return Ok(dst);
                    }
                    if name == b"min" || name == b"max" {
                        let a = self.parse_expr()?;
                        self.expect_kind(TokKind::Comma)?;
                        let b = self.parse_expr()?;
                        self.expect_kind(TokKind::RParen)?;
                        let dst = self.alloc_freg();
                        let op = if name == b"min" { "min" } else { "max" };
                        let _ = writeln!(self.body, "    {}.f32 %f{}, %f{}, %f{};", op, dst, a, b);
                        return Ok(dst);
                    }
                    if name == b"abs" || name == b"sqrt" {
                        let x = self.parse_expr()?;
                        self.expect_kind(TokKind::RParen)?;
                        let dst = self.alloc_freg();
                        if name == b"abs" {
                            let _ = writeln!(self.body, "    abs.f32 %f{}, %f{};", dst, x);
                        } else {
                            let _ = writeln!(self.body, "    sqrt.rn.f32 %f{}, %f{};", dst, x);
                        }
                        return Ok(dst);
                    }
                    return Err(TranslateError::UnsupportedConstruct);
                }

                // SSBO element load: `arr[idx]`
                if self.peek().map(|t| t.kind) == Some(TokKind::LBracket) {
                    let ssbo = self
                        .find_ssbo(name)
                        .ok_or(TranslateError::UnknownIdentifier)?;
                    self.bump();
                    self.parse_index_expr()?;
                    self.expect_kind(TokKind::RBracket)?;
                    let ptr_reg = self.alloc_rdreg();
                    let addr_reg = self.alloc_rdreg();
                    let dst = self.alloc_freg();
                    let _ = writeln!(
                        self.body,
                        "    ld.param.u64 %rd{}, [p{}];",
                        ptr_reg, ssbo.param_idx
                    );
                    let _ = writeln!(
                        self.body,
                        "    add.u64 %rd{}, %rd{}, %rd0;",
                        addr_reg, ptr_reg
                    );
                    let _ = writeln!(self.body, "    ld.global.f32 %f{}, [%rd{}];", dst, addr_reg);
                    return Ok(dst);
                }

                // Local float variable
                if let Some(freg) = self.find_local(name) {
                    return Ok(freg);
                }

                Err(TranslateError::UnknownIdentifier)
            }
            _ => Err(TranslateError::InvalidSyntax),
        }
    }
}

/// Translate a GLSL 450 compute shader into NUL-terminated NVIDIA PTX 7.8 (`sm_75`).
///
/// Returns `(ptx_len_without_nul, metadata)` on success.
pub fn translate_glsl_compute_to_ptx(
    glsl_src: &[u8],
    ptx_out: &mut [u8],
) -> Result<(usize, GclGlComputeMetadata), TranslateError> {
    if glsl_src.is_empty() {
        return Err(TranslateError::EmptySource);
    }
    if ptx_out.len() < 64 {
        return Err(TranslateError::OutputTooSmall);
    }

    let mut toks = [Token::empty(); MAX_TOKENS];
    let ntoks = tokenize(glsl_src, &mut toks)?;
    if ntoks == 0 {
        return Err(TranslateError::EmptySource);
    }

    let mut body_buf = [0u8; 8192];
    let (meta, body_len, n_fregs, n_rdregs) = {
        let mut parser = Parser::new(glsl_src, &toks[..ntoks], &mut body_buf);
        parser.parse_top_level()?;
        if parser.body.overflow {
            return Err(TranslateError::OutputTooSmall);
        }
        (
            parser.meta,
            parser.body.pos,
            parser.next_freg.max(1),
            parser.next_rdreg.max(1),
        )
    };

    let mut out = BufWriter::new(ptx_out);
    let _ = writeln!(out, ".version 7.8");
    let _ = writeln!(out, ".target sm_75");
    let _ = writeln!(out, ".address_size 64");
    let _ = writeln!(out);
    let _ = write!(out, ".visible .entry gcl_gl_compute_main(");
    let bcount = meta.binding_count as usize;
    for i in 0..bcount {
        if i > 0 {
            let _ = write!(out, ", ");
        }
        let _ = write!(out, ".param .u64 p{}", i);
    }
    let _ = writeln!(out, ")");
    let _ = writeln!(out, "{{");
    let _ = writeln!(out, "    .reg .pred %p<2>;");
    let _ = writeln!(out, "    .reg .u32 %r<4>;");
    let _ = writeln!(out, "    .reg .u64 %rd<{}>;", n_rdregs);
    let _ = writeln!(out, "    .reg .f32 %f<{}>;", n_fregs);
    out.push_bytes(&body_buf[..body_len]);
    let _ = writeln!(out, "}}");

    let ptx_len = out.pos;
    out.push_bytes(&[0]); // NUL terminator
    if out.overflow {
        return Err(TranslateError::OutputTooSmall);
    }
    Ok((ptx_len, meta))
}
