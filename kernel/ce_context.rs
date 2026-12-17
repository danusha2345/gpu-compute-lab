// SPDX-License-Identifier: GPL-2.0-only
//! GA102 initial channel instance block, before RM owns RAMFC.
//! Based on nvkm/subdev/mmu/vmm{gf100,gp100,gv100}.c in Linux v7.3.
//! The caller owns an aligned coherent SYS root and the CPU page image.

const INVALID: i32 = -22;
const BAD_IMAGE: i32 = -84;

fn valid(root: u64) -> bool {
    root != 0 && root < 1 << 47 && root.is_multiple_of(4096)
}

/// Accept only a bare SYS IOVA. Reject pre-encoded PDB flags before writing.
#[inline(never)]
pub(crate) fn instance(root: u64, out: &mut [u8; 4096]) -> Result<(), i32> {
    if !valid(root) {
        return Err(INVALID);
    }
    let pdb = root | 0xc06; // VER2, 64 KiB, SYS + VOL, no fault replay
    out.fill(0);
    out[0x200..0x208].copy_from_slice(&pdb.to_le_bytes());
    out[0x208..0x210].copy_from_slice(&((1u64 << 49) - 1).to_le_bytes());
    out[0x298] = 1; // only subcontext zero is active
    out[0x2a0..0x2a8].copy_from_slice(&pdb.to_le_bytes());
    for entry in out[0x2b0..0x6a0].chunks_exact_mut(16) {
        entry[0] = 1;
        entry[4] = 1;
    }
    Ok(())
}

/// Independent little-endian dword check, including the zero RAMFC and
/// every reserved byte. Never follow an address read back from the page.
#[inline(never)]
pub(crate) fn verify(root: u64, page: &[u8; 4096]) -> Result<(), i32> {
    if !valid(root) {
        return Err(INVALID);
    }
    let mut diff = 0u32;
    for (i, bytes) in page.as_chunks::<4>().0.iter().enumerate() {
        let expected = match i {
            128 | 168 => root as u32 | (1 << 11) | (1 << 10) | (1 << 2) | 2,
            129 | 169 => (root >> 32) as u32,
            130 => u32::MAX,
            131 => 0x1ffff,
            166 => 1,
            // Inactive subcontexts 1..63 each have four words [1,1,0,0].
            172..=423 if i % 4 < 2 => 1,
            _ => 0,
        };
        diff |= u32::from_le_bytes(*bytes) ^ expected;
    }
    if diff == 0 { Ok(()) } else { Err(BAD_IMAGE) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sys_limits_match_the_initial_ramin_layout() {
        for root in [4096, 0x1234_5678_9000, (1 << 47) - 4096] {
            let mut page = [0xff; 4096];
            assert_eq!(instance(root, &mut page), Ok(()));
            assert_eq!(verify(root, &page), Ok(()));
            for (i, word) in page.as_chunks::<8>().0.iter().enumerate() {
                let expected = match i * 8 {
                    0x200 | 0x2a0 => root + 0xc06,
                    0x208 => 0x1_ffff_ffff_ffff,
                    0x298 => 1,
                    offset @ 0x2b0..=0x690 if offset % 16 == 0 => 0x1_0000_0001,
                    _ => 0,
                };
                assert_eq!(u64::from_le_bytes(*word), expected);
            }
        }
    }

    #[test]
    fn invalid_or_preencoded_root_leaves_page_intact() {
        let mut page = [0x5a; 4096];
        for root in [0, 1, 0x1001, 0x1c06, 1 << 47, u64::MAX - 4095, u64::MAX] {
            assert_eq!(instance(root, &mut page), Err(-22));
            assert_eq!(verify(root, &page), Err(-22));
            assert_eq!(page, [0x5a; 4096]);
        }
    }

    #[test]
    fn wrong_root_and_every_single_byte_mutation_are_rejected() {
        let root = 0x1234_5678_9000;
        let mut page = [0; 4096];
        assert_eq!(verify(root, &page), Err(-84));
        instance(root, &mut page).unwrap();
        for other in [root ^ (1 << 46), root ^ 4096] {
            assert_eq!(verify(other, &page), Err(-84));
        }
        for pos in 0..page.len() {
            page[pos] ^= 0x80;
            assert_eq!(verify(root, &page), Err(-84), "byte {pos}");
            page[pos] ^= 0x80;
        }
        assert_eq!(verify(root, &page), Ok(()));
    }
}
