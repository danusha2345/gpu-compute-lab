// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` universal GPU unlock recipe lookup, architecture matching,
//! and safety policy validation (Turing / Ampere / Ada / Hopper / Blackwell).
//!
//! Shared between the Windows KMDF driver (`win/gcl_kmdf/gpu_unlock/recipes.c`
//! and `payload.c`, compiled via `kernel/policy.rs` into `gcl_policy.obj`) and
//! host `cargo test --test pci_policy`.

use core::slice;

pub const GCL_RS_UNLOCK_VENDOR_NVIDIA: u16 = 0x10de;
pub const GCL_RS_UNLOCK_MIN_BAR0_LEN: u64 = 0x0084_2000;
pub const GCL_RS_UNLOCK_MAX_CARDS: usize = 128;
pub const GCL_RS_UNLOCK_MAX_WRITES: u32 = 8;
pub const GCL_RS_UNLOCK_MAX_PAYLOAD_SIZE: u32 = 0x0001_0000;
pub const GCL_RS_UNLOCK_SS0_UNLOCKED: u32 = 0x8888_8888;
pub const GCL_RS_UNLOCK_SS1_UNLOCKED: u32 = 0x0000_0008;
pub const GCL_RS_UNLOCK_BOOTER_MAGIC: u32 = 0x314c_5442;
pub const GCL_RS_UNLOCK_BOOTER_HDR_BYTES: u64 = 72;

/* Register offsets mirrored from win/gcl_kmdf/gpu_unlock/registers.h */
pub const GCL_RS_UNLOCK_FEAT_PLM_OFFSET: u32 = 0x0082_3804;
pub const GCL_RS_UNLOCK_FEAT_SS0_OFFSET: u32 = 0x0082_381c;
pub const GCL_RS_UNLOCK_FEAT_SS1_OFFSET: u32 = 0x0082_3820;
pub const GCL_RS_UNLOCK_TU102_FEAT_PLM_OFFSET: u32 = 0x0040_9650;
pub const GCL_RS_UNLOCK_TU102_FEAT_SS0_OFFSET: u32 = 0x0040_9664;
pub const GCL_RS_UNLOCK_TU102_FEAT_SS1_OFFSET: u32 = 0x0040_966c;

/* Architecture IDs */
pub const GCL_RS_UNLOCK_ARCH_UNKNOWN: u32 = 0;
pub const GCL_RS_UNLOCK_ARCH_TURING: u32 = 1;
pub const GCL_RS_UNLOCK_ARCH_AMPERE: u32 = 2;
pub const GCL_RS_UNLOCK_ARCH_HOPPER: u32 = 3;
pub const GCL_RS_UNLOCK_ARCH_ADA: u32 = 4;
pub const GCL_RS_UNLOCK_ARCH_BLACKWELL: u32 = 5;

/* Recipe family IDs */
pub const GCL_RS_UNLOCK_FAMILY_NONE: u32 = 0;
pub const GCL_RS_UNLOCK_FAMILY_TU102: u32 = 1;
pub const GCL_RS_UNLOCK_FAMILY_GA100: u32 = 2;
pub const GCL_RS_UNLOCK_FAMILY_GA10X: u32 = 3;
pub const GCL_RS_UNLOCK_FAMILY_AD10X: u32 = 4;

/* SEC2 launch modes */
pub const GCL_RS_UNLOCK_LAUNCH_DIRECT: u32 = 0;
pub const GCL_RS_UNLOCK_LAUNCH_HS: u32 = 1;

/* Pre-unlock safety policy decisions */
pub const GCL_RS_UNLOCK_DECISION_PROCEED: u32 = 0;
pub const GCL_RS_UNLOCK_DECISION_ALREADY_UNLOCKED: u32 = 1;
pub const GCL_RS_UNLOCK_DECISION_INVALID_VENDOR: u32 = 2;
pub const GCL_RS_UNLOCK_DECISION_INVALID_DEVICE: u32 = 3;
pub const GCL_RS_UNLOCK_DECISION_INVALID_BAR0: u32 = 4;
pub const GCL_RS_UNLOCK_DECISION_INVALID_BOOT0: u32 = 5;
pub const GCL_RS_UNLOCK_DECISION_UNSUPPORTED_ARCH: u32 = 6;
pub const GCL_RS_UNLOCK_DECISION_UNSUPPORTED_DEVICE: u32 = 7;
pub const GCL_RS_UNLOCK_DECISION_CHIP_MISMATCH: u32 = 8;

/* Validation status codes */
pub const GCL_RS_UNLOCK_OK: u32 = 0;
pub const GCL_RS_UNLOCK_ERR_NULL: u32 = 1;
pub const GCL_RS_UNLOCK_ERR_SIZE: u32 = 2;
pub const GCL_RS_UNLOCK_ERR_ALIGNMENT: u32 = 3;
pub const GCL_RS_UNLOCK_ERR_BOUNDS: u32 = 4;
pub const GCL_RS_UNLOCK_ERR_MAGIC: u32 = 5;
pub const GCL_RS_UNLOCK_ERR_FAMILY: u32 = 6;
pub const GCL_RS_UNLOCK_ERR_GEOMETRY: u32 = 7;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUnlockCard {
    pub device: u16,
    pub _pad0: u16,
    pub chip: u32,
    pub family_id: u32,
    pub arch_id: u32,
    pub card_index: u32,
    pub supported: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUnlockBooterExpect {
    pub image_size: u32,
    pub num_sigs: u32,
    pub sig_bytes: u32,
    pub os_data_off: u32,
    pub os_data_size: u32,
    pub app_code_size: u32,
    pub patch_loc: u32,
    pub ucode_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUnlockFamilyPolicy {
    pub family_id: u32,
    pub arch_id: u32,
    pub launch_mode: u32,
    pub fwsec_version: u32,
    pub feat_plm: u32,
    pub feat_ss0: u32,
    pub feat_ss1: u32,
    pub boot_size: u32,
    pub turing_layout: u32,
    pub has_loader: u32,
    pub booter_expect: GclRsUnlockBooterExpect,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUnlockPayloadSlot {
    pub value_off: u32,
    pub address_off: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUnlockPayloadWord {
    pub offset: u32,
    pub value: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUnlockBooterHdr {
    pub magic: u32,
    pub version: u32,
    pub ucode_id: u32,
    pub engine_id: u32,
    pub num_apps: u32,
    pub num_sigs: u32,
    pub sig_bytes: u32,
    pub hdr_sig_bytes: u32,
    pub image_size: u32,
    pub os_code_off: u32,
    pub os_code_size: u32,
    pub os_data_off: u32,
    pub os_data_size: u32,
    pub app_code_off: u32,
    pub app_code_size: u32,
    pub app_data_off: u32,
    pub app_data_size: u32,
    pub patch_loc: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsUnlockDecision {
    pub decision: u32,
    pub arch_id: u32,
    pub family_id: u32,
    pub expected_chip: u32,
    pub actual_chip: u32,
    pub card_index: u32,
    pub needs_pre_flr: u32,
    pub _pad0: u32,
}

#[derive(Clone, Copy)]
struct CardSpec {
    device: u16,
    chip: u32,
    family_id: u32,
    arch_id: u32,
}

const fn tu102(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x162, family_id: GCL_RS_UNLOCK_FAMILY_TU102, arch_id: GCL_RS_UNLOCK_ARCH_TURING }
}
const fn tu104(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x164, family_id: GCL_RS_UNLOCK_FAMILY_TU102, arch_id: GCL_RS_UNLOCK_ARCH_TURING }
}
const fn tu106(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x166, family_id: GCL_RS_UNLOCK_FAMILY_TU102, arch_id: GCL_RS_UNLOCK_ARCH_TURING }
}
const fn ad102(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x192, family_id: GCL_RS_UNLOCK_FAMILY_AD10X, arch_id: GCL_RS_UNLOCK_ARCH_ADA }
}
const fn ad103(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x193, family_id: GCL_RS_UNLOCK_FAMILY_AD10X, arch_id: GCL_RS_UNLOCK_ARCH_ADA }
}
const fn ad104(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x194, family_id: GCL_RS_UNLOCK_FAMILY_AD10X, arch_id: GCL_RS_UNLOCK_ARCH_ADA }
}
const fn ad106(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x196, family_id: GCL_RS_UNLOCK_FAMILY_AD10X, arch_id: GCL_RS_UNLOCK_ARCH_ADA }
}
const fn ad107(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x197, family_id: GCL_RS_UNLOCK_FAMILY_AD10X, arch_id: GCL_RS_UNLOCK_ARCH_ADA }
}
const fn ga102(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x172, family_id: GCL_RS_UNLOCK_FAMILY_GA10X, arch_id: GCL_RS_UNLOCK_ARCH_AMPERE }
}
const fn ga103(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x173, family_id: GCL_RS_UNLOCK_FAMILY_GA10X, arch_id: GCL_RS_UNLOCK_ARCH_AMPERE }
}
const fn ga104(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x174, family_id: GCL_RS_UNLOCK_FAMILY_GA10X, arch_id: GCL_RS_UNLOCK_ARCH_AMPERE }
}
const fn ga106(device: u16) -> CardSpec {
    CardSpec { device, chip: 0x176, family_id: GCL_RS_UNLOCK_FAMILY_GA10X, arch_id: GCL_RS_UNLOCK_ARCH_AMPERE }
}

/// Authoritative table of supported PCI device IDs for 610 SEC2 Booter unlock.
/// Order and entries match `win/gcl_kmdf/gpu_unlock/recipes.c` exactly.
const CARDS: &[CardSpec] = &[
    /* TU102: RTX 2080 Ti, Titan RTX */
    tu102(0x1e03), tu102(0x1e04), tu102(0x1e07), tu102(0x1e2d), tu102(0x1e2e),
    /* TU104: RTX 2080 SUPER, RTX 2070 SUPER, RTX 2080, RTX 2070 */
    tu104(0x1e81), tu104(0x1e82), tu104(0x1e84), tu104(0x1e87),
    tu104(0x1e89), tu104(0x1ec2), tu104(0x1ec7),
    /* TU106: RTX 2070, RTX 2060 SUPER, RTX 2060 */
    tu106(0x1f02), tu106(0x1f03), tu106(0x1f06), tu106(0x1f07),
    tu106(0x1f08), tu106(0x1f42), tu106(0x1f47),
    /* AD102: RTX 4090, RTX 4090 D, RTX 4070 Ti SUPER */
    ad102(0x2684), ad102(0x2685), ad102(0x2689),
    /* AD103: RTX 4080 SUPER, RTX 4080, RTX 4070 Ti SUPER, RTX 4070, RTX 4090 Laptop */
    ad103(0x2702), ad103(0x2704), ad103(0x2705), ad103(0x2709), ad103(0x2757),
    /* AD104: RTX 4070 Ti, RTX 4070 SUPER, RTX 4070 */
    ad104(0x2782), ad104(0x2783), ad104(0x2786),
    /* AD106: RTX 4060 Ti, RTX 4060 Ti 16GB */
    ad106(0x2803), ad106(0x2805),
    /* AD107: RTX 4060, RTX 4060 Laptop, RTX 4060 Mobile, RTX 4050 Mobile */
    ad107(0x2882), ad107(0x28a0), ad107(0x28e0), ad107(0x28e1),
    /* GA102: RTX 3090 Ti, RTX 3090, RTX 3080 Ti, RTX 3080, RTX A6000 */
    ga102(0x2200), ga102(0x2203), ga102(0x2204), ga102(0x2205),
    ga102(0x2206), ga102(0x2207), ga102(0x2208), ga102(0x220a),
    ga102(0x220d), ga102(0x2216), ga102(0x222b), ga102(0x222f),
    /* GA103 */
    ga103(0x2414),
    /* GA104 */
    ga104(0x2480), ga104(0x2482), ga104(0x2483), ga104(0x2484),
    ga104(0x2486), ga104(0x2487), ga104(0x2488), ga104(0x2489),
    ga104(0x248a), ga104(0x248c), ga104(0x248d), ga104(0x248e),
    ga104(0x249c), ga104(0x249d), ga104(0x249f), ga104(0x24a0),
    ga104(0x24a4), ga104(0x24ac), ga104(0x24ad), ga104(0x24af),
    ga104(0x24bf), ga104(0x24c0), ga104(0x24c7), ga104(0x24c8),
    ga104(0x24c9), ga104(0x24dc), ga104(0x24dd), ga104(0x24df),
    ga104(0x24e0),
    /* GA106 */
    ga106(0x2501), ga106(0x2503), ga106(0x2504), ga106(0x2505),
    ga106(0x2507), ga106(0x2508), ga106(0x2509), ga106(0x252f),
    ga106(0x2544),
];

const _: () = assert!(CARDS.len() <= GCL_RS_UNLOCK_MAX_CARDS);

/// Extract chip ID from `NV_PMC_BOOT_0` (matches `gpu_unlock_gates::chip_from_boot0`,
/// preserving 12-bit Blackwell GB21x `hi8 == 0x21` and 9-bit Turing..GB20x with foundry bits).
#[inline]
pub const fn chip_from_boot0(boot0: u32) -> u32 {
    let hi8 = (boot0 >> 24) & 0xff;
    if hi8 == 0x21 {
        (boot0 >> 20) & 0xfff
    } else {
        (boot0 >> 20) & 0x1ff
    }
}

/// Classify NVIDIA GPU architecture from a `PMC_BOOT_0` chip ID.
#[inline]
pub const fn arch_from_chip(chip: u32) -> u32 {
    match chip {
        0x160..=0x16f => GCL_RS_UNLOCK_ARCH_TURING,
        0x170..=0x17f => GCL_RS_UNLOCK_ARCH_AMPERE,
        0x180..=0x18f => GCL_RS_UNLOCK_ARCH_HOPPER,
        0x190..=0x19f => GCL_RS_UNLOCK_ARCH_ADA,
        0x1b0..=0x1bf | 0x210..=0x21f => GCL_RS_UNLOCK_ARCH_BLACKWELL,
        _ => GCL_RS_UNLOCK_ARCH_UNKNOWN,
    }
}

/// Fallback architecture classification from PCI Device ID when `boot0` is 0 or
/// unavailable (covers Turing, Ampere, Hopper, Ada, Blackwell ranges).
pub const fn arch_from_pci_device(device: u16) -> u32 {
    match device {
        0x1e00..=0x1fff | 0x2180..=0x21ff => GCL_RS_UNLOCK_ARCH_TURING,
        0x2080..=0x20ff | 0x2200..=0x22ff | 0x2400..=0x25ff => GCL_RS_UNLOCK_ARCH_AMPERE,
        0x2300..=0x23ff => GCL_RS_UNLOCK_ARCH_HOPPER,
        0x2600..=0x28ff => GCL_RS_UNLOCK_ARCH_ADA,
        0x2900..=0x2dff => GCL_RS_UNLOCK_ARCH_BLACKWELL,
        _ => GCL_RS_UNLOCK_ARCH_UNKNOWN,
    }
}

/// Look up a supported unlock card by PCI device ID.
pub fn find_card(device: u16) -> Option<GclRsUnlockCard> {
    let mut i = 0usize;
    while i < CARDS.len() {
        let c = CARDS[i];
        if c.device == device {
            return Some(GclRsUnlockCard {
                device: c.device,
                _pad0: 0,
                chip: c.chip,
                family_id: c.family_id,
                arch_id: c.arch_id,
                card_index: i as u32,
                supported: 1,
            });
        }
        i += 1;
    }
    None
}

/// Return the immutable family policy & expected SEC2 Booter header geometry.
pub const fn family_policy(family_id: u32) -> Option<GclRsUnlockFamilyPolicy> {
    match family_id {
        GCL_RS_UNLOCK_FAMILY_TU102 => Some(GclRsUnlockFamilyPolicy {
            family_id: GCL_RS_UNLOCK_FAMILY_TU102,
            arch_id: GCL_RS_UNLOCK_ARCH_TURING,
            launch_mode: GCL_RS_UNLOCK_LAUNCH_DIRECT,
            fwsec_version: 2,
            feat_plm: GCL_RS_UNLOCK_TU102_FEAT_PLM_OFFSET,
            feat_ss0: GCL_RS_UNLOCK_TU102_FEAT_SS0_OFFSET,
            feat_ss1: GCL_RS_UNLOCK_TU102_FEAT_SS1_OFFSET,
            boot_size: 4096,
            turing_layout: 1,
            has_loader: 1,
            booter_expect: GclRsUnlockBooterExpect {
                image_size: 59136,
                num_sigs: 1,
                sig_bytes: 16,
                os_data_off: 34048,
                os_data_size: 25088,
                app_code_size: 33792,
                patch_loc: 34560,
                ucode_id: 13,
            },
        }),
        GCL_RS_UNLOCK_FAMILY_GA100 => Some(GclRsUnlockFamilyPolicy {
            family_id: GCL_RS_UNLOCK_FAMILY_GA100,
            arch_id: GCL_RS_UNLOCK_ARCH_AMPERE,
            launch_mode: GCL_RS_UNLOCK_LAUNCH_DIRECT,
            fwsec_version: 2,
            feat_plm: GCL_RS_UNLOCK_FEAT_PLM_OFFSET,
            feat_ss0: GCL_RS_UNLOCK_FEAT_SS0_OFFSET,
            feat_ss1: GCL_RS_UNLOCK_FEAT_SS1_OFFSET,
            boot_size: 4096,
            turing_layout: 0,
            has_loader: 1,
            booter_expect: GclRsUnlockBooterExpect {
                image_size: 60160,
                num_sigs: 1,
                sig_bytes: 384,
                os_data_off: 34560,
                os_data_size: 25600,
                app_code_size: 34304,
                patch_loc: 35072,
                ucode_id: 3,
            },
        }),
        GCL_RS_UNLOCK_FAMILY_GA10X => Some(GclRsUnlockFamilyPolicy {
            family_id: GCL_RS_UNLOCK_FAMILY_GA10X,
            arch_id: GCL_RS_UNLOCK_ARCH_AMPERE,
            launch_mode: GCL_RS_UNLOCK_LAUNCH_HS,
            fwsec_version: 3,
            feat_plm: GCL_RS_UNLOCK_FEAT_PLM_OFFSET,
            feat_ss0: GCL_RS_UNLOCK_FEAT_SS0_OFFSET,
            feat_ss1: GCL_RS_UNLOCK_FEAT_SS1_OFFSET,
            boot_size: 24576,
            turing_layout: 0,
            has_loader: 0,
            booter_expect: GclRsUnlockBooterExpect {
                image_size: 60416,
                num_sigs: 2,
                sig_bytes: 768,
                os_data_off: 35328,
                os_data_size: 25088,
                app_code_size: 35072,
                patch_loc: 35344,
                ucode_id: 3,
            },
        }),
        GCL_RS_UNLOCK_FAMILY_AD10X => Some(GclRsUnlockFamilyPolicy {
            family_id: GCL_RS_UNLOCK_FAMILY_AD10X,
            arch_id: GCL_RS_UNLOCK_ARCH_ADA,
            launch_mode: GCL_RS_UNLOCK_LAUNCH_HS,
            fwsec_version: 3,
            feat_plm: GCL_RS_UNLOCK_FEAT_PLM_OFFSET,
            feat_ss0: GCL_RS_UNLOCK_FEAT_SS0_OFFSET,
            feat_ss1: GCL_RS_UNLOCK_FEAT_SS1_OFFSET,
            boot_size: 36864,
            turing_layout: 0,
            has_loader: 0,
            booter_expect: GclRsUnlockBooterExpect {
                image_size: 0xde00,
                num_sigs: 2,
                sig_bytes: 768,
                os_data_off: 0x7e00,
                os_data_size: 0x6000,
                app_code_size: 0x7d00,
                patch_loc: 0x7e10,
                ucode_id: 3,
            },
        }),
        _ => None,
    }
}

/// Validate a SEC2 payload descriptor's size, write count, slot offsets, and word offsets.
pub fn validate_payload_slices(
    image_size: u32,
    slots: &[GclRsUnlockPayloadSlot],
    words: &[GclRsUnlockPayloadWord],
) -> u32 {
    if image_size < 4 || image_size > GCL_RS_UNLOCK_MAX_PAYLOAD_SIZE {
        return GCL_RS_UNLOCK_ERR_SIZE;
    }
    if (image_size & 3) != 0 {
        return GCL_RS_UNLOCK_ERR_ALIGNMENT;
    }
    if slots.is_empty() || slots.len() > GCL_RS_UNLOCK_MAX_WRITES as usize {
        return GCL_RS_UNLOCK_ERR_BOUNDS;
    }
    let max_off = image_size - 4;
    let mut i = 0usize;
    while i < slots.len() {
        let s = slots[i];
        if (s.value_off != 0 && s.value_off > max_off)
            || (s.address_off != 0 && s.address_off > max_off)
        {
            return GCL_RS_UNLOCK_ERR_BOUNDS;
        }
        i += 1;
    }
    let mut j = 0usize;
    while j < words.len() {
        if words[j].offset > max_off {
            return GCL_RS_UNLOCK_ERR_BOUNDS;
        }
        j += 1;
    }
    GCL_RS_UNLOCK_OK
}

/// Validate a parsed SEC2 Booter header against the expected family geometry.
pub fn validate_booter_hdr(
    family_id: u32,
    hdr: &GclRsUnlockBooterHdr,
    fw_size: u64,
) -> u32 {
    let Some(policy) = family_policy(family_id) else {
        return GCL_RS_UNLOCK_ERR_FAMILY;
    };
    let expect = policy.booter_expect;
    if fw_size < GCL_RS_UNLOCK_BOOTER_HDR_BYTES {
        return GCL_RS_UNLOCK_ERR_SIZE;
    }
    if hdr.magic != GCL_RS_UNLOCK_BOOTER_MAGIC || hdr.version != 1 {
        return GCL_RS_UNLOCK_ERR_MAGIC;
    }
    let expected_total = GCL_RS_UNLOCK_BOOTER_HDR_BYTES
        .saturating_add(hdr.image_size as u64)
        .saturating_add(hdr.sig_bytes as u64);
    if hdr.ucode_id == 0
        || hdr.num_apps != 1
        || hdr.sig_bytes != hdr.hdr_sig_bytes
        || hdr.image_size != expect.image_size
        || fw_size != expected_total
    {
        return GCL_RS_UNLOCK_ERR_SIZE;
    }
    if hdr.ucode_id != expect.ucode_id
        || hdr.engine_id != 1
        || hdr.num_sigs != expect.num_sigs
        || hdr.sig_bytes != expect.sig_bytes
        || hdr.os_code_off != 0
        || hdr.os_code_size != 256
        || hdr.os_data_off != expect.os_data_off
        || hdr.os_data_size != expect.os_data_size
        || hdr.app_code_off != 256
        || hdr.app_code_size != expect.app_code_size
        || hdr.app_data_off != 256
        || hdr.app_data_size != 0
        || hdr.patch_loc != expect.patch_loc
    {
        return GCL_RS_UNLOCK_ERR_GEOMETRY;
    }
    GCL_RS_UNLOCK_OK
}

/// Evaluate pre-unlock safety policy for a candidate PCI GPU.
pub fn check_safety(
    vendor_id: u16,
    device_id: u16,
    boot0: u32,
    bar0_len: u64,
    ss0: u32,
    ss1: u32,
    wpr2_hi: u32,
) -> GclRsUnlockDecision {
    let mut out = GclRsUnlockDecision::default();

    if vendor_id != GCL_RS_UNLOCK_VENDOR_NVIDIA {
        out.decision = GCL_RS_UNLOCK_DECISION_INVALID_VENDOR;
        return out;
    }
    if device_id == 0 || device_id == 0xffff {
        out.decision = GCL_RS_UNLOCK_DECISION_INVALID_DEVICE;
        return out;
    }
    if bar0_len < GCL_RS_UNLOCK_MIN_BAR0_LEN {
        out.decision = GCL_RS_UNLOCK_DECISION_INVALID_BAR0;
        return out;
    }
    if boot0 == 0 || boot0 == 0xffff_ffff {
        out.decision = GCL_RS_UNLOCK_DECISION_INVALID_BOOT0;
        return out;
    }

    let actual_chip = chip_from_boot0(boot0);
    let arch = {
        let a = arch_from_chip(actual_chip);
        if a != GCL_RS_UNLOCK_ARCH_UNKNOWN {
            a
        } else {
            arch_from_pci_device(device_id)
        }
    };
    out.actual_chip = actual_chip;
    out.arch_id = arch;

    /* Hopper and Blackwell do not use the 610 SEC2 Booter unlock recipe. */
    if matches!(
        arch,
        GCL_RS_UNLOCK_ARCH_HOPPER | GCL_RS_UNLOCK_ARCH_BLACKWELL | GCL_RS_UNLOCK_ARCH_UNKNOWN
    ) {
        out.decision = GCL_RS_UNLOCK_DECISION_UNSUPPORTED_ARCH;
        return out;
    }

    let Some(card) = find_card(device_id) else {
        out.decision = GCL_RS_UNLOCK_DECISION_UNSUPPORTED_DEVICE;
        return out;
    };

    out.family_id = card.family_id;
    out.expected_chip = card.chip;
    out.card_index = card.card_index;

    if actual_chip != card.chip {
        out.decision = GCL_RS_UNLOCK_DECISION_CHIP_MISMATCH;
        return out;
    }

    if ss0 == GCL_RS_UNLOCK_SS0_UNLOCKED && ss1 == GCL_RS_UNLOCK_SS1_UNLOCKED {
        out.decision = GCL_RS_UNLOCK_DECISION_ALREADY_UNLOCKED;
        return out;
    }

    if wpr2_hi != 0xffff_ffff && (wpr2_hi >> 4) != 0 {
        out.needs_pre_flr = 1;
    }
    out.decision = GCL_RS_UNLOCK_DECISION_PROCEED;
    out
}

/* =========================== C FFI EXPORTS =========================== */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_unlock_card_count() -> u32 {
    CARDS.len() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_unlock_find_card(device: u16, out: *mut GclRsUnlockCard) -> u32 {
    let Some(card) = find_card(device) else {
        return 0;
    };
    if !out.is_null() {
        // SAFETY: caller provides a valid writable `GclRsUnlockCard` pointer.
        unsafe { *out = card };
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_unlock_classify_arch(boot0: u32, device: u16) -> u32 {
    if boot0 != 0 && boot0 != 0xffff_ffff {
        let arch = arch_from_chip(chip_from_boot0(boot0));
        if arch != GCL_RS_UNLOCK_ARCH_UNKNOWN {
            return arch;
        }
    }
    arch_from_pci_device(device)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_unlock_family_policy(
    family_id: u32,
    out: *mut GclRsUnlockFamilyPolicy,
) -> u32 {
    let Some(pol) = family_policy(family_id) else {
        return 0;
    };
    if !out.is_null() {
        // SAFETY: caller provides a valid writable `GclRsUnlockFamilyPolicy` pointer.
        unsafe { *out = pol };
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_unlock_validate_payload(
    image_size: u32,
    slots: *const GclRsUnlockPayloadSlot,
    writes: u32,
    words: *const GclRsUnlockPayloadWord,
    word_count: u32,
) -> u32 {
    if writes == 0 || writes > GCL_RS_UNLOCK_MAX_WRITES || slots.is_null() {
        return GCL_RS_UNLOCK_ERR_BOUNDS;
    }
    if word_count > 0 && words.is_null() {
        return GCL_RS_UNLOCK_ERR_NULL;
    }
    if word_count > (GCL_RS_UNLOCK_MAX_PAYLOAD_SIZE / 4) {
        return GCL_RS_UNLOCK_ERR_BOUNDS;
    }
    // SAFETY: validated non-null and bounded lengths above.
    let slot_slice = unsafe { slice::from_raw_parts(slots, writes as usize) };
    let word_slice = if word_count == 0 {
        &[]
    } else {
        // SAFETY: `words` is non-null when `word_count > 0`.
        unsafe { slice::from_raw_parts(words, word_count as usize) }
    };
    validate_payload_slices(image_size, slot_slice, word_slice)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_unlock_validate_booter_hdr(
    family_id: u32,
    hdr: *const GclRsUnlockBooterHdr,
    fw_size: u64,
) -> u32 {
    if hdr.is_null() {
        return GCL_RS_UNLOCK_ERR_NULL;
    }
    // SAFETY: caller provides a valid readable `GclRsUnlockBooterHdr` pointer.
    let h = unsafe { &*hdr };
    validate_booter_hdr(family_id, h, fw_size)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_unlock_check_safety(
    vendor_id: u16,
    device_id: u16,
    boot0: u32,
    bar0_len: u64,
    ss0: u32,
    ss1: u32,
    wpr2_hi: u32,
    out: *mut GclRsUnlockDecision,
) -> u32 {
    let dec = check_safety(vendor_id, device_id, boot0, bar0_len, ss0, ss1, wpr2_hi);
    if !out.is_null() {
        // SAFETY: caller provides a valid writable `GclRsUnlockDecision` pointer.
        unsafe { *out = dec };
    }
    dec.decision
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boot0_for_chip(chip: u32) -> u32 {
        (chip << 20) | 0x0000_00a1
    }

    #[test]
    fn card_table_has_no_duplicate_pci_ids_and_fits_cap() {
        assert_eq!(gcl_rs_unlock_card_count() as usize, CARDS.len());
        assert_eq!(CARDS.len(), 87);
        assert!(CARDS.len() <= GCL_RS_UNLOCK_MAX_CARDS);
        for i in 0..CARDS.len() {
            for j in (i + 1)..CARDS.len() {
                assert_ne!(
                    CARDS[i].device, CARDS[j].device,
                    "duplicate PCI device ID {:#06x}",
                    CARDS[i].device
                );
            }
        }
    }

    #[test]
    fn supported_turing_ampere_ada_devices_match_expected_families() {
        let cases = [
            // Turing
            (0x1e04u16, 0x162u32, GCL_RS_UNLOCK_FAMILY_TU102, GCL_RS_UNLOCK_ARCH_TURING),
            (0x1e84, 0x164, GCL_RS_UNLOCK_FAMILY_TU102, GCL_RS_UNLOCK_ARCH_TURING),
            (0x1f08, 0x166, GCL_RS_UNLOCK_FAMILY_TU102, GCL_RS_UNLOCK_ARCH_TURING),
            // Ampere
            (0x2204, 0x172, GCL_RS_UNLOCK_FAMILY_GA10X, GCL_RS_UNLOCK_ARCH_AMPERE),
            (0x2414, 0x173, GCL_RS_UNLOCK_FAMILY_GA10X, GCL_RS_UNLOCK_ARCH_AMPERE),
            (0x2484, 0x174, GCL_RS_UNLOCK_FAMILY_GA10X, GCL_RS_UNLOCK_ARCH_AMPERE),
            (0x2504, 0x176, GCL_RS_UNLOCK_FAMILY_GA10X, GCL_RS_UNLOCK_ARCH_AMPERE),
            // Ada Lovelace
            (0x2684, 0x192, GCL_RS_UNLOCK_FAMILY_AD10X, GCL_RS_UNLOCK_ARCH_ADA),
            (0x2704, 0x193, GCL_RS_UNLOCK_FAMILY_AD10X, GCL_RS_UNLOCK_ARCH_ADA),
            (0x2782, 0x194, GCL_RS_UNLOCK_FAMILY_AD10X, GCL_RS_UNLOCK_ARCH_ADA),
            (0x2803, 0x196, GCL_RS_UNLOCK_FAMILY_AD10X, GCL_RS_UNLOCK_ARCH_ADA),
            (0x2882, 0x197, GCL_RS_UNLOCK_FAMILY_AD10X, GCL_RS_UNLOCK_ARCH_ADA),
        ];
        for (dev, exp_chip, exp_fam, exp_arch) in cases {
            let mut card = GclRsUnlockCard::default();
            assert_eq!(gcl_rs_unlock_find_card(dev, &mut card), 1);
            assert_eq!(card.device, dev);
            assert_eq!(card.chip, exp_chip);
            assert_eq!(card.family_id, exp_fam);
            assert_eq!(card.arch_id, exp_arch);
            assert_eq!(card.supported, 1);
            assert!((card.card_index as usize) < CARDS.len());
        }
    }

    #[test]
    fn hopper_blackwell_and_unknown_pci_ids_rejected_for_recipe_but_classified() {
        // Hopper H100 (GH100 = 0x180, PCI 0x2330)
        assert_eq!(gcl_rs_unlock_find_card(0x2330, core::ptr::null_mut()), 0);
        assert_eq!(
            gcl_rs_unlock_classify_arch(boot0_for_chip(0x180), 0x2330),
            GCL_RS_UNLOCK_ARCH_HOPPER
        );
        assert_eq!(gcl_rs_unlock_classify_arch(0, 0x2330), GCL_RS_UNLOCK_ARCH_HOPPER);

        // Blackwell B200 / RTX 5090 (GB100 = 0x1b0, GB202 = 0x1b2, PCI 0x2900 / 0x2b85)
        assert_eq!(gcl_rs_unlock_find_card(0x2900, core::ptr::null_mut()), 0);
        assert_eq!(gcl_rs_unlock_find_card(0x2b85, core::ptr::null_mut()), 0);
        assert_eq!(
            gcl_rs_unlock_classify_arch(boot0_for_chip(0x1b2), 0x2b85),
            GCL_RS_UNLOCK_ARCH_BLACKWELL
        );
        assert_eq!(
            gcl_rs_unlock_classify_arch(0, 0x2b85),
            GCL_RS_UNLOCK_ARCH_BLACKWELL
        );
        // Lean-verified regression: GB21x (0x2120_00a1) must classify as Blackwell even with RTX 3090 PCI ID.
        assert_eq!(chip_from_boot0(0x2120_00a1), 0x212);
        assert_eq!(
            gcl_rs_unlock_classify_arch(0x2120_00a1, 0x2204),
            GCL_RS_UNLOCK_ARCH_BLACKWELL
        );

        // Unknown / invalid PCI IDs
        for bad in [0x0000u16, 0x1234, 0xdead, 0xffff] {
            assert_eq!(gcl_rs_unlock_find_card(bad, core::ptr::null_mut()), 0);
            assert_eq!(
                gcl_rs_unlock_classify_arch(0, bad),
                GCL_RS_UNLOCK_ARCH_UNKNOWN
            );
        }
    }

    #[test]
    fn family_policies_match_expected_registers_and_booters() {
        let mut pol = GclRsUnlockFamilyPolicy::default();

        assert_eq!(gcl_rs_unlock_family_policy(GCL_RS_UNLOCK_FAMILY_TU102, &mut pol), 1);
        assert_eq!(pol.turing_layout, 1);
        assert_eq!(pol.feat_plm, GCL_RS_UNLOCK_TU102_FEAT_PLM_OFFSET);
        assert_eq!(pol.launch_mode, GCL_RS_UNLOCK_LAUNCH_DIRECT);
        assert_eq!(pol.booter_expect.ucode_id, 13);

        assert_eq!(gcl_rs_unlock_family_policy(GCL_RS_UNLOCK_FAMILY_GA100, &mut pol), 1);
        assert_eq!(pol.turing_layout, 0);
        assert_eq!(pol.has_loader, 1);
        assert_eq!(pol.booter_expect.image_size, 60160);

        assert_eq!(gcl_rs_unlock_family_policy(GCL_RS_UNLOCK_FAMILY_GA10X, &mut pol), 1);
        assert_eq!(pol.launch_mode, GCL_RS_UNLOCK_LAUNCH_HS);
        assert_eq!(pol.fwsec_version, 3);
        assert_eq!(pol.boot_size, 24576);

        assert_eq!(gcl_rs_unlock_family_policy(GCL_RS_UNLOCK_FAMILY_AD10X, &mut pol), 1);
        assert_eq!(pol.booter_expect.image_size, 0xde00);
        assert_eq!(pol.boot_size, 36864);

        assert_eq!(gcl_rs_unlock_family_policy(GCL_RS_UNLOCK_FAMILY_NONE, &mut pol), 0);
        assert_eq!(gcl_rs_unlock_family_policy(99, &mut pol), 0);
    }

    #[test]
    fn payload_validation_enforces_alignment_and_bounds() {
        let good_slots = [
            GclRsUnlockPayloadSlot { value_off: 0xf944, address_off: 0xf948 },
            GclRsUnlockPayloadSlot { value_off: 0xf95c, address_off: 0xf960 },
        ];
        let good_words = [
            GclRsUnlockPayloadWord { offset: 0x1100, value: 7 },
            GclRsUnlockPayloadWord { offset: 0xf9fc, value: 0x81ee },
        ];
        assert_eq!(
            gcl_rs_unlock_validate_payload(
                0xfa00,
                good_slots.as_ptr(),
                good_slots.len() as u32,
                good_words.as_ptr(),
                good_words.len() as u32
            ),
            GCL_RS_UNLOCK_OK
        );

        // Zero / oversized / misaligned image_size
        assert_eq!(
            validate_payload_slices(0, &good_slots, &good_words),
            GCL_RS_UNLOCK_ERR_SIZE
        );
        assert_eq!(
            validate_payload_slices(GCL_RS_UNLOCK_MAX_PAYLOAD_SIZE + 4, &good_slots, &good_words),
            GCL_RS_UNLOCK_ERR_SIZE
        );
        assert_eq!(
            validate_payload_slices(0xfa02, &good_slots, &good_words),
            GCL_RS_UNLOCK_ERR_ALIGNMENT
        );

        // Empty or >8 slots
        assert_eq!(
            validate_payload_slices(0xfa00, &[], &good_words),
            GCL_RS_UNLOCK_ERR_BOUNDS
        );
        let too_many_slots = [GclRsUnlockPayloadSlot { value_off: 4, address_off: 8 }; 9];
        assert_eq!(
            validate_payload_slices(0xfa00, &too_many_slots, &good_words),
            GCL_RS_UNLOCK_ERR_BOUNDS
        );

        // Out-of-bounds slot and word offsets
        let oob_slot = [GclRsUnlockPayloadSlot { value_off: 0xf9fd, address_off: 0 }];
        assert_eq!(
            validate_payload_slices(0xfa00, &oob_slot, &good_words),
            GCL_RS_UNLOCK_ERR_BOUNDS
        );
        let oob_word = [GclRsUnlockPayloadWord { offset: 0xf9fd, value: 1 }];
        assert_eq!(
            validate_payload_slices(0xfa00, &good_slots, &oob_word),
            GCL_RS_UNLOCK_ERR_BOUNDS
        );

        // Null pointer guards via FFI
        assert_eq!(
            gcl_rs_unlock_validate_payload(0xfa00, core::ptr::null(), 1, core::ptr::null(), 0),
            GCL_RS_UNLOCK_ERR_BOUNDS
        );
        assert_eq!(
            gcl_rs_unlock_validate_payload(0xfa00, good_slots.as_ptr(), 1, core::ptr::null(), 1),
            GCL_RS_UNLOCK_ERR_NULL
        );
    }

    #[test]
    fn booter_header_validation_accepts_valid_and_rejects_tampered() {
        let mut hdr = GclRsUnlockBooterHdr {
            magic: GCL_RS_UNLOCK_BOOTER_MAGIC,
            version: 1,
            ucode_id: 3,
            engine_id: 1,
            num_apps: 1,
            num_sigs: 2,
            sig_bytes: 768,
            hdr_sig_bytes: 768,
            image_size: 60416,
            os_code_off: 0,
            os_code_size: 256,
            os_data_off: 35328,
            os_data_size: 25088,
            app_code_off: 256,
            app_code_size: 35072,
            app_data_off: 256,
            app_data_size: 0,
            patch_loc: 35344,
        };
        let total = 72u64 + 60416 + 768;
        assert_eq!(
            gcl_rs_unlock_validate_booter_hdr(GCL_RS_UNLOCK_FAMILY_GA10X, &hdr, total),
            GCL_RS_UNLOCK_OK
        );
        // Wrong family (AD10X expects different geometry)
        assert_ne!(
            gcl_rs_unlock_validate_booter_hdr(GCL_RS_UNLOCK_FAMILY_AD10X, &hdr, total),
            GCL_RS_UNLOCK_OK
        );
        // Bad magic
        hdr.magic = 0xdead_beef;
        assert_eq!(
            gcl_rs_unlock_validate_booter_hdr(GCL_RS_UNLOCK_FAMILY_GA10X, &hdr, total),
            GCL_RS_UNLOCK_ERR_MAGIC
        );
        // Null header
        assert_eq!(
            gcl_rs_unlock_validate_booter_hdr(GCL_RS_UNLOCK_FAMILY_GA10X, core::ptr::null(), total),
            GCL_RS_UNLOCK_ERR_NULL
        );
    }

    #[test]
    fn safety_policy_checks_vendor_bar0_boot0_chip_and_wpr2() {
        let mut dec = GclRsUnlockDecision::default();

        // RTX 3090 (0x2204, GA102 = 0x172) locked with active WPR2 -> PROCEED + pre-FLR
        assert_eq!(
            gcl_rs_unlock_check_safety(
                0x10de,
                0x2204,
                boot0_for_chip(0x172),
                0x0100_0000,
                0x1111_1111,
                0x1,
                0x0000_5ff0,
                &mut dec
            ),
            GCL_RS_UNLOCK_DECISION_PROCEED
        );
        assert_eq!(dec.family_id, GCL_RS_UNLOCK_FAMILY_GA10X);
        assert_eq!(dec.needs_pre_flr, 1);

        // Already unlocked -> ALREADY_UNLOCKED
        assert_eq!(
            gcl_rs_unlock_check_safety(
                0x10de,
                0x2204,
                boot0_for_chip(0x172),
                0x0100_0000,
                GCL_RS_UNLOCK_SS0_UNLOCKED,
                GCL_RS_UNLOCK_SS1_UNLOCKED,
                0,
                &mut dec
            ),
            GCL_RS_UNLOCK_DECISION_ALREADY_UNLOCKED
        );

        // Non-NVIDIA vendor rejected
        assert_eq!(
            gcl_rs_unlock_check_safety(
                0x1002,
                0x2204,
                boot0_for_chip(0x172),
                0x0100_0000,
                0,
                0,
                0,
                &mut dec
            ),
            GCL_RS_UNLOCK_DECISION_INVALID_VENDOR
        );

        // Undersized BAR0 rejected
        assert_eq!(
            gcl_rs_unlock_check_safety(
                0x10de,
                0x2204,
                boot0_for_chip(0x172),
                GCL_RS_UNLOCK_MIN_BAR0_LEN - 1,
                0,
                0,
                0,
                &mut dec
            ),
            GCL_RS_UNLOCK_DECISION_INVALID_BAR0
        );

        // Invalid BOOT0 (0 or 0xffffffff) rejected
        assert_eq!(
            gcl_rs_unlock_check_safety(0x10de, 0x2204, 0xffff_ffff, 0x0100_0000, 0, 0, 0, &mut dec),
            GCL_RS_UNLOCK_DECISION_INVALID_BOOT0
        );

        // Chip mismatch (PCI ID says GA102 0x172, BOOT0 says AD102 0x192) rejected
        assert_eq!(
            gcl_rs_unlock_check_safety(
                0x10de,
                0x2204,
                boot0_for_chip(0x192),
                0x0100_0000,
                0,
                0,
                0,
                &mut dec
            ),
            GCL_RS_UNLOCK_DECISION_CHIP_MISMATCH
        );

        // Hopper & Blackwell safely blocked as UNSUPPORTED_ARCH
        assert_eq!(
            gcl_rs_unlock_check_safety(
                0x10de,
                0x2330,
                boot0_for_chip(0x180),
                0x0100_0000,
                0,
                0,
                0,
                &mut dec
            ),
            GCL_RS_UNLOCK_DECISION_UNSUPPORTED_ARCH
        );
        assert_eq!(dec.arch_id, GCL_RS_UNLOCK_ARCH_HOPPER);

        assert_eq!(
            gcl_rs_unlock_check_safety(
                0x10de,
                0x2b85,
                boot0_for_chip(0x1b2),
                0x0100_0000,
                0,
                0,
                0,
                &mut dec
            ),
            GCL_RS_UNLOCK_DECISION_UNSUPPORTED_ARCH
        );
        assert_eq!(dec.arch_id, GCL_RS_UNLOCK_ARCH_BLACKWELL);
    }
}
