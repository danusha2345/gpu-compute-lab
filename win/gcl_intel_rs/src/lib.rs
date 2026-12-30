//! Standalone Intel Xe2 (Battlemage B580/B60/B70) and Xe3P (Crescent Island D270 160–480 GiB)
//! user-mode compute stack in pure Rust (`std`/`core`, zero external dependencies).
//!
//! Modules:
//! - [`zebin`]: Intel ZEBin ELF64 parser, `.ze_info` kernel metadata parser, and relocation patcher.
//! - [`level_zero`]: Level Zero (`ze_*`) ABI types, pluggable [`level_zero::XeBackend`] trait,
//!   [`level_zero::MockXeBackend`], and safe runtime/scheduler supporting multi-GPU & >480 GiB VRAM.
//! - [`ffi`]: C ABI Level Zero entry points (`zeInit`, `zeDriverGet`, `zeDeviceGet`, etc.).

pub mod compute_algos;
pub mod ffi;
pub mod level_zero;
pub mod prof;
pub mod virtual_xe;
pub mod zebin;

pub use prof::{
    ProfCounters, ProfSnapshot, global_prof, is_prof_enabled_value, prof_enabled, prof_snapshot,
};

pub use level_zero::{
    CommandListHandle, CommandQueueHandle, ContextHandle, DeviceHandle, DriverHandle, EventHandle,
    EventPoolHandle, FenceHandle, KernelHandle, LevelZeroRuntime, MockXeBackend, ModuleHandle,
    RecordedCommand, XeBackend, XeDeviceDescriptor, ZeCommandListDesc, ZeCommandQueueDesc,
    ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS, ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS,
    ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK, ZeCommandQueueGroupProperties, ZeContextDesc,
    ZeDeviceMemAllocDesc, ZeDeviceMemoryProperties, ZeDeviceP2pProperties, ZeDeviceProperties,
    ZeDeviceType, ZeDeviceUuid, ZeEventDesc, ZeEventPoolDesc, ZeFenceDesc,
    ZeGroupCount, ZeHostMemAllocDesc, ZeKernelDesc, ZeMemoryAllocProperties, ZeMemoryType,
    ZeModuleDesc, ZeModuleFormat, ZeResult, ZeStructureType,
};
pub use virtual_xe::{SparsePhysMemory, VirtualGucCtb, VirtualPpgtt, VirtualXeBackend, VirtualXeStats};
pub use zebin::{
    EM_INTELGT, EM_NONE, R_ZE_NONE, R_ZE_SYM_ADDR, R_ZE_SYM_ADDR_32, R_ZE_SYM_ADDR_32_HI,
    ZeAddrMode, ZeBinBuilder, ZeBinError, ZeBinKernel, ZeBinModule, ZeExecutionEnv,
    ZePayloadArgument, ZeRelocation, ZeSymbol, parse_ze_info, parse_zebin, patch_zebin_relocs,
};
