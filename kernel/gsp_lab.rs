// SPDX-License-Identifier: GPL-2.0-only
//! Synthetic firmware endpoint for the diskless EDU guest. Never reachable
//! through physical PCI profiles. No GSP microcode or firmware is executed.
use super::*;

const TEST_RPC: u32 = 0x7fff_0011;
const LONG: usize = PAGE + 17;
// Reused after RPC drain for page tables, USERD and channel backing.
pub(super) const SCRATCH: usize = 22 * PAGE;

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
    peer.send(io, scratch, LINE_INTR, 0, &[1, 0, 0, 0, 1, 0, 0, 0])?;
    peer.send(io, scratch, TEST_RPC, 0, data)?;
    let event = s.poll(io, scratch, 1)?;
    require(
        event.function == LINE_INTR
            && event.payload == [1, 0, 0, 0, 1, 0, 0, 0]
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
    let data = data.get_mut(..LONG).ok_or(SIZE)?;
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

// The only accepted program in this fixture is DELAY_US(0). It is
// checked symbolically. No sleep, I/O, reset or command execution.
fn early(
    host: &mut Session,
    peer: &mut Endpoint<false>,
    io: &mut impl Transport,
    scratch: &mut [u8],
    mode: u32,
    clock: impl Fn() -> u64,
) -> Result<()> {
    use sequencer::Command;
    let mut body = [0u8; 48];
    body[0] = 3; // capacity, one spare word
    body[4] = 2;
    body[40] = 3; // DELAY_US
    if mode == 4 {
        body[40] = 2;
    } // truncated POLL
    if mode == 5 {
        body[40] = 5;
        body[44] = 6;
    } // unsupported core actions
    peer.send(io, scratch, RUN_SEQUENCE, 0, &body)?;
    if mode == 4 {
        require(matches!(host.next_boot(io, scratch, clock()), Err(BAD)))?;
        require(!host.ready && io.load(CMD + READ) == 0)?;
        return Err(BAD);
    }
    if mode == 7 {
        peer.send(io, scratch, LINE_INTR, 0, &[1, 0, 0, 0, 1, 0, 0, 0])?;
    }
    peer.send(io, scratch, INIT_DONE, 0, &0x55aau32.to_le_bytes())?;
    let BootEvent::Sequence { token, program } = host.next_boot(io, scratch, clock())? else {
        return Err(IO);
    };
    let accepted = program.commands().eq([Command::DelayUs(0)]);
    require(!host.ready && matches!(host.next_boot(io, scratch, clock()), Err(-16)))?;
    require(io.load(CMD + READ) == 1)?;
    if !accepted {
        require(host.finish_sequence(token, Err(-95), clock()) == Err(-95))?;
        require(matches!(host.next_boot(io, scratch, clock()), Err(-95)))?;
        require(!host.ready && io.load(CMD + READ) == 1)?;
        return Err(-95);
    }
    host.finish_sequence(token, Ok(()), clock())?;
    require(host.next_boot(io, scratch, clock())? == BootEvent::Line { head: 1, index: 1 })?;
    require(!host.ready && io.load(CMD + READ) == 2)
}

// The EDU peer must see both complete frames before emitting any events.
// INIT_DONE alone is insufficient evidence that configuration was sent.
fn read_config(
    peer: &mut Endpoint<false>,
    io: &mut impl startup::Loader,
    scratch: &mut [u8],
) -> Result<()> {
    let platform = io.platform()?;
    require(io.load(CMD + WRITE) == 2 && io.load(MSG + WRITE) == 0)?;
    peer.receive_with(io, scratch, |p| {
        require(p.function == cold::SYSTEM && system::decode(p.payload) == Some(platform.system))
    })?;
    peer.receive_with(io, scratch, |p| {
        require(p.function == cold::REGISTRY && registry::matches(p.payload, &cold::OPTIONS))
    })
}

// Independent synthetic response. Sparse GPCs and a protected region at
// either end. The malformed variant overlaps the first region by one byte.
pub(super) fn static_body(body: &mut [u8; info::BYTES], p: cold::Platform, overlap: bool) {
    body.fill(0);
    body[292] = 5;
    body[300] = 3;
    body[312] = 2;
    body[316] = 7;
    body[840] = 3;
    let low = 1u64 << 20;
    body[856..864].copy_from_slice(&(low - 1).to_le_bytes());
    body[878] = 1;
    body[896..904].copy_from_slice(&(low - u64::from(overlap)).to_le_bytes());
    body[904..912].copy_from_slice(&p.first_reserved.wrapping_sub(1).to_le_bytes());
    body[944..952].copy_from_slice(&p.first_reserved.to_le_bytes());
    body[952..960].copy_from_slice(&p.fb.wrapping_sub(1).to_le_bytes());
    body[974] = 1;
    body[1752..1760].copy_from_slice(&p.fb.to_le_bytes());
    body[2088..2096].copy_from_slice(&0x1_0000_1000u64.to_le_bytes());
    body[2096..2104].copy_from_slice(&0x2_0000_2000u64.to_le_bytes());
    body[2152] = 1;
    body[2156] = 2;
    body[2160] = 3;
}

fn discover(
    host: &mut Session,
    peer: &mut Endpoint<false>,
    io: &mut impl startup::Loader,
    scratch: &mut [u8],
    overlap: bool,
    clock: impl Fn() -> u64,
) -> Result<()> {
    let (wire, spare) = scratch.split_at_mut_checked(packet::MAX_WIRE).ok_or(SIZE)?;
    let body = spare.first_chunk_mut::<{ info::BYTES }>().ok_or(SIZE)?;
    body.fill(0);
    let start = clock();
    host.call(
        io,
        wire,
        info::GET,
        body,
        start,
        start.checked_add(5_000_000_000).ok_or(IO)?,
    )?;
    let request = peer.receive(io, wire)?;
    require(request.sequence == 2 && request.function == info::GET && request.payload == body)?;
    let platform = io.platform()?;
    static_body(body, platform, overlap);
    peer.send(io, wire, info::GET, 0, body)?;
    if overlap {
        let before = io.load(CMD + READ);
        require(matches!(host.poll(io, wire, clock()), Err(BAD)))?;
        require(host.info.is_none() && host.pending.is_some() && io.load(CMD + READ) == before)?;
        return Err(BAD);
    }
    require(host.poll(io, wire, clock())?.function == info::GET)?;
    let value = host.info.ok_or(IO)?;
    require(
        value.gpc_mask == 5
            && value.tpcs == 5
            && value.regions == 3
            && value.candidate_bytes == platform.first_reserved.checked_sub(1 << 20).ok_or(IO)?
            && value.handles == [1, 2, 3]
            && value.bar_pde == [0x1_0000_1000, 0x2_0000_2000],
    )
}

// Short exchange for a freshly prepared, empty EDU image. The epoch is
// part of this private test RPC's payload, not a generic R535 replay guard.
pub(super) fn exchange(
    io: &mut impl startup::Loader,
    scratch: &mut [u8],
    metadata: u64,
    epoch: u64,
    mode: u32,
    clock: impl Fn() -> u64,
) -> Result<()> {
    if epoch == 0 || mode > 8 || scratch.len() != SCRATCH {
        return Err(-22);
    }
    let mut host = Session::default();
    let mut peer = Endpoint::<false>::default();
    let boot_until = clock().checked_add(5_000_000_000).ok_or(IO)?;
    host.launch(io, scratch, epoch, metadata, clock(), boot_until)?;
    read_config(&mut peer, io, scratch)?;
    require(host.next_boot(io, scratch, clock()) == Err(AGAIN))?;
    if matches!(mode, 4 | 5 | 7 | 8) {
        early(&mut host, &mut peer, io, scratch, mode.min(7), &clock)?;
    } else {
        peer.send(io, scratch, INIT_DONE, 0, &[0; 4])?;
    }
    require(host.next_boot(io, scratch, clock())? == BootEvent::Ready)?;
    // In mode 1 C must have damaged INIT_DONE. A clean boot is a test failure.
    require(mode != 1)?;
    discover(&mut host, &mut peer, io, scratch, mode == 8, &clock)?;

    let start = clock();
    let budget = if mode == 2 { 1_000_000 } else { 5_000_000_000 };
    let deadline = start.checked_add(budget).ok_or(IO)?;
    host.call(io, scratch, TEST_RPC, &epoch.to_le_bytes(), start, deadline)?;
    let request = peer.receive(io, scratch)?;
    if request.function != TEST_RPC || request.result != REQUEST_RESULT {
        return Err(BAD);
    }
    let received = u64::from_le_bytes(request.payload.try_into().map_err(|_| BAD)?);
    if received != epoch {
        return Err(BAD);
    }
    if mode == 2 {
        // The EDU round trip on CMD must actually exhaust the 1 ms budget.
        // A frozen clock or an early poll fails this test without spinning.
        require(matches!(host.poll(io, scratch, clock()), Err(TIMEOUT)))?;
    }
    // A valid seq=2 and checksum, but the previous (nonzero) generation.
    if mode == 6 {
        // A duplicate completion cannot serve as a response to TEST_RPC.
        peer.send(io, scratch, INIT_DONE, 0, &[0; 4])?;
        require(matches!(host.poll(io, scratch, clock()), Err(BAD)))?;
        require(host.pending.is_some() && io.load(CMD + READ) == 2)?;
        return Err(BAD);
    }
    let echo = match (mode, received) {
        (3, 1) => u64::MAX,
        (3, n) => n.wrapping_sub(1),
        _ => received,
    };
    peer.send(io, scratch, TEST_RPC, 0, &echo.to_le_bytes())?;
    if mode == 2 {
        require(matches!(host.poll(io, scratch, clock()), Err(TIMEOUT)))?;
        require(host.pending.is_some() && io.load(CMD + READ) == 2 && io.load(MSG + WRITE) == 3)?;
        return Err(TIMEOUT);
    }

    let reply = host.poll(io, scratch, clock())?;
    if reply.function != TEST_RPC || reply.result != 0 || reply.payload.len() != 8 {
        return Err(BAD);
    }
    if reply.payload != epoch.to_le_bytes() {
        return Err(-116); // ESTALE
    }
    let consumed = if mode == 7 { 5 } else { 3 };
    require(host.pending.is_none() && io.load(CMD + READ) == consumed && io.load(MSG + READ) == 4)?;
    let config = host.info.ok_or(IO)?;
    let valid = host.regions.get(..config.usable).ok_or(BAD)?;
    // No pending RPC uses scratch after the echo. Reuse its CPU storage.
    let memory = crate::vram_lab::exercise(valid, io.owner() as u64, epoch, scratch)?;
    io.record(config, memory);
    Ok(())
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
        fn gcl_gsp_platform(ctx: *mut c_void, words: *mut u64) -> i32;
        fn gcl_gsp_record(
            ctx: *mut c_void,
            mask: u32,
            tpcs: u32,
            regions: u32,
            bytes: u64,
            memory: *const u64,
        );
        fn gcl_gsp_begin(ctx: *mut c_void, low: u32, high: u32) -> i32;
    }

    struct Bus(*mut c_void);
    impl startup::Loader for Bus {
        fn record(&mut self, snapshot: info::Info, memory: crate::vram_lab::Report) {
            let totals = [
                memory.free,
                memory.tables,
                memory.copied,
                memory.channel.submitted,
                memory.channel.retired,
                memory.channel.bytes,
                memory.channel.fence,
            ];
            // SAFETY: C copies seven scalars synchronously, no DMA addresses.
            unsafe {
                gcl_gsp_record(
                    self.0,
                    snapshot.gpc_mask,
                    snapshot.tpcs,
                    snapshot.regions,
                    snapshot.candidate_bytes,
                    totals.as_ptr(),
                )
            };
        }
        fn platform(&self) -> Result<cold::Platform> {
            let mut words = [0u64; 7];
            // SAFETY: the EDU binding writes seven host-endian words synchronously.
            let rc = unsafe { gcl_gsp_platform(self.0, words.as_mut_ptr()) };
            if rc != 0 {
                return Err(rc);
            }
            let [bar0, bar1, bar3, bdf, max_user_va, fb, first_reserved] = words;
            Ok(cold::Platform {
                system: system::System {
                    bar0,
                    bar1,
                    bar3,
                    bdf: u32::try_from(bdf).map_err(|_| BAD)?,
                    max_user_va,
                },
                fb,
                first_reserved,
            })
        }
        fn launch(&mut self, low: u32, high: u32) -> Result<()> {
            // SAFETY: live, exclusive EDU fixture with validated mappings.
            let code = unsafe { gcl_gsp_begin(self.0, low, high) };
            if code == 0 { Ok(()) } else { Err(code) }
        }
    }
    impl Transport for Bus {
        fn owner(&self) -> usize {
            self.0.addr()
        }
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
    /// A live serialized EDU context, freshly initialized rings and an
    /// exclusive, initialized CPU-only scratch allocation for the whole call.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_gsp_exchange(
        ctx: *mut c_void,
        buf: *mut u8,
        len: usize,
        epoch: u64,
        mode: u32,
        metadata: u64,
    ) -> i32 {
        if ctx.is_null()
            || buf.is_null()
            || len != SCRATCH
            || (buf as usize).checked_add(len).is_none()
        {
            return -22;
        }
        // SAFETY: fixed size, exclusive CPU allocation per contract.
        let scratch = unsafe { core::slice::from_raw_parts_mut(buf, len) };
        // SAFETY: Linux supplies its monotonic time source.
        match exchange(&mut Bus(ctx), scratch, metadata, epoch, mode, || unsafe {
            gcl_gsp_time()
        }) {
            Ok(()) => 0,
            Err(e) => e,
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
