//! Main-level, unconditional pushbuffer fetch for NVIDIA C46F and C56F.
//! Layout: NVIDIA open-gpu-kernel-modules, src/common/sdk/nvidia/inc/class/
//! clc46f.h and clc56f.h (GP_ENTRY0/GP_ENTRY1). Turing uses C46F, Ampere and
//! Ada use C56F. Do not use this for Hopper's segmented addressing.

const VA_END: u64 = 1 << 40;
const LENGTH_END: u32 = 1 << 21;

/// Encode the two little-endian GPFIFO words as one integer. Store it with
/// to_le_bytes(). This checks representability, not ownership or residency.
/// The caller must keep the entire GPU virtual range mapped until completion.
pub fn encode(address: u64, bytes: u32, wait: bool) -> Option<u64> {
    if address & 3 != 0 || bytes & 3 != 0 {
        return None;
    }
    let words = bytes / 4;
    if words == 0 || words >= LENGTH_END || address.checked_add(u64::from(bytes))? > VA_END {
        return None;
    }
    // Bits 40 and 41 stay zero. No privileged or subroutine encoding.
    Some(address | (u64::from(words) << 42) | (u64::from(wait) << 63))
}
