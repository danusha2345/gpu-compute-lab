//! Two processes, one selected endpoint, separate descriptor lifetimes.
use super::{
    check, endpoint,
    native_queue::{Buffer, Queue},
    read_word, transmit,
};
use std::{
    io,
    process::{Command, Stdio},
    time::Duration,
};
const WAIT: Duration = Duration::from_secs(5);
const SIZE: usize = 64 * 1024;
const WORDS: u64 = 8195;
const SRC: u64 = 4092;
const DST: u64 = 8;
struct Client {
    q: Queue,
    x: Buffer,
    y: Buffer,
    z: Buffer,
    input: Vec<u8>,
}
impl Client {
    fn open(path: &str, seed: u8) -> io::Result<Self> {
        let mut q = Queue::open(path, (SIZE * 3) as u64)?;
        let x = q.alloc(SIZE as u64)?;
        let y = q.alloc(SIZE as u64)?;
        let z = q.alloc(SIZE as u64)?;
        let input: Vec<_> = (0..SIZE)
            .map(|i| (i.wrapping_mul(27) ^ (i >> 7)) as u8 ^ seed)
            .collect();
        q.write(x, 0, &input)?;
        q.write(y, 0, &vec![0x63; SIZE])?;
        q.write(z, 0, &vec![0xb1; SIZE])?;
        Ok(Self { q, x, y, z, input })
    }
    fn submit(&mut self) -> io::Result<u64> {
        let first = self.q.transform(self.x, SRC, self.y, DST, WORDS)?;
        let last = self.q.copy(self.y, DST, self.z, 17, WORDS * 4)?;
        check(first + 1 == last, "compute/copy IDs")?;
        Ok(last)
    }
    fn compare(&mut self, id: u64) -> io::Result<()> {
        self.q.run()?;
        self.q.wait(id, WAIT)?;
        let mut dest = vec![0x63; SIZE];
        let mut copy = vec![0xb1; SIZE];
        for n in 0..WORDS as usize {
            let s = SRC as usize + 4 * n;
            let x = u32::from_le_bytes(self.input[s..s + 4].try_into().unwrap());
            // Independent wide arithmetic before truncation.
            let expected =
                (((x as u64 * 1_664_525 + 1_013_904_223) as u32) ^ n as u32).to_le_bytes();
            let d = DST as usize + 4 * n;
            dest[d..d + 4].copy_from_slice(&expected);
            copy[17 + 4 * n..21 + 4 * n].copy_from_slice(&expected);
        }
        for (buf, expected) in [(self.x, &self.input), (self.y, &dest), (self.z, &copy)] {
            let mut result = vec![0; SIZE];
            self.q.read(buf, 0, &mut result)?;
            check(
                result == *expected,
                "compute, guards or chained copy mismatch",
            )?;
        }
        Ok(())
    }
}
pub(crate) fn peer(path: &str) -> io::Result<()> {
    check(endpoint()? == path, "unexpected compute endpoint")?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut b = Client::open(path, 0x34)?;
    transmit(&mut output, &[1])?;
    check(read_word(&mut input)? == 2, "missing fault")?;
    let id = b.submit()?;
    b.compare(id)?;
    let waiting = b.submit()?;
    check(b.q.status()?.pending == 2, "peer pending before reset")?;
    transmit(&mut output, &[3])?;
    check(read_word(&mut input)? == 4, "missing peer reset")?;
    check(b.q.status()?.pending == 2, "peer lost pending requests")?;
    b.compare(waiting)?;
    let stats = b.q.stats()?;
    check(
        stats.epoch == 1
            && stats.canceled == 0
            && stats.timeouts == 0
            && stats.computed_words == 2 * WORDS
            && b.q.status()?.completed == 4,
        "peer epoch or counters",
    )?;
    transmit(&mut output, &[stats.launches])
}

pub(super) fn run(path: &str) -> io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--compute-peer", path])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let rc = (|| -> io::Result<()> {
        let mut rx = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("peer stdout"))?;
        let mut tx = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("peer stdin"))?;
        check(read_word(&mut rx)? == 1, "peer not ready")?;
        let mut a = Client::open(path, 0x91)?;
        let old = a.submit()?;
        a.q.stall_after(1)?;
        a.q.run()?;
        check(
            matches!(a.q.wait(old,WAIT),Err(e) if e.raw_os_error()==Some(110)),
            "missing kernel timeout",
        )?;
        let before = a.q.stats()?;
        check(
            before.epoch == 1
                && before.timeouts == 1
                && before.launches == 1
                && before.computed_words == 1
                && before.canceled == 0,
            "unexpected stalled state",
        )?;
        transmit(&mut tx, &[2])?;
        check(read_word(&mut rx)? == 3, "peer could not run")?;
        check(a.q.reset()? == 2, "wrong cancellation count")?;
        let after = a.q.stats()?;
        let status = a.q.status()?;
        check(
            status.completed == 0
                && status.pending == 0
                && status.bytes == 0
                && after.epoch == 2
                && after.canceled == 2
                && after.timeouts == 1,
            "false completion on reset",
        )?;
        check(
            matches!(a.q.wait(old,WAIT),Err(e) if e.raw_os_error()==Some(116)),
            "old job accepted",
        )?;
        let mut got = vec![0; SIZE];
        a.q.read(a.y, 0, &mut got)?;
        let mut expect = vec![0x63; SIZE];
        expect[DST as usize..DST as usize + 4].fill(0);
        check(got == expect, "prefix wipe or guard")?;
        a.q.read(a.z, 0, &mut got)?;
        check(got.iter().all(|&v| v == 0xb1), "canceled copy executed")?;
        transmit(&mut tx, &[4])?;
        let id = a.submit()?;
        check(id == 4, "job ID reused")?;
        a.compare(id)?;
        let stats = a.q.stats()?;
        let launches = read_word(&mut rx)?;
        check(child.wait()?.success(), "peer exit")?;
        check(
            stats.computed_words == WORDS + 1
                && stats.launches == 19
                && launches == 36
                && stats.epoch == 2
                && stats.canceled == 2
                && stats.timeouts == 1,
            "dispatch totals",
        )?;
        println!(
            "GCL_RECOVERY timeout=1 canceled=2 scrubbed=4 stale=1 epoch=2 peer_epoch=1 peer_pending=2"
        );
        println!(
            "GCL_COMPUTE words={WORDS} launches=18 local_jobs=2 peer_jobs=4 chained_bytes={} guards=1",
            WORDS * 4
        );
        Ok(())
    })();
    if rc.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    rc
}
