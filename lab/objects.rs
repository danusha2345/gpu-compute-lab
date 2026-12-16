//! Standalone V5 retained-page client for the isolated dual virtio guest.
use super::{
    EBUSY, EINVAL, empty, expect_errno,
    trace::{self, BYTES, Header, PAGE},
};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
};

fn require(ok: bool, what: &str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(what))
    }
}

fn open(slot: u64) -> io::Result<File> {
    let name = match slot {
        3 => "/dev/gcl-vgpu",
        4 => "/dev/gcl-vgpu1",
        _ => return Err(io::Error::other("invalid guest slot")),
    };
    OpenOptions::new().read(true).write(true).open(name)
}

fn encode(h: Header) -> [u8; BYTES] {
    let mut buf = [0; BYTES];
    for (dst, word) in buf.as_chunks_mut::<8>().0.iter_mut().zip(h) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    buf
}

fn send(fd: &mut File, bytes: &[u8]) -> io::Result<()> {
    require(fd.write(bytes)? == bytes.len(), "short V5 write")
}

fn receive(fd: &mut File) -> io::Result<Header> {
    let mut buf = [0; BYTES];
    fd.read_exact(&mut buf[..7])?;
    fd.read_exact(&mut buf[7..])?;
    empty(fd)?;
    let (words, _) = buf.as_chunks::<8>();
    Ok(std::array::from_fn(|i| u64::from_le_bytes(words[i])))
}

struct Object {
    fd: File,
    last: Header,
}

impl Object {
    fn new(slot: u64, fence: u64) -> io::Result<Self> {
        let mut fd = open(slot)?;
        send(&mut fd, &encode(trace::hello()))?;
        let last = receive(&mut fd)?;
        let id = [last[2], last[3], slot];
        require(
            !id.contains(&0) && last == trace::welcome(id, fence),
            "bad V5 greeting",
        )?;
        Ok(Self { fd, last })
    }

    fn upload(&mut self, seed: u8) -> io::Result<()> {
        let h = self.last;
        let [session, device, slot] = [h[2], h[3], h[4]];
        let seq = h[1] + 1;
        let data: [u8; PAGE] = std::array::from_fn(|i| (i as u8).wrapping_add(seed));
        let req = [
            trace::PUT,
            seq,
            session,
            device,
            slot,
            91,
            1,
            seq - 1,
            seq,
            slot - 3,
            trace::digest(&data),
            0,
            0,
            h[13],
            0,
            0,
        ];
        trace::Cursor {
            identity: [session, device, slot],
            previous: h[1],
            token: h[13],
            job: h[5],
            generation: h[6],
            attempt: h[8],
        }
        .check(req, BYTES + PAGE)
        .map_err(|e| io::Error::from_raw_os_error(-e))?;
        let mut buf = Vec::with_capacity(BYTES + PAGE);
        buf.extend_from_slice(&encode(req));
        buf.extend_from_slice(&data);
        send(&mut self.fd, &buf)?;
        let first = h[12] + 1;
        let (last, token) = if h[13] == 0 {
            (first + 2, first)
        } else {
            (first, h[13])
        };
        let reply = receive(&mut self.fd)?;
        require(
            reply == trace::acknowledged(req, first, last, token),
            "invalid page receipt",
        )?;
        self.last = reply;
        Ok(())
    }

    fn release(&self) -> io::Result<Header> {
        trace::release(self.last).map_err(|e| io::Error::from_raw_os_error(-e))
    }

    fn report(&self, reason: &str) {
        let h = self.last;
        println!(
            "GCL_OWNER session={} device={} slot={} token={} reason={reason} uploads={} last={}",
            h[2], h[3], h[4], h[13], h[1], h[12]
        );
    }

    fn end(&mut self) -> io::Result<Header> {
        let request = self.release()?;
        send(&mut self.fd, &encode(request))?;
        trace::end_receipt(request, self.last[12]).map_err(|e| io::Error::from_raw_os_error(-e))
    }

    fn confirm(mut self, expected: Header) -> io::Result<()> {
        require(
            receive(&mut self.fd)? == expected,
            "missing V5 release fences",
        )?;
        expect_errno(
            "terminal descriptor",
            self.fd.write(&encode(self.release()?)),
            32,
        )?;
        self.report("release");
        Ok(())
    }
}

pub(super) fn run(fault: bool) -> io::Result<()> {
    let mut a = Object::new(3, 160)?;
    let mut b = Object::new(4, 160)?;
    require(
        a.last[2] != b.last[2] && a.last[3] != b.last[3],
        "owners aliased",
    )?;
    a.upload(1)?;
    b.upload(2)?;
    require(
        a.last[13] == 161 && b.last[13] == 161,
        "unexpected initial tokens",
    )?;
    let old = encode(a.release()?);
    expect_errno("foreign release", b.fd.write(&old), 116)?;
    if fault {
        let e = b
            .upload(4)
            .err()
            .ok_or_else(|| io::Error::other("timeout missing"))?;
        require(e.raw_os_error() == Some(110), "wrong timeout error")?;
        empty(&mut b.fd)?;
        expect_errno("no early unref", b.fd.write(&encode(b.release()?)), 110)?;
        b.report("quarantine");
        drop(b);
        expect_errno(
            "no reuse before reset",
            open(4)?.write(&encode(trace::hello())),
            110,
        )?;
        a.upload(5)?;
        let receipt = a.end()?;
        a.confirm(receipt)?;
        println!("GCL_OBJECT_FAULT_OK isolated=4 healthy=3 outstanding=1");
        return Ok(());
    }
    a.upload(3)?;
    expect_errno("stale release", a.fd.write(&old), 116)?;
    a.upload(5)?;
    let release = encode(a.release()?);
    for word in 1..16 {
        let mut bad = release;
        bad[word * 8] ^= 1;
        expect_errno("changed release", a.fd.write(&bad), 116)?;
    }
    expect_errno("short release", a.fd.write(&release[..BYTES - 1]), EINVAL)?;
    expect_errno("busy owner", open(3)?.write(&encode(trace::hello())), EBUSY)?;
    let end = a.end()?;
    // The completion is still unread, yet a new page can safely use this queue.
    let mut c = Object::new(3, 167)?;
    require(
        c.last[2] != a.last[2] && c.last[3] == a.last[3],
        "incorrect handover",
    )?;
    c.upload(7)?;
    expect_errno("old release after handover", c.fd.write(&release), 116)?;
    a.confirm(end)?;
    // The lease remains live through a duplicated file descriptor.
    let copy = b.fd.try_clone()?;
    drop(std::mem::replace(&mut b.fd, copy));
    expect_errno(
        "duplicate still held",
        open(4)?.write(&encode(trace::hello())),
        EBUSY,
    )?;
    b.upload(6)?;
    b.report("close");
    drop(b);
    let mut d = Object::new(4, 166)?;
    d.upload(8)?;
    let end = c.end()?;
    c.confirm(end)?;
    let end = d.end()?;
    d.confirm(end)?;
    println!("GCL_OBJECTS_OK owners=4 uploads=7 explicit=3 implicit=1");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_header_matches_the_little_endian_wire() {
        let h = trace::welcome([1, 2, 3], 160);
        let buf = encode(h);
        assert_eq!(&buf[..8], b"GCL5RDY\0");
        assert_eq!(buf[96], 160);
        assert_eq!(buf[32], 3);
        assert!(open(9).is_err());
    }
}
