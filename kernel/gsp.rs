// SPDX-License-Identifier: GPL-2.0-only
//! R535.113.01 swapped-RX rings. One serialized owner per endpoint.
#[path = "gsp_cold.rs"]
pub(crate) mod cold;
#[path = "gsp_static.rs"]
mod info;
#[cfg(not(gcl_hardware))]
#[path = "gsp_lab.rs"]
mod lab;
#[path = "gsp_libos.rs"]
pub(crate) mod libos;
#[cfg(any(test, gcl_hardware))]
#[path = "gsp_live.rs"]
mod live;
#[path = "gsp_packet.rs"]
pub(crate) mod packet;
#[path = "gsp_registry.rs"]
mod registry;
#[cfg(any(test, gcl_hardware))]
#[path = "gsp_rm_wire.rs"]
mod rm_wire;
#[cfg(any(test, gcl_hardware))]
#[path = "gsp_ce_info.rs"]
mod ce_info;
#[cfg(any(test, gcl_hardware))]
#[path = "gsp_seq_live.rs"]
mod seq_live;
#[path = "gsp_sequencer.rs"]
mod sequencer;
#[path = "gsp_startup.rs"]
pub(crate) mod startup;
#[path = "gsp_system.rs"]
pub(crate) mod system;
use startup::{BootEvent, RUN_SEQUENCE, Startup, line};
#[cfg(test)]
#[path = "gsp_tests.rs"]
mod tests;
use libos::{CMD, MSG, READ, WRITE};
use packet::{PAGE, Packet, REQUEST_RESULT};
type Result<T> = core::result::Result<T, i32>;
const AGAIN: i32 = -11;
const SIZE: i32 = -90;
const BAD: i32 = -74;
const IO: i32 = -5;
const TIMEOUT: i32 = -110;
const SLOTS: usize = 63;
const CAPACITY: usize = SLOTS - 1;
const INIT_DONE: u32 = 0x1001;
const LINE_INTR: u32 = 0x1007;
#[inline]
const fn is_known_async_event(fn_id: u32) -> bool {
    matches!(fn_id, 0x1004 | 0x1005 | 0x1006 | 0x100c | 0x100f | 0x101b)
}
// R535 sends an eight-byte level-0 request. nvkm_gsp_rpc_wr requires
// no response body. Accept an exact echo as well as a header-only ACK.
fn unload_ack(payload: &[u8]) -> bool {
    payload.is_empty() || payload == [0; 8]
}
const _: () = assert!(MSG - CMD == (SLOTS + 1) * PAGE && libos::BYTES - MSG == (SLOTS + 1) * PAGE);

/// Use acquire/release ordering. Access pages only while owned.
pub(crate) trait Transport {
    // R535 has a second sequence counter for synchronous RPCs.
    fn firmware(&self) -> bool {
        false
    }
    // Local identity of the live allocation owner, never serialized on wire.
    fn owner(&self) -> usize;
    fn load(&self, offset: usize) -> u32;
    fn publish(&mut self, offset: usize, value: u32);
    fn page(&mut self, offset: usize, data: &mut [u8; PAGE], write: bool) -> Result<()>;
}
fn distance(start: usize, end: usize) -> usize {
    (end + SLOTS - start) % SLOTS
}
fn page_at(base: usize, first: usize, extra: usize) -> usize {
    base + PAGE * (1 + (first + extra) % SLOTS)
}
#[derive(Default)]
struct Endpoint<const HOST: bool> {
    head: usize,
    tail: usize,
    seen_head: usize,
    seen_tail: usize,
    tx_seq: u32,
    rx_seq: u32,
    fault: Option<i32>,
}
impl<const HOST: bool> Endpoint<HOST> {
    const OWN: usize = if HOST { CMD } else { MSG };
    const PEER: usize = if HOST { MSG } else { CMD };
    fn stop<T>(&mut self, code: i32) -> Result<T> {
        Err(*self.fault.get_or_insert(code))
    }
    fn check(&mut self, io: &impl Transport) -> Result<()> {
        if let Some(code) = self.fault {
            return Err(code);
        }
        if io.load(Self::OWN + WRITE) as usize != self.head
            || io.load(Self::OWN + READ) as usize != self.tail
        {
            return self.stop(BAD);
        }
        Ok(())
    }

    // A producer reserves the entire frame, including the portion across
    // the end of the ring. Never publish a prefix or an unconfirmed write.
    fn send(
        &mut self,
        io: &mut impl Transport,
        scratch: &mut [u8],
        function: u32,
        result: u32,
        data: &[u8],
    ) -> Result<()> {
        self.check(io)?;
        let bytes = packet::encoded_len(data.len()).ok_or(SIZE)?;
        let out = scratch.get_mut(..bytes).ok_or(SIZE)?;
        let peer = io.load(Self::PEER + READ) as usize;
        if peer >= SLOTS || distance(self.seen_tail, peer) > distance(self.seen_tail, self.head) {
            return self.stop(BAD);
        }
        self.seen_tail = peer;
        let pages = bytes / PAGE;
        if pages > CAPACITY - distance(peer, self.head) {
            return Err(AGAIN);
        }
        let n = if HOST {
            if result != REQUEST_RESULT {
                return Err(BAD);
            }
            if io.firmware() {
                let rpc_seq = self.tx_seq.checked_sub(2).ok_or(BAD)?;
                if function == packet::CONTINUATION {
                    packet::encode_continuation(out, self.tx_seq, rpc_seq, data)
                } else {
                    packet::encode_rpc(out, function, self.tx_seq, rpc_seq, data)
                }
            } else {
                packet::encode(out, function, self.tx_seq, data)
            }
        } else {
            packet::encode_reply(out, function, self.tx_seq, result, data)
        };
        if n != Some(bytes) {
            return Err(SIZE);
        }
        for (i, page) in out.as_chunks_mut::<PAGE>().0.iter_mut().enumerate() {
            if let Err(e) = io.page(page_at(Self::OWN, self.head, i), page, true) {
                return self.stop(e);
            }
        }
        self.head = (self.head + pages) % SLOTS;
        self.tx_seq = self.tx_seq.wrapping_add(1);
        io.publish(Self::OWN + WRITE, self.head as u32);
        Ok(())
    }

    fn receive<'a>(
        &mut self,
        io: &mut impl Transport,
        scratch: &'a mut [u8],
    ) -> Result<Packet<'a>> {
        self.receive_with(io, scratch, Ok)
    }

    // Validate a private snapshot before returning slots to their producer.
    fn receive_with<'a, T>(
        &mut self,
        io: &mut impl Transport,
        scratch: &'a mut [u8],
        accept: impl FnOnce(Packet<'a>) -> Result<T>,
    ) -> Result<T> {
        self.check(io)?;
        let peer = io.load(Self::PEER + WRITE) as usize;
        if peer >= SLOTS
            || distance(self.seen_head, peer) > CAPACITY - distance(self.tail, self.seen_head)
        {
            return self.stop(BAD);
        }
        self.seen_head = peer;
        let used = distance(self.tail, peer);
        if used == 0 {
            return Err(AGAIN);
        }
        let first = scratch.first_chunk_mut::<PAGE>().ok_or(SIZE)?;
        if let Err(e) = io.page(page_at(Self::PEER, self.tail, 0), first, false) {
            return self.stop(e);
        }
        let firmware = HOST && io.firmware();
        let Some(bytes) = packet::wire_len_for(first, firmware) else {
            return self.stop(BAD);
        };
        let pages = bytes / PAGE;
        // Keep an incomplete frame intact until its producer publishes the rest.
        if pages > used {
            return Err(AGAIN);
        }
        let out = scratch.get_mut(..bytes).ok_or(SIZE)?;
        for (i, page) in out.as_chunks_mut::<PAGE>().0.iter_mut().enumerate().skip(1) {
            if let Err(e) = io.page(page_at(Self::PEER, self.tail, i), page, false) {
                return self.stop(e);
            }
        }
        let Some(p) = packet::decode_for(out, firmware) else {
            return self.stop(BAD);
        };
        if firmware && matches!(p.function, 10 | 71 | 76 | 103) {
            // An omitted inner sequence never waives outer MQ integrity.
            let inner = packet::rpc_sequence(out).ok_or(BAD)?;
            if self.tx_seq < 4 || !(inner == 0 || inner <= self.tx_seq.wrapping_sub(3)) {
                return self.stop(BAD);
            }
        }
        if p.sequence != self.rx_seq || (p.result == REQUEST_RESULT) == HOST {
            return self.stop(BAD);
        }
        // R535 registers these as optional notifications. They cannot
        // complete a pending call, extend a deadline or trigger host I/O.
        let value = if firmware && is_known_async_event(p.function) {
            None
        } else {
            match accept(p) {
                Ok(v) => Some(v),
                Err(code) => return self.stop(code),
            }
        };
        self.tail = (self.tail + pages) % SLOTS;
        self.rx_seq = self.rx_seq.wrapping_add(1);
        io.publish(Self::OWN + READ, self.tail as u32);
        value.ok_or(AGAIN)
    }
    /// Safely drain pending GSP-RM async notification events (function >= 0x1000)
    /// while idle (no RPC pending). Never consumes or discards RPC replies (< 0x1000).
    #[cfg(any(test, gcl_hardware))]
    fn drain_events(
        &mut self,
        io: &mut impl Transport,
        scratch: &mut [u8],
        mut on_ev: impl FnMut(u32, u32, u32),
    ) -> usize {
        let mut count = 0usize;
        for _ in 0..SLOTS {
            if self.check(io).is_err() {
                break;
            }
            let peer = io.load(Self::PEER + WRITE) as usize;
            if peer >= SLOTS
                || distance(self.seen_head, peer) > CAPACITY - distance(self.tail, self.seen_head)
            {
                break;
            }
            self.seen_head = peer;
            let used = distance(self.tail, peer);
            if used == 0 {
                break;
            }
            let Some(first) = scratch.first_chunk_mut::<PAGE>() else { break };
            if io.page(page_at(Self::PEER, self.tail, 0), first, false).is_err() {
                break;
            }
            let firmware = HOST && io.firmware();
            let Some(bytes) = packet::wire_len_for(first, firmware) else { break };
            let pages = bytes / PAGE;
            if pages > used {
                break;
            }
            let Some(out) = scratch.get_mut(..bytes) else { break };
            let mut ok = true;
            for (i, page) in out.as_chunks_mut::<PAGE>().0.iter_mut().enumerate().skip(1) {
                if io.page(page_at(Self::PEER, self.tail, i), page, false).is_err() {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
            let Some(pkt) = packet::decode_for(out, firmware) else { break };
            if pkt.sequence != self.rx_seq || (pkt.result == REQUEST_RESULT) == HOST {
                break;
            }
            // Only drain async event notifications (>= 0x1000); never drop RPC replies.
            if !(firmware && is_known_async_event(pkt.function)) {
                break;
            }
            let rd = |off: usize| -> u32 {
                pkt.payload.get(off..off + 4).and_then(|b| b.first_chunk::<4>()).map_or(0, |c| u32::from_le_bytes(*c))
            };
            let ch = rd(4);
            let xid = rd(8);
            on_ev(pkt.function, ch, xid);
            if pkt.function == 0x1004 {
                on_ev(0xF000, rd(0), rd(12));
                on_ev(0xF001, rd(16), rd(20));
            } else if pkt.function == 0x1005 {
                on_ev(0xF002, rd(0), rd(4));
                on_ev(0xF003, rd(8), rd(12));
                on_ev(0xF004, rd(16), rd(20));
                on_ev(0xF005, rd(24), rd(28));
            } else if pkt.function == 0x1006 {
                on_ev(0xF002, rd(0), rd(4));
                on_ev(0xF003, rd(8), rd(12));
                on_ev(0xF004, rd(16), rd(20));
                on_ev(0xF005, rd(24), rd(28));
            }
            self.tail = (self.tail + pages) % SLOTS;
            self.rx_seq = self.rx_seq.wrapping_add(1);
            io.publish(Self::OWN + READ, self.tail as u32);
            count += 1;
        }
        count
    }
}

/// One synchronous RPC at a time. Notifications advance RX, never
/// release a call. Faulted mappings require quiescence before teardown.
#[derive(Default)]
pub(crate) struct Session {
    host: Endpoint<true>,
    ready: bool,
    platform: Option<cold::Platform>,
    info: Option<info::Info>,
    regions: [crate::vram::Range; info::MAX_REGIONS],
    startup: Startup,
    pending: Option<(u32, u64)>,
    // Set only inside the validated firmware GET reply callback. The
    // endpoint remains faulted, including after a best-effort unload.
    #[cfg(any(test, gcl_hardware))]
    rejected_config: bool,
}

impl Session {
    // Queue-only fixture (no loader). A naked INIT_DONE is its only input.
    fn boot(
        &mut self,
        io: &mut impl Transport,
        scratch: &mut [u8],
        now: u64,
        deadline: u64,
    ) -> Result<()> {
        self.startup.owner.get_or_insert(io.owner());
        self.startup.deadline.get_or_insert(deadline);
        match self.next_boot(io, scratch, now)? {
            BootEvent::Ready => Ok(()),
            _ => self.host.stop(BAD),
        }
    }

    #[cfg(any(test, gcl_hardware))]
    pub(crate) fn call_no_wait(
        &mut self,
        io: &mut impl Transport,
        scratch: &mut [u8],
        function: u32,
        payload: &[u8],
        now: u64,
        deadline: u64,
    ) -> Result<()> {
        self.check_owner(io)?;
        if let Some(code) = self.host.fault {
            return Err(code);
        }
        if !self.ready || self.pending.is_some() {
            return Err(-16);
        }
        if now >= deadline {
            return Err(TIMEOUT);
        }
        self.host.send(io, scratch, function, REQUEST_RESULT, payload)
    }

    #[cfg(any(test, gcl_hardware))]
    pub(crate) fn expect_reply(&mut self, function: u32, deadline: u64) {
        self.pending = Some((function, deadline));
    }

    pub(crate) fn call(
        &mut self,
        io: &mut impl Transport,
        scratch: &mut [u8],
        function: u32,
        payload: &[u8],
        now: u64,
        deadline: u64,
    ) -> Result<()> {
        self.check_owner(io)?;
        if let Some(code) = self.host.fault {
            return Err(code);
        }
        if !self.ready || self.pending.is_some() {
            return Err(-16);
        }
        if now >= deadline {
            return Err(TIMEOUT);
        }
        if matches!(
            function,
            INIT_DONE | RUN_SEQUENCE | LINE_INTR | cold::SYSTEM | cold::REGISTRY
        ) {
            return Err(-22);
        }
        if function == info::GET {
            if self.platform.is_none()
                || self.info.is_some()
                || payload.len() != info::BYTES
                || payload.iter().any(|&byte| byte != 0)
            {
                return Err(-22);
            }
        } else if self.platform.is_some() && self.info.is_none() {
            return Err(-16);
        }
        self.host
            .send(io, scratch, function, REQUEST_RESULT, payload)?;
        self.pending = Some((function, deadline));
        Ok(())
    }

    pub(crate) fn poll<'a>(
        &mut self,
        io: &mut impl Transport,
        scratch: &'a mut [u8],
        now: u64,
    ) -> Result<Packet<'a>> {
        self.check_owner(io)?;
        let (function, until) = self.pending.ok_or(-22)?;
        if now >= until {
            return self.host.stop(TIMEOUT);
        }
        let mut snapshot = None;
        let platform = self.platform;
        let firmware = io.firmware();
        let p = self.host.receive_with(io, scratch, |p| {
            if p.function == LINE_INTR {
                line(&p)?;
            } else if p.function != function {
                return Err(BAD);
            } else if function == info::GET {
                if p.result != 0 {
                    return Err(BAD);
                }
                snapshot = info::decode_profile(
                    p.payload,
                    platform.ok_or(BAD)?,
                    &mut self.regions,
                    firmware,
                );
                if snapshot.is_none() {
                    #[cfg(any(test, gcl_hardware))]
                    if firmware {
                        self.rejected_config = true;
                    }
                    return Err(BAD);
                }
            } else if firmware && matches!(function, 10 | 71 | 76 | 103) {
                // VM validates the typed RM result and owns reverse release.
            } else if firmware && (function != 47 || p.result != 0 || !unload_ack(p.payload)) {
                return Err(BAD);
            }
            Ok(p)
        })?;
        if p.function == function {
            if let Some(info) = snapshot {
                self.info = Some(info);
            }
            self.pending = None;
        }
        Ok(p)
    }

    #[cfg(any(test, gcl_hardware))]
    pub(crate) fn drain_events(
        &mut self,
        io: &mut impl Transport,
        scratch: &mut [u8],
        on_ev: impl FnMut(u32, u32, u32),
    ) -> usize {
        if self.pending.is_some() || self.host.fault.is_some() {
            return 0;
        }
        self.host.drain_events(io, scratch, on_ev)
    }

}

/// # Safety
/// Before publication, mem must be an exclusive, initialized CPU mapping of the specified length.
/// No hardware or other thread may access it during initialization.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gsp_init(mem: *mut u8, bytes: usize, dma: u64, mask: u64) -> i32 {
    if mem.is_null() || bytes != libos::BYTES || (mem as usize).checked_add(bytes).is_none() {
        return -22;
    }
    // SAFETY: exclusive CPU access, size fixed to 179 pages.
    let data = unsafe { core::slice::from_raw_parts_mut(mem, bytes) };
    if libos::init(data, dma, mask) && libos::verify(data, dma, mask) {
        0
    } else {
        -22
    }
}
