//! Pure `#![no_std]` CUDA Texture, Surface, Array, and Mipmap descriptor & slot operations.
//!
//! Owns the fixed-capacity hardware TIC/TSC slot registry (`MAX_HW_TEX_SLOTS = 1024`,
//! texture slots `1..1024`, surface slots `512..1024`), 64-byte hardware TIC+TSC blob
//! preparation, array / 3D-array / mipmap dimension & pitch planning, and descriptor
//! queries, replacing inline C state and branching in `win/gcl_kmdf/gcl_nvcuda.c`.

use core::mem::{align_of, offset_of, size_of};

use crate::spinlock::SpinLock;
use crate::tex_desc::{
    self, CU_RESOURCE_TYPE_ARRAY, CU_RESOURCE_TYPE_LINEAR, CU_RESOURCE_TYPE_MIPMAPPED_ARRAY,
    CU_RESOURCE_TYPE_PITCH2D, TEX_CUDA_ERROR_INVALID_VALUE, TEX_CUDA_SUCCESS,
};

pub const CUDA_SUCCESS: i32 = TEX_CUDA_SUCCESS;
pub const CUDA_ERROR_INVALID_VALUE: i32 = TEX_CUDA_ERROR_INVALID_VALUE;
pub const CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;

/// Total hardware TIC slots (slot 0 is reserved/unused; textures use `1..1024`,
/// surfaces use `512..1024`).
pub const MAX_HW_TEX_SLOTS: usize = 1024;
pub const SURF_SLOT_BASE: usize = 512;
pub const MAX_MIPMAP_LEVELS: usize = 16;
pub const DESC_BYTES: usize = 80;

/// C-ABI mirror of `gcl_array_t` in `gcl_nvcuda.c` (48 bytes on 64-bit Windows).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclRsArrayView {
    pub w: usize,
    pub h: usize,
    pub d: usize,
    pub fmt: i32,
    pub chans: u32,
    pub flags: u32,
    pub _pad: u32,
    pub dptr: u64,
}

/// Validated & normalized allocation plan for `cuArrayCreate_v2` / `cuArray3DCreate_v2`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclRsArrayPlan {
    pub width: usize,
    pub height: usize,
    pub depth: usize,
    pub pitch: usize,
    pub total_bytes: usize,
    pub channels: u32,
    pub format: u32,
    pub flags: u32,
    pub _pad: u32,
}

/// Result of `tex_create`: packed CUDA texture handle, hardware TIC/TSC indices,
/// whether the 64-byte TIC+TSC blob should be uploaded via `GCL6_OP_TEX_SET`, and
/// the encoded 16-word (`[tic[0..8], tsc[0..8]]`) hardware blob.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclRsTexCreateOut {
    pub handle: u64,
    pub tic_idx: u32,
    pub tsc_idx: u32,
    pub upload_hw: u32,
    pub _pad: u32,
    pub blob: [u32; 16],
}

/// Result of `surf_prepare`: allocated hardware TIC slot (`0` if `512..1024` full),
/// whether the 64-byte TIC+TSC blob should be uploaded via `GCL6_OP_TEX_SET`, and
/// the encoded 16-word hardware blob.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclRsSurfCreateOut {
    pub tic_idx: u32,
    pub upload_hw: u32,
    pub blob: [u32; 16],
}

const _: () = {
    assert!(size_of::<GclRsArrayView>() == 48);
    assert!(align_of::<GclRsArrayView>() == 8);
    assert!(offset_of!(GclRsArrayView, fmt) == 24);
    assert!(offset_of!(GclRsArrayView, chans) == 28);
    assert!(offset_of!(GclRsArrayView, flags) == 32);
    assert!(offset_of!(GclRsArrayView, dptr) == 40);

    assert!(size_of::<GclRsArrayPlan>() == 56);
    assert!(align_of::<GclRsArrayPlan>() == 8);
    assert!(offset_of!(GclRsArrayPlan, total_bytes) == 32);

    assert!(size_of::<GclRsTexCreateOut>() == 88);
    assert!(align_of::<GclRsTexCreateOut>() == 8);
    assert!(offset_of!(GclRsTexCreateOut, blob) == 24);

    assert!(size_of::<GclRsSurfCreateOut>() == 72);
    assert!(align_of::<GclRsSurfCreateOut>() == 4);
    assert!(offset_of!(GclRsSurfCreateOut, blob) == 8);
};

/// Re-exported channel format byte-size lookup (1, 2, or 4 bytes per channel).
#[inline]
pub const fn format_bytes_per_channel(fmt: u32) -> Option<u32> {
    tex_desc::cuda_array_format_bpe(fmt)
}

/// Re-exported address mode hardware mapping (`WRAP/CLAMP/MIRROR/BORDER`).
#[inline]
pub const fn map_address_mode(mode: u32) -> u32 {
    tex_desc::map_addr_mode(mode)
}

/// Validates and normalizes `cuArrayCreate_v2` / `cuArray3DCreate_v2` parameters,
/// returning normalized `(width, height, depth, channels)` along with row pitch
/// and total VRAM allocation size in bytes.
pub fn plan_array_create(
    width: usize,
    height: usize,
    depth: usize,
    fmt: u32,
    channels_raw: u32,
    flags: u32,
) -> Result<GclRsArrayPlan, i32> {
    let channels = if channels_raw != 0 { channels_raw } else { 1 };
    let (pitch, total_bytes) =
        tex_desc::array_validate_dims(width, height, depth, fmt, channels, flags)?;
    Ok(GclRsArrayPlan {
        width: if width != 0 { width } else { 1 },
        height: if height != 0 { height } else { 1 },
        depth: if depth != 0 { depth } else { 1 },
        pitch,
        total_bytes,
        channels,
        format: fmt,
        flags,
        _pad: 0,
    })
}

/// Validates and plans all mipmap levels (`1..=16`) for `cuMipmappedArrayCreate`.
///
/// Halves each dimension (`if d > 1 { d >>= 1 }`) per level, matching CUDA and
/// existing `gcl_nvcuda.c` semantics.
pub fn plan_mipmap_levels(
    width: usize,
    height: usize,
    depth: usize,
    fmt: u32,
    channels_raw: u32,
    flags: u32,
    num_levels: u32,
    out_levels: &mut [GclRsArrayPlan; MAX_MIPMAP_LEVELS],
) -> Result<usize, i32> {
    let n = num_levels as usize;
    if n == 0 || n > MAX_MIPMAP_LEVELS {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let mut w = width;
    let mut h = height;
    let mut d = depth;
    for level in out_levels.iter_mut().take(n) {
        *level = plan_array_create(w, h, d, fmt, channels_raw, flags)?;
        if w > 1 {
            w >>= 1;
        }
        if h > 1 {
            h >>= 1;
        }
        if d > 1 {
            d >>= 1;
        }
    }
    Ok(n)
}

#[inline]
const fn pack_blob(tic: [u32; 8], tsc: [u32; 8]) -> [u32; 16] {
    [
        tic[0], tic[1], tic[2], tic[3], tic[4], tic[5], tic[6], tic[7], tsc[0], tsc[1], tsc[2],
        tsc[3], tsc[4], tsc[5], tsc[6], tsc[7],
    ]
}

#[derive(Copy, Clone)]
struct HwTexSlot {
    in_use: bool,
    is_surface: bool,
    has_view: bool,
    dev_idx: i32,
    tic_idx: u32,
    tsc_idx: u32,
    res_desc: [u8; DESC_BYTES],
    tex_desc: [u8; DESC_BYTES],
    view_desc: [u8; DESC_BYTES],
}

impl HwTexSlot {
    const fn empty() -> Self {
        Self {
            in_use: false,
            is_surface: false,
            has_view: false,
            dev_idx: 0,
            tic_idx: 0,
            tsc_idx: 0,
            res_desc: [0u8; DESC_BYTES],
            tex_desc: [0u8; DESC_BYTES],
            view_desc: [0u8; DESC_BYTES],
        }
    }
}

/// Fixed-capacity hardware texture/surface slot registry (`1024` slots).
pub struct TexSlotTable {
    slots: [HwTexSlot; MAX_HW_TEX_SLOTS],
}

impl TexSlotTable {
    pub const fn new() -> Self {
        Self {
            slots: [HwTexSlot::empty(); MAX_HW_TEX_SLOTS],
        }
    }

    #[inline]
    fn lookup_tex(&self, tex_handle: u64) -> Option<&HwTexSlot> {
        let idx = (tex_handle & 0xF_FFFF) as usize;
        if idx >= 1 && idx < MAX_HW_TEX_SLOTS {
            let s = &self.slots[idx];
            if s.in_use {
                return Some(s);
            }
        }
        None
    }

    /// Validates descriptors, allocates a hardware texture slot (`1..1024`),
    /// encodes the 64-byte TIC+TSC hardware blob, and returns the packed texture handle.
    pub fn tex_create(
        &mut self,
        dev_idx: i32,
        res_desc: &[u8; DESC_BYTES],
        tex_desc: &[u8; DESC_BYTES],
        view_desc: Option<&[u8; DESC_BYTES]>,
        arr_view: Option<&GclRsArrayView>,
    ) -> Result<GclRsTexCreateOut, i32> {
        let rdesc = tex_desc::unpack_res_desc(res_desc)?;
        let tdesc = tex_desc::unpack_tex_desc(tex_desc)?;

        let mut slot_idx = 0usize;
        for i in 1..MAX_HW_TEX_SLOTS {
            if !self.slots[i].in_use {
                slot_idx = i;
                break;
            }
        }
        if slot_idx == 0 {
            return Err(CUDA_ERROR_OUT_OF_MEMORY);
        }

        let tic_idx = slot_idx as u32;
        let tsc_idx = (tic_idx % 255) + 1;
        let slot = &mut self.slots[slot_idx];
        slot.in_use = true;
        slot.is_surface = false;
        slot.dev_idx = dev_idx;
        slot.tic_idx = tic_idx;
        slot.tsc_idx = tsc_idx;
        slot.res_desc.copy_from_slice(res_desc);
        slot.tex_desc.copy_from_slice(tex_desc);
        if let Some(vd) = view_desc {
            slot.view_desc.copy_from_slice(vd);
            slot.has_view = true;
        } else {
            slot.view_desc = [0u8; DESC_BYTES];
            slot.has_view = false;
        }

        let norm_float = tdesc.read_as_int == 0;
        let norm_coords = tdesc.norm_coords != 0;

        let (tic, tsc, upload_hw) = match rdesc.res_type {
            CU_RESOURCE_TYPE_LINEAR | CU_RESOURCE_TYPE_PITCH2D => {
                let (tic, tsc) =
                    tex_desc::build_tic_tsc(res_desc, tex_desc, rdesc.dev_ptr_or_handle)?;
                (tic, tsc, 1u32)
            }
            CU_RESOURCE_TYPE_ARRAY => {
                let tsc = tex_desc::encode_tsc(
                    tdesc.addr_u,
                    tdesc.addr_v,
                    tdesc.addr_p,
                    tdesc.filter_mode,
                    norm_coords,
                );
                let tic = if let Some(arr) = arr_view {
                    if arr.dptr != 0 {
                        tex_desc::encode_tic_array(
                            arr.dptr,
                            arr.w as u64,
                            arr.h as u64,
                            arr.d as u64,
                            arr.fmt as u32,
                            arr.chans,
                            norm_float,
                            norm_coords,
                            false,
                        )
                    } else {
                        [0u32; 8]
                    }
                } else {
                    [0u32; 8]
                };
                (tic, tsc, 1u32)
            }
            CU_RESOURCE_TYPE_MIPMAPPED_ARRAY => {
                let tsc = tex_desc::encode_tsc(
                    tdesc.addr_u,
                    tdesc.addr_v,
                    tdesc.addr_p,
                    tdesc.filter_mode,
                    norm_coords,
                );
                ([0u32; 8], tsc, 0u32)
            }
            _ => return Err(CUDA_ERROR_INVALID_VALUE),
        };

        Ok(GclRsTexCreateOut {
            handle: tex_desc::pack_tex_handle(tic_idx, tsc_idx),
            tic_idx,
            tsc_idx,
            upload_hw,
            _pad: 0,
            blob: pack_blob(tic, tsc),
        })
    }

    /// Destroys a texture object slot (no-op if handle is invalid or already freed).
    pub fn tex_destroy(&mut self, tex_handle: u64) -> i32 {
        let idx = (tex_handle & 0xF_FFFF) as usize;
        if idx >= 1 && idx < MAX_HW_TEX_SLOTS && self.slots[idx].in_use {
            self.slots[idx].in_use = false;
        }
        CUDA_SUCCESS
    }

    pub fn tex_get_res_desc(&self, tex_handle: u64, out: &mut [u8; DESC_BYTES]) -> i32 {
        let Some(s) = self.lookup_tex(tex_handle) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        out.copy_from_slice(&s.res_desc);
        CUDA_SUCCESS
    }

    pub fn tex_get_tex_desc(&self, tex_handle: u64, out: &mut [u8; DESC_BYTES]) -> i32 {
        let Some(s) = self.lookup_tex(tex_handle) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        out.copy_from_slice(&s.tex_desc);
        CUDA_SUCCESS
    }

    pub fn tex_get_view_desc(&self, tex_handle: u64, out: &mut [u8; DESC_BYTES]) -> i32 {
        let Some(s) = self.lookup_tex(tex_handle) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        if !s.has_view {
            return CUDA_ERROR_INVALID_VALUE;
        }
        out.copy_from_slice(&s.view_desc);
        CUDA_SUCCESS
    }

    /// Allocates a hardware TIC slot in `512..1024` for a surface object and encodes
    /// its 64-byte TIC+TSC hardware blob when backed by a `CU_RESOURCE_TYPE_ARRAY`
    /// with a non-zero device pointer.
    pub fn surf_prepare(
        &mut self,
        dev_idx: i32,
        res_desc: &[u8; DESC_BYTES],
        arr_view: Option<&GclRsArrayView>,
    ) -> GclRsSurfCreateOut {
        let mut tic_idx = 0u32;
        for i in SURF_SLOT_BASE..MAX_HW_TEX_SLOTS {
            if !self.slots[i].in_use {
                let s = &mut self.slots[i];
                s.in_use = true;
                s.is_surface = true;
                s.has_view = false;
                s.dev_idx = dev_idx;
                s.tic_idx = i as u32;
                s.tsc_idx = 0;
                s.res_desc.copy_from_slice(res_desc);
                tic_idx = i as u32;
                break;
            }
        }
        let mut out = GclRsSurfCreateOut {
            tic_idx,
            upload_hw: 0,
            blob: [0u32; 16],
        };
        if tic_idx != 0 {
            let res_type =
                u32::from_le_bytes([res_desc[0], res_desc[1], res_desc[2], res_desc[3]]);
            if res_type == CU_RESOURCE_TYPE_ARRAY {
                if let Some(arr) = arr_view {
                    if arr.dptr != 0 {
                        let tic = tex_desc::encode_tic_array(
                            arr.dptr,
                            arr.w as u64,
                            arr.h as u64,
                            arr.d as u64,
                            arr.fmt as u32,
                            arr.chans,
                            true,
                            false,
                            true,
                        );
                        out.blob = pack_blob(tic, [0u32; 8]);
                        out.upload_hw = 1;
                    }
                }
            }
        }
        out
    }

    /// Releases a hardware surface TIC slot (`512..1024`).
    pub fn surf_release(&mut self, tic_idx: u32) {
        let idx = tic_idx as usize;
        if idx >= SURF_SLOT_BASE && idx < MAX_HW_TEX_SLOTS {
            self.slots[idx].in_use = false;
            self.slots[idx].is_surface = false;
        }
    }
}

static GLOBAL_TEX_SLOTS: SpinLock<TexSlotTable> = SpinLock::new(TexSlotTable::new());

pub fn global_tex_create(
    dev_idx: i32,
    res_desc: &[u8; DESC_BYTES],
    tex_desc: &[u8; DESC_BYTES],
    view_desc: Option<&[u8; DESC_BYTES]>,
    arr_view: Option<&GclRsArrayView>,
) -> Result<GclRsTexCreateOut, i32> {
    GLOBAL_TEX_SLOTS
        .lock()
        .tex_create(dev_idx, res_desc, tex_desc, view_desc, arr_view)
}

pub fn global_tex_destroy(tex_handle: u64) -> i32 {
    GLOBAL_TEX_SLOTS.lock().tex_destroy(tex_handle)
}

pub fn global_tex_get_res_desc(tex_handle: u64, out: &mut [u8; DESC_BYTES]) -> i32 {
    GLOBAL_TEX_SLOTS.lock().tex_get_res_desc(tex_handle, out)
}

pub fn global_tex_get_tex_desc(tex_handle: u64, out: &mut [u8; DESC_BYTES]) -> i32 {
    GLOBAL_TEX_SLOTS.lock().tex_get_tex_desc(tex_handle, out)
}

pub fn global_tex_get_view_desc(tex_handle: u64, out: &mut [u8; DESC_BYTES]) -> i32 {
    GLOBAL_TEX_SLOTS.lock().tex_get_view_desc(tex_handle, out)
}

pub fn global_surf_prepare(
    dev_idx: i32,
    res_desc: &[u8; DESC_BYTES],
    arr_view: Option<&GclRsArrayView>,
) -> GclRsSurfCreateOut {
    GLOBAL_TEX_SLOTS
        .lock()
        .surf_prepare(dev_idx, res_desc, arr_view)
}

pub fn global_surf_release(tic_idx: u32) {
    GLOBAL_TEX_SLOTS.lock().surf_release(tic_idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_linear_res(ptr: u64, fmt: u32, ch: u32, bytes: u64) -> [u8; DESC_BYTES] {
        let mut rd = [0u8; DESC_BYTES];
        rd[0..4].copy_from_slice(&CU_RESOURCE_TYPE_LINEAR.to_le_bytes());
        rd[8..16].copy_from_slice(&ptr.to_le_bytes());
        rd[16..20].copy_from_slice(&fmt.to_le_bytes());
        rd[20..24].copy_from_slice(&ch.to_le_bytes());
        rd[24..32].copy_from_slice(&bytes.to_le_bytes());
        rd
    }

    fn make_pitch2d_res(
        ptr: u64,
        fmt: u32,
        ch: u32,
        w: u64,
        h: u64,
        pitch: u64,
    ) -> [u8; DESC_BYTES] {
        let mut rd = [0u8; DESC_BYTES];
        rd[0..4].copy_from_slice(&CU_RESOURCE_TYPE_PITCH2D.to_le_bytes());
        rd[8..16].copy_from_slice(&ptr.to_le_bytes());
        rd[16..20].copy_from_slice(&fmt.to_le_bytes());
        rd[20..24].copy_from_slice(&ch.to_le_bytes());
        rd[24..32].copy_from_slice(&w.to_le_bytes());
        rd[32..40].copy_from_slice(&h.to_le_bytes());
        rd[40..48].copy_from_slice(&pitch.to_le_bytes());
        rd
    }

    fn make_array_res(arr_handle: u64) -> [u8; DESC_BYTES] {
        let mut rd = [0u8; DESC_BYTES];
        rd[0..4].copy_from_slice(&CU_RESOURCE_TYPE_ARRAY.to_le_bytes());
        rd[8..16].copy_from_slice(&arr_handle.to_le_bytes());
        rd
    }

    fn make_tex_desc(au: u32, av: u32, ap: u32, filter: u32, flags: u32) -> [u8; DESC_BYTES] {
        let mut td = [0u8; DESC_BYTES];
        td[0..4].copy_from_slice(&au.to_le_bytes());
        td[4..8].copy_from_slice(&av.to_le_bytes());
        td[8..12].copy_from_slice(&ap.to_le_bytes());
        td[12..16].copy_from_slice(&filter.to_le_bytes());
        td[16..20].copy_from_slice(&flags.to_le_bytes());
        td
    }

    #[test]
    fn array_and_mipmap_planning() {
        // Default channels=0 normalizes to 1; height=0 / depth=0 normalize to 1.
        let p = plan_array_create(64, 0, 0, 0x20, 0, 0).unwrap();
        assert_eq!(p.width, 64);
        assert_eq!(p.height, 1);
        assert_eq!(p.depth, 1);
        assert_eq!(p.channels, 1);
        assert_eq!(p.pitch, 256);
        assert_eq!(p.total_bytes, 256);

        // 3D RGBA float16 array.
        let p3 = plan_array_create(32, 16, 4, 0x10, 4, 2).unwrap();
        assert_eq!(p3.pitch, 32 * 4 * 2);
        assert_eq!(p3.total_bytes, 32 * 4 * 2 * 16 * 4);
        assert_eq!(p3.flags, 2);

        // Reject invalid width, channels, format, flags, overflow.
        assert_eq!(plan_array_create(0, 16, 1, 0x20, 4, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(plan_array_create(16, 16, 1, 0x20, 3, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(plan_array_create(16, 16, 1, 0x55, 1, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(plan_array_create(16, 16, 1, 0x20, 1, 0x80), Err(CUDA_ERROR_INVALID_VALUE));

        // Mipmap halving across 5 levels (16x8x2 -> 8x4x1 -> 4x2x1 -> 2x1x1 -> 1x1x1).
        let mut levels = [GclRsArrayPlan::default(); MAX_MIPMAP_LEVELS];
        let n = plan_mipmap_levels(16, 8, 2, 0x01, 4, 0, 5, &mut levels).unwrap();
        assert_eq!(n, 5);
        assert_eq!((levels[0].width, levels[0].height, levels[0].depth), (16, 8, 2));
        assert_eq!((levels[1].width, levels[1].height, levels[1].depth), (8, 4, 1));
        assert_eq!((levels[2].width, levels[2].height, levels[2].depth), (4, 2, 1));
        assert_eq!((levels[3].width, levels[3].height, levels[3].depth), (2, 1, 1));
        assert_eq!((levels[4].width, levels[4].height, levels[4].depth), (1, 1, 1));
        assert_eq!(levels[4].total_bytes, 4);

        // Invalid mipmap level counts.
        assert_eq!(
            plan_mipmap_levels(16, 16, 1, 0x20, 1, 0, 0, &mut levels),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            plan_mipmap_levels(16, 16, 1, 0x20, 1, 0, 17, &mut levels),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
    }

    #[test]
    fn tex_create_linear_pitch2d_and_array_blobs() {
        let mut tbl = TexSlotTable::new();

        // 1) Linear buffer texture
        let rd_lin = make_linear_res(0x80_4100_0000, 0x20, 1, 1024);
        let td = make_tex_desc(1, 2, 3, 1, 0);
        let vd = [0xABu8; DESC_BYTES];
        let out_lin = tbl.tex_create(0, &rd_lin, &td, Some(&vd), None).unwrap();
        assert_eq!(out_lin.tic_idx, 1);
        assert_eq!(out_lin.tsc_idx, 2);
        assert_eq!(out_lin.upload_hw, 1);
        assert_eq!(out_lin.handle, tex_desc::pack_tex_handle(1, 2));
        assert_eq!(
            &out_lin.blob[0..8],
            &tex_desc::encode_tic_linear(0x80_4100_0000, 0x20, 1, 1024, true)
        );
        assert_eq!(&out_lin.blob[8..16], &tex_desc::encode_tsc(1, 2, 3, 1, false));

        // Descriptor readback roundtrip
        let mut got_rd = [0u8; DESC_BYTES];
        let mut got_td = [0u8; DESC_BYTES];
        let mut got_vd = [0u8; DESC_BYTES];
        assert_eq!(tbl.tex_get_res_desc(out_lin.handle, &mut got_rd), CUDA_SUCCESS);
        assert_eq!(tbl.tex_get_tex_desc(out_lin.handle, &mut got_td), CUDA_SUCCESS);
        assert_eq!(tbl.tex_get_view_desc(out_lin.handle, &mut got_vd), CUDA_SUCCESS);
        assert_eq!(got_rd, rd_lin);
        assert_eq!(got_td, td);
        assert_eq!(got_vd, vd);

        // 2) Pitch2D texture without view_desc
        let rd_p2d = make_pitch2d_res(0x80_4300_0000, 0x01, 1, 64, 32, 128);
        let td_norm = make_tex_desc(0, 0, 0, 1, 2); // norm_coords=1
        let out_p2d = tbl.tex_create(0, &rd_p2d, &td_norm, None, None).unwrap();
        assert_eq!(out_p2d.tic_idx, 2);
        assert_eq!(out_p2d.upload_hw, 1);
        assert_eq!(
            &out_p2d.blob[0..8],
            &tex_desc::encode_tic_pitch2d(0x80_4300_0000, 0x01, 1, 64, 32, 128, true, true)
        );
        assert_eq!(
            tbl.tex_get_view_desc(out_p2d.handle, &mut got_vd),
            CUDA_ERROR_INVALID_VALUE
        );

        // 3) 3D Array texture (Blender Cycles volume texture)
        let rd_arr = make_array_res(0xDEAD_BEEF);
        let arr = GclRsArrayView {
            w: 16,
            h: 8,
            d: 4,
            fmt: 0x20,
            chans: 4,
            flags: 0,
            _pad: 0,
            dptr: 0x80_4200_0000,
        };
        let out_arr = tbl.tex_create(0, &rd_arr, &td_norm, None, Some(&arr)).unwrap();
        assert_eq!(out_arr.tic_idx, 3);
        assert_eq!(out_arr.upload_hw, 1);
        assert_eq!(
            &out_arr.blob[0..8],
            &tex_desc::encode_tic_array(0x80_4200_0000, 16, 8, 4, 0x20, 4, true, true, false)
        );
        assert_eq!(&out_arr.blob[8..16], &tex_desc::encode_tsc(0, 0, 0, 1, true));

        // Destroy slot 1 and verify reuse picks slot 1 again
        assert_eq!(tbl.tex_destroy(out_lin.handle), CUDA_SUCCESS);
        assert_eq!(
            tbl.tex_get_res_desc(out_lin.handle, &mut got_rd),
            CUDA_ERROR_INVALID_VALUE
        );
        let reused = tbl.tex_create(0, &rd_lin, &td, None, None).unwrap();
        assert_eq!(reused.tic_idx, 1);
    }

    #[test]
    fn tex_validation_failure_does_not_leak_slots_and_exhaustion() {
        let mut tbl = TexSlotTable::new();
        let bad_rd = [0xFFu8; DESC_BYTES];
        let td = make_tex_desc(0, 0, 0, 0, 0);
        assert_eq!(
            tbl.tex_create(0, &bad_rd, &td, None, None),
            Err(CUDA_ERROR_INVALID_VALUE)
        );

        // First valid allocation still gets slot 1.
        let rd = make_linear_res(0x1000, 0x20, 1, 256);
        let first = tbl.tex_create(0, &rd, &td, None, None).unwrap();
        assert_eq!(first.tic_idx, 1);

        // Fill remaining 1022 slots (2..1024), then next fails with OOM.
        for expected in 2..MAX_HW_TEX_SLOTS {
            let o = tbl.tex_create(0, &rd, &td, None, None).unwrap();
            assert_eq!(o.tic_idx, expected as u32);
        }
        assert_eq!(
            tbl.tex_create(0, &rd, &td, None, None),
            Err(CUDA_ERROR_OUT_OF_MEMORY)
        );
    }

    #[test]
    fn surface_slot_allocation_encoding_and_release() {
        let mut tbl = TexSlotTable::new();
        let rd_arr = make_array_res(0x1234);
        let arr = GclRsArrayView {
            w: 32,
            h: 16,
            d: 1,
            fmt: 0x20,
            chans: 1,
            flags: 0,
            _pad: 0,
            dptr: 0x80_4200_0000,
        };
        let out = tbl.surf_prepare(0, &rd_arr, Some(&arr));
        assert_eq!(out.tic_idx, SURF_SLOT_BASE as u32);
        assert_eq!(out.upload_hw, 1);
        assert_eq!(
            &out.blob[0..8],
            &tex_desc::encode_tic_array(0x80_4200_0000, 32, 16, 1, 0x20, 1, true, false, true)
        );
        assert_eq!(&out.blob[8..16], &[0u32; 8]);

        // Release and re-allocate reuses SURF_SLOT_BASE.
        tbl.surf_release(out.tic_idx);
        let out2 = tbl.surf_prepare(0, &rd_arr, None);
        assert_eq!(out2.tic_idx, SURF_SLOT_BASE as u32);
        assert_eq!(out2.upload_hw, 0);

        // Out-of-range release is a safe no-op.
        tbl.surf_release(0);
        tbl.surf_release(10);
        tbl.surf_release(2000);
    }
}
