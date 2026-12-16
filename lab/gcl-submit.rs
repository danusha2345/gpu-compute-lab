//! Standalone Linux guest probe. One write syscall is one complete frame.
#[cfg(target_os = "linux")]
mod app_queues;
#[cfg(target_os = "linux")]
mod dma;
#[cfg(target_os = "linux")]
mod dual;
#[cfg(target_os = "linux")]
mod objects;
#[cfg(target_os = "linux")]
mod programs;
mod stream;
#[cfg(target_os = "linux")]
#[path = "../kernel/trace.rs"]
mod trace;
#[path = "../kernel/upload.rs"]
mod upload;

use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
};
use upload::{PAGE_BYTES, REPLY_BYTES, REQUEST_BYTES, START_HASH, UPLOAD, Upload, hash};

const EBUSY: i32 = 16;
const EINVAL: i32 = 22;
const ENODATA: i32 = 61;

fn expect_errno(op: &str, result: io::Result<usize>, errno: i32) -> io::Result<()> {
    match result {
        Err(e) if e.raw_os_error() == Some(errno) => Ok(()),
        other => Err(io::Error::other(format!(
            "{op}: expected errno {errno}, got {other:?}"
        ))),
    }
}

fn frame(round: u32, side: u32, id: u64, pages: usize) -> Vec<u8> {
    let mut req = Vec::with_capacity(REQUEST_BYTES + PAGE_BYTES * pages);
    for word in [UPLOAD, id, pages as u64, 0] {
        req.extend_from_slice(&word.to_le_bytes());
    }
    // Every pixel has a unique index across rounds, files, requests and pages.
    let prefix = round << 28 | side << 27 | (id as u32) << 24;
    for i in 0..(pages * PAGE_BYTES / 4) as u32 {
        req.extend_from_slice(&(prefix | i).wrapping_mul(0x9e37_79b9).to_le_bytes());
    }
    req
}

fn empty(fd: &mut impl Read) -> io::Result<()> {
    expect_errno("empty read", fd.read(&mut [0; REPLY_BYTES]), ENODATA)
}

fn reject(fd: &mut (impl Read + Write), round: u32, side: u32, previous: u64) -> io::Result<()> {
    empty(fd)?;
    let mut req = frame(round, side, previous + 1, 1);
    for (offset, name) in [(0, "bad tag"), (24, "bad flags")] {
        req[offset] ^= 1;
        expect_errno(name, fd.write(&req), EINVAL)?;
        req[offset] ^= 1;
    }
    expect_errno("bad length", fd.write(&req[..req.len() - 1]), EINVAL)?;
    req[8..16].copy_from_slice(&previous.to_le_bytes());
    expect_errno("old id", fd.write(&req), EINVAL)?;
    empty(fd)
}

struct Pending {
    bytes: [u8; REPLY_BYTES],
    expected: [u64; 8],
}

// Independent reference shared by both versions of the guest protocol.
fn checksum(data: &[u8]) -> u64 {
    data.iter().fold(14695981039346656037u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(1099511628211)
    })
}

fn receipt(req: &[u8], round: u32, id: u64, pages: usize, prev: u64) -> [u64; 8] {
    let n = pages as u64;
    [
        u64::from_le_bytes(*b"GCL1ACK\0"),
        id,
        n,
        prev + 1,
        prev + 5 * n,
        checksum(&req[32..]),
        5 * n,
        if round == 1 { 5 * n } else { 5 },
    ]
}

fn submit(
    fd: &mut (impl Read + Write),
    round: u32,
    side: u32,
    id: u64,
    pages: usize,
    fence: &mut u64,
) -> io::Result<Pending> {
    let req = frame(round, side, id, pages);
    let header = [UPLOAD, id, pages as u64, 0].map(u64::to_le);
    let job = Upload::parse(header, req.len(), id - 1, *fence)
        .ok_or_else(|| io::Error::other("invalid local frame"))?;
    let digest = hash(START_HASH, &req[REQUEST_BYTES..]);
    let expected = receipt(&req, round, id, pages, *fence);
    if job.receipt(digest, round == 1).map(u64::from_le) != expected {
        return Err(io::Error::other("inconsistent local receipt layout"));
    }
    let mut bytes = [0; REPLY_BYTES];
    if fd.write(&req)? != req.len() {
        return Err(io::Error::other("short upload"));
    }
    let next = frame(round, side, id + 1, 1);
    expect_errno("pending receipt", fd.write(&next), EBUSY)?;
    if fd.read(&mut bytes[..7])? != 7 {
        return Err(io::Error::other("short receipt prefix"));
    }
    expect_errno("partial receipt", fd.write(&next), EBUSY)?;
    *fence = job.last;
    Ok(Pending { bytes, expected })
}

fn finish(fd: &mut impl Read, mut pending: Pending) -> io::Result<()> {
    if fd.read(&mut pending.bytes[7..])? != REPLY_BYTES - 7 {
        return Err(io::Error::other("short receipt suffix"));
    }
    let got = pending.bytes.as_chunks::<8>().0;
    for (i, (&bytes, want)) in got.iter().zip(pending.expected).enumerate() {
        let actual = u64::from_le_bytes(bytes);
        if actual != want {
            return Err(io::Error::other(format!(
                "receipt field {i}: got {actual:#x}, expected {want:#x}"
            )));
        }
    }
    empty(fd)
}

fn exercise(round: u32, mut a: impl Read + Write, mut b: impl Read + Write) -> io::Result<()> {
    reject(&mut a, round, 0, 0)?;
    reject(&mut b, round, 1, 0)?;
    let mut fence = 160;
    let mut bytes = 0;
    for (id, na, nb) in [(1, 1, 8), (2, 3, 4)] {
        // Both files must retain their own prefix, receipt and request ID,
        // while the device fence advances across both files.
        let left = submit(&mut a, round, 0, id, na, &mut fence)?;
        let right = submit(&mut b, round, 1, id, nb, &mut fence)?;
        finish(&mut a, left)?;
        finish(&mut b, right)?;
        reject(&mut a, round, 0, id)?;
        reject(&mut b, round, 1, id)?;
        bytes += (na + nb) * PAGE_BYTES;
    }
    if fence != 240 || bytes != 65536 {
        return Err(io::Error::other("wrong totals"));
    }
    Ok(())
}

// PID 1 owns the fd across both commands and detaches only the lab device.
// This client never writes any host or guest driver-control attribute.
#[cfg(target_os = "linux")]
fn removal(after: bool) -> io::Result<()> {
    use std::os::fd::AsFd;
    let mut fd = std::fs::File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let req = frame(2, 0, 3, 1);
    let expected = receipt(&req, 2, 3, 1, 240);
    let mut bytes = [0; REPLY_BYTES];
    bytes[..7].copy_from_slice(&expected[0].to_le_bytes()[..7]);
    if !after {
        let mut fence = 240;
        let partial = submit(&mut fd, 2, 0, 3, 1, &mut fence)?;
        if partial.bytes != bytes || partial.expected != expected || fence != 245 {
            return Err(io::Error::other("unexpected prefix before removal"));
        }
        return Ok(());
    }
    finish(&mut fd, Pending { bytes, expected })?;
    expect_errno("detached file", fd.write(&frame(2, 0, 4, 1)), 19)?;
    empty(&mut fd)?;
    println!("GCL_DETACH_OK last=245 suffix=57 write=ENODEV");
    Ok(())
}

fn open_device() -> io::Result<std::fs::File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/gcl-vgpu")
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let round = match args.as_slice() {
        #[cfg(target_os = "linux")]
        [arg] if arg == "app-queues" => return app_queues::run(),
        #[cfg(target_os = "linux")]
        [arg] if arg == "programs" => return programs::run(),
        #[cfg(target_os = "linux")]
        [arg, path] if arg == "--app-worker" => return app_queues::worker(path),
        #[cfg(target_os = "linux")]
        [arg, path] if arg == "--compute-peer" => return app_queues::recovery::peer(path),
        #[cfg(target_os = "linux")]
        [arg] if arg == "pre-unbind" || arg == "post-unbind" => {
            return removal(arg == "post-unbind");
        }
        #[cfg(target_os = "linux")]
        [arg] if arg == "dma" => return dma::run(false),
        #[cfg(target_os = "linux")]
        [arg] if arg == "dma-fault" => return dma::run(true),
        #[cfg(target_os = "linux")]
        [arg] if arg == "pool" => return objects::pool(None),
        #[cfg(target_os = "linux")]
        [arg, pci] if arg == "pool-fault" => return objects::pool(Some(pci)),
        #[cfg(target_os = "linux")]
        [arg] if arg == "objects" => return objects::run(false),
        #[cfg(target_os = "linux")]
        [arg] if arg == "objects-fault" => return objects::run(true),
        #[cfg(target_os = "linux")]
        [arg] if arg == "dual-reset" => return dual::rebind(),
        #[cfg(target_os = "linux")]
        [arg] if arg == "dual" => return dual::run(false),
        #[cfg(target_os = "linux")]
        [arg] if arg == "dual-fault" => return dual::run(true),
        [arg] if arg == "stream" => return stream::compare(),
        [arg] if arg == "display" => return stream::display(),
        [arg] if arg == "fault" => return stream::fault(),
        [arg] if arg == "isolation" => return stream::isolation(),
        [arg] if arg == "1" => 1,
        [arg] if arg == "2" => 2,
        _ => {
            return Err(io::Error::other(
                "usage: gcl-submit 1|2|pre-unbind|post-unbind|stream|display|fault|isolation|dual|dual-fault|dual-reset|objects|objects-fault|pool|pool-fault PCI|dma|dma-fault|app-queues|programs",
            ));
        }
    };
    exercise(round, open_device()?, open_device()?)?;
    println!("GCL_USER_OK round={round} requests=4 bytes=65536 first=161 last=240");
    Ok(())
}
