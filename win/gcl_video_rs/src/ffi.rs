//! `extern "C"` FFI exports matching `win/gcl_kmdf/gcl_h264_cavlc.h` exactly.

use core::slice;

use crate::bitstream::ebsp_to_rbsp;
use crate::h264::{decode_slice, encode_p_row_slice, encode_row_slice, parse_sps, write_sps_pps};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_ebsp_to_rbsp(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
) -> usize {
    if src.is_null() || dst.is_null() || src_len == 0 {
        return 0;
    }
    let s = unsafe { slice::from_raw_parts(src, src_len) };
    let d = unsafe { slice::from_raw_parts_mut(dst, src_len) };
    ebsp_to_rbsp(s, d)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_write_sps_pps(
    out: *mut u8,
    cap: usize,
    w: i32,
    h: i32,
    fps_num: u32,
    fps_den: u32,
) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let buf = unsafe { slice::from_raw_parts_mut(out, cap) };
    write_sps_pps(buf, w, h, fps_num, fps_den)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_parse_sps(
    ebsp: *const u8,
    ebsp_len: usize,
    out_w: *mut i32,
    out_h: *mut i32,
    fps_n: *mut u32,
    fps_d: *mut u32,
    square: *mut i32,
) -> i32 {
    if ebsp.is_null()
        || out_w.is_null()
        || out_h.is_null()
        || fps_n.is_null()
        || fps_d.is_null()
        || square.is_null()
    {
        return -1;
    }
    let s = unsafe { slice::from_raw_parts(ebsp, ebsp_len) };
    match parse_sps(s) {
        Some((w, h, n, d, sq)) => {
            unsafe {
                *out_w = w;
                *out_h = h;
                *fps_n = n;
                *fps_d = d;
                *square = sq;
            }
            0
        }
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_encode_row_slice(
    out: *mut u8,
    cap: usize,
    y_ac: *mut i16,
    y_dc: *const i16,
    uv_ac: *mut i16,
    uv_dc: *const i16,
    recon_y: *mut u8,
    recon_uv: *mut u8,
    mb_w: i32,
    mb_y: i32,
    qp: i32,
    idr_pic_id: i32,
) -> usize {
    if out.is_null() || y_ac.is_null() || y_dc.is_null() || uv_ac.is_null() || uv_dc.is_null() {
        return 0;
    }
    if mb_w <= 0 || mb_y < 0 {
        return 0;
    }
    let n_mbs = ((mb_y as usize) + 1) * (mb_w as usize);
    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let yac = unsafe { slice::from_raw_parts_mut(y_ac, n_mbs * 256) };
    let ydc = unsafe { slice::from_raw_parts(y_dc, n_mbs * 16) };
    let uvac = unsafe { slice::from_raw_parts_mut(uv_ac, n_mbs * 128) };
    let uvdc = unsafe { slice::from_raw_parts(uv_dc, n_mbs * 8) };
    let ry = if recon_y.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(recon_y, n_mbs) })
    };
    let ruv = if recon_uv.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(recon_uv, n_mbs * 4) })
    };
    encode_row_slice(out_s, yac, ydc, uvac, uvdc, ry, ruv, mb_w, mb_y, qp, idr_pic_id)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_encode_p_row_slice(
    out: *mut u8,
    cap: usize,
    y_ac: *mut i16,
    y_dc: *const i16,
    uv_ac: *mut i16,
    uv_dc: *const i16,
    recon_y: *mut u8,
    recon_uv: *mut u8,
    mb_mode: *const u8,
    mb_mv: *const i16,
    mb_w: i32,
    mb_y: i32,
    qp: i32,
    frame_num: i32,
) -> usize {
    if out.is_null() || y_ac.is_null() || y_dc.is_null() || uv_ac.is_null() || uv_dc.is_null() {
        return 0;
    }
    if mb_w <= 0 || mb_y < 0 {
        return 0;
    }
    let n_mbs = ((mb_y as usize) + 1) * (mb_w as usize);
    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let yac = unsafe { slice::from_raw_parts_mut(y_ac, n_mbs * 256) };
    let ydc = unsafe { slice::from_raw_parts(y_dc, n_mbs * 16) };
    let uvac = unsafe { slice::from_raw_parts_mut(uv_ac, n_mbs * 128) };
    let uvdc = unsafe { slice::from_raw_parts(uv_dc, n_mbs * 8) };
    let ry = if recon_y.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(recon_y, n_mbs) })
    };
    let ruv = if recon_uv.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(recon_uv, n_mbs * 4) })
    };
    let mode = if mb_mode.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts(mb_mode, n_mbs) })
    };
    let mv = if mb_mv.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts(mb_mv, n_mbs * 2) })
    };
    encode_p_row_slice(
        out_s, yac, ydc, uvac, uvdc, ry, ruv, mode, mv, mb_w, mb_y, qp, frame_num,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_decode_slice(
    ebsp: *const u8,
    ebsp_len: usize,
    rbsp_scratch: *mut u8,
    y_q: *mut i16,
    uv_q: *mut i16,
    y_pred: *mut u8,
    uv_pred: *mut u8,
    mb_mode: *mut u8,
    mb_mv: *mut i16,
    is_idr: i32,
    mb_w: i32,
    mb_h: i32,
    pps_init_qp: i32,
) -> i32 {
    if ebsp.is_null()
        || rbsp_scratch.is_null()
        || y_q.is_null()
        || uv_q.is_null()
        || y_pred.is_null()
        || uv_pred.is_null()
        || mb_w <= 0
        || mb_h <= 0
    {
        return -1;
    }
    let n_mbs = (mb_w as usize) * (mb_h as usize);
    let ebsp_s = unsafe { slice::from_raw_parts(ebsp, ebsp_len) };
    let rbsp_s = unsafe { slice::from_raw_parts_mut(rbsp_scratch, ebsp_len) };
    let yq = unsafe { slice::from_raw_parts_mut(y_q, n_mbs * 256) };
    let uvq = unsafe { slice::from_raw_parts_mut(uv_q, n_mbs * 128) };
    let yp = unsafe { slice::from_raw_parts_mut(y_pred, n_mbs) };
    let uvp = unsafe { slice::from_raw_parts_mut(uv_pred, n_mbs * 4) };
    let mode = if mb_mode.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(mb_mode, n_mbs) })
    };
    let mv = if mb_mv.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(mb_mv, n_mbs * 2) })
    };
    decode_slice(
        ebsp_s,
        rbsp_s,
        yq,
        uvq,
        yp,
        uvp,
        mode,
        mv,
        is_idr != 0,
        mb_w,
        mb_h,
        pps_init_qp,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_find_next_nal(
    buf: *const u8,
    len: usize,
    start: usize,
    out_sc_pos: *mut usize,
    out_nal_start: *mut usize,
    out_next_pos: *mut usize,
    out_nal_type: *mut u8,
) -> i32 {
    if buf.is_null()
        || out_sc_pos.is_null()
        || out_nal_start.is_null()
        || out_next_pos.is_null()
        || out_nal_type.is_null()
    {
        return 0;
    }
    let slice = unsafe { slice::from_raw_parts(buf, len) };
    match crate::nal::find_next_nal(slice, start) {
        Some((sc, ns, nx, nt)) => {
            unsafe {
                *out_sc_pos = sc;
                *out_nal_start = ns;
                *out_next_pos = nx;
                *out_nal_type = nt;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_is_row_sps(nal_bytes: *const u8, len: usize) -> i32 {
    if nal_bytes.is_null() {
        return 0;
    }
    let slice = unsafe { slice::from_raw_parts(nal_bytes, len) };
    i32::from(crate::nal::is_row_sps(slice))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_parse_pps_info(
    nal_bytes: *const u8,
    len: usize,
    out_cabac: *mut i32,
    out_row_pps: *mut i32,
) -> i32 {
    if nal_bytes.is_null() || out_cabac.is_null() || out_row_pps.is_null() {
        return -1;
    }
    let slice = unsafe { slice::from_raw_parts(nal_bytes, len) };
    let (cabac, row_pps) = crate::nal::parse_pps_info(slice);
    unsafe {
        *out_cabac = i32::from(cabac);
        *out_row_pps = i32::from(row_pps);
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_check_row_slice_hdr(
    ebsp: *const u8,
    len: usize,
    nal_hdr: u8,
    expected_first_mb: u32,
) -> i32 {
    if ebsp.is_null() {
        return 0;
    }
    let slice = unsafe { slice::from_raw_parts(ebsp, len) };
    i32::from(crate::nal::check_row_slice_hdr(slice, nal_hdr, expected_first_mb))
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_h264_validate_row_frame(
    row_sps: i32,
    row_pps: i32,
    cabac: i32,
    mb_w: i32,
    mb_h: i32,
    buf: *const u8,
    buf_len: usize,
    end: u32,
    offs: *const u32,
    count: u32,
) -> i32 {
    if buf.is_null() || offs.is_null() || !offs.is_aligned() {
        return 0;
    }
    let b = unsafe { slice::from_raw_parts(buf, buf_len) };
    let o = unsafe { slice::from_raw_parts(offs, count as usize) };
    i32::from(crate::nal::validate_row_frame(
        row_sps != 0,
        row_pps != 0,
        cabac != 0,
        mb_w,
        mb_h,
        b,
        end,
        o,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_skip_sad_y_rs(qp: i32, rc_mode: u32) -> i32 {
    crate::rc::skip_sad_y(qp, rc_mode)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_validate_init_dims_rs(width: u32, height: u32, codec: i32) -> i32 {
    i32::from(crate::rc::validate_init_dims(width, height, codec))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_parse_config_rs(
    cfg: *const u8,
    cfg_len: usize,
    fps_num: u32,
    fps_den: u32,
    width: i32,
    height: i32,
    state: *mut crate::rc::EncCfgOut,
) -> i32 {
    if cfg.is_null() || state.is_null() {
        return 0;
    }
    let s = unsafe { slice::from_raw_parts(cfg, cfg_len) };
    i32::from(crate::rc::parse_enc_config(
        s,
        fps_num,
        fps_den,
        width,
        height,
        unsafe { &mut *state },
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_fill_preset_config_rs(
    cfg_body: *mut u8,
    cfg_len: usize,
    profile_guid: *const u8,
) -> i32 {
    if cfg_body.is_null() || profile_guid.is_null() {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(cfg_body, cfg_len) };
    let guid = unsafe { &*(profile_guid as *const [u8; 16]) };
    i32::from(crate::rc::fill_preset_config_body(dst, guid))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_classify_codec_rs(
    guid: *const u8,
    has_encoder: i32,
    av_mask: i32,
) -> i32 {
    if guid.is_null() {
        return -1;
    }
    let g = unsafe { &*(guid as *const [u8; 16]) };
    crate::rc::classify_codec_guid(g, has_encoder != 0, av_mask)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_query_caps_rs(codec: i32, cap_id: u32) -> i32 {
    crate::rc::query_encode_caps(codec, cap_id)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_fill_input_formats_rs(out_fmts: *mut i32, cap: u32) -> u32 {
    if out_fmts.is_null() || !out_fmts.is_aligned() || cap == 0 {
        return crate::rc::INPUT_FORMATS.len() as u32;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_fmts, cap as usize) };
    crate::rc::fill_input_formats(dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_adjust_frame_qp_rs(
    qp: i32,
    rc_mode: u32,
    avg_bitrate: u32,
    fps_num: u32,
    fps_den: u32,
    frame_bytes: usize,
) -> i32 {
    crate::rc::adjust_frame_qp(qp, rc_mode, avg_bitrate, fps_num, fps_den, frame_bytes)
}
