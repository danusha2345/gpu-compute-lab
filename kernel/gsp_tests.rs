// SPDX-License-Identifier: GPL-2.0-only
use super::*;
#[path = "gsp_startup_tests.rs"]
mod startup_tests;

struct Memory {
    data: Vec<u8>,
    moves: usize,
    dma_pages: usize,
    break_at: Option<usize>,
    corrupt: bool,
    drift: bool,
    device: u8,
    recorded: Option<info::Info>,
    substitute_epoch: Option<u64>,
    mailbox: Option<(u32, u32)>,
    published: Vec<(usize, u32)>,
}

impl Memory {
    fn new() -> Self {
        let mut data = vec![0x55; libos::BYTES];
        let bytes = data.len();
        // SAFETY: the vector is an exclusive, initialized CPU allocation.
        assert_eq!(
            unsafe { gcl_gsp_init(data.as_mut_ptr(), bytes, 0x2000_0000, u32::MAX as u64) },
            0
        );
        data.copy_within(CMD..CMD + 32, MSG);
        Self {
            data,
            moves: 0,
            dma_pages: 0,
            break_at: None,
            corrupt: false,
            drift: false,
            device: 0,
            recorded: None,
            substitute_epoch: None,
            mailbox: None,
            published: vec![],
        }
    }
    fn set(&mut self, off: usize, x: u32) {
        self.data[off..off + 4].copy_from_slice(&x.to_le_bytes());
    }
}
const META: u64 = 0x1020_3040_5060_7000;

impl startup::Loader for Memory {
    fn record(&mut self, snapshot: info::Info, memory: crate::vram_lab::Report) {
        assert_eq!(memory.free, snapshot.candidate_bytes - 2 * PAGE as u64);
        assert_eq!((memory.tables, memory.copied), (12, 8192));
        let q = memory.channel;
        assert_eq!(
            (q.submitted, q.retired, q.bytes, q.fence),
            (18, 18, 6912, 0x1_0000_0010)
        );
        assert!(self.recorded.replace(snapshot).is_none());
    }
    fn platform(&self) -> Result<cold::Platform> {
        let bus = u32::from(self.device);
        let offset = u64::from(self.device) << 30;
        Ok(cold::Platform {
            system: system::System {
                bar0: 0xf000_0000 + (u64::from(bus) << 20),
                bar1: 0x10_0000_0000 + (offset << 7),
                bar3: 0x20_0000_0000 + (offset << 7),
                bdf: if self.drift && self.moves > 0 {
                    0x30
                } else {
                    (bus << 8) | 0x28
                },
                max_user_va: 0x7fff_ffff_f000,
            },
            fb: (24 << 30) + offset,
            first_reserved: 0x5_f580_0000 + offset,
        })
    }
    fn launch(&mut self, low: u32, high: u32) -> Result<()> {
        if self.mailbox.is_some() || (low, high) != (0x5060_7000, 0x1020_3040) {
            return Err(-22);
        }
        assert_eq!(self.load(CMD + WRITE), 2);
        assert_eq!(self.load(MSG + WRITE), 0);
        self.mailbox = Some((low, high));
        Ok(())
    }
}

impl Transport for Memory {
    fn owner(&self) -> usize {
        self.data.as_ptr().addr()
    }
    fn load(&self, off: usize) -> u32 {
        u32::from_le_bytes(self.data[off..off + 4].try_into().unwrap())
    }
    fn publish(&mut self, off: usize, value: u32) {
        assert!([CMD + READ, CMD + WRITE, MSG + READ, MSG + WRITE].contains(&off));
        assert!(value < 63);
        self.published.push((off, value));
        self.set(off, value);
    }
    fn page(&mut self, off: usize, buf: &mut [u8; PAGE], write: bool) -> Result<()> {
        assert!(off > CMD && off != MSG && off.is_multiple_of(PAGE));
        self.moves += 1;
        if self.break_at == Some(self.moves) {
            return Err(IO);
        }
        if write == (off > MSG) {
            self.dma_pages += 1
        }
        if write {
            if off == MSG + 3 * PAGE
                && let Some(epoch) = self.substitute_epoch
            {
                let p = packet::decode(buf).unwrap();
                let (function, sequence, result) = (p.function, p.sequence, p.result);
                packet::encode_reply(buf, function, sequence, result, &epoch.to_le_bytes())
                    .unwrap();
            }
            self.data[off..off + PAGE].copy_from_slice(buf);
            if self.corrupt && off > MSG {
                self.data[off + 80] ^= 1;
            }
        } else {
            buf.copy_from_slice(&self.data[off..off + PAGE]);
        }
        Ok(())
    }
}

#[test]
fn guest_counts_only_peer_data_pages_and_rejects_both_faults() {
    for (mode, outcome, pages) in [(1, Ok(()), 132), (2, Err(BAD), 1), (3, Err(TIMEOUT), 3)] {
        let mut mem = Memory::new();
        mem.corrupt = mode == 2;
        assert_eq!(lab::exercise(&mut mem, mode), outcome);
        assert_eq!(mem.dma_pages, pages);
    }
}

#[test]
fn short_exchange_checks_both_wire_epochs_and_counts_dma_pages() {
    let mut work = vec![0x55; lab::SCRATCH];
    for epoch in [1u64, 0x1012_34ff_0000_0000, u64::MAX] {
        for (mode, expected) in [
            (0, Ok(())),
            (1, Err(BAD)),
            (2, Err(TIMEOUT)),
            (3, Err(-116)),
        ] {
            let mut io = Memory::new();
            io.corrupt = mode == 1;
            let tick = core::cell::Cell::new(0);
            let result = lab::exchange(&mut io, &mut work, META, epoch, mode, || {
                tick.set(tick.get() + 1_000_000);
                tick.get()
            });
            assert_eq!(result, expected);
            if mode == 1 {
                assert_eq!(io.dma_pages, 3);
                assert_eq!(
                    io.published,
                    [
                        (CMD + WRITE, 2),
                        (MSG + READ, 1),
                        (MSG + READ, 2),
                        (MSG + WRITE, 1)
                    ]
                );
                assert!(packet::decode(&io.data[MSG + PAGE..MSG + 2 * PAGE]).is_none());
                continue;
            }
            assert_eq!(io.dma_pages, 7);
            assert_eq!(io.load(CMD + WRITE), 4);
            assert_eq!(io.load(MSG + READ), 4);
            assert_eq!(io.load(MSG + WRITE), 3);
            assert_eq!(io.load(CMD + READ), if mode == 2 { 2 } else { 3 });
            assert_eq!(io.recorded.is_some(), mode == 0);
            let cmd = packet::decode(&io.data[CMD + 4 * PAGE..CMD + 5 * PAGE]).unwrap();
            let reply = packet::decode(&io.data[MSG + 3 * PAGE..MSG + 4 * PAGE]).unwrap();
            assert_eq!((cmd.sequence, cmd.result), (3, REQUEST_RESULT));
            assert_eq!(cmd.payload, epoch.to_le_bytes());
            assert_eq!(
                (reply.sequence, reply.result, reply.function),
                (2, 0, cmd.function)
            );
            let echoed = if mode != 3 {
                epoch
            } else if epoch == 1 {
                u64::MAX
            } else {
                epoch - 1
            };
            assert_eq!(reply.payload, echoed.to_le_bytes());
        }
    }
}

#[test]
fn short_exchange_detects_a_wrong_upper_half_even_in_normal_mode() {
    let mut io = Memory::new();
    io.substitute_epoch = Some(1);
    let mut work = vec![0; lab::SCRATCH];
    assert_eq!(
        lab::exchange(&mut io, &mut work, META, 0x1_0000_0001, 0, || 0),
        Err(-116)
    );
    assert_eq!(io.dma_pages, 7);
}

#[test]
fn short_exchange_rejects_invalid_inputs_and_unobserved_faults() {
    let mut work = vec![0; lab::SCRATCH];
    let mut io = Memory::new();
    assert_eq!(
        lab::exchange(&mut io, &mut work, META, 0, 0, || 0),
        Err(-22)
    );
    assert_eq!(
        lab::exchange(&mut io, &mut work, META, 1, 9, || 0),
        Err(-22)
    );
    assert_eq!(
        lab::exchange(&mut io, &mut work[..PAGE], META, 1, 0, || 0),
        Err(-22)
    );
    assert_eq!(
        lab::exchange(&mut io, &mut work, META, 1, 0, || u64::MAX),
        Err(IO)
    );
    assert_eq!(io.moves, 0);
    assert_eq!(lab::exchange(&mut io, &mut work, META, 1, 1, || 0), Err(IO));
    assert_eq!(io.dma_pages, 3);
    let mut io = Memory::new();
    // No passage of real time means there was no timeout to report.
    assert_eq!(lab::exchange(&mut io, &mut work, META, 1, 2, || 0), Err(IO));
    assert_eq!(io.load(MSG + WRITE), 2);
}

#[test]
fn short_exchange_stops_immediately_at_each_failed_page_move() {
    let mut work = vec![0; lab::SCRATCH];
    for fail in 1..=14 {
        let mut io = Memory::new();
        io.break_at = Some(fail);
        assert_eq!(lab::exchange(&mut io, &mut work, META, 1, 0, || 0), Err(IO));
        assert_eq!(io.moves, fail);
        assert_eq!(io.published.len(), fail.saturating_sub(2));
        assert_eq!(io.mailbox.is_some(), fail > 2);
        assert_eq!(io.recorded, None);
    }
}

#[test]
fn all_cursor_pairs_reserve_a_hole_and_every_message_wraps_at_every_slot() {
    for tail in 0..SLOTS {
        for head in 0..SLOTS {
            let used = if head >= tail {
                head - tail
            } else {
                SLOTS - tail + head
            };
            assert_eq!(distance(tail, head), used);
            assert_eq!(CAPACITY - used, distance((head + 1) % SLOTS, tail));
        }
    }
    let mut mem = Memory::new();
    let mut scratch = vec![0; packet::MAX_WIRE];
    let payload: Vec<u8> = (0..packet::MAX_PAYLOAD)
        .map(|i| (i ^ (i >> 12)) as u8)
        .collect();
    for pages in 1..=16 {
        let data = &payload[..pages * PAGE - packet::HEADER];
        for start in 0..SLOTS {
            mem.set(CMD + WRITE, start as u32);
            mem.set(MSG + READ, start as u32);
            let mut host = Endpoint::<true> {
                head: start,
                seen_tail: start,
                ..Default::default()
            };
            let mut fw = Endpoint::<false> {
                tail: start,
                seen_head: start,
                ..Default::default()
            };
            let before = mem.published.len();
            host.send(&mut mem, &mut scratch, 13, REQUEST_RESULT, data)
                .unwrap();
            let got = fw.receive(&mut mem, &mut scratch).unwrap();
            assert_eq!(got.payload, data);
            let next = ((start + pages) % SLOTS) as u32;
            assert_eq!(
                mem.published[before..],
                [(CMD + WRITE, next), (MSG + READ, next)]
            );
        }
    }
}

#[test]
fn full_and_incomplete_do_not_consume_or_overwrite() {
    let mut io = Memory::new();
    let mut host = Endpoint::<true>::default();
    let mut peer = Endpoint::<false>::default();
    let mut scratch = vec![0; packet::MAX_WIRE];
    let data = vec![0x72; PAGE];
    host.send(&mut io, &mut scratch, 1, REQUEST_RESULT, &data)
        .unwrap();
    io.set(CMD + WRITE, 1);
    assert_eq!(peer.receive(&mut io, &mut scratch), Err(AGAIN));
    assert_eq!(io.load(MSG + READ), 0);
    io.set(CMD + WRITE, 2);
    assert_eq!(peer.receive(&mut io, &mut scratch[..PAGE]), Err(SIZE));
    assert_eq!(peer.receive(&mut io, &mut scratch).unwrap().payload, data);
    for id in 0..61 {
        host.send(&mut io, &mut scratch, id, REQUEST_RESULT, &[])
            .unwrap();
    }
    let before = io.data.clone();
    let seq = host.tx_seq;
    assert_eq!(
        host.send(&mut io, &mut scratch, 33, REQUEST_RESULT, &data),
        Err(AGAIN)
    );
    assert_eq!(before, io.data);
    assert_eq!(seq, host.tx_seq);
    assert!(host.fault.is_none());
}

#[test]
fn failed_second_page_never_publishes_or_accepts_a_retry() {
    let mut io = Memory::new();
    let mut host = Endpoint::<true>::default();
    let mut work = vec![0; packet::MAX_WIRE];
    io.break_at = Some(2);
    assert_eq!(
        host.send(&mut io, &mut work, 9, REQUEST_RESULT, &[0; 4096]),
        Err(IO)
    );
    assert_eq!((host.tx_seq, io.load(CMD + WRITE)), (0, 0));
    assert_eq!(
        host.send(&mut io, &mut work, 9, REQUEST_RESULT, &[]),
        Err(IO)
    );
    assert!(io.published.is_empty());
    assert_eq!(io.moves, 2);
}

#[test]
fn bad_cursor_replay_wrong_direction_and_corruption_do_not_advance_receive() {
    for case in 0..6 {
        let mut io = Memory::new();
        let mut host = Endpoint::<true>::default();
        let mut peer = Endpoint::<false>::default();
        let mut scratch = vec![0; packet::MAX_WIRE];
        peer.send(&mut io, &mut scratch, INIT_DONE, 0, &[0; 4])
            .unwrap();
        match case {
            0 => io.set(MSG + WRITE, 63),
            1 => io.set(CMD + READ, 1),
            2 => io.data[MSG + PAGE + 80] ^= 1,
            3 => {
                packet::encode(&mut io.data[MSG + PAGE..], 1, 0, &[]).unwrap();
            }
            4 => {
                packet::encode_reply(&mut io.data[MSG + PAGE..], 1, 1, 0, &[]).unwrap();
            }
            _ => {
                host.receive(&mut io, &mut scratch).unwrap();
                io.data
                    .copy_within(MSG + PAGE..MSG + 2 * PAGE, MSG + 2 * PAGE);
                io.set(MSG + WRITE, 2);
            }
        }
        let before = io.published.len();
        assert_eq!(host.receive(&mut io, &mut scratch), Err(BAD));
        assert_eq!(host.receive(&mut io, &mut scratch), Err(BAD));
        assert_eq!(io.published.len(), before);
    }
}

#[test]
fn impossible_consumer_progress_and_producer_overwrite_are_terminal() {
    let mut io = Memory::new();
    let mut host = Endpoint::<true>::default();
    let mut scratch = vec![0; packet::MAX_WIRE];
    io.set(MSG + READ, 1);
    assert_eq!(
        host.send(&mut io, &mut scratch, 1, REQUEST_RESULT, &[]),
        Err(BAD)
    );
    let mut host = Endpoint::<true> {
        seen_head: 62,
        ..Default::default()
    };
    io.set(MSG + WRITE, 0);
    assert_eq!(host.receive(&mut io, &mut scratch), Err(BAD));
    assert_eq!(io.moves, 0);
}

#[test]
fn event_before_reply_error_result_and_unexpected_function() {
    let mut io = Memory::new();
    let mut s = Session::default();
    let mut peer = Endpoint::<false>::default();
    let mut work = vec![0; packet::MAX_WIRE];
    assert_eq!(s.call(&mut io, &mut work, 7, &[], 0, 10), Err(-16));
    peer.send(&mut io, &mut work, INIT_DONE, 0, &[0; 4])
        .unwrap();
    s.boot(&mut io, &mut work, 0, 5).unwrap();
    s.call(&mut io, &mut work, 7, &[], 0, 10).unwrap();
    assert_eq!(s.call(&mut io, &mut work, 8, &[], 0, 12), Err(-16));
    assert_eq!(s.poll(&mut io, &mut work, 2), Err(AGAIN));
    peer.receive(&mut io, &mut work).unwrap();
    peer.send(&mut io, &mut work, LINE_INTR, 0, &[1, 0, 0, 0, 1, 0, 0, 0])
        .unwrap();
    peer.send(&mut io, &mut work, 7, 0x55, &[]).unwrap();
    assert_eq!(s.poll(&mut io, &mut work, 3).unwrap().function, LINE_INTR);
    assert_eq!(s.pending, Some((7, 10)));
    assert_eq!(s.poll(&mut io, &mut work, 4).unwrap().result, 0x55);
    s.call(&mut io, &mut work, 8, &[], 0, 15).unwrap();
    peer.send(&mut io, &mut work, 7, 0, &[]).unwrap();
    assert_eq!(s.poll(&mut io, &mut work, 10), Err(BAD));
    assert!(s.pending.is_some());
}

#[test]
fn two_cards_keep_distinct_ids_and_quarantine() {
    let mut a = Memory::new();
    let mut b = Memory::new();
    let mut sa = Session::default();
    let mut sb = Session::default();
    let mut peer = Endpoint::<false>::default();
    let mut work = vec![0; packet::MAX_WIRE];
    peer.send(&mut b, &mut work, INIT_DONE, 0, &[0; 4]).unwrap();
    a.set(MSG + WRITE, u32::MAX);
    assert_eq!(sa.boot(&mut a, &mut work, 0, 5), Err(BAD));
    sb.boot(&mut b, &mut work, 0, 5).unwrap();
    assert_eq!(b.load(CMD + READ), 1);
    assert_eq!(a.load(CMD + READ), 0);
    sb.call(&mut b, &mut work, 4, &[9], 0, 100).unwrap();
    assert_eq!(peer.receive(&mut b, &mut work).unwrap().payload, [9]);
}

#[test]
fn swap_and_geometry_must_match_before_boot_acknowledgement() {
    let mut work = vec![0; packet::MAX_WIRE];
    for base in [CMD, MSG] {
        for off in [0, 4, 8, 12, 20, 24, 28] {
            let mut io = Memory::new();
            let mut s = Session::default();
            Endpoint::<false>::default()
                .send(&mut io, &mut work, INIT_DONE, 0, &[0; 4])
                .unwrap();
            io.data[base + off] ^= 1;
            assert_eq!(s.boot(&mut io, &mut work, 0, 1), Err(BAD));
            assert_eq!(io.load(CMD + READ), 0);
            assert!(!s.ready);
        }
    }
}

#[test]
fn expired_call_is_never_sent_and_init_timeout_requires_a_fresh_session() {
    let mut io = Memory::new();
    let mut s = Session::default();
    let mut work = vec![0; packet::MAX_WIRE];
    assert_eq!(s.boot(&mut io, &mut work, 2, 3), Err(AGAIN));
    assert_eq!(s.boot(&mut io, &mut work, 3, 3), Err(TIMEOUT));
    let mut peer = Endpoint::<false>::default();
    peer.send(&mut io, &mut work, INIT_DONE, 0, &[0; 4])
        .unwrap();
    assert_eq!(s.boot(&mut io, &mut work, 4, 5), Err(TIMEOUT));
    let mut io = Memory::new();
    let mut s = Session::default();
    Endpoint::<false>::default()
        .send(&mut io, &mut work, INIT_DONE, 0, &[0; 4])
        .unwrap();
    s.boot(&mut io, &mut work, 1, 5).unwrap();
    assert_eq!(s.call(&mut io, &mut work, 12, &[], 3, 3), Err(TIMEOUT));
    assert_eq!(io.load(CMD + WRITE), 0);
    s.call(&mut io, &mut work, 12, &[], 4, 5).unwrap();
}

#[test]
fn sequence_rollover_preserves_directional_order() {
    let mut io = Memory::new();
    let mut s = Endpoint::<true> {
        tx_seq: u32::MAX,
        ..Default::default()
    };
    let mut peer = Endpoint::<false> {
        rx_seq: u32::MAX,
        ..Default::default()
    };
    let mut work = vec![0; packet::MAX_WIRE];
    for seq in [u32::MAX, 0] {
        s.send(&mut io, &mut work, 7, REQUEST_RESULT, &[7]).unwrap();
        assert_eq!(peer.receive(&mut io, &mut work).unwrap().sequence, seq);
    }
    assert_eq!(s.tx_seq, 1);
    assert_eq!(peer.rx_seq, 1);
}
