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
    worker: u64,
    last: Header,
}

impl Object {
    fn new(slot: u64, fence: u64) -> io::Result<Self> {
        Self::attach(open(slot)?, slot, fence, slot - 3)
    }

    fn attach(mut fd: File, slot: u64, fence: u64, worker: u64) -> io::Result<Self> {
        send(&mut fd, &encode(trace::hello()))?;
        let last = receive(&mut fd)?;
        let id = [last[2], last[3], slot];
        require(
            !id.contains(&0) && last == trace::welcome(id, fence),
            "bad V5 greeting",
        )?;
        Ok(Self { fd, last, worker })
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
            self.worker,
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

/// Discover endpoints by BDF, independently of driver registration order.
fn endpoint_key(pci: &str) -> io::Result<u64> {
    let err = || io::Error::other("bad PCI name");
    let (prefix, function) = pci.rsplit_once('.').ok_or_else(err)?;
    let (domain, rest) = prefix.split_once(':').ok_or_else(err)?;
    let (bus, slot) = rest.split_once(':').ok_or_else(err)?;
    let parse = |s| u64::from_str_radix(s, 16).map_err(|_| err());
    let (d, b, s, f) = (parse(domain)?, parse(bus)?, parse(slot)?, parse(function)?);
    if d > 65535 || b > 255 || s > 31 || f > 7 || pci != format!("{d:04x}:{b:02x}:{s:02x}.{f:x}") {
        return Err(err());
    }
    Ok((1 << 32) | (d << 16) | (b << 8) | (s << 3) | f)
}

fn pool_fd(pci: &str) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/dev/gcl-vgpu-{pci}"))
}

pub(super) fn pool(fault: Option<&str>) -> io::Result<()> {
    let mut devices = Vec::new();
    for item in std::fs::read_dir("/dev")? {
        let name = item?.file_name();
        if let Some(pci) = name.to_str().and_then(|n| n.strip_prefix("gcl-vgpu-")) {
            endpoint_key(pci)?;
            devices.push(pci.to_owned());
        }
    }
    devices.sort();
    require(!devices.is_empty(), "no pool endpoints")?;
    let mut pages = Vec::new();
    let mut instances = std::collections::HashSet::new();
    for (worker, pci) in devices.iter().enumerate() {
        let key = endpoint_key(pci)?;
        let mut page = Object::attach(pool_fd(pci)?, key, 160, worker as u64)?;
        require(instances.insert(page.last[3]), "duplicate incarnation")?;
        page.upload(worker as u8)?;
        require(page.last[13] == 161, "unexpected first page")?;
        pages.push(page);
    }
    // All files are live at once, with the same token. Reject cross-device releases.
    if pages.len() > 1 {
        for i in 0..pages.len() {
            let foreign = encode(pages[(i + 1) % pages.len()].release()?);
            expect_errno("foreign pool lease", pages[i].fd.write(&foreign), 116)?;
        }
    }
    if let Some(failed) = fault {
        let index = devices
            .iter()
            .position(|pci| pci == failed)
            .ok_or_else(|| io::Error::other("missing fault target"))?;
        let mut victim = pages.remove(index);
        let e = victim
            .upload(99)
            .err()
            .ok_or_else(|| io::Error::other("timeout missing"))?;
        require(e.raw_os_error() == Some(110), "unexpected device failure")?;
        empty(&mut victim.fd)?;
        drop(victim);
        expect_errno(
            "no early reuse",
            pool_fd(failed)?.write(&encode(trace::hello())),
            110,
        )?;
    }
    let healthy = pages.len();
    for mut page in pages {
        page.upload(55)?;
        let end = page.end()?;
        require(end[12] == 166, "pool release fence")?;
        page.confirm(end)?;
    }
    if let Some(pci) = fault {
        println!("GCL_POOL_FAULT pci={pci} healthy={healthy} isolated=1");
    } else {
        super::dual::matrix(&devices)?;
    }
    Ok(())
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
    fn keys_include_domain_bus_slot_and_function() {
        assert_eq!(endpoint_key("0000:00:00.0").unwrap(), 1 << 32);
        assert_eq!(endpoint_key("0001:02:03.4").unwrap(), 0x1_0001_021c);
        assert_eq!(endpoint_key("ffff:ff:1f.7").unwrap(), 0x1_ffff_ffff);
        for bad in ["0:00:00.0", "0000:01:20.0", "0000:01:00.8", "0000:01:00.0/"] {
            assert!(endpoint_key(bad).is_err());
        }
    }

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
