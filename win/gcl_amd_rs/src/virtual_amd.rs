//! Virtual AMD RDNA3 / RDNA4 / CDNA3 (MI300X / MI300A / MI325X) hardware emulator
//! implementing [`AmdBackend`].
//!
//! Exercises the freestanding `no_std` hardware control layer (`kernel/amd_gfx.rs`):
//! - 4-level (48-bit) GPUVM page tables (`PDB2 -> PDB1 -> PDB0 -> PT`) with 1G/2M/64K/4K PTEs
//! - Sparse on-demand 4 KiB physical memory supporting 192–256 GiB virtual VRAM
//! - HSA AQL user-mode queue rings (`read_dispatch_id` / `write_dispatch_id` + doorbell)
//! - PM4 Type-3 `RELEASE_MEM` EOP fences & SDMA v5/v6 `COPY` (>4 MiB chunked), `CONST_FILL`, `FENCE`

#[path = "../../../kernel/amd_gfx.rs"]
pub mod amd_gfx;

use std::collections::BTreeMap;

use amd_gfx::{
    AMD_MTYPE_CC, AMD_MTYPE_RW, AMD_PAGE_SHIFT_1G, AMD_PAGE_SHIFT_2M, AMD_PAGE_SHIFT_4K,
    AMD_PAGE_SHIFT_64K, AQL_PACKET_DWORDS, AmdAqlDispatchSpec, AmdDeviceCapabilities,
    GpuvmIndices, MAX_SDMA_COPY_BYTES, PM4_DATA_SEL_SEND_64, PM4_EVENT_BOTTOM_OF_PIPE_TS,
    PM4_RELEASE_MEM_DWORDS, SDMA_CONST_FILL_DWORDS, SDMA_COPY_DWORDS, SDMA_FENCE_DWORDS,
    amd_decode_aql_kernel_dispatch, amd_decode_pte, amd_emit_aql_barrier_and,
    amd_emit_aql_kernel_dispatch, amd_emit_pm4_release_mem, amd_emit_sdma_const_fill,
    amd_emit_sdma_copy_chunked, amd_emit_sdma_fence, amd_encode_pte,
};

use crate::hip_hsa::{
    AmdBackend, AmdDeviceDescriptor, GIB, HIP_DEVICE_P2P_ACCESS, HIP_DEVICE_P2P_ATOMICS,
    HIP_DEVICE_P2P_XGMI, HipDeviceProp, HipResult, HsaAqlQueueDesc, RecordedAmdOp,
};
use crate::hsaco::HsacoModule;

const PAGE_4K: u64 = 1 << AMD_PAGE_SHIFT_4K;
const PAGE_64K: u64 = 1 << AMD_PAGE_SHIFT_64K;
const PAGE_2M: u64 = 1 << AMD_PAGE_SHIFT_2M;
const PAGE_1G: u64 = 1 << AMD_PAGE_SHIFT_1G;

const SCRATCH_APERTURE_SIZE: u64 = 0x10_0000; // 1 MiB per device
const SCRATCH_KERNARG_OFFSET: u64 = 0x1_0000;
const SCRATCH_SIGNAL_OFFSET: u64 = 0x8_0000;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

fn align_up_u64(val: u64, align: u64) -> Result<u64, HipResult> {
    let mask = align - 1;
    val.checked_add(mask)
        .map(|v| v & !mask)
        .ok_or(HipResult::ErrorOutOfMemory)
}

/// Telemetry counters recorded by [`VirtualAmdBackend`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VirtualAmdStats {
    pub aql_dispatches: u64,
    pub aql_barriers: u64,
    pub sdma_copies: u64,
    pub sdma_packets: u64,
    pub sdma_fills: u64,
    pub pm4_releases: u64,
    pub gpuvm_walks: u64,
    pub gpuvm_1g_pages: u64,
    pub gpuvm_2m_pages: u64,
    pub gpuvm_64k_pages: u64,
    pub gpuvm_4k_pages: u64,
    pub bytes_copied: u64,
    pub bytes_filled: u64,
    pub doorbell_rings: u64,
}

/// Sparse 4-level (48-bit) AMD GPUVM page table (`PDB2 -> PDB1 -> PDB0 -> PT`).
#[derive(Debug, Clone, Default)]
pub struct VirtualGpuvm {
    leaves_1g: BTreeMap<(u16, u16), u64>,
    leaves_2m: BTreeMap<(u16, u16, u16), u64>,
    leaves_64k: BTreeMap<(u16, u16, u16, u16), u64>,
    leaves_4k: BTreeMap<(u16, u16, u16, u16), u64>,
}

impl VirtualGpuvm {
    pub fn map_range(
        &mut self,
        va: u64,
        phys_base: u64,
        size: u64,
        is_system: bool,
        coherent: bool,
        writable: bool,
        stats: &mut VirtualAmdStats,
    ) -> Result<(), HipResult> {
        let aligned_size = align_up_u64(size, PAGE_4K)?;
        let mtype = if coherent { AMD_MTYPE_CC } else { AMD_MTYPE_RW };
        let mut off = 0u64;
        while off < aligned_size {
            let cur_va = va.checked_add(off).ok_or(HipResult::ErrorOutOfMemory)?;
            let cur_pa = phys_base
                .checked_add(off)
                .ok_or(HipResult::ErrorOutOfMemory)?;
            let rem = aligned_size - off;
            let idx = GpuvmIndices::from_va(cur_va);

            if rem >= PAGE_1G && (cur_va & (PAGE_1G - 1)) == 0 && (cur_pa & (PAGE_1G - 1)) == 0 {
                let pte = amd_encode_pte(
                    cur_pa,
                    is_system,
                    coherent,
                    true,
                    true,
                    writable,
                    AMD_PAGE_SHIFT_1G,
                    mtype,
                );
                self.leaves_1g.insert((idx.pdb2, idx.pdb1), pte);
                stats.gpuvm_1g_pages += 1;
                off += PAGE_1G;
            } else if rem >= PAGE_2M
                && (cur_va & (PAGE_2M - 1)) == 0
                && (cur_pa & (PAGE_2M - 1)) == 0
            {
                let pte = amd_encode_pte(
                    cur_pa,
                    is_system,
                    coherent,
                    true,
                    true,
                    writable,
                    AMD_PAGE_SHIFT_2M,
                    mtype,
                );
                self.leaves_2m.insert((idx.pdb2, idx.pdb1, idx.pdb0), pte);
                stats.gpuvm_2m_pages += 1;
                off += PAGE_2M;
            } else if rem >= PAGE_64K
                && (cur_va & (PAGE_64K - 1)) == 0
                && (cur_pa & (PAGE_64K - 1)) == 0
            {
                let pte = amd_encode_pte(
                    cur_pa,
                    is_system,
                    coherent,
                    true,
                    true,
                    writable,
                    AMD_PAGE_SHIFT_64K,
                    mtype,
                );
                self.leaves_64k
                    .insert((idx.pdb2, idx.pdb1, idx.pdb0, idx.pt >> 4), pte);
                stats.gpuvm_64k_pages += 1;
                off += PAGE_64K;
            } else {
                let pte = amd_encode_pte(
                    cur_pa,
                    is_system,
                    coherent,
                    true,
                    true,
                    writable,
                    AMD_PAGE_SHIFT_4K,
                    mtype,
                );
                self.leaves_4k
                    .insert((idx.pdb2, idx.pdb1, idx.pdb0, idx.pt), pte);
                stats.gpuvm_4k_pages += 1;
                off += PAGE_4K;
            }
        }
        Ok(())
    }

    pub fn unmap_range(&mut self, va: u64, size: u64) {
        let Ok(aligned_size) = align_up_u64(size, PAGE_4K) else {
            return;
        };
        let mut off = 0u64;
        while off < aligned_size {
            let cur_va = va.wrapping_add(off);
            let rem = aligned_size - off;
            let idx = GpuvmIndices::from_va(cur_va);
            if rem >= PAGE_1G
                && (cur_va & (PAGE_1G - 1)) == 0
                && self.leaves_1g.remove(&(idx.pdb2, idx.pdb1)).is_some()
            {
                off += PAGE_1G;
            } else if rem >= PAGE_2M
                && (cur_va & (PAGE_2M - 1)) == 0
                && self
                    .leaves_2m
                    .remove(&(idx.pdb2, idx.pdb1, idx.pdb0))
                    .is_some()
            {
                off += PAGE_2M;
            } else if rem >= PAGE_64K
                && (cur_va & (PAGE_64K - 1)) == 0
                && self
                    .leaves_64k
                    .remove(&(idx.pdb2, idx.pdb1, idx.pdb0, idx.pt >> 4))
                    .is_some()
            {
                off += PAGE_64K;
            } else {
                self.leaves_4k
                    .remove(&(idx.pdb2, idx.pdb1, idx.pdb0, idx.pt));
                off += PAGE_4K;
            }
        }
    }

    /// Translate `va` through the 4-level GPUVM page table, returning
    /// `(phys_addr, contiguous_remaining_bytes)` up to the leaf PTE boundary.
    pub fn translate_with_span(
        &self,
        va: u64,
        require_write: bool,
    ) -> Result<(u64, u64), HipResult> {
        let idx = GpuvmIndices::from_va(va);
        if let Some(&pte) = self.leaves_1g.get(&(idx.pdb2, idx.pdb1)) {
            let dec = amd_decode_pte(pte, AMD_PAGE_SHIFT_1G);
            if !dec.valid || !dec.readable || (require_write && !dec.writable) {
                return Err(HipResult::ErrorInvalidValue);
            }
            let page_off = va & (PAGE_1G - 1);
            return Ok((dec.phys_addr | page_off, PAGE_1G - page_off));
        }
        if let Some(&pte) = self.leaves_2m.get(&(idx.pdb2, idx.pdb1, idx.pdb0)) {
            let dec = amd_decode_pte(pte, AMD_PAGE_SHIFT_2M);
            if !dec.valid || !dec.readable || (require_write && !dec.writable) {
                return Err(HipResult::ErrorInvalidValue);
            }
            let page_off = va & (PAGE_2M - 1);
            return Ok((dec.phys_addr | page_off, PAGE_2M - page_off));
        }
        if let Some(&pte) = self
            .leaves_64k
            .get(&(idx.pdb2, idx.pdb1, idx.pdb0, idx.pt >> 4))
        {
            let dec = amd_decode_pte(pte, AMD_PAGE_SHIFT_64K);
            if !dec.valid || !dec.readable || (require_write && !dec.writable) {
                return Err(HipResult::ErrorInvalidValue);
            }
            let page_off = va & (PAGE_64K - 1);
            return Ok((dec.phys_addr | page_off, PAGE_64K - page_off));
        }
        if let Some(&pte) = self.leaves_4k.get(&(idx.pdb2, idx.pdb1, idx.pdb0, idx.pt)) {
            let dec = amd_decode_pte(pte, AMD_PAGE_SHIFT_4K);
            if !dec.valid || !dec.readable || (require_write && !dec.writable) {
                return Err(HipResult::ErrorInvalidValue);
            }
            let page_off = va & (PAGE_4K - 1);
            return Ok((dec.phys_addr | page_off, PAGE_4K - page_off));
        }
        Err(HipResult::ErrorInvalidValue)
    }

    pub fn translate(&self, va: u64, require_write: bool) -> Result<u64, HipResult> {
        self.translate_with_span(va, require_write).map(|(pa, _)| pa)
    }
}

/// Sparse on-demand 4 KiB physical page backing (supports 192–256 GiB virtual VRAM).
#[derive(Debug, Clone, Default)]
pub struct SparsePhysMemory {
    pages: BTreeMap<u64, Box<[u8; 4096]>>,
}

impl SparsePhysMemory {
    pub fn read_bytes(&self, phys_addr: u64, out: &mut [u8]) {
        let mut off = 0usize;
        while off < out.len() {
            let cur_pa = phys_addr.wrapping_add(off as u64);
            let page_base = cur_pa & !(PAGE_4K - 1);
            let page_off = (cur_pa & (PAGE_4K - 1)) as usize;
            let chunk = (out.len() - off).min(4096 - page_off);
            if let Some(page) = self.pages.get(&page_base) {
                out[off..off + chunk].copy_from_slice(&page[page_off..page_off + chunk]);
            } else {
                out[off..off + chunk].fill(0);
            }
            off += chunk;
        }
    }

    pub fn write_bytes(&mut self, phys_addr: u64, data: &[u8]) {
        let mut off = 0usize;
        while off < data.len() {
            let cur_pa = phys_addr.wrapping_add(off as u64);
            let page_base = cur_pa & !(PAGE_4K - 1);
            let page_off = (cur_pa & (PAGE_4K - 1)) as usize;
            let chunk = (data.len() - off).min(4096 - page_off);
            let slice = &data[off..off + chunk];
            if slice.iter().all(|&b| b == 0) {
                if chunk == 4096 {
                    self.pages.remove(&page_base);
                } else if let Some(page) = self.pages.get_mut(&page_base) {
                    page[page_off..page_off + chunk].fill(0);
                    if page.iter().all(|&b| b == 0) {
                        self.pages.remove(&page_base);
                    }
                }
            } else {
                let page = self
                    .pages
                    .entry(page_base)
                    .or_insert_with(|| Box::new([0u8; 4096]));
                page[page_off..page_off + chunk].copy_from_slice(slice);
            }
            off += chunk;
        }
    }

    pub fn zero_range(&mut self, phys_addr: u64, size: u64) {
        if size == 0 {
            return;
        }
        let end = phys_addr.saturating_add(size);
        let first_page = phys_addr & !(PAGE_4K - 1);
        let last_page = end.saturating_sub(1) & !(PAGE_4K - 1);
        let keys: Vec<u64> = self
            .pages
            .range(first_page..=last_page)
            .map(|(&k, _)| k)
            .collect();
        for k in keys {
            let page_end = k.saturating_add(PAGE_4K);
            if k >= phys_addr && page_end <= end {
                self.pages.remove(&k);
            } else if let Some(page) = self.pages.get_mut(&k) {
                let s = phys_addr.saturating_sub(k) as usize;
                let e = (end.min(page_end) - k) as usize;
                if s < e {
                    page[s..e].fill(0);
                    if page.iter().all(|&b| b == 0) {
                        self.pages.remove(&k);
                    }
                }
            }
        }
    }

    /// Collect sorted, merged relative byte intervals `[start, end)` within `[0, seg_len)`
    /// where either `[src_pa, src_pa + seg_len)` or `[dst_pa, dst_pa + seg_len)` has
    /// populated 4 KiB pages.
    fn collect_active_copy_intervals(&self, src_pa: u64, dst_pa: u64, seg_len: u64) -> Vec<(u64, u64)> {
        if seg_len == 0 {
            return Vec::new();
        }
        let mut raw: Vec<(u64, u64)> = Vec::new();

        let src_end = src_pa.saturating_add(seg_len);
        let src_first = src_pa & !(PAGE_4K - 1);
        let src_last = src_end.saturating_sub(1) & !(PAGE_4K - 1);
        for (&page_pa, _) in self.pages.range(src_first..=src_last) {
            let s = page_pa.saturating_sub(src_pa);
            let e = page_pa
                .saturating_add(PAGE_4K)
                .saturating_sub(src_pa)
                .min(seg_len);
            if s < e {
                raw.push((s, e));
            }
        }

        let dst_end = dst_pa.saturating_add(seg_len);
        let dst_first = dst_pa & !(PAGE_4K - 1);
        let dst_last = dst_end.saturating_sub(1) & !(PAGE_4K - 1);
        for (&page_pa, _) in self.pages.range(dst_first..=dst_last) {
            let s = page_pa.saturating_sub(dst_pa);
            let e = page_pa
                .saturating_add(PAGE_4K)
                .saturating_sub(dst_pa)
                .min(seg_len);
            if s < e {
                raw.push((s, e));
            }
        }

        if raw.is_empty() {
            return raw;
        }
        raw.sort_unstable_by_key(|&(s, e)| (s, e));
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(raw.len());
        for (s, e) in raw {
            if let Some(last) = merged.last_mut() {
                if s <= last.1 {
                    last.1 = last.1.max(e);
                    continue;
                }
            }
            merged.push((s, e));
        }
        merged
    }
}

/// Virtual HSA AQL user-mode ring buffer with read/write dispatch indices and doorbell.
#[derive(Debug, Clone)]
pub struct VirtualAqlQueue {
    pub device_idx: usize,
    pub ring_size: usize,
    pub read_dispatch_id: u64,
    pub write_dispatch_id: u64,
    pub doorbell_count: u64,
    pub ring_packets: Vec<[u32; AQL_PACKET_DWORDS]>,
}

impl VirtualAqlQueue {
    pub fn new(device_idx: usize, ring_size: usize) -> Self {
        let cap = ring_size.max(16);
        Self {
            device_idx,
            ring_size: cap,
            read_dispatch_id: 0,
            write_dispatch_id: 0,
            doorbell_count: 0,
            ring_packets: vec![[0u32; AQL_PACKET_DWORDS]; cap],
        }
    }

    pub fn enqueue(&mut self, pkt: [u32; AQL_PACKET_DWORDS]) -> u64 {
        let slot = (self.write_dispatch_id as usize) % self.ring_size;
        self.ring_packets[slot] = pkt;
        let id = self.write_dispatch_id;
        self.write_dispatch_id += 1;
        self.doorbell_count += 1;
        id
    }
}

#[derive(Debug, Clone)]
struct VirtAmdAlloc {
    device_idx: Option<usize>,
    size: u64,
    phys_base: u64,
}

#[derive(Debug, Clone)]
struct VirtAmdDevice {
    desc: AmdDeviceDescriptor,
    caps: AmdDeviceCapabilities,
    total_vram: u64,
    used_vram: u64,
    next_va: u64,
    next_pa: u64,
    scratch_va: u64,
    gpuvm: VirtualGpuvm,
}

/// Virtual AMD RDNA3 / RDNA4 / CDNA3 (MI300X) hardware backend implementing [`AmdBackend`].
#[derive(Debug, Clone)]
pub struct VirtualAmdBackend {
    devices: Vec<VirtAmdDevice>,
    host_next_va: u64,
    host_next_pa: u64,
    allocations: BTreeMap<u64, VirtAmdAlloc>,
    phys_mem: SparsePhysMemory,
    aql_queues: BTreeMap<u64, VirtualAqlQueue>,
    next_queue_token: u64,
    kernel_table: BTreeMap<u64, String>,
    next_kernel_obj: u64,
    next_signal_val: u64,
    stats: VirtualAmdStats,
}

impl Default for VirtualAmdBackend {
    /// Default 16-GPU virtual AMD fleet covering Vega20, CDNA1..4, and RDNA1..4:
    /// - 0: AMD Radeon RX 7900 XTX (`0x744C`, RDNA3 gfx1100, 24 GiB GDDR6, wave32)
    /// - 1: AMD Radeon Pro W7900 (`0x7448`, RDNA3 gfx1100, 48 GiB GDDR6, wave32)
    /// - 2: AMD Radeon RX 7800 XT (`0x747E`, RDNA3 gfx1101, 16 GiB GDDR6, wave32)
    /// - 3: AMD Radeon RX 9070 XT (`0x7550`, RDNA4 gfx1201, 16 GiB GDDR6, wave32)
    /// - 4: AMD Radeon RX 9070 (`0x7551`, RDNA4 gfx1201, 16 GiB GDDR6, wave32)
    /// - 5: AMD Instinct MI300X (`0x74A1`, CDNA3 gfx942, 192 GiB HBM3, 8 XCDs / 304 CUs, wave64, xGMI)
    /// - 6: AMD Instinct MI300A (`0x74A0`, CDNA3 gfx942, 128 GiB HBM3, 6 XCDs / 228 CUs, wave64, xGMI)
    /// - 7: AMD Instinct MI325X (`0x74A5`, CDNA3 gfx942, 256 GiB HBM3e, 8 XCDs / 304 CUs, wave64, xGMI)
    /// - 8: AMD Instinct MI50 / Radeon VII (`0x66A1`, Vega20 gfx906, 32 GiB HBM2, 60 CUs, wave64, xGMI)
    /// - 9: AMD Instinct MI100 (`0x738C`, CDNA1 gfx908, 32 GiB HBM2, 120 CUs, wave64, xGMI)
    /// - 10: AMD Instinct MI250X (`0x740C`, CDNA2 gfx90a, 128 GiB HBM2e, 220 CUs, wave64, xGMI)
    /// - 11: AMD Instinct MI350X (`0x75A0`, CDNA4 gfx950, 288 GiB HBM3e, 256 CUs, wave64, xGMI)
    /// - 12: AMD Radeon RX 5700 XT (`0x731F`, RDNA1 gfx1010, 8 GiB GDDR6, 40 CUs, wave32)
    /// - 13: AMD Radeon RX 6900 XT (`0x73BF`, RDNA2 gfx1030, 16 GiB GDDR6, 80 CUs, wave32)
    /// - 14: AMD Radeon 890M (`0x150E`, RDNA3.5 gfx1150, 16 GiB LPDDR5X, 16 CUs, wave32)
    /// - 15: AMD Radeon RX 9060 XT (`0x7590`, RDNA4 gfx1200, 16 GiB GDDR6, 32 CUs, wave32)
    fn default() -> Self {
        Self::with_devices(vec![
            AmdDeviceDescriptor::rx_7900_xtx(0),
            AmdDeviceDescriptor::pro_w7900(1),
            AmdDeviceDescriptor::rx_7800_xt(2),
            AmdDeviceDescriptor::rx_9070_xt(3),
            AmdDeviceDescriptor::rx_9070(4),
            AmdDeviceDescriptor::mi300x(5),
            AmdDeviceDescriptor::mi300a(6),
            AmdDeviceDescriptor::mi325x(7),
            AmdDeviceDescriptor::mi50(8),
            AmdDeviceDescriptor::mi100(9),
            AmdDeviceDescriptor::mi250x(10),
            AmdDeviceDescriptor::mi350x(11),
            AmdDeviceDescriptor::rx_5700_xt(12),
            AmdDeviceDescriptor::rx_6900_xt(13),
            AmdDeviceDescriptor::radeon_890m(14),
            AmdDeviceDescriptor::rx_9060_xt(15),
        ])
    }
}

impl VirtualAmdBackend {
    pub fn with_devices(descs: Vec<AmdDeviceDescriptor>) -> Self {
        let mut stats = VirtualAmdStats::default();
        let mut devices = Vec::with_capacity(descs.len());

        for (i, desc) in descs.into_iter().enumerate() {
            let caps = AmdDeviceCapabilities::from_pci_device_id(desc.device_id);
            let mut gpuvm = VirtualGpuvm::default();

            let scratch_va = 0x0000_0001_0000_0000u64 + (i as u64) * SCRATCH_APERTURE_SIZE;
            let scratch_pa = 0x0000_1000_0000_0000u64 + (i as u64) * SCRATCH_APERTURE_SIZE;
            let _ = gpuvm.map_range(
                scratch_va,
                scratch_pa,
                SCRATCH_APERTURE_SIZE,
                false,
                desc.supports_xgmi,
                true,
                &mut stats,
            );

            // 48-bit GPUVM aperture: 512 GiB stride per virtual GPU
            let user_va_base = ((i as u64) + 1) * (512 * GIB);
            let user_pa_base = ((i as u64) + 1) * (512 * GIB);

            devices.push(VirtAmdDevice {
                total_vram: desc.vram_bytes,
                used_vram: 0,
                desc,
                caps,
                next_va: user_va_base,
                next_pa: user_pa_base,
                scratch_va,
                gpuvm,
            });
        }

        Self {
            devices,
            host_next_va: 0x0000_7000_0000_0000,
            host_next_pa: 0x0000_7000_0000_0000,
            allocations: BTreeMap::new(),
            phys_mem: SparsePhysMemory::default(),
            aql_queues: BTreeMap::new(),
            next_queue_token: 1,
            kernel_table: BTreeMap::new(),
            next_kernel_obj: 0x0000_0000_9000_0000,
            next_signal_val: 1,
            stats,
        }
    }

    pub fn stats(&self) -> &VirtualAmdStats {
        &self.stats
    }

    pub fn device_caps(&self, device_idx: usize) -> Option<AmdDeviceCapabilities> {
        self.devices.get(device_idx).map(|d| d.caps)
    }

    pub fn device_va_bits(&self, device_idx: usize) -> Option<u8> {
        self.devices.get(device_idx).map(|d| d.caps.va_bits)
    }

    pub fn device_used_bytes(&self, device_idx: usize) -> u64 {
        self.devices.get(device_idx).map_or(0, |d| d.used_vram)
    }

    pub fn aql_ring_state(&self, queue_token: u64) -> Option<(u64, u64, u64)> {
        self.aql_queues
            .get(&queue_token)
            .map(|q| (q.read_dispatch_id, q.write_dispatch_id, q.doorbell_count))
    }

    fn translate_any(&mut self, device_idx: usize, va: u64, require_write: bool) -> Result<u64, HipResult> {
        self.stats.gpuvm_walks += 1;
        if let Some(dev) = self.devices.get(device_idx) {
            if let Ok(pa) = dev.gpuvm.translate(va, require_write) {
                return Ok(pa);
            }
        }
        for (idx, dev) in self.devices.iter().enumerate() {
            if idx != device_idx {
                if let Ok(pa) = dev.gpuvm.translate(va, require_write) {
                    return Ok(pa);
                }
            }
        }
        if let Some((&base, alloc)) = self.allocations.range(..=va).next_back() {
            if alloc.device_idx.is_none() {
                let rel = va.wrapping_sub(base);
                if rel < alloc.size {
                    return Ok(alloc.phys_base.wrapping_add(rel));
                }
            }
        }
        Err(HipResult::ErrorInvalidValue)
    }

    fn translate_span(&mut self, device_idx: usize, va: u64, require_write: bool) -> Result<(u64, u64), HipResult> {
        self.stats.gpuvm_walks += 1;
        if let Some(dev) = self.devices.get(device_idx) {
            if let Ok(res) = dev.gpuvm.translate_with_span(va, require_write) {
                return Ok(res);
            }
        }
        for (idx, dev) in self.devices.iter().enumerate() {
            if idx != device_idx {
                if let Ok(res) = dev.gpuvm.translate_with_span(va, require_write) {
                    return Ok(res);
                }
            }
        }
        if let Some((&base, alloc)) = self.allocations.range(..=va).next_back() {
            if alloc.device_idx.is_none() {
                let rel = va.wrapping_sub(base);
                if rel < alloc.size {
                    return Ok((alloc.phys_base.wrapping_add(rel), alloc.size - rel));
                }
            }
        }
        Err(HipResult::ErrorInvalidValue)
    }

    pub fn write_va(&mut self, device_idx: usize, va: u64, data: &[u8]) -> Result<(), HipResult> {
        let mut off = 0usize;
        while off < data.len() {
            let cur_va = va.wrapping_add(off as u64);
            let (pa, rem_span) = self.translate_span(device_idx, cur_va, true)?;
            let chunk = rem_span.min((data.len() - off) as u64).max(1) as usize;
            let chunk = chunk.min(data.len() - off);
            self.phys_mem.write_bytes(pa, &data[off..off + chunk]);
            off += chunk;
        }
        Ok(())
    }

    pub fn read_va(&mut self, device_idx: usize, va: u64, out: &mut [u8]) -> Result<(), HipResult> {
        let mut off = 0usize;
        while off < out.len() {
            let cur_va = va.wrapping_add(off as u64);
            let (pa, rem_span) = self.translate_span(device_idx, cur_va, false)?;
            let chunk = rem_span.min((out.len() - off) as u64).max(1) as usize;
            let chunk = chunk.min(out.len() - off);
            self.phys_mem.read_bytes(pa, &mut out[off..off + chunk]);
            off += chunk;
        }
        Ok(())
    }

    /// Executes a peer-to-peer SDMA copy from `src_dev`'s GPUVM VA to `dst_dev`'s GPUVM VA,
    /// validating peer access and returning the negotiated HIP P2P flags (including
    /// `HIP_DEVICE_P2P_XGMI` on Instinct MI300X / MI300A / MI325X fabrics).
    pub fn p2p_copy_between_devices(
        &mut self,
        dst_dev: usize,
        dst_va: u64,
        src_dev: usize,
        src_va: u64,
        size: u64,
    ) -> Result<u32, HipResult> {
        let (can_access, p2p_flags) = self.can_access_peer(src_dev, dst_dev)?;
        if !can_access || (p2p_flags & HIP_DEVICE_P2P_ACCESS) == 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        if size == 0 {
            return Ok(p2p_flags);
        }
        if src_va.checked_add(size).is_none() || dst_va.checked_add(size).is_none() {
            return Err(HipResult::ErrorInvalidValue);
        }
        // Validate every page in both source and destination device GPUVM page tables.
        let mut off = 0u64;
        while off < size {
            let (_, s_rem) = self.devices[src_dev]
                .gpuvm
                .translate_with_span(src_va + off, false)?;
            let (_, d_rem) = self.devices[dst_dev]
                .gpuvm
                .translate_with_span(dst_va + off, true)?;
            off += (size - off).min(s_rem).min(d_rem).max(1);
        }
        let qtok = self.create_aql_queue(dst_dev, &HsaAqlQueueDesc::default())?;
        let op = RecordedAmdOp::Memcpy {
            dst: dst_va,
            src: src_va,
            size,
            kind: crate::hip_hsa::HipMemcpyKind::DeviceToDevice,
        };
        let res = self.submit_ops(dst_dev, qtok, &[op]);
        let _ = self.destroy_aql_queue(qtok);
        res?;
        crate::prof::record_p2p_copy();
        Ok(p2p_flags)
    }

    /// Replays a captured multi-node HIP graph (`nodes`) `iterations` times on `device_idx` /
    /// `queue_token`, synchronizing the AQL queue after each iteration and returning the
    /// per-iteration completion counters.
    pub fn replay_hip_graph(
        &mut self,
        device_idx: usize,
        queue_token: u64,
        nodes: &[RecordedAmdOp],
        iterations: u32,
    ) -> Result<Vec<u64>, HipResult> {
        if device_idx >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        if !self.aql_queues.contains_key(&queue_token) {
            return Err(HipResult::ErrorInvalidHandle);
        }
        if iterations == 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        let mut completions = Vec::with_capacity(iterations as usize);
        for _ in 0..iterations {
            let seq = self.submit_ops(device_idx, queue_token, nodes)?;
            self.sync_queue(queue_token)?;
            completions.push(seq);
        }
        Ok(completions)
    }

    fn kernel_object_for(&mut self, name: &str) -> u64 {
        for (&obj, kname) in &self.kernel_table {
            if kname == name {
                return obj;
            }
        }
        let obj = self.next_kernel_obj;
        self.next_kernel_obj += 4096;
        self.kernel_table.insert(obj, name.to_string());
        obj
    }

    fn execute_aql_kernel(
        &mut self,
        device_idx: usize,
        pkt: &[u32; AQL_PACKET_DWORDS],
    ) -> Result<(), HipResult> {
        let spec = amd_decode_aql_kernel_dispatch(pkt).ok_or(HipResult::ErrorLaunchFailure)?;
        let Some(name) = self.kernel_table.get(&spec.kernel_object).cloned() else {
            return Ok(());
        };
        match name.as_str() {
            "gcl_step" => {
                let mut kernarg = [0u8; 16];
                self.read_va(device_idx, spec.kernarg_address, &mut kernarg)?;
                let data_va = u64::from_le_bytes(kernarg[0..8].try_into().unwrap());
                let len_words = u32::from_le_bytes(kernarg[8..12].try_into().unwrap()) as usize;
                let steps = u32::from_le_bytes(kernarg[12..16].try_into().unwrap());
                let active = len_words.min(spec.grid_threads[0] as usize);
                let mut raw = vec![0u8; active * 4];
                self.read_va(device_idx, data_va, &mut raw)?;
                for i in 0..active {
                    let mut x = u32::from_le_bytes(raw[i * 4..i * 4 + 4].try_into().unwrap());
                    for _ in 0..steps {
                        x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (i as u32);
                    }
                    raw[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes());
                }
                self.write_va(device_idx, data_va, &raw)?;
            }
            "vec_add_u32" => {
                let mut kernarg = [0u8; 28];
                self.read_va(device_idx, spec.kernarg_address, &mut kernarg)?;
                let dst_va = u64::from_le_bytes(kernarg[0..8].try_into().unwrap());
                let a_va = u64::from_le_bytes(kernarg[8..16].try_into().unwrap());
                let b_va = u64::from_le_bytes(kernarg[16..24].try_into().unwrap());
                let len = u32::from_le_bytes(kernarg[24..28].try_into().unwrap()) as usize;
                let active = len.min(spec.grid_threads[0] as usize);
                let mut a_raw = vec![0u8; active * 4];
                let mut b_raw = vec![0u8; active * 4];
                let mut out_raw = vec![0u8; active * 4];
                self.read_va(device_idx, a_va, &mut a_raw)?;
                self.read_va(device_idx, b_va, &mut b_raw)?;
                for i in 0..active {
                    let av = u32::from_le_bytes(a_raw[i * 4..i * 4 + 4].try_into().unwrap());
                    let bv = u32::from_le_bytes(b_raw[i * 4..i * 4 + 4].try_into().unwrap());
                    out_raw[i * 4..i * 4 + 4].copy_from_slice(&av.wrapping_add(bv).to_le_bytes());
                }
                self.write_va(device_idx, dst_va, &out_raw)?;
            }
            crate::compute_algos::KERNEL_GEMM_F16_BF16_F32 => {
                let mut ka = [0u8; 44];
                self.read_va(device_idx, spec.kernarg_address, &mut ka)?;
                let c_va = u64::from_le_bytes(ka[0..8].try_into().unwrap());
                let a_va = u64::from_le_bytes(ka[8..16].try_into().unwrap());
                let b_va = u64::from_le_bytes(ka[16..24].try_into().unwrap());
                let m = u32::from_le_bytes(ka[24..28].try_into().unwrap()) as usize;
                let n = u32::from_le_bytes(ka[28..32].try_into().unwrap()) as usize;
                let k = u32::from_le_bytes(ka[32..36].try_into().unwrap()) as usize;
                let mode = u32::from_le_bytes(ka[36..40].try_into().unwrap());
                let tile = u32::from_le_bytes(ka[40..44].try_into().unwrap()) as usize;
                let mut a_raw = vec![0u8; m * k * 2];
                let mut b_raw = vec![0u8; k * n * 2];
                self.read_va(device_idx, a_va, &mut a_raw)?;
                self.read_va(device_idx, b_va, &mut b_raw)?;
                let a: Vec<u16> = a_raw
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let b: Vec<u16> = b_raw
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let c = crate::compute_algos::tiled_gemm_f16_bf16_f32(&a, &b, m, n, k, mode, if tile == 0 { 16 } else { tile });
                let mut c_raw = Vec::with_capacity(c.len() * 4);
                for v in c {
                    c_raw.extend_from_slice(&v.to_le_bytes());
                }
                self.write_va(device_idx, c_va, &c_raw)?;
            }
            crate::compute_algos::KERNEL_BLELLOCH_SCAN_U32 => {
                let mut ka = [0u8; 24];
                self.read_va(device_idx, spec.kernarg_address, &mut ka)?;
                let out_va = u64::from_le_bytes(ka[0..8].try_into().unwrap());
                let in_va = u64::from_le_bytes(ka[8..16].try_into().unwrap());
                let n = u32::from_le_bytes(ka[16..20].try_into().unwrap()) as usize;
                let inclusive = u32::from_le_bytes(ka[20..24].try_into().unwrap()) != 0;
                let mut in_raw = vec![0u8; n * 4];
                self.read_va(device_idx, in_va, &mut in_raw)?;
                let inp: Vec<u32> = in_raw
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                    .collect();
                let out = crate::compute_algos::blelloch_scan_u32(&inp, inclusive);
                let mut out_raw = Vec::with_capacity(out.len() * 4);
                for v in out {
                    out_raw.extend_from_slice(&v.to_le_bytes());
                }
                self.write_va(device_idx, out_va, &out_raw)?;
            }
            crate::compute_algos::KERNEL_RADIX_SORT_PASS_U32 => {
                let mut ka = [0u8; 24];
                self.read_va(device_idx, spec.kernarg_address, &mut ka)?;
                let out_va = u64::from_le_bytes(ka[0..8].try_into().unwrap());
                let in_va = u64::from_le_bytes(ka[8..16].try_into().unwrap());
                let n = u32::from_le_bytes(ka[16..20].try_into().unwrap()) as usize;
                let shift = u32::from_le_bytes(ka[20..24].try_into().unwrap());
                let mut in_raw = vec![0u8; n * 4];
                self.read_va(device_idx, in_va, &mut in_raw)?;
                let inp: Vec<u32> = in_raw
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                    .collect();
                let out = crate::compute_algos::radix_sort_pass_u32(&inp, shift);
                let mut out_raw = Vec::with_capacity(out.len() * 4);
                for v in out {
                    out_raw.extend_from_slice(&v.to_le_bytes());
                }
                self.write_va(device_idx, out_va, &out_raw)?;
            }
            crate::compute_algos::KERNEL_FLASH_ATTENTION_TILE_F32 => {
                let mut ka = [0u8; 56];
                self.read_va(device_idx, spec.kernarg_address, &mut ka)?;
                let o_va = u64::from_le_bytes(ka[0..8].try_into().unwrap());
                let q_va = u64::from_le_bytes(ka[8..16].try_into().unwrap());
                let k_va = u64::from_le_bytes(ka[16..24].try_into().unwrap());
                let v_va = u64::from_le_bytes(ka[24..32].try_into().unwrap());
                let seq_q = u32::from_le_bytes(ka[32..36].try_into().unwrap()) as usize;
                let seq_kv = u32::from_le_bytes(ka[36..40].try_into().unwrap()) as usize;
                let head_dim = u32::from_le_bytes(ka[40..44].try_into().unwrap()) as usize;
                let scale = f32::from_bits(u32::from_le_bytes(ka[44..48].try_into().unwrap()));
                let tile_kv = u32::from_le_bytes(ka[48..52].try_into().unwrap()) as usize;
                let causal = u32::from_le_bytes(ka[52..56].try_into().unwrap()) != 0;
                let mut q_raw = vec![0u8; seq_q * head_dim * 4];
                let mut k_raw = vec![0u8; seq_kv * head_dim * 4];
                let mut v_raw = vec![0u8; seq_kv * head_dim * 4];
                self.read_va(device_idx, q_va, &mut q_raw)?;
                self.read_va(device_idx, k_va, &mut k_raw)?;
                self.read_va(device_idx, v_va, &mut v_raw)?;
                let to_f32 = |buf: &[u8]| -> Vec<f32> {
                    buf.chunks_exact(4)
                        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                        .collect()
                };
                let o = crate::compute_algos::flash_attention_tile_f32(
                    &to_f32(&q_raw),
                    &to_f32(&k_raw),
                    &to_f32(&v_raw),
                    seq_q,
                    seq_kv,
                    head_dim,
                    scale,
                    if tile_kv == 0 { 16 } else { tile_kv },
                    causal,
                );
                let mut o_raw = Vec::with_capacity(o.len() * 4);
                for v in o {
                    o_raw.extend_from_slice(&v.to_le_bytes());
                }
                self.write_va(device_idx, o_va, &o_raw)?;
            }
            crate::compute_algos::KERNEL_SHA256_BLOCKS => {
                let mut ka = [0u8; 24];
                self.read_va(device_idx, spec.kernarg_address, &mut ka)?;
                let out_va = u64::from_le_bytes(ka[0..8].try_into().unwrap());
                let in_va = u64::from_le_bytes(ka[8..16].try_into().unwrap());
                let n_blocks = u32::from_le_bytes(ka[16..20].try_into().unwrap()) as usize;
                let mut in_raw = vec![0u8; n_blocks * 64];
                self.read_va(device_idx, in_va, &mut in_raw)?;
                let out = crate::compute_algos::sha256_blocks(&in_raw, n_blocks);
                self.write_va(device_idx, out_va, &out)?;
            }
            _ => {}
        }

        if spec.completion_signal != 0 {
            let sig_pa = self.translate_any(device_idx, spec.completion_signal, true)?;
            let sig_val = self.next_signal_val;
            self.next_signal_val += 1;
            self.phys_mem.write_bytes(sig_pa, &sig_val.to_le_bytes());
        }
        Ok(())
    }

    fn collect_copy_segments(
        &mut self,
        device_idx: usize,
        dst_va: u64,
        src_va: u64,
        total: u64,
    ) -> Result<Vec<(u64, u64, u64)>, HipResult> {
        if total == 0 {
            return Ok(Vec::new());
        }
        if src_va.checked_add(total).is_none() || dst_va.checked_add(total).is_none() {
            return Err(HipResult::ErrorInvalidValue);
        }
        let mut segments = Vec::new();
        let mut off = 0u64;
        while off < total {
            let (src_pa, s_rem) =
                self.translate_span(device_idx, src_va.wrapping_add(off), false)?;
            let (dst_pa, d_rem) =
                self.translate_span(device_idx, dst_va.wrapping_add(off), true)?;
            let seg_len = s_rem.min(d_rem).min(total - off).max(1);
            segments.push((src_pa, dst_pa, seg_len));
            off += seg_len;
        }
        Ok(segments)
    }

    fn collect_write_segments(
        &mut self,
        device_idx: usize,
        dst_va: u64,
        total: u64,
    ) -> Result<Vec<(u64, u64)>, HipResult> {
        if total == 0 {
            return Ok(Vec::new());
        }
        if dst_va.checked_add(total).is_none() {
            return Err(HipResult::ErrorInvalidValue);
        }
        let mut segments = Vec::new();
        let mut off = 0u64;
        while off < total {
            let (dst_pa, d_rem) =
                self.translate_span(device_idx, dst_va.wrapping_add(off), true)?;
            let seg_len = d_rem.min(total - off).max(1);
            segments.push((dst_pa, seg_len));
            off += seg_len;
        }
        Ok(segments)
    }

    fn sdma_copy_segments(
        &mut self,
        dst_va: u64,
        src_va: u64,
        total: u64,
        segments: &[(u64, u64, u64)],
    ) -> Result<(), HipResult> {
        if total == 0 || dst_va == src_va {
            return Ok(());
        }
        let overlap_upward = dst_va > src_va && dst_va < src_va.saturating_add(total);
        let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
        let seg_indices: Box<dyn Iterator<Item = usize>> = if overlap_upward {
            Box::new((0..segments.len()).rev())
        } else {
            Box::new(0..segments.len())
        };

        for seg_idx in seg_indices {
            let (src_pa, dst_pa, seg_len) = segments[seg_idx];
            let intervals = self
                .phys_mem
                .collect_active_copy_intervals(src_pa, dst_pa, seg_len);
            if intervals.is_empty() {
                continue;
            }
            if overlap_upward {
                for &(s, e) in intervals.iter().rev() {
                    let mut rem = e - s;
                    while rem > 0 {
                        let chunk = (rem as usize).min(buf.len());
                        rem -= chunk as u64;
                        let cur_off = s + rem;
                        self.phys_mem
                            .read_bytes(src_pa.wrapping_add(cur_off), &mut buf[..chunk]);
                        self.phys_mem
                            .write_bytes(dst_pa.wrapping_add(cur_off), &buf[..chunk]);
                    }
                }
            } else {
                for &(s, e) in &intervals {
                    let mut cur_off = s;
                    while cur_off < e {
                        let chunk = ((e - cur_off) as usize).min(buf.len());
                        self.phys_mem
                            .read_bytes(src_pa.wrapping_add(cur_off), &mut buf[..chunk]);
                        self.phys_mem
                            .write_bytes(dst_pa.wrapping_add(cur_off), &buf[..chunk]);
                        cur_off += chunk as u64;
                    }
                }
            }
        }
        Ok(())
    }

    fn sdma_fill_va(
        &mut self,
        device_idx: usize,
        dst_va: u64,
        total: u64,
        val: u32,
    ) -> Result<(), HipResult> {
        if total == 0 {
            return Ok(());
        }
        let segments = self.collect_write_segments(device_idx, dst_va, total)?;
        if val == 0 && total > (1024 * 1024) {
            for (pa, seg_len) in segments {
                self.phys_mem.zero_range(pa, seg_len);
            }
            return Ok(());
        }
        let pat = val.to_le_bytes();
        let chunk_sz = (total as usize).min(STREAM_CHUNK_BYTES);
        let mut buf = vec![0u8; chunk_sz];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = pat[i % 4];
        }
        let mut off = 0u64;
        while off < total {
            let cur = ((total - off) as usize).min(buf.len());
            self.write_va(device_idx, dst_va.wrapping_add(off), &buf[..cur])?;
            off += cur as u64;
        }
        Ok(())
    }
}

impl AmdBackend for VirtualAmdBackend {
    fn init(&mut self) -> Result<(), HipResult> {
        Ok(())
    }

    fn enumerate_devices(&self) -> Vec<AmdDeviceDescriptor> {
        self.devices.iter().map(|d| d.desc.clone()).collect()
    }

    fn device_properties(&self, device_idx: usize) -> Result<HipDeviceProp, HipResult> {
        self.devices
            .get(device_idx)
            .map(|d| d.desc.to_hip_prop())
            .ok_or(HipResult::ErrorInvalidDevice)
    }

    fn alloc_device(&mut self, device_idx: usize, size: u64) -> Result<u64, HipResult> {
        if device_idx >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        if size == 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        let aligned = align_up_u64(size, PAGE_4K)?;
        let coherent = {
            let dev = &self.devices[device_idx];
            if dev.used_vram.saturating_add(aligned) > dev.total_vram {
                return Err(HipResult::ErrorOutOfMemory);
            }
            dev.desc.supports_xgmi
        };
        let va_align = if aligned >= PAGE_1G && self.devices[device_idx].caps.supports_1g_pages() {
            PAGE_1G
        } else if aligned >= PAGE_2M {
            PAGE_2M
        } else {
            PAGE_4K
        };
        let va = align_up_u64(self.devices[device_idx].next_va, va_align)?;
        let pa = align_up_u64(self.devices[device_idx].next_pa, va_align)?;
        self.devices[device_idx].next_va = va + aligned;
        self.devices[device_idx].next_pa = pa + aligned;
        self.devices[device_idx].used_vram += aligned;

        let mut dev = self.devices[device_idx].gpuvm.clone();
        dev.map_range(va, pa, aligned, false, coherent, true, &mut self.stats)?;
        self.devices[device_idx].gpuvm = dev;

        self.allocations.insert(
            va,
            VirtAmdAlloc {
                device_idx: Some(device_idx),
                size: aligned,
                phys_base: pa,
            },
        );
        Ok(va)
    }

    fn alloc_host(&mut self, size: u64) -> Result<u64, HipResult> {
        if size == 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        let aligned = align_up_u64(size, PAGE_4K)?;
        let va = self.host_next_va;
        let pa = self.host_next_pa;
        self.host_next_va = va + aligned;
        self.host_next_pa = pa + aligned;

        for dev in &mut self.devices {
            dev.gpuvm
                .map_range(va, pa, aligned, true, true, true, &mut self.stats)?;
        }
        self.allocations.insert(
            va,
            VirtAmdAlloc {
                device_idx: None,
                size: aligned,
                phys_base: pa,
            },
        );
        Ok(va)
    }

    fn free_mem(&mut self, ptr: u64) -> Result<(), HipResult> {
        let alloc = self
            .allocations
            .remove(&ptr)
            .ok_or(HipResult::ErrorInvalidValue)?;
        self.phys_mem.zero_range(alloc.phys_base, alloc.size);
        match alloc.device_idx {
            Some(idx) => {
                if let Some(dev) = self.devices.get_mut(idx) {
                    dev.gpuvm.unmap_range(ptr, alloc.size);
                    dev.used_vram = dev.used_vram.saturating_sub(alloc.size);
                }
            }
            None => {
                for dev in &mut self.devices {
                    dev.gpuvm.unmap_range(ptr, alloc.size);
                }
            }
        }
        Ok(())
    }

    fn create_aql_queue(&mut self, device_idx: usize, desc: &HsaAqlQueueDesc) -> Result<u64, HipResult> {
        if device_idx >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        let tok = self.next_queue_token;
        self.next_queue_token += 1;
        self.aql_queues
            .insert(tok, VirtualAqlQueue::new(device_idx, desc.ring_size as usize));
        Ok(tok)
    }

    fn destroy_aql_queue(&mut self, queue_token: u64) -> Result<(), HipResult> {
        self.aql_queues
            .remove(&queue_token)
            .map(|_| ())
            .ok_or(HipResult::ErrorInvalidHandle)
    }

    fn submit_ops(
        &mut self,
        device_idx: usize,
        queue_token: u64,
        ops: &[RecordedAmdOp],
    ) -> Result<u64, HipResult> {
        if device_idx >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        if !self.aql_queues.contains_key(&queue_token) {
            return Err(HipResult::ErrorInvalidHandle);
        }

        let scratch_va = self.devices[device_idx].scratch_va;
        let kernarg_va = scratch_va + SCRATCH_KERNARG_OFFSET;
        let signal_va = scratch_va + SCRATCH_SIGNAL_OFFSET;

        for op in ops {
            match op {
                RecordedAmdOp::Memcpy { dst, src, size, .. } => {
                    if *size > 0 {
                        // Validate GPUVM / host allocation bounds BEFORE allocating any SDMA packet ring buffer
                        let segments =
                            self.collect_copy_segments(device_idx, *dst, *src, *size)?;
                        const MAX_BATCH_CHUNKS: u64 = 256;
                        const MAX_BATCH_BYTES: u64 = MAX_BATCH_CHUNKS * MAX_SDMA_COPY_BYTES;
                        let mut sdma_buf = vec![
                            0u32;
                            (MAX_BATCH_CHUNKS as usize) * SDMA_COPY_DWORDS + SDMA_FENCE_DWORDS
                        ];
                        let mut off = 0u64;
                        let mut total_chunks = 0u64;
                        while off < *size {
                            let batch_bytes = (*size - off).min(MAX_BATCH_BYTES);
                            let batch_chunks = batch_bytes.div_ceil(MAX_SDMA_COPY_BYTES);
                            let n = amd_emit_sdma_copy_chunked(
                                &mut sdma_buf,
                                src.wrapping_add(off),
                                dst.wrapping_add(off),
                                batch_bytes,
                            );
                            if n == 0 {
                                return Err(HipResult::ErrorInvalidValue);
                            }
                            off += batch_bytes;
                            total_chunks += batch_chunks;
                            if off == *size {
                                let m = amd_emit_sdma_fence(&mut sdma_buf[n..], signal_va, 1);
                                if m == 0 {
                                    return Err(HipResult::ErrorUnknown);
                                }
                            }
                        }
                        self.sdma_copy_segments(*dst, *src, *size, &segments)?;
                        self.stats.sdma_copies += 1;
                        crate::prof::record_copy();
                        self.stats.sdma_packets += total_chunks;
                        self.stats.bytes_copied += *size;
                    }
                }
                RecordedAmdOp::Memset { dst, value, size } => {
                    if *size > 0 {
                        self.collect_write_segments(device_idx, *dst, *size)?;
                        let mut fill_pkt = [0u32; SDMA_CONST_FILL_DWORDS + SDMA_FENCE_DWORDS];
                        let chunk = (*size).min(MAX_SDMA_COPY_BYTES);
                        let n = amd_emit_sdma_const_fill(&mut fill_pkt, *dst, chunk, *value);
                        if n == 0 {
                            return Err(HipResult::ErrorInvalidValue);
                        }
                        let _ = amd_emit_sdma_fence(&mut fill_pkt[n..], signal_va, 1);
                        self.sdma_fill_va(device_idx, *dst, *size, *value)?;
                        self.stats.sdma_fills += 1;
                        self.stats.sdma_packets += 1;
                        self.stats.bytes_filled += *size;
                    }
                }
                RecordedAmdOp::LaunchKernel {
                    kernel_name,
                    grid_dim,
                    block_dim,
                    shared_mem_bytes,
                    kernarg,
                } => {
                    self.write_va(device_idx, kernarg_va, kernarg)?;
                    let kobj = self.kernel_object_for(kernel_name);
                    let spec = AmdAqlDispatchSpec {
                        dims: 1,
                        workgroup_size: [
                            block_dim[0] as u16,
                            block_dim[1] as u16,
                            block_dim[2] as u16,
                        ],
                        grid_threads: [
                            grid_dim[0].saturating_mul(block_dim[0]),
                            grid_dim[1].saturating_mul(block_dim[1]),
                            grid_dim[2].saturating_mul(block_dim[2]),
                        ],
                        private_segment_size: 0,
                        group_segment_size: *shared_mem_bytes,
                        kernel_object: kobj,
                        kernarg_address: kernarg_va,
                        completion_signal: signal_va,
                    };
                    let mut aql_pkt = [0u32; AQL_PACKET_DWORDS];
                    if amd_emit_aql_kernel_dispatch(&mut aql_pkt, &spec) != AQL_PACKET_DWORDS {
                        return Err(HipResult::ErrorLaunchFailure);
                    }
                    if let Some(q) = self.aql_queues.get_mut(&queue_token) {
                        q.enqueue(aql_pkt);
                        self.stats.doorbell_rings += 1;
                    }
                    self.execute_aql_kernel(device_idx, &aql_pkt)?;
                    self.stats.aql_dispatches += 1;
                    crate::prof::record_dispatch();

                    let mut pm4_rel = [0u32; PM4_RELEASE_MEM_DWORDS];
                    let _ = amd_emit_pm4_release_mem(
                        &mut pm4_rel,
                        PM4_EVENT_BOTTOM_OF_PIPE_TS,
                        PM4_DATA_SEL_SEND_64,
                        signal_va,
                        self.next_signal_val,
                    );
                    self.stats.pm4_releases += 1;
                    if let Some(q) = self.aql_queues.get_mut(&queue_token) {
                        q.read_dispatch_id = q.write_dispatch_id;
                    }
                }
                RecordedAmdOp::Barrier {
                    dep_signals,
                    completion_signal,
                } => {
                    let mut bar_pkt = [0u32; AQL_PACKET_DWORDS];
                    let _ = amd_emit_aql_barrier_and(&mut bar_pkt, dep_signals, *completion_signal);
                    if let Some(q) = self.aql_queues.get_mut(&queue_token) {
                        q.enqueue(bar_pkt);
                        q.read_dispatch_id = q.write_dispatch_id;
                        self.stats.doorbell_rings += 1;
                    }
                    self.stats.aql_barriers += 1;
                }
            }
        }
        Ok(self.stats.aql_dispatches + self.stats.sdma_copies)
    }

    fn sync_queue(&mut self, queue_token: u64) -> Result<(), HipResult> {
        let q = self
            .aql_queues
            .get_mut(&queue_token)
            .ok_or(HipResult::ErrorInvalidHandle)?;
        q.read_dispatch_id = q.write_dispatch_id;
        Ok(())
    }

    fn can_access_peer(&self, device_idx: usize, peer_idx: usize) -> Result<(bool, u32), HipResult> {
        let a = self
            .devices
            .get(device_idx)
            .ok_or(HipResult::ErrorInvalidDevice)?;
        let b = self
            .devices
            .get(peer_idx)
            .ok_or(HipResult::ErrorInvalidDevice)?;
        if device_idx == peer_idx {
            return Ok((true, HIP_DEVICE_P2P_ACCESS | HIP_DEVICE_P2P_ATOMICS));
        }
        let flags = if a.desc.supports_xgmi && b.desc.supports_xgmi {
            HIP_DEVICE_P2P_ACCESS | HIP_DEVICE_P2P_ATOMICS | HIP_DEVICE_P2P_XGMI
        } else {
            HIP_DEVICE_P2P_ACCESS
        };
        Ok((true, flags))
    }

    fn register_module(&mut self, module: &HsacoModule) -> Result<(), HipResult> {
        for k in &module.kernels {
            self.kernel_object_for(&k.kernel_name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hip_hsa::{AmdRuntime, HipMemcpyKind};
    use crate::hsaco::HsacoBuilder;

    #[test]
    fn virtual_amd_fleet_executes_aql_sdma_and_4level_gpuvm_on_all_8_gpus() {
        let mut rt = AmdRuntime::new(VirtualAmdBackend::default());
        rt.hip_init(0).unwrap();
        let count = rt.hip_get_device_count().unwrap();
        assert_eq!(count, 16);

        let hsaco = HsacoBuilder::new()
            .add_simple_kernel("gcl_step", 64, 16, 0, vec![0xbf; 32])
            .build();

        for dev_idx in 0..count {
            rt.hip_set_device(dev_idx as i32).unwrap();
            let d_buf = rt.hip_malloc(4096).unwrap();
            let h_buf = rt.hip_host_malloc(4096).unwrap();

            let n_words = 64u32;
            let steps = 5u32;
            let input: Vec<u32> = (0..n_words)
                .map(|k| k.wrapping_mul(0x9e37_79b9) ^ (dev_idx as u32))
                .collect();
            let mut expected = input.clone();
            for (idx, x) in expected.iter_mut().enumerate() {
                for _ in 0..steps {
                    *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (idx as u32);
                }
            }
            let mut raw = Vec::with_capacity(input.len() * 4);
            for w in &input {
                raw.extend_from_slice(&w.to_le_bytes());
            }
            rt.backend_mut().write_va(dev_idx, h_buf, &raw).unwrap();

            let module = rt.hip_module_load_data(&hsaco).unwrap();
            let func = rt.hip_module_get_function(module, "gcl_step").unwrap();
            let st = rt.hip_stream_create().unwrap();

            let mut ka = [0u8; 16];
            ka[0..8].copy_from_slice(&d_buf.to_le_bytes());
            ka[8..12].copy_from_slice(&n_words.to_le_bytes());
            ka[12..16].copy_from_slice(&steps.to_le_bytes());

            rt.hip_memcpy_async(d_buf, h_buf, 256, HipMemcpyKind::HostToDevice, Some(st))
                .unwrap();
            rt.hip_module_launch_kernel(func, [1, 1, 1], [64, 1, 1], 0, Some(st), &ka)
                .unwrap();
            rt.hip_memcpy_async(h_buf, d_buf, 256, HipMemcpyKind::DeviceToHost, Some(st))
                .unwrap();
            rt.hip_stream_synchronize(Some(st)).unwrap();

            let mut out_raw = vec![0u8; 256];
            rt.backend_mut().read_va(dev_idx, h_buf, &mut out_raw).unwrap();
            let got: Vec<u32> = out_raw
                .chunks_exact(4)
                .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            assert_eq!(got, expected, "mismatch on AMD GPU slot {dev_idx}");

            rt.hip_stream_destroy(st).unwrap();
            rt.hip_module_unload(module).unwrap();
            rt.hip_free(d_buf).unwrap();
            rt.hip_free(h_buf).unwrap();
        }

        // Verify 192 GiB MI300X 1G huge-page mapping & xGMI P2P fabric
        rt.hip_set_device(5).unwrap(); // MI300X 192 GiB
        let pages_before = rt.backend().stats().gpuvm_1g_pages;
        let big_va = rt.hip_malloc(100 * GIB).unwrap();
        assert_eq!(rt.backend().stats().gpuvm_1g_pages, pages_before + 100);
        rt.hip_free(big_va).unwrap();

        let (ok_xgmi, flags_xgmi) = rt.hip_device_can_access_peer(5, 7).unwrap(); // MI300X <-> MI325X
        assert!(ok_xgmi);
        assert_ne!(flags_xgmi & HIP_DEVICE_P2P_XGMI, 0);
        assert_ne!(flags_xgmi & HIP_DEVICE_P2P_ATOMICS, 0);

        let (ok_pcie, flags_pcie) = rt.hip_device_can_access_peer(0, 3).unwrap(); // RX 7900 XTX <-> RX 9070 XT
        assert!(ok_pcie);
        assert_eq!(flags_pcie, HIP_DEVICE_P2P_ACCESS);
    }

    #[test]
    fn virtual_amd_sdma_splits_over_4mib_and_handles_sparse_16gib() {
        let mut rt = AmdRuntime::new(VirtualAmdBackend::default());
        rt.hip_init(0).unwrap();
        rt.hip_set_device(5).unwrap(); // MI300X

        let d_src = rt.hip_malloc(12 * 1024 * 1024).unwrap();
        let d_dst = rt.hip_malloc(12 * 1024 * 1024).unwrap();
        let sentinel = [0xDEu8, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE];
        rt.backend_mut()
            .write_va(5, d_src + (4 * 1024 * 1024) + 123, &sentinel)
            .unwrap();

        let pkts_before = rt.backend().stats().sdma_packets;
        rt.hip_memcpy(d_dst, d_src, 12 * 1024 * 1024, HipMemcpyKind::DeviceToDevice)
            .unwrap();
        assert_eq!(rt.backend().stats().sdma_packets, pkts_before + 3); // 12 MiB / 4 MiB = 3 SDMA packets

        let mut got = [0u8; 8];
        rt.backend_mut()
            .read_va(5, d_dst + (4 * 1024 * 1024) + 123, &mut got)
            .unwrap();
        assert_eq!(got, sentinel);

        rt.hip_free(d_src).unwrap();
        rt.hip_free(d_dst).unwrap();
    }

    #[test]
    fn virtual_amd_sdma_unaligned_over_16mib_and_overlap_upward_preserve_exact_bytes() {
        let mut rt = AmdRuntime::new(VirtualAmdBackend::default());
        rt.hip_init(0).unwrap();
        rt.hip_set_device(5).unwrap(); // MI300X 192 GiB

        // 1. Unaligned > 16 MiB copy: total = 20 MiB + 123, src + 777 -> dst + 1333
        let total = 20 * 1024 * 1024 + 123;
        let d_src = rt.hip_malloc(24 * 1024 * 1024).unwrap();
        let d_dst = rt.hip_malloc(24 * 1024 * 1024).unwrap();
        let src_u = d_src + 777;
        let dst_u = d_dst + 1333;

        let head_pat: Vec<u8> = (0..5000).map(|i| ((i * 37) ^ 0x5A) as u8).collect();
        let mid_pat: Vec<u8> = (0..6000).map(|i| ((i * 73) ^ 0xA5) as u8).collect();
        let tail_pat: Vec<u8> = (0..3000).map(|i| ((i * 19) ^ 0x3C) as u8).collect();
        let mid_off = 12 * 1024 * 1024 + 333;
        let tail_off = total - tail_pat.len() as u64;

        // Pre-populate stale bytes in dst_u inside an interval where src_u is zero/unpopulated
        rt.backend_mut()
            .write_va(5, dst_u + 8 * 1024 * 1024 + 55, &[0xEEu8; 256])
            .unwrap();

        rt.backend_mut().write_va(5, src_u, &head_pat).unwrap();
        rt.backend_mut().write_va(5, src_u + mid_off, &mid_pat).unwrap();
        rt.backend_mut().write_va(5, src_u + tail_off, &tail_pat).unwrap();

        rt.hip_memcpy(dst_u, src_u, total, HipMemcpyKind::DeviceToDevice)
            .unwrap();

        let mut got_head = vec![0u8; head_pat.len()];
        let mut got_mid = vec![0u8; mid_pat.len()];
        let mut got_tail = vec![0u8; tail_pat.len()];
        let mut got_cleared = [0xEEu8; 256];
        rt.backend_mut().read_va(5, dst_u, &mut got_head).unwrap();
        rt.backend_mut().read_va(5, dst_u + mid_off, &mut got_mid).unwrap();
        rt.backend_mut().read_va(5, dst_u + tail_off, &mut got_tail).unwrap();
        rt.backend_mut()
            .read_va(5, dst_u + 8 * 1024 * 1024 + 55, &mut got_cleared)
            .unwrap();

        assert_eq!(got_head, head_pat);
        assert_eq!(got_mid, mid_pat);
        assert_eq!(got_tail, tail_pat);
        assert_eq!(got_cleared, [0u8; 256]);

        rt.hip_free(d_src).unwrap();
        rt.hip_free(d_dst).unwrap();

        // 2. Overlapping upward copy > 16 MiB (total = 20 MiB, dst = src + 8192)
        let ov_base = rt.hip_malloc(24 * 1024 * 1024).unwrap();
        let ov_len = 20 * 1024 * 1024u64;
        let ov_dst = ov_base + 8192;

        let ov_head: Vec<u8> = (0..16384).map(|i| ((i * 13) ^ 0x11) as u8).collect();
        let ov_mid: Vec<u8> = (0..16384).map(|i| ((i * 29) ^ 0x22) as u8).collect();
        let ov_end: Vec<u8> = (0..16384).map(|i| ((i * 43) ^ 0x33) as u8).collect();
        let ov_mid_off = 10 * 1024 * 1024 + 123;
        let ov_end_off = ov_len - ov_end.len() as u64;

        rt.backend_mut().write_va(5, ov_base, &ov_head).unwrap();
        rt.backend_mut().write_va(5, ov_base + ov_mid_off, &ov_mid).unwrap();
        rt.backend_mut().write_va(5, ov_base + ov_end_off, &ov_end).unwrap();

        rt.hip_memcpy(ov_dst, ov_base, ov_len, HipMemcpyKind::DeviceToDevice)
            .unwrap();

        let mut got_ov_head = vec![0u8; ov_head.len()];
        let mut got_ov_mid = vec![0u8; ov_mid.len()];
        let mut got_ov_end = vec![0u8; ov_end.len()];
        rt.backend_mut().read_va(5, ov_dst, &mut got_ov_head).unwrap();
        rt.backend_mut().read_va(5, ov_dst + ov_mid_off, &mut got_ov_mid).unwrap();
        rt.backend_mut().read_va(5, ov_dst + ov_end_off, &mut got_ov_end).unwrap();

        assert_eq!(got_ov_head, ov_head);
        assert_eq!(got_ov_mid, ov_mid);
        assert_eq!(got_ov_end, ov_end);

        rt.hip_free(ov_base).unwrap();
    }

    #[test]
    fn virtual_amd_submit_ops_rejects_u64_max_and_oob_without_oom() {
        let mut rt = AmdRuntime::new(VirtualAmdBackend::default());
        rt.hip_init(0).unwrap();
        let d_src = rt.hip_malloc(4096).unwrap();
        let d_dst = rt.hip_malloc(4096).unwrap();

        assert_eq!(
            rt.hip_memcpy(d_dst, d_src, u64::MAX, HipMemcpyKind::DeviceToDevice),
            Err(HipResult::ErrorInvalidValue)
        );
        assert_eq!(
            rt.hip_memcpy(d_dst, d_src, 8192, HipMemcpyKind::DeviceToDevice),
            Err(HipResult::ErrorInvalidValue)
        );
        assert_eq!(
            rt.hip_memset(d_dst, 0xAA, u64::MAX, None),
            Err(HipResult::ErrorInvalidValue)
        );
        assert_eq!(rt.backend().stats().sdma_copies, 0);

        // Non-power-of-two host allocation span roundtrip (12 KiB)
        let h_nonpow2 = rt.hip_host_malloc(12 * 1024).unwrap();
        let pat = vec![0x7Cu8; 12 * 1024];
        rt.backend_mut().write_va(0, h_nonpow2, &pat).unwrap();
        let mut got = vec![0u8; 12 * 1024];
        rt.backend_mut().read_va(0, h_nonpow2, &mut got).unwrap();
        assert_eq!(got, pat);

        rt.hip_free(h_nonpow2).unwrap();
        rt.hip_free(d_src).unwrap();
        rt.hip_free(d_dst).unwrap();
    }

    #[test]
    fn test_virtual_2gpu_mi300x_xgmi_p2p_and_hip_graph_replay() {
        let mut backend = VirtualAmdBackend::with_devices(vec![
            AmdDeviceDescriptor::mi300x(0),
            AmdDeviceDescriptor::mi300x(1),
        ]);
        let (can_peer, peer_flags) = backend.can_access_peer(0, 1).unwrap();
        assert!(can_peer);
        assert_ne!(peer_flags & HIP_DEVICE_P2P_XGMI, 0);
        assert_ne!(peer_flags & HIP_DEVICE_P2P_ACCESS, 0);
        assert_ne!(peer_flags & HIP_DEVICE_P2P_ATOMICS, 0);

        let len_words = 4096usize; // 16 KiB across 4 x 4 KiB pages
        let len_bytes = (len_words * 4) as u64;
        let gpu0_src = backend.alloc_device(0, len_bytes).unwrap();
        let gpu0_rt = backend.alloc_device(0, len_bytes).unwrap();
        let gpu1_dst = backend.alloc_device(1, len_bytes).unwrap();
        let gpu1_scratch = backend.alloc_device(1, len_bytes).unwrap();

        // Populate GPU 0 (MI300X 192 GiB) with deterministic multi-page pattern
        let mut host_in = vec![0u8; len_bytes as usize];
        for i in 0..len_words {
            let v = (i as u32).wrapping_mul(0x85EB_CA6B) ^ 0x5A5A_A5A5;
            host_in[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        backend.write_va(0, gpu0_src, &host_in).unwrap();

        // xGMI P2P copy GPU 0 -> GPU 1
        let flags = backend
            .p2p_copy_between_devices(1, gpu1_dst, 0, gpu0_src, len_bytes)
            .unwrap();
        assert_ne!(flags & HIP_DEVICE_P2P_XGMI, 0);

        let mut got_gpu1 = vec![0u8; len_bytes as usize];
        backend.read_va(1, gpu1_dst, &mut got_gpu1).unwrap();
        assert_eq!(got_gpu1, host_in, "GPU0->GPU1 MI300X xGMI P2P mismatch");

        // Round-trip xGMI P2P copy GPU 1 -> GPU 0
        backend
            .p2p_copy_between_devices(0, gpu0_rt, 1, gpu1_dst, len_bytes)
            .unwrap();
        let mut got_gpu0 = vec![0u8; len_bytes as usize];
        backend.read_va(0, gpu0_rt, &mut got_gpu0).unwrap();
        assert_eq!(got_gpu0, host_in, "GPU1->GPU0 MI300X xGMI P2P round-trip mismatch");

        // Build multi-node HIP graph on GPU 1:
        // 1) Memset scratch with 0xCC
        // 2) LaunchKernel("gcl_step", 2 steps) on gpu1_dst
        // 3) AQL Barrier
        // 4) xGMI P2P Memcpy updated gpu1_dst -> gpu0_rt
        let qtok = backend
            .create_aql_queue(1, &HsaAqlQueueDesc::default())
            .unwrap();
        let mut kernarg = [0u8; 16];
        kernarg[0..8].copy_from_slice(&gpu1_dst.to_le_bytes());
        kernarg[8..12].copy_from_slice(&(len_words as u32).to_le_bytes());
        kernarg[12..16].copy_from_slice(&2u32.to_le_bytes());

        let hip_graph = vec![
            RecordedAmdOp::Memset {
                dst: gpu1_scratch,
                value: 0xCCCC_CCCC,
                size: 4096,
            },
            RecordedAmdOp::LaunchKernel {
                kernel_name: "gcl_step".to_string(),
                grid_dim: [(len_words as u32) / 64, 1, 1],
                block_dim: [64, 1, 1],
                shared_mem_bytes: 0,
                kernarg: kernarg.to_vec(),
            },
            RecordedAmdOp::Barrier {
                dep_signals: [0; 5],
                completion_signal: 0,
            },
            RecordedAmdOp::Memcpy {
                dst: gpu0_rt,
                src: gpu1_dst,
                size: len_bytes,
                kind: crate::hip_hsa::HipMemcpyKind::DeviceToDevice,
            },
        ];

        let dispatches_before = backend.stats().aql_dispatches;
        let barriers_before = backend.stats().aql_barriers;
        let copies_before = backend.stats().sdma_copies;

        let seqs = backend.replay_hip_graph(1, qtok, &hip_graph, 3).unwrap();
        assert_eq!(seqs.len(), 3);
        assert!(seqs[0] < seqs[1] && seqs[1] < seqs[2]);
        assert_eq!(backend.stats().aql_dispatches - dispatches_before, 3);
        assert_eq!(backend.stats().aql_barriers - barriers_before, 3);
        assert_eq!(backend.stats().sdma_copies - copies_before, 3);

        // Compute bit-exact reference after 3 iterations * 2 steps = 6 LCG steps
        let mut expected = host_in.clone();
        for i in 0..len_words {
            let mut x = u32::from_le_bytes(expected[i * 4..i * 4 + 4].try_into().unwrap());
            for _ in 0..6 {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (i as u32);
            }
            expected[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes());
        }

        let mut got_after_replay = vec![0u8; len_bytes as usize];
        backend.read_va(0, gpu0_rt, &mut got_after_replay).unwrap();
        assert_eq!(
            got_after_replay, expected,
            "Multi-node HIP graph replay + xGMI P2P output mismatch on GPU 0"
        );

        let mut got_scratch = vec![0u8; 4096];
        backend.read_va(1, gpu1_scratch, &mut got_scratch).unwrap();
        assert!(got_scratch.iter().all(|&b| b == 0xCC));

        // Error checks: invalid device, invalid queue, zero iterations, unmapped VA
        assert_eq!(
            backend.p2p_copy_between_devices(9, gpu1_dst, 0, gpu0_src, 64),
            Err(HipResult::ErrorInvalidDevice)
        );
        assert!(backend
            .p2p_copy_between_devices(1, 0xDEAD_BEEF_0000, 0, gpu0_src, 64)
            .is_err());
        assert_eq!(
            backend.replay_hip_graph(1, 999_999, &hip_graph, 1),
            Err(HipResult::ErrorInvalidHandle)
        );
        assert_eq!(
            backend.replay_hip_graph(1, qtok, &hip_graph, 0),
            Err(HipResult::ErrorInvalidValue)
        );

        backend.destroy_aql_queue(qtok).unwrap();
    }

    fn run_virtual_amd_multi_stream_event_sync_on_slot(
        rt: &mut AmdRuntime<VirtualAmdBackend>,
        dev_idx: usize,
        expected_name_needle: &str,
        expected_wave_size: i32,
        seed: u32,
    ) {
        rt.hip_set_device(dev_idx as i32).unwrap();
        let props = rt.hip_get_device_properties(dev_idx as i32).unwrap();
        let name_end = props.name.iter().position(|&b| b == 0).unwrap_or(props.name.len());
        let dev_name = std::str::from_utf8(&props.name[..name_end]).unwrap_or("");
        assert!(
            dev_name.contains(expected_name_needle),
            "slot {dev_idx} expected '{expected_name_needle}', got '{dev_name}'"
        );
        assert_eq!(props.warp_size, expected_wave_size);

        let hsaco = HsacoBuilder::new()
            .add_simple_kernel("gcl_step", 64, 16, 0, vec![0xbf; 32])
            .build();
        let module = rt.hip_module_load_data(&hsaco).unwrap();
        let func = rt.hip_module_get_function(module, "gcl_step").unwrap();

        let n_words = 512u32;
        let len_bytes = (n_words as u64) * 4;
        let steps_stage1 = 5u32;
        let steps_stage2 = 7u32;

        let d_buf = rt.hip_malloc(len_bytes).unwrap();
        let h_buf = rt.hip_host_malloc(len_bytes).unwrap();

        let input: Vec<u32> = (0..n_words)
            .map(|i| i.wrapping_mul(0x9E37_79B9) ^ seed)
            .collect();
        let mut expected = input.clone();
        for (idx, x) in expected.iter_mut().enumerate() {
            for _ in 0..(steps_stage1 + steps_stage2) {
                *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (idx as u32);
            }
        }
        let mut raw_in = Vec::with_capacity(len_bytes as usize);
        for &w in &input {
            raw_in.extend_from_slice(&w.to_le_bytes());
        }
        rt.backend_mut().write_va(dev_idx, h_buf, &raw_in).unwrap();

        let stream0 = rt.hip_stream_create().unwrap();
        let stream1 = rt.hip_stream_create().unwrap();
        let ev_stage1 = rt.hip_event_create().unwrap();
        let ev_stage2 = rt.hip_event_create().unwrap();

        let mut ka_stage1 = [0u8; 16];
        ka_stage1[0..8].copy_from_slice(&d_buf.to_le_bytes());
        ka_stage1[8..12].copy_from_slice(&n_words.to_le_bytes());
        ka_stage1[12..16].copy_from_slice(&steps_stage1.to_le_bytes());

        let mut ka_stage2 = [0u8; 16];
        ka_stage2[0..8].copy_from_slice(&d_buf.to_le_bytes());
        ka_stage2[8..12].copy_from_slice(&n_words.to_le_bytes());
        ka_stage2[12..16].copy_from_slice(&steps_stage2.to_le_bytes());

        let dispatches_before = rt.backend().stats().aql_dispatches;
        let barriers_before = rt.backend().stats().aql_barriers;
        let copies_before = rt.backend().stats().sdma_copies;

        // Stream 0: H2D -> HSACO stage 1 (5 steps) -> record ev_stage1
        rt.hip_memcpy_async(
            d_buf,
            h_buf,
            len_bytes,
            HipMemcpyKind::HostToDevice,
            Some(stream0),
        )
        .unwrap();
        rt.hip_module_launch_kernel(
            func,
            [n_words / 64, 1, 1],
            [64, 1, 1],
            0,
            Some(stream0),
            &ka_stage1,
        )
        .unwrap();
        rt.hip_event_record(ev_stage1, Some(stream0)).unwrap();
        rt.hip_event_query(ev_stage1).unwrap();
        rt.hip_event_synchronize(ev_stage1).unwrap();

        // Stream 1: wait on ev_stage1 -> HSACO stage 2 (7 steps) -> D2H -> record ev_stage2
        rt.hip_stream_wait_event(Some(stream1), ev_stage1, 0)
            .unwrap();
        rt.hip_module_launch_kernel(
            func,
            [n_words / 64, 1, 1],
            [64, 1, 1],
            0,
            Some(stream1),
            &ka_stage2,
        )
        .unwrap();
        rt.hip_memcpy_async(
            h_buf,
            d_buf,
            len_bytes,
            HipMemcpyKind::DeviceToHost,
            Some(stream1),
        )
        .unwrap();
        rt.hip_event_record(ev_stage2, Some(stream1)).unwrap();
        rt.hip_stream_synchronize(Some(stream1)).unwrap();
        rt.hip_event_query(ev_stage2).unwrap();

        let mut raw_out = vec![0u8; len_bytes as usize];
        rt.backend_mut()
            .read_va(dev_idx, h_buf, &mut raw_out)
            .unwrap();
        let got: Vec<u32> = raw_out
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        assert_eq!(
            got, expected,
            "Multi-stream HIP event sync + HSACO dispatch mismatch on {expected_name_needle} (slot {dev_idx})"
        );

        let st = rt.backend().stats();
        assert_eq!(st.aql_dispatches - dispatches_before, 2);
        assert_eq!(st.aql_barriers - barriers_before, 1);
        assert_eq!(st.sdma_copies - copies_before, 2);

        // Error checks for hip_stream_wait_event
        assert_eq!(
            rt.hip_stream_wait_event(Some(stream1), ev_stage1, 1),
            Err(HipResult::ErrorInvalidValue)
        );
        assert_eq!(
            rt.hip_stream_wait_event(Some(stream1), crate::hip_hsa::HipEventHandle(999_999), 0),
            Err(HipResult::ErrorInvalidHandle)
        );
        assert_eq!(
            rt.hip_stream_wait_event(Some(crate::hip_hsa::HipStreamHandle(999_999)), ev_stage1, 0),
            Err(HipResult::ErrorInvalidHandle)
        );

        rt.hip_event_destroy(ev_stage2).unwrap();
        rt.hip_event_destroy(ev_stage1).unwrap();
        rt.hip_stream_destroy(stream1).unwrap();
        rt.hip_stream_destroy(stream0).unwrap();
        rt.hip_module_unload(module).unwrap();
        rt.hip_free(h_buf).unwrap();
        rt.hip_free(d_buf).unwrap();
    }

    #[test]
    fn test_virtual_amd_multi_stream_event_sync_and_kernel_dispatch() {
        let mut rt = AmdRuntime::new(VirtualAmdBackend::default());
        rt.hip_init(0).unwrap();

        // RDNA4 RX 9070 XT (wave32) at slot 3
        run_virtual_amd_multi_stream_event_sync_on_slot(
            &mut rt,
            3,
            "RX 9070 XT",
            32,
            0x9070_0001,
        );

        // CDNA3 MI300X (wave64, 192 GiB HBM3) at slot 5
        run_virtual_amd_multi_stream_event_sync_on_slot(
            &mut rt,
            5,
            "MI300X",
            64,
            0x0300_0002,
        );
    }

    #[test]
    fn test_virtual_amd_5_cross_vendor_algorithms_hip() {
        use crate::compute_algos::*;

        let mut rt = AmdRuntime::new(VirtualAmdBackend::default());
        rt.hip_init(0).unwrap();
        let dev_idx = 5; // MI300X (CDNA3 gfx942, MFMA)
        rt.hip_set_device(dev_idx as i32).unwrap();

        let hsaco = HsacoBuilder::new()
            .add_simple_kernel(KERNEL_GEMM_F16_BF16_F32, 64, 44, 0, vec![0xbf; 32])
            .add_simple_kernel(KERNEL_BLELLOCH_SCAN_U32, 64, 24, 0, vec![0xbf; 32])
            .add_simple_kernel(KERNEL_RADIX_SORT_PASS_U32, 64, 24, 0, vec![0xbf; 32])
            .add_simple_kernel(KERNEL_FLASH_ATTENTION_TILE_F32, 64, 56, 0, vec![0xbf; 32])
            .add_simple_kernel(KERNEL_SHA256_BLOCKS, 64, 24, 0, vec![0xbf; 32])
            .build();
        let module = rt.hip_module_load_data(&hsaco).unwrap();

        // 1. Tiled FP16/BF16 -> FP32 GEMM
        let (m, n, k) = (17usize, 19usize, 23usize);
        let a_f32: Vec<f32> = (0..m * k).map(|i| ((i % 13) as f32 - 6.0) * 0.25).collect();
        let b_f32: Vec<f32> = (0..k * n).map(|i| ((i % 11) as f32 - 5.0) * 0.25).collect();
        let f_gemm = rt.hip_module_get_function(module, KERNEL_GEMM_F16_BF16_F32).unwrap();
        for &mode in &[GEMM_MODE_FP16, GEMM_MODE_BF16] {
            let a_u16: Vec<u16> = a_f32.iter().map(|&v| if mode == GEMM_MODE_BF16 { f32_to_bf16(v) } else { f32_to_f16(v) }).collect();
            let b_u16: Vec<u16> = b_f32.iter().map(|&v| if mode == GEMM_MODE_BF16 { f32_to_bf16(v) } else { f32_to_f16(v) }).collect();
            let d_a = rt.hip_malloc((a_u16.len() * 2).max(4096) as u64).unwrap();
            let d_b = rt.hip_malloc((b_u16.len() * 2).max(4096) as u64).unwrap();
            let d_c = rt.hip_malloc((m * n * 4).max(4096) as u64).unwrap();
            let a_bytes: Vec<u8> = a_u16.iter().flat_map(|v| v.to_le_bytes()).collect();
            let b_bytes: Vec<u8> = b_u16.iter().flat_map(|v| v.to_le_bytes()).collect();
            rt.backend_mut().write_va(dev_idx, d_a, &a_bytes).unwrap();
            rt.backend_mut().write_va(dev_idx, d_b, &b_bytes).unwrap();
            let mut ka = [0u8; 44];
            ka[0..8].copy_from_slice(&d_c.to_le_bytes());
            ka[8..16].copy_from_slice(&d_a.to_le_bytes());
            ka[16..24].copy_from_slice(&d_b.to_le_bytes());
            ka[24..28].copy_from_slice(&(m as u32).to_le_bytes());
            ka[28..32].copy_from_slice(&(n as u32).to_le_bytes());
            ka[32..36].copy_from_slice(&(k as u32).to_le_bytes());
            ka[36..40].copy_from_slice(&mode.to_le_bytes());
            ka[40..44].copy_from_slice(&8u32.to_le_bytes());
            rt.hip_module_launch_kernel(f_gemm, [1, 1, 1], [64, 1, 1], 0, None, &ka).unwrap();
            let mut out = vec![0u8; m * n * 4];
            rt.backend_mut().read_va(dev_idx, d_c, &mut out).unwrap();
            let got: Vec<f32> = out.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            for i in 0..m {
                for j in 0..n {
                    let mut ref_v = 0.0f32;
                    for kk in 0..k {
                        let av = if mode == GEMM_MODE_BF16 { bf16_to_f32(a_u16[i * k + kk]) } else { f16_to_f32(a_u16[i * k + kk]) };
                        let bv = if mode == GEMM_MODE_BF16 { bf16_to_f32(b_u16[kk * n + j]) } else { f16_to_f32(b_u16[kk * n + j]) };
                        ref_v += av * bv;
                    }
                    assert!((got[i * n + j] - ref_v).abs() < 1e-4);
                }
            }
            rt.hip_free(d_a).unwrap();
            rt.hip_free(d_b).unwrap();
            rt.hip_free(d_c).unwrap();
        }

        // 2. Blelloch Parallel Prefix-Scan (exclusive & inclusive)
        let f_scan = rt.hip_module_get_function(module, KERNEL_BLELLOCH_SCAN_U32).unwrap();
        let scan_in: Vec<u32> = (0..137u32).map(|i| (i * 7 + 3) % 29).collect();
        let d_in = rt.hip_malloc(4096).unwrap();
        let d_out = rt.hip_malloc(4096).unwrap();
        let scan_bytes: Vec<u8> = scan_in.iter().flat_map(|v| v.to_le_bytes()).collect();
        rt.backend_mut().write_va(dev_idx, d_in, &scan_bytes).unwrap();
        for &incl in &[0u32, 1u32] {
            let mut ka = [0u8; 24];
            ka[0..8].copy_from_slice(&d_out.to_le_bytes());
            ka[8..16].copy_from_slice(&d_in.to_le_bytes());
            ka[16..20].copy_from_slice(&(scan_in.len() as u32).to_le_bytes());
            ka[20..24].copy_from_slice(&incl.to_le_bytes());
            rt.hip_module_launch_kernel(f_scan, [1, 1, 1], [64, 1, 1], 0, None, &ka).unwrap();
            let mut out = vec![0u8; scan_in.len() * 4];
            rt.backend_mut().read_va(dev_idx, d_out, &mut out).unwrap();
            let got: Vec<u32> = out.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
            let mut sum = 0u32;
            let expected: Vec<u32> = scan_in.iter().map(|&x| {
                if incl != 0 { sum = sum.wrapping_add(x); sum } else { let r = sum; sum = sum.wrapping_add(x); r }
            }).collect();
            assert_eq!(got, expected);
        }

        // 3. 4-pass 8-bit Radix Sort
        let f_radix = rt.hip_module_get_function(module, KERNEL_RADIX_SORT_PASS_U32).unwrap();
        let sort_in: Vec<u32> = (0..193u32).map(|i| i.wrapping_mul(0x9E37_79B9) ^ 0xA5A5_5A5A).collect();
        let mut sort_expected = sort_in.clone();
        sort_expected.sort_unstable();
        let sort_bytes: Vec<u8> = sort_in.iter().flat_map(|v| v.to_le_bytes()).collect();
        rt.backend_mut().write_va(dev_idx, d_in, &sort_bytes).unwrap();
        let (mut src_va, mut dst_va) = (d_in, d_out);
        for shift in [0u32, 8, 16, 24] {
            let mut ka = [0u8; 24];
            ka[0..8].copy_from_slice(&dst_va.to_le_bytes());
            ka[8..16].copy_from_slice(&src_va.to_le_bytes());
            ka[16..20].copy_from_slice(&(sort_in.len() as u32).to_le_bytes());
            ka[20..24].copy_from_slice(&shift.to_le_bytes());
            rt.hip_module_launch_kernel(f_radix, [1, 1, 1], [64, 1, 1], 0, None, &ka).unwrap();
            core::mem::swap(&mut src_va, &mut dst_va);
        }
        let mut sort_out = vec![0u8; sort_in.len() * 4];
        rt.backend_mut().read_va(dev_idx, src_va, &mut sort_out).unwrap();
        let got_sorted: Vec<u32> = sort_out.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(got_sorted, sort_expected);
        rt.hip_free(d_in).unwrap();
        rt.hip_free(d_out).unwrap();

        // 4. Online-Softmax FlashAttention Tile Kernel
        let f_fa = rt.hip_module_get_function(module, KERNEL_FLASH_ATTENTION_TILE_F32).unwrap();
        let (seq_q, seq_kv, head_dim) = (12usize, 18usize, 8usize);
        let scale = 1.0f32 / (head_dim as f32).sqrt();
        let q: Vec<f32> = (0..seq_q * head_dim).map(|i| ((i % 7) as f32 - 3.0) * 0.2).collect();
        let kv_k: Vec<f32> = (0..seq_kv * head_dim).map(|i| ((i % 9) as f32 - 4.0) * 0.15).collect();
        let kv_v: Vec<f32> = (0..seq_kv * head_dim).map(|i| ((i % 11) as f32 - 5.0) * 0.1).collect();
        let d_q = rt.hip_malloc(4096).unwrap();
        let d_k = rt.hip_malloc(4096).unwrap();
        let d_v = rt.hip_malloc(4096).unwrap();
        let d_o = rt.hip_malloc(4096).unwrap();
        rt.backend_mut().write_va(dev_idx, d_q, &q.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        rt.backend_mut().write_va(dev_idx, d_k, &kv_k.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        rt.backend_mut().write_va(dev_idx, d_v, &kv_v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        for &causal in &[0u32, 1u32] {
            let mut ka = [0u8; 56];
            ka[0..8].copy_from_slice(&d_o.to_le_bytes());
            ka[8..16].copy_from_slice(&d_q.to_le_bytes());
            ka[16..24].copy_from_slice(&d_k.to_le_bytes());
            ka[24..32].copy_from_slice(&d_v.to_le_bytes());
            ka[32..36].copy_from_slice(&(seq_q as u32).to_le_bytes());
            ka[36..40].copy_from_slice(&(seq_kv as u32).to_le_bytes());
            ka[40..44].copy_from_slice(&(head_dim as u32).to_le_bytes());
            ka[44..48].copy_from_slice(&scale.to_bits().to_le_bytes());
            ka[48..52].copy_from_slice(&5u32.to_le_bytes());
            ka[52..56].copy_from_slice(&causal.to_le_bytes());
            rt.hip_module_launch_kernel(f_fa, [1, 1, 1], [64, 1, 1], 0, None, &ka).unwrap();
            let mut o_raw = vec![0u8; seq_q * head_dim * 4];
            rt.backend_mut().read_va(dev_idx, d_o, &mut o_raw).unwrap();
            let got_o: Vec<f32> = o_raw.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            for i in 0..seq_q {
                let mut scores = vec![f32::NEG_INFINITY; seq_kv];
                let mut mx = f32::NEG_INFINITY;
                for j in 0..seq_kv {
                    if causal != 0 && j > i { continue; }
                    let dot: f32 = (0..head_dim).map(|d| q[i * head_dim + d] * kv_k[j * head_dim + d]).sum();
                    scores[j] = dot * scale;
                    mx = mx.max(scores[j]);
                }
                let exps: Vec<f32> = scores.iter().map(|&s| if s.is_finite() { (s - mx).exp() } else { 0.0 }).collect();
                let denom: f32 = exps.iter().sum();
                for d in 0..head_dim {
                    let ref_o: f32 = (0..seq_kv).map(|j| exps[j] * kv_v[j * head_dim + d]).sum::<f32>() / denom;
                    assert!((got_o[i * head_dim + d] - ref_o).abs() < 1e-5);
                }
            }
        }
        rt.hip_free(d_q).unwrap();
        rt.hip_free(d_k).unwrap();
        rt.hip_free(d_v).unwrap();
        rt.hip_free(d_o).unwrap();

        // 5. Parallel SHA-256 Block Hashing (FIPS 180-4 vectors "" and "abc")
        let f_sha = rt.hip_module_get_function(module, KERNEL_SHA256_BLOCKS).unwrap();
        let mut blocks = Vec::new();
        blocks.extend_from_slice(&sha256_pad_single_block(b""));
        blocks.extend_from_slice(&sha256_pad_single_block(b"abc"));
        let d_sha_in = rt.hip_malloc(4096).unwrap();
        let d_sha_out = rt.hip_malloc(4096).unwrap();
        rt.backend_mut().write_va(dev_idx, d_sha_in, &blocks).unwrap();
        let mut ka = [0u8; 24];
        ka[0..8].copy_from_slice(&d_sha_out.to_le_bytes());
        ka[8..16].copy_from_slice(&d_sha_in.to_le_bytes());
        ka[16..20].copy_from_slice(&2u32.to_le_bytes());
        rt.hip_module_launch_kernel(f_sha, [1, 1, 1], [64, 1, 1], 0, None, &ka).unwrap();
        let mut digests = [0u8; 64];
        rt.backend_mut().read_va(dev_idx, d_sha_out, &mut digests).unwrap();
        assert_eq!(&digests[0..32], &[
            0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f, 0xb9, 0x24,
            0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b, 0x78, 0x52, 0xb8, 0x55,
        ]);
        assert_eq!(&digests[32..64], &[
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22, 0x23,
            0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad,
        ]);
        rt.hip_free(d_sha_in).unwrap();
        rt.hip_free(d_sha_out).unwrap();
        rt.hip_module_unload(module).unwrap();
    }
}
