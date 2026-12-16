// SPDX-License-Identifier: GPL-2.0-only
//! Offline launch image for one SM86 kernel. Caller owns all six mappings,
//! the initialized channel and GR state. This module neither maps nor submits.
//!
//! NVIDIA/open-gpu-doc 9fdf5c4062007929d9f4e6cbad9c9771fe61b880,
//! classes/compute/{clc7c0.h,clc7c0qmd.h}. The QMDV03_00 fields used here
//! also agree with clc6c0qmd.h. FIFO header: NVIDIA 535.113.01 clc56f.h.

pub(crate) const PUSH_WORDS: usize = 12;
pub(crate) const QMD_WORDS: usize = 64;
pub(crate) const CB_WORDS: usize = 0x180 / 4;

const PAGE: u64 = 4096;
const SHARED: u32 = 0xfe00_0000;
const LOCAL: u32 = 0xff00_0000;
const THREADS: u32 = 128;
const REGS: u32 = 10; // ptxas sm_86, no spills, stack, local or shared allocation
const CLASS: u32 = 0xc7c0;
const INVALID: i32 = -22;

#[derive(Clone, Copy)]
pub(crate) struct Launch {
    pub code: u64,
    pub constants: u64,
    pub qmd: u64,
    pub signal: u64,
    pub src: u64,
    pub dst: u64,
    pub count: u32,
    pub base: u32,
    pub tag: u32,
}

// C56F DMA_INCR on compute subchannel 1. Offsets are in bytes.
const fn method(offset: u32, count: u32) -> u32 {
    (1 << 29) | (count << 16) | (1 << 13) | (offset >> 2)
}

fn usable(page: u64) -> bool {
    page != 0
        && page < 1 << 49
        && page.is_multiple_of(PAGE)
        && !(u64::from(SHARED)..1 << 32).contains(&page)
}

#[inline(never)]
fn clear(words: &mut [u32]) {
    words.fill(0);
}

impl Launch {
    fn validate(&self) -> Result<(), i32> {
        // SEND_PCAS_A carries VA[39:8]. RELEASE0 carries VA[39:0].
        if !(1..=1024).contains(&self.count) || self.qmd >= 1 << 40 || self.signal >= 1 << 40 {
            return Err(INVALID);
        }
        let control = [self.code, self.constants, self.qmd, self.signal];
        for (i, &page) in control.iter().enumerate() {
            if !usable(page) || control.get(..i).ok_or(INVALID)?.contains(&page) {
                return Err(INVALID);
            }
        }
        let size = u64::from(self.count) * 4;
        for addr in [self.src, self.dst] {
            let page = addr & !(PAGE - 1);
            if !usable(page)
                || control.contains(&page)
                || addr & 3 != 0
                || addr - page > PAGE - size
            {
                return Err(INVALID);
            }
        }
        if self.src.abs_diff(self.dst) < size {
            return Err(INVALID);
        }
        Ok(())
    }

    /// Emit native dwords for little-endian x86_64. Check all inputs before
    /// changing any output. The caller supplies a fresh signal sentinel
    /// distinct from tag and checks completion before reusing these pages.
    pub(crate) fn encode(
        &self,
        push: &mut [u32; PUSH_WORDS],
        qmd: &mut [u32; QMD_WORDS],
        cb: &mut [u32; CB_WORDS],
    ) -> Result<(), i32> {
        self.validate()?;
        let grid = self.count.div_ceil(THREADS);

        // CUDA SM86 constant bank 0, 376 bytes rounded to 16. No stack.
        // The unexplained driver descriptor read at 0x118 is zero in this
        // model. Its hardware semantics are not asserted by this encoder.
        clear(cb);
        cb[0] = THREADS;
        cb[1] = 1;
        cb[2] = 1;
        cb[3] = grid;
        cb[4] = 1;
        cb[5] = 1;
        cb[6] = SHARED;
        cb[8] = LOCAL;
        cb[0x160 / 4] = self.src as u32;
        cb[0x164 / 4] = (self.src >> 32) as u32;
        cb[0x168 / 4] = self.dst as u32;
        cb[0x16c / 4] = (self.dst >> 32) as u32;
        cb[0x170 / 4] = self.count;
        cb[0x174 / 4] = self.base;

        clear(qmd);
        qmd[4] = 1 << 6; // SM_GLOBAL_CACHING_ENABLE, bit 134
        qmd[5] = 0x3f << 26; // invalidate caches, bits 186..191
        qmd[11] = (1 << 16) | (1 << 26); // CWD L1_SYSMEMBAR, API_VISIBLE_CALL_LIMIT_NO_CHECK
        qmd[12] = grid;
        qmd[13] = 1;
        qmd[14] = 1;
        // Mesa NAK Qmd3_0 uses 1 + KiB/4. SM86, zero shared memory:
        // min/target 0 KiB, max 100 KiB. Shared allocation stays disabled.
        qmd[17] = (1 << 18) | (26 << 25);
        qmd[18] = (3 << 4) | (THREADS << 16); // major 3, minor 0, CTA X
        qmd[19] = 1 | (1 << 16); // CTA Y and Z
        qmd[20] = 1 | (REGS << 8) | (1 << 17); // CB0 valid, registers, target

        // RELEASE0, MW(895:768): FE_SYSMEMBAR, enable, ONE_WORD.
        // No reduction, trap, timestamp or 64-bit payload.
        qmd[24] = self.signal as u32;
        qmd[25] = (self.signal >> 32) as u32 | (1 << 19) | (1 << 23) | (1 << 30);
        qmd[26] = self.tag;

        // CB0 size is expressed in 16-byte units. Program VA is unshifted.
        qmd[32] = self.constants as u32;
        qmd[33] = (self.constants >> 32) as u32 | (1 << 18) | ((CB_WORDS as u32 / 4) << 19);
        qmd[48] = self.code as u32;
        qmd[49] = (self.code >> 32) as u32;
        qmd[51] = 0x86 << 24; // SASS_VERSION, MW(1663:1656)

        *push = [
            method(0, 1),
            CLASS,
            method(0x2a0, 2),
            0,
            SHARED,
            method(0x7b0, 2),
            0,
            LOCAL,
            method(0x2b4, 1),
            (self.qmd >> 8) as u32,
            method(0x2c0, 1),
            3, // SEND_SIGNALING_PCAS2_B: INVALIDATE_COPY_SCHEDULE
        ];
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: Launch = Launch {
        code: 0x1_2345_0123_4000,
        constants: 0x1_7000_ffe0_0000,
        qmd: 0xab_cdef_1000,
        signal: 0xfe_1234_5000,
        src: 0x1_ffff_ffff_e004,
        dst: 0x1_ffff_ffff_f008,
        count: 129,
        base: 0xffff_fffe,
        tag: 0xdead_beef,
    };

    // Decode absolute bit numbers from clc7c0qmd.h independent of the
    // encoder's word boundaries. Clearing consumed bits catches stray flags.
    fn take(words: &mut [u32; 64], lo: usize, hi: usize) -> u64 {
        let mut bits = 0u64;
        for bit in lo..=hi {
            let mask = 1u32 << (bit % 32);
            if words[bit / 32] & mask != 0 {
                bits |= 1 << (bit - lo);
                words[bit / 32] &= !mask;
            }
        }
        bits
    }

    #[test]
    fn ampere_methods_descriptor_and_constant_bank_match_published_field_numbers() {
        let mut push = [!0; 12];
        let mut q = [!0; 64];
        let mut cb = [!0; 96];
        let l = EXAMPLE;
        l.encode(&mut push, &mut q, &mut cb).unwrap();
        assert_eq!(
            push,
            [
                0x2001_2000,
                0xc7c0,
                0x2002_20a8,
                0,
                0xfe00_0000,
                0x2002_21ec,
                0,
                0xff00_0000,
                0x2001_20ad,
                0xabcd_ef10,
                0x2001_20b0,
                3,
            ]
        );
        for (lo, hi, expected) in [
            (134, 134, 1),
            (186, 191, 63),
            (368, 369, 1),
            (378, 378, 1),
            (384, 415, 2),
            (416, 431, 1),
            (448, 463, 1),
            (562, 567, 1),
            (569, 574, 26),
            (576, 579, 0),
            (580, 583, 3),
            (592, 607, 128),
            (608, 623, 1),
            (624, 639, 1),
            (640, 647, 1),
            (648, 656, 10),
            (657, 662, 1),
            (768, 807, l.signal),
            (819, 819, 1),
            (823, 823, 1),
            (829, 829, 0),
            (830, 831, 1),
            (832, 863, u64::from(l.tag)),
            (1024, 1072, l.constants),
            (1074, 1074, 1),
            (1075, 1087, 24),
            (1536, 1584, l.code),
            (1656, 1663, 0x86),
        ] {
            assert_eq!(take(&mut q, lo, hi), expected, "MW({hi}:{lo})");
        }
        assert_eq!(q, [0; 64]);
        assert_eq!(
            &cb[..10],
            &[128, 1, 1, 2, 1, 1, 0xfe00_0000, 0, 0xff00_0000, 0]
        );
        assert!(cb[10..88].iter().all(|&w| w == 0));
        assert_eq!(
            &cb[88..],
            &[
                0xffff_e004,
                0x1_ffff,
                0xffff_f008,
                0x1_ffff,
                129,
                l.base,
                0,
                0
            ]
        );
    }

    #[test]
    fn every_grid_tail_and_full_width_tags_overwrite_prior_state() {
        let mut push = [0; PUSH_WORDS];
        let mut q = [0; QMD_WORDS];
        let mut cb = [0; CB_WORDS];
        for count in (1..=1024).rev() {
            let l = Launch {
                count,
                src: 1 << 48,
                dst: (1 << 49) - PAGE,
                qmd: (1 << 40) - PAGE,
                signal: (1 << 40) - 2 * PAGE,
                base: u32::MAX,
                tag: if count % 2 == 0 { u32::MAX } else { 0 },
                ..EXAMPLE
            };
            l.encode(&mut push, &mut q, &mut cb).unwrap();
            assert_eq!(q[12], 1 + (count - 1) / 128);
            assert_eq!(
                (q[26], cb[3], cb[92], cb[93]),
                (l.tag, q[12], count, u32::MAX)
            );
            assert_eq!(push[9], 0xffff_fff0);
        }
    }

    fn reject(l: Launch) {
        let mut push = [7; PUSH_WORDS];
        let mut q = [8; QMD_WORDS];
        let mut cb = [9; CB_WORDS];
        assert_eq!(l.encode(&mut push, &mut q, &mut cb), Err(-22));
        assert_eq!(push, [7; PUSH_WORDS]);
        assert_eq!(q, [8; QMD_WORDS]);
        assert_eq!(cb, [9; CB_WORDS]);
    }

    #[test]
    fn same_page_exact_neighbors_are_valid_but_no_overlap_or_crossing() {
        let mut push = [0; PUSH_WORDS];
        let mut q = [0; QMD_WORDS];
        let mut cb = [0; CB_WORDS];
        for (src, dst) in [(0x1000, 0x1800), (0x1800, 0x1000)] {
            let l = Launch {
                src,
                dst,
                count: 512,
                ..EXAMPLE
            };
            l.encode(&mut push, &mut q, &mut cb).unwrap();
            reject(Launch { count: 513, ..l });
            reject(Launch { dst: src, ..l });
            reject(Launch {
                src: 0x1ffc,
                dst: 0x2000,
                count: 2,
                ..l
            });
            reject(Launch {
                src: 0x5000,
                dst: 0x2ffc,
                count: 2,
                ..l
            });
            reject(Launch {
                src: 0x1004,
                dst: 0x1800,
                ..l
            });
        }
    }

    #[test]
    fn reject_width_window_alignment_and_control_aliases_before_writing() {
        let l = EXAMPLE;
        for count in [0, 1025, u32::MAX] {
            reject(Launch { count, ..l });
        }
        for invalid in [0, 1, PAGE + 3, 0xfe00_0000, 0xffff_f000, 1 << 49, u64::MAX] {
            reject(Launch { code: invalid, ..l });
            reject(Launch {
                constants: invalid,
                ..l
            });
            reject(Launch { qmd: invalid, ..l });
            reject(Launch {
                signal: invalid,
                ..l
            });
            reject(Launch { src: invalid, ..l });
            reject(Launch { dst: invalid, ..l });
        }
        reject(Launch { qmd: 1 << 40, ..l });
        reject(Launch {
            signal: 1 << 40,
            ..l
        });
        for page in [l.code, l.constants, l.qmd, l.signal] {
            reject(Launch { src: page + 4, ..l });
            reject(Launch { dst: page + 4, ..l });
        }
        reject(Launch {
            code: l.constants,
            ..l
        });
        reject(Launch {
            code: l.signal,
            ..l
        });
        reject(Launch { code: l.qmd, ..l });
        reject(Launch {
            constants: l.qmd,
            ..l
        });
        reject(Launch {
            constants: l.signal,
            ..l
        });
        reject(Launch { qmd: l.signal, ..l });
    }
}
