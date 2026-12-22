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
    pub pad: u32,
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
    qmd[32] = spec.cb0_va as u32;
    qmd[33] = ((spec.cb0_va >> 32) as u32) | (1u32 << 18) | ((GCL_UM_CB0_SIZE_BYTES / 16) << 19);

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
            pad: 0,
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
}
