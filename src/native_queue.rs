//! Client for a private GCL6COPY queue on a Linux guest character device.
//! Each open owns a heap and FIFO. The kernel currently executes jobs on
//! the CPU. Dropping the queue closes the session and releases its buffers.
use std::{
    fs::{File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    path::Path,
    time::{Duration, Instant},
};

const PAGE: usize = 4096;
const HEADER: usize = 64;
const MAGIC: u64 = u64::from_le_bytes(*b"GCL6COPY");
const INIT: u64 = 1;
const ALLOC: u64 = 2;
const FREE: u64 = 3;
const PUT: u64 = 4;
const GET: u64 = 5;
const COPY: u64 = 6;
const STEP: u64 = 7;
const RUN: u64 = 8;
const RESET: u64 = 9;
const TRANSFORM: u64 = 10;
const STALL_AFTER: u64 = 11;
const STATS: u64 = 12;
const LOAD: u64 = 13;
const UNLOAD: u64 = 14;
const DISPATCH: u64 = 15;
const WAIT: u64 = 16;
const EXPORT: u64 = 17;
const IMPORT: u64 = 18;
const REVOKE: u64 = 19;
const PIPELINE: u64 = 20;
const ARM: u64 = 21;
const MAX_PROGRAM: usize = 256 * 8;
const ETIMEDOUT: i32 = 110;
const ESTALE: i32 = 116;

/// A session-local allocation. Freeing it invalidates every copy of this handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Buffer {
    session: u64,
    id: u64,
    len: u64,
}

/// Handle to one verified program in the queue that loaded it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Program {
    session: u64,
    id: u64,
}

/// Unsigned u32 arithmetic wraps. Shift and rotation counts use five low bits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum BinaryOp {
    Add = 2,
    Sub = 3,
    Mul = 4,
    Xor = 5,
    And = 6,
    Or = 7,
    Shl = 8,
    Shr = 9,
    Rotr = 10,
    /// Unsigned comparison, producing 0 or 1.
    Lt = 11,
    /// Choose a when the old destination is nonzero, otherwise b.
    Select = 12,
}

/// One operation on eight registers. For each word r0 starts with the input,
/// r1 with its zero-based index in the job, and r2 through r7 with zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Instruction {
    /// Destination and constant.
    Imm(u8, u32),
    /// Operation, destination, source a and source b.
    Binary(BinaryOp, u8, u8, u8),
    /// Source register. Must be the last instruction.
    Return(u8),
}

impl Instruction {
    pub fn encode(self) -> io::Result<[u8; 8]> {
        let (op, dst, a, b, immediate) = match self {
            Self::Imm(dst, imm) => (1, dst, 0, 0, imm),
            Self::Binary(op, dst, a, b) => (op as u8, dst, a, b, 0),
            Self::Return(a) => (0, 0, a, 0, 0),
        };
        if dst.max(a).max(b) >= 8 {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut bytes = [op, dst, a, b, 0, 0, 0, 0];
        bytes[4..].copy_from_slice(&immediate.to_le_bytes());
        Ok(bytes)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Status {
    /// Last actually completed job. A reset can leave gaps in the IDs.
    pub completed: u64,
    pub pending: u64,
    /// Copy bytes only, including progress on the current job.
    pub bytes: u64,
}

/// Cumulative accounting for this open file, including earlier epochs.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    /// Starts at one and increases on every successful reset.
    pub epoch: u64,
    pub computed_words: u64,
    pub launches: u64,
    pub canceled: u64,
    pub timeouts: u64,
}

/// Per-open cumulative counts, retained over queue resets.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Pipeline {
    /// Maximum number of compute commands concurrently submitted.
    pub peak: u64,
    pub batches: u64,
    /// Includes published commands whose completion was lost.
    pub submitted: u64,
    pub exported_bytes: u64,
    pub imported_bytes: u64,
    /// Worker returns caused by an incomplete WAIT or IMPORT.
    pub dependency_sleeps: u64,
}

pub struct Queue {
    fd: File,
    session: u64,
    issued: u64,
    floor: u64,
    last: Status,
    totals: Stats,
    pipeline: Pipeline,
    timed_out: bool,
    failed: bool,
}

impl Queue {
    /// Open a fresh queue. Capacity is a multiple of 4096 up to 8 MiB.
    pub fn open(path: impl AsRef<Path>, capacity: u64) -> io::Result<Self> {
        if capacity == 0 || capacity > 8 << 20 || !capacity.is_multiple_of(PAGE as u64) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let fd = OpenOptions::new().read(true).write(true).open(path)?;
        #[cfg(unix)]
        if !std::os::unix::fs::FileTypeExt::is_char_device(&fd.metadata()?.file_type()) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "expected a GCL device",
            ));
        }
        let mut queue = Self {
            fd,
            session: 0,
            issued: 0,
            floor: 0,
            last: Status::default(),
            totals: Stats {
                epoch: 1,
                ..Stats::default()
            },
            pipeline: Pipeline::default(),
            timed_out: false,
            failed: false,
        };
        queue.request(INIT, &[capacity], &[], &mut [])?;
        Ok(queue)
    }

    // One write is one complete command. A rejected write creates no reply.
    // After an ambiguous transfer never retry a possibly accepted command.
    fn request(&mut self, op: u64, args: &[u64], put: &[u8], get: &mut [u8]) -> io::Result<u64> {
        if self.failed {
            return Err(io::Error::other("GCL queue lost synchronization"));
        }
        if self.timed_out && !matches!(op, STATS | PIPELINE | RESET) {
            return Err(io::Error::from_raw_os_error(ETIMEDOUT));
        }
        let mut frame = [0u8; HEADER + PAGE];
        for (dst, word) in frame[..HEADER]
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip([MAGIC, op].iter().chain(args))
        {
            *dst = word.to_le_bytes();
        }
        let n = HEADER + put.len();
        frame[HEADER..n].copy_from_slice(put);
        let sent = loop {
            match self.fd.write(&frame[..n]) {
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.raw_os_error() == Some(ETIMEDOUT) => {
                    // A rejected write has no receipt. The transport is still
                    // synchronized and this fd can be inspected and reset.
                    self.timed_out = true;
                    return Err(e);
                }
                result => break result?,
            }
        };
        self.failed = true;
        if sent != n {
            return Err(io::Error::new(ErrorKind::WriteZero, "short GCL request"));
        }
        let reply = &mut frame[..HEADER + get.len()];
        self.fd.read_exact(reply)?;
        let words = reply[..HEADER].as_chunks::<8>().0;
        let [session, echoed, value, completed, pending, bytes, issued, _] =
            std::array::from_fn(|i| u64::from_le_bytes(words[i]));
        let submitted = matches!(op, COPY | TRANSFORM | DISPATCH | WAIT | EXPORT | IMPORT);
        let value_ok = match op {
            INIT => value == args[0] && bytes == 0,
            ALLOC | LOAD => value != 0,
            PUT | GET => value == args[2],
            _ if submitted => value == issued,
            RESET => pending == 0,
            STALL_AFTER | REVOKE | ARM => value == args[0],
            STATS => value == self.totals.epoch,
            PIPELINE => value >= self.pipeline.peak,
            _ => value == 0,
        };
        // A worker may complete a prefix before RESET takes the file lock.
        // Account for the remaining suffix from this receipt, not a prior poll.
        let outstanding = if op == RESET { value } else { pending };
        if session == 0
            || (op != INIT && session != self.session)
            || echoed != op
            || !value_ok
            || self.issued.checked_add(u64::from(submitted)) != Some(issued)
            || completed.max(self.floor).checked_add(outstanding) != Some(issued)
            || completed < self.last.completed
            || (completed != self.last.completed && completed <= self.floor)
            || bytes < self.last.bytes
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid GCL receipt",
            ));
        }
        if op == RESET {
            self.totals.epoch = self
                .totals
                .epoch
                .checked_add(1)
                .ok_or(ErrorKind::InvalidData)?;
            self.totals.canceled = self
                .totals
                .canceled
                .checked_add(value)
                .ok_or(ErrorKind::InvalidData)?;
            self.floor = issued;
            self.timed_out = false;
        }
        get.copy_from_slice(&reply[HEADER..]);
        self.session = session;
        self.issued = issued;
        self.last = Status {
            completed,
            pending,
            bytes,
        };
        self.failed = false;
        Ok(value)
    }

    fn check(&self, buf: Buffer, offset: u64, len: u64) -> io::Result<()> {
        if self.timed_out {
            return Err(io::Error::from_raw_os_error(ETIMEDOUT));
        }
        if buf.session != self.session || offset > buf.len || len > buf.len - offset {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    /// Allocate exactly the requested logical byte length.
    pub fn alloc(&mut self, len: u64) -> io::Result<Buffer> {
        let id = self.request(ALLOC, &[len], &[], &mut [])?;
        Ok(Buffer {
            session: self.session,
            id,
            len,
        })
    }

    /// Buffers referenced by pending work remain busy until completion.
    pub fn free(&mut self, buf: Buffer) -> io::Result<()> {
        self.check(buf, 0, 0)?;
        self.request(FREE, &[buf.id], &[], &mut [])?;
        Ok(())
    }

    pub fn write(&mut self, buf: Buffer, mut offset: u64, data: &[u8]) -> io::Result<()> {
        self.check(buf, offset, data.len() as u64)?;
        for chunk in data.chunks(PAGE) {
            let n = chunk.len() as u64;
            self.request(PUT, &[buf.id, offset, n], chunk, &mut [])?;
            offset += n;
        }
        Ok(())
    }

    pub fn read(&mut self, buf: Buffer, mut offset: u64, out: &mut [u8]) -> io::Result<()> {
        self.check(buf, offset, out.len() as u64)?;
        for chunk in out.chunks_mut(PAGE) {
            let n = chunk.len() as u64;
            self.request(GET, &[buf.id, offset, n], &[], chunk)?;
            offset += n;
        }
        Ok(())
    }

    /// Enqueue a copy and return its ID. Call run to start the worker.
    pub fn copy(
        &mut self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        len: u64,
    ) -> io::Result<u64> {
        self.check(src, src_offset, len)?;
        self.check(dst, dst_offset, len)?;
        self.request(
            COPY,
            &[src.id, src_offset, dst.id, dst_offset, len],
            &[],
            &mut [],
        )
    }

    fn word_spans(
        &self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        words: u64,
    ) -> io::Result<()> {
        let bytes = words.checked_mul(4).ok_or(ErrorKind::InvalidInput)?;
        self.check(src, src_offset, bytes)?;
        self.check(dst, dst_offset, bytes)?;
        if words == 0
            || !(src_offset | dst_offset).is_multiple_of(4)
            || (src == dst && src_offset.abs_diff(dst_offset) < bytes)
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    /// Enqueue a transform of disjoint, word-aligned byte spans. For word i
    /// within this job, write (x * 1664525 + 1013904223) XOR i with wrapping
    /// u32 arithmetic. The index continues across page boundaries.
    pub fn transform(
        &mut self,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        words: u64,
    ) -> io::Result<u64> {
        self.word_spans(src, src_offset, dst, dst_offset, words)?;
        self.request(
            TRANSFORM,
            &[src.id, src_offset, dst.id, dst_offset, words],
            &[],
            &mut [],
        )
    }

    /// Load 1 to 256 encoded instructions. The kernel validates the program.
    pub fn load(&mut self, code: &[u8]) -> io::Result<Program> {
        if !(8..=MAX_PROGRAM).contains(&code.len()) || !code.len().is_multiple_of(8) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let id = self.request(LOAD, &[code.len() as u64], code, &mut [])?;
        Ok(Program {
            session: self.session,
            id,
        })
    }

    /// Load a raw bytecode file, reading at most one byte over the limit.
    pub fn load_file(&mut self, path: impl AsRef<Path>) -> io::Result<Program> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_PROGRAM as u64 + 1)
            .read_to_end(&mut bytes)?;
        self.load(&bytes)
    }

    pub fn load_instructions(&mut self, instructions: &[Instruction]) -> io::Result<Program> {
        if !(1..=MAX_PROGRAM / 8).contains(&instructions.len()) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut bytes = Vec::with_capacity(instructions.len() * 8);
        for &instruction in instructions {
            bytes.extend(instruction.encode()?);
        }
        self.load(&bytes)
    }

    /// A queued dispatch keeps its program busy until completion or reset.
    pub fn unload(&mut self, program: Program) -> io::Result<()> {
        if program.session != self.session {
            return Err(io::Error::from_raw_os_error(ESTALE));
        }
        self.request(UNLOAD, &[program.id], &[], &mut [])?;
        Ok(())
    }

    /// Enqueue the program with byte offsets and a count of u32 words.
    pub fn dispatch(
        &mut self,
        program: Program,
        src: Buffer,
        src_offset: u64,
        dst: Buffer,
        dst_offset: u64,
        words: u64,
    ) -> io::Result<u64> {
        if program.session != self.session {
            return Err(io::Error::from_raw_os_error(ESTALE));
        }
        self.word_spans(src, src_offset, dst, dst_offset, words)?;
        self.request(
            DISPATCH,
            &[program.id, src.id, src_offset, dst.id, dst_offset, words],
            &[],
            &mut [],
        )
    }

    /// Enqueue a FIFO dependency on a job already issued by another queue.
    /// This shares completion only. Start both queues with run. If the
    /// producer abandons that job, the consumer needs reset after ECANCELED.
    pub fn wait_for(&mut self, producer: &Queue, job: u64) -> io::Result<u64> {
        let fd = producer.fd.as_raw_fd() as u64;
        self.request(
            WAIT,
            &[fd, producer.session, producer.totals.epoch, job],
            &[],
            &mut [],
        )
    }

    /// Queue a snapshot of a nonempty byte range. Its job ID is immediately
    /// available for imports. Only one publication can be active per queue.
    pub fn export(&mut self, src: Buffer, offset: u64, len: u64) -> io::Result<u64> {
        self.check(src, offset, len)?;
        if len == 0 {
            return Err(ErrorKind::InvalidInput.into());
        }
        self.request(EXPORT, &[src.id, offset, len], &[], &mut [])
    }

    /// Queue an exact-length copy of a published snapshot. Run both queues.
    /// A producer reset or close before completion cancels the dependency.
    pub fn import(
        &mut self,
        producer: &Queue,
        job: u64,
        dst: Buffer,
        offset: u64,
        len: u64,
    ) -> io::Result<u64> {
        self.check(dst, offset, len)?;
        if len == 0 {
            return Err(ErrorKind::InvalidInput.into());
        }
        let fd = producer.fd.as_raw_fd() as u64;
        self.request(
            IMPORT,
            &[fd, producer.session, job, dst.id, offset, len],
            &[],
            &mut [],
        )
    }

    /// Prevent new imports. Accepted imports retain their references.
    pub fn revoke(&mut self, job: u64) -> io::Result<()> {
        self.request(REVOKE, &[job], &[], &mut [])?;
        Ok(())
    }

    /// Query compute submission and snapshot counters even after failure.
    pub fn pipeline(&mut self) -> io::Result<Pipeline> {
        let mut data = [0; 40];
        let peak = self.request(PIPELINE, &[], &[], &mut data)?;
        let words = data.as_chunks::<8>().0;
        let [
            batches,
            submitted,
            exported_bytes,
            imported_bytes,
            dependency_sleeps,
        ] = std::array::from_fn(|i| u64::from_le_bytes(words[i]));
        if batches < self.pipeline.batches
            || submitted < self.pipeline.submitted
            || exported_bytes < self.pipeline.exported_bytes
            || imported_bytes < self.pipeline.imported_bytes
            || dependency_sleeps < self.pipeline.dependency_sleeps
            || peak >= 8
            || batches > submitted
            || peak > submitted
        {
            self.failed = true;
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid GCL pipeline counts",
            ));
        }
        self.pipeline = Pipeline {
            peak,
            batches,
            submitted,
            exported_bytes,
            imported_bytes,
            dependency_sleeps,
        };
        Ok(self.pipeline)
    }

    pub fn run(&mut self) -> io::Result<()> {
        self.request(RUN, &[], &[], &mut [])?;
        Ok(())
    }

    /// Observe the worker without advancing the FIFO from this thread.
    pub fn status(&mut self) -> io::Result<Status> {
        self.request(STEP, &[0], &[], &mut [])?;
        Ok(self.last)
    }

    /// Cancel the pending suffix of this queue and return its job count.
    /// Existing handles survive. The written prefix of a canceled head is cleared.
    /// Every job ID from an earlier epoch becomes stale.
    pub fn reset(&mut self) -> io::Result<u64> {
        self.request(RESET, &[], &[], &mut [])
    }

    /// Read cumulative counters, including while the worker is timed out.
    pub fn stats(&mut self) -> io::Result<Stats> {
        let mut data = [0; 32];
        let epoch = self.request(STATS, &[], &[], &mut data)?;
        let words = data.as_chunks::<8>().0;
        let [computed_words, launches, canceled, timeouts] =
            std::array::from_fn(|i| u64::from_le_bytes(words[i]));
        if computed_words < self.totals.computed_words
            || launches < self.totals.launches
            || canceled != self.totals.canceled
            || timeouts < self.totals.timeouts
        {
            self.failed = true;
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid GCL statistics",
            ));
        }
        self.totals = Stats {
            epoch,
            computed_words,
            launches,
            canceled,
            timeouts,
        };
        Ok(self.totals)
    }

    /// Guest-only fault injection. Requires the module's explicit opt-in.
    #[doc(hidden)]
    pub fn stall_after(&mut self, packets: u64) -> io::Result<()> {
        self.request(STALL_AFTER, &[packets], &[], &mut [])?;
        Ok(())
    }

    /// Replace this queue's poll target and consume the ARM receipt. Use the
    /// borrowed descriptor only for readiness, never for additional I/O.
    pub fn arm(&mut self, job: u64) -> io::Result<BorrowedFd<'_>> {
        self.request(ARM, &[job], &[], &mut [])?;
        Ok(self.fd.as_fd())
    }

    /// A local wait timeout leaves the job queued. A worker timeout requires
    /// reset. Waiting for any job from before the last reset returns ESTALE.
    pub fn wait(&mut self, job: u64, timeout: Duration) -> io::Result<()> {
        if job == 0 || job > self.issued {
            return Err(ErrorKind::InvalidInput.into());
        }
        if job <= self.floor {
            return Err(io::Error::from_raw_os_error(ESTALE));
        }
        #[repr(C)]
        struct PollFd {
            fd: i32,
            events: i16,
            revents: i16,
        }
        unsafe extern "C" {
            fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
        }
        const POLLIN: i16 = 1;
        const POLLERR: i16 = 8;
        const POLLHUP: i16 = 16;
        const POLLNVAL: i16 = 32;
        let start = Instant::now();
        let mut target = PollFd {
            fd: self.arm(job)?.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        };
        loop {
            let left = timeout.saturating_sub(start.elapsed());
            let ms = left.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as i32;
            // SAFETY: one writable Linux pollfd on the stack, with the queue's
            // descriptor kept open and exclusively controlled throughout.
            let rc = unsafe { poll(&mut target, 1, ms) };
            if rc > 0 {
                if target.revents & POLLNVAL != 0 {
                    return Err(io::Error::from_raw_os_error(9));
                }
                if target.revents & POLLHUP != 0 {
                    return Err(io::Error::from_raw_os_error(19));
                }
                if target.revents & POLLIN != 0 {
                    return Ok(());
                }
                if target.revents & POLLERR != 0 {
                    self.status()?; // retrieve the latched driver errno
                }
                return Err(io::Error::other("unexpected GCL readiness"));
            }
            if rc < 0 {
                let e = io::Error::last_os_error();
                if e.kind() != ErrorKind::Interrupted {
                    return Err(e);
                }
            }
            if start.elapsed() >= timeout {
                return Err(ErrorKind::TimedOut.into());
            }
        }
    }

    /// Reuse two idle buffers and one host staging area until EOF. Timeout
    /// applies per job. On error, earlier batches may already be in output.
    pub fn copy_stream(
        &mut self,
        src: Buffer,
        dst: Buffer,
        mut input: impl Read,
        mut output: impl Write,
        timeout: Duration,
    ) -> io::Result<u64> {
        self.check(src, 0, 0)?;
        self.check(dst, 0, 0)?;
        if src == dst {
            return Err(ErrorKind::InvalidInput.into());
        }
        let limit = src.len.min(dst.len);
        let mut chunk = Vec::with_capacity(limit as usize);
        let mut total = 0u64;
        loop {
            chunk.clear();
            // read_to_end retries interrupted reads and collects short reads.
            let n = input.by_ref().take(limit).read_to_end(&mut chunk)? as u64;
            if n == 0 {
                return Ok(total);
            }
            total = total
                .checked_add(n)
                .ok_or_else(|| io::Error::other("stream length overflow"))?;
            self.write(src, 0, &chunk)?;
            let id = self.copy(src, 0, dst, 0, n)?;
            self.run()?;
            self.wait(id, timeout)?;
            self.read(dst, 0, &mut chunk)?;
            output.write_all(&chunk)?;
        }
    }
}
