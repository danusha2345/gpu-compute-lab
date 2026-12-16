//! Runs only when selected by PID 1 in the disposable dual-GPU guest.
use super::{
    Completion, Header, Session,
    wire::{self, BYTES, PAGE},
};
use crate::scheduler::{JobEpoch, ranges::Ranges};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
};

fn encode(header: Header, payload: &[u8]) -> Vec<u8> {
    let mut v = header.map(u64::to_le_bytes).as_flattened().to_vec();
    v.extend_from_slice(payload);
    v
}

fn read(fd: &mut File) -> Header {
    let mut bytes = [0; BYTES];
    fd.read_exact(&mut bytes[..7]).unwrap();
    fd.read_exact(&mut bytes[7..]).unwrap();
    let (words, _) = bytes.as_chunks::<8>();
    std::array::from_fn(|i| u64::from_le_bytes(words[i]))
}

fn reject(fd: &mut File, req: &[u8], errno: i32) {
    assert_eq!(fd.write(req).unwrap_err().raw_os_error(), Some(errno));
}

fn open(slot: u64) -> (File, Session) {
    let path = if slot == 3 {
        "/dev/gcl-vgpu"
    } else {
        "/dev/gcl-vgpu1"
    };
    let mut fd = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    let req = encode(wire::hello(), &[]);
    reject(&mut fd, &req[..BYTES - 8], 22);
    assert_eq!(fd.write(&req).unwrap(), BYTES);
    reject(&mut fd, &req, 16);
    let session = Session::from_welcome(read(&mut fd), slot).unwrap();
    reject(&mut fd, &req, 22);
    reject(&mut fd, &[0; 32], 22);
    (fd, session)
}

fn tag(h: &Header) -> String {
    format!(
        "session={} device={} slot={} seq={} job={} gen={} range={} attempt={} worker={} digest={:016x}",
        h[2], h[3], h[4], h[1], h[5], h[6], h[7], h[8], h[9], h[10]
    )
}

fn issue(fd: &mut File, h: Header, page: &[u8; PAGE]) {
    let req = encode(h, page);
    println!("GCL_CLAIM {}", tag(&h));
    assert_eq!(fd.write(&req).unwrap(), req.len());
    reject(fd, &req, 16);
}

fn publish(c: Completion, ledger: &mut Ranges, expected: bool) {
    let h = *c.receipt();
    let mut sent = false;
    assert_eq!(c.publish_verified(ledger, || sent = true), expected);
    assert_eq!(sent, expected);
    println!(
        "GCL_RESULT {} first={} last={} token={} published={}",
        tag(&h),
        h[11],
        h[12],
        h[13],
        u8::from(sent)
    );
}

#[test]
#[ignore = "requires the isolated dual virtio-gpu guest"]
fn paired_claims() {
    assert!(
        std::fs::read_to_string("/proc/cmdline")
            .unwrap()
            .split_ascii_whitespace()
            .any(|arg| arg == "gcl_dual=1")
    );
    println!("\nGCL_TRACE_BEGIN");
    // Reserve the cursor before the first PUT, release without a resource.
    let lease = open(3);
    let mut competitor = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/gcl-vgpu")
        .unwrap();
    reject(&mut competitor, &encode(wire::hello(), &[]), 16);
    drop(competitor);
    drop(lease);
    let (mut fa, mut a) = open(3);
    let (mut fb, mut b) = open(4);
    let page: [u8; PAGE] = std::array::from_fn(|i| (i.wrapping_mul(37) ^ (i >> 4)) as u8);
    let mut r = Ranges::new(2, JobEpoch::default()).unwrap();
    let old = r.claim(0).unwrap().unwrap();
    let h = a.prepare(&r, &old, 42, 1, &page).unwrap();
    for (position, errno) in [(2, 116), (3, 116), (4, 116), (10, 74), (11, 22), (14, 22)] {
        let mut bad = h;
        bad[position] ^= 1;
        reject(&mut fa, &encode(bad, &page), errno);
    }
    issue(&mut fa, h, &page);
    // Delay consumption of A's completed receipt until the coordinator
    // has reissued its claim. This is not a delayed hardware interrupt.
    assert_eq!(r.retire(0), 1);
    let next = r.claim(1).unwrap().unwrap();
    assert_eq!(old.index(), next.index());
    let retry = b.prepare(&r, &next, 42, 1, &page).unwrap();
    issue(&mut fb, retry, &page);
    let late = read(&mut fa);
    let live = read(&mut fb);
    assert_eq!(&late[11..14], &[161, 163, 161]);
    assert_eq!(&late[11..14], &live[11..14]);
    assert_ne!(late[2], live[2]);
    assert!(b.complete(late).is_err());
    publish(b.complete(live).unwrap(), &mut r, true);
    publish(a.complete(late).unwrap(), &mut r, false);
    reject(&mut fa, &encode(h, &page), 22);
    drop(fa);
    let mut replay = retry;
    replay[1] += 1;
    replay[13] = live[13];
    reject(&mut fb, &encode(replay, &page), 116);
    let second = r.claim(1).unwrap().unwrap();
    let h2 = b.prepare(&r, &second, 42, 1, &[11; PAGE]).unwrap();
    issue(&mut fb, h2, &[11; PAGE]);
    assert!(b.complete(live).is_err());
    let receipt = read(&mut fb);
    assert_eq!(&receipt[11..14], &[164, 164, 161]);
    publish(b.complete(receipt).unwrap(), &mut r, true);
    assert!(r.complete());
    let epoch = JobEpoch::default();
    let mut cancelled = Ranges::new(1, epoch.clone()).unwrap();
    let claim = cancelled.claim(1).unwrap().unwrap();
    let hc = b.prepare(&cancelled, &claim, 43, 2, &[12; PAGE]).unwrap();
    issue(&mut fb, hc, &[12; PAGE]);
    let done = b.complete(read(&mut fb)).unwrap();
    epoch.cancel();
    publish(done, &mut cancelled, false);
    let (mut fc, mut c) = open(3);
    reject(&mut fc, &encode(h, &page), 116);
    let mut fresh = Ranges::new(1, JobEpoch::default()).unwrap();
    let claim = fresh.claim(0).unwrap().unwrap();
    let current = c.prepare(&fresh, &claim, 44, 3, &[13; PAGE]).unwrap();
    issue(&mut fc, current, &[13; PAGE]);
    assert!(c.complete(late).is_err());
    publish(c.complete(read(&mut fc)).unwrap(), &mut fresh, true);
    assert_eq!(r.published() + cancelled.published() + fresh.published(), 3);
    drop((fc, fb));
    println!("GCL_TRACE_OK requests=5 sessions=3 published=3 retired=1 cancelled=1");
}

// Identical job IDs and sequence numbers across clients are deliberate.
struct Shared {
    fd: File,
    session: Session,
    ranges: Ranges,
    client: u8,
}

fn device() -> File {
    assert_eq!(std::env::var("GCL_LAB_SHARED").as_deref(), Ok("1"));
    OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/gcl-vgpu")
        .unwrap()
}

impl Shared {
    fn new(client: u8, count: usize) -> Self {
        let mut fd = device();
        let join = encode(wire::shared_hello(), &[]);
        assert_eq!(fd.write(&join).unwrap(), BYTES);
        let session = Session::from_shared_welcome(read(&mut fd), 3).unwrap();
        reject(&mut fd, &join, 22);
        Self {
            fd,
            session,
            ranges: Ranges::new(count, JobEpoch::default()).unwrap(),
            client,
        }
    }

    fn next(&mut self) -> Vec<u8> {
        let claim = self.ranges.claim(self.client as usize).unwrap().unwrap();
        let page = [self.client * 16 + claim.index() as u8; PAGE];
        let h = self
            .session
            .prepare(&self.ranges, &claim, 42, 1, &page)
            .unwrap();
        encode(h, &page)
    }

    fn submit(&mut self) {
        let bytes = self.next();
        assert_eq!(self.fd.write(&bytes).unwrap(), bytes.len());
        reject(&mut self.fd, &bytes, 16);
    }

    fn finish(&mut self) -> Header {
        let h = read(&mut self.fd);
        let c = self.session.complete(h).unwrap();
        assert!(c.publish_verified(&mut self.ranges, || {}));
        h
    }

    fn release(mut self) -> (File, super::Release) {
        assert!(self.ranges.complete());
        let release = self.session.into_release().unwrap();
        assert_eq!(
            self.fd.write(&encode(*release.request(), &[])).unwrap(),
            BYTES
        );
        (self.fd, release)
    }
}

#[test]
#[ignore = "spawned by shared_clients in the isolated guest"]
fn shared_reuse() {
    let mut c = Shared::new(8, 1);
    c.submit();
    let h = c.finish();
    assert_eq!(h[13], 219);
    let (mut fd, end) = c.release();
    end.confirm(read(&mut fd)).unwrap();
    println!("GCL_CHILD_REUSE_OK");
}

#[test]
#[ignore = "requires a guest queue with injected timeout"]
fn shared_timeout() {
    let mut a = Shared::new(0, 2);
    let mut b = Shared::new(1, 2);
    a.submit();
    a.finish();
    b.submit();
    let bytes = a.next();
    reject(&mut a.fd, &bytes, 110);
    // Completed receipts remain readable while all new work is blocked.
    assert_eq!(b.finish()[12], 166);
    let retry = b.next();
    reject(&mut b.fd, &retry, 110);
    reject(&mut device(), &encode(wire::shared_hello(), &[]), 110);
    drop((a, b));
    println!("\nGCL_SHARED_TIMEOUT_OK clients=2 frozen=1 preserved=1");
}

#[test]
#[ignore = "requires PID 1 in the isolated virtio guest"]
fn shared_clients() {
    let join = encode(wire::shared_hello(), &[]);
    let mut probe = device();
    let mut bad = wire::shared_hello();
    bad[14] = 1;
    reject(&mut probe, &encode(bad, &[]), 22);
    drop(Shared::new(9, 1));
    let mut clients: Vec<_> = (0..8).map(|id| Shared::new(id, 5)).collect();
    reject(&mut probe, &join, 28);
    reject(&mut probe, &encode(wire::hello(), &[]), 16);
    reject(&mut probe, &[0; 32], 16);
    for c in &mut clients {
        c.submit();
    }
    // Eight outstanding receipts, read in reverse order.
    let mut previous = None;
    for c in clients.iter_mut().rev() {
        if let Some(foreign) = previous {
            assert!(c.session.complete(foreign).is_err());
            reject(&mut c.fd, &encode(wire::release(foreign).unwrap(), &[]), 16);
        }
        let h = c.finish();
        if let Some(foreign) = previous {
            reject(
                &mut c.fd,
                &encode(wire::release(foreign).unwrap(), &[]),
                116,
            );
        }
        assert_eq!(h[13], 161 + 3 * u64::from(c.client));
        previous = Some(h);
    }
    std::thread::scope(|scope| {
        for c in &mut clients {
            scope.spawn(move || {
                for _ in 0..4 {
                    c.submit();
                    c.finish();
                }
                assert!(c.ranges.complete());
            });
        }
    });
    // Recycle one slot while its old terminal receipt is still unread.
    let (mut fd, release) = clients.pop().unwrap().release();
    reject(&mut clients[0].fd, &encode(*release.request(), &[]), 116);
    let child = std::process::Command::new("/gcl-tests")
        .args([
            "--ignored",
            "--exact",
            "scheduler::trace::guest::shared_reuse",
            "--nocapture",
            "--test-threads=1",
        ])
        .output()
        .unwrap();
    assert!(
        child.status.success()
            && String::from_utf8_lossy(&child.stdout).contains("GCL_CHILD_REUSE_OK"),
        "{child:?}"
    );
    release.confirm(read(&mut fd)).unwrap();
    reject(&mut fd, &join, 32);
    let implicit = clients.pop().unwrap();
    let duplicate = implicit.fd.try_clone().unwrap();
    drop(implicit);
    let empty = Shared::new(9, 1);
    reject(&mut probe, &join, 28);
    drop(duplicate);
    drop(Shared::new(10, 1));
    drop(empty);
    for c in clients {
        let (mut fd, end) = c.release();
        end.confirm(read(&mut fd)).unwrap();
    }
    let exclusive = open(3);
    reject(&mut probe, &join, 16);
    drop(exclusive);
    println!("\nGCL_SHARED_OK peak=8 processes=2 uploads=41 leases=9 released=8 closed=1");
}

#[test]
#[ignore = "requires a fresh isolated guest queue"]
fn shared_reset() {
    assert_eq!(std::env::var("GCL_LAB_SHARED").as_deref(), Ok("1"));
    let join = encode(wire::shared_hello(), &[]);
    let (mut exclusive, _) = open(3);
    let empty = wire::reset(wire::shared_welcome([1, 2, 3], 160)).unwrap();
    reject(&mut exclusive, &encode(empty, &[]), 22);
    drop(exclusive);

    let mut a = Shared::new(1, 2);
    let mut b = Shared::new(2, 2);
    let held: Vec<_> = (3..9).map(|id| Shared::new(id, 1)).collect();
    reject(&mut device(), &join, 28);
    let old_put = a.next();
    assert_eq!(a.fd.write(&old_put).unwrap(), old_put.len());
    let first = a.finish();
    assert_eq!(first[13], 161);
    b.submit(); // Leave B's first receipt unread through A's cancellation.
    a.submit();
    let mut duplicate = a.fd.try_clone().unwrap();
    let mut prefix = [0; 7];
    a.fd.read_exact(&mut prefix).unwrap();
    assert_eq!(&prefix, b"GCL5ACK");
    let reset = a.session.into_reset().unwrap();
    let bytes = encode(*reset.request(), &[]);
    let mut corrupt = bytes.clone();
    corrupt[10 * 8] ^= 1;
    reject(&mut a.fd, &corrupt, 116);
    reject(&mut a.fd, &encode(wire::reset(first).unwrap(), &[]), 116);
    reject(&mut a.fd, &bytes[..BYTES - 1], 22);
    reject(&mut b.fd, &bytes, 116);
    let mut suffix = [0; 9];
    duplicate.read_exact(&mut suffix).unwrap();
    assert_eq!(suffix, [0, 2, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(duplicate.write(&bytes).unwrap(), BYTES);
    reject(&mut a.fd, &bytes, 32);
    reject(&mut duplicate, &old_put, 32);

    // Exactly one slot is available even while the reset receipt is unread.
    let mut c = Shared::new(9, 1);
    reject(&mut device(), &join, 28);
    reject(&mut c.fd, &old_put, 116);
    reject(&mut c.fd, &bytes, 116);
    c.submit();
    let cancelled = read(&mut a.fd);
    assert_eq!(&cancelled[11..14], &[168, 169, 161]);
    reset.confirm(cancelled).unwrap();
    assert_eq!(
        duplicate.read(&mut prefix).unwrap_err().raw_os_error(),
        Some(61)
    );
    let survivor = b.finish();
    assert_eq!(&survivor[11..14], &[164, 166, 164]);
    b.submit();
    let next = b.finish();
    assert_eq!(&survivor[2..5], &next[2..5]);
    assert_eq!(&next[11..14], &[173, 173, 164]);
    let (mut fd, end) = b.release();
    end.confirm(read(&mut fd)).unwrap();

    // Cancel a creating PUT before the client has even seen its token.
    let reset = c.session.into_reset().unwrap();
    assert_eq!(c.fd.write(&encode(*reset.request(), &[])).unwrap(), BYTES);
    let cancelled = read(&mut c.fd);
    assert_ne!(cancelled[2], first[2]);
    assert_eq!(&cancelled[11..14], &[176, 177, 170]);
    reset.confirm(cancelled).unwrap();
    let mut empty = Shared::new(10, 1);
    let reset = empty.session.into_reset().unwrap();
    assert_eq!(
        empty.fd.write(&encode(*reset.request(), &[])).unwrap(),
        BYTES
    );
    let cancelled = read(&mut empty.fd);
    assert_eq!(&cancelled[11..14], &[0, 177, 0]);
    reset.confirm(cancelled).unwrap();
    drop(held);
    drop(open(3));
    println!("\nGCL_CONTEXT_OK peak=8 cancelled=3 discarded=2 survivor=2 reused=1 replay=blocked");
}

#[test]
#[ignore = "requires a guest queue with a lost DETACH completion"]
fn shared_reset_timeout() {
    let mut a = Shared::new(1, 1);
    let mut b = Shared::new(2, 2);
    a.submit();
    a.finish();
    b.submit();
    let reset = a.session.into_reset().unwrap();
    let bytes = encode(*reset.request(), &[]);
    reject(&mut a.fd, &bytes, 110);
    reject(&mut a.fd, &bytes, 110);
    assert_eq!(a.fd.read(&mut [0; 7]).unwrap_err().raw_os_error(), Some(61));
    assert_eq!(b.finish()[12], 166);
    let next = b.next();
    reject(&mut b.fd, &next, 110);
    reject(&mut device(), &encode(wire::shared_hello(), &[]), 110);
    println!("\nGCL_CONTEXT_TIMEOUT_OK detach=lost blocked=2 preserved=1");
}

// The test harness itself runs in process A. B and C are separate executables
// whose stdin pipes hold them at explicit barriers. No sleep-based ordering.
fn quota_barrier(role: &str) {
    println!("\nGCL_QUOTA_READY role={role} pid={}", std::process::id());
    std::io::stdout().flush().unwrap();
    let mut byte = [0];
    std::io::stdin().read_exact(&mut byte).unwrap();
    assert_eq!(byte, [1]);
}

fn quota_child(role: &str) -> std::process::Child {
    use std::{
        io::BufRead,
        process::{Command, Stdio},
    };
    let mut child = Command::new("/gcl-tests")
        .args([
            "--ignored",
            "--exact",
            "scheduler::trace::guest::quota_participant",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("GCL_QUOTA_ROLE", role)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let ready = format!("GCL_QUOTA_READY role={role} pid={}", child.id());
    let mut output = std::io::BufReader::new(child.stdout.as_mut().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert_ne!(
            output.read_line(&mut line).unwrap(),
            0,
            "child {role} exited before barrier"
        );
        if line.trim_end() == ready {
            break;
        }
    }
    child
}

#[test]
#[ignore = "spawned by shared_quota in the isolated guest"]
fn quota_participant() {
    let join = encode(wire::shared_hello(), &[]);
    match std::env::var("GCL_QUOTA_ROLE").unwrap().as_str() {
        "victim" => {
            let mut page = Shared::new(5, 1);
            let reserved = [Shared::new(6, 1), Shared::new(7, 1)];
            page.submit();
            let mut prefix = [0; 7];
            page.fd.read_exact(&mut prefix).unwrap();
            assert_eq!(&prefix, b"GCL5ACK");
            reject(&mut device(), &join, 122);
            // SIGKILL must reclaim a live backing and two empty reservations.
            quota_barrier("victim");
            drop((page, reserved));
            panic!("victim was not killed");
        }
        "survivor" => {
            let mut live = Shared::new(8, 2);
            live.submit();
            let initial = live.finish();
            assert_eq!(&initial[11..14], &[172, 174, 172]);
            let mut retry = device();
            reject(&mut retry, &join, 28);
            quota_barrier("survivor");
            // Reuse the same fd rejected by the device limit. B's last close
            // must have retired both fences before its slot is reusable.
            assert_eq!(retry.write(&join).unwrap(), BYTES);
            let welcome = read(&mut retry);
            assert_eq!(welcome[12], 177);
            let mut reclaimed = Shared {
                fd: retry,
                session: Session::from_shared_welcome(welcome, 3).unwrap(),
                ranges: Ranges::new(1, JobEpoch::default()).unwrap(),
                client: 9,
            };
            reclaimed.submit();
            assert_eq!(&reclaimed.finish()[11..14], &[178, 180, 178]);
            let empty = Shared::new(10, 1);
            reject(&mut device(), &join, 122);
            live.submit();
            let after = live.finish();
            assert_eq!(&after[2..5], &initial[2..5]);
            assert_eq!(&after[11..14], &[181, 181, 172]);
            for page in [reclaimed, live] {
                let (mut fd, end) = page.release();
                end.confirm(read(&mut fd)).unwrap();
            }
            drop(empty);
            println!("\nGCL_QUOTA_REUSE_OK");
        }
        _ => panic!("unknown quota participant"),
    }
}

#[test]
#[ignore = "requires lab=1 shared_quota=3 shared_capacity=7 in the isolated guest"]
fn shared_quota() {
    use std::os::unix::process::ExitStatusExt;
    let join = encode(wire::shared_hello(), &[]);
    let mut malformed = wire::shared_hello();
    malformed[13] = 1;
    reject(&mut device(), &encode(malformed, &[]), 22);
    let mut live = Shared::new(0, 2);
    let mut victim = Shared::new(1, 1);
    let reserved = Shared::new(2, 1);
    live.submit();
    assert_eq!(live.finish()[13], 161);
    victim.submit();
    assert_eq!(victim.finish()[13], 164);

    // dup holds its original charge after close. Another thread has the
    // same TGID as the test runner thread, even though its TID differs.
    let duplicate = reserved.fd.try_clone().unwrap();
    drop(reserved);
    std::thread::scope(|scope| {
        scope.spawn(|| reject(&mut device(), &join, 122));
    });
    drop(duplicate);
    let hold = Shared::new(3, 1);
    let reset = victim.session.into_reset().unwrap();
    let request = encode(*reset.request(), &[]);
    assert_eq!(victim.fd.write(&request).unwrap(), BYTES);
    let mut replacement = Shared::new(4, 1);
    reject(&mut replacement.fd, &request, 116);
    reject(&mut victim.fd, &request, 32);
    reset.confirm(read(&mut victim.fd)).unwrap();
    reject(&mut device(), &join, 122);

    let mut b = quota_child("victim");
    let mut c = quota_child("survivor");
    assert_ne!(b.id(), c.id());
    assert_ne!(std::process::id(), b.id());
    assert_ne!(std::process::id(), c.id());
    // Seven simultaneous leases. C's failed join cannot change A's page.
    live.submit();
    assert_eq!(&live.finish()[11..14], &[175, 175, 161]);
    b.kill().unwrap();
    assert_eq!(b.wait().unwrap().signal(), Some(9));
    c.stdin.take().unwrap().write_all(&[1]).unwrap();
    let result = c.wait_with_output().unwrap();
    assert!(
        result.status.success()
            && String::from_utf8_lossy(&result.stdout).contains("GCL_QUOTA_REUSE_OK"),
        "{result:?}"
    );
    let (mut fd, end) = live.release();
    let receipt = read(&mut fd);
    assert_eq!(&receipt[11..14], &[186, 187, 161]);
    end.confirm(receipt).unwrap();
    drop((hold, replacement));
    drop(open(3));
    println!(
        "\nGCL_QUOTA_OK processes=3 limit=3 capacity=7 edquot=4 enospc=1 dup=1 killed=1 reset=1 reused=1"
    );
}
