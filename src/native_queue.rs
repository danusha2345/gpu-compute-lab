//! Client for a private GCL6COPY queue on a Linux guest character device.
//! Each open owns a heap and FIFO. The kernel currently replays copies on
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

/// A session-local allocation. Freeing it invalidates every copy of this handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Buffer {
    session: u64,
    id: u64,
    len: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Status {
    /// Last completed FIFO job ID, initially zero.
    pub completed: u64,
    pub pending: u64,
    /// Total bytes copied, including progress on the current job.
    pub bytes: u64,
}

pub struct Queue {
    fd: File,
    session: u64,
    issued: u64,
    last: Status,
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
            last: Status::default(),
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
            COPY => value == issued,
            _ => value == 0,
        };
        if session == 0
            || (op != INIT && session != self.session)
            || echoed != op
            || !value_ok
            || self.issued.checked_add(u64::from(op == COPY)) != Some(issued)
            || completed.checked_add(pending) != Some(issued)
            || completed < self.last.completed
            || bytes < self.last.bytes
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid GCL receipt",
            ));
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

    pub fn run(&mut self) -> io::Result<()> {
        self.request(RUN, &[], &[], &mut [])?;
        Ok(())
    }

    /// Observe the worker without advancing the FIFO from this thread.
    pub fn status(&mut self) -> io::Result<Status> {
        self.request(STEP, &[0], &[], &mut [])?;
        Ok(self.last)
    }

    /// A timeout leaves the job queued. A later wait can still succeed.
    pub fn wait(&mut self, job: u64, timeout: Duration) -> io::Result<()> {
        if job == 0 || job > self.issued {
            return Err(ErrorKind::InvalidInput.into());
        }
        let start = Instant::now();
        while self.last.completed < job && self.status()?.completed < job {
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
