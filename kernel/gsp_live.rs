// SPDX-License-Identifier: GPL-2.0-only
//! One bounded, synchronous R535.113.01 cold boot, discovery and shutdown.
//! Linux v7.3 nvkm/subdev/gsp/rm/r535/{rpc,gsp}.c. DMA addresses are never
//! obtained from RPCs. The PCI owner supplies coherent storage and controls
//! SEC2, bus mastering, FLR, IRQ isolation and the lifetime of every mapping.
use super::{
    AGAIN, BAD, BootEvent, CMD, IO, MSG, PAGE, READ, Result, SLOTS, Session, TIMEOUT, Transport,
    WRITE,
    cold::{Platform, PreparedPrefix},
    info, libos, packet, page_at,
    startup::{self, Loader, PreparedLoader},
    system::System,
};
use core::mem::{align_of, size_of};

#[path = "pramin.rs"]
mod pramin;
#[cfg(test)]
#[path = "gsp_live_tests.rs"]
mod tests;
#[path = "gsp_vm.rs"]
mod vm;

type Args = [u64; 11];
type Report = [u32; 24];
type Ranges = [[u64; 2]; info::MAX_REGIONS];
// Four CPU-only pages beyond the RPC frame/session/region export keep
// original VRAM bytes live even during nested ALLOC and FREE calls.
const WORK: usize = PAGE * 22;
const LAST_TX: usize = 61;
const _: () = assert!(SLOTS > LAST_TX + 1);
const REQUEST_BYTES: usize = 24 + 3212; // RM header + FIFO device table
const UNLOAD: u32 = 47;
const STALE: i32 = -116;
const INVALID: i32 = -22;
const _: () = assert!(
    packet::MAX_WIRE == PAGE * 16
        && size_of::<Session>() + REQUEST_BYTES <= PAGE
        && align_of::<Session>() <= 8
        && size_of::<Ranges>() <= PAGE
);

// ABI sync 0 = dma_rmb after sampling the device cursor, 1 = wmb before
// CMD put, 2 = mb then ring the fixed GSP +0xc00 doorbell, 3 = mb before
// returning a read slot. Sequencer operations use separate, gated callbacks.
pub(super) trait Port {
    fn snapshot(&self, out: &mut Args) -> i32;
    fn start(&mut self, lo: u32, hi: u32) -> i32;
    fn sync(&self, op: u32);
    fn now(&self) -> u64;
    fn wait(&self, us: u32);
    fn mailbox(&self) -> u32;
    fn vm_root(&self, out: &mut [u64; 3]) -> i32 {
        *out = [0; 3];
        0
    }
    fn vm_record(&self, _words: &vm::Trace) {}
    fn channel_ready(&mut self, _method: &mut u64) -> i32 {
        -95
    }
    // The full contiguous data extent, in pages across all active lanes.
    fn ce_data(&mut self, _vram: u64, _pages: u32) -> i32 {
        -95
    }
    fn gr_prepare(&mut self, _pa: u64, _len: u64, _sizes: &[u32; 8], _mapped: u32) -> i32 {
        -95
    }
    fn gr_event(&mut self, _phase: u32, _runlist: u32) -> i32 {
        -95
    }
    fn gr_restore(&mut self) -> i32 {
        -95
    }
    fn ce_restore(&mut self) -> i32 {
        -95
    }
    // One visit per scheduled channel, before STOP. Zero jobs checks idle.
    fn ce_run(&mut self, _runlist: u32, _jobs: u32, _depth: u32) -> i32 {
        -95
    }
    fn pramin_open(&mut self, _pages: [u64; 2], _write: bool, _methods: u32) -> i32 {
        -95
    }
    fn pramin_io(&mut self, _op: u32, _slot: u32, _data: Option<&mut [u8; PAGE]>) -> i32 {
        -95
    }
    fn core(&mut self, _op: u32) -> i32 {
        -95
    }
    fn reg(&mut self, _addr: u32) -> u32 {
        u32::MAX
    }
    fn put(&mut self, _addr: u32, _value: u32) -> i32 {
        -95
    }
    fn trace(&self, _index: u32, _op: u32, _addr: u32) {}
    fn rm_take(&mut self, _cmd: &mut u32, _buf: &mut *mut u8, _len: &mut u32) -> i32 {
        0
    }
    fn rm_done(&mut self, _rc: i32, _nv_status: u32, _out_len: u32) {}
}

struct Bus<'a, P> {
    port: P,
    args: &'a Args,
    report: &'a mut Report,
    base: *mut u8,
    started: bool,
    // Length of the current private, unacknowledged RX snapshot only.
    captured: usize,
    // At most one typed, one-page command may be staged at a time.
    request: Option<(u32, u32, usize, usize, usize, usize)>,
}

fn platform(a: &Args) -> Result<Platform> {
    Ok(Platform {
        system: System {
            bar0: a[0],
            bar1: a[1],
            bar3: a[2],
            bdf: u32::try_from(a[3]).map_err(|_| INVALID)?,
            max_user_va: a[4],
        },
        fb: a[5],
        first_reserved: a[6],
    })
}

fn status(rc: i32) -> Result<()> {
    match rc {
        0 => Ok(()),
        n if n < 0 => Err(n),
        _ => Err(IO),
    }
}

impl<P: Port> PreparedLoader for Bus<'_, P> {
    fn prepared(&self) -> Result<PreparedPrefix<'_>> {
        if self.started {
            return Err(-16);
        }
        Ok(PreparedPrefix {
            // SAFETY: sole owner with DMA stopped until launch() borrows
            // this bus mutably. No slice of the mapping survives that call.
            image: unsafe { core::slice::from_raw_parts(self.base, libos::BYTES) },
            dma: self.args[7],
            mask: self.args[8],
            platform: platform(self.args)?,
        })
    }
}

impl<P: Port> Loader for Bus<'_, P> {
    #[cfg(test)]
    fn record(&mut self, _: info::Info, _: crate::vram_lab::Report) {
        unreachable!()
    }

    fn platform(&self) -> Result<Platform> {
        if self.started {
            return Err(-16);
        }
        let mut current = [0; 11];
        status(self.port.snapshot(&mut current))?;
        if &current != self.args {
            return Err(STALE);
        }
        platform(&current)
    }

    fn launch(&mut self, lo: u32, hi: u32) -> Result<()> {
        if self.started || u64::from(lo) | (u64::from(hi) << 32) != self.args[9] {
            return Err(STALE);
        }
        self.report[0] = 2;
        self.report[1] = 1;
        self.started = true; // even a failed start requires PCI-side cleanup
        self.port.sync(1);
        status(self.port.start(lo, hi))
    }
}

impl<P: Port> Transport for Bus<'_, P> {
    fn firmware(&self) -> bool {
        true
    }
    fn owner(&self) -> usize {
        self.base.addr()
    }

    fn load(&self, off: usize) -> u32 {
        if !off.is_multiple_of(4)
            || (!(CMD..=CMD + READ).contains(&off) && !(MSG..=MSG + READ).contains(&off))
        {
            return u32::MAX;
        }
        // SAFETY: header ranges are fixed, naturally aligned and coherent.
        let word = unsafe { self.base.add(off).cast::<u32>().read_volatile() };
        if self.started && (off == MSG + WRITE || off == MSG + READ) {
            self.port.sync(0);
        }
        u32::from_le(word)
    }

    fn publish(&mut self, off: usize, value: u32) {
        if !self.started || (off != CMD + WRITE && off != CMD + READ) || value >= SLOTS as u32 {
            self.report[23] = 1;
            return;
        }
        let put = off == CMD + WRITE;
        self.port.sync(if put { 1 } else { 3 });
        // SAFETY: only the two host-owned DWORDs above can be changed.
        unsafe {
            self.base
                .add(off)
                .cast::<u32>()
                .write_volatile(value.to_le())
        };
        if put {
            self.port.sync(2);
        } else {
            self.captured = 0;
        }
    }

    fn page(&mut self, off: usize, data: &mut [u8; PAGE], write: bool) -> Result<()> {
        let q = if write { CMD } else { MSG };
        if !self.started
            || !off.is_multiple_of(PAGE)
            || !(q + PAGE..=q + SLOTS * PAGE).contains(&off)
        {
            return Err(BAD);
        }
        let words = data
            .as_chunks_mut::<4>()
            .0
            .first_chunk_mut::<1024>()
            .ok_or(BAD)?;
        if write {
            let (seq, function, len, start_head, page_idx, total_pages) = self.request.take().ok_or(BAD)?;
            let phase_ok = matches!(
                (self.report[0], function),
                (4, info::GET) | (6, UNLOAD) | (10 | 11, 10 | 71 | 76 | 103)
            );
            let hdr_ok = if page_idx == 0 {
                u32::from_le_bytes(words[9]) == seq
                    && u32::from_le_bytes(words[15]) == function
                    && u32::from_le_bytes(words[18]) == seq.wrapping_sub(2)
                    && u32::from_le_bytes(words[14]) as usize == packet::RPC_HEADER + len
            } else {
                true
            };
            if seq < 2
                || !phase_ok
                || !hdr_ok
                || off != page_at(CMD, start_head, page_idx)
                || self.load(CMD + WRITE) != start_head as u32
                || self.load(MSG + READ) >= SLOTS as u32
            {
                return Err(BAD);
            }
            if page_idx + 1 < total_pages {
                self.request = Some((seq, function, len, start_head, page_idx + 1, total_pages));
            }
            return self.write_request(off, words);
        }
        // SAFETY: the owner holds only the current host TX or acquired RX
        // slot. Volatile DWORDs avoid Rust references to device-owned pages.
        for (i, word) in words.iter_mut().enumerate() {
            unsafe {
                let ptr = self.base.add(off).cast::<u32>().add(i);
                *word = ptr.read_volatile().to_ne_bytes();
            }
        }
        if self.captured == 0 {
            self.captured = PAGE;
            // Retain only public wire header fields, even for an unknown RPC.
            let r = &mut self.report;
            r[17] = u32::from_le_bytes(words[15]);
            r[18] = u32::from_le_bytes(words[14]);
            r[19] = u32::from_le_bytes(words[16]);
            r[20] = u32::from_le_bytes(words[17]);
            r[21] = u32::from_le_bytes(words[9]);
            r[22] = u32::from_le_bytes(words[18]);
            r[23] = if packet::wire_len_for(data, true).is_none() {
                2
            } else {
                0
            };
        } else {
            self.captured += PAGE;
        }
        Ok(())
    }
}

// Failure-only diagnostics. Preserve the existing low-byte detail ABI.
// No pointer, payload, checksum, authentication field or register is exported.
#[cold]
#[inline(never)]
fn diagnose<P: Port>(bus: &mut Bus<'_, P>, wire: &[u8]) {
    let phase = bus.report[0];
    let mut bits = 0u32;
    if matches!(phase, 3..=7) {
        if !startup::geometry(bus, CMD) {
            bits |= 1 << 25;
        }
        if !startup::geometry(bus, MSG) {
            bits |= 1 << 26;
        }
        if bus.report[14] != bus.report[13] {
            bits |= 1 << 27;
        }
        if bus.report[13..17].iter().any(|&v| v >= SLOTS as u32) {
            bits |= 1 << 29;
        }
    }
    let r = &mut bus.report;
    if let Some(frame) = wire.get(..bus.captured).filter(|v| v.len() >= PAGE) {
        let w = |at: usize| {
            frame
                .get(at..)
                .and_then(|b| b.first_chunk::<4>())
                .map(|w| u32::from_le_bytes(*w))
                .unwrap_or(u32::MAX)
        };
        let len = (r[18] as usize)
            .checked_sub(packet::RPC_HEADER)
            .and_then(packet::encoded_len);
        if len.is_none() {
            bits |= 1 << 8;
        }
        if len != Some(w(40) as usize * PAGE) {
            bits |= 1 << 9;
        }
        if w(48) != 0x03000000 {
            bits |= 1 << 10;
        }
        if w(52) != u32::from_le_bytes(*b"VRPC") {
            bits |= 1 << 11;
        }
        if !matches!(r[20], 0 | u32::MAX) {
            bits |= 1 << 12;
        }
        if frame.iter().take(32).any(|&v| v != 0) {
            bits |= 1 << 13;
        }
        if w(44) != 0 || w(76) != 0 {
            bits |= 1 << 14;
        }
        if r[22] != u32::from(r[17] == UNLOAD && r[18] != packet::RPC_HEADER as u32) {
            bits |= 1 << 15;
        }
        if len == Some(frame.len())
            && frame
                .as_chunks::<4>()
                .0
                .iter()
                .fold(0u32, |a, b| a ^ u32::from_le_bytes(*b))
                != 0
        {
            bits |= 1 << 16;
        }
        if r[21] != r[12] {
            bits |= 1 << 17;
        }
        if r[19] != 0 {
            bits |= 1 << 18;
        }
        let expected = match phase {
            3 => super::INIT_DONE,
            5 => info::GET,
            7 => UNLOAD,
            _ => 0,
        };
        if r[17] != expected
            && !matches!(
                r[17],
                super::RUN_SEQUENCE | super::LINE_INTR | 0x100c | 0x100f | 0x101b
            )
        {
            bits |= 1 << 19;
        }
        if let Some(p) = packet::decode_for(frame, true) {
            match p.function {
                info::GET if p.payload.len() == info::BYTES => {
                    if let Ok(board) = platform(bus.args) {
                        bits |= info::failure_flags(p.payload, board.fb);
                    }
                }
                info::GET => bits |= 1 << 28,
                super::INIT_DONE if !startup::init_payload(p.payload, true) => bits |= 1 << 28,
                UNLOAD if !super::unload_ack(p.payload) => bits |= 1 << 28,
                _ => {}
            }
        }
    }
    // A corrupt frame can put arbitrary bits in header positions. Retain
    // small protocol identifiers, lengths and statuses, never raw wide data.
    for field in &mut r[13..23] {
        if *field > u16::MAX as u32 {
            *field = u32::MAX;
        }
    }
    r[23] |= bits;
}

impl<P: Port> Bus<'_, P> {
    fn write_request(&mut self, off: usize, words: &[[u8; 4]; 1024]) -> Result<()> {
        if !self.started
            || !(CMD + PAGE..=CMD + SLOTS * PAGE).contains(&off)
            || !off.is_multiple_of(PAGE)
        {
            return Err(BAD);
        }
        for (i, word) in words.iter().enumerate() {
            // SAFETY: only the checked, host-owned CMD slot above.
            unsafe {
                self.base
                    .add(off)
                    .cast::<u32>()
                    .add(i)
                    .write_volatile(u32::from_ne_bytes(*word));
            }
        }
        Ok(())
    }

    fn can_unload_rejected(&self, s: &Session, end: u64) -> bool {
        startup::geometry(self, CMD)
            && startup::geometry(self, MSG)
            && self.load(CMD + WRITE) == 3
            && self.load(MSG + READ) == 3
            && self.load(CMD + READ) as usize == s.host.tail
            && self.load(MSG + WRITE) as usize == s.host.seen_head
            && self.port.now() < end
    }

    // The failed frame remains unretired. Never reset the fault, poll for
    // another event or grant access to any returned memory. Preserve the
    // pre-unload diagnostic snapshot and set only the sent bit on success.
    #[cold]
    #[inline(never)]
    fn unload_rejected(&mut self, s: &Session, wire: &mut [u8]) {
        let Some((info::GET, end)) = s.pending else {
            return;
        };
        if !self.started
            || !s.ready
            || !s.rejected_config
            || s.info.is_some()
            || s.check_owner(self).is_err()
            || s.host.fault != Some(BAD)
            || s.host.head != 3
            || s.host.tx_seq != 3
            || s.host.seen_tail != 2
            || self.report[0] != 5
            || self.report[2] != 1
            || self.report[3] != 0
            || self.report[4] != 0
            || self.report[5] != 0
            || self.captured == 0
            || self.captured > packet::MAX_WIRE
            || super::distance(s.host.tail, s.host.seen_head) * PAGE != self.captured
        {
            return;
        }
        let Some(reply) = wire
            .get(..self.captured)
            .and_then(|b| packet::decode_for(b, true))
        else {
            return;
        };
        if reply.function != info::GET
            || reply.result != 0
            || reply.sequence != s.host.rx_seq
            || !self.can_unload_rejected(s, end)
        {
            return;
        }
        // Exactly the next outer/inner sequence after the single GET.
        // This path has no caller-supplied command, address or payload.
        if packet::encode_rpc(wire, UNLOAD, 3, 1, &[0; 8]) != Some(PAGE) {
            return;
        }
        let Some(words) = wire.as_chunks::<4>().0.first_chunk::<1024>() else {
            return;
        };
        if self.write_request(page_at(CMD, 3, 0), words).is_err() {
            return;
        }
        self.port.sync(1);
        if !self.can_unload_rejected(s, end) {
            return;
        }
        self.publish(CMD + WRITE, 4);
        self.report[4] = 1;
    }

    fn deadline(&self, us: u64) -> Result<u64> {
        self.port.now().checked_add(us).ok_or(TIMEOUT)
    }
    fn check(&self, end: u64) -> Result<u64> {
        let t = self.port.now();
        if t >= end {
            return Err(TIMEOUT);
        }
        if self.report[23] == 1 {
            return Err(IO);
        }
        Ok(t)
    }
    fn consumed(&self, n: u32, end: u64) -> Result<()> {
        loop {
            self.check(end)?;
            let peer = self.load(MSG + READ);
            if peer == n {
                return Ok(());
            }
            if peer > n {
                return Err(BAD);
            }
            self.port.wait(25);
        }
    }

    fn init(&mut self, s: &mut Session, wire: &mut [u8], end: u64) -> Result<()> {
        loop {
            let now = self.check(end)?;
            match s.next_boot(self, wire, now) {
                Ok(BootEvent::Ready) => {
                    self.consumed(2, end)?;
                    self.report[2] = 1;
                    return Ok(());
                }
                Ok(BootEvent::Line { .. }) => {}
                Ok(BootEvent::Sequence { token, program }) => {
                    // The initial boot budget includes decoding, execution and
                    // completion. A failed sequence blocks a queued INIT_DONE.
                    let result = self.check(end).and_then(|_| {
                        super::seq_live::execute(program, &mut self.port, end, self.args[6])
                    });
                    if let Err(code) = s.finish_sequence(token, result, self.port.now()) {
                        self.report[23] = if code == TIMEOUT { 4 } else { 3 };
                        return Err(code);
                    }
                }
                Err(AGAIN) => self.port.wait(25),
                Err(e) => return Err(e),
            }
        }
    }

    fn exchange(
        &mut self,
        s: &mut Session,
        wire: &mut [u8],
        request: &[u8],
        function: u32,
    ) -> Result<()> {
        let unload = function == UNLOAD;
        let end = self.deadline(5_000_000)?;
        self.report[0] = if unload { 6 } else { 4 };
        let now = self.check(end)?;
        let seq = s.host.tx_seq;
        let tp = (packet::HEADER + request.len()).div_ceil(PAGE);
        self.request = Some((seq, function, request.len(), s.host.head, 0, tp));
        s.call(self, wire, function, request, now, end)?;
        if unload {
            self.report[4] = 1;
        }
        self.report[0] += 1;
        loop {
            let now = self.check(end)?;
            if !startup::geometry(self, CMD) || !startup::geometry(self, MSG) {
                return Err(BAD);
            }
            match s.poll(self, wire, now) {
                Ok(p) if p.function == function => {
                    self.consumed(seq + 1, end)?;
                    return Ok(());
                }
                Ok(_) => {}
                Err(AGAIN) => self.port.wait(25),
                Err(e) => return Err(e),
            }
        }
    }

    fn run(
        &mut self,
        s: &mut Session,
        wire: &mut [u8],
        request: &mut [u8],
        ranges: &mut Ranges,
        saved: &mut [u8],
    ) -> Result<()> {
        let a = self.args;
        let last = a[7].checked_add(libos::BYTES as u64 - 1).ok_or(INVALID)?;
        let meta_end = a[9].checked_add(PAGE as u64 - 1).ok_or(INVALID)?;
        if meta_end > a[8] || (a[9] <= last && a[7] <= meta_end) {
            return Err(INVALID);
        }
        let end = self.deadline(15_000_000)?;
        s.launch_prepared(self, wire, a[10], a[9], self.port.now(), end)?;
        self.report[0] = 3;
        self.init(s, wire, end)?;
        let get = request.get_mut(..info::BYTES).ok_or(BAD)?;
        get.fill(0);
        self.exchange(s, wire, get, info::GET)?;
        let cfg = s.info.as_ref().ok_or(BAD)?;
        self.report[3] = 1;
        self.report[7] = cfg.gpc_mask;
        self.report[8] = cfg.tpcs;
        self.report[9] = cfg.regions;
        let vm = self.vm_cycle(s, wire, request, saved);
        // Keep the VM failure, but always try orderly shutdown when the
        // existing session and its queues still admit an unload.
        // A missing reply leaves the current RPC pending. Preserve its
        // timeout instead of replacing it with a second call's EBUSY.
        if s.pending.is_some() {
            return Err(vm.err().unwrap_or(BAD));
        }
        // NV_VGPU_MSG_FUNCTION_UNLOADING_GUEST_DRIVER, v1F_07:
        // bInPMTransition=0, bGc6Entering=0, padding, newLevel=0.
        self.exchange(s, wire, &[0; 8], UNLOAD)?;
        self.report[5] = 1;
        self.report[0] = 8;
        let end = self.deadline(2_000_000)?;
        loop {
            self.check(end)?;
            match self.port.mailbox() {
                0x80000000 => break,
                x if x == u32::MAX || x >> 20 == 0xbad => return Err(IO),
                _ => self.port.wait(25),
            }
        }
        self.report[6] = 1;
        if let Err(code) = vm {
            self.report[0] = 12;
            return Err(code);
        }
        self.report[0] = 9;
        let cfg = s.info.as_ref().ok_or(BAD)?;
        for (out, r) in ranges.iter_mut().zip(&s.regions).take(cfg.usable) {
            *out = [r.start, r.end];
        }
        self.report[10] = cfg.usable as u32;
        Ok(())
    }
}

fn separate(spans: &[(usize, usize)]) -> bool {
    for (i, &(base, len)) in spans.iter().enumerate() {
        let Some(end) = base.checked_add(len) else {
            return false;
        };
        if base == 0 || spans.iter().take(i).any(|&(p, n)| p < end && base < p + n) {
            return false;
        }
    }
    true
}

// Isolate this fixed clear from Session initialization: the kernel code
// model cannot use an indirect GOT call shared across two memset sites.
#[inline(never)]
fn clear_ranges(ranges: &mut Ranges) {
    ranges.fill([0; 2]);
}

// SAFETY: same ownership contract as gcl_gsp_live. The port contains the
// only firmware controls for this mapping, never an address from the wire.
unsafe fn invoke<P: Port>(
    port: P,
    lib: *mut u8,
    bytes: usize,
    args: *const Args,
    work: *mut u8,
    work_len: usize,
    out: *mut Report,
) -> i32 {
    if bytes != libos::BYTES
        || work_len != WORK
        || !work.cast::<u64>().is_aligned()
        || !lib.cast::<u32>().is_aligned()
        || !args.is_aligned()
        || !out.is_aligned()
        || !separate(&[
            (lib.addr(), bytes),
            (args.addr(), size_of::<Args>()),
            (work.addr(), work_len),
            (out.addr(), size_of::<Report>()),
        ])
    {
        return INVALID;
    }
    // SAFETY: all sizes and alignments checked. First 16 pages hold the
    // maximum frame, page 16 the session and zero request, page 17 ranges.
    let (a, report, s, wire, request, ranges, saved) = unsafe {
        let local = work.add(packet::MAX_WIRE).cast::<Session>();
        local.write(Session::default());
        (
            &*args,
            &mut *out,
            &mut *local,
            core::slice::from_raw_parts_mut(work, packet::MAX_WIRE),
            core::slice::from_raw_parts_mut(work.add(17 * PAGE - REQUEST_BYTES), REQUEST_BYTES),
            &mut *work.add(17 * PAGE).cast::<Ranges>(),
            core::slice::from_raw_parts_mut(work.add(18 * PAGE), 4 * PAGE),
        )
    };
    report.fill(0);
    report[0] = 1;
    clear_ranges(ranges);
    let mut bus = Bus {
        port,
        args: a,
        report,
        base: lib,
        started: false,
        captured: 0,
        request: None,
    };
    let result = bus.run(s, wire, request, ranges, saved);
    bus.report[11] = s.host.tx_seq;
    bus.report[12] = s.host.rx_seq;
    bus.report[13] = bus.load(CMD + WRITE);
    bus.report[14] = bus.load(MSG + READ);
    bus.report[15] = bus.load(MSG + WRITE);
    bus.report[16] = bus.load(CMD + READ);
    if let Err(code) = result {
        diagnose(&mut bus, wire);
        if bus.report[23] & 0xff == 0 {
            bus.report[23] |= match code {
                TIMEOUT => 4,
                STALE => 5,
                BAD => 6,
                _ => 7,
            };
        }
        if code == BAD && s.rejected_config {
            bus.unload_rejected(s, wire);
            s.ready = false;
        }
        code
    } else {
        0
    }
}

#[cfg(gcl_hardware)]
mod pci {
    use super::*;
    use core::ffi::c_void;

    unsafe extern "C" {
        fn gcl_live_platform(port: *mut c_void, out: *mut u64) -> i32;
        fn gcl_live_launch(port: *mut c_void, low: u32, high: u32) -> i32;
        fn gcl_live_sync(port: *mut c_void, op: u32);
        fn gcl_vm_root(port: *mut c_void, out: *mut u64) -> i32;
        fn gcl_vm_record(port: *mut c_void, words: *const u32);
        fn gcl_gr_prepare(
            port: *mut c_void,
            pa: u64,
            len: u64,
            sizes: *const u32,
            mapped: u32,
        ) -> i32;
        fn gcl_gr_restore(port: *mut c_void) -> i32;
        fn gcl_gr_event(port: *mut c_void, phase: u32, runlist: u32) -> i32;
        fn gcl_ce_data(port: *mut c_void, vram: u64, pages: u32) -> i32;
        fn gcl_ce_restore(port: *mut c_void) -> i32;
        fn gcl_ce_run(port: *mut c_void, runlist: u32, jobs: u32, depth: u32) -> i32;
        fn gcl_ce_ready(port: *mut c_void, method: *mut u64) -> i32;
        fn gcl_pramin_open(port: *mut c_void, a: u64, b: u64, write: u32, methods: u32) -> i32;
        fn gcl_pramin_io(port: *mut c_void, op: u32, slot: u32, data: *mut u8) -> i32;
        fn gcl_seq_core(port: *mut c_void, op: u32) -> i32;
        fn gcl_seq_reg(port: *mut c_void, addr: u32) -> u32;
        fn gcl_seq_put(port: *mut c_void, addr: u32, value: u32) -> i32;
        fn gcl_seq_trace(port: *mut c_void, index: u32, op: u32, addr: u32);
        fn gcl_engine_read(port: *mut c_void, offset: u32) -> u32;
        fn gcl_rm_take(port: *mut c_void, cmd: *mut u32, buf: *mut *mut u8, len: *mut u32) -> i32;
        fn gcl_rm_done(port: *mut c_void, rc: i32, nv_status: u32, out_len: u32);
        fn gcl_engine_time() -> u64;
        fn gcl_engine_wait(us: u32);
    }

    struct Pci(*mut c_void);
    // SAFETY: C owns the locked port until return. The sequencer policy
    // checks requests before dispatch and the PCI adapter gates each access.
    impl Port for Pci {
        fn vm_root(&self, out: &mut [u64; 3]) -> i32 {
            unsafe { gcl_vm_root(self.0, out.as_mut_ptr()) }
        }
        fn pramin_open(&mut self, pages: [u64; 2], write: bool, methods: u32) -> i32 {
            unsafe { gcl_pramin_open(self.0, pages[0], pages[1], u32::from(write), methods) }
        }
        fn pramin_io(&mut self, op: u32, slot: u32, data: Option<&mut [u8; PAGE]>) -> i32 {
            let buf = data.map_or(core::ptr::null_mut(), |d| d.as_mut_ptr());
            unsafe { gcl_pramin_io(self.0, op, slot, buf) }
        }
        fn channel_ready(&mut self, method: &mut u64) -> i32 {
            unsafe { gcl_ce_ready(self.0, method) }
        }
        fn gr_prepare(&mut self, pa: u64, len: u64, sizes: &[u32; 8], mapped: u32) -> i32 {
            unsafe { gcl_gr_prepare(self.0, pa, len, sizes.as_ptr(), mapped) }
        }
        fn gr_event(&mut self, phase: u32, runlist: u32) -> i32 {
            unsafe { gcl_gr_event(self.0, phase, runlist) }
        }
        fn ce_data(&mut self, vram: u64, pages: u32) -> i32 {
            unsafe { gcl_ce_data(self.0, vram, pages) }
        }
        fn gr_restore(&mut self) -> i32 {
            unsafe { gcl_gr_restore(self.0) }
        }
        fn ce_restore(&mut self) -> i32 {
            unsafe { gcl_ce_restore(self.0) }
        }
        fn ce_run(&mut self, runlist: u32, jobs: u32, depth: u32) -> i32 {
            unsafe { gcl_ce_run(self.0, runlist, jobs, depth) }
        }
        fn vm_record(&self, words: &vm::Trace) {
            unsafe { gcl_vm_record(self.0, words.as_ptr()) }
        }
        fn snapshot(&self, out: &mut Args) -> i32 {
            unsafe { gcl_live_platform(self.0, out.as_mut_ptr()) }
        }
        fn start(&mut self, lo: u32, hi: u32) -> i32 {
            unsafe { gcl_live_launch(self.0, lo, hi) }
        }
        fn sync(&self, op: u32) {
            unsafe { gcl_live_sync(self.0, op) }
        }
        fn now(&self) -> u64 {
            unsafe { gcl_engine_time() }
        }
        fn wait(&self, us: u32) {
            unsafe { gcl_engine_wait(us) }
        }
        fn mailbox(&self) -> u32 {
            unsafe { gcl_engine_read(self.0, 0x040) }
        }
        fn core(&mut self, op: u32) -> i32 {
            unsafe { gcl_seq_core(self.0, op) }
        }
        fn reg(&mut self, addr: u32) -> u32 {
            unsafe { gcl_seq_reg(self.0, addr) }
        }
        fn put(&mut self, addr: u32, value: u32) -> i32 {
            unsafe { gcl_seq_put(self.0, addr, value) }
        }
        fn trace(&self, index: u32, op: u32, addr: u32) {
            unsafe { gcl_seq_trace(self.0, index, op, addr) }
        }
        fn rm_take(&mut self, cmd: &mut u32, buf: &mut *mut u8, len: &mut u32) -> i32 {
            unsafe { gcl_rm_take(self.0, cmd, buf, len) }
        }
        fn rm_done(&mut self, rc: i32, nv_status: u32, out_len: u32) {
            unsafe { gcl_rm_done(self.0, rc, nv_status, out_len) }
        }
    }

    /// # Safety
    /// One call per cold stage. Hold the PCI owner's lock. Use disjoint,
    /// initialized buffers: 179 coherent LibOS pages (CPU-only until start),
    /// args[11] = BAR0, BAR1, BAR3, BDF, TASK_SIZE, FB, first reserved,
    /// LibOS DMA, mask, WPR metadata DMA, nonzero epoch. CPU-private work
    /// is 22 pages, aligned to 8. Report holds 24 u32s. Keep these alive
    /// across all callbacks. The clock must advance in microseconds.
    ///
    /// report[0..7] = phase, launch attempted, INIT_DONE, config received,
    /// unload sent, unload acknowledged, halt observed. [7..13] = GPC mask,
    /// TPC count, region count, usable count, TX/RX next sequence. [13..17]
    /// = CMD put/get, MSG put/get. [17..23] = last observed function, RPC
    /// length, status, private status, outer and inner sequence (untrusted).
    /// [23] = 1 publication, 2 header, 3 sequencer, 4 deadline, 5 stale,
    /// 6 invalid frame/state, 7 other. Only on error, add these flags:
    /// bits 8..15: RPC length, element count, version, signature, private,
    /// authentication, pad/GFID, inner sequence. 16..19: checksum, outer
    /// sequence, result, function. 20..24: FB, topology, bounds, overlap,
    /// flags. 25..29: CMD/MSG geometry, peer cursor, payload, bad cursor.
    /// On rejected config [4]=1 means one best-effort unload was submitted.
    /// Other fields retain the original failure snapshot. No ACK is assumed.
    /// Output at work+17*4096 holds up to
    /// 16 [start,end_exclusive) u64 pairs in bytes after successful shutdown.
    /// This snapshot grants no access. Always quiesce/reset and verify DMA
    /// stopped at PCI level before releasing any mapping, even on success.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_gsp_live(
        port: *mut c_void,
        lib: *mut u8,
        bytes: usize,
        args: *const u64,
        work: *mut u8,
        work_len: usize,
        out: *mut u32,
    ) -> i32 {
        if port.is_null() {
            return INVALID;
        }
        unsafe {
            invoke(
                Pci(port),
                lib,
                bytes,
                args.cast(),
                work,
                work_len,
                out.cast(),
            )
        }
    }
}
