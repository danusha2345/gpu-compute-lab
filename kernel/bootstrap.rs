// SPDX-License-Identifier: GPL-2.0-only
//! Serialized lifetime of one device's boot allocations. There is no
//! machine-wide allocator, generation counter, or implicit device choice.
//! The only adapter in this build is the opt-in EDU fixture.
const BUSY: i32 = -16;
const IO: i32 = -5;
const OVERFLOW: i32 = -75;
type Result<T> = core::result::Result<T, i32>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
enum Step {
    Image = 1,
    Staging,
    Queues,
    Link,
    Readback,
    Handshake,
    Recheck,
}
use Step::*;
const STEPS: [Step; 7] = [Image, Staging, Queues, Link, Readback, Handshake, Recheck];

trait Resources {
    // An allocation step may have acquired only a prefix when it fails.
    // Keep its exact inventory until release, including that partial prefix.
    fn enter(&mut self, step: Step, epoch: u64, fault: u32) -> Result<()>;
    // Confirm device idle AND completion of its last interrupt before reuse.
    fn drain(&mut self) -> Result<()>;
    fn release(&mut self, step: Step);
    fn report(&mut self, epoch: u64, fault: u32, status: i32, retained: bool) -> Result<()>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    Ready,
    Retained,
}

struct Boot<T> {
    io: T,
    epoch: u64,
    state: State,
    last: Option<Step>,
}

impl<T: Resources> Boot<T> {
    fn new(io: T) -> Self {
        Self {
            io,
            epoch: 0,
            state: State::Idle,
            last: None,
        }
    }

    // Both success and a failed acquisition end up here. On uncertain
    // ownership no mapping is recycled and the device cannot start again.
    fn unwind(&mut self, step: Step) -> Result<()> {
        self.state = State::Retained;
        self.io.drain()?;
        for held in [Queues, Staging, Image] {
            if held <= step {
                self.io.release(held);
            }
        }
        self.state = State::Idle;
        Ok(())
    }

    fn start(&mut self, fault: u32) -> Result<u64> {
        if self.state != State::Idle {
            return Err(BUSY);
        }
        self.epoch = self.epoch.checked_add(1).ok_or(OVERFLOW)?;
        for step in STEPS {
            self.last = Some(step);
            if let Err(code) = self.io.enter(step, self.epoch, fault) {
                self.unwind(step)?;
                return Err(code);
            }
        }
        self.state = State::Ready;
        Ok(self.epoch)
    }

    fn stop(&mut self, epoch: u64) -> Result<()> {
        if self.state != State::Ready || epoch != self.epoch {
            return Err(BUSY);
        }
        self.unwind(Recheck)
    }

    // Guest fault schedule. Match the failing step as well as errno, so
    // incidental failures cannot stand in for the intended injection.
    fn exercise(&mut self) -> Result<()> {
        for (fault, step, expected) in [
            (1, Image, -12),
            (2, Staging, -12),
            (3, Queues, -12),
            (4, Link, -22),
            (5, Readback, -110),
            (6, Handshake, -74),
            (7, Handshake, -110),
            (8, Handshake, -116),
            (9, Handshake, -74),   // truncated sequencer program
            (10, Handshake, -95),  // unsupported sequencer operation
            (11, Handshake, -74),  // duplicate INIT_DONE
            (12, Handshake, -5),   // fail staging the registry frame
            (13, Handshake, -116), // platform changed before publication
            (14, Handshake, -74),  // overlapping framebuffer regions
            (0, Recheck, 0),
            (0, Recheck, 0),
        ] {
            let result = self.start(fault).and_then(|epoch| self.stop(epoch));
            let code = result.err().unwrap_or(0);
            self.io
                .report(self.epoch, fault, code, self.state == State::Retained)?;
            if self.state != State::Idle || self.last != Some(step) || code != expected {
                return Err(IO);
            }
        }
        Ok(())
    }
}

#[cfg(not(test))]
mod linux {
    use super::*;
    use core::ffi::c_void;
    unsafe extern "C" {
        fn gcl_boot_step(ctx: *mut c_void, step: u32, epoch: u64, fault: u32) -> i32;
        fn gcl_boot_drain(ctx: *mut c_void) -> i32;
        fn gcl_boot_release(ctx: *mut c_void, step: u32);
        fn gcl_boot_report(ctx: *mut c_void, epoch: u64, fault: u32, rc: i32, retained: u32)
        -> i32;
    }
    struct Edu(*mut c_void);
    fn status(rc: i32) -> Result<()> {
        if rc == 0 { Ok(()) } else { Err(rc) }
    }
    impl Resources for Edu {
        fn enter(&mut self, step: Step, epoch: u64, fault: u32) -> Result<()> {
            // SAFETY: the probe owns this context for the whole exercise.
            status(unsafe { gcl_boot_step(self.0, step as u32, epoch, fault) })
        }
        fn drain(&mut self) -> Result<()> {
            // SAFETY: device, mappings and IRQ handler are still live.
            status(unsafe { gcl_boot_drain(self.0) })
        }
        fn release(&mut self, step: Step) {
            // SAFETY: successful drain and reverse order enforced in unwind.
            unsafe { gcl_boot_release(self.0, step as u32) }
        }
        fn report(&mut self, epoch: u64, fault: u32, rc: i32, retained: bool) -> Result<()> {
            // SAFETY: reads counters only, no dereference of released pages.
            status(unsafe { gcl_boot_report(self.0, epoch, fault, rc, retained as u32) })
        }
    }
    /// # Safety
    /// Pass the exclusive live EDU context from its synchronous PCI probe.
    /// It must outlive all callbacks and retain DMA on a failed drain.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_boot_lab(ctx: *mut c_void) -> i32 {
        if ctx.is_null() {
            return -22;
        }
        Boot::new(Edu(ctx)).exercise().err().unwrap_or(0)
    }
}

#[cfg(test)]
#[path = "bootstrap_tests.rs"]
mod tests;
