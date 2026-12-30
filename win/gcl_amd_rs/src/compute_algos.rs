//! Cross-vendor GPU compute algorithms (pure Rust, zero external dependencies)
//! executed through virtual HIP (`hipModuleLaunchKernel`) and virtual Level Zero
//! (`zeCommandListAppendLaunchKernel`):
//! - Tiled FP16/BF16 -> FP32 Matrix-Core GEMM (MFMA/WMMA/XMX)
//! - Work-efficient Blelloch parallel prefix-scan (exclusive / inclusive)
//! - Parallel 8-bit LSB radix-sort pass (256-bin histogram + prefix-sum + stable scatter)
//! - Online-softmax FlashAttention tiled kernel (causal / non-causal)
//! - Parallel SHA-256 block hashing (FIPS 180-4)

pub const KERNEL_GEMM_F16_BF16_F32: &str = "gemm_f16_bf16_f32";
pub const KERNEL_BLELLOCH_SCAN_U32: &str = "blelloch_scan_u32";
pub const KERNEL_RADIX_SORT_PASS_U32: &str = "radix_sort_pass_u32";
pub const KERNEL_FLASH_ATTENTION_TILE_F32: &str = "flash_attention_tile_f32";
pub const KERNEL_SHA256_BLOCKS: &str = "sha256_blocks";

pub const GEMM_MODE_FP16: u32 = 0;
pub const GEMM_MODE_BF16: u32 = 1;

/// Exact IEEE-754 binary16 -> binary32 widening conversion.
#[inline]
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits as u32) & 0x8000) << 16;
    let exp = ((bits >> 10) & 0x1f) as u32;
    let mant = (bits & 0x03ff) as u32;
    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        // Normalize subnormal
        let mut m = mant;
        let mut e: i32 = -14;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        m &= 0x03ff;
        let f_exp = ((e + 127) as u32) << 23;
        f32::from_bits(sign | f_exp | (m << 13))
    } else if exp == 31 {
        let f_mant = if mant == 0 { 0 } else { (mant << 13) | 0x0040_0000 };
        f32::from_bits(sign | 0x7f80_0000 | f_mant)
    } else {
        let f_exp = (exp + (127 - 15)) << 23;
        f32::from_bits(sign | f_exp | (mant << 13))
    }
}

/// IEEE-754 binary32 -> binary16 conversion (round-to-nearest-even).
#[inline]
pub fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;
    if exp == 255 {
        return sign | 0x7c00 | if mant != 0 { 0x0200 } else { 0 };
    }
    let h_exp = exp - 127 + 15;
    if h_exp >= 31 {
        return sign | 0x7c00;
    }
    if h_exp <= 0 {
        if h_exp < -10 {
            return sign;
        }
        let m = (mant | 0x0080_0000) >> (1 - h_exp);
        let round = (m & 0x1000) != 0 && ((m & 0x0fff) != 0 || (m & 0x2000) != 0);
        return sign | (((m >> 13) as u16).saturating_add(u16::from(round)));
    }
    let half_mant = mant >> 13;
    let rem = mant & 0x1fff;
    let round = rem > 0x1000 || (rem == 0x1000 && (half_mant & 1) != 0);
    let raw = ((h_exp as u16) << 10) | (half_mant as u16);
    sign | raw.saturating_add(u16::from(round))
}

/// Exact bfloat16 -> binary32 widening conversion.
#[inline]
pub fn bf16_to_f32(bits: u16) -> f32 {
    f32::from_bits((bits as u32) << 16)
}

/// bfloat16 conversion from binary32 (round-to-nearest-even).
#[inline]
pub fn f32_to_bf16(v: f32) -> u16 {
    let bits = v.to_bits();
    if (bits & 0x7f80_0000) == 0x7f80_0000 && (bits & 0x007f_ffff) != 0 {
        return ((bits >> 16) as u16) | 0x0040;
    }
    let lsb = (bits >> 16) & 1;
    let rounded = bits.wrapping_add(0x7fff + lsb);
    (rounded >> 16) as u16
}

/// 1. Tiled FP16/BF16 -> FP32 Matrix-Core GEMM (`C[M,N] = A[M,K] * B[K,N]`).
pub fn tiled_gemm_f16_bf16_f32(
    a: &[u16],
    b: &[u16],
    m: usize,
    n: usize,
    k: usize,
    mode: u32,
    tile: usize,
) -> Vec<f32> {
    let mut c = vec![0.0f32; m * n];
    let t = tile.max(1);
    let decode = if mode == GEMM_MODE_BF16 {
        bf16_to_f32
    } else {
        f16_to_f32
    };
    let mut ti = 0usize;
    while ti < m {
        let i_end = (ti + t).min(m);
        let mut tj = 0usize;
        while tj < n {
            let j_end = (tj + t).min(n);
            let mut tk = 0usize;
            while tk < k {
                let k_end = (tk + t).min(k);
                for i in ti..i_end {
                    let a_row = i * k;
                    let c_row = i * n;
                    for kk in tk..k_end {
                        let a_val = decode(a[a_row + kk]);
                        let b_row = kk * n;
                        for j in tj..j_end {
                            c[c_row + j] += a_val * decode(b[b_row + j]);
                        }
                    }
                }
                tk += t;
            }
            tj += t;
        }
        ti += t;
    }
    c
}

/// 2. Work-efficient Blelloch parallel prefix-scan (exclusive or inclusive).
pub fn blelloch_scan_u32(input: &[u32], inclusive: bool) -> Vec<u32> {
    let n = input.len();
    if n == 0 {
        return Vec::new();
    }
    let m = n.next_power_of_two();
    let mut buf = vec![0u32; m];
    buf[..n].copy_from_slice(input);

    // Up-sweep (reduce) phase
    let mut d = 1usize;
    while d < m {
        let step = d * 2;
        let mut i = 0usize;
        while i < m {
            let right = i + step - 1;
            let left = i + d - 1;
            buf[right] = buf[right].wrapping_add(buf[left]);
            i += step;
        }
        d = step;
    }

    // Clear root for exclusive scan
    buf[m - 1] = 0;

    // Down-sweep phase
    let mut d = m / 2;
    while d >= 1 {
        let step = d * 2;
        let mut i = 0usize;
        while i < m {
            let left_idx = i + d - 1;
            let right_idx = i + step - 1;
            let tmp = buf[left_idx];
            buf[left_idx] = buf[right_idx];
            buf[right_idx] = buf[right_idx].wrapping_add(tmp);
            i += step;
        }
        if d == 1 {
            break;
        }
        d /= 2;
    }

    if inclusive {
        for (o, &x) in buf[..n].iter_mut().zip(input.iter()) {
            *o = o.wrapping_add(x);
        }
    }
    buf.truncate(n);
    buf
}

/// 3. Parallel 8-bit LSB-stable radix-sort pass (256-bin histogram + exclusive scan + scatter).
pub fn radix_sort_pass_u32(input: &[u32], shift: u32) -> Vec<u32> {
    let n = input.len();
    let mut hist = [0usize; 256];
    let eff_shift = shift & 31;
    for &x in input {
        let digit = ((x >> eff_shift) & 0xff) as usize;
        hist[digit] += 1;
    }
    // Exclusive prefix-sum over 256 histogram bins
    let mut offsets = [0usize; 256];
    let mut running = 0usize;
    for bin in 0..256 {
        offsets[bin] = running;
        running += hist[bin];
    }
    // Stable scatter
    let mut out = vec![0u32; n];
    for &x in input {
        let digit = ((x >> eff_shift) & 0xff) as usize;
        let dst = offsets[digit];
        offsets[digit] = dst + 1;
        out[dst] = x;
    }
    out
}

/// 4. Online-softmax FlashAttention tiled kernel (`O = softmax(Q K^T * scale) V`).
#[allow(clippy::too_many_arguments)]
pub fn flash_attention_tile_f32(
    q: &[f32],
    k: &[f32],
    v: &[f32],
    seq_q: usize,
    seq_kv: usize,
    head_dim: usize,
    scale: f32,
    tile_kv: usize,
    causal: bool,
) -> Vec<f32> {
    let mut out = vec![0.0f32; seq_q * head_dim];
    let b_kv = tile_kv.max(1);
    let mut scores = vec![0.0f32; b_kv];
    let mut acc = vec![0.0f32; head_dim];

    for i in 0..seq_q {
        let q_row = &q[i * head_dim..(i + 1) * head_dim];
        let mut m_i = f32::NEG_INFINITY;
        let mut l_i = 0.0f32;
        acc.fill(0.0);

        let mut j0 = 0usize;
        while j0 < seq_kv {
            let j_end = (j0 + b_kv).min(seq_kv);
            let tile_len = j_end - j0;

            let mut m_ij = f32::NEG_INFINITY;
            for t in 0..tile_len {
                let j = j0 + t;
                if causal && j > i {
                    scores[t] = f32::NEG_INFINITY;
                    continue;
                }
                let k_row = &k[j * head_dim..(j + 1) * head_dim];
                let mut dot = 0.0f32;
                for d in 0..head_dim {
                    dot += q_row[d] * k_row[d];
                }
                let s = dot * scale;
                scores[t] = s;
                if s > m_ij {
                    m_ij = s;
                }
            }

            if m_ij.is_finite() {
                let m_new = m_i.max(m_ij);
                let alpha = if m_i.is_finite() {
                    (m_i - m_new).exp()
                } else {
                    0.0
                };
                let mut l_ij = 0.0f32;
                for d in 0..head_dim {
                    acc[d] *= alpha;
                }
                for t in 0..tile_len {
                    let s = scores[t];
                    if s.is_finite() {
                        let p = (s - m_new).exp();
                        l_ij += p;
                        let v_row = &v[(j0 + t) * head_dim..(j0 + t + 1) * head_dim];
                        for d in 0..head_dim {
                            acc[d] += p * v_row[d];
                        }
                    }
                }
                l_i = l_i * alpha + l_ij;
                m_i = m_new;
            }
            j0 += b_kv;
        }

        let o_row = &mut out[i * head_dim..(i + 1) * head_dim];
        if l_i > 0.0 {
            let inv_l = 1.0 / l_i;
            for d in 0..head_dim {
                o_row[d] = acc[d] * inv_l;
            }
        }
    }
    out
}

const SHA256_IV: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// 5. FIPS 180-4 SHA-256 single 64-byte block compression from standard IV.
pub fn sha256_compress_block(block: &[u8; 64]) -> [u8; 32] {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = SHA256_IV;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    let state = [
        SHA256_IV[0].wrapping_add(a),
        SHA256_IV[1].wrapping_add(b),
        SHA256_IV[2].wrapping_add(c),
        SHA256_IV[3].wrapping_add(d),
        SHA256_IV[4].wrapping_add(e),
        SHA256_IV[5].wrapping_add(f),
        SHA256_IV[6].wrapping_add(g),
        SHA256_IV[7].wrapping_add(h),
    ];
    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Parallel SHA-256 block hashing across `n_blocks` independent 64-byte blocks.
pub fn sha256_blocks(input: &[u8], n_blocks: usize) -> Vec<u8> {
    let mut out = vec![0u8; n_blocks * 32];
    for blk in 0..n_blocks {
        let block: [u8; 64] = input[blk * 64..(blk + 1) * 64].try_into().unwrap();
        let digest = sha256_compress_block(&block);
        out[blk * 32..(blk + 1) * 32].copy_from_slice(&digest);
    }
    out
}

/// Pad a short message (`<= 55` bytes) into a single 64-byte FIPS 180-4 SHA-256 block.
pub fn sha256_pad_single_block(msg: &[u8]) -> [u8; 64] {
    assert!(msg.len() <= 55, "single SHA-256 block supports <= 55 bytes");
    let mut block = [0u8; 64];
    block[..msg.len()].copy_from_slice(msg);
    block[msg.len()] = 0x80;
    let bit_len = (msg.len() as u64) * 8;
    block[56..64].copy_from_slice(&bit_len.to_be_bytes());
    block
}
