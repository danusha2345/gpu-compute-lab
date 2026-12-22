//! Pure `no_std` CUDA graph D2D/2D/zero-memset fusion planner.
//!
//! Mirrors `win/gcl_kmdf/gcl_nvcuda.c` lines 7003–7114 with overflow-safe
//! overlap detection and self-copy no-op elimination.

pub const FUSE_NONE: u32 = 0;
pub const FUSE_NOOP: u32 = 1;
pub const FUSE_LAUNCH: u32 = 2;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclFusePlan {
    pub action: u32,
    pub prog_id: u32,
    pub grid_x: u32,
    pub block_x: u32,
    pub param_bytes: u32,
    pub pad: u32,
    pub params: [u8; 32],
}

const _: () = {
    assert!(core::mem::size_of::<GclFusePlan>() == 56);
};

/// Plans fusion of a 16-byte-aligned same-device D2D 1D copy (`kind == 1`).
pub fn plan_fuse_d2d_1d(src_va: u64, dst_va: u64, len: u64) -> GclFusePlan {
    if len < 16 || ((src_va | dst_va | len) & 15) != 0 {
        return GclFusePlan::default();
    }
    let (Some(s_end), Some(d_end)) = (src_va.checked_add(len), dst_va.checked_add(len)) else {
        return GclFusePlan::default();
    };
    let n_vec = len / 16;
    if n_vec > u32::MAX as u64 {
        return GclFusePlan::default();
    }
    let overlap = dst_va != src_va && dst_va < s_end && src_va < d_end;
    if overlap {
        return GclFusePlan::default();
    }
    if dst_va == src_va {
        return GclFusePlan {
            action: FUSE_NOOP,
            ..GclFusePlan::default()
        };
    }
    let mut blocks = ((n_vec + 255) / 256) as u32;
    if blocks > 4096 {
        blocks = 4096;
    }
    if blocks == 0 {
        blocks = 1;
    }
    let mut params = [0u8; 32];
    params[0..8].copy_from_slice(&src_va.to_le_bytes());
    params[8..16].copy_from_slice(&dst_va.to_le_bytes());
    params[16..20].copy_from_slice(&(n_vec as u32).to_le_bytes());
    GclFusePlan {
        action: FUSE_LAUNCH,
        prog_id: 0xFFFF,
        grid_x: blocks,
        block_x: 256,
        param_bytes: 20,
        pad: 0,
        params,
    }
}

/// Plans fusion of a same-device pitched 2D D2D copy (`kind == 14`, `uc == 0x22`).
pub fn plan_fuse_d2d_2d(
    src_va: u64,
    dst_va: u64,
    sp: u32,
    dp: u32,
    w: u32,
    h: u32,
) -> GclFusePlan {
    if w == 0 || h == 0 || w > sp || w > dp {
        return GclFusePlan::default();
    }
    let Some(s_span) = ((h as u64 - 1).checked_mul(sp as u64)).and_then(|v| v.checked_add(w as u64)) else {
        return GclFusePlan::default();
    };
    let Some(d_span) = ((h as u64 - 1).checked_mul(dp as u64)).and_then(|v| v.checked_add(w as u64)) else {
        return GclFusePlan::default();
    };
    let (Some(s_end), Some(d_end)) = (src_va.checked_add(s_span), dst_va.checked_add(d_span)) else {
        return GclFusePlan::default();
    };
    let safe = d_end <= src_va || s_end <= dst_va || (dst_va == src_va && dp == sp);
    if !safe {
        return GclFusePlan::default();
    }
    if dst_va == src_va && dp == sp {
        return GclFusePlan {
            action: FUSE_NOOP,
            ..GclFusePlan::default()
        };
    }
    let bits = src_va | dst_va | (sp as u64) | (dp as u64) | (w as u64);
    let epr = if (bits & 15) == 0 {
        (w as u64) >> 4
    } else if (bits & 3) == 0 {
        (w as u64) >> 2
    } else {
        w as u64
    };
    let Some(tot) = epr.checked_mul(h as u64) else {
        return GclFusePlan::default();
    };
    let mut blocks = (tot.saturating_add(255) / 256) as u32;
    if blocks > 4096 {
        blocks = 4096;
    }
    if blocks == 0 {
        blocks = 1;
    }
    let mut params = [0u8; 32];
    params[0..8].copy_from_slice(&src_va.to_le_bytes());
    params[8..16].copy_from_slice(&dst_va.to_le_bytes());
    params[16..20].copy_from_slice(&sp.to_le_bytes());
    params[20..24].copy_from_slice(&dp.to_le_bytes());
    params[24..28].copy_from_slice(&w.to_le_bytes());
    params[28..32].copy_from_slice(&h.to_le_bytes());
    GclFusePlan {
        action: FUSE_LAUNCH,
        prog_id: 0xFFFE,
        grid_x: blocks,
        block_x: 256,
        param_bytes: 32,
        pad: 0,
        params,
    }
}

/// Plans fusion of a zero-value 1D memset (`kind == 4/7/8`, `h <= 1`) using the zero ring bank.
pub fn plan_fuse_zero_memset(
    zero_src_va: u64,
    dst_va: u64,
    len_bytes: u64,
    max_zero_bytes: u64,
) -> GclFusePlan {
    if zero_src_va == 0 || len_bytes < 16 || len_bytes > max_zero_bytes || ((dst_va | len_bytes) & 15) != 0 {
        return GclFusePlan::default();
    }
    plan_fuse_d2d_1d(zero_src_va, dst_va, len_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuse_d2d_1d_checks_alignment_overlap_and_self_copy() {
        assert_eq!(plan_fuse_d2d_1d(0x1000, 0x2000, 15).action, FUSE_NONE);
        assert_eq!(plan_fuse_d2d_1d(0x1004, 0x2000, 32).action, FUSE_NONE);
        assert_eq!(plan_fuse_d2d_1d(0x1000, 0x1010, 64).action, FUSE_NONE); // overlap
        assert_eq!(plan_fuse_d2d_1d(u64::MAX - 16, 0x2000, 32).action, FUSE_NONE); // overflow
        assert_eq!(plan_fuse_d2d_1d(0x1000, 0x1000, 64).action, FUSE_NOOP);

        let p = plan_fuse_d2d_1d(0x1000, 0x4000, 16 * 512);
        assert_eq!(p.action, FUSE_LAUNCH);
        assert_eq!(p.prog_id, 0xFFFF);
        assert_eq!(p.grid_x, 2);
        assert_eq!(p.param_bytes, 20);
        assert_eq!(u32::from_le_bytes(p.params[16..20].try_into().unwrap()), 512);
    }

    #[test]
    fn fuse_d2d_2d_and_zero_memset() {
        assert_eq!(plan_fuse_d2d_2d(0x1000, 0x2000, 64, 64, 80, 4).action, FUSE_NONE);
        assert_eq!(plan_fuse_d2d_2d(0x1000, 0x1000, 64, 64, 32, 4).action, FUSE_NOOP);
        assert_eq!(plan_fuse_d2d_2d(0x1000, 0x1020, 64, 64, 64, 4).action, FUSE_NONE);

        let p = plan_fuse_d2d_2d(0x1000, 0x4000, 64, 128, 64, 16);
        assert_eq!(p.action, FUSE_LAUNCH);
        assert_eq!(p.prog_id, 0xFFFE);
        assert_eq!(p.grid_x, 1); // 64/16 * 16 = 64 <= 256
        assert_eq!(p.param_bytes, 32);

        assert_eq!(plan_fuse_zero_memset(0, 0x4000, 64, 4096).action, FUSE_NONE);
        assert_eq!(plan_fuse_zero_memset(0x9000, 0x4000, 8192, 4096).action, FUSE_NONE);
        let z = plan_fuse_zero_memset(0x9000, 0x4000, 4096, 4096);
        assert_eq!(z.action, FUSE_LAUNCH);
        assert_eq!(z.prog_id, 0xFFFF);
    }
}
