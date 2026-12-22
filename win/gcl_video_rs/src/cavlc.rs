//! CAVLC entropy coding, 4x4/2x2 Hadamard transforms, and IDCT right-column feedback.
//! Matches `win/gcl_kmdf/gcl_h264_cavlc.h` bit-for-bit.

use crate::bitstream::{BitReader, BitWriter};
use crate::tables::*;

#[inline]
pub fn write_ct(w: &mut BitWriter<'_>, nc: i32, tc: usize, t1: usize) {
    if nc == -1 {
        w.put(CTC_CODE[t1][tc] as u32, CTC_LEN[t1][tc] as i32);
    } else if nc < 2 {
        w.put(CT0_CODE[t1][tc] as u32, CT0_LEN[t1][tc] as i32);
    } else if nc < 4 {
        w.put(CT1_CODE[t1][tc] as u32, CT1_LEN[t1][tc] as i32);
    } else if nc < 8 {
        w.put(CT2_CODE[t1][tc] as u32, CT2_LEN[t1][tc] as i32);
    } else {
        let code = if tc == 0 {
            3u32
        } else {
            (((tc - 1) << 2) | t1) as u32
        };
        w.put(code, 6);
    }
}

pub fn encode_block(w: &mut BitWriter<'_>, coeffs: &[i16], max_coeff: usize, nc: i32) -> i32 {
    let mut nz_pos = [0usize; 16];
    let mut nz_val = [0i32; 16];
    let mut tc = 0usize;
    let mut last_nz = 0usize;
    for (i, &c) in coeffs.iter().take(max_coeff).enumerate() {
        if c != 0 {
            nz_pos[tc] = i;
            nz_val[tc] = c as i32;
            tc += 1;
            last_nz = i;
        }
    }
    if tc == 0 {
        write_ct(w, nc, 0, 0);
        return 0;
    }
    let mut t1 = 0usize;
    while t1 < 3 && t1 < tc {
        let v = nz_val[tc - 1 - t1];
        if v == 1 || v == -1 {
            t1 += 1;
        } else {
            break;
        }
    }
    write_ct(w, nc, tc, t1);

    for i in 0..t1 {
        w.put(u32::from(nz_val[tc - 1 - i] < 0), 1);
    }

    let mut suffix_len = if tc > 10 && t1 < 3 { 1i32 } else { 0i32 };
    for i in t1..tc {
        let v = nz_val[tc - 1 - i];
        let mut level_code = if v > 0 { 2 * v - 2 } else { -2 * v - 1 };
        if i == t1 && t1 < 3 {
            level_code -= 2;
        }

        let prefix = level_code >> suffix_len;
        if prefix < 14 || (prefix == 14 && suffix_len > 0) {
            w.put(1, prefix + 1);
            if suffix_len > 0 {
                w.put((level_code & ((1 << suffix_len) - 1)) as u32, suffix_len);
            }
        } else if suffix_len == 0 && level_code < 30 {
            w.put(1, 15);
            w.put((level_code - 14) as u32, 4);
        } else {
            let level_suffix_size = 12i32;
            let base = if suffix_len == 0 {
                30
            } else {
                15 << suffix_len
            };
            let mut lc = level_code - base;
            if lc < 0 {
                lc = 0;
            }
            if lc >= (1 << level_suffix_size) {
                lc = (1 << level_suffix_size) - 1;
            }
            w.put(1, 16);
            w.put(lc as u32, level_suffix_size);
        }

        let abs_v = v.unsigned_abs() as i32;
        if suffix_len == 0 {
            suffix_len = 1;
        }
        if abs_v > (3 << (suffix_len - 1)) && suffix_len < 6 {
            suffix_len += 1;
        }
    }

    let total_zeros = (last_nz + 1) - tc;
    if tc < max_coeff {
        if max_coeff == 4 {
            w.put(
                TZ4_CODE[tc - 1][total_zeros] as u32,
                TZ4_LEN[tc - 1][total_zeros] as i32,
            );
        } else {
            w.put(
                TZ16_CODE[tc - 1][total_zeros] as u32,
                TZ16_LEN[tc - 1][total_zeros] as i32,
            );
        }
    }

    let mut zeros_left = total_zeros as i32;
    let mut i = tc;
    while i > 1 && zeros_left > 0 {
        i -= 1;
        let run = nz_pos[i] - nz_pos[i - 1] - 1;
        let row = (if zeros_left > 7 { 7 } else { zeros_left } - 1) as usize;
        w.put(RB_CODE[row][run] as u32, RB_LEN[row][run] as i32);
        zeros_left -= run as i32;
    }
    tc as i32
}

pub fn read_ct(r: &mut BitReader<'_>, nc: i32) -> Option<(usize, usize)> {
    if nc >= 8 {
        let v = r.get(6);
        return if v == 3 {
            Some((0, 0))
        } else {
            Some(((v >> 2) as usize + 1, (v & 3) as usize))
        };
    }
    let mut code = 0u16;
    for len in 1..=16u8 {
        code = (code << 1) | (r.get1() as u16);
        if nc == -1 {
            if len > 8 {
                break;
            }
            for t1 in 0..4usize {
                for tc in t1..=4usize {
                    if CTC_LEN[t1][tc] == len && CTC_CODE[t1][tc] == code {
                        return Some((tc, t1));
                    }
                }
            }
        } else if nc < 2 {
            for t1 in 0..4usize {
                for tc in t1..=16usize {
                    if CT0_LEN[t1][tc] == len && CT0_CODE[t1][tc] == code {
                        return Some((tc, t1));
                    }
                }
            }
        } else if nc < 4 {
            if len > 14 {
                break;
            }
            for t1 in 0..4usize {
                for tc in t1..=16usize {
                    if CT1_LEN[t1][tc] == len && CT1_CODE[t1][tc] == code {
                        return Some((tc, t1));
                    }
                }
            }
        } else {
            if len > 10 {
                break;
            }
            for t1 in 0..4usize {
                for tc in t1..=16usize {
                    if CT2_LEN[t1][tc] == len && CT2_CODE[t1][tc] == code {
                        return Some((tc, t1));
                    }
                }
            }
        }
    }
    None
}

pub fn decode_block(r: &mut BitReader<'_>, out: &mut [i16], max_coeff: usize, nc: i32) -> i32 {
    for slot in out.iter_mut().take(max_coeff) {
        *slot = 0;
    }
    let Some((tc, t1)) = read_ct(r, nc) else {
        return -1;
    };
    if tc == 0 {
        return 0;
    }
    if tc > 16 || tc > max_coeff {
        return -1;
    }

    let mut levels = [0i32; 16];
    for slot in levels.iter_mut().take(t1) {
        *slot = if r.get1() != 0 { -1 } else { 1 };
    }
    let mut suffix_len = if tc > 10 && t1 < 3 { 1i32 } else { 0i32 };
    for (i, slot) in levels.iter_mut().enumerate().take(tc).skip(t1) {
        let mut prefix = 0i32;
        while prefix < 31 && r.get1() == 0 {
            prefix += 1;
        }
        let level_suffix_size = if prefix == 14 && suffix_len == 0 {
            4
        } else if prefix >= 15 {
            12
        } else {
            suffix_len
        };
        let suffix = if level_suffix_size > 0 {
            r.get(level_suffix_size) as i32
        } else {
            0
        };
        let mut level_code = if suffix_len == 0 && prefix == 14 {
            14 + suffix
        } else if suffix_len == 0 && prefix >= 15 {
            30 + suffix
        } else if prefix >= 15 {
            (15 << suffix_len) + suffix
        } else {
            (prefix << suffix_len) + suffix
        };
        if prefix >= 16 {
            level_code = level_code.wrapping_add((1i32 << (prefix - 3)).wrapping_sub(4096));
        }
        if i == t1 && t1 < 3 {
            level_code += 2;
        }
        let v = if (level_code & 1) != 0 {
            -((level_code + 1) >> 1)
        } else {
            (level_code + 2) >> 1
        };
        *slot = v;
        let abs_v = v.unsigned_abs() as i32;
        if suffix_len == 0 {
            suffix_len = 1;
        }
        if abs_v > (3 << (suffix_len - 1)) && suffix_len < 6 {
            suffix_len += 1;
        }
    }

    let mut total_zeros = 0i32;
    if tc < max_coeff {
        let mut code = 0u16;
        let mut found = false;
        let max_tz = max_coeff - tc;
        for len in 1..=9u8 {
            code = (code << 1) | (r.get1() as u16);
            for tz in 0..=max_tz {
                let hit = if max_coeff == 4 {
                    TZ4_LEN[tc - 1][tz] == len && TZ4_CODE[tc - 1][tz] == code
                } else {
                    TZ16_LEN[tc - 1][tz] == len && TZ16_CODE[tc - 1][tz] == code
                };
                if hit {
                    total_zeros = tz as i32;
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        if !found {
            return -2;
        }
    }

    let mut runs = [0i32; 16];
    let mut zeros_left = total_zeros;
    for slot in runs.iter_mut().take(tc - 1) {
        if zeros_left <= 0 {
            *slot = 0;
            continue;
        }
        let row = (if zeros_left > 7 { 7 } else { zeros_left } - 1) as usize;
        let max_r = if zeros_left > 14 { 14 } else { zeros_left } as usize;
        let mut code = 0u16;
        let mut found = false;
        for len in 1..=11u8 {
            code = (code << 1) | (r.get1() as u16);
            for rb in 0..=max_r {
                if RB_LEN[row][rb] == len && RB_CODE[row][rb] == code {
                    *slot = rb as i32;
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        if !found {
            return -3;
        }
        zeros_left -= *slot;
    }
    runs[tc - 1] = zeros_left;

    let mut coeff_num = -1i32;
    let mut i = tc;
    while i > 0 {
        i -= 1;
        coeff_num += runs[i] + 1;
        if coeff_num < 0 || coeff_num as usize >= max_coeff {
            return -4;
        }
        out[coeff_num as usize] = levels[i] as i16;
    }
    tc as i32
}

pub fn hadamard4x4_fwd(dc_blk: &[i16], pred: i32, out_zz: &mut [i16; 16], qp: i32) {
    let mut x = [0i32; 16];
    for b in 0..16 {
        let r = BY4[b] as usize;
        let c = BX4[b] as usize;
        x[r * 4 + c] = dc_blk[b] as i32 - 16 * pred;
    }
    let mut t = [0i32; 16];
    for r in 0..4 {
        let i = r * 4;
        let s0 = x[i] + x[i + 3];
        let s1 = x[i + 1] + x[i + 2];
        let s2 = x[i + 1] - x[i + 2];
        let s3 = x[i] - x[i + 3];
        t[i] = s0 + s1;
        t[i + 1] = s3 + s2;
        t[i + 2] = s0 - s1;
        t[i + 3] = s3 - s2;
    }
    let mut w = [0i32; 16];
    for c in 0..4 {
        let s0 = t[c] + t[12 + c];
        let s1 = t[4 + c] + t[8 + c];
        let s2 = t[4 + c] - t[8 + c];
        let s3 = t[c] - t[12 + c];
        w[c] = (s0 + s1) >> 1;
        w[4 + c] = (s3 + s2) >> 1;
        w[8 + c] = (s0 - s1) >> 1;
        w[12 + c] = (s3 - s2) >> 1;
    }
    let qp_mod = (qp % 6) as usize;
    let qbits = 16 + (qp / 6);
    let f_rnd = (1i32 << qbits) / 3;
    let mf = MF[qp_mod][0];
    for k in 0..16 {
        let v = w[ZZ4[k] as usize];
        let av = if v < 0 { -v } else { v };
        let q = (av.wrapping_mul(mf).wrapping_add(f_rnd)) >> qbits;
        out_zz[k] = (if v < 0 { -q } else { q }) as i16;
    }
}

pub fn hadamard4x4_inv(in_zz: &[i16; 16], qp: i32, out_blk_dc: &mut [i16; 16]) {
    let mut c = [0i32; 16];
    for k in 0..16 {
        c[ZZ4[k] as usize] = in_zz[k] as i32;
    }
    let mut t = [0i32; 16];
    for r in 0..4 {
        let i = r * 4;
        let s0 = c[i] + c[i + 2];
        let s1 = c[i] - c[i + 2];
        let s2 = c[i + 1] - c[i + 3];
        let s3 = c[i + 1] + c[i + 3];
        t[i] = s0 + s3;
        t[i + 1] = s1 + s2;
        t[i + 2] = s1 - s2;
        t[i + 3] = s0 - s3;
    }
    let qp_mod = (qp % 6) as usize;
    let qp_div = qp / 6;
    let ls = V[qp_mod][0];
    for col in 0..4 {
        let s0 = t[col] + t[8 + col];
        let s1 = t[col] - t[8 + col];
        let s2 = t[4 + col] - t[12 + col];
        let s3 = t[4 + col] + t[12 + col];
        let f = [s0 + s3, s1 + s2, s1 - s2, s0 - s3];
        for row in 0..4 {
            let val = if qp_div >= 2 {
                (f[row] * ls) << (qp_div - 2)
            } else {
                (f[row] * ls + (1 << (1 - qp_div))) >> (2 - qp_div)
            };
            out_blk_dc[XY2BLK[row * 4 + col] as usize] = val as i16;
        }
    }
}

pub fn hadamard2x2_fwd(dc4: &[i16], pred_top: i32, pred_bot: i32, out4: &mut [i16; 4], qpc: i32) {
    let d0 = dc4[0] as i32 - 16 * pred_top;
    let d1 = dc4[1] as i32 - 16 * pred_top;
    let d2 = dc4[2] as i32 - 16 * pred_bot;
    let d3 = dc4[3] as i32 - 16 * pred_bot;
    let w = [
        d0 + d1 + d2 + d3,
        d0 - d1 + d2 - d3,
        d0 + d1 - d2 - d3,
        d0 - d1 - d2 + d3,
    ];
    let qp_mod = (qpc % 6) as usize;
    let qbits = 16 + (qpc / 6);
    let f_rnd = (1i32 << qbits) / 3;
    let mf = MF[qp_mod][0];
    for i in 0..4 {
        let v = w[i];
        let av = if v < 0 { -v } else { v };
        let q = (av.wrapping_mul(mf).wrapping_add(f_rnd)) >> qbits;
        out4[i] = (if v < 0 { -q } else { q }) as i16;
    }
}

pub fn hadamard2x2_inv(in4: &[i16; 4], qpc: i32, out4: &mut [i16; 4]) {
    let c0 = in4[0] as i32;
    let c1 = in4[1] as i32;
    let c2 = in4[2] as i32;
    let c3 = in4[3] as i32;
    let f = [
        c0 + c1 + c2 + c3,
        c0 - c1 + c2 - c3,
        c0 + c1 - c2 - c3,
        c0 - c1 - c2 + c3,
    ];
    let ls = V[(qpc % 6) as usize][0];
    let qp_div = qpc / 6;
    for i in 0..4 {
        out4[i] = (((f[i] * ls) << qp_div) >> 1) as i16;
    }
}

fn idct_block_col3_sum(src: &[i16], dc_val: i32, pred: i32, qp_mod: usize, qp_div: i32) -> i32 {
    let mut d = [0i32; 16];
    d[0] = dc_val;
    for k in 1..16 {
        let rc = ZZ4[k] as usize;
        let r = rc >> 2;
        let c = rc & 3;
        let cls = if ((r | c) & 1) == 0 {
            0
        } else if (r & c & 1) != 0 {
            1
        } else {
            2
        };
        d[rc] = ((src[k] as i32) * V[qp_mod][cls]) << qp_div;
    }
    let mut tmp = [0i32; 4];
    for r in 0..4 {
        let i = r * 4;
        let e0 = d[i] + d[i + 2];
        let e3 = d[i + 1] + (d[i + 3] >> 1);
        tmp[r] = e0 - e3;
    }
    let e0 = tmp[0] + tmp[2];
    let e1 = tmp[0] - tmp[2];
    let e2 = (tmp[1] >> 1) - tmp[3];
    let e3 = tmp[1] + (tmp[3] >> 1);
    clip255(pred + ((e0 + e3 + 32) >> 6))
        + clip255(pred + ((e1 + e2 + 32) >> 6))
        + clip255(pred + ((e1 - e2 + 32) >> 6))
        + clip255(pred + ((e0 - e3 + 32) >> 6))
}

pub fn idct_right_col_chroma(
    mb_ac_64: &[i16],
    dc_scaled: &[i16; 4],
    pred_top: i32,
    pred_bot: i32,
    qpc: i32,
) -> (i32, i32) {
    let qp_mod = (qpc % 6) as usize;
    let qp_div = qpc / 6;
    let s0 = idct_block_col3_sum(&mb_ac_64[16..32], dc_scaled[1] as i32, pred_top, qp_mod, qp_div);
    let s1 = idct_block_col3_sum(&mb_ac_64[48..64], dc_scaled[3] as i32, pred_bot, qp_mod, qp_div);
    ((s0 + 2) >> 2, (s1 + 2) >> 2)
}

pub fn idct_right_col_sum(
    mb_ac_256: &[i16],
    dc_scaled: &[i16; 16],
    pred: i32,
    qp: i32,
) -> i32 {
    let qp_mod = (qp % 6) as usize;
    let qp_div = qp / 6;
    const RBLKS: [usize; 4] = [5, 7, 13, 15];
    let mut sum = 0i32;
    for &b in &RBLKS {
        sum += idct_block_col3_sum(
            &mb_ac_256[b * 16..(b + 1) * 16],
            dc_scaled[b] as i32,
            pred,
            qp_mod,
            qp_div,
        );
    }
    (sum + 8) >> 4
}
