// SPDX-License-Identifier: GPL-2.0-only
//! Replay a CUDA-GDB 12.4 observation of our pinned SM86 image.
//! Validate the relative PC as well as the instruction and the order of
//! both register reads. This is a CUDA reference, never a GCL completion.
use super::{COUNTS, Result, THREADS, identity, reference_line};

const ENTRY: &str = "CUDA thread hit application kernel entry function breakpoint, ";
const INSTRUCTIONS: [(u64, &str); 4] = [
    (0, "<gcl_transform>: IMAD.MOV.U32 R1, RZ, RZ, c[0x0][0x28]"),
    (112, "<gcl_transform+112>: ULDC.64 UR4, c[0x0][0x118]"),
    (
        128,
        "<gcl_transform+128>: IMAD.WIDE.U32 R2, R4, R5, c[0x0][0x160]",
    ),
    (144, "<gcl_transform+144>: LDG.E R2, [R2.64]"),
];

fn events(log: &str) -> impl Iterator<Item = &str> {
    log.lines().filter(|l| {
        [
            "CUDA thread",
            "words=",
            "=>",
            "UR4",
            "UR5",
            "CUDA_GR",
            "[Inferior",
            "Error:",
            "No registers",
            "Invalid register",
            "Program received signal",
        ]
        .iter()
        .any(|prefix| l.starts_with(prefix))
    })
}

pub(super) fn check(log: &str, pci: &str) -> Result<String> {
    if identity::canonical_pci(pci)? != pci || !log.ends_with('\n') {
        return Err("invalid PCI address or truncated log".into());
    }
    let mut rows = events(log);
    for n in COUNTS {
        let grid = n.div_ceil(THREADS);
        let suffix = format!(" in gcl_transform<<<({grid},1,1),(128,1,1)>>> ()");
        let entry = rows
            .next()
            .and_then(|l| l.strip_prefix(ENTRY))
            .and_then(|l| l.strip_suffix(&suffix))
            .and_then(|l| l.strip_prefix("0x"))
            .and_then(|s| u64::from_str_radix(s, 16).ok())
            .filter(|&v| v != 0 && v.is_multiple_of(16))
            .ok_or_else(|| format!("n={n} invalid kernel entry or launch dimensions"))?;
        if rows.next() != Some(format!("words={n}").as_str()) {
            return Err(format!("missing n={n}"));
        }
        for (off, op) in INSTRUCTIONS {
            let pc = entry.checked_add(off).ok_or("PC overflow")?;
            let row = rows
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if row != format!("=> {pc:#x} {op}") {
                return Err(format!("n={n} unexpected instruction at +{off:#x}"));
            }
            if off == 128 {
                for reg in ["UR4", "UR5"] {
                    if !rows
                        .next()
                        .unwrap_or("")
                        .split_whitespace()
                        .eq([reg, "0x0", "0"])
                    {
                        return Err(format!("n={n} {reg} missing or not zero after ULDC.64"));
                    }
                }
            }
        }
    }
    for n in COUNTS {
        if rows.next() != Some(reference_line(pci, n)?.trim_end()) {
            return Err(format!("n={n} CUDA result missing or different"));
        }
    }
    if !rows
        .next()
        .is_some_and(|s| s.ends_with(" exited normally]"))
        || rows.next().is_some()
    {
        return Err("missing normal exit or unexpected extra observations".into());
    }
    Ok(format!(
        "PASS CUDA-GDB pci={pci} samples={} cb0_offset=0x118 ur4=0 ur5=0",
        COUNTS.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    #[test]
    fn exact_instruction_sequence_and_results_required() {
        let pci = "0000:03:00.0";
        let mut log = String::new();
        for n in COUNTS {
            let grid = n.div_ceil(THREADS);
            writeln!(
                log,
                "{ENTRY}0x00001000 in gcl_transform<<<({grid},1,1),(128,1,1)>>> ()\nwords={n}"
            )
            .unwrap();
            for (off, op) in INSTRUCTIONS {
                writeln!(log, "=> {:#x} {op}", 4096 + off).unwrap();
                if off == 128 {
                    log.push_str("UR4    0x0 0\nUR5    0x0 0\n");
                }
            }
        }
        for n in COUNTS {
            log.push_str(&reference_line(pci, n).unwrap());
        }
        log.push_str("[Inferior 1 (process 42) exited normally]\n");
        assert!(check(&log, pci).is_ok());
        for (from, to) in [
            ("words=128", "words=129"),
            ("0x1070", "0x1080"),
            ("0x118", "0x120"),
            ("UR4    0x0", "UR4    0x1"),
            ("UR5    0x0 0\n", ""),
            ("UR5    0x0", "UR5    0x100"),
            ("UR5    0x0", "UR4    0x0"),
            ("<<<(8", "<<<(7"),
            ("dst_crc32=", "dst_crc32=0"),
            ("exited normally", "exited"),
            ("0x00001000", "0xfffffffffffffff0"),
            ("words=1\n", "words=1\nwords=1\n"),
        ] {
            assert!(check(&log.replacen(from, to, 1), pci).is_err(), "{from}");
        }
        assert!(check(&log, "0000:04:00.0").is_err());
    }
}
