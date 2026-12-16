use super::{prepare, supported, verify};

const H: u64 = 0x12_3456_7000;
const V: u64 = 0x35_ffff_e000; // Source crosses a 32-bit address carry.
const VERSIONS: &[(u32, u32)] = &[
    (4, 0),
    (4, 1),
    (4, 2),
    (4, 4),
    (5, 0),
    (5, 2),
    (6, 0),
    (6, 1),
    (6, 4),
    (7, 1),
];

// Independent decoder for the lab's exact IB subset, not a generic executor.
// Keep writes pending until the following NOP; fail if the barrier is missing.
fn replay(
    wave: usize,
    host: &mut [u32],
    video: &mut [u32],
    words: usize,
) -> Result<(), &'static str> {
    if words != 128 || host.len() != 16384 || video.len() != 16384 {
        return Err("layout");
    }
    let snapshot: [u32; 128] = host[..words].try_into().unwrap();
    let mut commands = snapshot.into_iter();
    for i in 0..9 {
        let header = commands.next().unwrap();
        let n = commands.next().unwrap();
        let flags = commands.next().unwrap();
        if header != 1 || n >= 4096 || flags != 0 {
            return Err("opcode/count/policy");
        }
        let mut addr =
            || u64::from(commands.next().unwrap()) | (u64::from(commands.next().unwrap()) << 32);
        let (src, dst, size) = (addr(), addr(), n + 1);
        let expected = match i {
            0 => (H + 8192, V + 8064, 3200),
            1 => (H + 12288, V + 24380, 3200),
            8 => (V + 24380, H + 16384, 3200),
            _ => {
                let delta = ((wave * 6 + i + 4) % 8) as u64 * 400;
                (V + 8064 + delta, V + 24384 + delta, 384)
            }
        };
        if (src, dst, size) != expected {
            return Err("address or length");
        }
        let range = |va: u64, base: u64| {
            let offset = ((va - base) / 4) as usize;
            offset..offset + size as usize / 4
        };
        let pending = if i < 2 {
            host[range(src, H)].to_vec()
        } else {
            video[range(src, V)].to_vec()
        };
        if commands.next() != Some(0) {
            return Err("missing NOP");
        }
        if i == 8 {
            host[range(dst, H)].copy_from_slice(&pending);
        } else {
            video[range(dst, V)].copy_from_slice(&pending);
        }
    }
    if commands.any(|word| word != 0) {
        return Err("padding");
    }
    Ok(())
}

#[test]
fn all_versions_and_waves_match_an_independent_decoder() {
    for &(major, minor) in VERSIONS {
        assert!(supported(major, minor));
        let mut host = vec![0xabad_1dea; 16384];
        let mut video = vec![0x5a5a_5a5a; 16384];
        for wave in 0..3 {
            let words = prepare(major, minor, H, V, wave, &mut host).unwrap();
            assert_eq!(words, 128);
            assert_eq!(
                &host[..8],
                &[1, 3199, 0, 0x3456_9000, 0x12, 0xffff_ff80, 0x35, 0]
            );
            assert!(verify(wave, &host).is_err());
            replay(wave, &mut host, &mut video, words).unwrap();
            verify(wave, &host).unwrap();
            assert!(verify((wave + 1) % 3, &host).is_err());
            let mut expected = [0x3157_8ace; 800];
            for n in wave * 6..wave * 6 + 6 {
                let start = 1 + ((6 + n) % 8) * 100;
                let seq = u32::MAX.wrapping_add(n as u32);
                for j in 0..96 {
                    expected[start + j] = seq.wrapping_mul(0x0819_0155) ^ j as u32 ^ 0xabba_cafe;
                }
            }
            assert_eq!(&host[4096..4896], &expected);
            // Four canaries immediately before and after the only VRAM writes.
            for offset in [8060, 11264, 24376, 27580] {
                assert_eq!(video[offset / 4], 0x5a5a_5a5a);
            }
        }
    }
}

#[test]
fn failures_never_modify_staging_or_admit_unknown_revisions() {
    let original = vec![0xcccc_cccc; 16384];
    let mut h = original.clone();
    for (major, minor) in [
        (3, 0),
        (4, 3),
        (5, 1),
        (5, 3),
        (6, 2),
        (7, 0),
        (8, 0),
        (5, u32::MAX),
    ] {
        assert!(!supported(major, minor));
        assert!(prepare(major, minor, H, V, 0, &mut h).is_err());
    }
    for (a, b) in [
        (H, H),
        (H, H + 61440),
        (H + 4096, H),
        (H, 0),
        (0, V),
        (H + 4, V),
        (H, V + 1),
        (H, (1 << 47) - 61440),
        (u64::MAX - 4095, V),
    ] {
        assert!(prepare(5, 2, a, b, 0, &mut h).is_err());
    }
    for wave in [3, usize::MAX] {
        assert!(prepare(5, 2, H, V, wave, &mut h).is_err());
        assert!(verify(wave, &h).is_err());
    }
    for n in [0, 16383, 16385] {
        let mut bad = vec![0; n];
        assert!(prepare(5, 2, H, V, 0, &mut bad).is_err());
        assert!(verify(0, &bad).is_err());
    }
    assert_eq!(h, original);
    assert!(prepare(5, 2, H + 65536, H, 0, &mut h).is_ok());
    assert!(prepare(5, 2, H, (1 << 47) - 65536, 0, &mut h).is_ok());
}

#[test]
fn command_and_readback_corruption_is_visible() {
    let mut host = vec![0; 16384];
    let mut video = vec![0xffff_ffff; 16384];
    let words = prepare(5, 2, H, V, 0, &mut host).unwrap();
    for i in 0..words {
        host[i] ^= 1;
        assert!(replay(0, &mut host, &mut video, words).is_err(), "IB[{i}]");
        host[i] ^= 1;
    }
    replay(0, &mut host, &mut video, words).unwrap();
    verify(0, &host).unwrap();
    for i in [0, 1, 96, 97, 400, 601, 796, 799] {
        host[4096 + i] ^= 1;
        assert!(verify(0, &host).is_err(), "frame[{i}]");
        host[4096 + i] ^= 1;
    }
}
