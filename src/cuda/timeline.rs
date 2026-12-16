//! Two nonblocking streams and a bounded ring of upload/copy slots.
//! CUDA events express scheduling dependencies. V2 stream memory operations
//! additionally publish and wait for the exact 32-bit sequence in device RAM.
use super::{Api, H, Result, null_mut};

const SLOTS: usize = 4;
const BATCHES: usize = 4;
const WORDS: usize = 4096; // Final word in each slot is the publication fence.
const STRIDE: usize = WORDS * size_of::<u32>();
const BYTES: usize = SLOTS * STRIDE;
const NON_BLOCKING: u32 = 1;
const DISABLE_TIMING: u32 = 2;
const WAIT_EQ: u32 = 1;
const WRITE_DEFAULT: u32 = 0; // Includes the ordering barrier.

type ValueOp = unsafe extern "system" fn(H, u64, u32, u32) -> i32;
type WaitEvent = unsafe extern "system" fn(H, H, u32) -> i32;
type Copy = unsafe extern "system" fn(u64, u64, usize, H) -> i32;

// SAFETY: used only with the corresponding CUDA ABI typedefs below. Ring
// borrows the Api whose loaded library owns all the function pointers.
macro_rules! symbol {
    ($a:expr, $name:ident, $ty:ty) => {
        unsafe {
            *$a._lib
                .get::<$ty>(concat!(stringify!($name), "\0").as_bytes())
                .map_err(|e| format!("{}: {e}", stringify!($name)))?
        }
    };
}

fn sequence(memory_ops: bool, position: usize) -> u32 {
    // Disjoint tags between modes. Cross MAX -> 0 after reusing all slots.
    let first = if memory_ops {
        u32::MAX - SLOTS as u32
    } else {
        0x1_0000
    };
    first.wrapping_add(position as u32)
}

fn payload(seq: u32, i: usize) -> u32 {
    seq.wrapping_mul(0x9e37_79b9) ^ (i as u32).wrapping_mul(0x85eb_ca6b)
}

fn verify_slot(seq: u32, slot: &[u32]) -> Result<()> {
    if slot.len() != WORDS {
        return Err("incomplete timeline slot".into());
    }
    if slot[WORDS - 1] != seq {
        return Err(format!("fence {} instead of {seq}", slot[WORDS - 1]));
    }
    for (i, &value) in slot[..WORDS - 1].iter().enumerate() {
        let expected = payload(seq, i);
        if value != expected {
            return Err(format!(
                "ticket {seq}, word {i}: got {value:08x}, expected {expected:08x}"
            ));
        }
    }
    Ok(())
}

struct Ring<'a> {
    api: &'a Api,
    copy: Copy,
    wait_event: WaitEvent,
    ctx: H,
    writer: H,
    reader: H,
    ready: [H; SLOTS],
    device: u64,
    host: H,
}

impl Ring<'_> {
    fn init(&mut self, dev: i32) -> Result<()> {
        let a = self.api;
        call!(a, cuCtxCreate_v2(&mut self.ctx, 0, dev))?;
        call!(a, cuStreamCreate(&mut self.writer, NON_BLOCKING))?;
        call!(a, cuStreamCreate(&mut self.reader, NON_BLOCKING))?;
        for event in &mut self.ready {
            call!(a, cuEventCreate(event, DISABLE_TIMING))?;
        }
        // Independent upload and readback rings, both page-locked on CPU.
        call!(a, cuMemHostAlloc(&mut self.host, BYTES * 2, 0))?;
        call!(a, cuMemAlloc_v2(&mut self.device, BYTES * 2))?;
        Ok(())
    }

    fn memops(&self) -> Result<(ValueOp, ValueOp)> {
        // cuda.h: attribute 92 describes deprecated V1 only. Attribute 122
        // describes 64-bit operations. Neither gates the 32-bit V2 API.
        let a = self.api;
        let write = symbol!(a, cuStreamWriteValue32_v2, ValueOp);
        let wait = symbol!(a, cuStreamWaitValue32_v2, ValueOp);
        let probe = 0xdace_1234u32;
        let fence = self.device + (STRIDE - 4) as u64;
        // Verify actual capability on this device/driver before enqueueing
        // any GPU wait, including on WDDM. Baseline streams are already idle.
        a.check("cuStreamWriteValue32_v2 preflight", unsafe {
            write(self.writer, fence, probe, WRITE_DEFAULT)
        })?;
        call!(a, cuMemcpyDtoHAsync_v2(self.host, fence, 4, self.writer))?;
        call!(a, cuStreamSynchronize(self.writer))?;
        // SAFETY: private pinned word, synchronized immediately above.
        if unsafe { self.host.cast::<u32>().read() } != probe {
            return Err("32-bit stream write preflight mismatch, wait suppressed".into());
        }
        a.check("cuStreamWaitValue32_v2 preflight", unsafe {
            wait(self.reader, fence, probe, WAIT_EQ)
        })?;
        call!(a, cuStreamSynchronize(self.reader))?;
        Ok((write, wait))
    }

    fn run(&self, ops: Option<(ValueOp, ValueOp)>) -> Result<usize> {
        let a = self.api;
        let mut previous = None;
        let mut rollovers = 0;
        for batch in 0..BATCHES {
            for slot in 0..SLOTS {
                let seq = sequence(ops.is_some(), batch * SLOTS + slot);
                let offset = slot * STRIDE;
                let src = self.device + offset as u64;
                let dst = src + BYTES as u64;
                let fence = src + (STRIDE - 4) as u64;
                // SAFETY: disjoint pinned ranges. We only recycle a slot
                // after both streams have completed the entire previous batch.
                let (input, output) = unsafe {
                    let input = self.host.cast::<u8>().add(offset);
                    let output = input.add(BYTES);
                    input.write_bytes(0, STRIDE);
                    let words = std::slice::from_raw_parts_mut(input.cast::<u32>(), WORDS);
                    for (i, word) in words[..WORDS - 1].iter_mut().enumerate() {
                        *word = payload(seq, i);
                    }
                    // An unmodified upload cannot pass the wait, even at zero.
                    words[WORDS - 1] = if ops.is_some() { !seq } else { seq };
                    output.write_bytes(0, STRIDE);
                    (input.cast(), output.cast())
                };
                call!(a, cuMemcpyHtoDAsync_v2(src, input, STRIDE, self.writer))?;
                if let Some((write, _)) = ops {
                    a.check("cuStreamWriteValue32_v2", unsafe {
                        write(self.writer, fence, seq, WRITE_DEFAULT)
                    })?;
                }
                // The producer never waits for the reader. Expose this edge
                // to CUDA's scheduler even when waiting for a memory value.
                call!(a, cuEventRecord(self.ready[slot], self.writer))?;
                a.check("cuStreamWaitEvent", unsafe {
                    (self.wait_event)(self.reader, self.ready[slot], 0)
                })?;
                if let Some((_, wait)) = ops {
                    a.check("cuStreamWaitValue32_v2", unsafe {
                        wait(self.reader, fence, seq, WAIT_EQ)
                    })?;
                }
                a.check("cuMemcpyDtoDAsync_v2", unsafe {
                    (self.copy)(dst, src, STRIDE, self.reader)
                })?;
                call!(a, cuMemcpyDtoHAsync_v2(output, dst, STRIDE, self.reader))?;
            }
            call!(a, cuStreamSynchronize(self.writer))?;
            call!(a, cuStreamSynchronize(self.reader))?;
            // SAFETY: the entire readback half is initialized and idle.
            let out = unsafe {
                std::slice::from_raw_parts(
                    self.host.cast::<u32>().add(SLOTS * WORDS),
                    SLOTS * WORDS,
                )
            };
            for (slot, words) in out.as_chunks::<WORDS>().0.iter().enumerate() {
                verify_slot(sequence(ops.is_some(), batch * SLOTS + slot), words)?;
                let actual = words[WORDS - 1];
                if previous == Some(u32::MAX) && actual == 0 {
                    rollovers += 1;
                }
                previous = Some(actual);
            }
        }
        Ok(rollovers)
    }

    fn close(&mut self) -> Result<()> {
        if self.ctx.is_null() {
            return Ok(());
        }
        let a = self.api;
        let mut result = Ok(());
        for stream in [self.writer, self.reader] {
            if !stream.is_null() {
                result = result.and(call!(a, cuStreamSynchronize(stream)));
            }
        }
        if !self.host.is_null() {
            result = result.and(call!(a, cuMemFreeHost(self.host)));
        }
        // The private current context owns the streams, events and VRAM.
        result = result.and(call!(a, cuCtxDestroy_v2(self.ctx)));
        self.ctx = null_mut();
        result
    }
}

impl Drop for Ring<'_> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Run a separate event-only baseline, then require true V2 stream memory
/// operations. Unsupported operations are errors, never silent fallbacks.
pub fn exercise(index: usize) -> Result<String> {
    if std::env::var_os("GCL_REQUIRE_PCI").is_none() {
        return Err("timeline requires GCL_REQUIRE_PCI=<domain:bus:device.function>".into());
    }
    let api = Api::load()?;
    let (dev, pci, name) = api.device(index)?;
    crate::identity::require_pci(Some(&pci))?;
    let adapter = api.verify(dev, &pci)?;
    let mut ring = Ring {
        api: &api,
        copy: symbol!(api, cuMemcpyDtoDAsync_v2, Copy),
        wait_event: symbol!(api, cuStreamWaitEvent, WaitEvent),
        ctx: null_mut(),
        writer: null_mut(),
        reader: null_mut(),
        ready: [null_mut(); SLOTS],
        device: 0,
        host: null_mut(),
    };
    ring.init(dev)?;
    ring.run(None).map_err(|e| format!("event baseline: {e}"))?;
    let ops = ring
        .memops()
        .map_err(|e| format!("event baseline passed, memops unavailable: {e}"))?;
    let rollovers = ring.run(Some(ops))?;
    ring.close()?;
    if rollovers != 1 {
        return Err(format!(
            "expected one verified timeline rollover, got {rollovers}"
        ));
    }
    let count = SLOTS * BATCHES;
    Ok(format!(
        "{name} {adapter} streams=2 slots={SLOTS} batches_per_mode={BATCHES} event_only={count} memops32_v2={count} rollovers={rollovers} d2d_copies={} verified_bytes={} cleanup=ok",
        count * 2,
        BYTES * BATCHES * 2
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_sequence_wraps_on_reused_slots_and_zero_is_data() {
        assert_eq!(sequence(true, SLOTS), u32::MAX);
        assert_eq!(sequence(true, SLOTS + 1), 0);
        assert_eq!(sequence(true, SLOTS + 2), 1);
        let mut data: Vec<_> = (0..WORDS).map(|i| payload(0, i)).collect();
        data[WORDS - 1] = !0;
        assert!(verify_slot(0, &data).is_err());
        data[WORDS - 1] = 0;
        verify_slot(0, &data).unwrap();
    }

    #[test]
    fn detect_stale_fence_reused_payload_and_tail_corruption() {
        let mut data: Vec<_> = (0..WORDS).map(|i| payload(1, i)).collect();
        data[WORDS - 1] = 1;
        verify_slot(1, &data).unwrap();
        let next = 1 + SLOTS as u32;
        assert!(verify_slot(next, &data).unwrap_err().contains("fence"));
        data[WORDS - 1] = next;
        assert!(verify_slot(next, &data).unwrap_err().contains("word 0"));
        data[WORDS - 1] = 1;
        data[WORDS - 2] ^= 1;
        assert!(verify_slot(1, &data).is_err());
        assert!(verify_slot(1, &data[..WORDS - 1]).is_err());
    }
}
