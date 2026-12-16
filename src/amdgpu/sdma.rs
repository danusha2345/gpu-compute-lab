//! One fixed SDMA IB per wave. All addresses are GPU virtual addresses
//! within two disjoint BOs supplied by the private amdgpu session.
use crate::transfer::{DST_BACK, FRAME, GUARD, LENGTH, SRC_BACK, WAVES, Wave, plan};

pub(super) const BO_SIZE: usize = 65536;
const INPUT: usize = 8192;
const SEED: usize = 12288;
const OUTPUT: usize = 16384;
const SRC: usize = 8192 - SRC_BACK;
const DST: usize = 24576 - DST_BACK;
const PACKETS: usize = plan::BATCH + 3;
const IB_WORDS: usize = (PACKETS * 8).next_multiple_of(64);

const _: () = {
    assert!(IB_WORDS * 4 <= INPUT && INPUT + FRAME <= SEED);
    assert!(SEED + FRAME <= OUTPUT && OUTPUT + FRAME <= BO_SIZE);
    assert!(SRC + FRAME <= DST - 4 && DST - 4 + FRAME <= BO_SIZE);
    assert!(FRAME <= 4096 && FRAME.is_multiple_of(4));
    assert!(plan::STRIDE as usize >= LENGTH + 8 && plan::STRIDE.is_multiple_of(4));
    assert!(LENGTH > 0 && LENGTH.is_multiple_of(4));
};

// Linux d74658b96e25, drivers/gpu/drm/amd/amdgpu/amdgpu_discovery.c
// (amdgpu_discovery_set_sdma_ip_blocks) and sdma_v{4_0,4_4_2,5_0,5_2,
// 6_0,7_1}.c (*_emit_copy_buffer, unencrypted defaults). SDMA 7.0 uses a
// different cache-policy packet. Pre-4.0 encodes byte counts differently.
pub(super) fn supported(major: u32, minor: u32) -> bool {
    matches!(
        (major, minor),
        (4, 0..=2 | 4) | (5, 0 | 2) | (6, 0 | 1 | 4) | (7, 1)
    )
}

fn valid_base(va: u64) -> bool {
    // Deliberately restricted to the low canonical half of a 48-bit VA.
    va != 0 && va.is_multiple_of(4096) && va <= (1 << 47) - BO_SIZE as u64
}

// navi10_sdma_pkt_open.h: COPY=1, sub-op LINEAR=0, byte count minus
// one, no swapping, source lo/hi, destination lo/hi. Unencrypted only.
// Mesa ac_cmdbuf_sdma.c::ac_emit_sdma_nop uses a zero NOP to drain
// pending copies. Place it after every packet, including the readback.
fn copy(src: u64, dst: u64, bytes: usize) -> [u32; 8] {
    [
        1,
        bytes as u32 - 1,
        0,
        src as u32,
        (src >> 32) as u32,
        dst as u32,
        (dst >> 32) as u32,
        0,
    ]
}

pub(super) fn prepare(
    major: u32,
    minor: u32,
    host_va: u64,
    vram_va: u64,
    wave: usize,
    host: &mut [u32],
) -> Result<usize, String> {
    if !supported(major, minor) {
        return Err(format!("unsupported SDMA packet version {major}.{minor}"));
    }
    if !valid_base(host_va) || !valid_base(vram_va) || host_va.abs_diff(vram_va) < BO_SIZE as u64 {
        return Err("invalid SDMA BO ranges".into());
    }
    if wave >= WAVES || host.len() != BO_SIZE / 4 {
        return Err("invalid SDMA wave or staging buffer size".into());
    }
    let frame = Wave::new(wave);
    let src = vram_va + SRC as u64;
    let dst = vram_va + DST as u64;
    // The GTT upload fully initializes both VRAM ranges on every wave.
    // Guard word 0 precedes slot 0, so the first payload starts at dst.
    host.fill(0);
    host[INPUT / 4..(INPUT + FRAME) / 4].copy_from_slice(&frame.source);
    host[SEED / 4..(SEED + FRAME) / 4].fill(GUARD);
    for (word, want) in host[OUTPUT / 4..(OUTPUT + FRAME) / 4]
        .iter_mut()
        .zip(frame.expected)
    {
        *word = !want;
    }
    let mut emit = |index: usize, command: [u32; 8]| {
        host[index * 8..index * 8 + 8].copy_from_slice(&command);
    };
    emit(0, copy(host_va + INPUT as u64, src, FRAME));
    emit(1, copy(host_va + SEED as u64, dst - 4, FRAME));
    for (i, delta) in frame.offsets.into_iter().enumerate() {
        emit(i + 2, copy(src + delta as u64, dst + delta as u64, LENGTH));
    }
    emit(PACKETS - 1, copy(dst - 4, host_va + OUTPUT as u64, FRAME));
    // The remaining zero dwords are valid single-word NOPs.
    Ok(IB_WORDS)
}

pub(super) fn verify(wave: usize, host: &[u32]) -> Result<(), String> {
    if wave >= WAVES || host.len() != BO_SIZE / 4 {
        return Err("invalid SDMA readback wave or staging buffer size".into());
    }
    Wave::new(wave).verify(&host[OUTPUT / 4..(OUTPUT + FRAME) / 4])
}

#[cfg(test)]
#[path = "sdma_tests.rs"]
mod tests;
