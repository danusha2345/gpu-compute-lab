// SPDX-License-Identifier: GPL-2.0-only
//! R535 GR0. Private fixed profile: discovery, golden channel, client channel.
//! See Linux v7.3 nvkm/subdev/gsp/rm/r535/{fifo,gr,engine}.c and nvrm/gr.h.
use super::*;
use crate::{
    ce_channel::{self, CLIENT, HANDLE},
    gr_context,
};

const SPLIT: u32 = 0x90f1_0001;
const SUB: u32 = 0x5d1d_0000;
const GOLD: u32 = 0x9700_0000;
const COMPUTE: u32 = 0x0001_c7c0;
const INFO: u32 = 0x2080_0a32;
const PROMOTE: u32 = 0x2080_012b;

#[derive(Default)]
pub(super) struct State {
    pub(super) sizes: [u32; 8],
    pub(super) runlist: u32,
    pub(super) ce_index: Option<u32>,
    pub(super) ce_ready: bool,
    pub(super) ce2_ready: bool,
    pub(super) ce2_stage: u32,
    pub(super) ce2_runlist: u32,
    pub(super) ce2_cid: u32,
    pub(super) ce2_db: u32,
    pub(super) nvdec_found: bool,
    pub(super) nvdec_inst: u32,
    pub(super) nvdec_runlist: u32,
    pub(super) nvdec_ready: bool,
    pub(super) nvdec_stage: u32,
    pub(super) nvdec_db: u32,
    pub(super) nvenc_found: bool,
    pub(super) nvenc_inst: u32,
    pub(super) nvenc_runlist: u32,
    pub(super) nvenc_ready: bool,
    pub(super) nvenc_stage: u32,
    pub(super) nvenc_db: u32,
    pub(super) pa: u64,
    pub(super) pd: u64,
    pub(super) pages: [u64; 2],
    pub(super) method: u64,
    pub(super) next: u32,
}

// The ephemeral managed VASpace precedes the golden channel. Its
// private PDB covers the server's 4 GiB aperture and the GR context
// window only. There is no mapping to the application's push buffer.
const ORDER: [u32; 16] = [14, 15, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13];
impl State {
    pub(super) fn advance(&mut self) {
        self.next = match self.next {
            0 => 14,
            15 => 1,
            5 => 16,
            16 => 6,
            x => x + 1,
        };
    }
}

/// # Safety
/// Caller owns 261 pages of aligned RAM distinct from the sizes array.
/// Copy them into the pinned tail of VRAM before creating the VASpace.
/// Every level of the temporary address space is local to this GPU.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_pdb(
    out: *mut u64,
    len: usize,
    pd: u64,
    pa: u64,
    sizes: *const u32,
) -> i32 {
    use crate::nv_mmu::{Aperture::Vram, pde};
    if out.is_null()
        || !out.is_aligned()
        || !(1 << 20..=(1 << 37) - 261 * 4096).contains(&pd)
        || sizes.is_null()
        || !sizes.is_aligned()
        || len != 261 * 4096
        || out.addr().checked_add(len).is_none()
        || sizes.addr().checked_add(32).is_none()
        || (out.addr() < sizes.addr() + 32 && sizes.addr() < out.addr() + len)
        || !(pd | pa).is_multiple_of(4096)
    {
        return -22;
    }
    let Some(a) = pde(pd + 4096, Vram) else {
        return -22;
    };
    let Some(b) = pde(pd + 8192, Vram) else {
        return -22;
    };
    let Some(c) = pde(pd + 12288, Vram) else {
        return -22;
    };
    let Some(d) = pde(pd + 4 * 4096, Vram) else {
        return -22;
    };
    let raw = unsafe { sizes.cast::<[u32; 8]>().read() };
    let tables = unsafe { core::slice::from_raw_parts_mut(out.add(2048), 257 * 512) };
    if gr_context::golden(raw, pa, pd, tables).is_none() {
        return -22;
    }
    let words = unsafe { &mut *out.cast::<[u64; 2048]>() };
    words.fill(0);
    words[0] = a.to_le();
    words[512] = b.to_le();
    words[514] = c.to_le();
    words[3 * 512 + 3] = d.to_le();
    0
}

fn head(out: &mut [u8], words: &[u32]) -> Option<()> {
    for (dst, word) in out
        .get_mut(..size_of_val(words))?
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(words)
    {
        *dst = word.to_le_bytes();
    }
    Some(())
}

fn alloc(out: &mut [u8], handle: u32, class: u32) -> Option<(u32, usize)> {
    head(out, &[CLIENT, HANDLE, handle, class, 0, 0, 0, 0])?;
    Some((103, 32))
}
fn free(out: &mut [u8], handle: u32) -> Option<(u32, usize)> {
    head(out, &[CLIENT, 0, handle, 0])?;
    Some((10, 16))
}

// Phase 0 uses the firmware's internal subdevice. Phase 1 starts only
// after the private root and both the VRAM and method leases are live.
#[inline(never)]
pub(super) fn encode(
    st: &State,
    seq: u32,
    handles: [u32; 3],
    methods: u32,
    out: &mut [u8],
) -> Option<(u32, usize)> {
    let n = st.next;
    if n == 0 {
        if seq != 5 || handles[0] == 0 || handles[2] == 0 || handles[0] == handles[2] {
            return None;
        }
        head(out, &[handles[0], handles[2], INFO, 0, 1600, 0])?;
        out.get_mut(24..1624)?.fill(0);
        return Some((76, 1624));
    }
    let idx = ORDER.iter().position(|&x| x == n)?;
    if seq < 11 + idx as u32 || st.pa == 0 || st.method == 0 {
        return None;
    }
    match n {
        14 => {
            head(
                out,
                &[CLIENT, ce_channel::DEVICE, SPLIT, 0x90f1, 0, 48, 0, 0],
            )?;
            out.get_mut(32..80)?.fill(0); // GPU_NEW, managed by RM
            Some((103, 80))
        }
        15 => {
            // R535 vmm.c copies the 512 MiB server range at 4 GiB.
            if !(1 << 20..=(1 << 37) - 261 * 4096).contains(&st.pd) || !st.pd.is_multiple_of(4096) {
                return None;
            }
            head(out, &[CLIENT, SPLIT, 0x90f1_0106, 0, 184, 0])?;
            let p = out.get_mut(24..208)?;
            p.fill(0);
            head(p, &[0, 0, 1 << 29, 0, 0, 1, 0x1fff_ffff, 1, 3])?;
            for (i, shift) in [47, 38, 29].iter().enumerate() {
                let pa = st.pd + (i as u64) * 4096;
                head(
                    p.get_mut(40 + i * 24..)?,
                    &[
                        pa as u32,
                        (pa >> 32) as u32,
                        if i == 0 { 32 } else { 4096 },
                        0,
                        1,
                        *shift,
                    ],
                )?;
            }
            Some((76, 208))
        }
        16 => free(out, SPLIT),
        1 | 6 => {
            let r = ce_channel::encode(false, st.pages, st.method, methods, 0, out)?;
            let p = out.get_mut(32..392)?;
            head(p.get_mut(128..)?, &[1])?; // GR0, runq 0, fixed CHID 0
            if n == 1 {
                // No FIFO or PUT on this temporary privileged channel.
                head(p.get_mut(8..)?, &[0, 0, 512, (1 << 21) | (1 << 5)])?;
                head(p.get_mut(28..)?, &[SPLIT])?;
                head(p.get_mut(244..)?, &[0x15])?; // ADMIN, both notifiers NONE
            }
            Some(r)
        }
        2 | 8 => {
            head(out, &[CLIENT, SUB, PROMOTE, 0, 560, 0])?;
            gr_context::promote(st.sizes, st.pa, n == 2, out.get_mut(24..584)?)?;
            Some((76, 584))
        }
        3 => alloc(out, GOLD, 0xc797),
        4 => free(out, GOLD),
        5 | 13 => free(out, HANDLE),
        7 => {
            head(out, &[CLIENT, HANDLE, 0xa06f_0104, 0, 4, 0, 1])?;
            Some((76, 28))
        }
        9 => alloc(out, COMPUTE, 0xc7c0),
        10 | 11 => ce_bind::encode(
            if n == 10 {
                EngineOp::Enable
            } else {
                EngineOp::Disable
            },
            0,
            out,
        ),
        12 => free(out, COMPUTE),
        _ => None,
    }
}

// Permit just the documented C56F output words. All other replies must
// echo our pending object, complete parameters and original byte count.
pub(super) fn reply(st: &mut State, req: &[u8], data: &[u8]) -> Option<u32> {
    let n = st.next;
    let channel = matches!(n, 1 | 6);
    let status = if channel || matches!(n, 3 | 9 | 14) {
        16
    } else {
        12
    };
    if matches!(n, 4 | 5 | 12 | 13 | 16) && data.is_empty() {
        return Some(0);
    }
    if data.len() != req.len() && !((channel || n == 14) && data.len() == 32) {
        return None;
    }
    let code = u32::from_le_bytes(*data.get(status..)?.first_chunk()?);
    if data.iter().zip(req).enumerate().any(|(i, (a, b))| {
        a != b
            && !(status..status + 4).contains(&i)
            && !(channel && matches!(i,164..=167|272..=275))
            // RM returns VASpace geometry in the allocation parameter
            // block. Only the exact RM header is authoritative for FREE.
            && !(n == 14 && i >= 32)
            && !(n == 0 && i >= 24)
    }) {
        return None;
    }
    if code == 0 && n == 0 {
        st.sizes = gr_context::sizes(data.get(24..)?)?;
    }
    Some(code)
}

impl<P: Port> Bus<'_, P> {
    #[inline(never)]
    pub(super) fn gr_cycle(
        &mut self,
        s: &mut Session,
        tx: &mut Transaction<'_>,
        pages: [u64; 2],
        method: u64,
    ) -> Finish {
        tx.gr.pages = pages;
        tx.gr.method = method;
        let last = match tx.root[2] {
            27 => 0,
            28 => 8,
            29..=LAST_MODE => 16,
            _ => return Finish::Retire(BAD),
        };
        let mut run_result = Ok(());
        for &n in ORDER.iter().take(last) {
            if n != tx.gr.next || (tx.trace[2] & 0x1f) != 0x1f {
                return Finish::Retire(BAD);
            }
            if let Err(e) = self.vm_call(s, tx, Gr) {
                tx.trace[0] = 30 + n;
                tx.trace[41] = e as u32;
                return Finish::Retire(e);
            }
            if n == 16 || n == 13 {
                let rc = self
                    .port
                    .gr_event(if n == 16 { 5 } else { 13 }, tx.trace[15]);
                if rc != 0 {
                    tx.trace[0] = 50 + n;
                    return Finish::Retire(rc);
                }
            }
            if n == 9
                && let Some(ce_idx) = tx.gr.ce_index
                && self
                    .vm_call(
                        s,
                        tx,
                        GrCe {
                            free: false,
                            index: ce_idx,
                        },
                    )
                    .is_ok()
            {
                tx.gr.ce_ready = true;
                let _ = self.port.gr_event(17, ce_idx);
            }
            if n == 10 {
                let _ = self.vm_call(s, tx, Resource(PowerAc));
                let _ = self.vm_call(s, tx, Resource(Boost));
                let _ = self.port.gr_event(18, tx.trace[43]);
                let _ = self.port.gr_event(19, tx.trace[44]);
                // Bring up dedicated 2nd hardware Async Copy Engine (LCE) on its own non-GR runlist!
                if tx.trace[13] > 0 && tx.trace[14] < 10 && tx.gr.ce2_runlist != tx.gr.runlist {
                    let mut ok = true;
                    for op in 0u32..4u32 {
                        match self.vm_call(s, tx, Ce2(op)) {
                            Ok(()) => tx.gr.ce2_stage = op + 1,
                            Err(e) => {
                                ok = false;
                                let _ = self.port.gr_event(21, 0x8000_0000 | (op << 24) | ((tx.trace[45] & 0xffff) << 8) | ((e.wrapping_neg() as u32) & 0xff));
                                break;
                            }
                        }
                    }
                    if ok {
                        match self.vm_call(s, tx, Ce2(7)) {
                            Ok(()) => { let _ = self.port.gr_event(22, tx.gr.ce2_db | 0x4000_0000); }
                            Err(e) => { let _ = self.port.gr_event(22, 0xE000_0000 | ((tx.trace[45] & 0xffff) << 8) | ((e.wrapping_neg() as u32) & 0xff)); }
                        }
                        tx.gr.ce2_ready = true;
                        let _ = self.port.gr_event(20, (tx.gr.ce2_runlist & 0xff) | ((tx.trace[14] & 0xff) << 8) | ((tx.gr.ce2_cid & 0xffff) << 16));
                    } else {
                        if tx.gr.ce2_stage >= 3 { let _ = self.vm_call(s, tx, Ce2(5)); }
                        if tx.gr.ce2_stage >= 1 { let _ = self.vm_call(s, tx, Ce2(6)); }
                        tx.gr.ce2_stage = 0;
                    }
                } else {
                    let _ = self.port.gr_event(21, 0xF000_0000 | ((tx.trace[13] & 0xff) << 16) | ((tx.trace[14] & 0xff) << 8) | (tx.gr.ce2_runlist & 0xff));
                }
                                // Bring up hardware NVDEC (0xc7b0) and NVENC (0xc7b7) channels dynamically if present in 0x2080_1112!
                for enc in [false, true] {
                    let (found, inst, rl) = if enc {
                        (tx.gr.nvenc_found, tx.gr.nvenc_inst, tx.gr.nvenc_runlist)
                    } else {
                        (tx.gr.nvdec_found, tx.gr.nvdec_inst, tx.gr.nvdec_runlist)
                    };
                    let ev_info = if enc { 25u32 } else { 23u32 };
                    let ev_db   = if enc { 26u32 } else { 24u32 };
                    if !found {
                        let _ = self.port.gr_event(ev_db, 0xF000_0000);
                        continue;
                    }
                    let mut mok = true;
                    let mut mstage = 0u32;
                    for op in 0u32..4u32 {
                        match self.vm_call(s, tx, Media { enc, step: op }) {
                            Ok(()) => mstage = op + 1,
                            Err(e) => {
                                mok = false;
                                let _ = self.port.gr_event(ev_db, 0x8000_0000 | (op << 24) | ((tx.trace[45] & 0xffff) << 8) | ((e.wrapping_neg() as u32) & 0xff));
                                break;
                            }
                        }
                    }
                    if mok {
                        match self.vm_call(s, tx, Media { enc, step: 7 }) {
                            Ok(()) => {
                                let db = if enc { tx.gr.nvenc_db } else { tx.gr.nvdec_db };
                                let _ = self.port.gr_event(ev_db, db | 0x4000_0000);
                            }
                            Err(e) => {
                                let _ = self.port.gr_event(ev_db, 0xE000_0000 | ((tx.trace[45] & 0xffff) << 8) | ((e.wrapping_neg() as u32) & 0xff));
                            }
                        }
                        if enc { tx.gr.nvenc_ready = true; tx.gr.nvenc_stage = mstage; }
                        else   { tx.gr.nvdec_ready = true; tx.gr.nvdec_stage = mstage; }
                        let cls = if enc { 0xc7b7u32 } else { 0xc7b0u32 };
                        let _ = self.port.gr_event(ev_info, (rl & 0xff) | ((inst & 0xff) << 8) | (cls << 16));
                    } else {
                        if mstage >= 3 { let _ = self.vm_call(s, tx, Media { enc, step: 5 }); }
                        if mstage >= 1 { let _ = self.vm_call(s, tx, Media { enc, step: 6 }); }
                    }
                }
                run_result = status(self.port.gr_event(n, tx.trace[15]));
                if run_result.is_ok() {
                    loop {
                        let mut evs = [(0u32, 0u32, 0u32); 24];
                        let mut en = 0usize;
                        let _ = s.drain_events(self, tx.wire, |fn_id, ch, xid| {
                            if en < evs.len() {
                                evs[en] = (fn_id, ch, xid);
                                en += 1;
                            }
                        });
                        for &(fn_id, ch, xid) in evs.iter().take(en) {
                            if (0xF000..=0xF005).contains(&fn_id) {
                                let base = 30u32 + (fn_id - 0xF000) * 2u32;
                                let _ = self.port.gr_event(base, ch);
                                let _ = self.port.gr_event(base + 1, xid);
                            } else {
                                let _ = self.port.gr_event(27, fn_id);
                                if fn_id == 0x1004 {
                                    let _ = self.port.gr_event(28, ((ch & 0xffff) << 16) | (xid & 0xffff));
                                } else {
                                    let _ = self.port.gr_event(42, fn_id);
                                }
                            }
                        }
                        {
                            let mut rm_cmd = 0u32;
                            let mut rm_ptr: *mut u8 = core::ptr::null_mut();
                            let mut rm_len = 0u32;
                            while self.port.rm_take(&mut rm_cmd, &mut rm_ptr, &mut rm_len) != 0 {
                                let (rc, nv_st, out_len) = self.rm_control_live(s, tx.wire, rm_cmd, rm_ptr, rm_len as usize);
                                self.port.rm_done(rc, nv_st, out_len);
                                if s.host.fault.is_some() {
                                    break;
                                }
                            }
                            if s.host.fault.is_some() {
                                break;
                            }
                        }
                        if self.port.gr_event(29, 0) != 2 {
                            break;
                        }
                    }
                }
            }
            if n == 11 {
                                if tx.gr.nvenc_ready {
                    let _ = self.vm_call(s, tx, Media { enc: true, step: 4 });
                    let _ = self.vm_call(s, tx, Media { enc: true, step: 5 });
                    let _ = self.vm_call(s, tx, Media { enc: true, step: 6 });
                    tx.gr.nvenc_ready = false;
                    tx.gr.nvenc_stage = 0;
                }
                if tx.gr.nvdec_ready {
                    let _ = self.vm_call(s, tx, Media { enc: false, step: 4 });
                    let _ = self.vm_call(s, tx, Media { enc: false, step: 5 });
                    let _ = self.vm_call(s, tx, Media { enc: false, step: 6 });
                    tx.gr.nvdec_ready = false;
                    tx.gr.nvdec_stage = 0;
                }
                if tx.gr.ce2_ready {
                    let _ = self.vm_call(s, tx, Ce2(4));
                    let _ = self.vm_call(s, tx, Ce2(5));
                    let _ = self.vm_call(s, tx, Ce2(6));
                    tx.gr.ce2_ready = false;
                    tx.gr.ce2_stage = 0;
                }
                if let Err(e) = run_result {
                    // A failed observation is never a release fence. Hold all
                    // mappings for global shutdown even after SCHEDULE(false).
                    tx.trace[0] = 60;
                    tx.trace[41] = e as u32;
                    return Finish::Retire(e);
                }
                if tx.gr.ce_ready
                    && let Some(ce_idx) = tx.gr.ce_index
                {
                    let _ = self.vm_call(
                        s,
                        tx,
                        GrCe {
                            free: true,
                            index: ce_idx,
                        },
                    );
                    tx.gr.ce_ready = false;
                }
            }
        }
        tx.trace[42] = 0;
        Finish::Reclaim(Ok(()))
    }

    #[inline(never)]
    fn rm_control_live(
        &mut self,
        s: &mut Session,
        wire: &mut [u8],
        cmd: u32,
        buf_ptr: *mut u8,
        param_len: usize,
    ) -> (i32, u32, u32) {
        use super::super::{READ, WRITE, Transport};
        const MAX_RM_PARAMS: usize = 90_112;
        if buf_ptr.is_null() || param_len > MAX_RM_PARAMS {
            return (-22, 0, 0);
        }
        if s.pending.is_none() && s.host.fault.is_none() {
            s.drain_events(self, wire, |_, _, _| {});
        }
        if s.pending.is_some() || s.host.fault.is_some() {
            return (-16, 0, 0);
        }
        if !startup::geometry(self, CMD) || !startup::geometry(self, MSG) {
            return (BAD, 0, 0);
        }
        let total = 24 + param_len;
        // SAFETY: C owns RmReqBuf exclusively while RmPending is active.
        let req = unsafe { core::slice::from_raw_parts_mut(buf_ptr, total) };
        let hdr: [u32; 6] = [
            rm_wire::CLIENT,
            rm_wire::SUBDEVICE,
            cmd,
            0,
            param_len as u32,
            0,
        ];
        let Some(req_hdr) = req.get_mut(..24) else {
            return (-22, 0, 0);
        };
        for (dst, w) in req_hdr.as_chunks_mut::<4>().0.iter_mut().zip(hdr) {
            *dst = w.to_le_bytes();
        }
        let end = match self.deadline(4_000_000) {
            Ok(t) => t,
            Err(e) => return (e, 0, 0),
        };
        let now = match self.check(end) {
            Ok(t) => t,
            Err(e) => return (e, 0, 0),
        };
        use super::super::packet;
        self.report[0] = 11;
        let max_chunk = packet::MAX_SINGLE_PAYLOAD;
        if total <= max_chunk {
            let seq = s.host.tx_seq;
            let tp = (packet::HEADER + total).div_ceil(PAGE);
            self.request = Some((seq, 76, total, s.host.head, 0, tp));
            if let Err(e) = s.call(self, wire, 76, req, now, end) {
                self.request = None;
                return (e, 0, 0);
            }
        } else {
            // Split oversized RPC per Nouveau r535_gsp_rpc_push:
            // frame 0 carries func=76, subsequent frames carry CONTINUATION_RECORD (71).
            let mut sent = 0usize;
            while sent < total {
                let is_first = sent == 0;
                let func = if is_first { 76u32 } else { packet::CONTINUATION };
                let chunk = (total - sent).min(max_chunk);
                let now = match self.check(end) {
                    Ok(t) => t,
                    Err(e) => return (e, 0, 0),
                };
                if !startup::geometry(self, CMD) || !startup::geometry(self, MSG) {
                    return (BAD, 0, 0);
                }
                let seq = s.host.tx_seq;
                let tp = (packet::HEADER + chunk).div_ceil(PAGE);
                self.request = Some((seq, func, chunk, s.host.head, 0, tp));
                let Some(part) = req.get(sent..sent + chunk) else {
                    self.request = None;
                    return (BAD, self.report[17], 0);
                };
                match s.call_no_wait(self, wire, func, part, now, end) {
                    Ok(()) => { sent += chunk; }
                    Err(AGAIN) => {
                        self.request = None;
                        self.port.wait(25);
                    }
                    Err(e) => {
                        self.request = None;
                        let dq = (self.load(CMD + READ) & 0xFF)
                            | ((self.load(CMD + WRITE) & 0xFF) << 8)
                            | ((self.load(MSG + READ) & 0xFF) << 16)
                            | ((self.load(MSG + WRITE) & 0xFF) << 24);
                        return (e, self.report[17], dq);
                    }
                }
            }
            s.expect_reply(76, end);
        }
        let mut nv_st = 0u32;
        let mut copied = 0usize;
        let mut waiting_fn = 76u32;
        loop {
            let now = match self.check(end) {
                Ok(t) => t,
                Err(e) => {
                    let dq = (self.load(CMD + READ) & 0xFF)
                        | ((self.load(CMD + WRITE) & 0xFF) << 8)
                        | ((self.load(MSG + READ) & 0xFF) << 16)
                        | ((self.load(MSG + WRITE) & 0xFF) << 24);
                    return (e, self.report[17], dq);
                }
            };
            if !startup::geometry(self, CMD) || !startup::geometry(self, MSG) {
                return (BAD, self.report[17], 0);
            }
            match s.poll(self, wire, now) {
                Ok(p) if p.function == waiting_fn => {
                    let plen = p.payload.len();
                    if waiting_fn == 76 {
                        nv_st = match p.payload.get(12..16).and_then(|b| b.first_chunk::<4>()) {
                            Some(c) => u32::from_le_bytes(*c),
                            None => p.result,
                        };
                        if plen > 24 && param_len > 0 {
                            let n = (plen - 24).min(param_len);
                            if let (Some(dst), Some(src)) = (
                                req.get_mut(24..24 + n),
                                p.payload.get(24..24 + n),
                            ) {
                                dst.copy_from_slice(src);
                                copied = n;
                            }
                        }
                        if plen == max_chunk && copied < param_len {
                            waiting_fn = packet::CONTINUATION;
                            s.expect_reply(waiting_fn, end);
                            continue;
                        }
                    } else {
                        if plen > 0 && copied < param_len {
                            let n = plen.min(param_len - copied);
                            if let (Some(dst), Some(src)) = (
                                req.get_mut(24 + copied..24 + copied + n),
                                p.payload.get(..n),
                            ) {
                                dst.copy_from_slice(src);
                                copied += n;
                            }
                        }
                        if plen == max_chunk && copied < param_len {
                            s.expect_reply(packet::CONTINUATION, end);
                            continue;
                        }
                    }
                    return (0, nv_st, copied as u32);
                }
                Ok(_) => {}
                Err(AGAIN) => self.port.wait(25),
                Err(e) => {
                    let dq = (self.load(CMD + READ) & 0xFF)
                        | ((self.load(CMD + WRITE) & 0xFF) << 8)
                        | ((self.load(MSG + READ) & 0xFF) << 16)
                        | ((self.load(MSG + WRITE) & 0xFF) << 24);
                    return (e, self.report[17], dq);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn golden_walk_is_local_and_leaves_the_server_slot_empty() {
        let sizes = [
            1398272, 20480, 12288, 131072, 8720896, 524288, 65536, 524288,
        ];
        let mut words = vec![u64::MAX; 261 * 512];
        let pd = 0x100000 + gr_context::bytes(sizes).unwrap();
        let mut build =
            |len, p| unsafe { gcl_gr_pdb(words.as_mut_ptr(), len, p, 0x100000, sizes.as_ptr()) };
        assert_eq!(build(261 * 4096 - 8, pd), -22);
        assert_eq!(build(261 * 4096, pd + 4096), -22);
        assert_eq!(build(261 * 4096, pd), 0);
        use crate::nv_mmu::{Aperture::Vram, decode_pde};
        for (i, page) in [(0, 1), (512, 2), (514, 3), (1539, 4), (2049, 5)] {
            assert_eq!(decode_pde(words[i]), Some((pd + 4096 * page, Vram)));
        }
        assert!(words[1024..1536].iter().all(|&x| x == 0));
        assert!(
            words[2048..2560]
                .iter()
                .filter(|&&w| w != 0)
                .all(|&w| matches!(decode_pde(w), Some((_, Vram))))
        );
        assert_eq!(words[2560..].iter().filter(|&&w| w != 0).count(), 3387);
    }

    #[test]
    fn golden_and_compute_are_distinct() {
        let mut st = State {
            pa: 0x1000000,
            pd: 0x2000000,
            pages: [0x100000, 0x101000],
            method: 0x1000,
            next: 1,
            ..Default::default()
        };
        let mut req = [0; 1624];
        for (i, &n) in ORDER.iter().enumerate() {
            if n == 2 || n == 8 {
                continue;
            }
            let seq = 11 + i as u32;
            st.next = n;
            assert!(encode(&st, seq - 1, [1, 2, 3], 20480, &mut req).is_none());
            let (_, len) = encode(&st, seq, [1, 2, 3], 20480, &mut req).unwrap();
            let a = &req[..len];
            assert_eq!(reply(&mut st, a, a), Some(0));
            let mut r = a.to_vec();
            r[0] ^= 1;
            assert_eq!(reply(&mut st, a, &r), None);
            if n == 1 || n == 6 {
                assert_eq!(a[160], 1);
                assert_eq!(a[52], if n == 1 { 32 } else { 64 });
                assert_eq!(a[276], if n == 1 { 21 } else { 20 });
                assert_eq!(a[41], if n == 1 { 0 } else { 16 });
            }
        }
    }
}
