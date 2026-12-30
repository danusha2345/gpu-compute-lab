//! `gpurustc` — Real GPU-Accelerated Rust-Subset -> Native x86-64 Compiler.
//! Embeds pure PTX compiled from `cuda/gpurustc_kernels.cu` and loads it at runtime
//! via dynamic `nvcuda.dll` / `libcuda.so.1` (`cuModuleLoadData`).

pub mod algos;
pub mod driver;
pub mod jit;
pub mod obj_emit;

use driver::{CUfunction, CUmodule, CudaContext};
use obj_emit::ObjSymbol;
use std::ffi::c_void;
use std::time::Instant;

pub const EMBEDDED_PTX: &str = include_str!("../cuda/gpurustc_kernels.ptx");

pub const MAX_MIR_PER_FN: usize = 256;
pub const MAX_CODE_PER_FN: usize = 1024;
pub const CHUNK_BYTES: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetAbi {
    Win64 = 0,
    SysV64 = 1,
}

impl TargetAbi {
    pub fn host_default() -> Self {
        if cfg!(windows) {
            TargetAbi::Win64
        } else {
            TargetAbi::SysV64
        }
    }

    pub fn as_u32(self) -> u32 {
        self as u32
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "win64" | "windows" | "coff" => Ok(TargetAbi::Win64),
            "sysv64" | "linux" | "elf64" | "elf" => Ok(TargetAbi::SysV64),
            other => Err(format!(
                "unknown target ABI '{other}' (expected 'win64' or 'sysv64')"
            )),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Token {
    pub kind: u32,
    pub offset: u32,
    pub len: u32,
    pub _pad: u32,
    pub val: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FnSpan {
    pub tok_start: u32,
    pub tok_end: u32,
    pub name_off: u32,
    pub name_len: u32,
    pub num_params: u32,
    pub is_pub: u32,
    pub status: u32,
    pub error_tok: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MirInst {
    pub op: u8,
    pub dst: u8,
    pub src1: u8,
    pub src2: u8,
    pub flags: u8,
    pub _pad0: u8,
    pub _pad1: u16,
    pub imm: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CodegenMeta {
    pub code_offset: u32,
    pub code_len: u32,
    pub mir_count: u32,
    pub num_locals: u32,
    pub num_folded: u32,
    pub status: u32,
    pub stack_bytes: u32,
    pub spill_count: u32,
}

#[derive(Clone, Debug)]
pub struct CompiledFn {
    pub name: String,
    pub offset: u32,
    pub size: u32,
    pub is_pub: bool,
    pub num_params: u32,
    pub mir_count: u32,
    pub num_locals: u32,
    pub num_folded: u32,
    pub stack_bytes: u32,
    pub spill_count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct CompileTimings {
    pub h2d_ms: f64,
    pub k_lex_ms: f64,
    pub k_parse_mir_ms: f64,
    pub k_codegen_ms: f64,
    pub d2h_ms: f64,
    pub total_ms: f64,
    pub num_tokens: usize,
    pub num_funcs: usize,
    pub num_folded: u64,
    pub total_mir: u64,
    pub total_spills: u64,
    pub total_code_bytes: usize,
    pub lines: usize,
    pub uses_cuda_events: bool,
}

pub struct CompileOutput {
    pub text: Vec<u8>,
    pub funcs: Vec<CompiledFn>,
    pub timings: CompileTimings,
    pub target: TargetAbi,
}

impl CompileOutput {
    pub fn find_fn(&self, name: &str) -> Option<&CompiledFn> {
        self.funcs.iter().find(|f| f.name == name)
    }

    pub fn to_obj_bytes(&self) -> Vec<u8> {
        let syms: Vec<ObjSymbol> = self
            .funcs
            .iter()
            .map(|f| ObjSymbol {
                name: f.name.clone(),
                offset: f.offset,
                size: f.size,
                is_pub: f.is_pub,
            })
            .collect();
        match self.target {
            TargetAbi::Win64 => obj_emit::emit_coff_x64(&self.text, &syms),
            TargetAbi::SysV64 => obj_emit::emit_elf64_x86_64(&self.text, &syms),
        }
    }
}

pub struct GpuCompiler {
    ctx: CudaContext,
    module: CUmodule,
    k_lex: CUfunction,
    k_parse: CUfunction,
    k_codegen: CUfunction,
}

impl GpuCompiler {
    pub fn new(device_ordinal: i32) -> Result<Self, String> {
        let ctx = CudaContext::new(device_ordinal)?;
        let module = ctx.load_ptx(EMBEDDED_PTX)?;
        let k_lex = ctx.get_function(module, "k_gpurustc_lex_and_scan")?;
        let k_parse = ctx.get_function(module, "k_gpurustc_parse_mir")?;
        let k_codegen = ctx.get_function(module, "k_gpurustc_codegen_x86_64")?;
        Ok(Self {
            ctx,
            module,
            k_lex,
            k_parse,
            k_codegen,
        })
    }

    pub fn device_name(&self) -> &str {
        &self.ctx.device_name
    }

    pub fn compile(&self, source: &str, target: TargetAbi) -> Result<CompileOutput, String> {
        let t_total = Instant::now();
        let src_bytes = source.as_bytes();
        let src_len = src_bytes.len() as u32;
        if src_len == 0 {
            return Err("empty source input".to_string());
        }
        let lines = source.lines().count();

        let num_chunks = ((src_len + CHUNK_BYTES - 1) / CHUNK_BYTES).max(1);
        let max_fns = ((src_len as usize) / 12).max(64);

        // ---- H2D: upload source buffer ----
        let t_h2d = Instant::now();
        let d_src = self.ctx.alloc(src_bytes.len())?;
        self.ctx.htod_bytes(&d_src, src_bytes)?;
        let mut h2d_ms = t_h2d.elapsed().as_secs_f64() * 1000.0;

        let d_chunk_counts = self.ctx.alloc(num_chunks as usize * 4)?;
        let d_chunk_offsets = self.ctx.alloc(num_chunks as usize * 4)?;
        let d_fn_count = self.ctx.alloc(4)?;
        self.ctx.zero_buf(&d_fn_count, 4)?;
        let d_fn_spans = self.ctx.alloc(max_fns * std::mem::size_of::<FnSpan>())?;

        let block_x = 128u32;
        let chunk_grid = (num_chunks + block_x - 1) / block_x;

        // Dummy placeholders for unused params in mode 0
        let mut dummy_u64: u64 = 0;
        let mut src_len_arg = src_len;
        let mut chunk_size_arg = CHUNK_BYTES;
        let mut num_chunks_arg = num_chunks;
        let mut total_toks_arg: u32 = 0;
        let mut max_fns_arg = max_fns as u32;
        let mut mode0: u32 = 0;
        let mut d_src_ptr = d_src.dptr;
        let mut d_cc_ptr = d_chunk_counts.dptr;
        let mut d_co_ptr = d_chunk_offsets.dptr;
        let mut d_spans_ptr = d_fn_spans.dptr;
        let mut d_fnc_ptr = d_fn_count.dptr;

        // ---- Kernel 1a: parallel chunk token count ----
        let mut p_lex0: [*mut c_void; 12] = [
            &mut d_src_ptr as *mut _ as *mut c_void,
            &mut src_len_arg as *mut _ as *mut c_void,
            &mut chunk_size_arg as *mut _ as *mut c_void,
            &mut num_chunks_arg as *mut _ as *mut c_void,
            &mut d_cc_ptr as *mut _ as *mut c_void,
            &mut d_co_ptr as *mut _ as *mut c_void,
            &mut dummy_u64 as *mut _ as *mut c_void,
            &mut total_toks_arg as *mut _ as *mut c_void,
            &mut d_spans_ptr as *mut _ as *mut c_void,
            &mut max_fns_arg as *mut _ as *mut c_void,
            &mut d_fnc_ptr as *mut _ as *mut c_void,
            &mut mode0 as *mut _ as *mut c_void,
        ];
        let mut k_lex_ms = self
            .ctx
            .time_gpu(|| self.ctx.launch(self.k_lex, (chunk_grid, 1, 1), (block_x, 1, 1), &mut p_lex0))?;

        // Exclusive prefix sum of chunk counts (tiny: <= ~8K u32s)
        let mut h_counts = vec![0u32; num_chunks as usize];
        let t_d2h_meta = Instant::now();
        self.ctx.dtoh(&mut h_counts, &d_chunk_counts)?;
        let mut d2h_ms = t_d2h_meta.elapsed().as_secs_f64() * 1000.0;

        let mut h_offsets = vec![0u32; num_chunks as usize];
        let mut total_tokens: u32 = 0;
        for i in 0..num_chunks as usize {
            h_offsets[i] = total_tokens;
            total_tokens += h_counts[i];
        }
        if total_tokens == 0 {
            return Err("lexer produced 0 tokens".to_string());
        }

        let t_h2d2 = Instant::now();
        self.ctx.htod(&d_chunk_offsets, &h_offsets)?;
        h2d_ms += t_h2d2.elapsed().as_secs_f64() * 1000.0;

        // Allocate exact token buffer in VRAM
        let d_tokens = self
            .ctx
            .alloc(total_tokens as usize * std::mem::size_of::<Token>())?;
        let mut d_tok_ptr = d_tokens.dptr;
        total_toks_arg = total_tokens;
        let mut mode1: u32 = 1;

        // ---- Kernel 1b: parallel compacted token emission + fn discovery ----
        let mut p_lex1: [*mut c_void; 12] = [
            &mut d_src_ptr as *mut _ as *mut c_void,
            &mut src_len_arg as *mut _ as *mut c_void,
            &mut chunk_size_arg as *mut _ as *mut c_void,
            &mut num_chunks_arg as *mut _ as *mut c_void,
            &mut d_cc_ptr as *mut _ as *mut c_void,
            &mut d_co_ptr as *mut _ as *mut c_void,
            &mut d_tok_ptr as *mut _ as *mut c_void,
            &mut total_toks_arg as *mut _ as *mut c_void,
            &mut d_spans_ptr as *mut _ as *mut c_void,
            &mut max_fns_arg as *mut _ as *mut c_void,
            &mut d_fnc_ptr as *mut _ as *mut c_void,
            &mut mode1 as *mut _ as *mut c_void,
        ];
        k_lex_ms += self
            .ctx
            .time_gpu(|| self.ctx.launch(self.k_lex, (chunk_grid, 1, 1), (block_x, 1, 1), &mut p_lex1))?;

        let mut h_fn_count = [0u32; 1];
        let t_d2h_fc = Instant::now();
        self.ctx.dtoh(&mut h_fn_count, &d_fn_count)?;
        d2h_ms += t_d2h_fc.elapsed().as_secs_f64() * 1000.0;
        let num_funcs = (h_fn_count[0] as usize).min(max_fns);
        if num_funcs == 0 {
            return Err("no `fn` declarations found in source".to_string());
        }

        // ---- Kernel 1c: parallel matching '}' span scan (1 thread per fn) ----
        let fn_grid = ((num_funcs as u32) + block_x - 1) / block_x;
        let mut mode2: u32 = 2;
        let mut p_lex2: [*mut c_void; 12] = [
            &mut d_src_ptr as *mut _ as *mut c_void,
            &mut src_len_arg as *mut _ as *mut c_void,
            &mut chunk_size_arg as *mut _ as *mut c_void,
            &mut num_chunks_arg as *mut _ as *mut c_void,
            &mut d_cc_ptr as *mut _ as *mut c_void,
            &mut d_co_ptr as *mut _ as *mut c_void,
            &mut d_tok_ptr as *mut _ as *mut c_void,
            &mut total_toks_arg as *mut _ as *mut c_void,
            &mut d_spans_ptr as *mut _ as *mut c_void,
            &mut max_fns_arg as *mut _ as *mut c_void,
            &mut d_fnc_ptr as *mut _ as *mut c_void,
            &mut mode2 as *mut _ as *mut c_void,
        ];
        k_lex_ms += self
            .ctx
            .time_gpu(|| self.ctx.launch(self.k_lex, (fn_grid, 1, 1), (block_x, 1, 1), &mut p_lex2))?;

        // ---- Kernel 2: parallel Pratt parsing -> 3-address MIR/SSA ----
        let d_mir = self
            .ctx
            .alloc(num_funcs * MAX_MIR_PER_FN * std::mem::size_of::<MirInst>())?;
        let d_meta = self
            .ctx
            .alloc(num_funcs * std::mem::size_of::<CodegenMeta>())?;
        let mut num_fns_arg = num_funcs as u32;
        let mut d_mir_ptr = d_mir.dptr;
        let mut d_meta_ptr = d_meta.dptr;

        let mut p_parse: [*mut c_void; 6] = [
            &mut d_src_ptr as *mut _ as *mut c_void,
            &mut d_tok_ptr as *mut _ as *mut c_void,
            &mut d_spans_ptr as *mut _ as *mut c_void,
            &mut num_fns_arg as *mut _ as *mut c_void,
            &mut d_mir_ptr as *mut _ as *mut c_void,
            &mut d_meta_ptr as *mut _ as *mut c_void,
        ];
        let k_parse_mir_ms = self
            .ctx
            .time_gpu(|| self.ctx.launch(self.k_parse, (fn_grid, 1, 1), (block_x, 1, 1), &mut p_parse))?;

        // ---- Kernel 3: parallel linear-scan regalloc + x86-64 machine code emission ----
        let d_code = self.ctx.alloc(num_funcs * MAX_CODE_PER_FN)?;
        let mut d_code_ptr = d_code.dptr;
        let mut target_arg = target.as_u32();

        let mut p_cg: [*mut c_void; 6] = [
            &mut d_spans_ptr as *mut _ as *mut c_void,
            &mut d_mir_ptr as *mut _ as *mut c_void,
            &mut num_fns_arg as *mut _ as *mut c_void,
            &mut target_arg as *mut _ as *mut c_void,
            &mut d_code_ptr as *mut _ as *mut c_void,
            &mut d_meta_ptr as *mut _ as *mut c_void,
        ];
        let k_codegen_ms = self
            .ctx
            .time_gpu(|| self.ctx.launch(self.k_codegen, (fn_grid, 1, 1), (block_x, 1, 1), &mut p_cg))?;

        // ---- D2H: pull spans, metadata, and raw emitted x86-64 bytes ----
        let t_d2h = Instant::now();
        let mut h_spans = vec![FnSpan::default(); num_funcs];
        let mut h_meta = vec![CodegenMeta::default(); num_funcs];
        let mut h_code_raw = vec![0u8; num_funcs * MAX_CODE_PER_FN];
        self.ctx.dtoh(&mut h_spans, &d_fn_spans)?;
        self.ctx.dtoh(&mut h_meta, &d_meta)?;
        self.ctx.dtoh_bytes(&mut h_code_raw, &d_code)?;
        d2h_ms += t_d2h.elapsed().as_secs_f64() * 1000.0;

        // Sort compiled functions by source token order for deterministic `.text` & symbol table
        let mut order: Vec<usize> = (0..num_funcs).collect();
        order.sort_by_key(|&idx| h_spans[idx].tok_start);

        let mut text = Vec::<u8>::with_capacity(num_funcs * 160);
        let mut funcs = Vec::<CompiledFn>::with_capacity(num_funcs);
        let mut num_folded = 0u64;
        let mut total_mir = 0u64;
        let mut total_spills = 0u64;

        for idx in order {
            let sp = h_spans[idx];
            let m = h_meta[idx];
            let name_start = sp.name_off as usize;
            let name_end = (name_start + sp.name_len as usize).min(src_bytes.len());
            let name = String::from_utf8_lossy(&src_bytes[name_start..name_end]).into_owned();
            if sp.status != 0 || m.status != 0 {
                return Err(format!(
                    "GPU compile error in fn `{name}`: span_status={} codegen_status={} err_tok={}",
                    sp.status, m.status, sp.error_tok
                ));
            }
            // Align each function entry to 16 bytes with INT3 (0xCC) padding
            while (text.len() & 15) != 0 {
                text.push(0xCC);
            }
            let offset = text.len() as u32;
            let c_start = m.code_offset as usize;
            let c_end = c_start + m.code_len as usize;
            text.extend_from_slice(&h_code_raw[c_start..c_end]);

            num_folded += m.num_folded as u64;
            total_mir += m.mir_count as u64;
            total_spills += m.spill_count as u64;
            funcs.push(CompiledFn {
                name,
                offset,
                size: m.code_len,
                is_pub: sp.is_pub != 0,
                num_params: sp.num_params,
                mir_count: m.mir_count,
                num_locals: m.num_locals,
                num_folded: m.num_folded,
                stack_bytes: m.stack_bytes,
                spill_count: m.spill_count,
            });
        }

        let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
        let total_code_bytes = text.len();

        Ok(CompileOutput {
            text,
            funcs,
            target,
            timings: CompileTimings {
                h2d_ms,
                k_lex_ms,
                k_parse_mir_ms,
                k_codegen_ms,
                d2h_ms,
                total_ms,
                num_tokens: total_tokens as usize,
                num_funcs,
                num_folded,
                total_mir,
                total_spills,
                total_code_bytes,
                lines,
                uses_cuda_events: self.ctx.api.has_events(),
            },
        })
    }
}

impl Drop for GpuCompiler {
    fn drop(&mut self) {
        self.ctx.unload_module(self.module);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jit::JitBuffer;

    #[test]
    fn structs_match_cuda_abi_sizes() {
        assert_eq!(std::mem::size_of::<Token>(), 24);
        assert_eq!(std::mem::size_of::<FnSpan>(), 32);
        assert_eq!(std::mem::size_of::<MirInst>(), 16);
        assert_eq!(std::mem::size_of::<CodegenMeta>(), 32);
    }

    #[test]
    fn embedded_ptx_contains_all_three_kernels() {
        assert!(EMBEDDED_PTX.contains(".entry k_gpurustc_lex_and_scan"));
        assert!(EMBEDDED_PTX.contains(".entry k_gpurustc_parse_mir"));
        assert!(EMBEDDED_PTX.contains(".entry k_gpurustc_codegen_x86_64"));
    }

    #[test]
    fn coff_and_elf64_emitters_produce_valid_headers() {
        let code = [0xB8u8, 0x2A, 0x00, 0x00, 0x00, 0xC3];
        let syms = [
            ObjSymbol {
                name: "short".into(),
                offset: 0,
                size: 6,
                is_pub: true,
            },
            ObjSymbol {
                name: "very_long_function_name".into(),
                offset: 0,
                size: 6,
                is_pub: true,
            },
        ];
        let coff = obj_emit::emit_coff_x64(&code, &syms);
        assert_eq!(&coff[0..2], &0x8664u16.to_le_bytes()); // AMD64
        assert_eq!(&coff[2..4], &1u16.to_le_bytes()); // 1 section
        assert_eq!(&coff[60..66], &code);

        let elf = obj_emit::emit_elf64_x86_64(&code, &syms);
        assert_eq!(&elf[0..4], b"\x7FELF");
        assert_eq!(elf[4], 2); // ELFCLASS64
        assert_eq!(u16::from_le_bytes([elf[16], elf[17]]), 1); // ET_REL
        assert_eq!(u16::from_le_bytes([elf[18], elf[19]]), 62); // EM_X86_64
        assert_eq!(&elf[64..70], &code);
    }

    #[test]
    fn gpu_verify_all_7_algorithms_bit_exact() {
        let compiler = GpuCompiler::new(0).expect("GPU compiler init");
        let out = compiler
            .compile(algos::VERIFY_SOURCE, TargetAbi::host_default())
            .expect("GPU compile");
        assert_eq!(out.funcs.len(), 7);
        let jit = JitBuffer::from_code(&out.text).expect("JIT alloc");

        let off = |name: &str| out.find_fn(name).unwrap().offset;

        for n in [0u64, 1, 2, 10, 20, 50, 93] {
            let got = unsafe { jit.call_u64_1(off("fib_iter"), n) };
            assert_eq!(got, algos::ref_fib_iter(n), "fib_iter({n})");
        }
        for (a, b) in [(0u64, 42), (48, 18), (1071, 462), (9999991, 1234567)] {
            let got = unsafe { jit.call_u64_2(off("gcd_euclid"), a, b) };
            assert_eq!(got, algos::ref_gcd_euclid(a, b), "gcd_euclid({a}, {b})");
        }
        for n in [1u64, 2, 6, 27, 871, 6171] {
            let got = unsafe { jit.call_u64_1(off("collatz_steps"), n) };
            assert_eq!(got, algos::ref_collatz_steps(n), "collatz_steps({n})");
        }
        for (h, x) in [
            (0xcbf29ce484222325u64, 0x0123456789abcdefu64),
            (0x123456789abcdef0, 0xdeadbeefcafebabe),
        ] {
            let got = unsafe { jit.call_u64_2(off("fnv1a_step"), h, x) };
            assert_eq!(got, algos::ref_fnv1a_step(h, x), "fnv1a_step");
        }
        for (seed, r) in [(1u64, 1), (42, 17), (0xdeadbeef, 100)] {
            let got = unsafe { jit.call_u64_2(off("xorshift64_rounds"), seed, r) };
            assert_eq!(got, algos::ref_xorshift64_rounds(seed, r), "xorshift64_rounds");
        }
        for n in [0u64, 1, 2, 3, 4, 9, 17, 97, 100, 104729, 104727] {
            let got = unsafe { jit.call_u64_1(off("is_prime"), n) };
            assert_eq!(got, algos::ref_is_prime(n), "is_prime({n})");
        }
        for n in [0u64, 1, 2, 3, 4, 15, 16, 17, 1_000_000, 1_000_000_000_000, u64::MAX] {
            let got = unsafe { jit.call_u64_1(off("int_sqrt"), n) };
            assert_eq!(got, algos::ref_int_sqrt(n), "int_sqrt({n})");
        }
    }

    #[test]
    fn gpu_signed_i64_and_compound_ops_and_spills_and_6_args() {
        let src = r#"
pub fn signed_math(a: i64, b: i64) -> i64 {
    let mut x: i64 = a / 2;
    let y: i64 = b % 7;
    x -= y;
    let z: i64 = -x;
    if z < 0 {
        return z >> 1;
    } else if z == 0 {
        return 100 + 23;
    } else {
        return z * 3;
    }
}

pub fn six_args_spill(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> u64 {
    // Deep nested expression forces linear-scan register spills past 4 volatile regs on Win64
    let r: u64 = ((a + b) * (c + d)) + ((e + f) * (a ^ c)) + ((b | d) * (e ^ f));
    return r;
}

pub fn loop_break_continue(n: u64, skip: u64) -> u64 {
    let mut i: u64 = 0;
    let mut sum: u64 = 0;
    while i < n {
        i += 1;
        if i == skip {
            continue;
        }
        if i > 10 {
            break;
        }
        sum += i;
    }
    sum
}
"#;
        let compiler = GpuCompiler::new(0).expect("GPU compiler init");
        let out = compiler
            .compile(src, TargetAbi::host_default())
            .expect("GPU compile");
        let jit = JitBuffer::from_code(&out.text).expect("JIT alloc");

        let off_s = out.find_fn("signed_math").unwrap().offset;
        for (a, b) in [(-10i64, -9i64), (-20, 3), (0, 0), (14, 7), (100, -13)] {
            let x = (a / 2).wrapping_sub(b % 7);
            let z = x.wrapping_neg();
            let expected = if z < 0 {
                z >> 1
            } else if z == 0 {
                123
            } else {
                z.wrapping_mul(3)
            };
            let got = unsafe { jit.call_i64_2(off_s, a, b) };
            assert_eq!(got, expected, "signed_math({a}, {b})");
        }

        let off_6 = out.find_fn("six_args_spill").unwrap().offset;
        let (a, b, c, d, e, f) = (3u64, 5, 7, 11, 13, 17);
        let exp6 = (a + b) * (c + d) + (e + f) * (a ^ c) + (b | d) * (e ^ f);
        let got6 = unsafe { jit.call_u64_6(off_6, a, b, c, d, e, f) };
        assert_eq!(got6, exp6, "six_args_spill");

        let off_bc = out.find_fn("loop_break_continue").unwrap().offset;
        let got_bc = unsafe { jit.call_u64_2(off_bc, 20, 4) };
        assert_eq!(got_bc, (1..=10).filter(|&v| v != 4).sum::<u64>());
    }

    #[test]
    fn gpu_dual_abi_emits_win64_and_sysv64() {
        let src = "pub fn add6(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> u64 { return a + b + c + d + e + f; }";
        let compiler = GpuCompiler::new(0).expect("GPU compiler init");
        let w = compiler.compile(src, TargetAbi::Win64).expect("win64");
        let s = compiler.compile(src, TargetAbi::SysV64).expect("sysv64");
        // Win64 and SysV64 must emit different prologue register stores!
        assert_ne!(w.text, s.text);
        let coff = w.to_obj_bytes();
        let elf = s.to_obj_bytes();
        assert_eq!(&coff[0..2], &0x8664u16.to_le_bytes());
        assert_eq!(&elf[0..4], b"\x7FELF");
    }
}
