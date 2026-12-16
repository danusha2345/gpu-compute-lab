//! Public SDK tests for the guest endpoints selected in programs.
use super::{Binary, Buffer, Imm, Queue, Return, Rotr, TIMEOUT, Xor, check, errno};
use std::{io, time::Duration};

fn example(device: &str, other: &str) -> io::Result<()> {
    const WORDS: u64 = 8192;
    const BYTES: u64 = WORDS * 4;
    let mut a = Queue::open(device, 2 * BYTES)?;
    let mut b = Queue::open(other, 2 * BYTES)?;
    let src = a.alloc(BYTES)?;
    let tmp = a.alloc(BYTES)?;
    let input = b.alloc(BYTES)?;
    let out = b.alloc(BYTES)?;
    let k1 = a.load_instructions(&[Binary(Xor, 2, 0, 1), Return(2)])?;
    let k2 = b.load_instructions(&[Binary(Rotr, 2, 0, 1), Return(2)])?;
    let data: Vec<u8> = (0..WORDS as u32)
        .flat_map(|i| (i * 101 + 7).to_le_bytes())
        .collect();
    a.write(src, 0, &data)?;
    a.dispatch(k1, src, 0, tmp, 0, WORDS)?;
    let published = a.export(tmp, 0, BYTES)?;
    b.import(&a, published, input, 0, BYTES)?;
    a.revoke(published)?;
    let last = b.dispatch(k2, input, 0, out, 0, WORDS)?;
    b.run()?;
    a.run()?;
    b.wait(last, Duration::from_secs(5))?;
    let mut got = vec![0; BYTES as usize];
    b.read(out, 0, &mut got)?;
    for (i, word) in got.as_chunks::<4>().0.iter().enumerate() {
        let i = i as u32;
        let expected = ((i * 101 + 7) ^ i).rotate_right(i);
        if u32::from_le_bytes(*word) != expected {
            return Err(io::Error::other("pipeline data mismatch"));
        }
    }
    let first = a.pipeline()?;
    let second = b.pipeline()?;
    if first.exported_bytes != BYTES
        || second.imported_bytes != BYTES
        || first.peak != 7
        || second.peak != 7
        || first.submitted != 8
        || second.submitted != 8
        || first.batches != 2
        || second.batches != 2
    {
        return Err(io::Error::other("pipeline counters"));
    }
    Ok(())
}

fn batch(path: &str, stall: bool) -> io::Result<()> {
    let mut q = Queue::open(path, 65536)?;
    let x = q.alloc(32768)?;
    let y = q.alloc(32768)?;
    let mut programs = Vec::new();
    let mut input = Vec::new();
    let mut expected = Vec::new();
    for i in 1..=8u32 {
        let key = 0x9e37_79b9u32.wrapping_mul(i);
        programs.push(q.load_instructions(&[
            Imm(2, key),
            Binary(Xor, 3, 0, 2),
            Binary(Rotr, 4, 3, 1),
            Return(4),
        ])?);
        for j in 0..1024u32 {
            let value = j.wrapping_mul(0x1041_0021) ^ i;
            input.extend(value.to_le_bytes());
            expected.extend((value ^ key).rotate_right(j).to_le_bytes());
        }
    }
    q.write(x, 0, &input)?;
    let issue = |q: &mut Queue| -> io::Result<u64> {
        let mut last = 0;
        for (i, &program) in programs.iter().enumerate() {
            let pos = i as u64 * 4096;
            last = q.dispatch(program, x, pos, y, pos, 1024)?;
        }
        check(q.status()?.pending == 8, "logical depth")?;
        Ok(last)
    };
    let mut last = issue(&mut q)?;
    errno("invalid poll id", q.arm(0), 22)?;
    errno("future poll id", q.arm(last + 1), 22)?;
    if stall {
        q.stall_after(0)?;
        q.run()?;
        errno("batch watchdog", q.wait(last, TIMEOUT), 110)?;
        let p = q.pipeline()?;
        check(
            (p.peak, p.batches, p.submitted) == (7, 1, 7),
            "stalled publication",
        )?;
        check(
            q.reset()? == 8 && q.pipeline()? == p,
            "batch reset accounting",
        )?;
        errno("stale poll target", q.arm(last), 116)?;
        last = issue(&mut q)?;
        check(last == 16, "batch replay id")?;
    }
    q.run()?;
    q.wait(last, TIMEOUT)?;
    q.wait(last, Duration::ZERO)?;
    let mut got = vec![0; 32768];
    q.read(y, 0, &mut got)?;
    check(got == expected, "dispatch output by slot")?;
    q.read(x, 0, &mut got)?;
    check(got == input, "dispatch mutated input")?;
    for program in programs {
        q.unload(program)?;
    }
    let p = q.pipeline()?;
    let s = q.stats()?;
    let fault = u64::from(stall);
    check(
        (p.peak, p.batches, p.submitted) == (7, 2 + fault, 8 + 7 * fault)
            && p.exported_bytes == 0
            && p.imported_bytes == 0
            && s.computed_words == 8192
            && s.canceled == 8 * fault
            && s.timeouts == fault
            && q.status()?.bytes == 0,
        "batch totals",
    )?;
    if stall {
        println!("GCL_PIPELINE_STALL_OK submitted=7 canceled=8 recovered=8");
    } else {
        println!("GCL_PIPELINE_OK jobs=8 peak=7 batches=2 submitted=8 words=8192");
    }
    Ok(())
}

const CAP: usize = 16384;
const FROM: u64 = 4093;
const TO: u64 = 23;
const N: u64 = 8203;
const GUARD: u8 = 0xb6;

struct Endpoint {
    q: Queue,
    buf: Buffer,
}
impl Endpoint {
    fn new(path: &str) -> io::Result<Self> {
        let mut q = Queue::open(path, CAP as u64)?;
        let buf = q.alloc(CAP as u64)?;
        q.write(buf, 0, &[GUARD; CAP])?;
        Ok(Self { q, buf })
    }
    fn publish(&mut self, seed: u8) -> io::Result<(u64, Vec<u8>)> {
        let data: Vec<_> = (0..N)
            .map(|i| ((i * 251) ^ (i >> 8)) as u8 ^ seed)
            .collect();
        self.q.write(self.buf, FROM, &data)?;
        let id = self.q.export(self.buf, FROM, N)?;
        let mut expected = vec![GUARD; CAP];
        expected[TO as usize..(TO + N) as usize].copy_from_slice(&data);
        Ok((id, expected))
    }
    fn locked(&mut self, at: u64) -> io::Result<()> {
        errno("reserved read", self.q.read(self.buf, at, &mut [0]), 16)?;
        errno("reserved write", self.q.write(self.buf, at, &[1]), 16)?;
        errno("reserved free", self.q.free(self.buf), 16)
    }
    fn check_bytes(&mut self, expected: &[u8]) -> io::Result<()> {
        let mut bytes = vec![0; CAP];
        self.q.read(self.buf, 0, &mut bytes)?;
        check(bytes == expected, "snapshot payload or guard changed")
    }
    fn counts(&mut self, out: u64, input: u64) -> io::Result<()> {
        let p = self.q.pipeline()?;
        check(
            (p.exported_bytes, p.imported_bytes) == (out, input)
                && self.q.status()?.bytes == 0
                && self.q.stats()?.computed_words == 0,
            "snapshot counters",
        )
    }
}

fn exchange(origin: &str, target: &str) -> io::Result<()> {
    let mut a = Endpoint::new(origin)?;
    let mut b = Endpoint::new(target)?;
    let mut c = Endpoint::new(target)?;
    let (id, expected) = a.publish(0x37)?;
    errno("duplicate export", a.q.export(a.buf, FROM, N), 16)?;
    errno(
        "wrong snapshot length",
        b.q.import(&a.q, id, b.buf, TO, N - 1),
        22,
    )?;
    errno(
        "wrong snapshot id",
        b.q.import(&a.q, id + 1, b.buf, TO, N),
        116,
    )?;
    let early = b.q.import(&a.q, id, b.buf, TO, N)?;
    a.locked(FROM)?;
    b.locked(TO)?;
    b.q.run()?;
    let result = b.q.wait(early, Duration::from_millis(12));
    check(
        matches!(result, Err(e) if e.kind() == io::ErrorKind::TimedOut && e.raw_os_error().is_none())
            && b.q.status()?.pending == 1
            && b.q.stats()?.timeouts == 0,
        "local deadline changed the queue",
    )?;
    // Allow time for initial scheduling on slow TCG. A status query must
    // not turn a parked worker into a polling loop.
    let start = std::time::Instant::now();
    while b.q.pipeline()?.dependency_sleeps == 0 {
        check(start.elapsed() < TIMEOUT, "consumer never parked")?;
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(20));
        check(
            b.q.status()?.pending == 1 && b.q.pipeline()?.dependency_sleeps == 1,
            "spurious dependency wakeup",
        )?;
    }
    a.q.run()?;
    a.q.wait(id, TIMEOUT)?;
    // Even an import accepted after a host overwrite must see the old bytes.
    let mut changed = vec![GUARD; CAP];
    let span = FROM as usize..(FROM + N) as usize;
    changed[span.clone()].fill(0x43);
    a.q.write(a.buf, FROM, &changed[span])?;
    a.check_bytes(&changed)?;
    let late = c.q.import(&a.q, id, c.buf, TO, N)?;
    a.q.revoke(id)?;
    errno("repeat revoke", a.q.revoke(id), 116)?;
    errno(
        "import after revoke",
        c.q.import(&a.q, id, c.buf, TO, N),
        116,
    )?;
    c.q.run()?;
    c.q.wait(late, TIMEOUT)?;
    b.q.wait(early, TIMEOUT)?;
    check(
        b.q.pipeline()?.dependency_sleeps == 1,
        "extra wake before completion",
    )?;
    for dst in [&mut b, &mut c] {
        dst.check_bytes(&expected)?;
        dst.counts(0, N)?;
    }
    a.counts(N, 0)?;
    Ok(())
}

// Accepted imports for a completed publication survive both forms of
// teardown. An incomplete publication cannot expose any of its bytes.
fn release(path: &str, close: bool) -> io::Result<()> {
    let mut b = Endpoint::new(path)?;
    let mut expected = vec![GUARD; CAP];
    for completed in [true, false] {
        let mut a = Endpoint::new(path)?;
        let (id, bytes) = a.publish(if completed { 17 } else { 47 })?;
        let job = b.q.import(&a.q, id, b.buf, TO, N)?;
        if completed {
            a.q.run()?;
            a.q.wait(id, TIMEOUT)?;
            expected = bytes;
        } else {
            b.q.run()?;
        }
        if close {
            drop(a);
        } else {
            check(a.q.reset()? == u64::from(!completed), "export reset count")?;
            errno("old snapshot", b.q.import(&a.q, id, b.buf, TO, N), 116)?;
        }
        if completed {
            b.q.run()?;
            b.q.wait(job, TIMEOUT)?;
        } else {
            errno("canceled snapshot", b.q.wait(job, TIMEOUT), 125)?;
            check(
                b.q.pipeline()?.imported_bytes == N && b.q.reset()? == 1,
                "canceled snapshot accounting",
            )?;
        }
        b.check_bytes(&expected)?;
        b.counts(0, N)?;
    }
    Ok(())
}

pub(super) fn run(path: &str, other: Option<&str>) -> io::Result<()> {
    example(path, other.unwrap_or(path))?;
    println!("GCL_PIPELINE_RESULT_OK words=8192 launches=16 batches=4 transferred=32768");
    batch(path, false)?;
    batch(path, true)?;
    exchange(path, path)?;
    println!(
        "GCL_SNAPSHOT_OK bytes=8203 receivers=2 revoked=1 immutable=1 guards=1 poll_timeout=1 parks=1 idle_ms=80"
    );
    release(path, false)?;
    release(path, true)?;
    println!("GCL_SNAPSHOT_CANCEL_OK reset=1 close=1 preserved=2 canceled=2");
    if let Some(other) = other {
        exchange(path, other)?;
        println!("GCL_SNAPSHOT_CROSS_OK devices=2 bytes=8203 guards=1");
    } else {
        println!("GCL_SNAPSHOT_CROSS_SKIP reason=single_endpoint");
    }
    Ok(())
}
