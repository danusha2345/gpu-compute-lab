//! H.264 Baseline Profile SPS/PPS, I-row/P-row slice encoders, and slice decoder.
//! Matches `win/gcl_kmdf/gcl_h264_cavlc.h` L686-1467 bit-for-bit.

use crate::bitstream::{BitReader, BitWriter, ebsp_to_rbsp};
use crate::cavlc::{
    decode_block, encode_block, hadamard2x2_fwd, hadamard2x2_inv, hadamard4x4_fwd,
    hadamard4x4_inv, idct_right_col_chroma, idct_right_col_sum,
};
use crate::tables::*;

#[inline]
fn nc_luma(ny: &[u8; 16], left_y: &[u8; 4], mb_x: i32, b: usize) -> i32 {
    let bx = BX4[b] as usize;
    let by = BY4[b] as usize;
    let n_a = if bx > 0 {
        ny[XY2BLK[by * 4 + (bx - 1)] as usize] as i32
    } else if mb_x > 0 {
        left_y[by] as i32
    } else {
        -1
    };
    let n_b = if by > 0 {
        ny[XY2BLK[(by - 1) * 4 + bx] as usize] as i32
    } else {
        -1
    };
    if n_a >= 0 && n_b >= 0 {
        (n_a + n_b + 1) >> 1
    } else if n_a >= 0 {
        n_a
    } else if n_b >= 0 {
        n_b
    } else {
        0
    }
}

#[inline]
fn nc_chroma(nn: &[u8; 4], left: &[u8; 2], mb_x: i32, b: usize) -> i32 {
    let bx = b & 1;
    let by = b >> 1;
    let n_a = if bx != 0 {
        nn[by * 2] as i32
    } else if mb_x > 0 {
        left[by] as i32
    } else {
        -1
    };
    let n_b = if by != 0 { nn[bx] as i32 } else { -1 };
    if n_a >= 0 && n_b >= 0 {
        (n_a + n_b + 1) >> 1
    } else if n_a >= 0 {
        n_a
    } else if n_b >= 0 {
        n_b
    } else {
        0
    }
}

pub fn write_sps_pps(out: &mut [u8], w: i32, h: i32, fps_num: u32, fps_den: u32) -> usize {
    write_sps_pps_vui(out, w, h, fps_num, fps_den, 0, 0, 0, 0)
}

pub fn write_sps_pps_vui(
    out: &mut [u8],
    w: i32,
    h: i32,
    fps_num: u32,
    fps_den: u32,
    full_range: u8,
    colour_primaries: u8,
    transfer_characteristics: u8,
    matrix_coeffs: u8,
) -> usize {
    let mb_w = (w + 15) / 16;
    let mb_h = (h + 15) / 16;
    let crop_r = (mb_w * 16 - w) / 2;
    let crop_b = (mb_h * 16 - h) / 2;

    let mut bw = BitWriter::new(out);
    bw.startcode(0x67);
    bw.put(66, 8);
    bw.put(0xc0, 8);
    bw.put(51, 8);
    bw.ue(0);
    bw.ue(0);
    bw.ue(2);
    bw.ue(1);
    bw.put(0, 1);
    bw.ue((mb_w - 1) as u32);
    bw.ue((mb_h - 1) as u32);
    bw.put(1, 1);
    bw.put(1, 1);
    if crop_r != 0 || crop_b != 0 {
        bw.put(1, 1);
        bw.ue(0);
        bw.ue(crop_r as u32);
        bw.ue(0);
        bw.ue(crop_b as u32);
    } else {
        bw.put(0, 1);
    }
    let timed = fps_num != 0 && fps_den != 0 && fps_num <= 0x7fff_ffff;
    let has_color_desc = (colour_primaries != 0 && colour_primaries != 2)
        || (transfer_characteristics != 0 && transfer_characteristics != 2)
        || (matrix_coeffs != 0 && matrix_coeffs != 2);
    bw.put(1, 1); // vui_parameters_present_flag
    bw.put(1, 1); // aspect_ratio_info_present_flag
    bw.put(1, 8); // aspect_ratio_idc = 1 (1:1)
    bw.put(0, 1); // overscan_info_present_flag
    if has_color_desc || full_range != 0 {
        bw.put(1, 1); // video_signal_type_present_flag
        bw.put(5, 3); // video_format = 5 (unspecified)
        bw.put(u32::from(full_range != 0), 1); // video_full_range_flag
        if has_color_desc {
            let cp = if colour_primaries == 0 { 2 } else { colour_primaries };
            let tc = if transfer_characteristics == 0 { 2 } else { transfer_characteristics };
            let mc = if matrix_coeffs == 0 { 2 } else { matrix_coeffs };
            bw.put(1, 1); // colour_description_present_flag = 1
            bw.put(u32::from(cp), 8);
            bw.put(u32::from(tc), 8);
            bw.put(u32::from(mc), 8);
        } else {
            bw.put(0, 1); // colour_description_present_flag = 0
        }
    } else {
        bw.put(0, 1); // video_signal_type_present_flag = 0 (unspecified)
    }
    bw.put(0, 1); // chroma_loc_info_present_flag
    bw.put(u32::from(timed), 1);
    if timed {
        bw.put(fps_den, 32);
        bw.put(fps_num.wrapping_mul(2), 32);
        bw.put(1, 1);
    }
    bw.put(0, 4);
    bw.rbsp_trailing();

    bw.startcode(0x68);
    bw.ue(0);
    bw.ue(0);
    bw.put(0, 1);
    bw.put(0, 1);
    bw.ue(0);
    bw.ue(0);
    bw.ue(0);
    bw.put(0, 1);
    bw.put(0, 2);
    bw.se(0);
    bw.se(0);
    bw.se(0);
    bw.put(1, 1);
    bw.put(1, 1);
    bw.put(0, 1);
    bw.rbsp_trailing();
    bw.pos
}

/// C-ABI entry point for writing H.264 SPS+PPS with optional explicit VUI color metadata.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_write_sps_pps_vui(
    out: *mut u8,
    cap: usize,
    w: i32,
    h: i32,
    fps_num: u32,
    fps_den: u32,
    full_range: u8,
    colour_primaries: u8,
    transfer_characteristics: u8,
    matrix_coeffs: u8,
) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let buf = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    write_sps_pps_vui(
        buf,
        w,
        h,
        fps_num,
        fps_den,
        full_range,
        colour_primaries,
        transfer_characteristics,
        matrix_coeffs,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn encode_row_slice(
    out: &mut [u8],
    y_ac: &mut [i16],
    y_dc: &[i16],
    uv_ac: &mut [i16],
    uv_dc: &[i16],
    mut recon_y: Option<&mut [u8]>,
    mut recon_uv: Option<&mut [u8]>,
    mb_w: i32,
    mb_y: i32,
    qp: i32,
    idr_pic_id: i32,
) -> usize {
    let qpc = qpc_for_qp(qp);
    let mut bw = BitWriter::new(out);
    bw.startcode(0x65);
    bw.ue((mb_y * mb_w) as u32);
    bw.ue(7);
    bw.ue(0);
    bw.put(0, 4);
    bw.ue((idr_pic_id & 0xffff) as u32);
    bw.put(0, 2);
    bw.se(qp - 26);
    bw.ue(2); // disable_deblocking_filter_idc = 2 (in-loop deblock, no cross-slice)
    bw.se(0); // slice_alpha_c0_offset_div2 = 0
    bw.se(0); // slice_beta_offset_div2 = 0

    let (mut pred_y, mut pred_u0, mut pred_u1, mut pred_v0, mut pred_v1) =
        (128i32, 128i32, 128i32, 128i32, 128i32);
    let mut left_y = [0u8; 4];
    let mut left_u = [0u8; 2];
    let mut left_v = [0u8; 2];

    for mb_x in 0..mb_w {
        let mb_idx = (mb_y * mb_w + mb_x) as usize;
        let my_ac = &y_ac[mb_idx * 256..(mb_idx + 1) * 256];
        let my_dc = &y_dc[mb_idx * 16..(mb_idx + 1) * 16];
        let muv_ac = &uv_ac[mb_idx * 128..(mb_idx + 1) * 128];
        let muv_dc = &uv_dc[mb_idx * 8..(mb_idx + 1) * 8];

        let mut ldc_q = [0i16; 16];
        let mut cdc_u_q = [0i16; 4];
        let mut cdc_v_q = [0i16; 4];
        hadamard4x4_fwd(my_dc, pred_y, &mut ldc_q, qp);
        hadamard2x2_fwd(&muv_dc[0..4], pred_u0, pred_u1, &mut cdc_u_q, qpc);
        hadamard2x2_fwd(&muv_dc[4..8], pred_v0, pred_v1, &mut cdc_v_q, qpc);

        let mut has_l_ac = false;
        'yl: for b in 0..16 {
            for k in 1..16 {
                if my_ac[b * 16 + k] != 0 {
                    has_l_ac = true;
                    break 'yl;
                }
            }
        }
        let mut has_c_ac = false;
        'cl: for b in 0..8 {
            for k in 1..16 {
                if muv_ac[b * 16 + k] != 0 {
                    has_c_ac = true;
                    break 'cl;
                }
            }
        }
        let has_c_dc = (0..4).any(|k| cdc_u_q[k] != 0 || cdc_v_q[k] != 0);

        let cbp_c = if has_c_ac {
            2
        } else if has_c_dc {
            1
        } else {
            0
        };
        let mb_type = 1 + 2 + (cbp_c << 2) + if has_l_ac { 12 } else { 0 };
        bw.ue(mb_type as u32);
        bw.ue(0);
        bw.se(0);

        let mut ny = [0u8; 16];
        let mut nu = [0u8; 4];
        let mut nv = [0u8; 4];
        let nc_dc = if mb_x > 0 { left_y[0] as i32 } else { 0 };
        encode_block(&mut bw, &ldc_q, 16, nc_dc);

        if has_l_ac {
            for b in 0..16 {
                let nc = nc_luma(&ny, &left_y, mb_x, b);
                ny[b] = encode_block(&mut bw, &my_ac[b * 16 + 1..b * 16 + 16], 15, nc) as u8;
            }
        }
        if cbp_c >= 1 {
            encode_block(&mut bw, &cdc_u_q, 4, -1);
            encode_block(&mut bw, &cdc_v_q, 4, -1);
        }
        if cbp_c == 2 {
            for b in 0..4 {
                let nc = nc_chroma(&nu, &left_u, mb_x, b);
                nu[b] = encode_block(&mut bw, &muv_ac[b * 16 + 1..b * 16 + 16], 15, nc) as u8;
            }
            for b in 0..4 {
                let nc = nc_chroma(&nv, &left_v, mb_x, b);
                nv[b] = encode_block(
                    &mut bw,
                    &muv_ac[(b + 4) * 16 + 1..(b + 4) * 16 + 16],
                    15,
                    nc,
                ) as u8;
            }
        }

        left_y = [
            ny[XY2BLK[3] as usize],
            ny[XY2BLK[7] as usize],
            ny[XY2BLK[11] as usize],
            ny[XY2BLK[15] as usize],
        ];
        left_u = [nu[1], nu[3]];
        left_v = [nv[1], nv[3]];

        let write_recon = recon_y.is_some();
        if write_recon || mb_x + 1 < mb_w {
            let mut ldc_s = [0i16; 16];
            let mut udc_s = [0i16; 4];
            let mut vdc_s = [0i16; 4];
            hadamard4x4_inv(&ldc_q, qp, &mut ldc_s);
            hadamard2x2_inv(&cdc_u_q, qpc, &mut udc_s);
            hadamard2x2_inv(&cdc_v_q, qpc, &mut vdc_s);
            if let (Some(ry), Some(ruv)) = (recon_y.as_deref_mut(), recon_uv.as_deref_mut()) {
                ry[mb_idx] = pred_y as u8;
                ruv[4 * mb_idx] = pred_u0 as u8;
                ruv[4 * mb_idx + 1] = pred_u1 as u8;
                ruv[4 * mb_idx + 2] = pred_v0 as u8;
                ruv[4 * mb_idx + 3] = pred_v1 as u8;
                for b in 0..16 {
                    y_ac[mb_idx * 256 + b * 16] = ldc_s[b];
                }
                for b in 0..4 {
                    uv_ac[mb_idx * 128 + b * 16] = udc_s[b];
                    uv_ac[mb_idx * 128 + 64 + b * 16] = vdc_s[b];
                }
            }
            let my_ac_ro = &y_ac[mb_idx * 256..(mb_idx + 1) * 256];
            let muv_ac_ro = &uv_ac[mb_idx * 128..(mb_idx + 1) * 128];
            pred_y = idct_right_col_sum(my_ac_ro, &ldc_s, pred_y, qp);
            let (nu0, nu1) = idct_right_col_chroma(&muv_ac_ro[0..64], &udc_s, pred_u0, pred_u1, qpc);
            let (nv0, nv1) =
                idct_right_col_chroma(&muv_ac_ro[64..128], &vdc_s, pred_v0, pred_v1, qpc);
            pred_u0 = nu0;
            pred_u1 = nu1;
            pred_v0 = nv0;
            pred_v1 = nv1;
        }
    }
    bw.rbsp_trailing();
    bw.pos
}

#[allow(clippy::too_many_arguments)]
pub fn encode_p_row_slice(
    out: &mut [u8],
    y_ac: &mut [i16],
    y_dc: &[i16],
    uv_ac: &mut [i16],
    uv_dc: &[i16],
    mut recon_y: Option<&mut [u8]>,
    mut recon_uv: Option<&mut [u8]>,
    mb_mode: Option<&[u8]>,
    mb_mv: Option<&[i16]>,
    mb_w: i32,
    mb_y: i32,
    qp: i32,
    frame_num: i32,
) -> usize {
    let qpc = qpc_for_qp(qp);
    let mut bw = BitWriter::new(out);
    bw.startcode(0x41);
    bw.ue((mb_y * mb_w) as u32);
    bw.ue(5);
    bw.ue(0);
    bw.put((frame_num & 15) as u32, 4);
    bw.put(0, 1);
    bw.put(0, 1);
    bw.put(0, 1);
    bw.se(qp - 26);
    bw.ue(2); // disable_deblocking_filter_idc = 2 (in-loop deblock, no cross-slice)
    bw.se(0); // slice_alpha_c0_offset_div2 = 0
    bw.se(0); // slice_beta_offset_div2 = 0

    let (mut pred_y, mut pred_u0, mut pred_u1, mut pred_v0, mut pred_v1) =
        (128i32, 128i32, 128i32, 128i32, 128i32);
    let mut left_y = [0u8; 4];
    let mut left_u = [0u8; 2];
    let mut left_v = [0u8; 2];
    let mut has_left_inter = false;
    let mut cur_mv_x = 0i32;
    let mut cur_mv_y = 0i32;
    let mut skip_run = 0u32;

    for mb_x in 0..mb_w {
        let mb_idx = (mb_y * mb_w + mb_x) as usize;
        let mode = mb_mode.map_or(0, |m| m[mb_idx]);

        if mode == 1 {
            if !has_left_inter || (cur_mv_x == 0 && cur_mv_y == 0) {
                skip_run += 1;
            } else {
                bw.ue(skip_run);
                skip_run = 0;
                bw.ue(0);
                bw.se(-cur_mv_x);
                bw.se(-cur_mv_y);
                bw.ue(0);
            }
            has_left_inter = true;
            cur_mv_x = 0;
            cur_mv_y = 0;
            pred_y = 128;
            pred_u0 = 128;
            pred_u1 = 128;
            pred_v0 = 128;
            pred_v1 = 128;
            left_y = [0; 4];
            left_u = [0; 2];
            left_v = [0; 2];
            continue;
        }

        if mode == 2
            && let Some(mvs) = mb_mv
        {
            let mvx = mvs[mb_idx * 2] as i32;
            let mvy = mvs[mb_idx * 2 + 1] as i32;
            let mvp_x = if has_left_inter { cur_mv_x } else { 0 };
            let mvp_y = if has_left_inter { cur_mv_y } else { 0 };

            let my_ac = &y_ac[mb_idx * 256..(mb_idx + 1) * 256];
            let muv_ac = &uv_ac[mb_idx * 128..(mb_idx + 1) * 128];
            let muv_dc = &uv_dc[mb_idx * 8..(mb_idx + 1) * 8];

            let mut cdc_u_q = [0i16; 4];
            let mut cdc_v_q = [0i16; 4];
            hadamard2x2_fwd(&muv_dc[0..4], 0, 0, &mut cdc_u_q, qpc);
            hadamard2x2_fwd(&muv_dc[4..8], 0, 0, &mut cdc_v_q, qpc);

            let mut cbp_l = 0i32;
            for q in 0..4 {
                let mut nz = false;
                'ql: for b in q * 4..q * 4 + 4 {
                    for k in 0..16 {
                        if my_ac[b * 16 + k] != 0 {
                            nz = true;
                            break 'ql;
                        }
                    }
                }
                if nz {
                    cbp_l |= 1 << q;
                }
            }
            let mut has_c_ac = false;
            'cal: for b in 0..8 {
                for k in 1..16 {
                    if muv_ac[b * 16 + k] != 0 {
                        has_c_ac = true;
                        break 'cal;
                    }
                }
            }
            let has_c_dc = (0..4).any(|k| cdc_u_q[k] != 0 || cdc_v_q[k] != 0);
            let cbp_c = if has_c_ac {
                2
            } else if has_c_dc {
                1
            } else {
                0
            };
            let cbp = cbp_l | (cbp_c << 4);

            // Bit-exact P_Skip folding: in single-row slices (above MB unavailable),
            // H.264 8.4.1.1 P_Skip always has MV=(0,0). Fold when cbp==0 and mv==(0,0)
            // and left MV is also (0,0)/intra (matching decode_slice).
            if cbp == 0 && mvx == 0 && mvy == 0 && (!has_left_inter || (cur_mv_x == 0 && cur_mv_y == 0)) {
                skip_run += 1;
                has_left_inter = true;
                cur_mv_x = 0;
                cur_mv_y = 0;
                pred_y = 128;
                pred_u0 = 128;
                pred_u1 = 128;
                pred_v0 = 128;
                pred_v1 = 128;
                left_y = [0; 4];
                left_u = [0; 2];
                left_v = [0; 2];
                continue;
            }

            bw.ue(skip_run);
            skip_run = 0;

            bw.ue(0);
            bw.se(mvx - mvp_x);
            bw.se(mvy - mvp_y);
            bw.ue(inter_cbp_to_code(cbp));

            let mut ny = [0u8; 16];
            let mut nu = [0u8; 4];
            let mut nv = [0u8; 4];
            if cbp != 0 {
                bw.se(0);
                for q in 0..4 {
                    if (cbp_l & (1 << q)) == 0 {
                        continue;
                    }
                    for b in q * 4..q * 4 + 4 {
                        let nc = nc_luma(&ny, &left_y, mb_x, b);
                        ny[b] = encode_block(&mut bw, &my_ac[b * 16..b * 16 + 16], 16, nc) as u8;
                    }
                }
                if cbp_c >= 1 {
                    encode_block(&mut bw, &cdc_u_q, 4, -1);
                    encode_block(&mut bw, &cdc_v_q, 4, -1);
                }
                if cbp_c == 2 {
                    for b in 0..4 {
                        let nc = nc_chroma(&nu, &left_u, mb_x, b);
                        nu[b] = encode_block(&mut bw, &muv_ac[b * 16 + 1..b * 16 + 16], 15, nc)
                            as u8;
                    }
                    for b in 0..4 {
                        let nc = nc_chroma(&nv, &left_v, mb_x, b);
                        nv[b] = encode_block(
                            &mut bw,
                            &muv_ac[(b + 4) * 16 + 1..(b + 4) * 16 + 16],
                            15,
                            nc,
                        ) as u8;
                    }
                }
            }
            left_y = [
                ny[XY2BLK[3] as usize],
                ny[XY2BLK[7] as usize],
                ny[XY2BLK[11] as usize],
                ny[XY2BLK[15] as usize],
            ];
            left_u = [nu[1], nu[3]];
            left_v = [nv[1], nv[3]];
            has_left_inter = true;
            cur_mv_x = mvx;
            cur_mv_y = mvy;
            if recon_y.is_some() {
                let mut udc = [0i16; 4];
                let mut vdc = [0i16; 4];
                hadamard2x2_inv(&cdc_u_q, qpc, &mut udc);
                hadamard2x2_inv(&cdc_v_q, qpc, &mut vdc);
                let scale = V[(qp % 6) as usize][0] * (1i32 << (qp / 6));
                for b in 0..16 {
                    let k = mb_idx * 256 + b * 16;
                    y_ac[k] = ((y_ac[k] as i64) * (scale as i64)) as i16;
                }
                for b in 0..4 {
                    uv_ac[mb_idx * 128 + b * 16] = udc[b];
                    uv_ac[mb_idx * 128 + 64 + b * 16] = vdc[b];
                }
            }
            pred_y = 128;
            pred_u0 = 128;
            pred_u1 = 128;
            pred_v0 = 128;
            pred_v1 = 128;
            continue;
        }

        // I_16x16 intra MB in P-slice
        bw.ue(skip_run);
        skip_run = 0;
        let my_ac = &y_ac[mb_idx * 256..(mb_idx + 1) * 256];
        let my_dc = &y_dc[mb_idx * 16..(mb_idx + 1) * 16];
        let muv_ac = &uv_ac[mb_idx * 128..(mb_idx + 1) * 128];
        let muv_dc = &uv_dc[mb_idx * 8..(mb_idx + 1) * 8];

        let mut ldc_q = [0i16; 16];
        let mut cdc_u_q = [0i16; 4];
        let mut cdc_v_q = [0i16; 4];
        hadamard4x4_fwd(my_dc, pred_y, &mut ldc_q, qp);
        hadamard2x2_fwd(&muv_dc[0..4], pred_u0, pred_u1, &mut cdc_u_q, qpc);
        hadamard2x2_fwd(&muv_dc[4..8], pred_v0, pred_v1, &mut cdc_v_q, qpc);

        let mut has_l_ac = false;
        'yl2: for b in 0..16 {
            for k in 1..16 {
                if my_ac[b * 16 + k] != 0 {
                    has_l_ac = true;
                    break 'yl2;
                }
            }
        }
        let mut has_c_ac = false;
        'cl2: for b in 0..8 {
            for k in 1..16 {
                if muv_ac[b * 16 + k] != 0 {
                    has_c_ac = true;
                    break 'cl2;
                }
            }
        }
        let has_c_dc = (0..4).any(|k| cdc_u_q[k] != 0 || cdc_v_q[k] != 0);
        let cbp_c = if has_c_ac {
            2
        } else if has_c_dc {
            1
        } else {
            0
        };
        let i_mb_type = 1 + 2 + (cbp_c << 2) + if has_l_ac { 12 } else { 0 };
        bw.ue((5 + i_mb_type) as u32);
        bw.ue(0);
        bw.se(0);

        let mut ny = [0u8; 16];
        let mut nu = [0u8; 4];
        let mut nv = [0u8; 4];
        let nc_dc = if mb_x > 0 { left_y[0] as i32 } else { 0 };
        encode_block(&mut bw, &ldc_q, 16, nc_dc);
        if has_l_ac {
            for b in 0..16 {
                let nc = nc_luma(&ny, &left_y, mb_x, b);
                ny[b] = encode_block(&mut bw, &my_ac[b * 16 + 1..b * 16 + 16], 15, nc) as u8;
            }
        }
        if cbp_c >= 1 {
            encode_block(&mut bw, &cdc_u_q, 4, -1);
            encode_block(&mut bw, &cdc_v_q, 4, -1);
        }
        if cbp_c == 2 {
            for b in 0..4 {
                let nc = nc_chroma(&nu, &left_u, mb_x, b);
                nu[b] = encode_block(&mut bw, &muv_ac[b * 16 + 1..b * 16 + 16], 15, nc) as u8;
            }
            for b in 0..4 {
                let nc = nc_chroma(&nv, &left_v, mb_x, b);
                nv[b] = encode_block(
                    &mut bw,
                    &muv_ac[(b + 4) * 16 + 1..(b + 4) * 16 + 16],
                    15,
                    nc,
                ) as u8;
            }
        }

        left_y = [
            ny[XY2BLK[3] as usize],
            ny[XY2BLK[7] as usize],
            ny[XY2BLK[11] as usize],
            ny[XY2BLK[15] as usize],
        ];
        left_u = [nu[1], nu[3]];
        left_v = [nv[1], nv[3]];
        has_left_inter = false;
        cur_mv_x = 0;
        cur_mv_y = 0;

        let next_is_intra = mb_x + 1 < mb_w && mb_mode.is_none_or(|m| m[mb_idx + 1] == 0);
        if recon_y.is_some() || next_is_intra {
            let mut ldc_s = [0i16; 16];
            let mut udc_s = [0i16; 4];
            let mut vdc_s = [0i16; 4];
            hadamard4x4_inv(&ldc_q, qp, &mut ldc_s);
            hadamard2x2_inv(&cdc_u_q, qpc, &mut udc_s);
            hadamard2x2_inv(&cdc_v_q, qpc, &mut vdc_s);
            if let (Some(ry), Some(ruv)) = (recon_y.as_deref_mut(), recon_uv.as_deref_mut()) {
                ry[mb_idx] = pred_y as u8;
                ruv[4 * mb_idx] = pred_u0 as u8;
                ruv[4 * mb_idx + 1] = pred_u1 as u8;
                ruv[4 * mb_idx + 2] = pred_v0 as u8;
                ruv[4 * mb_idx + 3] = pred_v1 as u8;
                for b in 0..16 {
                    y_ac[mb_idx * 256 + b * 16] = ldc_s[b];
                }
                for b in 0..4 {
                    uv_ac[mb_idx * 128 + b * 16] = udc_s[b];
                    uv_ac[mb_idx * 128 + 64 + b * 16] = vdc_s[b];
                }
            }
            let my_ac_ro = &y_ac[mb_idx * 256..(mb_idx + 1) * 256];
            let muv_ac_ro = &uv_ac[mb_idx * 128..(mb_idx + 1) * 128];
            pred_y = idct_right_col_sum(my_ac_ro, &ldc_s, pred_y, qp);
            let (nu0, nu1) = idct_right_col_chroma(&muv_ac_ro[0..64], &udc_s, pred_u0, pred_u1, qpc);
            let (nv0, nv1) =
                idct_right_col_chroma(&muv_ac_ro[64..128], &vdc_s, pred_v0, pred_v1, qpc);
            pred_u0 = nu0;
            pred_u1 = nu1;
            pred_v0 = nv0;
            pred_v1 = nv1;
        }
    }
    if skip_run > 0 {
        bw.ue(skip_run);
    }
    bw.rbsp_trailing();
    bw.pos
}

#[allow(clippy::too_many_arguments)]
pub fn decode_slice(
    ebsp: &[u8],
    rbsp_scratch: &mut [u8],
    y_q: &mut [i16],
    uv_q: &mut [i16],
    y_pred: &mut [u8],
    uv_pred: &mut [u8],
    mut mb_mode: Option<&mut [u8]>,
    mut mb_mv: Option<&mut [i16]>,
    is_idr: bool,
    mb_w: i32,
    mb_h: i32,
    pps_init_qp: i32,
) -> i32 {
    let rlen = ebsp_to_rbsp(ebsp, rbsp_scratch);
    let mut br = BitReader::new(&rbsp_scratch[..rlen]);

    let first_mb = br.ue() as i32;
    let slice_type = br.ue() as i32;
    let is_p = slice_type == 0 || slice_type == 5;
    let _ = br.ue();
    let _ = br.get(4);
    if is_idr {
        let _ = br.ue();
    }
    if is_p {
        if br.get1() != 0 {
            let _ = br.ue();
        }
        if br.get1() != 0 {
            loop {
                let op = br.ue();
                if op == 3 || br.at_end() {
                    break;
                }
                let _ = br.ue();
            }
        }
    }
    if is_idr {
        let _ = br.get(2);
    } else {
        let _ = br.get1();
    }
    let mut qp = pps_init_qp + br.se();
    let disable_dblk = br.ue() as i32;
    if disable_dblk != 1 {
        let _ = br.se();
        let _ = br.se();
    }
    let mut qpc: i32;

    let (mut pred_y, mut pred_u0, mut pred_u1, mut pred_v0, mut pred_v1) =
        (128i32, 128i32, 128i32, 128i32, 128i32);
    let mut left_y = [0u8; 4];
    let mut left_u = [0u8; 2];
    let mut left_v = [0u8; 2];
    let mut has_left_inter = false;
    let mut cur_mv_x = 0i32;
    let mut cur_mv_y = 0i32;
    let mb_y = first_mb / mb_w;
    let mut mb_x = first_mb % mb_w;

    while mb_x < mb_w && mb_y < mb_h {
        if br.at_end() {
            break;
        }
        if is_p {
            let skip_run = br.ue();
            let mut sk = 0u32;
            while sk < skip_run && mb_x < mb_w {
                let sidx = (mb_y * mb_w + mb_x) as usize;
                let smvx = if has_left_inter && (cur_mv_x != 0 || cur_mv_y != 0) {
                    cur_mv_x
                } else {
                    0
                };
                let smvy = if has_left_inter && (cur_mv_x != 0 || cur_mv_y != 0) {
                    cur_mv_y
                } else {
                    0
                };
                if let Some(m) = mb_mode.as_deref_mut() {
                    m[sidx] = 1;
                }
                if let Some(mv) = mb_mv.as_deref_mut() {
                    mv[sidx * 2] = smvx as i16;
                    mv[sidx * 2 + 1] = smvy as i16;
                }
                has_left_inter = true;
                cur_mv_x = smvx;
                cur_mv_y = smvy;
                pred_y = 128;
                pred_u0 = 128;
                pred_u1 = 128;
                pred_v0 = 128;
                pred_v1 = 128;
                left_y = [0; 4];
                left_u = [0; 2];
                left_v = [0; 2];
                sk += 1;
                mb_x += 1;
            }
            if mb_x >= mb_w || br.at_end() {
                break;
            }
        }

        let mb_idx = (mb_y * mb_w + mb_x) as usize;
        let my_q = &mut y_q[mb_idx * 256..(mb_idx + 1) * 256];
        let muv_q = &mut uv_q[mb_idx * 128..(mb_idx + 1) * 128];
        my_q.fill(0);
        muv_q.fill(0);

        let raw_type = br.ue() as i32;
        if is_p && raw_type == 0 {
            let mvd_x = br.se();
            let mvd_y = br.se();
            let mvx = (if has_left_inter { cur_mv_x } else { 0 }) + mvd_x;
            let mvy = (if has_left_inter { cur_mv_y } else { 0 }) + mvd_y;
            let cbp_code = br.ue();
            if cbp_code >= 48 {
                return -8;
            }
            let cbp = INTER_CBP[cbp_code as usize] as i32;
            let cbp_l = cbp & 15;
            let cbp_c = cbp >> 4;
            let mut ny = [0u8; 16];
            let mut nu = [0u8; 4];
            let mut nv = [0u8; 4];
            if cbp != 0 {
                qp += br.se();
                qpc = qpc_for_qp(qp);
                let qp_mod = (qp % 6) as usize;
                let qp_div = qp / 6;
                let v0 = V[qp_mod][0];
                for q in 0..4 {
                    if (cbp_l & (1 << q)) == 0 {
                        continue;
                    }
                    for b in q * 4..q * 4 + 4 {
                        let nc = nc_luma(&ny, &left_y, mb_x, b);
                        let tc = decode_block(&mut br, &mut my_q[b * 16..b * 16 + 16], 16, nc);
                        if tc < 0 {
                            return -9;
                        }
                        ny[b] = tc as u8;
                        my_q[b * 16] = (((my_q[b * 16] as i32) * v0) << qp_div) as i16;
                    }
                }
                let mut cdc_u_q = [0i16; 4];
                let mut cdc_v_q = [0i16; 4];
                if cbp_c >= 1 {
                    if decode_block(&mut br, &mut cdc_u_q, 4, -1) < 0 {
                        return -10;
                    }
                    if decode_block(&mut br, &mut cdc_v_q, 4, -1) < 0 {
                        return -11;
                    }
                    let mut udc_s = [0i16; 4];
                    let mut vdc_s = [0i16; 4];
                    hadamard2x2_inv(&cdc_u_q, qpc, &mut udc_s);
                    hadamard2x2_inv(&cdc_v_q, qpc, &mut vdc_s);
                    for b in 0..4 {
                        muv_q[b * 16] = udc_s[b];
                        muv_q[(b + 4) * 16] = vdc_s[b];
                    }
                }
                if cbp_c == 2 {
                    for b in 0..4 {
                        let nc = nc_chroma(&nu, &left_u, mb_x, b);
                        let tc = decode_block(&mut br, &mut muv_q[b * 16 + 1..b * 16 + 16], 15, nc);
                        if tc < 0 {
                            return -12;
                        }
                        nu[b] = tc as u8;
                    }
                    for b in 0..4 {
                        let nc = nc_chroma(&nv, &left_v, mb_x, b);
                        let tc = decode_block(
                            &mut br,
                            &mut muv_q[(b + 4) * 16 + 1..(b + 4) * 16 + 16],
                            15,
                            nc,
                        );
                        if tc < 0 {
                            return -13;
                        }
                        nv[b] = tc as u8;
                    }
                }
            }
            if let Some(m) = mb_mode.as_deref_mut() {
                m[mb_idx] = if cbp == 0 { 1 } else { 2 };
            }
            if let Some(mv) = mb_mv.as_deref_mut() {
                mv[mb_idx * 2] = mvx as i16;
                mv[mb_idx * 2 + 1] = mvy as i16;
            }
            left_y = [
                ny[XY2BLK[3] as usize],
                ny[XY2BLK[7] as usize],
                ny[XY2BLK[11] as usize],
                ny[XY2BLK[15] as usize],
            ];
            left_u = [nu[1], nu[3]];
            left_v = [nv[1], nv[3]];
            has_left_inter = true;
            cur_mv_x = mvx;
            cur_mv_y = mvy;
            pred_y = 128;
            pred_u0 = 128;
            pred_u1 = 128;
            pred_v0 = 128;
            pred_v1 = 128;
            mb_x += 1;
            continue;
        }

        if let Some(m) = mb_mode.as_deref_mut() {
            m[mb_idx] = 0;
        }
        if let Some(mv) = mb_mv.as_deref_mut() {
            mv[mb_idx * 2] = 0;
            mv[mb_idx * 2 + 1] = 0;
        }
        let mb_type = if is_p { raw_type - 5 } else { raw_type };
        if !(1..=24).contains(&mb_type) {
            return -1;
        }
        let _ = br.ue();
        let mt = mb_type - 1;
        let cbp_l = mt >= 12;
        let cbp_c = (mt % 12) >> 2;
        qp += br.se();
        qpc = qpc_for_qp(qp);

        let mut ldc_q = [0i16; 16];
        let mut cdc_u_q = [0i16; 4];
        let mut cdc_v_q = [0i16; 4];
        let mut ny = [0u8; 16];
        let mut nu = [0u8; 4];
        let mut nv = [0u8; 4];
        let nc_dc = if mb_x > 0 { left_y[0] as i32 } else { 0 };
        if decode_block(&mut br, &mut ldc_q, 16, nc_dc) < 0 {
            return -2;
        }
        if cbp_l {
            for b in 0..16 {
                let nc = nc_luma(&ny, &left_y, mb_x, b);
                let tc = decode_block(&mut br, &mut my_q[b * 16 + 1..b * 16 + 16], 15, nc);
                if tc < 0 {
                    return -3;
                }
                ny[b] = tc as u8;
            }
        }
        if cbp_c >= 1 {
            if decode_block(&mut br, &mut cdc_u_q, 4, -1) < 0 {
                return -4;
            }
            if decode_block(&mut br, &mut cdc_v_q, 4, -1) < 0 {
                return -5;
            }
        }
        if cbp_c == 2 {
            for b in 0..4 {
                let nc = nc_chroma(&nu, &left_u, mb_x, b);
                let tc = decode_block(&mut br, &mut muv_q[b * 16 + 1..b * 16 + 16], 15, nc);
                if tc < 0 {
                    return -6;
                }
                nu[b] = tc as u8;
            }
            for b in 0..4 {
                let nc = nc_chroma(&nv, &left_v, mb_x, b);
                let tc = decode_block(
                    &mut br,
                    &mut muv_q[(b + 4) * 16 + 1..(b + 4) * 16 + 16],
                    15,
                    nc,
                );
                if tc < 0 {
                    return -7;
                }
                nv[b] = tc as u8;
            }
        }

        let mut ldc_s = [0i16; 16];
        let mut udc_s = [0i16; 4];
        let mut vdc_s = [0i16; 4];
        hadamard4x4_inv(&ldc_q, qp, &mut ldc_s);
        hadamard2x2_inv(&cdc_u_q, qpc, &mut udc_s);
        hadamard2x2_inv(&cdc_v_q, qpc, &mut vdc_s);
        for b in 0..16 {
            my_q[b * 16] = ldc_s[b];
        }
        for b in 0..4 {
            muv_q[b * 16] = udc_s[b];
            muv_q[(b + 4) * 16] = vdc_s[b];
        }
        y_pred[mb_idx] = pred_y as u8;
        uv_pred[mb_idx * 4] = pred_u0 as u8;
        uv_pred[mb_idx * 4 + 1] = pred_u1 as u8;
        uv_pred[mb_idx * 4 + 2] = pred_v0 as u8;
        uv_pred[mb_idx * 4 + 3] = pred_v1 as u8;

        left_y = [
            ny[XY2BLK[3] as usize],
            ny[XY2BLK[7] as usize],
            ny[XY2BLK[11] as usize],
            ny[XY2BLK[15] as usize],
        ];
        left_u = [nu[1], nu[3]];
        left_v = [nv[1], nv[3]];
        has_left_inter = false;
        cur_mv_x = 0;
        cur_mv_y = 0;

        if mb_x + 1 < mb_w {
            pred_y = idct_right_col_sum(my_q, &ldc_s, pred_y, qp);
            let (nu0, nu1) = idct_right_col_chroma(&muv_q[0..64], &udc_s, pred_u0, pred_u1, qpc);
            let (nv0, nv1) = idct_right_col_chroma(&muv_q[64..128], &vdc_s, pred_v0, pred_v1, qpc);
            pred_u0 = nu0;
            pred_u1 = nu1;
            pred_v0 = nv0;
            pred_v1 = nv1;
        }
        mb_x += 1;
    }
    qp
}

pub fn parse_sps(ebsp: &[u8]) -> Option<(i32, i32, u32, u32, i32)> {
    if ebsp.is_empty() {
        return None;
    }
    let mut rbsp = [0u8; 256];
    let src = if ebsp.len() > 256 { &ebsp[..256] } else { ebsp };
    let rlen = ebsp_to_rbsp(src, &mut rbsp);
    let mut br = BitReader::new(&rbsp[..rlen]);
    let profile_idc = br.get(8) as i32;
    let _ = br.get(8);
    let _ = br.get(8);
    let _ = br.ue();
    if matches!(profile_idc, 100 | 110 | 122 | 244) {
        let cf = br.ue();
        if cf == 3 {
            let _ = br.get1();
        }
        let _ = br.ue();
        let _ = br.ue();
        let _ = br.get1();
        if br.get1() != 0 {
            return None;
        }
    }
    let _ = br.ue();
    let poc_type = br.ue();
    if poc_type == 0 {
        let _ = br.ue();
    } else if poc_type == 1 {
        let _ = br.get1();
        let _ = br.se();
        let _ = br.se();
        let n = br.ue();
        for _ in 0..n {
            if br.at_end() {
                break;
            }
            let _ = br.se();
        }
    }
    let _ = br.ue();
    let _ = br.get1();
    let mb_w = br.ue() as i32 + 1;
    let mb_h = br.ue() as i32 + 1;
    if br.get1() == 0 {
        return None;
    }
    let _ = br.get1();
    let mut w = mb_w * 16;
    let mut h = mb_h * 16;
    if br.get1() != 0 {
        let cl = br.ue() as i32;
        let cr = br.ue() as i32;
        let ct = br.ue() as i32;
        let cb = br.ue() as i32;
        w -= 2 * (cl + cr);
        h -= 2 * (ct + cb);
    }
    let mut fps_n = 0u32;
    let mut fps_d = 0u32;
    let mut square = 0i32;
    if br.get1() != 0 {
        if br.get1() != 0 {
            let sar = br.get(8);
            square = i32::from(sar == 1);
            if sar == 255 {
                let _ = br.get(32);
            }
        }
        if br.get1() != 0 {
            let _ = br.get1();
        }
        if br.get1() != 0 {
            let _ = br.get(4);
            if br.get1() != 0 {
                let _ = br.get(24);
            }
        }
        if br.get1() != 0 {
            let _ = br.ue();
            let _ = br.ue();
        }
        if br.get1() != 0 {
            let tick = br.get(32);
            let scale = br.get(32);
            if tick != 0 && scale != 0 && ((scale & 1) == 0 || tick <= 0x7fff_ffff) {
                fps_n = if (scale & 1) != 0 { scale } else { scale / 2 };
                fps_d = if (scale & 1) != 0 { tick * 2 } else { tick };
            }
        }
    }
    Some((w, h, fps_n, fps_d, square))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sps_pps_vui_roundtrip() {
        let cases: &[(i32, i32, u32, u32)] = &[
            (1280, 720, 30, 1),
            (1920, 1080, 30000, 1001),
            (640, 360, 24000, 1001),
            (854, 480, 25, 1),
            (3840, 2160, 60, 1),
            (64, 64, 1, 1),
        ];
        for &(w, h, fn_, fd) in cases {
            let mut buf = [0u8; 256];
            let used = write_sps_pps(&mut buf, w, h, fn_, fd);
            assert!(used > 10 && used <= 256 && buf[4] == 0x67);
            let mut end = 5;
            while end + 4 < used && &buf[end..end + 4] != b"\0\0\0\x01" {
                end += 1;
            }
            assert!(end + 4 < used && buf[end + 4] == 0x68);
            let parsed = parse_sps(&buf[5..end]).expect("parse_sps");
            assert_eq!(parsed, (w, h, fn_, fd, 1));
        }
    }

    #[test]
    fn ebsp_emulation_prevention_roundtrip() {
        let ebsp = [0u8, 0, 3, 0, 0, 3, 1, 0, 0, 3, 2, 0, 0, 3, 3, 0xaa];
        let mut rbsp = [0u8; 32];
        let n = ebsp_to_rbsp(&ebsp, &mut rbsp);
        assert_eq!(&rbsp[..n], &[0u8, 0, 0, 0, 1, 0, 0, 2, 0, 0, 3, 0xaa]);
    }

    #[test]
    fn cavlc_block_roundtrip_all_nc() {
        let samples: &[(&[i16], usize)] = &[
            (&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 16),
            (&[5, -3, 0, 1, 0, -1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0], 16),
            (&[42, -17, 9, -4, 3, -2, 2, -1, 1, -1, 1, 0, 0, 0, 0, 0], 16),
            (&[100, -80, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 16),
            (&[2, 0, -1, 1], 4),
        ];
        for &(coeffs, max_c) in samples {
            let ncs: &[i32] = if max_c == 4 { &[-1] } else { &[0, 2, 4, 8] };
            for &nc in ncs {
                let mut buf = [0u8; 64];
                let mut bw = BitWriter::new(&mut buf);
                let tc_e = encode_block(&mut bw, coeffs, max_c, nc);
                bw.rbsp_trailing();
                let blen = bw.pos;
                let mut rbsp = [0u8; 64];
                let rlen = ebsp_to_rbsp(&buf[..blen], &mut rbsp);
                let mut br = BitReader::new(&rbsp[..rlen]);
                let mut out = [0i16; 16];
                let tc_d = decode_block(&mut br, &mut out, max_c, nc);
                assert_eq!(tc_d, tc_e, "nc={nc} max_c={max_c}");
                assert_eq!(&out[..max_c], coeffs, "nc={nc} max_c={max_c}");
            }
        }
    }

    #[test]
    fn i_row_slice_encode_decode_roundtrip() {
        let mb_w = 4usize;
        let mut y_ac = [0i16; 4 * 256];
        let mut y_dc = [2048i16; 4 * 16];
        let mut uv_ac = [0i16; 4 * 128];
        let mut uv_dc = [2048i16; 4 * 8];
        y_ac[1] = 3;
        y_ac[256 + 17] = -2;
        y_dc[16] = 2200;
        uv_dc[0] = 1900;
        uv_ac[1] = 1;
        let mut ry = [0u8; 4];
        let mut ruv = [0u8; 16];
        let mut bs = [0u8; 512];
        let n = encode_row_slice(
            &mut bs,
            &mut y_ac,
            &y_dc,
            &mut uv_ac,
            &uv_dc,
            Some(&mut ry),
            Some(&mut ruv),
            mb_w as i32,
            0,
            24,
            1,
        );
        assert!(n > 6 && bs[4] == 0x65);

        let mut rbsp = [0u8; 512];
        let mut dec_yq = [0i16; 4 * 256];
        let mut dec_uvq = [0i16; 4 * 128];
        let mut dec_yp = [0u8; 4];
        let mut dec_uvp = [0u8; 16];
        let qp = decode_slice(
            &bs[5..n],
            &mut rbsp,
            &mut dec_yq,
            &mut dec_uvq,
            &mut dec_yp,
            &mut dec_uvp,
            None,
            None,
            true,
            mb_w as i32,
            1,
            26,
        );
        assert_eq!(qp, 24);
        assert_eq!(dec_yq, y_ac);
        assert_eq!(dec_uvq, uv_ac);
        assert_eq!(dec_yp, ry);
        assert_eq!(dec_uvp, ruv);
    }

    #[test]
    fn p_row_slice_skip_inter_intra_roundtrip() {
        let mb_w = 4usize;
        let mut y_ac = [0i16; 4 * 256];
        let y_dc = [2048i16; 4 * 16];
        let mut uv_ac = [0i16; 4 * 128];
        let uv_dc = [2048i16; 4 * 8];
        let mode = [1u8, 2, 1, 0]; // skip, inter, skip-after-nonzero-mv, intra
        let mv = [0i16, 0, 4, -2, 0, 0, 0, 0];
        y_ac[256] = 2;
        y_ac[256 + 3] = -1;
        let mut ry = [0u8; 4];
        let mut ruv = [0u8; 16];
        let mut bs = [0u8; 512];
        let n = encode_p_row_slice(
            &mut bs,
            &mut y_ac,
            &y_dc,
            &mut uv_ac,
            &uv_dc,
            Some(&mut ry),
            Some(&mut ruv),
            Some(&mode),
            Some(&mv),
            mb_w as i32,
            0,
            25,
            1,
        );
        assert!(n > 6 && bs[4] == 0x41);

        let mut rbsp = [0u8; 512];
        let mut dec_yq = [0i16; 4 * 256];
        let mut dec_uvq = [0i16; 4 * 128];
        let mut dec_yp = [0u8; 4];
        let mut dec_uvp = [0u8; 16];
        let mut dec_mode = [0u8; 4];
        let mut dec_mv = [0i16; 8];
        let qp = decode_slice(
            &bs[5..n],
            &mut rbsp,
            &mut dec_yq,
            &mut dec_uvq,
            &mut dec_yp,
            &mut dec_uvp,
            Some(&mut dec_mode),
            Some(&mut dec_mv),
            false,
            mb_w as i32,
            1,
            26,
        );
        assert_eq!(qp, 25);
        assert_eq!(dec_mode, mode);
        assert_eq!(&dec_mv[2..4], &[4, -2]);
        assert_eq!(&dec_mv[4..6], &[0, 0]);
        assert_eq!(dec_yq, y_ac);
    }

    #[test]
    fn sps_vui_default_unspecified_and_explicit_bt709() {
        let mut def = [0u8; 128];
        let mut unspec = [0u8; 128];
        let mut bt709 = [0u8; 128];
        let n_def = write_sps_pps(&mut def, 3840, 2160, 24, 1);
        let n_unspec = write_sps_pps_vui(&mut unspec, 3840, 2160, 24, 1, 0, 2, 2, 2);
        let n_bt709 = write_sps_pps_vui(&mut bt709, 3840, 2160, 24, 1, 0, 1, 1, 1);
        assert_eq!(&def[..n_def], &unspec[..n_unspec]);
        assert!(n_bt709 >= n_def + 3);
        let sps_end = bt709[4..n_bt709]
            .windows(4)
            .position(|w| w == [0, 0, 0, 1])
            .unwrap()
            + 4;
        let info = parse_sps(&bt709[5..sps_end]).unwrap();
        assert_eq!((info.0, info.1), (3840, 2160));
    }
}
