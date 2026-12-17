// SPDX-License-Identifier: GPL-2.0-only
//! Host prefix for a private, coherent GA102 allocation. This capability
//! cannot write firmware pages, issue an interrupt, or start the Falcon.
use super::{BAD, CMD, Draft, MSG, PAGE, Platform, READ, Result, Session, Transport, WRITE};

struct Prefix<'a> {
    image: &'a mut [u8],
    platform: Platform,
    next: usize,
    committed: bool,
}

impl Transport for Prefix<'_> {
    fn owner(&self) -> usize {
        self.image.as_ptr().addr()
    }

    fn load(&self, off: usize) -> u32 {
        if !(CMD..=CMD + READ).contains(&off) && off != MSG + WRITE && off != MSG + READ {
            return u32::MAX;
        }
        if !off.is_multiple_of(4) {
            return u32::MAX;
        }
        let Some(word) = self
            .image
            .get(off..off + 4)
            .and_then(|b| b.first_chunk::<4>())
        else {
            return u32::MAX;
        };
        u32::from_le_bytes(*word)
    }

    fn page(&mut self, offset: usize, data: &mut [u8; PAGE], write: bool) -> Result<()> {
        if self.committed
            || !write
            || self.next > 2
            || offset != CMD + self.next * PAGE
            || self.load(CMD + WRITE) != 0
        {
            return Err(BAD);
        }
        let dst = self.image.get_mut(offset..offset + PAGE).ok_or(BAD)?;
        if dst.iter().any(|b| *b != 0) {
            return Err(BAD);
        }
        dst.copy_from_slice(data);
        self.next += 1;
        Ok(())
    }

    fn publish(&mut self, off: usize, value: u32) {
        if !self.committed
            && self.next == 3
            && off == CMD + WRITE
            && value == 2
            && self.load(CMD + WRITE) == 0
            && self.load(CMD + READ) == 0
            && self.load(MSG + WRITE) == 0
            && self.load(MSG + READ) == 0
        {
            self.image[off..off + 4].copy_from_slice(&value.to_le_bytes());
            self.committed = true;
        }
    }
}

pub(super) fn prime(image: &mut [u8], scratch: &mut [u8], platform: Platform) -> Result<()> {
    let mut io = Prefix {
        image,
        platform,
        next: 1,
        committed: false,
    };
    let mut session = Session::default();
    session.preload(&mut io, scratch, |x| Ok(x.platform))?;
    if !io.committed || io.load(CMD + WRITE) != 2 || session.ready || session.host.rx_seq != 0 {
        return Err(BAD);
    }
    Ok(())
}

/// Set or revalidate the two host RPCs. The caller must discard the entire
/// allocation on error. No live consumer, MMIO or bus mastering allowed.
///
/// # Safety
/// Same disjoint buffer requirements as gcl_gsp_cold_prepare. With build=0
/// the image can be read-only. CPU ownership is required for either mode.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gsp_host_prefix(
    mem: *mut u8,
    len: usize,
    dma: u64,
    mask: u64,
    params: *const u64,
    scratch: *mut u8,
    scratch_len: usize,
    fb: u64,
    first_reserved: u64,
    build: u32,
) -> i32 {
    if build > 1
        || first_reserved == 0
        || first_reserved >= fb
        || !(first_reserved | fb).is_multiple_of(PAGE as u64)
    {
        return -22;
    }
    let draft = Draft {
        mem,
        len,
        dma,
        mask,
        params,
        scratch,
        scratch_len,
    };
    // SAFETY: the caller holds the stage lock or owns a fresh stage.
    unsafe { draft.process_with(build == 1, Some((fb, first_reserved))) }
        .err()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gsp::{libos, system};
    const DMA: u64 = 0x200000;
    const MASK: u64 = (1 << 40) - 1;
    const PARAMS: [u64; 5] = [0xc0000000, 0xd0000000, 0xe0000000, 0x100, 0x800000000000];
    fn fresh() -> Vec<u8> {
        let mut v = vec![0u8; libos::BYTES];
        assert!(libos::init(&mut v, DMA, MASK));
        v
    }
    fn run(v: &mut [u8], build: u32) -> i32 {
        let mut scratch = vec![0u8; 3 * PAGE];
        unsafe {
            gcl_gsp_host_prefix(
                v.as_mut_ptr(),
                v.len(),
                DMA,
                MASK,
                PARAMS.as_ptr(),
                scratch.as_mut_ptr(),
                scratch.len(),
                1 << 33,
                1 << 32,
                build,
            )
        }
    }
    #[test]
    fn one_commit_no_fake_reply() {
        let mut v = fresh();
        assert_ne!(run(&mut v, 0), 0);
        assert_eq!(run(&mut v, 1), 0);
        assert_eq!(v[CMD + WRITE], 2);
        assert!(v[MSG..].iter().all(|b| *b == 0));
        let copy = v.clone();
        assert_eq!(run(&mut v, 0), 0);
        assert_ne!(run(&mut v, 1), 0);
        assert_eq!(v, copy);
        for at in [
            CMD + WRITE,
            CMD + READ,
            CMD + PAGE + 88,
            CMD + 2 * PAGE + 130,
            MSG + WRITE,
            MSG + PAGE + 1,
            v.len() - 1,
        ] {
            v[at] ^= 1;
            assert_ne!(run(&mut v, 0), 0);
            v[at] ^= 1;
        }
        assert_eq!(v, copy);
    }
    #[test]
    fn reject_preexisting_consumer_or_payload() {
        for off in [
            CMD + WRITE,
            CMD + READ,
            CMD + 2 * PAGE,
            MSG,
            MSG + READ,
            MSG + WRITE,
            MSG + PAGE,
        ] {
            let mut v = fresh();
            v[off] = 1;
            let old = v.clone();
            assert_ne!(run(&mut v, 1), 0);
            assert_eq!(v, old);
        }
    }
    #[test]
    fn host_cannot_impersonate_peer() {
        let [bar0, bar1, bar3, bdf, max_user_va] = PARAMS;
        let mut v = fresh();
        let mut io = Prefix {
            image: &mut v,
            next: 1,
            committed: false,
            platform: Platform {
                system: system::System {
                    bar0,
                    bar1,
                    bar3,
                    bdf: bdf as u32,
                    max_user_va,
                },
                fb: 1 << 33,
                first_reserved: 1 << 32,
            },
        };
        let mut data = [42; PAGE];
        for off in [MSG + PAGE, CMD + 2 * PAGE, 0, usize::MAX] {
            assert_eq!(io.page(off, &mut data, true), Err(BAD));
        }
        assert_eq!(io.page(CMD + PAGE, &mut data, false), Err(BAD));
        io.publish(CMD + WRITE, 2);
        assert_eq!(io.load(CMD + WRITE), 0);
        io.page(CMD + PAGE, &mut data, true).unwrap();
        io.page(CMD + 2 * PAGE, &mut data, true).unwrap();
        io.publish(MSG + WRITE, 2);
        io.publish(CMD + WRITE, 1);
        assert_eq!(io.load(MSG + WRITE), 0);
        assert_eq!(io.load(CMD + WRITE), 0);
        assert!(!io.committed);
    }
}
