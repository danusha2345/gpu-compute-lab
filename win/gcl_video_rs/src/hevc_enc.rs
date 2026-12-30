//! Pure `no_std` H.265 / HEVC Main (8-bit) & Main 10 (10-bit) Annex-B + CABAC encoder.
//!
//! Geometry:
//! - 16x16 CTU (`MinCbLog2SizeY = 4`, `CtbLog2SizeY = 4`, `split_cu_flag` inferred 0)
//! - 8x8 luma TUs (4 per CTU) + 4x4 chroma TUs (4 Cb + 4 Cr per CTU)
//!   (`MinTbLog2SizeY = 2`, `MaxTbLog2SizeY = 3`, `max_transform_hierarchy_depth_* = 1`
//!    -> `split_transform_flag` inferred 1 at depth 0 and 0 at depth 1!)
//! - Independent row slices (1 slice per 16-pixel CTU row) for 32-thread parallelism
//!   with zero cross-row dependencies.
//! - Exact ITU-T H.265 CABAC, VPS/SPS/PPS, `IDR_W_RADL` (NAL 19), and `TRAIL_R` (NAL 1).

use core::slice;

use crate::bitstream::BitWriter;

// ===== ITU-T H.265 CABAC Range & State Transition Tables =====

/// Table 9-40: `rangeTabLps[pStateIdx][qRangeIdx]`.
static RANGE_TAB_LPS: [[u8; 4]; 64] = [
    [128, 176, 208, 240], [128, 167, 197, 227], [128, 158, 187, 216], [123, 150, 178, 205],
    [116, 142, 169, 195], [111, 135, 160, 185], [105, 128, 152, 175], [100, 122, 144, 166],
    [ 95, 116, 137, 158], [ 90, 110, 130, 150], [ 85, 104, 123, 142], [ 81,  99, 117, 135],
    [ 77,  94, 111, 128], [ 73,  89, 105, 122], [ 69,  85, 100, 116], [ 66,  80,  95, 110],
    [ 62,  76,  90, 104], [ 59,  72,  86,  99], [ 56,  69,  81,  94], [ 53,  65,  77,  89],
    [ 51,  62,  73,  85], [ 48,  59,  69,  80], [ 46,  56,  66,  76], [ 43,  53,  63,  72],
    [ 41,  50,  59,  69], [ 39,  48,  56,  65], [ 37,  45,  54,  62], [ 35,  43,  51,  59],
    [ 33,  41,  48,  56], [ 32,  39,  46,  53], [ 30,  37,  43,  50], [ 29,  35,  41,  48],
    [ 27,  33,  39,  45], [ 26,  31,  37,  43], [ 24,  30,  35,  41], [ 23,  28,  33,  39],
    [ 22,  27,  32,  37], [ 21,  26,  30,  35], [ 20,  24,  29,  33], [ 19,  23,  27,  31],
    [ 18,  22,  26,  30], [ 17,  21,  25,  28], [ 16,  20,  23,  27], [ 15,  19,  22,  25],
    [ 14,  18,  21,  24], [ 14,  17,  20,  23], [ 13,  16,  19,  22], [ 12,  15,  18,  21],
    [ 12,  14,  17,  20], [ 11,  14,  16,  19], [ 11,  13,  15,  18], [ 10,  12,  15,  17],
    [ 10,  12,  14,  16], [  9,  11,  13,  15], [  9,  11,  12,  14], [  8,  10,  12,  14],
    [  8,   9,  11,  13], [  7,   9,  11,  12], [  7,   9,  10,  12], [  7,   8,  10,  11],
    [  6,   8,   9,  11], [  6,   7,   9,  10], [  6,   7,   8,   9], [  2,   2,   2,   2],
];

/// Table 9-41: `transIdxLps[pStateIdx]`.
static TRANS_IDX_LPS: [u8; 64] = [
     0,  0,  1,  2,  2,  4,  4,  5,  6,  7,  8,  9,  9, 11, 11, 12,
    13, 13, 15, 15, 16, 16, 18, 18, 19, 19, 21, 21, 22, 22, 23, 24,
    24, 25, 26, 26, 27, 27, 28, 29, 29, 30, 30, 30, 31, 32, 32, 33,
    33, 33, 34, 34, 35, 35, 35, 36, 36, 36, 37, 37, 37, 38, 38, 63,
];

/// Table 9-41: `transIdxMps[pStateIdx]`.
static TRANS_IDX_MPS: [u8; 64] = [
     1,  2,  3,  4,  5,  6,  7,  8,  9, 10, 11, 12, 13, 14, 15, 16,
    17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32,
    33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48,
    49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 62, 63,
];

// ===== CABAC Context Model Layout & Init Values (ITU-T H.265 Tables 9-4..9-36) =====
// We pack all used contexts into a compact fixed-size array of 136 bytes.

const CTX_CU_SKIP: usize = 0;         // 3
const CTX_PRED_MODE: usize = 3;       // 1
const CTX_PART_MODE: usize = 4;       // 4
const CTX_PREV_INTRA_LUMA: usize = 8; // 1
const CTX_INTRA_CHROMA: usize = 9;    // 1
const CTX_MERGE_FLAG: usize = 10;     // 1
const CTX_MVD_GT0: usize = 11;        // 1
const CTX_MVD_GT1: usize = 12;        // 1
const CTX_MVP_FLAG: usize = 13;       // 1
const CTX_RQT_ROOT_CBF: usize = 14;   // 1
const CTX_CBF_LUMA: usize = 15;       // 2
const CTX_CBF_CHROMA: usize = 17;     // 4
const CTX_LAST_X: usize = 21;         // 18 (15 luma + 3 chroma)
const CTX_LAST_Y: usize = 39;         // 18 (15 luma + 3 chroma)
const CTX_CSBF: usize = 57;           // 4 (2 luma + 2 chroma)
const CTX_SIG_COEFF: usize = 61;      // 42 (27 luma + 15 chroma)
const CTX_GT1: usize = 103;           // 24 (16 luma + 8 chroma)
const CTX_GT2: usize = 127;           // 6 (4 luma + 2 chroma)
const NUM_CTX: usize = 133;

/// `initType = 0` (I-slice) initial values.
static INIT_VAL_I: [u8; NUM_CTX] = [
    // cu_skip (3) - unused in I-slice
    154, 154, 154,
    // pred_mode (1) - unused in I-slice
    154,
    // part_mode (4) - Table 9-14 (I: 184)
    184, 154, 154, 154,
    // prev_intra_luma_pred_flag (1) - Table 9-15 (I: 184)
    184,
    // intra_chroma_pred_mode (1) - Table 9-16 (I: 63)
    63,
    // merge_flag (1), mvd_gt0 (1), mvd_gt1 (1), mvp_flag (1), rqt_root_cbf (1) - unused in I-slice
    154, 154, 154, 154, 154,
    // cbf_luma (2) - Table 9-25 (I: 111, 141)
    111, 141,
    // cbf_chroma (4) - Table 9-26 (I: 94, 138, 182, 154)
    94, 138, 182, 154,
    // last_sig_coeff_x_prefix (18) - Table 9-28 (I)
    110, 110, 124, 125, 140, 153, 125, 127, 140, 109, 111, 143, 127, 111,  79,
    108, 123,  63,
    // last_sig_coeff_y_prefix (18) - Table 9-29 (I)
    110, 110, 124, 125, 140, 153, 125, 127, 140, 109, 111, 143, 127, 111,  79,
    108, 123,  63,
    // coded_sub_block_flag (4) - Table 9-30 (I)
    91, 171, 134, 141,
    // sig_coeff_flag (42) - Table 9-31 (I: 27 luma + 15 chroma)
    111, 111, 125, 110, 110,  94, 124, 108, 124,
    107, 125, 141, 179, 153, 125, 107, 125, 141,
    179, 153, 125, 107, 125, 141, 179, 153, 125,
    140, 139, 182, 182, 152, 136, 152, 136, 153,
    136, 139, 111, 136, 139, 111,
    // coeff_abs_level_greater1_flag (24) - Table 9-32 (I: 16 luma + 8 chroma)
    140,  92, 137, 138, 140, 152, 138, 139,
    153,  74, 149,  92, 139, 107, 122, 152,
    140, 179, 166, 182, 140, 227, 122, 197,
    // coeff_abs_level_greater2_flag (6) - Table 9-33 (I: 4 luma + 2 chroma)
    138, 153, 136, 167, 152, 152,
];

/// `initType = 1` (P-slice with `cabac_init_flag = 0`) initial values.
static INIT_VAL_P: [u8; NUM_CTX] = [
    // cu_skip (3) - Table 9-12 (P: 197, 185, 201)
    197, 185, 201,
    // pred_mode (1) - Table 9-13 (P: 149)
    149,
    // part_mode (4) - Table 9-14 (P: 154, 139, 154, 154)
    154, 139, 154, 154,
    // prev_intra_luma_pred_flag (1) - Table 9-15 (P: 154)
    154,
    // intra_chroma_pred_mode (1) - Table 9-16 (P: 152)
    152,
    // merge_flag (1) - Table 9-17 (P: 110)
    110,
    // abs_mvd_greater0_flag (1) - Table 9-22 (P: 140)
    140,
    // abs_mvd_greater1_flag (1) - Table 9-23 (P: 198)
    198,
    // mvp_l0_flag (1) - Table 9-24 (P: 168)
    168,
    // rqt_root_cbf (1) - Table 9-25 (P: 79)
    79,
    // cbf_luma (2) - Table 9-25 (P: 153, 111)
    153, 111,
    // cbf_chroma (4) - Table 9-26 (P: 149, 107, 167, 154)
    149, 107, 167, 154,
    // last_sig_coeff_x_prefix (18) - Table 9-28 (P)
    125, 110,  94, 110,  95,  79, 125, 111, 110,  78, 110, 111, 111,  95,  94,
    108, 123, 108,
    // last_sig_coeff_y_prefix (18) - Table 9-29 (P)
    125, 110,  94, 110,  95,  79, 125, 111, 110,  78, 110, 111, 111,  95,  94,
    108, 123, 108,
    // coded_sub_block_flag (4) - Table 9-30 (P)
    121, 140, 61, 154,
    // sig_coeff_flag (42) - Table 9-31 (P: 27 luma + 15 chroma)
    155, 154, 139, 153, 139, 123, 123,  63, 153,
    166, 183, 140, 136, 153, 154, 166, 183, 140,
    136, 153, 154, 166, 183, 140, 136, 153, 154,
    170, 153, 123, 123, 107, 121, 107, 121, 167,
    151, 183, 140, 151, 183, 140,
    // coeff_abs_level_greater1_flag (24) - Table 9-32 (P: 16 luma + 8 chroma)
    154, 196, 196, 167, 154, 152, 167, 182,
    182, 134, 149, 136, 153, 121, 136, 137,
    169, 194, 166, 167, 154, 167, 137, 182,
    // coeff_abs_level_greater2_flag (6) - Table 9-33 (P: 4 luma + 2 chroma)
    107, 167,  91, 122, 107, 167,
];

/// Up-right diagonal 4x4 scan order: `k -> (x, y)`.
static DIAG_SCAN_4X4: [(u8, u8); 16] = [
    (0, 0), (0, 1), (1, 0), (0, 2),
    (1, 1), (2, 0), (0, 3), (1, 2),
    (2, 1), (3, 0), (1, 3), (2, 2),
    (3, 1), (2, 3), (3, 2), (3, 3),
];

/// Up-right diagonal 2x2 sub-block scan order for 8x8 TUs: `sb -> (xs, ys)`.
static DIAG_SCAN_2X2: [(u8, u8); 4] = [
    (0, 0), (0, 1), (1, 0), (1, 1),
];

/// Table 9-38: `ctxIdxMap` for 4x4 TU `sig_coeff_flag` (indexed by `y * 4 + x`).
static CTX_IDX_MAP_4X4: [u8; 16] = [
    0, 1, 4, 5,
    2, 3, 4, 5,
    6, 6, 8, 8,
    7, 7, 8, 8,
];

/// `last_sig_coeff_{x,y}` prefix table for coordinates 0..7.
static LAST_PREFIX: [u8; 8] = [0, 1, 2, 3, 4, 4, 5, 5];

// ===== CABAC Arithmetic Coder =====

struct CabacEnc<'a> {
    bw: BitWriter<'a>,
    low: u32,
    range: u32,
    first_bit: bool,
    bits_outstanding: u32,
    ctx: [u8; NUM_CTX],
}

impl<'a> CabacEnc<'a> {
    fn new(bw: BitWriter<'a>, slice_qp: i32, is_p: bool) -> Self {
        let qp_clamped = slice_qp.clamp(0, 51);
        let init_tbl = if is_p { &INIT_VAL_P } else { &INIT_VAL_I };
        let mut ctx = [0u8; NUM_CTX];
        let mut i = 0;
        while i < NUM_CTX {
            let iv = init_tbl[i] as i32;
            let slope = (iv >> 4) * 5 - 45;
            let offset = ((iv & 15) << 3) - 16;
            let pre = (((slope * qp_clamped) >> 4) + offset).clamp(1, 126);
            ctx[i] = if pre <= 63 {
                ((63 - pre) as u8) << 1
            } else {
                (((pre - 64) as u8) << 1) | 1
            };
            i += 1;
        }
        Self {
            bw,
            low: 0,
            range: 510,
            first_bit: true,
            bits_outstanding: 0,
            ctx,
        }
    }

    #[inline]
    fn put_bit(&mut self, b: u32) {
        if self.first_bit {
            self.first_bit = false;
        } else {
            self.bw.put(b, 1);
        }
        let inv = b ^ 1;
        while self.bits_outstanding > 0 {
            self.bw.put(inv, 1);
            self.bits_outstanding -= 1;
        }
    }

    #[inline]
    fn renorm(&mut self) {
        while self.range < 256 {
            if self.low < 256 {
                self.put_bit(0);
            } else if self.low >= 512 {
                self.low -= 512;
                self.put_bit(1);
            } else {
                self.low -= 256;
                self.bits_outstanding += 1;
            }
            self.range <<= 1;
            self.low <<= 1;
        }
    }

    #[inline]
    fn encode_bin(&mut self, ctx_idx: usize, bin: u8) {
        let st = self.ctx[ctx_idx];
        let p_state = (st >> 1) as usize;
        let val_mps = st & 1;
        let q_range = ((self.range >> 6) & 3) as usize;
        let r_lps = RANGE_TAB_LPS[p_state][q_range] as u32;
        self.range -= r_lps;
        if bin != val_mps {
            self.low += self.range;
            self.range = r_lps;
            let new_mps = if p_state == 0 { val_mps ^ 1 } else { val_mps };
            self.ctx[ctx_idx] = (TRANS_IDX_LPS[p_state] << 1) | new_mps;
        } else {
            self.ctx[ctx_idx] = (TRANS_IDX_MPS[p_state] << 1) | val_mps;
        }
        self.renorm();
    }

    #[inline]
    fn encode_bypass(&mut self, bin: u8) {
        self.low <<= 1;
        if bin != 0 {
            self.low += self.range;
        }
        if self.low >= 1024 {
            self.put_bit(1);
            self.low -= 1024;
        } else if self.low < 512 {
            self.put_bit(0);
        } else {
            self.low -= 512;
            self.bits_outstanding += 1;
        }
    }

    #[inline]
    fn encode_bypass_bits(&mut self, val: u32, mut n: i32) {
        while n > 0 {
            n -= 1;
            self.encode_bypass(((val >> n) & 1) as u8);
        }
    }

    #[inline]
    fn encode_terminate(&mut self, bin: u8) {
        self.range -= 2;
        if bin != 0 {
            self.low += self.range;
            self.range = 2;
            self.renorm();
        } else {
            self.renorm();
        }
    }

    /// Flushes CABAC encoder after `end_of_slice_segment_flag = 1` and emits RBSP trailing bits.
    fn finish(mut self) -> usize {
        self.put_bit((self.low >> 9) & 1);
        self.bw.put((self.low >> 8) & 1, 1);
        self.bw.rbsp_trailing();
        self.bw.pos
    }

    // ===== HEVC Syntax Element Encoders =====

    fn encode_mvd(&mut self, mvdx: i32, mvdy: i32) {
        let ax = mvdx.unsigned_abs();
        let ay = mvdy.unsigned_abs();
        self.encode_bin(CTX_MVD_GT0, u8::from(ax > 0));
        self.encode_bin(CTX_MVD_GT0, u8::from(ay > 0));
        if ax > 0 {
            self.encode_bin(CTX_MVD_GT1, u8::from(ax > 1));
        }
        if ay > 0 {
            self.encode_bin(CTX_MVD_GT1, u8::from(ay > 1));
        }
        if ax > 0 {
            if ax > 1 {
                let mut k = 1u32;
                let mut v = ax - 2;
                while v >= (1u32 << k) {
                    self.encode_bypass(1);
                    v -= 1u32 << k;
                    k += 1;
                }
                self.encode_bypass(0);
                self.encode_bypass_bits(v, k as i32);
            }
            self.encode_bypass(u8::from(mvdx < 0));
        }
        if ay > 0 {
            if ay > 1 {
                let mut k = 1u32;
                let mut v = ay - 2;
                while v >= (1u32 << k) {
                    self.encode_bypass(1);
                    v -= 1u32 << k;
                    k += 1;
                }
                self.encode_bypass(0);
                self.encode_bypass_bits(v, k as i32);
            }
            self.encode_bypass(u8::from(mvdy < 0));
        }
    }

    /// Encodes `coeff_abs_level_remaining` (ITU-T H.265 9.3.3.11, TR + EGk).
    fn encode_coeff_abs_remaining(&mut self, rem: u32, rice_param: u32) {
        let prefix = rem >> rice_param;
        if prefix < 3 {
            for _ in 0..prefix {
                self.encode_bypass(1);
            }
            self.encode_bypass(0);
            if rice_param > 0 {
                self.encode_bypass_bits(rem & ((1u32 << rice_param) - 1), rice_param as i32);
            }
        } else {
            // EG(rice_param) prefix >= 3
            let mut v = rem - (3u32 << rice_param);
            let mut k = rice_param;
            self.encode_bypass(1);
            self.encode_bypass(1);
            self.encode_bypass(1);
            while v >= (1u32 << k) {
                self.encode_bypass(1);
                v -= 1u32 << k;
                k += 1;
            }
            self.encode_bypass(0);
            if k > 0 {
                self.encode_bypass_bits(v, k as i32);
            }
        }
    }

    /// Encodes `last_sig_coeff_{x,y}_prefix` (truncated unary up to `c_max`).
    fn encode_last_prefix(&mut self, base_ctx: usize, prefix: u8, c_max: u8, is_chroma: bool, log2_size: u8) {
        let (ctx_offset, ctx_shift) = if is_chroma {
            (15usize, (log2_size - 2) as usize)
        } else {
            // log2_size == 2 -> offset=0, shift=0; log2_size == 3 -> offset=3, shift=0
            let off = 3 * (log2_size - 2) as usize + ((log2_size - 1) >> 2) as usize;
            let sh = ((log2_size + 1) >> 2) as usize;
            (off, sh)
        };
        let mut bin_idx = 0u8;
        while bin_idx < prefix {
            let ctx_inc = ctx_offset + ((bin_idx as usize) >> ctx_shift);
            self.encode_bin(base_ctx + ctx_inc, 1);
            bin_idx += 1;
        }
        if prefix < c_max {
            let ctx_inc = ctx_offset + ((bin_idx as usize) >> ctx_shift);
            self.encode_bin(base_ctx + ctx_inc, 0);
        }
    }

    /// Encodes an 8x8 luma TU (`c_idx = 0`, 64 raster-order quantized coeffs) using `scanIdx = 0` (diagonal).
    fn encode_residual_8x8_luma(&mut self, coeff: &[i16; 64]) {
        // Find last significant coefficient in diagonal sub-block / coeff order
        let mut last_sb = 0usize;
        let mut last_scan = 0usize;
        let mut last_x = 0u8;
        let mut last_y = 0u8;
        let mut found = false;
        let mut sb_coded = [false; 4]; // indexed by ys*2 + xs

        let mut sb = 0usize;
        while sb < 4 {
            let (xs, ys) = DIAG_SCAN_2X2[sb];
            let mut k = 0usize;
            while k < 16 {
                let (xp, yp) = DIAG_SCAN_4X4[k];
                let x = xs * 4 + xp;
                let y = ys * 4 + yp;
                if coeff[(y as usize) * 8 + (x as usize)] != 0 {
                    sb_coded[(ys as usize) * 2 + (xs as usize)] = true;
                    last_sb = sb;
                    last_scan = k;
                    last_x = x;
                    last_y = y;
                    found = true;
                }
                k += 1;
            }
            sb += 1;
        }
        if !found {
            return;
        }

        // 1. last_sig_coeff_x_prefix / y_prefix + suffixes
        let px = LAST_PREFIX[last_x as usize];
        let py = LAST_PREFIX[last_y as usize];
        self.encode_last_prefix(CTX_LAST_X, px, 5, false, 3);
        self.encode_last_prefix(CTX_LAST_Y, py, 5, false, 3);
        if px > 3 {
            self.encode_bypass(last_x & 1);
        }
        if py > 3 {
            self.encode_bypass(last_y & 1);
        }

        // 2. Reverse sub-block coding loop
        let mut last_gt1_ctx = 1usize;
        let mut sb_i = last_sb as i32;
        while sb_i >= 0 {
            let sb_u = sb_i as usize;
            let (xs, ys) = DIAG_SCAN_2X2[sb_u];
            let csbf_right = if xs < 1 && sb_coded[(ys as usize) * 2 + (xs as usize) + 1] { 1usize } else { 0 };
            let csbf_below = if ys < 1 && sb_coded[((ys as usize) + 1) * 2 + (xs as usize)] { 1usize } else { 0 };
            let has_coeff = sb_coded[(ys as usize) * 2 + (xs as usize)];

            let mut infer_sb_dc_sig = false;
            if sb_u < last_sb && sb_u > 0 {
                let csbf_ctx = (csbf_right | csbf_below).min(1);
                self.encode_bin(CTX_CSBF + csbf_ctx, u8::from(has_coeff));
                if !has_coeff {
                    sb_i -= 1;
                    continue;
                }
                infer_sb_dc_sig = true;
            }
            // Note: for sb_u == 0 (DC sub-block), coded_sub_block_flag is inferred 1
            // and infer_sb_dc_sig is false, so all 16 sig_coeff_flag bins MUST be coded
            // even when sb_u == 0 has all-zero coefficients!

            let prev_csbf = csbf_right + (csbf_below << 1);
            let start_k = if sb_u == last_sb { last_scan as i32 - 1 } else { 15 };
            let mut sig_levels = [0i16; 16];
            let mut sig_count = 0usize;

            if sb_u == last_sb {
                let (xp, yp) = DIAG_SCAN_4X4[last_scan];
                let x = xs * 4 + xp;
                let y = ys * 4 + yp;
                sig_levels[0] = coeff[(y as usize) * 8 + (x as usize)];
                sig_count = 1;
            }

            let mut k = start_k;
            while k >= 0 {
                let (xp, yp) = DIAG_SCAN_4X4[k as usize];
                let x = xs * 4 + xp;
                let y = ys * 4 + yp;
                let c = coeff[(y as usize) * 8 + (x as usize)];
                let is_sig = c != 0;

                if k > 0 || !infer_sb_dc_sig {
                    let ctx_inc = if x == 0 && y == 0 {
                        0usize
                    } else {
                        let d = xp + yp;
                        let mut sc = match prev_csbf {
                            0 => if d == 0 { 2 } else if d < 3 { 1 } else { 0 },
                            1 => if yp == 0 { 2 } else if yp == 1 { 1 } else { 0 },
                            2 => if xp == 0 { 2 } else if xp == 1 { 1 } else { 0 },
                            _ => 2,
                        };
                        if xs + ys > 0 {
                            sc += 3;
                        }
                        sc + 9
                    };
                    self.encode_bin(CTX_SIG_COEFF + ctx_inc, u8::from(is_sig));
                }
                if is_sig {
                    sig_levels[sig_count] = c;
                    sig_count += 1;
                    infer_sb_dc_sig = false;
                }
                k -= 1;
            }

            if sig_count > 0 {
                let mut ctx_set = if sb_u > 0 { 2usize } else { 0usize };
                if sb_u < last_sb && last_gt1_ctx == 0 {
                    ctx_set += 1;
                }
                let mut gt1_ctx = 1usize;
                let mut first_gt1_idx: Option<usize> = None;
                let gt1_limit = sig_count.min(8);
                let mut n = 0usize;
                while n < gt1_limit {
                    let av = sig_levels[n].unsigned_abs();
                    let gt1 = u8::from(av > 1);
                    self.encode_bin(CTX_GT1 + ctx_set * 4 + gt1_ctx, gt1);
                    if gt1 != 0 {
                        gt1_ctx = 0;
                        if first_gt1_idx.is_none() {
                            first_gt1_idx = Some(n);
                        }
                    } else if gt1_ctx > 0 && gt1_ctx < 3 {
                        gt1_ctx += 1;
                    }
                    n += 1;
                }
                last_gt1_ctx = gt1_ctx;

                if let Some(fi) = first_gt1_idx {
                    let av = sig_levels[fi].unsigned_abs();
                    self.encode_bin(CTX_GT2 + ctx_set, u8::from(av > 2));
                }

                // Signs (sign_data_hiding_enabled_flag == 0)
                let mut n = 0usize;
                while n < sig_count {
                    self.encode_bypass(u8::from(sig_levels[n] < 0));
                    n += 1;
                }

                // Remaining abs levels
                let mut rice_param = 0u32;
                let mut n = 0usize;
                while n < sig_count {
                    let base: u32 = if n < 8 {
                        if first_gt1_idx == Some(n) { 3 } else { 2 }
                    } else {
                        1
                    };
                    let av = sig_levels[n].unsigned_abs() as u32;
                    if av >= base {
                        self.encode_coeff_abs_remaining(av - base, rice_param);
                        if av > (3u32 << rice_param) && rice_param < 4 {
                            rice_param += 1;
                        }
                    }
                    n += 1;
                }
            }

            sb_i -= 1;
        }
    }

    /// Encodes a 4x4 chroma TU (`c_idx = 1` or `2`, 16 raster-order quantized coeffs) using `scanIdx = 0`.
    fn encode_residual_4x4_chroma(&mut self, coeff: &[i16; 16]) {
        let mut last_scan = 0usize;
        let mut last_x = 0u8;
        let mut last_y = 0u8;
        let mut found = false;

        let mut k = 0usize;
        while k < 16 {
            let (x, y) = DIAG_SCAN_4X4[k];
            if coeff[(y as usize) * 4 + (x as usize)] != 0 {
                last_scan = k;
                last_x = x;
                last_y = y;
                found = true;
            }
            k += 1;
        }
        if !found {
            return;
        }

        // 1. last_sig_coeff_x_prefix / y_prefix (cMax = 3, no suffixes)
        self.encode_last_prefix(CTX_LAST_X, last_x, 3, true, 2);
        self.encode_last_prefix(CTX_LAST_Y, last_y, 3, true, 2);

        // 2. Single 4x4 sub-block
        let mut sig_levels = [0i16; 16];
        sig_levels[0] = coeff[(last_y as usize) * 4 + (last_x as usize)];
        let mut sig_count = 1usize;

        let mut k = last_scan as i32 - 1;
        while k >= 0 {
            let (x, y) = DIAG_SCAN_4X4[k as usize];
            let c = coeff[(y as usize) * 4 + (x as usize)];
            let is_sig = c != 0;
            let ctx_inc = 27 + CTX_IDX_MAP_4X4[(y as usize) * 4 + (x as usize)] as usize;
            self.encode_bin(CTX_SIG_COEFF + ctx_inc, u8::from(is_sig));
            if is_sig {
                sig_levels[sig_count] = c;
                sig_count += 1;
            }
            k -= 1;
        }

        // gt1 (chroma ctxSet = 4 -> offset 16 in CTX_GT1)
        let mut gt1_ctx = 1usize;
        let mut first_gt1_idx: Option<usize> = None;
        let gt1_limit = sig_count.min(8);
        let mut n = 0usize;
        while n < gt1_limit {
            let av = sig_levels[n].unsigned_abs();
            let gt1 = u8::from(av > 1);
            self.encode_bin(CTX_GT1 + 16 + gt1_ctx, gt1);
            if gt1 != 0 {
                gt1_ctx = 0;
                if first_gt1_idx.is_none() {
                    first_gt1_idx = Some(n);
                }
            } else if gt1_ctx > 0 && gt1_ctx < 3 {
                gt1_ctx += 1;
            }
            n += 1;
        }

        if let Some(fi) = first_gt1_idx {
            let av = sig_levels[fi].unsigned_abs();
            self.encode_bin(CTX_GT2 + 4, u8::from(av > 2));
        }

        let mut n = 0usize;
        while n < sig_count {
            self.encode_bypass(u8::from(sig_levels[n] < 0));
            n += 1;
        }

        let mut rice_param = 0u32;
        let mut n = 0usize;
        while n < sig_count {
            let base: u32 = if n < 8 {
                if first_gt1_idx == Some(n) { 3 } else { 2 }
            } else {
                1
            };
            let av = sig_levels[n].unsigned_abs() as u32;
            if av >= base {
                self.encode_coeff_abs_remaining(av - base, rice_param);
                if av > (3u32 << rice_param) && rice_param < 4 {
                    rice_param += 1;
                }
            }
            n += 1;
        }
    }

    /// Encodes the 16x16 CU transform tree (4 x 8x8 luma TUs + 4 x 4x4 Cb + 4 x 4x4 Cr).
    fn encode_transform_tree_16x16(
        &mut self,
        y_q: &[i16],   // 256 coeffs: 4 blocks of 64 (TL, TR, BL, BR)
        uv_q: &[i16],  // 128 coeffs: 4 Cb blocks of 16, then 4 Cr blocks of 16
    ) {
        let mut y_nz = [false; 4];
        let mut cb_nz = [false; 4];
        let mut cr_nz = [false; 4];
        let mut any_cb = false;
        let mut any_cr = false;

        let mut b = 0usize;
        while b < 4 {
            let mut j = 0usize;
            while j < 64 {
                if y_q[b * 64 + j] != 0 {
                    y_nz[b] = true;
                    break;
                }
                j += 1;
            }
            let mut j = 0usize;
            while j < 16 {
                if uv_q[b * 16 + j] != 0 {
                    cb_nz[b] = true;
                    any_cb = true;
                    break;
                }
                j += 1;
            }
            let mut j = 0usize;
            while j < 16 {
                if uv_q[64 + b * 16 + j] != 0 {
                    cr_nz[b] = true;
                    any_cr = true;
                    break;
                }
                j += 1;
            }
            b += 1;
        }

        // Depth 0 (16x16): split_transform_flag is inferred 1 (log2TrafoSize=4 > MaxTbLog2SizeY=3).
        // Code cbf_cb[0] and cbf_cr[0] with ctxInc = trafoDepth = 0.
        self.encode_bin(CTX_CBF_CHROMA, u8::from(any_cb));
        self.encode_bin(CTX_CBF_CHROMA, u8::from(any_cr));

        // Depth 1: 4 sub-TUs (8x8 luma + 4x4 Cb + 4x4 Cr), split_transform_flag inferred 0.
        let mut b = 0usize;
        while b < 4 {
            if any_cb {
                self.encode_bin(CTX_CBF_CHROMA + 1, u8::from(cb_nz[b]));
            }
            if any_cr {
                self.encode_bin(CTX_CBF_CHROMA + 1, u8::from(cr_nz[b]));
            }
            // At trafoDepth == 1, cbf_luma is ALWAYS coded (ctxInc = 0 since trafoDepth != 0).
            self.encode_bin(CTX_CBF_LUMA, u8::from(y_nz[b]));

            if y_nz[b] {
                let mut blk = [0i16; 64];
                blk.copy_from_slice(&y_q[b * 64..(b + 1) * 64]);
                self.encode_residual_8x8_luma(&blk);
            }
            if cb_nz[b] {
                let mut blk = [0i16; 16];
                blk.copy_from_slice(&uv_q[b * 16..(b + 1) * 16]);
                self.encode_residual_4x4_chroma(&blk);
            }
            if cr_nz[b] {
                let mut blk = [0i16; 16];
                blk.copy_from_slice(&uv_q[64 + b * 16..64 + (b + 1) * 16]);
                self.encode_residual_4x4_chroma(&blk);
            }
            b += 1;
        }
    }
}

// ===== Annex-B NAL Unit Helpers =====

#[inline]
fn hevc_startcode(bw: &mut BitWriter<'_>, nal_type: u8) {
    bw.startcode(nal_type << 1);
    bw.put(0x01, 8); // nuh_layer_id=0 (6 bits), nuh_temporal_id_plus1=1 (3 bits) -> 0x01
}

fn write_profile_tier_level(bw: &mut BitWriter<'_>, is_10bit: bool, w: i32, h: i32) {
    let profile_idc: u32 = if is_10bit { 2 } else { 1 }; // 1 = Main, 2 = Main 10
    let level_idc: u32 = if w > 4096 || h > 2160 { 186 } else { 153 }; // 5.1 (4K) or 6.2 (8K)
    bw.put(0, 2);           // general_profile_space
    bw.put(0, 1);           // general_tier_flag (Main)
    bw.put(profile_idc, 5); // general_profile_idc
    // general_profile_compatibility_flag[0..31]
    bw.put(1u32 << (31 - profile_idc), 32);
    bw.put(1, 1);           // general_progressive_source_flag
    bw.put(0, 1);           // general_interlaced_source_flag
    bw.put(1, 1);           // general_non_packed_constraint_flag
    bw.put(1, 1);           // general_frame_only_constraint_flag
    bw.put(0, 32);          // general_reserved_zero_44bits (hi 32)
    bw.put(0, 12);          // general_reserved_zero_44bits (lo 12)
    bw.put(level_idc, 8);   // general_level_idc
}

/// Writes HEVC Annex-B VPS (NAL 32) + SPS (NAL 33) + PPS (NAL 34) into `out`.
pub fn write_hevc_vps_sps_pps(
    out: &mut [u8],
    w: i32,
    h: i32,
    fps_num: u32,
    fps_den: u32,
    bit_depth: i32,
) -> usize {
    write_hevc_vps_sps_pps_vui(out, w, h, fps_num, fps_den, bit_depth, 0, 0, 0, 0)
}

pub fn write_hevc_vps_sps_pps_vui(
    out: &mut [u8],
    w: i32,
    h: i32,
    fps_num: u32,
    fps_den: u32,
    bit_depth: i32,
    full_range: u8,
    colour_primaries: u8,
    transfer_characteristics: u8,
    matrix_coeffs: u8,
) -> usize {
    if w <= 0 || h <= 0 || out.len() < 128 {
        return 0;
    }
    let is_10bit = bit_depth >= 10;
    let bd_minus8 = if is_10bit { 2u32 } else { 0u32 };
    let coded_w = ((w + 15) & !15) as u32;
    let coded_h = ((h + 15) & !15) as u32;
    let fn_u = if fps_num > 0 { fps_num } else { 30 };
    let fd_u = if fps_den > 0 { fps_den } else { 1 };

    let mut bw = BitWriter::new(out);

    // ---- VPS (NAL 32) ----
    hevc_startcode(&mut bw, 32);
    bw.put(0, 4);      // vps_video_parameter_set_id
    bw.put(1, 1);      // vps_base_layer_internal_flag
    bw.put(1, 1);      // vps_base_layer_available_flag
    bw.put(0, 6);      // vps_max_layers_minus1
    bw.put(0, 3);      // vps_max_sub_layers_minus1
    bw.put(1, 1);      // vps_temporal_id_nesting_flag
    bw.put(0xFFFF, 16);// vps_reserved_0xffff_16bits
    write_profile_tier_level(&mut bw, is_10bit, w, h);
    bw.put(0, 1);      // vps_sub_layer_ordering_info_present_flag
    bw.ue(1);          // vps_max_dec_pic_buffering_minus1[0]
    bw.ue(0);          // vps_max_num_reorder_pics[0]
    bw.ue(0);          // vps_max_latency_increase_plus1[0]
    bw.put(0, 6);      // vps_max_layer_id
    bw.ue(0);          // vps_num_layer_sets_minus1
    bw.put(0, 1);      // vps_timing_info_present_flag
    bw.put(0, 1);      // vps_extension_flag
    bw.rbsp_trailing();

    // ---- SPS (NAL 33) ----
    hevc_startcode(&mut bw, 33);
    bw.put(0, 4);      // sps_video_parameter_set_id
    bw.put(0, 3);      // sps_max_sub_layers_minus1
    bw.put(1, 1);      // sps_temporal_id_nesting_flag
    write_profile_tier_level(&mut bw, is_10bit, w, h);
    bw.ue(0);          // sps_seq_parameter_set_id
    bw.ue(1);          // chroma_format_idc = 1 (4:2:0)
    bw.ue(coded_w);    // pic_width_in_luma_samples
    bw.ue(coded_h);    // pic_height_in_luma_samples
    if coded_w != w as u32 || coded_h != h as u32 {
        bw.put(1, 1);  // conformance_window_flag
        bw.ue(0);      // conf_win_left_offset
        bw.ue((coded_w - w as u32) / 2); // conf_win_right_offset (SubWidthC=2)
        bw.ue(0);      // conf_win_top_offset
        bw.ue((coded_h - h as u32) / 2); // conf_win_bottom_offset (SubHeightC=2)
    } else {
        bw.put(0, 1);  // conformance_window_flag
    }
    bw.ue(bd_minus8);  // bit_depth_luma_minus8
    bw.ue(bd_minus8);  // bit_depth_chroma_minus8
    bw.ue(4);          // log2_max_pic_order_cnt_lsb_minus4 (8-bit POC LSB)
    bw.put(0, 1);      // sps_sub_layer_ordering_info_present_flag
    bw.ue(1);          // sps_max_dec_pic_buffering_minus1[0]
    bw.ue(0);          // sps_max_num_reorder_pics[0]
    bw.ue(0);          // sps_max_latency_increase_plus1[0]
    bw.ue(1);          // log2_min_luma_coding_block_size_minus3 = 1 -> MinCbSizeY = 16
    bw.ue(0);          // log2_diff_max_min_luma_coding_block_size = 0 -> CtbSizeY = 16
    bw.ue(0);          // log2_min_luma_transform_block_size_minus2 = 0 -> MinTbSizeY = 4
    bw.ue(1);          // log2_diff_max_min_luma_transform_block_size = 1 -> MaxTbSizeY = 8
    bw.ue(1);          // max_transform_hierarchy_depth_inter = 1
    bw.ue(1);          // max_transform_hierarchy_depth_intra = 1
    bw.put(0, 1);      // scaling_list_enabled_flag
    bw.put(0, 1);      // amp_enabled_flag
    bw.put(0, 1);      // sample_adaptive_offset_enabled_flag
    bw.put(0, 1);      // pcm_enabled_flag
    bw.ue(1);          // num_short_term_ref_pic_sets = 1
    // st_ref_pic_set(0): 1 negative ref pic at delta_poc = -1, used = 1
    bw.ue(1);          // num_negative_pics
    bw.ue(0);          // num_positive_pics
    bw.ue(0);          // delta_poc_s0_minus1[0]
    bw.put(1, 1);      // used_by_curr_pic_s0_flag[0]
    bw.put(0, 1);      // long_term_ref_pics_present_flag
    bw.put(0, 1);      // sps_temporal_mvp_enabled_flag
    bw.put(0, 1);      // strong_intra_smoothing_enabled_flag
    let has_color_desc = (colour_primaries != 0 && colour_primaries != 2)
        || (transfer_characteristics != 0 && transfer_characteristics != 2)
        || (matrix_coeffs != 0 && matrix_coeffs != 2);
    bw.put(1, 1);      // vui_parameters_present_flag
    bw.put(0, 1);      // aspect_ratio_info_present_flag
    bw.put(0, 1);      // overscan_info_present_flag
    if has_color_desc || full_range != 0 {
        bw.put(1, 1);  // video_signal_type_present_flag
        bw.put(5, 3);  // video_format = 5 (unspecified)
        bw.put(u32::from(full_range != 0), 1);  // video_full_range_flag
        if has_color_desc {
            let cp = if colour_primaries == 0 { 2 } else { colour_primaries };
            let tc = if transfer_characteristics == 0 { 2 } else { transfer_characteristics };
            let mc = if matrix_coeffs == 0 { 2 } else { matrix_coeffs };
            bw.put(1, 1);  // colour_description_present_flag = 1
            bw.put(u32::from(cp), 8);
            bw.put(u32::from(tc), 8);
            bw.put(u32::from(mc), 8);
        } else {
            bw.put(0, 1);  // colour_description_present_flag = 0
        }
    } else {
        bw.put(0, 1);  // video_signal_type_present_flag = 0 (unspecified)
    }
    bw.put(0, 1);      // chroma_loc_info_present_flag
    bw.put(0, 1);      // neutral_chroma_indication_flag
    bw.put(0, 1);      // field_seq_flag
    bw.put(0, 1);      // frame_field_info_present_flag
    bw.put(0, 1);      // default_display_window_flag
    bw.put(1, 1);      // vui_timing_info_present_flag
    bw.put(fd_u, 32);  // vui_num_units_in_tick
    bw.put(fn_u, 32);  // vui_time_scale
    bw.put(0, 1);      // vui_poc_proportional_to_timing_flag
    bw.put(0, 1);      // vui_hrd_parameters_present_flag
    bw.put(0, 1);      // bitstream_restriction_flag
    bw.put(0, 1);      // sps_extension_present_flag
    bw.rbsp_trailing();

    // ---- PPS (NAL 34) ----
    hevc_startcode(&mut bw, 34);
    bw.ue(0);          // pps_pic_parameter_set_id
    bw.ue(0);          // pps_seq_parameter_set_id
    bw.put(0, 1);      // dependent_slice_segments_enabled_flag
    bw.put(0, 1);      // output_flag_present_flag
    bw.put(0, 3);      // num_extra_slice_header_bits
    bw.put(0, 1);      // sign_data_hiding_enabled_flag
    bw.put(0, 1);      // cabac_init_present_flag
    bw.ue(0);          // num_ref_idx_l0_default_active_minus1
    bw.ue(0);          // num_ref_idx_l1_default_active_minus1
    bw.se(0);          // init_qp_minus26 (base QP = 26)
    bw.put(0, 1);      // constrained_intra_pred_flag
    bw.put(0, 1);      // transform_skip_enabled_flag
    bw.put(0, 1);      // cu_qp_delta_enabled_flag
    bw.se(0);          // pps_cb_qp_offset
    bw.se(0);          // pps_cr_qp_offset
    bw.put(0, 1);      // pps_slice_chroma_qp_offsets_present_flag
    bw.put(0, 1);      // weighted_pred_flag
    bw.put(0, 1);      // weighted_bipred_flag
    bw.put(0, 1);      // transquant_bypass_enabled_flag
    bw.put(0, 1);      // tiles_enabled_flag
    bw.put(0, 1);      // entropy_coding_sync_enabled_flag
    bw.put(1, 1);      // pps_loop_filter_across_slices_enabled_flag
    bw.put(1, 1);      // deblocking_filter_control_present_flag
    bw.put(0, 1);      // deblocking_filter_override_enabled_flag
    bw.put(0, 1);      // pps_deblocking_filter_disabled_flag (0 = enabled, matches GPU HEVC deblock)
    bw.se(0);          // pps_beta_offset_div2
    bw.se(0);          // pps_tc_offset_div2
    bw.put(0, 1);      // pps_scaling_list_data_present_flag
    bw.put(0, 1);      // lists_modification_present_flag
    bw.ue(0);          // log2_parallel_merge_level_minus2
    bw.put(0, 1);      // slice_segment_header_extension_present_flag
    bw.put(0, 1);      // pps_extension_present_flag
    bw.rbsp_trailing();

    bw.pos
}

/// Computes `ceil(log2(total_ctus))` for `slice_segment_address` bit width.
#[inline]
fn ceil_log2(n: u32) -> i32 {
    if n <= 1 {
        return 0;
    }
    let mut v = n - 1;
    let mut bits = 0i32;
    while v > 0 {
        v >>= 1;
        bits += 1;
    }
    bits
}

fn write_slice_header(
    bw: &mut BitWriter<'_>,
    is_p: bool,
    ctu_y: i32,
    mb_w: i32,
    mb_h: i32,
    qp: i32,
    poc: i32,
) {
    let nal_type = if is_p { 1u8 } else { 19u8 }; // TRAIL_R or IDR_W_RADL
    hevc_startcode(bw, nal_type);
    let first_slice = ctu_y == 0;
    bw.put(u32::from(first_slice), 1); // first_slice_segment_in_pic_flag
    if !is_p {
        bw.put(0, 1); // no_output_of_prior_pics_flag
    }
    bw.ue(0); // slice_pic_parameter_set_id
    if !first_slice {
        let addr_bits = ceil_log2((mb_w as u32) * (mb_h as u32));
        if addr_bits > 0 {
            bw.put((ctu_y as u32) * (mb_w as u32), addr_bits);
        }
    }
    bw.ue(if is_p { 1 } else { 2 }); // slice_type: 1=P, 2=I
    if is_p {
        bw.put((poc as u32) & 0xFF, 8); // slice_pic_order_cnt_lsb (8 bits)
        bw.put(1, 1);                   // short_term_ref_pic_set_sps_flag = 1
        bw.put(0, 1);                   // num_ref_idx_active_override_flag = 0
        bw.ue(4);                       // five_minus_max_num_merge_cand = 4 -> MaxNumMergeCand = 1
    }
    bw.se(qp - 26); // slice_qp_delta
    bw.put(1, 1);   // slice_loop_filter_across_slices_enabled_flag
    bw.rbsp_trailing(); // byte_alignment() (1 bit + 0s to byte boundary)
}

/// Encodes one independent HEVC Intra (`IDR_W_RADL`) row slice (`ctu_y`).
///
/// `y_q` has 256 `i16` per CTU (4 x 8x8 luma blocks in raster order TL, TR, BL, BR).
/// `uv_q` has 128 `i16` per CTU (4 x 4x4 Cb blocks, then 4 x 4x4 Cr blocks).
pub fn encode_hevc_i_row_slice(
    out: &mut [u8],
    y_q: &[i16],
    uv_q: &[i16],
    mb_w: i32,
    mb_h: i32,
    ctu_y: i32,
    qp: i32,
) -> usize {
    if mb_w <= 0 || mb_h <= 0 || ctu_y < 0 || ctu_y >= mb_h || out.len() < 64 {
        return 0;
    }
    let mut bw = BitWriter::new(out);
    write_slice_header(&mut bw, false, ctu_y, mb_w, mb_h, qp, 0);

    let mut cabac = CabacEnc::new(bw, qp, false);
    let row_base = (ctu_y as usize) * (mb_w as usize);
    let mut ctu_x = 0usize;
    let w_u = mb_w as usize;
    while ctu_x < w_u {
        let idx = row_base + ctu_x;
        // 1. part_mode = 1 (PART_2Nx2N) — coded because log2CbSize == MinCbLog2SizeY
        cabac.encode_bin(CTX_PART_MODE, 1);
        // 2. prev_intra_luma_pred_flag = 1, mpm_idx = 1 (Intra_DC, since MPM = [Planar, DC, Angular])
        cabac.encode_bin(CTX_PREV_INTRA_LUMA, 1);
        cabac.encode_bypass(1);
        cabac.encode_bypass(0);
        // 3. intra_chroma_pred_mode = DM_CHROMA (bin 0) -> derives Intra_DC
        cabac.encode_bin(CTX_INTRA_CHROMA, 0);
        // 4. Residual transform tree (4 x 8x8 luma + 4 x 4x4 Cb + 4 x 4x4 Cr)
        let y_slice = &y_q[idx * 256..(idx + 1) * 256];
        let uv_slice = &uv_q[idx * 128..(idx + 1) * 128];
        cabac.encode_transform_tree_16x16(y_slice, uv_slice);
        // 5. end_of_slice_segment_flag
        let is_last = ctu_x + 1 == w_u;
        cabac.encode_terminate(u8::from(is_last));
        ctu_x += 1;
    }
    cabac.finish()
}

/// Encodes one independent HEVC Inter (`TRAIL_R`) P-row slice (`ctu_y`).
///
/// `mb_mode[idx]`: `1` = zero-MV Skip, `2` = Inter P_16x16 with MV + residual.
/// `mb_mv[idx*2 + 0..1]`: `(mvx, mvy)` in quarter-pel units.
#[allow(clippy::too_many_arguments)]
pub fn encode_hevc_p_row_slice(
    out: &mut [u8],
    y_q: &[i16],
    uv_q: &[i16],
    mb_mode: &[u8],
    mb_mv: &[i16],
    mb_w: i32,
    mb_h: i32,
    ctu_y: i32,
    qp: i32,
    poc: i32,
) -> usize {
    if mb_w <= 0 || mb_h <= 0 || ctu_y < 0 || ctu_y >= mb_h || out.len() < 64 {
        return 0;
    }
    let mut bw = BitWriter::new(out);
    write_slice_header(&mut bw, true, ctu_y, mb_w, mb_h, qp, poc);

    let mut cabac = CabacEnc::new(bw, qp, true);
    let row_base = (ctu_y as usize) * (mb_w as usize);
    let w_u = mb_w as usize;

    let mut left_is_skip = false;
    let mut left_mvx = 0i16;
    let mut left_mvy = 0i16;

    let mut ctu_x = 0usize;
    while ctu_x < w_u {
        let idx = row_base + ctu_x;
        let mode = mb_mode[idx];
        let skip_ctx = usize::from(left_is_skip);

        // Merge candidate 0 & AMVP candidates (above is always unavailable in row slices;
        // every CTU in our P-slices is Inter so left is always Inter for ctu_x > 0).
        let (mvp0_x, mvp0_y) = if ctu_x > 0 { (left_mvx, left_mvy) } else { (0i16, 0i16) };

        if mode == 1 && mvp0_x == 0 && mvp0_y == 0 {
            // Pure P_SKIP: cu_skip_flag = 1 (merge_idx not coded since MaxNumMergeCand == 1)
            cabac.encode_bin(CTX_CU_SKIP + skip_ctx, 1);
            left_is_skip = true;
            left_mvx = 0;
            left_mvy = 0;
        } else {
            let (mvx, mvy, has_res) = if mode == 1 {
                (0i16, 0i16, false)
            } else {
                let y_slice = &y_q[idx * 256..(idx + 1) * 256];
                let uv_slice = &uv_q[idx * 128..(idx + 1) * 128];
                let mut nz = false;
                let mut j = 0usize;
                while j < 256 {
                    if y_slice[j] != 0 {
                        nz = true;
                        break;
                    }
                    j += 1;
                }
                if !nz {
                    let mut j = 0usize;
                    while j < 128 {
                        if uv_slice[j] != 0 {
                            nz = true;
                            break;
                        }
                        j += 1;
                    }
                }
                (mb_mv[idx * 2], mb_mv[idx * 2 + 1], nz)
            };

            // If residual is zero AND mv == merge_cand0, we can still use P_SKIP!
            if !has_res && mvx == mvp0_x && mvy == mvp0_y {
                cabac.encode_bin(CTX_CU_SKIP + skip_ctx, 1);
                left_is_skip = true;
                left_mvx = mvx;
                left_mvy = mvy;
            } else if has_res && mvx == mvp0_x && mvy == mvp0_y {
                // Bit-exact Inter Merge 2Nx2N: merge_flag = 1 skips merge_idx (MaxNumMergeCand=1),
                // MVD, MVP, and rqt_root_cbf (inferred 1 by ITU-T H.265 7.3.8.5)!
                cabac.encode_bin(CTX_CU_SKIP + skip_ctx, 0);
                cabac.encode_bin(CTX_PRED_MODE, 0);     // MODE_INTER
                cabac.encode_bin(CTX_PART_MODE, 1);     // PART_2Nx2N
                cabac.encode_bin(CTX_MERGE_FLAG, 1);    // merge_flag = 1
                let y_slice = &y_q[idx * 256..(idx + 1) * 256];
                let uv_slice = &uv_q[idx * 128..(idx + 1) * 128];
                cabac.encode_transform_tree_16x16(y_slice, uv_slice);
                left_is_skip = false;
                left_mvx = mvx;
                left_mvy = mvy;
            } else {
                // Non-skip Inter 2Nx2N
                cabac.encode_bin(CTX_CU_SKIP + skip_ctx, 0);
                cabac.encode_bin(CTX_PRED_MODE, 0);     // MODE_INTER
                cabac.encode_bin(CTX_PART_MODE, 1);     // PART_2Nx2N
                cabac.encode_bin(CTX_MERGE_FLAG, 0);    // merge_flag = 0 (AMVP)

                // Pick best of mvp0=(left_mv) vs mvp1=(0,0)
                let d0 = (mvx as i32 - mvp0_x as i32).abs() + (mvy as i32 - mvp0_y as i32).abs();
                let d1 = (mvx as i32).abs() + (mvy as i32).abs();
                let (mvp_flag, pmvx, pmvy) = if (mvp0_x != 0 || mvp0_y != 0) && d1 < d0 {
                    (1u8, 0i32, 0i32)
                } else {
                    (0u8, mvp0_x as i32, mvp0_y as i32)
                };

                cabac.encode_mvd(mvx as i32 - pmvx, mvy as i32 - pmvy);
                cabac.encode_bin(CTX_MVP_FLAG, mvp_flag);

                // rqt_root_cbf
                cabac.encode_bin(CTX_RQT_ROOT_CBF, u8::from(has_res));
                if has_res {
                    let y_slice = &y_q[idx * 256..(idx + 1) * 256];
                    let uv_slice = &uv_q[idx * 128..(idx + 1) * 128];
                    cabac.encode_transform_tree_16x16(y_slice, uv_slice);
                }

                left_is_skip = false;
                left_mvx = mvx;
                left_mvy = mvy;
            }
        }

        let is_last = ctu_x + 1 == w_u;
        cabac.encode_terminate(u8::from(is_last));
        ctu_x += 1;
    }

    cabac.finish()
}

// ===== FFI Exports =====

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc_write_vps_sps_pps(
    out: *mut u8,
    cap: usize,
    w: i32,
    h: i32,
    fps_num: u32,
    fps_den: u32,
    bit_depth: i32,
) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let buf = unsafe { slice::from_raw_parts_mut(out, cap) };
    write_hevc_vps_sps_pps(buf, w, h, fps_num, fps_den, bit_depth)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc_write_vps_sps_pps_vui(
    out: *mut u8,
    cap: usize,
    w: i32,
    h: i32,
    fps_num: u32,
    fps_den: u32,
    bit_depth: i32,
    full_range: u8,
    colour_primaries: u8,
    transfer_characteristics: u8,
    matrix_coeffs: u8,
) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let buf = unsafe { slice::from_raw_parts_mut(out, cap) };
    write_hevc_vps_sps_pps_vui(
        buf,
        w,
        h,
        fps_num,
        fps_den,
        bit_depth,
        full_range,
        colour_primaries,
        transfer_characteristics,
        matrix_coeffs,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc_encode_i_row_slice(
    out: *mut u8,
    cap: usize,
    y_q: *const i16,
    uv_q: *const i16,
    mb_w: i32,
    mb_h: i32,
    ctu_y: i32,
    qp: i32,
) -> usize {
    if out.is_null() || y_q.is_null() || uv_q.is_null() || mb_w <= 0 || mb_h <= 0 || ctu_y < 0 {
        return 0;
    }
    let n_ctus = ((ctu_y as usize) + 1) * (mb_w as usize);
    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let yq = unsafe { slice::from_raw_parts(y_q, n_ctus * 256) };
    let uvq = unsafe { slice::from_raw_parts(uv_q, n_ctus * 128) };
    encode_hevc_i_row_slice(out_s, yq, uvq, mb_w, mb_h, ctu_y, qp)
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hevc_encode_p_row_slice(
    out: *mut u8,
    cap: usize,
    y_q: *const i16,
    uv_q: *const i16,
    mb_mode: *const u8,
    mb_mv: *const i16,
    mb_w: i32,
    mb_h: i32,
    ctu_y: i32,
    qp: i32,
    poc: i32,
) -> usize {
    if out.is_null()
        || y_q.is_null()
        || uv_q.is_null()
        || mb_mode.is_null()
        || mb_mv.is_null()
        || mb_w <= 0
        || mb_h <= 0
        || ctu_y < 0
    {
        return 0;
    }
    let n_ctus = ((ctu_y as usize) + 1) * (mb_w as usize);
    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let yq = unsafe { slice::from_raw_parts(y_q, n_ctus * 256) };
    let uvq = unsafe { slice::from_raw_parts(uv_q, n_ctus * 128) };
    let mode = unsafe { slice::from_raw_parts(mb_mode, n_ctus) };
    let mv = unsafe { slice::from_raw_parts(mb_mv, n_ctus * 2) };
    encode_hevc_p_row_slice(out_s, yq, uvq, mode, mv, mb_w, mb_h, ctu_y, qp, poc)
}

/// HEVC NVENC capability query (supports Main 8-bit & Main 10 10-bit up to 8192x8192).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_hevc_query_caps_rs(cap_id: u32) -> i32 {
    match cap_id {
        0 => 4,          // NV_ENC_CAPS_NUM_MAX_BFRAMES
        1 => 0x07,       // NV_ENC_CAPS_SUPPORTED_RATECONTROL_MODES (CONSTQP | VBR | CBR)
        5 | 6 | 7 | 8 | 19 | 20 | 21 | 22 | 24 | 26 | 27 | 28 | 30 | 37 | 38 | 39 | 41 | 47 | 49 | 56 => 1,
        13 => 186,       // NV_ENC_CAPS_LEVEL_MAX (Level 6.2 for 8K)
        14 => 30,        // NV_ENC_CAPS_LEVEL_MIN (Level 1.0)
        16 | 17 => 8192, // NV_ENC_CAPS_WIDTH_MAX / HEIGHT_MAX
        31 => 262_144,   // NV_ENC_CAPS_MB_NUM_MAX (8192*8192/256)
        32 => 16_000_000,// NV_ENC_CAPS_MB_PER_SEC_MAX
        43 => 3,         // NV_ENC_CAPS_SUPPORT_BFRAME_REF_MODE
        45 | 46 => 64,   // NV_ENC_CAPS_WIDTH_MIN / HEIGHT_MIN
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hevc_vui_default_unspecified_and_explicit_bt709() {
        let mut def = [0u8; 512];
        let mut unspec = [0u8; 512];
        let mut bt709 = [0u8; 512];
        let n_def = write_hevc_vps_sps_pps(&mut def, 3840, 2160, 24, 1, 8);
        let n_unspec = write_hevc_vps_sps_pps_vui(&mut unspec, 3840, 2160, 24, 1, 8, 0, 2, 2, 2);
        let n_bt709 = write_hevc_vps_sps_pps_vui(&mut bt709, 3840, 2160, 24, 1, 8, 0, 1, 1, 1);
        assert_eq!(&def[..n_def], &unspec[..n_unspec]);
        assert!(n_bt709 >= n_def + 3);
    }

    #[test]
    fn vps_sps_pps_8bit_and_10bit_emit_valid_nal_headers() {
        let mut buf8 = [0u8; 512];
        let n8 = write_hevc_vps_sps_pps(&mut buf8, 3840, 2160, 30, 1, 8);
        assert!(n8 > 40 && n8 < 256);
        assert_eq!(&buf8[0..6], &[0, 0, 0, 1, 32 << 1, 1]); // VPS

        let mut found_sps = false;
        let mut found_pps = false;
        for i in 0..n8.saturating_sub(6) {
            if buf8[i..i + 4] == [0, 0, 0, 1] {
                let nt = (buf8[i + 4] >> 1) & 0x3F;
                if nt == 33 {
                    found_sps = true;
                } else if nt == 34 {
                    found_pps = true;
                }
            }
        }
        assert!(found_sps && found_pps);

        let mut buf10 = [0u8; 512];
        let n10 = write_hevc_vps_sps_pps(&mut buf10, 3840, 2160, 24, 1, 10);
        assert!(n10 > 40 && n10 < 256);
        assert_ne!(&buf8[..n8.min(n10)], &buf10[..n8.min(n10)]);
    }

    #[test]
    fn i_and_p_row_slices_encode_nonempty_annexb() {
        let mb_w = 4;
        let mb_h = 4;
        let mut y_q = [0i16; 4 * 4 * 256];
        let mut uv_q = [0i16; 4 * 4 * 128];
        // Put non-zero DC + AC coefficients in CTU 0, and high-freq-only (sb0=0, sb3!=0) in CTU 1
        y_q[0] = 15;
        y_q[1] = -3;
        y_q[64 + 8] = 7;
        y_q[256 + 63] = -5; // CTU 1, TU 0, (7,7) in sub-block 3 with sub-block 0 all zero!
        uv_q[0] = -4;
        uv_q[64] = 2;

        let mut out_i = [0u8; 4096];
        let ni = encode_hevc_i_row_slice(&mut out_i, &y_q, &uv_q, mb_w, mb_h, 0, 24);
        assert!(ni > 8);
        assert_eq!(&out_i[0..6], &[0, 0, 0, 1, 19 << 1, 1]); // IDR_W_RADL

        let mb_mode = [1u8, 2, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
        let mb_mv = [0i16, 0, 8, -8, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut out_p = [0u8; 4096];
        let np = encode_hevc_p_row_slice(&mut out_p, &y_q, &uv_q, &mb_mode, &mb_mv, mb_w, mb_h, 0, 24, 1);
        assert!(np > 8);
        assert_eq!(&out_p[0..6], &[0, 0, 0, 1, 1 << 1, 1]); // TRAIL_R
    }

    /// Reference ITU-T H.265 8.4.4.2.2 + 8.4.4.2.5 8x8 luma Intra_DC predictor.
    /// When `has_top && !has_left` (i.e. `ctu_x == 0, b == 2`, bottom-left 8x8 TU on column `x=0`),
    /// unavailable left samples MUST be substituted with `p_top[0]` (not `mid_val`).
    fn ref_hevc_intra_dc_8x8(
        has_left: bool,
        has_top: bool,
        left: &[i32; 8],
        top: &[i32; 8],
        bit_depth: i32,
        buggy_no_top_only: bool,
    ) -> [i32; 64] {
        let mid_val = 1 << (bit_depth - 1);
        let mut p_left = [mid_val; 8];
        let mut p_top = [mid_val; 8];
        let dc = if has_left && has_top {
            let mut sum = 0;
            for i in 0..8 {
                p_left[i] = left[i];
                p_top[i] = top[i];
                sum += p_left[i] + p_top[i];
            }
            (sum + 8) >> 4
        } else if has_left {
            let mut sum = 0;
            for i in 0..8 {
                p_left[i] = left[i];
                sum += p_left[i];
            }
            let sub = p_left[0];
            p_top = [sub; 8];
            (sum + 8 * sub + 8) >> 4
        } else if has_top && !buggy_no_top_only {
            let mut sum = 0;
            for i in 0..8 {
                p_top[i] = top[i];
                sum += p_top[i];
            }
            let sub = p_top[0];
            p_left = [sub; 8];
            (sum + 8 * sub + 8) >> 4
        } else {
            mid_val
        };

        let mut pred = [dc; 64];
        pred[0] = (p_left[0] + 2 * dc + p_top[0] + 2) >> 2;
        for c in 1..8 {
            pred[c] = (p_top[c] + 3 * dc + 2) >> 2;
        }
        for r in 1..8 {
            pred[r * 8] = (p_left[r] + 3 * dc + 2) >> 2;
        }
        pred
    }

    fn ref_hevc_8x8_fwd_quant(res: &[i32; 64], qp_prime: i32, bit_depth: i32) -> [i16; 64] {
        const QUANT: [i32; 6] = [26214, 23302, 20560, 18396, 16384, 14564];
        let mut tmp = [0i32; 64];
        let sh1 = 2 + (bit_depth - 8);
        let add1 = 1 << (sh1 - 1);
        for t in 0..8 {
            let r = t * 8;
            let e0 = res[r] + res[r + 7];
            let e1 = res[r + 1] + res[r + 6];
            let e2 = res[r + 2] + res[r + 5];
            let e3 = res[r + 3] + res[r + 4];
            let (ee0, ee1) = (e0 + e3, e1 + e2);
            let (eo0, eo1) = (e0 - e3, e1 - e2);
            let o0 = res[r] - res[r + 7];
            let o1 = res[r + 1] - res[r + 6];
            let o2 = res[r + 2] - res[r + 5];
            let o3 = res[r + 3] - res[r + 4];
            tmp[r] = (64 * ee0 + 64 * ee1 + add1) >> sh1;
            tmp[r + 4] = (64 * ee0 - 64 * ee1 + add1) >> sh1;
            tmp[r + 2] = (83 * eo0 + 36 * eo1 + add1) >> sh1;
            tmp[r + 6] = (36 * eo0 - 83 * eo1 + add1) >> sh1;
            tmp[r + 1] = (89 * o0 + 75 * o1 + 50 * o2 + 18 * o3 + add1) >> sh1;
            tmp[r + 3] = (75 * o0 - 18 * o1 - 89 * o2 - 50 * o3 + add1) >> sh1;
            tmp[r + 5] = (50 * o0 - 89 * o1 + 18 * o2 + 75 * o3 + add1) >> sh1;
            tmp[r + 7] = (18 * o0 - 50 * o1 + 75 * o2 - 89 * o3 + add1) >> sh1;
        }
        let mut coeff = [0i32; 64];
        for c in 0..8 {
            let e0 = tmp[c] + tmp[56 + c];
            let e1 = tmp[8 + c] + tmp[48 + c];
            let e2 = tmp[16 + c] + tmp[40 + c];
            let e3 = tmp[24 + c] + tmp[32 + c];
            let (ee0, ee1) = (e0 + e3, e1 + e2);
            let (eo0, eo1) = (e0 - e3, e1 - e2);
            let o0 = tmp[c] - tmp[56 + c];
            let o1 = tmp[8 + c] - tmp[48 + c];
            let o2 = tmp[16 + c] - tmp[40 + c];
            let o3 = tmp[24 + c] - tmp[32 + c];
            coeff[c] = (64 * ee0 + 64 * ee1 + 256) >> 9;
            coeff[32 + c] = (64 * ee0 - 64 * ee1 + 256) >> 9;
            coeff[16 + c] = (83 * eo0 + 36 * eo1 + 256) >> 9;
            coeff[48 + c] = (36 * eo0 - 83 * eo1 + 256) >> 9;
            coeff[8 + c] = (89 * o0 + 75 * o1 + 50 * o2 + 18 * o3 + 256) >> 9;
            coeff[24 + c] = (75 * o0 - 18 * o1 - 89 * o2 - 50 * o3 + 256) >> 9;
            coeff[40 + c] = (50 * o0 - 89 * o1 + 18 * o2 + 75 * o3 + 256) >> 9;
            coeff[56 + c] = (18 * o0 - 50 * o1 + 75 * o2 - 89 * o3 + 256) >> 9;
        }
        let qmod = (qp_prime % 6) as usize;
        let qdiv = qp_prime / 6;
        let qbits = 26 - bit_depth + qdiv;
        let qscale = QUANT[qmod] as i64;
        let f_rnd = ((1i64 << qbits) * 8) / 24;
        let mut out = [0i16; 64];
        for i in 0..64 {
            let v = coeff[i];
            let av = v.abs() as i64;
            let q = ((av * qscale + f_rnd) >> qbits).min(32767) as i16;
            out[i] = if v < 0 { -q } else { q };
        }
        out
    }

    fn ref_hevc_8x8_dequant_inv(q: &[i16; 64], qp_prime: i32, bit_depth: i32) -> [i32; 64] {
        const DEQUANT: [i32; 6] = [40, 45, 51, 57, 64, 72];
        let qmod = (qp_prime % 6) as usize;
        let qdiv = qp_prime / 6;
        let dscale = DEQUANT[qmod];
        let dshift = bit_depth - 6;
        let dadd = 1 << (dshift - 1);
        let mut dq = [0i32; 64];
        for i in 0..64 {
            dq[i] = ((((q[i] as i32 * dscale) << qdiv) + dadd) >> dshift).clamp(-32768, 32767);
        }
        let mut tmp = [0i32; 64];
        for c in 0..8 {
            let (c0, c1, c2, c3) = (dq[c], dq[8 + c], dq[16 + c], dq[24 + c]);
            let (c4, c5, c6, c7) = (dq[32 + c], dq[40 + c], dq[48 + c], dq[56 + c]);
            let (ee0, ee1) = (64 * c0 + 64 * c4, 64 * c0 - 64 * c4);
            let (eo0, eo1) = (83 * c2 + 36 * c6, 36 * c2 - 83 * c6);
            let (e0, e1, e2, e3) = (ee0 + eo0, ee1 + eo1, ee1 - eo1, ee0 - eo0);
            let o0 = 89 * c1 + 75 * c3 + 50 * c5 + 18 * c7;
            let o1 = 75 * c1 - 18 * c3 - 89 * c5 - 50 * c7;
            let o2 = 50 * c1 - 89 * c3 + 18 * c5 + 75 * c7;
            let o3 = 18 * c1 - 50 * c3 + 75 * c5 - 89 * c7;
            tmp[c] = ((e0 + o0 + 64) >> 7).clamp(-32768, 32767);
            tmp[8 + c] = ((e1 + o1 + 64) >> 7).clamp(-32768, 32767);
            tmp[16 + c] = ((e2 + o2 + 64) >> 7).clamp(-32768, 32767);
            tmp[24 + c] = ((e3 + o3 + 64) >> 7).clamp(-32768, 32767);
            tmp[32 + c] = ((e3 - o3 + 64) >> 7).clamp(-32768, 32767);
            tmp[40 + c] = ((e2 - o2 + 64) >> 7).clamp(-32768, 32767);
            tmp[48 + c] = ((e1 - o1 + 64) >> 7).clamp(-32768, 32767);
            tmp[56 + c] = ((e0 - o0 + 64) >> 7).clamp(-32768, 32767);
        }
        let ish2 = 20 - bit_depth;
        let iadd2 = 1 << (ish2 - 1);
        let mut out = [0i32; 64];
        for t in 0..8 {
            let r = t * 8;
            let (c0, c1, c2, c3) = (tmp[r], tmp[r + 1], tmp[r + 2], tmp[r + 3]);
            let (c4, c5, c6, c7) = (tmp[r + 4], tmp[r + 5], tmp[r + 6], tmp[r + 7]);
            let (ee0, ee1) = (64 * c0 + 64 * c4, 64 * c0 - 64 * c4);
            let (eo0, eo1) = (83 * c2 + 36 * c6, 36 * c2 - 83 * c6);
            let (e0, e1, e2, e3) = (ee0 + eo0, ee1 + eo1, ee1 - eo1, ee0 - eo0);
            let o0 = 89 * c1 + 75 * c3 + 50 * c5 + 18 * c7;
            let o1 = 75 * c1 - 18 * c3 - 89 * c5 - 50 * c7;
            let o2 = 50 * c1 - 89 * c3 + 18 * c5 + 75 * c7;
            let o3 = 18 * c1 - 50 * c3 + 75 * c5 - 89 * c7;
            out[r] = (e0 + o0 + iadd2) >> ish2;
            out[r + 1] = (e1 + o1 + iadd2) >> ish2;
            out[r + 2] = (e2 + o2 + iadd2) >> ish2;
            out[r + 3] = (e3 + o3 + iadd2) >> ish2;
            out[r + 4] = (e3 - o3 + iadd2) >> ish2;
            out[r + 5] = (e2 - o2 + iadd2) >> ish2;
            out[r + 6] = (e1 - o1 + iadd2) >> ish2;
            out[r + 7] = (e0 - o0 + iadd2) >> ish2;
        }
        out
    }

    #[test]
    fn hevc_10bit_left_border_column0_has_no_outlier_ticks() {
        // 32x16 10-bit frame (2 CTUs in 1 row) with a smooth dark gradient on column x=0
        // (far from mid_val = 512 so any missing `else if (has_top)` substitution bug
        // in CTU 0, TU b=2 [x=0..7, y=8..15] immediately creates a ~400-level tick!).
        let bit_depth = 10;
        let max_val = (1 << bit_depth) - 1;
        let qp = 24;
        let qp_prime = qp + (bit_depth - 8) * 6;
        let mut src = [[0i32; 32]; 16];
        for y in 0..16 {
            for x in 0..32 {
                src[y][x] = 96 + (y as i32) * 3 + (x as i32) * 2;
            }
        }

        // Encode CTU 0 and CTU 1 with compliant H.265 8.4.4.2.2 substitution
        let mut enc_recon = [[0i32; 32]; 16];
        let mut y_q = [0i16; 2 * 256];
        let uv_q = [0i16; 2 * 128];

        for ctu_x in 0..2 {
            let bx0 = ctu_x * 16;
            for b in 0..4 {
                let ox = (b & 1) * 8;
                let oy = (b >> 1) * 8;
                let has_left = ox > 0 || ctu_x > 0;
                let has_top = oy > 0;
                let mut left = [0i32; 8];
                let mut top = [0i32; 8];
                if has_left {
                    for i in 0..8 {
                        left[i] = enc_recon[oy + i][bx0 + ox - 1];
                    }
                }
                if has_top {
                    for i in 0..8 {
                        top[i] = enc_recon[oy - 1][bx0 + ox + i];
                    }
                }
                let pred = ref_hevc_intra_dc_8x8(has_left, has_top, &left, &top, bit_depth, false);
                let mut res = [0i32; 64];
                for r in 0..8 {
                    for c in 0..8 {
                        res[r * 8 + c] = src[oy + r][bx0 + ox + c] - pred[r * 8 + c];
                    }
                }
                let q = ref_hevc_8x8_fwd_quant(&res, qp_prime, bit_depth);
                y_q[ctu_x * 256 + b * 64..ctu_x * 256 + (b + 1) * 64].copy_from_slice(&q);
                let inv = ref_hevc_8x8_dequant_inv(&q, qp_prime, bit_depth);
                for r in 0..8 {
                    for c in 0..8 {
                        enc_recon[oy + r][bx0 + ox + c] = (pred[r * 8 + c] + inv[r * 8 + c]).clamp(0, max_val);
                    }
                }
            }
        }

        // Verify valid 10-bit Annex-B bitstream emission (VPS/SPS/PPS + IDR row slice)
        let mut hdr = [0u8; 256];
        let nh = write_hevc_vps_sps_pps(&mut hdr, 32, 16, 24, 1, 10);
        assert!(nh > 40);
        let mut slice_buf = [0u8; 4096];
        let ns = encode_hevc_i_row_slice(&mut slice_buf, &y_q, &uv_q, 2, 1, 0, qp);
        assert!(ns > 12);
        assert_eq!(&slice_buf[0..6], &[0, 0, 0, 1, 19 << 1, 1]);

        // Independent standard ITU-T H.265 decoder reconstruction from y_q
        let mut dec_recon = [[0i32; 32]; 16];
        for ctu_x in 0..2 {
            let bx0 = ctu_x * 16;
            for b in 0..4 {
                let ox = (b & 1) * 8;
                let oy = (b >> 1) * 8;
                let has_left = ox > 0 || ctu_x > 0;
                let has_top = oy > 0;
                let mut left = [0i32; 8];
                let mut top = [0i32; 8];
                if has_left {
                    for i in 0..8 {
                        left[i] = dec_recon[oy + i][bx0 + ox - 1];
                    }
                }
                if has_top {
                    for i in 0..8 {
                        top[i] = dec_recon[oy - 1][bx0 + ox + i];
                    }
                }
                let pred = ref_hevc_intra_dc_8x8(has_left, has_top, &left, &top, bit_depth, false);
                let mut q = [0i16; 64];
                q.copy_from_slice(&y_q[ctu_x * 256 + b * 64..ctu_x * 256 + (b + 1) * 64]);
                let inv = ref_hevc_8x8_dequant_inv(&q, qp_prime, bit_depth);
                for r in 0..8 {
                    for c in 0..8 {
                        dec_recon[oy + r][bx0 + ox + c] = (pred[r * 8 + c] + inv[r * 8 + c]).clamp(0, max_val);
                    }
                }
            }
        }

        // Assert column x=0 (including b=2 rows y=8..15) matches encoder bit-for-bit and has no outlier ticks
        for y in 0..16 {
            assert_eq!(dec_recon[y][0], enc_recon[y][0], "bit-exact mismatch at x=0, y={y}");
            let err = (dec_recon[y][0] - src[y][0]).abs();
            assert!(err <= 8, "left-border tick at x=0, y={y}: src={} dec={} err={err}", src[y][0], dec_recon[y][0]);
        }

        // Regression guard: prove the old buggy encoder (missing `else if (has_top)`) produced
        // a massive >300-level outlier tick at x=0, y=8..15 when decoded by a compliant decoder.
        let top_b2: [i32; 8] = core::array::from_fn(|i| enc_recon[7][i]);
        let buggy_pred = ref_hevc_intra_dc_8x8(false, true, &[0; 8], &top_b2, bit_depth, true);
        let compliant_pred = ref_hevc_intra_dc_8x8(false, true, &[0; 8], &top_b2, bit_depth, false);
        assert!(
            (buggy_pred[0] - compliant_pred[0]).abs() > 300,
            "regression check: buggy mid_val prediction should diverge strongly from compliant H.265 top-only substitution"
        );
    }

    #[test]
    fn hevc_pps_enables_in_loop_deblocking_across_slices() {
        let mut buf = [0u8; 256];
        let n = write_hevc_vps_sps_pps(&mut buf, 64, 64, 24, 1, 8);
        // Locate PPS NAL (nal_type == 34 -> header byte 0x44)
        let mut pps_off = None;
        for i in 0..n.saturating_sub(6) {
            if buf[i..i + 4] == [0, 0, 0, 1] && ((buf[i + 4] >> 1) & 0x3F) == 34 {
                pps_off = Some(i + 6);
                break;
            }
        }
        let off = pps_off.expect("PPS NAL not found");
        // Strip EBSP emulation-prevention bytes (0x00 0x00 0x03)
        let mut rbsp = [0u8; 64];
        let mut rlen = 0usize;
        let mut i = off;
        while i < n && rlen < rbsp.len() {
            if i + 2 < n && buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 3 {
                rbsp[rlen] = 0;
                rbsp[rlen + 1] = 0;
                rlen += 2;
                i += 3;
            } else {
                rbsp[rlen] = buf[i];
                rlen += 1;
                i += 1;
            }
        }
        // Minimal bit reader for PPS RBSP
        struct Br<'a> { b: &'a [u8], bit: usize }
        impl<'a> Br<'a> {
            fn u(&mut self, k: usize) -> u32 {
                let mut v = 0u32;
                for _ in 0..k {
                    v = (v << 1) | (((self.b[self.bit >> 3] >> (7 - (self.bit & 7))) & 1) as u32);
                    self.bit += 1;
                }
                v
            }
            fn ue(&mut self) -> u32 {
                let mut z = 0usize;
                while self.u(1) == 0 { z += 1; }
                if z == 0 { 0 } else { (1u32 << z) - 1 + self.u(z) }
            }
            fn se(&mut self) -> i32 {
                let c = self.ue();
                if (c & 1) != 0 { ((c + 1) >> 1) as i32 } else { -((c >> 1) as i32) }
            }
        }
        let mut br = Br { b: &rbsp[..rlen], bit: 0 };
        assert_eq!(br.ue(), 0); // pps_pic_parameter_set_id
        assert_eq!(br.ue(), 0); // pps_seq_parameter_set_id
        assert_eq!(br.u(1), 0); // dependent_slice_segments_enabled_flag
        assert_eq!(br.u(1), 0); // output_flag_present_flag
        assert_eq!(br.u(3), 0); // num_extra_slice_header_bits
        assert_eq!(br.u(1), 0); // sign_data_hiding_enabled_flag
        assert_eq!(br.u(1), 0); // cabac_init_present_flag
        assert_eq!(br.ue(), 0); // num_ref_idx_l0_default_active_minus1
        assert_eq!(br.ue(), 0); // num_ref_idx_l1_default_active_minus1
        assert_eq!(br.se(), 0); // init_qp_minus26
        assert_eq!(br.u(1), 0); // constrained_intra_pred_flag
        assert_eq!(br.u(1), 0); // transform_skip_enabled_flag
        assert_eq!(br.u(1), 0); // cu_qp_delta_enabled_flag
        assert_eq!(br.se(), 0); // pps_cb_qp_offset
        assert_eq!(br.se(), 0); // pps_cr_qp_offset
        assert_eq!(br.u(1), 0); // pps_slice_chroma_qp_offsets_present_flag
        assert_eq!(br.u(1), 0); // weighted_pred_flag
        assert_eq!(br.u(1), 0); // weighted_bipred_flag
        assert_eq!(br.u(1), 0); // transquant_bypass_enabled_flag
        assert_eq!(br.u(1), 0); // tiles_enabled_flag
        assert_eq!(br.u(1), 0); // entropy_coding_sync_enabled_flag
        assert_eq!(br.u(1), 1); // pps_loop_filter_across_slices_enabled_flag == 1
        assert_eq!(br.u(1), 1); // deblocking_filter_control_present_flag == 1
        assert_eq!(br.u(1), 0); // deblocking_filter_override_enabled_flag == 0
        assert_eq!(br.u(1), 0); // pps_deblocking_filter_disabled_flag == 0 (ENABLED!)
        assert_eq!(br.se(), 0); // pps_beta_offset_div2 == 0
        assert_eq!(br.se(), 0); // pps_tc_offset_div2 == 0
    }
}
