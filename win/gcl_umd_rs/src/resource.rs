use crate::{GCL_UMD_ERR_INVALID_ARG, GCL_UMD_ERR_OVERFLOW, GCL_UMD_ERR_UNSUPPORTED};

pub const ROW_PITCH_ALIGN: u32 = 256;
pub const SUBRESOURCE_ALIGN: u64 = 512;
pub const TILE_ALIGN_BYTES: u64 = 64 * 1024;

pub const RES_BUFFER: u32 = 1;
pub const RES_TEXTURE1D: u32 = 2;
pub const RES_TEXTURE2D: u32 = 3;
pub const RES_TEXTURE3D: u32 = 4;

// Canonical GCL6 UMD format IDs (non-overlapping with DXGI_FORMAT numeric values)
pub const FMT_RGBA8_UNORM: u32 = 1;
pub const FMT_BGRA8_UNORM: u32 = 2;
pub const FMT_RGB10A2_UNORM: u32 = 3;
pub const FMT_RGBA16F: u32 = 4;
pub const FMT_D24S8: u32 = 5;
pub const FMT_D32F: u32 = 6;
pub const FMT_NV12: u32 = 7;
pub const FMT_P010: u32 = 8;
pub const FMT_P016: u32 = 9;

// Standard DXGI_FORMAT aliases accepted transparently
pub const DXGI_FORMAT_R16G16B16A16_FLOAT: u32 = 10;
pub const DXGI_FORMAT_R10G10B10A2_UNORM: u32 = 24;
pub const DXGI_FORMAT_R8G8B8A8_UNORM: u32 = 28;
pub const DXGI_FORMAT_D32_FLOAT: u32 = 40;
pub const DXGI_FORMAT_D24_UNORM_S8_UINT: u32 = 45;
pub const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
pub const DXGI_FORMAT_NV12: u32 = 103;
pub const DXGI_FORMAT_P010: u32 = 104;
pub const DXGI_FORMAT_P016: u32 = 105;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclUmdResourceDesc {
    pub kind: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub depth_or_array: u32,
    pub mip_levels: u32,
    pub sample_count: u32,
    pub heap_type: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclUmdResourceLayout {
    pub row_pitch_bytes: u32,
    pub resolved_mip_levels: u32,
    pub plane_count: u32,
    pub bytes_per_pixel: u32,
    pub valid: u32,
    pub reserved: u32,
    pub slice_pitch_bytes: u64,
    pub mip0_bytes: u64,
    pub uv_plane_offset_bytes: u64,
    pub total_unaligned_bytes: u64,
    pub aligned_size_bytes: u64,
    pub alignment_bytes: u64,
}

impl GclUmdResourceLayout {
    pub const fn zeroed() -> Self {
        Self {
            row_pitch_bytes: 0,
            resolved_mip_levels: 0,
            plane_count: 0,
            bytes_per_pixel: 0,
            valid: 0,
            reserved: 0,
            slice_pitch_bytes: 0,
            mip0_bytes: 0,
            uv_plane_offset_bytes: 0,
            total_unaligned_bytes: 0,
            aligned_size_bytes: 0,
            alignment_bytes: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct FormatInfo {
    pub canonical_id: u32,
    pub bpp: u32,
    pub plane_count: u32,
    pub is_planar_420: bool,
}

#[inline]
pub(crate) const fn resolve_format(format: u32) -> Option<FormatInfo> {
    match format {
        FMT_RGBA8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM => Some(FormatInfo {
            canonical_id: FMT_RGBA8_UNORM,
            bpp: 4,
            plane_count: 1,
            is_planar_420: false,
        }),
        FMT_BGRA8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM => Some(FormatInfo {
            canonical_id: FMT_BGRA8_UNORM,
            bpp: 4,
            plane_count: 1,
            is_planar_420: false,
        }),
        FMT_RGB10A2_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM => Some(FormatInfo {
            canonical_id: FMT_RGB10A2_UNORM,
            bpp: 4,
            plane_count: 1,
            is_planar_420: false,
        }),
        FMT_RGBA16F | DXGI_FORMAT_R16G16B16A16_FLOAT => Some(FormatInfo {
            canonical_id: FMT_RGBA16F,
            bpp: 8,
            plane_count: 1,
            is_planar_420: false,
        }),
        FMT_D24S8 | DXGI_FORMAT_D24_UNORM_S8_UINT => Some(FormatInfo {
            canonical_id: FMT_D24S8,
            bpp: 4,
            plane_count: 2,
            is_planar_420: false,
        }),
        FMT_D32F | DXGI_FORMAT_D32_FLOAT => Some(FormatInfo {
            canonical_id: FMT_D32F,
            bpp: 4,
            plane_count: 1,
            is_planar_420: false,
        }),
        FMT_NV12 | DXGI_FORMAT_NV12 => Some(FormatInfo {
            canonical_id: FMT_NV12,
            bpp: 1,
            plane_count: 2,
            is_planar_420: true,
        }),
        FMT_P010 | DXGI_FORMAT_P010 => Some(FormatInfo {
            canonical_id: FMT_P010,
            bpp: 2,
            plane_count: 2,
            is_planar_420: true,
        }),
        FMT_P016 | DXGI_FORMAT_P016 => Some(FormatInfo {
            canonical_id: FMT_P016,
            bpp: 2,
            plane_count: 2,
            is_planar_420: true,
        }),
        _ => None,
    }
}

#[inline]
pub(crate) const fn align_up_u32(val: u32, align: u32) -> Option<u32> {
    match val.checked_add(align - 1) {
        Some(v) => Some(v & !(align - 1)),
        None => None,
    }
}

#[inline]
pub(crate) const fn align_up_u64(val: u64, align: u64) -> Option<u64> {
    match val.checked_add(align - 1) {
        Some(v) => Some(v & !(align - 1)),
        None => None,
    }
}

#[inline]
const fn max_mip_levels(max_dim: u32) -> u32 {
    if max_dim == 0 {
        return 0;
    }
    32 - max_dim.leading_zeros()
}

pub fn plan_resource(desc: &GclUmdResourceDesc) -> Result<GclUmdResourceLayout, u32> {
    if desc.width == 0 {
        return Err(GCL_UMD_ERR_INVALID_ARG);
    }

    if desc.kind == RES_BUFFER {
        let raw_bytes = desc.width as u64;
        let row_pitch = align_up_u32(desc.width, ROW_PITCH_ALIGN).ok_or(GCL_UMD_ERR_OVERFLOW)?;
        let aligned = align_up_u64(raw_bytes, TILE_ALIGN_BYTES).ok_or(GCL_UMD_ERR_OVERFLOW)?;
        return Ok(GclUmdResourceLayout {
            row_pitch_bytes: row_pitch,
            resolved_mip_levels: 1,
            plane_count: 1,
            bytes_per_pixel: 1,
            valid: 1,
            reserved: 0,
            slice_pitch_bytes: raw_bytes,
            mip0_bytes: raw_bytes,
            uv_plane_offset_bytes: 0,
            total_unaligned_bytes: raw_bytes,
            aligned_size_bytes: aligned,
            alignment_bytes: TILE_ALIGN_BYTES,
        });
    }

    let fmt = resolve_format(desc.format).ok_or(GCL_UMD_ERR_UNSUPPORTED)?;
    let samples = if desc.sample_count == 0 {
        1
    } else {
        desc.sample_count
    };
    if !matches!(samples, 1 | 2 | 4 | 8) {
        return Err(GCL_UMD_ERR_INVALID_ARG);
    }

    let (height, depth, array_size) = match desc.kind {
        RES_TEXTURE1D => {
            if samples != 1 || fmt.is_planar_420 {
                return Err(GCL_UMD_ERR_INVALID_ARG);
            }
            (1u32, 1u32, desc.depth_or_array.max(1))
        }
        RES_TEXTURE2D => {
            if desc.height == 0 {
                return Err(GCL_UMD_ERR_INVALID_ARG);
            }
            if fmt.is_planar_420 && ((desc.width & 1) != 0 || (desc.height & 1) != 0) {
                return Err(GCL_UMD_ERR_INVALID_ARG);
            }
            if samples > 1 && (fmt.is_planar_420 || desc.mip_levels > 1) {
                return Err(GCL_UMD_ERR_INVALID_ARG);
            }
            (desc.height, 1u32, desc.depth_or_array.max(1))
        }
        RES_TEXTURE3D => {
            if desc.height == 0 || desc.depth_or_array == 0 || samples != 1 || fmt.is_planar_420 {
                return Err(GCL_UMD_ERR_INVALID_ARG);
            }
            (desc.height, desc.depth_or_array, 1u32)
        }
        _ => return Err(GCL_UMD_ERR_UNSUPPORTED),
    };

    let max_dim = desc.width.max(height).max(depth);
    let max_mips = if fmt.is_planar_420 || samples > 1 {
        1
    } else {
        max_mip_levels(max_dim)
    };
    let resolved_mips = if desc.mip_levels == 0 {
        max_mips
    } else if desc.mip_levels > max_mips {
        return Err(GCL_UMD_ERR_INVALID_ARG);
    } else {
        desc.mip_levels
    };

    let mut mip0_pitch = 0u32;
    let mut mip0_slice_pitch = 0u64;
    let mut mip0_bytes = 0u64;
    let mut uv_offset = 0u64;
    let mut per_array_bytes = 0u64;

    let mut w = desc.width;
    let mut h = height;
    let mut d = depth;

    for mip in 0..resolved_mips {
        let raw_row = w.checked_mul(fmt.bpp).ok_or(GCL_UMD_ERR_OVERFLOW)?;
        let pitch = align_up_u32(raw_row, ROW_PITCH_ALIGN).ok_or(GCL_UMD_ERR_OVERFLOW)?;
        let y_bytes = (pitch as u64)
            .checked_mul(h as u64)
            .ok_or(GCL_UMD_ERR_OVERFLOW)?;
        let slice_bytes = if fmt.is_planar_420 {
            let uv_h = (h / 2).max(1) as u64;
            let uv_bytes = (pitch as u64)
                .checked_mul(uv_h)
                .ok_or(GCL_UMD_ERR_OVERFLOW)?;
            if mip == 0 {
                uv_offset = y_bytes;
            }
            y_bytes.checked_add(uv_bytes).ok_or(GCL_UMD_ERR_OVERFLOW)?
        } else {
            y_bytes
        };

        let mip_bytes = slice_bytes
            .checked_mul(d as u64)
            .and_then(|v| v.checked_mul(samples as u64))
            .ok_or(GCL_UMD_ERR_OVERFLOW)?;

        if mip == 0 {
            mip0_pitch = pitch;
            mip0_slice_pitch = slice_bytes;
            mip0_bytes = mip_bytes;
        }

        let aligned_mip = if mip + 1 < resolved_mips {
            align_up_u64(mip_bytes, SUBRESOURCE_ALIGN).ok_or(GCL_UMD_ERR_OVERFLOW)?
        } else {
            mip_bytes
        };
        per_array_bytes = per_array_bytes
            .checked_add(aligned_mip)
            .ok_or(GCL_UMD_ERR_OVERFLOW)?;

        w = (w / 2).max(1);
        h = (h / 2).max(1);
        d = (d / 2).max(1);
    }

    let total_unaligned = if array_size > 1 {
        let aligned_slice_chain =
            align_up_u64(per_array_bytes, SUBRESOURCE_ALIGN).ok_or(GCL_UMD_ERR_OVERFLOW)?;
        aligned_slice_chain
            .checked_mul(array_size as u64)
            .ok_or(GCL_UMD_ERR_OVERFLOW)?
    } else {
        per_array_bytes
    };

    let aligned_size = align_up_u64(total_unaligned, TILE_ALIGN_BYTES).ok_or(GCL_UMD_ERR_OVERFLOW)?;

    Ok(GclUmdResourceLayout {
        row_pitch_bytes: mip0_pitch,
        resolved_mip_levels: resolved_mips,
        plane_count: fmt.plane_count,
        bytes_per_pixel: fmt.bpp,
        valid: 1,
        reserved: 0,
        slice_pitch_bytes: mip0_slice_pitch,
        mip0_bytes,
        uv_plane_offset_bytes: uv_offset,
        total_unaligned_bytes: total_unaligned,
        aligned_size_bytes: aligned_size,
        alignment_bytes: TILE_ALIGN_BYTES,
    })
}
