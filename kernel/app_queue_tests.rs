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
            io::gcl_app_request(
                &mut ptr,
                1,
                7,
                raw.as_ptr(),
                raw.len(),
                reply.as_mut_ptr(),
                core::ptr::null_mut(),
            )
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

#[test]
fn stale_completion_cannot_retire_a_new_generation_with_identical_ticket() {
    let mut s = scratch();
    let mut d = vec![0; 4 * 4096];
    let mut a = App::new(27, 19, &mut s, &mut d).unwrap();
    let (x, y) = buffers(&mut a, 8192);
    assert_eq!(a.expire(), STALE);
    assert_eq!(a.arm(0), Err(BUSY));
    let mut old: Option<Issued> = None;
    for i in 0..64 {
        assert_eq!(a.submit(Kind::Transform, [x, 4, y, 8, 129]), Ok(i + 1));
        a.arm(0).unwrap();
        for _ in 0..10 {
            assert_eq!(a.pump(32), 2);
        }
        assert_eq!(a.queue.arena.occupied, 1);
        assert_eq!(a.queue.ring.last, 1);
        let current = a.recovery.held.unwrap();
        if let Some(saved) = old {
            assert_eq!(saved.packet, current.packet);
            assert_eq!(saved.ring, current.ring);
            assert_ne!(saved.epoch, current.epoch);
            assert_eq!(a.finish(saved), Err(STALE));
            assert_eq!(a.recovery.held, Some(current));
            assert_eq!(a.queue.arena.occupied, 1);
        }
        old = Some(current);
        assert_eq!(a.expire(), -110);
        assert_eq!(a.expire(), -110);
        assert_eq!(a.pump(32), -110);
        assert_eq!(a.recovery.timeouts, i + 1);
        assert_eq!(a.reset(), Ok(1));
        assert_eq!(a.recovery.epoch, i + 2);
        assert_eq!(a.recovery.last_complete, 0);
        assert_eq!(a.recovery.canceled, i + 1);
        assert_eq!(a.mem.commands.iter().copied().max(), Some(0));
    }
    assert_eq!(a.submit(Kind::Transform, [x, 4, y, 8, 129]), Ok(65));
    assert_eq!(a.pump(32), 0);
    assert_eq!(
        (a.recovery.last_complete, a.computed, a.launches),
        (65, 129, 1)
    );
    a.close().unwrap();
}

#[test]
fn cancel_halfway_through_copy_preserves_neighbors_and_unstarted_jobs() {
    let mut s = scratch();
    let mut d = vec![0; 4 * 4096];
    let mut a = App::new(1, 37, &mut s, &mut d).unwrap();
    let (x, y) = buffers(&mut a, 8192);
    a.mem.data[..8192].fill(0xef);
    a.mem.data[8192..].fill(0x54);
    a.enqueue(x, 0, y, 0, 1).unwrap();
    a.enqueue(x, 4019, y, 100, 4097).unwrap();
    a.submit(Kind::Transform, [x, 0, y, 5000, 500]).unwrap();
    assert_eq!(a.step(2), Ok(2));
    assert_eq!(a.copied, 78);
    assert_eq!(a.reset(), Ok(2));
    assert_eq!(a.recovery.last_complete, 1);
    assert_eq!(a.pending(), 0);
    assert_eq!(a.reset(), Ok(0));
    for (i, &byte) in a.mem.data[8192..].iter().enumerate() {
        let expected = match i {
            0 => 0xef,
            100..=176 => 0,
            _ => 0x54,
        };
        assert_eq!(byte, expected);
    }
    assert_eq!(a.enqueue(x, 0, y, 9, 20), Ok(4));
    assert_eq!(a.step(4), Ok(1));
    a.close().unwrap();
}

#[test]
fn corrupted_translation_cannot_be_reactivated_by_reset() {
    let mut s = scratch();
    let mut d = vec![0; 4 * 4096];
    let mut a = App::new(1, 88, &mut s, &mut d).unwrap();
    let (x, y) = buffers(&mut a, 8192);
    a.enqueue(x, 0, y, 0, 8192).unwrap();
    a.arm(1).unwrap();
    assert_eq!(a.pump(32), 2);
    assert_eq!(a.expire(), -110);
    let saved = std::mem::take(&mut a.mem.space.test_page(5)[3]);
    assert!(a.reset().is_err());
    assert_eq!(a.recovery.epoch, 1);
    assert_eq!(a.pending(), 1);
    assert_eq!(a.pump(32), -110);
    assert_eq!(a.mem.release(y, a.retired), Err(BUSY));
    a.mem.space.test_page(5)[3] = saved;
    assert_eq!(a.reset(), Ok(1));
    a.close().unwrap();
}

#[test]
fn compute_boundaries_mixed_commands_and_in_place_disjoint_spans() {
    let mut s = scratch();
    let mut d = vec![0; 40960];
    let mut a = App::new(3, 97, &mut s, &mut d).unwrap();
    let (x, y) = buffers(&mut a, 20480);
    for args in [
        [x, 0, y, 0, 0],
        [x, 2, y, 4, 3],
        [x, 4, y, 2, 3],
        [x, 0, y, 0, u64::MAX],
        [x, 0, x, 4, 2],
        [x, 0, y, 20480, 1],
        [x, u64::MAX - 3, y, 4, 1],
    ] {
        assert_eq!(a.submit(Kind::Transform, args), Err(INVALID));
    }
    assert_eq!(a.issued, 0);
    let mut total = 0u64;
    for words in [1u64, 127, 128, 129, 1023, 1024, 1025, 2047, 3073, 4096] {
        for (i, b) in a.mem.data.iter_mut().enumerate() {
            *b = (i.wrapping_mul(113) ^ (i >> 7)) as u8;
        }
        let mut oracle = a.mem.data.to_vec();
        a.submit(Kind::Transform, [x, 4092, y, 20, words]).unwrap();
        a.enqueue(y, 20, x, 40, 4 * words).unwrap();
        for i in 0..words as usize {
            let p = 4092 + 4 * i;
            let value = u32::from_le_bytes(a.mem.data[p..p + 4].try_into().unwrap());
            let out = (((u64::from(value) * 1664525 + 1013904223) as u32) ^ i as u32).to_le_bytes();
            for start in [20480 + 20, 40] {
                oracle[start + 4 * i..start + 4 * i + 4].copy_from_slice(&out);
            }
        }
        while a.pending() > 0 {
            a.step(1).unwrap();
        }
        assert_eq!(a.mem.data, oracle);
        total += words;
        assert_eq!((a.computed, a.copied), (total, 4 * total));
    }
    a.submit(Kind::Transform, [x, 0, x, 512, 128]).unwrap();
    assert_eq!(a.step(1), Ok(1));
    a.close().unwrap();
}

#[test]
fn staged_image_corruption_is_detected_before_compute() {
    let mut s = scratch();
    let mut d = vec![0; 2 * 4096];
    let mut a = App::new(2, 7, &mut s, &mut d).unwrap();
    let (x, y) = buffers(&mut a, 4096);
    a.submit(Kind::Transform, [x, 0, y, 4, 129]).unwrap();
    a.arm(0).unwrap();
    assert_eq!(a.pump(32), 2);
    let Some(Job::Buffer(job)) = &a.jobs[0] else {
        panic!()
    };
    let c = job.plan.chunk(0).unwrap();
    let pb = (PUSH - RING) as usize;
    let verify = |a: &App<'_>| {
        compute::validate(
            &a.mem,
            &a.mem.commands[pb..pb + 4 * gpu::PUSH_WORDS],
            c,
            0,
            1,
            Kind::Transform,
            0,
        )
        .is_ok()
    };
    assert!(verify(&a));
    for (addr, bytes) in [
        (PUSH, 4 * gpu::PUSH_WORDS),
        (memory::CODE, 512),
        (memory::CB, 4 * gpu::CB_WORDS),
        (memory::QMD, 4 * gpu::QMD_WORDS),
    ] {
        for offset in 0..bytes {
            let i = (addr - RING) as usize + offset;
            a.mem.commands[i] ^= 1;
            assert!(!verify(&a));
            a.mem.commands[i] ^= 1;
        }
    }
    assert!(verify(&a));
    assert!(a.mem.data.iter().all(|&b| b == 0));
    a.close().unwrap();
}

#[test]
fn raw_fd_timeout_blocks_mutations_until_valid_reset() {
    use core::ptr;
    let mut state = ptr::null_mut();
    let mut reply = [0u8; 4160];
    let mut call = |op: u64, args: [u64; 6]| {
        let mut req = Vec::from(*b"GCL6COPY");
        req.extend(op.to_le_bytes());
        for x in args {
            req.extend(x.to_le_bytes());
        }
        let rc = unsafe {
            io::gcl_app_request(
                &mut state,
                1,
                41,
                req.as_ptr(),
                req.len(),
                reply.as_mut_ptr(),
                ptr::null_mut(),
            )
        };
        let value = u64::from_le_bytes(reply[16..24].try_into().unwrap());
        (rc, value, state)
    };
    let (rc, _, handle) = call(1, [8192, 0, 0, 0, 0, 0]);
    assert_eq!(rc, 64);
    let x = call(2, [4096, 0, 0, 0, 0, 0]).1;
    let y = call(2, [4096, 0, 0, 0, 0, 0]).1;
    assert_eq!(call(10, [x, 0, y, 0, 5, 0]).1, 1);
    assert_eq!(call(11, [0; 6]).0, 64);
    assert_eq!(unsafe { io::gcl_app_pump(handle) }, 2);
    assert_eq!(unsafe { io::gcl_app_expire(handle) }, -110);
    for op in [2, 3, 4, 5, 6, 7, 8, 10, 11] {
        assert_eq!(call(op, [0; 6]).0, -110);
    }
    assert_eq!(call(9, [1; 6]).0, INVALID);
    assert_eq!(call(12, [0; 6]), (96, 1, handle));
    assert_eq!(call(9, [0; 6]), (64, 1, handle));
    assert_eq!(call(12, [0; 6]), (96, 2, handle));
    assert_eq!(call(10, [x, 0, y, 0, 17, 0]), (64, 2, handle));
    assert_eq!(unsafe { io::gcl_app_pump(handle) }, 0);
    unsafe {
        io::gcl_app_drop(handle);
    }
}

#[test]
fn bytecode_is_canonical_bounded_and_has_exactly_one_final_return() {
    for bad in [&[][..], &[0; 7], &[0; 9], &[0; 16], &[0; 2056]] {
        assert_eq!(program::verify(bad), Err(INVALID));
    }
    for op in 0..=255u8 {
        let mut seq = [0u8; 16];
        seq[0] = op;
        assert_eq!(program::verify(&seq).is_ok(), (1..=12).contains(&op));
    }
    for reg in 0..=255u8 {
        let mut seq = [0u8; 16];
        seq[0] = 2;
        for offset in [1, 2, 3, 10] {
            seq[offset] = reg;
            assert_eq!(program::verify(&seq).is_ok(), reg < 8);
            seq[offset] = 0;
        }
    }
    for byte in [4, 5, 6, 7, 9, 11, 12, 13, 14, 15] {
        let mut seq = [0u8; 16];
        seq[0] = 2;
        seq[byte] = 1;
        assert_eq!(program::verify(&seq), Err(INVALID));
    }
    let mut full = vec![0u8; 2048];
    for ins in full[..2040].as_chunks_mut::<8>().0 {
        ins[..4].copy_from_slice(&[2, 0, 0, 1]);
    }
    assert_eq!(program::verify(&full), Ok(()));
    assert_eq!(program::run(&full, 0xffff_fffe, 2), Ok(508));
    assert_eq!(program::verify(&full[..2040]), Err(INVALID));
    full[2040] = 2;
    full.extend([0; 8]);
    assert_eq!(program::verify(&full), Err(INVALID));
}

#[test]
fn programs_are_private_pinned_and_reusable_after_gr_recovery() {
    let mut s = scratch();
    let mut data = vec![0xa5; 32768];
    let mut a = App::new(2, 71, &mut s, &mut data).unwrap();
    let (x, y) = buffers(&mut a, 16384);
    a.mem.data.fill(0x31);
    let mut bytes = [5, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let id = a.mem.programs.load(71, &bytes).unwrap();
    bytes[0] = 4; // changing the original upload must have no effect
    for _ in 1..DEPTH {
        a.mem.programs.load(71, &bytes).unwrap();
    }
    assert_eq!(a.mem.programs.load(71, &bytes), Err(ENOSPC));
    let args = [x, 4092, y, 8, 2051];
    for bad in [id ^ (1u64 << 32), x, 0] {
        assert_eq!(a.submit(Kind::Program(bad), args), Err(STALE));
    }
    a.submit(Kind::Program(id), args).unwrap();
    a.arm(1).unwrap();
    assert_eq!(a.pump(32), 1);
    assert_eq!(a.pump(32), 2);
    assert_eq!(a.unload(id), Err(BUSY));
    assert_eq!(a.expire(), -110);
    assert_eq!(a.reset(), Ok(1));
    assert_eq!(&a.mem.data[16392..16396], &[0; 4]);
    assert_eq!(a.mem.data[16396], 0x31);
    a.submit(Kind::Program(id), args).unwrap();
    a.submit(Kind::Transform, [x, 0, y, 0, 1]).unwrap();
    while a.pending() > 0 {
        a.step(32).unwrap();
    }
    for i in 0..2051usize {
        let off = 16392 + i * 4;
        assert_eq!(
            a.mem.data[off..off + 4],
            (0x31313131u32 ^ i as u32).to_le_bytes()
        );
    }
    a.unload(id).unwrap();
    assert_ne!(a.mem.programs.load(71, &bytes).unwrap(), id);
    assert_eq!(a.submit(Kind::Program(id), args), Err(STALE));
    a.close().unwrap();
}

#[test]
fn wait_blocks_only_its_suffix_and_drops_one_reference_per_slot() {
    let line = dependency::Mock::default();
    let handle = core::ptr::from_ref(&line).cast_mut().cast();
    let mut s = scratch();
    let mut data = vec![0; 8192];
    let mut a = App::new(5, 91, &mut s, &mut data).unwrap();
    let (x, y) = buffers(&mut a, 4096);
    a.enqueue(x, 0, y, 0, 1).unwrap();
    unsafe {
        a.wait_for(handle, 1).unwrap();
    }
    a.enqueue(x, 1, y, 1, 2).unwrap();
    assert_eq!(a.pump(32), 3);
    assert_eq!((a.copied, a.retired), (1, 1));
    for _ in 0..64 {
        assert_eq!(a.step(32), Ok(0));
    }
    assert_eq!(a.expire(), STALE);
    assert_eq!(line.releases.get(), 0);
    line.status.set(1);
    assert_eq!(a.pump(32), 0);
    assert_eq!((a.copied, a.retired, line.releases.get()), (3, 3, 1));
    for i in 1..=DEPTH {
        unsafe {
            a.wait_for(handle, i as u64).unwrap();
        }
    }
    assert_eq!(unsafe { a.wait_for(handle, 1) }, Err(ENOSPC));
    line.status.set(-125);
    assert_eq!(a.pump(32), -125);
    assert_eq!(a.pump(32), -125);
    assert_eq!(a.reset(), Ok(8));
    assert_eq!(line.releases.get(), 9);
    unsafe {
        a.wait_for(handle, 1).unwrap();
    }
    a.close().unwrap();
    assert_eq!(line.releases.get(), 10);
}

#[test]
fn changed_interpreter_or_uploaded_instruction_rejected_before_data_write() {
    let mut s = scratch();
    let mut data = vec![0; 8192];
    let mut a = App::new(1, 9, &mut s, &mut data).unwrap();
    let (x, y) = buffers(&mut a, 4096);
    let mut bytes = vec![0u8; 2048];
    for op in bytes[..2040].as_chunks_mut::<8>().0 {
        op[0] = 2;
    }
    let id = a.mem.programs.load(9, &bytes).unwrap();
    a.submit(Kind::Program(id), [x, 0, y, 0, 1024]).unwrap();
    a.arm(0).unwrap();
    assert_eq!(a.pump(32), 2);
    let Some(Job::Buffer(b)) = &a.jobs[0] else {
        panic!()
    };
    let c = b.plan.chunk(0).unwrap();
    let verify = |a: &App<'_>| {
        let pb = (PUSH - RING) as usize;
        compute::validate(
            &a.mem,
            &a.mem.commands[pb..pb + 4 * gpu::PUSH_WORDS],
            c,
            0,
            1,
            Kind::Program(id),
            0,
        )
        .is_ok()
    };
    assert!(verify(&a));
    for page in [memory::CODE, memory::BYTECODE] {
        for i in 0..2048 {
            let at = (page - RING) as usize + i;
            a.mem.commands[at] ^= 1;
            assert!(!verify(&a));
            a.mem.commands[at] ^= 1;
        }
    }
    assert!(verify(&a));
    assert!(a.mem.data.iter().all(|b| *b == 0));
    a.close().unwrap();
}

// The consumer starts while the export has written only the first three
// bytes. Reset the consumer mid-import, then import again after overwriting
// the original. No CPU or guest mapping of another queue is required.
#[test]
fn snapshot_visibility_lifetime_and_partial_import_recovery() {
    let mut payload = vec![0u8; 8203];
    let shared = exchange::Mock {
        line: dependency::Mock::default(),
        bytes: payload.as_mut_ptr(),
        length: 8203,
        job: 0.into(),
    };
    let dep = core::ptr::from_ref(&shared).cast_mut().cast();
    let (mut sa, mut sb) = (scratch(), scratch());
    let (mut da, mut db) = (vec![0; 16384], vec![0; 16384]);
    let mut a = App::new(3, 61, &mut sa, &mut da).unwrap();
    let mut b = App::new(4, 62, &mut sb, &mut db).unwrap();
    let x = a.mem.allocate(16384).unwrap();
    let y = b.mem.allocate(16384).unwrap();
    for (i, byte) in a.mem.data.iter_mut().enumerate() {
        *byte = (i % 251) as u8;
    }
    let expected = a.mem.data[4093..12296].to_vec();
    b.mem.data.fill(0xaa);
    // SAFETY: shared and payload outlive both apps and every job.
    unsafe {
        for (h, at, n, e) in [
            (x, 0, 0, INVALID),
            (x, 0, 8202, INVALID),
            (x, 8192, 8203, INVALID),
            (y, 0, 8203, STALE),
        ] {
            assert_eq!(a.exchange(dep, 0, h, at, n), Err(e));
        }
        assert_eq!(a.exchange(dep, 0, x, 4093, 8203), Ok(1));
        shared.job.set(1);
        assert_eq!(b.exchange(dep, 2, y, 17, 8203), Err(INVALID));
        assert_eq!(b.exchange(dep, 1, y, 17, 8203), Ok(1));
    }
    assert_eq!(a.step(1), Ok(1));
    assert_eq!(a.stats.exported, 3);
    assert_eq!(b.pump(32), 3);
    assert_eq!(b.stats.imported, 0);
    assert_eq!(b.mem.release(y, 0), Err(BUSY));
    assert!(b.mem.data.iter().all(|&v| v == 0xaa));
    a.step(32).unwrap();
    assert_eq!(a.stats.exported, 8203);
    assert_eq!(shared.line.releases.get(), 1);
    a.mem.data.fill(0);
    a.close().unwrap();
    shared.line.status.set(1);
    assert_eq!(b.step(1), Ok(1));
    assert_eq!(b.stats.imported, 4079);
    assert_eq!(&b.mem.data[17..4096], &expected[..4079]);
    assert_eq!(b.reset(), Ok(1));
    assert!(b.mem.data[..17].iter().all(|&v| v == 0xaa));
    assert!(b.mem.data[17..4096].iter().all(|&v| v == 0));
    assert!(b.mem.data[4096..].iter().all(|&v| v == 0xaa));
    assert_eq!(unsafe { b.exchange(dep, 1, y, 17, 8203) }, Ok(2));
    assert_eq!(b.pump(32), 0);
    assert_eq!(&b.mem.data[17..8220], expected.as_slice());
    assert_eq!(shared.line.releases.get(), 3);
    assert_eq!(unsafe { b.exchange(dep, 1, y, 17, 8203) }, Ok(3));
    b.close().unwrap();
    assert_eq!(shared.line.releases.get(), 4);
}

#[test]
fn pipeline_hazards_and_wait_split_publications() {
    let line = dependency::Mock::default();
    let handle = core::ptr::from_ref(&line).cast_mut().cast();
    let mut s = scratch();
    let mut data = vec![0; 16384];
    let mut a = App::new(3, 72, &mut s, &mut data).unwrap();
    let (x, y) = buffers(&mut a, 8192);
    a.mem.data.fill(0x23);
    // Two launches read overlapping inputs, with disjoint output regions.
    for to in [0, 1024] {
        a.submit(Kind::Transform, [x, 0, y, to, 256]).unwrap();
    }
    // RAW, WAW and WAR each require a boundary.
    a.submit(Kind::Transform, [y, 0, x, 4096, 256]).unwrap();
    a.submit(Kind::Transform, [y, 0, x, 4096, 256]).unwrap();
    a.submit(Kind::Transform, [x, 0, y, 0, 256]).unwrap();
    unsafe {
        a.wait_for(handle, 7).unwrap();
    }
    a.submit(Kind::Transform, [x, 0, y, 4096, 256]).unwrap();
    assert_eq!(a.pump(32), 3);
    assert_eq!(
        (a.stats.peak, a.stats.batches, a.stats.submitted),
        (2, 4, 5)
    );
    assert_eq!((a.retired, a.pending(), a.get, a.put), (5, 2, 5, 5));
    assert_eq!(a.mem.data[8192 + 4096], 0x23);
    line.status.set(1);
    assert_eq!(a.pump(32), 0);
    assert_eq!((a.stats.batches, a.stats.submitted), (5, 6));
    let f = |x: u32| x.wrapping_mul(1664525).wrapping_add(1013904223);
    assert_eq!(a.mem.data[4096..4100], f(f(0x23232323)).to_le_bytes());
    assert_eq!(a.mem.data[12288..12292], f(0x23232323).to_le_bytes());
    a.close().unwrap();
}

#[test]
fn live_images_wrap_and_tamper_is_confined_to_unretired_suffix() {
    let mut s = scratch();
    let mut data = vec![0; 65536];
    let mut a = App::new(4, 53, &mut s, &mut data).unwrap();
    let (x, y) = buffers(&mut a, 32768);
    a.mem.data.fill(0x74);
    a.queue.ring.last = u64::from(u32::MAX) - 2;
    a.get = 5;
    a.put = 5;
    let sem = a
        .mem
        .ctrl(a.mem.control[2], SEM, 4, Access::ReadWrite)
        .unwrap();
    a.mem.commands[sem].copy_from_slice(&((u32::MAX) - 2).to_le_bytes());
    a.submit(Kind::Transform, [x, 0, y, 0, 8192]).unwrap();
    assert_eq!(a.step(1), Ok(1));
    assert_eq!((a.get, a.put, a.stats.peak), (6, 4, 7));
    assert_eq!(a.mem.flights.iter().flatten().count(), 6);
    assert_eq!(a.queue.arena.occupied.count_ones(), 6);
    // Alter the fourth staged descriptor after publication, before GET.
    let qmd = memory::image(0).unwrap()[3];
    a.mem.commands[(qmd - RING) as usize + 48] ^= 1;
    assert!(a.step(8).is_err());
    assert_eq!(a.computed, 3072);
    assert_eq!(a.queue.arena.occupied.count_ones(), 4);
    assert_eq!(a.reset(), Ok(1));
    assert!(a.mem.flights.iter().all(Option::is_none));
    assert_eq!(a.queue.arena.occupied, 0);
    assert!(a.mem.data[..32768].iter().all(|&v| v == 0x74));
    assert!(a.mem.data[32768..45056].iter().all(|&v| v == 0));
    assert!(a.mem.data[45056..].iter().all(|&v| v == 0x74));
    a.submit(Kind::Transform, [x, 0, y, 0, 8192]).unwrap();
    assert_eq!(a.step(32), Ok(8));
    assert_eq!((a.stats.batches, a.stats.submitted), (3, 15));
    assert_eq!(a.recovery.last_complete, 2);
    a.close().unwrap();
}
