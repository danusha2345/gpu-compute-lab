// SPDX-License-Identifier: GPL-2.0-only
use super::*;

fn launch(io: &mut Memory, epoch: u64) -> Session {
    let mut s = Session::default();
    s.launch(io, epoch, META, 0, 1000).unwrap();
    s
}

fn pending(io: &mut Memory, s: &mut Session, scratch: &mut [u8]) -> startup::Token {
    let mut body = [0; 48];
    body[0] = 3;
    body[4] = 2;
    body[40] = 3;
    let mut peer = Endpoint::<false>::default();
    peer.send(io, scratch, RUN_SEQUENCE, 0, &body).unwrap();
    peer.send(io, scratch, INIT_DONE, 0, &[0xff; 4]).unwrap();
    let BootEvent::Sequence { token, program } = s.next_boot(io, scratch, 1).unwrap() else {
        panic!()
    };
    assert!(program.commands().eq([sequencer::Command::DelayUs(0)]));
    token
}

#[test]
fn cold_launch_validates_both_words_and_only_happens_once() {
    let mut io = Memory::new();
    let mut s = Session::default();
    let mut work = vec![0; PAGE];
    assert_eq!(s.next_boot(&mut io, &mut work, 0), Err(-22));
    for (epoch, addr) in [(1, 0), (0, META), (1, META + 1)] {
        assert_eq!(s.launch(&mut io, epoch, addr, 1, 2), Err(-22));
    }
    assert_eq!(io.mailbox, None);
    assert_eq!(s.launch(&mut io, 1, META ^ (1 << 32), 0, 1), Err(-22));
    assert_eq!(s.launch(&mut io, 1, META, 0, 1), Err(-22));
    assert_eq!(io.mailbox, None);
    let mut s = launch(&mut io, 1);
    assert_eq!(io.mailbox, Some((0x5060_7000, 0x1020_3040)));
    assert_eq!(s.launch(&mut io, 2, META, 1, 9), Err(-16));
    assert_eq!(s.next_boot(&mut io, &mut work, 2), Err(AGAIN));
    assert_eq!(s.next_boot(&mut io, &mut work, 1000), Err(TIMEOUT));
}

#[test]
fn owner_epoch_and_sequence_gate_a_queued_ready_notification() {
    let mut a = Memory::new();
    let mut b = Memory::new();
    let mut work = vec![0; PAGE];
    let mut sa = launch(&mut a, 42);
    let mut sb = launch(&mut b, 42);
    let ta = pending(&mut a, &mut sa, &mut work);
    let tb = pending(&mut b, &mut sb, &mut work);
    assert_ne!(ta, tb);
    assert_eq!(sa.next_boot(&mut b, &mut work, 2), Err(-116));
    assert_eq!(sa.finish_sequence(tb, Ok(()), 2), Err(-116));
    assert_eq!(sa.call(&mut a, &mut work, 8, &[], 2, 9), Err(-16));
    assert_eq!(sa.next_boot(&mut a, &mut work, 3), Err(-16));
    assert_eq!(a.load(CMD + READ), 1);
    sa.finish_sequence(ta, Ok(()), 3).unwrap();
    assert_eq!(sa.finish_sequence(ta, Ok(()), 4), Err(-116));
    assert_eq!(sa.next_boot(&mut a, &mut work, 4), Ok(BootEvent::Ready));
    assert_eq!(sa.call(&mut b, &mut work, 8, &[], 4, 20), Err(-116));
    assert_eq!(
        sa.call(&mut a, &mut work, RUN_SEQUENCE, &[], 4, 20),
        Err(-22)
    );
    sa.call(&mut a, &mut work, 8, &[], 4, 20).unwrap();
    assert_eq!(sa.poll(&mut b, &mut work, 5), Err(-116));
    assert_eq!(sb.finish_sequence(tb, Ok(()), 1000), Err(TIMEOUT));
    assert_eq!(sb.next_boot(&mut b, &mut work, 1001), Err(TIMEOUT));
    assert_eq!(b.load(CMD + READ), 1);
    assert!(!sb.ready);
    assert!(sa.ready);

    // Recycle the same backing allocation for a different generation.
    a.data.copy_from_slice(&Memory::new().data);
    a.mailbox = None;
    let mut other = launch(&mut a, 43);
    let next = pending(&mut a, &mut other, &mut work);
    assert_ne!(ta, next);
    assert_eq!(other.finish_sequence(ta, Ok(()), 2), Err(-116));
    other.finish_sequence(next, Ok(()), 3).unwrap();
}

#[test]
fn early_event_chain_wraps_and_keeps_a_single_deadline() {
    for expired in [true, false] {
        let mut io = Memory::new();
        let mut work = vec![0; PAGE];
        let mut s = launch(&mut io, 1);
        let mut peer = Endpoint::<false>::default();
        for now in 0..62 {
            peer.send(&mut io, &mut work, LINE_INTR, 0, &[3, 0, 0, 0, 1, 0, 0, 0])
                .unwrap();
            assert_eq!(
                s.next_boot(&mut io, &mut work, now),
                Ok(BootEvent::Line { head: 3, index: 1 })
            );
            assert!(!s.ready);
        }
        peer.send(&mut io, &mut work, INIT_DONE, 0, &[0xfe; 4])
            .unwrap();
        assert_eq!(io.load(MSG + WRITE), 0);
        let result = s.next_boot(&mut io, &mut work, if expired { 1000 } else { 999 });
        if expired {
            assert_eq!(result, Err(TIMEOUT));
            assert_eq!(io.load(CMD + READ), 62);
        } else {
            assert_eq!(result, Ok(BootEvent::Ready));
            assert_eq!(io.load(CMD + READ), 0);
        }
    }
}

#[test]
fn bad_semantics_do_not_retire_a_valid_transport_frame() {
    for (op, rc, data) in [
        (INIT_DONE, 1, &[0; 4][..]),
        (INIT_DONE, 0, &[0; 3]),
        (INIT_DONE, 0, &[0; 5]),
        (LINE_INTR, 0, &[4, 0, 0, 0, 1, 0, 0, 0]),
        (LINE_INTR, 0, &[0, 0, 0, 0, 2, 0, 0, 0]),
        (LINE_INTR, 0, &[0; 9]),
        (LINE_INTR, 3, &[0; 8]),
        (RUN_SEQUENCE, 0, &[0; 39]),
        (RUN_SEQUENCE, 1, &[0; 40]),
        (0x1fff, 0, &[]),
        (8, 0, &[]),
    ] {
        let mut io = Memory::new();
        let mut work = vec![0; PAGE];
        let mut s = launch(&mut io, 1);
        let mut peer = Endpoint::<false>::default();
        peer.send(&mut io, &mut work, op, rc, data).unwrap();
        peer.send(&mut io, &mut work, INIT_DONE, 0, &[0; 4])
            .unwrap();
        assert_eq!(s.next_boot(&mut io, &mut work, 2), Err(BAD));
        assert_eq!(s.next_boot(&mut io, &mut work, 3), Err(BAD));
        assert_eq!(io.load(CMD + READ), 0);
        assert!(!s.ready);
    }
}

#[test]
fn invalid_tail_of_multipage_program_rejects_all_commands() {
    let mut io = Memory::new();
    let mut work = vec![0; 2 * PAGE];
    let mut s = launch(&mut io, 1);
    let mut body = vec![0; 40 + 4 * 1024];
    body[..4].copy_from_slice(&1025u32.to_le_bytes());
    body[4..8].copy_from_slice(&1024u32.to_le_bytes());
    for word in body[40..].as_chunks_mut::<4>().0 {
        word[0] = 5;
    }
    body[40 + 4 * 1023] = 4; // STORE lacking both operands on the second page
    Endpoint::<false>::default()
        .send(&mut io, &mut work, RUN_SEQUENCE, 0, &body)
        .unwrap();
    assert_eq!(io.load(MSG + WRITE), 2);
    assert_eq!(s.next_boot(&mut io, &mut work, 2), Err(BAD));
    assert_eq!(io.load(CMD + READ), 0);
    assert_eq!(s.host.rx_seq, 0);
}

#[test]
fn edu_startup_checks_each_failure_and_successful_recovery() {
    let mut work = vec![0; lab::SCRATCH];
    for (mode, outcome, pages, read) in [
        (4, Err(BAD), 1, 0),
        (5, Err(-95), 2, 1),
        (6, Err(BAD), 3, 1),
        (7, Ok(()), 5, 4),
    ] {
        let mut io = Memory::new();
        assert_eq!(
            lab::exchange(&mut io, &mut work, META, 9, mode, || 1),
            outcome
        );
        assert_eq!(io.dma_pages, pages);
        assert_eq!(io.load(CMD + READ), read);
    }
}
