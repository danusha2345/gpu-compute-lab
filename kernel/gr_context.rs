// SPDX-License-Identifier: GPL-2.0-only
//! GA102, R535. Linux v7.3 nvkm/subdev/gsp/rm/r535/{gr.c,nvrm/{gr,fifo}.h}.
//! One reserved VRAM extent and a single 512 MiB VA window. The golden
//! channel must be freed before its handle is reused. Keep both sets of
//! private buffers and all globals pinned until the VASpace is retired.
use crate::{
    ce_channel::{CLIENT, HANDLE},
    nv_mmu::{
        self as mmu, Access,
        Aperture::{Sys, Vram},
        PAGE,
    },
};

const WINDOW: u64 = 0x80_6000_0000;
const LIMIT: u64 = 256 << 20;
const TABLE_BYTES: usize = 257 * PAGE as usize;
const PRIV: u64 = 1 << 5; // nvkm/subdev/mmu/vmmgp100.c
const INVALID: i32 = -22;
const BAD_IMAGE: i32 = -84;
type Sizes = [u32; 8];

/// GR0 has 25 (size, alignment) pairs. Preserve raw sizes for diagnostics
/// even if a buffer needed by our configuration is missing. R535 chooses
/// page and VA alignment itself, independently of the alignment field.
pub(crate) fn sizes(params: &[u8]) -> Option<Sizes> {
    let params: &[u8; 1600] = params.try_into().ok()?;
    let info = params.as_chunks::<8>().0;
    let mut result = [0; 8];
    for (dst, idx) in result.iter_mut().zip([0, 16, 17, 13, 19, 20, 23, 24]) {
        let field = info.get(idx)?;
        *dst = u32::from_le_bytes(field[..4].try_into().ok()?);
    }
    Some(result)
}

#[derive(Clone, Copy, Default)]
struct Buffer {
    offset: u64,
    va: u64,
    size: u64,
    id: u16,
    normal_private: bool,
}

// Called only for bounded sizes/offsets and power-of-two alignments.
fn align(x: u64, a: u64) -> u64 {
    (x + a - 1) & !(a - 1)
}

struct Plan {
    buffers: [Buffer; 11],
    reserve: u64,
    alignment: u64,
    pages: u32,
}

impl Plan {
    fn new(raw: Sizes) -> Option<Self> {
        let [main, patch, bundle, pool, attr, rtv, fecs, access] = raw;
        // PRIV_ACCESS_MAP gives two independent, read-only allocations.
        // Only MAIN and PATCH need a second instance in the normal phase.
        let order = [
            (0, main),
            (2, patch),
            (3, bundle),
            (4, pool),
            (5, attr),
            (6, rtv),
            (9, fecs),
            (10, access),
            (11, access),
            (0, main),
            (2, patch),
        ];
        let mut buffers = [Buffer::default(); 11];
        let (mut physical, mut virtual_end, mut alignment, mut pages) = (0, WINDOW, PAGE, 0);
        for (index, (buf, (id, value))) in buffers.iter_mut().zip(order).enumerate() {
            if value == 0 {
                if matches!(id, 6 | 9) {
                    continue;
                }
                return None;
            }
            let mut size = u64::from(value);
            if id == 0 {
                size = align(size, PAGE) + 64 * PAGE; // per-subcontext headers
            }
            if size > LIMIT {
                return None;
            }
            let page = if size >= 1 << 21 {
                1 << 21
            } else if size >= 1 << 16 {
                1 << 16
            } else {
                PAGE
            };
            let va_align = if id == 5 {
                size.next_power_of_two().max(PAGE)
            } else {
                page
            };
            let offset = align(physical, page);
            let va = align(virtual_end, va_align);
            let length = align(size, PAGE);
            physical = offset + length;
            virtual_end = va + length;
            alignment = alignment.max(page);
            pages += (length / PAGE) as u32;
            if physical > LIMIT || virtual_end > WINDOW + (1 << 29) {
                return None;
            }
            *buf = Buffer {
                offset,
                va,
                size,
                id,
                normal_private: index >= 9,
            };
        }
        // The allocator guarantees 4 KiB only. A single aligned start
        // preserves all relative physical alignments regardless of base.
        let reserve = physical + alignment - PAGE;
        if reserve > LIMIT {
            return None;
        }
        Some(Self {
            buffers,
            reserve,
            alignment,
            pages,
        })
    }

    fn base(&self, pa: u64) -> Option<u64> {
        if pa < 1 << 20 || !pa.is_multiple_of(PAGE) || pa > (1 << 37) - self.reserve {
            return None;
        }
        Some(align(pa, self.alignment))
    }

    // Keep the golden tree at pa + reserve. Alignment slack is split
    // between the two ends of the context allocation. The tail can be
    // empty, so also try the prefix. Never use internal padding.
    fn slack(&self, pa: u64, bytes: u64) -> Option<(u64, u64, u64)> {
        if bytes != self.reserve + 261 * PAGE || bytes > LIMIT || pa > (1 << 37) - bytes {
            return None;
        }
        let base = self.base(pa)?;
        let pd = pa + self.reserve;
        let mut end = base;
        for b in self.buffers.iter().filter(|b| b.size != 0) {
            let last = base
                .checked_add(b.offset)?
                .checked_add(align(b.size, PAGE))?;
            if last > pd {
                return None;
            }
            end = end.max(last);
        }
        Some((base, end, pd))
    }

    fn data_pa(&self, pa: u64, bytes: u64) -> Option<u64> {
        let (base, end, pd) = self.slack(pa, bytes)?;
        if pd.checked_sub(end)? >= 2 * PAGE {
            Some(pd - 2 * PAGE)
        } else if base - pa >= 2 * PAGE {
            Some(pa)
        } else {
            None
        }
    }

    fn ops_pa(&self, pa: u64, bytes: u64, count: u32) -> Option<u64> {
        if !(2..=8).contains(&count) {
            return None;
        }
        let (base, end, pd) = self.slack(pa, bytes)?;
        // Keep the address of the existing data pair independent of count.
        // Only use a single contiguous run, even if the free space is split.
        let data = self.data_pa(pa, bytes)?;
        let prefix = if data == pa { pa + 2 * PAGE } else { pa };
        let tail = if data == pa { pd } else { data };
        let len = u64::from(count) * PAGE;
        if tail.checked_sub(end)? >= len {
            Some(tail - len)
        } else if base.checked_sub(prefix)? >= len {
            Some(prefix)
        } else {
            None
        }
    }
}

pub(crate) fn bytes(sizes: Sizes) -> Option<u64> {
    Some(Plan::new(sizes)?.reserve)
}

pub(crate) fn mapped(sizes: Sizes) -> Option<u32> {
    Some(Plan::new(sizes)?.pages)
}

unsafe fn snapshot_plan(sizes: *const u32) -> Option<Plan> {
    if sizes.is_null()
        || !sizes.is_aligned()
        || sizes.addr().checked_add(size_of::<Sizes>()).is_none()
    {
        return None;
    }
    // SAFETY: the caller holds the immutable GR0 snapshot through this call.
    Plan::new(unsafe { sizes.cast::<Sizes>().read() })
}

/// Return the physical SRC page of a contiguous SRC/DST pair, or zero.
/// The reservation includes the 261 pages of the golden tree.
///
/// # Safety
/// Caller provides eight readable, stable u32 sizes and owns the entire
/// pinned VRAM reservation. Keep it pinned until the VASpace is retired.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_data_pa(pa: u64, bytes: u64, sizes: *const u32) -> u64 {
    // SAFETY: the caller holds the immutable GR0 snapshot through this call.
    unsafe { snapshot_plan(sizes) }
        .and_then(|plan| plan.data_pa(pa, bytes))
        .unwrap_or(0)
}

/// Physical base of 2..=8 contiguous OPS pages disjoint from SRC/DST.
/// Returns zero if the lease has no suitable run or its geometry is invalid.
///
/// # Safety
/// Use the same immutable sizes and pinned lease as gcl_gr_data_pa.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_ops_pa(pa: u64, bytes: u64, sizes: *const u32, count: u32) -> u64 {
    // SAFETY: the caller holds the immutable GR0 snapshot through this call.
    unsafe { snapshot_plan(sizes) }
        .and_then(|plan| plan.ops_pa(pa, bytes, count))
        .unwrap_or(0)
}

/// NV2080_CTRL_GPU_PROMOTE_CTX_PARAMS, without the RM control header.
pub(crate) fn promote(sizes: Sizes, pa: u64, golden: bool, out: &mut [u8]) -> Option<()> {
    let plan = Plan::new(sizes)?;
    let base = plan.base(pa)?;
    let out: &mut [u8; 560] = out.try_into().ok()?;
    out.fill(0);
    out[0..4].copy_from_slice(&1u32.to_le_bytes()); // GR0
    out[12..16].copy_from_slice(&CLIENT.to_le_bytes());
    out[16..20].copy_from_slice(&HANDLE.to_le_bytes());
    let mut count = 0u32;
    let mut entries = out[48..].as_chunks_mut::<32>().0.iter_mut();
    // List private buffers first in both phases, then globals in ID order.
    let live = || plan.buffers.iter().filter(|b| b.size != 0);
    let private = live().filter(|b| b.id <= 2 && b.normal_private != golden);
    let globals = live().filter(|b| b.id > 2 && (golden || b.id != 11));
    for b in private.chain(globals) {
        let e = entries.next()?;
        if b.id <= 2 || (golden && b.id >= 9) {
            e[0..8].copy_from_slice(&(base + b.offset).to_le_bytes());
            e[16..24].copy_from_slice(&b.size.to_le_bytes());
            e[24..28].copy_from_slice(&4u32.to_le_bytes()); // VIDMEM
            e[30] = 1; // bInitialize
        }
        if golden && b.id == 10 {
            e[31] = 1; // bNonmapped, restricted map for subsequent channels
        } else {
            e[8..16].copy_from_slice(&b.va.to_le_bytes());
        }
        e[28..30].copy_from_slice(&b.id.to_le_bytes());
        count += 1;
    }
    out[40..44].copy_from_slice(&count.to_le_bytes());
    Some(())
}

// Validate every word in the image, including empty tables, alignment
// gaps and the unused big halves of dual PDEs. Never follow a DMA address
// or a pointer found in a table. Only our planned VA determines the index.
pub(crate) fn golden(raw: Sizes, pa: u64, pd: u64, image: &mut [u64]) -> Option<()> {
    let plan = Plan::new(raw)?;
    let base = plan.base(pa)?;
    if image.len() != TABLE_BYTES / 8
        || pa + plan.reserve != pd
        || !pd.is_multiple_of(PAGE)
        || pd > (1 << 37) - 261 * PAGE
    {
        return None;
    }
    image.fill(0);
    tables(&plan, base, pd + 4 * PAGE, image, true, Vram)?;
    tables(&plan, base, pd + 4 * PAGE, image, false, Vram)
}

fn tables(
    plan: &Plan,
    base: u64,
    dma: u64,
    image: &mut [u64],
    write: bool,
    aperture: mmu::Aperture,
) -> Option<()> {
    let (directory, leaves) = image.split_at_mut_checked(512)?;
    let mut cursor = 0;
    for b in plan.buffers.iter().filter(|b| b.size != 0) {
        let start = ((b.va - WINDOW) / PAGE) as usize;
        let end = start + (align(b.size, PAGE) / PAGE) as usize;
        if !write && !zero(leaves.get(cursor..start)?) {
            return None;
        }
        let access = if b.id >= 10 {
            Access::ReadOnly
        } else {
            Access::Atomic
        };
        for (index, slot) in leaves.get_mut(start..end)?.iter_mut().enumerate() {
            let addr = base + b.offset + index as u64 * PAGE;
            let raw = mmu::pte(addr, Vram, access, true)? | PRIV;
            word(slot, raw, write)?;
        }
        cursor = end;
    }
    if !write && !zero(leaves.get(cursor..)?) {
        return None;
    }
    let pairs = directory.as_chunks_mut::<2>().0;
    for (i, (pde, pt)) in pairs.iter_mut().zip(leaves.chunks_exact(512)).enumerate() {
        let raw = if zero(pt) {
            0
        } else {
            mmu::pde(dma + (i as u64 + 1) * PAGE, aperture)?
        };
        word(&mut pde[0], 0, write)?;
        word(&mut pde[1], raw, write)?;
    }
    Some(())
}

fn zero(words: &[u64]) -> bool {
    words
        .iter()
        .all(|w| unsafe { core::ptr::read_volatile(w) } == 0)
}

fn word(slot: &mut u64, raw: u64, write: bool) -> Option<()> {
    if write {
        *slot = raw.to_le();
    } else if unsafe { core::ptr::read_volatile(slot) } != raw.to_le() {
        return None;
    }
    Some(())
}

/// # Safety
/// Caller owns a contiguous coherent SYS allocation (PDE0 + 256 PTs)
/// and supplies eight readable u32 sizes outside that allocation. No
/// concurrent access. Build only before publishing PDE1[3]. The caller
/// reserves bytes(sizes) at pa and provides DMA ordering before publish.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_tables(
    cpu: *mut u8,
    len: usize,
    dma: u64,
    pa: u64,
    sizes: *const u32,
    build: u32,
) -> i32 {
    let (addr, src) = (cpu as usize, sizes as usize);
    if cpu.is_null()
        || sizes.is_null()
        || len != TABLE_BYTES
        || build > 1
        || !addr.is_multiple_of(align_of::<u64>())
        || !sizes.is_aligned()
        || addr.checked_add(len).is_none()
        || src.checked_add(size_of::<Sizes>()).is_none()
        || (addr < src + size_of::<Sizes>() && src < addr + len)
        || dma == 0
        || !dma.is_multiple_of(PAGE)
        || dma > (1 << 47) - TABLE_BYTES as u64
    {
        return INVALID;
    }
    let Some(plan) = Plan::new(unsafe { sizes.cast::<Sizes>().read() }) else {
        return INVALID;
    };
    let Some(base) = plan.base(pa) else {
        return INVALID;
    };
    if build == 1 {
        unsafe { cpu.write_bytes(0, len) };
    }
    let image = unsafe { core::slice::from_raw_parts_mut(cpu.cast::<u64>(), len / 8) };
    if (build == 1 && tables(&plan, base, dma, image, true, Sys).is_none())
        || tables(&plan, base, dma, image, false, Sys).is_none()
    {
        return BAD_IMAGE;
    }
    0
}

#[cfg(test)]
#[path = "gr_context_tests.rs"]
mod tests;
