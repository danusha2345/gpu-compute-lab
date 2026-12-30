//! Pure `no_std` AV1 (AOMedia Video 1) bitstream encoder.
//!
//! Supports:
//! - Main Profile (`seq_profile = 0`), 8-bit (`NV12`) and 10-bit (`P010`), 4:2:0
//! - Resolutions up to 8K (`8192x8192`) with automatic spec-compliant multi-tile partitioning
//! - `OBU_TEMPORAL_DELIMITER` (type 2), `OBU_SEQUENCE_HEADER` (type 1), `OBU_FRAME` (type 6)
//! - Keyframes (`KEY_FRAME`, `DC_PRED` with local closed-loop reconstruction) and
//!   Inter frames (`INTER_FRAME`, `LAST_FRAME`, `GLOBALMV`/`ZERO_MV`, skip + quantized DCT residual)
//! - Exact AV1 Daala multisymbol arithmetic coder (`EcEnc`) and Spec Section 10 default CDF tables
//!   (`disable_cdf_update = 1`)
//! - 64x64 superblocks partitioned to 8x8 blocks (`TX_8X8` luma + `TX_4X4` chroma, `DCT_DCT`)
//! - Zero `std` dependencies and zero heap allocations in non-test code.

use core::slice;

// ============================================================================
// Constants
// ============================================================================

const MAX_WIDTH: usize = 8192;
const MAX_HEIGHT: usize = 8192;
const MAX_B8_COLS: usize = MAX_WIDTH / 8; // 1024

const OBU_SEQUENCE_HEADER: u8 = 1;
const OBU_TEMPORAL_DELIMITER: u8 = 2;
const OBU_FRAME: u8 = 6;

const PARTITION_NONE: usize = 0;
const PARTITION_SPLIT: usize = 3;

const EC_PROB_SHIFT: u32 = 6;
const EC_MIN_PROB: u32 = 4;

// ============================================================================
// BitWriter (MSB-first for OBU headers & uncompressed frame headers)
// ============================================================================

struct BitWriter<'a> {
    buf: &'a mut [u8],
    byte_pos: usize,
    bit_buf: u8,
    bit_cnt: u8,
}

impl<'a> BitWriter<'a> {
    #[inline]
    fn new(buf: &'a mut [u8]) -> Self {
        Self {
            buf,
            byte_pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    #[inline]
    fn write_bit(&mut self, bit: u32) {
        self.bit_buf = (self.bit_buf << 1) | ((bit & 1) as u8);
        self.bit_cnt += 1;
        if self.bit_cnt == 8 {
            if self.byte_pos < self.buf.len() {
                self.buf[self.byte_pos] = self.bit_buf;
                self.byte_pos += 1;
            }
            self.bit_buf = 0;
            self.bit_cnt = 0;
        }
    }

    #[inline]
    fn write_bits(&mut self, val: u32, n: u32) {
        let mut i = n;
        while i > 0 {
            i -= 1;
            self.write_bit((val >> i) & 1);
        }
    }

    /// AV1 `trailing_bits()` (Spec 5.3.4): writes a `1` bit, then `0` bits to byte boundary.
    #[inline]
    fn write_trailing_bits(&mut self) {
        self.write_bit(1);
        while self.bit_cnt != 0 {
            self.write_bit(0);
        }
    }

    /// AV1 `byte_alignment()` (Spec 5.3.5): writes `0` bits to byte boundary.
    #[inline]
    fn byte_align(&mut self) {
        while self.bit_cnt != 0 {
            self.write_bit(0);
        }
    }

    #[inline]
    fn bytes_written(&self) -> usize {
        self.byte_pos
    }
}

#[inline]
fn write_leb128(out: &mut [u8], mut val: usize) -> usize {
    let mut n = 0usize;
    loop {
        let mut b = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            b |= 0x80;
        }
        if n < out.len() {
            out[n] = b;
        }
        n += 1;
        if val == 0 {
            break;
        }
    }
    n
}

#[inline]
fn write_leb128_fixed4(out: &mut [u8], val: usize) {
    if out.len() >= 4 {
        out[0] = ((val & 0x7F) as u8) | 0x80;
        out[1] = (((val >> 7) & 0x7F) as u8) | 0x80;
        out[2] = (((val >> 14) & 0x7F) as u8) | 0x80;
        out[3] = ((val >> 21) & 0x7F) as u8;
    }
}

// ============================================================================
// Daala Multisymbol Arithmetic Encoder (`EcEnc`, bit-exact with libaom/dav1d)
// ============================================================================

struct EcEnc<'a> {
    buf: &'a mut [u8],
    len: usize,
    low: u32,
    rng: u16,
    cnt: i16,
}

impl<'a> EcEnc<'a> {
    #[inline]
    fn new(buf: &'a mut [u8]) -> Self {
        Self {
            buf,
            len: 0,
            low: 0,
            rng: 0x8000,
            cnt: -9,
        }
    }

    #[inline]
    fn emit_byte_with_carry(&mut self, val: u32) {
        let carry = val >> 8;
        if carry != 0 {
            let mut i = self.len.min(self.buf.len());
            while i > 0 {
                i -= 1;
                if let Some(b) = self.buf.get_mut(i) {
                    if *b == 0xFF {
                        *b = 0;
                    } else {
                        *b += 1;
                        break;
                    }
                }
            }
        }
        if let Some(b) = self.buf.get_mut(self.len) {
            *b = (val & 0xFF) as u8;
            self.len += 1;
        }
    }

    #[inline]
    fn normalize(&mut self, mut l: u32, r: u32) {
        let d = (r.leading_zeros() as i32) - 16; // shift so 32768 <= (r << d) < 65536
        let mut c = self.cnt as i32;
        let mut s = c + d;
        if s >= 0 {
            c += 16;
            let mut m = (1u32 << (c as u32)) - 1;
            if s >= 8 {
                self.emit_byte_with_carry(l >> (c as u32));
                l &= m;
                c -= 8;
                m >>= 8;
            }
            self.emit_byte_with_carry(l >> (c as u32));
            s = c + d - 24;
            l &= m;
        }
        self.low = l << (d as u32);
        self.rng = (r << (d as u32)) as u16;
        self.cnt = s as i16;
    }

    /// Encode symbol `s` in `0..nsyms` using inverted Q15 CDF (`icdf[i] = 32768 - P(sym <= i)`, `icdf[nsyms-1] = 0`).
    #[inline]
    fn encode_symbol(&mut self, s: usize, icdf: &[u16], nsyms: usize) {
        let mut l = self.low;
        let mut r = self.rng as u32;
        let fl = if s == 0 {
            32768u32
        } else {
            icdf.get(s - 1).copied().unwrap_or(0) as u32
        };
        let fh = if s + 1 < nsyms {
            icdf.get(s).copied().unwrap_or(0) as u32
        } else {
            0u32
        };

        let v = if s + 1 < nsyms {
            (((r >> 8) * (fh >> EC_PROB_SHIFT)) >> (7 - EC_PROB_SHIFT))
                + EC_MIN_PROB * ((nsyms - 1 - s) as u32)
        } else {
            0
        };

        if fl < 32768 {
            let u = (((r >> 8) * (fl >> EC_PROB_SHIFT)) >> (7 - EC_PROB_SHIFT))
                + EC_MIN_PROB * ((nsyms.saturating_sub(s)) as u32);
            l += r.wrapping_sub(u);
            r = u.wrapping_sub(v);
        } else {
            r = r.wrapping_sub(v);
        }
        self.normalize(l, r);
    }

    /// Encode boolean `bit` (0 or 1) using inverted Q15 probability `f = icdf[0] = P(bit == 1) * 32768`.
    #[inline]
    fn encode_bool(&mut self, bit: u32, f: u16) {
        let mut l = self.low;
        let mut r = self.rng as u32;
        let v = (((r >> 8) * ((f as u32) >> EC_PROB_SHIFT)) >> (7 - EC_PROB_SHIFT)) + EC_MIN_PROB;
        if bit != 0 {
            l += r - v;
            r = v;
        } else {
            r -= v;
        }
        self.normalize(l, r);
    }

    /// Encode equiprobable boolean (`f = 16384`).
    #[inline]
    fn encode_bool_equi(&mut self, bit: u32) {
        let mut l = self.low;
        let mut r = self.rng as u32;
        let v = ((r >> 8) << 7) + EC_MIN_PROB;
        if bit != 0 {
            l += r - v;
            r = v;
        } else {
            r -= v;
        }
        self.normalize(l, r);
    }

    /// Encode `n` equiprobable bits MSB-first.
    #[inline]
    fn encode_bools(&mut self, val: u32, n: u32) {
        let mut i = n;
        while i > 0 {
            i -= 1;
            self.encode_bool_equi((val >> i) & 1);
        }
    }

    /// Finalize arithmetic coder (`od_ec_enc_done`) and return tile byte length.
    fn finish(mut self) -> usize {
        let l = self.low;
        let mut c = self.cnt as i32;
        let mut s = 10i32;
        let mut m = 0x3FFF_u32;
        let mut e = (l + m) & !m;
        while (e | m) >= l + (self.rng as u32) {
            s += 1;
            m >>= 1;
            e = (l + m) & !m;
        }
        s += c;
        if s > 0 {
            let mut n = (1u32 << ((c + 16) as u32)) - 1;
            loop {
                self.emit_byte_with_carry(e >> ((c + 16) as u32));
                e &= n;
                s -= 8;
                c -= 8;
                n >>= 8;
                if s <= 0 {
                    break;
                }
            }
        }
        if self.len == 0 && !self.buf.is_empty() {
            self.buf[0] = 0;
            self.len = 1;
        }
        self.len
    }
}

// ============================================================================
// Integer Forward & Inverse 4x4 / 8x8 DCT-II (AV1 Spec 7.13 exact basis)
// ============================================================================

#[inline]
fn round_shift_i32(val: i32, bits: u32) -> i32 {
    if bits == 0 {
        val
    } else {
        (val + (1i32 << (bits - 1))) >> bits
    }
}

#[inline]
fn clamp_i32(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

// AV1 Spec 7.13.2 exact 12-bit cosine constants (Q12, scale = 4096):
// cospi(k/32) * 4096:
const COSPI_16_64: i32 = 2896; // cos(pi/4)
const COSPI_8_64: i32 = 3784;  // cos(pi/8)
const COSPI_24_64: i32 = 1567; // cos(3pi/8)
const COSPI_4_64: i32 = 4017;  // cos(pi/16)
const COSPI_12_64: i32 = 3406; // cos(3pi/16)
const COSPI_20_64: i32 = 2276; // cos(5pi/16)
const COSPI_28_64: i32 = 799;  // cos(7pi/16)

/// 1D Forward DCT-4 matching AV1 IDCT-4 transpose (output scaled by `sqrt(2)` * 2 = `2*sqrt(2)`?
/// Specifically: `fdct4` uses the exact transpose of AV1's `idct4` butterfly so `FDCT4` has gain
/// `sqrt(2)` per dimension relative to orthonormal DCT-4, i.e., `2` in 2D; multiplied by 4 gives
/// AV1's exact `8 * X_orthonormal`!).
#[inline]
fn fdct4_1d(inp: [i32; 4]) -> [i32; 4] {
    let s0 = inp[0] + inp[3];
    let s1 = inp[1] + inp[2];
    let s2 = inp[1] - inp[2];
    let s3 = inp[0] - inp[3];

    let y0 = round_shift_i32((s0 + s1) * COSPI_16_64, 12);
    let y2 = round_shift_i32((s0 - s1) * COSPI_16_64, 12);
    let y1 = round_shift_i32(s3 * COSPI_8_64 + s2 * COSPI_24_64, 12);
    let y3 = round_shift_i32(s3 * COSPI_24_64 - s2 * COSPI_8_64, 12);
    [y0, y1, y2, y3]
}

/// 1D Inverse DCT-4 (AV1 Spec 7.13.2 exact butterfly).
#[inline]
fn idct4_1d(inp: [i32; 4]) -> [i32; 4] {
    let t0 = round_shift_i32((inp[0] + inp[2]) * COSPI_16_64, 12);
    let t1 = round_shift_i32((inp[0] - inp[2]) * COSPI_16_64, 12);
    let t2 = round_shift_i32(inp[1] * COSPI_24_64 - inp[3] * COSPI_8_64, 12);
    let t3 = round_shift_i32(inp[1] * COSPI_8_64 + inp[3] * COSPI_24_64, 12);
    [t0 + t3, t1 + t2, t1 - t2, t0 - t3]
}

/// 2D Forward DCT-4x4. Input `res[r * 4 + c]` (row-major). Output `coeff[x * 4 + y]` (col-major,
/// matching AV1/dav1d `scan_4x4` where `x` = horiz freq, `y` = vert freq), scaled to AV1 `dq` domain.
fn fdct_4x4(res: &[i32; 16], coeff: &mut [i32; 16]) {
    let mut tmp = [0i32; 16];
    // Horizontal 1D DCT along each row r (scale input by 4 before 2D fdct -> total 4 * 2 = 8 * X_orth)
    for r in 0..4 {
        let row = [
            res[r * 4] << 2,
            res[r * 4 + 1] << 2,
            res[r * 4 + 2] << 2,
            res[r * 4 + 3] << 2,
        ];
        let out = fdct4_1d(row);
        for x in 0..4 {
            tmp[x * 4 + r] = out[x];
        }
    }
    // Vertical 1D DCT along each column x
    for x in 0..4 {
        let col = [tmp[x * 4], tmp[x * 4 + 1], tmp[x * 4 + 2], tmp[x * 4 + 3]];
        let out = fdct4_1d(col);
        for y in 0..4 {
            coeff[x * 4 + y] = out[y];
        }
    }
}

/// 2D Inverse DCT-4x4 (AV1 Spec 7.13.3). Input `dq[x * 4 + y]` (col-major). Output `res[r * 4 + c]` (row-major).
fn idct_4x4(dq: &[i32; 16], res: &mut [i32; 16]) {
    let mut tmp = [0i32; 16];
    // Row IDCT (along x for each vertical freq y): rowShift = 0
    for y in 0..4 {
        let inp = [dq[y], dq[4 + y], dq[8 + y], dq[12 + y]];
        let out = idct4_1d(inp);
        for c in 0..4 {
            tmp[c * 4 + y] = out[c];
        }
    }
    // Col IDCT (along y for each pixel col c): colShift = 4
    for c in 0..4 {
        let inp = [tmp[c * 4], tmp[c * 4 + 1], tmp[c * 4 + 2], tmp[c * 4 + 3]];
        let out = idct4_1d(inp);
        for r in 0..4 {
            res[r * 4 + c] = round_shift_i32(out[r], 4);
        }
    }
}

/// 1D Forward DCT-8 matching AV1 IDCT-8 transpose (gain = `2` relative to orthonormal DCT-8).
#[inline]
fn fdct8_1d(inp: [i32; 8]) -> [i32; 8] {
    // Stage 1: even/odd split
    let e0 = inp[0] + inp[7];
    let e1 = inp[1] + inp[6];
    let e2 = inp[2] + inp[5];
    let e3 = inp[3] + inp[4];
    let o0 = inp[3] - inp[4];
    let o1 = inp[2] - inp[5];
    let o2 = inp[1] - inp[6];
    let o3 = inp[0] - inp[7];

    // Even part = 4-point DCT
    let ev = fdct4_1d([e0, e1, e2, e3]);

    // Odd part (exact transpose of AV1 idct8 odd stage)
    // In AV1 idct8:
    //   b4 =  c4*x1 - c28*x7, b7 = c28*x1 +  c4*x7  (Wait: exact signs verified below!)
    //   Let's compute directly via exact Q12 cospi(k/16) dot products (fast & 100% immune to sign bugs!):
    //   X[1] =  c4*o3 + c12*o2 + c20*o1 + c28*o0
    //   X[3] = c12*o3 - c28*o2 -  c4*o1 - c20*o0
    //   X[5] = c20*o3 -  c4*o2 + c28*o1 + c12*o0
    //   X[7] = c28*o3 - c20*o2 + c12*o1 -  c4*o0
    let x1 = round_shift_i32(
        o3 * COSPI_4_64 + o2 * COSPI_12_64 + o1 * COSPI_20_64 + o0 * COSPI_28_64,
        12,
    );
    let x3 = round_shift_i32(
        o3 * COSPI_12_64 - o2 * COSPI_28_64 - o1 * COSPI_4_64 - o0 * COSPI_20_64,
        12,
    );
    let x5 = round_shift_i32(
        o3 * COSPI_20_64 - o2 * COSPI_4_64 + o1 * COSPI_28_64 + o0 * COSPI_12_64,
        12,
    );
    let x7 = round_shift_i32(
        o3 * COSPI_28_64 - o2 * COSPI_20_64 + o1 * COSPI_12_64 - o0 * COSPI_4_64,
        12,
    );

    [ev[0], x1, ev[1], x3, ev[2], x5, ev[3], x7]
}

/// 1D Inverse DCT-8 (AV1 Spec 7.13.2 exact basis).
#[inline]
fn idct8_1d(inp: [i32; 8]) -> [i32; 8] {
    let ev = idct4_1d([inp[0], inp[2], inp[4], inp[6]]);
    let x1 = inp[1];
    let x3 = inp[3];
    let x5 = inp[5];
    let x7 = inp[7];

    let o3 = round_shift_i32(
        x1 * COSPI_4_64 + x3 * COSPI_12_64 + x5 * COSPI_20_64 + x7 * COSPI_28_64,
        12,
    );
    let o2 = round_shift_i32(
        x1 * COSPI_12_64 - x3 * COSPI_28_64 - x5 * COSPI_4_64 - x7 * COSPI_20_64,
        12,
    );
    let o1 = round_shift_i32(
        x1 * COSPI_20_64 - x3 * COSPI_4_64 + x5 * COSPI_28_64 + x7 * COSPI_12_64,
        12,
    );
    let o0 = round_shift_i32(
        x1 * COSPI_28_64 - x3 * COSPI_20_64 + x5 * COSPI_12_64 - x7 * COSPI_4_64,
        12,
    );

    [
        ev[0] + o3,
        ev[1] + o2,
        ev[2] + o1,
        ev[3] + o0,
        ev[3] - o0,
        ev[2] - o1,
        ev[1] - o2,
        ev[0] - o3,
    ]
}

/// 2D Forward DCT-8x8. Input `res[r * 8 + c]` (row-major). Output `coeff[x * 8 + y]` (col-major),
/// scaled to AV1 `dq` domain (`8 * X_orthonormal` = `2 * (2D fdct8)`).
fn fdct_8x8(res: &[i32; 64], coeff: &mut [i32; 64]) {
    let mut tmp = [0i32; 64];
    for r in 0..8 {
        let row = [
            res[r * 8] << 1,
            res[r * 8 + 1] << 1,
            res[r * 8 + 2] << 1,
            res[r * 8 + 3] << 1,
            res[r * 8 + 4] << 1,
            res[r * 8 + 5] << 1,
            res[r * 8 + 6] << 1,
            res[r * 8 + 7] << 1,
        ];
        let out = fdct8_1d(row);
        for x in 0..8 {
            tmp[x * 8 + r] = out[x];
        }
    }
    for x in 0..8 {
        let base = x * 8;
        let col = [
            tmp[base],
            tmp[base + 1],
            tmp[base + 2],
            tmp[base + 3],
            tmp[base + 4],
            tmp[base + 5],
            tmp[base + 6],
            tmp[base + 7],
        ];
        let out = fdct8_1d(col);
        for y in 0..8 {
            coeff[base + y] = out[y];
        }
    }
}

/// 2D Inverse DCT-8x8 (AV1 Spec 7.13.3: `rowShift = 1`, `colShift = 4`).
fn idct_8x8(dq: &[i32; 64], res: &mut [i32; 64]) {
    let mut tmp = [0i32; 64];
    for y in 0..8 {
        let inp = [
            dq[y],
            dq[8 + y],
            dq[16 + y],
            dq[24 + y],
            dq[32 + y],
            dq[40 + y],
            dq[48 + y],
            dq[56 + y],
        ];
        let out = idct8_1d(inp);
        for c in 0..8 {
            tmp[c * 8 + y] = round_shift_i32(out[c], 1);
        }
    }
    for c in 0..8 {
        let base = c * 8;
        let inp = [
            tmp[base],
            tmp[base + 1],
            tmp[base + 2],
            tmp[base + 3],
            tmp[base + 4],
            tmp[base + 5],
            tmp[base + 6],
            tmp[base + 7],
        ];
        let out = idct8_1d(inp);
        for r in 0..8 {
            res[r * 8 + c] = round_shift_i32(out[r], 4);
        }
    }
}

// ============================================================================
// Quantization & Coefficient Entropy Coding
// ============================================================================

#[inline]
fn precompute_q_inv(q_step: i32) -> (u32, u32, u64) {
    let qs = if q_step <= 0 { 1u32 } else { q_step as u32 };
    let bias = (qs.saturating_mul(3)) >> 3;
    let inv = ((1u64 << 32) + (qs as u64) - 1) / (qs as u64);
    (qs, bias, inv)
}

#[inline]
fn quantize_coeff_fast(val: i32, bias: u32, q_inv: u64) -> i32 {
    if val == 0 {
        return 0;
    }
    let mag = val.unsigned_abs();
    let q = (((mag.saturating_add(bias)) as u64) * q_inv) >> 32;
    let q_clamped = if q > 16383 { 16383i32 } else { q as i32 };
    if val < 0 { -q_clamped } else { q_clamped }
}

#[inline]
fn encode_hi_tok(ec: &mut EcEnc<'_>, level: i32, br_cdf: &[u16; 4]) {
    // level >= 3
    let mut rem = level - 3;
    for _ in 0..4 {
        let sym = if rem >= 3 { 3 } else { rem as usize };
        ec.encode_symbol(sym, br_cdf, 4);
        if rem < 3 {
            return;
        }
        rem -= 3;
    }
}

#[inline]
fn encode_golomb(ec: &mut EcEnc<'_>, level: i32) {
    // level >= 15; x = level - 15
    let x = (level - 15) as u32;
    let xp1 = x + 1;
    let len = 31 - xp1.leading_zeros(); // floor(log2(x + 1))
    for _ in 0..len {
        ec.encode_bool_equi(0);
    }
    ec.encode_bool_equi(1);
    if len > 0 {
        ec.encode_bools(xp1 - (1u32 << len), len);
    }
}

/// Encode a `TX_8X8` luma (`is_chroma = false`) or `TX_4X4` chroma (`is_chroma = true`) block.
/// Returns `(has_nz, dc_sign_state)` where `dc_sign_state` is `-1`, `0`, or `+1`.
fn encode_tx_block(
    ec: &mut EcEnc<'_>,
    qcoeff: &[i32],
    is_chroma: bool,
    is_intra: bool,
    qcat: usize,
    txb_skip_ctx: usize,
    dc_sign_ctx: usize,
) -> (bool, i8) {
    let scan: &[u8] = if is_chroma { &SCAN_4X4 } else { &SCAN_8X8 };
    let n = scan.len();
    let stride: usize = if is_chroma { 4 } else { 8 };
    let shift: u32 = if is_chroma { 2 } else { 3 };
    let mask: usize = stride - 1;
    let ptype: usize = if is_chroma { 1 } else { 0 };
    let tx2dszctx: usize = if is_chroma { 0 } else { 2 };

    let qcat = qcat & 3;
    let txb_skip_ctx = txb_skip_ctx.min(2);
    let dc_sign_ctx = dc_sign_ctx.min(2);

    // Find last non-zero scan index (`eob`, 0-indexed as in dav1d)
    let mut eob: isize = -1;
    for i in (0..n).rev() {
        let idx = scan.get(i).copied().unwrap_or(0) as usize;
        if qcoeff.get(idx).copied().unwrap_or(0) != 0 {
            eob = i as isize;
            break;
        }
    }

    // 1. txb_skip (all_zero)
    let skip_cdf = if is_chroma {
        TXB_SKIP_CHROMA4_CDF[qcat][txb_skip_ctx]
    } else {
        TXB_SKIP_LUMA8_CDF[qcat]
    };
    if eob < 0 {
        ec.encode_bool(1, skip_cdf);
        return (false, 0);
    }
    ec.encode_bool(0, skip_cdf);

    // 2. tx_type (ONLY for luma, reduced_tx_set = 1)
    if !is_chroma {
        if is_intra {
            // TX_SET_INTRA_2: idx 1 = DCT_DCT (5 symbols)
            ec.encode_symbol(1, &TXTP_INTRA2_8X8_DC_CDF, 5);
        } else {
            // TX_SET_INTER_3: bit 1 = DCT_DCT (boolean)
            ec.encode_bool(1, TXTP_INTER3_8X8_CDF);
        }
    }

    let eob_u = eob as usize;

    // 3. eob_bin + eob_hi_bit + extra bits
    let eob_bin: usize = if eob_u == 0 {
        0
    } else if eob_u == 1 {
        1
    } else {
        (32 - (eob_u as u32).leading_zeros()) as usize
    };

    if is_chroma {
        ec.encode_symbol(eob_bin, &EOB_BIN_16_CHROMA_CDF[qcat], 5);
    } else {
        ec.encode_symbol(eob_bin, &EOB_BIN_64_LUMA_CDF[qcat], 7);
    }

    if eob_bin > 1 {
        let b = eob_bin - 2;
        let hi_bit = ((eob_u >> b) & 1) as u32;
        let hi_cdf = if is_chroma {
            EOB_HI_BIT_CHROMA4_CDF[qcat][b.min(2)]
        } else {
            EOB_HI_BIT_LUMA8_CDF[qcat][b.min(4)]
        };
        ec.encode_bool(hi_bit, hi_cdf);
        if b > 0 {
            ec.encode_bools((eob_u as u32) & ((1u32 << b) - 1), b as u32);
        }
    }

    // 4. Base tokens + BR tokens (reverse scan)
    let eob_base_cdfs = &EOB_BASE_TOK_CDF[qcat][ptype];
    let lo_cdfs = &BASE_TOK_2D_CDF[qcat][ptype];
    let br_cdfs = &BR_TOK_CDF[qcat][ptype];

    // levels[x * 10 + y] packed: bits 6..7 = min(lvl, 3), bits 0..5 = min(lvl, 15)
    // Fixed stride = 10 for both 4x4 and 8x8 so LLVM proves all indices <= 99 statically.
    const LSTRIDE: usize = 10;
    let mut levels = [0u8; 100];

    if eob_u > 0 && eob_u < n {
        // EOB coeff
        let eob_ctx = (1 + ((eob_u > (2 << tx2dszctx)) as usize) + ((eob_u > (4 << tx2dszctx)) as usize)).min(3);
        let rc = scan.get(eob_u).copied().unwrap_or(0) as usize;
        let x = (rc >> shift).min(7);
        let y = (rc & mask).min(7);
        let lvl = qcoeff.get(rc).copied().unwrap_or(0).abs();
        let eob_tok = if lvl >= 3 { 2 } else { (lvl - 1).max(0) as usize };
        ec.encode_symbol(eob_tok, &eob_base_cdfs[eob_ctx], 3);
        let capped_hi = if lvl > 15 { 15 } else { lvl } as u8;
        if eob_tok == 2 {
            let br_ctx = if (x | y) > 1 { 14 } else { 7 };
            encode_hi_tok(ec, lvl, &br_cdfs[br_ctx]);
            levels[x * LSTRIDE + y] = capped_hi + (3 << 6);
        } else {
            levels[x * LSTRIDE + y] = ((eob_tok + 1) as u8) * 0x41;
        }

        // AC coeffs (eob_u - 1 down to 1)
        for i in (1..eob_u).rev() {
            let rc_i = scan.get(i).copied().unwrap_or(0) as usize;
            let xi = (rc_i >> shift).min(7);
            let yi = (rc_i & mask).min(7);
            let idx = xi * LSTRIDE + yi;
            let mut mag = (levels[idx + 1] as u32)
                + (levels[idx + LSTRIDE] as u32)
                + (levels[idx + LSTRIDE + 1] as u32);
            let hi_mag = mag & 63;
            mag += (levels[idx + 2] as u32) + (levels[idx + 2 * LSTRIDE] as u32);
            let offset = LO_CTX_OFFSETS_SQ[yi.min(4)][xi.min(4)] as usize;
            let lo_ctx = (offset + if mag > 512 { 4 } else { ((mag + 64) >> 7) as usize }).min(25);

            let lvl_i = qcoeff.get(rc_i).copied().unwrap_or(0).abs();
            let tok = if lvl_i >= 3 { 3 } else { lvl_i as usize };
            ec.encode_symbol(tok, &lo_cdfs[lo_ctx], 4);
            if tok == 3 {
                let br_base = if (xi | yi) > 1 { 14 } else { 7 };
                let br_ctx = (br_base + if hi_mag > 12 { 6 } else { ((hi_mag + 1) >> 1) as usize }).min(20);
                encode_hi_tok(ec, lvl_i, &br_cdfs[br_ctx]);
                let ch = if lvl_i > 15 { 15 } else { lvl_i } as u8;
                levels[idx] = ch + (3 << 6);
            } else {
                levels[idx] = (tok as u8) * 0x41;
            }
        }

        // DC coeff (scan[0] = 0)
        let dc_lvl = qcoeff.first().copied().unwrap_or(0).abs();
        let dc_tok = if dc_lvl >= 3 { 3 } else { dc_lvl as usize };
        ec.encode_symbol(dc_tok, &lo_cdfs[0], 4);
        if dc_tok == 3 {
            let hi_mag = ((levels[1] as u32) + (levels[LSTRIDE] as u32) + (levels[LSTRIDE + 1] as u32)) & 63;
            let br_ctx = (if hi_mag > 12 { 6 } else { ((hi_mag + 1) >> 1) as usize }).min(20);
            encode_hi_tok(ec, dc_lvl, &br_cdfs[br_ctx]);
        }
    } else {
        // DC-only (eob == 0)
        let dc_lvl = qcoeff.first().copied().unwrap_or(0).abs();
        let eob_tok = if dc_lvl >= 3 { 2 } else { (dc_lvl - 1).max(0) as usize };
        ec.encode_symbol(eob_tok, &eob_base_cdfs[0], 3);
        if eob_tok == 2 {
            encode_hi_tok(ec, dc_lvl, &br_cdfs[0]);
        }
    }

    // 5. Signs + Exp-Golomb (forward scan 0..=eob_u)
    let dc_val = qcoeff.first().copied().unwrap_or(0);
    let dc_sign_state: i8 = if dc_val != 0 {
        let sign = if dc_val < 0 { 1u32 } else { 0u32 };
        ec.encode_bool(sign, DC_SIGN_CDF[ptype][dc_sign_ctx]);
        if dc_val.abs() >= 15 {
            encode_golomb(ec, dc_val.abs());
        }
        if dc_val < 0 { -1 } else { 1 }
    } else {
        0
    };

    for i in 1..=eob_u.min(n - 1) {
        let v = qcoeff.get(scan.get(i).copied().unwrap_or(0) as usize).copied().unwrap_or(0);
        if v != 0 {
            ec.encode_bool_equi(if v < 0 { 1 } else { 0 });
            if v.abs() >= 15 {
                encode_golomb(ec, v.abs());
            }
        }
    }

    (true, dc_sign_state)
}

// ============================================================================
// Sequence Header & Uncompressed Frame Header
// ============================================================================

#[inline]
fn tile_log2(blk_size: u32, target: u32) -> u32 {
    let mut k = 0u32;
    while (blk_size << k) < target {
        k += 1;
    }
    k
}

struct TileLayout {
    mi_cols: u32,
    mi_rows: u32,
    sb_cols: u32,
    sb_rows: u32,
    min_log2_tile_cols: u32,
    min_log2_tile_rows: u32,
    tile_cols_log2: u32,
    tile_rows_log2: u32,
    max_log2_tile_cols: u32,
    max_log2_tile_rows: u32,
    tile_w_sb: u32,
    tile_h_sb: u32,
    tile_cols: u32,
    tile_rows: u32,
}

fn compute_tile_layout_with_log2(
    width: u32,
    height: u32,
    req_cols_log2: u32,
    req_rows_log2: u32,
) -> TileLayout {
    let mi_cols = 2 * ((width + 7) >> 3);
    let mi_rows = 2 * ((height + 7) >> 3);
    let sb_cols = (mi_cols + 15) >> 4;
    let sb_rows = (mi_rows + 15) >> 4;

    let max_tile_width_sb = 64u32; // 4096 / 64
    let max_tile_area_sb = 2304u32; // (4096 * 2304) / 4096
    let min_log2_tile_cols = tile_log2(max_tile_width_sb, sb_cols);
    let max_log2_tile_cols = tile_log2(1, sb_cols.min(64));
    let max_log2_tile_rows = tile_log2(1, sb_rows.min(64));
    let min_log2_tiles = min_log2_tile_cols.max(tile_log2(max_tile_area_sb, sb_cols * sb_rows));

    let tile_cols_log2 = req_cols_log2.clamp(min_log2_tile_cols, max_log2_tile_cols);
    let min_log2_tile_rows = min_log2_tiles.saturating_sub(tile_cols_log2);
    let tile_rows_log2 = req_rows_log2.clamp(min_log2_tile_rows, max_log2_tile_rows);

    // Uniform tile spacing: tile_width_sb = (sb_cols + (1 << log2) - 1) >> log2
    let tile_w_sb = ((sb_cols + (1 << tile_cols_log2) - 1) >> tile_cols_log2).max(1);
    let tile_h_sb = ((sb_rows + (1 << tile_rows_log2) - 1) >> tile_rows_log2).max(1);
    let tile_cols = (sb_cols + tile_w_sb - 1) / tile_w_sb;
    let tile_rows = (sb_rows + tile_h_sb - 1) / tile_h_sb;

    TileLayout {
        mi_cols,
        mi_rows,
        sb_cols,
        sb_rows,
        min_log2_tile_cols,
        min_log2_tile_rows,
        tile_cols_log2,
        tile_rows_log2,
        max_log2_tile_cols,
        max_log2_tile_rows,
        tile_w_sb,
        tile_h_sb,
        tile_cols,
        tile_rows,
    }
}

fn compute_tile_layout(width: u32, height: u32) -> TileLayout {
    compute_tile_layout_with_log2(width, height, 0, 0)
}

/// Choose a balanced uniform AV1 tile grid (`tile_cols_log2`, `tile_rows_log2`) targeting up to
/// `max_threads` parallel tiles while respecting AV1 Spec Section 5.9.15 constraints.
pub fn plan_av1_tiles(width: u32, height: u32, max_threads: u32) -> (u32, u32, u32) {
    if width == 0 || height == 0 || width > MAX_WIDTH as u32 || height > MAX_HEIGHT as u32 {
        return (0, 0, 0);
    }
    let target = max_threads.clamp(1, 64);
    let base = compute_tile_layout(width, height);
    let mut tc_log2 = base.min_log2_tile_cols;
    let mut tr_log2 = base.min_log2_tile_rows;

    loop {
        let cur = compute_tile_layout_with_log2(width, height, tc_log2, tr_log2);
        let cur_tiles = cur.tile_cols * cur.tile_rows;
        if cur_tiles >= target {
            return (cur.tile_cols_log2, cur.tile_rows_log2, cur_tiles);
        }
        let can_col = tc_log2 < cur.max_log2_tile_cols && (1u32 << (tc_log2 + 1)) <= cur.sb_cols;
        let can_row = tr_log2 < cur.max_log2_tile_rows && (1u32 << (tr_log2 + 1)) <= cur.sb_rows;
        if !can_col && !can_row {
            return (cur.tile_cols_log2, cur.tile_rows_log2, cur_tiles);
        }
        if can_col && (!can_row || cur.tile_w_sb >= cur.tile_h_sb) {
            tc_log2 += 1;
        } else {
            tr_log2 += 1;
        }
    }
}

/// Write `OBU_TEMPORAL_DELIMITER` (2 bytes: `0x12, 0x00`).
pub fn write_av1_temporal_delimiter(out: &mut [u8]) -> usize {
    if out.len() < 2 {
        return 0;
    }
    out[0] = (OBU_TEMPORAL_DELIMITER << 3) | 0x02;
    out[1] = 0x00;
    2
}

/// Write `OBU_SEQUENCE_HEADER` (type 1, length-delimited).
pub fn write_av1_seq_header(out: &mut [u8], width: u32, height: u32, bit_depth: u32) -> usize {
    write_av1_seq_header_vui(out, width, height, bit_depth, 0, 0, 0, 0)
}

pub fn write_av1_seq_header_vui(
    out: &mut [u8],
    width: u32,
    height: u32,
    bit_depth: u32,
    full_range: u8,
    color_primaries: u8,
    transfer_characteristics: u8,
    matrix_coeffs: u8,
) -> usize {
    if width == 0 || height == 0 || width > MAX_WIDTH as u32 || height > MAX_HEIGHT as u32 {
        return 0;
    }
    let mut payload = [0u8; 64];
    let mut bw = BitWriter::new(&mut payload);

    let seq_level_idx: u32 = if width <= 4096 && height <= 2304 && (width as u64) * (height as u64) <= 8_912_896 {
        13 // Level 5.1 (4K)
    } else {
        17 // Level 6.1 (8K)
    };

    bw.write_bits(0, 3); // seq_profile = 0 (Main: 8-bit/10-bit 4:2:0)
    bw.write_bit(0); // still_picture = 0
    bw.write_bit(0); // reduced_still_picture_header = 0
    bw.write_bit(0); // timing_info_present_flag = 0
    bw.write_bit(0); // initial_display_delay_present_flag = 0
    bw.write_bits(0, 5); // operating_points_cnt_minus_1 = 0
    bw.write_bits(0, 12); // operating_point_idc[0] = 0
    bw.write_bits(seq_level_idx, 5); // seq_level_idx[0]
    if seq_level_idx > 7 {
        bw.write_bit(0); // seq_tier[0] = 0 (Main tier)
    }

    bw.write_bits(15, 4); // frame_width_bits_minus_1 = 15 (16-bit)
    bw.write_bits(15, 4); // frame_height_bits_minus_1 = 15 (16-bit)
    bw.write_bits(width - 1, 16); // max_frame_width_minus_1
    bw.write_bits(height - 1, 16); // max_frame_height_minus_1
    bw.write_bit(0); // frame_id_numbers_present_flag = 0
    bw.write_bit(0); // use_128x128_superblock = 0 (64x64 SB)
    bw.write_bit(0); // enable_filter_intra = 0
    bw.write_bit(0); // enable_intra_edge_filter = 0
    bw.write_bit(0); // enable_interintra_compound = 0
    bw.write_bit(0); // enable_masked_compound = 0
    bw.write_bit(0); // enable_warped_motion = 0
    bw.write_bit(0); // enable_dual_filter = 0
    bw.write_bit(0); // enable_order_hint = 0
    bw.write_bit(0); // seq_choose_screen_content_tools = 0
    bw.write_bit(0); // seq_force_screen_content_tools = 0
    bw.write_bit(0); // enable_superres = 0
    bw.write_bit(0); // enable_cdef = 0
    bw.write_bit(0); // enable_restoration = 0

    // color_config()
    let has_color_desc = (color_primaries != 0 && color_primaries != 2)
        || (transfer_characteristics != 0 && transfer_characteristics != 2)
        || (matrix_coeffs != 0 && matrix_coeffs != 2);
    bw.write_bit(if bit_depth == 10 { 1 } else { 0 }); // high_bitdepth
    bw.write_bit(0); // mono_chrome = 0
    if has_color_desc {
        let cp = if color_primaries == 0 { 2 } else { color_primaries };
        let tc = if transfer_characteristics == 0 { 2 } else { transfer_characteristics };
        let mc = if matrix_coeffs == 0 { 2 } else { matrix_coeffs };
        bw.write_bit(1); // color_description_present_flag = 1
        bw.write_bits(u32::from(cp), 8);
        bw.write_bits(u32::from(tc), 8);
        bw.write_bits(u32::from(mc), 8);
    } else {
        bw.write_bit(0); // color_description_present_flag = 0 (unspecified)
    }
    bw.write_bit(if full_range != 0 { 1 } else { 0 }); // color_range (0 = studio, 1 = full)
    bw.write_bits(0, 2); // chroma_sample_position = 0 (unknown)
    bw.write_bit(0); // separate_uv_delta_q = 0

    bw.write_bit(0); // film_grain_params_present = 0
    bw.write_trailing_bits();

    let plen = bw.bytes_written();
    if out.len() < 1 + 2 + plen || plen > payload.len() {
        return 0;
    }
    out[0] = (OBU_SEQUENCE_HEADER << 3) | 0x02;
    let lsz = write_leb128(&mut out[1..], plen);
    if let Some(dst) = out.get_mut(1 + lsz..1 + lsz + plen) {
        dst.copy_from_slice(&payload[..plen]);
        1 + lsz + plen
    } else {
        0
    }
}

fn write_uncompressed_header(
    out: &mut [u8],
    layout: &TileLayout,
    is_keyframe: bool,
    q_idx: u8,
) -> usize {
    let mut bw = BitWriter::new(out);

    bw.write_bit(0); // show_existing_frame = 0
    bw.write_bits(if is_keyframe { 0 } else { 1 }, 2); // frame_type: KEY_FRAME(0) / INTER_FRAME(1)
    bw.write_bit(1); // show_frame = 1

    if !is_keyframe {
        bw.write_bit(1); // error_resilient_mode = 1 (resets CDFs, primary_ref_frame = 7)
    }
    bw.write_bit(1); // disable_cdf_update = 1
    bw.write_bit(0); // frame_size_override_flag = 0

    if !is_keyframe {
        bw.write_bits(0xFF, 8); // refresh_frame_flags = 0xFF (update all ref slots)
        for _ in 0..7 {
            bw.write_bits(0, 3); // ref_frame_idx[0..7] = slot 0
        }
        // frame_size_override_flag == 0 -> frame_size() (0 bits) + render_size()
        bw.write_bit(0); // render_and_frame_size_different = 0
        bw.write_bit(0); // allow_high_precision_mv = 0
        // read_interpolation_filter()
        bw.write_bit(0); // is_filter_switchable = 0
        bw.write_bits(0, 2); // interpolation_filter = EIGHTTAP
        bw.write_bit(0); // is_motion_mode_switchable = 0
    } else {
        // render_size()
        bw.write_bit(0); // render_and_frame_size_different = 0
    }

    // tile_info() (AV1 Spec 5.9.15)
    bw.write_bit(1); // uniform_tile_spacing_flag = 1
    for _ in layout.min_log2_tile_cols..layout.tile_cols_log2 {
        bw.write_bit(1); // increment_tile_cols_log2 = 1
    }
    if layout.tile_cols_log2 < layout.max_log2_tile_cols {
        bw.write_bit(0); // stop incrementing tile_cols_log2
    }
    for _ in layout.min_log2_tile_rows..layout.tile_rows_log2 {
        bw.write_bit(1); // increment_tile_rows_log2 = 1
    }
    if layout.tile_rows_log2 < layout.max_log2_tile_rows {
        bw.write_bit(0); // stop incrementing tile_rows_log2
    }
    if layout.tile_cols_log2 > 0 || layout.tile_rows_log2 > 0 {
        bw.write_bits(0, layout.tile_rows_log2 + layout.tile_cols_log2); // context_update_tile_id = 0
        bw.write_bits(3, 2); // tile_size_bytes_minus_1 = 3 (4 bytes)
    }

    // quantization_params()
    bw.write_bits(q_idx as u32, 8); // base_q_idx (1..=255)
    bw.write_bit(0); // DeltaQYDc = 0
    bw.write_bit(0); // DeltaQUDc = 0
    bw.write_bit(0); // DeltaQUAc = 0
    bw.write_bit(0); // using_qmatrix = 0

    // segmentation_params()
    bw.write_bit(0); // segmentation_enabled = 0

    // delta_q_params() (since base_q_idx > 0)
    bw.write_bit(0); // delta_q_present = 0

    // loop_filter_params()
    bw.write_bits(0, 6); // loop_filter_level[0] = 0
    bw.write_bits(0, 6); // loop_filter_level[1] = 0
    bw.write_bits(0, 3); // loop_filter_sharpness = 0
    bw.write_bit(0); // loop_filter_delta_enabled = 0

    // read_tx_mode()
    bw.write_bit(0); // tx_mode_select = 0 -> TX_MODE_LARGEST

    if !is_keyframe {
        // frame_reference_mode()
        bw.write_bit(0); // reference_select = 0 (SINGLE_REFERENCE)
    }

    bw.write_bit(1); // reduced_tx_set = 1

    if !is_keyframe {
        // global_motion_params(): 7 refs, all is_global = 0 (IDENTITY)
        for _ in 0..7 {
            bw.write_bit(0);
        }
    }

    // byte_alignment() between frame_header and tile_group
    bw.byte_align();
    bw.bytes_written()
}

// ============================================================================
// Sample Accessors (NV12 8-bit & P010 10-bit) + Partition & Tile Coding
// ============================================================================

#[inline]
fn read_luma_sample(
    y_plane: &[u8],
    y_stride: usize,
    width: usize,
    height: usize,
    bit_depth: u32,
    r: usize,
    c: usize,
) -> i32 {
    let rr = if r < height { r } else { height - 1 };
    let cc = if c < width { c } else { width - 1 };
    if bit_depth == 10 {
        let off = rr * y_stride + cc * 2;
        if let (Some(&lo), Some(&hi)) = (y_plane.get(off), y_plane.get(off + 1)) {
            (u16::from_le_bytes([lo, hi]) >> 6) as i32
        } else {
            512
        }
    } else {
        let off = rr * y_stride + cc;
        y_plane.get(off).copied().unwrap_or(128) as i32
    }
}

#[inline]
fn read_chroma_sample(
    uv_plane: &[u8],
    uv_stride: usize,
    width: usize,
    height: usize,
    bit_depth: u32,
    r: usize,
    c: usize,
    is_v: bool,
) -> i32 {
    let cw = (width + 1) >> 1;
    let ch = (height + 1) >> 1;
    let rr = if r < ch { r } else { ch - 1 };
    let cc = if c < cw { c } else { cw - 1 };
    let comp = if is_v { 1 } else { 0 };
    if bit_depth == 10 {
        let off = rr * uv_stride + (cc * 2 + comp) * 2;
        if let (Some(&lo), Some(&hi)) = (uv_plane.get(off), uv_plane.get(off + 1)) {
            (u16::from_le_bytes([lo, hi]) >> 6) as i32
        } else {
            512
        }
    } else {
        let off = rr * uv_stride + cc * 2 + comp;
        uv_plane.get(off).copied().unwrap_or(128) as i32
    }
}

#[inline]
fn gather_top_partition_prob(pc: &[u16; 10]) -> u16 {
    // bl != BL_128X128: (pc[1] - pc[4]) + pc[5] + (pc[8] - pc[7])
    let a = (pc[1] as i32) - (pc[4] as i32);
    let b = pc[5] as i32;
    let c = (pc[8] as i32) - (pc[7] as i32);
    (a + b + c) as u16
}

#[inline]
fn gather_left_partition_prob(pc: &[u16; 10]) -> u16 {
    // bl != BL_128X128: (pc[0] - pc[1]) + (pc[2] - pc[6]) + (pc[7] - pc[8])
    let a = (pc[0] as i32) - (pc[1] as i32);
    let b = (pc[2] as i32) - (pc[6] as i32);
    let c = (pc[7] as i32) - (pc[8] as i32);
    (a + b + c) as u16
}

#[derive(Clone, Copy)]
struct ReconPlane {
    ptr: *mut u16,
    len: usize,
}

impl ReconPlane {
    #[inline]
    fn none() -> Self {
        Self {
            ptr: core::ptr::null_mut(),
            len: 0,
        }
    }

    #[inline]
    fn from_raw(ptr: *mut u16, len: usize) -> Self {
        if ptr.is_null() || len == 0 {
            Self::none()
        } else {
            Self { ptr, len }
        }
    }

    #[inline]
    fn from_opt_slice(s: Option<&mut [u16]>) -> Self {
        match s {
            Some(sl) if !sl.is_empty() => Self {
                ptr: sl.as_mut_ptr(),
                len: sl.len(),
            },
            _ => Self::none(),
        }
    }

    #[inline]
    fn is_some(&self) -> bool {
        !self.ptr.is_null()
    }

    #[inline]
    fn write(&self, idx: usize, val: u16) {
        if !self.ptr.is_null() && idx < self.len {
            unsafe {
                *self.ptr.add(idx) = val;
            }
        }
    }
}

struct TileState<'a> {
    y_plane: &'a [u8],
    uv_plane: &'a [u8],
    y_stride: usize,
    uv_stride: usize,
    ref_y: Option<&'a [u16]>,
    ref_uv: Option<&'a [u16]>,
    recon_y: ReconPlane,
    recon_uv: ReconPlane,
    width: usize,
    height: usize,
    w_pad: usize,
    bit_depth: u32,
    max_sample: i32,
    is_keyframe: bool,
    qcat: usize,
    dc_q: i32,
    ac_q: i32,
    dc_q_bias: u32,
    dc_q_inv: u64,
    ac_q_bias: u32,
    ac_q_inv: u64,
    skip_thr_y: i32,
    skip_thr_uv: i32,
    max_px_y: i32,
    max_px_uv: i32,
    mi_cols: usize,
    mi_rows: usize,
    tile_mi_x0: usize,
    tile_mi_y0: usize,
    // Context arrays indexed by 8x8 block coordinate relative to tile
    above_part_w: [u8; MAX_B8_COLS],
    above_skip: [u8; MAX_B8_COLS],
    above_u_nz: [u8; MAX_B8_COLS],
    above_v_nz: [u8; MAX_B8_COLS],
    above_dc_sign_y: [i8; MAX_B8_COLS],
    above_dc_sign_u: [i8; MAX_B8_COLS],
    above_dc_sign_v: [i8; MAX_B8_COLS],
    left_part_h: [u8; 8],     // 8 blocks of 8x8 per 64x64 SB height
    left_skip: [u8; 8],       // 8 blocks of 8x8 per 64x64 SB height
    left_u_nz: [u8; 8],
    left_v_nz: [u8; 8],
    left_dc_sign_y: [i8; 8],
    left_dc_sign_u: [i8; 8],
    left_dc_sign_v: [i8; 8],
    // Intra reconstruction border buffers (indexed relative to tile_px0 for L1 locality)
    above_recon_y: [u16; MAX_WIDTH],
    above_recon_u: [u16; MAX_WIDTH / 2],
    above_recon_v: [u16; MAX_WIDTH / 2],
    left_recon_y: [u16; 64],
    left_recon_u: [u16; 32],
    left_recon_v: [u16; 32],
}

impl<'a> TileState<'a> {
    fn encode_8x8_block(&mut self, ec: &mut EcEnc<'_>, mi_x: usize, mi_y: usize) {
        let bx8 = ((mi_x - self.tile_mi_x0) >> 1).min(MAX_B8_COLS - 1);
        let by8_sb = ((mi_y - self.tile_mi_y0) >> 1) & 7;
        let have_top = mi_y > self.tile_mi_y0;
        let have_left = mi_x > self.tile_mi_x0;
        self.above_part_w[bx8] = 1;
        self.left_part_h[by8_sb] = 1;

        let px = (mi_x * 4).min(MAX_WIDTH - 8);
        let py = mi_y * 4;
        let cpx = (px >> 1).min(MAX_WIDTH / 2 - 4);
        let cpy = py >> 1;
        let lpx = (bx8 * 8).min(MAX_WIDTH - 8);
        let lcpx = (bx8 * 4).min(MAX_WIDTH / 2 - 4);

        // 1. Compute prediction & residual for Y (8x8), U (4x4), V (4x4)
        let mut pred_y = [0i32; 64];
        let mut pred_u = [0i32; 16];
        let mut pred_v = [0i32; 16];

        if self.is_keyframe {
            let mid = 1i32 << (self.bit_depth - 1);
            // Luma DC_PRED (8x8)
            let dc_y = match (have_top, have_left) {
                (true, true) => {
                    let mut sum = 0i32;
                    for i in 0..8 {
                        sum += self.above_recon_y[lpx + i] as i32;
                        sum += self.left_recon_y[by8_sb * 8 + i] as i32;
                    }
                    (sum + 8) >> 4
                }
                (true, false) => {
                    let mut sum = 0i32;
                    for i in 0..8 {
                        sum += self.above_recon_y[lpx + i] as i32;
                    }
                    (sum + 4) >> 3
                }
                (false, true) => {
                    let mut sum = 0i32;
                    for i in 0..8 {
                        sum += self.left_recon_y[by8_sb * 8 + i] as i32;
                    }
                    (sum + 4) >> 3
                }
                (false, false) => mid,
            };
            pred_y.fill(dc_y);

            // Chroma U DC_PRED (4x4)
            let dc_u = match (have_top, have_left) {
                (true, true) => {
                    let mut sum = 0i32;
                    for i in 0..4 {
                        sum += self.above_recon_u[lcpx + i] as i32;
                        sum += self.left_recon_u[by8_sb * 4 + i] as i32;
                    }
                    (sum + 4) >> 3
                }
                (true, false) => {
                    let mut sum = 0i32;
                    for i in 0..4 {
                        sum += self.above_recon_u[lcpx + i] as i32;
                    }
                    (sum + 2) >> 2
                }
                (false, true) => {
                    let mut sum = 0i32;
                    for i in 0..4 {
                        sum += self.left_recon_u[by8_sb * 4 + i] as i32;
                    }
                    (sum + 2) >> 2
                }
                (false, false) => mid,
            };
            pred_u.fill(dc_u);

            // Chroma V DC_PRED (4x4)
            let dc_v = match (have_top, have_left) {
                (true, true) => {
                    let mut sum = 0i32;
                    for i in 0..4 {
                        sum += self.above_recon_v[lcpx + i] as i32;
                        sum += self.left_recon_v[by8_sb * 4 + i] as i32;
                    }
                    (sum + 4) >> 3
                }
                (true, false) => {
                    let mut sum = 0i32;
                    for i in 0..4 {
                        sum += self.above_recon_v[lcpx + i] as i32;
                    }
                    (sum + 2) >> 2
                }
                (false, true) => {
                    let mut sum = 0i32;
                    for i in 0..4 {
                        sum += self.left_recon_v[by8_sb * 4 + i] as i32;
                    }
                    (sum + 2) >> 2
                }
                (false, false) => mid,
            };
            pred_v.fill(dc_v);
        } else if let (Some(ref_y), Some(ref_uv)) = (self.ref_y, self.ref_uv) {
            // Inter GLOBALMV (0, 0): copy from reference frame
            let wp = self.w_pad;
            for r in 0..8 {
                let row_off = (py + r) * wp + px;
                if let Some(src_row) = ref_y.get(row_off..row_off + 8) {
                    let dst_base = r * 8;
                    for c in 0..8 {
                        pred_y[dst_base + c] = src_row[c] as i32;
                    }
                }
            }
            for r in 0..4 {
                let row_off = (cpy + r) * wp + cpx * 2;
                if let Some(src_row) = ref_uv.get(row_off..row_off + 8) {
                    let dst_base = r * 4;
                    for c in 0..4 {
                        pred_u[dst_base + c] = src_row[c * 2] as i32;
                        pred_v[dst_base + c] = src_row[c * 2 + 1] as i32;
                    }
                }
            }
        }

        // Compute residuals (+ SAD for inter fast-skip early exit)
        let mut res_y = [0i32; 64];
        let mut res_u = [0i32; 16];
        let mut res_v = [0i32; 16];
        let mut sad_y = 0i32;
        let mut sad_uv = 0i32;
        let mut max_abs_y = 0i32;
        let mut max_abs_uv = 0i32;

        let interior = px + 8 <= self.width && py + 8 <= self.height;
        if interior && self.bit_depth == 8 {
            let ys = self.y_stride;
            let uvs = self.uv_stride;
            for r in 0..8 {
                let off = (py + r) * ys + px;
                let base = r * 8;
                if let Some(row) = self.y_plane.get(off..off + 8) {
                    for c in 0..8 {
                        let d = (row[c] as i32) - pred_y[base + c];
                        res_y[base + c] = d;
                        let da = d.abs();
                        sad_y += da;
                        if da > max_abs_y {
                            max_abs_y = da;
                        }
                    }
                }
            }
            for r in 0..4 {
                let off = (cpy + r) * uvs + cpx * 2;
                let base = r * 4;
                if let Some(row) = self.uv_plane.get(off..off + 8) {
                    for c in 0..4 {
                        let du = (row[c * 2] as i32) - pred_u[base + c];
                        let dv = (row[c * 2 + 1] as i32) - pred_v[base + c];
                        res_u[base + c] = du;
                        res_v[base + c] = dv;
                        let dau = du.abs();
                        let dav = dv.abs();
                        sad_uv += dau + dav;
                        if dau > max_abs_uv {
                            max_abs_uv = dau;
                        }
                        if dav > max_abs_uv {
                            max_abs_uv = dav;
                        }
                    }
                }
            }
        } else if interior && self.bit_depth == 10 {
            let ys = self.y_stride;
            let uvs = self.uv_stride;
            for r in 0..8 {
                let off = (py + r) * ys + px * 2;
                let base = r * 8;
                if let Some(row) = self.y_plane.get(off..off + 16) {
                    for c in 0..8 {
                        let s = (u16::from_le_bytes([row[c * 2], row[c * 2 + 1]]) >> 6) as i32;
                        let d = s - pred_y[base + c];
                        res_y[base + c] = d;
                        let da = d.abs();
                        sad_y += da;
                        if da > max_abs_y {
                            max_abs_y = da;
                        }
                    }
                }
            }
            for r in 0..4 {
                let off = (cpy + r) * uvs + cpx * 4;
                let base = r * 4;
                if let Some(row) = self.uv_plane.get(off..off + 16) {
                    for c in 0..4 {
                        let su = (u16::from_le_bytes([row[c * 4], row[c * 4 + 1]]) >> 6) as i32;
                        let sv = (u16::from_le_bytes([row[c * 4 + 2], row[c * 4 + 3]]) >> 6) as i32;
                        let du = su - pred_u[base + c];
                        let dv = sv - pred_v[base + c];
                        res_u[base + c] = du;
                        res_v[base + c] = dv;
                        let dau = du.abs();
                        let dav = dv.abs();
                        sad_uv += dau + dav;
                        if dau > max_abs_uv {
                            max_abs_uv = dau;
                        }
                        if dav > max_abs_uv {
                            max_abs_uv = dav;
                        }
                    }
                }
            }
        } else {
            for r in 0..8 {
                for c in 0..8 {
                    let src = read_luma_sample(
                        self.y_plane,
                        self.y_stride,
                        self.width,
                        self.height,
                        self.bit_depth,
                        py + r,
                        px + c,
                    );
                    let d = src - pred_y[r * 8 + c];
                    res_y[r * 8 + c] = d;
                    let da = d.abs();
                    sad_y += da;
                    if da > max_abs_y {
                        max_abs_y = da;
                    }
                }
            }
            for r in 0..4 {
                for c in 0..4 {
                    let su = read_chroma_sample(
                        self.uv_plane,
                        self.uv_stride,
                        self.width,
                        self.height,
                        self.bit_depth,
                        cpy + r,
                        cpx + c,
                        false,
                    );
                    let sv = read_chroma_sample(
                        self.uv_plane,
                        self.uv_stride,
                        self.width,
                        self.height,
                        self.bit_depth,
                        cpy + r,
                        cpx + c,
                        true,
                    );
                    let du = su - pred_u[r * 4 + c];
                    let dv = sv - pred_v[r * 4 + c];
                    res_u[r * 4 + c] = du;
                    res_v[r * 4 + c] = dv;
                    let dau = du.abs();
                    let dav = dv.abs();
                    sad_uv += dau + dav;
                    if dau > max_abs_uv {
                        max_abs_uv = dau;
                    }
                    if dav > max_abs_uv {
                        max_abs_uv = dav;
                    }
                }
            }
        }

        // 2. Fast Inter Skip Early-Exit (bypasses FDCT + Quant + IDCT completely!)
        let mut qy = [0i32; 64];
        let mut qu = [0i32; 16];
        let mut qv = [0i32; 16];
        let skip = if !self.is_keyframe
            && sad_y <= self.skip_thr_y
            && sad_uv <= self.skip_thr_uv
            && max_abs_y <= self.max_px_y
            && max_abs_uv <= self.max_px_uv
        {
            true
        } else {
            let mut cy = [0i32; 64];
            let mut cu = [0i32; 16];
            let mut cv = [0i32; 16];
            fdct_8x8(&res_y, &mut cy);
            fdct_4x4(&res_u, &mut cu);
            fdct_4x4(&res_v, &mut cv);

            let mut any_nz = false;
            let dc_b = self.dc_q_bias;
            let dc_i = self.dc_q_inv;
            let ac_b = self.ac_q_bias;
            let ac_i = self.ac_q_inv;

            let q0 = quantize_coeff_fast(cy[0], dc_b, dc_i);
            qy[0] = q0;
            if q0 != 0 {
                any_nz = true;
            }
            for i in 1..64 {
                let q = quantize_coeff_fast(cy[i], ac_b, ac_i);
                qy[i] = q;
                if q != 0 {
                    any_nz = true;
                }
            }

            let qu0 = quantize_coeff_fast(cu[0], dc_b, dc_i);
            let qv0 = quantize_coeff_fast(cv[0], dc_b, dc_i);
            qu[0] = qu0;
            qv[0] = qv0;
            if qu0 != 0 || qv0 != 0 {
                any_nz = true;
            }
            for i in 1..16 {
                let q_u = quantize_coeff_fast(cu[i], ac_b, ac_i);
                let q_v = quantize_coeff_fast(cv[i], ac_b, ac_i);
                qu[i] = q_u;
                qv[i] = q_v;
                if q_u != 0 || q_v != 0 {
                    any_nz = true;
                }
            }
            !any_nz
        };

        // 3. Emit block mode syntax
        let skip_ctx = ((if have_top { self.above_skip[bx8] as usize } else { 0 })
            + (if have_left { self.left_skip[by8_sb] as usize } else { 0 }))
        .min(2);
        ec.encode_bool(if skip { 1 } else { 0 }, SKIP_CDF[skip_ctx]);

        if self.is_keyframe {
            // y_mode = DC_PRED (0)
            ec.encode_symbol(0, &KF_Y_MODE_DC_CDF, 13);
            // uv_mode = UV_DC_PRED (0) (cfl_allowed = 1 for 8x8)
            ec.encode_symbol(0, &UV_MODE_CFL_DC_CDF, 14);
        } else {
            // is_inter = 1 (dav1d: b.intra = !read_bool(intra[0]) -> encode 1 for inter!)
            ec.encode_bool(1, INTRA_CDF_0);
            // single_ref = LAST_FRAME (0): p1=0, p3=0, p4=0
            let ref_ctx = if !have_top && !have_left { 1 } else { 2 };
            ec.encode_bool(0, SINGLE_REF_CDF[0][ref_ctx]);
            ec.encode_bool(0, SINGLE_REF_CDF[1][ref_ctx]);
            ec.encode_bool(0, SINGLE_REF_CDF[2][ref_ctx]);
            // inter_mode = GLOBALMV: newmv_mode=1 (not NEWMV), globalmv_mode=0 (GLOBALMV)
            let newmv_ctx = match (have_top, have_left) {
                (false, false) => 0,
                (true, true) => 5,
                _ => 3,
            };
            ec.encode_bool(1, NEWMV_MODE_CDF[newmv_ctx]);
            ec.encode_bool(0, GLOBALMV_MODE_CDF_0);
        }

        // 4. Emit coefficients if !skip, and update context arrays
        if skip {
            self.above_skip[bx8] = 1;
            self.left_skip[by8_sb] = 1;
            self.above_u_nz[bx8] = 0;
            self.left_u_nz[by8_sb] = 0;
            self.above_v_nz[bx8] = 0;
            self.left_v_nz[by8_sb] = 0;
            self.above_dc_sign_y[bx8] = 0;
            self.left_dc_sign_y[by8_sb] = 0;
            self.above_dc_sign_u[bx8] = 0;
            self.left_dc_sign_u[by8_sb] = 0;
            self.above_dc_sign_v[bx8] = 0;
            self.left_dc_sign_v[by8_sb] = 0;

            // Fast reconstruction path for skip blocks (no IDCT needed!)
            let wp = self.w_pad;
            if self.is_keyframe {
                let dc_y = clamp_i32(pred_y[0], 0, self.max_sample) as u16;
                let dc_u = clamp_i32(pred_u[0], 0, self.max_sample) as u16;
                let dc_v = clamp_i32(pred_v[0], 0, self.max_sample) as u16;
                for i in 0..8 {
                    self.above_recon_y[lpx + i] = dc_y;
                    self.left_recon_y[by8_sb * 8 + i] = dc_y;
                }
                for i in 0..4 {
                    self.above_recon_u[lcpx + i] = dc_u;
                    self.above_recon_v[lcpx + i] = dc_v;
                    self.left_recon_u[by8_sb * 4 + i] = dc_u;
                    self.left_recon_v[by8_sb * 4 + i] = dc_v;
                }
                if self.recon_y.is_some() {
                    for r in 0..8 {
                        let row_off = (py + r) * wp + px;
                        for c in 0..8 {
                            self.recon_y.write(row_off + c, dc_y);
                        }
                    }
                }
                if self.recon_uv.is_some() {
                    for r in 0..4 {
                        let row_off = (cpy + r) * wp + cpx * 2;
                        for c in 0..4 {
                            self.recon_uv.write(row_off + c * 2, dc_u);
                            self.recon_uv.write(row_off + c * 2 + 1, dc_v);
                        }
                    }
                }
            } else {
                // Inter skip: pred_* is already clamped reference values; intra borders unused
                if self.recon_y.is_some() {
                    for r in 0..8 {
                        let row_off = (py + r) * wp + px;
                        let base = r * 8;
                        for c in 0..8 {
                            self.recon_y.write(row_off + c, pred_y[base + c] as u16);
                        }
                    }
                }
                if self.recon_uv.is_some() {
                    for r in 0..4 {
                        let row_off = (cpy + r) * wp + cpx * 2;
                        let base = r * 4;
                        for c in 0..4 {
                            self.recon_uv.write(row_off + c * 2, pred_u[base + c] as u16);
                            self.recon_uv.write(row_off + c * 2 + 1, pred_v[base + c] as u16);
                        }
                    }
                }
            }
            return;
        }

        self.above_skip[bx8] = 0;
        self.left_skip[by8_sb] = 0;

        let dc_sign_y_ctx = Self::dc_sign_ctx(
            if have_top { self.above_dc_sign_y[bx8] } else { 0 },
            if have_left { self.left_dc_sign_y[by8_sb] } else { 0 },
        );
        let (_, dsy) = encode_tx_block(ec, &qy, false, self.is_keyframe, self.qcat, 0, dc_sign_y_ctx);
        self.above_dc_sign_y[bx8] = dsy;
        self.left_dc_sign_y[by8_sb] = dsy;

        let u_skip_ctx = (if have_top { self.above_u_nz[bx8] as usize } else { 0 })
            + (if have_left { self.left_u_nz[by8_sb] as usize } else { 0 });
        let dc_sign_u_ctx = Self::dc_sign_ctx(
            if have_top { self.above_dc_sign_u[bx8] } else { 0 },
            if have_left { self.left_dc_sign_u[by8_sb] } else { 0 },
        );
        let (u_nz, dsu) = encode_tx_block(ec, &qu, true, self.is_keyframe, self.qcat, u_skip_ctx, dc_sign_u_ctx);
        self.above_u_nz[bx8] = if u_nz { 1 } else { 0 };
        self.left_u_nz[by8_sb] = if u_nz { 1 } else { 0 };
        self.above_dc_sign_u[bx8] = dsu;
        self.left_dc_sign_u[by8_sb] = dsu;

        let v_skip_ctx = (if have_top { self.above_v_nz[bx8] as usize } else { 0 })
            + (if have_left { self.left_v_nz[by8_sb] as usize } else { 0 });
        let dc_sign_v_ctx = Self::dc_sign_ctx(
            if have_top { self.above_dc_sign_v[bx8] } else { 0 },
            if have_left { self.left_dc_sign_v[by8_sb] } else { 0 },
        );
        let (v_nz, dsv) = encode_tx_block(ec, &qv, true, self.is_keyframe, self.qcat, v_skip_ctx, dc_sign_v_ctx);
        self.above_v_nz[bx8] = if v_nz { 1 } else { 0 };
        self.left_v_nz[by8_sb] = if v_nz { 1 } else { 0 };
        self.above_dc_sign_v[bx8] = dsv;
        self.left_dc_sign_v[by8_sb] = dsv;

        // 5. Local Inverse Quantize + Inverse DCT + Reconstruction (zero drift!)
        let mut r_y = [0i32; 64];
        let mut r_u = [0i32; 16];
        let mut r_v = [0i32; 16];
        let mut dqy = [0i32; 64];
        dqy[0] = qy[0] * self.dc_q;
        for i in 1..64 {
            dqy[i] = qy[i] * self.ac_q;
        }
        idct_8x8(&dqy, &mut r_y);

        let mut dqu = [0i32; 16];
        let mut dqv = [0i32; 16];
        dqu[0] = qu[0] * self.dc_q;
        dqv[0] = qv[0] * self.dc_q;
        for i in 1..16 {
            dqu[i] = qu[i] * self.ac_q;
            dqv[i] = qv[i] * self.ac_q;
        }
        idct_4x4(&dqu, &mut r_u);
        idct_4x4(&dqv, &mut r_v);

        // Update intra borders (keyframes only) + optional full reconstructed frame buffer
        let max_s = self.max_sample;
        let wp = self.w_pad;
        let has_ry = self.recon_y.is_some();
        let has_ruv = self.recon_uv.is_some();
        if self.is_keyframe {
            for r in 0..8 {
                let row_off = (py + r) * wp + px;
                let base = r * 8;
                for c in 0..8 {
                    let val = clamp_i32(pred_y[base + c] + r_y[base + c], 0, max_s) as u16;
                    if r == 7 {
                        self.above_recon_y[lpx + c] = val;
                    }
                    if c == 7 {
                        self.left_recon_y[by8_sb * 8 + r] = val;
                    }
                    if has_ry {
                        self.recon_y.write(row_off + c, val);
                    }
                }
            }
            for r in 0..4 {
                let row_off = (cpy + r) * wp + cpx * 2;
                let base = r * 4;
                for c in 0..4 {
                    let vu = clamp_i32(pred_u[base + c] + r_u[base + c], 0, max_s) as u16;
                    let vv = clamp_i32(pred_v[base + c] + r_v[base + c], 0, max_s) as u16;
                    if r == 3 {
                        self.above_recon_u[lcpx + c] = vu;
                        self.above_recon_v[lcpx + c] = vv;
                    }
                    if c == 3 {
                        self.left_recon_u[by8_sb * 4 + r] = vu;
                        self.left_recon_v[by8_sb * 4 + r] = vv;
                    }
                    if has_ruv {
                        self.recon_uv.write(row_off + c * 2, vu);
                        self.recon_uv.write(row_off + c * 2 + 1, vv);
                    }
                }
            }
        } else {
            if has_ry {
                for r in 0..8 {
                    let row_off = (py + r) * wp + px;
                    let base = r * 8;
                    for c in 0..8 {
                        let val = clamp_i32(pred_y[base + c] + r_y[base + c], 0, max_s) as u16;
                        self.recon_y.write(row_off + c, val);
                    }
                }
            }
            if has_ruv {
                for r in 0..4 {
                    let row_off = (cpy + r) * wp + cpx * 2;
                    let base = r * 4;
                    for c in 0..4 {
                        let vu = clamp_i32(pred_u[base + c] + r_u[base + c], 0, max_s) as u16;
                        let vv = clamp_i32(pred_v[base + c] + r_v[base + c], 0, max_s) as u16;
                        self.recon_uv.write(row_off + c * 2, vu);
                        self.recon_uv.write(row_off + c * 2 + 1, vv);
                    }
                }
            }
        }
    }

    #[inline]
    fn dc_sign_ctx(above: i8, left: i8) -> usize {
        let sum = above + left;
        if sum == 0 {
            0
        } else if sum < 0 {
            1
        } else {
            2
        }
    }

    #[inline]
    fn subblock_mask_u64(local_bx: usize, local_by: usize, bw8: usize) -> u64 {
        match bw8 {
            8 => u64::MAX,
            4 => {
                let row = 0x0Fu64 << local_bx;
                (row | (row << 8) | (row << 16) | (row << 24)) << (local_by * 8)
            }
            2 => {
                let row = 0x03u64 << local_bx;
                (row | (row << 8)) << (local_by * 8)
            }
            _ => 1u64 << (local_by * 8 + local_bx),
        }
    }

    /// Pre-scan an inter 64x64 superblock and return a 64-bit mask where bit `by8 * 8 + bx8` is 1
    /// iff that 8x8 sub-block satisfies the exact inter fast-skip criteria (`sad` + `max_px`).
    /// Early-exits on the first pixel exceeding the threshold for speed.
    fn compute_sb_skip_mask(&self, sb_mi_x: usize, sb_mi_y: usize) -> u64 {
        let (Some(ref_y), Some(ref_uv)) = (self.ref_y, self.ref_uv) else {
            return 0;
        };
        let mut mask = 0u64;
        let wp = self.w_pad;
        let ys = self.y_stride;
        let uvs = self.uv_stride;
        let thr_y = self.skip_thr_y;
        let thr_uv = self.skip_thr_uv;
        let max_y = self.max_px_y;
        let max_uv = self.max_px_uv;

        for by8 in 0..8usize {
            let mi_y = sb_mi_y + by8 * 2;
            if mi_y + 2 > self.mi_rows {
                break;
            }
            let py = mi_y * 4;
            let cpy = py >> 1;
            for bx8 in 0..8usize {
                let mi_x = sb_mi_x + bx8 * 2;
                if mi_x + 2 > self.mi_cols {
                    break;
                }
                let px = mi_x * 4;
                let cpx = px >> 1;
                let interior = px + 8 <= self.width && py + 8 <= self.height;

                let mut sad_y = 0i32;
                let mut ok = true;
                if interior && self.bit_depth == 8 {
                    'y8: for r in 0..8 {
                        let soff = (py + r) * ys + px;
                        let roff = (py + r) * wp + px;
                        if let (Some(srow), Some(rrow)) = (
                            self.y_plane.get(soff..soff + 8),
                            ref_y.get(roff..roff + 8),
                        ) {
                            for c in 0..8 {
                                let da = ((srow[c] as i32) - (rrow[c] as i32)).abs();
                                if da > max_y {
                                    ok = false;
                                    break 'y8;
                                }
                                sad_y += da;
                            }
                            if sad_y > thr_y {
                                ok = false;
                                break 'y8;
                            }
                        }
                    }
                    if ok {
                        let mut sad_uv = 0i32;
                        'uv8: for r in 0..4 {
                            let soff = (cpy + r) * uvs + cpx * 2;
                            let roff = (cpy + r) * wp + cpx * 2;
                            if let (Some(srow), Some(rrow)) = (
                                self.uv_plane.get(soff..soff + 8),
                                ref_uv.get(roff..roff + 8),
                            ) {
                                for c in 0..8 {
                                    let da = ((srow[c] as i32) - (rrow[c] as i32)).abs();
                                    if da > max_uv {
                                        ok = false;
                                        break 'uv8;
                                    }
                                    sad_uv += da;
                                }
                                if sad_uv > thr_uv {
                                    ok = false;
                                    break 'uv8;
                                }
                            }
                        }
                    }
                } else if interior && self.bit_depth == 10 {
                    'y10: for r in 0..8 {
                        let soff = (py + r) * ys + px * 2;
                        let roff = (py + r) * wp + px;
                        if let (Some(srow), Some(rrow)) = (
                            self.y_plane.get(soff..soff + 16),
                            ref_y.get(roff..roff + 8),
                        ) {
                            for c in 0..8 {
                                let s = (u16::from_le_bytes([srow[c * 2], srow[c * 2 + 1]]) >> 6) as i32;
                                let da = (s - (rrow[c] as i32)).abs();
                                if da > max_y {
                                    ok = false;
                                    break 'y10;
                                }
                                sad_y += da;
                            }
                            if sad_y > thr_y {
                                ok = false;
                                break 'y10;
                            }
                        }
                    }
                    if ok {
                        let mut sad_uv = 0i32;
                        'uv10: for r in 0..4 {
                            let soff = (cpy + r) * uvs + cpx * 4;
                            let roff = (cpy + r) * wp + cpx * 2;
                            if let (Some(srow), Some(rrow)) = (
                                self.uv_plane.get(soff..soff + 16),
                                ref_uv.get(roff..roff + 8),
                            ) {
                                for c in 0..8 {
                                    let s = (u16::from_le_bytes([srow[c * 2], srow[c * 2 + 1]]) >> 6) as i32;
                                    let da = (s - (rrow[c] as i32)).abs();
                                    if da > max_uv {
                                        ok = false;
                                        break 'uv10;
                                    }
                                    sad_uv += da;
                                }
                                if sad_uv > thr_uv {
                                    ok = false;
                                    break 'uv10;
                                }
                            }
                        }
                    }
                } else {
                    'ye: for r in 0..8 {
                        let roff = (py + r) * wp + px;
                        for c in 0..8 {
                            let s = read_luma_sample(
                                self.y_plane, ys, self.width, self.height, self.bit_depth, py + r, px + c,
                            );
                            let rp = ref_y.get(roff + c).copied().unwrap_or(0) as i32;
                            let da = (s - rp).abs();
                            if da > max_y {
                                ok = false;
                                break 'ye;
                            }
                            sad_y += da;
                        }
                        if sad_y > thr_y {
                            ok = false;
                            break 'ye;
                        }
                    }
                    if ok {
                        let mut sad_uv = 0i32;
                        'uve: for r in 0..4 {
                            let roff = (cpy + r) * wp + cpx * 2;
                            for c in 0..4 {
                                let su = read_chroma_sample(
                                    self.uv_plane, uvs, self.width, self.height, self.bit_depth, cpy + r, cpx + c, false,
                                );
                                let sv = read_chroma_sample(
                                    self.uv_plane, uvs, self.width, self.height, self.bit_depth, cpy + r, cpx + c, true,
                                );
                                let ru = ref_uv.get(roff + c * 2).copied().unwrap_or(0) as i32;
                                let rv = ref_uv.get(roff + c * 2 + 1).copied().unwrap_or(0) as i32;
                                let dau = (su - ru).abs();
                                let dav = (sv - rv).abs();
                                if dau > max_uv || dav > max_uv {
                                    ok = false;
                                    break 'uve;
                                }
                                sad_uv += dau + dav;
                            }
                            if sad_uv > thr_uv {
                                ok = false;
                                break 'uve;
                            }
                        }
                    }
                }

                if ok {
                    mask |= 1u64 << (by8 * 8 + bx8);
                }
            }
        }
        mask
    }

    /// Emit a merged `bw8*8 x bw8*8` inter skip block (`16x16`, `32x32`, or `64x64`, `LAST_FRAME`, `GLOBALMV`).
    fn encode_inter_skip_block(&mut self, ec: &mut EcEnc<'_>, mi_x: usize, mi_y: usize, bw8: usize) {
        let bx8 = ((mi_x - self.tile_mi_x0) >> 1).min(MAX_B8_COLS - bw8);
        let by8_sb = ((mi_y - self.tile_mi_y0) >> 1) & 7;
        let have_top = mi_y > self.tile_mi_y0;
        let have_left = mi_x > self.tile_mi_x0;

        let skip_ctx = ((if have_top { self.above_skip[bx8] as usize } else { 0 })
            + (if have_left { self.left_skip[by8_sb] as usize } else { 0 }))
        .min(2);
        ec.encode_bool(1, SKIP_CDF[skip_ctx]);

        // is_inter = 1, single_ref = LAST_FRAME (0), inter_mode = GLOBALMV
        ec.encode_bool(1, INTRA_CDF_0);
        let ref_ctx = if !have_top && !have_left { 1 } else { 2 };
        ec.encode_bool(0, SINGLE_REF_CDF[0][ref_ctx]);
        ec.encode_bool(0, SINGLE_REF_CDF[1][ref_ctx]);
        ec.encode_bool(0, SINGLE_REF_CDF[2][ref_ctx]);
        let newmv_ctx = match (have_top, have_left) {
            (false, false) => 0,
            (true, true) => 5,
            _ => 3,
        };
        ec.encode_bool(1, NEWMV_MODE_CDF[newmv_ctx]);
        ec.encode_bool(0, GLOBALMV_MODE_CDF_0);

        for k in 0..bw8 {
            let ax = bx8 + k;
            let ly = by8_sb + k;
            self.above_part_w[ax] = bw8 as u8;
            self.above_skip[ax] = 1;
            self.above_u_nz[ax] = 0;
            self.above_v_nz[ax] = 0;
            self.above_dc_sign_y[ax] = 0;
            self.above_dc_sign_u[ax] = 0;
            self.above_dc_sign_v[ax] = 0;
            if ly < 8 {
                self.left_part_h[ly] = bw8 as u8;
                self.left_skip[ly] = 1;
                self.left_u_nz[ly] = 0;
                self.left_v_nz[ly] = 0;
                self.left_dc_sign_y[ly] = 0;
                self.left_dc_sign_u[ly] = 0;
                self.left_dc_sign_v[ly] = 0;
            }
        }

        // Copy reference pixels straight to recon_y / recon_uv (zero drift!)
        let px = mi_x * 4;
        let py = mi_y * 4;
        let cpx = px >> 1;
        let cpy = py >> 1;
        let w_px = bw8 * 8;
        let cw_px = bw8 * 4;
        let wp = self.w_pad;
        if self.recon_y.is_some() {
            if let Some(ref_y) = self.ref_y {
                for r in 0..w_px {
                    let row_off = (py + r) * wp + px;
                    if let Some(src_row) = ref_y.get(row_off..row_off + w_px) {
                        for c in 0..w_px {
                            self.recon_y.write(row_off + c, src_row[c]);
                        }
                    }
                }
            }
        }
        if self.recon_uv.is_some() {
            if let Some(ref_uv) = self.ref_uv {
                for r in 0..cw_px {
                    let row_off = (cpy + r) * wp + cpx * 2;
                    let n_vals = cw_px * 2;
                    if let Some(src_row) = ref_uv.get(row_off..row_off + n_vals) {
                        for c in 0..n_vals {
                            self.recon_uv.write(row_off + c, src_row[c]);
                        }
                    }
                }
            }
        }
    }

    /// Recursively partition `bl` (`0 = 64x64`, `1 = 32x32`, `2 = 16x16`, `3 = 8x8`), collapsing
    /// all-skip inter regions (`64x64`, `32x32`, `16x16`) into single `PARTITION_NONE` skip blocks.
    fn encode_sb_partition(
        &mut self,
        ec: &mut EcEnc<'_>,
        bl: usize,
        mi_x: usize,
        mi_y: usize,
        sb_skip_mask: u64,
    ) {
        if mi_x >= self.mi_cols || mi_y >= self.mi_rows {
            return;
        }
        // Half size in 4x4 MI units (also equals block width in 8x8 units!):
        // 64x64 -> 8, 32x32 -> 4, 16x16 -> 2, 8x8 -> 1
        let hsz = 8usize >> bl;
        let bw8 = hsz;
        let have_h = self.mi_cols > mi_x + hsz;
        let have_v = self.mi_rows > mi_y + hsz;

        if bl == 3 {
            // BL_8X8: always PARTITION_NONE (0), ctx = 0 (no block is smaller than 8x8)
            ec.encode_symbol(PARTITION_NONE, &PARTITION_CDF[3][0], 4);
            self.encode_8x8_block(ec, mi_x, mi_y);
            return;
        }

        let bx8 = ((mi_x - self.tile_mi_x0) >> 1).min(MAX_B8_COLS - 1);
        let by8_sb = ((mi_y - self.tile_mi_y0) >> 1) & 7;
        let have_top = mi_y > self.tile_mi_y0;
        let have_left = mi_x > self.tile_mi_x0;
        let above_bit = if have_top && (self.above_part_w[bx8] as usize) < bw8 { 1 } else { 0 };
        let left_bit = if have_left && (self.left_part_h[by8_sb] as usize) < bw8 { 1 } else { 0 };
        let ctx = (above_bit + (left_bit << 1)) & 3;
        let pc = &PARTITION_CDF[bl.min(3)][ctx];

        // Collapse interior all-skip inter blocks (64x64 / 32x32 / 16x16) to PARTITION_NONE
        if !self.is_keyframe && mi_x + (hsz << 1) <= self.mi_cols && mi_y + (hsz << 1) <= self.mi_rows {
            let req_mask = Self::subblock_mask_u64(bx8 & 7, by8_sb, bw8);
            if (sb_skip_mask & req_mask) == req_mask {
                ec.encode_symbol(PARTITION_NONE, pc, 10);
                self.encode_inter_skip_block(ec, mi_x, mi_y, bw8);
                return;
            }
        }

        if have_h && have_v {
            // Emit PARTITION_SPLIT (3) out of 10 symbols
            ec.encode_symbol(PARTITION_SPLIT, pc, 10);
            self.encode_sb_partition(ec, bl + 1, mi_x, mi_y, sb_skip_mask);
            self.encode_sb_partition(ec, bl + 1, mi_x + hsz, mi_y, sb_skip_mask);
            self.encode_sb_partition(ec, bl + 1, mi_x, mi_y + hsz, sb_skip_mask);
            self.encode_sb_partition(ec, bl + 1, mi_x + hsz, mi_y + hsz, sb_skip_mask);
        } else if have_h {
            // Bottom edge: split_or_horz -> emit 1 (SPLIT)
            ec.encode_bool(1, gather_top_partition_prob(pc));
            self.encode_sb_partition(ec, bl + 1, mi_x, mi_y, sb_skip_mask);
            self.encode_sb_partition(ec, bl + 1, mi_x + hsz, mi_y, sb_skip_mask);
        } else if have_v {
            // Right edge: split_or_vert -> emit 1 (SPLIT)
            ec.encode_bool(1, gather_left_partition_prob(pc));
            self.encode_sb_partition(ec, bl + 1, mi_x, mi_y, sb_skip_mask);
            self.encode_sb_partition(ec, bl + 1, mi_x, mi_y + hsz, sb_skip_mask);
        } else {
            // Bottom-right corner: PARTITION_SPLIT is inferred (0 bits!)
            self.encode_sb_partition(ec, bl + 1, mi_x, mi_y, sb_skip_mask);
        }
    }
}

// ============================================================================
// High-Level Frame Encoding (OBU_FRAME)
// ============================================================================

/// Encode a single tile `tile_idx` into `tile_out` with zero shared mutable state.
/// When `recon_y`/`recon_uv` are provided, only the tile's disjoint pixel rectangle is written.
fn encode_single_tile(
    tile_out: &mut [u8],
    layout: &TileLayout,
    tile_idx: u32,
    y_plane: &[u8],
    uv_plane: &[u8],
    y_stride: usize,
    uv_stride: usize,
    ref_y: Option<&[u16]>,
    ref_uv: Option<&[u16]>,
    recon_y: ReconPlane,
    recon_uv: ReconPlane,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
    is_keyframe: bool,
    skip_scale_q8: u32,
) -> usize {
    let num_tiles = layout.tile_cols * layout.tile_rows;
    if tile_idx >= num_tiles || tile_out.is_empty() {
        return 0;
    }
    let tr = tile_idx / layout.tile_cols;
    let tc = tile_idx % layout.tile_cols;
    let sb_y0 = tr * layout.tile_h_sb;
    let sb_y1 = ((tr + 1) * layout.tile_h_sb).min(layout.sb_rows);
    let sb_x0 = tc * layout.tile_w_sb;
    let sb_x1 = ((tc + 1) * layout.tile_w_sb).min(layout.sb_cols);

    let q = (q_idx.clamp(1, 255)) as u8;
    let qcat = ((q > 20) as usize) + ((q > 60) as usize) + ((q > 120) as usize);
    let dq_pair = if bit_depth == 10 {
        DQ_TBL_10BIT[q as usize]
    } else {
        DQ_TBL_8BIT[q as usize]
    };
    let dc_q = dq_pair[0] as i32;
    let ac_q = dq_pair[1] as i32;
    let (_, dc_q_bias, dc_q_inv) = precompute_q_inv(dc_q);
    let (ac_qs, ac_q_bias_base, ac_q_inv) = precompute_q_inv(ac_q);
    // At elevated base_q_idx (VBR/CBR constrained bitrate), progressively firm up the AC deadzone
    // so noise-driven +/-1 AC residuals quantize cleanly to zero while preserving DC color accuracy.
    let ac_q_bias = if !is_keyframe && q >= 192 {
        ac_qs >> 3
    } else if (!is_keyframe && q >= 128) || (is_keyframe && q >= 192) {
        ac_qs >> 2
    } else {
        ac_q_bias_base
    };

    let eff_scale = if skip_scale_q8 == 0 { 256u32 } else { skip_scale_q8 };
    let bd_shift = if bit_depth == 10 { 2u32 } else { 0u32 };
    // Balanced inter skip thresholds: 0.5 * dc_q * (skip_scale_q8 / 256) + per-pixel max diff guard.
    // At high q_idx (>= 128, VBR/CBR constrained bitrate), scale the SAD and per-pixel guards with dc_q
    // (staying matched to the ac_q quantization step) so static/low-energy inter blocks collapse
    // cleanly into 64x64/32x32/16x16 PARTITION_NONE skips instead of hitting an 8x8 partition floor.
    let high_q_boost_q8: u64 = if q >= 192 {
        448 + (((q as u64 - 192) * 704) / 63) // 1.75x at q=192 -> 4.5x at q=255
    } else if q >= 128 {
        256 + (((q as u64 - 128) * 192) / 64) // 1.0x at q=128 -> 1.75x at q=192
    } else {
        256
    };
    let skip_thr_y = (((dc_q as u64) * (eff_scale as u64) * high_q_boost_q8) >> 17) as i32;
    let skip_thr_uv = (skip_thr_y * 3) >> 3;
    let max_px_cap_y = if q >= 192 {
        (20 + (((q as i32 - 192) * 44) / 63)) << bd_shift // 20 -> 64 (8-bit), 80 -> 256 (10-bit)
    } else if q >= 128 {
        (8 + (((q as i32 - 128) * 12) / 64)) << bd_shift // 8 -> 20 (8-bit), 32 -> 80 (10-bit)
    } else {
        5 << bd_shift
    };
    let max_px_cap_uv = if q >= 192 {
        (10 + (((q as i32 - 192) * 22) / 63)) << bd_shift // 10 -> 32 (8-bit), 40 -> 128 (10-bit)
    } else if q >= 128 {
        (4 + (((q as i32 - 128) * 6) / 64)) << bd_shift // 4 -> 10 (8-bit), 16 -> 40 (10-bit)
    } else {
        3 << bd_shift
    };
    let max_px_y = ((((dc_q as u64) * (eff_scale as u64)) >> 12) as i32)
        .clamp(2 << bd_shift, max_px_cap_y);
    let max_px_uv = ((((dc_q as u64) * (eff_scale as u64)) >> 13) as i32)
        .clamp(1 << bd_shift, max_px_cap_uv);

    let w_pad = (layout.mi_cols * 4) as usize;

    let mut state = TileState {
        y_plane,
        uv_plane,
        y_stride,
        uv_stride,
        ref_y,
        ref_uv,
        recon_y,
        recon_uv,
        width: width as usize,
        height: height as usize,
        w_pad,
        bit_depth,
        max_sample: (1i32 << bit_depth) - 1,
        is_keyframe,
        qcat,
        dc_q,
        ac_q,
        dc_q_bias,
        dc_q_inv,
        ac_q_bias,
        ac_q_inv,
        skip_thr_y,
        skip_thr_uv,
        max_px_y,
        max_px_uv,
        mi_cols: layout.mi_cols as usize,
        mi_rows: layout.mi_rows as usize,
        tile_mi_x0: (sb_x0 * 16) as usize,
        tile_mi_y0: (sb_y0 * 16) as usize,
        above_part_w: [0; MAX_B8_COLS],
        above_skip: [0; MAX_B8_COLS],
        above_u_nz: [0; MAX_B8_COLS],
        above_v_nz: [0; MAX_B8_COLS],
        above_dc_sign_y: [0; MAX_B8_COLS],
        above_dc_sign_u: [0; MAX_B8_COLS],
        above_dc_sign_v: [0; MAX_B8_COLS],
        left_part_h: [0; 8],
        left_skip: [0; 8],
        left_u_nz: [0; 8],
        left_v_nz: [0; 8],
        left_dc_sign_y: [0; 8],
        left_dc_sign_u: [0; 8],
        left_dc_sign_v: [0; 8],
        above_recon_y: [0; MAX_WIDTH],
        above_recon_u: [0; MAX_WIDTH / 2],
        above_recon_v: [0; MAX_WIDTH / 2],
        left_recon_y: [0; 64],
        left_recon_u: [0; 32],
        left_recon_v: [0; 32],
    };

    let mut ec = EcEnc::new(tile_out);
    for sby in sb_y0..sb_y1 {
        // Reset left contexts at start of each SB row
        state.left_part_h = [0; 8];
        state.left_skip = [0; 8];
        state.left_u_nz = [0; 8];
        state.left_v_nz = [0; 8];
        state.left_dc_sign_y = [0; 8];
        state.left_dc_sign_u = [0; 8];
        state.left_dc_sign_v = [0; 8];
        for sbx in sb_x0..sb_x1 {
            let sb_mi_x = (sbx * 16) as usize;
            let sb_mi_y = (sby * 16) as usize;
            let sb_skip_mask = if state.is_keyframe {
                0
            } else {
                state.compute_sb_skip_mask(sb_mi_x, sb_mi_y)
            };
            state.encode_sb_partition(&mut ec, 0, sb_mi_x, sb_mi_y, sb_skip_mask);
        }
    }
    ec.finish()
}

/// Write TD + optional SeqHdr (if keyframe) + `OBU_FRAME` prefix (header + 4-byte LEB128 slot +
/// uncompressed frame header + tile_group header byte if multi-tile).
/// Returns `(total_hdr_len, frame_obu_off)` or `(0, 0)` on error.
pub fn write_av1_frame_hdr(
    out: &mut [u8],
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
    is_keyframe: bool,
    tile_cols_log2: u32,
    tile_rows_log2: u32,
) -> (usize, usize) {
    write_av1_frame_hdr_vui(
        out,
        width,
        height,
        bit_depth,
        q_idx,
        is_keyframe,
        tile_cols_log2,
        tile_rows_log2,
        0,
        0,
        0,
        0,
    )
}

pub fn write_av1_frame_hdr_vui(
    out: &mut [u8],
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
    is_keyframe: bool,
    tile_cols_log2: u32,
    tile_rows_log2: u32,
    full_range: u8,
    color_primaries: u8,
    transfer_characteristics: u8,
    matrix_coeffs: u8,
) -> (usize, usize) {
    if width == 0 || height == 0 || width > MAX_WIDTH as u32 || height > MAX_HEIGHT as u32 {
        return (0, 0);
    }
    let mut pos = write_av1_temporal_delimiter(out);
    if pos == 0 {
        return (0, 0);
    }
    if is_keyframe {
        let Some(after_td) = out.get_mut(pos..) else {
            return (0, 0);
        };
        let n_seq = write_av1_seq_header_vui(
            after_td,
            width,
            height,
            bit_depth,
            full_range,
            color_primaries,
            transfer_characteristics,
            matrix_coeffs,
        );
        if n_seq == 0 {
            return (0, 0);
        }
        pos += n_seq;
    }
    let frame_obu_off = pos;
    if frame_obu_off + 64 > out.len() {
        return (0, 0);
    }
    let layout = compute_tile_layout_with_log2(width, height, tile_cols_log2, tile_rows_log2);
    let num_tiles = layout.tile_cols * layout.tile_rows;
    let q = (q_idx.clamp(1, 255)) as u8;

    // Reserve 1 byte OBU_FRAME header + 4 bytes fixed LEB128 size
    out[pos] = (OBU_FRAME << 3) | 0x02;
    pos += 5;

    let hdr_len = write_uncompressed_header(&mut out[pos..], &layout, is_keyframe, q);
    if hdr_len == 0 {
        return (0, 0);
    }
    pos += hdr_len;

    if num_tiles > 1 {
        if pos >= out.len() {
            return (0, 0);
        }
        // tile_start_and_end_present_flag = 0 + 7 zero padding bits
        out[pos] = 0;
        pos += 1;
    }
    (pos, frame_obu_off)
}

fn encode_av1_frame_obu(
    out: &mut [u8],
    y_plane: &[u8],
    uv_plane: &[u8],
    y_stride: usize,
    uv_stride: usize,
    ref_y: Option<&[u16]>,
    ref_uv: Option<&[u16]>,
    recon_y: Option<&mut [u16]>,
    recon_uv: Option<&mut [u16]>,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
    is_keyframe: bool,
) -> usize {
    if width == 0 || height == 0 || width > MAX_WIDTH as u32 || height > MAX_HEIGHT as u32 {
        return 0;
    }
    if out.len() < 64 {
        return 0;
    }
    let q = (q_idx.clamp(1, 255)) as u8;
    let layout = compute_tile_layout(width, height);
    let num_tiles = layout.tile_cols * layout.tile_rows;
    let ry_plane = ReconPlane::from_opt_slice(recon_y);
    let ruv_plane = ReconPlane::from_opt_slice(recon_uv);

    // Reserve 1 byte OBU header + 4 bytes fixed LEB128 size
    out[0] = (OBU_FRAME << 3) | 0x02;
    let mut pos = 5usize;

    // Uncompressed frame header + byte_alignment
    let hdr_len = write_uncompressed_header(&mut out[pos..], &layout, is_keyframe, q);
    pos += hdr_len;

    // Tile group header if NumTiles > 1
    if num_tiles > 1 {
        if pos >= out.len() {
            return 0;
        }
        // tile_start_and_end_present_flag = 0 + 7 zero padding bits
        out[pos] = 0;
        pos += 1;
    }

    for tile_idx in 0..num_tiles {
        let is_last_tile = tile_idx + 1 == num_tiles;
        let size_field_pos = pos;
        if !is_last_tile {
            if pos + 4 >= out.len() {
                return 0;
            }
            pos += 4;
        }

        let Some(tile_slice) = out.get_mut(pos..) else {
            return 0;
        };
        let tile_bytes = encode_single_tile(
            tile_slice,
            &layout,
            tile_idx,
            y_plane,
            uv_plane,
            y_stride,
            uv_stride,
            ref_y,
            ref_uv,
            ry_plane,
            ruv_plane,
            width,
            height,
            bit_depth,
            q_idx,
            is_keyframe,
            256,
        );
        if tile_bytes == 0 {
            return 0;
        }

        if !is_last_tile {
            let tsz_m1 = (tile_bytes.saturating_sub(1)) as u32;
            if let Some(hdr_slot) = out.get_mut(size_field_pos..size_field_pos + 4) {
                hdr_slot.copy_from_slice(&tsz_m1.to_le_bytes());
            }
        }
        pos += tile_bytes;
    }

    let obu_payload_len = pos - 5;
    write_leb128_fixed4(&mut out[1..5], obu_payload_len);
    pos
}

/// Encode a complete AV1 Keyframe Access Unit: `OBU_TEMPORAL_DELIMITER` + `OBU_SEQUENCE_HEADER` + `OBU_FRAME`.
pub fn encode_av1_keyframe(
    out: &mut [u8],
    y_plane: &[u8],
    uv_plane: &[u8],
    y_stride: usize,
    uv_stride: usize,
    recon_y: Option<&mut [u16]>,
    recon_uv: Option<&mut [u16]>,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
) -> usize {
    let n_td = write_av1_temporal_delimiter(out);
    if n_td == 0 {
        return 0;
    }
    let Some(after_td) = out.get_mut(n_td..) else {
        return 0;
    };
    let n_seq = write_av1_seq_header(after_td, width, height, bit_depth);
    if n_seq == 0 {
        return 0;
    }
    let Some(after_seq) = out.get_mut(n_td + n_seq..) else {
        return 0;
    };
    let n_frm = encode_av1_frame_obu(
        after_seq,
        y_plane,
        uv_plane,
        y_stride,
        uv_stride,
        None,
        None,
        recon_y,
        recon_uv,
        width,
        height,
        bit_depth,
        q_idx,
        true,
    );
    if n_frm == 0 {
        return 0;
    }
    n_td + n_seq + n_frm
}

/// Encode a complete AV1 Inter Frame Access Unit: `OBU_TEMPORAL_DELIMITER` + `OBU_FRAME`.
pub fn encode_av1_inter_frame(
    out: &mut [u8],
    y_plane: &[u8],
    uv_plane: &[u8],
    y_stride: usize,
    uv_stride: usize,
    ref_y: &[u16],
    ref_uv: &[u16],
    recon_y: Option<&mut [u16]>,
    recon_uv: Option<&mut [u16]>,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
) -> usize {
    let n_td = write_av1_temporal_delimiter(out);
    if n_td == 0 {
        return 0;
    }
    let Some(after_td) = out.get_mut(n_td..) else {
        return 0;
    };
    let n_frm = encode_av1_frame_obu(
        after_td,
        y_plane,
        uv_plane,
        y_stride,
        uv_stride,
        Some(ref_y),
        Some(ref_uv),
        recon_y,
        recon_uv,
        width,
        height,
        bit_depth,
        q_idx,
        false,
    );
    if n_frm == 0 {
        return 0;
    }
    n_td + n_frm
}

// ============================================================================
// Extern "C" FFI Entry Points (ready to wire into gcl_nvenc.c)
// ============================================================================

/// Write AV1 `OBU_SEQUENCE_HEADER` (length-delimited) into `out[..cap]`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_write_seq_hdr_rs(
    out: *mut u8,
    cap: usize,
    width: u32,
    height: u32,
    bit_depth: u32,
) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    write_av1_seq_header(out_s, width, height, bit_depth)
}

/// Write an AV1 `OBU_SEQUENCE_HEADER` with optional explicit VUI color metadata.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_write_seq_hdr_vui_rs(
    out: *mut u8,
    cap: usize,
    width: u32,
    height: u32,
    bit_depth: u32,
    full_range: u8,
    color_primaries: u8,
    transfer_characteristics: u8,
    matrix_coeffs: u8,
) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    write_av1_seq_header_vui(
        out_s,
        width,
        height,
        bit_depth,
        full_range,
        color_primaries,
        transfer_characteristics,
        matrix_coeffs,
    )
}

/// Encode an AV1 Keyframe (`TD + SeqHdr + Frame OBU`) from NV12 (8-bit) or P010 (10-bit).
/// `recon_y` (size `w_pad * h_pad`) and `recon_uv` (size `w_pad * (h_pad / 2)`) may be null.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_encode_keyframe_rs(
    out: *mut u8,
    cap: usize,
    y_plane: *const u8,
    uv_plane: *const u8,
    y_stride: u32,
    uv_stride: u32,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
    recon_y: *mut u16,
    recon_uv: *mut u16,
) -> usize {
    if out.is_null() || y_plane.is_null() || uv_plane.is_null() || cap == 0 || width == 0 || height == 0 {
        return 0;
    }
    let ys = y_stride as usize;
    let uvs = uv_stride as usize;
    let h = height as usize;
    let ch = (h + 1) >> 1;
    let w_pad = (((width + 7) >> 3) * 8) as usize;
    let h_pad = (((height + 7) >> 3) * 8) as usize;

    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let y_s = unsafe { slice::from_raw_parts(y_plane, ys * h) };
    let uv_s = unsafe { slice::from_raw_parts(uv_plane, uvs * ch) };
    let ry = if recon_y.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(recon_y, w_pad * h_pad) })
    };
    let ruv = if recon_uv.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(recon_uv, w_pad * (h_pad >> 1)) })
    };

    encode_av1_keyframe(out_s, y_s, uv_s, ys, uvs, ry, ruv, width, height, bit_depth, q_idx)
}

/// Encode an AV1 Inter Frame (`TD + Frame OBU`) referencing `ref_y`/`ref_uv` (previous reconstructed frame).
/// `recon_y`/`recon_uv` may be null or may point to separate output buffers (do not alias `ref_y`/`ref_uv`).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_encode_inter_frame_rs(
    out: *mut u8,
    cap: usize,
    y_plane: *const u8,
    uv_plane: *const u8,
    y_stride: u32,
    uv_stride: u32,
    ref_y: *const u16,
    ref_uv: *const u16,
    recon_y: *mut u16,
    recon_uv: *mut u16,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
) -> usize {
    if out.is_null()
        || y_plane.is_null()
        || uv_plane.is_null()
        || ref_y.is_null()
        || ref_uv.is_null()
        || cap == 0
        || width == 0
        || height == 0
    {
        return 0;
    }
    let ys = y_stride as usize;
    let uvs = uv_stride as usize;
    let h = height as usize;
    let ch = (h + 1) >> 1;
    let w_pad = (((width + 7) >> 3) * 8) as usize;
    let h_pad = (((height + 7) >> 3) * 8) as usize;

    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let y_s = unsafe { slice::from_raw_parts(y_plane, ys * h) };
    let uv_s = unsafe { slice::from_raw_parts(uv_plane, uvs * ch) };
    let ref_y_s = unsafe { slice::from_raw_parts(ref_y, w_pad * h_pad) };
    let ref_uv_s = unsafe { slice::from_raw_parts(ref_uv, w_pad * (h_pad >> 1)) };
    let ry = if recon_y.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(recon_y, w_pad * h_pad) })
    };
    let ruv = if recon_uv.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(recon_uv, w_pad * (h_pad >> 1)) })
    };

    encode_av1_inter_frame(
        out_s, y_s, uv_s, ys, uvs, ref_y_s, ref_uv_s, ry, ruv, width, height, bit_depth, q_idx,
    )
}

/// Plan a uniform multi-tile AV1 layout (`tile_cols_log2`, `tile_rows_log2`) for parallel encoding.
/// Returns `num_tiles` (`tile_cols * tile_rows`), or `0` on invalid dimensions.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_plan_tiles_rs(
    width: u32,
    height: u32,
    max_threads: u32,
    out_tile_cols_log2: *mut u32,
    out_tile_rows_log2: *mut u32,
) -> u32 {
    let (tc_log2, tr_log2, num_tiles) = plan_av1_tiles(width, height, max_threads);
    if !out_tile_cols_log2.is_null() {
        unsafe { *out_tile_cols_log2 = tc_log2; }
    }
    if !out_tile_rows_log2.is_null() {
        unsafe { *out_tile_rows_log2 = tr_log2; }
    }
    num_tiles
}

/// Write TD + SeqHdr (if `is_keyframe != 0`) + `OBU_FRAME` header prefix up to the tile group payloads.
/// Stores the `OBU_FRAME` byte offset in `out_frame_obu_off` for `gcl_av1_assemble_frame_obu_rs`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_write_frame_hdr_rs(
    out: *mut u8,
    cap: usize,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
    is_keyframe: i32,
    tile_cols_log2: u32,
    tile_rows_log2: u32,
    out_frame_obu_off: *mut usize,
) -> usize {
    gcl_av1_write_frame_hdr_vui_rs(
        out,
        cap,
        width,
        height,
        bit_depth,
        q_idx,
        is_keyframe,
        tile_cols_log2,
        tile_rows_log2,
        0,
        0,
        0,
        0,
        out_frame_obu_off,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_write_frame_hdr_vui_rs(
    out: *mut u8,
    cap: usize,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
    is_keyframe: i32,
    tile_cols_log2: u32,
    tile_rows_log2: u32,
    full_range: u8,
    color_primaries: u8,
    transfer_characteristics: u8,
    matrix_coeffs: u8,
    out_frame_obu_off: *mut usize,
) -> usize {
    if out.is_null() || cap == 0 || width == 0 || height == 0 {
        return 0;
    }
    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let (hdr_len, frame_obu_off) = write_av1_frame_hdr_vui(
        out_s,
        width,
        height,
        bit_depth,
        q_idx,
        is_keyframe != 0,
        tile_cols_log2,
        tile_rows_log2,
        full_range,
        color_primaries,
        transfer_characteristics,
        matrix_coeffs,
    );
    if !out_frame_obu_off.is_null() {
        unsafe { *out_frame_obu_off = frame_obu_off; }
    }
    hdr_len
}

/// Thread-safe single-tile AV1 encoder. Encodes `tile_idx` into `out[..cap]` with zero shared mutable state.
/// Disjoint tile pixel coordinates are written to `recon_y`/`recon_uv` (if non-null).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_encode_tile_rs(
    out: *mut u8,
    cap: usize,
    tile_idx: u32,
    tile_cols_log2: u32,
    tile_rows_log2: u32,
    y_plane: *const u8,
    uv_plane: *const u8,
    y_stride: u32,
    uv_stride: u32,
    ref_y: *const u16,
    ref_uv: *const u16,
    recon_y: *mut u16,
    recon_uv: *mut u16,
    width: u32,
    height: u32,
    bit_depth: u32,
    q_idx: u32,
    is_keyframe: i32,
    skip_scale_q8: u32,
) -> usize {
    if out.is_null()
        || y_plane.is_null()
        || uv_plane.is_null()
        || cap == 0
        || width == 0
        || height == 0
        || width > MAX_WIDTH as u32
        || height > MAX_HEIGHT as u32
    {
        return 0;
    }
    let is_kf = is_keyframe != 0;
    if !is_kf && (ref_y.is_null() || ref_uv.is_null()) {
        return 0;
    }
    let ys = y_stride as usize;
    let uvs = uv_stride as usize;
    let h = height as usize;
    let ch = (h + 1) >> 1;
    let w_pad = (((width + 7) >> 3) * 8) as usize;
    let h_pad = (((height + 7) >> 3) * 8) as usize;

    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let y_s = unsafe { slice::from_raw_parts(y_plane, ys * h) };
    let uv_s = unsafe { slice::from_raw_parts(uv_plane, uvs * ch) };
    let ref_y_s = if is_kf || ref_y.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts(ref_y, w_pad * h_pad) })
    };
    let ref_uv_s = if is_kf || ref_uv.is_null() {
        None
    } else {
        Some(unsafe { slice::from_raw_parts(ref_uv, w_pad * (h_pad >> 1)) })
    };
    let ry_plane = ReconPlane::from_raw(recon_y, w_pad * h_pad);
    let ruv_plane = ReconPlane::from_raw(recon_uv, w_pad * (h_pad >> 1));

    let layout = compute_tile_layout_with_log2(width, height, tile_cols_log2, tile_rows_log2);
    encode_single_tile(
        out_s,
        &layout,
        tile_idx,
        y_s,
        uv_s,
        ys,
        uvs,
        ref_y_s,
        ref_uv_s,
        ry_plane,
        ruv_plane,
        width,
        height,
        bit_depth,
        q_idx,
        is_kf,
        skip_scale_q8,
    )
}

/// Assemble `out[0..hdr_len]` (produced by `gcl_av1_write_frame_hdr_rs`) with `num_tiles` tile
/// payloads (`tile_size_minus_1` LE32 headers + payloads) and patch the 4-byte LEB128 `OBU_FRAME` size.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_assemble_frame_obu_rs(
    out: *mut u8,
    cap: usize,
    hdr_len: usize,
    frame_obu_off: usize,
    tile_bufs: *const *const u8,
    tile_lens: *const usize,
    num_tiles: u32,
) -> usize {
    if out.is_null()
        || tile_bufs.is_null()
        || tile_lens.is_null()
        || num_tiles == 0
        || hdr_len < frame_obu_off + 5
        || hdr_len > cap
    {
        return 0;
    }
    let out_s = unsafe { slice::from_raw_parts_mut(out, cap) };
    let bufs = unsafe { slice::from_raw_parts(tile_bufs, num_tiles as usize) };
    let lens = unsafe { slice::from_raw_parts(tile_lens, num_tiles as usize) };

    let mut pos = hdr_len;
    let n = num_tiles as usize;
    for i in 0..n {
        let tlen = lens[i];
        let tptr = bufs[i];
        if tlen == 0 || tptr.is_null() {
            return 0;
        }
        let is_last = i + 1 == n;
        let need = tlen + if is_last { 0 } else { 4 };
        if pos + need > cap {
            return 0;
        }
        if !is_last {
            let tsz_m1 = (tlen.saturating_sub(1)) as u32;
            out_s[pos..pos + 4].copy_from_slice(&tsz_m1.to_le_bytes());
            pos += 4;
        }
        let tsrc = unsafe { slice::from_raw_parts(tptr, tlen) };
        out_s[pos..pos + tlen].copy_from_slice(tsrc);
        pos += tlen;
    }

    let obu_payload_len = pos - (frame_obu_off + 5);
    write_leb128_fixed4(&mut out_s[frame_obu_off + 1..frame_obu_off + 5], obu_payload_len);
    pos
}

/// AV1 NVENC capability query (Main Profile 8-bit & 10-bit up to 8192x8192).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_query_caps_rs(cap_id: u32) -> i32 {
    match cap_id {
        0 => 0,          // NV_ENC_CAPS_NUM_MAX_BFRAMES (IPPP low-delay)
        1 => 0x07,       // NV_ENC_CAPS_SUPPORTED_RATECONTROL_MODES (CONSTQP | VBR | CBR)
        5 | 6 | 7 | 8 | 19 | 20 | 21 | 22 | 24 | 26 | 27 | 28 | 30 | 37 | 38 | 39 | 41 | 47 | 49 | 56 => 1,
        13 => 17,        // NV_ENC_CAPS_LEVEL_MAX (AV1 Level 6.1 for 8K)
        14 => 0,         // NV_ENC_CAPS_LEVEL_MIN (AV1 Level 2.0)
        16 | 17 => 8192, // NV_ENC_CAPS_WIDTH_MAX / HEIGHT_MAX
        31 => 262_144,   // NV_ENC_CAPS_MB_NUM_MAX
        32 => 16_000_000,// NV_ENC_CAPS_MB_PER_SEC_MAX
        45 | 46 => 64,   // NV_ENC_CAPS_WIDTH_MIN / HEIGHT_MIN
        _ => 0,
    }
}

// ============================================================================
// Pure `no_std` VBR/CBR Rate Control (`base_q_idx` Dynamic Convergence)
// ============================================================================

pub const AV1_RC_CONSTQP: u32 = 0;
pub const AV1_RC_VBR: u32 = 1;
pub const AV1_RC_CBR: u32 = 2;

const AV1_RC_MIN_Q_DEFAULT: u32 = 24;
const AV1_RC_MAX_Q_DEFAULT: u32 = 255;

/// Integer `log2(val)` in Q8 fixed-point (`256 = 1.0`), monotonic and `no_std`.
#[inline]
fn log2_u64_q8(val: u64) -> i32 {
    if val == 0 {
        return 0;
    }
    let msb = 63 - val.leading_zeros();
    let frac = if msb >= 8 {
        ((val >> (msb - 8)) & 0xFF) as i32
    } else {
        ((val << (8 - msb)) & 0xFF) as i32
    };
    ((msb as i32) << 8) + frac
}

/// Map `(width, height, fps_num/fps_den, target_kbps)` via bits-per-pixel (`bpp`) to a realistic
/// initial AV1 `base_q_idx` in `[24, 240]`.
/// - 4K24 @ 4,000 kbps -> `q_idx ~ 168` (within `140..=170`)
/// - 4K24 @ 6,000 kbps -> `q_idx ~ 147` (within `125..=155`)
/// - 4K24 @ 12,000 kbps -> `q_idx ~ 111`
pub fn av1_initial_q_idx(
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
    target_kbps: u32,
) -> u32 {
    if width == 0 || height == 0 || target_kbps == 0 {
        return 128;
    }
    let fn_u = if fps_num == 0 { 30u128 } else { fps_num as u128 };
    let fd_u = if fps_den == 0 { 1u128 } else { fps_den as u128 };
    let pps = (width as u128) * (height as u128) * fn_u;
    if pps == 0 {
        return 128;
    }
    let bps = (target_kbps as u128) * 1000u128 * fd_u;
    // bpp_q16 = (bps << 16) / pps; at 4K24 @ 4M bps, bpp_q16 = 1317, log2_u64_q8(1317) = 2633.
    let bpp_q16 = ((bps << 16) / pps).max(1) as u64;
    let l2_q8 = log2_u64_q8(bpp_q16);
    // Wave 52: start 4K24@4M at 170 (in 140..=170) and 4K24@6M at 153 (in 125..=155)
    // to tighten initial keyframe quota and accelerate VBR convergence.
    let q = 170 - (((l2_q8 - 2633) * 30) / 256);
    q.clamp(AV1_RC_MIN_Q_DEFAULT as i32, AV1_RC_MAX_Q_DEFAULT as i32) as u32
}

/// Running-average + VBV-aware `base_q_idx` rate controller for AV1 (pure `no_std`, zero alloc).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Av1RateControl {
    pub rc_mode: u32,
    pub target_kbps: u32,
    pub max_kbps: u32,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub const_q_idx: u32,
    pub min_q_idx: u32,
    pub max_q_idx: u32,
    pub cur_q_idx: i32,
    pub target_frame_bits: u64,
    pub vbv_size_bits: u64,
    pub vbv_level_bits: i64,
    pub total_bits: u64,
    pub total_frames: u64,
}

impl Av1RateControl {
    /// Initialize a new AV1 rate controller.
    /// When `rc_mode == AV1_RC_CONSTQP (0)` or `target_kbps == 0`, `const_q_idx` is preserved verbatim.
    pub fn new(
        rc_mode: u32,
        target_kbps: u32,
        max_kbps: u32,
        width: u32,
        height: u32,
        fps_num: u32,
        fps_den: u32,
        const_q_idx: u32,
    ) -> Self {
        let fn_u = if fps_num == 0 { 30 } else { fps_num };
        let fd_u = if fps_den == 0 { 1 } else { fps_den };
        let eff_const_q = const_q_idx.clamp(1, 255);
        let init_q = if rc_mode == AV1_RC_CONSTQP || target_kbps == 0 {
            eff_const_q as i32
        } else {
            av1_initial_q_idx(width, height, fn_u, fd_u, target_kbps) as i32
        };
        let target_frame_bits = if target_kbps == 0 {
            0
        } else {
            (((target_kbps as u64) * 1000 * (fd_u as u64)) / (fn_u as u64)).max(1)
        };
        let vbv_secs: u64 = if rc_mode == AV1_RC_CBR { 1 } else { 2 };
        let vbv_size_bits = (target_kbps as u64).saturating_mul(1000).saturating_mul(vbv_secs).max(target_frame_bits.saturating_mul(4));
        Self {
            rc_mode,
            target_kbps,
            max_kbps: if max_kbps == 0 { target_kbps } else { max_kbps },
            width,
            height,
            fps_num: fn_u,
            fps_den: fd_u,
            const_q_idx: eff_const_q,
            min_q_idx: AV1_RC_MIN_Q_DEFAULT,
            max_q_idx: AV1_RC_MAX_Q_DEFAULT,
            cur_q_idx: init_q,
            target_frame_bits,
            vbv_size_bits,
            vbv_level_bits: (vbv_size_bits / 2) as i64,
            total_bits: 0,
            total_frames: 0,
        }
    }

    /// Return the `base_q_idx` to encode the next frame with.
    /// ConstQP (`rc_mode == 0`) returns `const_q_idx` untouched; VBR/CBR gives keyframes a modest
    /// quality boost (-4) when on/under budget, and restrains keyframe Q when running over budget.
    pub fn next_frame_q_idx(&self, is_keyframe: bool) -> u32 {
        if self.rc_mode == AV1_RC_CONSTQP || self.target_kbps == 0 {
            return self.const_q_idx.clamp(1, 255);
        }
        let lo = self.min_q_idx.clamp(1, 255) as i32;
        let hi = self.max_q_idx.clamp(lo as u32, 255) as i32;
        let q = if is_keyframe {
            if self.total_frames > 0 && self.target_frame_bits > 0 {
                let target_total = self.target_frame_bits.saturating_mul(self.total_frames);
                if self.total_bits.saturating_mul(100) > target_total.saturating_mul(110) {
                    self.cur_q_idx + 4
                } else if self.total_bits > target_total {
                    self.cur_q_idx
                } else {
                    self.cur_q_idx - 4
                }
            } else {
                self.cur_q_idx - 4
            }
        } else {
            self.cur_q_idx
        };
        q.clamp(lo, hi) as u32
    }

    /// Commit an encoded frame's bit count and smoothly update `cur_q_idx` using instantaneous,
    /// cumulative running-average, and VBV fullness feedback. Returns the updated `cur_q_idx`.
    pub fn update_frame(&mut self, actual_bits: u64, is_keyframe: bool) -> u32 {
        if self.rc_mode == AV1_RC_CONSTQP || self.target_kbps == 0 || self.target_frame_bits == 0 {
            return self.const_q_idx.clamp(1, 255);
        }
        self.total_bits = self.total_bits.saturating_add(actual_bits);
        self.total_frames = self.total_frames.saturating_add(1);

        let vbv_max = (self.vbv_size_bits.saturating_mul(2)) as i64;
        self.vbv_level_bits = (self.vbv_level_bits
            .saturating_add(actual_bits as i64)
            .saturating_sub(self.target_frame_bits as i64))
        .clamp(0, vbv_max);

        let frame_budget = if is_keyframe {
            self.target_frame_bits.saturating_mul(3)
        } else {
            self.target_frame_bits
        }
        .max(1);
        let inst_ratio_q8 = ((actual_bits.saturating_mul(256)) / frame_budget).min(1536) as i32;
        let inst_err_q8 = inst_ratio_q8 - 256;

        let target_total_bits = self.target_frame_bits.saturating_mul(self.total_frames).max(1);
        let cum_ratio_q8 = ((self.total_bits.saturating_mul(256)) / target_total_bits).min(1536) as i32;
        let cum_err_q8 = cum_ratio_q8 - 256;

        let half_vbv = (self.vbv_size_bits / 2).max(1) as i64;
        let vbv_err_q8 = (((self.vbv_level_bits - half_vbv).saturating_mul(256)) / half_vbv)
            .clamp(-256, 512) as i32;

        let err_q8 = if self.rc_mode == AV1_RC_CBR {
            (inst_err_q8 * 4 + cum_err_q8 * 5 + vbv_err_q8 * 5) / 14
        } else {
            (inst_err_q8 * 4 + cum_err_q8 * 7 + vbv_err_q8 * 3) / 14
        };

        let mut delta_q = if err_q8.abs() <= 10 {
            0
        } else {
            let max_step = if err_q8.abs() >= 192 { 28 } else { 14 };
            let mut step = err_q8 / 14;
            if step == 0 {
                step = if err_q8 > 0 { 1 } else { -1 };
            }
            step.clamp(-max_step, max_step)
        };
        if is_keyframe && delta_q > 24 {
            delta_q = 24;
        }

        let lo = self.min_q_idx.clamp(1, 255) as i32;
        let hi = self.max_q_idx.clamp(lo as u32, 255) as i32;
        self.cur_q_idx = (self.cur_q_idx + delta_q).clamp(lo, hi);
        self.cur_q_idx as u32
    }

    /// Running average bitrate in kbps across all committed frames so far.
    pub fn avg_kbps(&self) -> u32 {
        if self.total_frames == 0 || self.fps_den == 0 {
            return 0;
        }
        let num = (self.total_bits as u128) * (self.fps_num as u128);
        let den = (self.total_frames as u128) * (self.fps_den as u128) * 1000u128;
        if den == 0 { 0 } else { (num / den) as u32 }
    }
}

/// Initialize `Av1RateControl` over C FFI. Returns `1` on success, `0` on null pointer.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_rc_init_rs(
    rc: *mut Av1RateControl,
    rc_mode: u32,
    target_kbps: u32,
    max_kbps: u32,
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
    const_q_idx: u32,
) -> i32 {
    if rc.is_null() {
        return 0;
    }
    unsafe {
        *rc = Av1RateControl::new(
            rc_mode,
            target_kbps,
            max_kbps,
            width,
            height,
            fps_num,
            fps_den,
            const_q_idx,
        );
    }
    1
}

/// Query `base_q_idx` for the next AV1 frame over C FFI.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_rc_next_q_idx_rs(rc: *const Av1RateControl, is_keyframe: i32) -> u32 {
    if rc.is_null() {
        return 128;
    }
    unsafe { (*rc).next_frame_q_idx(is_keyframe != 0) }
}

/// Commit encoded frame bits and return updated `cur_q_idx` over C FFI.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_av1_rc_update_rs(
    rc: *mut Av1RateControl,
    actual_bits: u64,
    is_keyframe: i32,
) -> u32 {
    if rc.is_null() {
        return 128;
    }
    unsafe { (*rc).update_frame(actual_bits, is_keyframe != 0) }
}

// ============================================================================
// Unit Tests & IVF Container Helper
// ============================================================================

#[cfg(test)]
pub fn write_ivf_header(out: &mut [u8], width: u16, height: u16, fps_num: u32, fps_den: u32, num_frames: u32) -> usize {
    if out.len() < 32 {
        return 0;
    }
    out[0..4].copy_from_slice(b"DKIF");
    out[4..6].copy_from_slice(&0u16.to_le_bytes()); // version
    out[6..8].copy_from_slice(&32u16.to_le_bytes()); // header size
    out[8..12].copy_from_slice(b"AV01");
    out[12..14].copy_from_slice(&width.to_le_bytes());
    out[14..16].copy_from_slice(&height.to_le_bytes());
    out[16..20].copy_from_slice(&fps_num.to_le_bytes());
    out[20..24].copy_from_slice(&fps_den.to_le_bytes());
    out[24..28].copy_from_slice(&num_frames.to_le_bytes());
    out[28..32].copy_from_slice(&0u32.to_le_bytes());
    32
}

#[cfg(test)]
pub fn write_ivf_frame_header(out: &mut [u8], frame_size: u32, pts: u64) -> usize {
    if out.len() < 12 {
        return 0;
    }
    out[0..4].copy_from_slice(&frame_size.to_le_bytes());
    out[4..12].copy_from_slice(&pts.to_le_bytes());
    12
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn av1_vui_default_unspecified_and_explicit_bt709() {
        let mut def = [0u8; 64];
        let mut unspec = [0u8; 64];
        let mut bt709 = [0u8; 64];
        let n_def = write_av1_seq_header(&mut def, 3840, 2160, 8);
        let n_unspec = write_av1_seq_header_vui(&mut unspec, 3840, 2160, 8, 0, 2, 2, 2);
        let n_bt709 = write_av1_seq_header_vui(&mut bt709, 3840, 2160, 8, 0, 1, 1, 1);
        assert_eq!(&def[..n_def], &unspec[..n_unspec]);
        assert_eq!(n_bt709, n_def + 3);
    }

    #[test]
    fn seq_hdr_8bit_and_10bit_valid_obu() {
        let mut b8 = [0u8; 64];
        let n8 = write_av1_seq_header(&mut b8, 1920, 1080, 8);
        assert!(n8 >= 10 && n8 <= 32);
        assert_eq!(b8[0], 0x0A); // OBU_SEQUENCE_HEADER + has_size

        let mut b10 = [0u8; 64];
        let n10 = write_av1_seq_header(&mut b10, 3840, 2160, 10);
        assert!(n10 >= 10 && n10 <= 32);
        assert_eq!(b10[0], 0x0A);
        assert_ne!(&b8[..n8.min(n10)], &b10[..n8.min(n10)]);
    }

    #[test]
    fn dct_4x4_and_8x8_roundtrip_accuracy() {
        let mut res4 = [0i32; 16];
        for r in 0..4 {
            for c in 0..4 {
                res4[r * 4 + c] = ((r * 25 + c * 17) as i32) - 60;
            }
        }
        let mut c4 = [0i32; 16];
        let mut rec4 = [0i32; 16];
        fdct_4x4(&res4, &mut c4);
        idct_4x4(&c4, &mut rec4);
        for i in 0..16 {
            assert!((res4[i] - rec4[i]).abs() <= 2, "4x4 mismatch at {i}: {} vs {}", res4[i], rec4[i]);
        }

        let mut res8 = [0i32; 64];
        for r in 0..8 {
            for c in 0..8 {
                res8[r * 8 + c] = ((r * 13 + c * 19) as i32) - 90;
            }
        }
        let mut c8 = [0i32; 64];
        let mut rec8 = [0i32; 64];
        fdct_8x8(&res8, &mut c8);
        idct_8x8(&c8, &mut rec8);
        for i in 0..64 {
            assert!((res8[i] - rec8[i]).abs() <= 2, "8x8 mismatch at {i}: {} vs {}", res8[i], rec8[i]);
        }
    }

    #[test]
    fn encode_small_keyframe_and_inter_frame() {
        let w = 64u32;
        let h = 64u32;
        let mut y0 = [0u8; 64 * 64];
        let uv0 = [128u8; 64 * 32];
        for r in 0..64 {
            for c in 0..64 {
                y0[r * 64 + c] = ((r * 3 + c * 2) & 0xFF) as u8;
            }
        }
        let mut recon_y0 = [0u16; 64 * 64];
        let mut recon_uv0 = [0u16; 64 * 32];
        let mut out_k = [0u8; 65536];
        let nk = encode_av1_keyframe(
            &mut out_k, &y0, &uv0, 64, 64,
            Some(&mut recon_y0), Some(&mut recon_uv0),
            w, h, 8, 40,
        );
        assert!(nk > 32);
        assert_eq!(&out_k[0..2], &[0x12, 0x00]); // TD

        // Slightly shifted inter frame
        let mut y1 = y0;
        for r in 0..64 {
            for c in 0..64 {
                y1[r * 64 + c] = y0[r * 64 + c].saturating_add(4);
            }
        }
        let mut recon_y1 = [0u16; 64 * 64];
        let mut recon_uv1 = [0u16; 64 * 32];
        let mut out_p = [0u8; 65536];
        let np = encode_av1_inter_frame(
            &mut out_p, &y1, &uv0, 64, 64,
            &recon_y0, &recon_uv0,
            Some(&mut recon_y1), Some(&mut recon_uv1),
            w, h, 8, 40,
        );
        assert!(np > 16);
        assert_eq!(&out_p[0..2], &[0x12, 0x00]);

        extern crate std;
        let ffmpeg_path = std::path::Path::new(r"C:\Temp\cx49\ffmpeg-n8.1-latest-win64-lgpl-shared-8.1\bin\ffmpeg.exe");
        if ffmpeg_path.exists() {
            let mut ivf = std::vec::Vec::new();
            let mut hdr32 = [0u8; 32];
            write_ivf_header(&mut hdr32, w as u16, h as u16, 24, 1, 3);
            ivf.extend_from_slice(&hdr32);
            let mut fhdr = [0u8; 12];
            write_ivf_frame_header(&mut fhdr, nk as u32, 0);
            ivf.extend_from_slice(&fhdr);
            ivf.extend_from_slice(&out_k[..nk]);
            write_ivf_frame_header(&mut fhdr, np as u32, 1);
            ivf.extend_from_slice(&fhdr);
            ivf.extend_from_slice(&out_p[..np]);
            // Frame 2: identical to recon_y1 -> triggers 64x64 PARTITION_NONE inter skip!
            let mut out_p2 = [0u8; 65536];
            let np2 = encode_av1_inter_frame(
                &mut out_p2, &y1, &uv0, 64, 64,
                &recon_y1, &recon_uv1,
                None, None,
                w, h, 8, 150,
            );
            assert!(np2 > 10);
            write_ivf_frame_header(&mut fhdr, np2 as u32, 2);
            ivf.extend_from_slice(&fhdr);
            ivf.extend_from_slice(&out_p2[..np2]);
            let p = std::env::temp_dir().join("gcl_av1_64x64_test.ivf");
            std::fs::write(&p, &ivf).unwrap();
            let st = std::process::Command::new(ffmpeg_path)
                .args(["-v", "error", "-i"]).arg(&p).args(["-f", "null", "-"])
                .output().unwrap();
            let _ = std::fs::remove_file(&p);
            assert!(st.status.success() && st.stderr.is_empty(), "64x64 decode failed (nk={nk}, np={np}, np2={np2}): {}", std::string::String::from_utf8_lossy(&st.stderr));

            // Also test 128x128 1-tile KF + Inter (2x2 SBs, triggers 64x64 PARTITION_NONE with neighbors!)
            {
                let w2 = 128u32;
                let h2 = 128u32;
                let mut y2 = std::vec![0u8; 128 * 128];
                let uv2 = std::vec![128u8; 128 * 64];
                for r in 0..128 {
                    for c in 0..128 {
                        y2[r * 128 + c] = ((r * 2 + c * 3) & 0xFF) as u8;
                    }
                }
                let mut ry2 = std::vec![0u16; 128 * 128];
                let mut ruv2 = std::vec![0u16; 128 * 64];
                let mut ok2 = std::vec![0u8; 131072];
                let nk2 = encode_av1_keyframe(&mut ok2, &y2, &uv2, 128, 128, Some(&mut ry2), Some(&mut ruv2), w2, h2, 8, 40);
                let mut op2 = std::vec![0u8; 131072];
                let np2_128 = encode_av1_inter_frame(&mut op2, &y2, &uv2, 128, 128, &ry2, &ruv2, None, None, w2, h2, 8, 150);

                // KF-only
                let mut ivf_k = std::vec::Vec::new();
                write_ivf_header(&mut hdr32, w2 as u16, h2 as u16, 24, 1, 1);
                ivf_k.extend_from_slice(&hdr32);
                write_ivf_frame_header(&mut fhdr, nk2 as u32, 0);
                ivf_k.extend_from_slice(&fhdr);
                ivf_k.extend_from_slice(&ok2[..nk2]);
                let pk = std::env::temp_dir().join("gcl_av1_128_kf.ivf");
                std::fs::write(&pk, &ivf_k).unwrap();
                let stk = std::process::Command::new(ffmpeg_path)
                    .args(["-v", "error", "-i"]).arg(&pk).args(["-f", "null", "-"])
                    .output().unwrap();
                let _ = std::fs::remove_file(&pk);
                assert!(stk.status.success() && stk.stderr.is_empty(), "128x128 1-tile KF(q=40) failed: {}", std::string::String::from_utf8_lossy(&stk.stderr));

                // KF + Inter
                let mut ivf_p = std::vec::Vec::new();
                write_ivf_header(&mut hdr32, w2 as u16, h2 as u16, 24, 1, 2);
                ivf_p.extend_from_slice(&hdr32);
                write_ivf_frame_header(&mut fhdr, nk2 as u32, 0);
                ivf_p.extend_from_slice(&fhdr);
                ivf_p.extend_from_slice(&ok2[..nk2]);
                write_ivf_frame_header(&mut fhdr, np2_128 as u32, 1);
                ivf_p.extend_from_slice(&fhdr);
                ivf_p.extend_from_slice(&op2[..np2_128]);
                let pp = std::env::temp_dir().join("gcl_av1_128_p.ivf");
                std::fs::write(&pp, &ivf_p).unwrap();
                let stp = std::process::Command::new(ffmpeg_path)
                    .args(["-v", "error", "-i"]).arg(&pp).args(["-f", "null", "-"])
                    .output().unwrap();
                let _ = std::fs::remove_file(&pp);
                assert!(stp.status.success() && stp.stderr.is_empty(), "128x128 1-tile KF+Inter failed (np2={np2_128}): {}", std::string::String::from_utf8_lossy(&stp.stderr));
            }
        }
    }

    #[test]
    fn plan_tiles_various_resolutions() {
        let (tc64, tr64, n64) = plan_av1_tiles(64, 64, 32);
        assert_eq!((tc64, tr64, n64), (0, 0, 1));

        let (tc4k, tr4k, n4k) = plan_av1_tiles(3840, 2160, 32);
        assert_eq!((tc4k, tr4k, n4k), (3, 2, 32));

        let (tc1080, tr1080, n1080) = plan_av1_tiles(1920, 1080, 16);
        assert_eq!((tc1080, tr1080, n1080), (2, 2, 16));

        let (tc8k, tr8k, n8k) = plan_av1_tiles(7680, 4320, 32);
        assert_eq!(n8k, 32);
        assert!(tc8k >= 1 && tr8k >= 1);
    }

    #[test]
    fn reciprocal_quant_matches_exact_division() {
        for q_idx in 1..=255usize {
            for &q_step in &[
                DQ_TBL_8BIT[q_idx][0] as i32,
                DQ_TBL_8BIT[q_idx][1] as i32,
                DQ_TBL_10BIT[q_idx][0] as i32,
                DQ_TBL_10BIT[q_idx][1] as i32,
            ] {
                let (qs, bias, inv) = precompute_q_inv(q_step);
                for &val in &[-100_000i32, -12345, -1024, -17, -1, 0, 1, 17, 1024, 12345, 100_000] {
                    let expected = if val == 0 {
                        0
                    } else {
                        let mag = val.unsigned_abs();
                        let q = (mag + bias) / qs;
                        let qc = if q > 16383 { 16383i32 } else { q as i32 };
                        if val < 0 { -qc } else { qc }
                    };
                    let got = quantize_coeff_fast(val, bias, inv);
                    assert_eq!(got, expected, "q_step={q_step} val={val}");
                }
            }
        }
    }

    #[test]
    fn multi_tile_ffi_encode_and_assemble() {
        let w = 256u32;
        let h = 256u32;
        let mut tc_log2 = 0u32;
        let mut tr_log2 = 0u32;
        let num_tiles = gcl_av1_plan_tiles_rs(w, h, 4, &mut tc_log2, &mut tr_log2);
        assert_eq!(num_tiles, 4);
        assert_eq!((tc_log2, tr_log2), (1, 1));

        let mut y0 = [0u8; 256 * 256];
        let uv0 = [128u8; 256 * 128];
        for r in 0..256 {
            for c in 0..256 {
                y0[r * 256 + c] = ((r * 5 + c * 3) & 0xFF) as u8;
            }
        }
        let mut recon_y0 = [0u16; 256 * 256];
        let mut recon_uv0 = [0u16; 256 * 128];

        let mut out_k = [0u8; 262144];
        let mut obu_off = 0usize;
        let hdr_len = gcl_av1_write_frame_hdr_rs(
            out_k.as_mut_ptr(),
            out_k.len(),
            w,
            h,
            8,
            64,
            1,
            tc_log2,
            tr_log2,
            &mut obu_off,
        );
        assert!(hdr_len > 20 && obu_off > 2);

        let mut tile_bufs = [[0u8; 65536]; 4];
        let mut tile_lens = [0usize; 4];
        for t in 0..4u32 {
            tile_lens[t as usize] = gcl_av1_encode_tile_rs(
                tile_bufs[t as usize].as_mut_ptr(),
                tile_bufs[t as usize].len(),
                t,
                tc_log2,
                tr_log2,
                y0.as_ptr(),
                uv0.as_ptr(),
                w,
                w,
                core::ptr::null(),
                core::ptr::null(),
                recon_y0.as_mut_ptr(),
                recon_uv0.as_mut_ptr(),
                w,
                h,
                8,
                64,
                1,
                256,
            );
            assert!(tile_lens[t as usize] > 4);
        }
        let ptrs: [*const u8; 4] = [
            tile_bufs[0].as_ptr(),
            tile_bufs[1].as_ptr(),
            tile_bufs[2].as_ptr(),
            tile_bufs[3].as_ptr(),
        ];
        let total_k = gcl_av1_assemble_frame_obu_rs(
            out_k.as_mut_ptr(),
            out_k.len(),
            hdr_len,
            obu_off,
            ptrs.as_ptr(),
            tile_lens.as_ptr(),
            4,
        );
        assert_eq!(
            total_k,
            hdr_len + 3 * 4 + tile_lens[0] + tile_lens[1] + tile_lens[2] + tile_lens[3]
        );
        assert_eq!(&out_k[0..2], &[0x12, 0x00]); // TD
        assert_eq!(out_k[obu_off], (OBU_FRAME << 3) | 0x02);

        // Inter frame with identical input should hit fast-skip and be much smaller than keyframe!
        let mut recon_y1 = [0u16; 256 * 256];
        let mut recon_uv1 = [0u16; 256 * 128];
        let mut out_p = [0u8; 262144];
        let mut obu_off_p = 0usize;
        let hdr_len_p = gcl_av1_write_frame_hdr_rs(
            out_p.as_mut_ptr(),
            out_p.len(),
            w,
            h,
            8,
            64,
            0,
            tc_log2,
            tr_log2,
            &mut obu_off_p,
        );
        assert!(hdr_len_p > 8 && obu_off_p == 2);
        let mut tile_lens_p = [0usize; 4];
        for t in 0..4u32 {
            tile_lens_p[t as usize] = gcl_av1_encode_tile_rs(
                tile_bufs[t as usize].as_mut_ptr(),
                tile_bufs[t as usize].len(),
                t,
                tc_log2,
                tr_log2,
                y0.as_ptr(),
                uv0.as_ptr(),
                w,
                w,
                recon_y0.as_ptr(),
                recon_uv0.as_ptr(),
                recon_y1.as_mut_ptr(),
                recon_uv1.as_mut_ptr(),
                w,
                h,
                8,
                64,
                0,
                256,
            );
            assert!(tile_lens_p[t as usize] > 0);
        }
        let total_p = gcl_av1_assemble_frame_obu_rs(
            out_p.as_mut_ptr(),
            out_p.len(),
            hdr_len_p,
            obu_off_p,
            ptrs.as_ptr(),
            tile_lens_p.as_ptr(),
            4,
        );
        assert!(total_p > hdr_len_p && total_p < total_k);

        extern crate std;
        let ffmpeg_path = std::path::Path::new(r"C:\Temp\cx49\ffmpeg-n8.1-latest-win64-lgpl-shared-8.1\bin\ffmpeg.exe");
        if ffmpeg_path.exists() {
            let mut ivf = std::vec::Vec::new();
            let mut hdr32 = [0u8; 32];
            write_ivf_header(&mut hdr32, w as u16, h as u16, 24, 1, 2);
            ivf.extend_from_slice(&hdr32);
            let mut fhdr = [0u8; 12];
            write_ivf_frame_header(&mut fhdr, total_k as u32, 0);
            ivf.extend_from_slice(&fhdr);
            ivf.extend_from_slice(&out_k[..total_k]);
            write_ivf_frame_header(&mut fhdr, total_p as u32, 1);
            ivf.extend_from_slice(&fhdr);
            ivf.extend_from_slice(&out_p[..total_p]);
            let p = std::env::temp_dir().join("gcl_av1_256_4t_test.ivf");
            std::fs::write(&p, &ivf).unwrap();
            let st = std::process::Command::new(ffmpeg_path)
                .args(["-v", "error", "-i"]).arg(&p).args(["-f", "null", "-"])
                .output().unwrap();
            let _ = std::fs::remove_file(&p);
            assert!(st.status.success() && st.stderr.is_empty(), "256x256 4-tile decode failed: {}", std::string::String::from_utf8_lossy(&st.stderr));
        }
    }

    #[test]
    fn av1_rc_constqp_mode_exact() {
        let mut rc = Av1RateControl::new(AV1_RC_CONSTQP, 4000, 6000, 3840, 2160, 24, 1, 72);
        assert_eq!(rc.next_frame_q_idx(true), 72);
        assert_eq!(rc.next_frame_q_idx(false), 72);
        for _ in 0..30 {
            assert_eq!(rc.update_frame(5_000_000, false), 72);
            assert_eq!(rc.next_frame_q_idx(false), 72);
            assert_eq!(rc.next_frame_q_idx(true), 72);
        }
    }

    #[test]
    fn av1_rc_initial_q_idx_4k_targets() {
        let q_4m = av1_initial_q_idx(3840, 2160, 24, 1, 4000);
        let q_6m = av1_initial_q_idx(3840, 2160, 24, 1, 6000);
        let q_12m = av1_initial_q_idx(3840, 2160, 24, 1, 12000);
        assert!(
            (140..=170).contains(&q_4m),
            "4K24@4M initial q_idx={q_4m} outside 140..=170"
        );
        assert!(
            (125..=155).contains(&q_6m),
            "4K24@6M initial q_idx={q_6m} outside 125..=155"
        );
        assert!(q_4m > q_6m && q_6m > q_12m, "monotonicity: {q_4m} > {q_6m} > {q_12m}");

        // Keyframe gets a gentle boost relative to P-frame on frame 0
        let mut rc = Av1RateControl::new(AV1_RC_VBR, 4000, 6000, 3840, 2160, 24, 1, 80);
        let q_kf = rc.next_frame_q_idx(true);
        let q_p = rc.next_frame_q_idx(false);
        assert!(q_kf < q_p && q_kf >= 24 && q_p <= 240);
        assert_eq!(rc.max_q_idx, 255);

        // When running >10% over budget, keyframe Q is restrained (>= cur_q_idx) instead of boosted
        rc.update_frame(rc.target_frame_bits * 6, true);
        assert!(rc.next_frame_q_idx(true) >= rc.next_frame_q_idx(false));
    }

    #[test]
    fn av1_rc_vbr_4m_vs_12m_bitrate_convergence() {
        // Encode a 20-frame 512x288x24fps moving-gradient + moving-bar sequence at two distinct
        // VBR targets (scaled to 512x288 so bpp matches 4K@4M vs 4K@12M, and also directly at 4M vs 12M
        // using 1024x576x24fps).
        extern crate std;
        let w = 640u32;
        let h = 384u32;
        let fps = 24u32;
        let n_frames = 24usize;

        let run_vbr = |target_kbps: u32| -> (u32, u32, u32) {
            let mut rc = Av1RateControl::new(AV1_RC_VBR, target_kbps, target_kbps * 3 / 2, w, h, fps, 1, 100);
            let mut y = std::vec![0u8; (w * h) as usize];
            let uv = std::vec![128u8; (w * h / 2) as usize];
            let mut recon_y = [
                std::vec![0u16; (w * h) as usize],
                std::vec![0u16; (w * h) as usize],
            ];
            let mut recon_uv = [
                std::vec![0u16; (w * h / 2) as usize],
                std::vec![0u16; (w * h / 2) as usize],
            ];
            let mut out = std::vec![0u8; 512 * 1024];
            let mut ref_idx = 0usize;
            let mut last_q = 0u32;
            let mut inter_bits = 0u64;
            for f in 0..n_frames {
                // Moving high-contrast pattern + static background (exercises both residuals and skip merge)
                let shift = (f * 3) as u32;
                for r in 0..h {
                    let row_off = (r * w) as usize;
                    for c in 0..w {
                        let v = if r < h / 2 {
                            // Dynamic moving texture in top half
                            (((c.wrapping_add(shift) * 5) ^ (r.wrapping_add(shift) * 3)) & 0xFF) as u8
                        } else {
                            // Static gradient in bottom half
                            ((c * 255 / w) as u8).saturating_add(((r & 15) * 4) as u8)
                        };
                        y[row_off + c as usize] = v;
                    }
                }
                let is_kf = f == 0;
                let q = rc.next_frame_q_idx(is_kf);
                last_q = q;
                let rec_idx = if is_kf { 0 } else { ref_idx ^ 1 };
                let n = if is_kf {
                    encode_av1_keyframe(
                        &mut out,
                        &y,
                        &uv,
                        w as usize,
                        w as usize,
                        Some(&mut recon_y[rec_idx]),
                        Some(&mut recon_uv[rec_idx]),
                        w,
                        h,
                        8,
                        q,
                    )
                } else {
                    let (src_ry, dst_ry) = if ref_idx == 0 {
                        let (a, b) = recon_y.split_at_mut(1);
                        (&a[0][..], &mut b[0][..])
                    } else {
                        let (a, b) = recon_y.split_at_mut(1);
                        (&b[0][..], &mut a[0][..])
                    };
                    let (src_ruv, dst_ruv) = if ref_idx == 0 {
                        let (a, b) = recon_uv.split_at_mut(1);
                        (&a[0][..], &mut b[0][..])
                    } else {
                        let (a, b) = recon_uv.split_at_mut(1);
                        (&b[0][..], &mut a[0][..])
                    };
                    encode_av1_inter_frame(
                        &mut out,
                        &y,
                        &uv,
                        w as usize,
                        w as usize,
                        src_ry,
                        src_ruv,
                        Some(dst_ry),
                        Some(dst_ruv),
                        w,
                        h,
                        8,
                        q,
                    )
                };
                assert!(n > 16);
                let bits = (n as u64) * 8;
                if !is_kf {
                    inter_bits += bits;
                }
                rc.update_frame(bits, is_kf);
                ref_idx = rec_idx;
            }
            let inter_kbps = ((inter_bits * fps as u64) / ((n_frames - 1) as u64 * 1000)) as u32;
            (rc.avg_kbps(), inter_kbps, last_q)
        };

        let (avg_4m, inter_4m, q_4m) = run_vbr(4_000);
        let (avg_12m, inter_12m, q_12m) = run_vbr(12_000);

        assert!(
            avg_12m > avg_4m && inter_12m > inter_4m,
            "12M VBR ({avg_12m} kbps, inter {inter_12m}) must exceed 4M VBR ({avg_4m} kbps, inter {inter_4m})"
        );
        assert!(
            q_4m > q_12m,
            "4M VBR should converge to higher q_idx ({q_4m}) than 12M VBR ({q_12m})"
        );
        assert!(
            avg_4m <= 6_500 && avg_4m >= 1_500,
            "4M VBR avg bitrate {avg_4m} kbps should converge near 4000 kbps"
        );
        assert!(
            avg_12m <= 16_000 && avg_12m >= 7_000,
            "12M VBR avg bitrate {avg_12m} kbps should converge near 12000 kbps"
        );
    }

    #[test]
    fn av1_4k_8bit_and_10bit_multi_tile_roundtrip() {
        extern crate std;
        let w = 3840u32;
        let h = 2160u32;
        let mut tc_log2 = 0u32;
        let mut tr_log2 = 0u32;
        let num_tiles = gcl_av1_plan_tiles_rs(w, h, 16, &mut tc_log2, &mut tr_log2);
        assert_eq!(num_tiles, 16);

        let w_pad = (((w + 7) >> 3) * 8) as usize;
        let h_pad = (((h + 7) >> 3) * 8) as usize;

        for &bd in &[8u32, 10u32] {
            let bpp_bytes = if bd == 10 { 2usize } else { 1usize };
            let ys = (w as usize) * bpp_bytes;
            let uvs = (w as usize) * bpp_bytes;
            let mut y0 = std::vec![0u8; ys * (h as usize)];
            let uv0 = if bd == 10 {
                let mut v = std::vec![0u8; uvs * ((h / 2) as usize)];
                for chunk in v.chunks_exact_mut(2) {
                    let s = (512u16 << 6).to_le_bytes();
                    chunk[0] = s[0];
                    chunk[1] = s[1];
                }
                v
            } else {
                std::vec![128u8; uvs * ((h / 2) as usize)]
            };

            // Smooth triangle-wave gradient (no artificial 255->0 wrap cliff) + moving center patch
            for r in 0..(h as usize) {
                let row_off = r * ys;
                for c in 0..(w as usize) {
                    let phase = ((c >> 4) + (r >> 4)) & 511;
                    let val8 = if phase < 256 { phase as u8 } else { (511 - phase) as u8 };
                    if bd == 10 {
                        let s = (((val8 as u16) << 2) << 6).to_le_bytes();
                        y0[row_off + c * 2] = s[0];
                        y0[row_off + c * 2 + 1] = s[1];
                    } else {
                        y0[row_off + c] = val8;
                    }
                }
            }

            let mut recon_y0 = std::vec![0u16; w_pad * h_pad];
            let mut recon_uv0 = std::vec![0u16; w_pad * (h_pad >> 1)];
            let mut recon_y1 = std::vec![0u16; w_pad * h_pad];
            let mut recon_uv1 = std::vec![0u16; w_pad * (h_pad >> 1)];
            let mut out_k = std::vec![0u8; 4 * 1024 * 1024];
            let mut out_p = std::vec![0u8; 2 * 1024 * 1024];
            let mut tile_bufs = std::vec![std::vec![0u8; 256 * 1024]; num_tiles as usize];
            let mut tile_lens = std::vec![0usize; num_tiles as usize];

            let q_idx = av1_initial_q_idx(w, h, 24, 1, if bd == 10 { 6000 } else { 4000 });
            let mut obu_off = 0usize;
            let hdr_k = gcl_av1_write_frame_hdr_rs(
                out_k.as_mut_ptr(),
                out_k.len(),
                w,
                h,
                bd,
                q_idx,
                1,
                tc_log2,
                tr_log2,
                &mut obu_off,
            );
            assert!(hdr_k > 20);
            for t in 0..num_tiles {
                tile_lens[t as usize] = gcl_av1_encode_tile_rs(
                    tile_bufs[t as usize].as_mut_ptr(),
                    tile_bufs[t as usize].len(),
                    t,
                    tc_log2,
                    tr_log2,
                    y0.as_ptr(),
                    uv0.as_ptr(),
                    ys as u32,
                    uvs as u32,
                    core::ptr::null(),
                    core::ptr::null(),
                    recon_y0.as_mut_ptr(),
                    recon_uv0.as_mut_ptr(),
                    w,
                    h,
                    bd,
                    q_idx,
                    1,
                    256,
                );
                assert!(tile_lens[t as usize] > 4);
            }
            let ptrs: std::vec::Vec<*const u8> = tile_bufs.iter().map(|b| b.as_ptr()).collect();
            let total_k = gcl_av1_assemble_frame_obu_rs(
                out_k.as_mut_ptr(),
                out_k.len(),
                hdr_k,
                obu_off,
                ptrs.as_ptr(),
                tile_lens.as_ptr(),
                num_tiles,
            );
            assert!(total_k > hdr_k);

            // Modify an unaligned 128x128 patch in the center to exercise mixed 64x64/32x32/16x16/8x8
            // partition adjacencies across both 8-bit and 10-bit 4K multi-tile frames.
            let mut y1 = y0.clone();
            for r in 1032..1160usize {
                let row_off = r * ys;
                for c in 1864..1992usize {
                    if bd == 10 {
                        let s = (((200u16) << 2) << 6).to_le_bytes();
                        y1[row_off + c * 2] = s[0];
                        y1[row_off + c * 2 + 1] = s[1];
                    } else {
                        y1[row_off + c] = 200;
                    }
                }
            }

            let mut obu_off_p = 0usize;
            let hdr_p = gcl_av1_write_frame_hdr_rs(
                out_p.as_mut_ptr(),
                out_p.len(),
                w,
                h,
                bd,
                q_idx,
                0,
                tc_log2,
                tr_log2,
                &mut obu_off_p,
            );
            assert!(hdr_p > 8);
            for t in 0..num_tiles {
                tile_lens[t as usize] = gcl_av1_encode_tile_rs(
                    tile_bufs[t as usize].as_mut_ptr(),
                    tile_bufs[t as usize].len(),
                    t,
                    tc_log2,
                    tr_log2,
                    y1.as_ptr(),
                    uv0.as_ptr(),
                    ys as u32,
                    uvs as u32,
                    recon_y0.as_ptr(),
                    recon_uv0.as_ptr(),
                    recon_y1.as_mut_ptr(),
                    recon_uv1.as_mut_ptr(),
                    w,
                    h,
                    bd,
                    q_idx,
                    0,
                    256,
                );
                assert!(tile_lens[t as usize] > 0);
            }
            let total_p = gcl_av1_assemble_frame_obu_rs(
                out_p.as_mut_ptr(),
                out_p.len(),
                hdr_p,
                obu_off_p,
                ptrs.as_ptr(),
                tile_lens.as_ptr(),
                num_tiles,
            );
            assert!(total_p > hdr_p);
            // With hierarchical 64x64/32x32/16x16 inter skip, a mostly-static 4K inter frame must be
            // well under 45 KB (instead of the old ~145 KB 8x8-split floor = 28 Mbps at 24 fps!)
            assert!(
                total_p < 45_000,
                "4K {bd}-bit mostly-static inter frame too large: {total_p} bytes (expected < 45000)"
            );

            // If ffmpeg (with libdav1d) is present on the test machine, verify spec-exact decoding!
            let ffmpeg_path = std::path::Path::new(r"C:\Temp\cx49\ffmpeg-n8.1-latest-win64-lgpl-shared-8.1\bin\ffmpeg.exe");
            if ffmpeg_path.exists() {
                let mut ivf = std::vec::Vec::with_capacity(32 + 24 + total_k + total_p);
                let mut hdr32 = [0u8; 32];
                write_ivf_header(&mut hdr32, w as u16, h as u16, 24, 1, 2);
                ivf.extend_from_slice(&hdr32);
                let mut fhdr = [0u8; 12];
                write_ivf_frame_header(&mut fhdr, total_k as u32, 0);
                ivf.extend_from_slice(&fhdr);
                ivf.extend_from_slice(&out_k[..total_k]);
                write_ivf_frame_header(&mut fhdr, total_p as u32, 1);
                ivf.extend_from_slice(&fhdr);
                ivf.extend_from_slice(&out_p[..total_p]);

                let ivf_path = std::env::temp_dir().join(std::format!("gcl_av1_4k_{bd}b_test.ivf"));
                std::fs::write(&ivf_path, &ivf).expect("write temp ivf");
                // Also test KF alone to isolate KF vs Inter!
                let mut ivf_k = std::vec::Vec::with_capacity(32 + 12 + total_k);
                write_ivf_header(&mut hdr32, w as u16, h as u16, 24, 1, 1);
                ivf_k.extend_from_slice(&hdr32);
                write_ivf_frame_header(&mut fhdr, total_k as u32, 0);
                ivf_k.extend_from_slice(&fhdr);
                ivf_k.extend_from_slice(&out_k[..total_k]);
                let ivf_k_path = std::env::temp_dir().join(std::format!("gcl_av1_4k_{bd}b_kf_test.ivf"));
                std::fs::write(&ivf_k_path, &ivf_k).expect("write temp kf ivf");
                let st_k = std::process::Command::new(ffmpeg_path)
                    .args(["-v", "error", "-i"])
                    .arg(&ivf_k_path)
                    .args(["-f", "null", "-"])
                    .output()
                    .expect("run ffmpeg kf decode");
                let _ = std::fs::remove_file(&ivf_k_path);
                assert!(
                    st_k.status.success() && st_k.stderr.is_empty(),
                    "KF-only decode failed for 4K {bd}-bit (total_k={total_k}): {}",
                    std::string::String::from_utf8_lossy(&st_k.stderr)
                );
                let status = std::process::Command::new(ffmpeg_path)
                    .args(["-v", "error", "-i"])
                    .arg(&ivf_path)
                    .args(["-f", "null", "-"])
                    .output()
                    .expect("run ffmpeg av1 decode");
                let _ = std::fs::remove_file(&ivf_path);
                assert!(
                    status.status.success() && status.stderr.is_empty(),
                    "KF+Inter decode failed for 4K {bd}-bit (total_k={total_k}, total_p={total_p}): status={:?}, stderr={}",
                    status.status,
                    std::string::String::from_utf8_lossy(&status.stderr)
                );
            }
        }
    }
}

// ============================================================================
// Exact AV1 Spec Section 10 Default CDF, Dequant, and Scan Tables
// ============================================================================

// Auto-extracted AV1 Spec Section 10 default CDF, dequant, and scan tables (from dav1d).

/// Partition CDFs for BL_64X64(0), BL_32X32(1), BL_16X16(2), BL_8X8(3). Each has 4 contexts, up to 10 symbols.
static PARTITION_CDF: [[[u16; 10]; 4]; 4] = [
    [
        [12631, 11221, 9690, 3202, 2931, 2507, 2244, 1876, 1044, 0],
        [26036, 25278, 23271, 4824, 4518, 4253, 3799, 3138, 2664, 0],
        [26823, 25105, 24420, 4085, 3651, 3019, 2704, 2470, 530, 0],
        [31898, 31556, 31281, 1570, 1374, 1194, 1025, 887, 436, 0],
    ],
    [
        [14306, 11848, 9644, 5121, 4541, 3719, 3249, 2590, 1224, 0],
        [25079, 23708, 20712, 7776, 7108, 6586, 5817, 4727, 3716, 0],
        [26753, 23759, 22706, 8224, 7359, 6223, 5697, 5242, 721, 0],
        [31374, 30560, 29972, 4154, 3707, 3302, 2928, 2583, 869, 0],
    ],
    [
        [17171, 11839, 8197, 6062, 5104, 3947, 3167, 2197, 866, 0],
        [24843, 21725, 15983, 10298, 8797, 7725, 6117, 4067, 2934, 0],
        [27354, 19499, 17657, 12280, 10408, 8268, 7231, 6432, 651, 0],
        [30106, 26406, 24154, 11908, 9715, 7990, 6332, 4939, 1597, 0],
    ],
    [
        [13636, 7258, 2376, 0, 0, 0, 0, 0, 0, 0],
        [18840, 12913, 4228, 0, 0, 0, 0, 0, 0, 0],
        [20246, 9089, 4139, 0, 0, 0, 0, 0, 0, 0],
        [22872, 13985, 6915, 0, 0, 0, 0, 0, 0, 0],
    ],
];

static KF_Y_MODE_DC_CDF: [u16; 13] = [17180, 15741, 13430, 12550, 12086, 11658, 10943, 9524, 8579, 4603, 3675, 2302, 0];
static UV_MODE_CFL_DC_CDF: [u16; 14] = [22361, 21560, 19868, 19587, 18945, 18593, 17869, 17112, 16782, 12682, 11773, 10313, 8556, 0];
static SKIP_CDF: [u16; 3] = [1097, 16253, 28192];
static TXTP_INTRA2_8X8_DC_CDF: [u16; 5] = [26214, 19661, 13107, 6554, 0];
const TXTP_INTER3_8X8_CDF: u16 = 28601;
static DC_SIGN_CDF: [[u16; 3]; 2] = [
    [16768, 19712, 13952],
    [17536, 19840, 15488],
];
const INTRA_CDF_0: u16 = 31962;
static SINGLE_REF_CDF: [[u16; 3]; 3] = [
    [27871, 15795, 3024],
    [28532, 13121, 1574],
    [24118, 7995, 873],
];
static NEWMV_MODE_CDF: [u16; 6] = [8733, 16138, 17429, 24382, 20546, 28092];
const GLOBALMV_MODE_CDF_0: u16 = 30593;

static TXB_SKIP_LUMA8_CDF: [u16; 4] = [1220, 986, 811, 865];
static TXB_SKIP_CHROMA4_CDF: [[u16; 3]; 4] = [
    [25114, 13295, 2784],
    [27273, 14826, 4488],
    [28649, 16742, 7111],
    [30055, 20907, 11995],
];
static EOB_BIN_16_CHROMA_CDF: [[u16; 5]; 4] = [
    [29521, 27818, 23080, 18205, 0],
    [25131, 23270, 18509, 13660, 0],
    [21629, 19498, 14527, 9202, 0],
    [13193, 11002, 6724, 3059, 0],
];
static EOB_BIN_64_LUMA_CDF: [[u16; 7]; 4] = [
    [32439, 32270, 31667, 30984, 29503, 25010, 0],
    [31508, 31322, 30515, 29056, 26116, 19399, 0],
    [30394, 29996, 28185, 25492, 20480, 13062, 0],
    [26461, 25227, 20708, 16410, 10215, 4903, 0],
];
static EOB_HI_BIT_CHROMA4_CDF: [[u16; 3]; 4] = [
    [13699, 10243, 19391],
    [12433, 11101, 17950],
    [12678, 13324, 15482],
    [11352, 11913, 9358],
];
static EOB_HI_BIT_LUMA8_CDF: [[u16; 5]; 4] = [
    [12367, 15743, 19923, 19895, 18674],
    [12338, 12106, 17401, 15798, 18111],
    [13629, 11281, 13809, 11858, 13679],
    [12530, 11711, 13609, 10431, 12609],
];
static EOB_BASE_TOK_CDF: [[[[u16; 3]; 4]; 2]; 4] = [
    [
        [
            [27051, 6291, 0],
            [2277, 1065, 0],
            [1218, 610, 0],
            [3120, 1277, 0],
        ],
        [
            [11403, 2742, 0],
            [2256, 345, 0],
            [1110, 147, 0],
            [3138, 887, 0],
        ],
    ],
    [
        [
            [17529, 2836, 0],
            [1453, 673, 0],
            [638, 334, 0],
            [1904, 772, 0],
        ],
        [
            [6174, 1556, 0],
            [1560, 186, 0],
            [933, 131, 0],
            [2173, 562, 0],
        ],
    ],
    [
        [
            [14719, 2279, 0],
            [1062, 482, 0],
            [605, 295, 0],
            [1218, 584, 0],
        ],
        [
            [5510, 1673, 0],
            [964, 145, 0],
            [1005, 240, 0],
            [1330, 262, 0],
        ],
    ],
    [
        [
            [11311, 1725, 0],
            [817, 285, 0],
            [615, 206, 0],
            [1295, 553, 0],
        ],
        [
            [4891, 1184, 0],
            [598, 40, 0],
            [613, 80, 0],
            [549, 66, 0],
        ],
    ],
];
static BASE_TOK_2D_CDF: [[[[u16; 4]; 26]; 2]; 4] = [
    [
        [
            [28232, 22696, 18767, 0],
            [7309, 1352, 562, 0],
            [16163, 4720, 1950, 0],
            [21760, 9911, 5049, 0],
            [25853, 16500, 10453, 0],
            [30143, 25956, 22231, 0],
            [8511, 980, 269, 0],
            [15888, 3314, 889, 0],
            [20810, 7714, 2990, 0],
            [24852, 14050, 7684, 0],
            [29385, 23991, 19322, 0],
            [10048, 1165, 375, 0],
            [17808, 4643, 1433, 0],
            [23037, 10558, 4840, 0],
            [26464, 16936, 10491, 0],
            [29858, 24950, 20602, 0],
            [12393, 2141, 637, 0],
            [18864, 5484, 1881, 0],
            [23400, 11210, 5624, 0],
            [26831, 17802, 11649, 0],
            [30101, 25543, 21449, 0],
            [8798, 1298, 390, 0],
            [15595, 3034, 750, 0],
            [19973, 7327, 2803, 0],
            [23787, 13088, 6875, 0],
            [28040, 21396, 15866, 0],
        ],
        [
            [26466, 16324, 11007, 0],
            [9728, 1230, 293, 0],
            [17572, 4316, 1272, 0],
            [22748, 9822, 4254, 0],
            [26235, 15906, 9267, 0],
            [29230, 22952, 17692, 0],
            [8324, 893, 243, 0],
            [16887, 3844, 1133, 0],
            [22846, 9895, 4302, 0],
            [26241, 15802, 9077, 0],
            [28654, 21465, 15548, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [12567, 1998, 559, 0],
            [18014, 4697, 1510, 0],
            [24390, 12582, 6251, 0],
            [26852, 17469, 10790, 0],
            [28500, 21185, 14867, 0],
        ],
    ],
    [
        [
            [25989, 19025, 15090, 0],
            [7962, 971, 311, 0],
            [15152, 3721, 1396, 0],
            [21705, 9593, 4765, 0],
            [26247, 16658, 10444, 0],
            [30004, 25264, 21114, 0],
            [7502, 401, 131, 0],
            [13714, 2215, 593, 0],
            [20629, 7556, 2961, 0],
            [25457, 14606, 8064, 0],
            [29371, 23604, 18694, 0],
            [6780, 560, 246, 0],
            [16515, 3856, 1242, 0],
            [23617, 11381, 5396, 0],
            [27080, 17853, 11272, 0],
            [30051, 25141, 20764, 0],
            [9624, 913, 325, 0],
            [16698, 4277, 1443, 0],
            [24066, 12301, 6251, 0],
            [27525, 18812, 12401, 0],
            [30147, 25433, 21201, 0],
            [6132, 428, 138, 0],
            [12778, 1718, 427, 0],
            [19525, 6663, 2453, 0],
            [24180, 13247, 6850, 0],
            [28051, 21183, 15464, 0],
        ],
        [
            [24313, 13765, 8400, 0],
            [9205, 747, 164, 0],
            [16531, 3322, 833, 0],
            [22044, 8769, 3410, 0],
            [26043, 15240, 8352, 0],
            [28841, 21841, 15943, 0],
            [6455, 480, 134, 0],
            [15338, 2673, 673, 0],
            [21652, 8162, 3089, 0],
            [25573, 14384, 7499, 0],
            [28042, 19916, 13453, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [9946, 1120, 285, 0],
            [16044, 3135, 839, 0],
            [22507, 9735, 4043, 0],
            [25739, 14928, 8240, 0],
            [27901, 18882, 11266, 0],
        ],
    ],
    [
        [
            [23064, 15474, 11636, 0],
            [6006, 490, 135, 0],
            [14386, 3148, 949, 0],
            [21877, 9293, 4045, 0],
            [26410, 16185, 9459, 0],
            [29520, 23650, 18627, 0],
            [5564, 195, 69, 0],
            [12950, 1944, 439, 0],
            [20996, 7648, 2727, 0],
            [25773, 14735, 7729, 0],
            [29016, 22326, 16670, 0],
            [5546, 512, 209, 0],
            [17412, 4369, 1293, 0],
            [23947, 12133, 5711, 0],
            [27257, 18364, 11529, 0],
            [29833, 24546, 19717, 0],
            [7893, 648, 239, 0],
            [17535, 4503, 1323, 0],
            [24163, 12198, 5836, 0],
            [27337, 18355, 11572, 0],
            [29774, 24427, 19545, 0],
            [4567, 164, 68, 0],
            [11727, 1322, 312, 0],
            [19547, 6555, 2293, 0],
            [24513, 13383, 6731, 0],
            [27838, 20183, 13938, 0],
        ],
        [
            [21960, 10712, 5872, 0],
            [7029, 455, 92, 0],
            [15480, 2565, 547, 0],
            [21409, 7890, 2872, 0],
            [25819, 15001, 7875, 0],
            [28481, 20972, 14697, 0],
            [4888, 247, 63, 0],
            [13730, 1764, 354, 0],
            [20204, 6423, 2000, 0],
            [24499, 12821, 5989, 0],
            [27094, 18111, 11094, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [7026, 449, 97, 0],
            [13211, 1604, 314, 0],
            [19387, 6387, 2013, 0],
            [22667, 11302, 6046, 0],
            [23559, 13118, 5943, 0],
        ],
    ],
    [
        [
            [25014, 15820, 10626, 0],
            [7098, 438, 77, 0],
            [17105, 3543, 774, 0],
            [22890, 9480, 3610, 0],
            [26349, 15680, 8432, 0],
            [28909, 21765, 15729, 0],
            [5206, 173, 43, 0],
            [15193, 2180, 369, 0],
            [21949, 7930, 2459, 0],
            [25644, 14082, 6852, 0],
            [28289, 20080, 13428, 0],
            [4383, 292, 95, 0],
            [17462, 3763, 830, 0],
            [23831, 11153, 4446, 0],
            [26786, 17165, 9982, 0],
            [29148, 22501, 16632, 0],
            [5488, 304, 101, 0],
            [17161, 3608, 764, 0],
            [23677, 10633, 4028, 0],
            [26536, 16136, 8748, 0],
            [28721, 21391, 15096, 0],
            [3548, 138, 50, 0],
            [13118, 1548, 306, 0],
            [19718, 6456, 1941, 0],
            [23540, 11898, 5300, 0],
            [26622, 17619, 10797, 0],
        ],
        [
            [23448, 10666, 4928, 0],
            [5711, 304, 44, 0],
            [16437, 2500, 459, 0],
            [22449, 8833, 3048, 0],
            [26579, 16320, 8662, 0],
            [29179, 21884, 13960, 0],
            [3742, 144, 20, 0],
            [13542, 1261, 181, 0],
            [20076, 5847, 1565, 0],
            [25719, 13236, 5133, 0],
            [25041, 17099, 9516, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [24576, 16384, 8192, 0],
            [4712, 143, 20, 0],
            [10385, 693, 99, 0],
            [17351, 5670, 1019, 0],
            [14641, 6275, 5578, 0],
            [27307, 16384, 10923, 0],
        ],
    ],
];
static BR_TOK_CDF: [[[[u16; 4]; 21]; 2]; 4] = [
    [
        [
            [18362, 11906, 8354, 0],
            [20944, 13861, 9659, 0],
            [24511, 18375, 13965, 0],
            [26908, 22021, 17990, 0],
            [28293, 24282, 20784, 0],
            [29162, 25814, 22725, 0],
            [31032, 29358, 27720, 0],
            [18338, 12722, 9886, 0],
            [17175, 9869, 6059, 0],
            [20666, 13400, 8957, 0],
            [23709, 17184, 12506, 0],
            [25769, 20165, 15720, 0],
            [27084, 22271, 18215, 0],
            [29946, 27330, 24906, 0],
            [16983, 11183, 8409, 0],
            [14421, 7539, 4502, 0],
            [17794, 10281, 6379, 0],
            [21345, 14087, 9497, 0],
            [23905, 17418, 12760, 0],
            [25615, 19916, 15490, 0],
            [29061, 25732, 22786, 0],
        ],
        [
            [16801, 9863, 6482, 0],
            [19234, 12114, 8189, 0],
            [23264, 16676, 12233, 0],
            [25793, 20200, 15865, 0],
            [27404, 22677, 18748, 0],
            [28411, 24398, 20911, 0],
            [30262, 27834, 25550, 0],
            [9736, 3953, 1832, 0],
            [13228, 6064, 3049, 0],
            [17610, 9799, 5671, 0],
            [21360, 13903, 9118, 0],
            [23883, 17320, 12518, 0],
            [25660, 19915, 15352, 0],
            [28537, 24727, 21288, 0],
            [12945, 6278, 3612, 0],
            [13878, 6839, 3836, 0],
            [17108, 9277, 5335, 0],
            [20621, 12992, 8280, 0],
            [23040, 15994, 11119, 0],
            [24849, 18491, 13702, 0],
            [27328, 22598, 18583, 0],
        ],
    ],
    [
        [
            [16769, 10560, 7319, 0],
            [19718, 12780, 8646, 0],
            [24174, 17904, 13390, 0],
            [26735, 21689, 17530, 0],
            [28214, 24085, 20421, 0],
            [29096, 25629, 22431, 0],
            [30868, 28997, 27192, 0],
            [16980, 11428, 8819, 0],
            [15943, 8533, 5010, 0],
            [19895, 12366, 7958, 0],
            [23178, 16405, 11674, 0],
            [25416, 19559, 15035, 0],
            [26808, 21779, 17584, 0],
            [29536, 26534, 23761, 0],
            [17007, 12052, 9544, 0],
            [13450, 6779, 4009, 0],
            [17239, 9674, 5839, 0],
            [21106, 13779, 9127, 0],
            [23813, 17200, 12402, 0],
            [25487, 19662, 15060, 0],
            [28520, 24709, 21328, 0],
        ],
        [
            [17197, 10536, 7019, 0],
            [18262, 11193, 7394, 0],
            [22579, 15679, 11199, 0],
            [25452, 19467, 14853, 0],
            [26985, 21856, 17578, 0],
            [28008, 23613, 19680, 0],
            [29775, 26802, 23994, 0],
            [9344, 3865, 1990, 0],
            [11993, 5102, 2478, 0],
            [16294, 8358, 4469, 0],
            [20297, 12588, 7781, 0],
            [23358, 16281, 11329, 0],
            [25232, 19154, 14239, 0],
            [27720, 23182, 19219, 0],
            [11678, 5478, 3012, 0],
            [11972, 5366, 2742, 0],
            [14949, 7283, 3799, 0],
            [18908, 10859, 6306, 0],
            [21766, 14274, 9239, 0],
            [23815, 16839, 11871, 0],
            [26320, 20850, 16314, 0],
        ],
    ],
    [
        [
            [16554, 10388, 6998, 0],
            [18555, 11464, 7473, 0],
            [23555, 16945, 12313, 0],
            [26373, 21010, 16629, 0],
            [27989, 23581, 19702, 0],
            [28947, 25267, 21815, 0],
            [30475, 28201, 25973, 0],
            [16909, 11485, 8948, 0],
            [14364, 7166, 4042, 0],
            [18443, 10788, 6562, 0],
            [22099, 14831, 10048, 0],
            [24471, 18126, 13321, 0],
            [26022, 20379, 15875, 0],
            [28444, 24517, 20998, 0],
            [16236, 11137, 8293, 0],
            [12101, 5618, 3100, 0],
            [16040, 8258, 4593, 0],
            [19907, 12123, 7436, 0],
            [22692, 15407, 10351, 0],
            [24373, 17828, 12805, 0],
            [27037, 22085, 17856, 0],
        ],
        [
            [15374, 8267, 4873, 0],
            [16879, 9348, 5583, 0],
            [21207, 13635, 8898, 0],
            [24483, 17956, 12924, 0],
            [26272, 20725, 16218, 0],
            [27997, 23194, 19091, 0],
            [29165, 25938, 22624, 0],
            [11112, 5064, 2568, 0],
            [11444, 4853, 2257, 0],
            [15441, 7432, 3771, 0],
            [19351, 11387, 6735, 0],
            [22636, 15343, 10430, 0],
            [24188, 17752, 13135, 0],
            [27074, 21291, 16357, 0],
            [8652, 2988, 1318, 0],
            [8915, 3073, 1177, 0],
            [12683, 5154, 2340, 0],
            [17442, 8433, 4193, 0],
            [20954, 13296, 7958, 0],
            [22547, 14157, 8001, 0],
            [25079, 18210, 12447, 0],
        ],
    ],
    [
        [
            [14494, 7955, 4878, 0],
            [17231, 9619, 5765, 0],
            [23319, 16028, 10941, 0],
            [26068, 20270, 15507, 0],
            [27780, 22902, 18570, 0],
            [28532, 24621, 20866, 0],
            [29901, 26908, 24114, 0],
            [15644, 9597, 6667, 0],
            [12372, 5291, 2620, 0],
            [16195, 8139, 4276, 0],
            [20019, 11922, 7094, 0],
            [22535, 14890, 9950, 0],
            [24243, 17436, 12405, 0],
            [26485, 21136, 16513, 0],
            [12302, 6257, 3482, 0],
            [9709, 3594, 1577, 0],
            [13287, 5505, 2527, 0],
            [17310, 9137, 4631, 0],
            [20352, 12160, 7075, 0],
            [22507, 14757, 9507, 0],
            [24752, 18113, 13102, 0],
        ],
        [
            [11343, 4816, 2380, 0],
            [14706, 6930, 3734, 0],
            [20812, 12887, 7960, 0],
            [25050, 17768, 11788, 0],
            [27066, 21514, 16625, 0],
            [27870, 23680, 15904, 0],
            [29089, 25992, 20861, 0],
            [9474, 2608, 1105, 0],
            [8371, 2872, 932, 0],
            [13523, 5640, 2175, 0],
            [19566, 12943, 6364, 0],
            [21190, 13471, 8811, 0],
            [24695, 19471, 11398, 0],
            [27307, 21845, 13023, 0],
            [5401, 2247, 834, 0],
            [7864, 2097, 828, 0],
            [9693, 4308, 1469, 0],
            [18368, 9110, 2351, 0],
            [18883, 8886, 4443, 0],
            [18022, 9830, 4915, 0],
            [27307, 16384, 5461, 0],
        ],
    ],
];

static DQ_TBL_8BIT: [[u16; 2]; 256] = [
    [4, 4], [8, 8], [8, 9], [9, 10], [10, 11], [11, 12], [12, 13], [12, 14],
    [13, 15], [14, 16], [15, 17], [16, 18], [17, 19], [18, 20], [19, 21], [19, 22],
    [20, 23], [21, 24], [22, 25], [23, 26], [24, 27], [25, 28], [26, 29], [26, 30],
    [27, 31], [28, 32], [29, 33], [30, 34], [31, 35], [32, 36], [32, 37], [33, 38],
    [34, 39], [35, 40], [36, 41], [37, 42], [38, 43], [38, 44], [39, 45], [40, 46],
    [41, 47], [42, 48], [43, 49], [43, 50], [44, 51], [45, 52], [46, 53], [47, 54],
    [48, 55], [48, 56], [49, 57], [50, 58], [51, 59], [52, 60], [53, 61], [53, 62],
    [54, 63], [55, 64], [56, 65], [57, 66], [57, 67], [58, 68], [59, 69], [60, 70],
    [61, 71], [62, 72], [62, 73], [63, 74], [64, 75], [65, 76], [66, 77], [66, 78],
    [67, 79], [68, 80], [69, 81], [70, 82], [70, 83], [71, 84], [72, 85], [73, 86],
    [74, 87], [74, 88], [75, 89], [76, 90], [77, 91], [78, 92], [78, 93], [79, 94],
    [80, 95], [81, 96], [81, 97], [82, 98], [83, 99], [84, 100], [85, 101], [85, 102],
    [87, 104], [88, 106], [90, 108], [92, 110], [93, 112], [95, 114], [96, 116], [98, 118],
    [99, 120], [101, 122], [102, 124], [104, 126], [105, 128], [107, 130], [108, 132], [110, 134],
    [111, 136], [113, 138], [114, 140], [116, 142], [117, 144], [118, 146], [120, 148], [121, 150],
    [123, 152], [125, 155], [127, 158], [129, 161], [131, 164], [134, 167], [136, 170], [138, 173],
    [140, 176], [142, 179], [144, 182], [146, 185], [148, 188], [150, 191], [152, 194], [154, 197],
    [156, 200], [158, 203], [161, 207], [164, 211], [166, 215], [169, 219], [172, 223], [174, 227],
    [177, 231], [180, 235], [182, 239], [185, 243], [187, 247], [190, 251], [192, 255], [195, 260],
    [199, 265], [202, 270], [205, 275], [208, 280], [211, 285], [214, 290], [217, 295], [220, 300],
    [223, 305], [226, 311], [230, 317], [233, 323], [237, 329], [240, 335], [243, 341], [247, 347],
    [250, 353], [253, 359], [257, 366], [261, 373], [265, 380], [269, 387], [272, 394], [276, 401],
    [280, 408], [284, 416], [288, 424], [292, 432], [296, 440], [300, 448], [304, 456], [309, 465],
    [313, 474], [317, 483], [322, 492], [326, 501], [330, 510], [335, 520], [340, 530], [344, 540],
    [349, 550], [354, 560], [359, 571], [364, 582], [369, 593], [374, 604], [379, 615], [384, 627],
    [389, 639], [395, 651], [400, 663], [406, 676], [411, 689], [417, 702], [423, 715], [429, 729],
    [435, 743], [441, 757], [447, 771], [454, 786], [461, 801], [467, 816], [475, 832], [482, 848],
    [489, 864], [497, 881], [505, 898], [513, 915], [522, 933], [530, 951], [539, 969], [549, 988],
    [559, 1007], [569, 1026], [579, 1046], [590, 1066], [602, 1087], [614, 1108], [626, 1129], [640, 1151],
    [654, 1173], [668, 1196], [684, 1219], [700, 1243], [717, 1267], [736, 1292], [755, 1317], [775, 1343],
    [796, 1369], [819, 1396], [843, 1423], [869, 1451], [896, 1479], [925, 1508], [955, 1537], [988, 1567],
    [1022, 1597], [1058, 1628], [1098, 1660], [1139, 1692], [1184, 1725], [1232, 1759], [1282, 1793], [1336, 1828],
];
static DQ_TBL_10BIT: [[u16; 2]; 256] = [
    [4, 4], [9, 9], [10, 11], [13, 13], [15, 16], [17, 18], [20, 21], [22, 24],
    [25, 27], [28, 30], [31, 33], [34, 37], [37, 40], [40, 44], [43, 48], [47, 51],
    [50, 55], [53, 59], [57, 63], [60, 67], [64, 71], [68, 75], [71, 79], [75, 83],
    [78, 88], [82, 92], [86, 96], [90, 100], [93, 105], [97, 109], [101, 114], [105, 118],
    [109, 122], [113, 127], [116, 131], [120, 136], [124, 140], [128, 145], [132, 149], [136, 154],
    [140, 158], [143, 163], [147, 168], [151, 172], [155, 177], [159, 181], [163, 186], [166, 190],
    [170, 195], [174, 199], [178, 204], [182, 208], [185, 213], [189, 217], [193, 222], [197, 226],
    [200, 231], [204, 235], [208, 240], [212, 244], [215, 249], [219, 253], [223, 258], [226, 262],
    [230, 267], [233, 271], [237, 275], [241, 280], [244, 284], [248, 289], [251, 293], [255, 297],
    [259, 302], [262, 306], [266, 311], [269, 315], [273, 319], [276, 324], [280, 328], [283, 332],
    [287, 337], [290, 341], [293, 345], [297, 349], [300, 354], [304, 358], [307, 362], [310, 367],
    [314, 371], [317, 375], [321, 379], [324, 384], [327, 388], [331, 392], [334, 396], [337, 401],
    [343, 409], [350, 417], [356, 425], [362, 433], [369, 441], [375, 449], [381, 458], [387, 466],
    [394, 474], [400, 482], [406, 490], [412, 498], [418, 506], [424, 514], [430, 523], [436, 531],
    [442, 539], [448, 547], [454, 555], [460, 563], [466, 571], [472, 579], [478, 588], [484, 596],
    [490, 604], [499, 616], [507, 628], [516, 640], [525, 652], [533, 664], [542, 676], [550, 688],
    [559, 700], [567, 713], [576, 725], [584, 737], [592, 749], [601, 761], [609, 773], [617, 785],
    [625, 797], [634, 809], [644, 825], [655, 841], [666, 857], [676, 873], [687, 889], [698, 905],
    [708, 922], [718, 938], [729, 954], [739, 970], [749, 986], [759, 1002], [770, 1018], [782, 1038],
    [795, 1058], [807, 1078], [819, 1098], [831, 1118], [844, 1138], [856, 1158], [868, 1178], [880, 1198],
    [891, 1218], [906, 1242], [920, 1266], [933, 1290], [947, 1314], [961, 1338], [975, 1362], [988, 1386],
    [1001, 1411], [1015, 1435], [1030, 1463], [1045, 1491], [1061, 1519], [1076, 1547], [1090, 1575], [1105, 1603],
    [1120, 1631], [1137, 1663], [1153, 1695], [1170, 1727], [1186, 1759], [1202, 1791], [1218, 1823], [1236, 1859],
    [1253, 1895], [1271, 1931], [1288, 1967], [1306, 2003], [1323, 2039], [1342, 2079], [1361, 2119], [1379, 2159],
    [1398, 2199], [1416, 2239], [1436, 2283], [1456, 2327], [1476, 2371], [1496, 2415], [1516, 2459], [1537, 2507],
    [1559, 2555], [1580, 2603], [1601, 2651], [1624, 2703], [1647, 2755], [1670, 2807], [1692, 2859], [1717, 2915],
    [1741, 2971], [1766, 3027], [1791, 3083], [1817, 3143], [1844, 3203], [1871, 3263], [1900, 3327], [1929, 3391],
    [1958, 3455], [1990, 3523], [2021, 3591], [2054, 3659], [2088, 3731], [2123, 3803], [2159, 3876], [2197, 3952],
    [2236, 4028], [2276, 4104], [2319, 4184], [2363, 4264], [2410, 4348], [2458, 4432], [2508, 4516], [2561, 4604],
    [2616, 4692], [2675, 4784], [2737, 4876], [2802, 4972], [2871, 5068], [2944, 5168], [3020, 5268], [3102, 5372],
    [3188, 5476], [3280, 5584], [3375, 5692], [3478, 5804], [3586, 5916], [3702, 6032], [3823, 6148], [3953, 6268],
    [4089, 6388], [4236, 6512], [4394, 6640], [4559, 6768], [4737, 6900], [4929, 7036], [5130, 7172], [5347, 7312],
];

static SCAN_4X4: [u8; 16] = [0, 4, 1, 2, 5, 8, 12, 9, 6, 3, 7, 10, 13, 14, 11, 15];
static SCAN_8X8: [u8; 64] = [0, 8, 1, 2, 9, 16, 24, 17, 10, 3, 4, 11, 18, 25, 32, 40, 33, 26, 19, 12, 5, 6, 13, 20, 27, 34, 41, 48, 56, 49, 42, 35, 28, 21, 14, 7, 15, 22, 29, 36, 43, 50, 57, 58, 51, 44, 37, 30, 23, 31, 38, 45, 52, 59, 60, 53, 46, 39, 47, 54, 61, 62, 55, 63];
static LO_CTX_OFFSETS_SQ: [[u8; 5]; 5] = [
    [0, 1, 6, 6, 21],
    [1, 6, 6, 21, 21],
    [6, 6, 21, 21, 21],
    [6, 21, 21, 21, 21],
    [21, 21, 21, 21, 21],
];
