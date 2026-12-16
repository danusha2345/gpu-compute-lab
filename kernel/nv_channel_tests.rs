// SPDX-License-Identifier: GPL-2.0-only
use super::*;
use crate::nv_mmu::{self, Access, Aperture};
const BASE: u64 = 0x2_001f_5000;
const PA: u64 = 0x0400_0000;

fn arena(slots: &mut [Slot], id: u64, epoch: u64, pages: u64) -> Arena<'_> {
    // Identical numeric source ranges in different apertures are intentional.
    Arena::new(
        id,
        epoch,
        &[Range {
            start: PA,
            end: PA + pages * PAGE,
        }],
        &[],
        slots,
    )
    .unwrap()
}

fn fixture<F: FnOnce(&mut Image<'_, '_>, &mut Arena<'_>, &mut Arena<'_>)>(epoch: u64, f: F) {
    let mut cpu = [Slot::EMPTY; 8];
    let mut dev = [Slot::EMPTY; 8];
    let mut local = arena(&mut dev, 1, epoch, 16);
    let mut sys = arena(&mut cpu, 2, epoch, 10);
    let mut words = vec![u64::MAX; WORDS];
    let (pages, data) = words.split_at_mut(TABLE_COUNT * TABLE_WORDS);
    let mut bindings = [None; 5];
    let mut space = Space::new(&mut local, 3, pages, &mut bindings).unwrap();
    let mut im = Image::new(&mut space, 3, Layout::packed(BASE).unwrap(), data).unwrap();
    im.bind(&mut local, &mut sys).unwrap();
    assert_eq!(im.space.used_tables(), 6);
    assert_eq!((local.free_bytes(), sys.free_bytes()), (6 * PAGE, 0));
    f(&mut im, &mut local, &mut sys);
    im.release(&mut local, &mut sys).unwrap();
    assert_eq!(
        (local.free_bytes(), sys.free_bytes()),
        (16 * PAGE, 10 * PAGE)
    );
    assert!(data.iter().all(|&word| word == 0));
}

#[test]
fn rollover_and_split_tables() {
    assert_eq!(preflight(&mut vec![0; WORDS]), Ok(6912));
    assert!(preflight(&mut vec![0; WORDS - 1]).is_err());
    fixture(1, |im, local, sys| {
        let (src, dst) = im.layout.ranges(0).unwrap();
        assert_eq!(src + 128, BASE + 11 * PAGE);
        assert_ne!(
            im.offset(Source, src + 124, false).unwrap() + 1,
            im.offset(Source, src + 128, false).unwrap()
        );
        assert_eq!(im.offset(Source, src, true), Err(-13));
        let source = im.run(Source).unwrap();
        let pte = nv_mmu::pte(source.pa, Aperture::Vram, Access::ReadOnly, false).unwrap();
        assert_eq!(im.space.test_page(4)[511], pte.to_le());
        assert!(im.offset(Source, dst, false).is_err());
        assert!(im.offset(Ring, im.layout.push, false).is_err());
        let stats = drive(im, local, sys).unwrap();
        assert_eq!(
            stats,
            Stats {
                submitted: 18,
                retired: 18,
                bytes: 6912,
                fence: 4294967312
            }
        );
    });
}

#[test]
fn delayed_poll_retires_only_the_proven_prefix_across_both_wraps() {
    fixture(2, |im, _, _| {
        let mut q = im.start(plan::START).unwrap();
        let a = im.stage(&mut q).unwrap();
        let b = im.stage(&mut q).unwrap();
        let c = im.stage(&mut q).unwrap();
        im.replay(&q, a).unwrap();
        im.replay(&q, b).unwrap();
        assert_eq!(im.cursors(), Ok((0, 1)));
        let sem = im.layout.sem;
        assert_eq!(im.load(Signal, sem), Ok(0));
        assert_eq!(im.retire(&mut q, b), Err(EPROTO));
        for bogus in [u32::MAX - 2, 1, 2] {
            im.seed(Signal, sem, bogus).unwrap();
            assert_eq!(im.retire(&mut q, a), Err(EPROTO));
            assert_eq!(q.arena.occupied, 7);
        }
        im.seed(Signal, sem, u32::MAX).unwrap();
        im.retire(&mut q, a).unwrap();
        assert_eq!(im.retire(&mut q, b), Err(EIO));
        assert_eq!(q.arena.occupied, 6);
        im.seed(Signal, sem, 0).unwrap();
        im.replay(&q, c).unwrap();
        im.retire(&mut q, b).unwrap();
        im.retire(&mut q, c).unwrap();
        assert_eq!(q.arena.occupied, 0);
        assert!(q.ring.idle());
    });
}

#[test]
fn get_is_not_a_completion_and_semaphore_alone_is_insufficient() {
    fixture(3, |im, local, sys| {
        let mut q = im.start(0).unwrap();
        let a = im.stage(&mut q).unwrap();
        assert!(im.start(0).is_err());
        im.write(USERD, 1 | (1 << 32)).unwrap();
        assert_eq!(im.retire(&mut q, a), Err(EIO));
        im.write(USERD, 1 << 32).unwrap();
        im.seed(Signal, im.layout.sem, 1).unwrap();
        assert_eq!(im.retire(&mut q, a), Err(EPROTO));
        assert_eq!(q.arena.occupied, 1);
        assert_eq!(im.release(local, sys), Err(-16));
        for r in [Ring, Push, Signal, Source, Target] {
            let run = im.run(r).unwrap();
            assert_eq!(im.space.unmap(run.map, 0), Err(-16));
            let released = match r {
                Source | Target => local.free(3, run.buffer),
                _ => sys.free(3, run.buffer),
            };
            assert_eq!(released, Err(-16));
        }
        im.seed(Signal, im.layout.sem, 0).unwrap();
        im.replay(&q, a).unwrap();
        im.retire(&mut q, a).unwrap();
        assert_eq!(im.retire(&mut q, a), Err(EPROTO));
    });
}

#[test]
fn failure_before_completion_keeps_lease() {
    fixture(4, |im, _, _| {
        let mut q = im.start(0).unwrap();
        let t = im.stage(&mut q).unwrap();
        for i in 0..DWORDS {
            let va = im.layout.push + 4 * i as u64;
            let old = im.load(Push, va).unwrap();
            im.seed(Push, va, old ^ 1).unwrap();
            assert_eq!(im.replay(&q, t), Err(EPROTO));
            assert_eq!(im.cursors(), Ok((0, 1)));
            assert_eq!(im.retire(&mut q, t), Err(EIO));
            assert_eq!(q.arena.occupied, 1);
            im.seed(Push, va, old).unwrap();
        }
        let slot = im.offset(Ring, im.layout.ring, false).unwrap() / 2;
        let raw = im.read(slot).unwrap();
        for bit in 0..64 {
            im.write(slot, raw ^ (1 << bit)).unwrap();
            assert_eq!(im.replay(&q, t), Err(EPROTO));
            assert_eq!(im.cursors(), Ok((0, 1)));
        }
        im.write(slot, raw).unwrap();
        im.replay(&q, t).unwrap();
        im.retire(&mut q, t).unwrap();
    });
}

#[test]
fn corrupted_tree_fails_closed_before_publication_and_reservation_is_reusable() {
    fixture(5, |im, _, _| {
        let mut q = im.start(0).unwrap();
        let va = im.layout.src;
        let path = nv_mmu::path(va).unwrap();
        for (page, index) in
            path.into_iter()
                .enumerate()
                .chain([(4, 501), (4, 502), (4, 510), (5, 2)])
        {
            let raw = std::mem::take(&mut im.space.test_page(page)[index]);
            assert_ne!(raw, 0);
            assert!(im.stage(&mut q).is_err());
            assert_eq!(im.cursors(), Ok((0, 0)));
            assert_eq!(im.submitted, 0);
            assert_eq!(q.ring.last, 0);
            assert!(q.ring.idle());
            assert_eq!(q.arena.occupied, 0);
            assert_eq!(q.words, [0; DEPTH]);
            assert!(q.pins.iter().all(Option::is_none));
            im.space.test_page(page)[index] = raw;
        }
        let t = im.stage(&mut q).unwrap();
        assert_eq!(t.t, Ticket { slot: 0, fence: 1 });
        im.replay(&q, t).unwrap();
        im.retire(&mut q, t).unwrap();
    });
}

#[test]
fn bad_second_page_cannot_modify_a_prefix_or_publish_a_semaphore() {
    fixture(6, |im, _, _| {
        let mut q = im.start(0).unwrap();
        let (src, dst) = im.layout.ranges(0).unwrap();
        for i in 0..LENGTH / 4 {
            im.seed(Source, src + 4 * u64::from(i), i + 1).unwrap();
            im.seed(Target, dst + 4 * u64::from(i), GUARD).unwrap();
        }
        let t = im.stage(&mut q).unwrap();
        let saved = im.space.test_page(5)[2];
        let foreign = im.run(Source).unwrap().pa;
        let overlap = im.run(Signal).unwrap().pa;
        for invalid in [
            0,
            nv_mmu::pte(foreign, Aperture::Vram, Access::ReadWrite, false).unwrap(),
            nv_mmu::pte(overlap, Aperture::Sys, Access::ReadWrite, false).unwrap(),
            nv_mmu::pte(PA, Aperture::Vram, Access::ReadWrite, false).unwrap(),
        ] {
            im.space.test_page(5)[2] = invalid.to_le();
            assert_eq!(im.replay(&q, t), Err(-74));
            assert_eq!(im.cursors(), Ok((0, 1)));
            assert_eq!(im.load(Signal, im.layout.sem), Ok(0));
            im.space.test_page(5)[2] = saved;
            for i in 0..LENGTH / 4 {
                assert_eq!(im.load(Target, dst + 4 * u64::from(i)), Ok(GUARD));
            }
        }
        im.replay(&q, t).unwrap();
        im.retire(&mut q, t).unwrap();
        for i in 0..LENGTH / 4 {
            assert_eq!(im.load(Target, dst + 4 * u64::from(i)), Ok(i + 1));
        }
    });
}

#[test]
fn late_reply_and_old_queue_cannot_match_after_reopening_the_same_va() {
    let mut old = None;
    fixture(7, |im, _, _| {
        let mut q = im.start(0).unwrap();
        let t = im.stage(&mut q).unwrap();
        im.replay(&q, t).unwrap();
        im.retire(&mut q, t).unwrap();
        old = Some((q, t));
    });
    let (mut stale, ticket) = old.unwrap();
    fixture(8, |im, _, _| {
        let mut q = im.start(0).unwrap();
        let current = im.stage(&mut q).unwrap();
        assert_eq!(ticket.t, current.t);
        assert_ne!(ticket.ring, current.ring);
        assert_eq!(im.replay(&q, ticket), Err(EPROTO));
        assert_eq!(im.replay(&stale, current), Err(EPROTO));
        assert_eq!(im.stage(&mut stale), Err(EPROTO));
        im.replay(&q, current).unwrap();
        assert_eq!(im.retire(&mut q, ticket), Err(EPROTO));
        assert_eq!(im.retire(&mut stale, current), Err(EPROTO));
        assert_eq!(q.arena.occupied, 1);
        im.retire(&mut q, current).unwrap();
    });
}

#[test]
fn capacity_errors_unwind_both_domains_and_the_root() {
    for (n, m) in [(5, 10), (6, 10), (9, 10), (10, 1), (10, 8), (10, 9)] {
        let mut cpu = [Slot::EMPTY; 8];
        let mut dev = [Slot::EMPTY; 8];
        let mut local = arena(&mut dev, 1, n, n);
        let mut sys = arena(&mut cpu, 2, n, m);
        let mut image = vec![u64::MAX; WORDS];
        assert_eq!(
            run(
                &mut local,
                &mut sys,
                &mut image,
                Layout::packed(BASE).unwrap()
            ),
            Err(-12)
        );
        assert_eq!((local.free_bytes(), sys.free_bytes()), (n * PAGE, m * PAGE));
    }
}

#[test]
fn nonadjacent_virtual_regions_and_exhaustion_of_table_pool() {
    let mut dev = [Slot::EMPTY; 8];
    let mut cpu = [Slot::EMPTY; 8];
    let mut local = arena(&mut dev, 1, 9, 10);
    let mut sys = arena(&mut cpu, 2, 9, 10);
    let mut data = vec![0; WORDS];
    let layouts = [
        [1 << 29, 1 << 30, 1 << 31, 1 << 32, 1 << 33],
        [
            BASE + 32 * PAGE,
            BASE + 20 * PAGE,
            BASE + 2 * PAGE,
            BASE + 10 * PAGE,
            BASE + 14 * PAGE,
        ],
    ];
    for (i, bases) in layouts.into_iter().enumerate() {
        let res = run(&mut local, &mut sys, &mut data, Layout::new(bases).unwrap());
        if i == 0 {
            assert_eq!(res, Err(-28))
        } else {
            assert_eq!(res.unwrap().retired, 18)
        }
        assert_eq!(
            (local.free_bytes(), sys.free_bytes()),
            (10 * PAGE, 10 * PAGE)
        );
    }
}

#[test]
fn missing_pushbuffer_lease_never_retires_a_ticket() {
    let mut q = NvRing::new(BASE, DEPTH as u32).unwrap();
    let t = q.prepare(68, false).unwrap();
    let _pin = q.pins[0].take().unwrap();
    assert_eq!(q.complete(t), Err(EPROTO));
    assert_eq!(q.ring.live[0], t.fence);
    assert_eq!(q.arena.occupied, 1);
    assert!(q.ring.failed);
}
