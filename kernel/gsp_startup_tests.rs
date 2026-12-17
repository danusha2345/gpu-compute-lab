// SPDX-License-Identifier: GPL-2.0-only
use super::*;

mod prepared {
    use super::*;
    use startup::{Loader, PreparedLoader};

    const DMA: u64 = 0x2000_0000;
    const MASK: u64 = u32::MAX as u64;

    struct Stage {
        io: Memory,
        saved: cold::Platform,
        dma: u64,
        mask: u64,
        other_owner: bool,
        launches: usize,
    }

    impl Stage {
        fn new() -> Self {
            let mut io = Memory::new();
            // Memory normally emulates a peer with a populated RX header.
            // At this boundary only the producer has touched the image.
            io.data[MSG..].fill(0);
            let saved = io.platform().unwrap();
            let p = saved.system;
            let params = [p.bar0, p.bar1, p.bar3, u64::from(p.bdf), p.max_user_va];
            let mut scratch = vec![0; 3 * PAGE];
            for build in [1, 0] {
                // SAFETY: fresh, disjoint, CPU-owned allocations.
                let rc = unsafe {
                    cold::gcl_gsp_host_prefix(
                        io.data.as_mut_ptr(),
                        io.data.len(),
                        DMA,
                        MASK,
                        params.as_ptr(),
                        scratch.as_mut_ptr(),
                        scratch.len(),
                        saved.fb,
                        saved.first_reserved,
                        build,
                    )
                };
                assert_eq!(rc, 0);
            }
            Self {
                io,
                saved,
                dma: DMA,
                mask: MASK,
                other_owner: false,
                launches: 0,
            }
        }
    }

    impl Transport for Stage {
        fn owner(&self) -> usize {
            self.io.owner() ^ usize::from(self.other_owner)
        }
        fn load(&self, off: usize) -> u32 {
            self.io.load(off)
        }
        fn publish(&mut self, _: usize, _: u32) {
            panic!("prefix already published");
        }
        fn page(&mut self, _: usize, _: &mut [u8; PAGE], _: bool) -> Result<()> {
            panic!("handoff must use the private mapping");
        }
    }

    impl Loader for Stage {
        fn record(&mut self, _: info::Info, _: crate::vram_lab::Report) {
            unreachable!()
        }
        fn platform(&self) -> Result<cold::Platform> {
            self.io.platform()
        }
        fn launch(&mut self, low: u32, high: u32) -> Result<()> {
            self.launches += 1;
            self.io.launch(low, high)
        }
    }

    impl PreparedLoader for Stage {
        fn prepared(&self) -> Result<cold::PreparedPrefix<'_>> {
            Ok(cold::PreparedPrefix {
                image: &self.io.data,
                dma: self.dma,
                mask: self.mask,
                platform: self.saved,
            })
        }
    }

    #[test]
    fn prepared_prefix_launches_once_and_continues_at_sequence_two() {
        let mut stage = Stage::new();
        let image = stage.io.data.clone();
        let mut work = vec![0xa5; 3 * PAGE];
        let mut s = Session::default();
        s.launch_prepared(&mut stage, &mut work, 42, META, 1, 10)
            .unwrap();
        assert_eq!(stage.io.data, image);
        assert_eq!(stage.io.mailbox, Some((0x5060_7000, 0x1020_3040)));
        assert_eq!(s.platform, Some(stage.saved));
        assert_eq!(
            s.launch_prepared(&mut stage, &mut work, 43, META, 2, 10),
            Err(-16)
        );
        assert_eq!(s.launch(&mut stage, &mut work, 43, META, 2, 10), Err(-16));
        assert_eq!(stage.launches, 1);
        assert_eq!(s.next_boot(&mut stage, &mut work, 2), Err(AGAIN));
        assert!(!s.ready);

        let io = &mut stage.io;
        io.data.copy_within(CMD..CMD + 32, MSG);
        io.set(MSG + WRITE, 0);
        let mut peer = Endpoint::<false>::default();
        for expected in [72, 73] {
            assert_eq!(peer.receive(io, &mut work).unwrap().function, expected);
        }
        peer.send(io, &mut work, INIT_DONE, 0, &[0; 4]).unwrap();
        assert_eq!(s.next_boot(io, &mut work, 3), Ok(BootEvent::Ready));
        s.call(io, &mut work, info::GET, &[0; info::BYTES], 4, 9)
            .unwrap();
        let p = peer.receive(io, &mut work).unwrap();
        assert_eq!((p.function, p.sequence), (65, 2));
    }

    fn rejected(stage: &mut Stage, expected: i32) {
        let before = stage.io.data.clone();
        let mut s = Session::default();
        let mut work = vec![0; 3 * PAGE];
        for epoch in [42, 43] {
            assert_eq!(
                s.launch_prepared(stage, &mut work, epoch, META, 1, 10),
                Err(expected)
            );
        }
        assert_eq!(stage.launches, 0);
        assert!(stage.io.mailbox.is_none() && s.platform.is_none() && !s.ready);
        assert_eq!((s.host.head, s.host.tx_seq), (0, 0));
        assert_eq!(stage.io.data, before);
    }

    #[test]
    fn prepared_prefix_rechecks_both_queues_and_libos_before_mailbox() {
        let mut stage = Stage::new();
        stage.io.set(CMD + WRITE, 0);
        rejected(&mut stage, BAD);
        stage.io.set(CMD + WRITE, 2);
        for offset in [
            8,
            CMD - PAGE,
            CMD + 12,
            CMD + WRITE,
            CMD + READ,
            CMD + PAGE + 88,
            CMD + 2 * PAGE + 130,
            CMD + 3 * PAGE,
            MSG - 1,
            MSG,
            MSG + WRITE,
            MSG + READ,
            MSG + PAGE,
            libos::BYTES - 1,
        ] {
            stage.io.data[offset] ^= 1;
            rejected(&mut stage, BAD);
            stage.io.data[offset] ^= 1;
        }
        // A valid checksum on a request for a different BDF is insufficient.
        let mut sys = stage.saved.system;
        sys.bdf ^= 0x100;
        let mut payload = [0; system::BYTES];
        assert!(system::encode(&mut payload, sys));
        let first = &mut stage.io.data[CMD + PAGE..CMD + 2 * PAGE];
        assert_eq!(packet::encode(first, 72, 0, &payload), Some(PAGE));
        assert!(packet::decode(first).is_some());
        rejected(&mut stage, BAD);
    }

    #[test]
    fn prepared_prefix_rejects_stale_owner_platform_dma_and_loader_failure() {
        let mut stage = Stage::new();
        stage.other_owner = true;
        rejected(&mut stage, -116);
        stage.other_owner = false;
        stage.saved.first_reserved -= PAGE as u64;
        rejected(&mut stage, -116);
        stage.saved = stage.io.platform().unwrap();
        stage.dma += PAGE as u64;
        rejected(&mut stage, BAD);
        stage.dma = DMA;
        stage.mask = u64::MAX;
        rejected(&mut stage, -22);
        stage.mask = MASK;
        let mut work = vec![0; 3 * PAGE];
        let mut s = Session::default();
        assert_eq!(
            s.launch_prepared(&mut stage, &mut work, 1, META, 2, 2),
            Err(TIMEOUT)
        );
        assert_eq!(stage.launches, 0);
        let mut s = Session::default();
        for addr in [META ^ (1 << 32), META] {
            assert_eq!(
                s.launch_prepared(&mut stage, &mut work, 1, addr, 1, 2),
                Err(-22)
            );
        }
        assert_eq!(stage.launches, 1);
        assert!(stage.io.mailbox.is_none());
    }
}

fn launch(io: &mut Memory, epoch: u64) -> Session {
    let mut s = Session::default();
    s.launch(io, &mut vec![0; 3 * PAGE], epoch, META, 0, 1000)
        .unwrap();
    s
}

#[test]
fn launch_publishes_one_complete_prefix_or_no_commands() {
    use startup::Loader;
    let mut scratch = vec![0xaa; 2 * PAGE + system::BYTES];
    let mut io = Memory::new();
    let mut session = Session::default();
    session
        .launch(&mut io, &mut scratch, 17, META, 1, 10)
        .unwrap();
    assert_eq!(io.published, [(CMD + WRITE, 2)]);
    assert_eq!(io.moves, 2);
    assert_eq!(io.dma_pages, 0);
    let one = packet::decode(&io.data[CMD + PAGE..CMD + 2 * PAGE]).unwrap();
    let two = packet::decode(&io.data[CMD + 2 * PAGE..CMD + 3 * PAGE]).unwrap();
    assert_eq!(
        (one.function, one.sequence, one.payload.len()),
        (72, 0, 664)
    );
    assert_eq!((two.function, two.sequence, two.payload.len()), (73, 1, 82));
    assert_eq!(
        system::decode(one.payload),
        Some(io.platform().unwrap().system)
    );
    assert_eq!(
        &two.payload[40..],
        b"RMSecBusResetEnable\0RMForcePcieConfigSave\0"
    );
    for (case, code) in [
        (0, SIZE),
        (1, IO),
        (2, IO),
        (3, -116),
        (4, BAD),
        (5, BAD),
        (6, BAD),
    ] {
        let mut s = Session::default();
        let mut io = Memory::new();
        let mut n = scratch.len();
        match case {
            0 => n -= 1,
            1 | 2 => io.break_at = Some(case),
            3 => io.drift = true,
            4 => io.set(MSG + WRITE, 1),
            5 => io.set(MSG + READ, 1),
            _ => io.set(CMD + 12, 0),
        }
        assert_eq!(
            s.launch(&mut io, &mut scratch[..n], 18, META, 1, 10),
            Err(code)
        );
        let moves = io.moves;
        assert_eq!(s.launch(&mut io, &mut scratch, 19, META, 2, 10), Err(code));
        assert_eq!(io.moves, moves);
        assert!(s.platform.is_none() && s.info.is_none());
        assert_eq!(io.mailbox, None);
        assert!(io.published.is_empty());
        assert_eq!(io.load(CMD + WRITE), 0);
    }
}

#[test]
fn config_reply_must_validate_before_releasing_its_slot_or_admitting_rpc() {
    use startup::Loader;
    for fault in 0..=5 {
        let mut io = Memory::new();
        let mut session = launch(&mut io, 5);
        let mut peer = Endpoint::<false>::default();
        let mut wire = vec![0; PAGE];
        let mut body = [0; info::BYTES];
        assert_eq!(session.call(&mut io, &mut wire, 65, &body, 0, 99), Err(-16));
        for expected in [72, 73] {
            assert_eq!(peer.receive(&mut io, &mut wire).unwrap().function, expected);
        }
        peer.send(&mut io, &mut wire, INIT_DONE, 0, &[0; 4])
            .unwrap();
        assert_eq!(
            session.next_boot(&mut io, &mut wire, 1),
            Ok(BootEvent::Ready)
        );
        assert_eq!(session.call(&mut io, &mut wire, 9, &[], 2, 99), Err(-16));
        for forbidden in [72, 73, 65] {
            assert_eq!(
                session.call(&mut io, &mut wire, forbidden, &[], 2, 99),
                Err(-22)
            );
        }
        body[2167] = 1;
        assert_eq!(session.call(&mut io, &mut wire, 65, &body, 2, 99), Err(-22));
        body.fill(0);
        session.call(&mut io, &mut wire, 65, &body, 2, 99).unwrap();
        let request = peer.receive(&mut io, &mut wire).unwrap();
        assert_eq!(
            (request.function, request.sequence, request.payload),
            (65, 2, &body[..])
        );
        peer.send(&mut io, &mut wire, LINE_INTR, 0, &[0; 8])
            .unwrap();
        assert_eq!(
            session.poll(&mut io, &mut wire, 3).unwrap().function,
            LINE_INTR
        );
        assert!(session.info.is_none());
        assert_eq!(session.pending, Some((65, 99)));
        lab::static_body(&mut body, io.platform().unwrap(), fault == 1);
        if fault == 2 {
            body[1752] ^= 1;
        }
        let len = if fault == 3 {
            body.len() - 1
        } else {
            body.len()
        };
        peer.send(&mut io, &mut wire, 65, u32::from(fault == 4), &body[..len])
            .unwrap();
        if fault != 0 {
            let (now, code) = if fault == 5 { (99, TIMEOUT) } else { (4, BAD) };
            assert_eq!(session.poll(&mut io, &mut wire, now), Err(code));
            assert_eq!(session.poll(&mut io, &mut wire, now), Err(code));
            assert!(session.info.is_none());
            assert_eq!(session.pending, Some((65, 99)));
            assert_eq!(io.load(CMD + READ), 2);
            assert_eq!(
                session.call(&mut io, &mut wire, 9, &[], now, 105),
                Err(code)
            );
        } else {
            assert_eq!(session.poll(&mut io, &mut wire, 4).unwrap().function, 65);
            assert_eq!(session.info.unwrap().candidate_bytes, 25_592_594_432);
            assert_eq!(io.load(CMD + READ), 3);
            assert!(session.pending.is_none());
            body.fill(0);
            assert_eq!(session.call(&mut io, &mut wire, 65, &body, 5, 99), Err(-22));
            session.call(&mut io, &mut wire, 9, &[], 6, 99).unwrap();
        }
    }
}

#[test]
fn static_info_uses_sparse_masks_and_all_sixteen_unsorted_inclusive_ranges() {
    use startup::Loader;
    let platform = Memory::new().platform().unwrap();
    let mut data = [0; info::BYTES];
    data[1752..1760].copy_from_slice(&platform.fb.to_le_bytes());
    data[295] = 128; // only GPC 31
    data[300] = 255; // inactive
    data[548..552].copy_from_slice(&0x8000_0003u32.to_le_bytes());
    data[840] = 16;
    for i in 0..16 {
        let off = 848 + 48 * i;
        let start = (1u64 << 33) + ((15 - i) as u64) * 4096;
        data[off..off + 8].copy_from_slice(&start.to_le_bytes());
        data[off + 8..off + 16].copy_from_slice(&(start + 4095).to_le_bytes());
    }
    data[848 + 16] = 1; // reserved
    data[848 + 48 + 30] = 1; // protected
    data[1615] = 1; // final byte of last blacklist
    let parsed = info::decode(&data, platform).unwrap();
    assert_eq!((parsed.gpc_mask, parsed.tpcs), (1 << 31, 3));
    assert_eq!(parsed.candidate_bytes, 13 * 4096);
    data[1615] = 0;
    assert_eq!(
        info::decode(&data, platform).unwrap().candidate_bytes,
        14 * 4096
    );
    // Gaps are not implicitly available. Truncate the interval at WPR.
    let start = platform.first_reserved - 512;
    data[848..856].copy_from_slice(&start.to_le_bytes());
    data[856..864].copy_from_slice(&(platform.fb - 1).to_le_bytes());
    data[864] = 0;
    assert_eq!(
        info::decode(&data, platform).unwrap().candidate_bytes,
        14 * 4096 + 512
    );
}

#[test]
fn static_info_rejects_bad_lengths_flags_masks_and_range_arithmetic() {
    use startup::Loader;
    let p = Memory::new().platform().unwrap();
    let mut data = [0; info::BYTES];
    lab::static_body(&mut data, p, false);
    for n in 0..data.len() {
        assert_eq!(info::decode(&data[..n], p), None);
    }
    let mut long = data.to_vec();
    long.push(0);
    assert_eq!(info::decode(&long, p), None);
    for (off, value) in [
        (292, 0),
        (316, 0),
        (840, 0),
        (840, 17),
        (843, 1),
        (876, 2),
        (877, 2),
        (878, 2),
    ] {
        let mut bad = data;
        bad[off] = value;
        assert_eq!(info::decode(&bad, p), None);
    }
    for (off, value) in [
        (856, u64::MAX),
        (952, p.fb),
        (904, 0),
        (904, p.first_reserved),
        (1752, 0),
    ] {
        let mut bad = data;
        bad[off..off + 8].copy_from_slice(&value.to_le_bytes());
        assert_eq!(info::decode(&bad, p), None);
    }
}

#[test]
fn startup_messages_match_reference_bytes() {
    let mut io = Memory::new();
    let mut work = vec![0x55; lab::SCRATCH];
    lab::exchange(&mut io, &mut work, META, 42, 7, || 1).unwrap();
    let sys = packet::decode(&io.data[CMD + PAGE..CMD + 2 * PAGE]).unwrap();
    let reply = packet::decode(&io.data[MSG + 4 * PAGE..MSG + 5 * PAGE]).unwrap();
    assert_eq!(
        (sys.function, sys.sequence, sys.payload.len()),
        (72, 0, 664)
    );
    assert_eq!(
        (reply.function, reply.sequence, reply.payload.len()),
        (65, 3, 2168)
    );
    let info = io.recorded.unwrap();
    assert_eq!(info.handles, [1, 2, 3]);
    assert_eq!(info.bar_pde, [0x1_0000_1000, 0x2_0000_2000]);
    // lab/test-r535.sh compiles the C oracle against an external header
    // tree. The ordinary standalone test suite remains self-contained.
    if let Some(path) = std::env::var_os("GCL_R535_REFERENCE") {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(bytes.len(), 2832);
        let (system, config) = bytes.split_at(664);
        assert_eq!(sys.payload, system);
        assert_eq!(reply.payload, config);
        println!("R535_ABI_MATCH system=664 static=2168");
    }
}

#[test]
fn interleaved_platforms_isolate_mappings_and_failed_discovery() {
    use startup::Loader;
    // Keep all sessions live with identical epoch and RPC numbers. Stage
    // requests in one order, retire them in reverse on a shared scratch.
    let mut work = vec![0; lab::SCRATCH];
    let mut sessions = Vec::new();
    for id in 0..17u8 {
        let mut io = Memory::new();
        io.device = id;
        let mut session = launch(&mut io, 23);
        let platform = io.platform().unwrap();
        let mut peer = Endpoint::<false>::default();
        let sys = peer.receive(&mut io, &mut work).unwrap();
        assert_eq!(system::decode(sys.payload), Some(platform.system));
        assert_eq!(platform.system.bdf, u32::from(id) * 256 + 0x28);
        assert_eq!(peer.receive(&mut io, &mut work).unwrap().function, 73);
        peer.send(&mut io, &mut work, INIT_DONE, 0, &[0; 4])
            .unwrap();
        assert_eq!(
            session.next_boot(&mut io, &mut work, 1),
            Ok(BootEvent::Ready)
        );
        let mut data = [0; info::BYTES];
        session.call(&mut io, &mut work, 65, &data, 2, 100).unwrap();
        assert_eq!(peer.receive(&mut io, &mut work).unwrap().function, 65);
        lab::static_body(&mut data, platform, id == 8);
        peer.send(&mut io, &mut work, 65, 0, &data).unwrap();
        sessions.push((io, session));
    }
    let (first, others) = sessions.split_first_mut().unwrap();
    for (io, s) in others.iter_mut() {
        assert_eq!(io.load(CMD + READ), 1);
        assert_eq!(s.poll(&mut first.0, &mut work, 3), Err(-116));
        assert!(s.info.is_none());
    }
    for (io, s) in sessions.iter_mut().rev() {
        if io.device == 8 {
            assert_eq!(s.poll(io, &mut work, 4), Err(BAD));
            assert!(s.info.is_none());
            assert_eq!(io.load(CMD + READ), 1);
        } else {
            assert_eq!(s.poll(io, &mut work, 4).unwrap().function, 65);
            assert_eq!(
                s.info.unwrap().candidate_bytes,
                25_592_594_432 + (u64::from(io.device) << 30)
            );
            assert_eq!(io.load(CMD + READ), 2);
        }
    }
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
        assert_eq!(
            s.launch(&mut io, &mut vec![0; 3 * PAGE], epoch, addr, 1, 2),
            Err(-22)
        );
    }
    assert_eq!(io.mailbox, None);
    assert_eq!(
        s.launch(&mut io, &mut vec![0; 3 * PAGE], 1, META ^ (1 << 32), 0, 1),
        Err(-22)
    );
    assert_eq!(
        s.launch(&mut io, &mut vec![0; 3 * PAGE], 1, META, 0, 1),
        Err(-22)
    );
    assert_eq!(io.mailbox, None);
    let mut io = Memory::new();
    let mut s = launch(&mut io, 1);
    assert_eq!(io.mailbox, Some((0x5060_7000, 0x1020_3040)));
    assert_eq!(
        s.launch(&mut io, &mut vec![0; 3 * PAGE], 2, META, 1, 9),
        Err(-16)
    );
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
    assert_eq!(sa.call(&mut a, &mut work, 8, &[], 4, 20), Err(-16));
    sa.call(&mut a, &mut work, info::GET, &[0; info::BYTES], 4, 20)
        .unwrap();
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
        (INIT_DONE, 0, &[]),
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
        (4, Err(BAD), 3, 0),
        (5, Err(-95), 4, 1),
        (6, Err(BAD), 7, 2),
        (7, Ok(()), 9, 5),
        (8, Err(BAD), 7, 3),
    ] {
        let mut io = Memory::new();
        assert_eq!(
            lab::exchange(&mut io, &mut work, META, 9, mode, || 1),
            outcome
        );
        assert_eq!(io.dma_pages, pages);
        assert_eq!(io.recorded.is_some(), outcome.is_ok());
        assert_eq!(io.load(CMD + READ), read);
    }
}
