// SPDX-License-Identifier: GPL-2.0-only
//! Cold R535 mailbox handoff and pre-ready events. Sequencer commands
//! remain data. Only explicit completion by the owner may unblock INIT_DONE.
use super::{
    AGAIN, BAD, CMD, INIT_DONE, LINE_INTR, MSG, PAGE, Packet, READ, Result, SLOTS, Session,
    TIMEOUT, Transport, WRITE, sequencer,
};

pub(super) const RUN_SEQUENCE: u32 = 0x1002;
const STALE: i32 = -116;

/// The transport checks the address against its own WPR allocation.
pub(crate) trait Loader: Transport {
    #[cfg(not(gcl_hardware))]
    fn record(&mut self, snapshot: super::info::Info, memory: crate::vram_lab::Report);
    fn platform(&self) -> Result<super::cold::Platform>;
    fn launch(&mut self, low: u32, high: u32) -> Result<()>;
}

/// A stopped stage whose RPCs were published to CPU-private memory.
/// owner() identifies the LibOS CPU base. Hold the stage lock throughout
/// launch_prepared, including the DMA barrier and handoff in Loader::launch.
/// The returned platform is the staged snapshot, platform() reads it anew.
#[cfg(any(test, gcl_hardware))]
pub(crate) trait PreparedLoader: Loader {
    fn prepared(&self) -> Result<super::cold::PreparedPrefix<'_>>;
}

#[derive(Default)]
pub(super) struct Startup {
    pub(super) owner: Option<usize>,
    epoch: u64,
    pub(super) deadline: Option<u64>,
    waiting: Option<Token>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
    owner: usize,
    epoch: u64,
    sequence: u32,
}

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum BootEvent<'a> {
    Ready,
    Line {
        head: u32,
        index: u32,
    },
    Sequence {
        token: Token,
        program: sequencer::Program<'a>,
    },
}

// R535 display ABI. Validate the indices without assuming a callback exists.
pub(super) fn line(packet: &Packet<'_>) -> Result<(u32, u32)> {
    let ([head, index], []) = packet.payload.as_chunks::<4>() else {
        return Err(BAD);
    };
    let (head, index) = (u32::from_le_bytes(*head), u32::from_le_bytes(*index));
    if packet.result != 0 || head >= 4 || index >= 2 {
        return Err(BAD);
    }
    Ok((head, index))
}

// R535 on GA102 also emits a header-only INIT_DONE. The legacy four-byte
// payload is the unused field in rpc_init_done_v17_00.
pub(super) fn init_payload(payload: &[u8], firmware: bool) -> bool {
    payload.len() == 4 || (firmware && payload.is_empty())
}

fn event(owner: usize, epoch: u64, p: Packet<'_>, firmware: bool) -> Result<BootEvent<'_>> {
    if p.result != 0 {
        return Err(BAD);
    }
    match p.function {
        INIT_DONE if init_payload(p.payload, firmware) => Ok(BootEvent::Ready),
        LINE_INTR => {
            let (head, index) = line(&p)?;
            Ok(BootEvent::Line { head, index })
        }
        RUN_SEQUENCE if epoch != 0 => Ok(BootEvent::Sequence {
            token: Token {
                owner,
                epoch,
                sequence: p.sequence,
            },
            program: sequencer::decode(p.payload).ok_or(BAD)?,
        }),
        _ => Err(BAD),
    }
}

pub(super) fn geometry(io: &impl Transport, base: usize) -> bool {
    [
        (0, 0),
        (4, 0x40000),
        (8, PAGE as u32),
        (12, SLOTS as u32),
        (20, 1),
        (24, READ as u32),
        (28, PAGE as u32),
    ]
    .into_iter()
    .all(|(off, want)| io.load(base + off) == want)
}

impl Session {
    pub(super) fn check_owner(&self, io: &impl Transport) -> Result<()> {
        if self.startup.owner.is_some_and(|id| id != io.owner()) {
            return Err(STALE);
        }
        Ok(())
    }

    // One launch per mapping. The enclosing Boot owner drains the device
    // before any restart, even if the loader reports a failure.
    pub(crate) fn launch(
        &mut self,
        io: &mut impl Loader,
        scratch: &mut [u8],
        epoch: u64,
        metadata: u64,
        now: u64,
        deadline: u64,
    ) -> Result<()> {
        self.check_owner(io)?;
        self.host.check(io)?;
        self.launch_with(io, epoch, metadata, now, deadline, |s, io| {
            s.preload(io, scratch, |io| io.platform())
        })
    }

    /// Adopt the exact host prefix built by gcl_gsp_host_prefix(build=1).
    /// No queue write, publish or acknowledgement is permitted here.
    #[cfg(any(test, gcl_hardware))]
    pub(crate) fn launch_prepared(
        &mut self,
        io: &mut impl PreparedLoader,
        scratch: &mut [u8],
        epoch: u64,
        metadata: u64,
        now: u64,
        deadline: u64,
    ) -> Result<()> {
        self.check_owner(io)?;
        if let Some(code) = self.host.fault {
            return Err(code);
        }
        self.launch_with(io, epoch, metadata, now, deadline, |s, io| {
            s.check_cold(io, 2)?;
            let platform = io.platform()?;
            let staged = io.prepared()?;
            if staged.platform != platform {
                return Err(STALE);
            }
            staged.verify(io.owner(), scratch)?;
            if io.platform()? != platform {
                return Err(STALE);
            }
            s.check_cold(io, 2)?;
            s.adopt_prefix(platform);
            Ok(())
        })
    }

    fn launch_with<T: Loader>(
        &mut self,
        io: &mut T,
        epoch: u64,
        metadata: u64,
        now: u64,
        deadline: u64,
        prepare: impl FnOnce(&mut Self, &mut T) -> Result<()>,
    ) -> Result<()> {
        if self.startup.deadline.is_some() {
            return Err(-16);
        }
        if epoch == 0 || metadata == 0 || !metadata.is_multiple_of(PAGE as u64) {
            return Err(-22);
        }
        if now >= deadline {
            return self.host.stop(TIMEOUT);
        }
        self.startup.owner = Some(io.owner());
        self.startup.epoch = epoch;
        self.startup.deadline = Some(deadline);
        if let Err(code) = prepare(self, io) {
            return self.host.stop(code);
        }
        if let Err(code) = io.launch(metadata as u32, (metadata >> 32) as u32) {
            return self.host.stop(code);
        }
        Ok(())
    }

    fn check_boot_time(&mut self, now: u64) -> Result<()> {
        if let Some(code) = self.host.fault {
            return Err(code);
        }
        if self.ready {
            return Err(-16);
        }
        if now >= self.startup.deadline.ok_or(-22)? {
            return self.host.stop(TIMEOUT);
        }
        Ok(())
    }

    /// One event per poll. No event extends the original deadline.
    /// An IRQ is only a wakeup hint, never proof of readiness.
    pub(crate) fn next_boot<'a>(
        &mut self,
        io: &mut impl Transport,
        scratch: &'a mut [u8],
        now: u64,
    ) -> Result<BootEvent<'a>> {
        self.check_owner(io)?;
        self.check_boot_time(now)?;
        self.host.check(io)?;
        if self.startup.waiting.is_some() {
            return Err(-16);
        }
        // Zero may indicate wrap as well as an uninitialized header.
        if self.host.tail == 0 && self.host.seen_head == 0 && io.load(MSG + WRITE) == 0 {
            return Err(AGAIN);
        }
        if !geometry(io, CMD) || !geometry(io, MSG) {
            return self.host.stop(BAD);
        }
        let owner = io.owner();
        let epoch = self.startup.epoch;
        let firmware = io.firmware();
        let value = self
            .host
            .receive_with(io, scratch, |p| event(owner, epoch, p, firmware))?;
        match value {
            BootEvent::Sequence { token, .. } => self.startup.waiting = Some(token),
            BootEvent::Ready => self.ready = true,
            BootEvent::Line { .. } => {}
        }
        Ok(value)
    }

    pub(crate) fn finish_sequence(
        &mut self,
        token: Token,
        outcome: Result<()>,
        now: u64,
    ) -> Result<()> {
        self.check_boot_time(now)?;
        if self.startup.waiting != Some(token) {
            return Err(STALE);
        }
        if let Err(code) = outcome {
            return self.host.stop(code);
        }
        self.startup.waiting = None;
        Ok(())
    }
}
