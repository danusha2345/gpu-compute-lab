//! Two real guest processes, independent opens on one virtio GPU endpoint.
//! This client checks the GCL6 fd protocol and data, never submits raw GPU work.
#[path = "../src/native_queue.rs"]
pub(crate) mod native_queue;
#[path = "recovery.rs"]
pub(crate) mod recovery;
use super::{EBUSY, EINVAL, empty, expect_errno};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::FileTypeExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const PAGE: usize = 4096;
const SIZE: usize = 16 * PAGE;
const CAPACITY: u64 = 2 * SIZE as u64;
const TAG: u64 = u64::from_le_bytes(*b"GCL6COPY");
const INIT: u64 = 1;
const ALLOC: u64 = 2;
const FREE: u64 = 3;
const PUT: u64 = 4;
const GET: u64 = 5;
const COPY: u64 = 6;
const STEP: u64 = 7;
const RUN: u64 = 8;
const ENOSPC: i32 = 28;
const ESTALE: i32 = 116;

// The second request overwrites part of the first. The final destination
// byte is deliberately untouched. A zero-byte request still consumes a slot.
type Jobs = [(usize, usize, usize); 8];
fn jobs(worker: bool) -> Jobs {
    [
        (4091, 521, if worker { 41013 } else { 45073 }),
        (1999, 6000, 4129),
        (90, 50003, 0),
        (17, 46001, 1),
        (11, 47103, 4097),
        (53124, 51999, 97),
        (61000, 55400, 3601),
        (SIZE - 257, SIZE - 258, 257),
    ]
}

fn check(ok: bool, why: &str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(why))
    }
}

fn endpoint() -> io::Result<String> {
    check(
        fs::read_to_string("/proc/cmdline")?
            .split_whitespace()
            .any(|s| s == "gcl_apps=1"),
        "app-queues requires the isolated guest",
    )?;
    let mut paths = Vec::new();
    for item in fs::read_dir("/dev")? {
        let entry = item?;
        if let Some(name) = entry.file_name().to_str()
            && name.starts_with("gcl-vgpu-")
            && entry.file_type()?.is_char_device()
        {
            paths.push(format!("/dev/{name}"));
        }
    }
    paths
        .into_iter()
        .min()
        .ok_or_else(|| io::Error::other("missing multi endpoint"))
}

fn frame(op: u64, args: &[u64], bytes: &[u8]) -> Vec<u8> {
    let mut request = vec![0; 64];
    for (field, word) in request
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip([TAG, op].iter().chain(args))
    {
        *field = word.to_le_bytes();
    }
    request.extend_from_slice(bytes);
    request
}

type State = [u64; 5];

// Independent byte and fragment oracle. Both allocations occupy exactly
// half the heap, so both object bases are page-aligned.
#[derive(Default)]
struct Progress {
    issued: usize,
    done: usize,
    copied: usize,
    front: usize,
}

impl Progress {
    fn state(&self) -> State {
        [
            self.done,
            self.issued - self.done,
            self.copied,
            self.issued,
            self.front,
        ]
        .map(|v| v as u64)
    }

    fn advance(&mut self, jobs: &Jobs, budget: usize) -> u64 {
        for n in 0..budget {
            if self.done == self.issued {
                return n as u64;
            }
            let (src, dst, len) = jobs[self.done];
            let remaining = |base| PAGE - ((base + self.front) % PAGE);
            let step = (len - self.front).min(remaining(src)).min(remaining(dst));
            self.front += step;
            self.copied += step;
            if self.front == len {
                self.done += 1;
                self.front = 0;
            }
        }
        budget as u64
    }
}

struct App {
    fd: File,
    session: u64,
    src: u64,
    dst: u64,
    jobs: Jobs,
    progress: Progress,
}

impl App {
    fn open(path: &str, worker: bool) -> io::Result<Self> {
        let mut app = Self {
            fd: OpenOptions::new().read(true).write(true).open(path)?,
            session: 0,
            src: 0,
            dst: 0,
            jobs: jobs(worker),
            progress: Progress::default(),
        };
        app.op(INIT, &[CAPACITY], CAPACITY)?;
        app.src = app.allocate()?;
        app.dst = app.allocate()?;
        check(app.src != app.dst, "duplicate live handle")?;
        Ok(app)
    }

    fn send(&mut self, request: &[u8]) -> io::Result<()> {
        check(self.fd.write(request)? == request.len(), "short app write")
    }

    fn reject(&mut self, op: u64, args: &[u64], bytes: &[u8], errno: i32) -> io::Result<()> {
        expect_errno(
            &format!("app op={op}"),
            self.fd.write(&frame(op, args, bytes)),
            errno,
        )?;
        empty(&mut self.fd)
    }

    fn exchange(
        &mut self,
        op: u64,
        args: &[u64],
        put: &[u8],
        get: &mut [u8],
    ) -> io::Result<(u64, State)> {
        self.send(&frame(op, args, put))?;
        let mut header = [0u8; 64];
        if op == INIT {
            self.fd.read_exact(&mut header[..7])?;
            expect_errno(
                "partial app reply",
                self.fd.write(&frame(STEP, &[0], &[])),
                EBUSY,
            )?;
            self.fd.read_exact(&mut header[7..])?;
        } else {
            self.fd.read_exact(&mut header)?;
        }
        self.fd.read_exact(get)?;
        empty(&mut self.fd)?;
        let words = header.as_chunks::<8>().0;
        let [
            session,
            echoed,
            value,
            done,
            pending,
            copied,
            issued,
            progress,
        ] = std::array::from_fn(|i| u64::from_le_bytes(words[i]));
        if op == INIT {
            self.session = session;
        }
        check(
            session != 0 && session == self.session && op == echoed,
            "wrong app identity",
        )?;
        Ok((value, [done, pending, copied, issued, progress]))
    }

    fn verify(&self, op: u64, response: (u64, State), value: u64) -> io::Result<()> {
        let want = (value, self.progress.state());
        if response != want {
            return Err(io::Error::other(format!(
                "op={op} got {response:?}, expected {want:?}"
            )));
        }
        Ok(())
    }

    fn op(&mut self, op: u64, args: &[u64], value: u64) -> io::Result<()> {
        let response = self.exchange(op, args, &[], &mut [])?;
        self.verify(op, response, value)
    }

    fn allocate(&mut self) -> io::Result<u64> {
        let response = self.exchange(ALLOC, &[SIZE as u64], &[], &mut [])?;
        self.verify(ALLOC, response, response.0)?;
        check(response.0 != 0, "zero allocation handle")?;
        Ok(response.0)
    }

    fn upload(&mut self, handle: u64, bytes: &[u8]) -> io::Result<()> {
        for (i, piece) in bytes.chunks(PAGE).enumerate() {
            let len = piece.len() as u64;
            let args = [handle, (i * PAGE) as u64, len];
            let response = self.exchange(PUT, &args, piece, &mut [])?;
            self.verify(PUT, response, len)?;
        }
        Ok(())
    }

    fn compare(&mut self, handle: u64, expected: &[u8]) -> io::Result<()> {
        // Read with a different, non-page-aligned stride, including guards.
        let mut buf = [0u8; PAGE];
        for (i, piece) in expected.chunks(PAGE - 3).enumerate() {
            let offset = i * (PAGE - 3);
            let len = piece.len() as u64;
            let args = [handle, offset as u64, len];
            let out = &mut buf[..piece.len()];
            let response = self.exchange(GET, &args, &[], out)?;
            self.verify(GET, response, len)?;
            if let Some(pos) = piece.iter().zip(out).position(|(a, b)| *a != *b) {
                return Err(io::Error::other(format!(
                    "app readback differs at {}",
                    offset + pos
                )));
            }
        }
        Ok(())
    }

    fn prepare(&mut self, worker: bool) -> io::Result<()> {
        let (src, dst) = inputs(worker);
        self.upload(self.src, &src)?;
        self.upload(self.dst, &dst)?;
        self.reject(GET, &[self.src, SIZE as u64, 1], &[], EINVAL)?;
        self.reject(PUT, &[self.dst, 0, 2], &[0], EINVAL)?;
        self.reject(
            COPY,
            &[self.src, 0, self.dst, SIZE as u64 - 1, 2],
            &[],
            EINVAL,
        )?;
        self.reject(STEP, &[65], &[], EINVAL)?;
        for (s, d, n) in self.jobs {
            self.progress.issued += 1;
            self.op(
                COPY,
                &[self.src, s as u64, self.dst, d as u64, n as u64],
                self.progress.issued as u64,
            )?;
        }
        self.reject(COPY, &[self.src, 0, self.dst, 0, 1], &[], ENOSPC)?;
        for handle in [self.src, self.dst] {
            self.reject(GET, &[handle, 0, 1], &[], EBUSY)?;
            self.reject(PUT, &[handle, 0, 1], &[0], EBUSY)?;
            self.reject(FREE, &[handle], &[], EBUSY)?;
        }
        self.op(STEP, &[0], 0)
    }

    fn manual(&mut self, count: usize) -> io::Result<()> {
        let moved = self.progress.advance(&self.jobs, count);
        self.op(STEP, &[count as u64], moved)
    }

    fn asynchronous(&mut self) -> io::Result<()> {
        self.op(RUN, &[], 0)?;
        let start = Instant::now();
        while self.progress.done != self.jobs.len() {
            check(start.elapsed() < Duration::from_secs(5), "app RUN timeout")?;
            let (n, state) = self.exchange(STEP, &[0], &[], &mut [])?;
            check(n == 0, "status poll executed work")?;
            // Completion may race ahead by several chunks between snapshots.
            while state != self.progress.state() {
                check(
                    self.progress.advance(&self.jobs, 1) == 1,
                    "impossible RUN snapshot",
                )?;
            }
            if self.progress.done != self.jobs.len() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    }

    fn readback(&mut self, worker: bool) -> io::Result<()> {
        let (src, mut dst) = inputs(worker);
        for (s, d, n) in self.jobs {
            dst[d..d + n].copy_from_slice(&src[s..s + n]);
        }
        self.compare(self.src, &src)?;
        self.compare(self.dst, &dst)?;
        let old = self.dst;
        self.op(FREE, &[old], 0)?;
        self.dst = self.allocate()?;
        check(old != self.dst, "stale handle recycled")?;
        self.reject(GET, &[old, 0, 1], &[], ESTALE)?;
        dst.fill(0);
        self.compare(self.dst, &dst)
    }

    fn close_pending(mut self, worker: bool) -> io::Result<()> {
        self.progress.issued += 1;
        self.op(COPY, &[self.src, 0, self.dst, 1, SIZE as u64 - 1], 9)?;
        if worker {
            // The asynchronous worker can still be live at final close.
            self.send(&frame(RUN, &[], &[]))?;
            let mut prefix = [0; 7];
            self.fd.read_exact(&mut prefix)?;
            check(
                prefix == self.session.to_le_bytes()[..7],
                "bad pending RUN prefix",
            )?;
        }
        Ok(())
    }
}

fn inputs(worker: bool) -> (Vec<u8>, Vec<u8>) {
    let seed = if worker { 0x69 } else { 0xb7 };
    let src = (0..SIZE)
        .map(|i| (i as u8).wrapping_mul(131) ^ (i >> 8) as u8 ^ seed)
        .collect();
    (src, vec![!seed; SIZE])
}

fn transmit(out: &mut impl Write, fields: &[u64]) -> io::Result<()> {
    for value in fields {
        out.write_all(&value.to_le_bytes())?;
    }
    out.flush()
}

fn read_word(input: &mut impl Read) -> io::Result<u64> {
    let mut buf = [0; 8];
    input.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

pub(super) fn worker(path: &str) -> io::Result<()> {
    check(endpoint()? == path, "worker endpoint mismatch")?;
    let mut input = io::stdin().lock();
    let parent = read_word(&mut input)?;
    let foreign = read_word(&mut input)?;
    let mut app = App::open(path, true)?;
    check(parent != app.session, "shared session")?;
    app.reject(GET, &[foreign, 0, 1], &[], ESTALE)?;
    app.prepare(true)?;
    app.asynchronous()?;
    app.readback(true)?;
    transmit(
        &mut io::stdout().lock(),
        &[app.session, app.src, app.progress.copied as u64],
    )?;
    // Keep our verified source live until the parent rejects its handle.
    check(read_word(&mut input)? == app.session, "bad peer ACK")?;
    app.close_pending(true)
}

// Same public client an application can use, without the wire-test helpers.
fn stream_test(path: &str) -> io::Result<()> {
    use native_queue::Queue;
    let mut q = Queue::open(path, CAPACITY)?;
    match Queue::open(path, CAPACITY) {
        Err(e) if e.raw_os_error() == Some(122) => (),
        _ => return Err(io::Error::other("per-process queue limit")),
    }
    let len = (SIZE - 3) as u64;
    let a = q.alloc(len)?;
    let b = q.alloc(len)?;
    let bytes = (1usize << 23) + 73;
    let src: Vec<_> = (0..bytes)
        .map(|i| (i.wrapping_mul(83) ^ (i >> 7) ^ (i >> 16)) as u8)
        .collect();
    let mut dst = Vec::with_capacity(bytes);
    let n = q.copy_stream(a, b, src.as_slice(), &mut dst, Duration::from_secs(10))?;
    let state = q.status()?;
    let batches = n.div_ceil(len);
    check(
        n == bytes as u64
            && dst == src
            && state.bytes == n
            && state.pending == 0
            && state.completed == batches,
        "stream data or accounting",
    )?;
    q.free(a)?;
    q.free(b)?;
    drop(q);
    // The slot and process charge must become available at final close.
    let _fresh = Queue::open(path, 4096)?;
    println!("GCL_APPS_STREAM bytes={n} batches={batches} buffer={len} quota=1 reopened=1");
    Ok(())
}

pub(super) fn run() -> io::Result<()> {
    let path = endpoint()?;
    // Spawn before opening the endpoint. Only stdin/stdout pipes carry
    // the handshake, never an inherited device file description.
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--app-worker", &path])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> io::Result<()> {
        let mut tx = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("worker stdin"))?;
        let mut rx = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("worker stdout"))?;
        let mut app = App::open(&path, false)?;
        app.prepare(false)?;
        app.manual(1)?;
        check(
            app.progress.state() == [0, 8, 5, 8, 5],
            "bad first fragment",
        )?;
        println!("GCL_APPS_PAUSED endpoint={path} pending=8 progress=5");
        transmit(&mut tx, &[app.session, app.src])?;
        let peer = read_word(&mut rx)?;
        let foreign = read_word(&mut rx)?;
        let bytes = read_word(&mut rx)?;
        let total: usize = jobs(true).iter().map(|j| j.2).sum();
        check(
            peer != app.session && bytes == total as u64,
            "worker totals",
        )?;
        app.reject(GET, &[foreign, 0, 1], &[], ESTALE)?;
        app.op(STEP, &[0], 0)?;
        transmit(&mut tx, &[peer])?;
        check(child.wait()?.success(), "worker exited with error")?;
        println!("GCL_APPS_ASYNC_OK completed=8 bytes={bytes} progress_a=5");
        app.op(STEP, &[0], 0)?;
        while app.progress.done < 8 {
            app.manual(1)?;
        }
        app.readback(false)?;
        println!(
            "GCL_APPS_MANUAL_OK completed=8 bytes={} pending=0",
            app.progress.copied
        );
        app.close_pending(false)?;
        stream_test(&path)?;
        recovery::run(&path)?;
        println!(
            "GCL_APPS_OK processes=2 sessions=2 fifo=8 foreign=2 stale=2 zero_reuse=2 close_pending=2"
        );
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
