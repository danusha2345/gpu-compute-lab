//! Shared, allocation-free workload for the CPU channel and CUDA VMM probes.
//! Each endpoint crosses a different mapping boundary on slot zero.
pub const SRC_BACK: u64 = 128;
pub const DST_BACK: u64 = 192;
pub const LENGTH: u32 = 384;
pub const STRIDE: u32 = LENGTH + 16;
pub const GUARD: u32 = 0x3157_8ace;
pub const SLOTS: usize = 8;
pub const BATCH: usize = 6;
pub const WAVES: usize = 3;
pub const START: u64 = u32::MAX as u64 - 1;
pub const PAYLOAD_BYTES: u32 = WAVES as u32 * BATCH as u32 * LENGTH;

pub fn transfer(wave: usize, position: usize) -> (u32, u64) {
    let prev = START + (wave * BATCH + position) as u64;
    ((prev % SLOTS as u64) as u32, prev + 1)
}

pub fn value(sequence: u64, word: u32) -> u32 {
    (sequence as u32).wrapping_mul(0x0819_0155) ^ word ^ 0xabba_cafe
}
