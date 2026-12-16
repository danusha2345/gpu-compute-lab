//! Linux x86_64 DRM wire ABI. All addresses on the wire are 64-bit integers.
//! https://github.com/torvalds/linux/blob/v6.14/include/uapi/drm/nouveau_drm.h
//! https://github.com/torvalds/linux/blob/v6.14/include/uapi/drm/drm.h
//! https://github.com/torvalds/linux/blob/v6.14/include/uapi/asm-generic/ioctl.h
//! No ioctl calls or pointer dereferences in this module.
#![allow(dead_code)] // Includes flags and ioctl numbers for optional operations.

use core::mem::{offset_of, size_of};

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DrmVersion {
    pub version_major: i32,
    pub version_minor: i32,
    pub version_patchlevel: i32,
    pub pad: u32, // C alignment before the first size_t on x86_64.
    pub name_len: usize,
    pub name: u64,
    pub date_len: usize,
    pub date: u64,
    pub desc_len: usize,
    pub desc: u64,
}

pub(crate) const NOUVEAU_GETPARAM_CHIPSET_ID: u64 = 11;
pub(crate) const NOUVEAU_GETPARAM_EXEC_PUSH_MAX: u64 = 17;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GetParam {
    pub param: u64,
    pub value: u64,
}

/// Must precede the first buffer and channel allocation on this DRM file.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct VmInit {
    pub kernel_managed_addr: u64,
    pub kernel_managed_size: u64,
}

pub(crate) const NOUVEAU_FIFO_ENGINE_GR: u32 = 1;
pub(crate) const NOUVEAU_FIFO_ENGINE_CE: u32 = 0x30;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Subchannel {
    pub handle: u32,
    pub grclass: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ChannelAlloc {
    pub fb_ctxdma_handle: u32,
    pub tt_ctxdma_handle: u32,
    pub channel: i32,
    pub pushbuf_domains: u32,
    pub notifier_handle: u32,
    pub subchan: [Subchannel; 8],
    pub nr_subchan: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ChannelFree {
    pub channel: i32,
}

// NVIF uses a common command number with the payload length in the ioctl.
// Linux v6.14 drivers/gpu/drm/nouveau/{include/nvif/ioctl.h,nouveau_abi16.c}
// and Mesa src/nouveau/winsys/nouveau_context.c.
pub(crate) const NVIF_IOCTL_V0_SCLASS: u8 = 1;
pub(crate) const NVIF_IOCTL_V0_NEW: u8 = 2;
pub(crate) const NVIF_IOCTL_V0_DEL: u8 = 3;
pub(crate) const NVIF_IOCTL_V0_OWNER_ANY: u8 = 0xff;
pub(crate) const NVIF_IOCTL_V0_ROUTE_NVIF: u8 = 0;
pub(crate) const NVIF_IOCTL_V0_ROUTE_HIDDEN: u8 = 0xff;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NvifHeader {
    pub version: u8,
    pub kind: u8,
    pub pad02: [u8; 4],
    pub owner: u8,
    pub route: u8,
    pub token: u64,
    pub object: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NvifClass {
    pub oclass: i32,
    pub minver: i16,
    pub maxver: i16,
}

pub(crate) const NVIF_CLASS_CAPACITY: usize = 32;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NvifSclass {
    pub header: NvifHeader,
    pub version: u8,
    /// Input must match the array capacity. Output may exceed the array length.
    pub count: u8,
    pub pad02: [u8; 6],
    pub classes: [NvifClass; NVIF_CLASS_CAPACITY],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NvifNew {
    pub header: NvifHeader,
    pub version: u8,
    pub pad01: [u8; 6],
    pub route: u8,
    pub token: u64,
    pub object: u64,
    pub handle: u32,
    pub oclass: i32,
}

pub(crate) type NvifDel = NvifHeader;

pub(crate) const NOUVEAU_GEM_DOMAIN_CPU: u32 = 1;
pub(crate) const NOUVEAU_GEM_DOMAIN_VRAM: u32 = 2;
pub(crate) const NOUVEAU_GEM_DOMAIN_GART: u32 = 4;
pub(crate) const NOUVEAU_GEM_DOMAIN_MAPPABLE: u32 = 8;
pub(crate) const NOUVEAU_GEM_DOMAIN_COHERENT: u32 = 16;
pub(crate) const NOUVEAU_GEM_DOMAIN_NO_SHARE: u32 = 32;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GemInfo {
    pub handle: u32,
    pub domain: u32,
    pub size: u64,
    pub offset: u64,
    pub map_handle: u64,
    pub tile_mode: u32,
    pub tile_flags: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GemNew {
    pub info: GemInfo,
    pub channel_hint: u32,
    pub align: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GemClose {
    pub handle: u32,
    pub pad: u32,
}

pub(crate) const DRM_NOUVEAU_VM_BIND_OP_MAP: u32 = 0;
pub(crate) const DRM_NOUVEAU_VM_BIND_OP_UNMAP: u32 = 1;
pub(crate) const DRM_NOUVEAU_VM_BIND_RUN_ASYNC: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct VmBindOp {
    pub op: u32,
    pub flags: u32,
    pub handle: u32,
    pub pad: u32,
    pub addr: u64,
    pub bo_offset: u64,
    pub range: u64,
}

/// Without RUN_ASYNC the kernel requires empty wait and signal lists.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct VmBind {
    pub op_count: u32,
    pub flags: u32,
    pub wait_count: u32,
    pub sig_count: u32,
    pub wait_ptr: u64,
    pub sig_ptr: u64,
    pub op_ptr: u64,
}

pub(crate) const DRM_NOUVEAU_SYNC_SYNCOBJ: u32 = 0;
pub(crate) const DRM_NOUVEAU_SYNC_TIMELINE_SYNCOBJ: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NvSync {
    pub flags: u32,
    pub handle: u32,
    pub timeline_value: u64,
}

pub(crate) const DRM_NOUVEAU_EXEC_PUSH_NO_PREFETCH: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ExecPush {
    pub va: u64,
    pub va_len: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Exec {
    pub channel: u32,
    pub push_count: u32,
    pub wait_count: u32,
    pub sig_count: u32,
    pub wait_ptr: u64,
    pub sig_ptr: u64,
    pub push_ptr: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SyncobjCreate {
    pub handle: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SyncobjDestroy {
    pub handle: u32,
    pub pad: u32,
}

pub(crate) const DRM_SYNCOBJ_WAIT_FLAGS_WAIT_ALL: u32 = 1;
pub(crate) const DRM_SYNCOBJ_WAIT_FLAGS_WAIT_FOR_SUBMIT: u32 = 2;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SyncobjWait {
    pub handles: u64,
    /// Absolute CLOCK_MONOTONIC timestamp in nanoseconds.
    pub timeout_nsec: i64,
    pub count_handles: u32,
    pub flags: u32,
    pub first_signaled: u32,
    pub pad: u32,
    pub deadline_nsec: u64,
}

const WRITE: u64 = 1 << 30;
const READ_WRITE: u64 = 3 << 30;
const BASE: u8 = 0x40;

const fn request<T>(direction: u64, nr: u8) -> u64 {
    assert!(size_of::<T>() < (1 << 14));
    direction | ((size_of::<T>() as u64) << 16) | ((b'd' as u64) << 8) | nr as u64
}

pub(crate) const DRM_IOCTL_VERSION: u64 = request::<DrmVersion>(READ_WRITE, 0);
pub(crate) const DRM_IOCTL_GEM_CLOSE: u64 = request::<GemClose>(WRITE, 0x09);
pub(crate) const DRM_IOCTL_SYNCOBJ_CREATE: u64 = request::<SyncobjCreate>(READ_WRITE, 0xbf);
pub(crate) const DRM_IOCTL_SYNCOBJ_DESTROY: u64 = request::<SyncobjDestroy>(READ_WRITE, 0xc0);
pub(crate) const DRM_IOCTL_SYNCOBJ_WAIT: u64 = request::<SyncobjWait>(READ_WRITE, 0xc3);

pub(crate) const DRM_IOCTL_NOUVEAU_GETPARAM: u64 = request::<GetParam>(READ_WRITE, BASE);
pub(crate) const DRM_IOCTL_NOUVEAU_CHANNEL_ALLOC: u64 =
    request::<ChannelAlloc>(READ_WRITE, BASE + 2);
pub(crate) const DRM_IOCTL_NOUVEAU_CHANNEL_FREE: u64 = request::<ChannelFree>(WRITE, BASE + 3);
pub(crate) const DRM_IOCTL_NOUVEAU_NVIF_NEW: u64 = request::<NvifNew>(WRITE, BASE + 7);
pub(crate) const DRM_IOCTL_NOUVEAU_NVIF_SCLASS: u64 = request::<NvifSclass>(READ_WRITE, BASE + 7);
pub(crate) const DRM_IOCTL_NOUVEAU_NVIF_DEL: u64 = request::<NvifDel>(WRITE, BASE + 7);
pub(crate) const DRM_IOCTL_NOUVEAU_VM_INIT: u64 = request::<VmInit>(READ_WRITE, BASE + 0x10);
pub(crate) const DRM_IOCTL_NOUVEAU_VM_BIND: u64 = request::<VmBind>(READ_WRITE, BASE + 0x11);
pub(crate) const DRM_IOCTL_NOUVEAU_EXEC: u64 = request::<Exec>(READ_WRITE, BASE + 0x12);
pub(crate) const DRM_IOCTL_NOUVEAU_GEM_NEW: u64 = request::<GemNew>(READ_WRITE, BASE + 0x40);

// Validate the wire layouts even when tests aren't built.
const _: () = {
    assert!(size_of::<DrmVersion>() == 64);
    assert!(offset_of!(DrmVersion, name_len) == 16);
    assert!(size_of::<GetParam>() == 16);
    assert!(size_of::<VmInit>() == 16);
    assert!(size_of::<Subchannel>() == 8);
    assert!(size_of::<ChannelAlloc>() == 88);
    assert!(offset_of!(ChannelAlloc, nr_subchan) == 84);
    assert!(size_of::<ChannelFree>() == 4);
    assert!(size_of::<NvifHeader>() == 24);
    assert!(offset_of!(NvifHeader, token) == 8);
    assert!(size_of::<NvifClass>() == 8);
    assert!(size_of::<NvifSclass>() == 288);
    assert!(offset_of!(NvifSclass, classes) == 32);
    assert!(size_of::<NvifNew>() == 56);
    assert!(offset_of!(NvifNew, handle) == 48);
    assert!(size_of::<GemInfo>() == 40);
    assert!(offset_of!(GemInfo, map_handle) == 24);
    assert!(size_of::<GemNew>() == 48);
    assert!(size_of::<GemClose>() == 8);
    assert!(size_of::<VmBindOp>() == 40);
    assert!(offset_of!(VmBindOp, addr) == 16);
    assert!(size_of::<VmBind>() == 40);
    assert!(offset_of!(VmBind, op_ptr) == 32);
    assert!(size_of::<NvSync>() == 16);
    assert!(size_of::<ExecPush>() == 16);
    assert!(size_of::<Exec>() == 40);
    assert!(offset_of!(Exec, push_ptr) == 32);
    assert!(size_of::<SyncobjCreate>() == 8);
    assert!(size_of::<SyncobjDestroy>() == 8);
    assert!(size_of::<SyncobjWait>() == 40);
    assert!(offset_of!(SyncobjWait, deadline_nsec) == 32);
};

#[test]
fn x86_64_drm_request_numbers() {
    assert_eq!(DRM_IOCTL_VERSION, 0xc040_6400);
    assert_eq!(DRM_IOCTL_GEM_CLOSE, 0x4008_6409);
    assert_eq!(DRM_IOCTL_SYNCOBJ_CREATE, 0xc008_64bf);
    assert_eq!(DRM_IOCTL_SYNCOBJ_DESTROY, 0xc008_64c0);
    assert_eq!(DRM_IOCTL_SYNCOBJ_WAIT, 0xc028_64c3);
    assert_eq!(DRM_IOCTL_NOUVEAU_GETPARAM, 0xc010_6440);
    assert_eq!(DRM_IOCTL_NOUVEAU_CHANNEL_ALLOC, 0xc058_6442);
    assert_eq!(DRM_IOCTL_NOUVEAU_CHANNEL_FREE, 0x4004_6443);
    assert_eq!(DRM_IOCTL_NOUVEAU_NVIF_NEW, 0x4038_6447);
    assert_eq!(DRM_IOCTL_NOUVEAU_NVIF_SCLASS, 0xc120_6447);
    assert_eq!(DRM_IOCTL_NOUVEAU_NVIF_DEL, 0x4018_6447);
    assert_eq!(DRM_IOCTL_NOUVEAU_VM_INIT, 0xc010_6450);
    assert_eq!(DRM_IOCTL_NOUVEAU_VM_BIND, 0xc028_6451);
    assert_eq!(DRM_IOCTL_NOUVEAU_EXEC, 0xc028_6452);
    assert_eq!(DRM_IOCTL_NOUVEAU_GEM_NEW, 0xc030_6480);
}
