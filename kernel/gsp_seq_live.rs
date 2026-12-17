// SPDX-License-Identifier: GPL-2.0-only
//! R535 GA102 cold boot. Match the entire firmware recipe BEFORE touching
//! the device. Execute the local recipe, never an address from the wire.
use super::{
    IO, Result, TIMEOUT,
    live::Port,
    sequencer::{
        Command::{self, *},
        Program,
    },
};
const N: usize = 417;
const MB: u32 = 0x110040;
const DMA: u32 = 0x110118;

// Bases are in 256-byte units, relative to this device's own memory
// layout. Only VRAM reads into the Falcon are accepted.
fn recipe(i: usize, base: u32) -> Command {
    let wr = |addr, val| RegWrite { addr, val };
    let wait = |addr, mask| RegPoll {
        addr,
        mask,
        val: mask,
        timeout: 0,
        error: 0,
    };
    match i {
        0 => wait(MB, 1 << 31),
        1 => wr(MB, 0),
        2 => CoreReset,
        3 => wr(0x110600, 0x114),
        4 => wr(0x110110, base),
        5 | 263 => wr(0x110128, 0),
        262 => wr(0x110110, base + 0x41),
        6..=261 | 264..=407 => {
            let code = i < 262;
            let j = (i - if code { 6 } else { 264 }) as u32;
            let offset = (j / 4) * 256;
            match j % 4 {
                0 => wr(0x110114, offset),
                1 => wr(0x11011c, offset + if code { 256 } else { 0 }),
                2 => wr(DMA, if code { 0x614 } else { 0x600 }),
                _ => wait(DMA, 2),
            }
        }
        408 => wr(0x111210, 0x1f10),
        409 => wr(0x11119c, 0x400),
        410 => wr(0x111198, 1),
        411 => wr(0x111180, 1),
        412 => wr(MB, 0xfe),
        413 => wr(0x110104, 0x100),
        414 => CoreStart,
        415 => CoreWaitForHalt,
        _ => CoreResume,
    }
}

fn matches_op(c: &Command, expected: &Command) -> bool {
    // The error tag is a firmware diagnostic, never an input to an access.
    match (c, expected) {
        (
            RegPoll {
                addr,
                mask,
                val,
                timeout: 0,
                ..
            },
            RegPoll {
                addr: a,
                mask: m,
                val: v,
                ..
            },
        ) => (addr, mask, val) == (a, m, v),
        _ => c == expected,
    }
}

fn label(c: &Command) -> (u32, u32) {
    match *c {
        RegWrite { addr, .. } => (0, addr),
        RegModify { addr, .. } => (1, addr),
        RegPoll { addr, .. } => (2, addr),
        DelayUs(_) => (3, 0),
        RegStore { addr, .. } => (4, addr),
        CoreReset => (5, 0),
        CoreStart => (6, 0),
        CoreWaitForHalt => (7, 0),
        CoreResume => (8, 0),
    }
}

#[inline(never)]
fn run(port: &mut impl Port, base: u32, end: u64) -> Result<()> {
    for i in 0..N {
        if port.now() >= end {
            return Err(TIMEOUT);
        }
        let cmd = recipe(i, base);
        let (op, addr) = label(&cmd);
        port.trace(i as u32, op, addr);
        let rc = match cmd {
            RegWrite { addr, val } => port.put(addr, val),
            RegPoll {
                addr, mask, val, ..
            } => {
                let until = port.now().saturating_add(4_000_000).min(end);
                loop {
                    let value = port.reg(addr);
                    if value == u32::MAX || value >> 20 == 0xbad {
                        return Err(IO);
                    }
                    if value & mask == val {
                        break;
                    }
                    if port.now() >= until {
                        return Err(TIMEOUT);
                    }
                    port.wait(1);
                }
                0
            }
            CoreReset | CoreStart | CoreWaitForHalt | CoreResume => port.core(op),
            _ => return Err(-95),
        };
        if rc != 0 {
            return Err(rc);
        }
    }
    if port.now() >= end {
        return Err(TIMEOUT);
    }
    Ok(())
}

pub(super) fn execute(
    program: Program<'_>,
    port: &mut impl Port,
    end: u64,
    first: u64,
) -> Result<()> {
    let mut delay = 0u32;
    if program.commands().all(|c| {
        if let DelayUs(us) = c {
            delay = delay.saturating_add(us);
            true
        } else {
            false
        }
    }) {
        if delay > 1000 {
            return Err(-95);
        }
        if port.now().saturating_add(delay as u64) >= end {
            return Err(TIMEOUT);
        }
        if delay != 0 {
            port.wait(delay);
        }
        return Ok(());
    }
    if !(0x200000..=1 << 40).contains(&first) || !first.is_multiple_of(1 << 20) {
        return Err(-95);
    }
    let base = ((first - 0x1bf000) >> 8) as u32;
    let mut count = 0;
    for c in program.commands() {
        if count >= N || !matches_op(&c, &recipe(count, base)) {
            let (op, addr) = label(&c);
            port.trace(count as u32, op | 0x80, addr);
            return Err(-95);
        }
        count += 1;
    }
    if count != N {
        return Err(-95);
    }
    run(port, base, end)
}
#[cfg(test)]
#[path = "gsp_seq_live_tests.rs"]
mod tests;
