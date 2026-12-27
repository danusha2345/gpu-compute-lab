//! Pure `no_std` CUDA export-table UUID classification and constant-bank alignment planner.
//!
//! Mirrors `cuGetExportTable` in `win/gcl_kmdf/gcl_nvcuda.c` (lines 7045-7100)
//! and `.nv.constant2/3/4` 256-byte alignment rules.

pub const ET_ID_UNKNOWN: u32 = 0;
pub const ET_ID_D408: u32 = 1;
pub const ET_ID_6BD5: u32 = 2;
pub const ET_ID_A094: u32 = 3;
pub const ET_ID_C693: u32 = 4;
pub const ET_ID_DD9E: u32 = 5;
pub const ET_ID_42D8: u32 = 6;
pub const ET_ID_2131: u32 = 7;
pub const ET_ID_DA91: u32 = 8;
pub const ET_ID_6E16: u32 = 9;

pub const UUID_D408: [u8; 16] = [
    0xd4, 0x08, 0x20, 0x55, 0xbd, 0xe6, 0x70, 0x4b, 0x8d, 0x34, 0xba, 0x12, 0x3c, 0x66, 0xe1, 0xf2,
];

pub const UUID_6BD5: [u8; 16] = [
    0x6b, 0xd5, 0xfb, 0x6c, 0x5b, 0xf4, 0xe7, 0x4a, 0x89, 0x87, 0xd9, 0x39, 0x12, 0xfd, 0x9d, 0xf9,
];

pub const UUID_A094: [u8; 16] = [
    0xa0, 0x94, 0x79, 0x8c, 0x2e, 0x74, 0x2e, 0x74, 0x93, 0xf2, 0x08, 0x00, 0x20, 0x0c, 0x0a, 0x66,
];

pub const UUID_C693: [u8; 16] = [
    0xc6, 0x93, 0x33, 0x6e, 0x11, 0x21, 0xdf, 0x11, 0xa8, 0xc3, 0x68, 0xf3, 0x55, 0xd8, 0x95, 0x93,
];

pub const UUID_DD9E: [u8; 16] = [
    0xdd, 0x9e, 0x98, 0xa4, 0xf4, 0x10, 0x48, 0x44, 0x99, 0xb0, 0xe2, 0xae, 0xb7, 0xb4, 0x32, 0xb5,
];

pub const UUID_42D8: [u8; 16] = [
    0x42, 0xd8, 0x5a, 0x81, 0x23, 0xf6, 0xcb, 0x47, 0x82, 0x98, 0xf6, 0xe7, 0x8a, 0x3a, 0xec, 0xdc,
];

pub const UUID_2131: [u8; 16] = [
    0x21, 0x31, 0x8c, 0x60, 0x97, 0x14, 0x32, 0x48, 0x8c, 0xa6, 0x41, 0xff, 0x73, 0x24, 0xc8, 0xf2,
];

/// NVRTC / unsupported table UUID (`cuGetExportTable` returns `CUDA_ERROR_NOT_FOUND`).
pub const UUID_DA91: [u8; 16] = [
    0xda, 0x91, 0x51, 0xd3, 0x3a, 0xe6, 0xcc, 0x41, 0xa5, 0xc0, 0x4f, 0x26, 0xd5, 0x33, 0xe3, 0x28,
];

/// cuFFT export table UUID.
pub const UUID_6E16: [u8; 16] = [
    0x6e, 0x16, 0x3f, 0xbe, 0xb9, 0x58, 0x44, 0x4d, 0x83, 0x5c, 0xe1, 0x82, 0xaf, 0xf1, 0x99, 0x1e,
];

const fn eq_uuid(a: &[u8; 16], b: &[u8; 16]) -> bool {
    let mut i = 0;
    while i < 16 {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Maps a 16-byte CUDA export table UUID to its `ET_ID_*` identifier, or `ET_ID_UNKNOWN`.
pub const fn lookup_export_table_id(uuid: &[u8; 16]) -> u32 {
    if eq_uuid(uuid, &UUID_D408) {
        ET_ID_D408
    } else if eq_uuid(uuid, &UUID_6BD5) {
        ET_ID_6BD5
    } else if eq_uuid(uuid, &UUID_A094) {
        ET_ID_A094
    } else if eq_uuid(uuid, &UUID_C693) {
        ET_ID_C693
    } else if eq_uuid(uuid, &UUID_DD9E) {
        ET_ID_DD9E
    } else if eq_uuid(uuid, &UUID_42D8) {
        ET_ID_42D8
    } else if eq_uuid(uuid, &UUID_2131) {
        ET_ID_2131
    } else if eq_uuid(uuid, &UUID_DA91) {
        ET_ID_DA91
    } else if eq_uuid(uuid, &UUID_6E16) {
        ET_ID_6E16
    } else {
        ET_ID_UNKNOWN
    }
}

/// Plans 256-byte aligned constant-bank allocation size for `.nv.constant2/3/4`.
/// Returns `0` when `raw_size == 0`, otherwise rounds up to 256 bytes and clamps to `65536`.
pub const fn plan_cb_align(raw_size: u32) -> u32 {
    if raw_size == 0 {
        return 0;
    }
    if raw_size >= 65_536 {
        return 65_536;
    }
    (raw_size + 255) & !255
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_known_export_table_uuids_roundtrip() {
        let cases: [(&[u8; 16], u32); 9] = [
            (&UUID_D408, ET_ID_D408),
            (&UUID_6BD5, ET_ID_6BD5),
            (&UUID_A094, ET_ID_A094),
            (&UUID_C693, ET_ID_C693),
            (&UUID_DD9E, ET_ID_DD9E),
            (&UUID_42D8, ET_ID_42D8),
            (&UUID_2131, ET_ID_2131),
            (&UUID_DA91, ET_ID_DA91),
            (&UUID_6E16, ET_ID_6E16),
        ];
        for (i, (uuid, expected_id)) in cases.iter().enumerate() {
            assert_eq!(lookup_export_table_id(uuid), *expected_id);
            // Distinct IDs and non-zero.
            assert_ne!(*expected_id, ET_ID_UNKNOWN);
            for (j, (_, other_id)) in cases.iter().enumerate() {
                if i != j {
                    assert_ne!(expected_id, other_id);
                }
            }
            // Flipping any byte must yield ET_ID_UNKNOWN.
            let mut mutated = **uuid;
            mutated[15] ^= 0x01;
            assert_eq!(lookup_export_table_id(&mutated), ET_ID_UNKNOWN);
        }
    }

    #[test]
    fn unknown_uuids_return_unknown() {
        assert_eq!(lookup_export_table_id(&[0u8; 16]), ET_ID_UNKNOWN);
        assert_eq!(lookup_export_table_id(&[0xFFu8; 16]), ET_ID_UNKNOWN);
        let arbitrary = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        assert_eq!(lookup_export_table_id(&arbitrary), ET_ID_UNKNOWN);
    }

    #[test]
    fn cb_align_rounds_to_256_and_clamps_to_64k() {
        assert_eq!(plan_cb_align(0), 0);
        assert_eq!(plan_cb_align(1), 256);
        assert_eq!(plan_cb_align(255), 256);
        assert_eq!(plan_cb_align(256), 256);
        assert_eq!(plan_cb_align(257), 512);
        assert_eq!(plan_cb_align(4096), 4096);
        assert_eq!(plan_cb_align(65_280), 65_280);
        assert_eq!(plan_cb_align(65_281), 65_536);
        assert_eq!(plan_cb_align(65_536), 65_536);
        assert_eq!(plan_cb_align(65_537), 65_536);
        assert_eq!(plan_cb_align(u32::MAX), 65_536);
    }

    #[test]
    fn export_table_single_bit_flips_all_positions() {
        for base in [&UUID_D408, &UUID_DA91, &UUID_6E16] {
            for pos in 0..16 {
                let mut mutated = *base;
                mutated[pos] ^= 0x01;
                assert_eq!(lookup_export_table_id(&mutated), ET_ID_UNKNOWN);
            }
        }
    }
}
