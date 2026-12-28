//! Freestanding WDDM 3.x / MCDM policy module for Windows KMD (`win/gcl_wddm`).
//!
//! Universal across NVIDIA Turing..Blackwell (4..480 GiB), Intel Xe (B580/D270),
//! and AMD GFX (MI300X/RDNA). Compiles under `#![no_std]` with `--cfg gcl_hardware`
//! and zero warnings under Rust edition 2024.

pub const GCL_RS_WDDM_OK: u32 = 0;
pub const GCL_RS_WDDM_ERR_NULL: u32 = 1;
pub const GCL_RS_WDDM_ERR_RANGE: u32 = 2;
pub const GCL_RS_WDDM_ERR_UNSUPPORTED: u32 = 3;
pub const GCL_RS_WDDM_ERR_OVERFLOW: u32 = 4;

pub const GCL_RS_WDDM_VENDOR_NVIDIA: u16 = 0x10de;
pub const GCL_RS_WDDM_VENDOR_AMD: u16 = 0x1002;
pub const GCL_RS_WDDM_VENDOR_INTEL: u16 = 0x8086;

pub const GCL_RS_WDDM_ARCH_NV_TURING: u32 = 1;
pub const GCL_RS_WDDM_ARCH_NV_AMPERE: u32 = 2;
pub const GCL_RS_WDDM_ARCH_NV_ADA: u32 = 3;
pub const GCL_RS_WDDM_ARCH_NV_HOPPER: u32 = 4;
pub const GCL_RS_WDDM_ARCH_NV_BLACKWELL: u32 = 5;
pub const GCL_RS_WDDM_ARCH_INTEL_XE: u32 = 10;
pub const GCL_RS_WDDM_ARCH_AMD_GFX: u32 = 20;

pub const GCL_RS_WDDM_VER_3_0: u32 = 0x3000;
pub const GCL_RS_WDDM_VER_3_1: u32 = 0x3100;
pub const GCL_RS_WDDM_VER_3_2: u32 = 0x3200;

pub const GCL_RS_WDDM_PAGE_4K: u64 = 4 * 1024;
pub const GCL_RS_WDDM_PAGE_64K: u64 = 64 * 1024;
pub const GCL_RS_WDDM_PAGE_2M: u64 = 2 * 1024 * 1024;

pub const GCL_RS_WDDM_MIN_VRAM_BYTES: u64 = 4u64 * 1024 * 1024 * 1024;
pub const GCL_RS_WDDM_MAX_VRAM_BYTES: u64 = 480u64 * 1024 * 1024 * 1024;
const DEFAULT_BAR1_BYTES: u64 = 256u64 * 1024 * 1024;
const MIN_APERTURE_BYTES: u64 = 1024u64 * 1024 * 1024;
const MAX_APERTURE_BYTES: u64 = 64u64 * 1024 * 1024 * 1024;
const DEFAULT_PAGING_BUFFER_BYTES: u32 = 64 * 1024;

pub const GCL_RS_WDDM_MAX_SEGMENTS: usize = 4;

pub const GCL_RS_WDDM_SEG_LOCAL_CPU_VISIBLE: u32 = 1;
pub const GCL_RS_WDDM_SEG_LOCAL_NON_VISIBLE: u32 = 2;
pub const GCL_RS_WDDM_SEG_SYSTEM_APERTURE: u32 = 3;

pub const GCL_RS_WDDM_SEG_FLAG_CPU_VISIBLE: u32 = 1 << 0;
pub const GCL_RS_WDDM_SEG_FLAG_APERTURE: u32 = 1 << 1;
pub const GCL_RS_WDDM_SEG_FLAG_CACHE_COHERENT: u32 = 1 << 2;
pub const GCL_RS_WDDM_SEG_FLAG_POPULATED_FROM_SYSTEM: u32 = 1 << 3;
pub const GCL_RS_WDDM_SEG_FLAG_PRESERVED_STANDBY: u32 = 1 << 4;

pub const GCL_RS_WDDM_NODE_COUNT: u32 = 4;

/* Match WDK DXGK_ENGINE_TYPE values directly */
pub const GCL_RS_WDDM_ENGINE_3D: u32 = 1;
pub const GCL_RS_WDDM_ENGINE_VIDEO_DECODE: u32 = 2;
pub const GCL_RS_WDDM_ENGINE_VIDEO_ENCODE: u32 = 3;
pub const GCL_RS_WDDM_ENGINE_COPY: u32 = 6;

pub const GCL_RS_WDDM_ALLOC_CPU_VISIBLE: u32 = 1 << 0;
pub const GCL_RS_WDDM_ALLOC_SYSTEM_ONLY: u32 = 1 << 1;
pub const GCL_RS_WDDM_ALLOC_LARGE_PAGE: u32 = 1 << 2;
pub const GCL_RS_WDDM_ALLOC_PRIMARY: u32 = 1 << 3;
pub const GCL_RS_WDDM_ALLOC_SHARED: u32 = 1 << 4;
pub const GCL_RS_WDDM_ALLOC_CACHED: u32 = 1 << 5;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclRsWddmSegmentDesc {
    pub segment_id: u32,
    pub kind: u32,
    pub flags: u32,
    pub page_align_bytes: u32,
    pub base_offset: u64,
    pub size_bytes: u64,
    pub commit_limit_bytes: u64,
}

impl GclRsWddmSegmentDesc {
    const fn zeroed() -> Self {
        Self {
            segment_id: 0,
            kind: 0,
            flags: 0,
            page_align_bytes: 0,
            base_offset: 0,
            size_bytes: 0,
            commit_limit_bytes: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclRsWddmSegmentPlan {
    pub segment_count: u32,
    pub paging_segment_id: u32,
    pub paging_buffer_size: u32,
    pub reserved: u32,
    pub total_vram_bytes: u64,
    pub cpu_visible_vram_bytes: u64,
    pub non_visible_vram_bytes: u64,
    pub aperture_commit_limit: u64,
    pub segments: [GclRsWddmSegmentDesc; GCL_RS_WDDM_MAX_SEGMENTS],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclRsWddmNodeMeta {
    pub node_index: u32,
    pub engine_type: u32,
    pub engine_ordinal: u32,
    pub is_paging_node: u32,
    pub preemptable: u32,
    pub paging_companion_node: u32,
    pub friendly_name: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclRsWddmAllocPlan {
    pub aligned_size: u64,
    pub alignment: u32,
    pub preferred_segment_id: u32,
    pub fallback_segment_id: u32,
    pub supported_read_segments: u32,
    pub supported_write_segments: u32,
    pub eviction_segments: u32,
    pub cpu_visible: u32,
    pub cached: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclRsWddmAdapterCaps {
    pub vendor_id: u16,
    pub device_id: u16,
    pub arch_family: u32,
    pub wddm_version: u32,
    pub mcdm_compute_only: u32,
    pub gpuva_bits: u32,
    pub phys_addr_bits: u32,
    pub node_count: u32,
    pub segment_count: u32,
    pub max_alloc_list_slots: u32,
    pub support_gpu_mmu: u32,
    pub support_hw_scheduling: u32,
    pub support_native_fence: u32,
    pub support_per_engine_tdr: u32,
    pub vram_bytes: u64,
    pub aperture_commit_limit: u64,
}

#[inline]
const fn align_down(val: u64, align: u64) -> u64 {
    val & !(align - 1)
}

#[inline]
const fn align_up(val: u64, align: u64) -> Option<u64> {
    match val.checked_add(align - 1) {
        Some(v) => Some(v & !(align - 1)),
        None => None,
    }
}

#[inline]
const fn valid_vram_range(vram_bytes: u64) -> bool {
    vram_bytes >= GCL_RS_WDDM_MIN_VRAM_BYTES && vram_bytes <= GCL_RS_WDDM_MAX_VRAM_BYTES
}

#[inline]
const fn classify_nvidia(device_id: u16) -> (u32, u32, u32, u32, u32) {
    // Returns (arch_family, wddm_version, mcdm_compute_only, gpuva_bits, phys_addr_bits)
    match device_id {
        // Blackwell (GB100/GB102/B200/B100/GB20x)
        0x2900..=0x29ff => (GCL_RS_WDDM_ARCH_NV_BLACKWELL, GCL_RS_WDDM_VER_3_2, 1, 57, 52),
        0x2b00..=0x2cff => (GCL_RS_WDDM_ARCH_NV_BLACKWELL, GCL_RS_WDDM_VER_3_2, 0, 57, 52),
        // Ada Lovelace (AD102/AD103/AD104/AD106/AD107, e.g. RTX 4090 = 0x2684)
        0x2600..=0x28ff => (GCL_RS_WDDM_ARCH_NV_ADA, GCL_RS_WDDM_VER_3_2, 0, 49, 47),
        // Hopper (GH100/H100/H200, e.g. 0x2330, 0x2331, 0x2321)
        0x2300..=0x23ff => (GCL_RS_WDDM_ARCH_NV_HOPPER, GCL_RS_WDDM_VER_3_2, 1, 49, 52),
        // Ampere datacenter GA100 (A100 = 0x2080..0x20BF)
        0x2080..=0x20bf => (GCL_RS_WDDM_ARCH_NV_AMPERE, GCL_RS_WDDM_VER_3_2, 1, 49, 47),
        // Ampere consumer/workstation GA10x (RTX 3090 = 0x2204, 0x2200..0x25FF)
        0x2200..=0x22ff | 0x2400..=0x25ff => {
            (GCL_RS_WDDM_ARCH_NV_AMPERE, GCL_RS_WDDM_VER_3_2, 0, 49, 47)
        }
        // Turing (TU102..TU117: 0x1E00..0x21FF)
        0x1e00..=0x21ff => (GCL_RS_WDDM_ARCH_NV_TURING, GCL_RS_WDDM_VER_3_0, 0, 49, 47),
        // Future / unrecognized NVIDIA PCI ID: default to WDDM 3.2 Ampere-class caps
        _ => (GCL_RS_WDDM_ARCH_NV_AMPERE, GCL_RS_WDDM_VER_3_2, 0, 49, 47),
    }
}

#[inline]
const fn classify_intel(device_id: u16, vram_bytes: u64) -> (u32, u32, u32, u32, u32) {
    // Intel Data Center GPU Max / Ponte Vecchio / D270 (0x0BD0..0x0BDF) or >= 64 GiB compute-only
    let is_dc = matches!(device_id, 0x0bd0..=0x0bdf | 0x0b69 | 0x0b6e)
        || vram_bytes >= 64u64 * 1024 * 1024 * 1024;
    let gpuva = if is_dc { 57 } else { 48 };
    let phys = if is_dc { 52 } else { 46 };
    let mcdm = if is_dc { 1 } else { 0 };
    (
        GCL_RS_WDDM_ARCH_INTEL_XE,
        GCL_RS_WDDM_VER_3_2,
        mcdm,
        gpuva,
        phys,
    )
}

#[inline]
const fn classify_amd(device_id: u16, vram_bytes: u64) -> (u32, u32, u32, u32, u32) {
    // AMD Instinct MI300X / CDNA3 (0x74A0..0x74AF) or >= 64 GiB compute-only
    let is_cdna = matches!(device_id, 0x74a0..=0x74af | 0x7408 | 0x740c | 0x740f)
        || vram_bytes >= 64u64 * 1024 * 1024 * 1024;
    let gpuva = if is_cdna { 57 } else { 48 };
    let phys = if is_cdna { 52 } else { 48 };
    let mcdm = if is_cdna { 1 } else { 0 };
    (
        GCL_RS_WDDM_ARCH_AMD_GFX,
        GCL_RS_WDDM_VER_3_2,
        mcdm,
        gpuva,
        phys,
    )
}

const fn copy_name(src: &[u8]) -> [u8; 32] {
    let mut dst = [0u8; 32];
    let mut i = 0usize;
    while i < src.len() && i < 31 {
        dst[i] = src[i];
        i += 1;
    }
    dst
}

/// Deterministic 8-byte LUID synthesis matching PCI topology `(domain, bus, dev, fn_num)`.
///
/// Always produces a non-zero 64-bit value with non-zero LowPart and HighPart:
/// - LowPart  (bits  0..31): `0x4743_0000 | ((bus & 0xFF) << 8) | ((dev & 0x1F) << 3) | (fn_num & 0x07)`
/// - HighPart (bits 32..63): `((domain & 0xFFFF) << 16) | 0x4C36`
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_wddm_make_luid(domain: u32, bus: u32, dev: u32, fn_num: u32) -> u64 {
    let low: u32 = 0x4743_0000u32
        | ((bus & 0xff) << 8)
        | ((dev & 0x1f) << 3)
        | (fn_num & 0x07);
    let high: u32 = ((domain & 0xffff) << 16) | 0x4c36u32;
    ((high as u64) << 32) | (low as u64)
}

/// Plans WDDM 3.x memory segments for 4..480 GiB VRAM:
/// - Segment 1: CPU-visible local VRAM (BAR1 aperture, 64 KiB aligned)
/// - Segment 2 (when `bar1_bytes < vram_bytes`): non-visible local VRAM (64 KiB aligned)
/// - Final segment: system memory aperture (4 KiB aligned, paging segment)
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_wddm_plan_segments(
    vram_bytes: u64,
    bar1_bytes: u64,
    out: *mut GclRsWddmSegmentPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_WDDM_ERR_NULL;
    }
    if !valid_vram_range(vram_bytes) {
        return GCL_RS_WDDM_ERR_RANGE;
    }

    let total_vram = align_down(vram_bytes, GCL_RS_WDDM_PAGE_64K);
    let raw_bar1 = if bar1_bytes == 0 {
        DEFAULT_BAR1_BYTES
    } else {
        bar1_bytes
    };
    let clamped_bar1 = if raw_bar1 > total_vram {
        total_vram
    } else {
        raw_bar1
    };
    let cpu_visible = align_down(clamped_bar1, GCL_RS_WDDM_PAGE_64K);
    if cpu_visible == 0 {
        return GCL_RS_WDDM_ERR_RANGE;
    }
    let non_visible = total_vram - cpu_visible;

    let half_vram = total_vram / 2;
    let aperture_raw = if half_vram < MIN_APERTURE_BYTES {
        MIN_APERTURE_BYTES
    } else if half_vram > MAX_APERTURE_BYTES {
        MAX_APERTURE_BYTES
    } else {
        half_vram
    };
    let aperture_size = align_down(aperture_raw, GCL_RS_WDDM_PAGE_4K);

    let mut segments = [GclRsWddmSegmentDesc::zeroed(); GCL_RS_WDDM_MAX_SEGMENTS];
    let mut idx = 0usize;

    // Segment 1: CPU-visible local VRAM (BAR1)
    segments[idx] = GclRsWddmSegmentDesc {
        segment_id: 1,
        kind: GCL_RS_WDDM_SEG_LOCAL_CPU_VISIBLE,
        flags: GCL_RS_WDDM_SEG_FLAG_CPU_VISIBLE | GCL_RS_WDDM_SEG_FLAG_PRESERVED_STANDBY,
        page_align_bytes: GCL_RS_WDDM_PAGE_64K as u32,
        base_offset: 0,
        size_bytes: cpu_visible,
        commit_limit_bytes: 0,
    };
    idx += 1;

    // Segment 2 (optional): non-visible local VRAM
    if non_visible > 0 {
        segments[idx] = GclRsWddmSegmentDesc {
            segment_id: (idx as u32) + 1,
            kind: GCL_RS_WDDM_SEG_LOCAL_NON_VISIBLE,
            flags: GCL_RS_WDDM_SEG_FLAG_PRESERVED_STANDBY,
            page_align_bytes: GCL_RS_WDDM_PAGE_64K as u32,
            base_offset: cpu_visible,
            size_bytes: non_visible,
            commit_limit_bytes: 0,
        };
        idx += 1;
    }

    // Final segment: system memory aperture (paging segment)
    let paging_seg_id = (idx as u32) + 1;
    segments[idx] = GclRsWddmSegmentDesc {
        segment_id: paging_seg_id,
        kind: GCL_RS_WDDM_SEG_SYSTEM_APERTURE,
        flags: GCL_RS_WDDM_SEG_FLAG_CPU_VISIBLE
            | GCL_RS_WDDM_SEG_FLAG_APERTURE
            | GCL_RS_WDDM_SEG_FLAG_CACHE_COHERENT
            | GCL_RS_WDDM_SEG_FLAG_POPULATED_FROM_SYSTEM,
        page_align_bytes: GCL_RS_WDDM_PAGE_4K as u32,
        base_offset: 0,
        size_bytes: aperture_size,
        commit_limit_bytes: aperture_size,
    };
    idx += 1;

    let plan = GclRsWddmSegmentPlan {
        segment_count: idx as u32,
        paging_segment_id: paging_seg_id,
        paging_buffer_size: DEFAULT_PAGING_BUFFER_BYTES,
        reserved: 0,
        total_vram_bytes: total_vram,
        cpu_visible_vram_bytes: cpu_visible,
        non_visible_vram_bytes: non_visible,
        aperture_commit_limit: aperture_size,
        segments,
    };
    unsafe {
        *out = plan;
    }
    GCL_RS_WDDM_OK
}

/// Returns the fixed WDDM/MCDM engine node count (4: GR0, CE2, NVDEC, NVENC).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_wddm_node_count() -> u32 {
    GCL_RS_WDDM_NODE_COUNT
}

/// Populates engine node metadata for `node_idx` in `0..4`:
/// - Node 0: 3D/Compute (`GR0`)
/// - Node 1: Copy (`CE2`, paging node)
/// - Node 2: VideoDecode (`NVDEC`)
/// - Node 3: VideoEncode (`NVENC`)
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_wddm_node_meta(node_idx: u32, out: *mut GclRsWddmNodeMeta) -> u32 {
    if out.is_null() {
        return GCL_RS_WDDM_ERR_NULL;
    }
    let meta = match node_idx {
        0 => GclRsWddmNodeMeta {
            node_index: 0,
            engine_type: GCL_RS_WDDM_ENGINE_3D,
            engine_ordinal: 0,
            is_paging_node: 0,
            preemptable: 1,
            paging_companion_node: 1,
            friendly_name: copy_name(b"GR0"),
        },
        1 => GclRsWddmNodeMeta {
            node_index: 1,
            engine_type: GCL_RS_WDDM_ENGINE_COPY,
            engine_ordinal: 0,
            is_paging_node: 1,
            preemptable: 1,
            paging_companion_node: 1,
            friendly_name: copy_name(b"CE2"),
        },
        2 => GclRsWddmNodeMeta {
            node_index: 2,
            engine_type: GCL_RS_WDDM_ENGINE_VIDEO_DECODE,
            engine_ordinal: 0,
            is_paging_node: 0,
            preemptable: 1,
            paging_companion_node: 1,
            friendly_name: copy_name(b"NVDEC"),
        },
        3 => GclRsWddmNodeMeta {
            node_index: 3,
            engine_type: GCL_RS_WDDM_ENGINE_VIDEO_ENCODE,
            engine_ordinal: 0,
            is_paging_node: 0,
            preemptable: 1,
            paging_companion_node: 1,
            friendly_name: copy_name(b"NVENC"),
        },
        _ => return GCL_RS_WDDM_ERR_RANGE,
    };
    unsafe {
        *out = meta;
    }
    GCL_RS_WDDM_OK
}

/// Plans allocation alignment, padded size, and WDDM segment preferences.
///
/// Assumes the canonical 3-segment layout (1 = CPU-visible VRAM, 2 = non-visible VRAM,
/// 3 = system aperture) produced by `gcl_rs_wddm_plan_segments`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_wddm_plan_allocation(
    bytes: u64,
    flags: u32,
    vram_bytes: u64,
    out: *mut GclRsWddmAllocPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_WDDM_ERR_NULL;
    }
    if bytes == 0 || !valid_vram_range(vram_bytes) {
        return GCL_RS_WDDM_ERR_RANGE;
    }

    let system_only = (flags & GCL_RS_WDDM_ALLOC_SYSTEM_ONLY) != 0;
    let cached = (flags & GCL_RS_WDDM_ALLOC_CACHED) != 0;
    let cpu_visible = (flags & GCL_RS_WDDM_ALLOC_CPU_VISIBLE) != 0
        || (flags & GCL_RS_WDDM_ALLOC_PRIMARY) != 0
        || system_only
        || cached;
    let large_page = (flags & GCL_RS_WDDM_ALLOC_LARGE_PAGE) != 0;
    let shared = (flags & GCL_RS_WDDM_ALLOC_SHARED) != 0;

    let align: u64 = if large_page && !(system_only || cached) {
        GCL_RS_WDDM_PAGE_2M
    } else if (system_only || cached) && !shared {
        GCL_RS_WDDM_PAGE_4K
    } else {
        GCL_RS_WDDM_PAGE_64K
    };

    let aligned_size = match align_up(bytes, align) {
        Some(v) => v,
        None => return GCL_RS_WDDM_ERR_OVERFLOW,
    };

    if !(system_only || cached) && aligned_size > vram_bytes {
        return GCL_RS_WDDM_ERR_RANGE;
    }

    let seg1_bit: u32 = 1 << 0; // CPU-visible local VRAM
    let seg2_bit: u32 = 1 << 1; // Non-visible local VRAM
    let seg3_bit: u32 = 1 << 2; // System aperture

    let (preferred, fallback, supported, eviction) = if system_only || cached {
        (3u32, 3u32, seg3_bit, seg3_bit)
    } else if cpu_visible {
        (1u32, 3u32, seg1_bit | seg3_bit, seg3_bit)
    } else {
        (2u32, 1u32, seg1_bit | seg2_bit | seg3_bit, seg3_bit)
    };

    let plan = GclRsWddmAllocPlan {
        aligned_size,
        alignment: align as u32,
        preferred_segment_id: preferred,
        fallback_segment_id: fallback,
        supported_read_segments: supported,
        supported_write_segments: supported,
        eviction_segments: eviction,
        cpu_visible: if cpu_visible { 1 } else { 0 },
        cached: if cached { 1 } else { 0 },
    };
    unsafe {
        *out = plan;
    }
    GCL_RS_WDDM_OK
}

/// Computes WDDM 3.x / MCDM adapter capabilities, WDDM version, and GPUVA addressing bits
/// for NVIDIA Turing..Blackwell, Intel Xe (B580/D270), and AMD GFX (MI300X/RDNA).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_wddm_adapter_caps(
    vendor_id: u16,
    device_id: u16,
    vram_bytes: u64,
    out: *mut GclRsWddmAdapterCaps,
) -> u32 {
    if out.is_null() {
        return GCL_RS_WDDM_ERR_NULL;
    }
    if device_id == 0 || device_id == 0xffff {
        return GCL_RS_WDDM_ERR_UNSUPPORTED;
    }
    if !valid_vram_range(vram_bytes) {
        return GCL_RS_WDDM_ERR_RANGE;
    }

    let (arch_family, wddm_version, mcdm_compute_only, gpuva_bits, phys_addr_bits) =
        match vendor_id {
            GCL_RS_WDDM_VENDOR_NVIDIA => classify_nvidia(device_id),
            GCL_RS_WDDM_VENDOR_INTEL => classify_intel(device_id, vram_bytes),
            GCL_RS_WDDM_VENDOR_AMD => classify_amd(device_id, vram_bytes),
            _ => return GCL_RS_WDDM_ERR_UNSUPPORTED,
        };

    let mut seg_plan = GclRsWddmSegmentPlan {
        segment_count: 0,
        paging_segment_id: 0,
        paging_buffer_size: 0,
        reserved: 0,
        total_vram_bytes: 0,
        cpu_visible_vram_bytes: 0,
        non_visible_vram_bytes: 0,
        aperture_commit_limit: 0,
        segments: [GclRsWddmSegmentDesc::zeroed(); GCL_RS_WDDM_MAX_SEGMENTS],
    };
    let rc = gcl_rs_wddm_plan_segments(vram_bytes, 0, &mut seg_plan);
    if rc != GCL_RS_WDDM_OK {
        return rc;
    }

    let caps = GclRsWddmAdapterCaps {
        vendor_id,
        device_id,
        arch_family,
        wddm_version,
        mcdm_compute_only,
        gpuva_bits,
        phys_addr_bits,
        node_count: GCL_RS_WDDM_NODE_COUNT,
        segment_count: seg_plan.segment_count,
        max_alloc_list_slots: 1024,
        support_gpu_mmu: 1,
        support_hw_scheduling: 1,
        support_native_fence: if wddm_version >= GCL_RS_WDDM_VER_3_1 {
            1
        } else {
            0
        },
        support_per_engine_tdr: 1,
        vram_bytes: seg_plan.total_vram_bytes,
        aperture_commit_limit: seg_plan.aperture_commit_limit,
    };
    unsafe {
        *out = caps;
    }
    GCL_RS_WDDM_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;

    fn zero_seg_plan() -> GclRsWddmSegmentPlan {
        GclRsWddmSegmentPlan {
            segment_count: 0,
            paging_segment_id: 0,
            paging_buffer_size: 0,
            reserved: 0,
            total_vram_bytes: 0,
            cpu_visible_vram_bytes: 0,
            non_visible_vram_bytes: 0,
            aperture_commit_limit: 0,
            segments: [GclRsWddmSegmentDesc::zeroed(); GCL_RS_WDDM_MAX_SEGMENTS],
        }
    }

    fn zero_caps() -> GclRsWddmAdapterCaps {
        GclRsWddmAdapterCaps {
            vendor_id: 0,
            device_id: 0,
            arch_family: 0,
            wddm_version: 0,
            mcdm_compute_only: 0,
            gpuva_bits: 0,
            phys_addr_bits: 0,
            node_count: 0,
            segment_count: 0,
            max_alloc_list_slots: 0,
            support_gpu_mmu: 0,
            support_hw_scheduling: 0,
            support_native_fence: 0,
            support_per_engine_tdr: 0,
            vram_bytes: 0,
            aperture_commit_limit: 0,
        }
    }

    fn zero_alloc() -> GclRsWddmAllocPlan {
        GclRsWddmAllocPlan {
            aligned_size: 0,
            alignment: 0,
            preferred_segment_id: 0,
            fallback_segment_id: 0,
            supported_read_segments: 0,
            supported_write_segments: 0,
            eviction_segments: 0,
            cpu_visible: 0,
            cached: 0,
        }
    }

    #[test]
    fn wddm_luid_deterministic_and_unique() {
        let a = gcl_rs_wddm_make_luid(0, 0, 0, 0);
        let b = gcl_rs_wddm_make_luid(0, 0x01, 0, 0);
        let c = gcl_rs_wddm_make_luid(0, 0x81, 0, 0);
        let d = gcl_rs_wddm_make_luid(1, 0x01, 0, 0);
        let e = gcl_rs_wddm_make_luid(0, 0x01, 0, 1);
        assert_ne!(a, 0);
        assert_ne!(a as u32, 0);
        assert_ne!((a >> 32) as u32, 0);
        assert_eq!(b, gcl_rs_wddm_make_luid(0, 0x01, 0, 0));
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert_ne!(b, d);
        assert_ne!(b, e);
    }

    #[test]
    fn wddm_segments_rtx3090_24gib_non_rebar_and_rebar() {
        // Non-ReBAR 256 MiB BAR1
        let mut plan = zero_seg_plan();
        let rc = gcl_rs_wddm_plan_segments(24 * GIB, 256 * MIB, &mut plan);
        assert_eq!(rc, GCL_RS_WDDM_OK);
        assert_eq!(plan.segment_count, 3);
        assert_eq!(plan.cpu_visible_vram_bytes, 256 * MIB);
        assert_eq!(plan.non_visible_vram_bytes, 24 * GIB - 256 * MIB);
        assert_eq!(plan.paging_segment_id, 3);
        assert_eq!(plan.aperture_commit_limit, 12 * GIB);
        assert_eq!(plan.segments[0].kind, GCL_RS_WDDM_SEG_LOCAL_CPU_VISIBLE);
        assert_eq!(plan.segments[1].kind, GCL_RS_WDDM_SEG_LOCAL_NON_VISIBLE);
        assert_eq!(plan.segments[2].kind, GCL_RS_WDDM_SEG_SYSTEM_APERTURE);

        // Full ReBAR (32 GiB BAR1 on 24 GiB VRAM -> clamped to 24 GiB, 2 segments)
        let mut rebar = zero_seg_plan();
        let rc2 = gcl_rs_wddm_plan_segments(24 * GIB, 32 * GIB, &mut rebar);
        assert_eq!(rc2, GCL_RS_WDDM_OK);
        assert_eq!(rebar.segment_count, 2);
        assert_eq!(rebar.cpu_visible_vram_bytes, 24 * GIB);
        assert_eq!(rebar.non_visible_vram_bytes, 0);
        assert_eq!(rebar.paging_segment_id, 2);
    }

    #[test]
    fn wddm_segments_universal_4gib_to_480gib() {
        for &gib in &[4u64, 8, 12, 24, 48, 80, 192, 480] {
            let mut plan = zero_seg_plan();
            let rc = gcl_rs_wddm_plan_segments(gib * GIB, 0, &mut plan);
            assert_eq!(rc, GCL_RS_WDDM_OK);
            assert_eq!(plan.total_vram_bytes, gib * GIB);
            assert_eq!(
                plan.cpu_visible_vram_bytes + plan.non_visible_vram_bytes,
                gib * GIB
            );
            assert_eq!(plan.segments[0].size_bytes % GCL_RS_WDDM_PAGE_64K, 0);
            let ap = &plan.segments[(plan.segment_count - 1) as usize];
            assert_eq!(ap.kind, GCL_RS_WDDM_SEG_SYSTEM_APERTURE);
            assert_eq!(ap.size_bytes % GCL_RS_WDDM_PAGE_4K, 0);
            assert!(ap.size_bytes >= MIN_APERTURE_BYTES);
            assert!(ap.size_bytes <= MAX_APERTURE_BYTES);
        }
    }

    #[test]
    fn wddm_nodes_topology_four_engines() {
        assert_eq!(gcl_rs_wddm_node_count(), 4);
        let expected = [
            (0u32, GCL_RS_WDDM_ENGINE_3D, 0u32, b"GR0".as_slice()),
            (1u32, GCL_RS_WDDM_ENGINE_COPY, 1u32, b"CE2".as_slice()),
            (2u32, GCL_RS_WDDM_ENGINE_VIDEO_DECODE, 0u32, b"NVDEC".as_slice()),
            (3u32, GCL_RS_WDDM_ENGINE_VIDEO_ENCODE, 0u32, b"NVENC".as_slice()),
        ];
        for (idx, eng, paging, name) in expected {
            let mut meta = GclRsWddmNodeMeta {
                node_index: 99,
                engine_type: 0,
                engine_ordinal: 0,
                is_paging_node: 0,
                preemptable: 0,
                paging_companion_node: 0,
                friendly_name: [0; 32],
            };
            assert_eq!(gcl_rs_wddm_node_meta(idx, &mut meta), GCL_RS_WDDM_OK);
            assert_eq!(meta.node_index, idx);
            assert_eq!(meta.engine_type, eng);
            assert_eq!(meta.is_paging_node, paging);
            assert_eq!(&meta.friendly_name[..name.len()], name);
            assert_eq!(meta.friendly_name[name.len()], 0);
        }
    }

    #[test]
    fn wddm_allocation_planner_modes() {
        // Device-local VRAM buffer
        let mut p1 = zero_alloc();
        assert_eq!(
            gcl_rs_wddm_plan_allocation(4096, 0, 24 * GIB, &mut p1),
            GCL_RS_WDDM_OK
        );
        assert_eq!(p1.alignment, GCL_RS_WDDM_PAGE_64K as u32);
        assert_eq!(p1.aligned_size, GCL_RS_WDDM_PAGE_64K);
        assert_eq!(p1.preferred_segment_id, 2);
        assert_eq!(p1.cpu_visible, 0);

        // CPU-visible VRAM buffer with large pages
        let mut p2 = zero_alloc();
        assert_eq!(
            gcl_rs_wddm_plan_allocation(
                3 * MIB,
                GCL_RS_WDDM_ALLOC_CPU_VISIBLE | GCL_RS_WDDM_ALLOC_LARGE_PAGE,
                24 * GIB,
                &mut p2
            ),
            GCL_RS_WDDM_OK
        );
        assert_eq!(p2.alignment, GCL_RS_WDDM_PAGE_2M as u32);
        assert_eq!(p2.aligned_size, 4 * MIB);
        assert_eq!(p2.preferred_segment_id, 1);
        assert_eq!(p2.cpu_visible, 1);

        // System-only cached buffer
        let mut p3 = zero_alloc();
        assert_eq!(
            gcl_rs_wddm_plan_allocation(
                1000,
                GCL_RS_WDDM_ALLOC_SYSTEM_ONLY | GCL_RS_WDDM_ALLOC_CACHED,
                24 * GIB,
                &mut p3
            ),
            GCL_RS_WDDM_OK
        );
        assert_eq!(p3.alignment, GCL_RS_WDDM_PAGE_4K as u32);
        assert_eq!(p3.aligned_size, GCL_RS_WDDM_PAGE_4K);
        assert_eq!(p3.preferred_segment_id, 3);
        assert_eq!(p3.cached, 1);
    }

    #[test]
    fn wddm_adapter_caps_all_architectures() {
        // NVIDIA Turing (RTX 2080 Ti = 0x1E04, 11 GiB)
        let mut c = zero_caps();
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_NVIDIA, 0x1e04, 11 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_NV_TURING);
        assert_eq!(c.wddm_version, GCL_RS_WDDM_VER_3_0);
        assert_eq!(c.mcdm_compute_only, 0);
        assert_eq!(c.gpuva_bits, 49);

        // NVIDIA Ampere (RTX 3090 = 0x2204, 24 GiB)
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_NVIDIA, 0x2204, 24 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_NV_AMPERE);
        assert_eq!(c.wddm_version, GCL_RS_WDDM_VER_3_2);
        assert_eq!(c.mcdm_compute_only, 0);
        assert_eq!(c.gpuva_bits, 49);
        assert_eq!(c.support_native_fence, 1);

        // NVIDIA Ada (RTX 4090 = 0x2684, 24 GiB)
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_NVIDIA, 0x2684, 24 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_NV_ADA);
        assert_eq!(c.wddm_version, GCL_RS_WDDM_VER_3_2);
        assert_eq!(c.mcdm_compute_only, 0);

        // NVIDIA Hopper (H100 = 0x2330, 80 GiB)
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_NVIDIA, 0x2330, 80 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_NV_HOPPER);
        assert_eq!(c.mcdm_compute_only, 1);
        assert_eq!(c.gpuva_bits, 49);
        assert_eq!(c.phys_addr_bits, 52);

        // NVIDIA Blackwell (B200 = 0x2901, 192 GiB)
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_NVIDIA, 0x2901, 192 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_NV_BLACKWELL);
        assert_eq!(c.mcdm_compute_only, 1);
        assert_eq!(c.gpuva_bits, 57);

        // Intel Xe Battlemage B580 (0xE20B, 12 GiB)
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_INTEL, 0xe20b, 12 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_INTEL_XE);
        assert_eq!(c.mcdm_compute_only, 0);
        assert_eq!(c.gpuva_bits, 48);

        // Intel Xe D270 (0x0BD5, 480 GiB)
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_INTEL, 0x0bd5, 480 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_INTEL_XE);
        assert_eq!(c.mcdm_compute_only, 1);
        assert_eq!(c.gpuva_bits, 57);
        assert_eq!(c.vram_bytes, 480 * GIB);

        // AMD Instinct MI300X (0x74A1, 192 GiB)
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_AMD, 0x74a1, 192 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_AMD_GFX);
        assert_eq!(c.mcdm_compute_only, 1);
        assert_eq!(c.gpuva_bits, 57);

        // AMD RDNA3 RX 7900 XTX (0x744C, 24 GiB)
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_AMD, 0x744c, 24 * GIB, &mut c),
            GCL_RS_WDDM_OK
        );
        assert_eq!(c.arch_family, GCL_RS_WDDM_ARCH_AMD_GFX);
        assert_eq!(c.mcdm_compute_only, 0);
        assert_eq!(c.gpuva_bits, 48);
    }

    #[test]
    fn wddm_edge_and_null_guards() {
        assert_eq!(
            gcl_rs_wddm_plan_segments(24 * GIB, 0, core::ptr::null_mut()),
            GCL_RS_WDDM_ERR_NULL
        );
        assert_eq!(
            gcl_rs_wddm_node_meta(0, core::ptr::null_mut()),
            GCL_RS_WDDM_ERR_NULL
        );
        assert_eq!(
            gcl_rs_wddm_plan_allocation(4096, 0, 24 * GIB, core::ptr::null_mut()),
            GCL_RS_WDDM_ERR_NULL
        );
        assert_eq!(
            gcl_rs_wddm_adapter_caps(
                GCL_RS_WDDM_VENDOR_NVIDIA,
                0x2204,
                24 * GIB,
                core::ptr::null_mut()
            ),
            GCL_RS_WDDM_ERR_NULL
        );

        let mut seg = zero_seg_plan();
        assert_eq!(
            gcl_rs_wddm_plan_segments(0, 0, &mut seg),
            GCL_RS_WDDM_ERR_RANGE
        );
        assert_eq!(
            gcl_rs_wddm_plan_segments(2 * GIB, 0, &mut seg),
            GCL_RS_WDDM_ERR_RANGE
        );
        assert_eq!(
            gcl_rs_wddm_plan_segments(512 * GIB, 0, &mut seg),
            GCL_RS_WDDM_ERR_RANGE
        );
        assert_eq!(
            gcl_rs_wddm_plan_segments(24 * GIB, 1024, &mut seg),
            GCL_RS_WDDM_ERR_RANGE
        );

        let mut node = GclRsWddmNodeMeta {
            node_index: 0,
            engine_type: 0,
            engine_ordinal: 0,
            is_paging_node: 0,
            preemptable: 0,
            paging_companion_node: 0,
            friendly_name: [0; 32],
        };
        assert_eq!(gcl_rs_wddm_node_meta(4, &mut node), GCL_RS_WDDM_ERR_RANGE);
        assert_eq!(
            gcl_rs_wddm_node_meta(u32::MAX, &mut node),
            GCL_RS_WDDM_ERR_RANGE
        );

        let mut alloc = zero_alloc();
        assert_eq!(
            gcl_rs_wddm_plan_allocation(0, 0, 24 * GIB, &mut alloc),
            GCL_RS_WDDM_ERR_RANGE
        );
        assert_eq!(
            gcl_rs_wddm_plan_allocation(u64::MAX, 0, 24 * GIB, &mut alloc),
            GCL_RS_WDDM_ERR_OVERFLOW
        );
        assert_eq!(
            gcl_rs_wddm_plan_allocation(25 * GIB, 0, 24 * GIB, &mut alloc),
            GCL_RS_WDDM_ERR_RANGE
        );

        let mut caps = zero_caps();
        assert_eq!(
            gcl_rs_wddm_adapter_caps(0x1234, 0x1111, 24 * GIB, &mut caps),
            GCL_RS_WDDM_ERR_UNSUPPORTED
        );
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_NVIDIA, 0x0000, 24 * GIB, &mut caps),
            GCL_RS_WDDM_ERR_UNSUPPORTED
        );
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_NVIDIA, 0xffff, 24 * GIB, &mut caps),
            GCL_RS_WDDM_ERR_UNSUPPORTED
        );
        assert_eq!(
            gcl_rs_wddm_adapter_caps(GCL_RS_WDDM_VENDOR_NVIDIA, 0x2204, 1 * GIB, &mut caps),
            GCL_RS_WDDM_ERR_RANGE
        );
    }
}
