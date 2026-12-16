//! Guest display queues. The protocol copies between guest pages.
//! Visible pixels are independently checked by the host before each ACK.
use super::{EBUSY, EINVAL, PAGE_BYTES, REPLY_BYTES, checksum, empty, expect_errno};
use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, Read, Write},
    os::fd::AsRawFd,
};

const A: &str = "/dev/gcl-vgpu";
const B: &str = "/dev/gcl-vgpu1";
const PUT: u64 = u64::from_le_bytes(*b"GCL2PUT\0");
const END: u64 = u64::from_le_bytes(*b"GCL2END\0");
const ACK2: u64 = u64::from_le_bytes(*b"GCL2ACK\0");
const MAP: u64 = u64::from_le_bytes(*b"GCL3MAP\0");
const CPY: u64 = u64::from_le_bytes(*b"GCL3CPY\0");
const DEL: u64 = u64::from_le_bytes(*b"GCL3DEL\0");
const ACK3: u64 = u64::from_le_bytes(*b"GCL3ACK\0");
const EACCES: i32 = 13;
const ESTALE: i32 = 116;
const ETIMEDOUT: i32 = 110;
const FULL: u64 = PAGE_BYTES as u64;
type Words = [u64; 8];
type Page = [u8; PAGE_BYTES];

fn pattern(frame: u32) -> Page {
    let mut page = [0; PAGE_BYTES];
    for (i, px) in page.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % 32, i as u32 / 32);
        *px = [
            (3 * x + 5 * y + 17 * frame) as u8,
            (7 * x + 11 * y + 29 * frame) as u8,
            (13 * x + 19 * y + 37 * frame) as u8,
            255,
        ];
    }
    page
}

fn write(fd: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    if fd.write(bytes)? != bytes.len() {
        return Err(io::Error::other("short dual write"));
    }
    Ok(())
}

fn reply(fd: &mut impl Read) -> io::Result<Words> {
    let mut words = [[0u8; 8]; 8];
    if fd.read(words.as_flattened_mut())? != REPLY_BYTES {
        return Err(io::Error::other("short dual receipt"));
    }
    Ok(words.map(u64::from_le_bytes))
}

fn check(got: Words, want: Words) -> io::Result<()> {
    if got != want {
        return Err(io::Error::other(format!(
            "dual receipt {got:x?}, expected {want:x?}"
        )));
    }
    Ok(())
}

struct Display {
    fd: File,
    id: u64,
    token: u64,
    fence: u64,
    last_key: u64,
    page: Page,
}

impl Display {
    fn open(path: &str, fence: u64, frame: u32) -> io::Result<Self> {
        let mut d = Self {
            fd: OpenOptions::new().read(true).write(true).open(path)?,
            id: 0,
            token: 0,
            fence,
            last_key: 0,
            page: [0; PAGE_BYTES],
        };
        d.update(Some(frame))?;
        Ok(d)
    }

    fn v2(&self, id: u64, data: Option<&Page>) -> Vec<u8> {
        let op = if data.is_some() { PUT } else { END };
        let mut bytes = [op, id, self.token, 1]
            .map(u64::to_le_bytes)
            .as_flattened()
            .to_vec();
        if let Some(page) = data {
            bytes.extend_from_slice(page);
        }
        bytes
    }

    fn update(&mut self, frame: Option<u32>) -> io::Result<()> {
        let data = frame.map(pattern);
        let id = self.id + 1;
        let bytes = self.v2(id, data.as_ref());
        let first = self.fence + 1;
        let token = if self.token == 0 { first } else { self.token };
        let commands = match (frame, self.token) {
            (None, _) => 3,
            (Some(_), 0) => 5,
            _ => 2,
        };
        let last = self.fence + commands;
        let digest = data.as_ref().map_or(0, |page| checksum(page));
        write(&mut self.fd, &bytes)?;
        check(
            reply(&mut self.fd)?,
            [ACK2, id, token, first, last, digest, commands, commands],
        )?;
        self.id = id;
        self.fence = last;
        if let Some(page) = data {
            self.token = token;
            self.page = page;
        } else {
            self.token = 0;
        }
        Ok(())
    }

    fn request(&self, op: u64, src: &Self, key: u64, offset: u64, len: u64) -> Words {
        [
            op,
            self.id + 1,
            src.fd.as_raw_fd() as u64,
            src.token,
            self.token,
            key,
            offset,
            len,
        ]
    }

    fn reject(&mut self, label: &str, req: Words, errno: i32) -> io::Result<()> {
        let bytes = req.map(u64::to_le_bytes);
        expect_errno(label, self.fd.write(bytes.as_flattened()), errno)?;
        empty(&mut self.fd)
    }

    fn map(&mut self, src: &Self, offset: u64, len: u64) -> io::Result<u64> {
        let req = self.request(MAP, src, 0, offset, len);
        write(&mut self.fd, req.map(u64::to_le_bytes).as_flattened())?;
        let ack = reply(&mut self.fd)?;
        let key = ack[2];
        check(ack, [ACK3, req[1], key, 0, 0, 0, offset, len])?;
        if key == 0 || key == self.last_key {
            return Err(io::Error::other("empty or reused grant key"));
        }
        self.id = req[1];
        self.last_key = key;
        Ok(key)
    }

    fn revoke(&mut self, key: u64) -> io::Result<()> {
        let id = self.id + 1;
        let req = [DEL, id, 0, 0, self.token, key, 0, 0];
        write(&mut self.fd, req.map(u64::to_le_bytes).as_flattened())?;
        check(reply(&mut self.fd)?, [ACK3, id, key, 0, 0, 0, 0, 0])?;
        self.id = id;
        Ok(())
    }

    fn copy(
        &mut self,
        src: &Self,
        key: u64,
        offset: u64,
        len: u64,
        probe_busy: bool,
    ) -> io::Result<()> {
        let req = self.request(CPY, src, key, offset, len);
        let mut expected = self.page;
        let range = offset as usize..(offset + len) as usize;
        expected[range.clone()].copy_from_slice(&src.page[range]);
        write(&mut self.fd, req.map(u64::to_le_bytes).as_flattened())?;
        if probe_busy {
            let mut next = req;
            next[1] += 1;
            expect_errno(
                "pending CPY receipt",
                self.fd.write(next.map(u64::to_le_bytes).as_flattened()),
                EBUSY,
            )?;
        }
        let first = self.fence + 1;
        check(
            reply(&mut self.fd)?,
            [
                ACK3,
                req[1],
                key,
                first,
                first + 1,
                checksum(&expected),
                offset,
                len,
            ],
        )?;
        self.id = req[1];
        self.fence = first + 1;
        self.page = expected;
        Ok(())
    }
}

/// Hold all endpoints open. Map and revoke one directed edge at a time.
/// The transport copies guest RAM between distinct device backings.
pub(super) fn matrix(devices: &[String]) -> io::Result<()> {
    let mut screens = Vec::new();
    for pci in devices {
        screens.push(Display::open(&format!("/dev/gcl-vgpu-{pci}"), 166, 0)?);
    }
    let mut edges = 0usize;
    for i in 0..screens.len() {
        // Rewrite the source before each fan-out so copies always change the destination.
        screens[i].update(Some((i % 255 + 1) as u32))?;
        for j in 0..screens.len() {
            if i == j {
                continue;
            }
            let [src, dst] = screens
                .get_disjoint_mut([i, j])
                .map_err(|_| io::Error::other("aliased devices"))?;
            let key = dst.map(src, 0, FULL)?;
            dst.copy(src, key, 0, FULL, false)?;
            dst.revoke(key)?;
            let stale = dst.request(CPY, src, key, 0, FULL);
            dst.reject("revoked matrix edge", stale, ESTALE)?;
            println!(
                "GCL_POOL_EDGE src={} dst={} bytes={FULL} revoked=1",
                devices[i], devices[j]
            );
            edges += 1;
        }
    }
    let n = screens.len();
    for (pci, mut screen) in devices.iter().zip(screens) {
        screen.update(None)?;
        if screen.fence != 176 + 2 * (n as u64 - 1) {
            return Err(io::Error::other("wrong final fence"));
        }
        println!("GCL_POOL_DEVICE pci={pci} last={} inflight=0", screen.fence);
    }
    println!("GCL_POOL_OK devices={n} edges={edges} transport=guest_ram");
    Ok(())
}

fn boundaries(mut a: Display, b: &mut Display) -> io::Result<Display> {
    let map = b.request(MAP, &a, 0, 64, 1024);
    let outsider = OpenOptions::new().read(true).write(true).open(A)?;
    let mut foreign = map;
    foreign[2] = outsider.as_raw_fd() as u64;
    b.reject("foreign source fd", foreign, EACCES)?;
    drop(outsider);
    b.reject("same device", b.request(MAP, b, 0, 64, 1024), EINVAL)?;
    b.reject("nonzero MAP key", b.request(MAP, &a, 1, 64, 1024), EINVAL)?;
    b.reject("empty window", b.request(MAP, &a, 0, 64, 0), EINVAL)?;
    b.reject(
        "wrapped window",
        b.request(MAP, &a, 0, u64::MAX - 3, 8),
        EINVAL,
    )?;
    b.reject(
        "window past page",
        b.request(MAP, &a, 0, FULL - 4, 8),
        EINVAL,
    )?;
    let mut replay = map;
    replay[1] = b.id;
    b.reject("V2 id reused by V3", replay, EINVAL)?;
    let key = b.map(&a, 64, 1024)?;
    b.reject("second MAP", b.request(MAP, &a, 0, 64, 1024), EBUSY)?;
    a.reject("reversed grant", a.request(CPY, b, key, 128, 384), ESTALE)?;
    b.reject(
        "malformed DEL",
        [DEL, b.id + 1, 0, 0, b.token, key, 0, 4],
        EINVAL,
    )?;
    let valid = b.request(CPY, &a, key, 128, 384);
    for (index, name) in [
        (3, "bad source token"),
        (4, "bad destination token"),
        (5, "bad key"),
    ] {
        let mut bad = valid;
        bad[index] = if bad[index] == 1 { 2 } else { 1 };
        b.reject(name, bad, ESTALE)?;
    }
    b.reject("before grant", b.request(CPY, &a, key, 60, 8), EINVAL)?;
    b.reject("past grant", b.request(CPY, &a, key, 1084, 8), EINVAL)?;
    b.copy(&a, key, 128, 384, true)?;
    b.reject("replayed CPY", valid, EINVAL)?;
    b.copy(&a, key, 768, 128, false)?;
    b.revoke(key)?;
    b.reject("revoked CPY", b.request(CPY, &a, key, 128, 384), ESTALE)?;
    let replay = b.v2(b.id, Some(&b.page));
    expect_errno("V3 id reused by V2", b.fd.write(&replay), EINVAL)?;
    empty(&mut b.fd)?;
    let old = b.map(&a, 0, FULL)?;
    let before = a.fence;
    let previous = a.token;
    drop(a);
    // Implicit display END consumes disable, detach and release on A only.
    let a = Display::open(A, before + 3, 21)?;
    if a.token == previous {
        return Err(io::Error::other("reopened A kept its old token"));
    }
    b.reject(
        "old grant on reopened A",
        b.request(CPY, &a, old, 0, FULL),
        ESTALE,
    )?;
    b.revoke(old)?;
    let new = b.map(&a, 0, FULL)?;
    b.copy(&a, new, 0, FULL, false)?;
    b.revoke(new)?;
    Ok(a)
}

fn timeout(mut a: Display, mut b: Display) -> io::Result<()> {
    let key = b.map(&a, 0, FULL)?;
    b.reject(
        "B copy timeout",
        b.request(CPY, &a, key, 0, FULL),
        ETIMEDOUT,
    )?;
    let update = b.v2(b.id + 1, Some(&pattern(9)));
    expect_errno("B quarantine", b.fd.write(&update), ETIMEDOUT)?;
    empty(&mut b.fd)?;
    // No END for an unconfirmed transfer. B must retain its backing.
    drop(b);
    a.update(Some(18))?;
    a.update(None)?;
    println!("GCL_DUAL_FAULT_OK errno=110 a_last={}", a.fence);
    Ok(())
}

fn await_frame(input: &mut impl BufRead, i: u32) -> io::Result<()> {
    let mut ack = String::new();
    input.take(32).read_line(&mut ack)?;
    if ack != format!("ACK {i}\n") {
        return Err(io::Error::other(format!(
            "unexpected dual ACK at {i}: {ack:?}"
        )));
    }
    Ok(())
}

// Only the diskless guest's init script writes sysfs. Hold the original A
// fd across a real unbind/bind, and deliberately reuse local token 161.
pub(super) fn rebind() -> io::Result<()> {
    let old = Display::open(A, 160, 17)?;
    let mut b = Display::open(B, 160, 19)?;
    let key = b.map(&old, 0, FULL)?;
    println!("RESET_A");
    io::stdout().flush()?;
    let mut response = String::new();
    if io::stdin().read_line(&mut response)? == 0 || response.trim_end() != "BOUND_A" {
        return Err(io::Error::other("missing reset barrier"));
    }
    let mut new = Display::open(A, 160, 21)?;
    if old.token != 161 || new.token != old.token {
        return Err(io::Error::other("reset did not reuse first fence"));
    }
    b.reject("detached source", b.request(CPY, &old, key, 0, FULL), 19)?;
    drop(old);
    b.reject(
        "same token after reset",
        b.request(CPY, &new, key, 0, FULL),
        ESTALE,
    )?;
    b.revoke(key)?;
    let fresh = b.map(&new, 0, FULL)?;
    b.copy(&new, fresh, 0, FULL, true)?;
    b.revoke(fresh)?;
    new.update(None)?;
    b.update(None)?;
    println!("GCL_DUAL_RESET_OK token=161 detached=19 old_key=116");
    Ok(())
}

pub(super) fn run(fault: bool) -> io::Result<()> {
    let a = Display::open(A, 160, 17)?;
    let mut b = Display::open(B, 160, 19)?;
    if fault {
        return timeout(a, b);
    }
    let mut a = boundaries(a, &mut b)?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    for i in 0..16 {
        let (src, dst) = if i % 2 == 0 {
            (&mut a, &mut b)
        } else {
            (&mut b, &mut a)
        };
        src.update(Some(i))?;
        let key = dst.map(src, 0, FULL)?;
        dst.copy(src, key, 0, FULL, false)?;
        dst.revoke(key)?;
        writeln!(output, "GCL_FRAME {i}")?;
        output.flush()?;
        await_frame(&mut input, i)?;
    }
    a.update(None)?;
    b.update(None)?;
    writeln!(
        output,
        "GCL_DUAL_OK frames=16 a_last={} b_last={}",
        a.fence, b.fence
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::{fd::OwnedFd, unix::net::UnixStream};

    fn local(frame: u32) -> (Display, UnixStream) {
        let (client, server) = UnixStream::pair().unwrap();
        client.set_nonblocking(true).unwrap();
        server.set_nonblocking(true).unwrap();
        let display = Display {
            fd: File::from(OwnedFd::from(client)),
            id: 1,
            token: 161,
            fence: 165,
            last_key: 0,
            page: pattern(frame),
        };
        (display, server)
    }

    fn send(server: &mut UnixStream, fields: Words) {
        server
            .write_all(fields.map(u64::to_le_bytes).as_flattened())
            .unwrap();
    }

    #[test]
    fn one_permission_guarded_copy_and_revoke_use_only_destination_fences() {
        let (a, _a_peer) = local(0);
        let (mut b, mut server) = local(15);
        assert_eq!(checksum(&a.page), 0xd094_3234_8194_9525);
        assert_eq!(checksum(&b.page), 0x7885_16f0_63e6_19a5);
        let raw = a.fd.as_raw_fd() as u64;
        send(&mut server, [ACK3, 2, 73, 0, 0, 0, 64, 1024]);
        assert_eq!(b.map(&a, 64, 1024).unwrap(), 73);
        assert_eq!(
            reply(&mut server).unwrap(),
            [MAP, 2, raw, 161, 161, 0, 64, 1024]
        );
        let mut expected = pattern(15);
        expected[128..512].copy_from_slice(&pattern(0)[128..512]);
        send(
            &mut server,
            [ACK3, 3, 73, 166, 167, checksum(&expected), 128, 384],
        );
        b.copy(&a, 73, 128, 384, false).unwrap();
        assert_eq!(
            reply(&mut server).unwrap(),
            [CPY, 3, raw, 161, 161, 73, 128, 384]
        );
        assert_eq!(b.page, expected);
        send(&mut server, [ACK3, 4, 73, 0, 0, 0, 0, 0]);
        b.revoke(73).unwrap();
        assert_eq!(reply(&mut server).unwrap(), [DEL, 4, 0, 0, 161, 73, 0, 0]);
        assert_eq!((a.id, a.fence, b.id, b.fence), (1, 165, 4, 167));
        let put = b.v2(b.id + 1, Some(&pattern(0)));
        assert_eq!(&put[..8], b"GCL2PUT\0");
        assert_eq!(&put[8..16], &5u64.to_le_bytes());
        assert_eq!(&put[32..], &a.page);
    }

    #[test]
    fn short_or_corrupt_copy_receipts_never_commit() {
        let (a, _peer) = local(9);
        let (mut b, mut server) = local(1);
        for i in 0..8 {
            let mut fields = [ACK3, 2, 29, 166, 167, checksum(&a.page), 0, FULL];
            fields[i] ^= 1;
            send(&mut server, fields);
            assert!(b.copy(&a, 29, 0, FULL, false).is_err());
            assert_eq!(reply(&mut server).unwrap()[1], 2);
            assert_eq!((b.id, b.fence), (1, 165));
            assert_eq!(b.page, pattern(1));
        }
        assert!(reply(&mut &[0u8; 63][..]).is_err());
    }

    #[test]
    fn exact_display_barrier() {
        await_frame(&mut &b"ACK 15\n"[..], 15).unwrap();
        for invalid in ["ACK 14\n", "ACK 015\n", "ACK 15 extra\n", "ACK 15"] {
            assert!(await_frame(&mut invalid.as_bytes(), 15).is_err());
        }
    }
}
