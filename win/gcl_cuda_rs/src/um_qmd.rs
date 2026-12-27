//! Pure `no_std` user-mode QMDv3/CB0 batch node builder, Bloom filter, and P2P chunk helper.
//!
//! Mirrors `win/gcl_kmdf/gcl_nvcuda.c` lines 787–862, 2587–2592, and 3764–3773 bit-for-bit.

use crate::qmd_v3::{apply_qmd_prefetch, smem_cfg_for_bytes};

const GCL_CB_MAX_BYTES: u32 = 65_536;
const GCL_UM_CB0_HEADER_BYTES: usize = 0x160;
const GCL_UM_CB0_SIZE_BYTES: u32 = 0x160 + 4096;

#[inline]
const fn nz1(v: u32) -> u32 {
    if v != 0 { v } else { 1 }
}

/// Complete description of one user-mode GPFIFO batch QMDv3 node.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct UmQmdNodeSpec {
    pub block: [u32; 3],
    pub grid: [u32; 3],
    pub shared_bytes: u32,
    pub regs_packed: u32,
    pub lmem_bytes: u32,
    pub max_smem: u32,
    pub target_smem_cfg: u32,
    pub data_dirty: u32,
    pub is_first: u32,
    pub is_last: u32,
    pub sass_ver: u32,
    pub cb0_va: u64,
    pub next_qmd_va: u64,
    pub sem_va: u64,
    pub sem_tag: u32,
    pub code_bytes: u32,
    pub code_va: u64,
    pub cb2_va: u64,
    pub cb2_bytes: u32,
    pub cb3_bytes: u32,
    pub cb3_va: u64,
    pub cb4_va: u64,
    pub cb4_bytes: u32,
    pub cb0_size_bytes: u32,
}

const _: () = {
    assert!(core::mem::size_of::<UmQmdNodeSpec>() == 144);
};

/// Writes the CB0 header (`cb[0..17]`), zeroes the header + trailing 256B padding after `params`.
pub fn fill_um_cb0(
    cb_bytes: &mut [u8],
    block: [u32; 3],
    grid: [u32; 3],
    va_cb: u64,
    params: &[u8],
) -> bool {
    if cb_bytes.len() < GCL_UM_CB0_HEADER_BYTES {
        return false;
    }
    cb_bytes[..GCL_UM_CB0_HEADER_BYTES].fill(0);
    let write_u32 = |buf: &mut [u8], word_idx: usize, val: u32| {
        let off = word_idx * 4;
        buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
    };
    write_u32(cb_bytes, 0, nz1(block[0]));
    write_u32(cb_bytes, 1, nz1(block[1]));
    write_u32(cb_bytes, 2, nz1(block[2]));
    write_u32(cb_bytes, 3, nz1(grid[0]));
    write_u32(cb_bytes, 4, nz1(grid[1]));
    write_u32(cb_bytes, 5, nz1(grid[2]));
    write_u32(cb_bytes, 6, 0xFE00_0000);
    write_u32(cb_bytes, 8, 0xFF00_0000);
    write_u32(cb_bytes, 10, 0x00FF_FDC0);
    write_u32(cb_bytes, 16, va_cb as u32);
    write_u32(cb_bytes, 17, (va_cb >> 32) as u32);

    let plen = params.len();
    if plen > 0 && plen <= 4096 {
        let need = GCL_UM_CB0_HEADER_BYTES + plen;
        if cb_bytes.len() < need {
            return false;
        }
        cb_bytes[GCL_UM_CB0_HEADER_BYTES..need].copy_from_slice(params);
        let pad_end = (plen.saturating_add(255) & !255).min(4096);
        if pad_end > plen && cb_bytes.len() >= GCL_UM_CB0_HEADER_BYTES + pad_end {
            cb_bytes[GCL_UM_CB0_HEADER_BYTES + plen..GCL_UM_CB0_HEADER_BYTES + pad_end].fill(0);
        }
    }
    true
}

/// Builds a 64-word user-mode batch QMDv3 descriptor matching `gcl_nvcuda.c:805-862`.
pub fn build_um_qmd_node(qmd: &mut [u32; 64], spec: &UmQmdNodeSpec) {
    qmd.fill(0);

    let bx = nz1(spec.block[0]);
    let by = nz1(spec.block[1]);
    let bz = nz1(spec.block[2]);
    let gx = nz1(spec.grid[0]);
    let gy = nz1(spec.grid[1]);
    let gz = nz1(spec.grid[2]);

    let raw_regs = spec.regs_packed & 0xFF;
    let regs = raw_regs.clamp(16, 255);
    let barriers = ((spec.regs_packed >> 8) & 0x1F).clamp(1, 16);
    let max_smem = if spec.max_smem != 0 {
        spec.max_smem
    } else {
        102_400
    };
    let max_smem_cfg = smem_cfg_for_bytes(max_smem);
    let smem_aligned = spec.shared_bytes.saturating_add(255) & !255;
    let smem_cfg = smem_cfg_for_bytes(smem_aligned);

    qmd[4] = 1u32 << 6;
    qmd[5] = if spec.is_first != 0 {
        if spec.data_dirty != 0 {
            0x3Fu32 << 26
        } else {
            0x28u32 << 26
        }
    } else {
        0x08u32 << 26
    };
    qmd[11] = (if spec.is_last != 0 { 1u32 << 16 } else { 0 }) | (1u32 << 26);
    qmd[12] = gx;
    qmd[13] = gy;
    qmd[14] = gz;
    if spec.is_last == 0 && spec.next_qmd_va != 0 {
        qmd[15] = (spec.next_qmd_va >> 8) as u32;
        qmd[16] = 1u32 | (1u32 << 1) | (1u32 << 4);
    }
    qmd[17] = (smem_aligned & 0x3_FFFF) | (smem_cfg << 18) | (max_smem_cfg << 25);
    qmd[18] = (3u32 << 4) | (bx << 16);
    qmd[19] = by | (bz << 16);
    qmd[20] = 1u32 | (regs << 8) | (spec.target_smem_cfg << 17);
    qmd[23] = barriers << 27;
    if spec.is_last != 0 && spec.sem_va != 0 {
        qmd[24] = spec.sem_va as u32;
        qmd[25] = ((spec.sem_va >> 32) as u32) | (1u32 << 19) | (1u32 << 23) | (1u32 << 30);
        qmd[26] = spec.sem_tag;
    }
    let cb0_sz = if spec.cb0_size_bytes != 0 {
        spec.cb0_size_bytes.min(GCL_CB_MAX_BYTES)
    } else {
        GCL_UM_CB0_SIZE_BYTES
    };
    qmd[32] = spec.cb0_va as u32;
    qmd[33] = ((spec.cb0_va >> 32) as u32) | (1u32 << 18) | ((cb0_sz.saturating_add(15) / 16) << 19);

    if spec.cb2_va != 0 && spec.cb2_bytes > 0 && spec.cb2_bytes <= GCL_CB_MAX_BYTES {
        let u = spec.cb2_bytes.saturating_add(15) / 16;
        qmd[20] |= 1u32 << 2;
        qmd[36] = spec.cb2_va as u32;
        qmd[37] = ((spec.cb2_va >> 32) as u32) | (1u32 << 18) | (u << 19);
    }
    if spec.cb3_va != 0 && spec.cb3_bytes > 0 && spec.cb3_bytes <= GCL_CB_MAX_BYTES {
        let u = spec.cb3_bytes.saturating_add(15) / 16;
        qmd[20] |= 1u32 << 3;
        qmd[38] = spec.cb3_va as u32;
        qmd[39] = ((spec.cb3_va >> 32) as u32) | (1u32 << 18) | (u << 19);
    }
    if spec.cb4_va != 0 && spec.cb4_bytes > 0 && spec.cb4_bytes <= GCL_CB_MAX_BYTES {
        let u = spec.cb4_bytes.saturating_add(15) / 16;
        qmd[20] |= 1u32 << 4;
        qmd[40] = spec.cb4_va as u32;
        qmd[41] = ((spec.cb4_va >> 32) as u32) | (1u32 << 18) | (u << 19);
    }
    qmd[48] = spec.code_va as u32;
    qmd[49] = (spec.code_va >> 32) as u32;
    qmd[50] = if spec.lmem_bytes != 0 {
        spec.lmem_bytes.saturating_add(0x240 + 31) & !31 & 0x00FF_FFFF
    } else {
        0
    };
    qmd[51] = (if spec.sass_ver != 0 {
        spec.sass_ver
    } else {
        0x86
    }) << 24;
    apply_qmd_prefetch(qmd, spec.code_va, spec.code_bytes);
}

/// Inserts a 64-bit hash into the 128-bit 4-probe Bloom filter.
#[inline]
pub fn bloom_add(b: &mut [u64; 2], h: u64) {
    b[0] |= (1u64 << (h & 63)) | (1u64 << ((h >> 6) & 63));
    b[1] |= (1u64 << ((h >> 12) & 63)) | (1u64 << ((h >> 18) & 63));
}

/// Queries the 128-bit 4-probe Bloom filter (false positives possible, zero false negatives).
#[inline]
pub fn bloom_may_have(b: &[u64; 2], h: u64) -> bool {
    let m0 = (1u64 << (h & 63)) | (1u64 << ((h >> 6) & 63));
    let m1 = (1u64 << ((h >> 12) & 63)) | (1u64 << ((h >> 18) & 63));
    (b[0] & m0) == m0 && (b[1] & m1) == m1
}

/// Absorbs tiny trailing tails (<= 4 KiB) into the final pinned P2P DMA chunk.
#[inline]
pub const fn peer_chunk(remaining: usize, stride: usize, pinned: bool, max_chunk: usize) -> usize {
    if remaining <= stride {
        remaining
    } else if pinned && remaining <= max_chunk && remaining - stride <= 4096 {
        remaining
    } else {
        stride
    }
}

/// ABI mirror of `gcl_uva_pin` in `win/gcl_kmdf/gcl_nvcuda.c` (40 bytes on x64).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclUvaPin {
    pub host: u64,
    pub len: u64,
    pub gpu_va: u64,
    pub dev: i32,
    pub used: i32,
    pub flags: u32,
    pub _pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclUvaPin>() == 40);
};

#[inline]
fn try_map_uva_slot(
    params: &mut [u8],
    off: usize,
    pins: &[GclUvaPin],
    dev: i32,
    host_lo: u64,
    host_hi: u64,
) -> i32 {
    let Some(slot) = params.get_mut(off..off + 8) else {
        return 0;
    };
    let mut b = [0u8; 8];
    b.copy_from_slice(slot);
    let raw = u64::from_le_bytes(b);
    // Never double-translate a pointer that is already a GPU VA on this device.
    for pin in pins {
        if pin.used != 0
            && pin.dev == dev
            && raw >= pin.gpu_va
            && raw.wrapping_sub(pin.gpu_va) < pin.len
        {
            return 0;
        }
    }
    if raw >= host_lo && raw < host_hi {
        // Pass 1: same-device registered host mapping (`cuMemAllocHost` / `cuMemHostRegister`).
        for pin in pins {
            if pin.used != 0
                && pin.dev == dev
                && raw >= pin.host
                && raw.wrapping_sub(pin.host) < pin.len
            {
                let mapped = pin.gpu_va.wrapping_add(raw.wrapping_sub(pin.host));
                slot.copy_from_slice(&mapped.to_le_bytes());
                return 1;
            }
        }
        // Pass 2a: cross-device portable host mapping (`CU_MEMHOSTREGISTER_PORTABLE = 1`).
        for pin in pins {
            if pin.used != 0
                && pin.dev != dev
                && (pin.flags & 1) != 0
                && raw >= pin.host
                && raw.wrapping_sub(pin.host) < pin.len
            {
                return -1;
            }
        }
    }
    // Pass 2b: cross-device portable GPU-VA mapping (`cuMemHostGetDevicePointer` on another GPU).
    for pin in pins {
        if pin.used != 0
            && pin.dev != dev
            && (pin.flags & 1) != 0
            && pin.gpu_va != 0
            && raw >= pin.gpu_va
            && raw.wrapping_sub(pin.gpu_va) < pin.len
        {
            return -1;
        }
    }
    0
}

/// Automatically translates 8-byte kernel parameters holding pinned host VAs
/// (`cuMemAllocHost` / `cuMemHostRegister`) into their per-device GPU VAs.
/// Returns the number of translated slots, or `-1` if a cross-device portable
/// host pointer needs lazy mapping on `dev`.
pub fn translate_uva_host_params(
    params: &mut [u8],
    kparams: &[crate::elf_info::GclKernelParam],
    pins: &[GclUvaPin],
    dev: i32,
    host_lo: u64,
    host_hi: u64,
) -> i32 {
    if pins.is_empty() || host_lo >= host_hi || params.len() < 8 {
        return 0;
    }
    let mut translated = 0i32;
    if !kparams.is_empty() {
        for kp in kparams {
            if kp.sz != 8 {
                continue;
            }
            let off = kp.off as usize;
            let Some(end) = off.checked_add(8) else {
                continue;
            };
            if end > params.len() {
                continue;
            }
            let r = try_map_uva_slot(params, off, pins, dev, host_lo, host_hi);
            if r < 0 {
                return -1;
            }
            translated = translated.saturating_add(r);
        }
    } else {
        let mut off = 0usize;
        while off + 8 <= params.len() {
            let r = try_map_uva_slot(params, off, pins, dev, host_lo, host_hi);
            if r < 0 {
                return -1;
            }
            translated = translated.saturating_add(r);
            off += 8;
        }
    }
    translated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn um_cb0_and_padding() {
        let mut cb = [0xAAu8; 0x160 + 512];
        let params = [1u8, 2, 3, 4, 5];
        assert!(fill_um_cb0(&mut cb, [0, 32, 1], [4, 0, 2], 0x80_4041_0000, &params));
        assert_eq!(u32::from_le_bytes(cb[0..4].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(cb[4..8].try_into().unwrap()), 32);
        assert_eq!(u32::from_le_bytes(cb[12..16].try_into().unwrap()), 4);
        assert_eq!(u32::from_le_bytes(cb[64..68].try_into().unwrap()), 0x4041_0000);
        assert_eq!(u32::from_le_bytes(cb[68..72].try_into().unwrap()), 0x80);
        assert_eq!(&cb[0x160..0x165], &params);
        assert!(cb[0x165..0x260].iter().all(|&x| x == 0));
        assert!(cb[0x260..].iter().all(|&x| x == 0xAA));
    }

    #[test]
    fn um_qmd_first_and_last_nodes() {
        let mut qmd = [0xFFFF_FFFFu32; 64];
        let spec = UmQmdNodeSpec {
            block: [256, 1, 1],
            grid: [16, 1, 1],
            shared_bytes: 8192,
            regs_packed: 40 | (2 << 8),
            lmem_bytes: 64,
            max_smem: 102_400,
            target_smem_cfg: 26,
            data_dirty: 1,
            is_first: 1,
            is_last: 0,
            sass_ver: 0x86,
            cb0_va: 0x80_4041_0000,
            next_qmd_va: 0x80_4049_1000,
            sem_va: 0x80_4040_C000,
            sem_tag: 12,
            code_bytes: 512,
            code_va: 0xBF80_6000_00,
            cb2_va: 0xBF80_4000_00,
            cb2_bytes: 32,
            cb3_bytes: 0,
            cb3_va: 0,
            cb4_va: 0xBF80_4200_00,
            cb4_bytes: 16,
            cb0_size_bytes: 0,
        };
        build_um_qmd_node(&mut qmd, &spec);
        assert_eq!(qmd[5], 0x3F << 26);
        assert_eq!(qmd[11], 1 << 26);
        assert_eq!(qmd[15], (spec.next_qmd_va >> 8) as u32);
        assert_eq!(qmd[16], 1 | (1 << 1) | (1 << 4));
        assert_eq!(qmd[24], 0);
        assert_eq!(qmd[20] & 0x1C, (1 << 2) | (1 << 4));
        assert_eq!(qmd[50], (64 + 0x240 + 31) & !31);
        assert_eq!(qmd[51] >> 24, 0x86);
        assert_eq!((qmd[51] >> 9) & 0x1FF, 2);

        let mut last = spec;
        last.is_first = 0;
        last.is_last = 1;
        build_um_qmd_node(&mut qmd, &last);
        assert_eq!(qmd[5], 0x08 << 26);
        assert_eq!(qmd[11], (1 << 16) | (1 << 26));
        assert_eq!(qmd[15], 0);
        assert_eq!(qmd[24], 0x4040_C000);
        assert_eq!(qmd[25], 0x80 | (1 << 19) | (1 << 23) | (1 << 30));
        assert_eq!(qmd[26], 12);
    }

    #[test]
    fn bloom_and_peer_chunk_semantics() {
        let mut b = [0u64; 2];
        let h1 = 0x0012_3456_789A_BCDE;
        let h2 = 0x00FE_DCBA_9876_5432;
        assert!(!bloom_may_have(&b, h1));
        bloom_add(&mut b, h1);
        assert!(bloom_may_have(&b, h1));
        assert!(!bloom_may_have(&b, h2));

        let max_c = 8 << 20;
        assert_eq!(peer_chunk(1000, 4096, false, max_c), 1000);
        assert_eq!(peer_chunk(1024 * 1024 + 4096, 1024 * 1024, true, max_c), 1024 * 1024 + 4096);
        assert_eq!(peer_chunk(1024 * 1024 + 4097, 1024 * 1024, true, max_c), 1024 * 1024);
        assert_eq!(peer_chunk(1024 * 1024 + 100, 1024 * 1024, false, max_c), 1024 * 1024);
    }

    #[test]
    fn translate_uva_host_params_semantics() {
        use crate::elf_info::GclKernelParam;
        let pins = [
            // Same-device flags=0 pin (cuMemAllocHost)
            GclUvaPin {
                host: 0x0080_08EC_C000,
                len: 4096,
                gpu_va: 0x0080_8021_0000,
                dev: 0,
                used: 1,
                flags: 0,
                _pad: 0,
            },
            // Other-device non-portable pin (must NOT match dev=0)
            GclUvaPin {
                host: 0x0080_0900_0000,
                len: 4096,
                gpu_va: 0x0080_9000_0000,
                dev: 1,
                used: 1,
                flags: 0,
                _pad: 0,
            },
            // Other-device portable pin (returns -1 signal)
            GclUvaPin {
                host: 0x0080_0A00_0000,
                len: 4096,
                gpu_va: 0x0080_A000_0000,
                dev: 1,
                used: 1,
                flags: 1,
                _pad: 0,
            },
        ];
        let lo = 0x0080_08EC_C000u64;
        let hi = 0x0080_0A00_1000u64;
        let kps = [
            GclKernelParam { ord: 0, off: 0, sz: 8 },
            GclKernelParam { ord: 1, off: 8, sz: 4 },
            GclKernelParam { ord: 2, off: 16, sz: 8 },
            GclKernelParam { ord: 3, off: 24, sz: 8 },
        ];

        // 1. Same-dev with +0x40 offset translates; 4-byte scalar & other-dev non-portable untouched.
        let mut p = [0u8; 32];
        p[0..8].copy_from_slice(&0x0080_08EC_C040u64.to_le_bytes());
        p[8..12].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        p[16..24].copy_from_slice(&0x0080_0900_0010u64.to_le_bytes());
        p[24..32].copy_from_slice(&0x0000_0019_0000_0000u64.to_le_bytes());
        assert_eq!(translate_uva_host_params(&mut p, &kps, &pins, 0, lo, hi), 1);
        assert_eq!(u64::from_le_bytes(p[0..8].try_into().unwrap()), 0x0080_8021_0040);
        assert_eq!(u32::from_le_bytes(p[8..12].try_into().unwrap()), 0x1234_5678);
        assert_eq!(u64::from_le_bytes(p[16..24].try_into().unwrap()), 0x0080_0900_0010);
        assert_eq!(u64::from_le_bytes(p[24..32].try_into().unwrap()), 0x0000_0019_0000_0000);

        // 2. Re-running on already-translated GPU VA is a no-op (never double-translates).
        assert_eq!(translate_uva_host_params(&mut p, &kps, &pins, 0, 0, u64::MAX), 0);
        assert_eq!(u64::from_le_bytes(p[0..8].try_into().unwrap()), 0x0080_8021_0040);

        // 3. Fast reject when outside [lo, hi).
        assert_eq!(translate_uva_host_params(&mut p, &kps, &pins, 0, 0x1000, 0x2000), 0);

        // 4. Cross-device portable pin returns -1.
        p[0..8].copy_from_slice(&0x0080_0A00_0020u64.to_le_bytes());
        assert_eq!(translate_uva_host_params(&mut p, &kps, &pins, 0, lo, hi), -1);

        // 5. Fallback scan when kparams is empty (extra-only launch).
        let mut p_extra = [0u8; 16];
        p_extra[8..16].copy_from_slice(&0x0080_08EC_C008u64.to_le_bytes());
        assert_eq!(translate_uva_host_params(&mut p_extra, &[], &pins, 0, lo, hi), 1);
        assert_eq!(u64::from_le_bytes(p_extra[8..16].try_into().unwrap()), 0x0080_8021_0008);
    }

    #[test]
    fn translate_uva_cross_device_portable_gpu_va() {
        use crate::elf_info::GclKernelParam;
        let pins = [
            // GPU 0 portable pin
            GclUvaPin {
                host: 0x0000_01C0_1000_0000,
                len: 4096,
                gpu_va: 0x0080_8021_0000,
                dev: 0,
                used: 1,
                flags: 1,
                _pad: 0,
            },
            // GPU 1 non-portable pin (must NOT trigger cross-device re-translation on dev 0)
            GclUvaPin {
                host: 0x0000_01C0_2000_0000,
                len: 4096,
                gpu_va: 0x0080_9000_0000,
                dev: 1,
                used: 1,
                flags: 0,
                _pad: 0,
            },
            // GPU 1 portable pin (GPU 1 VA passed as kernel arg to GPU 0 -> must return -1)
            GclUvaPin {
                host: 0x0000_01C0_3000_0000,
                len: 4096,
                gpu_va: 0x0080_A000_0000,
                dev: 1,
                used: 1,
                flags: 1,
                _pad: 0,
            },
        ];
        let host_lo = 0x0000_01C0_1000_0000u64;
        let host_hi = 0x0000_01C0_3000_1000u64;
        let kps = [GclKernelParam { ord: 0, off: 0, sz: 8 }];

        // 1. Cross-device portable GPU VA (outside [host_lo, host_hi)) triggers -1 slow path.
        let mut p = [0u8; 8];
        p.copy_from_slice(&0x0080_A000_0040u64.to_le_bytes());
        assert_eq!(translate_uva_host_params(&mut p, &kps, &pins, 0, host_lo, host_hi), -1);
        assert_eq!(u64::from_le_bytes(p), 0x0080_A000_0040);

        // 2. Cross-device non-portable GPU VA is left untouched (returns 0).
        p.copy_from_slice(&0x0080_9000_0040u64.to_le_bytes());
        assert_eq!(translate_uva_host_params(&mut p, &kps, &pins, 0, host_lo, host_hi), 0);

        // 3. Same-device portable GPU VA is already mapped for dev 0 (returns 0).
        p.copy_from_slice(&0x0080_8021_0040u64.to_le_bytes());
        assert_eq!(translate_uva_host_params(&mut p, &kps, &pins, 0, host_lo, host_hi), 0);
    }
}
