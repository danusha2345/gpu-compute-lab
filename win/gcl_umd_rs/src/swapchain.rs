use crate::resource::{
    FMT_BGRA8_UNORM, FMT_RGB10A2_UNORM, FMT_RGBA8_UNORM, FMT_RGBA16F, GclUmdResourceDesc,
    RES_TEXTURE2D, plan_resource, resolve_format,
};
use crate::{GCL_UMD_ERR_INVALID_ARG, GCL_UMD_ERR_OVERFLOW, GCL_UMD_ERR_UNSUPPORTED};

pub const COLORSPACE_SRGB_8BIT: u32 = 0;
pub const COLORSPACE_HDR10_ST2084: u32 = 1;
pub const COLORSPACE_HDR_SCRGB_FP16: u32 = 2;

pub const PRESENT_FLAG_VSYNC: u32 = 1 << 0;
pub const PRESENT_FLAG_ALLOW_TEARING: u32 = 1 << 1;
pub const PRESENT_FLAG_HDR: u32 = 1 << 2;
pub const PRESENT_FLAG_FLIP_DISCARD: u32 = 1 << 3;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclUmdSwapchainDesc {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub format: u32,
    pub buffer_count: u32,
    pub sync_interval: u32,
    pub color_space: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclUmdSwapchainPlan {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub format: u32,
    pub buffer_count: u32,
    pub sync_interval: u32,
    pub color_space: u32,
    pub effective_flags: u32,
    pub row_pitch_bytes: u32,
    pub tearing_enabled: u32,
    pub hdr_enabled: u32,
    pub valid: u32,
    pub single_buffer_bytes: u64,
    pub total_vram_bytes: u64,
    pub frame_budget_us: u64,
}

impl GclUmdSwapchainPlan {
    pub const fn zeroed() -> Self {
        Self {
            width: 0,
            height: 0,
            refresh_hz: 0,
            format: 0,
            buffer_count: 0,
            sync_interval: 0,
            color_space: 0,
            effective_flags: 0,
            row_pitch_bytes: 0,
            tearing_enabled: 0,
            hdr_enabled: 0,
            valid: 0,
            single_buffer_bytes: 0,
            total_vram_bytes: 0,
            frame_budget_us: 0,
        }
    }
}

pub fn plan_swapchain(desc: &GclUmdSwapchainDesc) -> Result<GclUmdSwapchainPlan, u32> {
    if desc.width == 0 || desc.height == 0 || desc.refresh_hz == 0 {
        return Err(GCL_UMD_ERR_INVALID_ARG);
    }
    if desc.buffer_count != 2 && desc.buffer_count != 3 {
        return Err(GCL_UMD_ERR_INVALID_ARG);
    }
    if desc.sync_interval > 4 {
        return Err(GCL_UMD_ERR_INVALID_ARG);
    }

    let fmt = resolve_format(desc.format).ok_or(GCL_UMD_ERR_UNSUPPORTED)?;
    let is_display_fmt = matches!(
        fmt.canonical_id,
        FMT_RGBA8_UNORM | FMT_BGRA8_UNORM | FMT_RGB10A2_UNORM | FMT_RGBA16F
    );
    if !is_display_fmt {
        return Err(GCL_UMD_ERR_UNSUPPORTED);
    }

    let hdr_enabled = match desc.color_space {
        COLORSPACE_SRGB_8BIT => {
            if !matches!(fmt.canonical_id, FMT_RGBA8_UNORM | FMT_BGRA8_UNORM) {
                return Err(GCL_UMD_ERR_INVALID_ARG);
            }
            0u32
        }
        COLORSPACE_HDR10_ST2084 => {
            if fmt.canonical_id != FMT_RGB10A2_UNORM {
                return Err(GCL_UMD_ERR_INVALID_ARG);
            }
            1u32
        }
        COLORSPACE_HDR_SCRGB_FP16 => {
            if fmt.canonical_id != FMT_RGBA16F {
                return Err(GCL_UMD_ERR_INVALID_ARG);
            }
            1u32
        }
        _ => return Err(GCL_UMD_ERR_UNSUPPORTED),
    };

    let wants_tearing = (desc.flags & PRESENT_FLAG_ALLOW_TEARING) != 0;
    if wants_tearing && desc.sync_interval != 0 {
        return Err(GCL_UMD_ERR_INVALID_ARG);
    }
    let tearing_enabled = if wants_tearing { 1u32 } else { 0u32 };

    let res_desc = GclUmdResourceDesc {
        kind: RES_TEXTURE2D,
        format: fmt.canonical_id,
        width: desc.width,
        height: desc.height,
        depth_or_array: 1,
        mip_levels: 1,
        sample_count: 1,
        heap_type: 0,
    };
    let layout = plan_resource(&res_desc)?;

    let total_vram = layout
        .aligned_size_bytes
        .checked_mul(desc.buffer_count as u64)
        .ok_or(GCL_UMD_ERR_OVERFLOW)?;

    let mut effective_flags = desc.flags | PRESENT_FLAG_FLIP_DISCARD;
    if desc.sync_interval > 0 {
        effective_flags |= PRESENT_FLAG_VSYNC;
    }
    if hdr_enabled != 0 {
        effective_flags |= PRESENT_FLAG_HDR;
    }

    Ok(GclUmdSwapchainPlan {
        width: desc.width,
        height: desc.height,
        refresh_hz: desc.refresh_hz,
        format: fmt.canonical_id,
        buffer_count: desc.buffer_count,
        sync_interval: desc.sync_interval,
        color_space: desc.color_space,
        effective_flags,
        row_pitch_bytes: layout.row_pitch_bytes,
        tearing_enabled,
        hdr_enabled,
        valid: 1,
        single_buffer_bytes: layout.aligned_size_bytes,
        total_vram_bytes: total_vram,
        frame_budget_us: 1_000_000u64 / (desc.refresh_hz as u64),
    })
}
