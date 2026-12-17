//! Diskless guest only. Two opens of one GCL6 character device.
#[allow(dead_code)]
#[path = "../src/native_queue.rs"]
mod native_queue;
#[path = "../src/persistent.rs"]
mod persistent;
use native_queue::{BinaryOp::Add, Instruction::*};
use persistent::Persistent;
use std::{io, time::Duration};

fn main() -> io::Result<()> {
    let path = std::env::args().nth(1).expect("GCL6 guest device");
    let mut code = Vec::new();
    for op in [Imm(2, 17), Binary(Add, 3, 0, 2), Return(3)] {
        code.extend(op.encode()?);
    }
    const WORDS: u64 = 1025;
    let data = |n: u32| -> Vec<u8> {
        (0..WORDS as u32)
            .flat_map(|i| (i * 19 + 17 * n).to_le_bytes())
            .collect()
    };
    let mut a = Persistent::open(&path, &code, WORDS)?;
    let mut b = Persistent::open(&path, &code, WORDS)?;
    a.upload(&data(0))?;
    b.upload(&data(5))?;
    let old = a.submit()?;
    let next = a.submit()?;
    let first = b.submit()?;
    assert_eq!(a.complete(&first).unwrap_err().raw_os_error(), Some(116));
    assert_eq!(
        a.cancel(&old).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(a.cancel(&next)?, 2);
    assert_eq!(a.complete(&old).unwrap_err().raw_os_error(), Some(116));
    assert!(a.submit().is_err());
    b.run()?;
    b.wait(&first, Duration::from_secs(2))?;
    let mut out = vec![0; WORDS as usize * 4];
    b.read(&first, &mut out)?;
    assert_eq!(out, data(6));
    a.upload(&data(0))?;
    for n in 1..=64 {
        let start = a.submit()?;
        a.submit()?;
        let tail = a.submit()?;
        a.run()?;
        a.wait(&tail, Duration::from_secs(2))?;
        assert!(a.complete(&start)?);
        assert!(a.read(&start, &mut out).is_err());
        a.read(&tail, &mut out)?;
        assert_eq!(out, data(3 * n));
    }
    drop(a);
    let last = b.submit()?;
    b.run()?;
    b.wait(&last, Duration::from_secs(2))?;
    b.read(&last, &mut out)?;
    assert_eq!(out, data(7));
    println!(
        "GCL_PERSISTENT_PASS opens=2 canceled=2 completed=194 words={WORDS} last={}",
        last.job()
    );
    Ok(())
}
