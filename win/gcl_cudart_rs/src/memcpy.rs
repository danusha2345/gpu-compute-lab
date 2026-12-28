//! `cudaMemcpyKind` validation/routing, staging chunk math, P2P & log-doubling `cudaMemset` planners.

pub const CUDA_MEMCPY_HOST_TO_HOST: i32 = 0;
pub const CUDA_MEMCPY_HOST_TO_DEVICE: i32 = 1;
pub const CUDA_MEMCPY_DEVICE_TO_HOST: i32 = 2;
pub const CUDA_MEMCPY_DEVICE_TO_DEVICE: i32 = 3;
pub const CUDA_MEMCPY_DEFAULT: i32 = 4;

pub const MEMCPY_ROUTE_INVALID: i32 = -1;
pub const MEMCPY_ROUTE_H2H: i32 = 0;
pub const MEMCPY_ROUTE_H2D: i32 = 1;
pub const MEMCPY_ROUTE_D2H: i32 = 2;
pub const MEMCPY_ROUTE_D2D_HW: i32 = 3;

pub const XFER_CHUNK_MAX: usize = 64 << 20;
pub const P2P_CHUNK_CAP: usize = 15 << 20;
pub const PAGE_SIZE: usize = 4096;
pub const PIN_MAX_BYTES: usize = 64 << 20;

/// Validate `cudaMemcpyKind` (0..=4).
pub const fn is_valid_memcpy_kind(kind: i32) -> bool {
    kind >= CUDA_MEMCPY_HOST_TO_HOST && kind <= CUDA_MEMCPY_DEFAULT
}

/// Resolve the concrete copy route from `(kind, dst_is_dev, src_is_dev, hw_ready)`.
/// Preserves UVA/pointer-based routing for valid kinds while rejecting out-of-range kinds.
pub const fn route_memcpy(kind: i32, dst_is_dev: bool, src_is_dev: bool, hw_ready: bool) -> i32 {
    if !is_valid_memcpy_kind(kind) {
        return MEMCPY_ROUTE_INVALID;
    }
    if dst_is_dev && !src_is_dev {
        MEMCPY_ROUTE_H2D
    } else if src_is_dev && !dst_is_dev {
        MEMCPY_ROUTE_D2H
    } else if src_is_dev && dst_is_dev && hw_ready {
        MEMCPY_ROUTE_D2D_HW
    } else {
        MEMCPY_ROUTE_H2H
    }
}

/// Next chunk size for staged H2D / D2H transfers (clamped to 64 MiB).
pub const fn next_xfer_chunk(remaining: usize) -> usize {
    if remaining > XFER_CHUNK_MAX {
        XFER_CHUNK_MAX
    } else {
        remaining
    }
}

/// Align host pinned allocation size up to 4096 bytes (minimum 4096 bytes).
/// Returns 0 on overflow.
pub const fn align_host_alloc_size(size: usize) -> usize {
    let base = if size == 0 { PAGE_SIZE } else { size };
    match base.checked_add(PAGE_SIZE - 1) {
        Some(v) => v & !(PAGE_SIZE - 1),
        None => 0,
    }
}

/// Staging plan for cross-GPU `cudaMemcpyPeer`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct P2pStagingPlan {
    pub buf_sz: usize,
    pub alloc_sz: usize,
    pub use_double_buf: i32,
}

pub const fn plan_p2p_staging(count: usize) -> P2pStagingPlan {
    let buf_sz = if count < P2P_CHUNK_CAP { count } else { P2P_CHUNK_CAP };
    let alloc_sz = if buf_sz == 0 {
        0
    } else {
        match buf_sz.checked_add(PAGE_SIZE - 1) {
            Some(v) => v & !(PAGE_SIZE - 1),
            None => 0,
        }
    };
    let use_double_buf = if count > buf_sz { 1 } else { 0 };
    P2pStagingPlan {
        buf_sz,
        alloc_sz,
        use_double_buf,
    }
}

/// Compute initial seed size for log-doubling D2D `cudaMemset`.
/// Returns 0 when host-fallback path should be used (`!hw_ready || count < 64`).
pub const fn memset_d2d_seed_size(count: usize, hw_ready: bool) -> usize {
    if !hw_ready || count < 64 {
        return 0;
    }
    if count < 4096 {
        count & !15usize
    } else {
        4096
    }
}

/// Next 16-byte-aligned doubling step for `cudaMemset`, or 0 when done.
pub const fn memset_d2d_next_step(count: usize, filled: usize) -> usize {
    if filled == 0 || filled >= count {
        return 0;
    }
    let rem = count - filled;
    let raw = if rem < filled { rem } else { filled };
    raw & !15usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memcpy_kind_validation_and_routing() {
        assert!(is_valid_memcpy_kind(CUDA_MEMCPY_HOST_TO_HOST));
        assert!(is_valid_memcpy_kind(CUDA_MEMCPY_DEFAULT));
        assert!(!is_valid_memcpy_kind(-1));
        assert!(!is_valid_memcpy_kind(5));

        assert_eq!(route_memcpy(CUDA_MEMCPY_HOST_TO_DEVICE, true, false, true), MEMCPY_ROUTE_H2D);
        assert_eq!(route_memcpy(CUDA_MEMCPY_DEVICE_TO_HOST, false, true, true), MEMCPY_ROUTE_D2H);
        assert_eq!(route_memcpy(CUDA_MEMCPY_DEVICE_TO_DEVICE, true, true, true), MEMCPY_ROUTE_D2D_HW);
        assert_eq!(route_memcpy(CUDA_MEMCPY_DEVICE_TO_DEVICE, true, true, false), MEMCPY_ROUTE_H2H);
        assert_eq!(route_memcpy(CUDA_MEMCPY_HOST_TO_HOST, false, false, true), MEMCPY_ROUTE_H2H);
        assert_eq!(route_memcpy(CUDA_MEMCPY_DEFAULT, true, false, true), MEMCPY_ROUTE_H2D);
        assert_eq!(route_memcpy(99, true, false, true), MEMCPY_ROUTE_INVALID);
    }

    #[test]
    fn chunking_and_host_alignment() {
        assert_eq!(next_xfer_chunk(1024), 1024);
        assert_eq!(next_xfer_chunk(XFER_CHUNK_MAX), XFER_CHUNK_MAX);
        assert_eq!(next_xfer_chunk(XFER_CHUNK_MAX + 123), XFER_CHUNK_MAX);

        assert_eq!(align_host_alloc_size(0), 4096);
        assert_eq!(align_host_alloc_size(1), 4096);
        assert_eq!(align_host_alloc_size(4096), 4096);
        assert_eq!(align_host_alloc_size(4097), 8192);
        assert_eq!(align_host_alloc_size(usize::MAX), 0);
    }

    #[test]
    fn p2p_staging_and_memset_doubling() {
        let small = plan_p2p_staging(1 << 20);
        assert_eq!(small.buf_sz, 1 << 20);
        assert_eq!(small.alloc_sz, 1 << 20);
        assert_eq!(small.use_double_buf, 0);

        let large = plan_p2p_staging(32 << 20);
        assert_eq!(large.buf_sz, P2P_CHUNK_CAP);
        assert_eq!(large.alloc_sz, P2P_CHUNK_CAP);
        assert_eq!(large.use_double_buf, 1);

        assert_eq!(memset_d2d_seed_size(32, true), 0);
        assert_eq!(memset_d2d_seed_size(4096, false), 0);
        assert_eq!(memset_d2d_seed_size(100, true), 96);
        assert_eq!(memset_d2d_seed_size(1 << 20, true), 4096);

        let total = 16 * 1024;
        let mut filled = memset_d2d_seed_size(total, true);
        let mut steps = 0;
        while filled < total {
            let s = memset_d2d_next_step(total, filled);
            assert!(s > 0 && s % 16 == 0);
            filled += s;
            steps += 1;
        }
        assert_eq!(filled, total);
        assert_eq!(steps, 2); // 4096 -> 8192 -> 16384
    }
}
