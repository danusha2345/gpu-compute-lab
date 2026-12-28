// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` IOCTL validation, sizing, and request/reply framing
//! policy for `gcl_kmdf.sys`.
//!
//! Migrates pure validation, alignment, bounds-checking, and fast-path
//! classification logic out of `win/gcl_kmdf/driver.c` into overflow-safe
//! Rust routines with C ABI exports declared in `kernel/gcl_rs.h`.
//!
//! Exclusively uses checked arithmetic and explicit null/alignment guards so
//! `rustc --cfg gcl_hardware -C panic=abort` emits zero panic symbols.

// --- Status codes ---

pub const GCL_RS_IOCTL_OK: u32 = 0;
pub const GCL_RS_IOCTL_ERR_NULL: u32 = 1;
pub const GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL: u32 = 2;
pub const GCL_RS_IOCTL_ERR_INVALID_MAGIC: u32 = 3;
pub const GCL_RS_IOCTL_ERR_INVALID_PARAM: u32 = 4;
pub const GCL_RS_IOCTL_ERR_OVERFLOW: u32 = 5;
pub const GCL_RS_IOCTL_ERR_OUT_OF_RANGE: u32 = 6;

// --- Fast-path preprocess opcode classification ---

pub const GCL_RS_IOCTL_PREPROC_NONE: u32 = 0;
pub const GCL_RS_IOCTL_PREPROC_READ_BOOT0: u32 = 1;
pub const GCL_RS_IOCTL_PREPROC_MEM_INFO: u32 = 2;

// --- VRAM transfer classification ---

pub const GCL_RS_XFER_KIND_INVALID: u32 = 0;
pub const GCL_RS_XFER_KIND_D2D_BATCH: u32 = 1;
pub const GCL_RS_XFER_KIND_D2D_2D: u32 = 2;
pub const GCL_RS_XFER_KIND_D2D_VRAM_TO_UVA: u32 = 3;
pub const GCL_RS_XFER_KIND_D2D_UVA_TO_VRAM: u32 = 4;
pub const GCL_RS_XFER_KIND_ASYNC_UVA_TO_VRAM: u32 = 5;
pub const GCL_RS_XFER_KIND_ASYNC_VRAM_TO_UVA: u32 = 6;
pub const GCL_RS_XFER_KIND_HOST_GPU_VRAM: u32 = 7;
pub const GCL_RS_XFER_KIND_HOST_SYSMEM_CHUNKS: u32 = 8;
pub const GCL_RS_XFER_KIND_HOST_STAGE_BUF: u32 = 9;
pub const GCL_RS_XFER_KIND_NOOP: u32 = 10;

// --- Protocol & sizing constants (mirrors gcl6_uapi.h / gcl_hw.h / driver.c) ---

pub const GCL6_MAGIC: u64 = 0x5950_4f43_364c_4347;

pub const GCL6_OP_MEM_INFO: u64 = 26;
pub const GCL6_OP_READ_BOOT0: u64 = 32;
pub const GCL6_OP_GRAPH_BUILD: u64 = 38;
pub const GCL6_OP_GRAPH_UPDATE: u64 = 46;

pub const GCL6_LAUNCH_BATCH_SYNC: u32 = 1;
pub const GCL6_XFER_STAGE_D2H: u32 = 2;
pub const GCL6_XFER_STAGE_H2D: u32 = 3;
pub const GCL6_XFER_STAGE_WAIT: u32 = 4;
pub const GCL6_XFER_STAGE_WAIT_OTHER: u32 = 8;

pub const GCL6_REQ_PKT_BYTES: usize = 48;
pub const GCL6_HDR_BYTES: u32 = 64;
pub const GCL6_REP_BYTES: u32 = 64;
pub const GCL6_LAUNCH_EX_BYTES: usize = 4280;
pub const GCL6_LAUNCH_PARAM_MAX_BYTES: u32 = 4096;
pub const GCL6_LAUNCH_BATCH_BYTES: usize = 56;
pub const GCL6_VRAM_XFER_BYTES: usize = 48;

pub const GCL6_PAGE_BYTES: u64 = 4096;
pub const GCL6_DMA_CHUNK_BYTES: u64 = 2 * 1024 * 1024;
pub const GCL6_XFER_STAGE_BYTES: u64 = 4 * 1024 * 1024;
pub const GCL6_MAX_BUFS: u64 = 16384;
pub const GCL6_MAX_PROGS: u64 = 16384;
pub const GCL6_MAX_GRAPHS: u64 = 16384;
pub const GCL6_MAX_VMM_PHYS: u64 = 4096;
pub const GCL6_BATCH_SLOTS: u32 = 64;

pub const GCL6_CODE_MAX_BYTES: u32 = 1024 * 4096; // 4 MiB
pub const GCL6_CB2_MAX_BYTES: u32 = 16 * 4096; // 64 KiB
pub const GCL6_CB3_MAX_BYTES: u32 = 16 * 4096; // 64 KiB
pub const GCL6_CB4_MAX_BYTES: u32 = 16 * 4096; // 64 KiB
pub const GCL6_PROG_ALLOC_BYTES: u32 = GCL6_CODE_MAX_BYTES + GCL6_CB2_MAX_BYTES;

pub const GCL6_LOAD_BATCH_MAX_COUNT: u64 = 64;
pub const GCL6_LOAD_BATCH_ITEM_BYTES: u32 = 40;
pub const GCL6_LOAD_BATCH_MAX_BLOB_BYTES: u32 = 32 << 20;

pub const GCL6_UNLOAD_BATCH_MAX_COUNT: u32 = 1024;

pub const GCL6_GRAPH_MIN_COUNT: u64 = 2;
pub const GCL6_GRAPH_MAX_COUNT: u64 = 2048;

pub const GCL6_PIN_USER_MIN_BYTES: u64 = 4096;
pub const GCL6_PIN_USER_MAX_BYTES: u64 = 64 << 20;

pub const GCL6_UVA_MAX_MDLS: u64 = 256;
pub const GCL6_UVA_CHUNK_BYTES: u64 = 256 << 20;
pub const GCL6_UVA_MAX_TOTAL_BYTES: u64 = GCL6_UVA_MAX_MDLS * GCL6_UVA_CHUNK_BYTES;

pub const GCL6_MEDIA_MIN_BYTES: u32 = 4;
pub const GCL6_MEDIA_MAX_BYTES: u32 = 2048;
pub const GCL6_TEX_MIN_BYTES: u32 = 64;
pub const GCL6_RM_MAX_PARAMS: u64 = 90112;

pub const GCL6_MAX_USER_PAGES: u64 = 254 * 512;
pub const GCL6_MAX_USER_BYTES: u64 = GCL6_MAX_USER_PAGES * GCL6_PAGE_BYTES;

pub const GCL6_D2D_BATCH_MAX_ITEMS: u64 = 1024;
pub const GCL6_D2D_ITEM_BYTES: u64 = 24;
pub const GCL6_D2D_2D_BYTES: u64 = 32;

// --- C ABI plan structs ---

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IoctlLoadPlan {
    pub text_len: u32,
    pub c2_len: u32,
    pub cb3_bytes: u32,
    pub cb4_bytes: u32,
    pub is_native: u32,
    pub _pad0: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IoctlLoadBatchPlan {
    pub count: u32,
    pub table_bytes: u32,
    pub cb3_bytes: u32,
    pub cb4_bytes: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IoctlGraphPlan {
    pub is_update: u32,
    pub in_handle: u32,
    pub count: u32,
    pub _pad0: u32,
    pub items_bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IoctlPinUvaPlan {
    pub base: u64,
    pub page_off: u64,
    pub total_bytes: u64,
    pub total_pages: u64,
    pub cached_pin: u32,
    pub _pad0: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IoctlAllocVramPlan {
    pub aligned_len: u64,
    pub prefer_bar1: u32,
    pub force_multi_gpu: u32,
    pub try_gpu_vram: u32,
    pub try_sysmem: u32,
    pub sysmem_pages: u32,
    pub sysmem_chunks: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IoctlMmioViewPlan {
    pub aligned_pa: u64,
    pub offset_in_view: usize,
    pub view_size: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IoctlLaunchBatchPlan {
    pub count: u32,
    pub is_sync: u32,
    pub items_bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IoctlXferPlan {
    pub kind: u32,
    pub requires_buf: u32,
    pub is_write_dir: u32,
    pub needs_wait_pending: u32,
    pub bumps_seq: u32,
    pub _pad0: u32,
    pub copy_bytes: u64,
}

const _: () = {
    assert!(core::mem::size_of::<IoctlLoadPlan>() == 24);
    assert!(core::mem::size_of::<IoctlLoadBatchPlan>() == 16);
    assert!(core::mem::size_of::<IoctlGraphPlan>() == 24);
    assert!(core::mem::size_of::<IoctlPinUvaPlan>() == 40);
    assert!(core::mem::size_of::<IoctlAllocVramPlan>() == 32);
    assert!(core::mem::size_of::<IoctlLaunchBatchPlan>() == 16);
    assert!(core::mem::size_of::<IoctlXferPlan>() == 32);
};

// --- Internal helpers ---

#[inline]
fn align_up_u64(val: u64, align: u64) -> Option<u64> {
    if align == 0 || !align.is_power_of_two() {
        return None;
    }
    let mask = align - 1;
    val.checked_add(mask).map(|v| v & !mask)
}

#[inline]
fn align_up_usize(val: usize, align: usize) -> Option<usize> {
    if align == 0 || !align.is_power_of_two() {
        return None;
    }
    let mask = align - 1;
    val.checked_add(mask).map(|v| v & !mask)
}

#[inline]
fn clamp_cb_bytes(raw: u64, max_bytes: u32) -> u32 {
    if raw <= u64::from(max_bytes) {
        raw as u32
    } else {
        0
    }
}

#[inline]
fn check_1based_handle(raw: u64, max_entries: u64) -> Result<u32, u32> {
    if raw == 0 || raw > max_entries {
        return Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE);
    }
    u32::try_from(raw - 1).map_err(|_| GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
}

#[inline]
fn is_host_xfer_mode(is_write: u32) -> bool {
    let masked = is_write & !GCL6_XFER_STAGE_WAIT_OTHER;
    is_write == 0
        || is_write == 1
        || masked == GCL6_XFER_STAGE_H2D
        || masked == GCL6_XFER_STAGE_D2H
}

#[inline]
fn bar0_range_contains(addr: u64, len: usize, bar0_pa: u64, bar0_len: usize) -> bool {
    if addr < bar0_pa {
        return false;
    }
    let off = addr - bar0_pa;
    let bar0_len_u64 = bar0_len as u64;
    let len_u64 = len as u64;
    off <= bar0_len_u64 && len_u64 <= bar0_len_u64 - off
}

// --- Pure Rust logic ---

pub fn validate_req_pkt(
    input_len: usize,
    hdr_ptr: u64,
    hdr_bytes: u32,
    rep_ptr: u64,
    rep_bytes: u32,
) -> u32 {
    if input_len < GCL6_REQ_PKT_BYTES {
        return GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL;
    }
    if hdr_bytes < GCL6_HDR_BYTES
        || rep_bytes < GCL6_REP_BYTES
        || hdr_ptr == 0
        || rep_ptr == 0
    {
        return GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL;
    }
    GCL_RS_IOCTL_OK
}

pub fn classify_preprocess_op(hdr: &[u64; 8]) -> u32 {
    if hdr[0] != GCL6_MAGIC {
        return GCL_RS_IOCTL_PREPROC_NONE;
    }
    match hdr[1] {
        GCL6_OP_READ_BOOT0 => GCL_RS_IOCTL_PREPROC_READ_BOOT0,
        GCL6_OP_MEM_INFO => GCL_RS_IOCTL_PREPROC_MEM_INFO,
        _ => GCL_RS_IOCTL_PREPROC_NONE,
    }
}

pub fn plan_load(
    put_ptr: u64,
    put_bytes: u32,
    native_flag: u64,
    raw_c2_len: u64,
    raw_cb3_bytes: u64,
    raw_cb4_bytes: u64,
) -> Result<IoctlLoadPlan, u32> {
    if put_ptr == 0 || put_bytes == 0 || put_bytes > GCL6_PROG_ALLOC_BYTES {
        return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }
    let c2_len = raw_c2_len as u32;
    if raw_c2_len > u64::from(GCL6_CB2_MAX_BYTES) || c2_len >= put_bytes {
        return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }
    Ok(IoctlLoadPlan {
        text_len: put_bytes - c2_len,
        c2_len,
        cb3_bytes: clamp_cb_bytes(raw_cb3_bytes, GCL6_CB3_MAX_BYTES),
        cb4_bytes: clamp_cb_bytes(raw_cb4_bytes, GCL6_CB4_MAX_BYTES),
        is_native: u32::from(native_flag == 1),
        _pad0: 0,
    })
}

pub fn plan_load_batch(
    raw_count: u64,
    put_ptr: u64,
    put_bytes: u32,
    raw_cb3_bytes: u64,
    raw_cb4_bytes: u64,
) -> Result<IoctlLoadBatchPlan, u32> {
    if raw_count == 0 || raw_count > GCL6_LOAD_BATCH_MAX_COUNT {
        return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }
    let count = raw_count as u32;
    let table_bytes = count
        .checked_mul(GCL6_LOAD_BATCH_ITEM_BYTES)
        .ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?;
    if put_ptr == 0 || put_bytes <= table_bytes || put_bytes > GCL6_LOAD_BATCH_MAX_BLOB_BYTES {
        return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }
    Ok(IoctlLoadBatchPlan {
        count,
        table_bytes,
        cb3_bytes: clamp_cb_bytes(raw_cb3_bytes, GCL6_CB3_MAX_BYTES),
        cb4_bytes: clamp_cb_bytes(raw_cb4_bytes, GCL6_CB4_MAX_BYTES),
    })
}

pub fn validate_load_batch_item(
    text_off: u32,
    text_len: u32,
    c2_off: u32,
    c2_len: u32,
    blob_bytes: u32,
) -> u32 {
    if text_len == 0 || text_len > GCL6_CODE_MAX_BYTES || c2_len > GCL6_CB2_MAX_BYTES {
        return GCL_RS_IOCTL_ERR_INVALID_PARAM;
    }
    let blob_u64 = u64::from(blob_bytes);
    let Some(text_end) = u64::from(text_off).checked_add(u64::from(text_len)) else {
        return GCL_RS_IOCTL_ERR_OVERFLOW;
    };
    if text_end > blob_u64 {
        return GCL_RS_IOCTL_ERR_OUT_OF_RANGE;
    }
    if c2_len > 0 {
        let Some(c2_end) = u64::from(c2_off).checked_add(u64::from(c2_len)) else {
            return GCL_RS_IOCTL_ERR_OVERFLOW;
        };
        if c2_end > blob_u64 {
            return GCL_RS_IOCTL_ERR_OUT_OF_RANGE;
        }
    }
    GCL_RS_IOCTL_OK
}

pub fn validate_unload_batch(put_ptr: u64, put_bytes: u32) -> Result<u32, u32> {
    if put_ptr == 0 || (put_bytes % 8) != 0 {
        return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }
    let count = put_bytes / 8;
    if count == 0 || count > GCL6_UNLOAD_BATCH_MAX_COUNT {
        return Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE);
    }
    Ok(count)
}

pub fn validate_cb_upload(slot: u32, put_ptr: u64, put_bytes: u32) -> u32 {
    let max_bytes = match slot {
        3 => GCL6_CB3_MAX_BYTES,
        4 => GCL6_CB4_MAX_BYTES,
        _ => return GCL_RS_IOCTL_ERR_INVALID_PARAM,
    };
    if put_ptr == 0 || put_bytes == 0 || put_bytes > max_bytes {
        return GCL_RS_IOCTL_ERR_INVALID_PARAM;
    }
    GCL_RS_IOCTL_OK
}

pub fn plan_graph_op(
    opcode: u64,
    hdr2: u64,
    hdr3: u64,
    put_ptr: u64,
    put_bytes: u32,
) -> Result<IoctlGraphPlan, u32> {
    let is_update = match opcode {
        GCL6_OP_GRAPH_BUILD => false,
        GCL6_OP_GRAPH_UPDATE => true,
        _ => return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM),
    };
    if put_ptr == 0 {
        return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }
    let raw_count = if is_update { hdr3 } else { hdr2 };
    if !(GCL6_GRAPH_MIN_COUNT..=GCL6_GRAPH_MAX_COUNT).contains(&raw_count) {
        return Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE);
    }
    let count = raw_count as u32;
    let items_bytes = u64::from(count)
        .checked_mul(GCL6_LAUNCH_EX_BYTES as u64)
        .ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?;
    if u64::from(put_bytes) < items_bytes {
        return Err(GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL);
    }
    Ok(IoctlGraphPlan {
        is_update: u32::from(is_update),
        in_handle: if is_update { hdr2 as u32 } else { 0 },
        count,
        _pad0: 0,
        items_bytes,
    })
}

pub fn plan_pin_uva(uaddr: u64, raw_len_flags: u64) -> Result<IoctlPinUvaPlan, u32> {
    let cached_pin = (raw_len_flags & (1u64 << 63)) != 0;
    let len = raw_len_flags & !(1u64 << 63);
    if uaddr == 0 || len == 0 {
        return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }
    let base = uaddr & !(GCL6_PAGE_BYTES - 1);
    let page_off = uaddr - base;
    let spanned = page_off.checked_add(len).ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?;
    let total_bytes =
        align_up_u64(spanned, GCL6_PAGE_BYTES).ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?;
    if total_bytes > GCL6_UVA_MAX_TOTAL_BYTES {
        return Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE);
    }
    Ok(IoctlPinUvaPlan {
        base,
        page_off,
        total_bytes,
        total_pages: total_bytes / GCL6_PAGE_BYTES,
        cached_pin: u32::from(cached_pin),
        _pad0: 0,
    })
}

pub fn plan_alloc_vram(
    req_bytes: u64,
    flags: u64,
    hw_ready: bool,
    vram_ready: bool,
    has_dma_enabler: bool,
    vram_free_base: u64,
    vram_free_limit: u64,
) -> Result<IoctlAllocVramPlan, u32> {
    let aligned_len =
        align_up_u64(req_bytes, GCL6_PAGE_BYTES).ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?;
    let prefer_bar1 = (flags & 1) != 0;
    let force_multi_gpu = (flags & 2) != 0;
    let vram_avail = vram_free_limit.saturating_sub(vram_free_base);
    let try_gpu_vram = hw_ready && vram_ready && aligned_len > 0 && aligned_len <= vram_avail;
    let try_sysmem =
        hw_ready && has_dma_enabler && aligned_len > 0 && aligned_len <= GCL6_MAX_USER_BYTES;
    let (sysmem_pages, sysmem_chunks) = if try_sysmem {
        let pages = (aligned_len / GCL6_PAGE_BYTES) as u32;
        let chunks_u64 = aligned_len
            .checked_add(GCL6_DMA_CHUNK_BYTES - 1)
            .ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?
            / GCL6_DMA_CHUNK_BYTES;
        let chunks = u32::try_from(chunks_u64).map_err(|_| GCL_RS_IOCTL_ERR_OVERFLOW)?;
        (pages, chunks)
    } else {
        (0, 0)
    };
    Ok(IoctlAllocVramPlan {
        aligned_len,
        prefer_bar1: u32::from(prefer_bar1),
        force_multi_gpu: u32::from(force_multi_gpu),
        try_gpu_vram: u32::from(try_gpu_vram),
        try_sysmem: u32::from(try_sysmem),
        sysmem_pages,
        sysmem_chunks,
    })
}

pub fn vmm_bytes_to_pages(size_bytes: u64) -> Result<u32, u32> {
    let aligned = align_up_u64(size_bytes, GCL6_PAGE_BYTES).ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?;
    u32::try_from(aligned / GCL6_PAGE_BYTES).map_err(|_| GCL_RS_IOCTL_ERR_OVERFLOW)
}

pub fn plan_mmio_view(
    phys_addr: u64,
    bytes: usize,
    bar0_pa: u64,
    bar0_len: usize,
) -> Result<IoctlMmioViewPlan, u32> {
    if phys_addr == 0 || bytes == 0 || bar0_pa == 0 || bar0_len == 0 {
        return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }
    if !bar0_range_contains(phys_addr, bytes, bar0_pa, bar0_len) {
        return Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE);
    }

    let page_size = GCL6_PAGE_BYTES as usize;
    // Prefer 64 KiB section-aligned base; fall back to 4 KiB page-aligned base.
    for gran_mask in [0xFFFFu64, GCL6_PAGE_BYTES - 1] {
        let aligned_pa = phys_addr & !gran_mask;
        let offset_in_view = (phys_addr & gran_mask) as usize;
        if let Some(span) = offset_in_view.checked_add(bytes) {
            if let Some(view_size) = align_up_usize(span, page_size) {
                if bar0_range_contains(aligned_pa, view_size, bar0_pa, bar0_len) {
                    return Ok(IoctlMmioViewPlan {
                        aligned_pa,
                        offset_in_view,
                        view_size,
                    });
                }
            }
        }
    }
    Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
}

pub fn plan_launch_batch(
    input_len: usize,
    magic: u64,
    count: u32,
    pad: u32,
) -> Result<IoctlLaunchBatchPlan, u32> {
    if input_len < GCL6_LAUNCH_BATCH_BYTES {
        return Err(GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL);
    }
    if magic != GCL6_MAGIC {
        return Err(GCL_RS_IOCTL_ERR_INVALID_MAGIC);
    }
    if count == 0 || count > GCL6_BATCH_SLOTS {
        return Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE);
    }
    let items_bytes = u64::from(count)
        .checked_mul(GCL6_LAUNCH_EX_BYTES as u64)
        .ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?;
    Ok(IoctlLaunchBatchPlan {
        count,
        is_sync: u32::from((pad & GCL6_LAUNCH_BATCH_SYNC) != 0),
        items_bytes,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn plan_vram_xfer(
    input_len: usize,
    magic: u64,
    buf_id: u32,
    is_write: u32,
    offset: u64,
    len: u64,
    user_ptr: u64,
    buf_used: bool,
    buf_is_gpu_vram: bool,
    buf_has_chunks: bool,
    buf_len: u64,
    has_xfer_cpu: bool,
) -> Result<IoctlXferPlan, u32> {
    if input_len < GCL6_VRAM_XFER_BYTES {
        return Err(GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL);
    }
    if magic != GCL6_MAGIC {
        return Err(GCL_RS_IOCTL_ERR_INVALID_MAGIC);
    }
    let requires_buf =
        !(is_write == GCL6_XFER_STAGE_WAIT || is_write == 9 || is_write == 10);
    if requires_buf {
        let valid_id = buf_id >= 1 && u64::from(buf_id) <= GCL6_MAX_BUFS;
        if !valid_id || !buf_used {
            return Err(GCL_RS_IOCTL_ERR_INVALID_PARAM);
        }
    }

    let masked = is_write & !GCL6_XFER_STAGE_WAIT_OTHER;
    let is_write_dir = is_write == 1 || masked == GCL6_XFER_STAGE_H2D;
    let needs_wait_pending = is_write != 7 && is_write != 8;
    let bumps_seq = is_write != GCL6_XFER_STAGE_WAIT
        && (masked == GCL6_XFER_STAGE_D2H || masked == GCL6_XFER_STAGE_H2D);
    let host_mode = is_host_xfer_mode(is_write);

    let (kind, copy_bytes) = if is_write == 9
        && user_ptr != 0
        && (1..=GCL6_D2D_BATCH_MAX_ITEMS).contains(&len)
    {
        let bytes = len
            .checked_mul(GCL6_D2D_ITEM_BYTES)
            .ok_or(GCL_RS_IOCTL_ERR_OVERFLOW)?;
        (GCL_RS_XFER_KIND_D2D_BATCH, bytes)
    } else if is_write == 10 && user_ptr != 0 && len == GCL6_D2D_2D_BYTES {
        (GCL_RS_XFER_KIND_D2D_2D, GCL6_D2D_2D_BYTES)
    } else if is_write == 5 && buf_used && buf_is_gpu_vram && user_ptr != 0 && len > 0 {
        (GCL_RS_XFER_KIND_D2D_VRAM_TO_UVA, len)
    } else if is_write == 6 && buf_used && buf_is_gpu_vram && user_ptr != 0 && len > 0 {
        (GCL_RS_XFER_KIND_D2D_UVA_TO_VRAM, len)
    } else if is_write == 7 && buf_used && buf_is_gpu_vram && user_ptr != 0 && len > 0 {
        (GCL_RS_XFER_KIND_ASYNC_UVA_TO_VRAM, len)
    } else if is_write == 8 && buf_used && buf_is_gpu_vram && user_ptr != 0 && len > 0 {
        (GCL_RS_XFER_KIND_ASYNC_VRAM_TO_UVA, len)
    } else if user_ptr != 0 && len > 0 && host_mode && buf_used && buf_is_gpu_vram {
        let max_len = buf_len.saturating_sub(offset);
        (GCL_RS_XFER_KIND_HOST_GPU_VRAM, len.min(max_len))
    } else if user_ptr != 0 && len > 0 && host_mode && buf_used && buf_has_chunks {
        let max_len = buf_len.saturating_sub(offset);
        (GCL_RS_XFER_KIND_HOST_SYSMEM_CHUNKS, len.min(max_len))
    } else if user_ptr != 0 && len > 0 && has_xfer_cpu && is_write != GCL6_XFER_STAGE_WAIT {
        (
            GCL_RS_XFER_KIND_HOST_STAGE_BUF,
            len.min(GCL6_XFER_STAGE_BYTES),
        )
    } else {
        (GCL_RS_XFER_KIND_NOOP, len)
    };

    Ok(IoctlXferPlan {
        kind,
        requires_buf: u32::from(requires_buf),
        is_write_dir: u32::from(is_write_dir),
        needs_wait_pending: u32::from(needs_wait_pending),
        bumps_seq: u32::from(bumps_seq),
        _pad0: 0,
        copy_bytes,
    })
}

// --- C ABI FFI wrappers ---

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ioctl_validate_req_pkt(
    input_len: usize,
    hdr_ptr: u64,
    hdr_bytes: u32,
    rep_ptr: u64,
    rep_bytes: u32,
) -> u32 {
    validate_req_pkt(input_len, hdr_ptr, hdr_bytes, rep_ptr, rep_bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_validate_req_hdr(hdr: *const u64) -> u32 {
    if hdr.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    // SAFETY: Caller supplies a valid 8-qword request header buffer.
    let magic = unsafe { *hdr };
    if magic == GCL6_MAGIC {
        GCL_RS_IOCTL_OK
    } else {
        GCL_RS_IOCTL_ERR_INVALID_MAGIC
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ioctl_classify_preprocess_req(
    is_req_ioctl: u32,
    input_len: usize,
    is_user_mode: u32,
    is_passive_level: u32,
    has_sys_buf: u32,
    hw_ready: u32,
    hdr_ptr: u64,
    hdr_bytes: u32,
    rep_ptr: u64,
    rep_bytes: u32,
) -> u32 {
    if is_req_ioctl == 0
        || is_user_mode == 0
        || is_passive_level == 0
        || has_sys_buf == 0
        || hw_ready == 0
    {
        return 0;
    }
    u32::from(
        validate_req_pkt(input_len, hdr_ptr, hdr_bytes, rep_ptr, rep_bytes) == GCL_RS_IOCTL_OK,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_classify_preprocess_op(hdr: *const u64) -> u32 {
    if hdr.is_null() || (hdr as usize) % core::mem::align_of::<u64>() != 0 {
        return GCL_RS_IOCTL_PREPROC_NONE;
    }
    // SAFETY: Caller supplies a valid 8-qword aligned header array.
    let hdr_arr = unsafe { &*(hdr as *const [u64; 8]) };
    classify_preprocess_op(hdr_arr)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_pack_reply_hdr(rep: *mut u64, opcode: u64) -> u32 {
    if rep.is_null() || (rep as usize) % core::mem::align_of::<u64>() != 0 {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    // SAFETY: Caller supplies a valid writable 8-qword aligned reply array.
    let out = unsafe { &mut *(rep as *mut [u64; 8]) };
    *out = [0u64; 8];
    out[0] = 1;
    out[1] = opcode;
    GCL_RS_IOCTL_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_pack_boot0_reply(
    rep: *mut u64,
    boot0: u32,
    board_id: u32,
    sm_count: u32,
    l2_bytes: u64,
    bus_bits: u32,
    packed_counts: u64,
) -> u32 {
    if rep.is_null() || (rep as usize) % core::mem::align_of::<u64>() != 0 {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    // SAFETY: Caller supplies a valid writable 8-qword aligned reply array.
    let out = unsafe { &mut *(rep as *mut [u64; 8]) };
    out[2] = u64::from(boot0);
    out[3] = u64::from(board_id);
    out[4] = u64::from(sm_count);
    out[5] = l2_bytes;
    out[6] = u64::from(bus_bits);
    out[7] = packed_counts;
    GCL_RS_IOCTL_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_pack_mem_info_reply(
    rep: *mut u64,
    total_vram: u64,
    vram_ready: u32,
    hw_free_vram: u64,
    pool_off: u64,
) -> u32 {
    if rep.is_null() || (rep as usize) % core::mem::align_of::<u64>() != 0 {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    // SAFETY: Caller supplies a valid writable 8-qword aligned reply array.
    let out = unsafe { &mut *(rep as *mut [u64; 8]) };
    out[2] = total_vram;
    out[3] = if vram_ready != 0 {
        hw_free_vram
    } else {
        total_vram.saturating_sub(pool_off)
    };
    GCL_RS_IOCTL_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_plan_load(
    put_ptr: u64,
    put_bytes: u32,
    native_flag: u64,
    raw_c2_len: u64,
    raw_cb3_bytes: u64,
    raw_cb4_bytes: u64,
    out: *mut IoctlLoadPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match plan_load(
        put_ptr,
        put_bytes,
        native_flag,
        raw_c2_len,
        raw_cb3_bytes,
        raw_cb4_bytes,
    ) {
        Ok(plan) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out = plan };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_plan_load_batch(
    raw_count: u64,
    put_ptr: u64,
    put_bytes: u32,
    raw_cb3_bytes: u64,
    raw_cb4_bytes: u64,
    out: *mut IoctlLoadBatchPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match plan_load_batch(raw_count, put_ptr, put_bytes, raw_cb3_bytes, raw_cb4_bytes) {
        Ok(plan) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out = plan };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ioctl_validate_load_batch_item(
    text_off: u32,
    text_len: u32,
    c2_off: u32,
    c2_len: u32,
    blob_bytes: u32,
) -> u32 {
    validate_load_batch_item(text_off, text_len, c2_off, c2_len, blob_bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_validate_prog_id(
    raw_id: u64,
    out_slot_0based: *mut u32,
) -> u32 {
    if out_slot_0based.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match check_1based_handle(raw_id, GCL6_MAX_PROGS) {
        Ok(slot) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out_slot_0based = slot };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_validate_unload_batch(
    put_ptr: u64,
    put_bytes: u32,
    out_count: *mut u32,
) -> u32 {
    if out_count.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match validate_unload_batch(put_ptr, put_bytes) {
        Ok(count) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out_count = count };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ioctl_validate_cb_upload(
    slot: u32,
    put_ptr: u64,
    put_bytes: u32,
) -> u32 {
    validate_cb_upload(slot, put_ptr, put_bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_plan_graph_op(
    opcode: u64,
    hdr2: u64,
    hdr3: u64,
    put_ptr: u64,
    put_bytes: u32,
    out: *mut IoctlGraphPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match plan_graph_op(opcode, hdr2, hdr3, put_ptr, put_bytes) {
        Ok(plan) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out = plan };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_validate_graph_handle(
    raw_handle: u64,
    out_slot_0based: *mut u32,
) -> u32 {
    if out_slot_0based.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match check_1based_handle(raw_handle, GCL6_MAX_GRAPHS) {
        Ok(slot) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out_slot_0based = slot };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ioctl_validate_pin_user(uaddr: u64, len: u64) -> u32 {
    if uaddr != 0 && (GCL6_PIN_USER_MIN_BYTES..=GCL6_PIN_USER_MAX_BYTES).contains(&len) {
        GCL_RS_IOCTL_OK
    } else {
        GCL_RS_IOCTL_ERR_INVALID_PARAM
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_plan_pin_uva(
    uaddr: u64,
    raw_len_flags: u64,
    out: *mut IoctlPinUvaPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match plan_pin_uva(uaddr, raw_len_flags) {
        Ok(plan) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out = plan };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_validate_media_submit(
    put_ptr: u64,
    put_bytes: u32,
    out_word_count: *mut u32,
) -> u32 {
    if out_word_count.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    if put_ptr == 0
        || !(GCL6_MEDIA_MIN_BYTES..=GCL6_MEDIA_MAX_BYTES).contains(&put_bytes)
        || (put_bytes & 3) != 0
    {
        return GCL_RS_IOCTL_ERR_INVALID_PARAM;
    }
    // SAFETY: Non-null output pointer supplied by caller.
    unsafe { *out_word_count = put_bytes >> 2 };
    GCL_RS_IOCTL_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ioctl_validate_tex_set(put_ptr: u64, put_bytes: u32) -> u32 {
    if put_ptr != 0 && put_bytes >= GCL6_TEX_MIN_BYTES {
        GCL_RS_IOCTL_OK
    } else {
        GCL_RS_IOCTL_ERR_INVALID_PARAM
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_validate_rm_control(
    raw_bytes: u64,
    put_ptr: u64,
    put_bytes: u32,
    out_rm_bytes: *mut u32,
) -> u32 {
    if out_rm_bytes.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    if raw_bytes > GCL6_RM_MAX_PARAMS {
        return GCL_RS_IOCTL_ERR_OUT_OF_RANGE;
    }
    let rm_bytes = raw_bytes as u32;
    if rm_bytes > 0 && (put_ptr == 0 || put_bytes < rm_bytes) {
        return GCL_RS_IOCTL_ERR_INVALID_PARAM;
    }
    // SAFETY: Non-null output pointer supplied by caller.
    unsafe { *out_rm_bytes = rm_bytes };
    GCL_RS_IOCTL_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_plan_alloc_vram(
    req_bytes: u64,
    flags: u64,
    hw_ready: u32,
    vram_ready: u32,
    has_dma_enabler: u32,
    vram_free_base: u64,
    vram_free_limit: u64,
    out: *mut IoctlAllocVramPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match plan_alloc_vram(
        req_bytes,
        flags,
        hw_ready != 0,
        vram_ready != 0,
        has_dma_enabler != 0,
        vram_free_base,
        vram_free_limit,
    ) {
        Ok(plan) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out = plan };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ioctl_vram_pool_fits(
    pool_off: u64,
    alen: u64,
    total_vram: u64,
) -> u32 {
    u32::from(pool_off.checked_add(alen).is_some_and(|end| end <= total_vram))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_vmm_bytes_to_pages(
    size_bytes: u64,
    out_pages: *mut u32,
) -> u32 {
    if out_pages.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match vmm_bytes_to_pages(size_bytes) {
        Ok(pages) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out_pages = pages };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_validate_vmm_phys_handle(
    raw_handle: u64,
    out_slot_0based: *mut u32,
) -> u32 {
    if out_slot_0based.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match check_1based_handle(raw_handle, GCL6_MAX_VMM_PHYS) {
        Ok(slot) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out_slot_0based = slot };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_plan_mmio_view(
    phys_addr: u64,
    bytes: usize,
    bar0_pa: u64,
    bar0_len: usize,
    out: *mut IoctlMmioViewPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match plan_mmio_view(phys_addr, bytes, bar0_pa, bar0_len) {
        Ok(plan) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out = plan };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_validate_launch_req(
    input_len: usize,
    magic: u64,
    prog_id: u32,
    out_slot_0based: *mut u32,
) -> u32 {
    if out_slot_0based.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    if input_len < GCL6_LAUNCH_EX_BYTES {
        return GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL;
    }
    if magic != GCL6_MAGIC {
        return GCL_RS_IOCTL_ERR_INVALID_MAGIC;
    }
    match check_1based_handle(u64::from(prog_id), GCL6_MAX_PROGS) {
        Ok(slot) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out_slot_0based = slot };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ioctl_clamp_launch_param_bytes(param_bytes: u32) -> u32 {
    if param_bytes <= GCL6_LAUNCH_PARAM_MAX_BYTES {
        param_bytes
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_plan_launch_batch(
    input_len: usize,
    magic: u64,
    count: u32,
    pad: u32,
    out: *mut IoctlLaunchBatchPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match plan_launch_batch(input_len, magic, count, pad) {
        Ok(plan) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out = plan };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ioctl_plan_vram_xfer(
    input_len: usize,
    magic: u64,
    buf_id: u32,
    is_write: u32,
    offset: u64,
    len: u64,
    user_ptr: u64,
    buf_used: u32,
    buf_is_gpu_vram: u32,
    buf_has_chunks: u32,
    buf_len: u64,
    has_xfer_cpu: u32,
    out: *mut IoctlXferPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_IOCTL_ERR_NULL;
    }
    match plan_vram_xfer(
        input_len,
        magic,
        buf_id,
        is_write,
        offset,
        len,
        user_ptr,
        buf_used != 0,
        buf_is_gpu_vram != 0,
        buf_has_chunks != 0,
        buf_len,
        has_xfer_cpu != 0,
    ) {
        Ok(plan) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe { *out = plan };
            GCL_RS_IOCTL_OK
        }
        Err(rc) => {
            // SAFETY: Non-null output pointer supplied by caller.
            unsafe {
                *out = IoctlXferPlan {
                    kind: GCL_RS_XFER_KIND_INVALID,
                    ..IoctlXferPlan::default()
                };
            }
            rc
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn req_pkt_and_preprocess_classification() {
        assert_eq!(
            gcl_rs_ioctl_validate_req_pkt(GCL6_REQ_PKT_BYTES, 0x1000, 64, 0x2000, 64),
            GCL_RS_IOCTL_OK
        );
        assert_eq!(
            gcl_rs_ioctl_validate_req_pkt(GCL6_REQ_PKT_BYTES - 1, 0x1000, 64, 0x2000, 64),
            GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL
        );
        assert_eq!(
            gcl_rs_ioctl_validate_req_pkt(GCL6_REQ_PKT_BYTES, 0, 64, 0x2000, 64),
            GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL
        );
        assert_eq!(
            gcl_rs_ioctl_validate_req_pkt(GCL6_REQ_PKT_BYTES, 0x1000, 63, 0x2000, 64),
            GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL
        );
        assert_eq!(
            gcl_rs_ioctl_validate_req_pkt(GCL6_REQ_PKT_BYTES, 0x1000, 64, 0, 64),
            GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL
        );
        assert_eq!(
            gcl_rs_ioctl_validate_req_pkt(GCL6_REQ_PKT_BYTES, 0x1000, 64, 0x2000, 63),
            GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL
        );

        // Preprocess eligibility
        assert_eq!(
            gcl_rs_ioctl_classify_preprocess_req(1, 48, 1, 1, 1, 1, 0x1000, 64, 0x2000, 64),
            1
        );
        assert_eq!(
            gcl_rs_ioctl_classify_preprocess_req(0, 48, 1, 1, 1, 1, 0x1000, 64, 0x2000, 64),
            0
        );
        assert_eq!(
            gcl_rs_ioctl_classify_preprocess_req(1, 48, 0, 1, 1, 1, 0x1000, 64, 0x2000, 64),
            0
        );
        assert_eq!(
            gcl_rs_ioctl_classify_preprocess_req(1, 48, 1, 0, 1, 1, 0x1000, 64, 0x2000, 64),
            0
        );
        assert_eq!(
            gcl_rs_ioctl_classify_preprocess_req(1, 48, 1, 1, 0, 1, 0x1000, 64, 0x2000, 64),
            0
        );
        assert_eq!(
            gcl_rs_ioctl_classify_preprocess_req(1, 48, 1, 1, 1, 0, 0x1000, 64, 0x2000, 64),
            0
        );

        let boot0_hdr = [GCL6_MAGIC, GCL6_OP_READ_BOOT0, 0, 0, 0, 0, 0, 0];
        let mem_hdr = [GCL6_MAGIC, GCL6_OP_MEM_INFO, 0, 0, 0, 0, 0, 0];
        let other_hdr = [GCL6_MAGIC, 22, 0, 0, 0, 0, 0, 0];
        let bad_magic = [0x1234, GCL6_OP_READ_BOOT0, 0, 0, 0, 0, 0, 0];

        unsafe {
            assert_eq!(gcl_rs_ioctl_validate_req_hdr(boot0_hdr.as_ptr()), GCL_RS_IOCTL_OK);
            assert_eq!(
                gcl_rs_ioctl_validate_req_hdr(bad_magic.as_ptr()),
                GCL_RS_IOCTL_ERR_INVALID_MAGIC
            );
            assert_eq!(gcl_rs_ioctl_validate_req_hdr(core::ptr::null()), GCL_RS_IOCTL_ERR_NULL);

            assert_eq!(
                gcl_rs_ioctl_classify_preprocess_op(boot0_hdr.as_ptr()),
                GCL_RS_IOCTL_PREPROC_READ_BOOT0
            );
            assert_eq!(
                gcl_rs_ioctl_classify_preprocess_op(mem_hdr.as_ptr()),
                GCL_RS_IOCTL_PREPROC_MEM_INFO
            );
            assert_eq!(
                gcl_rs_ioctl_classify_preprocess_op(other_hdr.as_ptr()),
                GCL_RS_IOCTL_PREPROC_NONE
            );
            assert_eq!(
                gcl_rs_ioctl_classify_preprocess_op(bad_magic.as_ptr()),
                GCL_RS_IOCTL_PREPROC_NONE
            );
            assert_eq!(
                gcl_rs_ioctl_classify_preprocess_op(core::ptr::null()),
                GCL_RS_IOCTL_PREPROC_NONE
            );
        }
    }

    #[test]
    fn reply_packers_and_null_guards() {
        let mut rep = [0xAAAAu64; 8];
        unsafe {
            assert_eq!(
                gcl_rs_ioctl_pack_reply_hdr(rep.as_mut_ptr(), GCL6_OP_READ_BOOT0),
                GCL_RS_IOCTL_OK
            );
            assert_eq!(rep, [1, GCL6_OP_READ_BOOT0, 0, 0, 0, 0, 0, 0]);

            assert_eq!(
                gcl_rs_ioctl_pack_boot0_reply(
                    rep.as_mut_ptr(),
                    0x1720_00a1,
                    0x2204_10de,
                    82,
                    6 * 1024 * 1024,
                    384,
                    0x0007_0029
                ),
                GCL_RS_IOCTL_OK
            );
            assert_eq!(rep[2], 0x1720_00a1);
            assert_eq!(rep[3], 0x2204_10de);
            assert_eq!(rep[4], 82);
            assert_eq!(rep[5], 6 * 1024 * 1024);
            assert_eq!(rep[6], 384);
            assert_eq!(rep[7], 0x0007_0029);

            assert_eq!(
                gcl_rs_ioctl_pack_mem_info_reply(rep.as_mut_ptr(), 24 << 30, 1, 20 << 30, 5 << 30),
                GCL_RS_IOCTL_OK
            );
            assert_eq!(rep[2], 24 << 30);
            assert_eq!(rep[3], 20 << 30);

            assert_eq!(
                gcl_rs_ioctl_pack_mem_info_reply(rep.as_mut_ptr(), 24 << 30, 0, 0, 5 << 30),
                GCL_RS_IOCTL_OK
            );
            assert_eq!(rep[3], 19 << 30);

            // Saturating underflow protection when pool_off > total_vram
            assert_eq!(
                gcl_rs_ioctl_pack_mem_info_reply(rep.as_mut_ptr(), 100, 0, 0, 200),
                GCL_RS_IOCTL_OK
            );
            assert_eq!(rep[3], 0);

            // Null & misaligned guards
            assert_eq!(gcl_rs_ioctl_pack_reply_hdr(core::ptr::null_mut(), 1), GCL_RS_IOCTL_ERR_NULL);
            assert_eq!(
                gcl_rs_ioctl_pack_boot0_reply(core::ptr::null_mut(), 0, 0, 0, 0, 0, 0),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_pack_mem_info_reply(core::ptr::null_mut(), 0, 0, 0, 0),
                GCL_RS_IOCTL_ERR_NULL
            );
        }
    }

    #[test]
    fn load_and_load_batch_validation() {
        let p = plan_load(0x1000, 4096, 1, 512, 1024, 70000).unwrap();
        assert_eq!(p.text_len, 3584);
        assert_eq!(p.c2_len, 512);
        assert_eq!(p.cb3_bytes, 1024);
        assert_eq!(p.cb4_bytes, 0);
        assert_eq!(p.is_native, 1);

        assert_eq!(plan_load(0, 4096, 1, 0, 0, 0), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(plan_load(0x1000, 0, 1, 0, 0, 0), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(
            plan_load(0x1000, GCL6_PROG_ALLOC_BYTES + 1, 1, 0, 0, 0),
            Err(GCL_RS_IOCTL_ERR_INVALID_PARAM)
        );
        assert_eq!(plan_load(0x1000, 512, 1, 512, 0, 0), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(
            plan_load(0x1000, 100_000, 1, u64::from(GCL6_CB2_MAX_BYTES) + 1, 0, 0),
            Err(GCL_RS_IOCTL_ERR_INVALID_PARAM)
        );

        let bp = plan_load_batch(4, 0x1000, 4096, 65536, 65537).unwrap();
        assert_eq!(bp.count, 4);
        assert_eq!(bp.table_bytes, 160);
        assert_eq!(bp.cb3_bytes, 65536);
        assert_eq!(bp.cb4_bytes, 0);

        assert_eq!(plan_load_batch(0, 0x1000, 4096, 0, 0), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(plan_load_batch(65, 0x1000, 4096, 0, 0), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(plan_load_batch(2, 0x1000, 80, 0, 0), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(
            plan_load_batch(1, 0x1000, GCL6_LOAD_BATCH_MAX_BLOB_BYTES + 1, 0, 0),
            Err(GCL_RS_IOCTL_ERR_INVALID_PARAM)
        );

        assert_eq!(validate_load_batch_item(40, 128, 168, 32, 200), GCL_RS_IOCTL_OK);
        assert_eq!(validate_load_batch_item(40, 0, 0, 0, 200), GCL_RS_IOCTL_ERR_INVALID_PARAM);
        assert_eq!(
            validate_load_batch_item(40, GCL6_CODE_MAX_BYTES + 1, 0, 0, u32::MAX),
            GCL_RS_IOCTL_ERR_INVALID_PARAM
        );
        assert_eq!(validate_load_batch_item(100, 101, 0, 0, 200), GCL_RS_IOCTL_ERR_OUT_OF_RANGE);
        assert_eq!(validate_load_batch_item(40, 60, 190, 20, 200), GCL_RS_IOCTL_ERR_OUT_OF_RANGE);
        assert_eq!(validate_load_batch_item(40, 60, u32::MAX, 0, 200), GCL_RS_IOCTL_OK);
    }

    #[test]
    fn unload_batch_and_cb_bounds() {
        assert_eq!(validate_unload_batch(0x1000, 8), Ok(1));
        assert_eq!(validate_unload_batch(0x1000, 1024 * 8), Ok(1024));
        assert_eq!(validate_unload_batch(0, 8), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(validate_unload_batch(0x1000, 12), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(validate_unload_batch(0x1000, 0), Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE));
        assert_eq!(validate_unload_batch(0x1000, 1025 * 8), Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE));

        assert_eq!(validate_cb_upload(3, 0x1000, 1), GCL_RS_IOCTL_OK);
        assert_eq!(validate_cb_upload(3, 0x1000, 65536), GCL_RS_IOCTL_OK);
        assert_eq!(validate_cb_upload(4, 0x1000, 65536), GCL_RS_IOCTL_OK);
        assert_eq!(validate_cb_upload(3, 0x1000, 65537), GCL_RS_IOCTL_ERR_INVALID_PARAM);
        assert_eq!(validate_cb_upload(4, 0, 64), GCL_RS_IOCTL_ERR_INVALID_PARAM);
        assert_eq!(validate_cb_upload(2, 0x1000, 64), GCL_RS_IOCTL_ERR_INVALID_PARAM);
    }

    #[test]
    fn graph_pin_media_tex_rm_validators() {
        let gp = plan_graph_op(GCL6_OP_GRAPH_BUILD, 2, 0, 0x1000, (2 * GCL6_LAUNCH_EX_BYTES) as u32)
            .unwrap();
        assert_eq!(gp.is_update, 0);
        assert_eq!(gp.in_handle, 0);
        assert_eq!(gp.count, 2);
        assert_eq!(gp.items_bytes, 2 * GCL6_LAUNCH_EX_BYTES as u64);

        let gup = plan_graph_op(
            GCL6_OP_GRAPH_UPDATE,
            7,
            3,
            0x1000,
            (3 * GCL6_LAUNCH_EX_BYTES) as u32,
        )
        .unwrap();
        assert_eq!(gup.is_update, 1);
        assert_eq!(gup.in_handle, 7);
        assert_eq!(gup.count, 3);

        assert_eq!(
            plan_graph_op(GCL6_OP_GRAPH_BUILD, 1, 0, 0x1000, 65536),
            Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
        );
        assert_eq!(
            plan_graph_op(GCL6_OP_GRAPH_BUILD, 2049, 0, 0x1000, u32::MAX),
            Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
        );
        assert_eq!(
            plan_graph_op(GCL6_OP_GRAPH_BUILD, 2, 0, 0x1000, (2 * GCL6_LAUNCH_EX_BYTES - 1) as u32),
            Err(GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL)
        );

        assert_eq!(gcl_rs_ioctl_validate_pin_user(0x1000, 4096), GCL_RS_IOCTL_OK);
        assert_eq!(gcl_rs_ioctl_validate_pin_user(0x1000, 64 << 20), GCL_RS_IOCTL_OK);
        assert_eq!(gcl_rs_ioctl_validate_pin_user(0, 4096), GCL_RS_IOCTL_ERR_INVALID_PARAM);
        assert_eq!(gcl_rs_ioctl_validate_pin_user(0x1000, 4095), GCL_RS_IOCTL_ERR_INVALID_PARAM);
        assert_eq!(
            gcl_rs_ioctl_validate_pin_user(0x1000, (64 << 20) + 1),
            GCL_RS_IOCTL_ERR_INVALID_PARAM
        );

        let uva = plan_pin_uva(0x1234_5678, (1u64 << 63) | 5000).unwrap();
        assert_eq!(uva.cached_pin, 1);
        assert_eq!(uva.base, 0x1234_5000);
        assert_eq!(uva.page_off, 0x678);
        assert_eq!(uva.total_bytes, 8192);
        assert_eq!(uva.total_pages, 2);

        assert_eq!(plan_pin_uva(0, 4096), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(plan_pin_uva(0x1000, 1u64 << 63), Err(GCL_RS_IOCTL_ERR_INVALID_PARAM));
        assert_eq!(
            plan_pin_uva(0x1000, GCL6_UVA_MAX_TOTAL_BYTES + 1),
            Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
        );
        assert_eq!(
            plan_pin_uva(0x1FFF, !(1u64 << 63)),
            Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
        );

        let mut wc = 0u32;
        let mut rm = 0u32;
        unsafe {
            assert_eq!(gcl_rs_ioctl_validate_media_submit(0x1000, 16, &mut wc), GCL_RS_IOCTL_OK);
            assert_eq!(wc, 4);
            assert_eq!(
                gcl_rs_ioctl_validate_media_submit(0x1000, 6, &mut wc),
                GCL_RS_IOCTL_ERR_INVALID_PARAM
            );
            assert_eq!(
                gcl_rs_ioctl_validate_media_submit(0x1000, 2052, &mut wc),
                GCL_RS_IOCTL_ERR_INVALID_PARAM
            );
            assert_eq!(
                gcl_rs_ioctl_validate_media_submit(0x1000, 16, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );

            assert_eq!(gcl_rs_ioctl_validate_tex_set(0x1000, 64), GCL_RS_IOCTL_OK);
            assert_eq!(gcl_rs_ioctl_validate_tex_set(0x1000, 63), GCL_RS_IOCTL_ERR_INVALID_PARAM);

            assert_eq!(gcl_rs_ioctl_validate_rm_control(0, 0, 0, &mut rm), GCL_RS_IOCTL_OK);
            assert_eq!(rm, 0);
            assert_eq!(
                gcl_rs_ioctl_validate_rm_control(GCL6_RM_MAX_PARAMS, 0x1000, 90112, &mut rm),
                GCL_RS_IOCTL_OK
            );
            assert_eq!(rm, 90112);
            assert_eq!(
                gcl_rs_ioctl_validate_rm_control(GCL6_RM_MAX_PARAMS + 1, 0x1000, 100000, &mut rm),
                GCL_RS_IOCTL_ERR_OUT_OF_RANGE
            );
            assert_eq!(
                gcl_rs_ioctl_validate_rm_control(64, 0, 64, &mut rm),
                GCL_RS_IOCTL_ERR_INVALID_PARAM
            );
        }
    }

    #[test]
    fn alloc_vram_vmm_and_mmio_view_alignment() {
        let av = plan_alloc_vram(5000, 3, true, true, true, 0x1000_0000, 0x2000_0000).unwrap();
        assert_eq!(av.aligned_len, 8192);
        assert_eq!(av.prefer_bar1, 1);
        assert_eq!(av.force_multi_gpu, 1);
        assert_eq!(av.try_gpu_vram, 1);
        assert_eq!(av.try_sysmem, 1);
        assert_eq!(av.sysmem_pages, 2);
        assert_eq!(av.sysmem_chunks, 1);

        // Overflow guard on req_bytes
        assert_eq!(
            plan_alloc_vram(u64::MAX, 0, true, true, true, 0, 1 << 30),
            Err(GCL_RS_IOCTL_ERR_OVERFLOW)
        );
        // Zero size -> aligned_len 0, neither gpu_vram nor sysmem
        let z = plan_alloc_vram(0, 0, true, true, true, 0, 1 << 30).unwrap();
        assert_eq!(z.aligned_len, 0);
        assert_eq!(z.try_gpu_vram, 0);
        assert_eq!(z.try_sysmem, 0);

        assert_eq!(gcl_rs_ioctl_vram_pool_fits(100, 50, 150), 1);
        assert_eq!(gcl_rs_ioctl_vram_pool_fits(100, 51, 150), 0);
        assert_eq!(gcl_rs_ioctl_vram_pool_fits(u64::MAX, 1, u64::MAX), 0);

        assert_eq!(vmm_bytes_to_pages(0), Ok(0));
        assert_eq!(vmm_bytes_to_pages(1), Ok(1));
        assert_eq!(vmm_bytes_to_pages(4096), Ok(1));
        assert_eq!(vmm_bytes_to_pages(4097), Ok(2));
        assert_eq!(vmm_bytes_to_pages(u64::MAX), Err(GCL_RS_IOCTL_ERR_OVERFLOW));
        assert_eq!(
            vmm_bytes_to_pages((u64::from(u32::MAX) + 1) * 4096),
            Err(GCL_RS_IOCTL_ERR_OVERFLOW)
        );

        // MMIO view: 64 KiB aligned path
        let mv = plan_mmio_view(0xF001_2000, 4096, 0xF000_0000, 0x0100_0000).unwrap();
        assert_eq!(mv.aligned_pa, 0xF001_0000);
        assert_eq!(mv.offset_in_view, 0x2000);
        assert_eq!(mv.view_size, 0x3000);

        // MMIO view: fallback to 4 KiB when BAR0 is only 4 KiB aligned
        let mv4k = plan_mmio_view(0xF000_2000, 4096, 0xF000_1000, 0x4000).unwrap();
        assert_eq!(mv4k.aligned_pa, 0xF000_2000);
        assert_eq!(mv4k.offset_in_view, 0);
        assert_eq!(mv4k.view_size, 4096);

        // MMIO view: out of range
        assert_eq!(
            plan_mmio_view(0xF000_0000, 0x5000, 0xF000_0000, 0x4000),
            Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
        );
    }

    #[test]
    fn launch_and_vram_xfer_planners() {
        let mut slot = 0u32;
        unsafe {
            assert_eq!(
                gcl_rs_ioctl_validate_launch_req(GCL6_LAUNCH_EX_BYTES, GCL6_MAGIC, 1, &mut slot),
                GCL_RS_IOCTL_OK
            );
            assert_eq!(slot, 0);
            assert_eq!(
                gcl_rs_ioctl_validate_launch_req(
                    GCL6_LAUNCH_EX_BYTES - 1,
                    GCL6_MAGIC,
                    1,
                    &mut slot
                ),
                GCL_RS_IOCTL_ERR_BUFFER_TOO_SMALL
            );
            assert_eq!(
                gcl_rs_ioctl_validate_launch_req(GCL6_LAUNCH_EX_BYTES, 0, 1, &mut slot),
                GCL_RS_IOCTL_ERR_INVALID_MAGIC
            );
            assert_eq!(
                gcl_rs_ioctl_validate_launch_req(GCL6_LAUNCH_EX_BYTES, GCL6_MAGIC, 0, &mut slot),
                GCL_RS_IOCTL_ERR_OUT_OF_RANGE
            );
            assert_eq!(
                gcl_rs_ioctl_validate_launch_req(
                    GCL6_LAUNCH_EX_BYTES,
                    GCL6_MAGIC,
                    16385,
                    &mut slot
                ),
                GCL_RS_IOCTL_ERR_OUT_OF_RANGE
            );
            assert_eq!(
                gcl_rs_ioctl_validate_launch_req(
                    GCL6_LAUNCH_EX_BYTES,
                    GCL6_MAGIC,
                    1,
                    core::ptr::null_mut()
                ),
                GCL_RS_IOCTL_ERR_NULL
            );
        }
        assert_eq!(gcl_rs_ioctl_clamp_launch_param_bytes(128), 128);
        assert_eq!(gcl_rs_ioctl_clamp_launch_param_bytes(4096), 4096);
        assert_eq!(gcl_rs_ioctl_clamp_launch_param_bytes(4097), 0);

        let lb = plan_launch_batch(GCL6_LAUNCH_BATCH_BYTES, GCL6_MAGIC, 8, 1).unwrap();
        assert_eq!(lb.count, 8);
        assert_eq!(lb.is_sync, 1);
        assert_eq!(lb.items_bytes, 8 * GCL6_LAUNCH_EX_BYTES as u64);
        assert_eq!(
            plan_launch_batch(GCL6_LAUNCH_BATCH_BYTES, GCL6_MAGIC, 0, 0),
            Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
        );
        assert_eq!(
            plan_launch_batch(GCL6_LAUNCH_BATCH_BYTES, GCL6_MAGIC, 65, 0),
            Err(GCL_RS_IOCTL_ERR_OUT_OF_RANGE)
        );

        // VRAM XFER: D2D batch (mode 9) does not require buf_id
        let x9 = plan_vram_xfer(48, GCL6_MAGIC, 0, 9, 0, 10, 0x1000, false, false, false, 0, false)
            .unwrap();
        assert_eq!(x9.kind, GCL_RS_XFER_KIND_D2D_BATCH);
        assert_eq!(x9.requires_buf, 0);
        assert_eq!(x9.copy_bytes, 240);
        assert_eq!(x9.needs_wait_pending, 1);

        // VRAM XFER: mode 10 with len == 32 -> D2D_2D
        let x10 = plan_vram_xfer(48, GCL6_MAGIC, 0, 10, 0, 32, 0x1000, false, false, false, 0, false)
            .unwrap();
        assert_eq!(x10.kind, GCL_RS_XFER_KIND_D2D_2D);
        assert_eq!(x10.copy_bytes, 32);

        // VRAM XFER: mode 10 with len != 32 and active GPU VRAM buf -> HOST_GPU_VRAM
        let x10_host = plan_vram_xfer(
            48, GCL6_MAGIC, 1, 10, 16, 100, 0x1000, true, true, false, 80, false,
        )
        .unwrap();
        assert_eq!(x10_host.kind, GCL_RS_XFER_KIND_HOST_GPU_VRAM);
        assert_eq!(x10_host.copy_bytes, 64); // clamped to 80 - 16
        assert_eq!(x10_host.is_write_dir, 0);
        assert_eq!(x10_host.bumps_seq, 1);

        // VRAM XFER: async mode 7 does not wait pending
        let x7 = plan_vram_xfer(48, GCL6_MAGIC, 1, 7, 0, 4096, 0x2000, true, true, false, 8192, false)
            .unwrap();
        assert_eq!(x7.kind, GCL_RS_XFER_KIND_ASYNC_UVA_TO_VRAM);
        assert_eq!(x7.needs_wait_pending, 0);

        // VRAM XFER: missing required buffer rejected
        assert_eq!(
            plan_vram_xfer(48, GCL6_MAGIC, 1, 1, 0, 64, 0x1000, false, false, false, 0, false),
            Err(GCL_RS_IOCTL_ERR_INVALID_PARAM)
        );
    }

    #[test]
    fn ffi_null_pointer_guards() {
        unsafe {
            assert_eq!(
                gcl_rs_ioctl_plan_load(0x1000, 64, 1, 0, 0, 0, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_plan_load_batch(1, 0x1000, 128, 0, 0, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_validate_prog_id(1, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_validate_unload_batch(0x1000, 8, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_plan_graph_op(
                    GCL6_OP_GRAPH_BUILD,
                    2,
                    0,
                    0x1000,
                    16384,
                    core::ptr::null_mut()
                ),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_validate_graph_handle(1, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_plan_pin_uva(0x1000, 4096, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_validate_rm_control(0, 0, 0, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_plan_alloc_vram(4096, 0, 1, 1, 1, 0, 1 << 20, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_vmm_bytes_to_pages(4096, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_validate_vmm_phys_handle(1, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_plan_mmio_view(
                    0x1000,
                    4096,
                    0x1000,
                    8192,
                    core::ptr::null_mut()
                ),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_plan_launch_batch(56, GCL6_MAGIC, 1, 0, core::ptr::null_mut()),
                GCL_RS_IOCTL_ERR_NULL
            );
            assert_eq!(
                gcl_rs_ioctl_plan_vram_xfer(
                    48,
                    GCL6_MAGIC,
                    0,
                    4,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    core::ptr::null_mut()
                ),
                GCL_RS_IOCTL_ERR_NULL
            );
        }
    }
}
