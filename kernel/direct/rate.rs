// SPDX-License-Identifier: GPL-2.0-only
//! A single GPFIFO entry covers a bounded series of full linear copies.
//! Source and destination are independently pinned, disjoint ranges.
//! Subchannel 4 stays bound to C7B5 until the final SYS flush and release.
use super::ce::CLASS;

const END: u64 = 1 << 40;
const MAX_SPAN: u32 = 8 << 20;
const MAX_REPS: u32 = 512;

fn aligned(va: u64, size: u64) -> bool {
    va != 0 && va.is_multiple_of(4096) && va <= END - size
}

/// # Safety
/// Caller owns cap writable words at out and keeps both ranges plus the
/// completion page resident until the queue drains or is destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_stream(
    src: u64,
    dst: u64,
    sem: u64,
    extent: u32,
    bytes: u32,
    reps: u32,
    tag: u32,
    out: *mut u32,
    cap: u32,
) -> i32 {
    let n = u64::from(extent);
    if out.is_null()
        || !out.is_aligned()
        || tag == 0
        || !matches!(bytes, 4096 | 131072 | 1048576 | 8388608)
        || bytes > extent
        || extent > MAX_SPAN
        || !extent.is_multiple_of(bytes)
        || !aligned(src, n)
        || !aligned(dst, n)
        || !aligned(sem, 4096)
        || src.abs_diff(dst) < n
        || (sem >= src && sem < src + n)
        || (sem >= dst && sem < dst + n)
        || !(1..=MAX_REPS).contains(&reps)
        || u64::from(reps) * u64::from(bytes) > 64 << 20
        || !(u64::from(reps) * u64::from(bytes)).is_multiple_of(n)
        || cap < 8 + 9 * reps
    {
        return -22;
    }
    let mut at = out;
    let mut emit = |v| {
        unsafe {
            at.write(v);
            at = at.add(1)
        };
    };
    emit(0x2001_8000);
    emit(CLASS);
    let mut offset = 0;
    for i in 1..=reps {
        let a = src + offset;
        let b = dst + offset;
        emit(0x2004_8100);
        emit((a >> 32) as u32);
        emit(a as u32);
        emit((b >> 32) as u32);
        emit(b as u32);
        emit(0x2001_8106);
        emit(bytes);
        emit(0x2001_80c0);
        // Sequential virtual pitch-to-pitch launches, flush at the tail.
        emit(if i == reps { 0x186 } else { 0x182 });
        offset += u64::from(bytes);
        if offset == n {
            offset = 0;
        }
    }
    emit(0x2003_8090);
    emit((sem >> 32) as u32);
    emit(sem as u32);
    emit(tag);
    emit(0x2001_80c0);
    emit(0x0c);
    (8 + 9 * reps) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_sweeps_stay_in_bounds_and_release_once() {
        for (extent, len, reps) in [
            (524288, 4096, 512),
            (1048576, 131072, 128),
            (4194304, 1048576, 32),
            (8388608, 8388608, 8),
        ] {
            let a = (1u64 << 32) - 4096;
            let b = END - u64::from(extent);
            let mut out = [u32::MAX; 9 * 512 + 10];
            let count = unsafe {
                gcl_rs_stream(
                    a,
                    b,
                    4096,
                    extent,
                    len,
                    reps,
                    87,
                    out.as_mut_ptr().add(1),
                    8 + 9 * reps,
                )
            };
            assert_eq!(count as u32, 8 + 9 * reps);
            assert_eq!(out[0], u32::MAX);
            assert_eq!(out[count as usize + 1], u32::MAX);
            let w = &out[1..=count as usize];
            assert_eq!(&w[..2], &[0x20018000, 0xc7b5]);
            let (body, tail) = w[2..].split_at(9 * reps as usize);
            assert_eq!(tail, &[0x20038090, 0, 4096, 87, 0x200180c0, 0x0c]);
            for (i, p) in body.chunks_exact(9).enumerate() {
                let off = (i as u64 * len as u64) % extent as u64;
                assert_eq!((p[1] as u64) << 32 | p[2] as u64, a + off);
                assert_eq!((p[3] as u64) << 32 | p[4] as u64, b + off);
                assert_eq!(p[6], len);
                assert_eq!(p[8], if i + 1 == reps as usize { 0x186 } else { 0x182 });
            }
        }
    }

    #[test]
    fn reject_invalid_sweep_without_touching_output() {
        let mut out = [0u32; 9 * 512 + 8];
        for (s, d, sem, n, len, reps, tag, cap) in [
            (4096, 8192, 12288, 4096, 4096, 1, 1, 16),
            (4096, 8192, 12288, 4096, 4096, 1, 0, 17),
            (4096, 8192, 8192, 4096, 4096, 1, 1, 17),
            (4096, 8192, 16384, 8192, 4096, 2, 1, 26),
            (4096, 16384, 8192, 8192, 4096, 1, 1, 17),
            (4096, 16384, 32768, 8192, 4096, 1, 1, 17),
            (4096, 16384, 32768, 4096, 0, 1, 1, 17),
            (END, 16384, 32768, 4096, 4096, 1, 1, 17),
            (4096, 16384, 32768, 4096, 4096, 513, 1, 4616),
            (4096, 1 << 28, 1 << 30, MAX_SPAN, MAX_SPAN, 9, 1, 100),
        ] {
            assert_eq!(
                unsafe { gcl_rs_stream(s, d, sem, n, len, reps, tag, out.as_mut_ptr(), cap) },
                -22
            );
            assert!(out.iter().all(|v| *v == 0));
        }
    }
}
