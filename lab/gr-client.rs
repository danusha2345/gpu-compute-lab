// SPDX-License-Identifier: GPL-2.0-only
//! Prepare a bounded binary upload without loading a module or opening a GPU.
#[path = "../kernel/program_code.rs"]
mod code;
use std::io::{self, Read, Write};

fn prepare(bytes: &[u8]) -> Result<u32, &'static str> {
    code::verify(bytes).map_err(|_| "invalid register bytecode")?;
    let mut crc = !0u32;
    for i in 0..1024u32 {
        let x = i.wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
        let y = if i < 129 {
            code::run(bytes, x, i.wrapping_sub(2)).map_err(|_| "reference failed")?
        } else {
            x ^ 0x9c31_0089
        };
        for b in y.to_le_bytes() {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
            }
        }
    }
    Ok(!crc)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(code::MAX as u64 + 1)
        .read_to_end(&mut bytes)?;
    let digest = prepare(&bytes)?;
    eprintln!("instructions={} dst_crc32={digest:08x}", bytes.len() / 8);
    let mut out = io::BufWriter::new(io::stdout().lock());
    for b in bytes {
        write!(out, "{b:02x}")?;
    }
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

#[test]
fn rejects_partial_invalid_and_oversized_programs() {
    for s in [&[][..], &[0; 7], &[0; 16], &[0; 2049], &[0xff; 8]] {
        assert!(prepare(s).is_err());
    }
    assert_eq!(prepare(&[0; 8]), Ok(0x8a96_5cb4));
    let full: Vec<u8> = [2, 0, 0, 1, 0, 0, 0, 0]
        .repeat(255)
        .into_iter()
        .chain([0; 8])
        .collect();
    assert_eq!(prepare(&full), Ok(0x101a_ebc1));
}
