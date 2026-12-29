//! Multi-vendor GPU adapter database (NVIDIA Turing..Blackwell 4..480 GiB,
//! Intel Xe B580/D270, AMD GFX MI300X/RDNA), deterministic LUID/UUID synthesis,
//! queue family descriptors, and memory heap/type tables.

use crate::types::{
    GCL_VK_DRIVER_VERSION, VENDOR_ID_AMD, VENDOR_ID_INTEL, VENDOR_ID_NVIDIA,
    VK_API_VERSION_1_3_290, VK_ERROR_INITIALIZATION_FAILED, VK_INCOMPLETE, VK_LUID_SIZE,
    VK_MAX_EXTENSION_NAME_SIZE, VK_MAX_PHYSICAL_DEVICE_NAME_SIZE,
    VK_MEMORY_HEAP_DEVICE_LOCAL_BIT, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
    VK_MEMORY_PROPERTY_HOST_CACHED_BIT, VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
    VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT, VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU,
    VK_QUEUE_COMPUTE_BIT, VK_QUEUE_GRAPHICS_BIT, VK_QUEUE_TRANSFER_BIT,
    VK_QUEUE_VIDEO_DECODE_BIT_KHR, VK_QUEUE_VIDEO_ENCODE_BIT_KHR, VK_SUCCESS, VK_UUID_SIZE,
    VkExtent3D, VkExtensionProperties, VkMemoryHeap, VkMemoryType, VkPhysicalDeviceFeatures,
    VkPhysicalDeviceMemoryProperties, VkPhysicalDeviceProperties, VkQueueFamilyProperties,
    VkResult,
};

/// Universal Ray-Tracing device extensions advertised across NVIDIA Turing..Blackwell,
/// AMD RDNA2..4, and Intel Xe RTU adapters.
pub const RT_DEVICE_EXTENSIONS: &[(&[u8], u32)] = &[
    (b"VK_KHR_acceleration_structure", 13),
    (b"VK_KHR_deferred_host_operations", 4),
    (b"VK_KHR_ray_query", 1),
    (b"VK_KHR_ray_tracing_pipeline", 1),
];

/// Enumerates base device extensions combined with `RT_DEVICE_EXTENSIONS` without
/// mutating `state.rs::DEVICE_EXTENSIONS`.
pub fn enumerate_device_extensions_with_rt(
    base: &[(&[u8], u32)],
    count_ptr: *mut u32,
    props_ptr: *mut VkExtensionProperties,
) -> VkResult {
    if count_ptr.is_null() {
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    let total = base.len() + RT_DEVICE_EXTENSIONS.len();
    if props_ptr.is_null() {
        unsafe { *count_ptr = total as u32 };
        return VK_SUCCESS;
    }
    let cap = unsafe { *count_ptr } as usize;
    let to_copy = cap.min(total);
    let mut i = 0usize;
    while i < to_copy {
        let (name, ver) = if i < base.len() {
            base[i]
        } else {
            RT_DEVICE_EXTENSIONS[i - base.len()]
        };
        let mut entry = VkExtensionProperties::default();
        let n = name.len().min(VK_MAX_EXTENSION_NAME_SIZE - 1);
        let mut j = 0usize;
        while j < n {
            entry.extension_name[j] = name[j];
            j += 1;
        }
        entry.extension_name[n] = 0;
        entry.spec_version = ver;
        unsafe { *props_ptr.add(i) = entry };
        i += 1;
    }
    unsafe { *count_ptr = to_copy as u32 };
    if cap < total {
        VK_INCOMPLETE
    } else {
        VK_SUCCESS
    }
}

pub const GIB: u64 = 1024 * 1024 * 1024;
pub const MIN_VRAM_BYTES: u64 = 4 * GIB;
pub const MAX_VRAM_BYTES: u64 = 480 * GIB;
pub const DEFAULT_HOST_RAM_BYTES: u64 = 64 * GIB;

pub const QUEUE_FAMILY_COUNT: usize = 4;

/// Tag in the upper 16 bits of `LUID.HighPart` (`"GC"` = `0x4743`, positive `LONG`),
/// matching `gcl_cuda_rs::graphics_interop::make_device_luid`.
const GCL_LUID_HIGH_TAG: u32 = 0x4743_0000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum VendorKind {
    Nvidia = VENDOR_ID_NVIDIA,
    Intel = VENDOR_ID_INTEL,
    Amd = VENDOR_ID_AMD,
}

#[derive(Copy, Clone, Debug)]
pub struct AdapterProfile {
    pub vendor_id: u32,
    pub device_id: u32,
    pub device_type: u32,
    pub name: [u8; VK_MAX_PHYSICAL_DEVICE_NAME_SIZE],
    pub name_len: usize,
    pub vram_bytes: u64,
    pub host_ram_bytes: u64,
    pub pci_domain: u32,
    pub pci_bus: u32,
    pub pci_device: u32,
    pub pci_function: u32,
    pub ordinal: u32,
    pub is_virtual: bool,
}

impl AdapterProfile {
    pub const fn empty() -> Self {
        Self {
            vendor_id: 0,
            device_id: 0,
            device_type: VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU,
            name: [0u8; VK_MAX_PHYSICAL_DEVICE_NAME_SIZE],
            name_len: 0,
            vram_bytes: 0,
            host_ram_bytes: DEFAULT_HOST_RAM_BYTES,
            pci_domain: 0,
            pci_bus: 0,
            pci_device: 0,
            pci_function: 0,
            ordinal: 0,
            is_virtual: true,
        }
    }

    pub fn from_parts(
        vendor_id: u32,
        device_id: u32,
        name_bytes: &[u8],
        vram_bytes: u64,
        pci_domain: u32,
        pci_bus: u32,
        pci_device: u32,
        pci_function: u32,
        ordinal: u32,
        is_virtual: bool,
    ) -> Self {
        let mut p = Self::empty();
        p.vendor_id = if vendor_id == 0 {
            VENDOR_ID_NVIDIA
        } else {
            vendor_id
        };
        p.device_id = device_id;
        p.device_type = VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU;
        let copy_len = name_bytes.len().min(VK_MAX_PHYSICAL_DEVICE_NAME_SIZE - 1);
        let mut i = 0;
        while i < copy_len {
            p.name[i] = name_bytes[i];
            i += 1;
        }
        p.name[copy_len] = 0;
        p.name_len = copy_len;
        p.vram_bytes = clamp_vram_bytes(vram_bytes);
        p.host_ram_bytes = DEFAULT_HOST_RAM_BYTES;
        p.pci_domain = pci_domain;
        p.pci_bus = pci_bus;
        p.pci_device = pci_device;
        p.pci_function = pci_function;
        p.ordinal = ordinal;
        p.is_virtual = is_virtual;
        p
    }

    pub fn luid(&self) -> [u8; VK_LUID_SIZE] {
        make_device_luid(
            self.pci_domain,
            self.pci_bus,
            self.pci_device,
            self.pci_function,
            self.ordinal,
        )
    }

    pub fn device_uuid(&self) -> [u8; VK_UUID_SIZE] {
        make_device_uuid(
            self.vendor_id,
            self.device_id,
            self.pci_domain,
            self.pci_bus,
            self.pci_device,
            self.pci_function,
            self.ordinal,
        )
    }

    pub fn fill_properties(&self, out: &mut VkPhysicalDeviceProperties) {
        *out = VkPhysicalDeviceProperties::default();
        out.api_version = VK_API_VERSION_1_3_290;
        out.driver_version = GCL_VK_DRIVER_VERSION;
        out.vendor_id = self.vendor_id;
        out.device_id = self.device_id;
        out.device_type = self.device_type;
        out.device_name = self.name;
        out.pipeline_cache_uuid = make_pipeline_cache_uuid(self.vendor_id, self.device_id);
        // Scale compute shared memory slightly for datacenter / modern GPUs
        out.limits.max_compute_shared_memory_size = match self.vendor_id {
            VENDOR_ID_NVIDIA => 98_304, // 96 KiB (Turing..Blackwell)
            VENDOR_ID_AMD => 65_536,    // 64 KiB LDS (CDNA3/RDNA)
            VENDOR_ID_INTEL => 65_536,  // 64 KiB SLM (Xe2/Xe-HPC)
            _ => 49_152,
        };
    }

    /// Universal Vulkan 1.0 core feature table parameterized by vendor/architecture
    /// (NVIDIA Turing..Blackwell, Intel Xe, AMD GFX).
    pub fn fill_features(&self, out: &mut VkPhysicalDeviceFeatures) {
        *out = VkPhysicalDeviceFeatures::default();
        // All 55 core Vulkan 1.0 features enabled across modern discrete GPUs
        // (NVIDIA Turing..Blackwell, Intel Xe, AMD GFX).
        let mut i = 0;
        while i < out.features.len() {
            out.features[i] = 1;
            i += 1;
        }
        // Keep vendor_id referenced for future per-arch feature gating.
        let _ = self.vendor_id;
    }

    pub fn fill_memory_properties(&self, out: &mut VkPhysicalDeviceMemoryProperties) {
        *out = VkPhysicalDeviceMemoryProperties::default();
        out.memory_heap_count = 2;
        out.memory_heaps[0] = VkMemoryHeap {
            size: self.vram_bytes,
            flags: VK_MEMORY_HEAP_DEVICE_LOCAL_BIT,
        };
        out.memory_heaps[1] = VkMemoryHeap {
            size: self.host_ram_bytes,
            flags: 0,
        };

        out.memory_type_count = 4;
        // Type 0: pure DEVICE_LOCAL (VRAM)
        out.memory_types[0] = VkMemoryType {
            property_flags: VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
            heap_index: 0,
        };
        // Type 1: HOST_VISIBLE | HOST_COHERENT (System RAM)
        out.memory_types[1] = VkMemoryType {
            property_flags: VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            heap_index: 1,
        };
        // Type 2: HOST_VISIBLE | HOST_COHERENT | HOST_CACHED (System RAM)
        out.memory_types[2] = VkMemoryType {
            property_flags: VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT
                | VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
            heap_index: 1,
        };
        // Type 3: DEVICE_LOCAL | HOST_VISIBLE | HOST_COHERENT (ReBAR VRAM)
        out.memory_types[3] = VkMemoryType {
            property_flags: VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT
                | VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            heap_index: 0,
        };
    }
}

#[inline]
pub const fn clamp_vram_bytes(vram_bytes: u64) -> u64 {
    if vram_bytes < MIN_VRAM_BYTES {
        MIN_VRAM_BYTES
    } else if vram_bytes > MAX_VRAM_BYTES {
        MAX_VRAM_BYTES
    } else {
        vram_bytes
    }
}

/// Deterministic 8-byte Windows LUID matching `gcl_cuda_rs::graphics_interop::make_device_luid`.
pub const fn make_device_luid(
    domain: u32,
    bus: u32,
    dev: u32,
    func: u32,
    ordinal: u32,
) -> [u8; VK_LUID_SIZE] {
    let bdf16 = ((bus & 0xFF) << 8) | ((dev & 0x1F) << 3) | (func & 0x07);
    let ord_raw = ordinal.wrapping_add(1) & 0xFFFF;
    let ord_nz = if ord_raw == 0 { 1 } else { ord_raw };
    let low_part = (bdf16 << 16) | ord_nz;
    let high_part = GCL_LUID_HIGH_TAG | (domain & 0xFFFF);
    let lo = low_part.to_le_bytes();
    let hi = high_part.to_le_bytes();
    [lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2], hi[3]]
}

/// Deterministic 16-byte Vulkan device UUID.
pub const fn make_device_uuid(
    vendor_id: u32,
    device_id: u32,
    domain: u32,
    bus: u32,
    dev: u32,
    func: u32,
    ordinal: u32,
) -> [u8; VK_UUID_SIZE] {
    let v = vendor_id.to_le_bytes();
    let d = device_id.to_le_bytes();
    let luid = make_device_luid(domain, bus, dev, func, ordinal);
    [
        b'G', b'C', b'L', b'6', v[0], v[1], d[0], d[1], luid[0], luid[1], luid[2], luid[3],
        luid[4], luid[5], luid[6], luid[7],
    ]
}

/// Deterministic 16-byte GCL6 Vulkan 1.3 driver UUID.
pub const fn make_driver_uuid() -> [u8; VK_UUID_SIZE] {
    *b"GCL6-VK13-ICD-V5"
}

pub const fn make_pipeline_cache_uuid(vendor_id: u32, device_id: u32) -> [u8; VK_UUID_SIZE] {
    let v = vendor_id.to_le_bytes();
    let d = device_id.to_le_bytes();
    [
        b'G', b'C', b'L', b'P', b'C', b'1', b'3', 0x05, v[0], v[1], v[2], v[3], d[0], d[1], d[2],
        d[3],
    ]
}

/// Standard 4 queue families exposed by every GCL6 Vulkan physical device:
/// - 0: Graphics + Compute + Transfer (1 queue)
/// - 1: Async Compute + Transfer (2 queues)
/// - 2: Transfer / DMA (2 queues)
/// - 3: Video Decode + Video Encode (1 queue)
pub const fn default_queue_families() -> [VkQueueFamilyProperties; QUEUE_FAMILY_COUNT] {
    let unit = VkExtent3D {
        width: 1,
        height: 1,
        depth: 1,
    };
    [
        VkQueueFamilyProperties {
            queue_flags: VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT | VK_QUEUE_TRANSFER_BIT,
            queue_count: 1,
            timestamp_valid_bits: 64,
            min_image_transfer_granularity: unit,
        },
        VkQueueFamilyProperties {
            queue_flags: VK_QUEUE_COMPUTE_BIT | VK_QUEUE_TRANSFER_BIT,
            queue_count: 2,
            timestamp_valid_bits: 64,
            min_image_transfer_granularity: unit,
        },
        VkQueueFamilyProperties {
            queue_flags: VK_QUEUE_TRANSFER_BIT,
            queue_count: 2,
            timestamp_valid_bits: 64,
            min_image_transfer_granularity: unit,
        },
        VkQueueFamilyProperties {
            queue_flags: VK_QUEUE_VIDEO_DECODE_BIT_KHR | VK_QUEUE_VIDEO_ENCODE_BIT_KHR,
            queue_count: 1,
            timestamp_valid_bits: 64,
            min_image_transfer_granularity: unit,
        },
    ]
}

/// Default virtual multi-vendor adapters used when no live GPU is bound.
pub fn default_virtual_adapters() -> [AdapterProfile; 3] {
    [
        AdapterProfile::from_parts(
            VENDOR_ID_NVIDIA,
            0x2900, // Blackwell B200
            b"GCL6 NVIDIA Blackwell B200 (Virtual)",
            192 * GIB,
            0,
            1,
            0,
            0,
            0,
            true,
        ),
        AdapterProfile::from_parts(
            VENDOR_ID_INTEL,
            0xE20B, // Intel Arc B580 Battlemage Xe2
            b"GCL6 Intel Arc B580 Xe2 (Virtual)",
            12 * GIB,
            0,
            2,
            0,
            0,
            1,
            true,
        ),
        AdapterProfile::from_parts(
            VENDOR_ID_AMD,
            0x74A1, // AMD Instinct MI300X CDNA3
            b"GCL6 AMD Instinct MI300X (Virtual)",
            192 * GIB,
            0,
            3,
            0,
            0,
            2,
            true,
        ),
    ]
}

/// Preset constructors for additional supported SKUs (Turing..Blackwell 4..480 GiB,
/// Intel Xe D270, AMD RDNA).
pub fn preset_nvidia_turing_4gb(ordinal: u32) -> AdapterProfile {
    AdapterProfile::from_parts(
        VENDOR_ID_NVIDIA,
        0x1F91,
        b"GCL6 NVIDIA GeForce GTX 1650 Turing",
        4 * GIB,
        0,
        4,
        0,
        0,
        ordinal,
        true,
    )
}

pub fn preset_nvidia_blackwell_480gb(ordinal: u32) -> AdapterProfile {
    AdapterProfile::from_parts(
        VENDOR_ID_NVIDIA,
        0x2901,
        b"GCL6 NVIDIA Blackwell Ultra GB300",
        480 * GIB,
        0,
        5,
        0,
        0,
        ordinal,
        true,
    )
}

pub fn preset_intel_xe_d270(ordinal: u32) -> AdapterProfile {
    AdapterProfile::from_parts(
        VENDOR_ID_INTEL,
        0x0BD5,
        b"GCL6 Intel Data Center GPU Xe D270",
        48 * GIB,
        0,
        6,
        0,
        0,
        ordinal,
        true,
    )
}

pub fn preset_amd_rdna(ordinal: u32) -> AdapterProfile {
    AdapterProfile::from_parts(
        VENDOR_ID_AMD,
        0x744C,
        b"GCL6 AMD Radeon RX 7900 XTX RDNA3",
        24 * GIB,
        0,
        7,
        0,
        0,
        ordinal,
        true,
    )
}

/// Parses `"DDDD:BB:DD.F"` or `"BB:DD.F"` PCI BDF string into `(domain, bus, device, function)`.
pub fn parse_pci_bdf(s: &[u8]) -> Option<(u32, u32, u32, u32)> {
    // Strip trailing NULs/whitespace
    let mut end = s.len();
    while end > 0 && (s[end - 1] == 0 || s[end - 1] == b' ' || s[end - 1] == b'\r' || s[end - 1] == b'\n') {
        end -= 1;
    }
    let s = &s[..end];
    if s.is_empty() {
        return None;
    }

    let mut colon_pos = [0usize; 2];
    let mut colons = 0usize;
    let mut dot_pos: Option<usize> = None;

    for (i, &b) in s.iter().enumerate() {
        if b == b':' {
            if colons < 2 {
                colon_pos[colons] = i;
            }
            colons += 1;
        } else if b == b'.' {
            dot_pos = Some(i);
        }
    }

    let dot = dot_pos?;
    let func = parse_hex_u32(&s[dot + 1..])?;
    if colons == 2 {
        let domain = parse_hex_u32(&s[..colon_pos[0]])?;
        let bus = parse_hex_u32(&s[colon_pos[0] + 1..colon_pos[1]])?;
        let dev = parse_hex_u32(&s[colon_pos[1] + 1..dot])?;
        Some((domain, bus, dev, func))
    } else if colons == 1 {
        let bus = parse_hex_u32(&s[..colon_pos[0]])?;
        let dev = parse_hex_u32(&s[colon_pos[0] + 1..dot])?;
        Some((0, bus, dev, func))
    } else {
        None
    }
}

fn parse_hex_u32(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    let mut val: u32 = 0;
    for &b in bytes {
        let d = match b {
            b'0'..=b'9' => (b - b'0') as u32,
            b'a'..=b'f' => (b - b'a' + 10) as u32,
            b'A'..=b'F' => (b - b'A' + 10) as u32,
            _ => return None,
        };
        val = (val << 4) | d;
    }
    Some(val)
}
