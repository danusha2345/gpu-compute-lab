// SPDX-License-Identifier: GPL-2.0-only
//! Pre-boot R535 requests are asynchronous. No other producer or firmware
//! can own the queue until both messages and the platform snapshot agree.
use super::{
    BAD, CMD, MSG, PAGE, READ, Result, SIZE, Session, Transport, WRITE, libos, packet, registry,
    system,
};
use registry::{Entry, Value};

#[path = "gsp_host.rs"]
mod host;
#[cfg(test)]
pub(super) use host::gcl_gsp_host_prefix;

pub(super) const SYSTEM: u32 = 72;
pub(super) const REGISTRY: u32 = 73;
pub(super) const OPTIONS: [Entry<'static>; 2] = [
    Entry {
        key: "RMSecBusResetEnable",
        value: Value::Dword(1),
    },
    Entry {
        key: "RMForcePcieConfigSave",
        value: Value::Dword(1),
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Platform {
    pub system: system::System,
    pub fb: u64,
    pub first_reserved: u64,
}

impl Platform {
    fn check_limits(self) -> Result<()> {
        if self.first_reserved == 0
            || self.first_reserved >= self.fb
            || !(self.fb | self.first_reserved).is_multiple_of(PAGE as u64)
        {
            return Err(-22);
        }
        Ok(())
    }
}

// Shared encoder only. Nothing here advances the queue or sends a reply.
fn encode_pair(
    scratch: &mut [u8],
    params: system::System,
) -> Result<(&mut [u8; PAGE], &mut [u8; PAGE])> {
    let (first, rest) = scratch.split_first_chunk_mut::<PAGE>().ok_or(SIZE)?;
    let (second, data) = rest.split_first_chunk_mut::<PAGE>().ok_or(SIZE)?;
    let sys = data.get_mut(..system::BYTES).ok_or(SIZE)?;
    if !system::encode(sys, params) {
        return Err(-22);
    }
    if packet::encode(first, SYSTEM, 0, sys) != Some(PAGE) {
        return Err(SIZE);
    }
    let n = registry::encode(data, &OPTIONS).ok_or(SIZE)?;
    if packet::encode(second, REGISTRY, 1, data.get(..n).ok_or(SIZE)?) != Some(PAGE) {
        return Err(SIZE);
    }
    Ok((first, second))
}

fn check_pair(first: &[u8; PAGE], second: &[u8; PAGE], params: system::System) -> Result<()> {
    let a = packet::decode(first).ok_or(BAD)?;
    let b = packet::decode(second).ok_or(BAD)?;
    if (a.function, a.sequence, a.result) != (SYSTEM, 0, packet::REQUEST_RESULT)
        || (b.function, b.sequence, b.result) != (REGISTRY, 1, packet::REQUEST_RESULT)
        || system::decode(a.payload) != Some(params)
        || !registry::matches(b.payload, &OPTIONS)
    {
        return Err(BAD);
    }
    Ok(())
}

// Shared by the CPU-only verifier and the final handoff. Recheck all LibOS
// arguments, logs, page entries, queue cursors, unused slots and RPC padding.
fn check_image(
    image: &[u8],
    dma: u64,
    mask: u64,
    head: u32,
    sys: system::System,
    encoded: &[u8],
) -> Result<()> {
    let (a, b) = libos::prefix_slots(image, dma, mask, head).ok_or(BAD)?;
    check_pair(a, b, sys)?;
    if image.get(REQUESTS).ok_or(BAD)? != encoded.get(..2 * PAGE).ok_or(BAD)? {
        return Err(BAD);
    }
    Ok(())
}

/// Private allocation and original platform retained by the stage owner.
/// Only valid while the host holds the allocation and DMA is stopped.
#[cfg(any(test, gcl_hardware))]
pub(crate) struct PreparedPrefix<'a> {
    pub image: &'a [u8],
    pub dma: u64,
    pub mask: u64,
    pub platform: Platform,
}

#[cfg(any(test, gcl_hardware))]
impl PreparedPrefix<'_> {
    pub(super) fn verify(&self, owner: usize, scratch: &mut [u8]) -> Result<()> {
        if self.image.as_ptr().addr() != owner {
            return Err(-116);
        }
        check_mapping(owner, self.mask)?;
        self.platform.check_limits()?;
        let sys = self.platform.system;
        encode_pair(scratch, sys)?;
        check_image(self.image, self.dma, self.mask, 2, sys, scratch)
    }
}

fn check_mapping(addr: usize, mask: u64) -> Result<()> {
    if !addr.is_multiple_of(4) || !mask.wrapping_add(1).is_power_of_two() || mask >= (1 << 47) {
        return Err(-22);
    }
    Ok(())
}

impl Session {
    // Both paths start with a fresh local session. Only the staged producer
    // cursor can differ between a new and a prepared image.
    pub(super) fn check_cold(&self, io: &impl Transport, head: u32) -> Result<()> {
        self.check_owner(io)?;
        if self.platform.is_some()
            || self.ready
            || self.pending.is_some()
            || self.info.is_some()
            || self.host.head != 0
            || self.host.tail != 0
            || self.host.seen_head != 0
            || self.host.seen_tail != 0
            || self.host.tx_seq != 0
            || self.host.rx_seq != 0
            || io.load(CMD + WRITE) != head
            || io.load(CMD + READ) != 0
            || io.load(MSG + WRITE) != 0
            || io.load(MSG + READ) != 0
            || !super::startup::geometry(io, CMD)
        {
            return Err(BAD);
        }
        Ok(())
    }

    pub(super) fn adopt_prefix(&mut self, platform: Platform) {
        self.platform = Some(platform);
        self.host.head = 2;
        self.host.tx_seq = 2;
    }

    pub(super) fn preload<T: Transport>(
        &mut self,
        io: &mut T,
        scratch: &mut [u8],
        snapshot: impl Fn(&T) -> Result<Platform>,
    ) -> Result<()> {
        self.host.check(io)?;
        self.check_cold(io, 0)?;
        let platform = snapshot(io)?;
        platform.check_limits()?;
        let (first, second) = encode_pair(scratch, platform.system)?;
        io.page(CMD + PAGE, first, true)?;
        io.page(CMD + 2 * PAGE, second, true)?;
        if snapshot(io)? != platform {
            return Err(-116);
        }
        self.check_cold(io, 0)?;
        self.adopt_prefix(platform);
        // A single release store makes the complete prefix visible.
        io.publish(CMD + WRITE, 2);
        Ok(())
    }
}

// CPU-only draft without ACPI. This interface deliberately has no Loader,
// publish callback, firmware event, or start operation.
const SCRATCH: usize = 3 * PAGE;
const REQUESTS: core::ops::Range<usize> = CMD + PAGE..CMD + 3 * PAGE;
type Params = [u64; 5];

fn separate(a: usize, n: usize, b: usize, m: usize) -> bool {
    match (a.checked_add(n), b.checked_add(m)) {
        (Some(end_a), Some(end_b)) => end_a <= b || end_b <= a,
        _ => false,
    }
}

struct Draft {
    mem: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    params: *const u64,
    scratch: *mut u8,
    scratch_len: usize,
}

impl Draft {
    // SAFETY: See the two exported functions below. The check path never
    // creates a mutable reference to the image, even for the command slots.
    unsafe fn process(self, prepare: bool) -> Result<()> {
        unsafe { self.process_with(prepare, None) }
    }

    unsafe fn process_with(self, prepare: bool, limits: Option<(u64, u64)>) -> Result<()> {
        let Self {
            mem,
            len,
            dma,
            mask,
            params,
            scratch,
            scratch_len,
        } = self;
        if mem.is_null()
            || len != libos::BYTES
            || params.is_null()
            || !params.is_aligned()
            || scratch.is_null()
            || scratch_len != SCRATCH
            || !separate(mem.addr(), len, scratch.addr(), SCRATCH)
            || !separate(mem.addr(), len, params.addr(), size_of::<Params>())
            || !separate(scratch.addr(), SCRATCH, params.addr(), size_of::<Params>())
        {
            return Err(-22);
        }
        // SAFETY: The caller guarantees live normal CPU storage. Sizes,
        // alignment, address overflow and all three overlaps were checked.
        let [bar0, bar1, bar3, bdf, max_user_va] = unsafe { params.cast::<Params>().read() };
        let sys = system::System {
            bar0,
            bar1,
            bar3,
            bdf: u32::try_from(bdf).map_err(|_| -22)?,
            max_user_va,
        };
        let work = unsafe { core::slice::from_raw_parts_mut(scratch, SCRATCH) };
        if let Some((fb, first_reserved)) = limits {
            check_mapping(mem.addr(), mask)?;
            if prepare {
                // All buffers below are CPU-private until the PCI owner performs
                // the later DMA barrier and a separate hardware handoff.
                let image = unsafe { core::slice::from_raw_parts_mut(mem, len) };
                if !libos::verify(image, dma, mask) {
                    return Err(BAD);
                }
                host::prime(
                    image,
                    work,
                    Platform {
                        system: sys,
                        fb,
                        first_reserved,
                    },
                )?;
            }
        }
        let (first, second) = encode_pair(work, sys)?;
        if prepare && limits.is_none() {
            // Validate both requests before writing either one. Never repair
            // a partially staged image or reset a published queue.
            check_pair(first, second, sys)?;
            // SAFETY: Exclusive CPU ownership is required during preparation.
            let image = unsafe { core::slice::from_raw_parts_mut(mem, len) };
            if !libos::verify(image, dma, mask) {
                return Err(BAD);
            }
            // One contiguous copy avoids a cached indirect memcpy call
            // under the freestanding x86-64 kernel code model.
            image[REQUESTS].copy_from_slice(&work[..2 * PAGE]);
        }
        // SAFETY: Any mutable borrow above ended. No device or other writer
        // can access the image during either call.
        let image = unsafe { core::slice::from_raw_parts(mem, len) };
        let head = if limits.is_some() { 2 } else { 0 };
        check_image(image, dma, mask, head, sys, work)
    }
}

/// Stage requests 72/73 in a pristine gcl_gsp_init image. No ACPI data,
/// publication, or device access. Zero on success, negative errno otherwise.
///
/// # Safety
/// The caller owns three separate initialized CPU buffers until return:
/// the exclusive 179-page image, five aligned u64s (BAR0, BAR1, BAR3, packed
/// domain:bus:devfn, TASK_SIZE) and three exclusive scratch pages. No DMA.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gsp_cold_prepare(
    mem: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    params: *const u64,
    scratch: *mut u8,
    scratch_len: usize,
) -> i32 {
    let draft = Draft {
        mem,
        len,
        dma,
        mask,
        params,
        scratch,
        scratch_len,
    };
    // SAFETY: Caller guarantees the storage and ownership described above.
    unsafe { draft.process(true) }.err().unwrap_or(0)
}

/// Recheck the whole unpublished draft without modifying any image byte.
///
/// # Safety
/// Same storage contract as gcl_gsp_cold_prepare, except mem can be read-only.
/// The caller must exclude writes to the image for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gsp_cold_check(
    mem: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    params: *const u64,
    scratch: *mut u8,
    scratch_len: usize,
) -> i32 {
    let draft = Draft {
        mem,
        len,
        dma,
        mask,
        params,
        scratch,
        scratch_len,
    };
    // SAFETY: Caller guarantees the storage and ownership described above.
    unsafe { draft.process(false) }.err().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::super::{gcl_gsp_init, libos::BYTES};
    use super::*;

    // Last complete 179-page interval under the 32-bit mask.
    const DMA: u64 = (1 << 32) - BYTES as u64;
    const MASK: u64 = u32::MAX as u64;
    const PARAMS: Params = [0x8000_0000, 0x1_0000_0000, 0x8400_0000, 0xa553, 1 << 47];
    type EntryPoint =
        unsafe extern "C" fn(*mut u8, usize, u64, u64, *const u64, *mut u8, usize) -> i32;

    fn image() -> Vec<u8> {
        let mut bytes = vec![0x5a; BYTES];
        // SAFETY: single private host allocation, no DMA.
        assert_eq!(
            unsafe { gcl_gsp_init(bytes.as_mut_ptr(), BYTES, DMA, MASK) },
            0
        );
        bytes
    }

    fn call(f: EntryPoint, mem: &mut [u8], params: &Params) -> i32 {
        let mut work = vec![0xb7; SCRATCH + 2];
        // SAFETY: private buffers. Only the five u64 parameters require
        // alignment. Surround the scratch area with two canaries.
        let status = unsafe {
            f(
                mem.as_mut_ptr(),
                mem.len(),
                DMA,
                MASK,
                params.as_ptr(),
                work[1..].as_mut_ptr(),
                SCRATCH,
            )
        };
        assert_eq!((work[0], work[SCRATCH + 1]), (0xb7, 0xb7));
        status
    }

    #[test]
    fn draft_has_exactly_two_requests_and_no_publication() {
        let mut bytes = image();
        let empty = bytes.clone();
        assert_eq!(call(gcl_gsp_cold_check, &mut bytes, &PARAMS), BAD);
        assert_eq!(bytes, empty);
        assert_eq!(call(gcl_gsp_cold_prepare, &mut bytes, &PARAMS), 0);
        assert_eq!(&bytes[..REQUESTS.start], &empty[..REQUESTS.start]);
        assert_eq!(&bytes[REQUESTS.end..], &empty[REQUESTS.end..]);
        assert_eq!(&bytes[CMD + WRITE..CMD + WRITE + 4], &[0; 4]);
        assert!(!libos::verify(&bytes, DMA, MASK));
        let (one, two) = libos::cold_slots(&bytes, DMA, MASK).unwrap();
        let a = packet::decode(one).unwrap();
        let b = packet::decode(two).unwrap();
        assert_eq!(
            (a.function, a.sequence, a.payload.len(), a.result),
            (72, 0, 664, u32::MAX)
        );
        assert_eq!(
            (b.function, b.sequence, b.payload.len(), b.result),
            (73, 1, 82, u32::MAX)
        );
        let sys = system::decode(a.payload).unwrap();
        assert_eq!(
            [
                sys.bar0,
                sys.bar1,
                sys.bar3,
                sys.bdf.into(),
                sys.max_user_va
            ],
            PARAMS
        );
        assert!(registry::matches(b.payload, &OPTIONS));
        let ready = bytes.clone();
        assert_eq!(call(gcl_gsp_cold_check, &mut bytes, &PARAMS), 0);
        assert_eq!(call(gcl_gsp_cold_prepare, &mut bytes, &PARAMS), BAD);
        assert_eq!(bytes, ready);
    }

    #[test]
    fn reject_shifted_dma_overlaps_and_bad_abi_sizes_before_writes() {
        let mut bytes = image();
        let empty = bytes.clone();
        let mut work = vec![0xee; SCRATCH];
        let m = bytes.as_mut_ptr();
        let s = work.as_mut_ptr();
        let p = PARAMS.as_ptr();
        let null = core::ptr::null_mut();
        for f in [gcl_gsp_cold_prepare as EntryPoint, gcl_gsp_cold_check] {
            for (addr, len, params, scratch, n) in [
                (null, BYTES, p, s, SCRATCH),
                (m, BYTES - 1, p, s, SCRATCH),
                (m, BYTES + 1, p, s, SCRATCH),
                (m, BYTES, core::ptr::null(), s, SCRATCH),
                (m, BYTES, p, null, SCRATCH),
                (m, BYTES, p, s, SCRATCH - 1),
                (m, BYTES, p, s, SCRATCH + 1),
                (m, BYTES, p, m.wrapping_add(BYTES - 1), SCRATCH),
                (m, BYTES, m.cast_const().cast(), s, SCRATCH),
                (m, BYTES, s.cast_const().cast(), s, SCRATCH),
                (m, BYTES, p.cast::<u8>().wrapping_add(1).cast(), s, SCRATCH),
                (usize::MAX as *mut u8, BYTES, p, s, SCRATCH),
                (m, BYTES, p, usize::MAX as *mut u8, SCRATCH),
            ] {
                // SAFETY: all invalid spans must fail prior to dereference.
                assert_eq!(unsafe { f(addr, len, DMA, MASK, params, scratch, n) }, -22);
            }
        }
        assert!(work.iter().all(|&b| b == 0xee));
        for (dma, mask) in [
            (DMA - 4096, MASK),
            (DMA + 4096, MASK),
            (DMA, MASK - 1),
            (DMA + 1, MASK),
            (0, MASK),
        ] {
            // SAFETY: only the numerical bus addresses are invalid.
            assert_eq!(
                unsafe { gcl_gsp_cold_prepare(m, BYTES, dma, mask, p, s, SCRATCH) },
                BAD
            );
        }
        assert_eq!(bytes, empty);
    }

    #[test]
    fn reject_wrong_platform_and_nonpristine_libos() {
        let mut bytes = image();
        let empty = bytes.clone();
        for (i, bad) in [
            (0, 0),
            (0, u64::MAX - 4095),
            (1, PARAMS[2]),
            (2, 1),
            (3, 1 << 16),
            (3, (1 << 32) | PARAMS[3]),
            (4, 0),
            (4, 1),
        ] {
            let mut params = PARAMS;
            params[i] = bad;
            assert_eq!(call(gcl_gsp_cold_prepare, &mut bytes, &params), -22);
            assert_eq!(bytes, empty);
        }
        for pos in [
            0,
            CMD + WRITE,
            REQUESTS.start,
            REQUESTS.end - 1,
            MSG,
            BYTES - 1,
        ] {
            bytes[pos] ^= 1;
            assert_eq!(call(gcl_gsp_cold_prepare, &mut bytes, &PARAMS), BAD);
            bytes[pos] ^= 1;
            assert_eq!(bytes, empty);
        }
        assert_eq!(call(gcl_gsp_cold_prepare, &mut bytes, &PARAMS), 0);
        let ready = bytes.clone();
        for i in 0..5 {
            let mut params = PARAMS;
            params[i] ^= 0x1000;
            assert_eq!(call(gcl_gsp_cold_check, &mut bytes, &params), BAD);
            assert_eq!(bytes, ready);
        }
    }

    #[test]
    fn recheck_catches_external_changes_and_never_repairs_them() {
        let mut bytes = image();
        assert_eq!(call(gcl_gsp_cold_prepare, &mut bytes, &PARAMS), 0);
        let ready = bytes.clone();
        // Every page, plus both queue headers, both payloads and the end.
        for pos in (0..BYTES).step_by(PAGE).chain([
            8,
            PAGE + 8,
            CMD - 1,
            CMD + WRITE,
            CMD + READ,
            CMD + PAGE - 1,
            CMD + PAGE + 80,
            CMD + 2 * PAGE + 80,
            CMD + 3 * PAGE - 1,
            MSG - 1,
            MSG + WRITE,
            MSG + READ,
            BYTES - 1,
        ]) {
            bytes[pos] ^= 0x40;
            assert_eq!(
                call(gcl_gsp_cold_check, &mut bytes, &PARAMS),
                BAD,
                "pos={pos:x}"
            );
            bytes[pos] ^= 0x40;
            assert_eq!(bytes, ready);
        }
        // Repair the folded XOR after a semantically invalid change.
        // A structurally valid packet alone must not pass the draft check.
        for (page, off) in [
            (1, 36),
            (1, 60),
            (1, 80 + 24),
            (2, 36),
            (2, 60),
            (2, 80 + 16),
        ] {
            let start = CMD + page * PAGE;
            bytes[start + off] ^= 1;
            bytes[start + 32] ^= 1;
            assert!(packet::decode(&bytes[start..start + PAGE]).is_some());
            assert_eq!(call(gcl_gsp_cold_check, &mut bytes, &PARAMS), BAD);
            bytes[start + off] ^= 1;
            bytes[start + 32] ^= 1;
            assert_eq!(bytes, ready);
        }
        assert_eq!(call(gcl_gsp_cold_check, &mut bytes, &PARAMS), 0);
    }
}
