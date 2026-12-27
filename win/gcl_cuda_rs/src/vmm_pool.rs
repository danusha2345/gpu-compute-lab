//! Pure `no_std` CUDA Virtual Memory Management (VMM) validation & granularity planning.
//!
//! Mirrors `cuMemGetAllocationGranularity`, `cuMemAddressReserve`, `cuMemCreate`,
//! `cuMemMap`, and `cuMemUnmap` in `win/gcl_kmdf/gcl_nvcuda.c` (universal 2 MiB granularity).

pub const VMM_GRANULARITY: u64 = 0x20_0000; // 2 MiB
pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;

pub const CU_MEM_ALLOC_GRANULARITY_MINIMUM: u32 = 0;
pub const CU_MEM_ALLOC_GRANULARITY_RECOMMENDED: u32 = 1;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmReserveCheck {
    pub size: u64,
    pub alignment: u64,
    pub addr: u64,
    pub flags: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmMapCheck {
    pub ptr: u64,
    pub size: u64,
    pub offset: u64,
    pub handle_size: u64,
    pub res_base: u64,
    pub res_size: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmGranularityOut {
    pub granularity: u64,
    pub status: i32,
    pub _pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<VmmReserveCheck>() == 32);
    assert!(core::mem::size_of::<VmmMapCheck>() == 48);
    assert!(core::mem::size_of::<VmmGranularityOut>() == 16);
};

impl VmmGranularityOut {
    pub const fn for_option(option: u32) -> Self {
        let g = vmm_granularity_bytes(option);
        Self {
            granularity: g,
            status: if g != 0 {
                CUDA_SUCCESS
            } else {
                CUDA_ERROR_INVALID_VALUE
            },
            _pad: 0,
        }
    }
}

/// Returns the VMM allocation granularity in bytes (`2 MiB` = `0x20_0000`) for
/// `MINIMUM` (0) or `RECOMMENDED` (1), and `0` for any invalid option.
pub const fn vmm_granularity_bytes(option: u32) -> u64 {
    match option {
        CU_MEM_ALLOC_GRANULARITY_MINIMUM | CU_MEM_ALLOC_GRANULARITY_RECOMMENDED => VMM_GRANULARITY,
        _ => 0,
    }
}

/// Validates `cuMemAddressReserve(ptr, size, alignment, addr, flags)` arguments.
/// Returns `CUDA_SUCCESS` (`0`) or `CUDA_ERROR_INVALID_VALUE` (`1`).
pub const fn validate_vmm_reserve(size: u64, alignment: u64, addr: u64, flags: u64) -> i32 {
    if flags != 0 || size == 0 || (size & (VMM_GRANULARITY - 1)) != 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if alignment != 0 && !alignment.is_power_of_two() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if addr != 0 {
        let eff_align = if alignment > VMM_GRANULARITY {
            alignment
        } else {
            VMM_GRANULARITY
        };
        if (addr & (eff_align - 1)) != 0 {
            return CUDA_ERROR_INVALID_VALUE;
        }
        if addr.checked_add(size).is_none() {
            return CUDA_ERROR_INVALID_VALUE;
        }
    }
    CUDA_SUCCESS
}

/// Validates `cuMemMap` arguments against both the VA reservation `[res_base, res_base + res_size)`
/// and physical handle extent `[0, handle_size)` using overflow-safe arithmetic.
pub const fn validate_vmm_map(
    ptr: u64,
    size: u64,
    offset: u64,
    handle_size: u64,
    res_base: u64,
    res_size: u64,
) -> i32 {
    if ptr == 0 || size == 0 || handle_size == 0 || res_base == 0 || res_size == 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if ((ptr | size | offset) & (VMM_GRANULARITY - 1)) != 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let Some(ptr_end) = ptr.checked_add(size) else {
        return CUDA_ERROR_INVALID_VALUE;
    };
    let Some(res_end) = res_base.checked_add(res_size) else {
        return CUDA_ERROR_INVALID_VALUE;
    };
    if ptr < res_base || ptr_end > res_end {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let Some(off_end) = offset.checked_add(size) else {
        return CUDA_ERROR_INVALID_VALUE;
    };
    if off_end > handle_size {
        return CUDA_ERROR_INVALID_VALUE;
    }
    CUDA_SUCCESS
}

/// Validates `cuMemUnmap` range `[ptr, ptr + size)` against reservation `[res_base, res_base + res_size)`.
pub const fn validate_vmm_unmap(ptr: u64, size: u64, res_base: u64, res_size: u64) -> i32 {
    if ptr == 0 || size == 0 || res_base == 0 || res_size == 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if ((ptr | size) & (VMM_GRANULARITY - 1)) != 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let Some(ptr_end) = ptr.checked_add(size) else {
        return CUDA_ERROR_INVALID_VALUE;
    };
    let Some(res_end) = res_base.checked_add(res_size) else {
        return CUDA_ERROR_INVALID_VALUE;
    };
    if ptr < res_base || ptr_end > res_end {
        return CUDA_ERROR_INVALID_VALUE;
    }
    CUDA_SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB2: u64 = 0x20_0000;
    const MIB64: u64 = 64 * 1024 * 1024;
    const BASE: u64 = 0x80_0000_0000;

    #[test]
    fn granularity_options_and_struct() {
        assert_eq!(vmm_granularity_bytes(CU_MEM_ALLOC_GRANULARITY_MINIMUM), MIB2);
        assert_eq!(vmm_granularity_bytes(CU_MEM_ALLOC_GRANULARITY_RECOMMENDED), MIB2);
        assert_eq!(vmm_granularity_bytes(2), 0);
        assert_eq!(vmm_granularity_bytes(u32::MAX), 0);

        let ok = VmmGranularityOut::for_option(CU_MEM_ALLOC_GRANULARITY_MINIMUM);
        assert_eq!(ok.granularity, MIB2);
        assert_eq!(ok.status, CUDA_SUCCESS);

        let bad = VmmGranularityOut::for_option(99);
        assert_eq!(bad.granularity, 0);
        assert_eq!(bad.status, CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn valid_reserves_2mib_and_64mib() {
        assert_eq!(validate_vmm_reserve(MIB2, 0, 0, 0), CUDA_SUCCESS);
        assert_eq!(validate_vmm_reserve(MIB64, MIB2, BASE, 0), CUDA_SUCCESS);
        assert_eq!(validate_vmm_reserve(MIB64, MIB64, BASE, 0), CUDA_SUCCESS);
        assert_eq!(validate_vmm_reserve(MIB2, 4096, BASE, 0), CUDA_SUCCESS);
    }

    #[test]
    fn invalid_reserves_alignment_flags_zero_and_overflow() {
        // Zero size or non-2MiB size
        assert_eq!(validate_vmm_reserve(0, 0, 0, 0), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(validate_vmm_reserve(4096, 0, 0, 0), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(validate_vmm_reserve(MIB2 + 1, 0, 0, 0), CUDA_ERROR_INVALID_VALUE);
        // Non-zero flags
        assert_eq!(validate_vmm_reserve(MIB2, 0, 0, 1), CUDA_ERROR_INVALID_VALUE);
        // Non-power-of-two alignment
        assert_eq!(validate_vmm_reserve(MIB2, 3 * MIB2, 0, 0), CUDA_ERROR_INVALID_VALUE);
        // Misaligned requested addr (relative to 2 MiB or requested alignment)
        assert_eq!(validate_vmm_reserve(MIB2, 0, BASE + 4096, 0), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(validate_vmm_reserve(MIB64, MIB64, BASE + MIB2, 0), CUDA_ERROR_INVALID_VALUE);
        // Overflowing addr + size
        assert_eq!(
            validate_vmm_reserve(2 * MIB2, 0, u64::MAX - MIB2 + 1, 0),
            CUDA_ERROR_INVALID_VALUE
        );
    }

    #[test]
    fn valid_maps_and_unmaps_2mib_and_64mib() {
        assert_eq!(
            validate_vmm_map(BASE, MIB2, 0, MIB2, BASE, MIB64),
            CUDA_SUCCESS
        );
        assert_eq!(
            validate_vmm_map(BASE + MIB2, MIB2, MIB2, 2 * MIB2, BASE, MIB64),
            CUDA_SUCCESS
        );
        assert_eq!(
            validate_vmm_map(BASE, MIB64, 0, MIB64, BASE, MIB64),
            CUDA_SUCCESS
        );
        assert_eq!(validate_vmm_unmap(BASE, MIB2, BASE, MIB64), CUDA_SUCCESS);
        assert_eq!(validate_vmm_unmap(BASE, MIB64, BASE, MIB64), CUDA_SUCCESS);
    }

    #[test]
    fn invalid_maps_misaligned_oob_and_overflow() {
        // Misaligned ptr / size / offset
        assert_eq!(
            validate_vmm_map(BASE + 4096, MIB2, 0, MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            validate_vmm_map(BASE, 4096, 0, MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            validate_vmm_map(BASE, MIB2, 4096, 2 * MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        // OOB reservation (below res_base or past res_base + res_size)
        assert_eq!(
            validate_vmm_map(BASE - MIB2, MIB2, 0, MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            validate_vmm_map(BASE + MIB64, MIB2, 0, MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        // OOB handle (offset + size > handle_size)
        assert_eq!(
            validate_vmm_map(BASE, MIB2, MIB2, MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        // Arithmetic overflow on ptr + size, offset + size, res_base + res_size
        assert_eq!(
            validate_vmm_map(u64::MAX - MIB2 + 1, 2 * MIB2, 0, MIB64, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            validate_vmm_map(BASE, MIB2, u64::MAX - MIB2 + 1, u64::MAX, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            validate_vmm_map(BASE, MIB2, 0, MIB2, u64::MAX - MIB2 + 1, 2 * MIB2),
            CUDA_ERROR_INVALID_VALUE
        );
    }

    #[test]
    fn invalid_unmaps_zero_misaligned_oob_and_overflow() {
        assert_eq!(validate_vmm_unmap(0, MIB2, BASE, MIB64), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(validate_vmm_unmap(BASE, 0, BASE, MIB64), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(
            validate_vmm_unmap(BASE + 4096, MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            validate_vmm_unmap(BASE, MIB64 + MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            validate_vmm_unmap(u64::MAX - MIB2 + 1, 2 * MIB2, BASE, MIB64),
            CUDA_ERROR_INVALID_VALUE
        );
    }

    #[test]
    fn vmm_check_structs_layout_and_roundtrip() {
        let rc = VmmReserveCheck {
            size: MIB64,
            alignment: MIB2,
            addr: BASE,
            flags: 0,
        };
        assert_eq!(
            validate_vmm_reserve(rc.size, rc.alignment, rc.addr, rc.flags),
            CUDA_SUCCESS
        );
        let mc = VmmMapCheck {
            ptr: BASE + MIB2,
            size: MIB2,
            offset: 0,
            handle_size: MIB2,
            res_base: BASE,
            res_size: MIB64,
        };
        assert_eq!(
            validate_vmm_map(
                mc.ptr,
                mc.size,
                mc.offset,
                mc.handle_size,
                mc.res_base,
                mc.res_size
            ),
            CUDA_SUCCESS
        );
    }
}
