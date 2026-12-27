//! Pure `no_std` CUDA Event flag validation, QPC elapsed-time math, and `cuStreamWaitEvent` planner.
//!
//! Mirrors `cuEventCreate`, `cuEventElapsedTime`, and `cuStreamWaitEvent` in `win/gcl_kmdf/gcl_nvcuda.c`.

use core::mem::{align_of, size_of};

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_INVALID_HANDLE: i32 = 400;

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

// Output actions for `plan_event_wait` / `gcl_cuda_rs_event_wait_plan`
pub const EVENT_WAIT_NOOP: u32 = 0;
pub const EVENT_WAIT_ALREADY_SIGNALED_CACHE_INV: u32 = 1;
pub const EVENT_WAIT_GPU_PEER_SEM_WAIT: u32 = 2;
pub const EVENT_WAIT_CPU_EVENT_SYNC: u32 = 3;
pub const EVENT_WAIT_INVALID_HANDLE: u32 = 4;

// Input state bitflags for `GclRsEventWaitIn::flags`
pub const EV_WAIT_IN_RECORDED: u32 = 1 << 0;
pub const EV_WAIT_IN_COMPLETE: u32 = 1 << 1;
pub const EV_WAIT_IN_SAME_STREAM: u32 = 1 << 2;
pub const EV_WAIT_IN_HAS_IPC: u32 = 1 << 3;
pub const EV_WAIT_IN_HAS_HOST_PENDING: u32 = 1 << 4;
pub const EV_WAIT_IN_HAS_CE_TAG: u32 = 1 << 5;
pub const EV_WAIT_IN_GR_DONE: u32 = 1 << 6;
pub const EV_WAIT_IN_CE_DONE: u32 = 1 << 7;
pub const EV_WAIT_IN_PEER_SEM_VALID: u32 = 1 << 8;
pub const EV_WAIT_IN_PEER_SEM_SIGNALED: u32 = 1 << 9;
pub const EV_WAIT_IN_CAN_GPU_PEER_WAIT: u32 = 1 << 10;
pub const EV_WAIT_IN_VALID_HANDLE: u32 = 1 << 11;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclRsEventWaitIn {
    pub wait_flags: u32,
    pub ev_dev: i32,
    pub stream_dev: i32,
    pub flags: u32,
}

const _: () = {
    assert!(size_of::<GclRsEventWaitIn>() == 16);
    assert!(align_of::<GclRsEventWaitIn>() == 4);
};

/// Validates `cuEventCreate(phEvent, Flags)`.
/// Returns `CUDA_SUCCESS` (`0`) or `CUDA_ERROR_INVALID_VALUE` (`1`).
#[inline]
pub const fn event_validate_create(flags: u32) -> i32 {
    if (flags & !CU_EVENT_VALID_FLAGS_MASK) != 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if (flags & CU_EVENT_INTERPROCESS) != 0 && (flags & CU_EVENT_DISABLE_TIMING) == 0 {
        return CUDA_ERROR_INVALID_VALUE;
    }
    CUDA_SUCCESS
}

#[inline]
pub const fn event_validate_record_flags(flags: u32) -> i32 {
    if (flags & !CU_EVENT_RECORD_EXTERNAL) != 0 {
        CUDA_ERROR_INVALID_VALUE
    } else {
        CUDA_SUCCESS
    }
}

#[inline]
pub const fn event_validate_wait_flags(flags: u32) -> i32 {
    if (flags & !CU_EVENT_WAIT_EXTERNAL) != 0 {
        CUDA_ERROR_INVALID_VALUE
    } else {
        CUDA_SUCCESS
    }
}

/// Computes elapsed milliseconds between two QPC timestamps for `cuEventElapsedTime`.
#[inline]
pub fn event_elapsed_ms(
    start_ticks: u64,
    end_ticks: u64,
    qpc_freq: u64,
    start_dev: i32,
    end_dev: i32,
    start_recorded: bool,
    end_recorded: bool,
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
    if qpc_freq == 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let delta_ticks = end_ticks.wrapping_sub(start_ticks) as i64;
    Ok(((delta_ticks as f64) * 1000.0 / (qpc_freq as f64)) as f32)
}

/// Plans the synchronization action for `cuStreamWaitEvent`.
#[inline]
pub const fn plan_event_wait(inp: &GclRsEventWaitIn) -> u32 {
    if (inp.flags & EV_WAIT_IN_VALID_HANDLE) == 0
        || (inp.wait_flags & !CU_EVENT_WAIT_EXTERNAL) != 0
        || inp.ev_dev < 0
        || inp.stream_dev < 0
    {
        return EVENT_WAIT_INVALID_HANDLE;
    }
    if (inp.flags & EV_WAIT_IN_RECORDED) == 0 {
        return EVENT_WAIT_NOOP;
    }
    if (inp.flags & (EV_WAIT_IN_HAS_IPC | EV_WAIT_IN_HAS_HOST_PENDING)) != 0 {
        return EVENT_WAIT_CPU_EVENT_SYNC;
    }

    let hw_done = (inp.flags & EV_WAIT_IN_COMPLETE) != 0
        || ((inp.flags & EV_WAIT_IN_GR_DONE) != 0 && (inp.flags & EV_WAIT_IN_CE_DONE) != 0);
    if hw_done {
        if inp.ev_dev != inp.stream_dev {
            return EVENT_WAIT_ALREADY_SIGNALED_CACHE_INV;
        }
        return EVENT_WAIT_NOOP;
    }

    if inp.ev_dev == inp.stream_dev {
        if (inp.flags & EV_WAIT_IN_SAME_STREAM) != 0
            || (inp.flags & EV_WAIT_IN_HAS_CE_TAG) == 0
            || (inp.flags & EV_WAIT_IN_CE_DONE) != 0
        {
            return EVENT_WAIT_NOOP;
        }
        return EVENT_WAIT_CPU_EVENT_SYNC;
    }

    if (inp.flags & EV_WAIT_IN_PEER_SEM_VALID) != 0 {
        if (inp.flags & EV_WAIT_IN_PEER_SEM_SIGNALED) != 0 {
            return EVENT_WAIT_ALREADY_SIGNALED_CACHE_INV;
        }
        if (inp.flags & EV_WAIT_IN_CAN_GPU_PEER_WAIT) != 0 {
            return EVENT_WAIT_GPU_PEER_SEM_WAIT;
        }
    }

    EVENT_WAIT_CPU_EVENT_SYNC
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_flag_validation() {
        assert_eq!(event_validate_create(CU_EVENT_DEFAULT), CUDA_SUCCESS);
        assert_eq!(event_validate_create(CU_EVENT_BLOCKING_SYNC), CUDA_SUCCESS);
        assert_eq!(event_validate_create(CU_EVENT_DISABLE_TIMING), CUDA_SUCCESS);
        assert_eq!(
            event_validate_create(CU_EVENT_BLOCKING_SYNC | CU_EVENT_DISABLE_TIMING),
            CUDA_SUCCESS
        );
        assert_eq!(
            event_validate_create(CU_EVENT_INTERPROCESS | CU_EVENT_DISABLE_TIMING),
            CUDA_SUCCESS
        );
        assert_eq!(event_validate_create(CU_EVENT_INTERPROCESS), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(event_validate_create(0x8), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(event_validate_record_flags(1), CUDA_SUCCESS);
        assert_eq!(event_validate_record_flags(2), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(event_validate_wait_flags(1), CUDA_SUCCESS);
        assert_eq!(event_validate_wait_flags(4), CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn elapsed_ms_qpc_math_and_errors() {
        let freq = 10_000_000u64;
        let ms = event_elapsed_ms(1_000_000, 1_250_000, freq, 0, 0, true, true, 0, 0).unwrap();
        assert!((ms - 25.0).abs() < 1e-5);

        let wrap_ms = event_elapsed_ms(u64::MAX - 9_999, 10_000, freq, 0, 0, true, true, 0, 0).unwrap();
        assert!((wrap_ms - 2.0).abs() < 1e-5);

        let neg_ms = event_elapsed_ms(20_000, 10_000, freq, 0, 0, true, true, 0, 0).unwrap();
        assert!((neg_ms + 1.0).abs() < 1e-5);

        assert_eq!(
            event_elapsed_ms(0, 10, freq, 0, 1, true, true, 0, 0),
            Err(CUDA_ERROR_INVALID_HANDLE)
        );
        assert_eq!(
            event_elapsed_ms(0, 10, freq, 0, 0, false, true, 0, 0),
            Err(CUDA_ERROR_INVALID_HANDLE)
        );
        assert_eq!(
            event_elapsed_ms(0, 10, freq, 0, 0, true, true, CU_EVENT_DISABLE_TIMING, 0),
            Err(CUDA_ERROR_INVALID_HANDLE)
        );
        assert_eq!(
            event_elapsed_ms(0, 10, 0, 0, 0, true, true, 0, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
    }

    #[test]
    fn wait_event_planner_matrix() {
        let base = GclRsEventWaitIn {
            wait_flags: 0,
            ev_dev: 0,
            stream_dev: 1,
            flags: EV_WAIT_IN_VALID_HANDLE | EV_WAIT_IN_RECORDED,
        };

        assert_eq!(
            plan_event_wait(&GclRsEventWaitIn { flags: 0, ..base }),
            EVENT_WAIT_INVALID_HANDLE
        );
        assert_eq!(
            plan_event_wait(&GclRsEventWaitIn { wait_flags: 2, ..base }),
            EVENT_WAIT_INVALID_HANDLE
        );
        assert_eq!(
            plan_event_wait(&GclRsEventWaitIn {
                flags: EV_WAIT_IN_VALID_HANDLE,
                ..base
            }),
            EVENT_WAIT_NOOP
        );
        assert_eq!(
            plan_event_wait(&GclRsEventWaitIn {
                flags: base.flags | EV_WAIT_IN_COMPLETE,
                ..base
            }),
            EVENT_WAIT_ALREADY_SIGNALED_CACHE_INV
        );
        assert_eq!(
            plan_event_wait(&GclRsEventWaitIn {
                stream_dev: 0,
                flags: base.flags | EV_WAIT_IN_COMPLETE,
                ..base
            }),
            EVENT_WAIT_NOOP
        );
        assert_eq!(
            plan_event_wait(&GclRsEventWaitIn {
                flags: base.flags | EV_WAIT_IN_PEER_SEM_VALID | EV_WAIT_IN_PEER_SEM_SIGNALED,
                ..base
            }),
            EVENT_WAIT_ALREADY_SIGNALED_CACHE_INV
        );
        assert_eq!(
            plan_event_wait(&GclRsEventWaitIn {
                flags: base.flags | EV_WAIT_IN_PEER_SEM_VALID | EV_WAIT_IN_CAN_GPU_PEER_WAIT,
                ..base
            }),
            EVENT_WAIT_GPU_PEER_SEM_WAIT
        );
        assert_eq!(plan_event_wait(&base), EVENT_WAIT_CPU_EVENT_SYNC);
        assert_eq!(
            plan_event_wait(&GclRsEventWaitIn {
                stream_dev: 0,
                flags: base.flags | EV_WAIT_IN_HAS_CE_TAG,
                ..base
            }),
            EVENT_WAIT_CPU_EVENT_SYNC
        );
    }
}