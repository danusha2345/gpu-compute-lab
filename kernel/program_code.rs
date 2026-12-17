// SPDX-License-Identifier: GPL-2.0-only
//! Common client ABI used by the queue and the GR image builder.
type Result<T> = core::result::Result<T, i32>;
const INVALID: i32 = -22;
const EPROTO: i32 = -71;
pub(crate) const MAX: usize = 256 * 8;

pub(crate) fn verify(code: &[u8]) -> Result<()> {
    let (ops, tail) = code.as_chunks::<8>();
    if ops.is_empty() || !tail.is_empty() || code.len() > MAX {
        return Err(INVALID);
    }
    for (i, &[op, dst, a, b, x, y, z, w]) in ops.iter().enumerate() {
        if (dst | a | b) >= 8 || (op == 0) != (i + 1 == ops.len()) {
            return Err(INVALID);
        }
        match op {
            0 if dst | b | x | y | z | w == 0 => (),
            1 if a | b == 0 => (),
            2..=12 if x | y | z | w == 0 => (),
            _ => return Err(INVALID),
        }
    }
    Ok(())
}

// The mapped image is compared to the immutable, verified upload before
// entering the lane loop. All arithmetic wraps at 32 bits.
#[inline(never)]
pub(crate) fn run(code: &[u8], x: u32, index: u32) -> Result<u32> {
    let mut regs = [x, index, 0, 0, 0, 0, 0, 0];
    for &[op, dst, left, right, i, j, k, l] in code.as_chunks::<8>().0 {
        let a = *regs.get(left as usize).ok_or(EPROTO)?;
        let b = *regs.get(right as usize).ok_or(EPROTO)?;
        let out = regs.get_mut(dst as usize).ok_or(EPROTO)?;
        *out = match op {
            0 => return Ok(a),
            1 => u32::from_le_bytes([i, j, k, l]),
            2 => a.wrapping_add(b),
            3 => a.wrapping_sub(b),
            4 => a.wrapping_mul(b),
            5 => a ^ b,
            6 => a & b,
            7 => a | b,
            8 => a.wrapping_shl(b),
            9 => a.wrapping_shr(b),
            10 => a.rotate_right(b),
            11 => u32::from(a < b),
            12 => {
                if *out != 0 {
                    a
                } else {
                    b
                }
            }
            _ => return Err(EPROTO),
        };
    }
    Err(EPROTO)
}
