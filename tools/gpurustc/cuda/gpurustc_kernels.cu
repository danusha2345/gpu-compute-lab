// gpurustc_kernels.cu
// Real GPU-Accelerated Rust-Subset -> Native x86-64 Compiler running on CUDA SMs.
// Zero external dependencies; compiles to pure PTX (-ptx -O3 -arch=sm_80) for
// dynamic loading via cuModuleLoadData on both Native NVIDIA and GCL6 PTX->CUBIN JIT.

#include <stdint.h>

// ============================================================================
// Shared Host/Device Constants & ABI Structs
// ============================================================================

#define GPURUSTC_MAX_MIR_PER_FN   256u
#define GPURUSTC_MAX_CODE_PER_FN  1024u
#define GPURUSTC_MAX_LOCALS       48u
#define GPURUSTC_MAX_VREGS        64u
#define GPURUSTC_MAX_EXPR_STACK   24u
#define GPURUSTC_MAX_CTRL_STACK   16u
#define GPURUSTC_MAX_PARAMS       16u
#define GPURUSTC_MAX_FIXUPS       64u

// Target ABI constants
#define GPURUSTC_TARGET_WIN64     0u
#define GPURUSTC_TARGET_SYSV64    1u

// Status / error codes
#define GPURUSTC_OK                    0u
#define GPURUSTC_ERR_SYNTAX            1u
#define GPURUSTC_ERR_UNEXPECTED_EOF    2u
#define GPURUSTC_ERR_UNKNOWN_IDENT     3u
#define GPURUSTC_ERR_TOO_MANY_LOCALS   4u
#define GPURUSTC_ERR_TOO_MANY_MIR      5u
#define GPURUSTC_ERR_TOO_MANY_VREGS    6u
#define GPURUSTC_ERR_STACK_OVERFLOW    7u
#define GPURUSTC_ERR_CODE_OVERFLOW     8u
#define GPURUSTC_ERR_TOO_MANY_FIXUPS   9u
#define GPURUSTC_ERR_BAD_OP            10u
#define GPURUSTC_ERR_UNSUPPORTED_STMT  11u
#define GPURUSTC_ERR_BAD_BREAK         12u

enum TokKind : uint32_t {
    TOK_EOF = 0,
    TOK_IDENT = 1,
    TOK_INT = 2,
    // Keywords
    TOK_FN = 10,
    TOK_PUB = 11,
    TOK_LET = 12,
    TOK_MUT = 13,
    TOK_IF = 14,
    TOK_ELSE = 15,
    TOK_WHILE = 16,
    TOK_RETURN = 17,
    TOK_BREAK = 18,
    TOK_CONTINUE = 19,
    TOK_TRUE = 20,
    TOK_FALSE = 21,
    TOK_AS = 22,
    TOK_I64 = 23,
    TOK_U64 = 24,
    TOK_I32 = 25,
    TOK_U32 = 26,
    TOK_BOOL = 27,
    TOK_USIZE = 28,
    TOK_ISIZE = 29,
    // Punctuation
    TOK_LPAREN = 40,
    TOK_RPAREN = 41,
    TOK_LBRACE = 42,
    TOK_RBRACE = 43,
    TOK_COLON = 44,
    TOK_COMMA = 45,
    TOK_SEMI = 46,
    TOK_ARROW = 47,
    // Operators
    TOK_PLUS = 60,
    TOK_MINUS = 61,
    TOK_STAR = 62,
    TOK_SLASH = 63,
    TOK_PERCENT = 64,
    TOK_AMP = 65,
    TOK_PIPE = 66,
    TOK_CARET = 67,
    TOK_BANG = 68,
    TOK_SHL = 69,
    TOK_SHR = 70,
    TOK_EQEQ = 71,
    TOK_NE = 72,
    TOK_LT = 73,
    TOK_LE = 74,
    TOK_GT = 75,
    TOK_GE = 76,
    TOK_AMPAMP = 77,
    TOK_PIPEPIPE = 78,
    TOK_EQ = 79,
    TOK_PLUSEQ = 80,
    TOK_MINUSEQ = 81,
    TOK_STAREQ = 82,
    TOK_SLASHEQ = 83,
    TOK_PERCENTEQ = 84,
    TOK_AMPEQ = 85,
    TOK_PIPEEQ = 86,
    TOK_CARETEQ = 87,
    TOK_SHLEQ = 88,
    TOK_SHREQ = 89,
    TOK_UNKNOWN = 255
};

enum MirOp : uint8_t {
    MIR_NOP         = 0,
    MIR_CONST       = 1,
    MIR_COPY        = 2,
    MIR_LOAD_PARAM  = 3,
    MIR_LOAD_LOCAL  = 4,
    MIR_STORE_LOCAL = 5,
    MIR_NEG         = 6,
    MIR_NOT         = 7,
    MIR_ADD         = 8,
    MIR_SUB         = 9,
    MIR_MUL         = 10,
    MIR_DIV         = 11,
    MIR_MOD         = 12,
    MIR_AND         = 13,
    MIR_OR          = 14,
    MIR_XOR         = 15,
    MIR_SHL         = 16,
    MIR_SHR         = 17,
    MIR_EQ          = 18,
    MIR_NE          = 19,
    MIR_LT          = 20,
    MIR_LE          = 21,
    MIR_GT          = 22,
    MIR_GE          = 23,
    MIR_JMP         = 24,
    MIR_JZ          = 25,
    MIR_JNZ         = 26,
    MIR_RET         = 27,
    MIR_CAST        = 28,
};

#define MIR_FLAG_UNSIGNED  (1u << 0)
#define MIR_FLAG_BOOL      (1u << 1)
#define MIR_FLAG_VOID      (1u << 2)

struct Token {
    uint32_t kind;
    uint32_t offset;
    uint32_t len;
    uint32_t _pad;
    uint64_t val;
};

struct FnSpan {
    uint32_t tok_start;
    uint32_t tok_end;
    uint32_t name_off;
    uint32_t name_len;
    uint32_t num_params;
    uint32_t is_pub;
    uint32_t status;
    uint32_t error_tok;
};

struct MirInst {
    uint8_t  op;
    uint8_t  dst;
    uint8_t  src1;
    uint8_t  src2;
    uint8_t  flags;
    uint8_t  _pad0;
    uint16_t _pad1;
    int64_t  imm;
};

struct CodegenMeta {
    uint32_t code_offset;
    uint32_t code_len;
    uint32_t mir_count;
    uint32_t num_locals;
    uint32_t num_folded;
    uint32_t status;
    uint32_t stack_bytes;
    uint32_t spill_count;
};

// ============================================================================
// Device Helpers: Character Classification & Keyword Matching
// ============================================================================

__device__ __forceinline__ bool is_space(uint8_t c) {
    return c == ' ' || c == '\t' || c == '\r' || c == '\n';
}

__device__ __forceinline__ bool is_alpha(uint8_t c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_';
}

__device__ __forceinline__ bool is_digit(uint8_t c) {
    return c >= '0' && c <= '9';
}

__device__ __forceinline__ bool is_alnum(uint8_t c) {
    return is_alpha(c) || is_digit(c);
}

__device__ __forceinline__ int hex_val(uint8_t c) {
    if (c >= '0' && c <= '9') return (int)(c - '0');
    if (c >= 'a' && c <= 'f') return (int)(c - 'a' + 10);
    if (c >= 'A' && c <= 'F') return (int)(c - 'A' + 10);
    return -1;
}

__device__ __forceinline__ bool bytes_eq(const uint8_t* s, uint32_t off, uint32_t len, const char* kw, uint32_t kw_len) {
    if (len != kw_len) return false;
    for (uint32_t i = 0; i < len; ++i) {
        if (s[off + i] != (uint8_t)kw[i]) return false;
    }
    return true;
}

__device__ __forceinline__ bool span_eq(const uint8_t* s, uint32_t off_a, uint32_t len_a, uint32_t off_b, uint32_t len_b) {
    if (len_a != len_b) return false;
    for (uint32_t i = 0; i < len_a; ++i) {
        if (s[off_a + i] != s[off_b + i]) return false;
    }
    return true;
}

__device__ uint32_t classify_ident(const uint8_t* s, uint32_t off, uint32_t len) {
    if (len < 2 || len > 8) return TOK_IDENT;
    switch (s[off]) {
        case 'a':
            if (bytes_eq(s, off, len, "as", 2)) return TOK_AS;
            break;
        case 'b':
            if (bytes_eq(s, off, len, "bool", 4)) return TOK_BOOL;
            if (bytes_eq(s, off, len, "break", 5)) return TOK_BREAK;
            break;
        case 'c':
            if (bytes_eq(s, off, len, "continue", 8)) return TOK_CONTINUE;
            break;
        case 'e':
            if (bytes_eq(s, off, len, "else", 4)) return TOK_ELSE;
            break;
        case 'f':
            if (bytes_eq(s, off, len, "fn", 2)) return TOK_FN;
            if (bytes_eq(s, off, len, "false", 5)) return TOK_FALSE;
            break;
        case 'i':
            if (bytes_eq(s, off, len, "if", 2)) return TOK_IF;
            if (bytes_eq(s, off, len, "i64", 3)) return TOK_I64;
            if (bytes_eq(s, off, len, "i32", 3)) return TOK_I32;
            if (bytes_eq(s, off, len, "isize", 5)) return TOK_ISIZE;
            break;
        case 'l':
            if (bytes_eq(s, off, len, "let", 3)) return TOK_LET;
            break;
        case 'm':
            if (bytes_eq(s, off, len, "mut", 3)) return TOK_MUT;
            break;
        case 'p':
            if (bytes_eq(s, off, len, "pub", 3)) return TOK_PUB;
            break;
        case 'r':
            if (bytes_eq(s, off, len, "return", 6)) return TOK_RETURN;
            break;
        case 't':
            if (bytes_eq(s, off, len, "true", 4)) return TOK_TRUE;
            break;
        case 'u':
            if (bytes_eq(s, off, len, "u64", 3)) return TOK_U64;
            if (bytes_eq(s, off, len, "u32", 3)) return TOK_U32;
            if (bytes_eq(s, off, len, "usize", 5)) return TOK_USIZE;
            break;
        case 'w':
            if (bytes_eq(s, off, len, "while", 5)) return TOK_WHILE;
            break;
        default:
            break;
    }
    return TOK_IDENT;
}

// Compute newline-aligned byte chunk bounds so chunks never split tokens or // comments
__device__ void chunk_bounds(const uint8_t* src, uint32_t src_len, uint32_t chunk_idx, uint32_t num_chunks, uint32_t chunk_size, uint32_t* out_start, uint32_t* out_end) {
    uint32_t start = chunk_idx * chunk_size;
    uint32_t end = start + chunk_size;
    if (end > src_len) end = src_len;
    if (chunk_idx > 0) {
        while (start < src_len && src[start] != '\n') start++;
        if (start < src_len) start++;
    }
    if (chunk_idx + 1 < num_chunks) {
        while (end < src_len && src[end] != '\n') end++;
        if (end < src_len) end++;
    } else {
        end = src_len;
    }
    if (start > end) start = end;
    *out_start = start;
    *out_end = end;
}

__device__ uint32_t lex_one_token(const uint8_t* src, uint32_t pos, uint32_t end, Token* out) {
    uint8_t c = src[pos];
    uint32_t start = pos;
    uint32_t kind = TOK_UNKNOWN;
    uint64_t val = 0;

    if (is_alpha(c)) {
        pos++;
        while (pos < end && is_alnum(src[pos])) pos++;
        kind = classify_ident(src, start, pos - start);
    } else if (is_digit(c)) {
        if (c == '0' && pos + 1 < end && (src[pos + 1] == 'x' || src[pos + 1] == 'X')) {
            pos += 2;
            while (pos < end) {
                uint8_t d = src[pos];
                if (d == '_') { pos++; continue; }
                int hv = hex_val(d);
                if (hv < 0) break;
                val = (val << 4) | (uint64_t)hv;
                pos++;
            }
        } else if (c == '0' && pos + 1 < end && (src[pos + 1] == 'b' || src[pos + 1] == 'B')) {
            pos += 2;
            while (pos < end) {
                uint8_t d = src[pos];
                if (d == '_') { pos++; continue; }
                if (d != '0' && d != '1') break;
                val = (val << 1) | (uint64_t)(d - '0');
                pos++;
            }
        } else {
            while (pos < end) {
                uint8_t d = src[pos];
                if (d == '_') { pos++; continue; }
                if (!is_digit(d)) break;
                val = val * 10ull + (uint64_t)(d - '0');
                pos++;
            }
        }
        // Optional integer type suffix (u64, i64, u32, i32, usize, isize)
        uint32_t is_u_suffix = 0u;
        if (pos < end && (src[pos] == 'u' || src[pos] == 'i')) {
            if (src[pos] == 'u') is_u_suffix = 1u;
            while (pos < end && is_alnum(src[pos])) pos++;
        }
        kind = TOK_INT;
        if (out != nullptr) out->_pad = is_u_suffix;
    } else {
        uint8_t c1 = (pos + 1 < end) ? src[pos + 1] : 0;
        uint8_t c2 = (pos + 2 < end) ? src[pos + 2] : 0;
        pos++;
        switch (c) {
            case '(': kind = TOK_LPAREN; break;
            case ')': kind = TOK_RPAREN; break;
            case '{': kind = TOK_LBRACE; break;
            case '}': kind = TOK_RBRACE; break;
            case ':': kind = TOK_COLON; break;
            case ',': kind = TOK_COMMA; break;
            case ';': kind = TOK_SEMI; break;
            case '+':
                if (c1 == '=') { kind = TOK_PLUSEQ; pos++; }
                else kind = TOK_PLUS;
                break;
            case '-':
                if (c1 == '>') { kind = TOK_ARROW; pos++; }
                else if (c1 == '=') { kind = TOK_MINUSEQ; pos++; }
                else kind = TOK_MINUS;
                break;
            case '*':
                if (c1 == '=') { kind = TOK_STAREQ; pos++; }
                else kind = TOK_STAR;
                break;
            case '/':
                if (c1 == '=') { kind = TOK_SLASHEQ; pos++; }
                else kind = TOK_SLASH;
                break;
            case '%':
                if (c1 == '=') { kind = TOK_PERCENTEQ; pos++; }
                else kind = TOK_PERCENT;
                break;
            case '&':
                if (c1 == '&') { kind = TOK_AMPAMP; pos++; }
                else if (c1 == '=') { kind = TOK_AMPEQ; pos++; }
                else kind = TOK_AMP;
                break;
            case '|':
                if (c1 == '|') { kind = TOK_PIPEPIPE; pos++; }
                else if (c1 == '=') { kind = TOK_PIPEEQ; pos++; }
                else kind = TOK_PIPE;
                break;
            case '^':
                if (c1 == '=') { kind = TOK_CARETEQ; pos++; }
                else kind = TOK_CARET;
                break;
            case '!':
                if (c1 == '=') { kind = TOK_NE; pos++; }
                else kind = TOK_BANG;
                break;
            case '=':
                if (c1 == '=') { kind = TOK_EQEQ; pos++; }
                else kind = TOK_EQ;
                break;
            case '<':
                if (c1 == '<') {
                    if (c2 == '=') { kind = TOK_SHLEQ; pos += 2; }
                    else { kind = TOK_SHL; pos++; }
                } else if (c1 == '=') { kind = TOK_LE; pos++; }
                else kind = TOK_LT;
                break;
            case '>':
                if (c1 == '>') {
                    if (c2 == '=') { kind = TOK_SHREQ; pos += 2; }
                    else { kind = TOK_SHR; pos++; }
                } else if (c1 == '=') { kind = TOK_GE; pos++; }
                else kind = TOK_GT;
                break;
            default:
                kind = TOK_UNKNOWN;
                break;
        }
    }

    if (out != nullptr) {
        out->kind = kind;
        out->offset = start;
        out->len = pos - start;
        out->val = val;
        if (kind != TOK_INT) out->_pad = 0;
    }
    return pos;
}

__device__ uint32_t skip_ws_and_comments(const uint8_t* src, uint32_t pos, uint32_t end) {
    while (pos < end) {
        uint8_t c = src[pos];
        if (is_space(c)) {
            pos++;
        } else if (c == '/' && pos + 1 < end && src[pos + 1] == '/') {
            pos += 2;
            while (pos < end && src[pos] != '\n') pos++;
        } else if (c == '/' && pos + 1 < end && src[pos + 1] == '*') {
            pos += 2;
            while (pos + 1 < end && !(src[pos] == '*' && src[pos + 1] == '/')) pos++;
            pos = (pos + 1 < end) ? (pos + 2) : end;
        } else {
            break;
        }
    }
    return pos;
}

// ============================================================================
// KERNEL 1: k_gpurustc_lex_and_scan
// Phase 1a (mode=0): count tokens per chunk -> chunk_tok_counts
// Phase 1b (mode=1): emit compacted tokens into tokens_out[] & record fn starts
// Phase 1c (mode=2): discover matching '}' for every fn in parallel
// Using mode parameter keeps a single exported kernel entry point
// `k_gpurustc_lex_and_scan` plus clean multi-phase GPU execution!
// ============================================================================

extern "C" __global__ void k_gpurustc_lex_and_scan(
    const uint8_t* __restrict__ src,
    uint32_t src_len,
    uint32_t chunk_size,
    uint32_t num_chunks,
    uint32_t* __restrict__ chunk_tok_counts,
    const uint32_t* __restrict__ chunk_tok_offsets,
    Token* __restrict__ tokens_out,
    uint32_t total_tokens,
    FnSpan* __restrict__ fn_spans,
    uint32_t max_fns,
    uint32_t* __restrict__ fn_count,
    uint32_t mode
) {
    uint32_t tid = blockIdx.x * blockDim.x + threadIdx.x;

    if (mode == 0u) {
        // Count tokens per chunk in parallel
        if (tid >= num_chunks) return;
        uint32_t start = 0, end = 0;
        chunk_bounds(src, src_len, tid, num_chunks, chunk_size, &start, &end);
        uint32_t pos = start;
        uint32_t cnt = 0;
        while (pos < end) {
            pos = skip_ws_and_comments(src, pos, end);
            if (pos >= end) break;
            pos = lex_one_token(src, pos, end, nullptr);
            cnt++;
        }
        chunk_tok_counts[tid] = cnt;
        return;
    }

    if (mode == 1u) {
        // Emit compacted tokens & discover every `fn <ident>` site in parallel
        if (tid >= num_chunks) return;
        uint32_t start = 0, end = 0;
        chunk_bounds(src, src_len, tid, num_chunks, chunk_size, &start, &end);
        uint32_t out_idx = chunk_tok_offsets[tid];
        uint32_t pos = start;
        while (pos < end) {
            pos = skip_ws_and_comments(src, pos, end);
            if (pos >= end) break;
            Token tok;
            pos = lex_one_token(src, pos, end, &tok);
            tokens_out[out_idx] = tok;
            if (tok.kind == TOK_FN) {
                uint32_t fi = atomicAdd(fn_count, 1u);
                if (fi < max_fns) {
                    FnSpan sp;
                    sp.tok_start = out_idx;
                    sp.tok_end = total_tokens;
                    sp.name_off = 0;
                    sp.name_len = 0;
                    sp.num_params = 0;
                    sp.is_pub = 0;
                    sp.status = GPURUSTC_OK;
                    sp.error_tok = 0;
                    fn_spans[fi] = sp;
                }
            }
            out_idx++;
        }
        return;
    }

    if (mode == 2u) {
        // One thread per discovered `fn`: locate name, pub flag, and matching '}'
        uint32_t n_fns = *fn_count;
        if (n_fns > max_fns) n_fns = max_fns;
        if (tid >= n_fns) return;

        FnSpan sp = fn_spans[tid];
        uint32_t ti = sp.tok_start;
        if (ti > 0 && tokens_out[ti - 1].kind == TOK_PUB) {
            sp.is_pub = 1u;
        }
        if (ti + 1 < total_tokens && tokens_out[ti + 1].kind == TOK_IDENT) {
            sp.name_off = tokens_out[ti + 1].offset;
            sp.name_len = tokens_out[ti + 1].len;
        } else {
            sp.status = GPURUSTC_ERR_SYNTAX;
            sp.error_tok = ti;
            fn_spans[tid] = sp;
            return;
        }

        // Advance to opening '{' and match '}'
        uint32_t j = ti + 2;
        while (j < total_tokens && tokens_out[j].kind != TOK_LBRACE) {
            j++;
        }
        if (j >= total_tokens) {
            sp.status = GPURUSTC_ERR_UNEXPECTED_EOF;
            sp.error_tok = ti;
            fn_spans[tid] = sp;
            return;
        }
        int32_t depth = 1;
        j++;
        while (j < total_tokens && depth > 0) {
            uint32_t k = tokens_out[j].kind;
            if (k == TOK_LBRACE) depth++;
            else if (k == TOK_RBRACE) depth--;
            j++;
        }
        if (depth != 0) {
            sp.status = GPURUSTC_ERR_UNEXPECTED_EOF;
            sp.error_tok = j;
        } else {
            sp.tok_end = j;
        }
        fn_spans[tid] = sp;
    }
}

// ============================================================================
// KERNEL 2: k_gpurustc_parse_mir
// One GPU thread per function parses tokens -> compact 3-address MIR/SSA
// using zero-recursion iterative Pratt & control-flow stacks + constant folding.
// ============================================================================

struct LocalVar {
    uint32_t name_off;
    uint32_t name_len;
    uint8_t  is_unsigned;
    uint8_t  is_bool;
    uint8_t  width_bits;
    uint8_t  slot;
};

struct ExprVal {
    uint8_t  vreg;
    uint8_t  is_const;
    uint8_t  is_unsigned;
    uint8_t  is_bool;
    uint8_t  width_bits;
    uint8_t  _pad[3];
    int64_t  cval;
};

struct ExprFrame {
    uint8_t  min_bp;
    uint8_t  op_tok;       // TOK_PLUS, etc., or 0 when pending prefix
    uint8_t  is_unary;     // 1 = unary pending, 0 = binary pending
    uint8_t  sc_kind;      // 0 = normal, 1 = && short-circuit, 2 = || short-circuit
    uint32_t sc_patch_pc;  // MIR index of JZ/JNZ for short-circuit
    ExprVal  lhs;
};

enum CtrlKind : uint8_t {
    CTRL_FN    = 0,
    CTRL_IF    = 1,
    CTRL_ELSE  = 2,
    CTRL_WHILE = 3,
};

struct CtrlFrame {
    uint8_t  kind;
    uint8_t  saved_locals;
    uint16_t _pad;
    uint32_t pc_a;         // IF: jz_pc | WHILE: loop_cond_pc | ELSE: jmp_end_pc
    uint32_t pc_b;         // IF: jmp_end_pc | WHILE: cond_jz_pc
    uint32_t break_head;   // linked list head of break MIR_JMPs (0xFFFFFFFF = none)
};

struct ParserCtx {
    const uint8_t* src;
    const Token*   toks;
    uint32_t       pos;
    uint32_t       end;
    MirInst*       mir;
    uint32_t       mir_count;
    uint32_t       next_vreg;
    uint32_t       num_locals;
    uint32_t       max_locals_used;
    uint32_t       num_folded;
    uint32_t       status;
    uint32_t       error_tok;
    LocalVar       locals[GPURUSTC_MAX_LOCALS];
};

__device__ __forceinline__ uint32_t peek_kind(const ParserCtx* p) {
    return (p->pos < p->end) ? p->toks[p->pos].kind : TOK_EOF;
}

__device__ __forceinline__ bool is_type_tok(uint32_t k) {
    return k == TOK_I64 || k == TOK_U64 || k == TOK_I32 || k == TOK_U32 ||
           k == TOK_BOOL || k == TOK_USIZE || k == TOK_ISIZE;
}

__device__ __forceinline__ void type_info(uint32_t k, uint8_t* is_unsigned, uint8_t* is_bool, uint8_t* width_bits) {
    switch (k) {
        case TOK_U64:
        case TOK_USIZE: *is_unsigned = 1; *is_bool = 0; *width_bits = 64; break;
        case TOK_U32:   *is_unsigned = 1; *is_bool = 0; *width_bits = 32; break;
        case TOK_I32:   *is_unsigned = 0; *is_bool = 0; *width_bits = 32; break;
        case TOK_BOOL:  *is_unsigned = 1; *is_bool = 1; *width_bits = 8;  break;
        default:        *is_unsigned = 0; *is_bool = 0; *width_bits = 64; break;
    }
}

__device__ uint8_t alloc_vreg(ParserCtx* p) {
    if (p->next_vreg >= GPURUSTC_MAX_VREGS) {
        p->status = GPURUSTC_ERR_TOO_MANY_VREGS;
        p->error_tok = p->pos;
        return 0;
    }
    return (uint8_t)(p->next_vreg++);
}

__device__ uint32_t emit_mir(ParserCtx* p, uint8_t op, uint8_t dst, uint8_t s1, uint8_t s2, uint8_t flags, int64_t imm) {
    if (p->mir_count >= GPURUSTC_MAX_MIR_PER_FN) {
        p->status = GPURUSTC_ERR_TOO_MANY_MIR;
        p->error_tok = p->pos;
        return 0;
    }
    uint32_t idx = p->mir_count++;
    MirInst ins;
    ins.op = op;
    ins.dst = dst;
    ins.src1 = s1;
    ins.src2 = s2;
    ins.flags = flags;
    ins._pad0 = 0;
    ins._pad1 = 0;
    ins.imm = imm;
    p->mir[idx] = ins;
    return idx;
}

__device__ int32_t find_local(const ParserCtx* p, uint32_t off, uint32_t len) {
    for (int32_t i = (int32_t)p->num_locals - 1; i >= 0; --i) {
        if (span_eq(p->src, p->locals[i].name_off, p->locals[i].name_len, off, len)) {
            return i;
        }
    }
    return -1;
}

__device__ uint8_t materialize(ParserCtx* p, ExprVal* v) {
    if (v->is_const) {
        uint8_t r = alloc_vreg(p);
        uint8_t f = (v->is_unsigned ? MIR_FLAG_UNSIGNED : 0) | (v->is_bool ? MIR_FLAG_BOOL : 0);
        emit_mir(p, MIR_CONST, r, 0, 0, f, v->cval);
        v->vreg = r;
        v->is_const = 0;
    }
    return v->vreg;
}

__device__ uint8_t infix_bp(uint32_t tok, uint8_t* out_lbp, uint8_t* out_rbp) {
    // Left-associative binding powers matching Rust precedence
    switch (tok) {
        case TOK_PIPEPIPE: *out_lbp = 3;  *out_rbp = 4;  return 1;
        case TOK_AMPAMP:   *out_lbp = 5;  *out_rbp = 6;  return 1;
        case TOK_EQEQ:
        case TOK_NE:
        case TOK_LT:
        case TOK_LE:
        case TOK_GT:
        case TOK_GE:       *out_lbp = 7;  *out_rbp = 8;  return 1;
        case TOK_PIPE:     *out_lbp = 9;  *out_rbp = 10; return 1;
        case TOK_CARET:    *out_lbp = 11; *out_rbp = 12; return 1;
        case TOK_AMP:      *out_lbp = 13; *out_rbp = 14; return 1;
        case TOK_SHL:
        case TOK_SHR:      *out_lbp = 15; *out_rbp = 16; return 1;
        case TOK_PLUS:
        case TOK_MINUS:    *out_lbp = 17; *out_rbp = 18; return 1;
        case TOK_STAR:
        case TOK_SLASH:
        case TOK_PERCENT:  *out_lbp = 19; *out_rbp = 20; return 1;
        case TOK_AS:       *out_lbp = 21; *out_rbp = 22; return 1;
        default:           return 0;
    }
}

__device__ uint8_t tok_to_bin_mir(uint32_t tok) {
    switch (tok) {
        case TOK_PLUS:    return MIR_ADD;
        case TOK_MINUS:   return MIR_SUB;
        case TOK_STAR:    return MIR_MUL;
        case TOK_SLASH:   return MIR_DIV;
        case TOK_PERCENT: return MIR_MOD;
        case TOK_AMP:     return MIR_AND;
        case TOK_PIPE:    return MIR_OR;
        case TOK_CARET:   return MIR_XOR;
        case TOK_SHL:     return MIR_SHL;
        case TOK_SHR:     return MIR_SHR;
        case TOK_EQEQ:    return MIR_EQ;
        case TOK_NE:      return MIR_NE;
        case TOK_LT:      return MIR_LT;
        case TOK_LE:      return MIR_LE;
        case TOK_GT:      return MIR_GT;
        case TOK_GE:      return MIR_GE;
        default:          return MIR_NOP;
    }
}

__device__ ExprVal eval_unary(ParserCtx* p, uint32_t op_tok, ExprVal operand) {
    if (operand.is_const) {
        p->num_folded++;
        if (op_tok == TOK_MINUS) {
            operand.cval = (int64_t)(0ull - (uint64_t)operand.cval);
            operand.is_unsigned = 0;
        } else if (op_tok == TOK_BANG) {
            if (operand.is_bool) operand.cval = operand.cval ? 0 : 1;
            else operand.cval = ~operand.cval;
        }
        return operand;
    }
    uint8_t s1 = materialize(p, &operand);
    uint8_t dst = alloc_vreg(p);
    uint8_t f = (operand.is_unsigned ? MIR_FLAG_UNSIGNED : 0) | (operand.is_bool ? MIR_FLAG_BOOL : 0);
    if (op_tok == TOK_MINUS) {
        emit_mir(p, MIR_NEG, dst, s1, 0, f, 0);
        operand.is_unsigned = 0;
    } else {
        emit_mir(p, MIR_NOT, dst, s1, 0, f, 0);
    }
    operand.vreg = dst;
    return operand;
}

__device__ ExprVal eval_binary(ParserCtx* p, uint32_t op_tok, ExprVal lhs, ExprVal rhs) {
    uint8_t is_cmp = (op_tok >= TOK_EQEQ && op_tok <= TOK_GE) ? 1 : 0;
    uint8_t is_unsigned = (lhs.is_unsigned || rhs.is_unsigned) ? 1 : 0;
    uint8_t width_bits = (lhs.width_bits > rhs.width_bits) ? lhs.width_bits : rhs.width_bits;
    if (width_bits < 32) width_bits = 64;

    if (lhs.is_const && rhs.is_const) {
        uint64_t ua = (uint64_t)lhs.cval;
        uint64_t ub = (uint64_t)rhs.cval;
        int64_t  sa = lhs.cval;
        int64_t  sb = rhs.cval;
        bool can_fold = true;
        int64_t res = 0;
        switch (op_tok) {
            case TOK_PLUS:    res = (int64_t)(ua + ub); break;
            case TOK_MINUS:   res = (int64_t)(ua - ub); break;
            case TOK_STAR:    res = (int64_t)(ua * ub); break;
            case TOK_SLASH:
                if (ub == 0) can_fold = false;
                else if (is_unsigned) res = (int64_t)(ua / ub);
                else if (sa == INT64_MIN && sb == -1) can_fold = false;
                else res = sa / sb;
                break;
            case TOK_PERCENT:
                if (ub == 0) can_fold = false;
                else if (is_unsigned) res = (int64_t)(ua % ub);
                else if (sa == INT64_MIN && sb == -1) can_fold = false;
                else res = sa % sb;
                break;
            case TOK_AMP:     res = (int64_t)(ua & ub); break;
            case TOK_PIPE:    res = (int64_t)(ua | ub); break;
            case TOK_CARET:   res = (int64_t)(ua ^ ub); break;
            case TOK_SHL:     res = (int64_t)(ua << (ub & 63u)); break;
            case TOK_SHR:
                if (is_unsigned) res = (int64_t)(ua >> (ub & 63u));
                else res = sa >> (ub & 63u);
                break;
            case TOK_EQEQ:    res = (ua == ub) ? 1 : 0; break;
            case TOK_NE:      res = (ua != ub) ? 1 : 0; break;
            case TOK_LT:      res = (is_unsigned ? (ua < ub) : (sa < sb)) ? 1 : 0; break;
            case TOK_LE:      res = (is_unsigned ? (ua <= ub) : (sa <= sb)) ? 1 : 0; break;
            case TOK_GT:      res = (is_unsigned ? (ua > ub) : (sa > sb)) ? 1 : 0; break;
            case TOK_GE:      res = (is_unsigned ? (ua >= ub) : (sa >= sb)) ? 1 : 0; break;
            default:          can_fold = false; break;
        }
        if (can_fold) {
            p->num_folded++;
            ExprVal out;
            out.vreg = 0;
            out.is_const = 1;
            out.is_unsigned = is_cmp ? 1 : is_unsigned;
            out.is_bool = is_cmp;
            out.width_bits = is_cmp ? 8 : width_bits;
            out._pad[0] = out._pad[1] = out._pad[2] = 0;
            out.cval = res;
            return out;
        }
    }

    uint8_t s1 = materialize(p, &lhs);
    uint8_t s2 = materialize(p, &rhs);
    uint8_t dst = alloc_vreg(p);
    uint8_t mop = tok_to_bin_mir(op_tok);
    uint8_t flags = (is_unsigned ? MIR_FLAG_UNSIGNED : 0) | (is_cmp ? MIR_FLAG_BOOL : 0);
    emit_mir(p, mop, dst, s1, s2, flags, 0);

    ExprVal out;
    out.vreg = dst;
    out.is_const = 0;
    out.is_unsigned = is_cmp ? 1 : is_unsigned;
    out.is_bool = is_cmp;
    out.width_bits = is_cmp ? 8 : width_bits;
    out._pad[0] = out._pad[1] = out._pad[2] = 0;
    out.cval = 0;
    return out;
}

// Fully iterative Pratt expression parser (zero recursion!)
__device__ ExprVal parse_expr(ParserCtx* p) {
    ExprFrame stack[GPURUSTC_MAX_EXPR_STACK];
    int32_t sp = 0;
    uint8_t cur_min_bp = 0;

    ExprVal zero;
    zero.vreg = 0; zero.is_const = 1; zero.is_unsigned = 1; zero.is_bool = 0; zero.width_bits = 64;
    zero._pad[0] = zero._pad[1] = zero._pad[2] = 0; zero.cval = 0;

    // State machine: 0 = parse prefix/primary, 1 = parse infix loop
    int state = 0;
    ExprVal cur = zero;

    while (p->status == GPURUSTC_OK) {
        if (state == 0) {
            uint32_t k = peek_kind(p);
            if (k == TOK_MINUS || k == TOK_BANG) {
                p->pos++;
                if (sp >= GPURUSTC_MAX_EXPR_STACK) { p->status = GPURUSTC_ERR_STACK_OVERFLOW; p->error_tok = p->pos; return zero; }
                ExprFrame fr;
                fr.min_bp = cur_min_bp;
                fr.op_tok = (uint8_t)k;
                fr.is_unary = 1;
                fr.sc_kind = 0;
                fr.sc_patch_pc = 0;
                fr.lhs = zero;
                stack[sp++] = fr;
                cur_min_bp = 23; // unary prefix bp
                continue;
            }
            if (k == TOK_LPAREN) {
                p->pos++;
                if (sp >= GPURUSTC_MAX_EXPR_STACK) { p->status = GPURUSTC_ERR_STACK_OVERFLOW; p->error_tok = p->pos; return zero; }
                ExprFrame fr;
                fr.min_bp = cur_min_bp;
                fr.op_tok = TOK_LPAREN;
                fr.is_unary = 2; // sentinel for paren group
                fr.sc_kind = 0;
                fr.sc_patch_pc = 0;
                fr.lhs = zero;
                stack[sp++] = fr;
                cur_min_bp = 0;
                continue;
            }
            if (k == TOK_INT) {
                Token t = p->toks[p->pos++];
                // Untyped integer literals inherit signedness from the peer operand;
                // only treat values > INT64_MAX as intrinsically unsigned (or explicit u* suffix).
                uint8_t u_lit = (t.val > 0x7FFFFFFFFFFFFFFFull || t._pad == 1u) ? 1u : 0u;
                cur.vreg = 0; cur.is_const = 1; cur.is_unsigned = u_lit; cur.is_bool = 0; cur.width_bits = 64;
                cur.cval = (int64_t)t.val;
                state = 1;
            } else if (k == TOK_TRUE || k == TOK_FALSE) {
                p->pos++;
                cur.vreg = 0; cur.is_const = 1; cur.is_unsigned = 1; cur.is_bool = 1; cur.width_bits = 8;
                cur.cval = (k == TOK_TRUE) ? 1 : 0;
                state = 1;
            } else if (k == TOK_IDENT) {
                Token t = p->toks[p->pos++];
                int32_t li = find_local(p, t.offset, t.len);
                if (li < 0) {
                    p->status = GPURUSTC_ERR_UNKNOWN_IDENT;
                    p->error_tok = p->pos - 1;
                    return zero;
                }
                LocalVar lv = p->locals[li];
                uint8_t r = alloc_vreg(p);
                uint8_t f = (lv.is_unsigned ? MIR_FLAG_UNSIGNED : 0) | (lv.is_bool ? MIR_FLAG_BOOL : 0);
                emit_mir(p, MIR_LOAD_LOCAL, r, 0, 0, f, (int64_t)lv.slot);
                cur.vreg = r; cur.is_const = 0; cur.is_unsigned = lv.is_unsigned; cur.is_bool = lv.is_bool;
                cur.width_bits = lv.width_bits; cur.cval = 0;
                state = 1;
            } else {
                p->status = GPURUSTC_ERR_SYNTAX;
                p->error_tok = p->pos;
                return zero;
            }
        } else {
            // Post-primary: first unwind any unary ops whose bp >= next infix lbp
            uint32_t k = peek_kind(p);
            uint8_t lbp = 0, rbp = 0;
            uint8_t has_infix = infix_bp(k, &lbp, &rbp);

            // Check if top of stack binds tighter than next token
            if (sp > 0) {
                ExprFrame top = stack[sp - 1];
                if (top.is_unary == 1 && (!has_infix || cur_min_bp > lbp)) {
                    sp--;
                    cur_min_bp = top.min_bp;
                    cur = eval_unary(p, top.op_tok, cur);
                    continue;
                }
                if (top.is_unary == 0 && (!has_infix || lbp < cur_min_bp)) {
                    sp--;
                    cur_min_bp = top.min_bp;
                    if (top.sc_kind == 1 || top.sc_kind == 2) {
                        uint8_t rhs_r = materialize(p, &cur);
                        emit_mir(p, MIR_COPY, top.lhs.vreg, rhs_r, 0, MIR_FLAG_UNSIGNED | MIR_FLAG_BOOL, 0);
                        p->mir[top.sc_patch_pc].imm = (int64_t)p->mir_count;
                        cur = top.lhs;
                    } else {
                        cur = eval_binary(p, top.op_tok, top.lhs, cur);
                    }
                    continue;
                }
                if (top.is_unary == 2 && (!has_infix || lbp < cur_min_bp)) {
                    if (k != TOK_RPAREN) {
                        p->status = GPURUSTC_ERR_SYNTAX;
                        p->error_tok = p->pos;
                        return zero;
                    }
                    p->pos++;
                    sp--;
                    cur_min_bp = top.min_bp;
                    continue;
                }
            }

            if (!has_infix || lbp < cur_min_bp) {
                break;
            }

            // Handle `as <type>` postfix cast immediately
            if (k == TOK_AS) {
                p->pos++;
                uint32_t tk = peek_kind(p);
                if (!is_type_tok(tk)) {
                    p->status = GPURUSTC_ERR_SYNTAX;
                    p->error_tok = p->pos;
                    return zero;
                }
                p->pos++;
                uint8_t is_u = 0, is_b = 0, wb = 64;
                type_info(tk, &is_u, &is_b, &wb);
                if (cur.is_const) {
                    if (wb == 32) {
                        if (is_u) cur.cval = (int64_t)(uint64_t)(uint32_t)cur.cval;
                        else cur.cval = (int64_t)(int32_t)cur.cval;
                    } else if (wb == 8) {
                        cur.cval = cur.cval ? 1 : 0;
                    }
                } else {
                    uint8_t s1 = materialize(p, &cur);
                    uint8_t dst = alloc_vreg(p);
                    uint8_t f = (is_u ? MIR_FLAG_UNSIGNED : 0) | (is_b ? MIR_FLAG_BOOL : 0);
                    emit_mir(p, MIR_CAST, dst, s1, 0, f, (int64_t)wb);
                    cur.vreg = dst;
                }
                cur.is_unsigned = is_u;
                cur.is_bool = is_b;
                cur.width_bits = wb;
                continue;
            }

            // Push binary operator frame
            p->pos++;
            if (sp >= GPURUSTC_MAX_EXPR_STACK) { p->status = GPURUSTC_ERR_STACK_OVERFLOW; p->error_tok = p->pos; return zero; }
            ExprFrame fr;
            fr.min_bp = cur_min_bp;
            fr.op_tok = (uint8_t)k;
            fr.is_unary = 0;
            fr.sc_kind = 0;
            fr.sc_patch_pc = 0;
            fr.lhs = cur;

            if (k == TOK_AMPAMP || k == TOK_PIPEPIPE) {
                uint8_t res_r = alloc_vreg(p);
                uint8_t lhs_r = materialize(p, &cur);
                emit_mir(p, MIR_COPY, res_r, lhs_r, 0, MIR_FLAG_UNSIGNED | MIR_FLAG_BOOL, 0);
                uint8_t jop = (k == TOK_AMPAMP) ? MIR_JZ : MIR_JNZ;
                uint32_t jpc = emit_mir(p, jop, 0, res_r, 0, 0, 0);
                fr.sc_kind = (k == TOK_AMPAMP) ? 1 : 2;
                fr.sc_patch_pc = jpc;
                fr.lhs.vreg = res_r;
                fr.lhs.is_const = 0;
                fr.lhs.is_unsigned = 1;
                fr.lhs.is_bool = 1;
                fr.lhs.width_bits = 8;
            }

            stack[sp++] = fr;
            cur_min_bp = rbp;
            state = 0;
        }
    }

    return cur;
}

__device__ uint32_t compound_to_bin_tok(uint32_t tok) {
    switch (tok) {
        case TOK_PLUSEQ:    return TOK_PLUS;
        case TOK_MINUSEQ:   return TOK_MINUS;
        case TOK_STAREQ:    return TOK_STAR;
        case TOK_SLASHEQ:   return TOK_SLASH;
        case TOK_PERCENTEQ: return TOK_PERCENT;
        case TOK_AMPEQ:     return TOK_AMP;
        case TOK_PIPEEQ:    return TOK_PIPE;
        case TOK_CARETEQ:   return TOK_CARET;
        case TOK_SHLEQ:     return TOK_SHL;
        case TOK_SHREQ:     return TOK_SHR;
        default:            return 0;
    }
}

extern "C" __global__ void k_gpurustc_parse_mir(
    const uint8_t* __restrict__ src,
    const Token* __restrict__ tokens,
    FnSpan* __restrict__ fn_spans,
    uint32_t num_fns,
    MirInst* __restrict__ mir_out,
    CodegenMeta* __restrict__ meta_out
) {
    uint32_t fn_idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (fn_idx >= num_fns) return;

    FnSpan sp = fn_spans[fn_idx];
    CodegenMeta meta;
    meta.code_offset = fn_idx * GPURUSTC_MAX_CODE_PER_FN;
    meta.code_len = 0;
    meta.mir_count = 0;
    meta.num_locals = 0;
    meta.num_folded = 0;
    meta.status = sp.status;
    meta.stack_bytes = 0;
    meta.spill_count = 0;

    if (sp.status != GPURUSTC_OK) {
        meta_out[fn_idx] = meta;
        return;
    }

    ParserCtx ctx;
    ctx.src = src;
    ctx.toks = tokens;
    ctx.pos = sp.tok_start;
    ctx.end = sp.tok_end;
    ctx.mir = mir_out + fn_idx * GPURUSTC_MAX_MIR_PER_FN;
    ctx.mir_count = 0;
    ctx.next_vreg = 0;
    ctx.num_locals = 0;
    ctx.max_locals_used = 0;
    ctx.num_folded = 0;
    ctx.status = GPURUSTC_OK;
    ctx.error_tok = sp.tok_start;

    uint32_t num_params = 0;
    uint8_t ret_is_u = 0, ret_is_b = 0, ret_wb = 64;
    bool has_ret_type = false;
    CtrlFrame cstack[GPURUSTC_MAX_CTRL_STACK];
    int32_t csp = 0;

    // Expect: fn <ident>( ... ) [-> <type>] {
    if (peek_kind(&ctx) != TOK_FN) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
    ctx.pos++;
    if (peek_kind(&ctx) != TOK_IDENT) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
    ctx.pos++;
    if (peek_kind(&ctx) != TOK_LPAREN) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
    ctx.pos++;

    // Parse parameters
    while (peek_kind(&ctx) != TOK_RPAREN && ctx.pos < ctx.end && ctx.status == GPURUSTC_OK) {
        if (peek_kind(&ctx) == TOK_MUT) ctx.pos++;
        if (peek_kind(&ctx) != TOK_IDENT) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
        Token name_tok = ctx.toks[ctx.pos++];
        if (peek_kind(&ctx) != TOK_COLON) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
        ctx.pos++;
        uint32_t tk = peek_kind(&ctx);
        if (!is_type_tok(tk)) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
        ctx.pos++;
        uint8_t is_u = 0, is_b = 0, wb = 64;
        type_info(tk, &is_u, &is_b, &wb);
        if (ctx.num_locals >= GPURUSTC_MAX_LOCALS) { ctx.status = GPURUSTC_ERR_TOO_MANY_LOCALS; goto done; }
        LocalVar lv;
        lv.name_off = name_tok.offset;
        lv.name_len = name_tok.len;
        lv.is_unsigned = is_u;
        lv.is_bool = is_b;
        lv.width_bits = wb;
        lv.slot = (uint8_t)ctx.num_locals;
        ctx.locals[ctx.num_locals++] = lv;
        if (ctx.num_locals > ctx.max_locals_used) ctx.max_locals_used = ctx.num_locals;

        // Emit MIR_LOAD_PARAM + MIR_STORE_LOCAL
        uint8_t r = alloc_vreg(&ctx);
        uint8_t f = (is_u ? MIR_FLAG_UNSIGNED : 0) | (is_b ? MIR_FLAG_BOOL : 0);
        emit_mir(&ctx, MIR_LOAD_PARAM, r, 0, 0, f, (int64_t)num_params);
        emit_mir(&ctx, MIR_STORE_LOCAL, 0, r, 0, f, (int64_t)lv.slot);
        ctx.next_vreg = 0;

        num_params++;
        if (peek_kind(&ctx) == TOK_COMMA) ctx.pos++;
        else break;
    }
    if (peek_kind(&ctx) != TOK_RPAREN) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
    ctx.pos++;
    sp.num_params = num_params;

    // Optional return type
    if (peek_kind(&ctx) == TOK_ARROW) {
        ctx.pos++;
        uint32_t tk = peek_kind(&ctx);
        if (!is_type_tok(tk)) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
        ctx.pos++;
        type_info(tk, &ret_is_u, &ret_is_b, &ret_wb);
        has_ret_type = true;
    }
    if (peek_kind(&ctx) != TOK_LBRACE) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
    ctx.pos++;

    // Control-flow stack
    {
        CtrlFrame root;
        root.kind = CTRL_FN;
        root.saved_locals = (uint8_t)ctx.num_locals;
        root._pad = 0;
        root.pc_a = 0;
        root.pc_b = 0;
        root.break_head = 0xFFFFFFFFu;
        cstack[csp++] = root;
    }

    // Parse statements iteratively
    while (ctx.status == GPURUSTC_OK && csp > 0) {
        ctx.next_vreg = 0; // Reset expression temporaries per statement!
        uint32_t k = peek_kind(&ctx);

        if (k == TOK_RBRACE) {
            ctx.pos++;
            CtrlFrame fr = cstack[--csp];
            ctx.num_locals = fr.saved_locals;

            if (fr.kind == CTRL_FN) {
                // Ensure implicit return at end if last instruction isn't MIR_RET
                if (ctx.mir_count == 0 || ctx.mir[ctx.mir_count - 1].op != MIR_RET) {
                    emit_mir(&ctx, MIR_RET, 0, 0, 0, MIR_FLAG_VOID, 0);
                }
                break;
            } else if (fr.kind == CTRL_IF) {
                if (peek_kind(&ctx) == TOK_ELSE) {
                    ctx.pos++;
                    uint32_t jmp_end = emit_mir(&ctx, MIR_JMP, 0, 0, 0, 0, 0);
                    ctx.mir[fr.pc_a].imm = (int64_t)ctx.mir_count;
                    if (peek_kind(&ctx) == TOK_IF) {
                        // else if <cond> { ... }
                        ctx.pos++;
                        ExprVal cond = parse_expr(&ctx);
                        if (ctx.status != GPURUSTC_OK) goto done;
                        uint8_t cr = materialize(&ctx, &cond);
                        uint32_t jz = emit_mir(&ctx, MIR_JZ, 0, cr, 0, 0, 0);
                        if (peek_kind(&ctx) != TOK_LBRACE) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
                        ctx.pos++;
                        if (csp >= GPURUSTC_MAX_CTRL_STACK) { ctx.status = GPURUSTC_ERR_STACK_OVERFLOW; goto done; }
                        // Push ELSE wrapper first so its jmp_end gets patched after the else-if chain ends
                        CtrlFrame efr;
                        efr.kind = CTRL_ELSE;
                        efr.saved_locals = fr.saved_locals;
                        efr._pad = 0;
                        efr.pc_a = jmp_end;
                        efr.pc_b = 1u;
                        efr.break_head = 0xFFFFFFFFu;
                        cstack[csp++] = efr;
                        // Push inner IF
                        CtrlFrame ifr;
                        ifr.kind = CTRL_IF;
                        ifr.saved_locals = (uint8_t)ctx.num_locals;
                        ifr._pad = 0;
                        ifr.pc_a = jz;
                        ifr.pc_b = 0;
                        ifr.break_head = 0xFFFFFFFFu;
                        cstack[csp++] = ifr;
                    } else if (peek_kind(&ctx) == TOK_LBRACE) {
                        ctx.pos++;
                        if (csp >= GPURUSTC_MAX_CTRL_STACK) { ctx.status = GPURUSTC_ERR_STACK_OVERFLOW; goto done; }
                        CtrlFrame efr;
                        efr.kind = CTRL_ELSE;
                        efr.saved_locals = (uint8_t)ctx.num_locals;
                        efr._pad = 0;
                        efr.pc_a = jmp_end;
                        efr.pc_b = 0u;
                        efr.break_head = 0xFFFFFFFFu;
                        cstack[csp++] = efr;
                    } else {
                        ctx.status = GPURUSTC_ERR_SYNTAX;
                        goto done;
                    }
                } else {
                    ctx.mir[fr.pc_a].imm = (int64_t)ctx.mir_count;
                    // Also unwind any chained CTRL_ELSE wrappers whose next token isn't `else`
                    while (csp > 0 && cstack[csp - 1].kind == CTRL_ELSE) {
                        // Actually CTRL_ELSE stays open only while inside its own block; wait:
                        // for `else if`, the CTRL_ELSE wrapper has NO matching '}' of its own!
                        // Mark else-if wrapper with pc_b == 1 so it auto-closes right here!
                        if (cstack[csp - 1].pc_b == 1u) {
                            CtrlFrame wf = cstack[--csp];
                            ctx.mir[wf.pc_a].imm = (int64_t)ctx.mir_count;
                        } else {
                            break;
                        }
                    }
                }
            } else if (fr.kind == CTRL_ELSE) {
                ctx.mir[fr.pc_a].imm = (int64_t)ctx.mir_count;
                while (csp > 0 && cstack[csp - 1].kind == CTRL_ELSE && cstack[csp - 1].pc_b == 1u) {
                    CtrlFrame wf = cstack[--csp];
                    ctx.mir[wf.pc_a].imm = (int64_t)ctx.mir_count;
                }
            } else if (fr.kind == CTRL_WHILE) {
                emit_mir(&ctx, MIR_JMP, 0, 0, 0, 0, (int64_t)fr.pc_a);
                uint32_t exit_pc = ctx.mir_count;
                ctx.mir[fr.pc_b].imm = (int64_t)exit_pc;
                // Patch break linked list
                uint32_t bpc = fr.break_head;
                while (bpc != 0xFFFFFFFFu) {
                    uint32_t next_b = (uint32_t)ctx.mir[bpc].imm;
                    ctx.mir[bpc].imm = (int64_t)exit_pc;
                    bpc = next_b;
                }
                while (csp > 0 && cstack[csp - 1].kind == CTRL_ELSE && cstack[csp - 1].pc_b == 1u) {
                    CtrlFrame wf = cstack[--csp];
                    ctx.mir[wf.pc_a].imm = (int64_t)ctx.mir_count;
                }
            }
            // Wait: remember for `else if` we pushed efr above — set efr.pc_b = 1!
            continue;
        }

        if (k == TOK_SEMI) {
            ctx.pos++;
            continue;
        }

        if (k == TOK_LET) {
            ctx.pos++;
            if (peek_kind(&ctx) == TOK_MUT) ctx.pos++;
            if (peek_kind(&ctx) != TOK_IDENT) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
            Token name_tok = ctx.toks[ctx.pos++];
            uint8_t ann_u = 0, ann_b = 0, ann_wb = 64;
            bool has_ann = false;
            if (peek_kind(&ctx) == TOK_COLON) {
                ctx.pos++;
                uint32_t tk = peek_kind(&ctx);
                if (!is_type_tok(tk)) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
                ctx.pos++;
                type_info(tk, &ann_u, &ann_b, &ann_wb);
                has_ann = true;
            }
            if (peek_kind(&ctx) != TOK_EQ) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
            ctx.pos++;
            ExprVal val = parse_expr(&ctx);
            if (ctx.status != GPURUSTC_OK) goto done;
            if (peek_kind(&ctx) != TOK_SEMI) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
            ctx.pos++;

            if (ctx.num_locals >= GPURUSTC_MAX_LOCALS) { ctx.status = GPURUSTC_ERR_TOO_MANY_LOCALS; goto done; }
            uint8_t vr = materialize(&ctx, &val);
            LocalVar lv;
            lv.name_off = name_tok.offset;
            lv.name_len = name_tok.len;
            lv.is_unsigned = has_ann ? ann_u : val.is_unsigned;
            lv.is_bool = has_ann ? ann_b : val.is_bool;
            lv.width_bits = has_ann ? ann_wb : val.width_bits;
            lv.slot = (uint8_t)ctx.num_locals;
            ctx.locals[ctx.num_locals++] = lv;
            if (ctx.num_locals > ctx.max_locals_used) ctx.max_locals_used = ctx.num_locals;
            uint8_t f = (lv.is_unsigned ? MIR_FLAG_UNSIGNED : 0) | (lv.is_bool ? MIR_FLAG_BOOL : 0);
            emit_mir(&ctx, MIR_STORE_LOCAL, 0, vr, 0, f, (int64_t)lv.slot);
            continue;
        }

        if (k == TOK_IF) {
            ctx.pos++;
            ExprVal cond = parse_expr(&ctx);
            if (ctx.status != GPURUSTC_OK) goto done;
            uint8_t cr = materialize(&ctx, &cond);
            uint32_t jz = emit_mir(&ctx, MIR_JZ, 0, cr, 0, 0, 0);
            if (peek_kind(&ctx) != TOK_LBRACE) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
            ctx.pos++;
            if (csp >= GPURUSTC_MAX_CTRL_STACK) { ctx.status = GPURUSTC_ERR_STACK_OVERFLOW; goto done; }
            CtrlFrame ifr;
            ifr.kind = CTRL_IF;
            ifr.saved_locals = (uint8_t)ctx.num_locals;
            ifr._pad = 0;
            ifr.pc_a = jz;
            ifr.pc_b = 0;
            ifr.break_head = 0xFFFFFFFFu;
            cstack[csp++] = ifr;
            continue;
        }

        if (k == TOK_WHILE) {
            ctx.pos++;
            uint32_t loop_start = ctx.mir_count;
            ExprVal cond = parse_expr(&ctx);
            if (ctx.status != GPURUSTC_OK) goto done;
            uint8_t cr = materialize(&ctx, &cond);
            uint32_t jz = emit_mir(&ctx, MIR_JZ, 0, cr, 0, 0, 0);
            if (peek_kind(&ctx) != TOK_LBRACE) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
            ctx.pos++;
            if (csp >= GPURUSTC_MAX_CTRL_STACK) { ctx.status = GPURUSTC_ERR_STACK_OVERFLOW; goto done; }
            CtrlFrame wfr;
            wfr.kind = CTRL_WHILE;
            wfr.saved_locals = (uint8_t)ctx.num_locals;
            wfr._pad = 0;
            wfr.pc_a = loop_start;
            wfr.pc_b = jz;
            wfr.break_head = 0xFFFFFFFFu;
            cstack[csp++] = wfr;
            continue;
        }

        if (k == TOK_BREAK) {
            ctx.pos++;
            if (peek_kind(&ctx) == TOK_SEMI) ctx.pos++;
            int32_t li = csp - 1;
            while (li >= 0 && cstack[li].kind != CTRL_WHILE) li--;
            if (li < 0) { ctx.status = GPURUSTC_ERR_BAD_BREAK; goto done; }
            uint32_t jpc = emit_mir(&ctx, MIR_JMP, 0, 0, 0, 0, (int64_t)cstack[li].break_head);
            cstack[li].break_head = jpc;
            continue;
        }

        if (k == TOK_CONTINUE) {
            ctx.pos++;
            if (peek_kind(&ctx) == TOK_SEMI) ctx.pos++;
            int32_t li = csp - 1;
            while (li >= 0 && cstack[li].kind != CTRL_WHILE) li--;
            if (li < 0) { ctx.status = GPURUSTC_ERR_BAD_BREAK; goto done; }
            emit_mir(&ctx, MIR_JMP, 0, 0, 0, 0, (int64_t)cstack[li].pc_a);
            continue;
        }

        if (k == TOK_RETURN) {
            ctx.pos++;
            if (peek_kind(&ctx) == TOK_SEMI) {
                ctx.pos++;
                emit_mir(&ctx, MIR_RET, 0, 0, 0, MIR_FLAG_VOID, 0);
            } else {
                ExprVal val = parse_expr(&ctx);
                if (ctx.status != GPURUSTC_OK) goto done;
                if (peek_kind(&ctx) == TOK_SEMI) ctx.pos++;
                uint8_t vr = materialize(&ctx, &val);
                uint8_t f = (has_ret_type ? (ret_is_u ? MIR_FLAG_UNSIGNED : 0) : (val.is_unsigned ? MIR_FLAG_UNSIGNED : 0));
                emit_mir(&ctx, MIR_RET, 0, vr, 0, f, 0);
            }
            continue;
        }

        // Assignment (`x = expr;`, `x += expr;`) or trailing implicit return expression
        if (k == TOK_IDENT && ctx.pos + 1 < ctx.end) {
            uint32_t nk = ctx.toks[ctx.pos + 1].kind;
            if (nk == TOK_EQ || (nk >= TOK_PLUSEQ && nk <= TOK_SHREQ)) {
                Token name_tok = ctx.toks[ctx.pos++];
                uint32_t op_tok = ctx.toks[ctx.pos++].kind;
                int32_t li = find_local(&ctx, name_tok.offset, name_tok.len);
                if (li < 0) { ctx.status = GPURUSTC_ERR_UNKNOWN_IDENT; ctx.error_tok = ctx.pos - 2; goto done; }
                LocalVar lv = ctx.locals[li];
                ExprVal rhs = parse_expr(&ctx);
                if (ctx.status != GPURUSTC_OK) goto done;
                if (peek_kind(&ctx) != TOK_SEMI) { ctx.status = GPURUSTC_ERR_SYNTAX; goto done; }
                ctx.pos++;
                uint8_t f = (lv.is_unsigned ? MIR_FLAG_UNSIGNED : 0) | (lv.is_bool ? MIR_FLAG_BOOL : 0);
                if (op_tok == TOK_EQ) {
                    uint8_t rr = materialize(&ctx, &rhs);
                    emit_mir(&ctx, MIR_STORE_LOCAL, 0, rr, 0, f, (int64_t)lv.slot);
                } else {
                    uint32_t btok = compound_to_bin_tok(op_tok);
                    uint8_t lr = alloc_vreg(&ctx);
                    emit_mir(&ctx, MIR_LOAD_LOCAL, lr, 0, 0, f, (int64_t)lv.slot);
                    ExprVal lhs_v;
                    lhs_v.vreg = lr; lhs_v.is_const = 0; lhs_v.is_unsigned = lv.is_unsigned;
                    lhs_v.is_bool = lv.is_bool; lhs_v.width_bits = lv.width_bits; lhs_v.cval = 0;
                    ExprVal res = eval_binary(&ctx, btok, lhs_v, rhs);
                    uint8_t rr = materialize(&ctx, &res);
                    emit_mir(&ctx, MIR_STORE_LOCAL, 0, rr, 0, f, (int64_t)lv.slot);
                }
                continue;
            }
        }

        // Expression statement or trailing implicit return expression before '}'
        {
            ExprVal val = parse_expr(&ctx);
            if (ctx.status != GPURUSTC_OK) goto done;
            if (peek_kind(&ctx) == TOK_SEMI) {
                ctx.pos++;
            } else if (peek_kind(&ctx) == TOK_RBRACE && csp == 1) {
                uint8_t vr = materialize(&ctx, &val);
                uint8_t f = (has_ret_type ? (ret_is_u ? MIR_FLAG_UNSIGNED : 0) : (val.is_unsigned ? MIR_FLAG_UNSIGNED : 0));
                emit_mir(&ctx, MIR_RET, 0, vr, 0, f, 0);
            } else {
                ctx.status = GPURUSTC_ERR_SYNTAX;
                goto done;
            }
        }
    }

done:
    sp.status = ctx.status;
    sp.error_tok = ctx.error_tok;
    fn_spans[fn_idx] = sp;
    meta.mir_count = ctx.mir_count;
    meta.num_locals = ctx.max_locals_used;
    meta.num_folded = ctx.num_folded;
    meta.status = ctx.status;
    meta_out[fn_idx] = meta;
}

// ============================================================================
// KERNEL 3: k_gpurustc_codegen_x86_64
// Linear-scan register allocation onto conflict-free volatile x86-64 GPRs
// + direct machine code emission with forward/backward jump backpatching.
// Supports BOTH Windows x64 ABI (target=0) AND SysV x86-64 ABI (target=1).
// ============================================================================

#define REG_RAX  0u
#define REG_RCX  1u
#define REG_RDX  2u
#define REG_RSP  4u
#define REG_RBP  5u
#define REG_RSI  6u
#define REG_RDI  7u
#define REG_R8   8u
#define REG_R9   9u
#define REG_R10  10u
#define REG_R11  11u

struct Emitter {
    uint8_t* buf;
    uint32_t len;
    uint32_t cap;
    uint32_t status;
};

__device__ __forceinline__ void emit1(Emitter* e, uint8_t b) {
    if (e->len >= e->cap) { e->status = GPURUSTC_ERR_CODE_OVERFLOW; return; }
    e->buf[e->len++] = b;
}

__device__ __forceinline__ void emit_u32(Emitter* e, uint32_t v) {
    emit1(e, (uint8_t)(v & 0xFFu));
    emit1(e, (uint8_t)((v >> 8) & 0xFFu));
    emit1(e, (uint8_t)((v >> 16) & 0xFFu));
    emit1(e, (uint8_t)((v >> 24) & 0xFFu));
}

__device__ __forceinline__ void emit_u64(Emitter* e, uint64_t v) {
    emit_u32(e, (uint32_t)(v & 0xFFFFFFFFull));
    emit_u32(e, (uint32_t)((v >> 32) & 0xFFFFFFFFull));
}

__device__ __forceinline__ uint8_t rex(uint8_t w, uint8_t r, uint8_t x, uint8_t b) {
    return (uint8_t)(0x40u | ((w & 1u) << 3) | (((r >> 3) & 1u) << 2) | (((x >> 3) & 1u) << 1) | ((b >> 3) & 1u));
}

__device__ __forceinline__ uint8_t modrm(uint8_t mod, uint8_t reg, uint8_t rm) {
    return (uint8_t)(((mod & 3u) << 6) | ((reg & 7u) << 3) | (rm & 7u));
}

__device__ void emit_mov_rr(Emitter* e, uint8_t dst, uint8_t src) {
    if (dst == src) return;
    emit1(e, rex(1, src, 0, dst));
    emit1(e, 0x89u);
    emit1(e, modrm(3, src, dst));
}

__device__ void emit_mov_ri(Emitter* e, uint8_t dst, int64_t imm) {
    uint64_t u = (uint64_t)imm;
    if (u == 0ull) {
        if (dst >= 8u) emit1(e, rex(0, dst, 0, dst));
        emit1(e, 0x31u);
        emit1(e, modrm(3, dst, dst));
    } else if (u <= 0xFFFFFFFFull) {
        // mov r32, imm32 (zero-extends to 64-bit)
        if (dst >= 8u) emit1(e, rex(0, 0, 0, dst));
        emit1(e, (uint8_t)(0xB8u + (dst & 7u)));
        emit_u32(e, (uint32_t)u);
    } else if (imm >= -2147483648ll && imm < 0) {
        // mov r64, imm32 (sign-extends)
        emit1(e, rex(1, 0, 0, dst));
        emit1(e, 0xC7u);
        emit1(e, modrm(3, 0, dst));
        emit_u32(e, (uint32_t)(int32_t)imm);
    } else {
        // movabs r64, imm64
        emit1(e, rex(1, 0, 0, dst));
        emit1(e, (uint8_t)(0xB8u + (dst & 7u)));
        emit_u64(e, u);
    }
}

__device__ void emit_load_rbp(Emitter* e, uint8_t dst, int32_t disp) {
    emit1(e, rex(1, dst, 0, REG_RBP));
    emit1(e, 0x8Bu);
    if (disp >= -128 && disp <= 127) {
        emit1(e, modrm(1, dst, REG_RBP));
        emit1(e, (uint8_t)(int8_t)disp);
    } else {
        emit1(e, modrm(2, dst, REG_RBP));
        emit_u32(e, (uint32_t)disp);
    }
}

__device__ void emit_store_rbp(Emitter* e, int32_t disp, uint8_t src) {
    emit1(e, rex(1, src, 0, REG_RBP));
    emit1(e, 0x89u);
    if (disp >= -128 && disp <= 127) {
        emit1(e, modrm(1, src, REG_RBP));
        emit1(e, (uint8_t)(int8_t)disp);
    } else {
        emit1(e, modrm(2, src, REG_RBP));
        emit_u32(e, (uint32_t)disp);
    }
}

__device__ void emit_alu_rr(Emitter* e, uint8_t opcode, uint8_t dst, uint8_t src) {
    emit1(e, rex(1, src, 0, dst));
    emit1(e, opcode);
    emit1(e, modrm(3, src, dst));
}

struct Fixup {
    uint32_t patch_pos;
    uint32_t target_mir;
};

struct VRegAlloc {
    uint8_t is_spill;
    uint8_t reg;        // physical GPR if !is_spill
    int32_t spill_disp; // [rbp + spill_disp] if is_spill
};

__device__ uint8_t load_vreg_to(Emitter* e, const VRegAlloc* va, uint8_t vreg, uint8_t scratch) {
    if (va[vreg].is_spill) {
        emit_load_rbp(e, scratch, va[vreg].spill_disp);
        return scratch;
    }
    return va[vreg].reg;
}

__device__ void load_vreg_into(Emitter* e, const VRegAlloc* va, uint8_t vreg, uint8_t target_reg) {
    if (va[vreg].is_spill) {
        emit_load_rbp(e, target_reg, va[vreg].spill_disp);
    } else {
        emit_mov_rr(e, target_reg, va[vreg].reg);
    }
}

__device__ void store_vreg_from(Emitter* e, const VRegAlloc* va, uint8_t vreg, uint8_t src_reg) {
    if (va[vreg].is_spill) {
        emit_store_rbp(e, va[vreg].spill_disp, src_reg);
    } else {
        emit_mov_rr(e, va[vreg].reg, src_reg);
    }
}

extern "C" __global__ void k_gpurustc_codegen_x86_64(
    const FnSpan* __restrict__ fn_spans,
    const MirInst* __restrict__ mir_in,
    uint32_t num_fns,
    uint32_t target_abi,
    uint8_t* __restrict__ code_out,
    CodegenMeta* __restrict__ meta_out
) {
    uint32_t fn_idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (fn_idx >= num_fns) return;

    CodegenMeta meta = meta_out[fn_idx];
    if (meta.status != GPURUSTC_OK) return;

    const MirInst* mir = mir_in + fn_idx * GPURUSTC_MAX_MIR_PER_FN;
    uint32_t mir_count = meta.mir_count;
    uint32_t num_locals = meta.num_locals;

    // ------------------------------------------------------------------------
    // Step 1: Compute live ranges [def_pc, last_use_pc] & run linear-scan RA
    // Conflict-free volatile pool:
    //   Win64:  r8, r9, r10, r11 (4 regs; rax/rcx/rdx reserved for ALU/shift/div)
    //   SysV64: r8, r9, r10, r11, rdi, rsi (6 regs)
    // ------------------------------------------------------------------------
    uint8_t pool[6];
    uint32_t pool_size;
    if (target_abi == GPURUSTC_TARGET_SYSV64) {
        pool[0] = REG_R8; pool[1] = REG_R9; pool[2] = REG_R10; pool[3] = REG_R11;
        pool[4] = REG_RDI; pool[5] = REG_RSI;
        pool_size = 6u;
    } else {
        pool[0] = REG_R8; pool[1] = REG_R9; pool[2] = REG_R10; pool[3] = REG_R11;
        pool_size = 4u;
    }

    int16_t live_start[GPURUSTC_MAX_VREGS];
    int16_t live_end[GPURUSTC_MAX_VREGS];
    for (uint32_t v = 0; v < GPURUSTC_MAX_VREGS; ++v) {
        live_start[v] = -1;
        live_end[v] = -1;
    }

    for (uint32_t i = 0; i < mir_count; ++i) {
        const MirInst ins = mir[i];
        bool has_dst = (ins.op >= MIR_CONST && ins.op <= MIR_GE && ins.op != MIR_STORE_LOCAL) || ins.op == MIR_CAST;
        bool has_s1  = (ins.op == MIR_COPY || ins.op == MIR_STORE_LOCAL || ins.op == MIR_NEG || ins.op == MIR_NOT ||
                        (ins.op >= MIR_ADD && ins.op <= MIR_GE) || ins.op == MIR_JZ || ins.op == MIR_JNZ ||
                        (ins.op == MIR_RET && !(ins.flags & MIR_FLAG_VOID)) || ins.op == MIR_CAST);
        bool has_s2  = (ins.op >= MIR_ADD && ins.op <= MIR_GE);

        if (has_s1 && ins.src1 < GPURUSTC_MAX_VREGS) {
            if (live_end[ins.src1] < (int16_t)i) live_end[ins.src1] = (int16_t)i;
        }
        if (has_s2 && ins.src2 < GPURUSTC_MAX_VREGS) {
            if (live_end[ins.src2] < (int16_t)i) live_end[ins.src2] = (int16_t)i;
        }
        if (has_dst && ins.dst < GPURUSTC_MAX_VREGS) {
            if (live_start[ins.dst] < 0) live_start[ins.dst] = (int16_t)i;
            if (live_end[ins.dst] < (int16_t)i) live_end[ins.dst] = (int16_t)i;
        }
    }

    VRegAlloc valloc[GPURUSTC_MAX_VREGS];
    for (uint32_t v = 0; v < GPURUSTC_MAX_VREGS; ++v) {
        valloc[v].is_spill = 1;
        valloc[v].reg = 0;
        valloc[v].spill_disp = 0;
    }

    // Simple greedy linear-scan across instruction order
    // (Note: vregs are reset per statement, so vreg intervals are local to statements!)
    // Since short-circuit && / || can reuse a vreg across a branch, extend live_start/live_end conservatively.
    int16_t reg_free_at[6];
    for (uint32_t p = 0; p < 6; ++p) reg_free_at[p] = -1;
    uint32_t num_spills = 0;
    uint32_t spill_base_slot = num_locals;

    for (uint32_t i = 0; i < mir_count; ++i) {
        const MirInst ins = mir[i];
        bool has_dst = (ins.op >= MIR_CONST && ins.op <= MIR_GE && ins.op != MIR_STORE_LOCAL) || ins.op == MIR_CAST;
        if (has_dst && ins.dst < GPURUSTC_MAX_VREGS && live_start[ins.dst] == (int16_t)i) {
            uint32_t v = ins.dst;
            int chosen = -1;
            for (uint32_t p = 0; p < pool_size; ++p) {
                if (reg_free_at[p] <= (int16_t)i) {
                    chosen = (int)p;
                    break;
                }
            }
            if (chosen >= 0) {
                valloc[v].is_spill = 0;
                valloc[v].reg = pool[chosen];
                valloc[v].spill_disp = 0;
                reg_free_at[chosen] = (int16_t)(live_end[v] + 1);
            } else {
                valloc[v].is_spill = 1;
                valloc[v].reg = 0;
                valloc[v].spill_disp = -((int32_t)(spill_base_slot + num_spills + 1) * 8);
                num_spills++;
            }
        }
    }

    // Compute 16-byte aligned stack frame size
    uint32_t total_slots = num_locals + num_spills;
    uint32_t stack_bytes = (total_slots * 8u + 15u) & ~15u;

    // ------------------------------------------------------------------------
    // Step 2: Emit x86-64 machine code directly into VRAM buffer
    // ------------------------------------------------------------------------
    Emitter e;
    e.buf = code_out + meta.code_offset;
    e.len = 0;
    e.cap = GPURUSTC_MAX_CODE_PER_FN;
    e.status = GPURUSTC_OK;

    uint32_t inst_off[GPURUSTC_MAX_MIR_PER_FN + 1];
    Fixup fixups[GPURUSTC_MAX_FIXUPS];
    uint32_t num_fixups = 0;

    // Prologue: push rbp; mov rbp, rsp; [sub rsp, stack_bytes]
    emit1(&e, 0x55u);
    emit1(&e, 0x48u); emit1(&e, 0x89u); emit1(&e, 0xE5u);
    if (stack_bytes > 0) {
        if (stack_bytes <= 127u) {
            emit1(&e, 0x48u); emit1(&e, 0x83u); emit1(&e, 0xECu); emit1(&e, (uint8_t)stack_bytes);
        } else {
            emit1(&e, 0x48u); emit1(&e, 0x81u); emit1(&e, 0xECu); emit_u32(&e, stack_bytes);
        }
    }

    // Immediately copy all incoming ABI parameters into their local stack slots
    // so all volatile scratch GPRs are completely free inside the body.
    uint32_t num_params = fn_spans[fn_idx].num_params;
    uint8_t arg_regs[6];
    uint32_t num_arg_regs;
    int32_t stack_arg_base;
    if (target_abi == GPURUSTC_TARGET_SYSV64) {
        arg_regs[0] = REG_RDI; arg_regs[1] = REG_RSI; arg_regs[2] = REG_RDX;
        arg_regs[3] = REG_RCX; arg_regs[4] = REG_R8;  arg_regs[5] = REG_R9;
        num_arg_regs = 6u;
        stack_arg_base = 16;
    } else {
        arg_regs[0] = REG_RCX; arg_regs[1] = REG_RDX;
        arg_regs[2] = REG_R8;  arg_regs[3] = REG_R9;
        num_arg_regs = 4u;
        stack_arg_base = 48; // 8(ret) + 8(saved rbp) + 32(shadow space)
    }

    for (uint32_t p = 0; p < num_params && p < num_locals; ++p) {
        int32_t disp = -((int32_t)(p + 1) * 8);
        if (p < num_arg_regs) {
            emit_store_rbp(&e, disp, arg_regs[p]);
        } else {
            emit_load_rbp(&e, REG_RAX, stack_arg_base + (int32_t)(p - num_arg_regs) * 8);
            emit_store_rbp(&e, disp, REG_RAX);
        }
    }

    // Emit body instructions
    for (uint32_t i = 0; i < mir_count && e.status == GPURUSTC_OK; ++i) {
        inst_off[i] = e.len;
        const MirInst ins = mir[i];

        switch (ins.op) {
            case MIR_NOP:
                break;

            case MIR_LOAD_PARAM:
                // Already copied to local stack slot in prologue; skip redundant copy to vreg
                // (Next instruction is MIR_STORE_LOCAL from this param's vreg -> load param slot!)
                break;

            case MIR_CONST: {
                if (valloc[ins.dst].is_spill) {
                    emit_mov_ri(&e, REG_RAX, ins.imm);
                    emit_store_rbp(&e, valloc[ins.dst].spill_disp, REG_RAX);
                } else {
                    emit_mov_ri(&e, valloc[ins.dst].reg, ins.imm);
                }
                break;
            }

            case MIR_COPY: {
                uint8_t s1 = load_vreg_to(&e, valloc, ins.src1, REG_RAX);
                store_vreg_from(&e, valloc, ins.dst, s1);
                break;
            }

            case MIR_LOAD_LOCAL: {
                int32_t disp = -((int32_t)(ins.imm + 1) * 8);
                if (valloc[ins.dst].is_spill) {
                    emit_load_rbp(&e, REG_RAX, disp);
                    emit_store_rbp(&e, valloc[ins.dst].spill_disp, REG_RAX);
                } else {
                    emit_load_rbp(&e, valloc[ins.dst].reg, disp);
                }
                break;
            }

            case MIR_STORE_LOCAL: {
                int32_t disp = -((int32_t)(ins.imm + 1) * 8);
                // If previous instruction was MIR_LOAD_PARAM for this exact vreg, prologue already stored it!
                if (i > 0 && mir[i - 1].op == MIR_LOAD_PARAM && mir[i - 1].dst == ins.src1 && mir[i - 1].imm == ins.imm) {
                    break;
                }
                uint8_t s1 = load_vreg_to(&e, valloc, ins.src1, REG_RAX);
                emit_store_rbp(&e, disp, s1);
                break;
            }

            case MIR_NEG: {
                load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                emit1(&e, 0x48u); emit1(&e, 0xF7u); emit1(&e, 0xD8u); // neg rax
                store_vreg_from(&e, valloc, ins.dst, REG_RAX);
                break;
            }

            case MIR_NOT: {
                load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                if (ins.flags & MIR_FLAG_BOOL) {
                    emit1(&e, 0x83u); emit1(&e, 0xE0u); emit1(&e, 0x01u); // and eax, 1
                    emit1(&e, 0x83u); emit1(&e, 0xF0u); emit1(&e, 0x01u); // xor eax, 1
                } else {
                    emit1(&e, 0x48u); emit1(&e, 0xF7u); emit1(&e, 0xD0u); // not rax
                }
                store_vreg_from(&e, valloc, ins.dst, REG_RAX);
                break;
            }

            case MIR_CAST: {
                load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                if (ins.imm == 32) {
                    emit1(&e, 0x89u); emit1(&e, 0xC0u); // mov eax, eax (zero-ext)
                } else if (ins.imm == 64 && !(ins.flags & MIR_FLAG_UNSIGNED)) {
                    // Sign-extend only when coming from 32-bit; harmless if already 64-bit? NO! Don't truncate 64->32!
                    // Simply keep rax unchanged when casting to 64-bit.
                } else if (ins.imm == 8) {
                    emit1(&e, 0x48u); emit1(&e, 0x85u); emit1(&e, 0xC0u); // test rax, rax
                    emit1(&e, 0x0Fu); emit1(&e, 0x95u); emit1(&e, 0xC0u); // setne al
                    emit1(&e, 0x0Fu); emit1(&e, 0xB6u); emit1(&e, 0xC0u); // movzx eax, al
                }
                store_vreg_from(&e, valloc, ins.dst, REG_RAX);
                break;
            }

            case MIR_ADD:
            case MIR_SUB:
            case MIR_AND:
            case MIR_OR:
            case MIR_XOR: {
                uint8_t op = (ins.op == MIR_ADD) ? 0x01u :
                             (ins.op == MIR_SUB) ? 0x29u :
                             (ins.op == MIR_AND) ? 0x21u :
                             (ins.op == MIR_OR)  ? 0x09u : 0x31u;
                load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                uint8_t s2 = load_vreg_to(&e, valloc, ins.src2, REG_RCX);
                emit_alu_rr(&e, op, REG_RAX, s2);
                store_vreg_from(&e, valloc, ins.dst, REG_RAX);
                break;
            }

            case MIR_MUL: {
                load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                uint8_t s2 = load_vreg_to(&e, valloc, ins.src2, REG_RCX);
                emit1(&e, rex(1, REG_RAX, 0, s2));
                emit1(&e, 0x0Fu); emit1(&e, 0xAFu);
                emit1(&e, modrm(3, REG_RAX, s2));
                store_vreg_from(&e, valloc, ins.dst, REG_RAX);
                break;
            }

            case MIR_DIV:
            case MIR_MOD: {
                load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                load_vreg_into(&e, valloc, ins.src2, REG_RCX);
                if (ins.flags & MIR_FLAG_UNSIGNED) {
                    emit1(&e, 0x31u); emit1(&e, 0xD2u);                   // xor edx, edx
                    emit1(&e, 0x48u); emit1(&e, 0xF7u); emit1(&e, 0xF1u); // div rcx
                } else {
                    emit1(&e, 0x48u); emit1(&e, 0x99u);                   // cqo
                    emit1(&e, 0x48u); emit1(&e, 0xF7u); emit1(&e, 0xF9u); // idiv rcx
                }
                store_vreg_from(&e, valloc, ins.dst, (ins.op == MIR_DIV) ? REG_RAX : REG_RDX);
                break;
            }

            case MIR_SHL:
            case MIR_SHR: {
                load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                load_vreg_into(&e, valloc, ins.src2, REG_RCX);
                uint8_t ext = (ins.op == MIR_SHL) ? 4u : ((ins.flags & MIR_FLAG_UNSIGNED) ? 5u : 7u);
                emit1(&e, 0x48u); emit1(&e, 0xD3u); emit1(&e, modrm(3, ext, REG_RAX));
                store_vreg_from(&e, valloc, ins.dst, REG_RAX);
                break;
            }

            case MIR_EQ:
            case MIR_NE:
            case MIR_LT:
            case MIR_LE:
            case MIR_GT:
            case MIR_GE: {
                load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                uint8_t s2 = load_vreg_to(&e, valloc, ins.src2, REG_RCX);
                emit_alu_rr(&e, 0x39u, REG_RAX, s2); // cmp rax, s2
                uint8_t is_u = (ins.flags & MIR_FLAG_UNSIGNED) ? 1u : 0u;
                uint8_t cc = 0x94u;
                switch (ins.op) {
                    case MIR_EQ: cc = 0x94u; break;
                    case MIR_NE: cc = 0x95u; break;
                    case MIR_LT: cc = is_u ? 0x92u : 0x9Cu; break;
                    case MIR_LE: cc = is_u ? 0x96u : 0x9Eu; break;
                    case MIR_GT: cc = is_u ? 0x97u : 0x9Fu; break;
                    case MIR_GE: cc = is_u ? 0x93u : 0x9Du; break;
                }
                emit1(&e, 0x0Fu); emit1(&e, cc); emit1(&e, 0xC0u);    // setcc al
                emit1(&e, 0x0Fu); emit1(&e, 0xB6u); emit1(&e, 0xC0u); // movzx eax, al
                store_vreg_from(&e, valloc, ins.dst, REG_RAX);
                break;
            }

            case MIR_JMP: {
                if (num_fixups >= GPURUSTC_MAX_FIXUPS) { e.status = GPURUSTC_ERR_TOO_MANY_FIXUPS; break; }
                emit1(&e, 0xE9u);
                fixups[num_fixups].patch_pos = e.len;
                fixups[num_fixups].target_mir = (uint32_t)ins.imm;
                num_fixups++;
                emit_u32(&e, 0u);
                break;
            }

            case MIR_JZ:
            case MIR_JNZ: {
                if (num_fixups >= GPURUSTC_MAX_FIXUPS) { e.status = GPURUSTC_ERR_TOO_MANY_FIXUPS; break; }
                uint8_t s1 = load_vreg_to(&e, valloc, ins.src1, REG_RAX);
                emit1(&e, rex(1, s1, 0, s1));
                emit1(&e, 0x85u);
                emit1(&e, modrm(3, s1, s1)); // test s1, s1
                emit1(&e, 0x0Fu);
                emit1(&e, (ins.op == MIR_JZ) ? 0x84u : 0x85u);
                fixups[num_fixups].patch_pos = e.len;
                fixups[num_fixups].target_mir = (uint32_t)ins.imm;
                num_fixups++;
                emit_u32(&e, 0u);
                break;
            }

            case MIR_RET: {
                if (ins.flags & MIR_FLAG_VOID) {
                    emit1(&e, 0x31u); emit1(&e, 0xC0u); // xor eax, eax
                } else {
                    load_vreg_into(&e, valloc, ins.src1, REG_RAX);
                }
                // Epilogue: mov rsp, rbp; pop rbp; ret
                if (stack_bytes > 0) {
                    emit1(&e, 0x48u); emit1(&e, 0x89u); emit1(&e, 0xECu);
                }
                emit1(&e, 0x5Du);
                emit1(&e, 0xC3u);
                break;
            }

            default:
                e.status = GPURUSTC_ERR_BAD_OP;
                break;
        }
    }

    inst_off[mir_count] = e.len;

    // Backpatch all relative branch displacements
    if (e.status == GPURUSTC_OK) {
        for (uint32_t f = 0; f < num_fixups; ++f) {
            uint32_t ppos = fixups[f].patch_pos;
            uint32_t tmir = fixups[f].target_mir;
            if (tmir > mir_count) tmir = mir_count;
            int32_t rel = (int32_t)inst_off[tmir] - (int32_t)(ppos + 4u);
            uint32_t ru = (uint32_t)rel;
            e.buf[ppos + 0] = (uint8_t)(ru & 0xFFu);
            e.buf[ppos + 1] = (uint8_t)((ru >> 8) & 0xFFu);
            e.buf[ppos + 2] = (uint8_t)((ru >> 16) & 0xFFu);
            e.buf[ppos + 3] = (uint8_t)((ru >> 24) & 0xFFu);
        }
    }

    meta.code_len = e.len;
    meta.stack_bytes = stack_bytes;
    meta.spill_count = num_spills;
    meta.status = e.status;
    meta_out[fn_idx] = meta;
}
