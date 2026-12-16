//! Client for a private GCL6COPY queue on a Linux guest character device.
//! Each open owns a heap and FIFO. The kernel currently executes jobs on
//! the CPU. Dropping the queue closes the session and releases its buffers.
use std::{
    fs::{File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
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
const ETIMEDOUT: i32 = 110;
const ESTALE: i32 = 116;

/// A session-local allocation. Freeing it invalidates every copy of this handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Buffer {
    session: u64,
    id: u64,
    len: u64,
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

pub struct Queue {
    fd: File,
    session: u64,
    issued: u64,
    floor: u64,
    last: Status,
    totals: Stats,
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
        if self.timed_out && !matches!(op, STATS | RESET) {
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
        let value_ok = match op {
            INIT => value == args[0] && bytes == 0,
            ALLOC => value != 0,
            PUT | GET => value == args[2],
            COPY | TRANSFORM => value == issued,
            RESET => pending == 0,
            STALL_AFTER => value == args[0],
            STATS => value == self.totals.epoch,
            _ => value == 0,
        };
        // A worker may complete a prefix before RESET takes the file lock.
        // Account for the remaining suffix from this receipt, not a prior poll.
        let outstanding = if op == RESET { value } else { pending };
        let submitted = u64::from(matches!(op, COPY | TRANSFORM));
        if session == 0
            || (op != INIT && session != self.session)
            || echoed != op
            || !value_ok
            || self.issued.checked_add(submitted) != Some(issued)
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
        let bytes = words.checked_mul(4).ok_or(ErrorKind::InvalidInput)?;
        self.check(src, src_offset, bytes)?;
        self.check(dst, dst_offset, bytes)?;
        if words == 0
            || !(src_offset | dst_offset).is_multiple_of(4)
            || (src == dst && src_offset.abs_diff(dst_offset) < bytes)
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        self.request(
            TRANSFORM,
            &[src.id, src_offset, dst.id, dst_offset, words],
            &[],
            &mut [],
        )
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

    /// A local wait timeout leaves the job queued. A worker timeout requires
    /// reset. Waiting for any job from before the last reset returns ESTALE.
    pub fn wait(&mut self, job: u64, timeout: Duration) -> io::Result<()> {
        if job == 0 || job > self.issued {
            return Err(ErrorKind::InvalidInput.into());
        }
        if job <= self.floor {
            return Err(io::Error::from_raw_os_error(ESTALE));
        }
        let start = Instant::now();
        while self.status()?.completed < job {
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            std::thread::sleep(left.min(Duration::from_millis(1)));
        }
        Ok(())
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
