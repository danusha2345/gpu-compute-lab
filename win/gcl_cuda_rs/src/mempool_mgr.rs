//! Pure `#![no_std]` CUDA Memory Pool Manager & Graphics/GL Interop Backing Registry.
//!
//! Replaces the C linked-list memory pool manager (`g_default_pools`, `g_cur_pools`,
//! `g_custom_pools`, `pool_lock`) and the C graphics interop backing table
//! (`g_gfx_backing[512]`, GL image target switch, fallback 3D array descriptor planner)
//! in `win/gcl_kmdf/gcl_nvcuda.c` with fixed-capacity, generation-tagged,
//! `SpinLock`-protected `#![no_std]` registries.
//!
//! Lock ordering contract with `gcl_nvcuda.c`:
//! `g_cs -> dc->dev_cs -> Rust SpinLock` (never inverted; never invoke C callbacks
//! while holding a `SpinLock`).

use core::ffi::c_void;
use core::mem::{align_of, size_of};

use crate::graphics_interop::{
    is_valid_gl_image_target, GL_RENDERBUFFER, GL_TEXTURE_2D, GL_TEXTURE_2D_ARRAY,
    GL_TEXTURE_2D_MULTISAMPLE, GL_TEXTURE_2D_MULTISAMPLE_ARRAY, GL_TEXTURE_3D,
    GL_TEXTURE_CUBE_MAP, GL_TEXTURE_CUBE_MAP_ARRAY, GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
    GL_TEXTURE_CUBE_MAP_POSITIVE_X, GL_TEXTURE_RECTANGLE,
};
use crate::mem_ops::MemPoolStats;
use crate::spinlock::SpinLock;

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;
pub const CUDA_ERROR_NO_DEVICE: i32 = 100;
pub const CUDA_ERROR_INVALID_DEVICE: i32 = 101;
pub const CUDA_ERROR_PEER_ACCESS_UNSUPPORTED: i32 = 217;
pub const CUDA_ERROR_NOT_SUPPORTED: i32 = 801;

pub const MAX_DEVS: usize = 64;
pub const MAX_CUSTOM_POOLS: usize = 512;
pub const MAX_GFX_BACKING: usize = 512;

const POOL_HANDLE_TAG: u64 = 0x4D50_0000_0000_0000; // "MP"
const POOL_CUSTOM_BIAS: u64 = 0x100;

/// Encodes a default memory pool handle for device `dev` (`0..MAX_DEVS`).
/// Generation field (bits 32..48) is `0` for default pools.
#[inline]
pub const fn encode_default_pool_handle(dev: usize) -> u64 {
    POOL_HANDLE_TAG | (((dev as u64) + 1) << 4)
}

/// Encodes a custom memory pool handle for `slot` (`0..MAX_CUSTOM_POOLS`) and non-zero `gen_id`.
#[inline]
const fn encode_custom_pool_handle(slot: usize, gen_id: u32) -> u64 {
    POOL_HANDLE_TAG
        | (((gen_id as u64) & 0x0FFF_FFFF) << 20)
        | (((slot as u64) + POOL_CUSTOM_BIAS) << 4)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum DecodedPool {
    Default(usize),
    Custom { slot: usize, gen_id: u32 },
}

#[inline]
const fn decode_pool_handle(h: u64) -> Option<DecodedPool> {
    if h == 0 || (h & 0xF) != 0 || (h & 0xFFFF_0000_0000_0000) != POOL_HANDLE_TAG {
        return None;
    }
    let idx_field = (h >> 4) & 0xFFFF;
    let gen_id = ((h >> 20) & 0x0FFF_FFFF) as u32;
    if gen_id == 0 {
        if idx_field == 0 || idx_field > (MAX_DEVS as u64) {
            return None;
        }
        Some(DecodedPool::Default((idx_field - 1) as usize))
    } else {
        if idx_field < POOL_CUSTOM_BIAS {
            return None;
        }
        let slot = (idx_field - POOL_CUSTOM_BIAS) as usize;
        if slot >= MAX_CUSTOM_POOLS {
            return None;
        }
        Some(DecodedPool::Custom { slot, gen_id })
    }
}

#[derive(Copy, Clone, Debug)]
struct PoolEntry {
    dev: i32,
    used: bool,
    gen_id: u32,
    reuse_off: [bool; 3],
    release_threshold: u64,
    stats: MemPoolStats,
}

impl PoolEntry {
    const fn empty() -> Self {
        Self {
            dev: -1,
            used: false,
            gen_id: 0,
            reuse_off: [false; 3],
            release_threshold: 0,
            stats: MemPoolStats::new(),
        }
    }
}

/// Fixed-capacity `#![no_std]` CUDA memory pool registry.
pub struct MemPoolManager {
    default_pools: [PoolEntry; MAX_DEVS],
    cur_pools: [u64; MAX_DEVS],
    custom_pools: [PoolEntry; MAX_CUSTOM_POOLS],
}

impl MemPoolManager {
    pub const fn new() -> Self {
        Self {
            default_pools: [PoolEntry::empty(); MAX_DEVS],
            cur_pools: [0u64; MAX_DEVS],
            custom_pools: [PoolEntry::empty(); MAX_CUSTOM_POOLS],
        }
    }

    pub fn clear(&mut self) {
        let mut i = 0;
        while i < MAX_DEVS {
            self.default_pools[i] = PoolEntry::empty();
            self.cur_pools[i] = 0;
            i += 1;
        }
        let mut j = 0;
        while j < MAX_CUSTOM_POOLS {
            self.custom_pools[j] = PoolEntry::empty();
            j += 1;
        }
    }

    #[inline]
    fn valid_ndevs(ndevs: i32) -> usize {
        if ndevs <= 0 {
            0
        } else if (ndevs as usize) > MAX_DEVS {
            MAX_DEVS
        } else {
            ndevs as usize
        }
    }

    #[inline]
    fn lookup_ref(&self, pool: u64, ndevs: i32) -> Option<(i32, &PoolEntry)> {
        let limit = Self::valid_ndevs(ndevs);
        match decode_pool_handle(pool)? {
            DecodedPool::Default(dev) => {
                if dev < limit {
                    Some((dev as i32, &self.default_pools[dev]))
                } else {
                    None
                }
            }
            DecodedPool::Custom { slot, gen_id } => {
                let p = &self.custom_pools[slot];
                if p.used && p.gen_id == gen_id && p.dev >= 0 && (p.dev as usize) < limit {
                    Some((p.dev, p))
                } else {
                    None
                }
            }
        }
    }

    #[inline]
    fn lookup_mut(&mut self, pool: u64, ndevs: i32) -> Option<(i32, &mut PoolEntry)> {
        let limit = Self::valid_ndevs(ndevs);
        match decode_pool_handle(pool)? {
            DecodedPool::Default(dev) => {
                if dev < limit {
                    self.default_pools[dev].dev = dev as i32;
                    Some((dev as i32, &mut self.default_pools[dev]))
                } else {
                    None
                }
            }
            DecodedPool::Custom { slot, gen_id } => {
                let p = &mut self.custom_pools[slot];
                if p.used && p.gen_id == gen_id && p.dev >= 0 && (p.dev as usize) < limit {
                    Some((p.dev, p))
                } else {
                    None
                }
            }
        }
    }

    pub fn owner(&self, pool: u64, ndevs: i32) -> i32 {
        match self.lookup_ref(pool, ndevs) {
            Some((dev, _)) => dev,
            None => -1,
        }
    }

    pub fn get_pool(&mut self, dev: i32, ndevs: i32, current: bool) -> Result<u64, i32> {
        let limit = Self::valid_ndevs(ndevs);
        if dev < 0 || (dev as usize) >= limit {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let idx = dev as usize;
        self.default_pools[idx].dev = dev;
        if current && self.cur_pools[idx] != 0 {
            Ok(self.cur_pools[idx])
        } else {
            Ok(encode_default_pool_handle(idx))
        }
    }

    pub fn set_current_pool(&mut self, dev: i32, ndevs: i32, pool: u64) -> i32 {
        let limit = Self::valid_ndevs(ndevs);
        if dev < 0 || (dev as usize) >= limit {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let owner = self.owner(pool, ndevs);
        if owner != dev {
            return CUDA_ERROR_INVALID_VALUE;
        }
        self.cur_pools[dev as usize] = pool;
        CUDA_SUCCESS
    }

    /// Creates a custom memory pool from the 4-int prefix of `CUmemPoolProps`:
    /// `[alloc_type, handle_types, location.type, location.id]`.
    pub fn create(&mut self, props: [i32; 4], ndevs: i32) -> Result<u64, i32> {
        let limit = Self::valid_ndevs(ndevs);
        if props[0] != 1 || props[2] != 1 || props[3] < 0 || (props[3] as usize) >= limit {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        if props[1] != 0 {
            return Err(CUDA_ERROR_NOT_SUPPORTED);
        }
        let mut free_slot = None;
        let mut i = 0;
        while i < MAX_CUSTOM_POOLS {
            if !self.custom_pools[i].used {
                free_slot = Some(i);
                break;
            }
            i += 1;
        }
        let Some(slot) = free_slot else {
            return Err(CUDA_ERROR_OUT_OF_MEMORY);
        };
        let mut next_gen = self.custom_pools[slot].gen_id.wrapping_add(1) & 0x0FFF_FFFF;
        if next_gen == 0 {
            next_gen = 1;
        }
        self.custom_pools[slot] = PoolEntry {
            dev: props[3],
            used: true,
            gen_id: next_gen,
            reuse_off: [false; 3],
            release_threshold: 0,
            stats: MemPoolStats::new(),
        };
        Ok(encode_custom_pool_handle(slot, next_gen))
    }

    pub fn destroy(&mut self, pool: u64) -> i32 {
        let Some(DecodedPool::Custom { slot, gen_id }) = decode_pool_handle(pool) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        let p = &mut self.custom_pools[slot];
        if !p.used || p.gen_id != gen_id {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let dev = p.dev;
        p.used = false;
        p.dev = -1;
        p.reuse_off = [false; 3];
        p.release_threshold = 0;
        p.stats = MemPoolStats::new();
        if dev >= 0 && (dev as usize) < MAX_DEVS && self.cur_pools[dev as usize] == pool {
            self.cur_pools[dev as usize] = 0;
        }
        CUDA_SUCCESS
    }

    pub fn trim_to(&self, pool: u64, ndevs: i32, _min_bytes_to_keep: u64) -> i32 {
        if self.owner(pool, ndevs) < 0 {
            CUDA_ERROR_INVALID_VALUE
        } else {
            CUDA_SUCCESS
        }
    }

    pub fn set_attr_i32(&mut self, pool: u64, ndevs: i32, attr: i32, val: i32) -> i32 {
        if !(1..=3).contains(&attr) || (val != 0 && val != 1) {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some((_, p)) = self.lookup_mut(pool, ndevs) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        p.reuse_off[(attr - 1) as usize] = val == 0;
        CUDA_SUCCESS
    }

    pub fn set_attr_u64(&mut self, pool: u64, ndevs: i32, attr: i32, val: u64) -> i32 {
        let Some((_, p)) = self.lookup_mut(pool, ndevs) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        match attr {
            4 => {
                p.release_threshold = val;
                CUDA_SUCCESS
            }
            6 | 8 => {
                if val == 0 && p.stats.reset_high_attr(attr) {
                    CUDA_SUCCESS
                } else {
                    CUDA_ERROR_INVALID_VALUE
                }
            }
            _ => CUDA_ERROR_INVALID_VALUE,
        }
    }

    pub fn get_attr_i32(&self, pool: u64, ndevs: i32, attr: i32) -> Result<i32, i32> {
        if !(1..=3).contains(&attr) {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let Some((_, p)) = self.lookup_ref(pool, ndevs) else {
            return Err(CUDA_ERROR_INVALID_VALUE);
        };
        Ok(if p.reuse_off[(attr - 1) as usize] { 0 } else { 1 })
    }

    pub fn get_attr_u64(&self, pool: u64, ndevs: i32, attr: i32) -> Result<u64, i32> {
        let Some((_, p)) = self.lookup_ref(pool, ndevs) else {
            return Err(CUDA_ERROR_INVALID_VALUE);
        };
        match attr {
            4 => Ok(p.release_threshold),
            5 => Ok(p.stats.reserved_cur),
            6 => Ok(p.stats.reserved_high),
            7 => Ok(p.stats.used_cur),
            8 => Ok(p.stats.used_high),
            _ => Err(CUDA_ERROR_INVALID_VALUE),
        }
    }

    pub fn account_alloc(&mut self, pool: u64, ndevs: i32, bytes: u64) {
        if pool == 0 || bytes == 0 {
            return;
        }
        if let Some((_, p)) = self.lookup_mut(pool, ndevs) {
            p.stats.on_alloc(bytes);
        }
    }

    pub fn account_free(&mut self, pool: u64, ndevs: i32, bytes: u64) {
        if pool == 0 || bytes == 0 {
            return;
        }
        if let Some((_, p)) = self.lookup_mut(pool, ndevs) {
            p.stats.on_free(bytes);
        }
    }

    /// Validates `cuMemPoolSetAccess` descriptor list (`[loc_type, loc_id, flags]` per entry).
    pub fn set_access(&self, pool: u64, ndevs: i32, descs: &[[i32; 3]]) -> i32 {
        let limit = Self::valid_ndevs(ndevs);
        let owner = self.owner(pool, ndevs);
        if owner < 0 || descs.is_empty() || descs.len() > limit {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let mut seen = 0u64;
        for d in descs {
            if d[0] != 1 || d[1] < 0 || (d[1] as usize) >= limit {
                return CUDA_ERROR_INVALID_VALUE;
            }
            let bit = 1u64 << (d[1] as u32);
            if d[2] == 1 {
                return CUDA_ERROR_NOT_SUPPORTED;
            }
            if (seen & bit) != 0 || (d[2] != 0 && d[2] != 3) {
                return CUDA_ERROR_INVALID_VALUE;
            }
            seen |= bit;
            if owner == d[1] && d[2] == 0 {
                return CUDA_ERROR_INVALID_DEVICE;
            }
            if owner != d[1] && d[2] != 0 {
                return CUDA_ERROR_PEER_ACCESS_UNSUPPORTED;
            }
        }
        CUDA_SUCCESS
    }

    /// Queries `cuMemPoolGetAccess` for `location = [loc_type, loc_id]`.
    pub fn get_access(&self, pool: u64, ndevs: i32, location: [i32; 2]) -> Result<i32, i32> {
        let limit = Self::valid_ndevs(ndevs);
        let owner = self.owner(pool, ndevs);
        if owner < 0 || location[0] != 1 || location[1] < 0 || (location[1] as usize) >= limit {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        Ok(if location[1] == owner { 3 } else { 0 })
    }
}

impl Default for MemPoolManager {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Graphics / OpenGL Interop Backing Table & GL Image Target Planner
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GfxBackingRecord {
    pub owner_dev: i32,
    pub _pad: u32,
    pub owned_dptr: u64,
    pub owned_array: u64,
    pub owned_mip_array: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GlTargetInfo {
    pub bind_target: u32,
    pub binding_pname: u32,
    pub query_target: u32,
    pub has_depth: u32,
}

/// Binary-compatible with `CUDA_ARRAY3D_DESCRIPTOR` / `gcl_gl_arr3d_desc` on x64.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GlArr3DDesc {
    pub width: usize,
    pub height: usize,
    pub depth: usize,
    pub format: i32,
    pub num_channels: u32,
    pub flags: u32,
}

const _: () = {
    assert!(size_of::<GfxBackingRecord>() == 32);
    assert!(align_of::<GfxBackingRecord>() == 8);
    assert!(size_of::<GlTargetInfo>() == 16);
    assert!(align_of::<GlTargetInfo>() == 4);
    assert!(size_of::<GlArr3DDesc>() == 40);
    assert!(align_of::<GlArr3DDesc>() == 8);
};

#[derive(Copy, Clone)]
struct GfxBackingSlot {
    res_handle: u64,
    record: GfxBackingRecord,
    used: bool,
}

impl GfxBackingSlot {
    const fn empty() -> Self {
        Self {
            res_handle: 0,
            record: GfxBackingRecord {
                owner_dev: -1,
                _pad: 0,
                owned_dptr: 0,
                owned_array: 0,
                owned_mip_array: 0,
            },
            used: false,
        }
    }
}

pub struct GfxBackingTable {
    slots: [GfxBackingSlot; MAX_GFX_BACKING],
}

impl GfxBackingTable {
    pub const fn new() -> Self {
        Self {
            slots: [GfxBackingSlot::empty(); MAX_GFX_BACKING],
        }
    }

    pub fn clear(&mut self) {
        let mut i = 0;
        while i < MAX_GFX_BACKING {
            self.slots[i] = GfxBackingSlot::empty();
            i += 1;
        }
    }

    pub fn record(&mut self, res_handle: u64, rec: GfxBackingRecord) -> bool {
        if res_handle == 0 {
            return false;
        }
        let mut i = 0;
        while i < MAX_GFX_BACKING {
            if !self.slots[i].used {
                self.slots[i] = GfxBackingSlot {
                    res_handle,
                    record: rec,
                    used: true,
                };
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn take(&mut self, res_handle: u64) -> Option<GfxBackingRecord> {
        if res_handle == 0 {
            return None;
        }
        let mut i = 0;
        while i < MAX_GFX_BACKING {
            if self.slots[i].used && self.slots[i].res_handle == res_handle {
                let rec = self.slots[i].record;
                self.slots[i] = GfxBackingSlot::empty();
                return Some(rec);
            }
            i += 1;
        }
        None
    }

    pub fn get_mip(&self, res_handle: u64) -> Option<u64> {
        if res_handle == 0 {
            return None;
        }
        let mut i = 0;
        while i < MAX_GFX_BACKING {
            if self.slots[i].used && self.slots[i].res_handle == res_handle {
                let mip = self.slots[i].record.owned_mip_array;
                return if mip != 0 { Some(mip) } else { None };
            }
            i += 1;
        }
        None
    }
}

impl Default for GfxBackingTable {
    fn default() -> Self {
        Self::new()
    }
}

/// Resolves OpenGL bind/query target metadata for `cuGraphicsGLRegisterImage` probing.
pub const fn gl_target_info(target: u32) -> Option<GlTargetInfo> {
    match target {
        GL_TEXTURE_2D => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_2D,
            binding_pname: 0x8069, // GL_TEXTURE_BINDING_2D
            query_target: GL_TEXTURE_2D,
            has_depth: 0,
        }),
        GL_TEXTURE_RECTANGLE => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_RECTANGLE,
            binding_pname: 0x84F6, // GL_TEXTURE_BINDING_RECTANGLE
            query_target: GL_TEXTURE_RECTANGLE,
            has_depth: 0,
        }),
        GL_TEXTURE_3D => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_3D,
            binding_pname: 0x806A, // GL_TEXTURE_BINDING_3D
            query_target: GL_TEXTURE_3D,
            has_depth: 1,
        }),
        GL_TEXTURE_CUBE_MAP => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_CUBE_MAP,
            binding_pname: 0x8514, // GL_TEXTURE_BINDING_CUBE_MAP
            query_target: GL_TEXTURE_CUBE_MAP_POSITIVE_X,
            has_depth: 0,
        }),
        GL_TEXTURE_CUBE_MAP_POSITIVE_X..=GL_TEXTURE_CUBE_MAP_NEGATIVE_Z => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_CUBE_MAP,
            binding_pname: 0x8514, // GL_TEXTURE_BINDING_CUBE_MAP
            query_target: target,
            has_depth: 0,
        }),
        GL_TEXTURE_2D_ARRAY => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_2D_ARRAY,
            binding_pname: 0x8C1D, // GL_TEXTURE_BINDING_2D_ARRAY
            query_target: GL_TEXTURE_2D_ARRAY,
            has_depth: 1,
        }),
        GL_TEXTURE_CUBE_MAP_ARRAY => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_CUBE_MAP_ARRAY,
            binding_pname: 0x900A, // GL_TEXTURE_BINDING_CUBE_MAP_ARRAY
            query_target: GL_TEXTURE_CUBE_MAP_ARRAY,
            has_depth: 1,
        }),
        GL_TEXTURE_2D_MULTISAMPLE => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_2D_MULTISAMPLE,
            binding_pname: 0x9104, // GL_TEXTURE_BINDING_2D_MULTISAMPLE
            query_target: GL_TEXTURE_2D_MULTISAMPLE,
            has_depth: 0,
        }),
        GL_TEXTURE_2D_MULTISAMPLE_ARRAY => Some(GlTargetInfo {
            bind_target: GL_TEXTURE_2D_MULTISAMPLE_ARRAY,
            binding_pname: 0x9105, // GL_TEXTURE_BINDING_2D_MULTISAMPLE_ARRAY
            query_target: GL_TEXTURE_2D_MULTISAMPLE_ARRAY,
            has_depth: 1,
        }),
        GL_RENDERBUFFER => Some(GlTargetInfo {
            bind_target: GL_RENDERBUFFER,
            binding_pname: 0x8CA7, // GL_RENDERBUFFER_BINDING
            query_target: GL_RENDERBUFFER,
            has_depth: 0,
        }),
        _ => None,
    }
}

/// Builds the ordered `CUDA_ARRAY3D_DESCRIPTOR` fallback ladder for `cuGraphicsGLRegisterImage`.
#[allow(clippy::too_many_arguments)]
pub fn gl_plan_image_descs(
    target: u32,
    reg_flags: u32,
    has_probed: bool,
    probed_w: usize,
    probed_h: usize,
    probed_d: usize,
    probed_fmt: i32,
    probed_chans: u32,
    out: &mut [GlArr3DDesc],
) -> usize {
    if !is_valid_gl_image_target(target) || out.is_empty() {
        return 0;
    }
    let mut arr_flags = 0u32;
    if (reg_flags & 0x04) != 0 {
        arr_flags |= 0x02; // CUDA_ARRAY3D_SURFACE_LDST
    }
    if (reg_flags & 0x08) != 0 {
        arr_flags |= 0x08; // CUDA_ARRAY3D_TEXTURE_GATHER
    }
    let mut depth: usize = 1;
    if target == GL_TEXTURE_CUBE_MAP {
        depth = 6;
        arr_flags |= 0x04; // CUDA_ARRAY3D_CUBEMAP
    } else if target == GL_TEXTURE_2D_ARRAY
        || target == GL_TEXTURE_CUBE_MAP_ARRAY
        || target == GL_TEXTURE_2D_MULTISAMPLE_ARRAY
    {
        arr_flags |= 0x01; // CUDA_ARRAY3D_LAYERED
    } else if target == GL_TEXTURE_3D {
        depth = 16;
    }

    let is_3d = target == GL_TEXTURE_3D;
    let mut n = 0usize;
    if has_probed && probed_w > 0 && probed_h > 0 && n < out.len() {
        out[n] = GlArr3DDesc {
            width: probed_w,
            height: probed_h,
            depth: if probed_d > 0 { probed_d } else { depth },
            format: probed_fmt,
            num_channels: probed_chans,
            flags: arr_flags,
        };
        n += 1;
    }

    let fallbacks = [
        GlArr3DDesc {
            width: if is_3d { 256 } else { 4096 },
            height: if is_3d { 256 } else { 2160 },
            depth,
            format: 0x20, // CU_AD_FORMAT_FLOAT
            num_channels: 4,
            flags: arr_flags,
        },
        GlArr3DDesc {
            width: if is_3d { 128 } else { 3840 },
            height: if is_3d { 128 } else { 2160 },
            depth,
            format: 0x10, // CU_AD_FORMAT_HALF
            num_channels: 4,
            flags: arr_flags,
        },
        GlArr3DDesc {
            width: if is_3d { 64 } else { 1920 },
            height: if is_3d { 64 } else { 1080 },
            depth,
            format: 0x10, // CU_AD_FORMAT_HALF
            num_channels: 4,
            flags: arr_flags,
        },
        GlArr3DDesc {
            width: 256,
            height: 256,
            depth: if depth > 6 { 4 } else { depth },
            format: 0x01, // CU_AD_FORMAT_UNSIGNED_INT8
            num_channels: 4,
            flags: arr_flags,
        },
    ];

    for fb in fallbacks {
        if n >= out.len() {
            break;
        }
        out[n] = fb;
        n += 1;
    }
    n
}

// ---------------------------------------------------------------------------
// Global SpinLock-protected registries & C FFI entrypoints
// ---------------------------------------------------------------------------

static GLOBAL_MEMPOOLS: SpinLock<MemPoolManager> = SpinLock::new(MemPoolManager::new());
static GLOBAL_GFX_BACKING: SpinLock<GfxBackingTable> = SpinLock::new(GfxBackingTable::new());

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_owner(pool_handle: u64, ndevs: i32) -> i32 {
    GLOBAL_MEMPOOLS.lock().owner(pool_handle, ndevs)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_get(
    dev: i32,
    ndevs: i32,
    current: i32,
    out_handle: *mut u64,
) -> i32 {
    if out_handle.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    match GLOBAL_MEMPOOLS.lock().get_pool(dev, ndevs, current != 0) {
        Ok(h) => {
            unsafe { out_handle.write_unaligned(h) };
            CUDA_SUCCESS
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_set_current(
    dev: i32,
    ndevs: i32,
    pool_handle: u64,
) -> i32 {
    GLOBAL_MEMPOOLS
        .lock()
        .set_current_pool(dev, ndevs, pool_handle)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_create(
    props: *const c_void,
    ndevs: i32,
    out_handle: *mut u64,
) -> i32 {
    if props.is_null() || out_handle.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let v = unsafe { (props as *const [i32; 4]).read_unaligned() };
    match GLOBAL_MEMPOOLS.lock().create(v, ndevs) {
        Ok(h) => {
            unsafe { out_handle.write_unaligned(h) };
            CUDA_SUCCESS
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_destroy(pool_handle: u64) -> i32 {
    GLOBAL_MEMPOOLS.lock().destroy(pool_handle)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_trim_to(
    pool_handle: u64,
    ndevs: i32,
    min_bytes_to_keep: u64,
) -> i32 {
    GLOBAL_MEMPOOLS
        .lock()
        .trim_to(pool_handle, ndevs, min_bytes_to_keep)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_set_attribute(
    pool_handle: u64,
    ndevs: i32,
    attr: i32,
    value: *const c_void,
) -> i32 {
    if value.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let mut mgr = GLOBAL_MEMPOOLS.lock();
    if (1..=3).contains(&attr) {
        let v = unsafe { (value as *const i32).read_unaligned() };
        mgr.set_attr_i32(pool_handle, ndevs, attr, v)
    } else if attr == 4 || attr == 6 || attr == 8 {
        let v = unsafe { (value as *const u64).read_unaligned() };
        mgr.set_attr_u64(pool_handle, ndevs, attr, v)
    } else {
        CUDA_ERROR_INVALID_VALUE
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_get_attribute(
    pool_handle: u64,
    ndevs: i32,
    attr: i32,
    value: *mut c_void,
) -> i32 {
    if value.is_null() || !(1..=8).contains(&attr) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let mgr = GLOBAL_MEMPOOLS.lock();
    if attr <= 3 {
        match mgr.get_attr_i32(pool_handle, ndevs, attr) {
            Ok(v) => {
                unsafe { (value as *mut i32).write_unaligned(v) };
                CUDA_SUCCESS
            }
            Err(rc) => rc,
        }
    } else {
        match mgr.get_attr_u64(pool_handle, ndevs, attr) {
            Ok(v) => {
                unsafe { (value as *mut u64).write_unaligned(v) };
                CUDA_SUCCESS
            }
            Err(rc) => rc,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_account_alloc(pool_handle: u64, ndevs: i32, bytes: u64) {
    GLOBAL_MEMPOOLS
        .lock()
        .account_alloc(pool_handle, ndevs, bytes);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_account_free(pool_handle: u64, ndevs: i32, bytes: u64) {
    GLOBAL_MEMPOOLS
        .lock()
        .account_free(pool_handle, ndevs, bytes);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_set_access(
    pool_handle: u64,
    ndevs: i32,
    map: *const c_void,
    count: usize,
) -> i32 {
    let limit = MemPoolManager::valid_ndevs(ndevs);
    if map.is_null() || count == 0 || count > limit {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let mut stack_descs = [[0i32; 3]; MAX_DEVS];
    let mut i = 0;
    while i < count {
        stack_descs[i] = unsafe { ((map as *const [i32; 3]).add(i)).read_unaligned() };
        i += 1;
    }
    GLOBAL_MEMPOOLS
        .lock()
        .set_access(pool_handle, ndevs, &stack_descs[..count])
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_mempool_get_access(
    pool_handle: u64,
    ndevs: i32,
    location: *const c_void,
    out_flags: *mut i32,
) -> i32 {
    if location.is_null() || out_flags.is_null() {
        return CUDA_ERROR_INVALID_VALUE;
    }
    let loc = unsafe { (location as *const [i32; 2]).read_unaligned() };
    match GLOBAL_MEMPOOLS.lock().get_access(pool_handle, ndevs, loc) {
        Ok(flags) => {
            unsafe { out_flags.write_unaligned(flags) };
            CUDA_SUCCESS
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_backing_record(
    res_handle: u64,
    dev: i32,
    dptr: u64,
    arr: u64,
    mip: u64,
) -> i32 {
    let ok = GLOBAL_GFX_BACKING.lock().record(
        res_handle,
        GfxBackingRecord {
            owner_dev: dev,
            _pad: 0,
            owned_dptr: dptr,
            owned_array: arr,
            owned_mip_array: mip,
        },
    );
    if ok { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_backing_take(
    res_handle: u64,
    out_rec: *mut GfxBackingRecord,
) -> i32 {
    if out_rec.is_null() {
        return 0;
    }
    match GLOBAL_GFX_BACKING.lock().take(res_handle) {
        Some(rec) => {
            unsafe { out_rec.write_unaligned(rec) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_backing_get_mip(res_handle: u64, out_mip: *mut u64) -> i32 {
    if out_mip.is_null() {
        return 0;
    }
    match GLOBAL_GFX_BACKING.lock().get_mip(res_handle) {
        Some(mip) => {
            unsafe { out_mip.write_unaligned(mip) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gl_target_info(target: u32, out_info: *mut GlTargetInfo) -> i32 {
    match gl_target_info(target) {
        Some(info) => {
            if !out_info.is_null() {
                unsafe { out_info.write_unaligned(info) };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gl_plan_image_descs(
    target: u32,
    reg_flags: u32,
    has_probed: i32,
    probed_w: usize,
    probed_h: usize,
    probed_d: usize,
    probed_fmt: i32,
    probed_chans: u32,
    out_descs: *mut GlArr3DDesc,
    out_cap: usize,
) -> u32 {
    if out_descs.is_null() || out_cap == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out_descs, out_cap) };
    gl_plan_image_descs(
        target,
        reg_flags,
        has_probed != 0,
        probed_w,
        probed_h,
        probed_d,
        probed_fmt,
        probed_chans,
        slice,
    ) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_gfx_enum_devices(
    ndevs: i32,
    list: i32,
    max_devs: u32,
    out_devs: *mut i32,
    out_count: *mut u32,
) -> i32 {
    if out_count.is_null() || !(1..=3).contains(&list) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if ndevs <= 0 {
        unsafe { out_count.write_unaligned(0) };
        return CUDA_ERROR_NO_DEVICE;
    }
    let total = ndevs as u32;
    let n = if !out_devs.is_null() && max_devs < total {
        max_devs
    } else {
        total
    };
    if !out_devs.is_null() {
        let mut i = 0u32;
        while i < n {
            unsafe { out_devs.add(i as usize).write_unaligned(i as i32) };
            i += 1;
        }
    }
    unsafe { out_count.write_unaligned(if !out_devs.is_null() { n } else { total }) };
    CUDA_SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn default_and_custom_pool_lifecycle_and_stale_handle_guard() {
        let mut mgr = MemPoolManager::new();
        // Out-of-range device rejected
        assert_eq!(mgr.get_pool(-1, 2, false), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(mgr.get_pool(2, 2, false), Err(CUDA_ERROR_INVALID_VALUE));

        let d0 = mgr.get_pool(0, 2, false).unwrap();
        let d1 = mgr.get_pool(1, 2, false).unwrap();
        assert_ne!(d0, d1);
        assert_eq!(mgr.get_pool(0, 2, true), Ok(d0));
        assert_eq!(mgr.owner(d0, 2), 0);
        assert_eq!(mgr.owner(d1, 2), 1);
        assert_eq!(mgr.owner(d1, 1), -1); // out of ndevs range
        assert_eq!(mgr.destroy(d0), CUDA_ERROR_INVALID_VALUE); // default pools cannot be destroyed

        // Create custom pool on device 1
        assert_eq!(mgr.create([2, 0, 1, 0], 2), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(mgr.create([1, 1, 1, 0], 2), Err(CUDA_ERROR_NOT_SUPPORTED));
        assert_eq!(mgr.create([1, 0, 2, 0], 2), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(mgr.create([1, 0, 1, 2], 2), Err(CUDA_ERROR_INVALID_VALUE));

        let c1 = mgr.create([1, 0, 1, 1], 2).unwrap();
        assert_eq!(mgr.owner(c1, 2), 1);
        // Cannot set dev 0 current pool to dev 1 pool
        assert_eq!(mgr.set_current_pool(0, 2, c1), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(mgr.set_current_pool(1, 2, c1), CUDA_SUCCESS);
        assert_eq!(mgr.get_pool(1, 2, true), Ok(c1));
        assert_eq!(mgr.get_pool(1, 2, false), Ok(d1));

        // Destroy resets current pool to default and rejects stale handle
        assert_eq!(mgr.destroy(c1), CUDA_SUCCESS);
        assert_eq!(mgr.destroy(c1), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(mgr.owner(c1, 2), -1);
        assert_eq!(mgr.get_pool(1, 2, true), Ok(d1));

        // Re-creating reuses slot with a new generation
        let c2 = mgr.create([1, 0, 1, 1], 2).unwrap();
        assert_ne!(c1, c2);
        assert_eq!(mgr.owner(c1, 2), -1);
        assert_eq!(mgr.owner(c2, 2), 1);
    }

    #[test]
    fn mempool_attributes_and_stats_accounting() {
        let mut mgr = MemPoolManager::new();
        let p = mgr.get_pool(0, 2, false).unwrap();

        // Reuse flags default to 1 (enabled)
        for attr in 1..=3 {
            assert_eq!(mgr.get_attr_i32(p, 2, attr), Ok(1));
            assert_eq!(mgr.set_attr_i32(p, 2, attr, 0), CUDA_SUCCESS);
            assert_eq!(mgr.get_attr_i32(p, 2, attr), Ok(0));
            assert_eq!(mgr.set_attr_i32(p, 2, attr, 2), CUDA_ERROR_INVALID_VALUE);
        }

        // Release threshold
        assert_eq!(mgr.get_attr_u64(p, 2, 4), Ok(0));
        assert_eq!(mgr.set_attr_u64(p, 2, 4, 1 << 24), CUDA_SUCCESS);
        assert_eq!(mgr.get_attr_u64(p, 2, 4), Ok(1 << 24));

        // Stats accounting + high-watermark reset
        mgr.account_alloc(p, 2, 4096);
        mgr.account_alloc(p, 2, 8192);
        assert_eq!(mgr.get_attr_u64(p, 2, 5), Ok(12288)); // reserved_cur
        assert_eq!(mgr.get_attr_u64(p, 2, 6), Ok(12288)); // reserved_high
        assert_eq!(mgr.get_attr_u64(p, 2, 7), Ok(12288)); // used_cur
        assert_eq!(mgr.get_attr_u64(p, 2, 8), Ok(12288)); // used_high

        mgr.account_free(p, 2, 8192);
        assert_eq!(mgr.get_attr_u64(p, 2, 5), Ok(4096));
        assert_eq!(mgr.get_attr_u64(p, 2, 6), Ok(12288));
        assert_eq!(mgr.get_attr_u64(p, 2, 7), Ok(4096));
        assert_eq!(mgr.get_attr_u64(p, 2, 8), Ok(12288));

        // Non-zero reset rejected, zero resets high to cur
        assert_eq!(mgr.set_attr_u64(p, 2, 6, 1), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(mgr.set_attr_u64(p, 2, 6, 0), CUDA_SUCCESS);
        assert_eq!(mgr.get_attr_u64(p, 2, 6), Ok(4096));
        assert_eq!(mgr.set_attr_u64(p, 2, 8, 0), CUDA_SUCCESS);
        assert_eq!(mgr.get_attr_u64(p, 2, 8), Ok(4096));
        assert_eq!(mgr.trim_to(p, 2, 0), CUDA_SUCCESS);
        assert_eq!(mgr.trim_to(0, 2, 0), CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn mempool_access_validation_multi_gpu() {
        let mut mgr = MemPoolManager::new();
        let p0 = mgr.get_pool(0, 2, false).unwrap();

        assert_eq!(mgr.get_access(p0, 2, [1, 0]), Ok(3));
        assert_eq!(mgr.get_access(p0, 2, [1, 1]), Ok(0));
        assert_eq!(mgr.get_access(p0, 2, [2, 0]), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(mgr.get_access(p0, 2, [1, 2]), Err(CUDA_ERROR_INVALID_VALUE));

        // Valid: owner=3, peer=0
        assert_eq!(mgr.set_access(p0, 2, &[[1, 0, 3], [1, 1, 0]]), CUDA_SUCCESS);
        // Duplicate device rejected
        assert_eq!(
            mgr.set_access(p0, 2, &[[1, 0, 3], [1, 0, 3]]),
            CUDA_ERROR_INVALID_VALUE
        );
        // Read-only (1) not supported
        assert_eq!(mgr.set_access(p0, 2, &[[1, 0, 1]]), CUDA_ERROR_NOT_SUPPORTED);
        // Revoking owner access -> INVALID_DEVICE
        assert_eq!(mgr.set_access(p0, 2, &[[1, 0, 0]]), CUDA_ERROR_INVALID_DEVICE);
        // Granting remote peer access -> PEER_ACCESS_UNSUPPORTED
        assert_eq!(
            mgr.set_access(p0, 2, &[[1, 1, 3]]),
            CUDA_ERROR_PEER_ACCESS_UNSUPPORTED
        );
    }

    #[test]
    fn gfx_backing_table_and_gl_planner() {
        let mut tbl = GfxBackingTable::new();
        let rec = GfxBackingRecord {
            owner_dev: 1,
            _pad: 0,
            owned_dptr: 0x80_0000_1000,
            owned_array: 0x1234,
            owned_mip_array: 0x5678,
        };
        assert!(!tbl.record(0, rec));
        assert!(tbl.record(0x1000_0001, rec));
        assert_eq!(tbl.get_mip(0x1000_0001), Some(0x5678));
        assert_eq!(tbl.get_mip(0x9999), None);
        assert_eq!(tbl.take(0x1000_0001), Some(rec));
        assert_eq!(tbl.take(0x1000_0001), None);

        // GL target info
        let t2d = gl_target_info(GL_TEXTURE_2D).unwrap();
        assert_eq!(t2d.binding_pname, 0x8069);
        assert_eq!(t2d.has_depth, 0);
        let t3d = gl_target_info(GL_TEXTURE_3D).unwrap();
        assert_eq!(t3d.has_depth, 1);
        let tcube = gl_target_info(GL_TEXTURE_CUBE_MAP).unwrap();
        assert_eq!(tcube.query_target, GL_TEXTURE_CUBE_MAP_POSITIVE_X);
        let tface = gl_target_info(GL_TEXTURE_CUBE_MAP_NEGATIVE_Z).unwrap();
        assert_eq!(tface.bind_target, GL_TEXTURE_CUBE_MAP);
        assert_eq!(tface.query_target, GL_TEXTURE_CUBE_MAP_NEGATIVE_Z);
        assert!(gl_target_info(0x8892).is_none());

        // GL image descriptor planner
        let mut descs = [GlArr3DDesc::default(); 5];
        let n = gl_plan_image_descs(GL_TEXTURE_2D, 0x04 | 0x08, true, 1280, 720, 1, 0x01, 4, &mut descs);
        assert_eq!(n, 5);
        assert_eq!(descs[0].width, 1280);
        assert_eq!(descs[0].height, 720);
        assert_eq!(descs[0].flags, 0x02 | 0x08);
        assert_eq!(descs[1].width, 4096);
        assert_eq!(descs[4].width, 256);

        let n3d = gl_plan_image_descs(GL_TEXTURE_3D, 0, false, 0, 0, 0, 0, 0, &mut descs);
        assert_eq!(n3d, 4);
        assert_eq!(descs[0].width, 256);
        assert_eq!(descs[0].depth, 16);
        assert_eq!(descs[3].depth, 4);
    }

    #[test]
    fn ffi_null_pointer_safety_and_roundtrip() {
        assert_eq!(gcl_cuda_rs_mempool_get(0, 2, 0, ptr::null_mut()), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_cuda_rs_mempool_create(ptr::null(), 2, ptr::null_mut()), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_cuda_rs_mempool_set_attribute(0, 2, 1, ptr::null()), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_cuda_rs_mempool_get_attribute(0, 2, 1, ptr::null_mut()), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_cuda_rs_mempool_set_access(0, 2, ptr::null(), 1), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_cuda_rs_mempool_get_access(0, 2, ptr::null(), ptr::null_mut()), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(gcl_cuda_rs_gfx_backing_take(1, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_gfx_backing_get_mip(1, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_gl_target_info(GL_TEXTURE_2D, ptr::null_mut()), 1);
        assert_eq!(gcl_cuda_rs_gl_target_info(0, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_gl_plan_image_descs(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 0, 0, ptr::null_mut(), 0), 0);

        let mut cnt = 0u32;
        let mut devs = [-1i32; 4];
        assert_eq!(gcl_cuda_rs_gfx_enum_devices(2, 1, 4, devs.as_mut_ptr(), &mut cnt), CUDA_SUCCESS);
        assert_eq!(cnt, 2);
        assert_eq!(devs[0], 0);
        assert_eq!(devs[1], 1);
        assert_eq!(gcl_cuda_rs_gfx_enum_devices(2, 1, 1, devs.as_mut_ptr(), &mut cnt), CUDA_SUCCESS);
        assert_eq!(cnt, 1);
        assert_eq!(gcl_cuda_rs_gfx_enum_devices(0, 1, 4, devs.as_mut_ptr(), &mut cnt), CUDA_ERROR_NO_DEVICE);
        assert_eq!(cnt, 0);
    }
}
