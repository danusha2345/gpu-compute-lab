//! Pure `#![no_std]` Two-Pass NVENC rate-control, Lookahead queue, and Adaptive B-frame
//! GOP reorder planner for DaVinci Resolve Studio 21 video pipelines.
//!
//! Features:
//! - Two-Pass (`FULL` / `QUARTER`) VBR/CBR rate-control state machine with HRD/VBV buffer
//!   fullness tracking, QP delta clamping, and Q8 fixed-point complexity weighting.
//! - Fixed-capacity (`1..=32`) lookahead queue with scene-cut and motion-score analysis.
//! - Adaptive B-frame GOP reorder planner (display-order -> decode-order POC/DTS/PTS,
//!   non-reference P-frame marking, weighted prediction, and Spatial/Temporal AQ `1..=15` validation).

pub const MULTI_PASS_DISABLED: u32 = 0;
pub const MULTI_PASS_QUARTER_RES: u32 = 1;
pub const MULTI_PASS_FULL_RES: u32 = 2;

pub const RC_MODE_CONSTQP: u32 = 0;
pub const RC_MODE_VBR: u32 = 1;
pub const RC_MODE_CBR: u32 = 2;

pub const PIC_TYPE_P: u32 = 0;
pub const PIC_TYPE_B: u32 = 1;
pub const PIC_TYPE_I: u32 = 2;
pub const PIC_TYPE_IDR: u32 = 3;

pub const MAX_LOOKAHEAD_DEPTH: usize = 32;
pub const MAX_BFRAMES: u32 = 4;
pub const AQ_STRENGTH_MIN: u8 = 1;
pub const AQ_STRENGTH_MAX: u8 = 15;

pub const DEFAULT_MIN_QP: i32 = 10;
pub const DEFAULT_MAX_QP: i32 = 51;
pub const DEFAULT_MAX_QP_DELTA: i32 = 4;

/// Scene-cut threshold on a `0..=255` normalized score.
pub const SCENE_CUT_THRESHOLD: u8 = 180;
/// High-motion threshold above which adaptive B-frame count is reduced.
pub const HIGH_MOTION_THRESHOLD: u8 = 160;

/// Parsed Two-Pass / Lookahead / AQ / Weighted-Prediction configuration from `NV_ENC_CONFIG`
/// and `NV_ENC_INITIALIZE_PARAMS`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nvenc2PassConfig {
    /// `0=DISABLED`, `1=QUARTER_RES`, `2=FULL_RES`.
    pub multi_pass: u32,
    /// `0=CONSTQP`, `1=VBR`, `2=CBR`.
    pub rc_mode: u32,
    pub avg_bitrate: u32,
    pub max_bitrate: u32,
    pub vbv_buffer_size: u32,
    pub vbv_initial_delay: u32,
    pub gop_length: u32,
    /// `1 = IPPP`, `2 = IBP`, `3 = IBBP`, `4 = IBBBP`, `5 = IBBBBP`.
    pub frame_interval_p: i32,
    pub lookahead_depth: u16,
    pub enable_lookahead: u8,
    pub adaptive_bframes: u8,
    pub enable_spatial_aq: u8,
    pub aq_strength: u8,
    pub enable_temporal_aq: u8,
    pub enable_weighted_pred: u8,
    pub enable_non_ref_p: u8,
    pub strict_gop: u8,
    pub min_qp: i8,
    pub max_qp: i8,
}

impl Nvenc2PassConfig {
    pub const fn default_1pass() -> Self {
        Self {
            multi_pass: MULTI_PASS_DISABLED,
            rc_mode: RC_MODE_CONSTQP,
            avg_bitrate: 0,
            max_bitrate: 0,
            vbv_buffer_size: 0,
            vbv_initial_delay: 0,
            gop_length: 30,
            frame_interval_p: 1,
            lookahead_depth: 0,
            enable_lookahead: 0,
            adaptive_bframes: 0,
            enable_spatial_aq: 0,
            aq_strength: 8,
            enable_temporal_aq: 0,
            enable_weighted_pred: 0,
            enable_non_ref_p: 0,
            strict_gop: 0,
            min_qp: DEFAULT_MIN_QP as i8,
            max_qp: DEFAULT_MAX_QP as i8,
        }
    }

    /// Maximum number of consecutive B-frames (`0..=4`) derived from `frame_interval_p`.
    #[inline]
    pub const fn max_bframes(&self) -> u32 {
        if self.frame_interval_p <= 1 {
            0
        } else {
            let b = (self.frame_interval_p - 1) as u32;
            if b > MAX_BFRAMES { MAX_BFRAMES } else { b }
        }
    }
}

/// Validates Spatial/Temporal AQ strength (`1..=15` when enabled).
#[inline]
pub const fn validate_aq_strength(enable_spatial_aq: bool, aq_strength: u8) -> bool {
    if !enable_spatial_aq {
        true
    } else {
        aq_strength >= AQ_STRENGTH_MIN && aq_strength <= AQ_STRENGTH_MAX
    }
}

/// Validates a complete `Nvenc2PassConfig`.
pub const fn validate_2pass_config(cfg: &Nvenc2PassConfig) -> bool {
    if cfg.multi_pass > MULTI_PASS_FULL_RES {
        return false;
    }
    if cfg.rc_mode > RC_MODE_CBR {
        return false;
    }
    if cfg.enable_lookahead != 0
        && (cfg.lookahead_depth == 0 || cfg.lookahead_depth as usize > MAX_LOOKAHEAD_DEPTH)
    {
        return false;
    }
    if cfg.frame_interval_p < 0 || cfg.frame_interval_p > (MAX_BFRAMES as i32 + 1) {
        return false;
    }
    if !validate_aq_strength(cfg.enable_spatial_aq != 0, cfg.aq_strength) {
        return false;
    }
    // Temporal AQ requires Lookahead or B-frame/P-frame temporal structure; always allow when 0/1.
    if cfg.enable_temporal_aq > 1 || cfg.enable_weighted_pred > 1 || cfg.enable_non_ref_p > 1 {
        return false;
    }
    if cfg.min_qp < 0 || cfg.max_qp > 51 || cfg.min_qp > cfg.max_qp {
        return false;
    }
    if cfg.multi_pass != MULTI_PASS_DISABLED
        && (cfg.rc_mode == RC_MODE_VBR || cfg.rc_mode == RC_MODE_CBR)
        && cfg.avg_bitrate == 0
    {
        return false;
    }
    true
}

/// Parses Resolve Studio / NVENC v12.2 `NV_ENC_CONFIG` extended RC fields (`>= 0x90` bytes)
/// plus `enable_weighted_pred` from `NV_ENC_INITIALIZE_PARAMS`.
///
/// If `cfg_bytes.len() < 0x90`, gracefully parses the available prefix and leaves
/// unpopulated extended fields at safe defaults.
pub fn parse_nvenc_2pass_config(
    cfg_bytes: &[u8],
    enable_weighted_pred: bool,
    out: &mut Nvenc2PassConfig,
) -> bool {
    *out = Nvenc2PassConfig::default_1pass();
    out.enable_weighted_pred = u8::from(enable_weighted_pred);
    if cfg_bytes.len() < 0x40 {
        return false;
    }
    let rd_u32 = |off: usize| -> u32 {
        u32::from_le_bytes([
            cfg_bytes[off],
            cfg_bytes[off + 1],
            cfg_bytes[off + 2],
            cfg_bytes[off + 3],
        ])
    };
    let gop = rd_u32(0x14);
    out.gop_length = if gop == u32::MAX || gop == 0 { 30 } else { gop };
    let fip = rd_u32(0x18) as i32;
    out.frame_interval_p = if fip <= 0 {
        1
    } else if fip > (MAX_BFRAMES as i32 + 1) {
        MAX_BFRAMES as i32 + 1
    } else {
        fip
    };
    out.rc_mode = rd_u32(0x2C);
    out.avg_bitrate = rd_u32(0x3C);

    if cfg_bytes.len() >= 0x4C {
        out.max_bitrate = rd_u32(0x40);
        out.vbv_buffer_size = rd_u32(0x44);
        out.vbv_initial_delay = rd_u32(0x48);
    }
    if cfg_bytes.len() >= 0x50 {
        let bf = rd_u32(0x4C);
        let enable_min_qp = (bf & (1 << 0)) != 0;
        let enable_max_qp = (bf & (1 << 1)) != 0;
        let enable_aq = (bf & (1 << 3)) != 0;
        let enable_la = (bf & (1 << 5)) != 0;
        let disable_badapt = (bf & (1 << 7)) != 0;
        let enable_taq = (bf & (1 << 8)) != 0;
        let enable_non_ref_p = (bf & (1 << 10)) != 0;
        let strict_gop = (bf & (1 << 11)) != 0;
        let aq_str = ((bf >> 12) & 0x0F) as u8;

        out.enable_spatial_aq = u8::from(enable_aq);
        // NVENC convention: aqStrength == 0 with enableAQ == 1 means auto (default 8).
        out.aq_strength = if enable_aq && aq_str == 0 { 8 } else { aq_str };
        out.enable_lookahead = u8::from(enable_la);
        out.adaptive_bframes = u8::from(!disable_badapt && out.frame_interval_p > 1);
        out.enable_temporal_aq = u8::from(enable_taq);
        out.enable_non_ref_p = u8::from(enable_non_ref_p);
        out.strict_gop = u8::from(strict_gop);

        if enable_min_qp && cfg_bytes.len() >= 0x5C {
            let mq = rd_u32(0x50).min(51) as i8;
            out.min_qp = mq;
        }
        if enable_max_qp && cfg_bytes.len() >= 0x68 {
            let xq = rd_u32(0x5C).min(51) as i8;
            if xq >= out.min_qp {
                out.max_qp = xq;
            }
        }
    }
    if cfg_bytes.len() >= 0x84 {
        let la_depth = u16::from_le_bytes([cfg_bytes[0x82], cfg_bytes[0x83]]);
        if out.enable_lookahead != 0 {
            out.lookahead_depth = la_depth.clamp(1, MAX_LOOKAHEAD_DEPTH as u16);
        } else {
            out.lookahead_depth = 0;
        }
    }
    if cfg_bytes.len() >= 0x90 {
        let mp = rd_u32(0x8C);
        out.multi_pass = if mp <= MULTI_PASS_FULL_RES {
            mp
        } else {
            MULTI_PASS_FULL_RES
        };
    }

    validate_2pass_config(out)
}

/// Two-Pass (`FULL` / `QUARTER`) VBR/CBR rate-control state machine.
///
/// Uses a standard HRD/VBV decoder-buffer model:
/// - Before each frame is encoded, the buffer refills by `target_frame_bits` (capped at `vbv_buffer_size`).
/// - After encoding a frame of `actual_bits`, the buffer drains by `actual_bits` (clamped at 0).
/// - Low VBV fullness (< 35%) raises QP to prevent underflow; high fullness (> 75%) lowers QP.
/// - Pass-1 complexity (`complexity_q8`, Q8 fixed-point where `256 = 1.0x`) modulates QP
///   relative to the running average complexity (`avg_complexity_q8`), with delta clamped to
///   `[-max_qp_delta, +max_qp_delta]`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwoPassRcState {
    pub multi_pass: u32,
    pub rc_mode: u32,
    pub avg_bitrate: u32,
    pub max_bitrate: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub vbv_buffer_size: u64,
    pub vbv_fullness_bits: u64,
    pub target_frame_bits: u64,
    pub total_encoded_bits: u64,
    pub frames_encoded: u64,
    pub avg_complexity_q8: u32,
    pub base_qp: i32,
    pub cur_qp: i32,
    pub min_qp: i32,
    pub max_qp: i32,
    pub max_qp_delta: i32,
    pub aq_strength: u8,
    pub enable_temporal_aq: u8,
    pub enable_weighted_pred: u8,
    pub _pad: u8,
}

impl TwoPassRcState {
    /// Initializes the Two-Pass rate-control state machine from config and stream geometry.
    pub fn init(cfg: &Nvenc2PassConfig, width: i32, height: i32, fps_num: u32, fps_den: u32) -> Self {
        let fn_u = if fps_num > 0 { fps_num } else { 30 };
        let fd_u = if fps_den > 0 { fps_den } else { 1 };
        let avg_br = if cfg.avg_bitrate > 0 {
            cfg.avg_bitrate
        } else {
            // Sensible fallback if caller left avg_bitrate == 0
            8_000_000
        };
        let max_br = if cfg.max_bitrate >= avg_br {
            cfg.max_bitrate
        } else if cfg.rc_mode == RC_MODE_CBR {
            avg_br
        } else {
            avg_br.saturating_add(avg_br / 2)
        };
        // Default VBV buffer = 1 second of avg_bitrate (CBR) or 2 seconds (VBR)
        let vbv_buf: u64 = if cfg.vbv_buffer_size > 0 {
            cfg.vbv_buffer_size as u64
        } else if cfg.rc_mode == RC_MODE_CBR {
            avg_br as u64
        } else {
            (avg_br as u64) * 2
        };
        let vbv_init: u64 = if cfg.vbv_initial_delay > 0 && (cfg.vbv_initial_delay as u64) <= vbv_buf {
            cfg.vbv_initial_delay as u64
        } else {
            (vbv_buf * 3) / 4
        };
        let target_bits = ((avg_br as u64) * (fd_u as u64)) / (fn_u as u64);
        let init_qp = crate::rc::init_qp_from_bitrate(avg_br, fn_u, fd_u, width, height);
        let min_q = (cfg.min_qp as i32).clamp(0, 51);
        let max_q = (cfg.max_qp as i32).clamp(min_q, 51);
        let clamped_init = init_qp.clamp(min_q, max_q);

        Self {
            multi_pass: cfg.multi_pass,
            rc_mode: cfg.rc_mode,
            avg_bitrate: avg_br,
            max_bitrate: max_br,
            fps_num: fn_u,
            fps_den: fd_u,
            vbv_buffer_size: vbv_buf.max(target_bits.max(1)),
            vbv_fullness_bits: vbv_init,
            target_frame_bits: target_bits.max(1),
            total_encoded_bits: 0,
            frames_encoded: 0,
            avg_complexity_q8: 256,
            base_qp: clamped_init,
            cur_qp: clamped_init,
            min_qp: min_q,
            max_qp: max_q,
            max_qp_delta: DEFAULT_MAX_QP_DELTA,
            aq_strength: cfg.aq_strength,
            enable_temporal_aq: cfg.enable_temporal_aq,
            enable_weighted_pred: cfg.enable_weighted_pred,
            _pad: 0,
        }
    }

    /// Computes the target bit budget and recommended QP for the next frame using
    /// Pass-1 complexity (`complexity_q8`, Q8 where `256 = 1.0x`) and current VBV fullness.
    pub fn plan_frame_qp(&self, complexity_q8: u32, pic_type: u32) -> (u64, i32) {
        if self.rc_mode == RC_MODE_CONSTQP {
            return (self.target_frame_bits, self.cur_qp);
        }
        let cx = complexity_q8.clamp(64, 1024) as u64;
        let avg_cx = self.avg_complexity_q8.clamp(64, 1024) as u64;

        // Complexity ratio in Q8 (256 = 1.0x)
        let raw_ratio_q8 = (cx * 256) / avg_cx;
        // Quarter-res pass-1 damps extreme complexity swings (75% weight); full-res uses 100%.
        let eff_ratio_q8 = match self.multi_pass {
            MULTI_PASS_FULL_RES => raw_ratio_q8,
            MULTI_PASS_QUARTER_RES => (raw_ratio_q8 * 3 + 256) / 4,
            _ => (raw_ratio_q8 + 256) / 2,
        };

        // Picture-type bit weight: IDR/I get 1.5x, P gets 1.0x, B gets 0.7x.
        let pic_weight_q8: u64 = match pic_type {
            PIC_TYPE_IDR | PIC_TYPE_I => 384,
            PIC_TYPE_B => 179,
            _ => 256,
        };

        let mut budget_bits = (self.target_frame_bits * eff_ratio_q8 * pic_weight_q8) / (256 * 256);

        // Cap per-frame budget by max_bitrate / fps * 2 and VBV safety margin (60% of current fullness)
        let max_frame_bits =
            ((self.max_bitrate as u64) * (self.fps_den as u64) * 2) / (self.fps_num as u64);
        if budget_bits > max_frame_bits {
            budget_bits = max_frame_bits;
        }
        let vbv_cap = (self.vbv_fullness_bits * 60) / 100;
        if vbv_cap > 0 && budget_bits > vbv_cap {
            budget_bits = vbv_cap;
        }
        budget_bits = budget_bits.max(self.target_frame_bits / 4).max(1);

        // Compute QP delta from VBV fullness + complexity ratio + pic type
        let mut delta: i32 = 0;

        // VBV fullness pressure (percent 0..=100)
        let fill_pct = (self.vbv_fullness_bits * 100) / self.vbv_buffer_size;
        if fill_pct < 20 {
            delta += 4;
        } else if fill_pct < 35 {
            delta += 2;
        } else if fill_pct < 45 {
            delta += 1;
        } else if fill_pct > 85 {
            delta -= 2;
        } else if fill_pct > 75 {
            delta -= 1;
        }

        // Complexity weighting: higher complexity -> slightly higher QP in CBR, slightly lower in VBR
        // (VBR spends extra bits on complex scenes; CBR holds bit budget tight).
        if self.rc_mode == RC_MODE_CBR {
            if eff_ratio_q8 > 350 {
                delta += 2;
            } else if eff_ratio_q8 > 290 {
                delta += 1;
            } else if eff_ratio_q8 < 180 {
                delta -= 1;
            }
        } else {
            // VBR: allow lower QP on high-complexity scenes if VBV has headroom (> 50%)
            if eff_ratio_q8 > 320 && fill_pct > 50 {
                delta -= 1;
            } else if eff_ratio_q8 < 180 {
                delta += 1;
            }
        }

        // Picture-type QP offset: IDR/I sharper (-2), B slightly coarser (+2)
        match pic_type {
            PIC_TYPE_IDR | PIC_TYPE_I => delta -= 2,
            PIC_TYPE_B => delta += 2,
            _ => {}
        }

        // Clamp QP delta to [-max_qp_delta, +max_qp_delta]
        let clamped_delta = delta.clamp(-self.max_qp_delta, self.max_qp_delta);
        let next_qp = (self.cur_qp + clamped_delta).clamp(self.min_qp, self.max_qp);
        (budget_bits, next_qp)
    }

    /// Updates the rate-control state after a frame has been encoded with `actual_bits`
    /// and `complexity_q8`. Returns the updated base QP for the next frame.
    pub fn commit_frame(&mut self, actual_bits: u64, complexity_q8: u32, is_intra: bool) -> i32 {
        self.total_encoded_bits = self.total_encoded_bits.saturating_add(actual_bits);
        self.frames_encoded = self.frames_encoded.saturating_add(1);

        // Exponential moving average of complexity (alpha = 1/8)
        let cx = complexity_q8.clamp(64, 1024);
        self.avg_complexity_q8 = ((self.avg_complexity_q8 * 7) + cx) / 8;

        if self.rc_mode == RC_MODE_CONSTQP {
            return self.cur_qp;
        }

        // Update HRD/VBV buffer fullness: refill by target_frame_bits, drain by actual_bits.
        let refilled = self
            .vbv_fullness_bits
            .saturating_add(self.target_frame_bits)
            .min(self.vbv_buffer_size);
        self.vbv_fullness_bits = refilled.saturating_sub(actual_bits);

        // Adjust cur_qp with clamped delta
        let mut step: i32 = 0;
        let fill_pct = (self.vbv_fullness_bits * 100) / self.vbv_buffer_size;
        if actual_bits * 100 > self.target_frame_bits * 125 || fill_pct < 30 {
            step += if fill_pct < 15 { 2 } else { 1 };
        } else if actual_bits * 100 < self.target_frame_bits * 75 && fill_pct > 65 {
            step -= 1;
        }
        // Intra frames naturally spend more bits; avoid over-reacting on a single IDR
        if is_intra && step > 1 {
            step = 1;
        }
        let clamped = step.clamp(-self.max_qp_delta, self.max_qp_delta);
        self.cur_qp = (self.cur_qp + clamped).clamp(self.min_qp, self.max_qp);
        self.cur_qp
    }
}

/// Single frame entry in the Lookahead queue (display order).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookaheadEntry {
    pub display_order: u64,
    pub pts: i64,
    pub complexity_q8: u32,
    pub scene_cut_score: u8,
    pub motion_score: u8,
    pub force_idr: u8,
    pub _pad: u8,
}

impl LookaheadEntry {
    pub const EMPTY: Self = Self {
        display_order: 0,
        pts: 0,
        complexity_q8: 256,
        scene_cut_score: 0,
        motion_score: 0,
        force_idr: 0,
        _pad: 0,
    };
}

/// Planned frame emitted in decode order by the Adaptive B-frame GOP reorder planner.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedFrame {
    pub display_order: u64,
    pub decode_order: u64,
    pub pts: i64,
    pub dts: i64,
    pub poc: i32,
    pub pic_type: u32,
    pub qp_offset: i32,
    pub is_reference: u8,
    pub is_non_ref_p: u8,
    pub use_weighted_pred: u8,
    pub _pad: u8,
}

impl PlannedFrame {
    pub const EMPTY: Self = Self {
        display_order: 0,
        decode_order: 0,
        pts: 0,
        dts: 0,
        poc: 0,
        pic_type: PIC_TYPE_P,
        qp_offset: 0,
        is_reference: 1,
        is_non_ref_p: 0,
        use_weighted_pred: 0,
        _pad: 0,
    };
}

/// Fixed-capacity (`1..=32`) `#![no_std]` Lookahead queue + Adaptive B-frame GOP reorder planner.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LookaheadPlanner {
    pub entries: [LookaheadEntry; MAX_LOOKAHEAD_DEPTH],
    pub head: usize,
    pub count: usize,
    pub depth: usize,
    pub gop_length: u32,
    pub max_bframes: u32,
    pub adaptive_bframes: u8,
    pub enable_non_ref_p: u8,
    pub enable_weighted_pred: u8,
    pub aq_strength: u8,
    pub next_decode_order: u64,
    pub gop_start_display: u64,
    pub p_counter: u32,
    pub _pad: u32,
}

impl LookaheadPlanner {
    /// Creates a new lookahead planner configured from `Nvenc2PassConfig`.
    pub const fn new(cfg: &Nvenc2PassConfig) -> Self {
        let depth = if cfg.enable_lookahead != 0 && cfg.lookahead_depth > 0 {
            let d = cfg.lookahead_depth as usize;
            if d > MAX_LOOKAHEAD_DEPTH {
                MAX_LOOKAHEAD_DEPTH
            } else {
                d
            }
        } else {
            1
        };
        let gop = if cfg.gop_length == 0 { 30 } else { cfg.gop_length };
        Self {
            entries: [LookaheadEntry::EMPTY; MAX_LOOKAHEAD_DEPTH],
            head: 0,
            count: 0,
            depth,
            gop_length: gop,
            max_bframes: cfg.max_bframes(),
            adaptive_bframes: cfg.adaptive_bframes,
            enable_non_ref_p: cfg.enable_non_ref_p,
            enable_weighted_pred: cfg.enable_weighted_pred,
            aq_strength: cfg.aq_strength,
            next_decode_order: 0,
            gop_start_display: 0,
            p_counter: 0,
            _pad: 0,
        }
    }

    /// Pushes a display-order frame into the lookahead queue. Returns `false` if full.
    pub fn push(&mut self, entry: LookaheadEntry) -> bool {
        if self.count >= MAX_LOOKAHEAD_DEPTH {
            return false;
        }
        let idx = (self.head + self.count) % MAX_LOOKAHEAD_DEPTH;
        self.entries[idx] = entry;
        self.count += 1;
        true
    }

    #[inline]
    fn peek(&self, offset: usize) -> LookaheadEntry {
        self.entries[(self.head + offset) % MAX_LOOKAHEAD_DEPTH]
    }

    fn pop(&mut self) -> Option<LookaheadEntry> {
        if self.count == 0 {
            return None;
        }
        let e = self.entries[self.head];
        self.head = (self.head + 1) % MAX_LOOKAHEAD_DEPTH;
        self.count -= 1;
        Some(e)
    }

    /// Returns `true` when the queue has buffered enough frames to plan the next mini-GOP
    /// (or when `flush == true` and at least 1 frame remains).
    #[inline]
    pub const fn ready(&self, flush: bool) -> bool {
        if flush {
            self.count > 0
        } else {
            self.count >= self.depth && self.count > self.max_bframes as usize
        }
    }

    /// Plans the next mini-GOP from the lookahead queue into `out` in **decode order**.
    ///
    /// Returns the number of `PlannedFrame`s written to `out` (`0` if more frames are needed).
    /// - Reorders display-order `[B0, B1, ..., P_anchor]` into decode-order `[P_anchor, B0, B1, ...]`.
    /// - Adapts B-frame count downward on high motion or scene cuts when `adaptive_bframes != 0`.
    /// - Marks alternating P-frames as non-reference (`is_non_ref_p = 1`) when `enable_non_ref_p != 0`
    ///   and no B-frames depend on them.
    pub fn plan_next_minigop(&mut self, flush: bool, out: &mut [PlannedFrame]) -> usize {
        if !self.ready(flush) || out.is_empty() {
            return 0;
        }

        let first = self.peek(0);
        let dist_in_gop = first.display_order.saturating_sub(self.gop_start_display);
        let is_idr = self.next_decode_order == 0
            || first.force_idr != 0
            || first.scene_cut_score >= SCENE_CUT_THRESHOLD
            || dist_in_gop >= self.gop_length as u64;

        if is_idr {
            let e = self.pop().unwrap();
            self.gop_start_display = e.display_order;
            self.p_counter = 0;
            let dec = self.next_decode_order;
            self.next_decode_order += 1;
            out[0] = PlannedFrame {
                display_order: e.display_order,
                decode_order: dec,
                pts: e.pts,
                dts: dec as i64,
                poc: 0,
                pic_type: PIC_TYPE_IDR,
                qp_offset: -2,
                is_reference: 1,
                is_non_ref_p: 0,
                use_weighted_pred: 0,
                _pad: 0,
            };
            return 1;
        }

        // Determine how many B-frames to place before the next P anchor.
        let avail_for_b = (self.count - 1).min(self.max_bframes as usize);
        let mut num_b = 0usize;
        for k in 0..avail_for_b {
            let cand = self.peek(k);
            let next_e = self.peek(k + 1);
            // Stop before a forced IDR, scene cut, or GOP boundary
            let cand_dist = cand.display_order.saturating_sub(self.gop_start_display);
            let next_dist = next_e.display_order.saturating_sub(self.gop_start_display);
            if cand.force_idr != 0
                || cand.scene_cut_score >= SCENE_CUT_THRESHOLD
                || cand_dist >= self.gop_length as u64
            {
                break;
            }
            if next_e.force_idr != 0
                || next_e.scene_cut_score >= SCENE_CUT_THRESHOLD
                || next_dist >= self.gop_length as u64
            {
                // Cannot use an upcoming IDR as P-anchor in a closed GOP
                break;
            }
            if self.adaptive_bframes != 0 && cand.motion_score >= HIGH_MOTION_THRESHOLD {
                // High motion: adaptively reduce B-frame run
                break;
            }
            num_b += 1;
        }

        let needed = num_b + 1;
        if out.len() < needed {
            return 0;
        }

        // Pop the `num_b` B-frames followed by the P-anchor (display order).
        let mut b_buf = [LookaheadEntry::EMPTY; MAX_BFRAMES as usize];
        for b_slot in b_buf.iter_mut().take(num_b) {
            *b_slot = self.pop().unwrap();
        }
        let anchor = self.pop().unwrap();

        // Emit P-anchor first (decode order)
        let anchor_dec = self.next_decode_order;
        self.next_decode_order += 1;
        self.p_counter += 1;

        // Non-reference P-frame marking: safe when no B-frames depend on this P-frame
        // and we are on an odd P-frame in a non-ref-P enabled stream.
        let non_ref_p = self.enable_non_ref_p != 0 && num_b == 0 && (self.p_counter & 1) == 1;
        let anchor_poc = ((anchor.display_order - self.gop_start_display) * 2) as i32;
        out[0] = PlannedFrame {
            display_order: anchor.display_order,
            decode_order: anchor_dec,
            pts: anchor.pts,
            dts: anchor_dec as i64,
            poc: anchor_poc,
            pic_type: PIC_TYPE_P,
            qp_offset: if non_ref_p { 1 } else { 0 },
            is_reference: u8::from(!non_ref_p),
            is_non_ref_p: u8::from(non_ref_p),
            use_weighted_pred: self.enable_weighted_pred,
            _pad: 0,
        };

        // Emit B-frames in decode order after the anchor (DTS advances monotonically,
        // while PTS/POC reflect their earlier display positions).
        for (idx, b) in b_buf.iter().take(num_b).enumerate() {
            let b_dec = self.next_decode_order;
            self.next_decode_order += 1;
            let b_poc = ((b.display_order - self.gop_start_display) * 2) as i32;
            out[1 + idx] = PlannedFrame {
                display_order: b.display_order,
                decode_order: b_dec,
                pts: b.pts,
                dts: b_dec as i64,
                poc: b_poc,
                pic_type: PIC_TYPE_B,
                qp_offset: 2,
                is_reference: 0,
                is_non_ref_p: 0,
                use_weighted_pred: 0,
                _pad: 0,
            };
        }

        needed
    }

    /// Synchronous 1-in-1-out frame planner for callers that immediately lock the output
    /// bitstream after each `nvEncEncodePicture` call (e.g. Resolve Deliver synchronous mode).
    ///
    /// Classifies each frame as `IDR`, `P`, or `B` according to `gop_length`, `max_bframes`,
    /// `adaptive_bframes`, `enable_non_ref_p`, `enable_weighted_pred`, and scene-cut/motion scores.
    pub fn plan_sync_frame(&mut self, entry: LookaheadEntry) -> PlannedFrame {
        let dist_in_gop = entry.display_order.saturating_sub(self.gop_start_display);
        let is_idr = self.next_decode_order == 0
            || entry.force_idr != 0
            || entry.scene_cut_score >= SCENE_CUT_THRESHOLD
            || dist_in_gop >= self.gop_length as u64;

        let dec = self.next_decode_order;
        self.next_decode_order += 1;

        if is_idr {
            self.gop_start_display = entry.display_order;
            self.p_counter = 0;
            return PlannedFrame {
                display_order: entry.display_order,
                decode_order: dec,
                pts: entry.pts,
                dts: dec as i64,
                poc: 0,
                pic_type: PIC_TYPE_IDR,
                qp_offset: -2,
                is_reference: 1,
                is_non_ref_p: 0,
                use_weighted_pred: 0,
                _pad: 0,
            };
        }

        let poc = (dist_in_gop * 2) as i32;
        let interval = (self.max_bframes + 1) as u64;
        let pos_in_minigop = dist_in_gop % interval;
        let high_motion =
            self.adaptive_bframes != 0 && entry.motion_score >= HIGH_MOTION_THRESHOLD;

        if self.max_bframes > 0 && pos_in_minigop != 0 && !high_motion {
            PlannedFrame {
                display_order: entry.display_order,
                decode_order: dec,
                pts: entry.pts,
                dts: dec as i64,
                poc,
                pic_type: PIC_TYPE_B,
                qp_offset: 2,
                is_reference: 0,
                is_non_ref_p: 0,
                use_weighted_pred: 0,
                _pad: 0,
            }
        } else {
            self.p_counter += 1;
            let non_ref_p =
                self.enable_non_ref_p != 0 && self.max_bframes == 0 && (self.p_counter & 1) == 1;
            PlannedFrame {
                display_order: entry.display_order,
                decode_order: dec,
                pts: entry.pts,
                dts: dec as i64,
                poc,
                pic_type: PIC_TYPE_P,
                qp_offset: if non_ref_p { 1 } else { 0 },
                is_reference: u8::from(!non_ref_p),
                is_non_ref_p: u8::from(non_ref_p),
                use_weighted_pred: self.enable_weighted_pred,
                _pad: 0,
            }
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<LookaheadEntry>() == 24);
    assert!(core::mem::size_of::<PlannedFrame>() == 48);
};

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve_4k24_2pass_config() -> Nvenc2PassConfig {
        // Matches DaVinci Resolve Studio 21: 4K 3840x2160 24fps H.264 Very Slow,
        // Two-Pass Full Res, Lookahead 16, Adaptive B-frames (3 B-frames -> fip=4),
        // Spatial AQ strength 8, Temporal AQ enabled, Weighted Prediction enabled.
        Nvenc2PassConfig {
            multi_pass: MULTI_PASS_FULL_RES,
            rc_mode: RC_MODE_VBR,
            avg_bitrate: 45_000_000,
            max_bitrate: 60_000_000,
            vbv_buffer_size: 90_000_000,
            vbv_initial_delay: 67_500_000,
            gop_length: 48,
            frame_interval_p: 4, // IBBBP (3 B-frames)
            lookahead_depth: 16,
            enable_lookahead: 1,
            adaptive_bframes: 1,
            enable_spatial_aq: 1,
            aq_strength: 8,
            enable_temporal_aq: 1,
            enable_weighted_pred: 1,
            enable_non_ref_p: 0,
            strict_gop: 0,
            min_qp: 12,
            max_qp: 48,
        }
    }

    #[test]
    fn aq_and_config_validation() {
        assert!(validate_aq_strength(false, 0));
        assert!(!validate_aq_strength(true, 0));
        for s in 1..=15 {
            assert!(validate_aq_strength(true, s));
        }
        assert!(!validate_aq_strength(true, 16));

        let mut cfg = resolve_4k24_2pass_config();
        assert!(validate_2pass_config(&cfg));
        assert_eq!(cfg.max_bframes(), 3);

        // Out-of-range lookahead rejected
        cfg.lookahead_depth = 33;
        assert!(!validate_2pass_config(&cfg));
        cfg.lookahead_depth = 0;
        assert!(!validate_2pass_config(&cfg));
        cfg.lookahead_depth = 16;

        // Invalid multi_pass rejected
        cfg.multi_pass = 3;
        assert!(!validate_2pass_config(&cfg));
        cfg.multi_pass = MULTI_PASS_FULL_RES;

        // Two-pass VBR with zero bitrate rejected
        cfg.avg_bitrate = 0;
        assert!(!validate_2pass_config(&cfg));
    }

    #[test]
    fn parse_nvenc_config_bytes_resolve_2pass() {
        let mut raw = [0u8; 0x90];
        raw[0x14..0x18].copy_from_slice(&48u32.to_le_bytes()); // gopLength
        raw[0x18..0x1C].copy_from_slice(&4i32.to_le_bytes()); // frameIntervalP = 4 (3 B)
        raw[0x2C..0x30].copy_from_slice(&RC_MODE_VBR.to_le_bytes());
        raw[0x3C..0x40].copy_from_slice(&45_000_000u32.to_le_bytes()); // avgBitRate
        raw[0x40..0x44].copy_from_slice(&60_000_000u32.to_le_bytes()); // maxBitRate
        raw[0x44..0x48].copy_from_slice(&90_000_000u32.to_le_bytes()); // vbvBufferSize
        raw[0x48..0x4C].copy_from_slice(&67_500_000u32.to_le_bytes()); // vbvInitialDelay
        // bitfields: enableAQ (bit 3) | enableLookahead (bit 5) | enableTemporalAQ (bit 8) | aqStrength=8 (bits 12..15)
        let bf: u32 = (1 << 3) | (1 << 5) | (1 << 8) | (8 << 12);
        raw[0x4C..0x50].copy_from_slice(&bf.to_le_bytes());
        raw[0x82..0x84].copy_from_slice(&16u16.to_le_bytes()); // lookaheadDepth = 16
        raw[0x8C..0x90].copy_from_slice(&MULTI_PASS_FULL_RES.to_le_bytes());

        let mut cfg = Nvenc2PassConfig::default_1pass();
        assert!(parse_nvenc_2pass_config(&raw, true, &mut cfg));
        assert_eq!(cfg.multi_pass, MULTI_PASS_FULL_RES);
        assert_eq!(cfg.rc_mode, RC_MODE_VBR);
        assert_eq!(cfg.avg_bitrate, 45_000_000);
        assert_eq!(cfg.gop_length, 48);
        assert_eq!(cfg.frame_interval_p, 4);
        assert_eq!(cfg.enable_lookahead, 1);
        assert_eq!(cfg.lookahead_depth, 16);
        assert_eq!(cfg.adaptive_bframes, 1);
        assert_eq!(cfg.enable_spatial_aq, 1);
        assert_eq!(cfg.aq_strength, 8);
        assert_eq!(cfg.enable_temporal_aq, 1);
        assert_eq!(cfg.enable_weighted_pred, 1);
    }

    #[test]
    fn two_pass_rc_full_vs_quarter_and_vbv_clamping() {
        let cfg_full = resolve_4k24_2pass_config();
        let mut cfg_qtr = cfg_full;
        cfg_qtr.multi_pass = MULTI_PASS_QUARTER_RES;

        let rc_full = TwoPassRcState::init(&cfg_full, 3840, 2160, 24, 1);
        let rc_qtr = TwoPassRcState::init(&cfg_qtr, 3840, 2160, 24, 1);

        // 45 Mbps / 24 fps = 1,875,000 bits/frame
        assert_eq!(rc_full.target_frame_bits, 1_875_000);
        // High complexity (2x = 512): FULL_RES allocates more bits than QUARTER_RES (which damps)
        let (b_full, qp_full) = rc_full.plan_frame_qp(512, PIC_TYPE_P);
        let (b_qtr, _qp_qtr) = rc_qtr.plan_frame_qp(512, PIC_TYPE_P);
        assert!(b_full > b_qtr);
        assert!(qp_full >= rc_full.min_qp && qp_full <= rc_full.max_qp);

        // Simulate severe VBV drain -> QP must rise, but delta is clamped by max_qp_delta
        let mut rc = rc_full;
        let prev_qp = rc.cur_qp;
        rc.vbv_fullness_bits = rc.vbv_buffer_size / 10; // 10% fullness -> emergency
        let (_budget, planned_qp) = rc.plan_frame_qp(256, PIC_TYPE_P);
        assert!(planned_qp > prev_qp);
        assert!(planned_qp - prev_qp <= rc.max_qp_delta);

        // Commit oversized frames and verify VBV fullness never underflows below 0
        for _ in 0..10 {
            rc.commit_frame(rc.target_frame_bits * 3, 400, false);
        }
        assert!(rc.cur_qp > prev_qp);
        assert!(rc.cur_qp <= rc.max_qp);
    }

    #[test]
    fn cbr_strict_vbv_convergence() {
        let mut cfg = resolve_4k24_2pass_config();
        cfg.rc_mode = RC_MODE_CBR;
        cfg.avg_bitrate = 24_000_000;
        cfg.max_bitrate = 24_000_000;
        cfg.vbv_buffer_size = 24_000_000;
        cfg.vbv_initial_delay = 18_000_000;

        let mut rc = TwoPassRcState::init(&cfg, 3840, 2160, 24, 1);
        assert_eq!(rc.target_frame_bits, 1_000_000);

        // CBR raises QP on high-complexity frames to hold constant bitrate
        let (_b_hi, qp_hi) = rc.plan_frame_qp(512, PIC_TYPE_P);
        let (_b_lo, qp_lo) = rc.plan_frame_qp(128, PIC_TYPE_P);
        assert!(qp_hi > qp_lo);

        // Undersized frames refill VBV and step QP down
        let start_qp = rc.cur_qp;
        for _ in 0..5 {
            rc.commit_frame(500_000, 200, false);
        }
        assert!(rc.cur_qp < start_qp);
        assert!(rc.vbv_fullness_bits <= rc.vbv_buffer_size);
    }

    #[test]
    fn lookahead_adaptive_bframe_reorder_and_scenecut() {
        let cfg = resolve_4k24_2pass_config();
        let mut planner = LookaheadPlanner::new(&cfg);
        assert_eq!(planner.depth, 16);
        assert_eq!(planner.max_bframes, 3);

        // Push 20 frames (4K 24fps): frame 8 is a scene cut, frame 13 has high motion.
        for i in 0u64..20 {
            let entry = LookaheadEntry {
                display_order: i,
                pts: (i as i64) * 1000,
                complexity_q8: 256 + ((i as u32 % 4) * 32),
                scene_cut_score: if i == 8 { 220 } else { 10 },
                motion_score: if i == 13 { 200 } else { 30 },
                force_idr: 0,
                _pad: 0,
            };
            assert!(planner.push(entry));
        }

        let mut planned = [PlannedFrame::EMPTY; 32];
        let mut total = 0usize;
        let mut tmp = [PlannedFrame::EMPTY; 8];
        while planner.ready(true) {
            let n = planner.plan_next_minigop(true, &mut tmp);
            assert!(n > 0);
            for k in 0..n {
                planned[total] = tmp[k];
                total += 1;
            }
        }
        assert_eq!(total, 20);

        // Frame 0 must be IDR with POC 0, DTS 0, PTS 0
        assert_eq!(planned[0].pic_type, PIC_TYPE_IDR);
        assert_eq!(planned[0].display_order, 0);
        assert_eq!(planned[0].poc, 0);

        // First mini-GOP after IDR: display [1, 2, 3, 4] -> decode [P(4), B(1), B(2), B(3)]
        assert_eq!(planned[1].pic_type, PIC_TYPE_P);
        assert_eq!(planned[1].display_order, 4);
        assert_eq!(planned[1].poc, 8);
        assert_eq!(planned[1].use_weighted_pred, 1);
        assert_eq!(planned[2].pic_type, PIC_TYPE_B);
        assert_eq!(planned[2].display_order, 1);
        assert_eq!(planned[2].poc, 2);
        assert_eq!(planned[3].pic_type, PIC_TYPE_B);
        assert_eq!(planned[3].display_order, 2);
        assert_eq!(planned[4].pic_type, PIC_TYPE_B);
        assert_eq!(planned[4].display_order, 3);

        // DTS must be strictly monotonic across the entire stream
        for i in 1..total {
            assert_eq!(planned[i].dts, planned[i - 1].dts + 1);
        }

        // Scene cut at display_order 8 must trigger an IDR with POC reset to 0!
        let sc = planned[..total]
            .iter()
            .find(|f| f.display_order == 8)
            .expect("scene cut frame");
        assert_eq!(sc.pic_type, PIC_TYPE_IDR);
        assert_eq!(sc.poc, 0);

        // High-motion frame 13 must not be coded as a B-frame
        let hm = planned[..total]
            .iter()
            .find(|f| f.display_order == 13)
            .expect("high motion frame");
        assert_eq!(hm.pic_type, PIC_TYPE_P);
    }

    #[test]
    fn non_reference_p_frame_marking() {
        let mut cfg = Nvenc2PassConfig::default_1pass();
        cfg.gop_length = 30;
        cfg.frame_interval_p = 1; // IPPP (no B-frames)
        cfg.enable_non_ref_p = 1;
        cfg.enable_lookahead = 1;
        cfg.lookahead_depth = 4;

        let mut planner = LookaheadPlanner::new(&cfg);
        for i in 0u64..6 {
            assert!(planner.push(LookaheadEntry {
                display_order: i,
                pts: i as i64,
                complexity_q8: 256,
                scene_cut_score: 0,
                motion_score: 20,
                force_idr: 0,
                _pad: 0,
            }));
        }

        let mut out = [PlannedFrame::EMPTY; 4];
        // Frame 0: IDR (reference)
        assert_eq!(planner.plan_next_minigop(true, &mut out), 1);
        assert_eq!(out[0].pic_type, PIC_TYPE_IDR);
        assert_eq!(out[0].is_reference, 1);

        // Frame 1: odd P-frame -> non-ref P
        assert_eq!(planner.plan_next_minigop(true, &mut out), 1);
        assert_eq!(out[0].pic_type, PIC_TYPE_P);
        assert_eq!(out[0].is_non_ref_p, 1);
        assert_eq!(out[0].is_reference, 0);

        // Frame 2: even P-frame -> reference P
        assert_eq!(planner.plan_next_minigop(true, &mut out), 1);
        assert_eq!(out[0].pic_type, PIC_TYPE_P);
        assert_eq!(out[0].is_non_ref_p, 0);
        assert_eq!(out[0].is_reference, 1);
    }

    #[test]
    fn sync_frame_planning_idr_p_b_and_high_motion() {
        let cfg = resolve_4k24_2pass_config();
        let mut planner = LookaheadPlanner::new(&cfg);
        let mut idr_cnt = 0u32;
        let mut p_cnt = 0u32;
        let mut b_cnt = 0u32;

        for i in 0u64..24 {
            let pf = planner.plan_sync_frame(LookaheadEntry {
                display_order: i,
                pts: (i as i64) * 3750,
                complexity_q8: 256,
                scene_cut_score: 0,
                motion_score: if i == 6 { 200 } else { 30 },
                force_idr: 0,
                _pad: 0,
            });
            assert_eq!(pf.decode_order, i);
            assert_eq!(pf.pts, (i as i64) * 3750);
            match pf.pic_type {
                PIC_TYPE_IDR => idr_cnt += 1,
                PIC_TYPE_P => {
                    assert_eq!(pf.use_weighted_pred, 1);
                    p_cnt += 1;
                }
                PIC_TYPE_B => b_cnt += 1,
                _ => panic!("unexpected pic type"),
            }
            if i == 6 {
                assert_eq!(pf.pic_type, PIC_TYPE_P);
            }
        }
        assert_eq!(idr_cnt, 1);
        assert!(p_cnt >= 5);
        assert!(b_cnt >= 15);
    }

    #[test]
    fn resolve_vbr_2500kbps_4k24_2pass_pipeline() {
        let mut cfg = resolve_4k24_2pass_config();
        cfg.avg_bitrate = 2_500_000;
        cfg.max_bitrate = 5_000_000;
        cfg.vbv_buffer_size = 5_000_000;
        cfg.vbv_initial_delay = 3_750_000;
        assert!(validate_2pass_config(&cfg));

        let mut rc = TwoPassRcState::init(&cfg, 3840, 2160, 24, 1);
        let mut planner = LookaheadPlanner::new(&cfg);
        let mut last_pts = -1i64;
        for i in 0u64..24 {
            let pf = planner.plan_sync_frame(LookaheadEntry {
                display_order: i,
                pts: (i as i64) * 3750,
                complexity_q8: 256 + ((i as u32 % 4) * 32),
                scene_cut_score: 0,
                motion_score: 40,
                force_idr: 0,
                _pad: 0,
            });
            assert!(pf.pts > last_pts);
            last_pts = pf.pts;
            let (budget, qp) = rc.plan_frame_qp(280, pf.pic_type);
            assert!(budget > 0);
            assert!(qp >= cfg.min_qp as i32 && qp <= cfg.max_qp as i32);
            rc.commit_frame(budget, 280, pf.pic_type == PIC_TYPE_IDR);
        }
        assert_eq!(rc.frames_encoded, 24);
    }
}
