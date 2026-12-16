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
