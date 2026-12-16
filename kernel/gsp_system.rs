// SPDX-License-Identifier: GPL-2.0-only
//! Cold PCI GSP_SET_SYSTEM_INFO (function 72), R535.113.01, x86-64.
//! Layout: Nouveau v6.14 include/nvrm/535.113.01/nvidia/inc/kernel/gpu/gsp/
//! gsp_static_config.h, GspSystemInfo. Field selection: r535.c,
//! r535_gsp_rpc_set_system_info with no ACPI handle. No hardware access.

pub(crate) const BYTES: usize = 664;
const MIRROR_BASE: u32 = 0x0008_8000;
const MIRROR_SIZE: u32 = 0x0000_1000;
const PAGE: u64 = 4096;

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub(crate) struct System {
    pub bar0: u64,
    pub bar1: u64,
    pub bar3: u64,
    /// Host identity, domain:16, bus:8, devfn:8. Linux pci_dev_id() is
    /// only 16 bits. Reject unrepresentable domains instead of aliasing.
    pub bdf: u32,
    /// Caller-supplied TASK_SIZE, in bytes.
    pub max_user_va: u64,
}

// Admission for this profile. The owner must still verify resource lengths
// and the device identity. No aperture size can be inferred from a base.
fn valid(s: System) -> bool {
    let end = u64::from(MIRROR_BASE) + u64::from(MIRROR_SIZE) - 1;
    s.bdf <= u16::MAX as u32
        && s.bar0 != 0
        && s.bar1 != 0
        && s.bar3 != 0
        && s.bar0 != s.bar1
        && s.bar0 != s.bar3
        && s.bar1 != s.bar3
        && s.bar0.checked_add(end).is_some()
        && s.max_user_va != 0
        && (s.bar0 | s.bar1 | s.bar3 | s.max_user_va).is_multiple_of(PAGE)
}

/// Write exactly one RPC payload. All checks precede the first store.
pub(crate) fn encode(out: &mut [u8], sys: System) -> bool {
    if out.len() != BYTES || !valid(sys) {
        return false;
    }
    for (i, word) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let value = match i {
            0 => sys.bar0,
            1 => sys.bar1,
            2 => sys.bar3,
            3 => u64::from(sys.bdf),
            7 => sys.max_user_va,
            8 => u64::from(MIRROR_BASE) | (u64::from(MIRROR_SIZE) << 32),
            _ => 0,
        };
        *word = value.to_le_bytes();
    }
    true
}

/// Require the canonical no-handle image, including all ABI padding.
/// A present ACPI handle with missing methods is a different profile.
pub(crate) fn decode(data: &[u8]) -> Option<System> {
    if data.len() != BYTES {
        return None;
    }
    let (head, tail) = data.split_first_chunk::<72>()?;
    let fields = head.as_chunks::<8>().0.first_chunk::<9>()?;
    let [base, size] = fields[8].as_chunks::<4>().0.first_chunk::<2>()?;
    if u32::from_le_bytes(*base) != MIRROR_BASE
        || u32::from_le_bytes(*size) != MIRROR_SIZE
        || head[32..56].iter().chain(tail).any(|&b| b != 0)
    {
        return None;
    }
    let sys = System {
        bar0: u64::from_le_bytes(fields[0]),
        bar1: u64::from_le_bytes(fields[1]),
        bar3: u64::from_le_bytes(fields[2]),
        bdf: u32::from(u16::try_from(u64::from_le_bytes(fields[3])).ok()?),
        max_user_va: u64::from_le_bytes(fields[7]),
    };
    valid(sys).then_some(sys)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Linux v6.14 C fixture. Bus 0xa5, slot 10, function 3.
    const SYSTEM: System = System {
        bar0: 0xfa00_0000,
        bar1: 0x1234_0000_0000,
        bar3: 0x1235_0000_0000,
        bdf: 0xa553,
        max_user_va: 0x7fff_ffff_f000,
    };

    fn digest(data: &[u8]) -> u64 {
        data.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        })
    }

    #[test]
    fn matches_zero_initialized_c_struct_in_unaligned_storage() {
        let mut buf = [0xa5; 666];
        let out = &mut buf[1..665];
        assert!(encode(out, SYSTEM));
        assert_eq!(decode(out), Some(SYSTEM));
        assert_eq!(digest(out), 0x09b8_82f3_49bc_ab36);
        assert_eq!(&out[24..32], &[0x53, 0xa5, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&out[56..64], &SYSTEM.max_user_va.to_le_bytes());
        assert_eq!(&out[64..68], &0x88000u32.to_le_bytes());
        assert_eq!(&out[68..72], &0x1000u32.to_le_bytes());
        assert!(out[72..].iter().all(|&v| v == 0));
        assert_eq!((buf[0], buf[665]), (0xa5, 0xa5));
    }

    #[test]
    fn absence_of_handle_and_absence_of_methods_are_distinct() {
        let mut data = [0; BYTES];
        assert!(encode(&mut data, SYSTEM));
        // With a handle, Nouveau marks ACPI valid and attempts DOD, JT,
        // CAPS. Unavailable methods set NV_STATUS to 0x0000ffff.
        data[120] = 1;
        for status in [124, 196, 596] {
            data[status..status + 4].copy_from_slice(&0xffffu32.to_le_bytes());
        }
        assert_eq!(digest(&data), 0xa8fd_d230_d5ef_0f29);
        assert_eq!(decode(&data), None);
    }

    #[test]
    fn rejects_noncanonical_bytes_and_invalid_address_fields() {
        let mut data = [0; BYTES];
        assert!(encode(&mut data, SYSTEM));
        for i in (26..56).chain(64..664).chain([0, 8, 16, 56]) {
            data[i] ^= 1;
            assert_eq!(decode(&data), None, "byte {i}");
            data[i] ^= 1;
        }
        for off in [0, 8, 16, 56] {
            let mut copy = data;
            copy[off..off + 8].fill(0);
            assert_eq!(decode(&copy), None);
        }
        for bdf in [0, 0x0007, 0x0100, 0xffff] {
            let sys = System { bdf, ..SYSTEM };
            assert!(encode(&mut data, sys));
            assert_eq!(decode(&data), Some(sys));
        }
    }

    #[test]
    fn failure_preserves_output_for_bad_lengths_and_inputs() {
        let mut data = [0xa5; 665];
        for len in [0, 71, 72, 663, 665] {
            assert!(!encode(&mut data[..len], SYSTEM));
            assert_eq!(decode(&data[..len]), None);
        }
        for (bar0, bar1, bar3, bdf, max_user_va) in [
            (0, 2, 3, 0, 4),
            (1, 0, 3, 0, 4),
            (1, 2, 0, 0, 4),
            (1, 2, 3, 0, 0),
            (1, 1, 3, 0, 4),
            (1, 2, 1, 0, 4),
            (1, 2, 2, 0, 4),
            (1, 2, 3, 1 << 16, 4),
            (u64::MAX / PAGE, 2, 3, 0, 4),
        ] {
            let sys = System {
                bar0: bar0 * PAGE,
                bar1: bar1 * PAGE,
                bar3: bar3 * PAGE,
                bdf,
                max_user_va: max_user_va * PAGE,
            };
            assert!(!encode(&mut data[..BYTES], sys));
        }
        assert_eq!(data, [0xa5; 665]);
    }
}
