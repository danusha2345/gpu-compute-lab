# Windows Cycle 30 — Unmodified Qwen4-35B-A3B (PLE + DFlash2 + CUDA Graphs) & Full CUDA 12.8/SM86 Limits

## Summary
Unmodified `qwen4_fast_iq.exe` (`heretic-q6.q4iq` + `Qwen4-35B-A3B-ngram-IQ4_NL.gguf` + `dflash2_q4.q4iq`) runs end-to-end on the bare-metal Windows `GCL6-nvcuda` driver (`gcl_kmdf.sys` + `nvcuda.dll`) with **100% token-for-token output parity** against native NVIDIA CUDA (`SUBSYS_22041569`), including `PLE IQ4_NL` (10.73 GiB zero-copy UVA), `DFlash2` speculative decoding (`Lattice-DDTree`, `spec_avg_accept = 3.05x`), and full CUDA Graphs (`T=1..128 dense+sparse`, `commit[1..8]`, `DFlash2+Verify mega`).

## Key Fixes in This Cycle
1. **Constant Bank 4 (`.nv.constant4`, `CB4`) + `R_CUDA_64` relocations:**
   - Root-caused the `k_ple_lookup_iq` (`pid=29`) silent channel hang (`rc=-110`, `get==put`, `exc=0`, `st=0`): SASS reads `c[0x4][0x38..0x3c]` (`kvalues_iq4nl` pointer) and immediately dereferences it with `LDG.E.U8.CONSTANT`.
   - Added `GCL6_OP_SET_CB4 = 37`, `GCL_CB4_MAX_BYTES = 64 KiB` (`GCL_CB4_EXT_VA` in `PDE1[508]`), `QMD[20] |= (1U << 4)`, `QMD[40..41]`, and `R_CUDA_64` relocation patching in `ensure_prog_loaded` via `cuModuleGetGlobal_v2` (9/9 relocations resolved for `qwen4_fast_iq.exe`).
2. **CUDA Graph `memcpy`/`memset` node capture:**
   - `cuMemcpyDtoDAsync_v2`, `cuMemcpyDtoHAsync_v2`, `cuMemcpyHtoDAsync_v2`, and `cuMemsetD8Async` now record `gcl_graph_aux` nodes when `g_capturing` is active and replay them in exact order inside `cuGraphLaunch`.
   - Fixed `DFlash2+Verify mega` graph replay (`d_df_block -> d_tok_ids`, `d_df_block -> h_df_block_pin`, `d_tree_spec -> h_tree_pin`), restoring **100% coherent output** and exact **`3.05x`** speculative acceptance parity.
3. **16-byte aligned Read-Modify-Write in `cuMemcpyHtoD_v2` / `cuMemcpyDtoH_v2`:**
   - Properly handles unaligned VRAM offsets, unaligned host pointers, and sub-16B / non-multiple-of-16 transfers without clobbering adjacent fields in VRAM.
4. **Hot-path TLB/cache invalidate cleanup:**
   - Removed unconditional per-launch `GclTlbInvalidate(Hw)` and `qmd[5] = 0x3f << 26` in `GclExecutePendingKernel` (now gated on `Hw->DataDirty` / `codeChanged`), restoring `bench_stock_cuda.exe` from `26.1 GB/s` / `493.7 us` back to **`821.7 GB/s`** / **`23.0 us`**.
5. **Full CUDA 12.8 / SM86 parameter expansion + CB3 + Zero-Copy Host UVA (`GCL6_OP_PIN_UVA`/`UNPIN_UVA`) + automatic `WDFFILEOBJECT` cleanup.**

## Verified Benchmarks (`win-epyc`, RTX 3090 24 GiB, prompt = 36 tok, `max_tokens = 128`, `temperature = 0`)

| Configuration | Native NVIDIA CUDA (`SUBSYS_22041569`) | `GCL6-nvcuda` (`SUBSYS_87B51043`) | Parity / Ratio |
|---|---|---|---|
| **With `--dflash` (`DFlash2` + `PLE` + Graphs)** | | | |
| Output text (128 tok) | Reference | **100% identical** | **Exact** |
| `spec_avg_accept` | `3.05x` | **`3.05x`** | **100.0%** |
| `decode` | `70.7 tok/s` | **`41.0 tok/s`** | **58.0%** |
| `prefill` | `274.6 tok/s` | **`43.8 tok/s`** | **16.0%** |
| `wall_s` | `1.93 s` | **`3.93 s`** | **0.49x** |
| **Without `--dflash` (`PLE` + Graphs)** | | | |
| Output text (128 tok) | Reference | **100% identical** | **Exact** |
| `decode` | `61.8 tok/s` | **`33.6 tok/s`** | **54.4%** |
| `prefill` | `280.9 tok/s` | **`44.5 tok/s`** | **15.8%** |
| `wall_s` | `2.19 s` | **`4.59 s`** | **0.48x** |

**Microbenchmark (`bench_stock_cuda.exe` on final `gcl_kmdf.sys`):**
`h2d4=18.36 GB/s`, `d2h4=17.51 GB/s`, `h2d64=19.49 GB/s`, `d2h64=19.10 GB/s`, `saxpy1=23.0 us`, `batch64=17.26 us/k`, `vec64=0.25 ms`, `vec64_bw=821.7 GB/s`.

## Remaining Performance Gap / Next Steps
- Qwen4 runs used `GCL6_NO_UM_DOORBELL=1` due to an unresolved `while (*sem != tag)` spinloop hang on the usermode doorbell fast path (found in `test_uva1.exe`); fixing `um_dirty` / timeout and re-enabling usermode doorbell + async graph batching is the next step toward beating native CUDA (`70.7 tok/s`).
