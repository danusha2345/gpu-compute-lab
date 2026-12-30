//! CLI for `gpurustc`:
//!   gpurustc compile <in.rs> -o <out.obj|.o> [--target win64|sysv64] [--device N]
//!   gpurustc verify [--device N]
//!   gpurustc bench [--funcs 4096] [--device N] [--skip-rustc]

use gpurustc::algos;
use gpurustc::jit::JitBuffer;
use gpurustc::{GpuCompiler, TargetAbi};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

fn usage() -> ! {
    eprintln!(
        "gpurustc — GPU-Accelerated Rust-Subset -> Native x86-64 Compiler\n\
         Usage:\n\
           gpurustc compile <in.rs> -o <out.obj|.o> [--target win64|sysv64] [--device N]\n\
           gpurustc verify [--device N]\n\
           gpurustc bench [--funcs 4096] [--device N] [--skip-rustc]"
    );
    std::process::exit(2);
}

fn parse_device(args: &[String]) -> i32 {
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == "--device" {
            return args[i + 1].parse::<i32>().unwrap_or(0);
        }
        i += 1;
    }
    0
}

fn cmd_compile(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        usage();
    }
    let in_path = &args[0];
    let mut out_path: Option<String> = None;
    let mut target = TargetAbi::host_default();
    let mut device = 0i32;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                out_path = args.get(i).cloned();
            }
            "--target" => {
                i += 1;
                let t = args.get(i).ok_or("missing value after --target")?;
                target = TargetAbi::parse(t)?;
            }
            "--device" => {
                i += 1;
                let d = args.get(i).ok_or("missing value after --device")?;
                device = d.parse::<i32>().map_err(|e| format!("bad --device: {e}"))?;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }

    let out_path = out_path.unwrap_or_else(|| match target {
        TargetAbi::Win64 => "out.obj".to_string(),
        TargetAbi::SysV64 => "out.o".to_string(),
    });

    let src = fs::read_to_string(in_path).map_err(|e| format!("failed to read {in_path}: {e}"))?;
    let compiler = GpuCompiler::new(device)?;
    let res = compiler.compile(&src, target)?;
    let obj_bytes = res.to_obj_bytes();
    fs::write(&out_path, &obj_bytes).map_err(|e| format!("failed to write {out_path}: {e}"))?;

    let t = &res.timings;
    println!(
        "[gpurustc] GPU={} target={:?} funcs={} tokens={} folded={} mir={} spills={} .text={}B obj={}B -> {}",
        compiler.device_name(),
        target,
        t.num_funcs,
        t.num_tokens,
        t.num_folded,
        t.total_mir,
        t.total_spills,
        t.total_code_bytes,
        obj_bytes.len(),
        out_path
    );
    println!(
        "  timings ({}): H2D={:.3}ms k_lex={:.3}ms k_parse_mir={:.3}ms k_codegen={:.3}ms D2H={:.3}ms total={:.3}ms",
        if t.uses_cuda_events { "CUDA events" } else { "host sync" },
        t.h2d_ms,
        t.k_lex_ms,
        t.k_parse_mir_ms,
        t.k_codegen_ms,
        t.d2h_ms,
        t.total_ms
    );
    Ok(())
}

fn cmd_verify(args: &[String]) -> Result<(), String> {
    let device = parse_device(args);
    let compiler = GpuCompiler::new(device)?;
    let target = TargetAbi::host_default();
    let out = compiler.compile(algos::VERIFY_SOURCE, target)?;
    let jit = JitBuffer::from_code(&out.text)?;

    println!(
        "[gpurustc verify] GPU={} target={:?} funcs={} tokens={} folded={} mir={} spills={} .text={}B",
        compiler.device_name(),
        target,
        out.timings.num_funcs,
        out.timings.num_tokens,
        out.timings.num_folded,
        out.timings.total_mir,
        out.timings.total_spills,
        out.timings.total_code_bytes
    );

    let off = |name: &str| -> Result<u32, String> {
        out.find_fn(name)
            .map(|f| f.offset)
            .ok_or_else(|| format!("missing compiled fn `{name}`"))
    };

    let mut passed = 0usize;

    // 1. fib_iter
    {
        let o = off("fib_iter")?;
        let cases = [0u64, 1, 2, 5, 10, 20, 40, 60, 93];
        for &n in &cases {
            let got = unsafe { jit.call_u64_1(o, n) };
            let exp = algos::ref_fib_iter(n);
            if got != exp {
                return Err(format!("FAIL fib_iter({n}): got={got} exp={exp}"));
            }
        }
        println!("  [PASS] 1. fib_iter          ({} cases, sample fib(93)={})", cases.len(), algos::ref_fib_iter(93));
        passed += 1;
    }

    // 2. gcd_euclid
    {
        let o = off("gcd_euclid")?;
        let cases = [(0u64, 42), (42, 0), (48, 18), (1071, 462), (9999991, 1234567), (1_000_000_000_000, 3_125_000)];
        for &(a, b) in &cases {
            let got = unsafe { jit.call_u64_2(o, a, b) };
            let exp = algos::ref_gcd_euclid(a, b);
            if got != exp {
                return Err(format!("FAIL gcd_euclid({a},{b}): got={got} exp={exp}"));
            }
        }
        println!("  [PASS] 2. gcd_euclid        ({} cases, sample gcd(1071,462)={})", cases.len(), algos::ref_gcd_euclid(1071, 462));
        passed += 1;
    }

    // 3. collatz_steps
    {
        let o = off("collatz_steps")?;
        let cases = [1u64, 2, 3, 6, 19, 27, 871, 6171, 77031];
        for &n in &cases {
            let got = unsafe { jit.call_u64_1(o, n) };
            let exp = algos::ref_collatz_steps(n);
            if got != exp {
                return Err(format!("FAIL collatz_steps({n}): got={got} exp={exp}"));
            }
        }
        println!("  [PASS] 3. collatz_steps     ({} cases, sample collatz(27)={})", cases.len(), algos::ref_collatz_steps(27));
        passed += 1;
    }

    // 4. fnv1a_step
    {
        let o = off("fnv1a_step")?;
        let cases = [
            (0xcbf29ce484222325u64, 0u64),
            (0xcbf29ce484222325, 0x0123456789abcdef),
            (0x123456789abcdef0, 0xdeadbeefcafebabe),
            (0, u64::MAX),
        ];
        for &(h, x) in &cases {
            let got = unsafe { jit.call_u64_2(o, h, x) };
            let exp = algos::ref_fnv1a_step(h, x);
            if got != exp {
                return Err(format!("FAIL fnv1a_step({h:#x},{x:#x}): got={got:#x} exp={exp:#x}"));
            }
        }
        println!("  [PASS] 4. fnv1a_step        ({} cases, sample={:#018x})", cases.len(), algos::ref_fnv1a_step(0xcbf29ce484222325, 0x0123456789abcdef));
        passed += 1;
    }

    // 5. xorshift64_rounds
    {
        let o = off("xorshift64_rounds")?;
        let cases = [(1u64, 1), (1, 10), (42, 17), (0xdeadbeef, 100), (0x9e3779b97f4a7c15, 256)];
        for &(seed, r) in &cases {
            let got = unsafe { jit.call_u64_2(o, seed, r) };
            let exp = algos::ref_xorshift64_rounds(seed, r);
            if got != exp {
                return Err(format!("FAIL xorshift64_rounds({seed:#x},{r}): got={got:#x} exp={exp:#x}"));
            }
        }
        println!("  [PASS] 5. xorshift64_rounds ({} cases, sample={:#018x})", cases.len(), algos::ref_xorshift64_rounds(42, 17));
        passed += 1;
    }

    // 6. is_prime
    {
        let o = off("is_prime")?;
        let cases = [0u64, 1, 2, 3, 4, 5, 9, 15, 17, 25, 97, 100, 104729, 104727, 1_000_003];
        for &n in &cases {
            let got = unsafe { jit.call_u64_1(o, n) };
            let exp = algos::ref_is_prime(n);
            if got != exp {
                return Err(format!("FAIL is_prime({n}): got={got} exp={exp}"));
            }
        }
        println!("  [PASS] 6. is_prime          ({} cases, sample is_prime(104729)={})", cases.len(), algos::ref_is_prime(104729));
        passed += 1;
    }

    // 7. int_sqrt
    {
        let o = off("int_sqrt")?;
        let cases = [0u64, 1, 2, 3, 4, 8, 9, 15, 16, 17, 1_000_000, 1_000_000_000_000, 0x1_0000_0000_0000, u64::MAX];
        for &n in &cases {
            let got = unsafe { jit.call_u64_1(o, n) };
            let exp = algos::ref_int_sqrt(n);
            if got != exp {
                return Err(format!("FAIL int_sqrt({n}): got={got} exp={exp}"));
            }
        }
        println!("  [PASS] 7. int_sqrt          ({} cases, sample sqrt(u64::MAX)={})", cases.len(), algos::ref_int_sqrt(u64::MAX));
        passed += 1;
    }

    println!("[gpurustc verify] {passed}/7 algorithms bit-exact PASS!");
    Ok(())
}

fn time_rustc(rs_path: &PathBuf, out_path: &PathBuf, opt_flag: &str) -> Result<f64, String> {
    let t0 = Instant::now();
    let status = Command::new("rustc")
        .arg("--crate-type")
        .arg("lib")
        .arg("-C")
        .arg(opt_flag)
        .arg("-A")
        .arg("warnings")
        .arg(rs_path)
        .arg("-o")
        .arg(out_path)
        .status()
        .map_err(|e| format!("failed to run rustc: {e}"))?;
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    if !status.success() {
        return Err(format!("rustc failed with {status}"));
    }
    Ok(ms)
}

fn cmd_bench(args: &[String]) -> Result<(), String> {
    let mut num_funcs = 4096usize;
    let mut device = 0i32;
    let mut skip_rustc = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--funcs" => {
                i += 1;
                num_funcs = args
                    .get(i)
                    .ok_or("missing value after --funcs")?
                    .parse::<usize>()
                    .map_err(|e| format!("bad --funcs: {e}"))?;
            }
            "--device" => {
                i += 1;
                device = args
                    .get(i)
                    .ok_or("missing value after --device")?
                    .parse::<i32>()
                    .map_err(|e| format!("bad --device: {e}"))?;
            }
            "--skip-rustc" => skip_rustc = true,
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }

    let (source, lines) = algos::generate_bench_source(num_funcs);
    let compiler = GpuCompiler::new(device)?;
    let target = TargetAbi::host_default();

    // Warmup GPU module/allocator once
    let _ = compiler.compile(algos::VERIFY_SOURCE, target)?;

    // Measured run on full generated source
    let res = compiler.compile(&source, target)?;
    let t = &res.timings;
    let gpu_only_ms = t.k_lex_ms + t.k_parse_mir_ms + t.k_codegen_ms;
    let loc_per_sec_total = (lines as f64) / (t.total_ms / 1000.0);
    let loc_per_sec_gpu = (lines as f64) / (gpu_only_ms / 1000.0);

    // JIT-verify sampled functions across all 4 templates
    let jit = JitBuffer::from_code(&res.text)?;
    let sample_step = (num_funcs / 32).max(1);
    let mut checked = 0usize;
    let mut idx = 0usize;
    while idx < num_funcs {
        let name = format!("bench_fn_{idx}");
        let f = res
            .find_fn(&name)
            .ok_or_else(|| format!("missing `{name}` in bench output"))?;
        let a = 0x1234_5678u64.wrapping_add(idx as u64 * 97);
        let b = 0x0000_abcd_ef01u64.wrapping_add(idx as u64 * 131);
        let got = unsafe { jit.call_u64_2(f.offset, a, b) };
        let exp = algos::ref_bench_fn(idx, a, b);
        if got != exp {
            return Err(format!("FAIL bench_fn_{idx}({a:#x},{b:#x}): got={got:#x} exp={exp:#x}"));
        }
        checked += 1;
        idx += sample_step;
    }

    println!(
        "[gpurustc bench] GPU={} target={:?} funcs={} lines={} bytes={} tokens={}",
        compiler.device_name(),
        target,
        t.num_funcs,
        lines,
        source.len(),
        t.num_tokens
    );
    println!(
        "  const_folded={} total_mir={} spills={} .text={}B sampled_jit_verified={}/{} PASS",
        t.num_folded, t.total_mir, t.total_spills, t.total_code_bytes, checked, checked
    );
    println!(
        "  GPU breakdown ({}):\n\
         \x20   H2D        : {:8.3} ms\n\
         \x20   k_lex      : {:8.3} ms\n\
         \x20   k_parse_mir: {:8.3} ms\n\
         \x20   k_codegen  : {:8.3} ms\n\
         \x20   GPU-only   : {:8.3} ms  ({:.0} LOC/s)\n\
         \x20   D2H        : {:8.3} ms\n\
         \x20   TOTAL e2e  : {:8.3} ms  ({:.0} LOC/s)",
        if t.uses_cuda_events { "CUDA events" } else { "host sync" },
        t.h2d_ms,
        t.k_lex_ms,
        t.k_parse_mir_ms,
        t.k_codegen_ms,
        gpu_only_ms,
        loc_per_sec_gpu,
        t.d2h_ms,
        t.total_ms,
        loc_per_sec_total
    );

    if !skip_rustc {
        let tmp_dir = std::env::temp_dir();
        let rs_path = tmp_dir.join("gpurustc_bench_src.rs");
        let rlib0 = tmp_dir.join("gpurustc_bench_o0.rlib");
        let rlibo = tmp_dir.join("gpurustc_bench_o3.rlib");
        fs::write(&rs_path, &source).map_err(|e| format!("write tmp rs: {e}"))?;

        let o0_ms = time_rustc(&rs_path, &rlib0, "opt-level=0")?;
        let oo_ms = time_rustc(&rs_path, &rlibo, "opt-level=3")?;

        let _ = fs::remove_file(&rs_path);
        let _ = fs::remove_file(&rlib0);
        let _ = fs::remove_file(&rlibo);

        println!(
            "  CPU rustc comparison (same {lines} LOC source):\n\
             \x20   rustc opt-level=0 : {:8.1} ms  ({:.0} LOC/s)  -> gpurustc e2e {:.1}x faster (GPU-only {:.1}x)\n\
             \x20   rustc opt-level=3 : {:8.1} ms  ({:.0} LOC/s)  -> gpurustc e2e {:.1}x faster (GPU-only {:.1}x)",
            o0_ms,
            (lines as f64) / (o0_ms / 1000.0),
            o0_ms / t.total_ms,
            o0_ms / gpu_only_ms,
            oo_ms,
            (lines as f64) / (oo_ms / 1000.0),
            oo_ms / t.total_ms,
            oo_ms / gpu_only_ms,
        );
    }

    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let res = match args[0].as_str() {
        "compile" => cmd_compile(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        "bench" => cmd_bench(&args[1..]),
        _ => usage(),
    };
    if let Err(e) = res {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}
