//! Pure `no_std` CUDA Context, Stream, Event, and JIT Linker Option helpers.
//!
//! Consolidates pure validation, state-machine, and parsing logic migrated from
//! `win/gcl_kmdf/gcl_nvcuda.c`:
//! 1. Stream priority clamping (`-5..=0`) & flags validation (`CU_STREAM_DEFAULT`, `CU_STREAM_NON_BLOCKING`).
//! 2. Event creation/record/wait flag validation & `cuEventElapsedTime` QPC millisecond math
//!    (checking `CU_EVENT_DISABLE_TIMING`, unrecorded, and incomplete event states).
//! 3. Per-device Primary Context refcount & flags state machine across `1..=16` devices
//!    (designed to be wrapped in `crate::spinlock::SpinLock`).
//! 4. Bounds-checked `CUjit_option` array parser & validator for `cuModuleLoadDataEx` and
//!    `cuLinkCreate_v2` / `cuLinkAddData_v2`.

use core::mem::{align_of, size_of};

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_INVALID_DEVICE: i32 = 101;
pub const CUDA_ERROR_INVALID_HANDLE: i32 = 400;
pub const CUDA_ERROR_NOT_READY: i32 = 600;

// ============================================================================
// 1. Stream Priority Clamping & Flags Validation
// ============================================================================

pub const CU_STREAM_DEFAULT: u32 = 0;
pub const CU_STREAM_NON_BLOCKING: u32 = 1 << 0;
pub const CU_STREAM_VALID_FLAGS_MASK: u32 = CU_STREAM_NON_BLOCKING;

pub const STREAM_PRIORITY_LEAST: i32 = 0;
pub const STREAM_PRIORITY_GREATEST: i32 = -5;

/// Validates `cuStreamCreate` / `cuStreamCreateWithPriority` flags.
#[inline]
pub const fn stream_validate_flags(flags: u32) -> i32 {
    if (flags & !CU_STREAM_VALID_FLAGS_MASK) != 0 {
        CUDA_ERROR_INVALID_VALUE
    } else {
        CUDA_SUCCESS
    }
}

/// Clamps a requested CUDA stream priority into `[STREAM_PRIORITY_GREATEST, STREAM_PRIORITY_LEAST]`.
#[inline]
pub const fn stream_clamp_priority(priority: i32) -> i32 {
    if priority < STREAM_PRIORITY_GREATEST {
        STREAM_PRIORITY_GREATEST
    } else if priority > STREAM_PRIORITY_LEAST {
        STREAM_PRIORITY_LEAST
    } else {
        priority
    }
}

/// Returns `(least, greatest)` priority bounds for `cuCtxGetStreamPriorityRange`.
#[inline]
pub const fn stream_priority_range() -> (i32, i32) {
    (STREAM_PRIORITY_LEAST, STREAM_PRIORITY_GREATEST)
}

/// Validates stream flags and clamps stream priority in one step.
#[inline]
pub const fn stream_validate_and_normalize(flags: u32, priority: i32) -> Result<(u32, i32), i32> {
    let rc = stream_validate_flags(flags);
    if rc != CUDA_SUCCESS {
        return Err(rc);
    }
    Ok((flags, stream_clamp_priority(priority)))
}

// ============================================================================
// 2. Event Flags Validation & QPC Elapsed-Time Calculation
// ============================================================================

pub const CU_EVENT_DEFAULT: u32 = 0;
pub const CU_EVENT_BLOCKING_SYNC: u32 = 1 << 0;
pub const CU_EVENT_DISABLE_TIMING: u32 = 1 << 1;
pub const CU_EVENT_INTERPROCESS: u32 = 1 << 2;
pub const CU_EVENT_VALID_FLAGS_MASK: u32 =
    CU_EVENT_BLOCKING_SYNC | CU_EVENT_DISABLE_TIMING | CU_EVENT_INTERPROCESS;

pub const CU_EVENT_RECORD_DEFAULT: u32 = 0;
pub const CU_EVENT_RECORD_EXTERNAL: u32 = 1 << 0;

pub const CU_EVENT_WAIT_DEFAULT: u32 = 0;
pub const CU_EVENT_WAIT_EXTERNAL: u32 = 1 << 0;

/// Validates `cuEventCreate` flags (`INTERPROCESS` requires `DISABLE_TIMING`).
#[inline]
pub const fn event_validate_flags(flags: u32) -> i32 {
    if (flags & !CU_EVENT_VALID_FLAGS_MASK) != 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if (flags & CU_EVENT_INTERPROCESS) != 0 && (flags & CU_EVENT_DISABLE_TIMING) == 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    CUDA_SUCCESS
}

/// Validates `cuEventRecordWithFlags` flags.
#[inline]
pub const fn event_validate_record_flags(flags: u32) -> i32 {
    if (flags & !CU_EVENT_RECORD_EXTERNAL) != 0 {
        CUDA_ERROR_INVALID_VALUE
    } else {
        CUDA_SUCCESS
    }
}

/// Validates `cuStreamWaitEvent` flags.
#[inline]
pub const fn event_validate_wait_flags(flags: u32) -> i32 {
    if (flags & !CU_EVENT_WAIT_EXTERNAL) != 0 {
        CUDA_ERROR_INVALID_VALUE
    } else {
        CUDA_SUCCESS
    }
}

/// Computes elapsed milliseconds between two QPC timestamps for `cuEventElapsedTime`.
///
/// Validation order matches CUDA Driver API semantics:
/// 1. Device mismatch, unrecorded event, or `CU_EVENT_DISABLE_TIMING` -> `CUDA_ERROR_INVALID_HANDLE`.
/// 2. Incomplete event (`!start_complete || !end_complete`) -> `CUDA_ERROR_NOT_READY`.
/// 3. Zero QPC frequency -> `CUDA_ERROR_INVALID_VALUE`.
/// 4. Signed wrapping tick delta converted to milliseconds (`f32`).
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn event_elapsed_time_ms(
    start_ticks: u64,
    end_ticks: u64,
    qpc_freq: u64,
    start_dev: i32,
    end_dev: i32,
    start_recorded: bool,
    end_recorded: bool,
    start_complete: bool,
    end_complete: bool,
    start_flags: u32,
    end_flags: u32,
) -> Result<f32, i32> {
    if start_dev != end_dev
        || !start_recorded
        || !end_recorded
        || ((start_flags | end_flags) & CU_EVENT_DISABLE_TIMING) != 0
    {
        return Err(CUDA_ERROR_INVALID_HANDLE);
    }
    if !start_complete || !end_complete {
        return Err(CUDA_ERROR_NOT_READY);
    }
    if qpc_freq == 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let delta_ticks = end_ticks.wrapping_sub(start_ticks) as i64;
    Ok(((delta_ticks as f64) * 1000.0 / (qpc_freq as f64)) as f32)
}

// ============================================================================
// 3. Per-Device Primary Context Refcount & Flags State Machine (1..=16 devs)
// ============================================================================

pub const PRIMARY_CTX_MAX_DEVS: usize = 16;

pub const CU_CTX_SCHED_AUTO: u32 = 0x00;
pub const CU_CTX_SCHED_SPIN: u32 = 0x01;
pub const CU_CTX_SCHED_YIELD: u32 = 0x02;
pub const CU_CTX_SCHED_BLOCKING_SYNC: u32 = 0x04;
pub const CU_CTX_SCHED_MASK: u32 = 0x07;
pub const CU_CTX_MAP_HOST: u32 = 0x08;
pub const CU_CTX_LMEM_RESIZE_TO_MAX: u32 = 0x10;
pub const CU_CTX_COREDUMP_ENABLE: u32 = 0x20;
pub const CU_CTX_USER_COREDUMP_ENABLE: u32 = 0x40;
pub const CU_CTX_SYNC_MEMOPS: u32 = 0x80;
pub const CU_CTX_VALID_FLAGS_MASK: u32 = 0xFF;

/// Validates `CUctx_flags` passed to `cuDevicePrimaryCtxSetFlags` / `cuCtxSetFlags`.
#[inline]
pub const fn ctx_validate_flags(flags: u32) -> i32 {
    if (flags & !CU_CTX_VALID_FLAGS_MASK) != 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let sched = flags & CU_CTX_SCHED_MASK;
    if sched != CU_CTX_SCHED_AUTO
        && sched != CU_CTX_SCHED_SPIN
        && sched != CU_CTX_SCHED_YIELD
        && sched != CU_CTX_SCHED_BLOCKING_SYNC
    {
        return CUDA_ERROR_INVALID_VALUE;
    }
    CUDA_SUCCESS
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PrimaryCtxSlot {
    pub refcount: u32,
    pub flags: u32,
}

impl PrimaryCtxSlot {
    pub const fn empty() -> Self {
        Self {
            refcount: 0,
            flags: 0,
        }
    }
}

pub struct PrimaryCtxTable {
    slots: [PrimaryCtxSlot; PRIMARY_CTX_MAX_DEVS],
}

impl PrimaryCtxTable {
    pub const fn new() -> Self {
        Self {
            slots: [PrimaryCtxSlot::empty(); PRIMARY_CTX_MAX_DEVS],
        }
    }

    pub fn clear(&mut self) {
        for s in &mut self.slots {
            *s = PrimaryCtxSlot::empty();
        }
    }

    #[inline]
    const fn validate_dev(dev: i32, ndevs: i32) -> Result<usize, i32> {
        if ndevs <= 0 || dev < 0 || dev >= ndevs || (dev as usize) >= PRIMARY_CTX_MAX_DEVS {
            Err(CUDA_ERROR_INVALID_DEVICE)
        } else {
            Ok(dev as usize)
        }
    }

    /// Increments the device's primary context refcount and returns the new refcount.
    pub fn retain(&mut self, dev: i32, ndevs: i32) -> Result<u32, i32> {
        let idx = Self::validate_dev(dev, ndevs)?;
        let slot = &mut self.slots[idx];
        slot.refcount = slot.refcount.saturating_add(1);
        Ok(slot.refcount)
    }

    /// Decrements the device's primary context refcount.
    /// Returns `(new_refcount, became_inactive)`. Releasing an inactive context is a no-op.
    pub fn release(&mut self, dev: i32, ndevs: i32) -> Result<(u32, bool), i32> {
        let idx = Self::validate_dev(dev, ndevs)?;
        let slot = &mut self.slots[idx];
        if slot.refcount > 0 {
            slot.refcount -= 1;
            Ok((slot.refcount, slot.refcount == 0))
        } else {
            Ok((0, false))
        }
    }

    /// Validates and updates the primary context flags for `dev`.
    pub fn set_flags(&mut self, dev: i32, ndevs: i32, flags: u32) -> i32 {
        let Ok(idx) = Self::validate_dev(dev, ndevs) else {
            return CUDA_ERROR_INVALID_DEVICE;
        };
        let vrc = ctx_validate_flags(flags);
        if vrc != CUDA_SUCCESS {
            return vrc;
        }
        self.slots[idx].flags = flags;
        CUDA_SUCCESS
    }

    /// Resets the device's primary context refcount to 0 (inactive), preserving configured flags.
    pub fn reset(&mut self, dev: i32, ndevs: i32) -> i32 {
        let Ok(idx) = Self::validate_dev(dev, ndevs) else {
            return CUDA_ERROR_INVALID_DEVICE;
        };
        self.slots[idx].refcount = 0;
        CUDA_SUCCESS
    }

    /// Returns `(flags, active)` where `active` is `1` if `refcount > 0` else `0`.
    pub fn get_state(&self, dev: i32, ndevs: i32) -> Result<(u32, i32), i32> {
        let idx = Self::validate_dev(dev, ndevs)?;
        let slot = &self.slots[idx];
        Ok((slot.flags, i32::from(slot.refcount > 0)))
    }
}

// ============================================================================
// 4. CUjit_option Array Parser & Validator
// ============================================================================

pub const CU_JIT_MAX_REGISTERS: u32 = 0;
pub const CU_JIT_THREADS_PER_BLOCK: u32 = 1;
pub const CU_JIT_WALL_TIME: u32 = 2;
pub const CU_JIT_INFO_LOG_BUFFER: u32 = 3;
pub const CU_JIT_INFO_LOG_BUFFER_SIZE_BYTES: u32 = 4;
pub const CU_JIT_ERROR_LOG_BUFFER: u32 = 5;
pub const CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES: u32 = 6;
pub const CU_JIT_OPTIMIZATION_LEVEL: u32 = 7;
pub const CU_JIT_TARGET_FROM_CUCONTEXT: u32 = 8;
pub const CU_JIT_TARGET: u32 = 9;
pub const CU_JIT_FALLBACK_STRATEGY: u32 = 10;
pub const CU_JIT_GENERATE_DEBUG_INFO: u32 = 11;
pub const CU_JIT_LOG_VERBOSE: u32 = 12;
pub const CU_JIT_GENERATE_LINE_INFO: u32 = 13;
pub const CU_JIT_CACHE_MODE: u32 = 14;
pub const CU_JIT_MAX_KNOWN_OPTION: u32 = 64;

pub const MAX_JIT_OPTIONS: usize = 64;
pub const MAX_JIT_LOG_BUFFER_BYTES: u32 = 64 * 1024 * 1024;
pub const MAX_JIT_REGISTERS: u32 = 255;
pub const MAX_JIT_THREADS_PER_BLOCK: u32 = 1024;
pub const MAX_JIT_OPT_LEVEL: u32 = 4;

pub const JIT_FLAG_TARGET_FROM_CTX: u32 = 1 << 0;
pub const JIT_FLAG_DEBUG_INFO: u32 = 1 << 1;
pub const JIT_FLAG_LOG_VERBOSE: u32 = 1 << 2;
pub const JIT_FLAG_LINE_INFO: u32 = 1 << 3;
pub const JIT_FLAG_HAS_TARGET_SM: u32 = 1 << 4;
pub const JIT_FLAG_HAS_OPT_LEVEL: u32 = 1 << 5;
pub const JIT_FLAG_HAS_MAX_REGS: u32 = 1 << 6;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclJitOptions {
    pub info_log_buf: u64,
    pub error_log_buf: u64,
    pub info_log_size: u32,
    pub error_log_size: u32,
    pub target_sm: u32,
    pub opt_level: u32,
    pub max_registers: u32,
    pub threads_per_block: u32,
    pub fallback_strategy: u32,
    pub cache_mode: u32,
    pub flags_mask: u32,
    pub parsed_count: u32,
}

const _: () = {
    assert!(size_of::<GclJitOptions>() == 56);
    assert!(align_of::<GclJitOptions>() == 8);
};

#[inline]
const fn is_valid_jit_target(target: u32) -> bool {
    // Standard SM targets (e.g. 20..=200: sm_75, sm_80, sm_86, sm_89, sm_90, sm_100, sm_120)
    // and architecture-accelerated variants encoded in 10020..=10200 (e.g. sm_90a/100a/120a).
    (target >= 20 && target <= 200) || (target >= 10020 && target <= 10200)
}

/// Parses and validates parallel `(options, option_values)` arrays from
/// `cuModuleLoadDataEx` / `cuLinkCreate_v2` / `cuLinkAddData_v2`.
pub fn parse_jit_options(options: &[u32], values: &[u64]) -> Result<GclJitOptions, i32> {
    if options.len() != values.len() || options.len() > MAX_JIT_OPTIONS {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }

    let mut out = GclJitOptions::default();
    let mut info_size_set = false;
    let mut err_size_set = false;

    for i in 0..options.len() {
        let opt = options[i];
        let val = values[i];
        if opt > CU_JIT_MAX_KNOWN_OPTION {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        match opt {
            CU_JIT_MAX_REGISTERS => {
                if val > u64::from(MAX_JIT_REGISTERS) {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                out.max_registers = val as u32;
                out.flags_mask |= JIT_FLAG_HAS_MAX_REGS;
            }
            CU_JIT_THREADS_PER_BLOCK => {
                if val > u64::from(MAX_JIT_THREADS_PER_BLOCK) {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                out.threads_per_block = val as u32;
            }
            CU_JIT_WALL_TIME => {}
            CU_JIT_INFO_LOG_BUFFER => {
                out.info_log_buf = val;
            }
            CU_JIT_INFO_LOG_BUFFER_SIZE_BYTES => {
                if val > u64::from(MAX_JIT_LOG_BUFFER_BYTES) {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                out.info_log_size = val as u32;
                info_size_set = true;
            }
            CU_JIT_ERROR_LOG_BUFFER => {
                out.error_log_buf = val;
            }
            CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES => {
                if val > u64::from(MAX_JIT_LOG_BUFFER_BYTES) {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                out.error_log_size = val as u32;
                err_size_set = true;
            }
            CU_JIT_OPTIMIZATION_LEVEL => {
                if val > u64::from(MAX_JIT_OPT_LEVEL) {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                out.opt_level = val as u32;
                out.flags_mask |= JIT_FLAG_HAS_OPT_LEVEL;
            }
            CU_JIT_TARGET_FROM_CUCONTEXT => {
                out.flags_mask |= JIT_FLAG_TARGET_FROM_CTX;
            }
            CU_JIT_TARGET => {
                if val > u64::from(u32::MAX) || !is_valid_jit_target(val as u32) {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                out.target_sm = val as u32;
                out.flags_mask |= JIT_FLAG_HAS_TARGET_SM;
            }
            CU_JIT_FALLBACK_STRATEGY => {
                if val > 1 {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                out.fallback_strategy = val as u32;
            }
            CU_JIT_GENERATE_DEBUG_INFO => {
                if val != 0 {
                    out.flags_mask |= JIT_FLAG_DEBUG_INFO;
                } else {
                    out.flags_mask &= !JIT_FLAG_DEBUG_INFO;
                }
            }
            CU_JIT_LOG_VERBOSE => {
                if val != 0 {
                    out.flags_mask |= JIT_FLAG_LOG_VERBOSE;
                } else {
                    out.flags_mask &= !JIT_FLAG_LOG_VERBOSE;
                }
            }
            CU_JIT_GENERATE_LINE_INFO => {
                if val != 0 {
                    out.flags_mask |= JIT_FLAG_LINE_INFO;
                } else {
                    out.flags_mask &= !JIT_FLAG_LINE_INFO;
                }
            }
            CU_JIT_CACHE_MODE => {
                if val > 2 {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                out.cache_mode = val as u32;
            }
            _ => {
                // Forward-compatible CUDA 12/13 JIT options within CU_JIT_MAX_KNOWN_OPTION.
            }
        }
        out.parsed_count += 1;
    }

    if info_size_set && out.info_log_size > 0 && out.info_log_buf == 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    if err_size_set && out.error_log_size > 0 && out.error_log_buf == 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_flags_and_priority_clamping() {
        assert_eq!(stream_validate_flags(CU_STREAM_DEFAULT), CUDA_SUCCESS);
        assert_eq!(stream_validate_flags(CU_STREAM_NON_BLOCKING), CUDA_SUCCESS);
        assert_eq!(stream_validate_flags(0x2), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(stream_validate_flags(0xFFFF_FFFF), CUDA_ERROR_INVALID_VALUE);

        assert_eq!(stream_priority_range(), (0, -5));
        assert_eq!(stream_clamp_priority(-100), -5);
        assert_eq!(stream_clamp_priority(-5), -5);
        assert_eq!(stream_clamp_priority(-2), -2);
        assert_eq!(stream_clamp_priority(0), 0);
        assert_eq!(stream_clamp_priority(42), 0);

        assert_eq!(
            stream_validate_and_normalize(CU_STREAM_NON_BLOCKING, -99),
            Ok((CU_STREAM_NON_BLOCKING, -5))
        );
        assert_eq!(
            stream_validate_and_normalize(0x4, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
    }

    #[test]
    fn event_flags_and_elapsed_time_states() {
        assert_eq!(event_validate_flags(CU_EVENT_DEFAULT), CUDA_SUCCESS);
        assert_eq!(event_validate_flags(CU_EVENT_BLOCKING_SYNC), CUDA_SUCCESS);
        assert_eq!(event_validate_flags(CU_EVENT_DISABLE_TIMING), CUDA_SUCCESS);
        assert_eq!(
            event_validate_flags(CU_EVENT_INTERPROCESS | CU_EVENT_DISABLE_TIMING),
            CUDA_SUCCESS
        );
        assert_eq!(
            event_validate_flags(CU_EVENT_INTERPROCESS),
            CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(event_validate_flags(1 << 4), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(event_validate_record_flags(CU_EVENT_RECORD_DEFAULT), CUDA_SUCCESS);
        assert_eq!(event_validate_record_flags(CU_EVENT_RECORD_EXTERNAL), CUDA_SUCCESS);
        assert_eq!(event_validate_record_flags(2), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(event_validate_wait_flags(CU_EVENT_WAIT_EXTERNAL), CUDA_SUCCESS);
        assert_eq!(event_validate_wait_flags(8), CUDA_ERROR_INVALID_VALUE);

        let freq = 10_000_000u64;
        let ms = event_elapsed_time_ms(1_000_000, 1_500_000, freq, 0, 0, true, true, true, true, 0, 0)
            .unwrap();
        assert!((ms - 50.0).abs() < 1e-5);

        // Incomplete events must return CUDA_ERROR_NOT_READY
        assert_eq!(
            event_elapsed_time_ms(100, 200, freq, 0, 0, true, true, false, true, 0, 0),
            Err(CUDA_ERROR_NOT_READY)
        );
        assert_eq!(
            event_elapsed_time_ms(100, 200, freq, 0, 0, true, true, true, false, 0, 0),
            Err(CUDA_ERROR_NOT_READY)
        );

        // Unrecorded / DISABLE_TIMING / device mismatch return CUDA_ERROR_INVALID_HANDLE
        assert_eq!(
            event_elapsed_time_ms(100, 200, freq, 0, 0, false, true, true, true, 0, 0),
            Err(CUDA_ERROR_INVALID_HANDLE)
        );
        assert_eq!(
            event_elapsed_time_ms(
                100,
                200,
                freq,
                0,
                0,
                true,
                true,
                true,
                true,
                0,
                CU_EVENT_DISABLE_TIMING
            ),
            Err(CUDA_ERROR_INVALID_HANDLE)
        );
        assert_eq!(
            event_elapsed_time_ms(100, 200, freq, 0, 1, true, true, true, true, 0, 0),
            Err(CUDA_ERROR_INVALID_HANDLE)
        );
        assert_eq!(
            event_elapsed_time_ms(100, 200, 0, 0, 0, true, true, true, true, 0, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
    }

    #[test]
    fn primary_ctx_state_machine_multi_device() {
        let mut tbl = PrimaryCtxTable::new();

        // Out-of-bounds devices rejected
        assert_eq!(tbl.retain(-1, 4), Err(CUDA_ERROR_INVALID_DEVICE));
        assert_eq!(tbl.retain(4, 4), Err(CUDA_ERROR_INVALID_DEVICE));
        assert_eq!(tbl.retain(16, 32), Err(CUDA_ERROR_INVALID_DEVICE));
        assert_eq!(tbl.get_state(0, 0), Err(CUDA_ERROR_INVALID_DEVICE));

        // Initial state is inactive with flags=0 across all 16 devices
        for d in 0..16 {
            assert_eq!(tbl.get_state(d, 16), Ok((0, 0)));
        }

        // Flag validation
        assert_eq!(
            tbl.set_flags(0, 16, CU_CTX_SCHED_BLOCKING_SYNC | CU_CTX_MAP_HOST),
            CUDA_SUCCESS
        );
        assert_eq!(tbl.set_flags(0, 16, 0x03), CUDA_ERROR_INVALID_VALUE); // invalid sched combo
        assert_eq!(tbl.set_flags(0, 16, 0x100), CUDA_ERROR_INVALID_VALUE); // unknown bit

        // Retain / release refcount transitions
        assert_eq!(tbl.retain(0, 16), Ok(1));
        assert_eq!(tbl.retain(0, 16), Ok(2));
        assert_eq!(
            tbl.get_state(0, 16),
            Ok((CU_CTX_SCHED_BLOCKING_SYNC | CU_CTX_MAP_HOST, 1))
        );
        assert_eq!(tbl.release(0, 16), Ok((1, false)));
        assert_eq!(tbl.get_state(0, 16), Ok((CU_CTX_SCHED_BLOCKING_SYNC | CU_CTX_MAP_HOST, 1)));
        assert_eq!(tbl.release(0, 16), Ok((0, true)));
        assert_eq!(tbl.get_state(0, 16), Ok((CU_CTX_SCHED_BLOCKING_SYNC | CU_CTX_MAP_HOST, 0)));
        // Extra release on inactive device is a safe no-op
        assert_eq!(tbl.release(0, 16), Ok((0, false)));

        // Reset clears refcount across independent devices without touching siblings or flags
        assert_eq!(tbl.retain(15, 16), Ok(1));
        assert_eq!(tbl.retain(15, 16), Ok(2));
        assert_eq!(tbl.set_flags(15, 16, CU_CTX_SCHED_YIELD), CUDA_SUCCESS);
        assert_eq!(tbl.retain(3, 16), Ok(1));
        assert_eq!(tbl.reset(15, 16), CUDA_SUCCESS);
        assert_eq!(tbl.get_state(15, 16), Ok((CU_CTX_SCHED_YIELD, 0)));
        assert_eq!(tbl.get_state(3, 16), Ok((0, 1)));
    }

    #[test]
    fn jit_option_parser_and_bounds() {
        // Empty options succeed
        let empty = parse_jit_options(&[], &[]).unwrap();
        assert_eq!(empty, GclJitOptions::default());

        // Full valid set
        let opts = [
            CU_JIT_TARGET,
            CU_JIT_OPTIMIZATION_LEVEL,
            CU_JIT_MAX_REGISTERS,
            CU_JIT_THREADS_PER_BLOCK,
            CU_JIT_INFO_LOG_BUFFER,
            CU_JIT_INFO_LOG_BUFFER_SIZE_BYTES,
            CU_JIT_ERROR_LOG_BUFFER,
            CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES,
            CU_JIT_LOG_VERBOSE,
            CU_JIT_GENERATE_LINE_INFO,
            CU_JIT_FALLBACK_STRATEGY,
            CU_JIT_CACHE_MODE,
        ];
        let vals = [
            86u64,
            3,
            64,
            256,
            0x1000_0000,
            4096,
            0x2000_0000,
            8192,
            1,
            1,
            1,
            2,
        ];
        let parsed = parse_jit_options(&opts, &vals).unwrap();
        assert_eq!(parsed.target_sm, 86);
        assert_eq!(parsed.opt_level, 3);
        assert_eq!(parsed.max_registers, 64);
        assert_eq!(parsed.threads_per_block, 256);
        assert_eq!(parsed.info_log_buf, 0x1000_0000);
        assert_eq!(parsed.info_log_size, 4096);
        assert_eq!(parsed.error_log_buf, 0x2000_0000);
        assert_eq!(parsed.error_log_size, 8192);
        assert_eq!(parsed.fallback_strategy, 1);
        assert_eq!(parsed.cache_mode, 2);
        assert_eq!(parsed.parsed_count, 12);
        assert_ne!(parsed.flags_mask & JIT_FLAG_HAS_TARGET_SM, 0);
        assert_ne!(parsed.flags_mask & JIT_FLAG_HAS_OPT_LEVEL, 0);
        assert_ne!(parsed.flags_mask & JIT_FLAG_HAS_MAX_REGS, 0);
        assert_ne!(parsed.flags_mask & JIT_FLAG_LOG_VERBOSE, 0);
        assert_ne!(parsed.flags_mask & JIT_FLAG_LINE_INFO, 0);

        // Validation failures
        assert_eq!(
            parse_jit_options(&[CU_JIT_OPTIMIZATION_LEVEL], &[5]),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            parse_jit_options(&[CU_JIT_MAX_REGISTERS], &[256]),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            parse_jit_options(&[CU_JIT_TARGET], &[10]),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            parse_jit_options(&[CU_JIT_INFO_LOG_BUFFER_SIZE_BYTES], &[1024]),
            Err(CUDA_ERROR_INVALID_VALUE)
        ); // non-zero size with null buffer
        assert_eq!(
            parse_jit_options(&[CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES], &[1024]),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            parse_jit_options(&[999], &[0]),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        let too_many_opts = [CU_JIT_WALL_TIME; MAX_JIT_OPTIONS + 1];
        let too_many_vals = [0u64; MAX_JIT_OPTIONS + 1];
        assert_eq!(
            parse_jit_options(&too_many_opts, &too_many_vals),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
    }
}
