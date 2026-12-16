//! Guest-side oracle for one-page v1 and reusable v2 transfers.
//! Each mode starts on a fresh device after the 160-command probe.
use super::{
    EBUSY, EINVAL, PAGE_BYTES, REPLY_BYTES, REQUEST_BYTES, checksum, empty, expect_errno,
    open_device,
};
use std::{
    io::{self, BufRead, Read, Write},
    time::Instant,
};

const START: u64 = 160;
const COUNT: usize = 16;
const ETIMEDOUT: i32 = 110;
const DISPLAY: u64 = 1;

#[derive(Clone, Copy)]
enum Op {
    Legacy,
    Put(u64),
    End(u64),
}
use Op::{End, Legacy, Put};

struct Request {
    data: Vec<u8>,
    op: Op,
    id: u64,
    display: bool,
}

impl Request {
    fn new(id: u64, op: Op, flags: u64) -> Self {
        let (tag, token) = match op {
            Legacy => (*b"GCL1PUT\0", 1),
            Put(t) => (*b"GCL2PUT\0", t),
            End(t) => (*b"GCL2END\0", t),
        };
        let mut data = Vec::with_capacity(REQUEST_BYTES + PAGE_BYTES);
        data.extend_from_slice(&tag);
        for field in [id, token, flags] {
            data.extend_from_slice(&field.to_le_bytes());
        }
        if !matches!(op, End(_)) {
            let f = (id - 1) as u32;
            for y in 0..32 {
                for x in 0..32 {
                    // BGRA in guest memory. Host independently checks visible RGB.
                    data.extend_from_slice(&[
                        (3 * x + 5 * y + 17 * f) as u8,
                        (7 * x + 11 * y + 29 * f) as u8,
                        (13 * x + 19 * y + 37 * f) as u8,
                        255,
                    ]);
                }
            }
        }
        Self {
            data,
            op,
            id,
            display: flags == DISPLAY,
        }
    }

    fn expected(&self, before: u64) -> [u64; 8] {
        let first = before + 1;
        let extra = u64::from(self.display);
        let (token, commands) = match self.op {
            Legacy => return super::receipt(&self.data, 2, self.id, 1, before),
            Put(0) => (first, 3 + 2 * extra),
            Put(t) => (t, 1 + extra),
            End(t) => (t, 2 + extra),
        };
        let digest = if matches!(self.op, End(_)) {
            0
        } else {
            checksum(&self.data[REQUEST_BYTES..])
        };
        [
            u64::from_le_bytes(*b"GCL2ACK\0"),
            self.id,
            token,
            first,
            before + commands,
            digest,
            commands,
            commands,
        ]
    }

    // A short write is fatal. Sending a suffix as a new request would change
    // the protocol. Measure through the receipt, excluding construction and checks.
    fn send(&self, fd: &mut (impl Read + Write), fence: &mut u64) -> io::Result<u128> {
        let mut bytes = [0; REPLY_BYTES];
        let start = Instant::now();
        if fd.write(&self.data)? != self.data.len() {
            return Err(io::Error::other("short frame write"));
        }
        let n = fd.read(&mut bytes)?;
        let elapsed = start.elapsed().as_nanos();
        if n != REPLY_BYTES {
            return Err(io::Error::other(format!("short receipt ({n} bytes)")));
        }
        let want = self.expected(*fence);
        for (i, (&word, expected)) in bytes.as_chunks::<8>().0.iter().zip(want).enumerate() {
            let actual = u64::from_le_bytes(word);
            if actual != expected {
                return Err(io::Error::other(format!(
                    "id={} field={i} got={actual:#x} expected={expected:#x}",
                    self.id
                )));
            }
        }
        *fence = want[4];
        Ok(elapsed)
    }
}

fn check_fence(got: u64, want: u64) -> io::Result<()> {
    if got == want {
        Ok(())
    } else {
        Err(io::Error::other(format!("fence {got}, expected {want}")))
    }
}

fn raw(ns: &[u128]) -> String {
    ns.iter().map(u128::to_string).collect::<Vec<_>>().join(",")
}

fn await_frame(input: &mut impl BufRead, i: usize) -> io::Result<()> {
    let mut ack = String::new();
    input.take(32).read_line(&mut ack)?;
    if ack != format!("ACK {i}\n") {
        return Err(io::Error::other(format!(
            "unexpected serial ACK at frame {i}: {ack:?}"
        )));
    }
    Ok(())
}

pub(super) fn compare() -> io::Result<()> {
    let mut fence = START;
    let mut legacy = [0; COUNT];
    let mut reuse = [0; COUNT + 1];
    let mut fd = open_device()?;
    for (i, ns) in legacy.iter_mut().enumerate() {
        *ns = Request::new(i as u64 + 1, Legacy, 0).send(&mut fd, &mut fence)?;
    }
    check_fence(fence, 240)?;
    drop(fd);

    let mut fd = open_device()?;
    let token = fence + 1;
    for (i, ns) in reuse[..COUNT].iter_mut().enumerate() {
        let op = Put(if i == 0 { 0 } else { token });
        *ns = Request::new(i as u64 + 1, op, 0).send(&mut fd, &mut fence)?;
    }
    reuse[COUNT] = Request::new(COUNT as u64 + 1, End(token), 0).send(&mut fd, &mut fence)?;
    check_fence(fence, 260)?;
    drop(fd);
    println!(
        "GCL_STREAM_TIMING v1_ns={} v2_ns={} v1_raw_ns=[{}] v2_raw_ns=[{}]",
        legacy.iter().sum::<u128>(),
        reuse.iter().sum::<u128>(),
        raw(&legacy),
        raw(&reuse)
    );
    println!("GCL_STREAM_OK frames=16 bytes=65536 baseline=80 reuse=20 first=161 last=260");
    Ok(())
}

pub(super) fn display() -> io::Result<()> {
    let mut fd = open_device()?;
    let mut fence = START;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    for i in 0..COUNT {
        let op = Put(if i == 0 { 0 } else { START + 1 });
        Request::new(i as u64 + 1, op, DISPLAY).send(&mut fd, &mut fence)?;
        writeln!(output, "GCL_FRAME {i}")?;
        output.flush()?;
        // Keep the resource and its backing unchanged until QMP has completed.
        await_frame(&mut input, i)?;
    }
    Request::new(COUNT as u64 + 1, End(START + 1), DISPLAY).send(&mut fd, &mut fence)?;
    check_fence(fence, 198)?;
    drop(fd);
    writeln!(
        output,
        "GCL_DISPLAY_OK frames=16 commands=38 first=161 last=198"
    )
}

pub(super) fn fault() -> io::Result<()> {
    let mut a = open_device()?;
    let mut fence = START;
    Request::new(1, Put(0), 0).send(&mut a, &mut fence)?;
    check_fence(fence, 163)?;
    let update = Request::new(2, Put(161), 0);
    for label in ["injected timeout", "quarantined retry"] {
        expect_errno(label, a.write(&update.data), ETIMEDOUT)?;
        empty(&mut a)?;
    }
    let mut b = open_device()?;
    expect_errno(
        "new fd after timeout",
        b.write(&Request::new(1, Put(0), 0).data),
        ETIMEDOUT,
    )?;
    empty(&mut b)?;
    // No END on an uncertain submission. The kernel must retain the backing.
    drop((a, b));
    println!("GCL_FAULT_OK submitted=164 completed=163 retries=2 errno=110");
    Ok(())
}

pub(super) fn isolation() -> io::Result<()> {
    let mut a = open_device()?;
    let mut b = open_device()?;
    let mut fence = START;
    let first = Request::new(1, Put(0), 0);
    first.send(&mut a, &mut fence)?;
    expect_errno("foreign PUT", b.write(&first.data), EBUSY)?;
    expect_errno(
        "foreign v1",
        b.write(&Request::new(1, Legacy, 0).data),
        EBUSY,
    )?;
    empty(&mut b)?;

    for (label, id, op, flags) in [
        ("replayed id", 1, Put(161), 0),
        ("missing token", 2, Put(0), 0),
        ("wrong token", 2, Put(160), 0),
        ("bad END token", 2, End(160), 0),
        ("changed mode", 2, Put(161), DISPLAY),
        ("changed END mode", 2, End(161), DISPLAY),
        ("bad flags", 2, Put(161), 2),
    ] {
        expect_errno(label, a.write(&Request::new(id, op, flags).data), EINVAL)?;
    }
    let update = Request::new(2, Put(161), 0);
    expect_errno(
        "short PUT",
        a.write(&update.data[..update.data.len() - 1]),
        EINVAL,
    )?;
    let mut long_end = Request::new(2, End(161), 0).data;
    long_end.push(0);
    expect_errno("long END", a.write(&long_end), EINVAL)?;
    empty(&mut a)?;

    let mut partial = [0; 7];
    if a.write(&update.data)? != update.data.len()
        || a.read(&mut partial)? != 7
        || partial != *b"GCL2ACK"
    {
        return Err(io::Error::other("bad partial v2 receipt"));
    }
    expect_errno(
        "pending receipt",
        a.write(&Request::new(3, End(161), 0).data),
        EBUSY,
    )?;
    expect_errno("owner still active", b.write(&first.data), EBUSY)?;
    drop(a);
    // A contributed one transfer and two implicit close commands. B's first
    // checked receipt proves that all three fence positions were consumed.
    fence += 3;
    empty(&mut b)?;
    first.send(&mut b, &mut fence)?;
    expect_errno(
        "former owner token",
        b.write(&Request::new(2, Put(161), 0).data),
        EINVAL,
    )?;
    Request::new(2, End(167), 0).send(&mut b, &mut fence)?;
    expect_errno(
        "replayed id after END",
        b.write(&Request::new(2, Put(0), 0).data),
        EINVAL,
    )?;
    Request::new(3, Legacy, 0).send(&mut b, &mut fence)?;
    Request::new(4, Put(0), 0).send(&mut b, &mut fence)?;
    expect_errno(
        "expired token",
        b.write(&Request::new(5, End(167), 0).data),
        EINVAL,
    )?;
    Request::new(5, End(177), 0).send(&mut b, &mut fence)?;
    check_fence(fence, 181)?;
    empty(&mut b)?;
    drop(b);
    println!("GCL_ISOLATION_OK commands=21 first=161 last=181 partial=7");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_bgra_on_both_paths_and_receipt_boundaries() {
        for id in 1..=16 {
            let legacy = Request::new(id, Legacy, 0);
            let show = Request::new(id, Put(if id == 1 { 0 } else { 161 }), DISPLAY);
            let reuse = Request::new(id, Put(if id == 1 { 0 } else { 241 }), 0);
            assert_eq!(legacy.data.len(), 4128);
            assert_eq!(legacy.data[32..], show.data[32..]);
            assert_eq!(legacy.data[32..], reuse.data[32..]);
        }
        let first = Request::new(1, Put(0), DISPLAY);
        assert_eq!(&first.data[..8], b"GCL2PUT\0");
        assert_eq!(&first.data[32..40], &[0, 0, 0, 255, 3, 7, 13, 255]);
        assert_eq!(
            first.expected(160)[1..],
            [1, 161, 161, 165, 0xd094_3234_8194_9525, 5, 5]
        );
        let last = Request::new(16, Put(161), DISPLAY);
        assert_eq!(&last.data[4124..], &[247, 225, 11, 255]);
        assert_eq!(
            last.expected(193)[1..],
            [16, 161, 194, 195, 0x7885_16f0_63e6_19a5, 2, 2]
        );
        let end = Request::new(17, End(161), DISPLAY);
        assert_eq!(end.data.len(), 32);
        assert_eq!(&end.data[..8], b"GCL2END\0");
        assert_eq!(end.expected(195)[1..], [17, 161, 196, 198, 0, 3, 3]);
        assert_eq!(
            Request::new(17, End(241), 0).expected(258)[1..],
            [17, 241, 259, 260, 0, 2, 2]
        );
    }

    #[test]
    fn invalid_receipts_never_advance_fence() {
        let req = Request::new(2, Put(161), 0);
        let mut wire = vec![0; 4128];
        wire.extend_from_slice(b"GCL2ACK\0");
        for n in [2u64, 161, 164, 164, 0x3ce4_62ca_50f4_8625, 1, 1] {
            wire.extend_from_slice(&n.to_le_bytes());
        }
        let mut fence = 163;
        for field in 0..8 {
            let mut bad = wire.clone();
            bad[4128 + 8 * field] ^= 1;
            assert!(req.send(&mut io::Cursor::new(bad), &mut fence).is_err());
            assert_eq!(fence, 163);
        }
        let mut short = io::Cursor::new(wire[..wire.len() - 1].to_vec());
        assert!(req.send(&mut short, &mut fence).is_err());
        assert_eq!(fence, 163);
        req.send(&mut io::Cursor::new(wire), &mut fence).unwrap();
        assert_eq!(fence, 164);
    }

    #[test]
    fn exact_serial_barrier_per_frame() {
        let mut serial = &b"ACK 0\nACK 1\n"[..];
        await_frame(&mut serial, 0).unwrap();
        await_frame(&mut serial, 1).unwrap();
        assert!(await_frame(&mut serial, 2).is_err());
        for bad in ["ACK 1\n", "ACK 2", "ACK 02\n", "ACK 2 extra\n"] {
            assert!(await_frame(&mut bad.as_bytes(), 2).is_err());
        }
    }
}
