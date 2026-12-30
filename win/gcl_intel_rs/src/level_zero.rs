//! Level Zero (`ze_*`) ABI types, pluggable [`XeBackend`] trait, [`MockXeBackend`],
//! and user-mode compute runtime/scheduler for Intel Xe2 (Battlemage B580/B60/B70)
//! and Xe3P (Crescent Island D270 160–480 GiB LPDDR5X).

use std::collections::BTreeMap;
use std::ffi::c_void;

use crate::zebin::{ZeBinKernel, ZeBinModule, parse_zebin};

/// 1 GiB in bytes.
pub const GIB: u64 = 1024 * 1024 * 1024;

/// Intel PCI Vendor ID.
pub const INTEL_PCI_VENDOR_ID: u32 = 0x8086;

/// Level Zero API return codes (`ze_result_t`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeResult {
    Success = 0x0000_0000,
    NotReady = 0x0000_0001,
    ErrorDeviceLost = 0x7000_0001,
    ErrorOutOfHostMemory = 0x7000_0002,
    ErrorOutOfDeviceMemory = 0x7000_0003,
    ErrorModuleBuildFailure = 0x7000_0004,
    ErrorModuleLinkFailure = 0x7000_0005,
    ErrorUninitialized = 0x7800_0001,
    ErrorUnsupportedVersion = 0x7800_0002,
    ErrorUnsupportedFeature = 0x7800_0003,
    ErrorInvalidArgument = 0x7800_0004,
    ErrorInvalidNullHandle = 0x7800_0005,
    ErrorHandleObjectInUse = 0x7800_0006,
    ErrorInvalidNullPointer = 0x7800_0007,
    ErrorInvalidSize = 0x7800_0008,
    ErrorUnsupportedSize = 0x7800_0009,
    ErrorUnsupportedAlignment = 0x7800_000A,
    ErrorInvalidSynchronizationObject = 0x7800_000B,
    ErrorInvalidEnumeration = 0x7800_000C,
    ErrorUnsupportedEnumeration = 0x7800_000D,
    ErrorUnsupportedImageFormat = 0x7800_000E,
    ErrorInvalidNativeBinary = 0x7800_000F,
    ErrorInvalidGlobalName = 0x7800_0010,
    ErrorInvalidKernelName = 0x7800_0011,
    ErrorInvalidFunctionName = 0x7800_0012,
    ErrorInvalidGroupSizeDimension = 0x7800_0013,
    ErrorInvalidGlobalWidthDimension = 0x7800_0014,
    ErrorInvalidKernelArgumentIndex = 0x7800_0015,
    ErrorInvalidKernelArgumentSize = 0x7800_0016,
    ErrorInvalidKernelAttributeValue = 0x7800_0017,
    ErrorInvalidModuleUnlinked = 0x7800_0018,
    ErrorInvalidCommandListType = 0x7800_0019,
    ErrorOverlappingRegions = 0x7800_001A,
    ErrorUnknown = 0x7FFF_FFFE,
}

/// Level Zero structure type discriminants (`ze_structure_type_t`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeStructureType {
    DriverProperties = 0x1,
    DeviceProperties = 0x3,
    DeviceMemoryProperties = 0x5,
    CommandQueueGroupProperties = 0xB,
    ContextDesc = 0xD,
    CommandQueueDesc = 0xE,
    CommandListDesc = 0xF,
    EventPoolDesc = 0x10,
    EventDesc = 0x11,
    FenceDesc = 0x12,
    DeviceMemAllocDesc = 0x16,
    HostMemAllocDesc = 0x17,
    MemoryAllocationProperties = 0x18,
    ModuleDesc = 0x1A,
    KernelDesc = 0x1C,
    DeviceP2pProperties = 0x1E,
}

/// Level Zero P2P capability flags (`ze_device_p2p_property_flags_t`).
pub const ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS: u32 = 1 << 0;
pub const ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS: u32 = 1 << 1;
/// Extended interconnect flag indicating coherent Xe-Link fabric vs PCIe-only peer access.
pub const ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK: u32 = 1 << 2;

/// Level Zero peer-to-peer device properties (`ze_device_p2p_properties_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZeDeviceP2pProperties {
    pub stype: ZeStructureType,
    pub p_next: *mut c_void,
    pub flags: u32,
}

impl Default for ZeDeviceP2pProperties {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::DeviceP2pProperties,
            p_next: std::ptr::null_mut(),
            flags: 0,
        }
    }
}

/// Level Zero USM allocation type (`ze_memory_type_t`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeMemoryType {
    Unknown = 0,
    Host = 1,
    Device = 2,
    Shared = 3,
}

/// Level Zero memory allocation properties (`ze_memory_allocation_properties_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZeMemoryAllocProperties {
    pub stype: ZeStructureType,
    pub p_next: *mut c_void,
    pub mem_type: ZeMemoryType,
    pub id: u64,
    pub page_size: u64,
}

impl Default for ZeMemoryAllocProperties {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::MemoryAllocationProperties,
            p_next: std::ptr::null_mut(),
            mem_type: ZeMemoryType::Unknown,
            id: 0,
            page_size: 4096,
        }
    }
}

/// Level Zero command queue group property flags (`ze_command_queue_group_property_flags_t`).
pub const ZE_COMMAND_QUEUE_GROUP_PROPERTY_FLAG_COMPUTE: u32 = 1 << 0;
pub const ZE_COMMAND_QUEUE_GROUP_PROPERTY_FLAG_COPY: u32 = 1 << 1;
pub const ZE_COMMAND_QUEUE_GROUP_PROPERTY_FLAG_COOPERATIVE_KERNELS: u32 = 1 << 2;
pub const ZE_COMMAND_QUEUE_GROUP_PROPERTY_FLAG_METRICS: u32 = 1 << 3;

/// Level Zero command queue group properties (`ze_command_queue_group_properties_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZeCommandQueueGroupProperties {
    pub stype: ZeStructureType,
    pub p_next: *mut c_void,
    pub flags: u32,
    pub max_memory_fill_pattern_size: usize,
    pub num_queues: u32,
}

impl Default for ZeCommandQueueGroupProperties {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::CommandQueueGroupProperties,
            p_next: std::ptr::null_mut(),
            flags: 0,
            max_memory_fill_pattern_size: 0,
            num_queues: 0,
        }
    }
}

/// Level Zero device type (`ze_device_type_t`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeDeviceType {
    Gpu = 1,
    Cpu = 2,
    Fpga = 3,
    Mca = 4,
    Vpu = 5,
}

/// Level Zero module binary format (`ze_module_format_t`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeModuleFormat {
    IlSpirv = 0,
    Native = 1,
}

/// 16-byte device UUID (`ze_device_uuid_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZeDeviceUuid {
    pub id: [u8; 16],
}

/// Standard Level Zero device properties (`ze_device_properties_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeDeviceProperties {
    pub stype: ZeStructureType,
    pub p_next: *mut c_void,
    pub device_type: ZeDeviceType,
    pub vendor_id: u32,
    pub device_id: u32,
    pub flags: u32,
    pub subdevice_id: u32,
    pub core_clock_rate: u32,
    pub max_mem_alloc_size: u64,
    pub max_hardware_contexts: u32,
    pub max_command_queue_priority: u32,
    pub num_threads_per_eu: u32,
    pub physical_eu_simd_width: u32,
    pub num_eus_per_subslice: u32,
    pub num_subslices_per_slice: u32,
    pub num_slices: u32,
    pub timer_resolution: u64,
    pub timestamp_valid_bits: u32,
    pub kernel_timestamp_valid_bits: u32,
    pub uuid: ZeDeviceUuid,
    pub name: [u8; 256],
}

impl Default for ZeDeviceProperties {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::DeviceProperties,
            p_next: std::ptr::null_mut(),
            device_type: ZeDeviceType::Gpu,
            vendor_id: INTEL_PCI_VENDOR_ID,
            device_id: 0,
            flags: 0,
            subdevice_id: 0,
            core_clock_rate: 0,
            max_mem_alloc_size: 0,
            max_hardware_contexts: 0,
            max_command_queue_priority: 0,
            num_threads_per_eu: 0,
            physical_eu_simd_width: 0,
            num_eus_per_subslice: 0,
            num_subslices_per_slice: 0,
            num_slices: 0,
            timer_resolution: 0,
            timestamp_valid_bits: 0,
            kernel_timestamp_valid_bits: 0,
            uuid: ZeDeviceUuid::default(),
            name: [0u8; 256],
        }
    }
}

impl ZeDeviceProperties {
    /// Returns the NUL-terminated UTF-8 device name string.
    pub fn name_str(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        std::str::from_utf8(&self.name[..len]).unwrap_or("")
    }
}

/// Standard Level Zero device memory properties (`ze_device_memory_properties_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeDeviceMemoryProperties {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub flags: u32,
    pub max_clock_rate: u32,
    pub max_bus_width: u32,
    pub total_size: u64,
    pub name: [u8; 256],
}

impl Default for ZeDeviceMemoryProperties {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::DeviceMemoryProperties,
            p_next: std::ptr::null(),
            flags: 0,
            max_clock_rate: 0,
            max_bus_width: 0,
            total_size: 0,
            name: [0u8; 256],
        }
    }
}

impl ZeDeviceMemoryProperties {
    /// Returns the NUL-terminated UTF-8 memory bank name.
    pub fn name_str(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        std::str::from_utf8(&self.name[..len]).unwrap_or("")
    }
}

/// Dispatch group dimensions (`ze_group_count_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZeGroupCount {
    pub group_count_x: u32,
    pub group_count_y: u32,
    pub group_count_z: u32,
}

/// Context creation descriptor (`ze_context_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeContextDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub flags: u32,
}

impl Default for ZeContextDesc {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::ContextDesc,
            p_next: std::ptr::null(),
            flags: 0,
        }
    }
}

/// Command queue descriptor (`ze_command_queue_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeCommandQueueDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub ordinal: u32,
    pub index: u32,
    pub flags: u32,
    pub mode: u32,
    pub priority: u32,
}

impl Default for ZeCommandQueueDesc {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::CommandQueueDesc,
            p_next: std::ptr::null(),
            ordinal: 0,
            index: 0,
            flags: 0,
            mode: 0,
            priority: 0,
        }
    }
}

/// Command list descriptor (`ze_command_list_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeCommandListDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub command_queue_group_ordinal: u32,
    pub flags: u32,
}

impl Default for ZeCommandListDesc {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::CommandListDesc,
            p_next: std::ptr::null(),
            command_queue_group_ordinal: 0,
            flags: 0,
        }
    }
}

/// Device memory allocation descriptor (`ze_device_mem_alloc_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeDeviceMemAllocDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub flags: u32,
    pub ordinal: u32,
}

impl Default for ZeDeviceMemAllocDesc {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::DeviceMemAllocDesc,
            p_next: std::ptr::null(),
            flags: 0,
            ordinal: 0,
        }
    }
}

/// Host memory allocation descriptor (`ze_host_mem_alloc_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeHostMemAllocDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub flags: u32,
}

impl Default for ZeHostMemAllocDesc {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::HostMemAllocDesc,
            p_next: std::ptr::null(),
            flags: 0,
        }
    }
}

/// Module creation descriptor (`ze_module_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeModuleDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub format: ZeModuleFormat,
    pub input_size: usize,
    pub p_input_module: *const u8,
    pub p_build_flags: *const std::ffi::c_char,
    pub p_constants: *const c_void,
}

/// Kernel creation descriptor (`ze_kernel_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeKernelDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub flags: u32,
    pub p_kernel_name: *const std::ffi::c_char,
}

/// Event pool descriptor (`ze_event_pool_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeEventPoolDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub flags: u32,
    pub count: u32,
}

impl Default for ZeEventPoolDesc {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::EventPoolDesc,
            p_next: std::ptr::null(),
            flags: 0,
            count: 1,
        }
    }
}

/// Event descriptor (`ze_event_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeEventDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub index: u32,
    pub signal: u32,
    pub wait: u32,
}

impl Default for ZeEventDesc {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::EventDesc,
            p_next: std::ptr::null(),
            index: 0,
            signal: 0,
            wait: 0,
        }
    }
}

/// Fence descriptor (`ze_fence_desc_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZeFenceDesc {
    pub stype: ZeStructureType,
    pub p_next: *const c_void,
    pub flags: u32,
}

impl Default for ZeFenceDesc {
    fn default() -> Self {
        Self {
            stype: ZeStructureType::FenceDesc,
            p_next: std::ptr::null(),
            flags: 0,
        }
    }
}

macro_rules! define_handle {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u64);

        impl $name {
            pub fn raw(self) -> u64 {
                self.0
            }
        }
    };
}

define_handle!(DriverHandle);
define_handle!(DeviceHandle);
define_handle!(ContextHandle);
define_handle!(ModuleHandle);
define_handle!(KernelHandle);
define_handle!(CommandQueueHandle);
define_handle!(CommandListHandle);
define_handle!(EventPoolHandle);
define_handle!(EventHandle);
define_handle!(FenceHandle);

/// Helper to copy a UTF-8 string into a fixed 256-byte C buffer.
fn copy_fixed_name(s: &str) -> [u8; 256] {
    let mut buf = [0u8; 256];
    let bytes = s.as_bytes();
    let len = bytes.len().min(255);
    buf[..len].copy_from_slice(&bytes[..len]);
    buf
}

/// Hardware descriptor for an Intel Xe2 / Xe3P compute device.
#[derive(Debug, Clone)]
pub struct XeDeviceDescriptor {
    pub name: String,
    pub memory_name: String,
    pub device_id: u32,
    pub core_clock_rate_mhz: u32,
    pub memory_clock_rate_mhz: u32,
    pub memory_bus_width_bits: u32,
    pub vram_bytes: u64,
    pub num_slices: u32,
    pub num_subslices_per_slice: u32,
    pub num_eus_per_subslice: u32,
    pub num_threads_per_eu: u32,
    pub simd_width: u32,
    pub uuid: [u8; 16],
}

impl XeDeviceDescriptor {
    /// Intel GPU D270 (Xe3P Crescent Island) — 160 GiB LPDDR5X configuration.
    pub fn intel_d270_160gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Data Center GPU D270 (Xe3P 160GB)".to_string(),
            memory_name: "LPDDR5X 160GiB".to_string(),
            device_id: 0xD270,
            core_clock_rate_mhz: 2400,
            memory_clock_rate_mhz: 8533,
            memory_bus_width_bits: 512,
            vram_bytes: 160 * GIB,
            num_slices: 8,
            num_subslices_per_slice: 8,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 32,
            uuid: [0x80, 0x86, 0xD2, 0x70, 0x01, 0x60, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel GPU D270 (Xe3P Crescent Island) — 480 GiB LPDDR5X configuration.
    pub fn intel_d270_480gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Data Center GPU D270 (Xe3P 480GB)".to_string(),
            memory_name: "LPDDR5X 480GiB".to_string(),
            device_id: 0xD271,
            core_clock_rate_mhz: 2400,
            memory_clock_rate_mhz: 8533,
            memory_bus_width_bits: 768,
            vram_bytes: 480 * GIB,
            num_slices: 12,
            num_subslices_per_slice: 8,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 32,
            uuid: [0x80, 0x86, 0xD2, 0x71, 0x04, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc Pro B70 (Xe2 Battlemage) — 32 GiB GDDR6.
    pub fn intel_arc_pro_b70_32gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) Pro B70 Graphics (Xe2 32GB)".to_string(),
            memory_name: "GDDR6 32GiB".to_string(),
            device_id: 0xE212,
            core_clock_rate_mhz: 2650,
            memory_clock_rate_mhz: 19000,
            memory_bus_width_bits: 256,
            vram_bytes: 32 * GIB,
            num_slices: 8,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0xE2, 0x12, 0x00, 0x32, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc B580 (Xe2 Battlemage) — 12 GiB GDDR6.
    pub fn intel_arc_b580_12gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) B580 Graphics (Xe2 12GB)".to_string(),
            memory_name: "GDDR6 12GiB".to_string(),
            device_id: 0xE20B,
            core_clock_rate_mhz: 2670,
            memory_clock_rate_mhz: 19000,
            memory_bus_width_bits: 192,
            vram_bytes: 12 * GIB,
            num_slices: 5,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0xE2, 0x0B, 0x00, 0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc B570 (Xe2 Battlemage G21) — 10 GiB GDDR6.
    pub fn intel_arc_b570_10gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) B570 Graphics (Xe2 10GB)".to_string(),
            memory_name: "GDDR6 10GiB".to_string(),
            device_id: 0xE20C,
            core_clock_rate_mhz: 2500,
            memory_clock_rate_mhz: 19000,
            memory_bus_width_bits: 160,
            vram_bytes: 10 * GIB,
            num_slices: 5,
            num_subslices_per_slice: 4, // 18 Xe2 cores active
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0xE2, 0x0C, 0x00, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc Pro B60 (Xe2 Battlemage Workstation) — 24 GiB GDDR6.
    pub fn intel_arc_pro_b60_24gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) Pro B60 Graphics (Xe2 24GB)".to_string(),
            memory_name: "GDDR6 24GiB".to_string(),
            device_id: 0xE211,
            core_clock_rate_mhz: 2400,
            memory_clock_rate_mhz: 19000,
            memory_bus_width_bits: 192,
            vram_bytes: 24 * GIB,
            num_slices: 5,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0xE2, 0x11, 0x00, 0x24, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Data Center GPU Max 1550 (Xe-HPC Ponte Vecchio, 2-tile) - 128 GiB HBM2e.
    pub fn intel_max_1550_128gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Data Center GPU Max 1550 (Xe-HPC 128GB)".to_string(),
            memory_name: "HBM2e 128GiB".to_string(),
            device_id: 0x0BD5,
            core_clock_rate_mhz: 1600,
            memory_clock_rate_mhz: 3200,
            memory_bus_width_bits: 4096,
            vram_bytes: 128 * GIB,
            num_slices: 8,
            num_subslices_per_slice: 8,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 32,
            uuid: [0x80, 0x86, 0x0B, 0xD5, 0x01, 0x28, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Data Center GPU Max 1100 (Xe-HPC Ponte Vecchio, 1-tile) - 48 GiB HBM2e.
    pub fn intel_max_1100_48gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Data Center GPU Max 1100 (Xe-HPC 48GB)".to_string(),
            memory_name: "HBM2e 48GiB".to_string(),
            device_id: 0x0BD6,
            core_clock_rate_mhz: 1550,
            memory_clock_rate_mhz: 3200,
            memory_bus_width_bits: 3072,
            vram_bytes: 48 * GIB,
            num_slices: 4,
            num_subslices_per_slice: 7,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 32,
            uuid: [0x80, 0x86, 0x0B, 0xD6, 0x00, 0x48, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Data Center GPU Flex 170 (ATS-M) - 16 GiB GDDR6.
    pub fn intel_flex_170_16gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Data Center GPU Flex 170 (16GB)".to_string(),
            memory_name: "GDDR6 16GiB".to_string(),
            device_id: 0x56C0,
            core_clock_rate_mhz: 1950,
            memory_clock_rate_mhz: 16000,
            memory_bus_width_bits: 256,
            vram_bytes: 16 * GIB,
            num_slices: 8,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 16,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0x56, 0xC0, 0x00, 0x16, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Data Center GPU Flex 140 (ATS-M) - 12 GiB GDDR6.
    pub fn intel_flex_140_12gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Data Center GPU Flex 140 (12GB)".to_string(),
            memory_name: "GDDR6 12GiB".to_string(),
            device_id: 0x56C1,
            core_clock_rate_mhz: 1800,
            memory_clock_rate_mhz: 14000,
            memory_bus_width_bits: 192,
            vram_bytes: 12 * GIB,
            num_slices: 4,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 16,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0x56, 0xC1, 0x00, 0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc A770 (Xe-HPG Alchemist) - 16 GiB GDDR6.
    pub fn intel_arc_a770_16gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) A770 Graphics (Alchemist 16GB)".to_string(),
            memory_name: "GDDR6 16GiB".to_string(),
            device_id: 0x56A0,
            core_clock_rate_mhz: 2100,
            memory_clock_rate_mhz: 17500,
            memory_bus_width_bits: 256,
            vram_bytes: 16 * GIB,
            num_slices: 8,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 16,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0x56, 0xA0, 0x00, 0x16, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc A750 (Xe-HPG Alchemist) - 8 GiB GDDR6.
    pub fn intel_arc_a750_8gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) A750 Graphics (Alchemist 8GB)".to_string(),
            memory_name: "GDDR6 8GiB".to_string(),
            device_id: 0x56A1,
            core_clock_rate_mhz: 2050,
            memory_clock_rate_mhz: 16000,
            memory_bus_width_bits: 256,
            vram_bytes: 8 * GIB,
            num_slices: 7,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 16,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0x56, 0xA1, 0x00, 0x08, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc Pro A60 (Xe-HPG Alchemist Workstation) - 6 GiB GDDR6.
    pub fn intel_arc_pro_a60_6gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) Pro A60 Graphics (Alchemist 6GB)".to_string(),
            memory_name: "GDDR6 6GiB".to_string(),
            device_id: 0x56B1,
            core_clock_rate_mhz: 2000,
            memory_clock_rate_mhz: 16000,
            memory_bus_width_bits: 192,
            vram_bytes: 6 * GIB,
            num_slices: 4,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 16,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0x56, 0xB1, 0x00, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc Celestial discrete (Xe3) - 24 GiB GDDR7.
    pub fn intel_xe3_celestial_24gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) Celestial Graphics (Xe3 24GB)".to_string(),
            memory_name: "GDDR7 24GiB".to_string(),
            device_id: 0xE310,
            core_clock_rate_mhz: 2800,
            memory_clock_rate_mhz: 28000,
            memory_bus_width_bits: 384,
            vram_bytes: 24 * GIB,
            num_slices: 8,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 32,
            uuid: [0x80, 0x86, 0xE3, 0x10, 0x00, 0x24, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Data Center GPU Xe3P Server - 288 GiB HBM3e.
    pub fn intel_xe3p_server_288gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Data Center GPU Xe3P Server (288GB)".to_string(),
            memory_name: "HBM3e 288GiB".to_string(),
            device_id: 0xE3C0,
            core_clock_rate_mhz: 2500,
            memory_clock_rate_mhz: 9600,
            memory_bus_width_bits: 6144,
            vram_bytes: 288 * GIB,
            num_slices: 16,
            num_subslices_per_slice: 8,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 32,
            uuid: [0x80, 0x86, 0xE3, 0xC0, 0x02, 0x88, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Data Center GPU Xe3P Pro Workstation - 64 GiB LPDDR5X/GDDR7.
    pub fn intel_xe3p_pro_64gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Data Center GPU Xe3P Pro (64GB)".to_string(),
            memory_name: "LPDDR5X/GDDR7 64GiB".to_string(),
            device_id: 0xE3D0,
            core_clock_rate_mhz: 2450,
            memory_clock_rate_mhz: 12000,
            memory_bus_width_bits: 512,
            vram_bytes: 64 * GIB,
            num_slices: 10,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 8,
            num_threads_per_eu: 8,
            simd_width: 32,
            uuid: [0x80, 0x86, 0xE3, 0xD0, 0x00, 0x64, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Iris Xe Graphics (Xe-LP Tiger Lake) - 4 GiB shared LPDDR4X/LPDDR5.
    pub fn intel_iris_xe_4gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Iris(R) Xe Graphics (Xe-LP 4GB)".to_string(),
            memory_name: "LPDDR5 4GiB".to_string(),
            device_id: 0x9A49,
            core_clock_rate_mhz: 1350,
            memory_clock_rate_mhz: 4266,
            memory_bus_width_bits: 128,
            vram_bytes: 4 * GIB,
            num_slices: 1,
            num_subslices_per_slice: 6,
            num_eus_per_subslice: 16,
            num_threads_per_eu: 7,
            simd_width: 16,
            uuid: [0x80, 0x86, 0x9A, 0x49, 0x00, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc A380 (Xe-HPG Alchemist DG2-G11) - 6 GiB GDDR6.
    pub fn intel_arc_a380_6gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) A380 Graphics (Alchemist 6GB)".to_string(),
            memory_name: "GDDR6 6GiB".to_string(),
            device_id: 0x56A5,
            core_clock_rate_mhz: 2000,
            memory_clock_rate_mhz: 15500,
            memory_bus_width_bits: 96,
            vram_bytes: 6 * GIB,
            num_slices: 2,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 16,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0x56, 0xA5, 0x00, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Intel Arc A580 (Xe-HPG Alchemist DG2-G10) - 8 GiB GDDR6.
    pub fn intel_arc_a580_8gib(slot: u8) -> Self {
        Self {
            name: "Intel(R) Arc(TM) A580 Graphics (Alchemist 8GB)".to_string(),
            memory_name: "GDDR6 8GiB".to_string(),
            device_id: 0x56A2,
            core_clock_rate_mhz: 1700,
            memory_clock_rate_mhz: 16000,
            memory_bus_width_bits: 256,
            vram_bytes: 8 * GIB,
            num_slices: 6,
            num_subslices_per_slice: 4,
            num_eus_per_subslice: 16,
            num_threads_per_eu: 8,
            simd_width: 16,
            uuid: [0x80, 0x86, 0x56, 0xA2, 0x00, 0x08, 0, 0, 0, 0, 0, 0, 0, 0, 0, slot],
        }
    }

    /// Converts this descriptor into standard [`ZeDeviceProperties`].
    pub fn to_device_properties(&self) -> ZeDeviceProperties {
        ZeDeviceProperties {
            stype: ZeStructureType::DeviceProperties,
            p_next: std::ptr::null_mut(),
            device_type: ZeDeviceType::Gpu,
            vendor_id: INTEL_PCI_VENDOR_ID,
            device_id: self.device_id,
            flags: 0,
            subdevice_id: 0,
            core_clock_rate: self.core_clock_rate_mhz,
            max_mem_alloc_size: self.vram_bytes,
            max_hardware_contexts: 1024,
            max_command_queue_priority: 1,
            num_threads_per_eu: self.num_threads_per_eu,
            physical_eu_simd_width: self.simd_width,
            num_eus_per_subslice: self.num_eus_per_subslice,
            num_subslices_per_slice: self.num_subslices_per_slice,
            num_slices: self.num_slices,
            timer_resolution: 83, // ~12 MHz Xe GPU timestamp clock
            timestamp_valid_bits: 36,
            kernel_timestamp_valid_bits: 32,
            uuid: ZeDeviceUuid { id: self.uuid },
            name: copy_fixed_name(&self.name),
        }
    }

    /// Converts this descriptor into standard [`ZeDeviceMemoryProperties`].
    pub fn to_memory_properties(&self) -> ZeDeviceMemoryProperties {
        ZeDeviceMemoryProperties {
            stype: ZeStructureType::DeviceMemoryProperties,
            p_next: std::ptr::null(),
            flags: 0,
            max_clock_rate: self.memory_clock_rate_mhz,
            max_bus_width: self.memory_bus_width_bits,
            total_size: self.vram_bytes,
            name: copy_fixed_name(&self.memory_name),
        }
    }
}

/// Commands recorded into a Level Zero command list and submitted to an [`XeBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedCommand {
    LaunchKernel {
        kernel_name: String,
        group_size: [u32; 3],
        group_count: ZeGroupCount,
        simd_size: u32,
        grf_count: u32,
        slm_size: u32,
        payload: Vec<u8>,
        signal_event: Option<EventHandle>,
        wait_events: Vec<EventHandle>,
    },
    MemoryCopy {
        dst: u64,
        src: u64,
        size: u64,
        signal_event: Option<EventHandle>,
        wait_events: Vec<EventHandle>,
    },
    MemoryFill {
        dst: u64,
        pattern: Vec<u8>,
        size: u64,
        signal_event: Option<EventHandle>,
        wait_events: Vec<EventHandle>,
    },
    Barrier {
        signal_event: Option<EventHandle>,
        wait_events: Vec<EventHandle>,
    },
    SignalEvent {
        event: EventHandle,
    },
    WaitOnEvents {
        wait_events: Vec<EventHandle>,
    },
    EventReset {
        event: EventHandle,
    },
}

/// Pluggable hardware or mock backend for the Level Zero runtime.
pub trait XeBackend {
    /// Discovers all available Intel Xe devices.
    fn enumerate_devices(&self) -> Vec<XeDeviceDescriptor>;

    /// Allocates `size` bytes of 64-bit device VRAM aligned to `align` bytes.
    fn alloc_device(&mut self, device_idx: usize, size: u64, align: u64) -> Result<u64, ZeResult>;

    /// Allocates `size` bytes of 64-bit host-accessible memory aligned to `align` bytes.
    fn alloc_host(&mut self, size: u64, align: u64) -> Result<u64, ZeResult>;

    /// Allocates `size` bytes of 64-bit USM shared memory accessible from host and `device_idx`.
    fn alloc_shared(&mut self, device_idx: usize, size: u64, align: u64) -> Result<u64, ZeResult> {
        self.alloc_device(device_idx, size, align)
    }

    /// Queries the memory type, owning device index (if any), and page size for `ptr`.
    fn query_alloc(&self, _ptr: u64) -> Option<(ZeMemoryType, Option<usize>, u64)> {
        None
    }

    /// Returns whether `device_a` can directly access peer VRAM on `device_b`.
    fn can_access_peer(&self, device_a: usize, device_b: usize) -> bool {
        device_a == device_b
    }

    /// Returns `ze_device_p2p_property_flags_t` for `(device_a, device_b)`.
    fn p2p_properties(&self, device_a: usize, device_b: usize) -> u32 {
        if device_a == device_b {
            ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS | ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS
        } else if self.can_access_peer(device_a, device_b) {
            ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS
        } else {
            0
        }
    }

    /// Frees a device or host allocation by its 64-bit address.
    fn free_mem(&mut self, ptr: u64) -> Result<(), ZeResult>;

    /// Submits a batch of recorded commands to `(device_idx, queue_ordinal)`.
    /// Returns a backend submission/fence token.
    fn submit_commands(
        &mut self,
        device_idx: usize,
        queue_ordinal: u32,
        commands: &[RecordedCommand],
    ) -> Result<u64, ZeResult>;

    /// Waits for a backend submission token to complete.
    fn synchronize_submission(&mut self, token: u64, timeout_ns: u64) -> Result<(), ZeResult>;

    /// Waits for all submissions on `(device_idx, queue_ordinal)` to complete.
    fn synchronize_queue(
        &mut self,
        device_idx: usize,
        queue_ordinal: u32,
        timeout_ns: u64,
    ) -> Result<(), ZeResult>;
}

const MAX_SHADOW_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB shadow backing in MockXeBackend

#[derive(Debug, Clone)]
struct MockAllocation {
    device_idx: Option<usize>,
    mem_type: ZeMemoryType,
    size: u64,
    shadow: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
struct MockDeviceHeap {
    total_size: u64,
    used_size: u64,
    next_va: u64,
}

/// Full in-memory mock backend for Xe2 & Xe3P testing (supports multi-GPU, >480 GiB virtual
/// VRAM spans, byte-level shadow copies for small buffers, and execution recording).
#[derive(Debug, Clone)]
pub struct MockXeBackend {
    devices: Vec<XeDeviceDescriptor>,
    heaps: Vec<MockDeviceHeap>,
    host_next_va: u64,
    allocations: BTreeMap<u64, MockAllocation>,
    next_token: u64,
    completed_tokens: Vec<u64>,
    executed: Vec<(usize, u32, RecordedCommand)>,
}

impl Default for MockXeBackend {
    fn default() -> Self {
        Self::with_devices(vec![
            XeDeviceDescriptor::intel_d270_160gib(0),
            XeDeviceDescriptor::intel_d270_480gib(1),
            XeDeviceDescriptor::intel_arc_pro_b70_32gib(2),
            XeDeviceDescriptor::intel_arc_b580_12gib(3),
        ])
    }
}

impl MockXeBackend {
    /// Creates a mock backend with an explicit list of Intel Xe devices.
    pub fn with_devices(devices: Vec<XeDeviceDescriptor>) -> Self {
        let mut heaps = Vec::with_capacity(devices.len());
        for (i, dev) in devices.iter().enumerate() {
            // Place each device's VA aperture at 1 TiB * (i + 1) to exercise full 64-bit addressing.
            let base_va = ((i as u64) + 1) * (1024 * GIB);
            heaps.push(MockDeviceHeap {
                total_size: dev.vram_bytes,
                used_size: 0,
                next_va: base_va,
            });
        }
        Self {
            devices,
            heaps,
            host_next_va: 0x0000_8000_0000_0000,
            allocations: BTreeMap::new(),
            next_token: 1,
            completed_tokens: Vec::new(),
            executed: Vec::new(),
        }
    }

    /// Returns all commands executed by the mock backend as `(device_idx, queue_ordinal, cmd)`.
    pub fn executed_commands(&self) -> &[(usize, u32, RecordedCommand)] {
        &self.executed
    }

    /// Writes bytes into a mock allocation's shadow buffer (for test data verification).
    pub fn write_shadow(&mut self, base: u64, offset: usize, data: &[u8]) -> Result<(), ZeResult> {
        let alloc = self
            .allocations
            .get_mut(&base)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let buf = alloc.shadow.as_mut().ok_or(ZeResult::ErrorUnsupportedSize)?;
        let end = offset.checked_add(data.len()).ok_or(ZeResult::ErrorInvalidSize)?;
        if end > buf.len() {
            return Err(ZeResult::ErrorInvalidSize);
        }
        buf[offset..end].copy_from_slice(data);
        Ok(())
    }

    /// Reads bytes from a mock allocation's shadow buffer (for test data verification).
    pub fn read_shadow(&self, base: u64, offset: usize, len: usize) -> Result<&[u8], ZeResult> {
        let alloc = self
            .allocations
            .get(&base)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let buf = alloc.shadow.as_ref().ok_or(ZeResult::ErrorUnsupportedSize)?;
        let end = offset.checked_add(len).ok_or(ZeResult::ErrorInvalidSize)?;
        if end > buf.len() {
            return Err(ZeResult::ErrorInvalidSize);
        }
        Ok(&buf[offset..end])
    }

    /// Returns currently allocated VRAM bytes for `device_idx`.
    pub fn device_used_bytes(&self, device_idx: usize) -> u64 {
        self.heaps.get(device_idx).map_or(0, |h| h.used_size)
    }

    fn find_alloc_containing(&self, addr: u64, len: u64) -> Option<(u64, u64)> {
        let (&base, alloc) = self.allocations.range(..=addr).next_back()?;
        let rel = addr.checked_sub(base)?;
        let end = rel.checked_add(len)?;
        if end <= alloc.size {
            Some((base, rel))
        } else {
            None
        }
    }
}

fn align_up(val: u64, align: u64) -> Result<u64, ZeResult> {
    let eff = if align == 0 { 4096 } else { align };
    if !eff.is_power_of_two() {
        return Err(ZeResult::ErrorUnsupportedAlignment);
    }
    let mask = eff - 1;
    val.checked_add(mask)
        .map(|v| v & !mask)
        .ok_or(ZeResult::ErrorOutOfDeviceMemory)
}

impl XeBackend for MockXeBackend {
    fn enumerate_devices(&self) -> Vec<XeDeviceDescriptor> {
        self.devices.clone()
    }

    fn alloc_device(&mut self, device_idx: usize, size: u64, align: u64) -> Result<u64, ZeResult> {
        if size == 0 {
            return Err(ZeResult::ErrorInvalidSize);
        }
        let heap = self
            .heaps
            .get_mut(device_idx)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let new_used = heap
            .used_size
            .checked_add(size)
            .ok_or(ZeResult::ErrorOutOfDeviceMemory)?;
        if new_used > heap.total_size {
            return Err(ZeResult::ErrorOutOfDeviceMemory);
        }

        let aligned_va = align_up(heap.next_va, align)?;
        let next_va = aligned_va
            .checked_add(size)
            .ok_or(ZeResult::ErrorOutOfDeviceMemory)?;

        heap.used_size = new_used;
        heap.next_va = next_va;

        let shadow = if size <= MAX_SHADOW_BYTES {
            Some(vec![0u8; size as usize])
        } else {
            None
        };
        self.allocations.insert(
            aligned_va,
            MockAllocation {
                device_idx: Some(device_idx),
                mem_type: ZeMemoryType::Device,
                size,
                shadow,
            },
        );
        Ok(aligned_va)
    }

    fn alloc_host(&mut self, size: u64, align: u64) -> Result<u64, ZeResult> {
        if size == 0 {
            return Err(ZeResult::ErrorInvalidSize);
        }
        let aligned_va = align_up(self.host_next_va, align)?;
        let next_va = aligned_va
            .checked_add(size)
            .ok_or(ZeResult::ErrorOutOfHostMemory)?;
        self.host_next_va = next_va;

        let shadow = if size <= MAX_SHADOW_BYTES {
            Some(vec![0u8; size as usize])
        } else {
            None
        };
        self.allocations.insert(
            aligned_va,
            MockAllocation {
                device_idx: None,
                mem_type: ZeMemoryType::Host,
                size,
                shadow,
            },
        );
        Ok(aligned_va)
    }

    fn alloc_shared(&mut self, device_idx: usize, size: u64, align: u64) -> Result<u64, ZeResult> {
        let ptr = self.alloc_device(device_idx, size, align)?;
        if let Some(a) = self.allocations.get_mut(&ptr) {
            a.mem_type = ZeMemoryType::Shared;
        }
        Ok(ptr)
    }

    fn query_alloc(&self, ptr: u64) -> Option<(ZeMemoryType, Option<usize>, u64)> {
        let (&base, alloc) = self.allocations.range(..=ptr).next_back()?;
        let rel = ptr.checked_sub(base)?;
        if rel < alloc.size {
            let page_size = if alloc.size >= GIB {
                GIB
            } else if alloc.size >= 2 * 1024 * 1024 {
                2 * 1024 * 1024
            } else if alloc.size >= 64 * 1024 {
                64 * 1024
            } else {
                4096
            };
            Some((alloc.mem_type, alloc.device_idx, page_size))
        } else {
            None
        }
    }

    fn can_access_peer(&self, device_a: usize, device_b: usize) -> bool {
        device_a < self.devices.len() && device_b < self.devices.len()
    }

    fn free_mem(&mut self, ptr: u64) -> Result<(), ZeResult> {
        let alloc = self
            .allocations
            .remove(&ptr)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        if let Some(dev_idx) = alloc.device_idx {
            if let Some(heap) = self.heaps.get_mut(dev_idx) {
                heap.used_size = heap.used_size.saturating_sub(alloc.size);
            }
        }
        Ok(())
    }

    fn submit_commands(
        &mut self,
        device_idx: usize,
        queue_ordinal: u32,
        commands: &[RecordedCommand],
    ) -> Result<u64, ZeResult> {
        if device_idx >= self.devices.len() {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        for cmd in commands {
            match cmd {
                RecordedCommand::MemoryCopy { dst, src, size, .. } if *size > 0 => {
                    if let (Some((src_base, src_off)), Some((dst_base, dst_off))) = (
                        self.find_alloc_containing(*src, *size),
                        self.find_alloc_containing(*dst, *size),
                    ) {
                        if let Ok(bytes) =
                            self.read_shadow(src_base, src_off as usize, *size as usize)
                        {
                            let tmp = bytes.to_vec();
                            let _ = self.write_shadow(dst_base, dst_off as usize, &tmp);
                        }
                    }
                }
                RecordedCommand::MemoryFill {
                    dst,
                    pattern,
                    size,
                    ..
                } if *size > 0 && !pattern.is_empty() => {
                    if let Some((dst_base, dst_off)) = self.find_alloc_containing(*dst, *size) {
                        let mut buf = vec![0u8; *size as usize];
                        for (i, b) in buf.iter_mut().enumerate() {
                            *b = pattern[i % pattern.len()];
                        }
                        let _ = self.write_shadow(dst_base, dst_off as usize, &buf);
                    }
                }
                _ => {}
            }
            self.executed.push((device_idx, queue_ordinal, cmd.clone()));
        }

        let token = self.next_token;
        self.next_token += 1;
        self.completed_tokens.push(token);
        Ok(token)
    }

    fn synchronize_submission(&mut self, token: u64, _timeout_ns: u64) -> Result<(), ZeResult> {
        if self.completed_tokens.contains(&token) {
            Ok(())
        } else {
            Err(ZeResult::NotReady)
        }
    }

    fn synchronize_queue(
        &mut self,
        device_idx: usize,
        _queue_ordinal: u32,
        _timeout_ns: u64,
    ) -> Result<(), ZeResult> {
        if device_idx >= self.devices.len() {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        Ok(())
    }
}

struct ContextState {
    _driver: DriverHandle,
}

struct ModuleState {
    _context: ContextHandle,
    _device: DeviceHandle,
    zebin: ZeBinModule,
}

struct KernelState {
    _module: ModuleHandle,
    meta: ZeBinKernel,
    group_size: [u32; 3],
    payload: Vec<u8>,
}

struct CommandQueueState {
    _context: ContextHandle,
    device_idx: usize,
    ordinal: u32,
}

struct CommandListState {
    _context: ContextHandle,
    device_idx: usize,
    closed: bool,
    immediate_ordinal: Option<u32>,
    commands: Vec<RecordedCommand>,
}

struct EventPoolState {
    _context: ContextHandle,
    count: u32,
}

struct EventState {
    _pool: EventPoolHandle,
    _index: u32,
    signaled: bool,
}

struct FenceState {
    _queue: CommandQueueHandle,
    token: Option<u64>,
    signaled: bool,
}

/// Safe Level Zero (`ze_*`) runtime and command scheduler parameterized over an [`XeBackend`].
pub struct LevelZeroRuntime<B: XeBackend = MockXeBackend> {
    backend: B,
    initialized: bool,
    driver_handle: DriverHandle,
    devices: Vec<XeDeviceDescriptor>,
    next_id: u64,
    contexts: BTreeMap<ContextHandle, ContextState>,
    modules: BTreeMap<ModuleHandle, ModuleState>,
    kernels: BTreeMap<KernelHandle, KernelState>,
    queues: BTreeMap<CommandQueueHandle, CommandQueueState>,
    cmd_lists: BTreeMap<CommandListHandle, CommandListState>,
    event_pools: BTreeMap<EventPoolHandle, EventPoolState>,
    events: BTreeMap<EventHandle, EventState>,
    fences: BTreeMap<FenceHandle, FenceState>,
}

impl Default for LevelZeroRuntime<MockXeBackend> {
    fn default() -> Self {
        Self::new(MockXeBackend::default())
    }
}

impl<B: XeBackend> LevelZeroRuntime<B> {
    /// Creates a new uninitialized runtime backed by `backend`.
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            initialized: false,
            driver_handle: DriverHandle(0x1000),
            devices: Vec::new(),
            next_id: 0x2000,
            contexts: BTreeMap::new(),
            modules: BTreeMap::new(),
            kernels: BTreeMap::new(),
            queues: BTreeMap::new(),
            cmd_lists: BTreeMap::new(),
            event_pools: BTreeMap::new(),
            events: BTreeMap::new(),
            fences: BTreeMap::new(),
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn require_init(&self) -> Result<(), ZeResult> {
        if self.initialized {
            Ok(())
        } else {
            Err(ZeResult::ErrorUninitialized)
        }
    }

    fn device_index(&self, dev: DeviceHandle) -> Result<usize, ZeResult> {
        let raw = dev.0.checked_sub(0x1100).ok_or(ZeResult::ErrorInvalidArgument)?;
        let idx = raw as usize;
        if idx < self.devices.len() {
            Ok(idx)
        } else {
            Err(ZeResult::ErrorInvalidArgument)
        }
    }

    /// `zeInit`
    pub fn ze_init(&mut self, _flags: u32) -> Result<(), ZeResult> {
        if !self.initialized {
            self.devices = self.backend.enumerate_devices();
            self.initialized = true;
        }
        Ok(())
    }

    /// `zeDriverGet`
    pub fn ze_driver_get(&self) -> Result<Vec<DriverHandle>, ZeResult> {
        self.require_init()?;
        Ok(vec![self.driver_handle])
    }

    /// `zeDeviceGet`
    pub fn ze_device_get(&self, driver: DriverHandle) -> Result<Vec<DeviceHandle>, ZeResult> {
        self.require_init()?;
        if driver != self.driver_handle {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        Ok((0..self.devices.len())
            .map(|i| DeviceHandle(0x1100 + i as u64))
            .collect())
    }

    /// `zeDeviceGetProperties`
    pub fn ze_device_get_properties(&self, device: DeviceHandle) -> Result<ZeDeviceProperties, ZeResult> {
        self.require_init()?;
        let idx = self.device_index(device)?;
        Ok(self.devices[idx].to_device_properties())
    }

    /// `zeDeviceGetMemoryProperties`
    pub fn ze_device_get_memory_properties(
        &self,
        device: DeviceHandle,
    ) -> Result<Vec<ZeDeviceMemoryProperties>, ZeResult> {
        self.require_init()?;
        let idx = self.device_index(device)?;
        Ok(vec![self.devices[idx].to_memory_properties()])
    }

    /// `zeDeviceGetCommandQueueGroupProperties`
    /// Exposes ordinal 0 = CCS (Compute + Copy + Cooperative) and ordinal 1 = BCS (Copy engines).
    pub fn ze_device_get_command_queue_group_properties(
        &self,
        device: DeviceHandle,
    ) -> Result<Vec<ZeCommandQueueGroupProperties>, ZeResult> {
        self.require_init()?;
        let _idx = self.device_index(device)?;
        Ok(vec![
            ZeCommandQueueGroupProperties {
                stype: ZeStructureType::CommandQueueGroupProperties,
                p_next: std::ptr::null_mut(),
                flags: ZE_COMMAND_QUEUE_GROUP_PROPERTY_FLAG_COMPUTE
                    | ZE_COMMAND_QUEUE_GROUP_PROPERTY_FLAG_COPY
                    | ZE_COMMAND_QUEUE_GROUP_PROPERTY_FLAG_COOPERATIVE_KERNELS,
                max_memory_fill_pattern_size: 4096,
                num_queues: 4, // 4 CCS compute command streamers
            },
            ZeCommandQueueGroupProperties {
                stype: ZeStructureType::CommandQueueGroupProperties,
                p_next: std::ptr::null_mut(),
                flags: ZE_COMMAND_QUEUE_GROUP_PROPERTY_FLAG_COPY,
                max_memory_fill_pattern_size: 4096,
                num_queues: 2, // 2 BCS blitter copy engines
            },
        ])
    }

    /// `zeDeviceCanAccessPeer`
    pub fn ze_device_can_access_peer(
        &self,
        device: DeviceHandle,
        peer_device: DeviceHandle,
    ) -> Result<bool, ZeResult> {
        self.require_init()?;
        let a = self.device_index(device)?;
        let b = self.device_index(peer_device)?;
        Ok(self.backend.can_access_peer(a, b))
    }

    /// `zeDeviceGetP2PProperties`
    pub fn ze_device_get_p2p_properties(
        &self,
        device: DeviceHandle,
        peer_device: DeviceHandle,
    ) -> Result<ZeDeviceP2pProperties, ZeResult> {
        self.require_init()?;
        let a = self.device_index(device)?;
        let b = self.device_index(peer_device)?;
        Ok(ZeDeviceP2pProperties {
            stype: ZeStructureType::DeviceP2pProperties,
            p_next: std::ptr::null_mut(),
            flags: self.backend.p2p_properties(a, b),
        })
    }

    /// `zeContextCreate`
    pub fn ze_context_create(
        &mut self,
        driver: DriverHandle,
        _desc: &ZeContextDesc,
    ) -> Result<ContextHandle, ZeResult> {
        self.require_init()?;
        if driver != self.driver_handle {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let handle = ContextHandle(self.alloc_id());
        self.contexts.insert(handle, ContextState { _driver: driver });
        Ok(handle)
    }

    /// `zeContextDestroy`
    pub fn ze_context_destroy(&mut self, context: ContextHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        self.contexts
            .remove(&context)
            .map(|_| ())
            .ok_or(ZeResult::ErrorInvalidArgument)
    }

    /// `zeMemAllocDevice`
    pub fn ze_mem_alloc_device(
        &mut self,
        context: ContextHandle,
        _desc: &ZeDeviceMemAllocDesc,
        size: u64,
        alignment: u64,
        device: DeviceHandle,
    ) -> Result<u64, ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let dev_idx = self.device_index(device)?;
        self.backend.alloc_device(dev_idx, size, alignment)
    }

    /// `zeMemAllocHost`
    pub fn ze_mem_alloc_host(
        &mut self,
        context: ContextHandle,
        _desc: &ZeHostMemAllocDesc,
        size: u64,
        alignment: u64,
    ) -> Result<u64, ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        self.backend.alloc_host(size, alignment)
    }

    /// `zeMemAllocShared`
    pub fn ze_mem_alloc_shared(
        &mut self,
        context: ContextHandle,
        _device_desc: &ZeDeviceMemAllocDesc,
        _host_desc: &ZeHostMemAllocDesc,
        size: u64,
        alignment: u64,
        device: DeviceHandle,
    ) -> Result<u64, ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let dev_idx = self.device_index(device)?;
        self.backend.alloc_shared(dev_idx, size, alignment)
    }

    /// `zeMemGetAllocProperties`
    pub fn ze_mem_get_alloc_properties(
        &self,
        context: ContextHandle,
        ptr: u64,
    ) -> Result<(ZeMemoryAllocProperties, Option<DeviceHandle>), ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        match self.backend.query_alloc(ptr) {
            Some((mem_type, dev_idx, page_size)) => {
                let dev_handle = dev_idx
                    .filter(|&i| i < self.devices.len())
                    .map(|i| DeviceHandle(0x1100 + i as u64));
                let props = ZeMemoryAllocProperties {
                    stype: ZeStructureType::MemoryAllocationProperties,
                    p_next: std::ptr::null_mut(),
                    mem_type,
                    id: ptr,
                    page_size,
                };
                Ok((props, dev_handle))
            }
            None => Ok((ZeMemoryAllocProperties::default(), None)),
        }
    }

    /// `zeMemFree`
    pub fn ze_mem_free(&mut self, context: ContextHandle, ptr: u64) -> Result<(), ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        self.backend.free_mem(ptr)
    }

    /// `zeModuleCreate` (parses an Intel ZEBin ELF64 native binary).
    pub fn ze_module_create(
        &mut self,
        context: ContextHandle,
        device: DeviceHandle,
        format: ZeModuleFormat,
        binary: &[u8],
    ) -> Result<ModuleHandle, ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let _ = self.device_index(device)?;
        if format != ZeModuleFormat::Native {
            return Err(ZeResult::ErrorUnsupportedEnumeration);
        }
        let zebin = parse_zebin(binary).map_err(|_| ZeResult::ErrorInvalidNativeBinary)?;
        let handle = ModuleHandle(self.alloc_id());
        self.modules.insert(
            handle,
            ModuleState {
                _context: context,
                _device: device,
                zebin,
            },
        );
        Ok(handle)
    }

    /// `zeModuleDestroy`
    pub fn ze_module_destroy(&mut self, module: ModuleHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        self.modules
            .remove(&module)
            .map(|_| ())
            .ok_or(ZeResult::ErrorInvalidArgument)
    }

    /// `zeKernelCreate`
    pub fn ze_kernel_create(
        &mut self,
        module: ModuleHandle,
        kernel_name: &str,
    ) -> Result<KernelHandle, ZeResult> {
        self.require_init()?;
        let m = self
            .modules
            .get(&module)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let meta = m
            .zebin
            .kernel(kernel_name)
            .cloned()
            .ok_or(ZeResult::ErrorInvalidKernelName)?;

        let payload_len = meta
            .payload_arguments
            .iter()
            .map(|a| (a.offset as usize).saturating_add(a.size as usize))
            .max()
            .unwrap_or(0);

        let handle = KernelHandle(self.alloc_id());
        self.kernels.insert(
            handle,
            KernelState {
                _module: module,
                meta,
                group_size: [1, 1, 1],
                payload: vec![0u8; payload_len],
            },
        );
        Ok(handle)
    }

    /// `zeKernelDestroy`
    pub fn ze_kernel_destroy(&mut self, kernel: KernelHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        self.kernels
            .remove(&kernel)
            .map(|_| ())
            .ok_or(ZeResult::ErrorInvalidArgument)
    }

    /// `zeKernelSetGroupSize`
    pub fn ze_kernel_set_group_size(
        &mut self,
        kernel: KernelHandle,
        group_size_x: u32,
        group_size_y: u32,
        group_size_z: u32,
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        if group_size_x == 0 || group_size_y == 0 || group_size_z == 0 {
            return Err(ZeResult::ErrorInvalidGroupSizeDimension);
        }
        let k = self
            .kernels
            .get_mut(&kernel)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        k.group_size = [group_size_x, group_size_y, group_size_z];
        Ok(())
    }

    /// `zeKernelSetArgumentValue`
    pub fn ze_kernel_set_argument_value(
        &mut self,
        kernel: KernelHandle,
        arg_index: u32,
        value: &[u8],
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        let k = self
            .kernels
            .get_mut(&kernel)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let arg = k
            .meta
            .payload_arguments
            .iter()
            .find(|a| a.arg_index == arg_index)
            .ok_or(ZeResult::ErrorInvalidKernelArgumentIndex)?;
        if value.len() != arg.size as usize {
            return Err(ZeResult::ErrorInvalidKernelArgumentSize);
        }
        let start = arg.offset as usize;
        let end = start + value.len();
        if end > k.payload.len() {
            k.payload.resize(end, 0);
        }
        k.payload[start..end].copy_from_slice(value);
        Ok(())
    }

    /// `zeCommandQueueCreate`
    pub fn ze_command_queue_create(
        &mut self,
        context: ContextHandle,
        device: DeviceHandle,
        desc: &ZeCommandQueueDesc,
    ) -> Result<CommandQueueHandle, ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let device_idx = self.device_index(device)?;
        let handle = CommandQueueHandle(self.alloc_id());
        self.queues.insert(
            handle,
            CommandQueueState {
                _context: context,
                device_idx,
                ordinal: desc.ordinal,
            },
        );
        Ok(handle)
    }

    /// `zeCommandQueueDestroy`
    pub fn ze_command_queue_destroy(&mut self, queue: CommandQueueHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        self.queues
            .remove(&queue)
            .map(|_| ())
            .ok_or(ZeResult::ErrorInvalidArgument)
    }

    /// `zeCommandListCreate`
    pub fn ze_command_list_create(
        &mut self,
        context: ContextHandle,
        device: DeviceHandle,
        _desc: &ZeCommandListDesc,
    ) -> Result<CommandListHandle, ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let device_idx = self.device_index(device)?;
        let handle = CommandListHandle(self.alloc_id());
        self.cmd_lists.insert(
            handle,
            CommandListState {
                _context: context,
                device_idx,
                closed: false,
                immediate_ordinal: None,
                commands: Vec::new(),
            },
        );
        Ok(handle)
    }

    /// `zeCommandListCreateImmediate`
    pub fn ze_command_list_create_immediate(
        &mut self,
        context: ContextHandle,
        device: DeviceHandle,
        altdesc: &ZeCommandQueueDesc,
    ) -> Result<CommandListHandle, ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let device_idx = self.device_index(device)?;
        let handle = CommandListHandle(self.alloc_id());
        self.cmd_lists.insert(
            handle,
            CommandListState {
                _context: context,
                device_idx,
                closed: false,
                immediate_ordinal: Some(altdesc.ordinal),
                commands: Vec::new(),
            },
        );
        Ok(handle)
    }

    fn apply_event_effects(&mut self, batch: &[RecordedCommand]) {
        for cmd in batch {
            match cmd {
                RecordedCommand::LaunchKernel { signal_event, .. }
                | RecordedCommand::MemoryCopy { signal_event, .. }
                | RecordedCommand::MemoryFill { signal_event, .. }
                | RecordedCommand::Barrier { signal_event, .. } => {
                    if let Some(ev) = signal_event {
                        if let Some(state) = self.events.get_mut(ev) {
                            state.signaled = true;
                        }
                    }
                }
                RecordedCommand::SignalEvent { event } => {
                    if let Some(state) = self.events.get_mut(event) {
                        state.signaled = true;
                    }
                }
                RecordedCommand::EventReset { event } => {
                    if let Some(state) = self.events.get_mut(event) {
                        state.signaled = false;
                    }
                }
                RecordedCommand::WaitOnEvents { .. } => {}
            }
        }
    }

    fn record_or_execute_immediate(
        &mut self,
        list: CommandListHandle,
        cmd: RecordedCommand,
    ) -> Result<(), ZeResult> {
        let (device_idx, immediate_ordinal, closed) = {
            let cl = self
                .cmd_lists
                .get(&list)
                .ok_or(ZeResult::ErrorInvalidArgument)?;
            (cl.device_idx, cl.immediate_ordinal, cl.closed)
        };
        if let Some(ordinal) = immediate_ordinal {
            let batch = [cmd];
            self.backend.submit_commands(device_idx, ordinal, &batch)?;
            self.apply_event_effects(&batch);
            Ok(())
        } else {
            if closed {
                return Err(ZeResult::ErrorInvalidCommandListType);
            }
            let cl = self
                .cmd_lists
                .get_mut(&list)
                .ok_or(ZeResult::ErrorInvalidArgument)?;
            cl.commands.push(cmd);
            Ok(())
        }
    }

    /// `zeCommandListDestroy`
    pub fn ze_command_list_destroy(&mut self, list: CommandListHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        self.cmd_lists
            .remove(&list)
            .map(|_| ())
            .ok_or(ZeResult::ErrorInvalidArgument)
    }

    /// `zeCommandListAppendLaunchKernel`
    pub fn ze_command_list_append_launch_kernel(
        &mut self,
        list: CommandListHandle,
        kernel: KernelHandle,
        group_count: ZeGroupCount,
        signal_event: Option<EventHandle>,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        if group_count.group_count_x == 0
            || group_count.group_count_y == 0
            || group_count.group_count_z == 0
        {
            return Err(ZeResult::ErrorInvalidGroupSizeDimension);
        }
        let k = self
            .kernels
            .get(&kernel)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let cmd = RecordedCommand::LaunchKernel {
            kernel_name: k.meta.name.clone(),
            group_size: k.group_size,
            group_count,
            simd_size: k.meta.execution_env.simd_size,
            grf_count: k.meta.execution_env.grf_count,
            slm_size: k.meta.execution_env.slm_size,
            payload: k.payload.clone(),
            signal_event,
            wait_events: wait_events.to_vec(),
        };
        self.record_or_execute_immediate(list, cmd)
    }

    /// `zeCommandListAppendMemoryCopy`
    pub fn ze_command_list_append_memory_copy(
        &mut self,
        list: CommandListHandle,
        dst: u64,
        src: u64,
        size: u64,
        signal_event: Option<EventHandle>,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        let cmd = RecordedCommand::MemoryCopy {
            dst,
            src,
            size,
            signal_event,
            wait_events: wait_events.to_vec(),
        };
        self.record_or_execute_immediate(list, cmd)
    }

    /// `zeCommandListAppendMemoryFill`
    pub fn ze_command_list_append_memory_fill(
        &mut self,
        list: CommandListHandle,
        dst: u64,
        pattern: &[u8],
        size: u64,
        signal_event: Option<EventHandle>,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        if pattern.is_empty() || !pattern.len().is_power_of_two() || pattern.len() > 4096 {
            return Err(ZeResult::ErrorInvalidSize);
        }
        if size % (pattern.len() as u64) != 0 {
            return Err(ZeResult::ErrorInvalidSize);
        }
        let cmd = RecordedCommand::MemoryFill {
            dst,
            pattern: pattern.to_vec(),
            size,
            signal_event,
            wait_events: wait_events.to_vec(),
        };
        self.record_or_execute_immediate(list, cmd)
    }

    /// `zeCommandListAppendBarrier`
    pub fn ze_command_list_append_barrier(
        &mut self,
        list: CommandListHandle,
        signal_event: Option<EventHandle>,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        let cmd = RecordedCommand::Barrier {
            signal_event,
            wait_events: wait_events.to_vec(),
        };
        self.record_or_execute_immediate(list, cmd)
    }

    /// `zeCommandListAppendSignalEvent`
    pub fn ze_command_list_append_signal_event(
        &mut self,
        list: CommandListHandle,
        event: EventHandle,
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        if !self.events.contains_key(&event) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        self.record_or_execute_immediate(list, RecordedCommand::SignalEvent { event })
    }

    /// `zeCommandListAppendWaitOnEvents`
    pub fn ze_command_list_append_wait_on_events(
        &mut self,
        list: CommandListHandle,
        wait_events: &[EventHandle],
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        if wait_events.is_empty() {
            return Err(ZeResult::ErrorInvalidSize);
        }
        for ev in wait_events {
            if !self.events.contains_key(ev) {
                return Err(ZeResult::ErrorInvalidArgument);
            }
        }
        self.record_or_execute_immediate(
            list,
            RecordedCommand::WaitOnEvents {
                wait_events: wait_events.to_vec(),
            },
        )
    }

    /// `zeCommandListAppendEventReset`
    pub fn ze_command_list_append_event_reset(
        &mut self,
        list: CommandListHandle,
        event: EventHandle,
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        if !self.events.contains_key(&event) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        self.record_or_execute_immediate(list, RecordedCommand::EventReset { event })
    }

    /// `zeCommandListClose`
    pub fn ze_command_list_close(&mut self, list: CommandListHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        let cl = self
            .cmd_lists
            .get_mut(&list)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        if cl.immediate_ordinal.is_some() {
            return Err(ZeResult::ErrorInvalidCommandListType);
        }
        cl.closed = true;
        Ok(())
    }

    /// `zeCommandListReset`
    pub fn ze_command_list_reset(&mut self, list: CommandListHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        let cl = self
            .cmd_lists
            .get_mut(&list)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        if cl.immediate_ordinal.is_some() {
            return Err(ZeResult::ErrorInvalidCommandListType);
        }
        cl.closed = false;
        cl.commands.clear();
        Ok(())
    }

    /// `zeCommandQueueExecuteCommandLists`
    pub fn ze_command_queue_execute_command_lists(
        &mut self,
        queue: CommandQueueHandle,
        lists: &[CommandListHandle],
        fence: Option<FenceHandle>,
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        if lists.is_empty() {
            return Err(ZeResult::ErrorInvalidSize);
        }
        let (device_idx, ordinal) = {
            let q = self
                .queues
                .get(&queue)
                .ok_or(ZeResult::ErrorInvalidArgument)?;
            (q.device_idx, q.ordinal)
        };

        let mut batch = Vec::new();
        for &lh in lists {
            let cl = self
                .cmd_lists
                .get(&lh)
                .ok_or(ZeResult::ErrorInvalidArgument)?;
            if cl.immediate_ordinal.is_some() || !cl.closed || cl.device_idx != device_idx {
                return Err(ZeResult::ErrorInvalidCommandListType);
            }
            batch.extend(cl.commands.iter().cloned());
        }

        let token = self.backend.submit_commands(device_idx, ordinal, &batch)?;
        self.apply_event_effects(&batch);

        if let Some(fh) = fence {
            let f = self
                .fences
                .get_mut(&fh)
                .ok_or(ZeResult::ErrorInvalidSynchronizationObject)?;
            f.token = Some(token);
            f.signaled = true;
        }
        Ok(())
    }

    /// `zeCommandQueueSynchronize`
    pub fn ze_command_queue_synchronize(
        &mut self,
        queue: CommandQueueHandle,
        timeout_ns: u64,
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        let (device_idx, ordinal) = {
            let q = self
                .queues
                .get(&queue)
                .ok_or(ZeResult::ErrorInvalidArgument)?;
            (q.device_idx, q.ordinal)
        };
        self.backend
            .synchronize_queue(device_idx, ordinal, timeout_ns)
    }

    /// `zeEventPoolCreate`
    pub fn ze_event_pool_create(
        &mut self,
        context: ContextHandle,
        desc: &ZeEventPoolDesc,
    ) -> Result<EventPoolHandle, ZeResult> {
        self.require_init()?;
        if !self.contexts.contains_key(&context) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        if desc.count == 0 {
            return Err(ZeResult::ErrorInvalidSize);
        }
        let handle = EventPoolHandle(self.alloc_id());
        self.event_pools.insert(
            handle,
            EventPoolState {
                _context: context,
                count: desc.count,
            },
        );
        Ok(handle)
    }

    /// `zeEventPoolDestroy`
    pub fn ze_event_pool_destroy(&mut self, pool: EventPoolHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        self.event_pools
            .remove(&pool)
            .map(|_| ())
            .ok_or(ZeResult::ErrorInvalidArgument)
    }

    /// `zeEventCreate`
    pub fn ze_event_create(
        &mut self,
        pool: EventPoolHandle,
        desc: &ZeEventDesc,
    ) -> Result<EventHandle, ZeResult> {
        self.require_init()?;
        let p = self
            .event_pools
            .get(&pool)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        if desc.index >= p.count {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let handle = EventHandle(self.alloc_id());
        self.events.insert(
            handle,
            EventState {
                _pool: pool,
                _index: desc.index,
                signaled: false,
            },
        );
        Ok(handle)
    }

    /// `zeEventDestroy`
    pub fn ze_event_destroy(&mut self, event: EventHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        self.events
            .remove(&event)
            .map(|_| ())
            .ok_or(ZeResult::ErrorInvalidArgument)
    }

    /// `zeEventHostSignal`
    pub fn ze_event_host_signal(&mut self, event: EventHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        let ev = self
            .events
            .get_mut(&event)
            .ok_or(ZeResult::ErrorInvalidSynchronizationObject)?;
        ev.signaled = true;
        Ok(())
    }

    /// `zeEventQueryStatus`
    pub fn ze_event_query_status(&self, event: EventHandle) -> Result<ZeResult, ZeResult> {
        self.require_init()?;
        let ev = self
            .events
            .get(&event)
            .ok_or(ZeResult::ErrorInvalidSynchronizationObject)?;
        Ok(if ev.signaled {
            ZeResult::Success
        } else {
            ZeResult::NotReady
        })
    }

    /// `zeEventHostSynchronize`
    pub fn ze_event_host_synchronize(
        &self,
        event: EventHandle,
        _timeout_ns: u64,
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        let ev = self
            .events
            .get(&event)
            .ok_or(ZeResult::ErrorInvalidSynchronizationObject)?;
        if ev.signaled {
            Ok(())
        } else {
            Err(ZeResult::NotReady)
        }
    }

    /// `zeEventHostReset`
    pub fn ze_event_host_reset(&mut self, event: EventHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        let ev = self
            .events
            .get_mut(&event)
            .ok_or(ZeResult::ErrorInvalidSynchronizationObject)?;
        ev.signaled = false;
        Ok(())
    }

    /// `zeFenceCreate`
    pub fn ze_fence_create(
        &mut self,
        queue: CommandQueueHandle,
        _desc: &ZeFenceDesc,
    ) -> Result<FenceHandle, ZeResult> {
        self.require_init()?;
        if !self.queues.contains_key(&queue) {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let handle = FenceHandle(self.alloc_id());
        self.fences.insert(
            handle,
            FenceState {
                _queue: queue,
                token: None,
                signaled: false,
            },
        );
        Ok(handle)
    }

    /// `zeFenceDestroy`
    pub fn ze_fence_destroy(&mut self, fence: FenceHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        self.fences
            .remove(&fence)
            .map(|_| ())
            .ok_or(ZeResult::ErrorInvalidSynchronizationObject)
    }

    /// `zeFenceHostSynchronize`
    pub fn ze_fence_host_synchronize(
        &mut self,
        fence: FenceHandle,
        timeout_ns: u64,
    ) -> Result<(), ZeResult> {
        self.require_init()?;
        let token = {
            let f = self
                .fences
                .get(&fence)
                .ok_or(ZeResult::ErrorInvalidSynchronizationObject)?;
            if !f.signaled {
                return Err(ZeResult::NotReady);
            }
            f.token
        };
        if let Some(t) = token {
            self.backend.synchronize_submission(t, timeout_ns)
        } else {
            Ok(())
        }
    }

    /// `zeFenceQueryStatus`
    pub fn ze_fence_query_status(&self, fence: FenceHandle) -> Result<ZeResult, ZeResult> {
        self.require_init()?;
        let f = self
            .fences
            .get(&fence)
            .ok_or(ZeResult::ErrorInvalidSynchronizationObject)?;
        Ok(if f.signaled {
            ZeResult::Success
        } else {
            ZeResult::NotReady
        })
    }

    /// `zeFenceReset`
    pub fn ze_fence_reset(&mut self, fence: FenceHandle) -> Result<(), ZeResult> {
        self.require_init()?;
        let f = self
            .fences
            .get_mut(&fence)
            .ok_or(ZeResult::ErrorInvalidSynchronizationObject)?;
        f.token = None;
        f.signaled = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, size_of};

    use super::*;
    use crate::zebin::ZeBinBuilder;

    fn sample_zebin_image() -> Vec<u8> {
        let ze_info = r#"
kernels:
  - name: matmul_xe3p
    execution_env:
      grf_count: 256
      simd_size: 32
      slm_size: 32768
      private_size: 512
      has_barriers: true
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 1
        offset: 8
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 2
        offset: 16
        size: 4
        addrmode: stateless
"#;
        ZeBinBuilder::new()
            .add_kernel("matmul_xe3p", vec![0x90; 128])
            .ze_info(ze_info)
            .build()
    }

    #[test]
    fn abi_struct_sizes_and_alignment() {
        assert_eq!(size_of::<ZeResult>(), 4);
        assert_eq!(size_of::<ZeStructureType>(), 4);
        assert_eq!(size_of::<ZeDeviceType>(), 4);
        assert_eq!(size_of::<ZeGroupCount>(), 12);
        assert_eq!(size_of::<ZeDeviceUuid>(), 16);
        assert_eq!(size_of::<ZeContextDesc>(), 24);
        assert_eq!(size_of::<ZeCommandQueueDesc>(), 40);
        assert_eq!(size_of::<ZeCommandListDesc>(), 24);
        assert_eq!(size_of::<ZeDeviceMemAllocDesc>(), 24);
        assert_eq!(size_of::<ZeHostMemAllocDesc>(), 24);
        assert_eq!(size_of::<ZeEventPoolDesc>(), 24);
        assert_eq!(size_of::<ZeEventDesc>(), 32);
        assert_eq!(size_of::<ZeFenceDesc>(), 24);
        assert_eq!(size_of::<ZeModuleDesc>(), 56);
        assert_eq!(size_of::<ZeKernelDesc>(), 32);
        // ZeDeviceProperties: 8-byte aligned, includes 256-byte name + 16-byte UUID
        assert_eq!(align_of::<ZeDeviceProperties>(), 8);
        assert_eq!(size_of::<ZeDeviceProperties>(), 368);
        // ZeDeviceMemoryProperties: 8-byte aligned, includes 256-byte name
        assert_eq!(align_of::<ZeDeviceMemoryProperties>(), 8);
        assert_eq!(size_of::<ZeDeviceMemoryProperties>(), 296);
    }

    #[test]
    fn init_driver_device_discovery_d270_b70_b580() {
        let mut rt = LevelZeroRuntime::default();
        assert_eq!(rt.ze_driver_get(), Err(ZeResult::ErrorUninitialized));

        rt.ze_init(0).unwrap();
        let drivers = rt.ze_driver_get().unwrap();
        assert_eq!(drivers.len(), 1);

        let devices = rt.ze_device_get(drivers[0]).unwrap();
        assert_eq!(devices.len(), 4);

        let p0 = rt.ze_device_get_properties(devices[0]).unwrap();
        let m0 = rt.ze_device_get_memory_properties(devices[0]).unwrap();
        assert_eq!(p0.vendor_id, INTEL_PCI_VENDOR_ID);
        assert!(p0.name_str().contains("D270"));
        assert_eq!(p0.max_mem_alloc_size, 160 * GIB);
        assert_eq!(m0[0].total_size, 160 * GIB);

        let p1 = rt.ze_device_get_properties(devices[1]).unwrap();
        let m1 = rt.ze_device_get_memory_properties(devices[1]).unwrap();
        assert!(p1.name_str().contains("D270"));
        assert_eq!(p1.max_mem_alloc_size, 480 * GIB);
        assert_eq!(m1[0].total_size, 480 * GIB);

        let p2 = rt.ze_device_get_properties(devices[2]).unwrap();
        assert!(p2.name_str().contains("B70"));
        assert_eq!(p2.max_mem_alloc_size, 32 * GIB);

        let p3 = rt.ze_device_get_properties(devices[3]).unwrap();
        assert!(p3.name_str().contains("B580"));
        assert_eq!(p3.max_mem_alloc_size, 12 * GIB);
    }

    #[test]
    fn huge_vram_allocations_d270_160gib_and_480gib() {
        let mut rt = LevelZeroRuntime::default();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let desc = ZeDeviceMemAllocDesc::default();

        // D270 160 GiB: allocate >4 GiB (32 GiB) and >100 GiB (120 GiB) = 152 GiB
        let a_32g = rt.ze_mem_alloc_device(ctx, &desc, 32 * GIB, 65536, devs[0]).unwrap();
        let a_120g = rt.ze_mem_alloc_device(ctx, &desc, 120 * GIB, 65536, devs[0]).unwrap();
        assert!(a_32g > u32::MAX as u64);
        assert_eq!(a_120g % 65536, 0);
        assert_eq!(rt.backend().device_used_bytes(0), 152 * GIB);
        // Exceeding 160 GiB must return OutOfDeviceMemory
        assert_eq!(
            rt.ze_mem_alloc_device(ctx, &desc, 16 * GIB, 4096, devs[0]),
            Err(ZeResult::ErrorOutOfDeviceMemory)
        );
        rt.ze_mem_free(ctx, a_120g).unwrap();
        assert_eq!(rt.backend().device_used_bytes(0), 32 * GIB);

        // D270 480 GiB: allocate 200 GiB + 250 GiB = 450 GiB
        let b_200g = rt.ze_mem_alloc_device(ctx, &desc, 200 * GIB, 4096, devs[1]).unwrap();
        let b_250g = rt.ze_mem_alloc_device(ctx, &desc, 250 * GIB, 4096, devs[1]).unwrap();
        assert_ne!(b_200g, b_250g);
        assert_eq!(rt.backend().device_used_bytes(1), 450 * GIB);
        assert_eq!(
            rt.ze_mem_alloc_device(ctx, &desc, 31 * GIB, 4096, devs[1]),
            Err(ZeResult::ErrorOutOfDeviceMemory)
        );
        rt.ze_mem_free(ctx, b_200g).unwrap();
        rt.ze_mem_free(ctx, b_250g).unwrap();
        assert_eq!(rt.backend().device_used_bytes(1), 0);
    }

    #[test]
    fn arc_b70_and_b580_vram_limits() {
        let mut rt = LevelZeroRuntime::default();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let desc = ZeDeviceMemAllocDesc::default();

        // Arc Pro B70 (32 GiB): 28 GiB succeeds, +8 GiB fails
        let b70_ptr = rt.ze_mem_alloc_device(ctx, &desc, 28 * GIB, 4096, devs[2]).unwrap();
        assert_eq!(
            rt.ze_mem_alloc_device(ctx, &desc, 8 * GIB, 4096, devs[2]),
            Err(ZeResult::ErrorOutOfDeviceMemory)
        );
        rt.ze_mem_free(ctx, b70_ptr).unwrap();

        // Arc B580 (12 GiB): 10 GiB succeeds, 16 GiB fails
        let b580_ptr = rt.ze_mem_alloc_device(ctx, &desc, 10 * GIB, 4096, devs[3]).unwrap();
        assert_eq!(
            rt.ze_mem_alloc_device(ctx, &desc, 4 * GIB, 4096, devs[3]),
            Err(ZeResult::ErrorOutOfDeviceMemory)
        );
        rt.ze_mem_free(ctx, b580_ptr).unwrap();
    }

    #[test]
    fn end_to_end_zebin_kernel_launch_and_fence_sync() {
        let mut rt = LevelZeroRuntime::default();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let d270 = rt.ze_device_get(drv).unwrap()[1]; // D270 480 GiB
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();

        let buf_a = rt
            .ze_mem_alloc_device(ctx, &ZeDeviceMemAllocDesc::default(), 64 * GIB, 4096, d270)
            .unwrap();
        let buf_b = rt
            .ze_mem_alloc_device(ctx, &ZeDeviceMemAllocDesc::default(), 128 * GIB, 4096, d270)
            .unwrap();
        let k_dim: u32 = 8192;

        let zebin = sample_zebin_image();
        let module = rt
            .ze_module_create(ctx, d270, ZeModuleFormat::Native, &zebin)
            .unwrap();
        let kernel = rt.ze_kernel_create(module, "matmul_xe3p").unwrap();
        rt.ze_kernel_set_group_size(kernel, 32, 8, 1).unwrap();
        rt.ze_kernel_set_argument_value(kernel, 0, &buf_a.to_le_bytes())
            .unwrap();
        rt.ze_kernel_set_argument_value(kernel, 1, &buf_b.to_le_bytes())
            .unwrap();
        rt.ze_kernel_set_argument_value(kernel, 2, &k_dim.to_le_bytes())
            .unwrap();

        let queue = rt
            .ze_command_queue_create(ctx, d270, &ZeCommandQueueDesc::default())
            .unwrap();
        let list = rt
            .ze_command_list_create(ctx, d270, &ZeCommandListDesc::default())
            .unwrap();
        let fence = rt.ze_fence_create(queue, &ZeFenceDesc::default()).unwrap();
        assert_eq!(rt.ze_fence_query_status(fence).unwrap(), ZeResult::NotReady);

        let groups = ZeGroupCount {
            group_count_x: 128,
            group_count_y: 64,
            group_count_z: 1,
        };
        rt.ze_command_list_append_launch_kernel(list, kernel, groups, None, &[])
            .unwrap();
        rt.ze_command_list_append_barrier(list, None, &[]).unwrap();
        rt.ze_command_list_close(list).unwrap();

        rt.ze_command_queue_execute_command_lists(queue, &[list], Some(fence))
            .unwrap();
        assert_eq!(rt.ze_fence_query_status(fence).unwrap(), ZeResult::Success);
        rt.ze_fence_host_synchronize(fence, u64::MAX).unwrap();

        let executed = rt.backend().executed_commands();
        assert_eq!(executed.len(), 2);
        match &executed[0].2 {
            RecordedCommand::LaunchKernel {
                kernel_name,
                group_size,
                group_count,
                simd_size,
                grf_count,
                payload,
                ..
            } => {
                assert_eq!(kernel_name, "matmul_xe3p");
                assert_eq!(*group_size, [32, 8, 1]);
                assert_eq!(*group_count, groups);
                assert_eq!(*simd_size, 32);
                assert_eq!(*grf_count, 256);
                assert_eq!(u64::from_le_bytes(payload[0..8].try_into().unwrap()), buf_a);
                assert_eq!(u64::from_le_bytes(payload[8..16].try_into().unwrap()), buf_b);
                assert_eq!(u32::from_le_bytes(payload[16..20].try_into().unwrap()), k_dim);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn memory_copy_and_barrier_execution() {
        let mut rt = LevelZeroRuntime::default();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let dev = rt.ze_device_get(drv).unwrap()[2]; // Arc Pro B70
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();

        let host_src = rt
            .ze_mem_alloc_host(ctx, &ZeHostMemAllocDesc::default(), 4096, 64)
            .unwrap();
        let dev_dst = rt
            .ze_mem_alloc_device(ctx, &ZeDeviceMemAllocDesc::default(), 4096, 64, dev)
            .unwrap();

        let pattern = [0xDE, 0xAD, 0xBE, 0xEF, 0x11, 0x22, 0x33, 0x44];
        rt.backend_mut().write_shadow(host_src, 0, &pattern).unwrap();

        let queue = rt
            .ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default())
            .unwrap();
        let list = rt
            .ze_command_list_create(ctx, dev, &ZeCommandListDesc::default())
            .unwrap();

        rt.ze_command_list_append_memory_copy(list, dev_dst, host_src, pattern.len() as u64, None, &[])
            .unwrap();
        rt.ze_command_list_append_barrier(list, None, &[]).unwrap();
        rt.ze_command_list_close(list).unwrap();

        rt.ze_command_queue_execute_command_lists(queue, &[list], None)
            .unwrap();
        rt.ze_command_queue_synchronize(queue, u64::MAX).unwrap();

        let copied = rt.backend().read_shadow(dev_dst, 0, pattern.len()).unwrap();
        assert_eq!(copied, &pattern);
    }

    #[test]
    fn event_pool_and_event_lifecycle() {
        let mut rt = LevelZeroRuntime::default();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let dev = rt.ze_device_get(drv).unwrap()[0];
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();

        let pool = rt
            .ze_event_pool_create(ctx, &ZeEventPoolDesc { count: 4, ..Default::default() })
            .unwrap();
        let ev = rt
            .ze_event_create(pool, &ZeEventDesc { index: 2, ..Default::default() })
            .unwrap();
        assert_eq!(rt.ze_event_query_status(ev).unwrap(), ZeResult::NotReady);
        assert_eq!(rt.ze_event_host_synchronize(ev, 0), Err(ZeResult::NotReady));

        // Signal via command list barrier execution
        let queue = rt
            .ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default())
            .unwrap();
        let list = rt
            .ze_command_list_create(ctx, dev, &ZeCommandListDesc::default())
            .unwrap();
        rt.ze_command_list_append_barrier(list, Some(ev), &[])
            .unwrap();
        rt.ze_command_list_close(list).unwrap();
        rt.ze_command_queue_execute_command_lists(queue, &[list], None)
            .unwrap();

        assert_eq!(rt.ze_event_query_status(ev).unwrap(), ZeResult::Success);
        rt.ze_event_host_synchronize(ev, u64::MAX).unwrap();

        rt.ze_event_host_reset(ev).unwrap();
        assert_eq!(rt.ze_event_query_status(ev).unwrap(), ZeResult::NotReady);
        rt.ze_event_host_signal(ev).unwrap();
        assert_eq!(rt.ze_event_query_status(ev).unwrap(), ZeResult::Success);
    }

    #[test]
    fn kernel_argument_and_submission_validation_errors() {
        let mut rt = LevelZeroRuntime::default();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let dev = rt.ze_device_get(drv).unwrap()[0];
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();

        // Invalid ZEBin binary rejected
        assert_eq!(
            rt.ze_module_create(ctx, dev, ZeModuleFormat::Native, b"not-elf"),
            Err(ZeResult::ErrorInvalidNativeBinary)
        );

        let module = rt
            .ze_module_create(ctx, dev, ZeModuleFormat::Native, &sample_zebin_image())
            .unwrap();
        assert_eq!(
            rt.ze_kernel_create(module, "missing_kernel"),
            Err(ZeResult::ErrorInvalidKernelName)
        );

        let kernel = rt.ze_kernel_create(module, "matmul_xe3p").unwrap();
        assert_eq!(
            rt.ze_kernel_set_argument_value(kernel, 99, &0u64.to_le_bytes()),
            Err(ZeResult::ErrorInvalidKernelArgumentIndex)
        );
        assert_eq!(
            rt.ze_kernel_set_argument_value(kernel, 0, &0u32.to_le_bytes()),
            Err(ZeResult::ErrorInvalidKernelArgumentSize)
        );

        // Unclosed command list cannot be submitted
        let queue = rt
            .ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default())
            .unwrap();
        let list = rt
            .ze_command_list_create(ctx, dev, &ZeCommandListDesc::default())
            .unwrap();
        assert_eq!(
            rt.ze_command_queue_execute_command_lists(queue, &[list], None),
            Err(ZeResult::ErrorInvalidCommandListType)
        );
    }

    #[test]
    fn multi_gpu_isolated_queues_d270_and_b70() {
        let mut rt = LevelZeroRuntime::default();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        let d270_480 = devs[1];
        let b70_32 = devs[2];
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();

        let q_d270 = rt
            .ze_command_queue_create(ctx, d270_480, &ZeCommandQueueDesc::default())
            .unwrap();
        let q_b70 = rt
            .ze_command_queue_create(ctx, b70_32, &ZeCommandQueueDesc::default())
            .unwrap();

        let l_d270 = rt
            .ze_command_list_create(ctx, d270_480, &ZeCommandListDesc::default())
            .unwrap();
        let l_b70 = rt
            .ze_command_list_create(ctx, b70_32, &ZeCommandListDesc::default())
            .unwrap();

        rt.ze_command_list_append_barrier(l_d270, None, &[]).unwrap();
        rt.ze_command_list_close(l_d270).unwrap();

        rt.ze_command_list_append_barrier(l_b70, None, &[]).unwrap();
        rt.ze_command_list_close(l_b70).unwrap();

        // Cross-device submission must fail
        assert_eq!(
            rt.ze_command_queue_execute_command_lists(q_d270, &[l_b70], None),
            Err(ZeResult::ErrorInvalidCommandListType)
        );

        rt.ze_command_queue_execute_command_lists(q_d270, &[l_d270], None)
            .unwrap();
        rt.ze_command_queue_execute_command_lists(q_b70, &[l_b70], None)
            .unwrap();

        let exec = rt.backend().executed_commands();
        assert_eq!(exec.len(), 2);
        assert_eq!(exec[0].0, 1); // D270 480 GiB
        assert_eq!(exec[1].0, 2); // Arc Pro B70 32 GiB
    }

    #[test]
    fn p2p_properties_and_high_end_xe_descriptors_validate() {
        assert_eq!(size_of::<ZeDeviceP2pProperties>(), 24);
        assert_eq!(align_of::<ZeDeviceP2pProperties>(), 8);

        let descs = [
            (XeDeviceDescriptor::intel_max_1550_128gib(0), 0x0BD5, 128 * GIB, 32, 4096),
            (XeDeviceDescriptor::intel_max_1100_48gib(1), 0x0BD6, 48 * GIB, 32, 3072),
            (XeDeviceDescriptor::intel_flex_170_16gib(2), 0x56C0, 16 * GIB, 16, 256),
            (XeDeviceDescriptor::intel_flex_140_12gib(3), 0x56C1, 12 * GIB, 16, 192),
            (XeDeviceDescriptor::intel_arc_a770_16gib(4), 0x56A0, 16 * GIB, 16, 256),
            (XeDeviceDescriptor::intel_arc_a750_8gib(5), 0x56A1, 8 * GIB, 16, 256),
            (XeDeviceDescriptor::intel_arc_pro_a60_6gib(6), 0x56B1, 6 * GIB, 16, 192),
            (XeDeviceDescriptor::intel_xe3_celestial_24gib(7), 0xE310, 24 * GIB, 32, 384),
            (XeDeviceDescriptor::intel_xe3p_server_288gib(8), 0xE3C0, 288 * GIB, 32, 6144),
            (XeDeviceDescriptor::intel_xe3p_pro_64gib(9), 0xE3D0, 64 * GIB, 32, 512),
        ];
        for (d, id, vram, simd, bus) in &descs {
            let dp = d.to_device_properties();
            let mp = d.to_memory_properties();
            assert_eq!(dp.device_id, *id);
            assert_eq!(dp.max_mem_alloc_size, *vram);
            assert_eq!(dp.physical_eu_simd_width, *simd);
            assert_eq!(mp.total_size, *vram);
            assert_eq!(mp.max_bus_width, *bus);
        }

        let mut rt = LevelZeroRuntime::default();
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        let p_same = rt.ze_device_get_p2p_properties(devs[0], devs[0]).unwrap();
        assert_ne!(p_same.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS, 0);
        assert_ne!(p_same.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS, 0);
        let p_peer = rt.ze_device_get_p2p_properties(devs[0], devs[1]).unwrap();
        assert_ne!(p_peer.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS, 0);
    }
}
