//! Pure `no_std` bounds-checked LZ4 block decompressor matching `gcl_nvcuda.c` bit-for-bit.

/// Decompresses an LZ4 block from `src` into `dst`.
/// Returns `0` iff exactly `dst.len()` bytes were decoded cleanly, else `-1`.
pub fn decompress_block(src: &[u8], dst: &mut [u8]) -> i32 {
    let mut ip = 0usize;
    let mut op = 0usize;
    let iend = src.len();
    let oend = dst.len();

    while ip < iend {
        let tok = match src.get(ip) {
            Some(&b) => b,
            None => return -1,
        };
        ip += 1;

        let mut lit = (tok >> 4) as usize;
        if lit == 15 {
            loop {
                let b = match src.get(ip) {
                    Some(&v) => v,
                    None => return -1,
                };
                ip += 1;
                lit = match lit.checked_add(b as usize) {
                    Some(v) => v,
                    None => return -1,
                };
                if b != 255 {
                    break;
                }
            }
        }

        let ip_end = match ip.checked_add(lit) {
            Some(v) if v <= iend => v,
            _ => return -1,
        };
        let op_end = match op.checked_add(lit) {
            Some(v) if v <= oend => v,
            _ => return -1,
        };
        if lit != 0 {
            let (Some(d_slice), Some(s_slice)) = (dst.get_mut(op..op_end), src.get(ip..ip_end))
            else {
                return -1;
            };
            d_slice.copy_from_slice(s_slice);
            ip = ip_end;
            op = op_end;
        }
        if op == oend || ip >= iend {
            break;
        }

        let Some(off_bytes) = ip.checked_add(2).and_then(|end| src.get(ip..end)) else {
            return -1;
        };
        let off = (off_bytes[0] as usize) | ((off_bytes[1] as usize) << 8);
        ip += 2;
        if off == 0 || off > op {
            return -1;
        }

        let mut mlen = ((tok & 0x0f) as usize) + 4;
        if (tok & 0x0f) == 15 {
            loop {
                let b = match src.get(ip) {
                    Some(&v) => v,
                    None => return -1,
                };
                ip += 1;
                mlen = match mlen.checked_add(b as usize) {
                    Some(v) => v,
                    None => return -1,
                };
                if b != 255 {
                    break;
                }
            }
        }

        let m_end = match op.checked_add(mlen) {
            Some(v) if v <= oend => v,
            _ => return -1,
        };
        let ref_start = op - off;
        if off == 1 {
            let Some(&b) = dst.get(ref_start) else {
                return -1;
            };
            let Some(out_slice) = dst.get_mut(op..m_end) else {
                return -1;
            };
            out_slice.fill(b);
            op = m_end;
        } else {
            let mut r = ref_start;
            while op < m_end {
                let Some(&b) = dst.get(r) else {
                    return -1;
                };
                let Some(slot) = dst.get_mut(op) else {
                    return -1;
                };
                *slot = b;
                op += 1;
                r += 1;
            }
        }
    }

    if op == oend { 0 } else { -1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_only_exact() {
        let src = [0x40u8, b'A', b'B', b'C', b'D'];
        let mut dst = [0u8; 4];
        assert_eq!(decompress_block(&src, &mut dst), 0);
        assert_eq!(&dst, b"ABCD");
    }

    #[test]
    fn rle_offset_one() {
        // 1 literal 'X', match off=1, len=(5+4)=9 -> "XXXXXXXXXX"
        let src = [0x15u8, b'X', 0x01, 0x00];
        let mut dst = [0u8; 10];
        assert_eq!(decompress_block(&src, &mut dst), 0);
        assert_eq!(&dst, b"XXXXXXXXXX");
    }

    #[test]
    fn short_overlapping_match() {
        // 3 literals "abc", match off=3, len=(6+4)=10 -> "abcabcabcabca"
        let src = [0x36u8, b'a', b'b', b'c', 0x03, 0x00];
        let mut dst = [0u8; 13];
        assert_eq!(decompress_block(&src, &mut dst), 0);
        assert_eq!(&dst, b"abcabcabcabca");
    }

    #[test]
    fn non_overlapping_match_and_trailing_literals() {
        // 4 lit "test", match off=4, len=4 -> "testtest", then 2 lit "!!"
        let src = [0x40u8, b't', b'e', b's', b't', 0x04, 0x00, 0x20, b'!', b'!'];
        let mut dst = [0u8; 10];
        assert_eq!(decompress_block(&src, &mut dst), 0);
        assert_eq!(&dst, b"testtest!!");
    }

    #[test]
    fn extended_literal_length_255_plus() {
        let mut src = [0u8; 273];
        src[0] = 0xf0;
        src[1] = 255;
        src[2] = 0; // lit = 15 + 255 + 0 = 270
        for i in 0..270 {
            src[3 + i] = (i as u8).wrapping_mul(3);
        }
        let mut dst = [0u8; 270];
        assert_eq!(decompress_block(&src, &mut dst), 0);
        assert_eq!(&dst[..], &src[3..273]);
    }

    #[test]
    fn extended_match_length() {
        // 1 lit 'Z', match off=1, tok_ml=15, ext=10 -> mlen = 15+10+4 = 29, total = 30
        let src = [0x1fu8, b'Z', 0x01, 0x00, 10];
        let mut dst = [0u8; 30];
        assert_eq!(decompress_block(&src, &mut dst), 0);
        assert!(dst.iter().all(|&b| b == b'Z'));
    }

    #[test]
    fn rejects_zero_offset_and_oob() {
        let mut dst = [0u8; 16];
        // offset 0
        assert_eq!(decompress_block(&[0x10, b'a', 0x00, 0x00], &mut dst), -1);
        // offset > op
        assert_eq!(decompress_block(&[0x10, b'a', 0x02, 0x00], &mut dst), -1);
        // truncated offset
        assert_eq!(decompress_block(&[0x10, b'a', 0x01], &mut dst), -1);
        // dst too small
        assert_eq!(decompress_block(&[0x40, 1, 2, 3, 4], &mut [0u8; 3]), -1);
        // dst too large (incomplete decode)
        assert_eq!(decompress_block(&[0x20, 1, 2], &mut [0u8; 4]), -1);
        // truncated extended literal length
        assert_eq!(decompress_block(&[0xf0, 255], &mut dst), -1);
    }

    #[test]
    fn empty_input_matches_empty_output() {
        let mut dst = [];
        assert_eq!(decompress_block(&[], &mut dst), 0);
        assert_eq!(decompress_block(&[], &mut [0u8; 1]), -1);
    }
}
