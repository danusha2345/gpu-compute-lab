//! Periodic 640x360 RGBA8 foreground. Precompute a short clip once.
use super::Result;
use gpu_compute_lab::vulkan::Arena;
use std::time::Instant;

const W: usize = 640;
const H: usize = 360;
const PIXELS: usize = W * H;

fn image(seed: usize) -> Vec<u8> {
    let mut rng = 0x1eaf_0000u32 + seed as u32;
    let mut bytes = vec![0; 4 * PIXELS];
    for px in bytes.as_chunks_mut::<4>().0 {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        *px = rng.to_le_bytes();
    }
    bytes
}

fn reference(input: &[u8]) -> Vec<u8> {
    let mut out = input.to_vec();
    for (i, rgba) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % W, i / W);
        let mut sums = [0u16; 3];
        for row in [y.saturating_sub(1), y, (y + 1).min(H - 1)] {
            for col in [x.saturating_sub(1), x, (x + 1).min(W - 1)] {
                for (c, v) in sums.iter_mut().enumerate() {
                    *v += u16::from(input[4 * (row * W + col) + c]);
                }
            }
        }
        rgba[..3].copy_from_slice(&sums.map(|s| ((s + 4) / 9) as u8));
    }
    out
}

pub(super) struct Display {
    arena: Arena,
    kernel: u64,
    buffers: [u64; 3],
    clip: Vec<(Vec<u8>, Vec<u8>)>,
    out: Vec<u8>,
}

impl Display {
    pub(super) fn new(device: &str) -> Result<Self> {
        let mut arena = if device == "--software" {
            Arena::software()?
        } else {
            Arena::open(device)?
        };
        let (chunks, tail) = include_bytes!("../shaders/mixed_blur.spv").as_chunks::<4>();
        if !tail.is_empty() {
            return Err("misaligned blur binary".into());
        }
        let code: Vec<_> = chunks.iter().copied().map(u32::from_le_bytes).collect();
        // SAFETY: validated Vulkan 1.1 mixed_blur kernel, Arena ABI, ID 0.
        // It bounds both axes, clamps neighbours, only writes its own pixel,
        // uses table[0..2] and guards every invocation past the pixel count.
        let kernel = unsafe { arena.create_kernel(&code, 128)? };
        let buffers = [
            arena.alloc(4 * PIXELS)?,
            arena.alloc(4 * PIXELS)?,
            arena.alloc(1024)?,
        ];
        let shape = [(W as u32).to_le_bytes(), (H as u32).to_le_bytes()].concat();
        arena.write(buffers[2], 0, &shape)?;
        let clip = (0..8)
            .map(|i| {
                let data = image(i);
                let blurred = reference(&data);
                (data, blurred)
            })
            .collect();
        Ok(Self {
            arena,
            kernel,
            buffers,
            clip,
            out: vec![0; 4 * PIXELS],
        })
    }

    pub(super) fn render(&mut self, i: usize) -> Result<Instant> {
        let (data, expected) = &self.clip[i % self.clip.len()];
        let before = self.arena.submissions();
        self.arena.write(self.buffers[0], 0, data)?;
        self.arena
            .dispatch(self.kernel, self.buffers, PIXELS as u32)?;
        self.arena.read(self.buffers[1], 0, &mut self.out)?;
        let done = Instant::now();
        if self.arena.submissions() - before != 3 || self.out != *expected {
            return Err(format!("frame {i} submission or pixel mismatch"));
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clamped_corner_and_alpha() {
        let mut input = vec![0; PIXELS * 4];
        input[..4].copy_from_slice(&[255, 0, 1, 77]);
        let out = reference(&input);
        assert_eq!(out[..4], [113, 0, 0, 77]);
        assert_eq!(out[4], 57);
        assert_eq!(out[(W + 1) * 4], 28);
        assert_eq!(out[4 * W - 4], 0);
    }
}
