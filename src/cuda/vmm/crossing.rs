//! Replay the shadow channel's logical transfers on CUDA. These are API
//! copies, not raw GPFIFO submissions. The granule is chosen by the driver.
use super::{Layout, Result, plan::*, with_layout};
use std::ptr;

const WORDS: usize = LENGTH as usize / 4;
const PITCH: usize = STRIDE as usize / 4;
const FRAME: usize = PITCH * SLOTS;
const BYTES: usize = FRAME * 4;
const _: () = {
    assert!(FRAME * 4 <= 4096 && PITCH >= WORDS + 2);
    assert!(LENGTH.is_multiple_of(4) && STRIDE.is_multiple_of(4));
    assert!(SRC_BACK > 0 && SRC_BACK < LENGTH as u64 && SRC_BACK.is_multiple_of(4));
    assert!(DST_BACK > 0 && DST_BACK < LENGTH as u64 && DST_BACK.is_multiple_of(4));
};

fn frames(wave: usize) -> ([u32; FRAME], [u32; FRAME]) {
    let mut src = [0; FRAME];
    let mut expected = [GUARD; FRAME];
    for i in 0..BATCH {
        let (slot, seq) = transfer(wave, i);
        let base = slot as usize * PITCH;
        for w in 0..WORDS {
            let data = value(seq, w as u32);
            src[base + w] = data;
            // Destination readback starts one word before the payload.
            expected[base + 1 + w] = data;
        }
    }
    (src, expected)
}

/// Four distinct backing allocations at consecutive GPU virtual addresses.
/// Slot zero crosses A/B and C/D during the same copy.
pub fn crossing_check(index: usize) -> Result<String> {
    with_layout(index, Layout::Adjacent, |p| {
        p.check_current()?;
        for slot in 0..p.layout.ranges() {
            p.map_next(slot)?;
        }
        let v = &p.v;
        let a = v.api;
        let src = p.va + p.bytes as u64 - SRC_BACK;
        let dst = p.va + 3 * p.bytes as u64 - DST_BACK;
        let mut split = 0;
        for wave in 0..WAVES {
            let (upload, expected) = frames(wave);
            // SAFETY: one pinned granule >= BYTES. The preceding wave, if
            // any, has completed before we reuse this staging allocation.
            unsafe { ptr::copy_nonoverlapping(upload.as_ptr(), p.host.cast(), FRAME) };
            call!(a, cuMemcpyHtoDAsync_v2(src, p.host, BYTES, p.writer))?;
            call!(v, cuMemsetD32Async(dst - 4, GUARD, FRAME, p.writer))?;
            call!(a, cuEventRecord(p.ready[0], p.writer))?;
            call!(v, cuStreamWaitEvent(p.reader, p.ready[0], 0))?;
            for i in 0..BATCH {
                let (slot, _) = transfer(wave, i);
                let off = u64::from(slot) * u64::from(STRIDE);
                call!(
                    v,
                    cuMemcpyDtoDAsync_v2(dst + off, src + off, LENGTH as usize, p.reader)
                )?;
                split += usize::from(slot == 0);
            }
            // Both DMAs use the same pinned host allocation. The event
            // also orders the readback after the upload in the other stream.
            call!(a, cuMemcpyDtoHAsync_v2(p.host, dst - 4, BYTES, p.reader))?;
            call!(a, cuStreamSynchronize(p.reader))?;
            // SAFETY: all bytes were initialized by the completed readback.
            let got = unsafe { std::slice::from_raw_parts(p.host.cast::<u32>(), FRAME) };
            crate::validate(got, &expected).map_err(|e| format!("crossing wave {wave}: {e}"))?;
        }
        Ok(format!(
            "{} granule_bytes={} handles=4 streams=2 d2d_copies={} split_copies={split} payload_bytes={PAYLOAD_BYTES} verified_bytes={} cleanup=ok",
            p.adapter(),
            p.bytes,
            WAVES * BATCH,
            WAVES * BYTES
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_order_and_payload_survive_rollover() {
        let expected = [6, 7, 0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3, 4, 5, 6, 7];
        for (i, slot) in expected.into_iter().enumerate() {
            let (actual, seq) = transfer(i / 6, i % 6);
            assert_eq!(actual, slot);
            assert_eq!(seq, u64::from(u32::MAX) + i as u64);
        }
        let (src, dst) = frames(0);
        assert_eq!(src[7 * PITCH], 0xabba_cafe);
        assert_eq!(src[0], 0x0819_0155 ^ 0xabba_cafe);
        assert_eq!(dst[1], src[0]);
        assert_eq!(dst[WORDS], src[WORDS - 1]);
        assert_eq!(PAYLOAD_BYTES, 6912);
    }

    #[test]
    fn gaps_unused_slots_and_last_word_are_checked() {
        let (_, expected) = frames(0);
        for i in [0, 97, 4 * PITCH + 1, FRAME - 1] {
            assert_eq!(expected[i], GUARD);
            let mut damaged = expected;
            damaged[i] ^= 1;
            assert!(crate::validate(&damaged, &expected).is_err());
        }
    }
}
