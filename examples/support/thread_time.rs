//! CPU accounting for the calling thread only. The timestamp unit is not
//! the scheduler's accounting resolution. Short intervals may read as zero.
#[cfg(windows)]
pub const CLOCK: &str = "GetThreadTimes";

/// Raw cycles charged to this thread. Do not infer elapsed time from them.
#[cfg(windows)]
pub fn cycles() -> Result<u64, String> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn QueryThreadCycleTime(thread: *mut c_void, cycles: *mut u64) -> i32;
    }
    let mut ticks = 0;
    // SAFETY: valid current-thread pseudo-handle and writable ULONG64.
    if unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut ticks) } == 0 {
        return Err(format!(
            "QueryThreadCycleTime: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(ticks)
}

#[cfg(windows)]
pub fn now_ns() -> Result<u128, String> {
    use std::ffi::c_void;

    // FILETIME consists of two DWORDs, low part first. The current-thread
    // pseudo-handle is valid on this thread and never needs closing.
    type FileTime = [u32; 2];
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn GetThreadTimes(
            thread: *mut c_void,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let [mut created, mut exited, mut kernel, mut user] = [[0; 2]; 4];
    // SAFETY: all four outputs are separate live FILETIME values.
    let ok = unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    if ok == 0 {
        return Err(format!(
            "GetThreadTimes: {}",
            std::io::Error::last_os_error()
        ));
    }
    let ticks = |[lo, hi]: FileTime| u128::from(lo) | (u128::from(hi) << 32);
    Ok((ticks(kernel) + ticks(user)) * 100)
}

#[cfg(target_os = "linux")]
pub const CLOCK: &str = "CLOCK_THREAD_CPUTIME_ID";

#[cfg(target_os = "linux")]
pub fn now_ns() -> Result<u128, String> {
    const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
    unsafe extern "C" {
        fn clock_gettime(id: i32, ts: *mut [i64; 2]) -> i32;
    }
    let mut ts = [0; 2];
    // SAFETY: the project requires 64-bit targets. Linux timespec is a
    // pair of signed 64-bit values and the clock is local to this thread.
    if unsafe { clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut ts) } != 0 {
        return Err(format!(
            "clock_gettime: {}",
            std::io::Error::last_os_error()
        ));
    }
    if ts[0] < 0 || !(0..1_000_000_000).contains(&ts[1]) {
        return Err("invalid thread CPU timestamp".into());
    }
    Ok(ts[0] as u128 * 1_000_000_000 + ts[1] as u128)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub const CLOCK: &str = "unavailable";

#[cfg(not(any(windows, target_os = "linux")))]
pub fn now_ns() -> Result<u128, String> {
    Err("thread CPU accounting requires Windows or Linux".into())
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn monotonic_thread_clock_allows_equal_readings() {
    let before = now_ns().unwrap();
    let after = now_ns().unwrap();
    assert!(after >= before);
}

#[cfg(windows)]
#[test]
fn thread_cycles_are_monotonic() {
    let before = cycles().unwrap();
    for i in 0..100_000u32 {
        std::hint::black_box(i.wrapping_mul(12345));
    }
    assert!(cycles().unwrap() > before);
}
