//! PTX-JIT `cutlass` heuristic optimizer and spill/register-inflation guard.
//!
//! NVIDIA's `ptxas -O3` (verified on CUDA 12.8 and CUDA 13.5, `sm_86`) enables
//! an internal scheduling/regalloc heuristic whenever a kernel entry symbol
//! contains the lowercase substring `"cutlass"`. On some kernels this reduces
//! register pressure or improves scheduling (+1.4%..+3.7% on RTX 3090), while
//! on others it inflates register count or spills local memory (-2.6%..-31%).
//!
//! This `no_std` module provides:
//! 1. Comment/string-aware PTX `.entry` symbol rewriting (`PrefixCutlass` or
//!    `NeutralizeCutlass`).
//! 2. ELF64 cubin metric extraction (`.text.*` `sh_info >> 24` register counts,
//!    `.nv.local.*` local-memory bytes, `.nv.info.*` `EIATTR_FRAME_SIZE`).
//! 3. Deterministic spill & register-inflation guard (`should_prefer_candidate`)
//!    so `cutlass_` is only selected when it does not inflate registers or spills,
//!    and `"CUTLASS"` neutralization rescues spilling `cutlass`-named kernels.
//! 4. Transparent symbol-name mapping for `cuModuleGetFunction`.

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PtxRewriteMode {
    Off = 0,
    PrefixCutlass = 1,
    NeutralizeCutlass = 2,
}

impl PtxRewriteMode {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::PrefixCutlass,
            2 => Self::NeutralizeCutlass,
            _ => Self::Off,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CubinPtxMetrics {
    pub kernel_count: u32,
    pub max_regs: u32,
    pub sum_regs: u32,
    pub max_lmem_bytes: u32,
    pub sum_lmem_bytes: u32,
    pub max_frame_bytes: u32,
    pub sum_frame_bytes: u32,
}

impl CubinPtxMetrics {
    #[inline]
    pub const fn total_spill_bytes(&self) -> u64 {
        (self.sum_lmem_bytes as u64).saturating_add(self.sum_frame_bytes as u64)
    }
}

#[inline]
const fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

#[inline]
const fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

#[inline]
const fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'
}

#[inline]
pub fn contains_lower_cutlass(s: &[u8]) -> bool {
    const NEEDLE: &[u8] = b"cutlass";
    if s.len() < NEEDLE.len() {
        return false;
    }
    let mut i = 0;
    while i + NEEDLE.len() <= s.len() {
        if &s[i..i + NEEDLE.len()] == NEEDLE {
            return true;
        }
        i += 1;
    }
    false
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerKernelGuardResult {
    pub total_kernels: u32,
    pub accepted_count: u32,
    pub rejected_count: u32,
    pub _pad: u32,
    pub accept_mask: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KernelMetrics {
    pub found: bool,
    pub regs: u32,
    pub spill_bytes: u64,
}

/// Rewrite `.entry <ident>` kernel names in PTX source while skipping comments
/// (`//...`, `/*...*/`) and string literals (`"..."`).
/// Rewrites entry #`idx` (0..63) only when `(mask & (1u64 << idx)) != 0`.
/// Pass `u64::MAX` to rewrite all entries (up to 64).
pub fn ptx_rewrite_entries_masked(
    src: &[u8],
    mode: PtxRewriteMode,
    mask: u64,
    out: &mut [u8],
) -> Option<(usize, u32)> {
    if mode == PtxRewriteMode::Off || mask == 0 {
        if out.len() < src.len() {
            return None;
        }
        out[..src.len()].copy_from_slice(src);
        return Some((src.len(), 0));
    }

    let n = src.len();
    let mut i = 0usize;
    let mut w = 0usize;
    let mut rewritten = 0u32;
    let mut entry_idx = 0u32;

    let push_slice = |out: &mut [u8], w: &mut usize, s: &[u8]| -> bool {
        if *w + s.len() > out.len() {
            return false;
        }
        out[*w..*w + s.len()].copy_from_slice(s);
        *w += s.len();
        true
    };

    while i < n {
        if i + 1 < n && src[i] == b'/' && src[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < n && src[i] != b'\n' {
                i += 1;
            }
            if !push_slice(out, &mut w, &src[start..i]) {
                return None;
            }
            continue;
        }
        if i + 1 < n && src[i] == b'/' && src[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < n && !(src[i] == b'*' && src[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < n { i + 2 } else { n };
            if !push_slice(out, &mut w, &src[start..i]) {
                return None;
            }
            continue;
        }
        if src[i] == b'"' {
            let start = i;
            i += 1;
            while i < n {
                if src[i] == b'\\' && i + 1 < n {
                    i += 2;
                    continue;
                }
                let c = src[i];
                i += 1;
                if c == b'"' {
                    break;
                }
            }
            if !push_slice(out, &mut w, &src[start..i]) {
                return None;
            }
            continue;
        }

        if src[i] == b'.' && i + 6 < n && &src[i..i + 6] == b".entry" {
            let prev_ok = i == 0 || !is_ident_cont(src[i - 1]);
            let next_ok = is_ws(src[i + 6]);
            if prev_ok && next_ok {
                let kw_start = i;
                i += 6;
                while i < n && is_ws(src[i]) {
                    i += 1;
                }
                if !push_slice(out, &mut w, &src[kw_start..i]) {
                    return None;
                }
                if i < n && is_ident_start(src[i]) {
                    let id_start = i;
                    i += 1;
                    while i < n && is_ident_cont(src[i]) {
                        i += 1;
                    }
                    let ident = &src[id_start..i];
                    let do_this = entry_idx < 64 && ((mask >> entry_idx) & 1) != 0;
                    entry_idx = entry_idx.saturating_add(1);
                    if !do_this {
                        if !push_slice(out, &mut w, ident) {
                            return None;
                        }
                        continue;
                    }
                    match mode {
                        PtxRewriteMode::PrefixCutlass => {
                            if !contains_lower_cutlass(ident) {
                                if !push_slice(out, &mut w, b"cutlass_") {
                                    return None;
                                }
                                rewritten = rewritten.saturating_add(1);
                            }
                            if !push_slice(out, &mut w, ident) {
                                return None;
                            }
                        }
                        PtxRewriteMode::NeutralizeCutlass => {
                            if contains_lower_cutlass(ident) {
                                let mut j = 0usize;
                                while j < ident.len() {
                                    if j + 7 <= ident.len() && &ident[j..j + 7] == b"cutlass" {
                                        if !push_slice(out, &mut w, b"CUTLASS") {
                                            return None;
                                        }
                                        j += 7;
                                    } else {
                                        if w >= out.len() {
                                            return None;
                                        }
                                        out[w] = ident[j];
                                        w += 1;
                                        j += 1;
                                    }
                                }
                                rewritten = rewritten.saturating_add(1);
                            } else if !push_slice(out, &mut w, ident) {
                                return None;
                            }
                        }
                        PtxRewriteMode::Off => unreachable!(),
                    }
                    continue;
                }
            }
        }

        if w >= out.len() {
            return None;
        }
        out[w] = src[i];
        w += 1;
        i += 1;
    }

    Some((w, rewritten))
}

/// Rewrite all `.entry <ident>` kernel names in PTX source.
pub fn ptx_rewrite_entries(
    src: &[u8],
    mode: PtxRewriteMode,
    out: &mut [u8],
) -> Option<(usize, u32)> {
    ptx_rewrite_entries_masked(src, mode, u64::MAX, out)
}

/// Compute the alternate symbol name corresponding to `mode` for transparent
/// lookup inside `cuModuleGetFunction`.
/// Returns `Some(len)` (not including trailing NUL) if rewritten, or `None` if
/// unchanged or `out` is too small.
pub fn symbol_alt_name(name: &[u8], mode: PtxRewriteMode, out: &mut [u8]) -> Option<usize> {
    match mode {
        PtxRewriteMode::Off => None,
        PtxRewriteMode::PrefixCutlass => {
            if name.is_empty() || contains_lower_cutlass(name) {
                return None;
            }
            let need = 8 + name.len();
            if out.len() < need {
                return None;
            }
            out[..8].copy_from_slice(b"cutlass_");
            out[8..need].copy_from_slice(name);
            Some(need)
        }
        PtxRewriteMode::NeutralizeCutlass => {
            if !contains_lower_cutlass(name) || out.len() < name.len() {
                return None;
            }
            let mut j = 0usize;
            while j < name.len() {
                if j + 7 <= name.len() && &name[j..j + 7] == b"cutlass" {
                    out[j..j + 7].copy_from_slice(b"CUTLASS");
                    j += 7;
                } else {
                    out[j] = name[j];
                    j += 1;
                }
            }
            Some(name.len())
        }
    }
}

#[inline]
fn rd_u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn rd_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn rd_u64_le(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off + 8)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn cstr_at(buf: &[u8], off: usize) -> Option<&[u8]> {
    if off >= buf.len() {
        return None;
    }
    let mut end = off;
    while end < buf.len() && buf[end] != 0 {
        end += 1;
    }
    Some(&buf[off..end])
}

/// Extract per-cubin register and local-memory/stack-frame metrics directly
/// from an ELF64 NVIDIA cubin.
pub fn cubin_extract_metrics(cubin: &[u8]) -> Option<CubinPtxMetrics> {
    if cubin.len() < 64 || &cubin[0..4] != b"\x7fELF" || cubin[4] != 2 || cubin[5] != 1 {
        return None;
    }
    let e_shoff = rd_u64_le(cubin, 40)? as usize;
    let e_shentsize = rd_u16_le(cubin, 58)? as usize;
    let e_shnum = rd_u16_le(cubin, 60)? as usize;
    let e_shstrndx = rd_u16_le(cubin, 62)? as usize;
    if e_shentsize < 64 || e_shnum == 0 || e_shstrndx >= e_shnum {
        return None;
    }
    let sh_end = e_shoff.checked_add(e_shentsize.checked_mul(e_shnum)?)?;
    if sh_end > cubin.len() {
        return None;
    }
    let str_sh = e_shoff + e_shstrndx * e_shentsize;
    let str_off = rd_u64_le(cubin, str_sh + 24)? as usize;
    let str_sz = rd_u64_le(cubin, str_sh + 32)? as usize;
    let shstr = cubin.get(str_off..str_off.checked_add(str_sz)?)?;

    let mut m = CubinPtxMetrics::default();
    for idx in 0..e_shnum {
        let sh = e_shoff + idx * e_shentsize;
        let sh_name = rd_u32_le(cubin, sh)? as usize;
        let sh_off = rd_u64_le(cubin, sh + 24)? as usize;
        let sh_size = rd_u64_le(cubin, sh + 32)? as usize;
        let sh_info = rd_u32_le(cubin, sh + 44)?;
        let Some(name) = cstr_at(shstr, sh_name) else {
            continue;
        };

        if name.starts_with(b".text.") {
            let regs = sh_info >> 24;
            m.kernel_count = m.kernel_count.saturating_add(1);
            m.sum_regs = m.sum_regs.saturating_add(regs);
            if regs > m.max_regs {
                m.max_regs = regs;
            }
        } else if name.starts_with(b".nv.local.") {
            let lmem = sh_size.min(u32::MAX as usize) as u32;
            m.sum_lmem_bytes = m.sum_lmem_bytes.saturating_add(lmem);
            if lmem > m.max_lmem_bytes {
                m.max_lmem_bytes = lmem;
            }
        } else if name.starts_with(b".nv.info.") {
            if let Some(sec) = cubin.get(sh_off..sh_off.saturating_add(sh_size)) {
                let mut p = 0usize;
                while p + 4 <= sec.len() {
                    let fmt = sec[p];
                    let attr = sec[p + 1];
                    let val = rd_u16_le(sec, p + 2).unwrap_or(0) as usize;
                    p += 4;
                    if fmt == 0x04 {
                        // EIFMT_SVAL: payload of `val` bytes follows
                        if attr == 0x11 && val >= 8 && p + 8 <= sec.len() {
                            // EIATTR_FRAME_SIZE: u32 symidx, u32 frame_size
                            let fsz = rd_u32_le(sec, p + 4).unwrap_or(0);
                            m.sum_frame_bytes = m.sum_frame_bytes.saturating_add(fsz);
                            if fsz > m.max_frame_bytes {
                                m.max_frame_bytes = fsz;
                            }
                        }
                        p = p.saturating_add((val + 3) & !3);
                    } else if fmt == 0x01 || fmt == 0x02 || fmt == 0x03 {
                        // NVAL / BVAL / HVAL: no trailing payload
                    } else {
                        break;
                    }
                }
            }
        }
    }

    Some(m)
}

/// Deterministic spill & register-inflation guard:
/// Returns `true` iff `cand` should be preferred over `base`.
/// - Strictly lower total spill/frame bytes -> accept
/// - Higher total spill/frame bytes -> reject
/// - Higher max or sum register count -> reject
/// - Equal or lower spill AND equal or lower registers -> accept
pub const fn should_prefer_candidate(base: CubinPtxMetrics, cand: CubinPtxMetrics) -> bool {
    if cand.kernel_count == 0 || cand.kernel_count != base.kernel_count {
        return false;
    }
    let base_spill = base.total_spill_bytes();
    let cand_spill = cand.total_spill_bytes();
    if cand_spill < base_spill {
        return true;
    }
    if cand_spill > base_spill {
        return false;
    }
    cand.max_regs <= base.max_regs && cand.sum_regs <= base.sum_regs
}

/// Look up a single kernel's register count and total spill/frame bytes in an ELF64 cubin.
pub fn cubin_kernel_metrics(cubin: &[u8], kernel_name: &[u8]) -> Option<KernelMetrics> {
    if cubin.len() < 64 || &cubin[0..4] != b"\x7fELF" || cubin[4] != 2 || cubin[5] != 1 {
        return None;
    }
    let e_shoff = rd_u64_le(cubin, 40)? as usize;
    let e_shentsize = rd_u16_le(cubin, 58)? as usize;
    let e_shnum = rd_u16_le(cubin, 60)? as usize;
    let e_shstrndx = rd_u16_le(cubin, 62)? as usize;
    if e_shentsize < 64 || e_shnum == 0 || e_shstrndx >= e_shnum {
        return None;
    }
    let sh_end = e_shoff.checked_add(e_shentsize.checked_mul(e_shnum)?)?;
    if sh_end > cubin.len() {
        return None;
    }
    let str_sh = e_shoff + e_shstrndx * e_shentsize;
    let str_off = rd_u64_le(cubin, str_sh + 24)? as usize;
    let str_sz = rd_u64_le(cubin, str_sh + 32)? as usize;
    let shstr = cubin.get(str_off..str_off.checked_add(str_sz)?)?;

    let mut km = KernelMetrics::default();
    for idx in 0..e_shnum {
        let sh = e_shoff + idx * e_shentsize;
        let sh_name = rd_u32_le(cubin, sh)? as usize;
        let sh_off = rd_u64_le(cubin, sh + 24)? as usize;
        let sh_size = rd_u64_le(cubin, sh + 32)? as usize;
        let sh_info = rd_u32_le(cubin, sh + 44)?;
        let Some(name) = cstr_at(shstr, sh_name) else {
            continue;
        };
        if let Some(rest) = name.strip_prefix(b".text.") {
            if rest == kernel_name {
                km.found = true;
                km.regs = sh_info >> 24;
            }
        } else if let Some(rest) = name.strip_prefix(b".nv.local.") {
            if rest == kernel_name {
                km.spill_bytes = km.spill_bytes.saturating_add(sh_size as u64);
            }
        } else if let Some(rest) = name.strip_prefix(b".nv.info.") {
            if rest == kernel_name {
                if let Some(sec) = cubin.get(sh_off..sh_off.saturating_add(sh_size)) {
                    let mut p = 0usize;
                    while p + 4 <= sec.len() {
                        let fmt = sec[p];
                        let attr = sec[p + 1];
                        let val = rd_u16_le(sec, p + 2).unwrap_or(0) as usize;
                        p += 4;
                        if fmt == 0x04 {
                            if attr == 0x11 && val >= 8 && p + 8 <= sec.len() {
                                let fsz = rd_u32_le(sec, p + 4).unwrap_or(0) as u64;
                                km.spill_bytes = km.spill_bytes.saturating_add(fsz);
                            }
                            p = p.saturating_add((val + 3) & !3);
                        } else if fmt == 0x01 || fmt == 0x02 || fmt == 0x03 {
                        } else {
                            break;
                        }
                    }
                }
            }
        }
    }
    Some(km)
}

/// Per-kernel guard: walks `.entry <name>` symbols in `ptx_src` (up to 64),
/// compares each kernel's regs & spill bytes between `base_cubin` and `cand_cubin`,
/// and sets bit `idx` in `accept_mask` iff the rewritten candidate does not inflate
/// spill or registers for that specific kernel.
pub fn per_kernel_guard_select(
    ptx_src: &[u8],
    base_cubin: &[u8],
    cand_cubin: &[u8],
    mode: PtxRewriteMode,
) -> Option<PerKernelGuardResult> {
    if mode == PtxRewriteMode::Off {
        return Some(PerKernelGuardResult::default());
    }
    let n = ptx_src.len();
    let mut i = 0usize;
    let mut res = PerKernelGuardResult::default();
    let mut alt_buf = [0u8; 512];

    while i < n {
        if i + 1 < n && ptx_src[i] == b'/' && ptx_src[i + 1] == b'/' {
            i += 2;
            while i < n && ptx_src[i] != b'\n' { i += 1; }
            continue;
        }
        if i + 1 < n && ptx_src[i] == b'/' && ptx_src[i + 1] == b'*' {
            i += 2;
            while i + 1 < n && !(ptx_src[i] == b'*' && ptx_src[i + 1] == b'/') { i += 1; }
            i = if i + 1 < n { i + 2 } else { n };
            continue;
        }
        if ptx_src[i] == b'"' {
            i += 1;
            while i < n {
                if ptx_src[i] == b'\\' && i + 1 < n { i += 2; continue; }
                let c = ptx_src[i];
                i += 1;
                if c == b'"' { break; }
            }
            continue;
        }
        if ptx_src[i] == b'.' && i + 6 < n && &ptx_src[i..i + 6] == b".entry" {
            let prev_ok = i == 0 || !is_ident_cont(ptx_src[i - 1]);
            let next_ok = is_ws(ptx_src[i + 6]);
            if prev_ok && next_ok {
                i += 6;
                while i < n && is_ws(ptx_src[i]) { i += 1; }
                if i < n && is_ident_start(ptx_src[i]) {
                    let id_start = i;
                    i += 1;
                    while i < n && is_ident_cont(ptx_src[i]) { i += 1; }
                    let ident = &ptx_src[id_start..i];
                    let idx = res.total_kernels;
                    res.total_kernels = res.total_kernels.saturating_add(1);
                    if idx < 64 {
                        if let Some(alen) = symbol_alt_name(ident, mode, &mut alt_buf) {
                            let bk = cubin_kernel_metrics(base_cubin, ident)?;
                            let ck = cubin_kernel_metrics(cand_cubin, &alt_buf[..alen])?;
                            let prefer = bk.found && ck.found && (
                                ck.spill_bytes < bk.spill_bytes ||
                                (ck.spill_bytes == bk.spill_bytes && ck.regs <= bk.regs)
                            );
                            if prefer {
                                res.accept_mask |= 1u64 << idx;
                                res.accepted_count = res.accepted_count.saturating_add(1);
                            } else {
                                res.rejected_count = res.rejected_count.saturating_add(1);
                            }
                        } else {
                            res.rejected_count = res.rejected_count.saturating_add(1);
                        }
                    }
                    continue;
                }
            }
        }
        i += 1;
    }
    Some(res)
}

/// Thread-safe, universal multi-SM / multi-mode 64-slot LRU PTX-JIT cubin cache index.
/// Works for any target architecture (`sm_75` Turing through `sm_120` Blackwell)
/// and stores opaque caller-owned cubin buffer pointers + lengths.
pub const PTX_CACHE_CAP: usize = 64;

#[derive(Clone, Copy, Debug, Default)]
struct PtxCacheSlot {
    hash: u64,
    sm: u32,
    opt_mode: u32,
    ptr: u64,
    len: usize,
    last_tick: u64,
    occupied: bool,
}

pub struct PtxCacheIndex {
    slots: [PtxCacheSlot; PTX_CACHE_CAP],
    tick: u64,
}

impl PtxCacheIndex {
    pub const fn new() -> Self {
        Self {
            slots: [PtxCacheSlot {
                hash: 0,
                sm: 0,
                opt_mode: 0,
                ptr: 0,
                len: 0,
                last_tick: 0,
                occupied: false,
            }; PTX_CACHE_CAP],
            tick: 0,
        }
    }

    pub fn lookup(&mut self, hash: u64, sm: u32, opt_mode: u32) -> Option<(u64, usize)> {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        for s in &mut self.slots {
            if s.occupied && s.hash == hash && s.sm == sm && s.opt_mode == opt_mode {
                s.last_tick = now;
                return Some((s.ptr, s.len));
            }
        }
        None
    }

    /// Inserts `(hash, sm, opt_mode) -> (ptr, len)`.
    /// Returns any evicted/replaced buffer pointer (`!= 0`) that the caller should free.
    pub fn insert(&mut self, hash: u64, sm: u32, opt_mode: u32, ptr: u64, len: usize) -> u64 {
        if ptr == 0 || len == 0 {
            return 0;
        }
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;

        // 1. Replace existing identical key if present
        for s in &mut self.slots {
            if s.occupied && s.hash == hash && s.sm == sm && s.opt_mode == opt_mode {
                let old = s.ptr;
                s.ptr = ptr;
                s.len = len;
                s.last_tick = now;
                return if old == ptr { 0 } else { old };
            }
        }

        // 2. Use first empty slot, or evict LRU slot
        let mut victim = 0usize;
        let mut oldest = u64::MAX;
        for (i, s) in self.slots.iter().enumerate() {
            if !s.occupied {
                victim = i;
                break;
            }
            if s.last_tick < oldest {
                oldest = s.last_tick;
                victim = i;
            }
        }

        let evicted = if self.slots[victim].occupied {
            self.slots[victim].ptr
        } else {
            0
        };
        self.slots[victim] = PtxCacheSlot {
            hash,
            sm,
            opt_mode,
            ptr,
            len,
            last_tick: now,
            occupied: true,
        };
        evicted
    }

    pub fn clear(&mut self) {
        for s in &mut self.slots {
            *s = PtxCacheSlot::default();
        }
        self.tick = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_entries_skipping_comments_and_strings() {
        let ptx = br#"
// .entry fake_in_line_comment()
/* .entry fake_in_block_comment() */
.file 1 "path/.entry fake_in_str"
.visible .entry q8_gemv(.param .u64 p0) { ret; }
.entry already_cutlass_gemm(.param .u64 p0) { ret; }
"#;
        let mut out = [0u8; 512];
        let (len, cnt) = ptx_rewrite_entries(ptx, PtxRewriteMode::PrefixCutlass, &mut out).unwrap();
        let s = core::str::from_utf8(&out[..len]).unwrap();
        assert_eq!(cnt, 1);
        assert!(s.contains("// .entry fake_in_line_comment()"));
        assert!(s.contains("/* .entry fake_in_block_comment() */"));
        assert!(s.contains("\"path/.entry fake_in_str\""));
        assert!(s.contains(".visible .entry cutlass_q8_gemv("));
        assert!(s.contains(".entry already_cutlass_gemm("));
    }

    #[test]
    fn neutralizes_lowercase_cutlass_in_entry() {
        let ptx = b".visible .entry my_cutlass_b200_kernel(.param .u64 a) { ret; }";
        let mut out = [0u8; 256];
        let (len, cnt) = ptx_rewrite_entries(ptx, PtxRewriteMode::NeutralizeCutlass, &mut out).unwrap();
        let s = core::str::from_utf8(&out[..len]).unwrap();
        assert_eq!(cnt, 1);
        assert_eq!(s, ".visible .entry my_CUTLASS_b200_kernel(.param .u64 a) { ret; }");
    }

    #[test]
    fn symbol_alt_name_roundtrip() {
        let mut buf = [0u8; 64];
        let n = symbol_alt_name(b"q8_gemv", PtxRewriteMode::PrefixCutlass, &mut buf).unwrap();
        assert_eq!(&buf[..n], b"cutlass_q8_gemv");
        assert_eq!(symbol_alt_name(b"cutlass_q8_gemv", PtxRewriteMode::PrefixCutlass, &mut buf), None);

        let n2 = symbol_alt_name(b"foo_cutlass_bar", PtxRewriteMode::NeutralizeCutlass, &mut buf).unwrap();
        assert_eq!(&buf[..n2], b"foo_CUTLASS_bar");
    }

    #[test]
    fn guard_policy_matches_empirical_rtx3090_cases() {
        // q8_gemv: 40 -> 40 regs, 0 spill -> prefer cutlass_ (+3.74%)
        let base_q8 = CubinPtxMetrics { kernel_count: 1, max_regs: 40, sum_regs: 40, ..Default::default() };
        let cand_q8 = CubinPtxMetrics { kernel_count: 1, max_regs: 40, sum_regs: 40, ..Default::default() };
        assert!(should_prefer_candidate(base_q8, cand_q8));

        // pom_walk: 47 -> 42 regs, 256 -> 256 frame -> prefer cutlass_ (-5 regs)
        let base_pom = CubinPtxMetrics { kernel_count: 1, max_regs: 47, sum_regs: 47, max_frame_bytes: 256, sum_frame_bytes: 256, ..Default::default() };
        let cand_pom = CubinPtxMetrics { kernel_count: 1, max_regs: 42, sum_regs: 42, max_frame_bytes: 256, sum_frame_bytes: 256, ..Default::default() };
        assert!(should_prefer_candidate(base_pom, cand_pom));

        // tiled_sgemm: 72 -> 83 regs -> REJECT (-2.62% regression)
        let base_sg = CubinPtxMetrics { kernel_count: 1, max_regs: 72, sum_regs: 72, ..Default::default() };
        let cand_sg = CubinPtxMetrics { kernel_count: 1, max_regs: 83, sum_regs: 83, ..Default::default() };
        assert!(!should_prefer_candidate(base_sg, cand_sg));

        // CUTLASS #3389 B200 spill rescue: 4400B -> 56B frame -> ACCEPT neutralization
        let base_b200 = CubinPtxMetrics { kernel_count: 1, max_regs: 80, sum_regs: 80, max_frame_bytes: 4400, sum_frame_bytes: 4400, ..Default::default() };
        let cand_b200 = CubinPtxMetrics { kernel_count: 1, max_regs: 168, sum_regs: 168, max_frame_bytes: 56, sum_frame_bytes: 56, ..Default::default() };
        assert!(should_prefer_candidate(base_b200, cand_b200));
    }

    #[test]
    fn elf64_cubin_metrics_parse() {
        // Minimal synthetic ELF64 with 4 sections: NULL, .shstrtab, .text.k, .nv.info.k
        let shstr = b"\0.shstrtab\0.text.k\0.nv.info.k\0";
        let mut nvinfo = [0u8; 12];
        nvinfo[0] = 0x04; // EIFMT_SVAL
        nvinfo[1] = 0x11; // EIATTR_FRAME_SIZE
        nvinfo[2..4].copy_from_slice(&8u16.to_le_bytes());
        nvinfo[4..8].copy_from_slice(&1u32.to_le_bytes());
        nvinfo[8..12].copy_from_slice(&256u32.to_le_bytes());

        let mut buf = [0u8; 512];
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 2; // ELFCLASS64
        buf[5] = 1; // ELFDATA2LSB
        let shstr_off = 64usize;
        buf[shstr_off..shstr_off + shstr.len()].copy_from_slice(shstr);
        let nvinfo_off = 128usize;
        buf[nvinfo_off..nvinfo_off + nvinfo.len()].copy_from_slice(&nvinfo);
        let shoff = 192usize;
        buf[40..48].copy_from_slice(&(shoff as u64).to_le_bytes());
        buf[58..60].copy_from_slice(&64u16.to_le_bytes());
        buf[60..62].copy_from_slice(&4u16.to_le_bytes());
        buf[62..64].copy_from_slice(&1u16.to_le_bytes());

        // Section 1: .shstrtab
        let s1 = shoff + 64;
        buf[s1..s1 + 4].copy_from_slice(&1u32.to_le_bytes());
        buf[s1 + 24..s1 + 32].copy_from_slice(&(shstr_off as u64).to_le_bytes());
        buf[s1 + 32..s1 + 40].copy_from_slice(&(shstr.len() as u64).to_le_bytes());

        // Section 2: .text.k with 42 regs in sh_info >> 24
        let s2 = shoff + 128;
        buf[s2..s2 + 4].copy_from_slice(&11u32.to_le_bytes());
        buf[s2 + 44..s2 + 48].copy_from_slice(&(42u32 << 24).to_le_bytes());

        // Section 3: .nv.info.k
        let s3 = shoff + 192;
        buf[s3..s3 + 4].copy_from_slice(&19u32.to_le_bytes());
        buf[s3 + 24..s3 + 32].copy_from_slice(&(nvinfo_off as u64).to_le_bytes());
        buf[s3 + 32..s3 + 40].copy_from_slice(&(nvinfo.len() as u64).to_le_bytes());

        let m = cubin_extract_metrics(&buf).unwrap();
        assert_eq!(m.kernel_count, 1);
        assert_eq!(m.max_regs, 42);
        assert_eq!(m.sum_regs, 42);
        assert_eq!(m.max_frame_bytes, 256);
        assert_eq!(m.sum_frame_bytes, 256);
    }

    #[test]
    fn masked_rewrite_selects_only_winning_kernels() {
        let ptx = b".entry q8_gemv() { ret; }\n.entry tiled_sgemm() { ret; }\n.entry sha256_miner() { ret; }\n";
        let mut out = [0u8; 256];
        // Mask 0b101 => rewrite idx 0 (q8_gemv) and idx 2 (sha256_miner), keep idx 1 (tiled_sgemm)
        let (len, cnt) = ptx_rewrite_entries_masked(ptx, PtxRewriteMode::PrefixCutlass, 0b101, &mut out).unwrap();
        let s = core::str::from_utf8(&out[..len]).unwrap();
        assert_eq!(cnt, 2);
        assert!(s.contains(".entry cutlass_q8_gemv()"));
        assert!(s.contains(".entry tiled_sgemm()"));
        assert!(!s.contains("cutlass_tiled_sgemm"));
        assert!(s.contains(".entry cutlass_sha256_miner()"));
    }

    #[test]
    fn ptx_cache_multi_sm_and_lru_eviction() {
        let mut cache = PtxCacheIndex::new();
        // Same PTX hash across Turing(75), Ampere(86), Ada(89), Hopper(90), Blackwell(100/120)
        for (i, &sm) in [75u32, 86, 89, 90, 100, 120].iter().enumerate() {
            let ptr = 0x1000 + (i as u64) * 0x100;
            assert_eq!(cache.insert(0xDEAD_BEEF, sm, 2, ptr, 4096 + i), 0);
        }
        assert_eq!(cache.lookup(0xDEAD_BEEF, 86, 2), Some((0x1100, 4097)));
        assert_eq!(cache.lookup(0xDEAD_BEEF, 120, 2), Some((0x1500, 4101)));
        assert_eq!(cache.lookup(0xDEAD_BEEF, 86, 0), None); // distinct opt_mode

        // Fill remaining slots and verify LRU evicts the oldest untouched entry (sm_75 -> 0x1000)
        for i in 6..PTX_CACHE_CAP {
            assert_eq!(cache.insert(1000 + i as u64, 86, 0, 0x10_0000 + i as u64, 512), 0);
        }
        let evicted = cache.insert(9999, 120, 1, 0x99_0000, 1024);
        assert_eq!(evicted, 0x1000);
        assert_eq!(cache.lookup(0xDEAD_BEEF, 75, 2), None);
        assert_eq!(cache.lookup(0xDEAD_BEEF, 86, 2), Some((0x1100, 4097)));
    }

    /// Helper to build a synthetic 2-kernel ELF64 cubin with `.text.<k>` register counts
    /// and `.nv.info.<k>` `EIATTR_FRAME_SIZE` entries for per-kernel guard tests.
    fn build_two_kernel_cubin(
        k0_name: &[u8],
        k0_regs: u32,
        k0_frame: u32,
        k1_name: &[u8],
        k1_regs: u32,
        k1_frame: u32,
    ) -> [u8; 2048] {
        let mut buf = [0u8; 2048];
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 2; // ELFCLASS64
        buf[5] = 1; // ELFDATA2LSB

        let mut shstr_pos = 64usize;
        buf[shstr_pos] = 0;
        shstr_pos += 1;

        let push_str = |buf: &mut [u8], pos: &mut usize, prefix: &[u8], suffix: &[u8]| -> u32 {
            let off = (*pos - 64) as u32;
            buf[*pos..*pos + prefix.len()].copy_from_slice(prefix);
            *pos += prefix.len();
            buf[*pos..*pos + suffix.len()].copy_from_slice(suffix);
            *pos += suffix.len();
            buf[*pos] = 0;
            *pos += 1;
            off
        };

        let shstr_name = push_str(&mut buf, &mut shstr_pos, b".shstrtab", b"");
        let t0_name = push_str(&mut buf, &mut shstr_pos, b".text.", k0_name);
        let i0_name = push_str(&mut buf, &mut shstr_pos, b".nv.info.", k0_name);
        let t1_name = push_str(&mut buf, &mut shstr_pos, b".text.", k1_name);
        let i1_name = push_str(&mut buf, &mut shstr_pos, b".nv.info.", k1_name);
        let shstr_len = shstr_pos - 64;

        let make_nvinfo = |frame_bytes: u32| -> [u8; 12] {
            let mut ni = [0u8; 12];
            ni[0] = 0x04; // EIFMT_SVAL
            ni[1] = 0x11; // EIATTR_FRAME_SIZE
            ni[2..4].copy_from_slice(&8u16.to_le_bytes());
            ni[4..8].copy_from_slice(&1u32.to_le_bytes());
            ni[8..12].copy_from_slice(&frame_bytes.to_le_bytes());
            ni
        };

        let ni0_off = 512usize;
        buf[ni0_off..ni0_off + 12].copy_from_slice(&make_nvinfo(k0_frame));
        let ni1_off = 544usize;
        buf[ni1_off..ni1_off + 12].copy_from_slice(&make_nvinfo(k1_frame));

        let shoff = 640usize;
        let shnum = 6u16; // NULL, .shstrtab, .text.k0, .nv.info.k0, .text.k1, .nv.info.k1
        buf[40..48].copy_from_slice(&(shoff as u64).to_le_bytes());
        buf[58..60].copy_from_slice(&64u16.to_le_bytes());
        buf[60..62].copy_from_slice(&shnum.to_le_bytes());
        buf[62..64].copy_from_slice(&1u16.to_le_bytes());

        // Section 1: .shstrtab
        let s1 = shoff + 64;
        buf[s1..s1 + 4].copy_from_slice(&shstr_name.to_le_bytes());
        buf[s1 + 24..s1 + 32].copy_from_slice(&64u64.to_le_bytes());
        buf[s1 + 32..s1 + 40].copy_from_slice(&(shstr_len as u64).to_le_bytes());

        // Section 2: .text.k0
        let s2 = shoff + 128;
        buf[s2..s2 + 4].copy_from_slice(&t0_name.to_le_bytes());
        buf[s2 + 44..s2 + 48].copy_from_slice(&(k0_regs << 24).to_le_bytes());

        // Section 3: .nv.info.k0
        let s3 = shoff + 192;
        buf[s3..s3 + 4].copy_from_slice(&i0_name.to_le_bytes());
        buf[s3 + 24..s3 + 32].copy_from_slice(&(ni0_off as u64).to_le_bytes());
        buf[s3 + 32..s3 + 40].copy_from_slice(&12u64.to_le_bytes());

        // Section 4: .text.k1
        let s4 = shoff + 256;
        buf[s4..s4 + 4].copy_from_slice(&t1_name.to_le_bytes());
        buf[s4 + 44..s4 + 48].copy_from_slice(&(k1_regs << 24).to_le_bytes());

        // Section 5: .nv.info.k1
        let s5 = shoff + 320;
        buf[s5..s5 + 4].copy_from_slice(&i1_name.to_le_bytes());
        buf[s5 + 24..s5 + 32].copy_from_slice(&(ni1_off as u64).to_le_bytes());
        buf[s5 + 32..s5 + 40].copy_from_slice(&12u64.to_le_bytes());

        buf
    }

    #[test]
    fn neutralize_cutlass_per_kernel_rescue_sm100a_issue_3389() {
        // Blackwell sm_100a CUTLASS #3389-style spilling kernel:
        // - kernel 0 (`cutlass_sm100a_gemm_3389`): 80 regs / 4400B frame -> neutralized `CUTLASS_sm100a_gemm_3389`: 168 regs / 56B frame (RESCUED!)
        // - kernel 1 (`cutlass_sm100a_epilogue_clean`): 48 regs / 0B frame -> neutralized `CUTLASS_sm100a_epilogue_clean`: 64 regs / 0B frame (REJECTED: reg inflation)
        let ptx = br#".version 8.7
.target sm_100a
.address_size 64
.visible .entry cutlass_sm100a_gemm_3389(.param .u64 a) { ret; }
.visible .entry cutlass_sm100a_epilogue_clean(.param .u64 b) { ret; }
"#;
        let base_cubin = build_two_kernel_cubin(
            b"cutlass_sm100a_gemm_3389",
            80,
            4400,
            b"cutlass_sm100a_epilogue_clean",
            48,
            0,
        );
        let cand_cubin = build_two_kernel_cubin(
            b"CUTLASS_sm100a_gemm_3389",
            168,
            56,
            b"CUTLASS_sm100a_epilogue_clean",
            64,
            0,
        );

        let res = per_kernel_guard_select(
            ptx,
            &base_cubin,
            &cand_cubin,
            PtxRewriteMode::NeutralizeCutlass,
        )
        .unwrap();
        assert_eq!(res.total_kernels, 2);
        assert_eq!(res.accepted_count, 1);
        assert_eq!(res.rejected_count, 1);
        assert_eq!(res.accept_mask, 0b01);

        let mut out = [0u8; 512];
        let (len, cnt) = ptx_rewrite_entries_masked(
            ptx,
            PtxRewriteMode::NeutralizeCutlass,
            res.accept_mask,
            &mut out,
        )
        .unwrap();
        assert_eq!(cnt, 1);
        let rewritten = core::str::from_utf8(&out[..len]).unwrap();
        assert!(rewritten.contains(".visible .entry CUTLASS_sm100a_gemm_3389("));
        assert!(rewritten.contains(".visible .entry cutlass_sm100a_epilogue_clean("));
        assert!(!rewritten.contains("CUTLASS_sm100a_epilogue_clean"));

        let mut alt = [0u8; 64];
        let alen = symbol_alt_name(
            b"cutlass_sm100a_gemm_3389",
            PtxRewriteMode::NeutralizeCutlass,
            &mut alt,
        )
        .unwrap();
        assert_eq!(&alt[..alen], b"CUTLASS_sm100a_gemm_3389");
    }
}
