// SPDX-License-Identifier: GPL-2.0-only
//! Cold R535.113.01 LibOS arguments, log mappings and queue backing.
//! The caller owns the entire coherent DMA interval exclusively until handoff.
//! No device reads, RPCs, allocation or publication here.

const PAGE: usize = 4096;
const LOG: usize = 16 * PAGE;
const RM: usize = PAGE + 3 * LOG;
const SHARED: usize = RM + PAGE;
const QUEUE: usize = 64 * PAGE;
const ENTRIES: usize = 1 + 2 * QUEUE / PAGE;
pub(super) const CMD: usize = SHARED + PAGE;
pub(super) const MSG: usize = CMD + QUEUE;
pub(crate) const BYTES: usize = MSG + QUEUE;
pub(super) const WRITE: usize = 16;
pub(super) const READ: usize = 32;

const _: () = assert!(ENTRIES * 8 <= PAGE && BYTES == 179 * PAGE);

fn valid(len: usize, dma: u64, mask: u64) -> bool {
    len == BYTES
        && dma != 0
        && dma & (PAGE as u64 - 1) == 0
        && mask & mask.wrapping_add(1) == 0
        && dma
            .checked_add(BYTES as u64 - 1)
            .is_some_and(|end| end <= mask)
}

// Generate every word, including padding. ID8 packs the first character at
// the most significant occupied byte, then stores this integer little-endian.
fn initial_word(off: usize, dma: u64) -> u64 {
    if off < PAGE {
        if off >= 4 * 32 {
            return 0;
        }
        let index = off / 32;
        return match off % 32 {
            0 => match index {
                0 => u64::from_be_bytes(*b"\0LOGINIT"),
                1 => u64::from_be_bytes(*b"\0LOGINTR"),
                2 => u64::from_be_bytes(*b"\0\0\0LOGRM"),
                _ => u64::from_be_bytes(*b"\0\0RMARGS"),
            },
            8 => dma + (PAGE + index * LOG) as u64,
            16 => {
                if index == 3 {
                    PAGE as u64
                } else {
                    LOG as u64
                }
            }
            24 => 0x0101, // contiguous, sysmem, six padding bytes
            _ => 0,
        };
    }
    if off < RM {
        let local = (off - PAGE) % LOG;
        if (8..=16 * 8).contains(&local) {
            // The first u64 of each log is its empty put cursor.
            return dma + (off - local + (local / 8 - 1) * PAGE) as u64;
        }
        return 0;
    }
    if off < SHARED {
        // NvLength is 64 bits. There is a four-byte hole after the count.
        return match off - RM {
            0 => dma + SHARED as u64,
            8 => ENTRIES as u64,
            16 => (CMD - SHARED) as u64,
            24 => (MSG - SHARED) as u64,
            _ => 0,
        };
    }
    if off < CMD {
        let i = (off - SHARED) / 8;
        return if i < ENTRIES {
            dma + (SHARED + i * PAGE) as u64
        } else {
            0
        };
    }
    // Pairs of adjacent NvU32. Only the host-owned command header is set.
    match off - CMD {
        0 => (QUEUE as u64) << 32,
        8 => (PAGE as u64) | (((QUEUE / PAGE - 1) as u64) << 32),
        WRITE => 1 << 32, // initial writePtr=0 and swapped RX pointers
        24 => READ as u64 | ((PAGE as u64) << 32),
        _ => 0,
    }
}

/// Require one contiguous DMA interval. Invalid input leaves the buffer intact.
pub(super) fn init(mem: &mut [u8], dma: u64, mask: u64) -> bool {
    if !valid(mem.len(), dma, mask) {
        return false;
    }
    for (i, dst) in mem.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        *dst = initial_word(i * 8, dma).to_le_bytes();
    }
    true
}

// A separate sequential decoder. It never uses initial_word or follows
// an address from the untrusted image. Consume every byte exactly once.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (v, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*v)
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.bytes()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes()?))
    }

    fn zeros(&mut self, n: usize) -> Option<()> {
        let (padding, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        padding.iter().all(|&x| x == 0).then_some(())
    }
}

/// Validate the entire unowned image except the two returned command slots.
/// The caller must validate their contents too. Header cursors stay at zero
/// even for a staged draft. Never trust queue offsets from the image.
pub(super) fn cold_slots(mem: &[u8], dma: u64, mask: u64) -> Option<(&[u8; PAGE], &[u8; PAGE])> {
    prefix_slots(mem, dma, mask, 0)
}

/// Check a CPU-owned image with either an unpublished draft or a complete
/// two-command prefix. No acknowledgement or firmware-owned data allowed.
pub(super) fn prefix_slots(
    mem: &[u8],
    dma: u64,
    mask: u64,
    head: u32,
) -> Option<(&[u8; PAGE], &[u8; PAGE])> {
    if !matches!(head, 0 | 2) || !valid(mem.len(), dma, mask) {
        return None;
    }
    let mut r = Reader(mem);
    for (tag, offset, length) in [
        (*b"TINIGOL\0", 0x01000, 0x10000),
        (*b"RTNIGOL\0", 0x11000, 0x10000),
        (*b"MRGOL\0\0\0", 0x21000, 0x10000),
        (*b"SGRAMR\0\0", 0x31000, 0x01000),
    ] {
        if r.bytes::<8>()? != tag
            || r.u64()? != dma + offset
            || r.u64()? != length
            || r.bytes::<2>()? != [1, 1]
        {
            return None;
        }
        r.zeros(6)?;
    }
    r.zeros(4096 - 128)?;
    for first in [1, 17, 33] {
        r.zeros(8)?;
        for p in first..first + 16 {
            if r.u64()? != dma + p * 4096 {
                return None;
            }
        }
        r.zeros(65536 - 17 * 8)?;
    }
    if r.u64()? != dma + 0x32000 || r.u32()? != 129 {
        return None;
    }
    r.zeros(4)?;
    if r.u64()? != 0x1000 || r.u64()? != 0x41000 {
        return None;
    }
    r.zeros(4096 - 32)?;
    for p in 50..179 {
        if r.u64()? != dma + p * 4096 {
            return None;
        }
    }
    r.zeros(4096 - 129 * 8)?;
    for expected in [0, 0x40000, 4096, 63, head, 1, 32, 4096, 0] {
        if r.u32()? != expected {
            return None;
        }
    }
    r.zeros(PAGE - 36)?;
    let (one, rest) = r.0.split_first_chunk::<PAGE>()?;
    let (two, rest) = rest.split_first_chunk::<PAGE>()?;
    r.0 = rest;
    r.zeros(QUEUE - 3 * PAGE)?;
    r.zeros(QUEUE)?;
    r.0.is_empty().then_some((one, two))
}

/// Check the pristine image before the first command or firmware access.
/// Both logs and queue pointers may legitimately change after handoff.
pub(super) fn verify(mem: &[u8], dma: u64, mask: u64) -> bool {
    cold_slots(mem, dma, mask).is_some_and(|(one, two)| one.iter().chain(two).all(|&b| b == 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_image_matches_v614_c_layout() {
        // FNV-1a over all 733184 bytes of a separate C layout built with
        // Linux v6.14's nvrm types and the R535.113.01 public headers.
        assert_eq!(
            (BYTES, CMD, MSG, WRITE, READ),
            (0xb3000, 0x33000, 0x73000, 16, 32)
        );
        let mut bytes = vec![0xa5; BYTES + 16];
        for (dma, mask, expected) in [
            (0x1234_5670_0000, (1 << 47) - 1, 0x521c_cb83_5f48_7f2c),
            (0xffff_0000, (1 << 33) - 1, 0x5c2a_c957_cdf0_4ede),
            (0xffff_ffff_fff4_d000, u64::MAX, 0x010b_05ec_107d_c777),
        ] {
            let image = &mut bytes[8..BYTES + 8];
            image.fill(0xff);
            assert!(init(image, dma, mask));
            let digest = image.iter().fold(0xcbf29ce484222325u64, |acc, &b| {
                (acc ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
            assert_eq!(digest, expected);
            assert!(verify(image, dma, mask));
            assert_eq!(&bytes[..8], &[0xa5; 8]);
            assert_eq!(&bytes[BYTES + 8..], &[0xa5; 8]);
        }
    }

    #[test]
    fn invalid_span_cannot_change_or_validate_backing() {
        let mut image = vec![0x57; BYTES + 1];
        for (len, dma, mask) in [
            (0, 4096, u64::MAX),
            (BYTES - 1, 4096, u64::MAX),
            (BYTES + 1, 4096, u64::MAX),
            (BYTES, 0, u64::MAX),
            (BYTES, 0x1234, u64::MAX),
            (BYTES, 0xffff_0000, 0xffff_ffff),
            (BYTES, 0xffff_ffff_fff4_e000, u64::MAX),
            (BYTES, 4096, 0),
            (BYTES, 4096, 0x000f_ffff_ffff_feff),
        ] {
            assert!(!init(&mut image[..len], dma, mask));
            assert!(!verify(&image[..len], dma, mask));
        }
        assert!(image.iter().all(|&b| b == 0x57));
        let mut bytes = vec![0; BYTES];
        assert!(init(&mut bytes, 0xfff4_d000, 0xffff_ffff));
        assert!(verify(&bytes, 0xfff4_d000, 0xffff_ffff));
        assert!(!verify(&bytes, 0xfff4_c000, 0xffff_ffff));
        assert!(!verify(&bytes, 0xfff4_d000, 0x7fff_ffff));
    }

    #[test]
    fn reject_wrong_maps_padding_and_prepopulated_queues() {
        let mut image = vec![0; BYTES];
        let dma = 0x1234_5670_0000;
        assert!(init(&mut image, dma, u64::MAX));
        let mut corrupt = |i: usize| {
            image[i] ^= 0x80;
            assert!(!verify(&image, dma, u64::MAX), "undetected byte {i:#x}");
            image[i] ^= 0x80;
        };
        // All descriptors, each log's put cursor and sixteen PTEs, including
        // high address bits. Cover every shared PTE and each queue field.
        for i in 0..128 {
            corrupt(i);
        }
        for start in [0x1000, 0x11000, 0x21000] {
            for i in 0..=16 {
                corrupt(start + 8 * i + 6);
            }
            corrupt(start + 136);
            corrupt(start + 65535);
        }
        for i in 0..80 {
            corrupt(0x31000 + i);
        }
        for i in 0..129 {
            corrupt(0x32000 + 8 * i + 1);
        }
        for i in 0..36 {
            corrupt(0x33000 + i);
        }
        for i in [
            128,
            4095,
            0x31fff,
            0x32408,
            0x32fff,
            0x33024,
            0x34000,
            0x72fff,
            0x73000,
            MSG + WRITE,
            MSG + READ,
            0x74000,
            BYTES - 1,
        ] {
            corrupt(i);
        }
        assert!(verify(&image, dma, u64::MAX));
        image.copy_within(CMD..CMD + 36, MSG);
        assert!(!verify(&image, dma, u64::MAX));
        assert!(init(&mut image, dma, u64::MAX));
        assert!(verify(&image, dma, u64::MAX));
    }
}
