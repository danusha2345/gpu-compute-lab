// SPDX-License-Identifier: GPL-2.0-only
//! Common workload for the private CE probe and the NVIDIA driver baseline.
//! The caller selects a validated profile (2, 16, 1040) and a zero-based
//! sequence number. Every span fits in one page, including its byte offset.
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
