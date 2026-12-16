// SPDX-License-Identifier: GPL-2.0-only
//! Synthetic firmware endpoint for the diskless EDU guest. Never reachable
//! through physical PCI profiles. No GSP microcode or firmware is executed.
use super::*;

const TEST_RPC: u32 = 0x7fff_0011;
const LONG: usize = PAGE + 17;
const SCRATCH: usize = packet::MAX_WIRE + LONG;

fn require(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(IO) }
}

// The payload crosses a page boundary. Generate different values on each
// page so a duplicated or reordered second page cannot pass the comparison.
fn pattern(data: &mut [u8]) {
    for (i, b) in data.iter_mut().enumerate() {
        *b = ((i as u32).wrapping_mul(73) ^ ((i as u32) >> 8)) as u8;
    }
}

fn check_short(p: &Packet<'_>, index: u32, result: u32) -> Result<()> {
    require(p.function == TEST_RPC && p.result == result && p.payload == index.to_le_bytes())
}

fn queue_test(
    s: &mut Session,
    peer: &mut Endpoint<false>,
    io: &mut impl Transport,
    scratch: &mut [u8],
    data: &mut [u8],
) -> Result<()> {
    // Transport-only burst (separate from synchronous RPC admission).
    for index in 0..CAPACITY as u32 {
        s.host
            .send(io, scratch, TEST_RPC, REQUEST_RESULT, &index.to_le_bytes())?;
    }
    require(s.host.send(io, scratch, TEST_RPC, REQUEST_RESULT, &[]) == Err(AGAIN))?;
    require(io.load(CMD + WRITE) == 62 && s.host.tx_seq == 62)?;
    for index in 0..CAPACITY as u32 {
        let p = peer.receive(io, scratch)?;
        check_short(&p, index, REQUEST_RESULT)?;
        if index < 61 {
            peer.send(io, scratch, TEST_RPC, 0, &index.to_le_bytes())?;
        }
    }
    // INIT_DONE took one status slot. The 62nd response needs two pages.
    // With one free page it must not touch slot 62 or change the sequence.
    pattern(data);
    require(peer.send(io, scratch, TEST_RPC, 0, data) == Err(AGAIN))?;
    require(io.load(MSG + WRITE) == 62 && peer.tx_seq == 62)?;
    check_short(&s.host.receive(io, scratch)?, 0, 0)?;
    peer.send(io, scratch, TEST_RPC, 0, data)?;
    require(io.load(MSG + WRITE) == 1)?;
    for index in 1..61 {
        check_short(&s.host.receive(io, scratch)?, index, 0)?;
    }
    let last = s.host.receive(io, scratch)?;
    require(last.function == TEST_RPC && last.payload == data && last.result == 0)?;
    require(io.load(CMD + READ) == 1 && io.load(MSG + READ) == 62)?;

    // Reverse wrap on CMD. Deliver an event before the actual reply.
    s.call(io, scratch, TEST_RPC, data, 0, u64::MAX)?;
    let request = peer.receive(io, scratch)?;
    require(request.function == TEST_RPC && request.payload == data && request.sequence == 62)?;
    for b in data.iter_mut() {
        *b ^= 0x5a;
    }
    peer.send(io, scratch, LINE_INTR, 0, &[1, 0, 0, 0, 7, 0, 0, 0])?;
    peer.send(io, scratch, TEST_RPC, 0, data)?;
    let event = s.poll(io, scratch, 1)?;
    require(
        event.function == LINE_INTR
            && event.payload == [1, 0, 0, 0, 7, 0, 0, 0]
            && s.pending.is_some(),
    )?;
    let reply = s.poll(io, scratch, 2)?;
    require(
        reply.function == TEST_RPC
            && reply.payload == data
            && reply.result == 0
            && s.pending.is_none(),
    )?;
    require(io.load(CMD + WRITE) == 1 && io.load(MSG + READ) == 1)?;
    require(io.load(MSG + WRITE) == 4 && io.load(CMD + READ) == 4)?;
    require(s.host.tx_seq == 63 && s.host.rx_seq == 65)?;
    require(matches!(s.host.receive(io, scratch), Err(AGAIN)))
}

fn run(
    io: &mut impl Transport,
    mode: u32,
    scratch: &mut [u8],
    clock: impl Fn() -> u64,
) -> Result<()> {
    if scratch.len() != SCRATCH {
        return Err(SIZE);
    }
    let (wire, data) = scratch.split_at_mut_checked(packet::MAX_WIRE).ok_or(SIZE)?;
    let mut host = Session::default();
    let mut peer = Endpoint::<false>::default();
    let boot_until = clock().checked_add(5_000_000_000).ok_or(IO)?;
    require(host.boot(io, wire, clock(), boot_until) == Err(AGAIN))?;
    peer.send(io, wire, INIT_DONE, 0, &[0; 4])?;
    if mode == 2 {
        // The guest transport corrupts one byte on the way to MSG.
        require(host.boot(io, wire, clock(), boot_until) == Err(BAD) && !host.ready)?;
        require(host.boot(io, wire, clock(), boot_until) == Err(BAD) && io.load(CMD + READ) == 0)?;
        return Err(BAD);
    }
    host.boot(io, wire, clock(), boot_until)?;
    if mode == 3 {
        let start = clock();
        let deadline = start.checked_add(1_000_000).ok_or(IO)?;
        host.call(io, wire, TEST_RPC, &9u32.to_le_bytes(), start, deadline)?;
        check_short(&peer.receive(io, wire)?, 9, REQUEST_RESULT)?;
        // At least one real DMA round trip has elapsed. Timeout the
        // request before publishing an otherwise well-formed late reply.
        require(matches!(host.poll(io, wire, clock()), Err(TIMEOUT)))?;
        peer.send(io, wire, TEST_RPC, 0, &9u32.to_le_bytes())?;
        require(matches!(host.poll(io, wire, clock()), Err(TIMEOUT)))?;
        require(host.pending.is_some() && io.load(CMD + READ) == 1 && io.load(MSG + WRITE) == 2)?;
        require(host.call(io, wire, TEST_RPC, &[], clock(), u64::MAX) == Err(TIMEOUT))?;
        return Err(TIMEOUT);
    }
    require(mode == 1)?;
    queue_test(&mut host, &mut peer, io, wire, data)?;
    // Use the final slot for a separate notification with verified content.
    peer.send(io, wire, LINE_INTR, 0, &[0; 8])?;
    let event = host.host.receive(io, wire)?;
    require(event.function == LINE_INTR && event.payload == [0; 8] && event.sequence == 65)?;
    require(io.load(CMD + READ) == 5 && io.load(MSG + WRITE) == 5)
}

#[cfg(not(test))]
mod kernel {
    use super::*;
    use core::ffi::c_void;

    unsafe extern "C" {
        fn gcl_gsp_load(ctx: *mut c_void, off: usize) -> u32;
        fn gcl_gsp_publish(ctx: *mut c_void, off: usize, value: u32);
        fn gcl_gsp_copy(ctx: *mut c_void, off: usize, buf: *mut u8, write: bool) -> i32;
        fn gcl_gsp_time() -> u64;
    }

    struct Bus(*mut c_void);
    impl Transport for Bus {
        fn load(&self, offset: usize) -> u32 {
            // SAFETY: live private context. Linux bounds-checks all offsets.
            unsafe { gcl_gsp_load(self.0, offset) }
        }
        fn publish(&mut self, offset: usize, value: u32) {
            // SAFETY: index owner is serialized by the EDU probe.
            unsafe { gcl_gsp_publish(self.0, offset, value) }
        }
        fn page(&mut self, offset: usize, data: &mut [u8; PAGE], write: bool) -> Result<()> {
            // SAFETY: the staging allocation is private CPU memory. EDU
            // only sees its separate coherent pools, never this pointer.
            let rc = unsafe { gcl_gsp_copy(self.0, offset, data.as_mut_ptr(), write) };
            if rc == 0 { Ok(()) } else { Err(rc) }
        }
    }

    /// # Safety
    /// Linux owns a live, serialized EDU context and an exclusive scratch
    /// allocation for the entire test. Scratch remains CPU-only.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_gsp_lab(
        ctx: *mut c_void,
        mode: u32,
        buf: *mut u8,
        len: usize,
    ) -> i32 {
        if ctx.is_null()
            || buf.is_null()
            || len != SCRATCH
            || (buf as usize).checked_add(len).is_none()
        {
            return -22;
        }
        // SAFETY: checked length, live exclusive CPU buffer per contract.
        let scratch = unsafe { core::slice::from_raw_parts_mut(buf, len) };
        // SAFETY: Linux supplies its monotonic time source.
        let result = run(&mut Bus(ctx), mode, scratch, || unsafe { gcl_gsp_time() });
        match result {
            Ok(()) => 0,
            Err(e) => e,
        }
    }
}

#[cfg(test)]
pub(super) fn exercise(io: &mut impl Transport, mode: u32) -> Result<()> {
    let tick = core::cell::Cell::new(0);
    run(io, mode, &mut vec![0; SCRATCH], || {
        tick.set(tick.get() + 2_000_000);
        tick.get()
    })
}
