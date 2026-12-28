use gpu_compute_lab::{
    ComputeQueue,
    cuda::{self, Mode},
    input, opencl, reference, validate,
};
use std::process::ExitCode;
use std::time::Instant;

const USAGE: &str = "usage: gcl list | gcl driver <status|plan-bind|plan-restore> | gcl intel-virt <list|selftest> | gcl amd-virt <list|selftest> | gcl bench [<all|cuda|opencl|vulkan|intel-virt|amd-virt> [index] [words] [steps] [repeats]] | gcl check <cuda|opencl|intel-virt|amd-virt> <index> | gcl compare <cuda-index> [words steps pairs] | gcl <vmm|compute-vmm|timeline|crossing> <cuda-index>";

fn list() -> Result<(), String> {
    let mut any = false;
    for (kind, result) in [
        ("cuda", cuda::devices()),
        ("opencl", opencl::devices()),
        ("vulkan", gpu_compute_lab::vulkan::devices()),
    ] {
        match result {
            Ok(devices) => {
                for (i, desc) in devices.iter().enumerate() {
                    println!("{kind} {i}: {desc}");
                    any = true;
                }
            }
            Err(e) => eprintln!("{kind} unavailable: {e}"),
        }
    }
    if !any {
        return Err("no devices enumerated".into());
    }
    Ok(())
}

fn check(backend: &str, index: usize) -> Result<(), String> {
    let mut runs = 0;
    let mut verified = 0;
    for n in [1, 255, 256, 257, 65_537] {
        let mut q: Box<dyn ComputeQueue> = match backend {
            "cuda" => {
                let queue = cuda::Queue::new(index, n, Mode::Direct)?;
                if runs == 0 {
                    println!("{}", queue.adapter);
                }
                Box::new(queue)
            }
            "opencl" => Box::new(opencl::Queue::new(index, n)?),
            "intel-virt" => {
                let queue = gpu_compute_lab::intel::IntelVirtualQueue::new(index, n)?;
                if runs == 0 {
                    println!("{}", queue.adapter());
                }
                Box::new(queue)
            }
            "amd-virt" => {
                let queue = gpu_compute_lab::amd::AmdVirtualQueue::new(index, n)?;
                if runs == 0 {
                    println!("{}", queue.adapter());
                }
                Box::new(queue)
            }
            _ => return Err(USAGE.into()),
        };
        // Non-power-of-two inputs and re-use after rejected submissions.
        if q.execute(&mut [], 1).is_ok() || q.execute(&mut vec![0; n], 0).is_ok() {
            return Err("accepted invalid command".into());
        }
        for k in [1, 7, 33] {
            let mut data = input(n, k * 53);
            let mut expected = data.clone();
            reference(&mut expected, k);
            q.execute(&mut data, k)?;
            validate(&data, &expected)?;
            runs += 1;
            verified += n;
        }
    }
    println!("PASS backend={backend} index={index} runs={runs} words_checked={verified}");
    Ok(())
}

fn compare(index: usize, n: usize, k: u32, pairs: u32) -> Result<(), String> {
    if !(1..=100).contains(&pairs)
        || !(1..=4096).contains(&k)
        || !(1..=16_777_216).contains(&n)
        || (n as u64) * (k as u64) > 268_435_456
    {
        return Err(
            "expected 1..100 pairs, 1..4096 steps, 1..16777216 words, <= 2^28 updates per batch"
                .into(),
        );
    }
    let init = Instant::now();
    let mut q = cuda::Queue::new(index, n, Mode::Direct)?;
    eprintln!(
        "{} words={n} steps={k} init_us={}",
        q.adapter,
        init.elapsed().as_micros()
    );
    println!("pair,order,mode,words,steps,wall_us,device_us,verified_words");
    // First pass covers graph construction. Only subsequent pairs are timed for comparison.
    for pair in 0..=pairs {
        let original = input(n, 0xa5921234 ^ pair);
        let mut expected = original.clone();
        reference(&mut expected, k);
        let mut modes = [Mode::Direct, Mode::Graph];
        if pair != 0 && pair % 2 == 0 {
            modes.reverse();
        }
        for (order, mode) in modes.into_iter().enumerate() {
            let mut data = original.clone();
            q.set_mode(mode);
            let t = Instant::now();
            q.execute(&mut data, k)?;
            let wall = t.elapsed().as_secs_f64() * 1e6;
            let device = q.device_ms().ok_or("no CUDA timing")? * 1000.0;
            validate(&data, &expected)?;
            println!("{pair},{order},{mode:?},{n},{k},{wall:.3},{device:.3},{n}");
        }
    }
    // Exercise invalidation of the cached executable and capture again.
    let mut data = input(n, 0);
    let mut expected = data.clone();
    let other = if k == 1 { 2 } else { 1 };
    q.set_mode(Mode::Graph);
    q.execute(&mut data, other)?;
    reference(&mut expected, other);
    validate(&data, &expected)?;
    eprintln!("PASS pairs={pairs} warmup=0 recapture_steps={other}");
    Ok(())
}

fn number<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("invalid number: {s}"))
}

fn tune(addresses: &[String]) -> Result<(), String> {
    use gpu_compute_lab::scheduler::{self, Pool, diagnostic};
    let specs: Vec<_> = addresses
        .iter()
        .map(|pci| format!("vulkan@{pci}"))
        .collect();
    let (pool, reports) = Pool::tuned_vulkan(scheduler::select(&specs)?)?;
    for (i, r) in reports.iter().enumerate() {
        println!(
            "worker={i} {} table_words={} calibration_words={} medians_ns={:?} selected={}",
            r.device, r.table_words, r.tuning.checked_words, r.tuning.medians_ns, r.tuning.selected
        );
    }
    diagnostic::verify(pool)?.print("tune");
    Ok(())
}

fn multi(specs: &[String]) -> Result<(), String> {
    use gpu_compute_lab::scheduler::{self, Pool, diagnostic};
    let pool = Pool::new(scheduler::select(specs)?, diagnostic::WORDS)?;
    diagnostic::verify(pool)?.print("multi");
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [cmd, specs @ ..] if cmd == "multi" => multi(specs),
        [cmd, addresses @ ..] if cmd == "tune" => tune(addresses),
        [cmd, pci] | [cmd, pci, _] if cmd == "universal" => {
            use gpu_compute_lab::driver::{Adapter, Backend};
            let preference = match args.get(2).map(String::as_str) {
                None | Some("auto") => None,
                Some("cuda") => Some(Backend::Cuda),
                Some("opencl") => Some(Backend::OpenCl),
                Some("vulkan") => Some(Backend::Vulkan),
                _ => return Err(USAGE.into()),
            };
            let device = Adapter::select(pci, preference)?;
            println!("PASS universal {}", device.smoke()?);
            Ok(())
        }
        [cmd, pci]
            if matches!(
                cmd.as_str(),
                "nouveau-probe" | "nouveau-copy" | "nouveau-stress" | "amd-probe" | "amd-copy"
            ) =>
        {
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            {
                let report = if cmd.starts_with("amd-") {
                    gpu_compute_lab::amdgpu::run(pci, cmd == "amd-copy")?
                } else if cmd == "nouveau-stress" {
                    gpu_compute_lab::nouveau::stress(pci)?
                } else {
                    gpu_compute_lab::nouveau::run(pci, cmd == "nouveau-copy")?
                };
                println!("PASS {cmd} {report}");
                Ok(())
            }
            #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
            Err(format!(
                "{cmd} {pci} requires native x86_64 Linux and the matching DRM render node"
            ))
        }
        #[cfg(target_os = "linux")]
        [cmd, addresses @ ..] if cmd == "pci" => {
            for card in gpu_compute_lab::pci::discover(addresses)? {
                println!("{card}");
            }
            Ok(())
        }
        [cmd] if cmd == "list" => list(),
        [cmd, rest @ ..] if cmd == "driver" => gpu_compute_lab::driver_cli::run_cli(rest),
        [cmd, rest @ ..] if cmd == "bench" => gpu_compute_lab::bench::run_cli(rest),
        [cmd, sub] if cmd == "intel-virt" && sub == "list" => {
            for (i, desc) in gpu_compute_lab::intel::virtual_devices().iter().enumerate() {
                println!("intel-virt {i}: {desc}");
            }
            Ok(())
        }
        [cmd, sub] if cmd == "intel-virt" && sub == "selftest" => {
            let devs = gpu_compute_lab::intel::virtual_devices();
            if devs.is_empty() {
                return Err("no virtual Intel devices enumerated".into());
            }
            for (i, desc) in devs.iter().enumerate() {
                let mut q = gpu_compute_lab::intel::IntelVirtualQueue::new(i, 4096)?;
                let mut data = input(257, 0x55aa ^ (i as u32));
                let mut expected = data.clone();
                reference(&mut expected, 11);
                q.execute(&mut data, 11)?;
                validate(&data, &expected)?;
                let st = q.stats();
                println!(
                    "PASS intel-virt {i}: {desc} (walkers={}, bcs_copies={}, h2g={}, g2h={}, ppgtt_walks={})",
                    st.ccs_walkers_executed,
                    st.bcs_copies_executed,
                    st.h2g_messages,
                    st.g2h_responses,
                    st.ppgtt_translations
                );
            }
            Ok(())
        }
        [cmd, sub] if cmd == "amd-virt" && sub == "list" => {
            for (i, desc) in gpu_compute_lab::amd::virtual_devices().iter().enumerate() {
                println!("amd-virt {i}: {desc}");
            }
            Ok(())
        }
        [cmd, sub] if cmd == "amd-virt" && sub == "selftest" => {
            let devs = gpu_compute_lab::amd::virtual_devices();
            if devs.is_empty() {
                return Err("no virtual AMD devices enumerated".into());
            }
            for (i, desc) in devs.iter().enumerate() {
                let mut q = gpu_compute_lab::amd::AmdVirtualQueue::new(i, 4096)?;
                let mut data = input(257, 0x55aa ^ (i as u32));
                let mut expected = data.clone();
                reference(&mut expected, 11);
                q.execute(&mut data, 11)?;
                validate(&data, &expected)?;
                let st = q.stats();
                println!(
                    "PASS amd-virt {i}: {desc} (aql_dispatches={}, sdma_copies={}, gpuvm_walks={})",
                    st.aql_dispatches,
                    st.sdma_copies,
                    st.gpuvm_walks
                );
            }
            Ok(())
        }
        [cmd, i] if cmd == "crossing" => {
            let report = cuda::vmm::crossing_check(number(i)?)?;
            println!("PASS crossing {report}");
            Ok(())
        }
        [cmd, i] if cmd == "timeline" => {
            let report = cuda::timeline::exercise(number(i)?)?;
            println!("PASS timeline {report}");
            Ok(())
        }
        [cmd, i] if cmd == "compute-vmm" => {
            let report = cuda::vmm::compute_check(number(i)?)?;
            println!("PASS compute-vmm {report}");
            Ok(())
        }
        [cmd, i] if cmd == "vmm" => {
            let report = cuda::vmm::exercise(number(i)?)?;
            println!("PASS vmm {report}");
            Ok(())
        }
        [cmd, backend, i] if cmd == "check" => check(backend, number(i)?),
        [cmd, i] if cmd == "compare" => compare(number(i)?, 65537, 64, 10),
        [cmd, i, n, k, pairs] if cmd == "compare" => {
            compare(number(i)?, number(n)?, number(k)?, number(pairs)?)
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ERROR: {e}");
            if e == USAGE {
                #[cfg(target_os = "linux")]
                eprintln!("gcl pci [pci-address ...]");
                eprintln!("gcl universal <pci-address> [auto|opencl|cuda|vulkan]");
                eprintln!("gcl multi [auto@|opencl@|cuda@|vulkan@]<pci-address> ...");
                eprintln!("gcl tune <pci-address> ... (Vulkan)");
                eprintln!(
                    "Linux x86_64: gcl <nouveau-probe|nouveau-copy|nouveau-stress|amd-probe|amd-copy> <pci-address>"
                );
            }
            ExitCode::FAILURE
        }
    }
}
