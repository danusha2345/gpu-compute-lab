// SPDX-License-Identifier: GPL-2.0-only
//! CPU-only replay of the GA102 R535 mid-boot sequencer. The port records
//! register operations and never calls the kernel or maps a PCI resource.
use super::execute;
use crate::gsp::{Result, TIMEOUT, live::Port, sequencer::decode};
use core::cell::Cell;

const FIRST: u64 = 0x5_f580_0000;
const END: u64 = 15_000_000;
const MAIL: u32 = 0x110040;
const DMA: u32 = 0x110118;

// Literal base values for this capture make the test independent of the
// executor's address calculation. The poll error word is opaque.
fn capture() -> Vec<Vec<u32>> {
    let mut cmds = vec![
        vec![2, MAIL, 1 << 31, 1 << 31, 0, u32::MAX],
        vec![0, MAIL, 0],
        vec![5],
        vec![0, 0x110600, 0x114],
    ];
    for (base, count, control, skip) in [(0x05f5_6410, 64, 0x614, 1), (0x05f5_6451, 36, 0x600, 0)] {
        cmds.push(vec![0, 0x110110, base]);
        cmds.push(vec![0, 0x110128, 0]);
        for i in 0..count {
            cmds.extend([
                vec![0, 0x110114, i * 256],
                vec![0, 0x11011c, (i + skip) * 256],
                vec![0, DMA, control],
                vec![2, DMA, 2, 2, 0, i],
            ]);
        }
    }
    cmds.extend([
        vec![0, 0x111210, 0x1f10],
        vec![0, 0x11119c, 0x400],
        vec![0, 0x111198, 1],
        vec![0, 0x111180, 1],
        vec![0, MAIL, 0xfe],
        vec![0, 0x110104, 0x100],
        vec![6],
        vec![7],
        vec![8],
    ]);
    assert_eq!(cmds.len(), 417);
    assert_eq!(cmds.iter().map(Vec::len).sum::<usize>(), 1546);
    cmds
}

#[derive(Debug, PartialEq, Eq)]
enum Access {
    Read(u32),
    Write(u32, u32),
    Core(u32),
}

#[derive(Default)]
struct Probe {
    log: Vec<Access>,
    time: Cell<u64>,
    waits: Cell<u32>,
    // Optional failure injection at the hardware interface.
    stuck: Option<(u32, u32)>,
    fail: Option<Access>,
}

impl Port for Probe {
    fn snapshot(&self, _: &mut [u64; 11]) -> i32 {
        panic!("unexpected platform snapshot")
    }
    fn start(&mut self, _: u32, _: u32) -> i32 {
        panic!("unexpected second boot")
    }
    fn sync(&self, _: u32) {
        panic!("unexpected queue change")
    }
    fn mailbox(&self) -> u32 {
        panic!("unexpected unload mailbox")
    }
    fn now(&self) -> u64 {
        // A running clock also bounds a tight poll without sleeps.
        let now = self.time.get();
        self.time.set(now + 1);
        now
    }
    fn wait(&self, us: u32) {
        self.waits.set(self.waits.get() + 1);
        self.time.set(self.time.get() + u64::from(us));
    }
    fn core(&mut self, op: u32) -> i32 {
        self.record(Access::Core(op))
    }
    fn put(&mut self, addr: u32, val: u32) -> i32 {
        self.record(Access::Write(addr, val))
    }
    fn reg(&mut self, addr: u32) -> u32 {
        // Multiple reads of one register belong to the same poll.
        if self.log.last() != Some(&Access::Read(addr)) {
            self.log.push(Access::Read(addr));
        }
        if let Some((at, value)) = self.stuck
            && addr == at
        {
            return value;
        }
        match addr {
            MAIL => 0x8000_0055,
            DMA => 0x616,
            _ => panic!("unexpected read {addr:x}"),
        }
    }
}

impl Probe {
    fn record(&mut self, op: Access) -> i32 {
        let failed = self.fail.as_ref() == Some(&op);
        self.log.push(op);
        if failed { -5 } else { 0 }
    }

    fn run(&mut self, cmds: &[Vec<u32>], first: u64, end: u64) -> Result<()> {
        let used = cmds.iter().map(Vec::len).sum::<usize>() as u32;
        let bytes: Vec<_> = [2048, used]
            .into_iter()
            .chain([0; 8])
            .chain(cmds.iter().flatten().copied())
            .flat_map(u32::to_le_bytes)
            .collect();
        // Negative cases must reach the execution policy, not be rejected
        // earlier by a malformed wire encoding.
        let program = decode(&bytes).unwrap();
        execute(program, self, end, first)
    }
}

#[test]
fn observed_sequence_replays_exactly_once_and_ignores_poll_error_words() {
    let cmds = capture();
    let mut port = Probe::default();
    assert_eq!(port.run(&cmds, FIRST, END), Ok(()));
    let expected: Vec<_> = cmds
        .iter()
        .map(|cmd| match cmd.as_slice() {
            [0, addr, value] => Access::Write(*addr, *value),
            [2, addr, ..] => Access::Read(*addr),
            [op] => Access::Core(*op),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(port.log, expected);
}

fn rejected(cmds: &[Vec<u32>], first: u64, at: usize) {
    let mut port = Probe::default();
    let rc = port.run(cmds, first, END);
    assert!(rc.is_err(), "accepted change at command {at}");
    assert!(port.log.is_empty(), "access before rejecting command {at}");
    assert_eq!(port.waits.get(), 0, "slept before rejecting command {at}");
}

#[test]
fn every_command_is_checked_before_the_first_register_access() {
    let mut cmds = capture();
    for i in 0..cmds.len() {
        // Keep the command well-formed. Alter each write's destination and
        // value, each poll's address, mask, target and timeout, and all four
        // core opcodes including the final resume.
        let fields = match cmds[i][0] {
            0 => 1..3,
            2 => 1..5,
            _ => 0..1,
        };
        for j in fields {
            let saved = cmds[i][j];
            cmds[i][j] = match j {
                0 => {
                    if saved == 5 {
                        6
                    } else {
                        5
                    }
                }
                1 => 0x110c00,
                _ => saved ^ 1,
            };
            rejected(&cmds, FIRST, i);
            cmds[i][j] = saved;
        }
    }
}

#[test]
fn missing_extra_foreign_or_rebased_commands_cannot_touch_the_device() {
    let mut cmds = capture();
    for first in [
        0,
        0x1be000,
        FIRST - 4096,
        FIRST + 1,
        FIRST + 4096,
        FIRST + (1 << 20),
        u64::MAX,
    ] {
        rejected(&cmds, first, 4);
    }
    for extra in [
        vec![4, MAIL, 7],
        vec![1, MAIL, 1, 1],
        vec![0, 0xffff_fffc, 0],
        vec![0, 0x110041, 0],
        vec![8],
    ] {
        cmds.push(extra);
        rejected(&cmds, FIRST, 417);
        cmds.pop();
    }
    cmds.pop();
    rejected(&cmds, FIRST, 416);
}

#[test]
fn both_bases_must_follow_the_selected_cards_own_reservation() {
    // Independent 8 GiB geometry. Reject a mixed pair of DMA bases even
    // though both addresses came from otherwise valid recipes.
    let first = 0x1_f5a0_0000;
    let mut cmds = capture();
    cmds[4][2] = 0x01f5_8410;
    rejected(&cmds, first, 262);
    rejected(&cmds, FIRST, 4);
    cmds[262][2] = 0x01f5_8451;
    assert_eq!(Probe::default().run(&cmds, first, END), Ok(()));
    rejected(&cmds, FIRST, 4);
}

#[test]
fn absolute_deadline_bounds_both_mailbox_and_dma_polling() {
    let cmds = capture();
    let mut expired = Probe::default();
    assert_eq!(expired.run(&cmds, FIRST, 0), Err(TIMEOUT));
    assert!(expired.log.is_empty());
    for addr in [MAIL, DMA] {
        let mut port = Probe {
            stuck: Some((addr, 0)),
            ..Probe::default()
        };
        assert_eq!(port.run(&cmds, FIRST, 1000), Err(TIMEOUT));
        assert_eq!(port.log.last(), Some(&Access::Read(addr)));
        assert!(port.time.get() < 2000, "poll ignored boot deadline");
    }
}

#[test]
fn zero_wire_timeout_still_bounds_a_stuck_register() {
    let mut port = Probe {
        stuck: Some((MAIL, 0)),
        ..Probe::default()
    };
    assert_eq!(port.run(&capture(), FIRST, END), Err(TIMEOUT));
    assert_eq!(port.log, [Access::Read(MAIL)]);
    assert!((4_000_000..4_001_000).contains(&port.time.get()));
}

#[test]
fn invalid_bar_reads_with_ready_bits_set_are_not_successes() {
    for (addr, value) in [(MAIL, u32::MAX), (DMA, 0xbad0_0002)] {
        let mut port = Probe {
            stuck: Some((addr, value)),
            ..Probe::default()
        };
        assert_eq!(port.run(&capture(), FIRST, END), Err(-5));
        assert_eq!(port.log.last(), Some(&Access::Read(addr)));
    }
}

#[test]
fn failed_write_or_halt_stops_the_remaining_program() {
    let cmds = capture();
    for fail in [Access::Write(DMA, 0x614), Access::Core(7)] {
        let mut port = Probe {
            fail: Some(fail),
            ..Probe::default()
        };
        assert!(port.run(&cmds, FIRST, END).is_err());
        assert_eq!(port.log.last(), port.fail.as_ref());
    }
}
