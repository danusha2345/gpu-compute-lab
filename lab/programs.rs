//! Guest-only program, FIFO and cross-queue completion checks. Each queue
//! owns its buffers. No data is transported by the dependency itself.
#[path = "pipeline.rs"]
mod pipeline;
use super::app_queues::native_queue::{
    BinaryOp::*,
    Buffer,
    Instruction::{self, Binary, Imm, Return},
    Program, Queue,
};
use std::{
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::FileTypeExt,
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(5);
const SIZE: usize = 16_384;
const WORDS: u64 = 2051;
const BYTES: u64 = 4 * WORDS;
const SRC: u64 = 4092;
const DST: u64 = 8;
const COPY: u64 = 19;
const FIRST: &[Instruction] = &[
    Imm(2, 0x9e37_79b1),
    Binary(Mul, 3, 0, 2),
    Binary(Add, 3, 3, 1),
    Imm(4, 0x1357_9bdf),
    Binary(Sub, 3, 3, 4),
    Binary(Rotr, 5, 3, 1),
    Binary(Xor, 5, 5, 0),
    Return(5),
];
const SECOND: &[Instruction] = &[
    Imm(2, 0x8000_0000),
    Binary(Lt, 2, 0, 2),
    Binary(Shl, 3, 0, 1),
    Binary(Shr, 4, 0, 1),
    Imm(5, 0xf0f0_0f0f),
    Binary(And, 3, 3, 5),
    Binary(Or, 4, 4, 3),
    Binary(Xor, 6, 0, 1),
    Binary(Or, 6, 6, 7),
    Binary(Select, 2, 4, 6),
    Return(2),
];

fn first(x: u32, i: u32) -> u32 {
    x.wrapping_mul(0x9e37_79b1)
        .wrapping_add(i)
        .wrapping_sub(0x1357_9bdf)
        .rotate_right(i)
        ^ x
}
fn second(x: u32, i: u32) -> u32 {
    if x < 0x8000_0000 {
        (x.wrapping_shl(i) & 0xf0f0_0f0f) | x.wrapping_shr(i)
    } else {
        x ^ i
    }
}
fn check(ok: bool, why: &str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(why))
    }
}
fn errno<T: std::fmt::Debug>(name: &str, result: io::Result<T>, expected: i32) -> io::Result<()> {
    match result {
        Err(e) if e.raw_os_error() == Some(expected) => Ok(()),
        got => Err(io::Error::other(format!(
            "{name}: expected errno {expected}, got {got:?}"
        ))),
    }
}

fn load_second(q: &mut Queue) -> io::Result<Program> {
    // Exercise the public file loader in the disposable guest's RAM filesystem.
    let path = format!("/gcl-program-{}.bin", std::process::id());
    let mut file = File::create_new(&path)?;
    let result = (|| {
        for &instruction in SECOND {
            file.write_all(&instruction.encode()?)?;
        }
        q.load_file(&path)
    })();
    drop(file);
    fs::remove_file(path)?;
    result
}

struct Client {
    q: Queue,
    x: Buffer,
    y: Buffer,
    z: Buffer,
    input: Vec<u8>,
}
impl Client {
    fn new(path: &str, seed: u32) -> io::Result<Self> {
        let mut q = Queue::open(path, 3 * SIZE as u64)?;
        let x = q.alloc(SIZE as u64)?;
        let y = q.alloc(SIZE as u64)?;
        let z = q.alloc(SIZE as u64)?;
        let input = (0..SIZE as u32 / 4)
            .flat_map(|n| (n.wrapping_mul(0x84a4_13b9) ^ seed).to_le_bytes())
            .collect::<Vec<_>>();
        q.write(x, 0, &input)?;
        q.write(y, 0, &[0xa5; SIZE])?;
        q.write(z, 0, &[0x6b; SIZE])?;
        Ok(Self { q, x, y, z, input })
    }

    fn compute(&mut self, program: Program) -> io::Result<u64> {
        let job = self.q.dispatch(program, self.x, SRC, self.y, DST, WORDS)?;
        let copy = self.q.copy(self.y, DST, self.z, COPY, BYTES)?;
        check(copy == job + 1, "dispatch order")?;
        Ok(copy)
    }

    fn copy(&mut self) -> io::Result<u64> {
        self.q.copy(self.x, SRC, self.z, COPY, BYTES)
    }

    fn waiting(&mut self, pending: u64) -> io::Result<()> {
        let status = self.q.status()?;
        let stats = self.q.stats()?;
        check(
            status.completed == 0
                && status.pending == pending
                && status.bytes == 0
                && stats.computed_words == 0
                && stats.timeouts == 0,
            "work escaped a pending dependency",
        )
    }

    // Independent arithmetic, including global indices beyond page zero,
    // and a full comparison of both inactive tails and the source.
    fn verify(&mut self, program: Option<fn(u32, u32) -> u32>) -> io::Result<()> {
        let mut y = vec![0xa5; SIZE];
        let mut z = vec![0x6b; SIZE];
        for i in 0..WORDS as usize {
            let pos = SRC as usize + i * 4;
            let x = u32::from_le_bytes(self.input[pos..pos + 4].try_into().unwrap());
            let value = program.map_or(x, |f| f(x, i as u32)).to_le_bytes();
            if program.is_some() {
                let start = DST as usize + i * 4;
                y[start..start + 4].copy_from_slice(&value);
            }
            let start = COPY as usize + i * 4;
            z[start..start + 4].copy_from_slice(&value);
        }
        let mut got = vec![0; SIZE];
        for (buf, want) in [(self.x, &self.input), (self.y, &y), (self.z, &z)] {
            self.q.read(buf, 0, &mut got)?;
            check(got == *want, "program result, copy or guard mismatch")?;
        }
        Ok(())
    }
}

fn failed_wait(b: &mut Client, job: u64) -> io::Result<()> {
    errno("canceled producer", b.q.wait(job, TIMEOUT), 125)?;
    errno("latched dependency error", b.q.status(), 125)?;
    check(b.q.reset()? == 2, "lost canceled jobs")?;
    b.verify(Some(second))
}

fn chain(path: &str) -> io::Result<()> {
    let mut a = Client::new(path, 0x1256_7813)?;
    let mut b = Client::new(path, 0xfedc_ba98)?;
    let mut c = Client::new(path, 0x47df_1344)?;
    // All invalid programs below have a valid frame size and reach the driver.
    for bad in [
        [13, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 8, 0, 0, 0, 0, 0],
        [0, 1, 0, 0, 0, 0, 0, 0],
        [1, 0, 0, 0, 0, 0, 0, 0],
    ] {
        errno("malformed program", a.q.load(&bad), 22)?;
    }
    errno("early return", a.q.load(&[0; 16]), 22)?;
    let pa = a.q.load_instructions(FIRST)?;
    let pb = load_second(&mut b.q)?;
    let aj = a.compute(pa)?;
    errno("future dependency", b.q.wait_for(&a.q, aj + 1), 22)?;
    b.q.wait_for(&a.q, aj)?;
    let bj = b.compute(pb)?;
    c.q.wait_for(&b.q, bj)?;
    let cj = c.copy()?;
    check((aj, bj, cj) == (2, 3, 2), "incorrect FIFO IDs")?;
    errno("producer program busy", a.q.unload(pa), 16)?;
    errno("blocked program busy", b.q.unload(pb), 16)?;
    c.q.run()?;
    b.q.run()?;
    std::thread::sleep(Duration::from_millis(85));
    a.waiting(2)?;
    b.waiting(3)?;
    c.waiting(2)?;
    a.q.run()?;
    c.q.wait(cj, TIMEOUT)?;
    b.q.wait(bj, TIMEOUT)?;
    a.q.wait(aj, TIMEOUT)?;
    a.verify(Some(first))?;
    b.verify(Some(second))?;
    c.verify(None)?;
    for (q, words) in [(&mut a.q, WORDS), (&mut b.q, WORDS), (&mut c.q, 0)] {
        let stats = q.stats()?;
        let status = q.status()?;
        check(
            stats.computed_words == words
                && stats.timeouts == 0
                && status.pending == 0
                && status.bytes == BYTES,
            "invalid chained accounting",
        )?;
    }
    a.q.unload(pa)?;
    let replacement = a.q.load_instructions(FIRST)?;
    errno("stale program", a.compute(pa), 116)?;
    a.q.unload(replacement)?;
    println!("GCL_PROGRAMS_CHAIN_OK words={WORDS} copies=3 waits=2 blocked_ms=85 guards=1");

    // Work that completed before importing stays complete after producer reset.
    let proof = b.q.wait_for(&a.q, aj)?;
    check(a.q.reset()? == 0, "completed source was canceled")?;
    b.q.run()?;
    b.q.wait(proof, TIMEOUT)?;
    errno("stale dependency", b.q.wait_for(&a.q, aj), 116)?;

    // An unresolved wait and its dependent copy must both be canceled.
    let blocked = a.copy()?;
    b.q.wait_for(&a.q, blocked)?;
    let tail = b.copy()?;
    b.q.run()?;
    check(a.q.reset()? == 1, "producer pending job survived reset")?;
    failed_wait(&mut b, tail)?;

    // Two imports from one producer epoch, one completed and one unresolved.
    let finished = a.copy()?;
    a.q.run()?;
    a.q.wait(finished, TIMEOUT)?;
    let proven = c.q.wait_for(&a.q, finished)?;
    let abandoned = a.copy()?;
    b.q.wait_for(&a.q, abandoned)?;
    let tail = b.copy()?;
    b.q.run()?;
    drop(a);
    failed_wait(&mut b, tail)?;
    c.q.run()?;
    c.q.wait(proven, TIMEOUT)?;
    c.verify(None)?;

    // Both buffers and the loaded program survive the consumer's resets.
    let resumed = b.compute(pb)?;
    b.q.run()?;
    b.q.wait(resumed, TIMEOUT)?;
    b.verify(Some(second))?;
    b.q.unload(pb)?;
    let stats = b.q.stats()?;
    check(
        stats.epoch == 3
            && stats.canceled == 4
            && stats.timeouts == 0
            && stats.computed_words == 2 * WORDS
            && b.q.status()?.bytes == 2 * BYTES,
        "consumer recovery accounting",
    )?;
    println!("GCL_PROGRAMS_CANCEL_OK reset=1 close=1 preserved=2 recovered=1 canceled=4");
    Ok(())
}

// The topology is A -> B -> A, but job IDs are strictly causal. A WAIT
// on a not-yet-issued ID must never get into a queue, even when full.
fn fanout(path: &str) -> io::Result<()> {
    let mut a = Client::new(path, 17)?;
    let mut b = Client::new(path, 19)?;
    let mut c = Client::new(path, 23)?;
    let origin = a.copy()?;
    for _ in 0..8 {
        b.q.wait_for(&a.q, origin)?;
    }
    errno("full wait queue", b.q.wait_for(&a.q, origin), 28)?;
    let join = a.q.wait_for(&b.q, 8)?;
    let end = c.q.wait_for(&a.q, join)?;
    c.q.run()?;
    b.q.run()?;
    a.q.run()?;
    c.q.wait(end, TIMEOUT)?;
    a.q.wait(join, TIMEOUT)?;
    b.q.wait(8, TIMEOUT)?;
    a.verify(None)?;

    // A lost completion must propagate through both consumers, yet the
    // completed prefix remains usable. No consumer should time out itself.
    let program = a.q.load_instructions(FIRST)?;
    let lost = a.compute(program)?;
    a.q.stall_after(1)?;
    let dependent = b.q.wait_for(&a.q, lost)?;
    let tail = c.q.wait_for(&b.q, dependent)?;
    b.q.run()?;
    c.q.run()?;
    a.q.run()?;
    errno("producer timeout", a.q.wait(lost, TIMEOUT), 110)?;
    errno("propagation", c.q.wait(tail, TIMEOUT), 125)?;
    errno("first consumer", b.q.wait(dependent, TIMEOUT), 125)?;
    check(
        b.q.stats()?.timeouts == 0 && c.q.stats()?.timeouts == 0,
        "spurious watchdog",
    )?;
    check(
        b.q.reset()? == 1 && c.q.reset()? == 1,
        "consumer cancellation",
    )?;
    errno("rejected late import", b.q.wait_for(&a.q, lost), 125)?;
    let proof = b.q.wait_for(&a.q, origin)?;
    check(a.q.reset()? == 2, "producer suffix")?;
    b.q.run()?;
    b.q.wait(proof, TIMEOUT)?;
    let replay = a.compute(program)?;
    a.q.run()?;
    a.q.wait(replay, TIMEOUT)?;
    a.verify(Some(first))?;
    a.q.unload(program)?;
    println!("GCL_PROGRAMS_FANOUT_OK depth=8 rejection=1 propagated=2 producer_timeout=1");
    Ok(())
}

fn cross(first: &str, other: &str) -> io::Result<()> {
    let mut a = Client::new(first, 0x1658_39de)?;
    let mut b = Client::new(other, 0x6842_139e)?;
    let job = a.copy()?;
    b.q.wait_for(&a.q, job)?;
    let last = b.copy()?;
    b.q.run()?;
    std::thread::sleep(Duration::from_millis(10));
    b.waiting(2)?;
    a.q.run()?;
    b.q.wait(last, TIMEOUT)?;
    a.q.wait(job, TIMEOUT)?;
    a.verify(None)?;
    b.verify(None)?;
    check(
        a.q.status()?.bytes == BYTES && b.q.status()?.bytes == BYTES,
        "cross-device byte totals",
    )?;
    println!("GCL_PROGRAMS_CROSS_OK devices=2 waits=1 shared_bytes=0");
    Ok(())
}

pub(super) fn run() -> io::Result<()> {
    check(
        fs::read_to_string("/proc/cmdline")?
            .split_whitespace()
            .any(|s| s == "gcl_apps=1"),
        "programs requires the isolated guest",
    )?;
    let mut paths = Vec::new();
    for item in fs::read_dir("/dev")? {
        let item = item?;
        if let Some(name) = item.file_name().to_str()
            && name.starts_with("gcl-vgpu-")
            && item.file_type()?.is_char_device()
        {
            paths.push(format!("/dev/{name}"));
        }
    }
    paths.sort();
    let main = paths
        .first()
        .ok_or_else(|| io::Error::other("no guest endpoint"))?;
    chain(main)?;
    fanout(main)?;
    if let Some(other) = paths.get(1) {
        cross(main, other)?;
    } else {
        println!("GCL_PROGRAMS_CROSS_SKIP reason=single_endpoint");
    }
    pipeline::run(main, paths.get(1).map(String::as_str))?;
    println!("GCL_PROGRAMS_OK queues=3 programs=2 opcodes=13");
    Ok(())
}
