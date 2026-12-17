// SPDX-License-Identifier: GPL-2.0-only
//! Common workload for the private CE probe and the NVIDIA driver baseline.
//! Single-page streams use job count. Multi-page streams use the exact
//! hardware step and a zero-based sequence number.
const LENGTHS: [usize; 16] = [
    4096, 1, 2, 3, 7, 15, 31, 63, 127, 255, 511, 1023, 2047, 4093, 4095, 4096,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    pub len: usize,
    pub src: usize,
    pub mid: usize,
    pub dst: usize,
}

impl Span {
    /// Every range fits its lane. Steps 27 and 29 must submit the same
    /// packets, with only the backing-page order changed in the PTEs.
    pub fn wide(step: usize, seq: usize) -> Option<Self> {
        const EDGES: [usize; 16] = [
            1, 2, 3, 7, 15, 31, 63, 127, 255, 511, 1023, 2047, 4095, 4096, 4097, 8192,
        ];
        const SCATTER: [usize; 16] = [
            4097, 4098, 5119, 8191, 8192, 8193, 12287, 12288, 16383, 16384, 16385, 24577, 32767,
            32768, 65535, 65536,
        ];
        let (len, src, mid, dst) = match step {
            25 if seq == 0 => (4097, 1, 3, 17),
            25 if seq == 1 => (4097, 4095, 4094, 4093),
            26 => {
                let len = *EDGES.get(seq)?;
                let room = 8192 - len;
                (len, room.min(4095), room.min(4094), room.min(4093))
            }
            27 | 29 if seq < 128 => (65536, 0, 0, 0),
            30 if seq < 4 => (8192, 0, 0, 0),
            31 if seq < 16 => (8192, 0, 0, 0),
            32 if seq < 1040 => (8192, 0, 0, 0),
            28 if seq < 1040 => {
                let len = SCATTER[seq & 15];
                let room = 65537 - len;
                (
                    len,
                    (seq * 137 + 4095).checked_rem(room)?,
                    (seq * 307 + 4094).checked_rem(room)?,
                    (seq * 493 + 4093).checked_rem(room)?,
                )
            }
            _ => return None,
        };
        Some(Self { len, src, mid, dst })
    }

    pub fn new(jobs: usize, seq: usize) -> Self {
        let len = if jobs == 2 { 4096 } else { LENGTHS[seq & 15] };
        let space = 4097 - len;
        Self {
            len,
            src: (seq * 37 + 1) % space,
            mid: (seq * 43 + 5) % space,
            dst: (seq * 71 + 3) % space,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wide_budgets_crossings_and_limits() {
        for (step, jobs, bytes, capacity, crossings) in [
            (25, 2, 8194, 8192, [2; 3]),
            (26, 16, 24565, 8192, [15, 14, 13]),
            (27, 128, 8388608, 65536, [128; 3]),
            (28, 1040, 21632000, 65536, [1040; 3]),
            (29, 128, 8388608, 65536, [128; 3]),
            (30, 4, 32768, 8192, [4; 3]),
            (31, 16, 131072, 8192, [16; 3]),
            (32, 1040, 8519680, 8192, [1040; 3]),
        ] {
            let mut sum = 0;
            let mut count = [0; 3];
            for seq in 0..jobs {
                let s = Span::wide(step, seq).unwrap();
                for (i, start) in [s.src, s.mid, s.dst].into_iter().enumerate() {
                    assert!(s.len > 0 && start + s.len <= capacity);
                    count[i] += usize::from(start % 4096 + s.len > 4096);
                }
                sum += s.len;
            }
            assert_eq!((sum, count), (bytes, crossings));
            assert!(Span::wide(step, jobs).is_none());
            assert!(Span::wide(step, usize::MAX).is_none());
        }
        assert!(Span::wide(24, 0).is_none());
        assert!(Span::wide(33, 0).is_none());
    }

    #[test]
    fn both_paths_have_identical_byte_budgets_and_full_final_readback() {
        for (jobs, bytes) in [(2, 8192), (16, 20465), (1040, 1330225)] {
            let mut total = 0;
            for seq in 0..jobs {
                let s = Span::new(jobs, seq);
                assert!(s.len > 0 && s.src.max(s.mid).max(s.dst) + s.len <= 4096);
                if seq == 0 || seq + 1 == jobs {
                    assert_eq!(
                        s,
                        Span {
                            len: 4096,
                            src: 0,
                            mid: 0,
                            dst: 0
                        }
                    );
                }
                total += s.len;
            }
            assert_eq!(total, bytes);
        }
    }
}
