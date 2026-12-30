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

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_guid_count_rs(av_mask: i32) -> u32 {
    crate::rc::codec_guid_count(av_mask)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_fill_codec_guids_rs(
    av_mask: i32,
    out_guids: *mut u8,
    arr_sz: u32,
) -> u32 {
    if out_guids.is_null() || arr_sz == 0 {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_guids as *mut [u8; 16], arr_sz as usize) };
    crate::rc::fill_codec_guids(av_mask, dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_profile_guid_count_rs(codec: i32) -> u32 {
    crate::rc::profile_guid_count(codec)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_fill_profile_guids_rs(
    codec: i32,
    out_guids: *mut u8,
    arr_sz: u32,
) -> u32 {
    if out_guids.is_null() || arr_sz == 0 {
        return crate::rc::profile_guid_count(codec);
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_guids as *mut [u8; 16], arr_sz as usize) };
    crate::rc::fill_profile_guids(codec, dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_fill_preset_guids_rs(out_guids: *mut u8, arr_sz: u32) -> u32 {
    if out_guids.is_null() || arr_sz == 0 {
        return crate::rc::PRESET_GUIDS.len() as u32;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_guids as *mut [u8; 16], arr_sz as usize) };
    crate::rc::fill_preset_guids(dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_fill_preset_config_for_codec_rs(
    cfg_body: *mut u8,
    cfg_len: usize,
    codec: i32,
) -> i32 {
    if cfg_body.is_null() {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(cfg_body, cfg_len) };
    let guid = crate::rc::profile_guid_for_codec(codec);
    i32::from(crate::rc::fill_preset_config_body(dst, guid))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_classify_init_codec_rs(
    guid: *const u8,
    has_encoder: i32,
    av_mask: i32,
) -> i32 {
    if guid.is_null() {
        return -1;
    }
    let g = unsafe { &*(guid as *const [u8; 16]) };
    crate::rc::classify_init_codec_guid(g, has_encoder != 0, av_mask)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_validate_cpu_init_rs(
    codec: i32,
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
    enc_cfg: *const u8,
    enc_cfg_len: usize,
    state: *const crate::rc::EncCfgOut,
) -> i32 {
    if state.is_null() {
        return 2;
    }
    let cfg = if enc_cfg.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts(enc_cfg, enc_cfg_len) })
    };
    crate::rc::validate_cpu_codec_init(codec, width, height, fps_num, fps_den, cfg, unsafe {
        &*state
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_compute_work_sizes_rs(
    width: u32,
    height: u32,
    closed_loop: i32,
    out: *mut crate::rc::EncWorkSizes,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = crate::rc::compute_enc_work_sizes(width, height, closed_loop != 0);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_validate_input_buffer_rs(
    codec: i32,
    enc_w: i32,
    enc_h: i32,
    w: u32,
    h: u32,
    fmt: u32,
    out_pitch: *mut u32,
    out_cap: *mut usize,
) -> i32 {
    if out_pitch.is_null() || out_cap.is_null() {
        return 0;
    }
    match crate::rc::validate_and_size_input_buffer(codec, enc_w, enc_h, w, h, fmt) {
        Some((pitch, cap)) => {
            unsafe {
                *out_pitch = pitch;
                *out_cap = cap;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_bitstream_buf_cap_rs(width: i32, height: i32) -> usize {
    crate::rc::bitstream_buffer_cap(width, height)
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_validate_pic_input_rs(
    codec: i32,
    enc_w: i32,
    enc_h: i32,
    ib_w: u32,
    ib_h: u32,
    ib_fmt: u32,
    ib_pitch: u32,
    pic_fmt: u32,
    pic_pitch: i32,
    out: *mut crate::rc::EncPicInputOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::rc::validate_pic_input(
        codec, enc_w, enc_h, ib_w, ib_h, ib_fmt, ib_pitch, pic_fmt, pic_pitch,
    ) {
        Some(v) => {
            unsafe { *out = v };
            1
        }
        None => 0,
    }
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_decide_frame_step_rs(
    pic_flags: u32,
    has_ref: i32,
    gop_len: u32,
    frame_in_gop: u32,
    frame_num: i32,
    has_me_or_sad: i32,
    rc_mode: u32,
    qp: i32,
    qp_intra: i32,
    qp_inter_p: i32,
    out: *mut crate::rc::EncFrameStepOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = crate::rc::decide_frame_step(
            pic_flags,
            has_ref != 0,
            gop_len,
            frame_in_gop,
            frame_num,
            has_me_or_sad != 0,
            rc_mode,
            qp,
            qp_intra,
            qp_inter_p,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_query_arch_caps_rs(
    sm_major: u32,
    sm_minor: u32,
    codec: i32,
    cap_id: u32,
) -> i32 {
    let Some(arch) = crate::caps::GpuArch::from_sm(sm_major, sm_minor) else {
        return 0;
    };
    let Some(c) = crate::caps::VideoCodec::from_nvenc_idx(codec) else {
        return 0;
    };
    crate::caps::query_nvenc_arch_cap(arch, c, cap_id)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_dec_query_arch_caps_rs(
    sm_major: u32,
    sm_minor: u32,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
    out: *mut crate::caps::NvdecCapsOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let res = match (
        crate::caps::GpuArch::from_sm(sm_major, sm_minor),
        crate::caps::VideoCodec::from_cuvid(codec_type),
        crate::caps::ChromaFormat::from_cuvid(chroma_format),
    ) {
        (Some(arch), Some(codec), Some(chroma)) => {
            crate::caps::query_nvdec_arch_caps(arch, codec, chroma, bit_depth_minus8)
        }
        _ => crate::caps::NvdecCapsOut::UNSUPPORTED,
    };
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_dec_fill_caps_rs(
    codec_supported: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
    out: *mut crate::caps::NvdecCapsOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = crate::caps::gcl_runtime_dec_caps(
            codec_supported != 0,
            chroma_format,
            bit_depth_minus8,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_dec_parser_surfaces_rs(requested: u32) -> i32 {
    crate::nvdec::parser_surface_count(requested)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_dec_validate_create_rs(
    codec_supported: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
    output_format: i32,
    coded_w: u32,
    coded_h: u32,
) -> i32 {
    crate::nvdec::validate_create_decoder(
        codec_supported != 0,
        chroma_format,
        bit_depth_minus8,
        output_format,
        coded_w,
        coded_h,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_dec_compute_layout_rs(
    coded_w: u32,
    coded_h: u32,
    target_w: u32,
    target_h: u32,
    req_surfs: u32,
    software_only: i32,
    out: *mut crate::nvdec::DecLayoutOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    match crate::nvdec::compute_dec_layout(
        coded_w,
        coded_h,
        target_w,
        target_h,
        req_surfs,
        software_only != 0,
    ) {
        Some(v) => {
            unsafe { *out = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_dec_validate_slice_offsets_rs(
    curr_pic_idx: i32,
    num_surfaces: i32,
    bitstream_len: u32,
    in_offsets: *const u32,
    n_slices: u32,
    out_offsets: *mut u32,
    out_cap: usize,
) -> i32 {
    if in_offsets.is_null() || out_offsets.is_null() || !in_offsets.is_aligned() || !out_offsets.is_aligned() {
        return 0;
    }
    let inp = unsafe { slice::from_raw_parts(in_offsets, n_slices as usize) };
    let out = unsafe { slice::from_raw_parts_mut(out_offsets, out_cap) };
    i32::from(crate::nvdec::validate_slice_offsets(
        curr_pic_idx,
        num_surfaces,
        bitstream_len,
        inp,
        out,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_dec_strip_annexb_hdr_rs(
    data: *const u8,
    len: usize,
    out_skip: *mut usize,
    out_nal_hdr: *mut u8,
    out_is_idr: *mut i32,
) -> i32 {
    if data.is_null() || out_skip.is_null() || out_nal_hdr.is_null() || out_is_idr.is_null() {
        return 0;
    }
    let s = unsafe { slice::from_raw_parts(data, len) };
    let (skip, hdr, is_idr) = crate::nvdec::strip_annexb_nal_header(s);
    unsafe {
        *out_skip = skip;
        *out_nal_hdr = hdr;
        *out_is_idr = i32::from(is_idr);
    }
    1
}

// ===== NVENC Two-Pass / Lookahead / Adaptive B-frame FFI =====

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_parse_2pass_config_rs(
    cfg_bytes: *const u8,
    cfg_len: usize,
    enable_weighted_pred: i32,
    out: *mut crate::nvenc_2pass::Nvenc2PassConfig,
) -> i32 {
    if cfg_bytes.is_null() || out.is_null() {
        return 0;
    }
    let s = unsafe { slice::from_raw_parts(cfg_bytes, cfg_len) };
    i32::from(crate::nvenc_2pass::parse_nvenc_2pass_config(
        s,
        enable_weighted_pred != 0,
        unsafe { &mut *out },
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_enc_2pass_validate_aq_rs(enable_spatial_aq: i32, aq_strength: u8) -> i32 {
    i32::from(crate::nvenc_2pass::validate_aq_strength(
        enable_spatial_aq != 0,
        aq_strength,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_2pass_init_rs(
    cfg: *const crate::nvenc_2pass::Nvenc2PassConfig,
    width: i32,
    height: i32,
    fps_num: u32,
    fps_den: u32,
    out_state: *mut crate::nvenc_2pass::TwoPassRcState,
) -> i32 {
    if cfg.is_null() || out_state.is_null() {
        return 0;
    }
    let c = unsafe { &*cfg };
    if !crate::nvenc_2pass::validate_2pass_config(c) {
        return 0;
    }
    unsafe {
        *out_state = crate::nvenc_2pass::TwoPassRcState::init(c, width, height, fps_num, fps_den);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_2pass_plan_frame_rs(
    state: *const crate::nvenc_2pass::TwoPassRcState,
    complexity_q8: u32,
    pic_type: u32,
    out_budget_bits: *mut u64,
    out_qp: *mut i32,
) -> i32 {
    if state.is_null() || out_budget_bits.is_null() || out_qp.is_null() {
        return 0;
    }
    let (budget, qp) = unsafe { (&*state).plan_frame_qp(complexity_q8, pic_type) };
    unsafe {
        *out_budget_bits = budget;
        *out_qp = qp;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_2pass_commit_frame_rs(
    state: *mut crate::nvenc_2pass::TwoPassRcState,
    actual_bits: u64,
    complexity_q8: u32,
    is_intra: i32,
) -> i32 {
    if state.is_null() {
        return -1;
    }
    unsafe { (&mut *state).commit_frame(actual_bits, complexity_q8, is_intra != 0) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_lookahead_init_rs(
    cfg: *const crate::nvenc_2pass::Nvenc2PassConfig,
    out_planner: *mut crate::nvenc_2pass::LookaheadPlanner,
) -> i32 {
    if cfg.is_null() || out_planner.is_null() {
        return 0;
    }
    unsafe {
        *out_planner = crate::nvenc_2pass::LookaheadPlanner::new(&*cfg);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_lookahead_push_rs(
    planner: *mut crate::nvenc_2pass::LookaheadPlanner,
    entry: *const crate::nvenc_2pass::LookaheadEntry,
) -> i32 {
    if planner.is_null() || entry.is_null() {
        return 0;
    }
    i32::from(unsafe { (&mut *planner).push(*entry) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_lookahead_plan_gop_rs(
    planner: *mut crate::nvenc_2pass::LookaheadPlanner,
    flush: i32,
    out_frames: *mut crate::nvenc_2pass::PlannedFrame,
    out_cap: usize,
) -> usize {
    if planner.is_null() || out_frames.is_null() || out_cap == 0 {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_frames, out_cap) };
    unsafe { (&mut *planner).plan_next_minigop(flush != 0, dst) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_enc_lookahead_plan_sync_rs(
    planner: *mut crate::nvenc_2pass::LookaheadPlanner,
    entry: *const crate::nvenc_2pass::LookaheadEntry,
    out_frame: *mut crate::nvenc_2pass::PlannedFrame,
) -> i32 {
    if planner.is_null() || entry.is_null() || out_frame.is_null() {
        return 0;
    }
    unsafe {
        *out_frame = (&mut *planner).plan_sync_frame(*entry);
    }
    1
}

// ===== NVDEC H.265 / HEVC Main 10 L5.1 (P010 / P016) FFI =====

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc10_parse_nal_hdr_rs(
    data: *const u8,
    len: usize,
    out_hdr: *mut crate::nvdec_hevc10::HevcNalHeader,
) -> i32 {
    if data.is_null() || out_hdr.is_null() || len < 2 {
        return 0;
    }
    let s = unsafe { slice::from_raw_parts(data, len) };
    match crate::nvdec_hevc10::HevcNalHeader::parse(s) {
        Some(h) => {
            unsafe { *out_hdr = h };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc10_dpb_init_rs(
    dpb: *mut crate::nvdec_hevc10::HevcDpb,
    max_slots: u32,
) -> i32 {
    if dpb.is_null() {
        return 0;
    }
    unsafe {
        *dpb = crate::nvdec_hevc10::HevcDpb::new(max_slots);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc10_dpb_alloc_slot_rs(
    dpb: *mut crate::nvdec_hevc10::HevcDpb,
    poc: i32,
    is_ref: i32,
    is_long_term: i32,
) -> i32 {
    if dpb.is_null() {
        return -1;
    }
    unsafe { (&mut *dpb).alloc_slot(poc, is_ref != 0, is_long_term != 0) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc10_dpb_flush_idr_rs(
    dpb: *mut crate::nvdec_hevc10::HevcDpb,
    idr_poc: i32,
) -> i32 {
    if dpb.is_null() {
        return -1;
    }
    unsafe { (&mut *dpb).flush_on_idr(idr_poc) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc10_plan_surface_rs(
    coded_w: u32,
    coded_h: u32,
    target_w: u32,
    target_h: u32,
    bit_depth_minus8: u32,
    output_format: i32,
    req_surfaces: u32,
    out_layout: *mut crate::nvdec_hevc10::HevcSurfaceLayout,
) -> i32 {
    if out_layout.is_null() {
        return 0;
    }
    match crate::nvdec_hevc10::plan_hevc_surface_layout(
        coded_w,
        coded_h,
        target_w,
        target_h,
        bit_depth_minus8,
        output_format,
        req_surfaces,
    ) {
        Some(v) => {
            unsafe { *out_layout = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_hevc10_validate_create_rs(
    codec_supported: i32,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
    output_format: i32,
    coded_w: u32,
    coded_h: u32,
) -> i32 {
    crate::nvdec_hevc10::validate_hevc10_create_decoder(
        codec_supported != 0,
        codec_type,
        chroma_format,
        bit_depth_minus8,
        output_format,
        coded_w,
        coded_h,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc10_fill_caps_rs(
    codec_supported: i32,
    codec_type: i32,
    chroma_format: i32,
    bit_depth_minus8: u32,
    out: *mut crate::caps::NvdecCapsOut,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        *out = crate::nvdec_hevc10::hevc10_runtime_dec_caps(
            codec_supported != 0,
            codec_type,
            chroma_format,
            bit_depth_minus8,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_falcon_parse_bin_hdr_rs(
    data: *const u8,
    len: usize,
    out_hdr: *mut crate::falcon_asic::NvfwBinHdr,
) -> i32 {
    if data.is_null() || out_hdr.is_null() {
        return crate::falcon_asic::FwErr::NullPtr as i32;
    }
    let slice = unsafe { core::slice::from_raw_parts(data, len) };
    match crate::falcon_asic::NvfwBinHdr::parse(slice) {
        Ok(h) => {
            unsafe { *out_hdr = h };
            0
        }
        Err(e) => e as i32,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_falcon_parse_bl_desc_rs(
    data: *const u8,
    len: usize,
    out_desc: *mut crate::falcon_asic::NvfwBlDesc,
) -> i32 {
    if data.is_null() || out_desc.is_null() {
        return crate::falcon_asic::FwErr::NullPtr as i32;
    }
    let slice = unsafe { core::slice::from_raw_parts(data, len) };
    match crate::falcon_asic::NvfwBlDesc::parse(slice) {
        Ok(d) => {
            unsafe { *out_desc = d };
            0
        }
        Err(e) => e as i32,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_falcon_parse_hs_hdr_rs(
    data: *const u8,
    len: usize,
    container_limit: usize,
    out_hs: *mut crate::falcon_asic::NvfwHsHeader,
) -> i32 {
    if data.is_null() || out_hs.is_null() {
        return crate::falcon_asic::FwErr::NullPtr as i32;
    }
    let slice = unsafe { core::slice::from_raw_parts(data, len) };
    match crate::falcon_asic::NvfwHsHeader::parse(slice, container_limit) {
        Ok(h) => {
            unsafe { *out_hs = h };
            0
        }
        Err(e) => e as i32,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_falcon_is_valid_class_rs(class_id: u32, is_encode: i32) -> i32 {
    let ok = if is_encode != 0 {
        crate::falcon_asic::is_valid_nvenc_class(class_id)
    } else {
        crate::falcon_asic::is_valid_nvdec_class(class_id)
    };
    if ok { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_falcon_class_for_sm_rs(sm_major: u32, sm_minor: u32, is_encode: i32) -> u32 {
    crate::falcon_asic::falcon_class_for_sm(sm_major, sm_minor, is_encode != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_falcon_build_media_submit_rs(
    req: *const crate::falcon_asic::FalconMediaSubmitReq,
    out_words: *mut u32,
    out_cap: usize,
    out_word_count: *mut usize,
) -> i32 {
    if req.is_null() || out_words.is_null() || out_word_count.is_null() {
        return crate::falcon_asic::PktErr::NullPtr as i32;
    }
    let r = unsafe { &*req };
    let buf = unsafe { core::slice::from_raw_parts_mut(out_words, out_cap) };
    match crate::falcon_asic::build_falcon_pushbuf(r, buf) {
        Ok(n) => {
            unsafe { *out_word_count = n };
            0
        }
        Err(e) => e as i32,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_falcon_validate_media_submit_rs(
    words: *const u32,
    word_count: usize,
) -> i32 {
    if words.is_null() {
        return crate::falcon_asic::PktErr::NullPtr as i32;
    }
    let slice = unsafe { core::slice::from_raw_parts(words, word_count) };
    match crate::falcon_asic::validate_media_submit_words(slice) {
        Ok(()) => 0,
        Err(e) => e as i32,
    }
}