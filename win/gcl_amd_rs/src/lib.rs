//! Standalone AMD RDNA3 / RDNA4 / CDNA3 (MI300X / MI300A / MI325X) HSACO + HIP/HSA
//! user-mode compute stack in pure Rust (`std`/`core`, zero external dependencies).
//!
//! Modules:
//! - [`hsaco`]: AMDGPU ELF64 (`EM_AMDGPU = 0xE0`) kernel code-object parser and builder.
//! - [`hip_hsa`]: HIP/HSA runtime ABI types, [`hip_hsa::AmdBackend`] trait, [`hip_hsa::AmdRuntime`],
//!   and [`hip_hsa::MockAmdBackend`].
//! - [`virtual_amd`]: [`virtual_amd::VirtualAmdBackend`] exercising `kernel/amd_gfx.rs` 4-level
//!   GPUVM page tables, AQL rings, PM4 EOP fences, and SDMA copy/fill engines.
//! - [`ffi`]: C ABI HIP entry points (`hipInit`, `hipGetDeviceCount`, `hipMalloc`, `hipMemcpy`, etc.).

pub mod compute_algos;
pub mod ffi;
pub mod hip_hsa;
pub mod hsaco;
pub mod prof;
pub mod virtual_amd;

pub use prof::{
    ProfCounters, ProfSnapshot, global_prof, is_prof_enabled_value, prof_enabled, prof_snapshot,
};

pub use hip_hsa::{
    AmdBackend, AmdDeviceDescriptor, AmdRuntime, GIB, HIP_DEVICE_P2P_ACCESS,
    HIP_DEVICE_P2P_ATOMICS, HIP_DEVICE_P2P_XGMI, HipDeviceProp, HipEventHandle,
    HipFunctionHandle, HipMemcpyKind, HipModuleHandle, HipResult, HipStreamHandle,
    HsaAqlQueueDesc, MIB, MockAmdBackend, RecordedAmdOp,
};
pub use hsaco::{
    EM_AMDGPU, EM_NONE, HsacoBuilder, HsacoError, HsacoKernelArg, HsacoKernelDesc, HsacoModule,
    HsacoSymbol, parse_amdgpu_metadata, parse_hsaco,
};
pub use virtual_amd::{
    SparsePhysMemory, VirtualAmdBackend, VirtualAmdStats, VirtualAqlQueue, VirtualGpuvm,
};
