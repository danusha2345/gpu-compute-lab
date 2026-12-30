//! Panic-free `no_std` GR compute & CE DMA pushbuffer encoders for `gcl_kmdf.sys`.
//! Matches `win/gcl_kmdf/gcl_hw.c` bit-for-bit using `.get()` / `.get_mut()` exclusively
//! (zero `core::panicking::panic_bounds_check` references).

const SUBCH_HOST: u32 = 0;
const SUBCH_COMPUTE: u32 = 1;
const SUBCH_COPY: u32 = 4;
const MAX_CE_CHUNK: u64 = 64u64 << 20;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CeBatchItem {
    pub src_va: u64,
    pub dst_va: u64,
    pub len: u32,
    pub pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<CeBatchItem>() == 24);
};

#[inline]
const fn hdr(subch: u32, inc: u32, count: u32, byte_off: u32) -> u32 {
    ((inc & 0x7) << 29)
        | ((count & 0x1fff) << 16)
        | ((subch & 0x7) << 13)
        | ((byte_off >> 2) & 0x1fff)
}

struct PushWriter<'a> {
    buf: &'a mut [u32],
    nw: usize,
}

impl<'a> PushWriter<'a> {
    #[inline]
    fn new(buf: &'a mut [u32]) -> Self {
        Self { buf, nw: 0 }
    }

    #[inline]
    fn push(&mut self, word: u32) -> bool {
        if let Some(slot) = self.buf.get_mut(self.nw) {
            *slot = word;
            self.nw += 1;
            true
        } else {
            false
        }
    }

    #[inline]
    fn len(&self) -> usize {
        self.nw
    }
}

fn write_channel_state(
    w: &mut PushWriter<'_>,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    lmem_max_sm_count: u32,
    has_tex_pool: bool,
    tsc_va: u64,
    tic_va: u64,
) {
    let cls = if compute_class != 0 { compute_class } else { 0xc7c0 };
    w.push(hdr(SUBCH_COMPUTE, 1, 1, 0x000));
    w.push(cls);
    w.push(hdr(SUBCH_COMPUTE, 1, 2, 0x2a0));
    w.push(0);
    w.push(0xfe00_0000);
    w.push(hdr(SUBCH_COMPUTE, 1, 2, 0x7b0));
    w.push(0);
    w.push(0xff00_0000);
    if lmem_va != 0 {
        let sm_cnt = if lmem_max_sm_count != 0 {
            lmem_max_sm_count & 0x1ff
        } else {
            0xff
        };
        w.push(hdr(SUBCH_COMPUTE, 1, 2, 0x790));
        w.push(((lmem_va >> 32) as u32) & 0x1_ffff);
        w.push(lmem_va as u32);
        w.push(hdr(SUBCH_COMPUTE, 1, 3, 0x2e4));
        w.push(((lmem_per_tpc >> 32) as u32) & 0xff);
        w.push(lmem_per_tpc as u32);
        w.push(sm_cnt);
    } else if lmem_max_sm_count != 0 {
        // Explicit MAX_SM_COUNT restore (e.g. 0xff) after releasing a throttled high-LMEM pool.
        w.push(hdr(SUBCH_COMPUTE, 1, 1, 0x2ec));
        w.push(lmem_max_sm_count & 0x1ff);
    }
    if has_tex_pool {
        w.push(hdr(SUBCH_COMPUTE, 1, 3, 0x155c));
        w.push((tsc_va >> 32) as u32);
        w.push(tsc_va as u32);
        w.push(255);
        w.push(hdr(SUBCH_COMPUTE, 1, 3, 0x1574));
        w.push((tic_va >> 32) as u32);
        w.push(tic_va as u32);
        w.push(1023);
        w.push(hdr(SUBCH_COMPUTE, 1, 1, 0x0244));
        w.push(0);
        w.push(hdr(SUBCH_COMPUTE, 1, 1, 0x1424));
        w.push(0);
    }
}

/// Encodes standalone GR channel state setup (`GclEmitChannelState`) with optional `MAX_SM_COUNT`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hw_emit_channel_state_ex(
    out: *mut u32,
    cap: usize,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    lmem_max_sm_count: u32,
    has_tex_pool: u32,
    tsc_va: u64,
    tic_va: u64,
) -> u32 {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    let mut w = PushWriter::new(slice);
    write_channel_state(
        &mut w,
        compute_class,
        lmem_va,
        lmem_per_tpc,
        lmem_max_sm_count,
        has_tex_pool != 0,
        tsc_va,
        tic_va,
    );
    w.len() as u32
}

/// Encodes standalone GR channel state setup (`GclEmitChannelState`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hw_emit_channel_state(
    out: *mut u32,
    cap: usize,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    has_tex_pool: u32,
    tsc_va: u64,
    tic_va: u64,
) -> u32 {
    unsafe {
        gcl_hw_emit_channel_state_ex(
            out,
            cap,
            compute_class,
            lmem_va,
            lmem_per_tpc,
            0,
            has_tex_pool,
            tsc_va,
            tic_va,
        )
    }
}

/// Encodes optional CE2 acquire, optional GR channel state (with `MAX_SM_COUNT`), and QMD launch.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hw_emit_compute_push_ex(
    out: *mut u32,
    cap: usize,
    need_ce2_acq: u32,
    va_ce2_sem: u64,
    ce2_tag: u32,
    need_state: u32,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    lmem_max_sm_count: u32,
    has_tex_pool: u32,
    tsc_va: u64,
    tic_va: u64,
    va_qmd: u64,
) -> u32 {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    let mut w = PushWriter::new(slice);
    if need_ce2_acq != 0 {
        w.push(hdr(SUBCH_HOST, 1, 5, 0x5c));
        w.push(va_ce2_sem as u32);
        w.push(((va_ce2_sem >> 32) as u32) & 0xff);
        w.push(ce2_tag);
        w.push(0);
        w.push(0x0000_1003);
    }
    if need_state != 0 {
        write_channel_state(
            &mut w,
            compute_class,
            lmem_va,
            lmem_per_tpc,
            lmem_max_sm_count,
            has_tex_pool != 0,
            tsc_va,
            tic_va,
        );
    }
    w.push(hdr(SUBCH_COMPUTE, 1, 1, 0x2b4));
    w.push((va_qmd >> 8) as u32);
    w.push(hdr(SUBCH_COMPUTE, 1, 1, 0x2c0));
    w.push(3);
    w.len() as u32
}

/// Encodes optional CE2 acquire, optional GR channel state, and QMD launch (`GclEmitComputePush`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hw_emit_compute_push(
    out: *mut u32,
    cap: usize,
    need_ce2_acq: u32,
    va_ce2_sem: u64,
    ce2_tag: u32,
    need_state: u32,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    has_tex_pool: u32,
    tsc_va: u64,
    tic_va: u64,
    va_qmd: u64,
) -> u32 {
    unsafe {
        gcl_hw_emit_compute_push_ex(
            out,
            cap,
            need_ce2_acq,
            va_ce2_sem,
            ce2_tag,
            need_state,
            compute_class,
            lmem_va,
            lmem_per_tpc,
            0,
            has_tex_pool,
            tsc_va,
            tic_va,
            va_qmd,
        )
    }
}

/// Encodes CE linear DMA copy pushbuffer chunks (<=64 MiB each) + semaphore release (+ optional WFI).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hw_emit_ce_linear(
    out: *mut u32,
    cap: usize,
    copy_class: u32,
    src_va: u64,
    dst_va: u64,
    total_bytes: u64,
    start_done: u64,
    max_words: u32,
    va_sem: u64,
    tag: u32,
    emit_gr_wfi: u32,
    out_done: *mut u64,
) -> u32 {
    if out.is_null() || cap == 0 || out_done.is_null() {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    let mut w = PushWriter::new(slice);
    let cls = if copy_class != 0 { copy_class } else { 0xc7b5 };
    w.push(hdr(SUBCH_COPY, 1, 1, 0x000));
    w.push(cls);

    let limit = (max_words as usize).min(cap);
    let mut done = start_done;
    while done < total_bytes && w.len().saturating_add(16) < limit {
        let rem = total_bytes.saturating_sub(done);
        let chunk = if rem > MAX_CE_CHUNK { MAX_CE_CHUNK } else { rem };
        let s_va = src_va.wrapping_add(done);
        let d_va = dst_va.wrapping_add(done);
        w.push(hdr(SUBCH_COPY, 1, 4, 0x400));
        w.push((s_va >> 32) as u32);
        w.push(s_va as u32);
        w.push((d_va >> 32) as u32);
        w.push(d_va as u32);
        w.push(hdr(SUBCH_COPY, 1, 1, 0x418));
        w.push(chunk as u32);
        w.push(hdr(SUBCH_COPY, 1, 1, 0x300));
        w.push(2 | 4 | (1 << 7) | (1 << 8));
        done = done.saturating_add(chunk);
    }

    w.push(hdr(SUBCH_COPY, 1, 3, 0x240));
    w.push((va_sem >> 32) as u32);
    w.push(va_sem as u32);
    w.push(tag);
    w.push(hdr(SUBCH_COPY, 1, 1, 0x300));
    w.push(4 | 8);
    if emit_gr_wfi != 0 {
        w.push(hdr(SUBCH_HOST, 1, 1, 0x78));
        w.push(1);
    }
    unsafe {
        *out_done = done;
    }
    w.len() as u32
}

/// Encodes a pitched 2D CE DMA copy pushbuffer + semaphore release (`GclHwCeCopy2D`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hw_emit_ce_copy2d(
    out: *mut u32,
    cap: usize,
    copy_class: u32,
    src_va: u64,
    dst_va: u64,
    src_pitch: u32,
    dst_pitch: u32,
    width: u32,
    height: u32,
    va_sem: u64,
    tag: u32,
) -> u32 {
    if out.is_null() || cap < 24 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    let mut w = PushWriter::new(slice);
    let cls = if copy_class != 0 { copy_class } else { 0xc7b5 };
    w.push(hdr(SUBCH_COPY, 1, 1, 0x000));
    w.push(cls);
    w.push(hdr(SUBCH_COPY, 1, 4, 0x400));
    w.push((src_va >> 32) as u32);
    w.push(src_va as u32);
    w.push((dst_va >> 32) as u32);
    w.push(dst_va as u32);
    w.push(hdr(SUBCH_COPY, 1, 4, 0x410));
    w.push(src_pitch);
    w.push(dst_pitch);
    w.push(width);
    w.push(height);
    w.push(hdr(SUBCH_COPY, 1, 1, 0x300));
    w.push(2 | 4 | (1 << 7) | (1 << 8) | (1 << 9));
    w.push(hdr(SUBCH_COPY, 1, 3, 0x240));
    w.push((va_sem >> 32) as u32);
    w.push(va_sem as u32);
    w.push(tag);
    w.push(hdr(SUBCH_COPY, 1, 1, 0x300));
    w.push(4 | 8);
    w.len() as u32
}

/// Encodes a batch of linear CE DMA copies + semaphore release (`GclHwCeCopyBatch`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_hw_emit_ce_batch(
    out: *mut u32,
    cap: usize,
    copy_class: u32,
    items: *const CeBatchItem,
    count: u32,
    start_idx: u32,
    max_words: u32,
    va_sem: u64,
    tag: u32,
    out_next_idx: *mut u32,
) -> u32 {
    if out.is_null() || cap == 0 || items.is_null() || out_next_idx.is_null() {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    let item_slice = unsafe { core::slice::from_raw_parts(items, count as usize) };
    let mut w = PushWriter::new(slice);
    let cls = if copy_class != 0 { copy_class } else { 0xc7b5 };
    w.push(hdr(SUBCH_COPY, 1, 1, 0x000));
    w.push(cls);

    let limit = (max_words as usize).min(cap);
    let mut idx = start_idx;
    while idx < count && w.len().saturating_add(16) < limit {
        if let Some(it) = item_slice.get(idx as usize) {
            if it.src_va != 0 && it.dst_va != 0 && it.len != 0 {
                w.push(hdr(SUBCH_COPY, 1, 4, 0x400));
                w.push((it.src_va >> 32) as u32);
                w.push(it.src_va as u32);
                w.push((it.dst_va >> 32) as u32);
                w.push(it.dst_va as u32);
                w.push(hdr(SUBCH_COPY, 1, 1, 0x418));
                w.push(it.len);
                w.push(hdr(SUBCH_COPY, 1, 1, 0x300));
                w.push(2 | 4 | (1 << 7) | (1 << 8));
            }
        }
        idx = idx.saturating_add(1);
    }

    w.push(hdr(SUBCH_COPY, 1, 3, 0x240));
    w.push((va_sem >> 32) as u32);
    w.push(va_sem as u32);
    w.push(tag);
    w.push(hdr(SUBCH_COPY, 1, 1, 0x300));
    w.push(4 | 8);
    unsafe {
        *out_next_idx = idx;
    }
    w.len() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_state_minimal_and_full() {
        let mut buf = [0u32; 32];
        let n = unsafe { gcl_hw_emit_channel_state(buf.as_mut_ptr(), 32, 0, 0, 0, 0, 0, 0) };
        assert_eq!(n, 8);
        assert_eq!(buf[0], hdr(1, 1, 1, 0x000));
        assert_eq!(buf[1], 0xc7c0);

        let n2 = unsafe {
            gcl_hw_emit_channel_state(
                buf.as_mut_ptr(),
                32,
                0xc9c0,
                0x80_5000_0000,
                0x1_0000,
                1,
                0x80_4100_8000,
                0x80_4100_0000,
            )
        };
        assert_eq!(n2, 27);
        assert_eq!(buf[1], 0xc9c0);
        assert_eq!(buf[8], hdr(1, 1, 2, 0x790));
        assert_eq!(buf[15], hdr(1, 1, 3, 0x155c));
        assert_eq!(buf[25], hdr(1, 1, 1, 0x1424));
    }

    #[test]
    fn channel_state_throttled_max_sm_count_and_restore() {
        let mut buf = [0u32; 32];
        // Throttled 1-SM aliased high-LMEM mode
        let n = unsafe {
            gcl_hw_emit_channel_state_ex(
                buf.as_mut_ptr(),
                32,
                0xc7c0,
                0x0400_0000_0000,
                0x0c_0000_0000,
                1,
                0,
                0,
                0,
            )
        };
        assert_eq!(n, 15);
        assert_eq!(buf[8], hdr(1, 1, 2, 0x790));
        assert_eq!(buf[9], 0x400); // 4 TiB >> 32
        assert_eq!(buf[10], 0);
        assert_eq!(buf[11], hdr(1, 1, 3, 0x2e4));
        assert_eq!(buf[12], 0x0c); // 48 GiB >> 32
        assert_eq!(buf[13], 0);
        assert_eq!(buf[14], 1); // MAX_SM_COUNT = 1

        // Explicit restore of MAX_SM_COUNT = 0xff when lmem_va == 0
        let nr = unsafe {
            gcl_hw_emit_channel_state_ex(buf.as_mut_ptr(), 32, 0xc7c0, 0, 0, 0xff, 0, 0, 0)
        };
        assert_eq!(nr, 10);
        assert_eq!(buf[8], hdr(1, 1, 1, 0x2ec));
        assert_eq!(buf[9], 0xff);
    }

    #[test]
    fn compute_push_with_ce2_acq_and_state() {
        let mut buf = [0u32; 64];
        let n = unsafe {
            gcl_hw_emit_compute_push(
                buf.as_mut_ptr(),
                64,
                1,
                0x80_4040_c380,
                77,
                1,
                0,
                0,
                0,
                0,
                0,
                0,
                0x80_6000_0100,
            )
        };
        assert_eq!(n, 6 + 8 + 4);
        assert_eq!(buf[0], hdr(0, 1, 5, 0x5c));
        assert_eq!(buf[3], 77);
        assert_eq!(buf[5], 0x0000_1003);
        assert_eq!(buf[14], hdr(1, 1, 1, 0x2b4));
        assert_eq!(buf[15], (0x80_6000_0100u64 >> 8) as u32);
        assert_eq!(buf[16], hdr(1, 1, 1, 0x2c0));
        assert_eq!(buf[17], 3);
    }

    #[test]
    fn ce_linear_splits_64m_and_emits_wfi() {
        let mut buf = [0u32; 64];
        let mut done = 0u64;
        let total = (128u64 << 20) + 4096;
        let n = unsafe {
            gcl_hw_emit_ce_linear(
                buf.as_mut_ptr(),
                64,
                0,
                0x1000,
                0x2000,
                total,
                0,
                64,
                0x80_4040_c000,
                9,
                1,
                &mut done,
            )
        };
        assert_eq!(done, total);
        // 2 (class) + 3 * 9 (chunks) + 6 (sem release) + 2 (gr wfi) = 37
        assert_eq!(n, 37);
        assert_eq!(buf[0], hdr(4, 1, 1, 0x000));
        assert_eq!(buf[1], 0xc7b5);
        assert_eq!(buf[8], 64u32 << 20);
        assert_eq!(buf[35], hdr(0, 1, 1, 0x78));
        assert_eq!(buf[36], 1);
    }

    #[test]
    fn ce_copy2d_exact_words_and_short_buf() {
        let mut short = [0u32; 10];
        assert_eq!(
            unsafe { gcl_hw_emit_ce_copy2d(short.as_mut_ptr(), 10, 0, 1, 2, 16, 16, 16, 4, 3, 5) },
            0
        );
        let mut buf = [0u32; 32];
        let n = unsafe {
            gcl_hw_emit_ce_copy2d(
                buf.as_mut_ptr(),
                32,
                0xc7b5,
                0x10_0000_0000,
                0x20_0000_0000,
                1024,
                2048,
                512,
                64,
                0x80_4040_c000,
                42,
            )
        };
        assert_eq!(n, 20);
        assert_eq!(buf[12], hdr(4, 1, 1, 0x300));
        assert_eq!(buf[13], 2 | 4 | (1 << 7) | (1 << 8) | (1 << 9));
        assert_eq!(buf[17], 42);
    }

    #[test]
    fn ce_batch_skips_empty_and_respects_cap() {
        let items = [
            CeBatchItem { src_va: 0x100, dst_va: 0x200, len: 64, pad: 0 },
            CeBatchItem { src_va: 0, dst_va: 0x300, len: 64, pad: 0 },
            CeBatchItem { src_va: 0x400, dst_va: 0x500, len: 128, pad: 0 },
        ];
        let mut buf = [0u32; 64];
        let mut next = 0u32;
        let n = unsafe {
            gcl_hw_emit_ce_batch(
                buf.as_mut_ptr(),
                64,
                0xc7b5,
                items.as_ptr(),
                3,
                0,
                64,
                0x80_4040_c000,
                11,
                &mut next,
            )
        };
        assert_eq!(next, 3);
        assert_eq!(n, 2 + 2 * 9 + 6);
        assert_eq!(buf[17], 128);
        assert_eq!(buf[23], 11);
    }
}
