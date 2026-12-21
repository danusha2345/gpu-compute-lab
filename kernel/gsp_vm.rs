// SPDX-License-Identifier: GPL-2.0-only
//! Exclusive R535 RM transaction on the live PCI endpoint. No user handles,
//! DMA pointers, page contents or commands are taken from the reply.
use super::super::rm_wire::{self, Op, Op::*};
use super::{AGAIN, BAD, Bus, CMD, MSG, PAGE, Port, Result, STALE, Session, startup, status};
use crate::mmu_root::{ENTRIES, FLAGS};

const CREATE: [Op; 5] = [Client, Device, Subdevice, Va, Set];
const RELEASE: [Op; 5] = [Unset, FreeVa, FreeSubdevice, FreeDevice, FreeClient];
const FIRST_DATA_MODE: u64 = 11;
const LAST_MODE: u64 = 55;
const GR_MODE: u64 = 27;
#[path = "gr_wire.rs"]
mod gr;
// C gcl_live.vm: [20] is placement status, [21..24] are free page
// counts before/while pinned/after release, [24] counts rejected frees.
// 37..43: ALLOC and FREE confirmed, response lengths, channel status,
// and unresolved ownership. The last flag vetoes restore and parent FREE.
// 51..57: successful BIND, child ALLOC and child FREE plus reply lengths.
// 57..61: confirmed SCHEDULE start and stop, each with its reply length.
pub(super) type Trace = [u32; 61];
use crate::ce_bind::{self, Op as EngineOp};
use crate::ce_vram::Finish;

#[derive(Copy, Clone)]
enum Request {
    Resource(Op),
    Gr,
    GrCe {
        free: bool,
        index: u32,
    },
    Ce2(u32),
    Media { enc: bool, step: u32 },
    Discover(usize),
    Engine(EngineOp),
    Channel {
        free: bool,
        pages: [u64; 2],
        method: u64,
    },
}
use super::super::ce_info;
use Request::*;
const _: () = assert!(Op::Client as u32 == 0 && Op::FreeClient as u32 == 9);

struct Transaction<'a> {
    root: [u64; 3],
    jobs: u32,
    depth: u32,
    trace: Trace,
    gr: gr::State,
    set_denied: bool,
    wire: &'a mut [u8],
    request: &'a mut [u8],
}

impl<P: Port> Bus<'_, P> {
    // All operations are one page. No wrap or slot reuse is possible in
    // this single cold transaction (3 packets already sent, at most 29 RM
    // packets plus the final unload). Do not accept an unrelated event as
    // a completion or permit it to extend the absolute timeout.
    #[inline(never)]
    fn vm_call(&mut self, s: &mut Session, tx: &mut Transaction<'_>, op: Request) -> Result<()> {
        let seq = s.host.tx_seq;
        if !(3..super::LAST_TX as u32).contains(&seq)
            || s.host.head != seq as usize
            || s.pending.is_some()
            || !startup::geometry(self, CMD)
            || !startup::geometry(self, MSG)
        {
            tx.trace[45] = ((seq & 0xff) << 8) | ((s.host.head as u32) & 0xff);
            return Err(-71);
        }
        let handles = s.info.as_ref().ok_or(BAD)?.handles;
        let (function, len) = match op {
            Gr if tx.root[2] >= GR_MODE => {
                gr::encode(&tx.gr, seq, handles, tx.trace[16], tx.request).ok_or(BAD)?
            }
            Gr => return Err(BAD),
            GrCe { free, index } => ce_bind::encode(
                if free {
                    EngineOp::Free
                } else {
                    EngineOp::Create
                },
                index,
                tx.request,
            )
            .ok_or(BAD)?,
                        Media { enc, step } => {
                let handle: u32 = if enc { 0xf1f0_0003 } else { 0xf1f0_0002 };
                let cls: u32 = if enc { 0xc7b7 } else { 0xc7b0 };
                let child: u32 = ((if enc { 7u32 } else { 6u32 }) << 16) | cls;
                let ring_lo: u32 = if enc { 0x4020_4000 } else { 0x4020_3000 };
                let chid: u32 = if enc { 3u32 } else { 2u32 };
                let inst: u32 = if enc { tx.gr.nvenc_inst } else { tx.gr.nvdec_inst };
                let eng: u32 = (if enc { 0x1bu32 } else { 0x13u32 }) + inst;
                match step {
                    0 => {
                        let pg_off: u64 = if enc { 20480 } else { 12288 };
                        let m_pages = [tx.gr.pages[1] + pg_off, tx.gr.pages[1] + pg_off + 4096];
                        let m_method = tx.gr.method + if enc { 98304 } else { 65536 };
                        let r = crate::ce_channel::encode(false, m_pages, m_method, tx.trace[16], 0, tx.request).ok_or(-72)?;
                        if let Some(h) = tx.request.get_mut(8..12) { h.copy_from_slice(&handle.to_le_bytes()); }
                        if let Some(rv) = tx.request.get_mut(40..44) { rv.copy_from_slice(&ring_lo.to_le_bytes()); }
                        if let Some(fl) = tx.request.get_mut(52..56) { fl.copy_from_slice(&((1u32 << 21) | (chid << 8) | (1u32 << 6)).to_le_bytes()); }
                        if let Some(et) = tx.request.get_mut(128..132) { et.copy_from_slice(&eng.to_le_bytes()); }
                        r
                    }
                    1 => {
                        let words = [crate::ce_channel::CLIENT, handle, 0xa06f_0104, 0, 4, 0, eng];
                        let dst = tx.request.get_mut(..28).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        (76, 28)
                    }
                    2 => {
                        /* NV_BSP_ALLOCATION_PARAMETERS / NV_MSENC_ALLOCATION_PARAMETERS (12 bytes): { size=12, prohibit=0, engineInstance=inst } */
                        let words = [crate::ce_channel::CLIENT, handle, child, cls, 0, 12, 0, 0, 12, 0, inst];
                        let dst = tx.request.get_mut(..44).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        (103, 44)
                    }
                    3 | 4 => {
                        let words = [crate::ce_channel::CLIENT, handle, 0xa06f_0103, 0, 2, 0];
                        let dst = tx.request.get_mut(..26).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        if let Some(tail) = dst.get_mut(24..26) { tail.copy_from_slice(&[u8::from(step == 3), 0]); }
                        (76, 26)
                    }
                    5 | 6 => {
                        let h = if step == 5 { child } else { handle };
                        let words = [crate::ce_channel::CLIENT, 0, h, 0];
                        let dst = tx.request.get_mut(..16).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        (10, 16)
                    }
                    7 => {
                        let words = [crate::ce_channel::CLIENT, handle, 0xc36f_0108, 0, 4, 0, 0];
                        let dst = tx.request.get_mut(..28).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        (76, 28)
                    }
                    _ => return Err(BAD),
                }
            }
            Ce2(step) => {
                const CE2_HANDLE: u32 = 0xf1f0_0001;
                const CE2_CHILD: u32 = (5 << 16) | 0xc7b5;
                const CE2_RING_LO: u32 = 0x4020_2000;
                let idx = tx.trace[14];
                let eng = 9u32 + idx;
                match step {
                    0 => {
                        let ce2_pages = [tx.gr.pages[1] + 4096, tx.gr.pages[1] + 8192];
                        let ce2_method = tx.gr.method + 32768;
                        let r = crate::ce_channel::encode(false, ce2_pages, ce2_method, tx.trace[16], idx, tx.request).ok_or(-72)?;
                        if let Some(h) = tx.request.get_mut(8..12) { h.copy_from_slice(&CE2_HANDLE.to_le_bytes()); }
                        if let Some(rv) = tx.request.get_mut(40..44) { rv.copy_from_slice(&CE2_RING_LO.to_le_bytes()); }
                        if let Some(fl) = tx.request.get_mut(52..56) { fl.copy_from_slice(&((1u32 << 21) | (1u32 << 8) | (1u32 << 6)).to_le_bytes()); }
                        r
                    }
                    1 => {
                        let words = [crate::ce_channel::CLIENT, CE2_HANDLE, 0xa06f_0104, 0, 4, 0, eng];
                        let dst = tx.request.get_mut(..28).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        (76, 28)
                    }
                    2 => {
                        let words = [crate::ce_channel::CLIENT, CE2_HANDLE, CE2_CHILD, 0xc7b5, 0, 8, 0, 0, 1, eng];
                        let dst = tx.request.get_mut(..40).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        (103, 40)
                    }
                    3 | 4 => {
                        let words = [crate::ce_channel::CLIENT, CE2_HANDLE, 0xa06f_0103, 0, 2, 0];
                        let dst = tx.request.get_mut(..26).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        if let Some(tail) = dst.get_mut(24..26) { tail.copy_from_slice(&[u8::from(step == 3), 0]); }
                        (76, 26)
                    }
                    5 | 6 => {
                        let h = if step == 5 { CE2_CHILD } else { CE2_HANDLE };
                        let words = [crate::ce_channel::CLIENT, 0, h, 0];
                        let dst = tx.request.get_mut(..16).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        (10, 16)
                    }
                    7 => {
                        let words = [crate::ce_channel::CLIENT, CE2_HANDLE, 0xc36f_0108, 0, 4, 0, 0];
                        let dst = tx.request.get_mut(..28).ok_or(BAD)?;
                        for (d, w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) { *d = w.to_le_bytes(); }
                        (76, 28)
                    }
                    _ => return Err(BAD),
                }
            }
            Resource(op) => {
                let (func, len) = rm_wire::encode(op, tx.root[0], ENTRIES, tx.request).ok_or(BAD)?;
                if matches!(op, RatedTdp | PowerAc) && handles[0] != 0 && handles[2] != 0 {
                    if let Some((a, b)) = tx.request.get_mut(..8).and_then(|s| s.split_at_mut_checked(4)) {
                        a.copy_from_slice(&handles[0].to_le_bytes());
                        b.copy_from_slice(&handles[2].to_le_bytes());
                    }
                }
                (func, len)
            }
            Discover(i) => (76, ce_info::encode(i, handles, tx.request).ok_or(BAD)?),
            Engine(cmd) => {
                let allowed = match cmd {
                    EngineOp::Bind => seq == 11 && tx.root[2] >= 6 && tx.trace[51] == 0,
                    EngineOp::Create => {
                        seq == 12 && tx.root[2] >= 7 && tx.trace[51] == 1 && tx.trace[53] == 0
                    }
                    EngineOp::Enable => {
                        seq == 13 && tx.root[2] >= 9 && tx.trace[53] == 1 && tx.trace[57] == 0
                    }
                    EngineOp::Disable => {
                        seq == 14 && tx.root[2] >= 9 && tx.trace[57] == 1 && tx.trace[59] == 0
                    }
                    EngineOp::Free => {
                        let ready = match tx.root[2] {
                            7 | 8 => seq == 13,
                            9..=LAST_MODE => seq == 15 && tx.trace[59] == 1,
                            _ => false,
                        };
                        ready && tx.trace[53] == 1 && tx.trace[55] == 0
                    }
                };
                if !allowed || tx.trace[37] != 1 || tx.trace[38] != 0 || tx.trace[42] != 1 {
                    return Err(BAD);
                }
                ce_bind::encode(cmd, tx.trace[14], tx.request).ok_or(BAD)?
            }
            Channel {
                free,
                pages,
                method,
            } => {
                let valid = match (tx.root[2], free) {
                    (5..=LAST_MODE, false) => seq == 10,
                    (5, true) => seq == 11,
                    (6, true) => seq == 12 && tx.trace[51] == 1,
                    (7 | 8, true) => seq == 14 && tx.trace[55] == 1,
                    (9..=LAST_MODE, true) => seq == 16 && tx.trace[55] == 1 && tx.trace[59] == 1,
                    _ => false,
                };
                if !valid
                    || tx.trace[2] != 0x1f
                    || tx.trace[37] != u32::from(free)
                    || tx.trace[38] != 0
                {
                    return Err(BAD);
                }
                crate::ce_channel::encode(
                    free,
                    pages,
                    method,
                    tx.trace[16],
                    tx.trace[14],
                    tx.request,
                )
                .ok_or(BAD)?
            }
        };
        let payload = tx
            .request
            .get(..len)
            .filter(|v| v.len() <= PAGE - 80)
            .ok_or(BAD)?;
        let end = self.deadline(3_000_000)?;
        let now = self.check(end)?;
        self.report[0] = 10;
        let tp = (super::packet::HEADER + len).div_ceil(PAGE);
        self.request = Some((seq, function, len, s.host.head, 0, tp));
        if let Err(e) = s.call(self, tx.wire, function, payload, now, end) {
            tx.trace[45] = ((seq & 0xff) << 8) | (e.wrapping_neg() as u32 & 0xff);
            return Err(-73);
        }
        self.report[0] = 11;
        if let Resource(id) = op {
            tx.trace[1] |= 1 << (id as u32);
        }
        loop {
            let now = self.check(end)?;
            if !startup::geometry(self, CMD) || !startup::geometry(self, MSG) {
                tx.trace[45] = 0x1000;
                return Err(BAD);
            }
            match s.poll(self, tx.wire, now) {
                Ok(p) if p.function == function => {
                    if let Err(e) = self.consumed(seq + 1, end) {
                        tx.trace[45] = 0x2000 | ((seq + 1) & 0xff);
                        return Err(e);
                    }
                    let op = match op {
                        Resource(op) => op,
                        Gr => {
                            let code = gr::reply(&mut tx.gr, payload, p.payload);
                            if p.result != 0 || code != Some(0) {
                                tx.trace[6] = p.result;
                                tx.trace[7] = code.unwrap_or(u32::MAX);
                                tx.trace[8] = function;
                                tx.trace[9] = p.payload.len() as u32;
                                return Err(if p.result != 0 || code.is_some() {
                                    -121
                                } else {
                                    BAD
                                });
                            }
                            tx.gr.advance();
                            return Ok(());
                        }
                                    Media { enc, step } => {
                            let st_off = if matches!(step, 0 | 2) { 16 } else { 12 };
                            let rm_st = if matches!(step, 4 | 5 | 6) && p.payload.is_empty() {
                                Some(0)
                            } else {
                                p.payload.get(st_off..st_off + 4)
                                    .and_then(|b| b.first_chunk::<4>())
                                    .map(|c| u32::from_le_bytes(*c))
                            };
                            if p.result != 0 || rm_st != Some(0) {
                                tx.trace[45] = ((p.result & 0xff) << 8) | (rm_st.unwrap_or(0xfe) & 0xff);
                                return Err(-121);
                            }
                            if step == 7 {
                                if let Some(tok) = p.payload.get(24..28).and_then(|b| b.first_chunk::<4>()) {
                                    let v = u32::from_le_bytes(*tok);
                                    if enc { tx.gr.nvenc_db = v; } else { tx.gr.nvdec_db = v; }
                                }
                            }
                            return Ok(());
                        }
                        Ce2(step) => {
                            let st_off = if matches!(step, 0 | 2) { 16 } else { 12 };
                            let rm_st = if matches!(step, 5 | 6) && p.payload.is_empty() {
                                Some(0u32)
                            } else {
                                p.payload.get(st_off..st_off + 4)
                                    .and_then(|b| b.first_chunk::<4>())
                                    .map(|c| u32::from_le_bytes(*c))
                            };
                            if p.result != 0 || rm_st != Some(0) {
                                tx.trace[45] = ((p.result & 0xff) << 8) | (rm_st.unwrap_or(0xfe) & 0xff);
                                return Err(-121);
                            }
                            if step == 0 {
                                let cid = p.payload.get(164..168).and_then(|b| b.first_chunk::<4>()).map(|c| u32::from_le_bytes(*c)).unwrap_or(0xee);
                                tx.gr.ce2_cid = ((p.payload.len() as u32 & 0x3ff) << 16) | (cid & 0xffff);
                            } else if step == 7 {
                                if let Some(tok) = p.payload.get(24..28).and_then(|b| b.first_chunk::<4>()) {
                                    tx.gr.ce2_db = u32::from_le_bytes(*tok);
                                }
                            }
                            return Ok(());
                        }
                        GrCe { free, index } => {
                            let cmd = if free {
                                EngineOp::Free
                            } else {
                                EngineOp::Create
                            };
                            let result = if free && p.payload.is_empty() {
                                Some(0)
                            } else {
                                ce_bind::reply(cmd, index, payload, p.payload)
                            };
                            if p.result != 0 || result != Some(0) {
                                return Err(-121);
                            }
                            return Ok(());
                        }
                        Engine(cmd) => {
                            let i = match cmd {
                                EngineOp::Bind => 51,
                                EngineOp::Create => 53,
                                EngineOp::Free => 55,
                                EngineOp::Enable => 57,
                                EngineOp::Disable => 59,
                            };
                            tx.trace[i + 1] = p.payload.len() as u32;
                            let result = ce_bind::reply(cmd, tx.trace[14], payload, p.payload);
                            if p.result != 0 || result != Some(0) || p.payload.len() != len {
                                tx.trace[6] = p.result;
                                tx.trace[7] = result.unwrap_or(u32::MAX);
                                return Err(if p.result != 0 || result.is_some_and(|v| v != 0) {
                                    -121
                                } else {
                                    BAD
                                });
                            }
                            tx.trace[i] = 1;
                            return Ok(());
                        }
                        Channel { free, .. } => {
                            let i = usize::from(free);
                            tx.trace[39 + i] = p.payload.len() as u32;
                            if !free && p.payload.len() == 392 {
                                // Only changed-word positions, status and scalar
                                // channel properties. Never log VRAM or DMA addresses.
                                for (i, (a, b)) in payload
                                    .as_chunks::<4>()
                                    .0
                                    .iter()
                                    .zip(p.payload.as_chunks::<4>().0)
                                    .enumerate()
                                {
                                    if a != b
                                        && let Some(mask) = tx.trace[43..47].get_mut(i / 32)
                                    {
                                        *mask |= 1u32 << (i % 32);
                                    }
                                    match i {
                                        4 => tx.trace[47] = u32::from_le_bytes(*b),
                                        13 => tx.trace[48] = u32::from_le_bytes(*b),
                                        41 => tx.trace[49] = u32::from_le_bytes(*b),
                                        42 => tx.trace[50] = u32::from_le_bytes(*b),
                                        _ => {}
                                    }
                                }
                            }
                            let result = crate::ce_channel::reply(free, payload, p.payload);
                            if p.result != 0 || result != Some(0) || p.payload.len() != len {
                                tx.trace[6] = p.result;
                                tx.trace[7] = result.unwrap_or(u32::MAX);
                                return Err(if p.result != 0 || result.is_some_and(|v| v != 0) {
                                    -121
                                } else {
                                    BAD
                                });
                            }
                            tx.trace[37 + i] = 1;
                            return Ok(());
                        }
                        Discover(i) => {
                            let fields: &mut [u32; 4] =
                                (&mut tx.trace[13..17]).try_into().map_err(|_| BAD)?;
                            if i == 0 && tx.root[2] >= GR_MODE && p.result == 0 {
                                                                tx.gr.runlist = ce_info::gr_runlist(p.payload).ok_or(BAD)?;
                                tx.gr.ce_index = ce_info::gr_ce(p.payload, tx.gr.runlist);
                                let (nd, ne) = ce_info::media_engines(p.payload);
                                if let Some((inst, rl)) = nd {
                                    tx.gr.nvdec_found = true;
                                    tx.gr.nvdec_inst = inst;
                                    tx.gr.nvdec_runlist = rl;
                                }
                                if let Some((inst, rl)) = ne {
                                    tx.gr.nvenc_found = true;
                                    tx.gr.nvenc_inst = inst;
                                    tx.gr.nvenc_runlist = rl;
                                }
                            }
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
                    if op == Boost {
                        tx.trace[43] = (p.result & 0xffff) | ((result.unwrap_or(0xffff) & 0xffff) << 16) | 0x8000_0000;
                    } else if op == RatedTdp {
                        tx.trace[44] = (p.result & 0xffff) | ((result.unwrap_or(0xffff) & 0xffff) << 16) | 0x8000_0000;
                    }
                    if !matches!(op, Boost | RatedTdp | PowerAc) && (p.result != 0 || result != Some(0) || !matches) {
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
                Err(e) => {
                    let w = |o: usize| tx.wire.get(o..o+4).and_then(|b| b.first_chunk::<4>()).map(|c| u32::from_le_bytes(*c)).unwrap_or(0);
                    let mut m = 0u32;
                    let plen = w(56).checked_sub(32);
                    let epg = plen.map(|l| (80 + l as usize).div_ceil(4096) as u32);
                    if plen.is_none() || plen.unwrap_or(0) > 65456 { m |= 1 << 0; }
                    if epg != Some(w(40)) { m |= 1 << 1; }
                    if w(48) != 0x0300_0000 { m |= 1 << 2; }
                    if w(52) != u32::from_le_bytes(*b"VRPC") { m |= 1 << 3; }
                    if w(68) != 0 && w(68) != u32::MAX { m |= 1 << 4; }
                    if tx.wire.get(..32).is_some_and(|s| s.iter().any(|&b| b != 0)) { m |= 1 << 5; }
                    if w(44) != 0 { m |= 1 << 6; }
                    if w(76) != 0 { m |= 1 << 7; }
                    if w(36) != s.host.rx_seq { m |= 1 << 8; }
                    if w(64) == u32::MAX { m |= 1 << 9; }
                    if w(64) != 0 { m |= 1 << 10; }
                    if w(60) != function { m |= 1 << 11; }
                    tx.trace[45] = 0x4000 | (m & 0xfff);
                    return Err(e);
                }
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

    // Never retry an allocation with ambiguous ownership. The single-use
    // session is retired, leaving the global unload as the only operation.
    #[inline(never)]
    fn channel_cycle(
        &mut self,
        s: &mut Session,
        tx: &mut Transaction<'_>,
        pages: [u64; 2],
    ) -> Finish {
        let mut method = 0u64;
        if let Err(e) = status(self.port.channel_ready(&mut method)) {
            tx.trace[41] = e as u32;
            return Finish::Reclaim(Err(e));
        }
        let bytes = u64::from(tx.trace[16]);
        if !(1..=65536).contains(&bytes)
            || method == 0
            || !method.is_multiple_of(PAGE as u64)
            || method
                .checked_add(bytes - 1)
                .is_none_or(|last| last > self.args[8])
            || method == tx.root[0]
        {
            tx.trace[41] = BAD as u32;
            return Finish::Reclaim(Err(BAD));
        }
        tx.trace[42] = 1;
        if tx.root[2] >= GR_MODE {
            return self.gr_cycle(s, tx, pages, method);
        }
        let alloc = Channel {
            free: false,
            pages,
            method,
        };
        let free = Channel {
            free: true,
            pages,
            method,
        };
        // No queue access before both the object and SCHEDULE are acknowledged.
        // On a failed probe request STOP, but still retain all backing until
        // global quiescence. Disabling a channel alone cannot prove DMA drained.
        let ops: &[Request] = match tx.root[2] {
            5 => &[alloc, free],
            6 => &[alloc, Engine(EngineOp::Bind), free],
            7 | 8 => &[
                alloc,
                Engine(EngineOp::Bind),
                Engine(EngineOp::Create),
                Engine(EngineOp::Free),
                free,
            ],
            9..=LAST_MODE => &[
                alloc,
                Engine(EngineOp::Bind),
                Engine(EngineOp::Create),
                Engine(EngineOp::Enable),
                Engine(EngineOp::Disable),
                Engine(EngineOp::Free),
                free,
            ],
            _ => return Finish::Retire(BAD),
        };
        let mut probe = Ok(());
        for &op in ops {
            if let Err(e) = self.vm_call(s, tx, op) {
                tx.trace[0] = match op {
                    Channel { free, .. } => 14 + u32::from(free),
                    Engine(EngineOp::Bind) => 16,
                    Engine(EngineOp::Create) => 17,
                    Engine(EngineOp::Free) => 18,
                    Engine(EngineOp::Enable) => 19,
                    Engine(EngineOp::Disable) => 20,
                    _ => 21,
                };
                tx.trace[41] = e as u32;
                tx.trace[8] = self.report[17].min(u32::from(u16::MAX));
                tx.trace[9] = self.report[18].min(u32::from(u16::MAX));
                return Finish::Retire(e);
            }
            if matches!(op, Engine(EngineOp::Enable)) {
                probe = status(self.port.ce_run(tx.trace[15], tx.jobs, tx.depth));
            } else if matches!(op, Engine(EngineOp::Disable))
                && let Err(e) = probe
            {
                tx.trace[0] = 21;
                tx.trace[41] = e as u32;
                return Finish::Retire(e);
            }
        }

        tx.trace[42] = 0;
        if tx.root[2] >= FIRST_DATA_MODE
            && let Err(e) = status(self.port.ce_restore())
        {
            tx.trace[0] = 22;
            tx.trace[41] = e as u32;
            return Finish::Reclaim(Err(e));
        }
        Finish::Reclaim(Ok(()))
    }

    #[inline(never)]
    pub(super) fn vm_cycle(
        &mut self,
        s: &mut Session,
        wire: &mut [u8],
        request: &mut [u8],
        saved: &mut [u8],
    ) -> Result<()> {
        let mut root = [0; 3];
        status(self.port.vm_root(&mut root))?;
        if root == [0; 3] {
            return Ok(());
        } // Step 5 does not request a VM.
        if root[2] > LAST_MODE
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
        // Select a single profile before reserving VRAM. All batches share
        // these pins and one SCHEDULE pair, including a partial final batch.
        // Width is in pages per lane. Only the allocation and mapping use
        // total pages. SCHEDULE and the CE submission keep the lane count.
        let (jobs, depth, width): (u32, u32, u32) = match root[2] {
            0..=9 => (0, 1, 1),
            10 | 11 => (1, 1, 1),
            12 => (2, 1, 1),
            13 => (16, 1, 1),
            14 => (1040, 1, 1),
            15 => (2, 2, 1),
            16 => (16, 8, 1),
            17 => (1040, 8, 1),
            18 => (1040, 7, 1),
            19 => (2, 2, 2),
            20 => (16, 4, 2),
            21 | 23 => (128, 4, 16),
            22 => (1040, 3, 16),
            24 => (4, 2, 2),
            25 => (16, 2, 2),
            26 => (1040, 2, 2),
            GR_MODE..=LAST_MODE => (0, 1, 1),
            _ => return Err(BAD),
        };
        let pages = depth.checked_mul(width).ok_or(BAD)?;
        let mut tx = Transaction {
            root,
            jobs,
            depth,
            wire,
            request,
            trace: [0; 61],
            gr: gr::State::default(),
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
        if root[2] >= GR_MODE {
            tx.gr.ce2_runlist = tx.trace[15];
            tx.trace[15] = tx.gr.runlist;
            if let Err(e) = self.vm_call(s, &mut tx, Gr) {
                tx.trace[0] = 30;
                tx.trace[12] = e as u32;
                self.port.vm_record(&tx.trace);
                return Err(e);
            }
        }
        // Pin before SET and hold the arena through channel teardown and
        // directory revocation. The region snapshot never aliases the GSP
        // session, which continues handling asynchronous messages.
        let result = if root[2] < 2 {
            self.resources(s, &mut tx, saved, None)
        } else {
            let regions = s.regions;
            let ranges = regions
                .get(..s.info.as_ref().ok_or(BAD)?.usable)
                .ok_or(BAD)?;
            let device = self.args[3].checked_add(1).ok_or(BAD)?;
            let epoch = self.args[10];
            let cutoff = self.args[6];
            let gr_size = if root[2] >= GR_MODE {
                Some((
                    crate::gr_context::bytes(tx.gr.sizes).ok_or(BAD)? + 261 * 4096,
                    crate::gr_context::mapped(tx.gr.sizes).ok_or(BAD)?,
                ))
            } else {
                None
            };
            let mut probe = |a, b, data| {
                if let Some((bytes, mapped)) = gr_size {
                    let Some(pa) = data else {
                        return Finish::Retire(BAD);
                    };
                    tx.gr.pa = pa;
                    tx.gr.pd = pa + bytes - 261 * 4096;
                    if let Err(e) = status(self.port.gr_prepare(pa, bytes, &tx.gr.sizes, mapped)) {
                        tx.trace[0] = 44;
                        return Finish::Retire(e);
                    }
                } else if let Some(pa) = data
                    && let Err(e) = status(self.port.ce_data(pa, pages))
                {
                    return Finish::Reclaim(Err(e));
                }
                let rc = self.resources(s, &mut tx, saved, Some([a, b]));
                // A missing ACK for SET or UNSET is not permission to
                // recycle backing, even if the transfer itself succeeded.
                if tx.trace[42] != 0
                    || (tx.trace[1] & 16 != 0 && !tx.set_denied && tx.trace[2] & 32 == 0)
                {
                    Finish::Retire(rc.err().unwrap_or(BAD))
                } else {
                    Finish::Reclaim(rc)
                }
            };
            let placement = if let Some((bytes, _)) = gr_size {
                crate::ce_vram::with_gr(device, epoch, cutoff, ranges, bytes, |a, b, c| {
                    probe(a, b, Some(c))
                })
            } else if root[2] >= FIRST_DATA_MODE {
                crate::ce_vram::with_data(device, epoch, epoch, cutoff, ranges, pages, |a, b, c| {
                    probe(a, b, Some(c))
                })
            } else {
                crate::ce_vram::with_lease(device, epoch, epoch, cutoff, ranges, |a, b| {
                    probe(a, b, None)
                })
            };
            match placement {
                Ok(words) => {
                    tx.trace[21..25].copy_from_slice(&words);
                    Ok(())
                }
                Err(e) => {
                    if tx.trace[0] == 0 {
                        tx.trace[0] = 13;
                    }
                    tx.trace[12] = e as u32;
                    tx.trace[20] = e as u32;
                    Err(e)
                }
            }
        };
        self.port.vm_record(&tx.trace);
        if root[2] >= GR_MODE && result.is_ok() {
            status(self.port.gr_restore())?;
        }
        result
    }

    #[inline(never)]
    fn resources(
        &mut self,
        s: &mut Session,
        tx: &mut Transaction<'_>,
        saved: &mut [u8],
        pages: Option<[u64; 2]>,
    ) -> Result<()> {
        let root = tx.root;
        let mut result = Ok(());
        for op in CREATE {
            let check = if op == Set {
                self.check_root(tx)
            } else {
                Ok(())
            };
            if let Err(e) = check.and_then(|_| self.vm_call(s, tx, Resource(op))) {
                self.failure(&mut tx.trace, op, e);
                result = Err(e);
                break;
            }
        }

        if root[2] >= 1 && result.is_ok() {
            let epoch = self.args[10];
            let placement = (|| {
                if root[2] == 1 {
                    let device = self.args[3].checked_add(1).ok_or(BAD)?;
                    let ranges = s
                        .regions
                        .get(..s.info.as_ref().ok_or(BAD)?.usable)
                        .ok_or(BAD)?;
                    let counts =
                        crate::ce_vram::reserve(device, epoch, epoch, self.args[6], ranges)?;
                    tx.trace[21..25].copy_from_slice(&counts);
                    return Ok(());
                }
                if s.pending.is_some()
                    || s.host.fault.is_some()
                    || tx.trace[2] != 0x1f
                    || tx.trace[18] != 56
                {
                    return Err(BAD);
                }
                let pages = pages.ok_or(BAD)?;
                use super::pramin::Target;
                let target = match root[2] {
                    2 => Target::Read,
                    3 => Target::Patterns,
                    4..=LAST_MODE => Target::Context {
                        root: root[0],
                        methods: tx.trace[16],
                    },
                    _ => return Err(BAD),
                };
                let mut report = [0; 12];
                let rc = super::pramin::probe(
                    self,
                    |bus| {
                        if root[2] >= 5 {
                            bus.channel_cycle(s, tx, pages)
                        } else {
                            Finish::Reclaim(Ok(()))
                        }
                    },
                    pages,
                    target,
                    epoch,
                    saved,
                    &mut report,
                );
                if let Err(e) = rc {
                    report[7] = e as u32;
                }
                tx.trace[25..37].copy_from_slice(&report);
                rc
            })();
            if let Err(e) = placement {
                if tx.trace[0] == 0 {
                    tx.trace[0] = 13;
                }
                tx.trace[12] = e as u32;
                tx.trace[20] = e as u32;
                result = Err(e);
            }
        }

        // Unwind only confirmed resources. If SET's response is malformed,
        // retain the directory through global quiescence rather than free a
        // possibly bound VA space. A failed UNSET also blocks parent FREE.
        let uncertain = tx.trace[1] & 16 != 0 && tx.trace[2] & 16 == 0 && !tx.set_denied;
        if !uncertain && tx.trace[42] == 0 && s.host.fault.is_none() && s.pending.is_none() {
            for op in RELEASE {
                if tx.trace[2] & (1 << (9 - op as u32)) == 0 {
                    continue;
                }
                if let Err(e) = self.vm_call(s, tx, Resource(op)) {
                    self.failure(&mut tx.trace, op, e);
                    result = result.and(Err(e));
                    break;
                }
                if op == Unset
                    && let Err(e) = self.check_root(tx)
                {
                    self.failure(&mut tx.trace, op, e);
                    result = result.and(Err(e));
                }
            }
        }
        result
    }
}