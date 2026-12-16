//! Offline verification only. Never open a GPU or copy private records to stdout.
#[path = "support/routes.rs"]
mod routes;

use std::{ffi::OsStr, fs::File, io::Read};

fn read(path: &OsStr) -> Result<String, &'static str> {
    const LIMIT: u64 = 1024 * 1024;
    let mut text = String::new();
    File::open(path)
        .map_err(|_| "cannot open report")?
        .take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|_| "invalid UTF-8 report")?;
    if text.len() as u64 > LIMIT {
        return Err("oversized report");
    }
    Ok(text)
}

fn main() -> Result<(), &'static str> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (strict, probe, exchange) = match args.as_slice() {
        [a, b] if a != "--strict" => (false, a, b),
        [flag, a, b] if flag == "--strict" => (true, a, b),
        _ => {
            return Err(
                "usage: route_report [--strict] <peer_probe.stdout> <host_exchange.stdout>",
            );
        }
    };
    println!(
        "{}",
        routes::report(&read(probe)?, &read(exchange)?, strict)?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::routes::report;
    use std::fmt::Write;

    const A: &str = "0000:01:00.0";
    const B: &str = "0000:21:00.0";
    const X: &str = "11111111111111111111111111111111";
    const Y: &str = "22222222222222222222222222222222";

    fn logs(raw: bool) -> (String, String) {
        let mut p = format!(
            "peer_probe a={A} b={B} contexts=0 logical_devices=0 peer_enable=0 transfer=NOT_RUN\n"
        );
        let mut e = format!(
            "host_exchange a={A} b={B} peer_enable=0 direct=NOT_RUN host=PORTABLE_PINNED p95=nearest_rank clocks=host cpu_scope=calling_thread cpu_zero=below_resolution\n"
        );
        for log in [&mut p, &mut e] {
            if raw {
                writeln!(log,"HOST node=\"private machine\" os=windows arch=x86_64 topology=UNKNOWN display_driver=UNKNOWN").unwrap();
                writeln!(log, "CUDA pci={A} uuid={X} driver_api=13010").unwrap();
                writeln!(log, "CUDA pci={B} uuid={Y} driver_api=13010").unwrap();
            }
            for (a, b, cap) in [(A, B, "UNSUPPORTED"), (B, A, "SUPPORTED")] {
                writeln!(log,"CUDA device={a} peer={b} can_access_peer={cap} initiator={a} owner={b} read_flow={b}->{a} write_flow={a}->{b} read=UNKNOWN write=UNKNOWN copy=UNKNOWN signal=UNKNOWN direct=NOT_RUN").unwrap();
            }
        }
        if raw {
            writeln!(p, "VULKAN group=0 pci={B} uuid={Y} name=\"private name\"").unwrap();
            writeln!(p, "VULKAN group=1 pci={A} uuid={X} name=\"private name\"").unwrap();
        }
        writeln!(p, "VULKAN same_group=false peer_memory=UNKNOWN").unwrap();
        for receiver in [B, A] {
            writeln!(e,"PASS corruption receiver={receiver} flipped_bits=1 gpu_mismatches=1 cpu_mismatches=1").unwrap();
        }
        let times = format!("[{}120,130]", "100,".repeat(19));
        let down = format!("[{}40]", "40,".repeat(20));
        let up = format!("[{}80,90]", "60,".repeat(19));
        let cpu = format!("[{}7]", "0,".repeat(20));
        for bytes in [4096u64, 65536, 1048576, 16777216, 67108864] {
            for (i, j) in [(A, B), (B, A), ("", "")] {
                let (mode, traffic, parts) = if i.is_empty() {
                    (
                        "INDEPENDENT GPUs=2 work=generate_per_gpu".to_owned(),
                        0,
                        String::new(),
                    )
                } else {
                    (
                        format!("PINNED_HOST src={i} dst={j}"),
                        bytes * 42,
                        format!(
                            " d2h_ns={down} switch_h2d_ns={up} payload_GBs={:.5}",
                            bytes as f64 / 100.0
                        ),
                    )
                };
                writeln!(e,"PASS host_exchange route={mode} bytes={bytes} warmup=1 samples=21 timed_copy_bytes={traffic} median_ns=100 p95_ns=120 cpu_clock=GetThreadTimes thread_cpu_ns=7 cpu_zero_samples=20 samples_ns={times} cpu_ns={cpu}{parts} thread_cycles=3712 gpu_check=PASS cpu_check=PASS guards=PASS").unwrap();
            }
        }
        writeln!(
            e,
            "PASS host_exchange complete directions=2 sizes=5 corruption_rejected=2 direct=NOT_RUN"
        )
        .unwrap();
        (p, e)
    }

    #[test]
    fn raw_identity_is_checked_then_discarded() {
        let (probe, exchange) = logs(true);
        let text = report(&probe, &exchange, true).unwrap();
        assert_eq!(text.lines().count(), 18);
        for private in [X, Y, "private", "uuid", "node="] {
            assert!(!text.contains(private));
        }
        for (key, n) in [
            ("INDEPENDENT", 5),
            ("PINNED_HOST", 10),
            ("DIRECT", 2),
            ("NOT_RUN", 2),
            ("CUDA_UNSUPPORTED", 1),
            ("NOT_MEASURED", 1),
        ] {
            assert_eq!(text.matches(key).count(), n);
        }
        assert!(text.contains("\"identity\":\"verified\""));
        let linux = |s: &str| {
            s.replace("os=windows", "os=linux")
                .replace("GetThreadTimes", "CLOCK_THREAD_CPUTIME_ID")
                .replace(" thread_cycles=3712", "")
        };
        assert!(report(&linux(&probe), &linux(&exchange), true).is_ok());
    }

    #[test]
    fn redacted_console_capture_requires_matching_probe() {
        let (p, e) = logs(false);
        let combined = format!("\u{feff}{p}{e}").replace('\n', "\r\n");
        let output = report(&p, &combined, false).unwrap();
        assert!(output.contains("\"identity\":\"pci_only\""));
        assert!(report(&p, &combined, true).is_err());
        assert!(report(&p, &combined.replacen("UNSUPPORTED", "SUPPORTED", 1), false).is_err());
        let unknown = |t: &str| t.replacen("UNSUPPORTED", "UNKNOWN status=100 result=-1", 1);
        assert!(
            report(&unknown(&p), &unknown(&e), false)
                .unwrap()
                .contains("CUDA_UNKNOWN")
        );
    }

    #[test]
    fn rejects_wrong_target_roles_mixed_reports_and_unproven_direct_path() {
        let (p, e) = logs(true);
        for (old, new) in [
            ("private machine", "other machine"),
            (X, Y),
            (Y, "33333333333333333333333333333333"),
            ("driver_api=13010", "driver_api=13020"),
            ("UNSUPPORTED", "SUPPORTED"),
            ("direct=NOT_RUN", "direct=PASS"),
            ("owner=0000:21", "owner=0000:01"),
            ("receiver=0000:21", "receiver=0000:01"),
            ("flipped_bits=1", "flipped_bits=0"),
            ("src=0000:01", "src=0000:21"),
            ("dst=0000:21", "dst=0000:01"),
            ("read_flow=0000:21", "read_flow=0000:01"),
            ("peer_enable=0", "peer_enable=1"),
        ] {
            assert!(
                report(&p, &e.replacen(old, new, 1), false).is_err(),
                "{old}"
            );
        }
        assert!(report(&p.replace("same_group=false", "same_group=true"), &e, true).is_err());
        assert!(report(&p, &logs(false).1, false).is_err());
        assert!(report(&p, &format!("{e}{e}"), true).is_err());
    }

    #[test]
    fn rechecks_all_measurements_and_rejects_missing_or_duplicate_rows() {
        let (p, e) = logs(false);
        for (old, new) in [
            ("samples=21", "samples=20"),
            ("bytes=4096", "bytes=4100"),
            ("cpu_clock=GetThreadTimes", "cpu_clock=other"),
            ("cpu_ns=[0,", "cpu_ns=[1,"),
            ("thread_cpu_ns=7", "thread_cpu_ns=6"),
            ("cpu_zero_samples=20", "cpu_zero_samples=19"),
            ("median_ns=100", "median_ns=120"),
            ("p95_ns=120", "p95_ns=130"),
            ("samples_ns=[100,", "samples_ns=[0,"),
            ("d2h_ns=[40,", "d2h_ns=[41,"),
            ("switch_h2d_ns=[60,", "switch_h2d_ns=[18446744073709551615,"),
            ("payload_GBs=40.96000", "payload_GBs=90.00000"),
            ("warmup=1", "warmup=1 warmup=1"),
            ("timed_copy_bytes=172032", "timed_copy_bytes=0"),
            ("timed_copy_bytes=0", "timed_copy_bytes=2"),
            ("gpu_check=PASS", "gpu_check=FAIL"),
            ("guards=PASS", "guards=FAIL"),
            ("corruption_rejected=2", "corruption_rejected=1"),
        ] {
            assert!(
                report(&p, &e.replacen(old, new, 1), false).is_err(),
                "{old}"
            );
        }
        let line = e.lines().find(|s| s.contains("route=INDEPENDENT")).unwrap();
        assert!(report(&p, &e.replacen(line, "", 1), false).is_err());
        assert!(report(&p, &e.replacen(line, &format!("{line}\n{line}"), 1), false).is_err());
    }
}
