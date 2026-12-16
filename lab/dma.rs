//! Linux guest oracle for one PCI DMA round trip per successful write.
use super::{EBUSY, EINVAL, expect_errno};
use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
};

const PUT: u64 = u64::from_le_bytes(*b"GCL4PUT\0");
const ACK: u64 = u64::from_le_bytes(*b"GCL4ACK\0");
const ETIMEDOUT: i32 = 110;
const HEADER: usize = 32;
const PAGE: usize = 4096;
const REQUESTS: u64 = 64;

// The first four ranges total two pages. Each remaining pair totals one.
fn window(id: u64) -> (usize, usize) {
    match id {
        1 => (0, PAGE),
        2 => (PAGE - 8, 8),
        3 => (16, PAGE - 16),
        4 => (0, 8),
        _ => {
            let small = 8 + 64 * ((id as usize - 3) / 2);
            let len = if id % 2 == 1 { small } else { PAGE - small };
            let slots = (PAGE - len) / 8 + 1;
            (8 * ((id as usize * 73) % slots), len)
        }
    }
}

fn request(id: u64, offset: u64, len: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(HEADER + len);
    for word in [PUT, id, offset, len as u64] {
        data.extend_from_slice(&word.to_le_bytes());
    }
    for i in (0..len).step_by(8) {
        let x = (id << 32) ^ offset.wrapping_add(i as u64);
        let word = x.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(17);
        data.extend_from_slice(&word.to_le_bytes());
    }
    data
}

fn empty(fd: &mut impl Read) -> io::Result<()> {
    if fd.read(&mut [0; 1])? != 0 {
        return Err(io::Error::other("unexpected DMA response data"));
    }
    Ok(())
}

fn invalid(fd: &mut (impl Read + Write), next: u64) -> io::Result<()> {
    let mut reject = |label, data: &[u8]| {
        expect_errno(label, fd.write(data), EINVAL)?;
        empty(fd)
    };
    let mut short = request(next, 0, 8);
    reject("short DMA header", &short[..HEADER - 1])?;
    reject("short DMA payload", &short[..HEADER + 7])?;
    short[0] ^= 1;
    reject("invalid DMA tag", &short)?;
    short[0] ^= 1;
    short[24..32].copy_from_slice(&7u64.to_le_bytes());
    reject("unaligned DMA length", &short[..HEADER + 7])?;
    let mut extra = request(next, 0, 16);
    extra[24..32].copy_from_slice(&8u64.to_le_bytes());
    reject("extra DMA payload", &extra)?;
    reject("empty DMA payload", &request(next, 0, 0))?;
    reject("old DMA id", &request(next - 1, 0, 8))?;
    reject("unaligned DMA offset", &request(next, 1, 8))?;
    reject("past device buffer", &request(next, 4088, 16))?;
    reject("offset wraps", &request(next, u64::MAX - 7, 8))?;
    reject("oversized DMA payload", &request(next, 0, PAGE + 8))
}

fn round_trip(fd: &mut (impl Read + Write), id: u64) -> io::Result<usize> {
    let (offset, len) = window(id);
    let mut want = request(id, offset as u64, len);
    // A partial write cannot be continued as another command.
    if fd.write(&want)? != want.len() {
        return Err(io::Error::other(format!("short DMA write id={id}")));
    }
    want[..8].copy_from_slice(&ACK.to_le_bytes());
    let mut got: Vec<_> = want.iter().map(|b| !b).collect();
    if id % 2 == 1 {
        let next = request(id + 1, 0, 8);
        expect_errno("unread DMA response", fd.write(&next), EBUSY)?;
        fd.read_exact(&mut got[..7])?;
        expect_errno("partial DMA header", fd.write(&next), EBUSY)?;
        fd.read_exact(&mut got[7..HEADER + 1])?;
        expect_errno("partial DMA payload", fd.write(&next), EBUSY)?;
        fd.read_exact(&mut got[HEADER + 1..])?;
    } else {
        fd.read_exact(&mut got)?;
    }
    empty(fd)?;
    if let Some(i) = got.iter().zip(&want).position(|(a, b)| a != b) {
        return Err(io::Error::other(format!(
            "DMA id={id} offset={offset} len={len} reply byte={i} got={:#04x} expected={:#04x}",
            got[i], want[i]
        )));
    }
    Ok(len)
}

fn exercise(fd: &mut (impl Read + Write)) -> io::Result<usize> {
    empty(fd)?;
    invalid(fd, 1)?;
    let mut total = 0;
    for id in 1..=REQUESTS {
        total += round_trip(fd, id)?;
        if id == 32 {
            invalid(fd, id + 1)?;
        }
    }
    invalid(fd, REQUESTS + 1)?;
    if total != 131_072 {
        return Err(io::Error::other("unexpected DMA coverage"));
    }
    Ok(total)
}

fn timed_out(fd: &mut (impl Read + Write), id: u64) -> io::Result<()> {
    let (offset, len) = window(id);
    expect_errno(
        "DMA timeout",
        fd.write(&request(id, offset as u64, len)),
        ETIMEDOUT,
    )?;
    empty(fd)
}

pub(super) fn run(fault: bool) -> io::Result<()> {
    let open = || {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/gcl-dma")
    };
    let mut fd = open()?;
    if fault {
        empty(&mut fd)?;
        timed_out(&mut fd, 1)?;
        timed_out(&mut fd, 2)?;
        drop(fd);
        let mut reopened = open()?;
        timed_out(&mut reopened, 3)?;
        println!("GCL_DMA_FAULT_OK errno=110");
    } else {
        let total = exercise(&mut fd)?;
        println!("GCL_DMA_OK requests={REQUESTS} bytes={total}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashSet, io::Cursor};

    // Only a framing and short-read oracle. No hardware is touched here.
    #[derive(Default)]
    struct Model {
        response: Cursor<Vec<u8>>,
        last: u64,
        writes: usize,
        fault: bool,
        corrupt: Option<usize>,
    }

    impl Read for Model {
        fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
            let n = data.len().min(23);
            self.response.read(&mut data[..n])
        }
    }

    impl Write for Model {
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.fault {
                return Err(io::Error::from_raw_os_error(110));
            }
            if self.response.position() < self.response.get_ref().len() as u64 {
                return Err(io::Error::from_raw_os_error(16));
            }
            let bad = || io::Error::from_raw_os_error(22);
            if bytes.len() < 32 || &bytes[..8] != b"GCL4PUT\0" {
                return Err(bad());
            }
            let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
            let (id, off, n) = (word(8), word(16), word(24));
            if id <= self.last
                || n == 0
                || (off | n) & 7 != 0
                || off > 4096
                || n > 4096 - off
                || n != (bytes.len() - 32) as u64
            {
                return Err(bad());
            }
            let mut out = bytes.to_vec();
            out[..8].copy_from_slice(b"GCL4ACK\0");
            if let Some(i) = self.corrupt {
                out[i] ^= 1;
            }
            self.response = Cursor::new(out);
            self.last = id;
            self.writes += 1;
            Ok(bytes.len())
        }
    }

    #[test]
    fn exact_coverage_with_rejections_and_fragmented_reads() {
        let mut model = Model::default();
        assert_eq!(exercise(&mut model).unwrap(), 131_072);
        assert_eq!((model.writes, model.last), (64, 64));
        let ranges: HashSet<_> = (1..=64).map(window).collect();
        assert_eq!(ranges.len(), 64);
        for edge in [(0, 4096), (4088, 8), (0, 8)] {
            assert!(ranges.contains(&edge));
        }
    }

    #[test]
    fn corruption_is_detected_in_headers_and_both_payload_edges() {
        for i in [0, 8, 16, 24, 32, 4127] {
            let mut model = Model {
                corrupt: Some(i),
                ..Model::default()
            };
            let e = round_trip(&mut model, 1).unwrap_err();
            assert!(e.to_string().contains(&format!("reply byte={i} ")));
        }
    }

    #[test]
    fn timeout_is_required_on_every_probe() {
        let mut model = Model {
            fault: true,
            ..Model::default()
        };
        for id in 1..=3 {
            timed_out(&mut model, id).unwrap();
        }
        assert_eq!(model.writes, 0);
        model.fault = false;
        assert!(timed_out(&mut model, 3).is_err());
    }
}
