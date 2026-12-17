// SPDX-License-Identifier: GPL-2.0-only
//! Exclusive R535 RM transaction on the live PCI endpoint. No user handles,
//! DMA pointers, page contents or commands are taken from the reply.
use super::super::rm_wire::{self, Op, Op::*};
use super::{AGAIN, BAD, Bus, CMD, MSG, PAGE, Port, Result, STALE, Session, startup, status};
use crate::mmu_root::{ENTRIES, FLAGS};

const CREATE: [Op; 5] = [Client, Device, Subdevice, Va, Set];
const RELEASE: [Op; 5] = [Unset, FreeVa, FreeSubdevice, FreeDevice, FreeClient];
// C gcl_live.vm: [20] is placement status, [21..24] are free page
// counts before/both pinned/after release, [24] counts rejected frees.
pub(super) type Trace = [u32; 37];

#[derive(Copy, Clone)]
enum Request {
    Resource(Op),
    Discover(usize),
}
use super::super::ce_info;
use Request::*;
const _: () = assert!(Op::Client as u32 == 0 && Op::FreeClient as u32 == 9);

struct Transaction<'a> {
    root: [u64; 3],
    trace: Trace,
    set_denied: bool,
    wire: &'a mut [u8],
    request: &'a mut [u8],
}

impl<P: Port> Bus<'_, P> {
    // All operations are one page. No wrap or slot reuse is possible in
    // this single cold transaction (3 packets already sent, at most 12 RM
    // packets plus the final unload). Do not accept an unrelated event as
    // a completion or permit it to extend the absolute timeout.
    #[inline(never)]
    fn vm_call(&mut self, s: &mut Session, tx: &mut Transaction<'_>, op: Request) -> Result<()> {
        let seq = s.host.tx_seq;
        if !(3..=14).contains(&seq)
            || s.host.head != seq as usize
            || s.pending.is_some()
            || !startup::geometry(self, CMD)
            || !startup::geometry(self, MSG)
        {
            return Err(BAD);
        }
        let handles = s.info.as_ref().ok_or(BAD)?.handles;
        let (function, len) = match op {
            Resource(op) => rm_wire::encode(op, tx.root[0], ENTRIES, tx.request).ok_or(BAD)?,
            Discover(i) => (76, ce_info::encode(i, handles, tx.request).ok_or(BAD)?),
        };
        let payload = tx
            .request
            .get(..len)
            .filter(|v| v.len() <= PAGE - 80)
            .ok_or(BAD)?;
        let end = self.deadline(3_000_000)?;
        let now = self.check(end)?;
        self.report[0] = 10;
        self.request = Some((seq, function, len));
        s.call(self, tx.wire, function, payload, now, end)?;
        self.report[0] = 11;
        if let Resource(id) = op {
            tx.trace[1] |= 1 << (id as u32);
        }
        loop {
            let now = self.check(end)?;
            if !startup::geometry(self, CMD) || !startup::geometry(self, MSG) {
                return Err(BAD);
            }
            match s.poll(self, tx.wire, now) {
                Ok(p) if p.function == function => {
                    self.consumed(seq + 1, end)?;
                    let op = match op {
                        Resource(op) => op,
                        Discover(i) => {
                            let fields: &mut [u32; 4] =
                                (&mut tx.trace[13..17]).try_into().map_err(|_| BAD)?;
                            let status = if p.result == 0 {
                                ce_info::decode(i, handles, p.payload, fields)
                            } else {
                                None
                            };
                            if p.result != 0 || status != Some(0) {
                                tx.trace[6] = p.result;
                                tx.trace[7] = status.unwrap_or(u32::MAX);
                                return Err(if p.result != 0 || status.is_some() {
                                    -121
                                } else {
                                    BAD
                                });
                            }
                            return Ok(());
                        }
                    };
                    let result = rm_wire::reply(op, p.payload);
                    // SET/UNSET on this R535 profile return the complete
                    // control object. Only RM status may change. A short
                    // success or zeroed handle cannot prove ownership.
                    let matches = !matches!(op, Set | Unset)
                        || (p.payload.get(..12) == payload.get(..12)
                            && p.payload.get(16..) == payload.get(16..));

                    if op == Set {
                        tx.trace[18] = p.payload.len() as u32;
                        // Neither a failed RPC nor a malformed response proves
                        // SET was rejected. Require a matching control header.
                        tx.set_denied = p.result == 0 && result.is_some_and(|v| v != 0) && matches;
                    } else if op == Unset {
                        tx.trace[19] = p.payload.len() as u32;
                    }
                    if p.result != 0 || result != Some(0) || !matches {
                        if tx.trace[0] == 0 {
                            tx.trace[6] = p.result;
                            tx.trace[7] = result.unwrap_or(u32::MAX);
                        }
                        return Err(if p.result != 0 || result.is_some_and(|v| v != 0) {
                            -121
                        } else {
                            BAD
                        });
                    }
                    tx.trace[2] |= 1 << (op as u32);
                    return Ok(());
                }
                Ok(_) => {}
                Err(AGAIN) => self.port.wait(25),
                Err(e) => return Err(e),
            }
        }
    }

    fn check_root(&self, tx: &mut Transaction<'_>) -> Result<()> {
        let mut current = [0; 3];
        status(self.port.vm_root(&mut current))?;
        if current != tx.root {
            return Err(STALE);
        }
        tx.trace[3] += 1;
        Ok(())
    }

    fn failure(&self, t: &mut Trace, op: Op, rc: i32) {
        if t[0] == 0 {
            t[0] = op as u32 + 1;
            t[8] = self.report[17].min(u16::MAX as u32);
            t[9] = self.report[18].min(u16::MAX as u32);
            t[10] = self.report[21].min(u16::MAX as u32);
            t[11] = self.report[22].min(u16::MAX as u32);
            t[12] = rc as u32;
        }
    }

    #[inline(never)]
    pub(super) fn vm_cycle(
        &mut self,
        s: &mut Session,
        wire: &mut [u8],
        request: &mut [u8],
    ) -> Result<()> {
        let mut root = [0; 3];
        status(self.port.vm_root(&mut root))?;
        if root == [0; 3] {
            return Ok(());
        } // Step 5 does not request a VM.
        if root[2] > 4
            || root[1] != u64::from(ENTRIES)
            || root[0] == 0
            || !root[0].is_multiple_of(4096)
            || root[0] > self.args[8].saturating_sub(4095)
            || root[0] > (1u64 << 47) - 4096
            || s.info.as_ref().ok_or(BAD)?.handles[0] == rm_wire::CLIENT
            || s.host.tx_seq != 3
            || !s.ready
        {
            return Err(BAD);
        }
        let mut tx = Transaction {
            root,
            wire,
            request,
            trace: [0; 37],
            set_denied: false,
        };
        tx.trace[3] = 1;
        tx.trace[4] = ENTRIES;
        tx.trace[5] = FLAGS;
        if root[2] >= 1 {
            for i in 0..2 {
                if let Err(e) = self.vm_call(s, &mut tx, Discover(i)) {
                    tx.trace[0] = 11 + i as u32;
                    tx.trace[8] = self.report[17].min(u32::from(u16::MAX));
                    tx.trace[9] = self.report[18].min(u32::from(u16::MAX));
                    tx.trace[12] = e as u32;
                    tx.trace[17] = e as u32;
                    self.port.vm_record(&tx.trace);
                    return Err(e);
                }
            }
        }
        let mut result = Ok(());
        for op in CREATE {
            let check = if op == Set {
                self.check_root(&mut tx)
            } else {
                Ok(())
            };
            if let Err(e) = check.and_then(|_| self.vm_call(s, &mut tx, Resource(op))) {
                self.failure(&mut tx.trace, op, e);
                result = Err(e);
                break;
            }
        }

        if root[2] >= 1 && result.is_ok() {
            // Validate a live allocation between confirmed SET and UNSET.
            // Neither handle is exposed to firmware. No second arena exists
            // until the post-stop image check. Never skip teardown on error.
            let placement = s
                .info
                .as_ref()
                .and_then(|cfg| s.regions.get(..cfg.usable))
                .ok_or(BAD)
                .and_then(|ranges| {
                    let device = self.args[3].checked_add(1).ok_or(BAD)?;
                    let epoch = self.args[10];
                    let cutoff = self.args[6];
                    if root[2] == 1 {
                        return crate::ce_vram::reserve(device, epoch, epoch, cutoff, ranges);
                    }
                    if s.pending.is_some()
                        || s.host.fault.is_some()
                        || tx.trace[2] != 0x1f
                        || tx.trace[18] != 56
                    {
                        return Err(BAD);
                    }
                    use super::pramin::Target;
                    let target = match root[2] {
                        2 => Target::Read,
                        3 => Target::Patterns,
                        4 => Target::Context {
                            root: root[0],
                            methods: tx.trace[16],
                        },
                        _ => return Err(BAD),
                    };
                    let mut report = [0; 12];
                    let result = crate::ce_vram::with_pinned(
                        device,
                        epoch,
                        epoch,
                        cutoff,
                        ranges,
                        |a, b| {
                            super::pramin::probe(
                                &mut self.port,
                                [a, b],
                                target,
                                epoch,
                                tx.wire,
                                &mut report,
                            )
                        },
                    );
                    if let Err(e) = result {
                        report[7] = e as u32;
                    }
                    tx.trace[25..37].copy_from_slice(&report);
                    result
                });
            match placement {
                Ok(words) => tx.trace[21..25].copy_from_slice(&words),
                Err(e) => {
                    tx.trace[0] = 13;
                    tx.trace[12] = e as u32;
                    tx.trace[20] = e as u32;
                    result = Err(e);
                }
            }
        }

        // Unwind only confirmed resources. If SET's response is malformed,
        // retain the directory through global quiescence rather than free a
        // possibly bound VA space. A failed UNSET also blocks parent FREE.
        let uncertain = tx.trace[1] & 16 != 0 && tx.trace[2] & 16 == 0 && !tx.set_denied;
        if !uncertain && s.host.fault.is_none() && s.pending.is_none() {
            for op in RELEASE {
                if tx.trace[2] & (1 << (9 - op as u32)) == 0 {
                    continue;
                }
                if let Err(e) = self.vm_call(s, &mut tx, Resource(op)) {
                    self.failure(&mut tx.trace, op, e);
                    result = result.and(Err(e));
                    break;
                }
                if op == Unset
                    && let Err(e) = self.check_root(&mut tx)
                {
                    self.failure(&mut tx.trace, op, e);
                    result = result.and(Err(e));
                }
            }
        }
        self.port.vm_record(&tx.trace);
        result
    }
}
