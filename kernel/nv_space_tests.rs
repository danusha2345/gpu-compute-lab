// SPDX-License-Identifier: GPL-2.0-only
use super::*;
use crate::{
    nv_mmu::{self as mmu, Access::*, Aperture::*},
    vram::{Range, Slot},
};

const BASE: u64 = 1 << 33;
const SIZE: u64 = 1 << 30;
fn arena(slots: &mut [Slot], device: u64, epoch: u64) -> Arena<'_> {
    Arena::new(
        device,
        epoch,
        &[Range {
            start: BASE,
            end: BASE + SIZE,
        }],
        &[],
        slots,
    )
    .unwrap()
}
fn map(s: &mut Space<'_>, a: &mut Arena<'_>, h: Handle, va: u64, access: Access) -> Mapping {
    let update = s.map(a, h, va, access).unwrap();
    s.complete(a, update, Ok(())).unwrap();
    update.mapping
}
fn unmap(s: &mut Space<'_>, a: &mut Arena<'_>, m: Mapping) {
    let update = s.unmap(m, 0).unwrap();
    s.complete(a, update, Ok(())).unwrap();
}

#[test]
fn reject_invalid_geometry_and_entire_ranges_crossing_physical_or_virtual_limits() {
    let mut slots = [Slot::EMPTY; 16];
    let mut image = vec![0; 5 * TABLE_WORDS];
    let mut bindings = [None; 2];
    let limit = 1u64 << 37;
    let range = Range {
        start: limit - 6 * PAGE,
        end: limit + 6 * PAGE,
    };
    let mut a = Arena::new(1, 1, &[range], &[], &mut slots).unwrap();
    for id in [0, DRIVER] {
        assert!(matches!(
            Space::new(&mut a, id, &mut image, &mut bindings),
            Err(INVALID)
        ));
    }
    for n in [0, 4 * TABLE_WORDS, 5 * TABLE_WORDS - 1] {
        assert!(matches!(
            Space::new(&mut a, 5, &mut image[..n], &mut bindings),
            Err(INVALID)
        ));
    }
    assert_eq!(a.free_bytes(), 12 * PAGE);
    let mut s = Space::new(&mut a, 5, &mut image, &mut bindings).unwrap();
    let high = a.alloc(5, 2 * PAGE, PAGE).unwrap();
    assert_eq!(s.map(&mut a, high, 0, ReadOnly), Err(INVALID));
    a.free(5, high).unwrap();
    let valid = a.alloc(5, PAGE, PAGE).unwrap();
    for va in [1, 1 << 49, u64::MAX - PAGE + 1] {
        assert_eq!(s.map(&mut a, valid, va, ReadWrite), Err(INVALID));
    }
    let last = map(&mut s, &mut a, valid, (1 << 49) - PAGE, ReadOnly);
    assert_eq!(s.translate(last, (1 << 49) - 1, ReadOnly), Ok(limit - 1));
    unmap(&mut s, &mut a, last);
    a.free(5, valid).unwrap();
    s.close(&mut a).unwrap();
    let mut a = Arena::new(
        1,
        2,
        &[Range {
            start: limit - 4 * PAGE,
            end: limit + PAGE,
        }],
        &[],
        &mut slots,
    )
    .unwrap();
    assert!(matches!(
        Space::new(&mut a, 3, &mut image, &mut bindings),
        Err(INVALID)
    ));
    assert_eq!(a.free_bytes(), 5 * PAGE);
}

#[test]
fn contiguous_virtual_pages_can_back_onto_separate_runs_without_aliasing_the_gap() {
    let mut slots = [Slot::EMPTY; 16];
    let ranges = [
        Range {
            start: BASE + 32 * PAGE,
            end: BASE + 34 * PAGE,
        },
        Range {
            start: BASE,
            end: BASE + 7 * PAGE,
        },
    ];
    let mut a = Arena::new(1, 9, &ranges, &[], &mut slots).unwrap();
    let mut image = vec![0; 5 * TABLE_WORDS];
    let mut bindings = [None; 2];
    let mut s = Space::new(&mut a, 5, &mut image, &mut bindings).unwrap();
    assert_eq!(a.alloc(5, 3 * PAGE, PAGE), Err(-12));
    let h = a.alloc(5, 2 * PAGE, PAGE).unwrap();
    let k = a.alloc(5, 2 * PAGE, PAGE).unwrap();
    let m = map(&mut s, &mut a, h, 0, ReadOnly);
    let n = map(&mut s, &mut a, k, 2 * PAGE, ReadWrite);
    assert_eq!(
        s.translate(m, 2 * PAGE - 1, ReadOnly),
        Ok(BASE + 7 * PAGE - 1)
    );
    assert_eq!(s.translate(n, 2 * PAGE, ReadWrite), Ok(BASE + 32 * PAGE));
    assert_eq!(s.translate(n, 2 * PAGE - 1, ReadOnly), Err(INVALID));
    assert_eq!(s.translate(m, 2 * PAGE, ReadOnly), Err(INVALID));
    assert_eq!(a.free_bytes(), 0);
    unmap(&mut s, &mut a, m);
    unmap(&mut s, &mut a, n);
    s.close(&mut a).unwrap();
    a.free(5, h).unwrap();
    a.free(5, k).unwrap();
    assert_eq!(a.free_bytes(), 9 * PAGE);
}

#[test]
fn multi_leaf_runs_match_a_linear_reference_across_repeated_reclamation() {
    let mut slots = [Slot::EMPTY; 12];
    let mut a = arena(&mut slots, 2, 3);
    let mut image = vec![0; 32 * TABLE_WORDS];
    let mut bindings = [None; 1];
    let mut s = Space::new(&mut a, 42, &mut image, &mut bindings).unwrap();
    let pages = 8193u64;
    let h = a.alloc(42, pages * PAGE, 1 << 21).unwrap();
    let base = a.resolve(42, h).unwrap().start;
    assert_eq!(base % (1 << 21), 0);
    for bit in [21, 29, 38, 47] {
        let va = (1u64 << bit) - PAGE;
        let m = map(&mut s, &mut a, h, va, ReadWrite);
        for i in 0..pages {
            let delta = i * PAGE + (i * 17) % PAGE;
            assert_eq!(s.translate(m, va + delta, ReadWrite), Ok(base + delta));
        }
        unmap(&mut s, &mut a, m);
        assert_eq!(s.used_tables(), 1);
        assert!(s.tree.snapshot()[32..].iter().all(|&word| word == 0));
    }
    a.free(42, h).unwrap();
    s.close(&mut a).unwrap();
    assert_eq!(a.free_bytes(), SIZE);
}

#[test]
fn churn_matches_an_independent_set_of_live_prefixes() {
    use std::collections::BTreeSet;
    // The oracle uses the set of occupied VA prefixes, without walking
    // the serialized tables or relying on the internal node free list.
    const CAP: usize = 16;
    let mut slots = [Slot::EMPTY; 64];
    let mut a = arena(&mut slots, 8, 1);
    let mut image = vec![0; CAP * TABLE_WORDS];
    let mut bindings = [None; 24];
    let mut s = Space::new(&mut a, 6, &mut image, &mut bindings).unwrap();
    let mut active: Vec<(u64, u64, Mapping, Handle)> = vec![];
    let mut random = 0x34ab_8274_19cc_feddu64;
    let mut next = || {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        random
    };
    let prefixes = |active: &[(u64, u64, Mapping, Handle)]| {
        let mut nodes = BTreeSet::new();
        for &(start, end, _, _) in active {
            for shift in [47, 38, 29, 21] {
                for p in (start >> shift)..=((end - 1) >> shift) {
                    nodes.insert((shift, p));
                }
            }
        }
        nodes
    };
    let mut rejected = 0;
    for _ in 0..4096 {
        if !active.is_empty() && (next() % 5 < 2 || active.len() == 24) {
            let i = next() as usize % active.len();
            let (va, _, m, h) = active.swap_remove(i);
            unmap(&mut s, &mut a, m);
            assert_eq!(s.translate(m, va, ReadOnly), Err(STALE));
            a.free(6, h).unwrap();
        } else {
            let shift = [21, 29, 38, 47][next() as usize % 4];
            let start = (1u64 << shift) - 16 * PAGE + (next() % 32) * PAGE;
            let end = start + (1 + next() % 4) * PAGE;
            let mut nodes = prefixes(&active);
            for shift in [47, 38, 29, 21] {
                for p in (start >> shift)..=((end - 1) >> shift) {
                    nodes.insert((shift, p));
                }
            }
            let h = a.alloc(6, end - start, PAGE).unwrap();
            let collision = active.iter().any(|&(lo, hi, _, _)| start < hi && lo < end);
            if collision || nodes.len() >= CAP {
                let code = if collision { EXISTS } else { FULL };
                assert_eq!(s.map(&mut a, h, start, ReadOnly), Err(code));
                a.free(6, h).unwrap();
                rejected += 1;
            } else {
                let m = map(&mut s, &mut a, h, start, ReadOnly);
                active.push((start, end, m, h));
            }
        }
        assert_eq!(s.used_tables(), 1 + prefixes(&active).len());
        for &(lo, hi, m, h) in &active {
            let r = a.resolve(6, h).unwrap();
            assert_eq!(s.translate(m, lo, ReadOnly), Ok(r.start));
            assert_eq!(s.translate(m, hi - 1, ReadOnly), Ok(r.end - 1));
        }
    }
    assert!(rejected > 0);
    for (_, _, m, h) in active {
        unmap(&mut s, &mut a, m);
        a.free(6, h).unwrap();
    }
    s.close(&mut a).unwrap();
    assert_eq!(a.free_bytes(), SIZE);
}

#[test]
fn every_directory_boundary_is_preflighted_before_pinning_or_writing() {
    for (bit, needed) in [(21, 6), (29, 7), (38, 8), (47, 9)] {
        for pages in [needed - 1, needed] {
            let mut slots = [Slot::EMPTY; 8];
            let mut a = arena(&mut slots, 3, 7);
            let mut image = vec![u64::MAX; pages * TABLE_WORDS];
            let mut bindings = [None; 2];
            let mut s = Space::new(&mut a, 5, &mut image, &mut bindings).unwrap();
            let h = a.alloc(5, 2 * PAGE, PAGE).unwrap();
            let base = a.resolve(5, h).unwrap().start;
            let va = (1u64 << bit) - PAGE;
            let before = s.tree.snapshot();
            let free = a.free_bytes();
            if pages < needed {
                assert_eq!(s.map(&mut a, h, va, ReadOnly), Err(FULL));
                assert_eq!(s.tree.snapshot(), before);
                assert_eq!(s.used_tables(), 1);
                assert_eq!(a.free_bytes(), free);
            } else {
                let m = map(&mut s, &mut a, h, va, ReadWrite);
                assert_eq!(s.used_tables(), needed);
                for delta in [0, 1, PAGE - 1, PAGE, PAGE * 2 - 1] {
                    assert_eq!(s.translate(m, va + delta, ReadWrite), Ok(base + delta));
                }
                assert_eq!(s.translate(m, va - 1, ReadOnly), Err(INVALID));
                assert_eq!(s.translate(m, va + 2 * PAGE, ReadOnly), Err(INVALID));
                assert_eq!(s.translate(m, va, Atomic), Err(DENIED));
                assert_eq!(a.free(5, h), Err(BUSY));
                unmap(&mut s, &mut a, m);
                assert_eq!(s.used_tables(), 1);
            }
            a.free(5, h).unwrap();
            s.close(&mut a).unwrap();
            assert_eq!(a.free_bytes(), SIZE);
        }
    }
}

#[test]
fn shared_paths_survive_overlap_refusal_and_neighbor_removal() {
    let mut slots = [Slot::EMPTY; 16];
    let mut a = arena(&mut slots, 1, 4);
    let mut image = vec![0; 6 * TABLE_WORDS];
    let mut bindings = [None; 3];
    let mut s = Space::new(&mut a, 9, &mut image, &mut bindings).unwrap();
    let one = a.alloc(9, PAGE, PAGE).unwrap();
    let two = a.alloc(9, 2 * PAGE, PAGE).unwrap();
    let cut = 1u64 << 21;
    let last = map(&mut s, &mut a, one, cut, Atomic);
    let before = s.tree.snapshot();
    assert_eq!(s.map(&mut a, two, cut - PAGE, ReadOnly), Err(EXISTS));
    assert_eq!(s.tree.snapshot(), before);
    assert_eq!(s.map(&mut a, one, 0, ReadOnly), Err(EXISTS));
    let first = map(&mut s, &mut a, two, cut - 2 * PAGE, ReadOnly);
    assert_eq!(s.used_tables(), 6);
    assert_eq!(s.translate(first, cut - 1, ReadWrite), Err(DENIED));
    unmap(&mut s, &mut a, first);
    assert_eq!(s.used_tables(), 5);
    assert_eq!(
        s.translate(last, cut, Atomic),
        Ok(a.resolve(9, one).unwrap().start)
    );
    assert_eq!(s.translate(first, cut - 1, ReadOnly), Err(STALE));
    let another = map(&mut s, &mut a, two, cut + PAGE, ReadOnly);
    assert_eq!(s.used_tables(), 5);
    unmap(&mut s, &mut a, last);
    assert_eq!(s.used_tables(), 5);
    unmap(&mut s, &mut a, another);
    a.free(9, one).unwrap();
    a.free(9, two).unwrap();
    s.close(&mut a).unwrap();
    assert_eq!(a.free_bytes(), SIZE);
}

#[test]
fn timeouts_cross_device_tokens_and_late_completions_cannot_retire_live_pins() {
    let mut slots = [Slot::EMPTY; 16];
    let mut other = [Slot::EMPTY; 16];
    let mut a = arena(&mut slots, 1, 4);
    let mut b = arena(&mut other, 2, 4);
    let mut image = vec![0; 5 * TABLE_WORDS];
    let mut bindings = [None; 1];
    let mut s = Space::new(&mut a, 6, &mut image, &mut bindings).unwrap();
    let h = a.alloc(6, PAGE, PAGE).unwrap();
    let bad = b.alloc(6, PAGE, PAGE).unwrap();
    let wrong = a.alloc(7, PAGE, PAGE).unwrap();
    assert_eq!(s.map(&mut a, wrong, 0, Atomic), Err(STALE));
    assert_eq!(s.map(&mut b, bad, 0, Atomic), Err(STALE));
    assert_eq!(s.map(&mut a, bad, 0, Atomic), Err(STALE));
    let u = s.map(&mut a, h, 0, ReadOnly).unwrap();
    assert_eq!(s.complete(&mut a, u, Err(-110)), Err(-110));
    assert_eq!(s.complete(&mut b, u, Ok(())), Err(STALE));
    assert_eq!(s.translate(u.mapping, 0, ReadOnly), Err(BUSY));
    assert_eq!(a.free(6, h), Err(BUSY));
    assert_eq!(s.close(&mut a), Err(BUSY));
    s.complete(&mut a, u, Ok(())).unwrap();
    assert_eq!(s.complete(&mut a, u, Ok(())), Err(STALE));
    s.mark_used(u.mapping, 1 << 32).unwrap();
    assert_eq!(s.mark_used(u.mapping, u32::MAX as u64), Err(STALE));
    assert_eq!(s.unmap(u.mapping, u32::MAX as u64), Err(BUSY));
    let remove = s.unmap(u.mapping, 1 << 32).unwrap();
    assert_eq!(s.complete(&mut a, u, Ok(())), Err(STALE));
    assert_eq!(s.complete(&mut a, remove, Err(-110)), Err(-110));
    assert_eq!(s.map(&mut a, h, 0, Atomic), Err(BUSY));
    assert_eq!(a.free(6, h), Err(BUSY));
    s.complete(&mut a, remove, Ok(())).unwrap();
    let m = map(&mut s, &mut a, h, 0, Atomic);
    assert_eq!(s.translate(u.mapping, 0, ReadOnly), Err(STALE));
    let newer = s.unmap(m, 0).unwrap();
    assert_eq!(s.complete(&mut a, remove, Ok(())), Err(STALE));
    assert_eq!(a.free(6, h), Err(BUSY));
    s.complete(&mut a, newer, Ok(())).unwrap();
    s.close(&mut a).unwrap();
    assert_eq!(s.map(&mut a, h, 0, Atomic), Err(STALE));
    let mut t = Space::new(&mut a, 6, &mut image, &mut bindings).unwrap();
    let fresh = map(&mut t, &mut a, h, 0, Atomic);
    assert_eq!(t.translate(u.mapping, 0, ReadOnly), Err(STALE));
    unmap(&mut t, &mut a, fresh);
    t.close(&mut a).unwrap();
    a.free(6, h).unwrap();
    a.free(7, wrong).unwrap();
    b.free(6, bad).unwrap();
    assert_eq!((a.free_bytes(), b.free_bytes()), (SIZE, SIZE));
}

#[test]
fn canonical_but_foreign_entries_and_large_half_do_not_grant_access() {
    let mut slots = [Slot::EMPTY; 8];
    let mut a = arena(&mut slots, 1, 4);
    let mut image = vec![0; 6 * TABLE_WORDS];
    let mut bindings = [None; 2];
    let mut s = Space::new(&mut a, 1, &mut image, &mut bindings).unwrap();
    let h = a.alloc(1, 2 * PAGE, PAGE).unwrap();
    let base = a.resolve(1, h).unwrap().start;
    let va = (1 << 21) - PAGE;
    let m = map(&mut s, &mut a, h, va, ReadOnly);
    let raw = mmu::pte(base + PAGE, Vram, ReadOnly, false).unwrap();
    for (id, index, word) in [
        (5, 0, mmu::pte(BASE, Vram, ReadOnly, false).unwrap()),
        (5, 0, mmu::pte(base + PAGE, Vram, ReadWrite, false).unwrap()),
        (5, 0, mmu::pte(base + PAGE, Sys, ReadOnly, false).unwrap()),
        (5, 0, mmu::pte(base + PAGE, Vram, ReadOnly, true).unwrap()),
        (3, 2, mmu::pde(BASE + 5 * PAGE, Vram).unwrap()),
        (3, 3, mmu::pde(BASE + 4 * PAGE, Vram).unwrap()),
        (0, 0, mmu::pde(BASE + 6 * PAGE, Vram).unwrap()),
        (0, 0, mmu::pde(BASE + PAGE, Sys).unwrap()),
        (0, 0, mmu::pde(BASE, Vram).unwrap()),
    ] {
        let old = std::mem::replace(&mut s.tree.page_mut(id)[index], word.to_le());
        assert_eq!(s.translate(m, va + PAGE, ReadOnly), Err(BAD));
        let before = s.tree.snapshot();
        assert_eq!(s.unmap(m, 0), Err(BAD));
        assert_eq!(s.tree.snapshot(), before);
        assert_eq!(a.free(1, h), Err(BUSY));
        s.tree.page_mut(id)[index] = old;
    }
    assert_eq!(s.tree.page_mut(5)[0], raw.to_le());
    unmap(&mut s, &mut a, m);
    a.free(1, h).unwrap();
    s.close(&mut a).unwrap();
}

#[test]
fn command_pages_and_vram_data_share_virtual_space_and_one_atomic_fence() {
    let mut local = [Slot::EMPTY; 12];
    let mut coherent = [Slot::EMPTY; 12];
    let mut vram = arena(&mut local, 8, 15);
    let mut sys = arena(&mut coherent, 9, 15);
    let src = vram.alloc(6, PAGE, PAGE).unwrap();
    let dst = vram.alloc(6, PAGE, PAGE).unwrap();
    let mut image = vec![0; 5 * TABLE_WORDS];
    let mut bindings = [None; 5];
    let mut s = Space::new(&mut vram, 6, &mut image, &mut bindings).unwrap();
    let a = map(&mut s, &mut vram, src, 0, ReadOnly);
    let b = map(&mut s, &mut vram, dst, PAGE, ReadWrite);
    let mut command = vec![];
    for (i, access) in [ReadOnly, ReadOnly, Atomic].into_iter().enumerate() {
        let h = sys.alloc(6, PAGE, PAGE).unwrap();
        let va = (2 + i as u64) * PAGE;
        let u = s.map_sys(&vram, &mut sys, h, va, access).unwrap();
        assert_eq!(s.mark_batch(&[a, b], 1), Err(BUSY));
        s.complete_sys(&vram, &mut sys, u, Ok(())).unwrap();
        let m = u.mapping;
        let pa = BASE + i as u64 * PAGE;
        assert_eq!(s.translate_in(m, va + 19, Sys, access), Ok(pa + 19));
        assert_eq!(s.translate(m, va, ReadOnly), Err(DENIED));
        assert_eq!(s.translate_in(m, va + PAGE, Sys, ReadOnly), Err(INVALID));
        assert_eq!(sys.free(6, h), Err(BUSY));
        command.push((m, h));
    }
    let (fifo, push, sem) = (command[0].0, command[1].0, command[2].0);
    assert_eq!(s.translate_in(a, 0, Vram, ReadOnly), Ok(BASE));
    assert_eq!(s.translate_in(a, 0, Sys, ReadOnly), Err(DENIED));
    assert_eq!(s.translate_in(fifo, 2 * PAGE, Sys, ReadOnly), Ok(BASE));
    assert_eq!(s.translate_in(fifo, 2 * PAGE, Sys, ReadWrite), Err(DENIED));
    assert_eq!(s.translate_in(push, 3 * PAGE, Sys, Atomic), Err(DENIED));
    assert_eq!(
        s.translate_in(sem, 4 * PAGE, Sys, ReadWrite),
        Ok(BASE + 2 * PAGE)
    );
    let all = [fifo, push, sem, a, b];
    assert_eq!(s.mark_batch(&[], 4), Err(INVALID));
    assert_eq!(s.mark_batch(&[fifo, push, fifo], 4), Err(EXISTS));
    let wrong = Mapping {
        serial: push.serial + 1,
        ..push
    };
    assert_eq!(s.mark_batch(&[fifo, wrong], 4), Err(STALE));
    assert!(all.iter().all(|&m| s.lookup(m).unwrap().fence == 0));
    s.mark_used(push, 9).unwrap();
    assert_eq!(s.mark_batch(&all, 9), Err(STALE));
    assert_eq!(s.lookup(fifo).unwrap().fence, 0);
    s.mark_batch(&all, 10).unwrap();
    for m in all {
        assert_eq!(s.unmap(m, 9), Err(BUSY));
    }
    for (m, h) in command {
        let r = s.unmap(m, 10).unwrap();
        assert_eq!(s.complete(&mut vram, r, Ok(())), Err(STALE));
        s.complete_sys(&vram, &mut sys, r, Ok(())).unwrap();
        sys.free(6, h).unwrap();
    }
    assert_eq!(s.translate(a, 0, ReadOnly), Ok(BASE));
    for (m, h) in [(a, src), (b, dst)] {
        let r = s.unmap(m, 10).unwrap();
        assert_eq!(s.complete_sys(&vram, &mut sys, r, Ok(())), Err(STALE));
        s.complete(&mut vram, r, Ok(())).unwrap();
        vram.free(6, h).unwrap();
    }
    s.close(&mut vram).unwrap();
    assert_eq!((sys.free_bytes(), vram.free_bytes()), (SIZE, SIZE));
}

#[test]
fn sys_pool_identity_is_sticky_and_failed_acks_never_drop_a_pin() {
    let mut local = [Slot::EMPTY; 8];
    let mut host = [Slot::EMPTY; 8];
    let mut other = [Slot::EMPTY; 8];
    let mut vram = arena(&mut local, 1, 4);
    let mut sys = arena(&mut host, 2, 4);
    let mut image = vec![0; 5 * TABLE_WORDS];
    let mut bindings = [None; 3];
    let mut s = Space::new(&mut vram, 5, &mut image, &mut bindings).unwrap();
    for (device, epoch) in [(1, 4), (2, 3)] {
        let mut bad = arena(&mut other, device, epoch);
        let foreign = bad.alloc(5, PAGE, PAGE).unwrap();
        assert_eq!(s.map_sys(&vram, &mut bad, foreign, 0, ReadOnly), Err(STALE));
        bad.free(5, foreign).unwrap();
    }
    let mut alt = arena(&mut other, 3, 4);
    let foreign = alt.alloc(5, PAGE, PAGE).unwrap();
    let h = sys.alloc(5, PAGE, PAGE).unwrap();
    let wrong = sys.alloc(6, PAGE, PAGE).unwrap();
    assert_eq!(s.map_sys(&vram, &mut sys, wrong, 0, ReadOnly), Err(STALE));
    assert_eq!(s.map_sys(&vram, &mut sys, foreign, 0, ReadOnly), Err(STALE));
    assert_eq!(s.map_sys(&alt, &mut sys, h, 0, ReadOnly), Err(STALE));
    assert_eq!(s.map(&mut vram, h, 0, ReadOnly), Err(STALE));
    let u = s.map_sys(&vram, &mut sys, h, 0, ReadWrite).unwrap();
    assert_eq!(s.complete(&mut vram, u, Ok(())), Err(STALE));
    assert_eq!(s.complete_sys(&vram, &mut alt, u, Ok(())), Err(STALE));
    assert_eq!(s.complete_sys(&alt, &mut sys, u, Ok(())), Err(STALE));
    assert_eq!(s.complete_sys(&vram, &mut sys, u, Err(-110)), Err(-110));
    assert_eq!(s.translate_in(u.mapping, 0, Sys, ReadOnly), Err(BUSY));
    assert_eq!(sys.free(5, h), Err(BUSY));
    s.complete_sys(&vram, &mut sys, u, Ok(())).unwrap();
    assert_eq!(s.complete_sys(&vram, &mut sys, u, Ok(())), Err(STALE));
    assert_eq!(s.translate_in(u.mapping, 0, Sys, Atomic), Err(DENIED));
    assert_eq!(
        s.map_sys(&vram, &mut alt, foreign, PAGE, ReadOnly),
        Err(STALE)
    );
    assert_eq!(s.map_sys(&vram, &mut sys, h, PAGE, ReadOnly), Err(EXISTS));
    let r = s.unmap(u.mapping, 0).unwrap();
    assert_eq!(s.complete_sys(&vram, &mut sys, u, Ok(())), Err(STALE));
    assert_eq!(s.complete_sys(&vram, &mut alt, r, Ok(())), Err(STALE));
    assert_eq!(s.complete_sys(&vram, &mut sys, r, Err(-110)), Err(-110));
    assert_eq!(s.close(&mut vram), Err(BUSY));
    assert_eq!(sys.free(5, h), Err(BUSY));
    s.complete_sys(&vram, &mut sys, r, Ok(())).unwrap();
    assert_eq!(s.translate_in(u.mapping, 0, Sys, ReadOnly), Err(STALE));
    assert_eq!(s.map_sys(&vram, &mut alt, foreign, 0, ReadOnly), Err(STALE));
    sys.free(5, h).unwrap();
    sys.free(6, wrong).unwrap();
    alt.free(5, foreign).unwrap();
    s.close(&mut vram).unwrap();
}

#[test]
fn sys_preflight_covers_every_byte_before_selecting_or_pinning_the_pool() {
    let mut local = [Slot::EMPTY; 8];
    let mut host = [Slot::EMPTY; 8];
    let mut vram = arena(&mut local, 1, 8);
    let mut sys = arena(&mut host, 2, 8);
    let mut image = vec![0; 5 * TABLE_WORDS];
    let mut bindings = [None; 2];
    let mut s = Space::new(&mut vram, 7, &mut image, &mut bindings).unwrap();
    let local_h = vram.alloc(7, PAGE, PAGE).unwrap();
    let local_m = map(&mut s, &mut vram, local_h, 0, ReadOnly);
    let before = s.tree.snapshot();
    let h = sys.alloc(7, 2 * PAGE, PAGE).unwrap();
    for (va, error) in [
        (0, EXISTS),
        (PAGE + 1, INVALID),
        ((1 << 49) - PAGE, INVALID),
        ((1 << 21) - PAGE, FULL),
    ] {
        assert_eq!(s.map_sys(&vram, &mut sys, h, va, ReadOnly), Err(error));
        assert_eq!(s.tree.snapshot(), before);
    }
    sys.free(7, h).unwrap();
    let limit = 1u64 << 58;
    let range = Range {
        start: limit - PAGE,
        end: limit + PAGE,
    };
    let mut sys = Arena::new(3, 8, &[range], &[], &mut host).unwrap();
    let high = sys.alloc(7, 2 * PAGE, PAGE).unwrap();
    assert_eq!(
        s.map_sys(&vram, &mut sys, high, PAGE, ReadOnly),
        Err(INVALID)
    );
    assert_eq!(s.tree.snapshot(), before);
    sys.free(7, high).unwrap();
    let last = sys.alloc(7, PAGE, PAGE).unwrap();
    let u = s.map_sys(&vram, &mut sys, last, PAGE, ReadWrite).unwrap();
    s.complete_sys(&vram, &mut sys, u, Ok(())).unwrap();
    assert_eq!(
        s.translate_in(u.mapping, 2 * PAGE - 1, Sys, ReadWrite),
        Ok(limit - 1)
    );
    unmap(&mut s, &mut vram, local_m);
    vram.free(7, local_h).unwrap();
    let r = s.unmap(u.mapping, 0).unwrap();
    s.complete_sys(&vram, &mut sys, r, Ok(())).unwrap();
    sys.free(7, last).unwrap();
    s.close(&mut vram).unwrap();
}

#[test]
fn sys_leaf_rejects_substituted_aperture_permissions_cache_and_directory() {
    let mut local = [Slot::EMPTY; 8];
    let mut host = [Slot::EMPTY; 8];
    let mut vram = arena(&mut local, 1, 7);
    let mut sys = arena(&mut host, 2, 7);
    let mut image = vec![0; 6 * TABLE_WORDS];
    let mut bindings = [None; 2];
    let mut s = Space::new(&mut vram, 3, &mut image, &mut bindings).unwrap();
    let h = sys.alloc(3, 2 * PAGE, PAGE).unwrap();
    let cut = 1 << 21;
    let u = s.map_sys(&vram, &mut sys, h, cut - PAGE, ReadOnly).unwrap();
    s.complete_sys(&vram, &mut sys, u, Ok(())).unwrap();
    assert_eq!(
        s.translate_in(u.mapping, cut - 1, Sys, ReadOnly),
        Ok(BASE + PAGE - 1)
    );
    assert_eq!(
        s.translate_in(u.mapping, cut, Sys, ReadOnly),
        Ok(BASE + PAGE)
    );
    for (id, index, word) in [
        (5, 0, mmu::pte(BASE + PAGE, Vram, ReadOnly, false).unwrap()),
        (5, 0, mmu::pte(BASE + PAGE, Sys, ReadWrite, false).unwrap()),
        (5, 0, mmu::pte(BASE + PAGE, Sys, ReadOnly, true).unwrap()),
        (0, 0, mmu::pde(BASE + PAGE, Sys).unwrap()),
    ] {
        let old = std::mem::replace(&mut s.tree.page_mut(id)[index], word.to_le());
        let before = s.tree.snapshot();
        assert_eq!(s.translate_in(u.mapping, cut, Sys, ReadOnly), Err(BAD));
        assert_eq!(s.unmap(u.mapping, 0), Err(BAD));
        assert_eq!(s.tree.snapshot(), before);
        assert_eq!(sys.free(3, h), Err(BUSY));
        s.tree.page_mut(id)[index] = old;
    }
    let r = s.unmap(u.mapping, 0).unwrap();
    s.complete_sys(&vram, &mut sys, r, Ok(())).unwrap();
    sys.free(3, h).unwrap();
    assert_eq!(s.used_tables(), 1);
    s.close(&mut vram).unwrap();
}
