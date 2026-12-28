use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::{
    GCL_UMD_ERR_CAPACITY, GCL_UMD_ERR_INVALID_ARG, GCL_UMD_ERR_NOT_FOUND, GCL_UMD_ERR_UNSUPPORTED,
    GCL_UMD_OK,
};

pub const GCL_UMD_API_D3D9: u32 = 9;
pub const GCL_UMD_API_D3D10: u32 = 10;
pub const GCL_UMD_API_D3D10_2: u32 = 11;
pub const GCL_UMD_API_D3D12: u32 = 12;

pub const PCI_VENDOR_NVIDIA: u32 = 0x10DE;
pub const PCI_VENDOR_INTEL: u32 = 0x8086;
pub const PCI_VENDOR_AMD: u32 = 0x1002;

pub const ARCH_NV_TURING: u32 = 1;
pub const ARCH_NV_AMPERE: u32 = 2;
pub const ARCH_NV_ADA: u32 = 3;
pub const ARCH_NV_HOPPER: u32 = 4;
pub const ARCH_NV_BLACKWELL: u32 = 5;

pub const ARCH_INTEL_XE_LP: u32 = 10;
pub const ARCH_INTEL_XE_HPG: u32 = 11;
pub const ARCH_INTEL_XE_HPC: u32 = 12;

pub const ARCH_AMD_RDNA2: u32 = 20;
pub const ARCH_AMD_RDNA3: u32 = 21;
pub const ARCH_AMD_RDNA4: u32 = 22;
pub const ARCH_AMD_CDNA3: u32 = 23;

pub const CAP_COMPUTE: u32 = 1 << 0;
pub const CAP_RAYTRACING: u32 = 1 << 1;
pub const CAP_MESH_SHADERS: u32 = 1 << 2;
pub const CAP_HDR10: u32 = 1 << 3;
pub const CAP_TEARING: u32 = 1 << 4;
pub const CAP_HARDWARE_SCHEDULING: u32 = 1 << 5;
pub const CAP_MCDM_COMPUTE_ONLY: u32 = 1 << 6;

pub const WDDM_VERSION_3_2: u32 = 0x0003_0002;

pub const NV_MIN_VRAM_GIB: u32 = 4;
pub const NV_MAX_VRAM_GIB: u32 = 480;
pub const INTEL_MIN_VRAM_GIB: u32 = 2;
pub const INTEL_MAX_VRAM_GIB: u32 = 256;
pub const AMD_MIN_VRAM_GIB: u32 = 4;
pub const AMD_MAX_VRAM_GIB: u32 = 384;

const GIB: u64 = 1024 * 1024 * 1024;
const HANDLE_MAGIC: u64 = 0x4743_4C55; // 'GCLU'
const MAX_ADAPTER_SLOTS: usize = 32;

const SLOT_FREE: u32 = 0;
const SLOT_BUSY: u32 = 1;
const SLOT_USED: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclUmdAdapterCaps {
    pub vendor_id: u32,
    pub device_id: u32,
    pub arch_family: u32,
    pub api_version: u32,
    pub wddm_version: u32,
    pub d3d_feature_level: u32,
    pub shader_model: u32,
    pub max_texture_2d_dim: u32,
    pub max_texture_3d_dim: u32,
    pub node_count: u32,
    pub flags: u32,
    pub reserved: u32,
    pub max_buffer_bytes: u64,
    pub vram_bytes: u64,
    pub shared_sysmem_bytes: u64,
}

impl GclUmdAdapterCaps {
    pub const fn zeroed() -> Self {
        Self {
            vendor_id: 0,
            device_id: 0,
            arch_family: 0,
            api_version: 0,
            wddm_version: 0,
            d3d_feature_level: 0,
            shader_model: 0,
            max_texture_2d_dim: 0,
            max_texture_3d_dim: 0,
            node_count: 0,
            flags: 0,
            reserved: 0,
            max_buffer_bytes: 0,
            vram_bytes: 0,
            shared_sysmem_bytes: 0,
        }
    }
}

struct AdapterSlot {
    state: AtomicU32,
    generation: AtomicU32,
    caps: UnsafeCell<GclUmdAdapterCaps>,
}

unsafe impl Sync for AdapterSlot {}

impl AdapterSlot {
    const fn new() -> Self {
        Self {
            state: AtomicU32::new(SLOT_FREE),
            generation: AtomicU32::new(1),
            caps: UnsafeCell::new(GclUmdAdapterCaps::zeroed()),
        }
    }
}

static ADAPTER_SLOTS: [AdapterSlot; MAX_ADAPTER_SLOTS] = [const { AdapterSlot::new() }; MAX_ADAPTER_SLOTS];

pub const fn classify_vendor_arch(vendor_id: u32, device_id: u32) -> Option<u32> {
    match vendor_id {
        PCI_VENDOR_NVIDIA => {
            let hi = (device_id >> 8) & 0xFF;
            let arch = match hi {
                0x1E | 0x1F | 0x21 => ARCH_NV_TURING,
                0x20 | 0x22 | 0x24 | 0x25 => ARCH_NV_AMPERE,
                0x26 | 0x27 | 0x28 => ARCH_NV_ADA,
                0x23 => ARCH_NV_HOPPER,
                0x29..=0x2F => ARCH_NV_BLACKWELL,
                _ => ARCH_NV_ADA, // Default modern NVIDIA family when device_id is generic
            };
            Some(arch)
        }
        PCI_VENDOR_INTEL => {
            let hi = (device_id >> 8) & 0xFF;
            let arch = match hi {
                0x0B => ARCH_INTEL_XE_HPC, // Ponte Vecchio / Data Center GPU Max
                0x56 | 0xE2 => ARCH_INTEL_XE_HPG, // Arc Alchemist / Battlemage
                _ => ARCH_INTEL_XE_LP,
            };
            Some(arch)
        }
        PCI_VENDOR_AMD => {
            let hi = (device_id >> 8) & 0xFF;
            let arch = match hi {
                0x74 if (device_id & 0xFF) >= 0xA0 => ARCH_AMD_CDNA3, // Instinct MI300X
                0x74 => ARCH_AMD_RDNA3,
                0x75 => ARCH_AMD_RDNA4,
                _ => ARCH_AMD_RDNA2,
            };
            Some(arch)
        }
        _ => None,
    }
}

pub const fn validate_vram_gib(vendor_id: u32, vram_gib: u32) -> Option<u64> {
    let (min_gib, max_gib) = match vendor_id {
        PCI_VENDOR_NVIDIA => (NV_MIN_VRAM_GIB, NV_MAX_VRAM_GIB),
        PCI_VENDOR_INTEL => (INTEL_MIN_VRAM_GIB, INTEL_MAX_VRAM_GIB),
        PCI_VENDOR_AMD => (AMD_MIN_VRAM_GIB, AMD_MAX_VRAM_GIB),
        _ => return None,
    };
    if vram_gib < min_gib || vram_gib > max_gib {
        return None;
    }
    Some((vram_gib as u64) * GIB)
}

pub const fn compute_caps(
    api_version: u32,
    vendor_id: u32,
    device_id: u32,
    vram_gib: u32,
) -> Result<GclUmdAdapterCaps, u32> {
    let (d3d_feature_level, shader_model) = match api_version {
        GCL_UMD_API_D3D9 => (0x9300, 0x0030),
        GCL_UMD_API_D3D10 => (0xA100, 0x0041),
        GCL_UMD_API_D3D10_2 => (0xB100, 0x0050),
        GCL_UMD_API_D3D12 => (0xC200, 0x0068),
        _ => return Err(GCL_UMD_ERR_UNSUPPORTED),
    };

    let arch_family = match classify_vendor_arch(vendor_id, device_id) {
        Some(a) => a,
        None => return Err(GCL_UMD_ERR_UNSUPPORTED),
    };

    let vram_bytes = match validate_vram_gib(vendor_id, vram_gib) {
        Some(b) => b,
        None => return Err(GCL_UMD_ERR_INVALID_ARG),
    };

    let mut flags = CAP_COMPUTE | CAP_HDR10 | CAP_TEARING | CAP_HARDWARE_SCHEDULING;
    match arch_family {
        ARCH_NV_TURING
        | ARCH_NV_AMPERE
        | ARCH_NV_ADA
        | ARCH_NV_BLACKWELL
        | ARCH_INTEL_XE_HPG
        | ARCH_AMD_RDNA2
        | ARCH_AMD_RDNA3
        | ARCH_AMD_RDNA4 => {
            flags |= CAP_RAYTRACING | CAP_MESH_SHADERS;
        }
        ARCH_NV_HOPPER | ARCH_INTEL_XE_HPC | ARCH_AMD_CDNA3 => {
            flags |= CAP_MCDM_COMPUTE_ONLY;
        }
        _ => {}
    }

    let node_count = if (flags & CAP_MCDM_COMPUTE_ONLY) != 0 {
        2 // Compute + Copy
    } else {
        4 // 3D/Graphics + Compute + Copy + Video
    };

    let max_buffer_bytes = if vram_bytes / 2 > (4 * GIB) {
        vram_bytes / 2
    } else {
        4 * GIB
    };

    Ok(GclUmdAdapterCaps {
        vendor_id,
        device_id,
        arch_family,
        api_version,
        wddm_version: WDDM_VERSION_3_2,
        d3d_feature_level,
        shader_model,
        max_texture_2d_dim: 16_384,
        max_texture_3d_dim: 2_048,
        node_count,
        flags,
        reserved: 0,
        max_buffer_bytes,
        vram_bytes,
        shared_sysmem_bytes: 32 * GIB,
    })
}

fn encode_handle(slot_idx: usize, gen_val: u32) -> u64 {
    (HANDLE_MAGIC << 32) | (((gen_val & 0xFFFF) as u64) << 16) | (slot_idx as u64)
}

fn decode_handle(handle: u64) -> Option<(usize, u32)> {
    if (handle >> 32) != HANDLE_MAGIC {
        return None;
    }
    let slot_idx = (handle & 0xFFFF) as usize;
    let gen_val = ((handle >> 16) & 0xFFFF) as u32;
    if slot_idx >= MAX_ADAPTER_SLOTS || gen_val == 0 {
        return None;
    }
    Some((slot_idx, gen_val))
}

pub fn open_adapter(
    api_version: u32,
    vendor_id: u32,
    device_id: u32,
    vram_gib: u32,
    out_handle: &mut u64,
    out_caps: &mut GclUmdAdapterCaps,
) -> u32 {
    let caps = match compute_caps(api_version, vendor_id, device_id, vram_gib) {
        Ok(c) => c,
        Err(e) => return e,
    };

    for (idx, slot) in ADAPTER_SLOTS.iter().enumerate() {
        if slot
            .state
            .compare_exchange(SLOT_FREE, SLOT_BUSY, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let mut next_gen = slot.generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1) & 0xFFFF;
            if next_gen == 0 {
                next_gen = 1;
                slot.generation.store(1, Ordering::Release);
            }
            unsafe {
                *slot.caps.get() = caps;
            }
            slot.state.store(SLOT_USED, Ordering::Release);
            *out_handle = encode_handle(idx, next_gen);
            *out_caps = caps;
            return GCL_UMD_OK;
        }
    }

    GCL_UMD_ERR_CAPACITY
}

pub fn query_adapter_caps(handle: u64, out_caps: &mut GclUmdAdapterCaps) -> u32 {
    let (idx, gen_val) = match decode_handle(handle) {
        Some(v) => v,
        None => return GCL_UMD_ERR_NOT_FOUND,
    };
    let slot = &ADAPTER_SLOTS[idx];
    if slot.state.load(Ordering::Acquire) != SLOT_USED {
        return GCL_UMD_ERR_NOT_FOUND;
    }
    if (slot.generation.load(Ordering::Acquire) & 0xFFFF) != gen_val {
        return GCL_UMD_ERR_NOT_FOUND;
    }
    let caps = unsafe { *slot.caps.get() };
    // Re-verify generation & state after read
    if slot.state.load(Ordering::Acquire) != SLOT_USED
        || (slot.generation.load(Ordering::Acquire) & 0xFFFF) != gen_val
    {
        return GCL_UMD_ERR_NOT_FOUND;
    }
    *out_caps = caps;
    GCL_UMD_OK
}

pub fn close_adapter(handle: u64) -> u32 {
    let (idx, gen_val) = match decode_handle(handle) {
        Some(v) => v,
        None => return GCL_UMD_ERR_NOT_FOUND,
    };
    let slot = &ADAPTER_SLOTS[idx];
    if (slot.generation.load(Ordering::Acquire) & 0xFFFF) != gen_val {
        return GCL_UMD_ERR_NOT_FOUND;
    }
    if slot
        .state
        .compare_exchange(SLOT_USED, SLOT_BUSY, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return GCL_UMD_ERR_NOT_FOUND;
    }
    if (slot.generation.load(Ordering::Acquire) & 0xFFFF) != gen_val {
        slot.state.store(SLOT_USED, Ordering::Release);
        return GCL_UMD_ERR_NOT_FOUND;
    }
    unsafe {
        *slot.caps.get() = GclUmdAdapterCaps::zeroed();
    }
    slot.state.store(SLOT_FREE, Ordering::Release);
    GCL_UMD_OK
}
