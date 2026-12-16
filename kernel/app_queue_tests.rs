// SPDX-License-Identifier: GPL-2.0-only
use super::*;

fn scratch() -> Box<Scratch> {
    // SAFETY: same all-zero layout as the driver's vzalloc image.
    unsafe { Box::<Scratch>::new_zeroed().assume_init() }
}
fn buffers(a: &mut App<'_>, len: u64) -> (u64, u64) {
    (a.mem.allocate(len).unwrap(), a.mem.allocate(len).unwrap())
}

#[test]
fn independent_roots_and_cancellation_of_a_stalled_queue() {
    let (mut sa, mut sb) = (scratch(), scratch());
    let (mut da, mut db) = (vec![0; 65536], vec![0; 65536]);
    let mut a = App::new(7, 13, &mut sa, &mut da).unwrap();
    let mut b = App::new(7, 14, &mut sb, &mut db).unwrap();
    let (x, y) = buffers(&mut a, 32765);
    let (u, v) = buffers(&mut b, 32765);
    assert_ne!(x, u);
    assert_eq!(
        a.mem.get(x).unwrap().addr(0, 0),
        b.mem.get(u).unwrap().addr(0, 0)
    );
    assert_eq!(a.enqueue(x, 0, v, 0, 1), Err(STALE));
    assert_eq!(b.enqueue(x, 0, v, 0, 1), Err(STALE));
    a.mem.data[..32765].fill(71);
    b.mem.data[..32765].fill(33);
    for i in 1..=8 {
        assert_eq!(a.enqueue(x, 4095, y, 9, 24001), Ok(i));
        assert_eq!(b.enqueue(u, 9, v, 4095, 24001), Ok(i));
    }
    assert_eq!(a.enqueue(x, 0, y, 0, 1), Err(ENOSPC));
    assert_eq!(a.step(1), Ok(1));
    assert_eq!((a.copied, a.pending()), (1, 8));
    assert_eq!(a.mem.release(y, a.retired), Err(BUSY));
    assert_eq!(a.host_span(x, 0, 1, Access::ReadWrite), Err(BUSY));
    while b.pending() > 0 {
        b.step(7).unwrap();
    }
    assert_eq!((b.copied, b.retired), (8 * 24001, 8));
    assert_eq!(b.mem.data[32768 + 4095..32768 + 4095 + 24001], [33; 24001]);
    assert_eq!((a.copied, a.retired), (1, 0));
    a.close().unwrap();
    assert!(da.iter().all(|v| *v == 0));
    assert_eq!(b.enqueue(u, 0, v, 0, 31), Ok(9));
    assert_eq!(b.step(2), Ok(1));
    b.close().unwrap();
    assert!(db.iter().all(|v| *v == 0));
}

#[test]
fn exact_bounds_aliases_and_zero_length_have_ordered_completions() {
    let mut s = scratch();
    let mut data = vec![0; 3 * 4096];
    let mut a = App::new(1, 11, &mut s, &mut data).unwrap();
    let x = a.mem.allocate(5103).unwrap();
    let y = a.mem.allocate(17).unwrap();
    for (from, to, n) in [
        (0, 0, 1),
        (1, 2, 2),
        (0, 5103, 1),
        (u64::MAX, 0, 1),
        (1, 0, u64::MAX),
    ] {
        assert_eq!(a.enqueue(x, from, x, to, n), Err(INVALID));
    }
    assert_eq!(a.enqueue(x, 0, y, 16, 2), Err(INVALID));
    assert_eq!(a.issued, 0);
    a.mem.data[1..5].copy_from_slice(&[1, 3, 5, 7]);
    assert_eq!(a.enqueue(x, 1, x, 4095, 4), Ok(1));
    assert_eq!(a.enqueue(x, 4095, y, 13, 4), Ok(2));
    assert_eq!(a.enqueue(x, 5103, x, 5103, 0), Ok(3));
    assert_eq!(a.step(4), Ok(4));
    assert_eq!(a.mem.data[8192 + 13..8192 + 17], [1, 3, 5, 7]);
    assert_eq!((a.copied, a.retired, a.pending()), (8, 2, 1));
    a.mem.release(y, a.retired).unwrap();
    assert_eq!(a.mem.release(x, a.retired), Err(BUSY));
    assert_eq!(a.step(1), Ok(1));
    assert_eq!((a.copied, a.retired, a.queue.ring.last), (8, 3, 4));
    assert_eq!(a.host_span(y, 0, 1, Access::ReadOnly), Err(STALE));
    let z = a.mem.allocate(17).unwrap();
    assert_ne!(y, z);
    assert!(a.mem.data[8192..].iter().all(|v| *v == 0));
    a.close().unwrap();
    assert_eq!(copy_part(&mut [0; 8], 0..4, 2..6), Err(EPROTO));
}

#[test]
fn last_page_fault_rejects_entire_request_and_late_damage_stops_only_this_root() {
    let mut s = scratch();
    let mut data = vec![0; 4 * 4096];
    let mut a = App::new(1, 17, &mut s, &mut data).unwrap();
    let (x, y) = buffers(&mut a, 8192);
    a.mem.data[..8192].fill(7);
    let saved = std::mem::take(&mut a.mem.space.test_page(5)[3]);
    assert_ne!(saved, 0);
    assert!(a.enqueue(x, 0, y, 0, 4097).is_err());
    assert_eq!((a.issued, a.copied), (0, 0));
    assert!(a.mem.data[8192..].iter().all(|b| *b == 0));
    a.mem.space.test_page(5)[3] = saved;
    a.enqueue(x, 0, y, 0, 4097).unwrap();
    assert_eq!(a.step(1), Ok(1));
    a.mem.space.test_page(5)[3] = 0;
    assert!(a.step(1).is_err());
    assert_eq!(a.step(0), Err(EIO));
    assert_eq!((a.retired, a.copied, a.mem.data[12288]), (0, 4096, 0));
    a.mem.space.test_page(5)[3] = saved;
    assert_eq!(a.mem.release(y, a.retired), Err(BUSY));
    a.close().unwrap();
}

#[test]
fn randomized_cross_page_fifo_matches_byte_reference() {
    let mut s = scratch();
    let mut data = vec![0; 65536];
    let mut seed = 13u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize
    };
    for x in &mut data {
        *x = next() as u8;
    }
    let mut expected = data.clone();
    let mut a = App::new(1, 18, &mut s, &mut data).unwrap();
    let (x, y) = buffers(&mut a, 32761);
    let mut total = 0;
    for batch in 0..256 {
        for i in 0..8 {
            let len = next() % 32762;
            let from = next() % (32762 - len);
            let to = next() % (32762 - len);
            let (src, dst, p, q) = if next() & 1 == 0 {
                (x, y, 0, 32768)
            } else {
                (y, x, 32768, 0)
            };
            assert_eq!(
                a.enqueue(src, from as u64, dst, to as u64, len as u64),
                Ok(8 * batch + i + 1)
            );
            expected.copy_within(p + from..p + from + len, q + to);
            total += len as u64;
        }
        while a.pending() != 0 {
            a.step(1 + next() as u64 % 23).unwrap();
        }
        assert_eq!(a.copied, total);
        assert_eq!(a.mem.data, expected.as_slice());
    }
    assert_eq!(a.retired, 2048);
    a.close().unwrap();
}

#[test]
fn full_heap_and_crossing_the_packet_tag_wrap() {
    let mut s = scratch();
    let mut data = vec![0; memory::LIMIT as usize];
    let mut a = App::new(9, 1, &mut s, &mut data).unwrap();
    let size = memory::LIMIT / 2;
    let (x, y) = buffers(&mut a, size);
    assert_eq!(a.mem.space.used_tables(), 9);
    assert!(a.mem.allocate(1).is_err());
    a.mem.data[..size as usize].fill(0xba);
    a.queue.ring.last = u64::from(u32::MAX) - 1;
    a.put = (a.queue.ring.last & MASK) as u32;
    a.get = a.put;
    let sem = a
        .mem
        .ctrl(a.mem.control[2], SEM, 4, Access::ReadWrite)
        .unwrap();
    a.mem.commands[sem].copy_from_slice(&(a.queue.ring.last as u32).to_le_bytes());
    a.enqueue(x, 0, y, 0, size).unwrap();
    while a.pending() > 0 {
        assert_eq!(a.step(64), Ok(64));
    }
    assert_eq!(a.copied, size);
    assert_eq!(a.queue.ring.last, u64::from(u32::MAX) - 1 + 1024);
    assert!(a.mem.data.iter().all(|b| *b == 0xba));
    a.close().unwrap();
}

#[test]
fn wire_errors_and_worker_requeue_follow_open_lifetime() {
    use core::ffi::c_void;
    let mut ptr: *mut c_void = core::ptr::null_mut();
    let mut send = |op: u64, args: [u64; 6], payload: &[u8]| {
        let mut raw = Vec::from(*b"GCL6COPY");
        raw.extend_from_slice(&op.to_le_bytes());
        for a in args {
            raw.extend_from_slice(&a.to_le_bytes());
        }
        raw.extend_from_slice(payload);
        let mut reply = [0u8; 4160];
        let n = unsafe {
            io::gcl_app_request(&mut ptr, 1, 7, raw.as_ptr(), raw.len(), reply.as_mut_ptr())
        };
        (
            n,
            u64::from_le_bytes(reply[16..24].try_into().unwrap()),
            ptr,
        )
    };
    for cap in [0, 1, 4097, memory::LIMIT + PAGE, u64::MAX] {
        assert_eq!(
            send(1, [cap, 0, 0, 0, 0, 0], &[]),
            (INVALID, 0, core::ptr::null_mut())
        );
    }
    let (n, _, handle) = send(1, [1 << 20, 0, 0, 0, 0, 0], &[]);
    assert_eq!(n, 64);
    assert_eq!(send(1, [PAGE, 0, 0, 0, 0, 0], &[]).0, BUSY);
    assert_eq!(send(2, [PAGE, 0, 0, 0, 0, 1], &[]).0, INVALID);
    let x = send(2, [1 << 19, 0, 0, 0, 0, 0], &[]).1;
    let y = send(2, [1 << 19, 0, 0, 0, 0, 0], &[]).1;
    assert_eq!(send(4, [x, 1, 7, 0, 0, 0], &[4; 6]).0, INVALID);
    assert_eq!(send(4, [x, 1, 7, 0, 0, 0], &[4; 7]).0, 64);
    assert_eq!(send(6, [x, 0, y, 0, 1 << 19, 0], &[]).1, 1);
    assert_eq!(send(8, [0; 6], &[]).0, 64);
    for expected in [1, 1, 1, 0, 0] {
        assert_eq!(unsafe { io::gcl_app_pump(handle) }, expected);
    }
    assert_eq!(send(5, [y, 1, 7, 0, 0, 0], &[]).0, 71);
    assert_eq!(send(6, [y, 0, x, 0, 1 << 19, 0], &[]).1, 2);
    unsafe {
        io::gcl_app_drop(handle);
    }
}
