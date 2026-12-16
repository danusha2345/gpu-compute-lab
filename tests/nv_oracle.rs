//! Host-only checks. No GPU or vendor checkout needed for the boundary tests.
#[path = "../kernel/gpfifo.rs"]
mod gpfifo;

use gpfifo::encode;

#[test]
fn excludes_empty_or_unaligned_ranges() {
    assert_eq!(encode(0, 0, false), None);
    for offset in 1..4 {
        assert_eq!(encode(u64::from(offset), 4, false), None);
        assert_eq!(encode(0, 4 + offset, true), None);
    }
}

#[test]
fn checks_every_byte_of_the_pushbuffer() {
    let end = 1u64 << 40;
    let max_bytes = (1u32 << 23) - 4;
    assert!(encode(end - 4, 4, false).is_some());
    assert!(encode(end - u64::from(max_bytes), max_bytes, true).is_some());
    for (address, bytes) in [(end - 4, 8), (end, 4), (u64::MAX - 3, 4), (0, 1 << 23)] {
        assert_eq!(encode(address, bytes, false), None);
    }
}

#[test]
fn address_wait_and_length_are_independent() {
    let address = 0xab_7654_3210;
    let entry = encode(address, 12, false).unwrap();
    assert_eq!(
        entry.to_le_bytes(),
        [0x10, 0x32, 0x54, 0x76, 0xab, 0x0c, 0, 0]
    );
    assert_eq!(entry ^ encode(address, 12, true).unwrap(), 1 << 63);
    let longest = encode(0, (1 << 23) - 4, true).unwrap();
    assert_eq!(longest, 0xffff_fc00_0000_0000);
}

#[test]
#[ignore = "requires the pinned Git checkout at references/nvdriver"]
fn unprivileged_gpfifo_matches_pinned_nvdriver_vectors() {
    use std::collections::BTreeSet;
    use std::process::Command;

    const REV: &str = "3222e0c6abdaee895f7df4b52284884eafa74a8d";
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/references/nvdriver"))
            .args(args)
            .output()
            .expect("git and references/nvdriver are required");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(git(&["rev-parse", "HEAD"]).trim(), REV);
    // Read the committed blob directly. Do not compile or execute vendor files.
    let blob = git(&[
        "cat-file",
        "blob",
        &format!("{REV}:tests/oracles/gpfifo-vectors.rs"),
    ]);
    let mut lines = blob.lines();
    assert_eq!(lines.next(), Some("["));
    assert_eq!(lines.next_back(), Some("]"));
    let mut counts = [0usize; 3];
    let mut matched = BTreeSet::new();
    let hex = |s: &str| u64::from_str_radix(s.strip_prefix("0x").unwrap(), 16).unwrap();
    for line in lines {
        let row = line.strip_prefix('(').unwrap().strip_suffix("),").unwrap();
        let mut fields = row.split(',');
        let format = fields.next().unwrap().parse::<usize>().unwrap();
        let addr = hex(fields.next().unwrap());
        let bytes = fields.next().unwrap().parse::<u32>().unwrap();
        let wait = fields.next().unwrap().parse::<bool>().unwrap();
        let expected = hex(fields.next().unwrap());
        assert!(fields.next().is_none());
        counts[format] += 1;
        // The reference's gpfifo_oracle.rs assigns tag 1 to this layout.
        // Maxwell kernel (0) and segmented Hopper (2) are different formats.
        if format == 1 {
            assert!(matched.insert((addr, bytes, wait)), "duplicate {line}");
            assert_eq!(encode(addr, bytes, wait), Some(expected), "{line}");
        }
    }
    assert_eq!(counts, [40, 40, 40]);
    assert_eq!(matched.len(), 40);
    println!("40 unique user GPFIFO encodings verified against nvdriver {REV}");
}
