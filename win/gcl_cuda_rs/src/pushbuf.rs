//! Pure `no_std` NVIDIA GPFIFO / pushbuffer encoders matching `gcl_nvcuda.c` bit-for-bit.

pub const SUBCH_HOST: u32 = 0;
pub const SUBCH_COMPUTE: u32 = 1;

pub const METHOD_SEM_EXECUTE: u32 = 0x5c;
pub const METHOD_PCAS_ADDR: u32 = 0x2b4;
pub const METHOD_PCAS2_CTRL: u32 = 0x2c0;
pub const METHOD_WAIT_FOR_IDLE: u32 = 0x110;

pub const SEM_RELEASE_WFI: u32 = 0x0010_0001;
pub const SEM_RELEASE_NOWFI: u32 = 0x0000_0001;
pub const SEM_ACQ_CIRC_GEQ: u32 = 0x0000_0003;
pub const SEM_ACQ_CIRC_GEQ_SWITCH: u32 = 0x0000_1003;
pub const PCAS2_LAUNCH_MODE: u32 = 3;

pub const SEM_EXECUTE_WORDS: usize = 6;
pub const PCAS2_LAUNCH_WORDS: usize = 10;

/// Encodes a pushbuffer method header: `(inc << 29) | (count << 16) | (subch << 13) | (byte_off >> 2)`.
#[inline]
pub const fn method_hdr(subch: u32, inc: u32, count: u32, byte_off: u32) -> u32 {
    ((inc & 0x7) << 29)
        | ((count & 0x1FFF) << 16)
        | ((subch & 0x7) << 13)
        | ((byte_off >> 2) & 0x1FFF)
}

/// Encodes a GPFIFO ring entry: `va | (words << 42)`.
#[inline]
pub const fn gpfifo_entry(va: u64, words: u32) -> u64 {
    (va & ((1u64 << 42) - 1)) | ((words as u64) << 42)
}

/// Emits a 2-word on-chip Compute `WAIT_FOR_IDLE` (`0x110`) command into `out`.
/// Avoids a 5-8us PCIe SysMem semaphore round-trip when serializing work on the same GR0 channel.
pub fn emit_wfi(out: &mut [u32]) -> Option<usize> {
    if out.len() < 2 {
        return None;
    }
    out[0] = method_hdr(SUBCH_COMPUTE, 1, 1, METHOD_WAIT_FOR_IDLE);
    out[1] = 0;
    Some(2)
}

/// Emits a 6-word Host `SEM_EXECUTE` command (`0x5c`) into `out`.
pub fn emit_sem_execute(out: &mut [u32], va: u64, payload: u32, flags: u32) -> Option<usize> {
    if out.len() < SEM_EXECUTE_WORDS {
        return None;
    }
    out[0] = method_hdr(SUBCH_HOST, 1, 5, METHOD_SEM_EXECUTE);
    out[1] = va as u32;
    out[2] = ((va >> 32) as u32) & 0xFF;
    out[3] = payload;
    out[4] = 0;
    out[5] = flags;
    Some(SEM_EXECUTE_WORDS)
}

/// Emits a batch of 32-bit semaphore writes followed by a final WFI fence release.
///
/// Matches `gcl_nvcuda.c` lines 632–647: element `0` always uses `0x00100001` (`SEM_RELEASE_WFI`),
/// subsequent elements use `flags`, and the trailing fence release uses `0x00100001`.
pub fn emit_w32_batch(
    out: &mut [u32],
    vas: &[u64],
    vals: &[u32],
    flags: u32,
    fence_va: u64,
    fence_tag: u32,
) -> Option<usize> {
    if vas.len() != vals.len() {
        return None;
    }
    let total_words = vas.len().checked_add(1)?.checked_mul(SEM_EXECUTE_WORDS)?;
    if out.len() < total_words {
        return None;
    }

    let mut nw = 0usize;
    for (i, (&va, &val)) in vas.iter().zip(vals.iter()).enumerate() {
        let f = if i == 0 { SEM_RELEASE_WFI } else { flags };
        nw += emit_sem_execute(&mut out[nw..], va, val, f)?;
    }
    nw += emit_sem_execute(&mut out[nw..], fence_va, fence_tag, SEM_RELEASE_WFI)?;
    Some(nw)
}

/// Emits a 10-word `PCAS_ADDR` (`0x2b4`) + `PCAS2_CTRL` (`0x2c0`, mode `3`) + trailing `SEM_EXECUTE`.
///
/// Matches `gcl_nvcuda.c` lines 8021–8030.
pub fn emit_pcas2_launch(
    out: &mut [u32],
    qmd_va: u64,
    sem_va: u64,
    tag: u32,
    flags: u32,
) -> Option<usize> {
    if out.len() < PCAS2_LAUNCH_WORDS {
        return None;
    }
    out[0] = method_hdr(SUBCH_COMPUTE, 1, 1, METHOD_PCAS_ADDR);
    out[1] = (qmd_va >> 8) as u32;
    out[2] = method_hdr(SUBCH_COMPUTE, 1, 1, METHOD_PCAS2_CTRL);
    out[3] = PCAS2_LAUNCH_MODE;
    out[4..10].copy_from_slice(&[
        method_hdr(SUBCH_HOST, 1, 5, METHOD_SEM_EXECUTE),
        sem_va as u32,
        ((sem_va >> 32) as u32) & 0xFF,
        tag,
        0,
        flags,
    ]);
    Some(PCAS2_LAUNCH_WORDS)
}

/// Emits a complete UM GPFIFO batch pushbuffer (`gcl_nvcuda.c:852-913`).
#[allow(clippy::too_many_arguments)]
pub fn emit_um_batch_pushbuf(
    out: &mut [u32],
    need_prev_wait: bool,
    va_sem: u64,
    prev_tag: u32,
    need_ce2_wait: bool,
    va_ce2_sem: u64,
    ce2_pend: u32,
    need_state: bool,
    compute_class: u32,
    lmem_va: u64,
    lmem_tpc: u64,
    has_tex: bool,
    va_tsc: u64,
    va_tic: u64,
    va_qmd_head: u64,
) -> Option<usize> {
    let mut nw = 0usize;
    let push_w = |buf: &mut [u32], nw: &mut usize, w: u32| -> Option<()> {
        *buf.get_mut(*nw)? = w;
        *nw += 1;
        Some(())
    };
    let _ = (va_sem, prev_tag);
    if need_ce2_wait {
        nw += emit_sem_execute(
            out.get_mut(nw..)?,
            va_ce2_sem,
            ce2_pend,
            SEM_ACQ_CIRC_GEQ_SWITCH,
        )?;
    }
    if need_state {
        let cls = if compute_class != 0 {
            compute_class
        } else {
            0xC7C0
        };
        push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 1, 0x000))?;
        push_w(out, &mut nw, cls)?;
        push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 2, 0x2A0))?;
        push_w(out, &mut nw, 0)?;
        push_w(out, &mut nw, 0xFE00_0000)?;
        push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 2, 0x7B0))?;
        push_w(out, &mut nw, 0)?;
        push_w(out, &mut nw, 0xFF00_0000)?;
        if lmem_va != 0 {
            push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 2, 0x790))?;
            push_w(out, &mut nw, ((lmem_va >> 32) as u32) & 0x1_FFFF)?;
            push_w(out, &mut nw, lmem_va as u32)?;
            push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 3, 0x2E4))?;
            push_w(out, &mut nw, ((lmem_tpc >> 32) as u32) & 0xFF)?;
            push_w(out, &mut nw, lmem_tpc as u32)?;
            push_w(out, &mut nw, 0xFF)?;
        }
        if has_tex {
            push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 3, 0x155C))?;
            push_w(out, &mut nw, (va_tsc >> 32) as u32)?;
            push_w(out, &mut nw, va_tsc as u32)?;
            push_w(out, &mut nw, 255)?;
            push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 3, 0x1574))?;
            push_w(out, &mut nw, (va_tic >> 32) as u32)?;
            push_w(out, &mut nw, va_tic as u32)?;
            push_w(out, &mut nw, 1023)?;
            push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 1, 0x0244))?;
            push_w(out, &mut nw, 0)?;
            push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 1, 0x1424))?;
            push_w(out, &mut nw, 0)?;
        }
    }
    if need_prev_wait {
        // On-chip Compute WAIT_FOR_IDLE (0x110): avoids 5-8us PCIe SysMem semaphore round-trip!
        push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 1, METHOD_WAIT_FOR_IDLE))?;
        push_w(out, &mut nw, 0)?;
    }
    push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 1, METHOD_PCAS_ADDR))?;
    push_w(out, &mut nw, (va_qmd_head >> 8) as u32)?;
    push_w(out, &mut nw, method_hdr(SUBCH_COMPUTE, 1, 1, METHOD_PCAS2_CTRL))?;
    push_w(out, &mut nw, PCAS2_LAUNCH_MODE)?;
    Some(nw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_hdr_matches_c_literals() {
        assert_eq!(
            method_hdr(0, 1, 5, 0x5c),
            (1u32 << 29) | (5u32 << 16) | (0u32 << 13) | (0x5c >> 2)
        );
        assert_eq!(
            method_hdr(1, 1, 1, 0x2b4),
            (1u32 << 29) | (1u32 << 16) | (1u32 << 13) | (0x2b4 >> 2)
        );
        assert_eq!(
            method_hdr(1, 1, 1, 0x2c0),
            (1u32 << 29) | (1u32 << 16) | (1u32 << 13) | (0x2c0 >> 2)
        );
    }

    #[test]
    fn gpfifo_entry_encoding() {
        let va_push = 0x80_4040_0000u64 + (208u64 + 5u64) * 4096u64;
        assert_eq!(gpfifo_entry(va_push, 18), va_push | (18u64 << 42));
        assert_eq!(
            gpfifo_entry(0xFFFF_FFFF_FFFF_FFFF, 6),
            ((1u64 << 42) - 1) | (6u64 << 42)
        );
    }

    #[test]
    fn sem_execute_encoding_and_short_buf() {
        let mut short = [0u32; 5];
        assert_eq!(
            emit_sem_execute(&mut short, 0x80_4040_C000, 7, SEM_RELEASE_WFI),
            None
        );

        let mut buf = [0u32; 6];
        let va = 0x00FF_1234_5678_9ABCu64;
        assert_eq!(
            emit_sem_execute(&mut buf, va, 0xDEAD_BEEF, SEM_ACQ_CIRC_GEQ_SWITCH),
            Some(6)
        );
        assert_eq!(
            buf,
            [
                (1u32 << 29) | (5u32 << 16) | (0u32 << 13) | (0x5c >> 2),
                0x5678_9ABC,
                0x0000_0034,
                0xDEAD_BEEF,
                0,
                0x0000_1003,
            ]
        );
    }

    #[test]
    fn w32_batch_matches_c_semantics() {
        let vas = [0x80_4100_0000u64, 0x80_4100_0004u64];
        let vals = [0x1111_2222u32, 0x3333_4444u32];
        let fence_va = 0x80_4040_C000u64;
        let mut out = [0u32; 18];

        assert_eq!(
            emit_w32_batch(&mut out[..17], &vas, &vals, SEM_RELEASE_NOWFI, fence_va, 42),
            None
        );
        assert_eq!(
            emit_w32_batch(&mut out, &vas, &vals[..1], SEM_RELEASE_NOWFI, fence_va, 42),
            None
        );

        let nw = emit_w32_batch(&mut out, &vas, &vals, SEM_RELEASE_NOWFI, fence_va, 42).unwrap();
        assert_eq!(nw, 18);
        assert_eq!(out[3], 0x1111_2222);
        assert_eq!(out[5], 0x0010_0001);
        assert_eq!(out[9], 0x3333_4444);
        assert_eq!(out[11], 0x0000_0001);
        assert_eq!(out[13], 0x4040_C000);
        assert_eq!(out[14], 0x80);
        assert_eq!(out[15], 42);
        assert_eq!(out[17], 0x0010_0001);

        let mut fence_only = [0u32; 6];
        assert_eq!(
            emit_w32_batch(&mut fence_only, &[], &[], 0x1, fence_va, 9),
            Some(6)
        );
        assert_eq!(fence_only[3], 9);
        assert_eq!(fence_only[5], 0x0010_0001);
    }

    #[test]
    fn pcas2_launch_matches_c_semantics() {
        let mut short = [0u32; 9];
        assert_eq!(
            emit_pcas2_launch(&mut short, 0x80_5000_1000, 0x80_4040_C000, 5, SEM_RELEASE_WFI),
            None
        );

        let mut out = [0u32; 10];
        let qmd_va = 0x80_5000_1200u64;
        let sem_va = 0x80_4040_C000u64;
        let nw = emit_pcas2_launch(&mut out, qmd_va, sem_va, 55, SEM_RELEASE_WFI).unwrap();
        assert_eq!(nw, 10);
        assert_eq!(
            out,
            [
                (1u32 << 29) | (1u32 << 16) | (1u32 << 13) | (0x2b4 >> 2),
                (qmd_va >> 8) as u32,
                (1u32 << 29) | (1u32 << 16) | (1u32 << 13) | (0x2c0 >> 2),
                3,
                (1u32 << 29) | (5u32 << 16) | (0u32 << 13) | (0x5c >> 2),
                sem_va as u32,
                0x80,
                55,
                0,
                0x0010_0001,
            ]
        );
    }

    #[test]
    fn um_batch_pushbuf_full_and_minimal() {
        let mut out = [0u32; 64];
        let nw = emit_um_batch_pushbuf(
            &mut out,
            true,
            0x80_4040_C000,
            10,
            true,
            0x80_4040_C380,
            20,
            true,
            0xC7C0,
            0x80_9000_0000,
            0x20000,
            true,
            0xBF80_4480_00,
            0xBF80_4400_00,
            0x80_4049_0000,
        )
        .unwrap();
        // 6 + 6 + (8 + 7 + 12) + 4 = 43 words
        assert_eq!(nw, 39);
        assert_eq!(out[5], SEM_ACQ_CIRC_GEQ_SWITCH);
        assert_eq!(out[7], 0xC7C0);
        assert_eq!(out[nw - 6], method_hdr(SUBCH_COMPUTE, 1, 1, METHOD_WAIT_FOR_IDLE));
        assert_eq!(out[nw - 1], PCAS2_LAUNCH_MODE);

        let nw_min = emit_um_batch_pushbuf(
            &mut out, false, 0, 0, false, 0, 0, false, 0, 0, 0, false, 0, 0, 0x80_4049_0000,
        )
        .unwrap();
        assert_eq!(nw_min, 4);
    }
}
