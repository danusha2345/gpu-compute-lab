#[path = "../kernel/nv_mmu.rs"]
mod nv_mmu;

use nv_mmu::{Access::*, Aperture::*, PAGE, decode_pde, decode_pte, path, pde, pte};

#[test]
fn dual_pde_uses_odd_qword_on_every_4k_walk() {
    assert_eq!(path(0), Some([0, 0, 0, 1, 0]));
    assert_eq!(path(PAGE - 1), path(0));
    assert_eq!(path(PAGE), Some([0, 0, 0, 1, 1]));
    assert_eq!(path((1 << 21) - 1), Some([0, 0, 0, 1, 511]));
    assert_eq!(path(1 << 21), Some([0, 0, 0, 3, 0]));
    assert_eq!(path(1 << 29), Some([0, 0, 1, 1, 0]));
    assert_eq!(path(1 << 38), Some([0, 1, 0, 1, 0]));
    assert_eq!(path(1 << 47), Some([1, 0, 0, 1, 0]));
    assert_eq!(path((1 << 49) - 1), Some([3, 511, 511, 511, 511]));
    assert_eq!(path(1 << 49), None);
    assert_eq!(path(u64::MAX), None);
}

#[test]
fn physical_addresses_have_aperture_specific_limits() {
    for (ap, table_bits, leaf_bits) in [(Vram, 37, 47), (Sys, 58, 58)] {
        for pa in [0, PAGE, (1 << table_bits) - PAGE] {
            assert_eq!(decode_pde(pde(pa, ap).unwrap()), Some((pa, ap)));
        }
        for pa in [0, PAGE, (1 << 37) - PAGE, 1 << 37, (1 << leaf_bits) - PAGE] {
            for access in [ReadOnly, ReadWrite, Atomic] {
                for cached in [false, true] {
                    let raw = pte(pa, ap, access, cached).unwrap();
                    assert_eq!(decode_pte(raw), Some((pa, ap, access, cached)));
                }
            }
        }
        for bad in [1, PAGE - 1, PAGE + 1, u64::MAX - (PAGE - 1)] {
            assert_eq!(pde(bad, ap), None);
            assert_eq!(pte(bad, ap, ReadOnly, true), None);
        }
        assert_eq!(pde(1 << table_bits, ap), None);
        assert_eq!(pte(1 << leaf_bits, ap, Atomic, false), None);
    }
}

#[test]
fn rejects_flags_outside_the_supported_subset() {
    let leaf = pte(PAGE, Vram, Atomic, true).unwrap();
    assert_eq!(leaf, 0x0600_0000_0000_0101);
    for bit in [0, 1, 4, 5, 6, 33, 34, 35, 46, 53, 54, 55, 56, 63] {
        assert_eq!(decode_pte(leaf ^ (1 << bit)), None, "PTE bit {bit}");
    }
    let directory = pde(PAGE, Vram).unwrap();
    assert_eq!(directory, 0x10a);
    for bit in [0, 1, 2, 3, 4, 5, 6, 7, 33, 53, 54, 63] {
        assert_eq!(decode_pde(directory ^ (1 << bit)), None, "PDE bit {bit}");
    }
    assert_eq!(decode_pte(0), None);
    assert_eq!(decode_pde(0), None);
    assert_eq!(decode_pde(leaf), None);
    assert_eq!(decode_pte(directory), None);
}

// Read, but never compile, the reference's C-generated data at the pinned commit.
fn oracle<const N: usize>(name: &str) -> Vec<[u64; N]> {
    const REV: &str = "3222e0c6abdaee895f7df4b52284884eafa74a8d";
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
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
    let file = git(&[
        "cat-file",
        "blob",
        &format!("{REV}:src/nvidia/src/mmu/{name}.rs"),
    ]);
    file.lines()
        .filter(|line| line.starts_with('('))
        .map(|line| {
            let mut row = line[1..].strip_suffix("),").unwrap().split(',');
            let values = std::array::from_fn(|_| row.next().unwrap().parse::<u64>().unwrap());
            assert_eq!(row.next(), None);
            values
        })
        .collect()
}

#[test]
#[ignore = "requires the pinned Git checkout at references/nvdriver"]
fn shared_turing_ampere_uvm_leaf_matches_c_vectors() {
    let rows = oracle::<6>("oracle_vectors");
    assert_eq!(rows.len(), 1366);
    let mut cases = std::collections::BTreeSet::new();
    for [arch, aperture, prot, flags, pa, expected] in rows {
        // The original C oracle uses tag 3 for Turing. Ampere inherits its encoder.
        if arch != 3 || aperture > 1 {
            continue;
        }
        assert!(cases.insert((aperture, prot, flags, pa)));
        let ap = if aperture == 0 { Vram } else { Sys };
        let access = match prot {
            1 => ReadOnly,
            2 => ReadWrite,
            3 => Atomic,
            _ => panic!("unknown protection {prot}"),
        };
        assert!(flags <= 1);
        assert_eq!(pte(pa, ap, access, flags == 1), Some(expected));
        assert_eq!(decode_pte(expected), Some((pa, ap, access, flags == 1)));
    }
    assert_eq!(cases.len(), 48);
    println!("48 Turing UVM PTE vectors verified");
}

#[test]
#[ignore = "requires the pinned Git checkout at references/nvdriver"]
fn shared_volatile_pde_matches_volta_non_ats_vectors() {
    let rows = oracle::<5>("pde_oracle_vectors");
    assert_eq!(rows.len(), 16);
    let mut cases = std::collections::BTreeSet::new();
    for [kind, aperture, depth, ats, expected] in rows {
        // Only single (0) and small (2) entries. Volta ATS and big halves excluded.
        if ats != 0 || kind == 1 {
            continue;
        }
        assert!(matches!((kind, depth), (0, 0..=2) | (2, 0)));
        assert!(aperture <= 1);
        assert!(cases.insert((kind, aperture, depth)));
        let ap = if aperture == 0 { Vram } else { Sys };
        let pa = 0x1234_5000;
        assert_eq!(pde(pa, ap), Some(expected));
        assert_eq!(decode_pde(expected), Some((pa, ap)));
    }
    assert_eq!(cases.len(), 8);
    println!("8 common non-ATS Volta PDE vectors verified");
}
