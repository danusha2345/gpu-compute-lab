//! Pure `no_std` NVDEC validation, surface layout sizing, slice offset validation,
//! and Annex-B header stripping helpers for `win/gcl_kmdf/gcl_nvcuvid.c`.

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_NOT_SUPPORTED: i32 = 801;

pub const DEC_MIN_SURFACES: i32 = 4;
pub const DEC_MAX_SURFACES: i32 = 32;
pub const DEC_MAX_DIM: u32 = 8192;
pub const DEC_MAX_SLICES: usize = 511;

/// Computed decoder surface and scratch buffer layout (`dec_alloc_buffers`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecLayoutOut {
    pub width: i32,
    pub height: i32,
    pub mb_w: i32,
    pub mb_h: i32,
    pub total_mbs: i32,
    pub pitch: i32,
    pub num_surfaces: i32,
    pub _pad: i32,
    pub surf_sz: usize,
    pub y_q_sz: usize,
    pub uv_q_sz: usize,
    pub y_pred_sz: usize,
    pub uv_pred_sz: usize,
    pub mb_skip_sz: usize,
    pub mb_mv_sz: usize,
}

/// Clamps parser `ulMaxNumDecodeSurfaces`: accepts `4..=32`, otherwise defaults to `4`.
#[inline]
pub const fn parser_surface_count(requested: u32) -> i32 {
    if requested >= DEC_MIN_SURFACES as u32 && requested <= DEC_MAX_SURFACES as u32 {
        requested as i32
    } else {
        DEC_MIN_SURFACES
    }
}

/// Validates `cuvidCreateDecoder` parameters, returning a `CUresult` status code.
pub const fn validate_create_decoder(
    codec_supported: bool,
    chroma_format: i32,
    bit_depth_minus8: u32,
    output_format: i32,
    coded_w: u32,
    coded_h: u32,
) -> i32 {
    if !codec_supported || chroma_format != 1 || bit_depth_minus8 != 0 || output_format != 0 {
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    if coded_w == 0 || coded_h == 0 || coded_w > DEC_MAX_DIM || coded_h > DEC_MAX_DIM {
        return CUDA_ERROR_INVALID_VALUE;
    }
    CUDA_SUCCESS
}

/// Validates target/coded dimensions and computes decoder surface & scratch buffer sizes.
pub const fn compute_dec_layout(
    coded_w: u32,
    coded_h: u32,
    target_w: u32,
    target_h: u32,
    req_surfs: u32,
    software_only: bool,
) -> Option<DecLayoutOut> {
    let aligned_w = (coded_w.saturating_add(15)) & !15;
    let aligned_h = (coded_h.saturating_add(15)) & !15;
    if target_w == 0
        || target_h == 0
        || target_w > DEC_MAX_DIM
        || target_h > DEC_MAX_DIM
        || target_w > aligned_w
        || target_h > aligned_h
    {
        return None;
    }
    let mb_w = coded_w.saturating_add(15) / 16;
    let mb_h = coded_h.saturating_add(15) / 16;
    let total_mbs = (mb_w as usize) * (mb_h as usize);
    let pitch = (mb_w * 16) as usize;
    let surf_sz = pitch * (mb_h as usize) * 24;
    let ns = if req_surfs < DEC_MIN_SURFACES as u32 {
        DEC_MIN_SURFACES
    } else if req_surfs > DEC_MAX_SURFACES as u32 {
        DEC_MAX_SURFACES
    } else {
        req_surfs as i32
    };
    let (y_q_sz, uv_q_sz, y_pred_sz, uv_pred_sz, mb_skip_sz, mb_mv_sz) = if software_only {
        (surf_sz, 0, 0, 0, 0, 0)
    } else {
        (
            total_mbs * 256 * 2,
            total_mbs * 128 * 2,
            (total_mbs + 15) & !15,
            (total_mbs * 4 + 15) & !15,
            (total_mbs + 15) & !15,
            (total_mbs * 2 * 2 + 15) & !15,
        )
    };
    Some(DecLayoutOut {
        width: target_w as i32,
        height: target_h as i32,
        mb_w: mb_w as i32,
        mb_h: mb_h as i32,
        total_mbs: total_mbs as i32,
        pitch: pitch as i32,
        num_surfaces: ns,
        _pad: 0,
        surf_sz,
        y_q_sz,
        uv_q_sz,
        y_pred_sz,
        uv_pred_sz,
        mb_skip_sz,
        mb_mv_sz,
    })
}

/// Validates `cuvidDecodePicture` picture index and slice offset monotonicity,
/// populating `out_offsets[0..=n_slices]` with `bitstream_len` as the sentinel terminator.
pub fn validate_slice_offsets(
    curr_pic_idx: i32,
    num_surfaces: i32,
    bitstream_len: u32,
    in_offsets: &[u32],
    out_offsets: &mut [u32],
) -> bool {
    let ns = in_offsets.len();
    if curr_pic_idx < 0
        || curr_pic_idx >= num_surfaces
        || ns == 0
        || ns > DEC_MAX_SLICES
        || out_offsets.len() <= ns
    {
        return false;
    }
    for i in 0..ns {
        let off = in_offsets[i];
        if off >= bitstream_len || (i > 0 && off <= in_offsets[i - 1]) {
            return false;
        }
        out_offsets[i] = off;
    }
    out_offsets[ns] = bitstream_len;
    true
}

/// Strips a 3-byte (`00 00 01`) or 4-byte (`00 00 00 01`) Annex-B start code + NAL header byte.
/// Returns `(bytes_skipped, nal_hdr, is_idr)`.
pub fn strip_annexb_nal_header(slice: &[u8]) -> (usize, u8, bool) {
    let (skip, hdr) = if slice.len() >= 4 && slice[0] == 0 && slice[1] == 0 && slice[2] == 1 {
        (4usize, slice[3])
    } else if slice.len() >= 5
        && slice[0] == 0
        && slice[1] == 0
        && slice[2] == 0
        && slice[3] == 1
    {
        (5usize, slice[4])
    } else {
        (0usize, 0x65u8)
    };
    let is_idr = (hdr & 0x1f) == 5;
    (skip, hdr, is_idr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_and_decoder_surface_clamping() {
        assert_eq!(parser_surface_count(0), 4);
        assert_eq!(parser_surface_count(3), 4);
        assert_eq!(parser_surface_count(4), 4);
        assert_eq!(parser_surface_count(16), 16);
        assert_eq!(parser_surface_count(32), 32);
        assert_eq!(parser_surface_count(33), 4); // parser resets >32 to 4

        let lay_lo = compute_dec_layout(1920, 1080, 1920, 1080, 1, false).unwrap();
        assert_eq!(lay_lo.num_surfaces, 4);
        let lay_hi = compute_dec_layout(1920, 1080, 1920, 1080, 64, false).unwrap();
        assert_eq!(lay_hi.num_surfaces, 32); // decoder clamps >32 to 32
    }

    #[test]
    fn create_decoder_validation() {
        assert_eq!(validate_create_decoder(true, 1, 0, 0, 1920, 1080), CUDA_SUCCESS);
        assert_eq!(validate_create_decoder(false, 1, 0, 0, 1920, 1080), CUDA_ERROR_NOT_SUPPORTED);
        assert_eq!(validate_create_decoder(true, 3, 0, 0, 1920, 1080), CUDA_ERROR_NOT_SUPPORTED);
        assert_eq!(validate_create_decoder(true, 1, 2, 0, 1920, 1080), CUDA_ERROR_NOT_SUPPORTED);
        assert_eq!(validate_create_decoder(true, 1, 0, 1, 1920, 1080), CUDA_ERROR_NOT_SUPPORTED);
        assert_eq!(validate_create_decoder(true, 1, 0, 0, 0, 1080), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(validate_create_decoder(true, 1, 0, 0, 8193, 1080), CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn layout_computation_hw_and_sw() {
        // 1920x1080 -> 120x68 MBs = 8160 MBs, pitch=1920, surf_sz=1920*68*24 = 3,133,440
        let hw = compute_dec_layout(1920, 1080, 1920, 1080, 8, false).unwrap();
        assert_eq!(hw.mb_w, 120);
        assert_eq!(hw.mb_h, 68);
        assert_eq!(hw.total_mbs, 8160);
        assert_eq!(hw.pitch, 1920);
        assert_eq!(hw.surf_sz, 1920 * 68 * 24);
        assert_eq!(hw.y_q_sz, 8160 * 256 * 2);
        assert_eq!(hw.uv_q_sz, 8160 * 128 * 2);
        assert_eq!(hw.y_pred_sz, 8160); // already multiple of 16
        assert_eq!(hw.uv_pred_sz, 8160 * 4);
        assert_eq!(hw.mb_skip_sz, 8160);
        assert_eq!(hw.mb_mv_sz, 8160 * 4);

        let sw = compute_dec_layout(1920, 1080, 1920, 1080, 8, true).unwrap();
        assert_eq!(sw.y_q_sz, sw.surf_sz);
        assert_eq!(sw.uv_q_sz, 0);

        // Target > aligned coded rejected
        assert!(compute_dec_layout(1920, 1080, 1936, 1080, 4, false).is_none());
        assert!(compute_dec_layout(1920, 1080, 0, 1080, 4, false).is_none());
        assert!(compute_dec_layout(1920, 1080, 1920, 8193, 4, false).is_none());
    }

    #[test]
    fn slice_offsets_and_annexb_stripping() {
        let mut out = [0u32; 8];
        assert!(validate_slice_offsets(0, 4, 1000, &[0, 250, 600], &mut out));
        assert_eq!(&out[..4], &[0, 250, 600, 1000]);

        // Out-of-bounds pic idx
        assert!(!validate_slice_offsets(-1, 4, 1000, &[0], &mut out));
        assert!(!validate_slice_offsets(4, 4, 1000, &[0], &mut out));
        // Non-monotonic or >= bitstream_len
        assert!(!validate_slice_offsets(0, 4, 1000, &[0, 250, 250], &mut out));
        assert!(!validate_slice_offsets(0, 4, 1000, &[0, 1000], &mut out));
        assert!(!validate_slice_offsets(0, 4, 1000, &[], &mut out));

        assert_eq!(strip_annexb_nal_header(&[0, 0, 1, 0x65, 0x88]), (4, 0x65, true));
        assert_eq!(strip_annexb_nal_header(&[0, 0, 0, 1, 0x41, 0x9a]), (5, 0x41, false));
        assert_eq!(strip_annexb_nal_header(&[0x12, 0x34]), (0, 0x65, true));
    }
}
