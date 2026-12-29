//! Compute queues. CUDA/OpenCL execute through the installed vendor driver.
//! The standalone GCL6 Linux guest client exposes a separate copy queue.
#[cfg(not(target_pointer_width = "64"))]
compile_error!("Only 64-bit hosts are supported");
pub mod amd;
#[path = "../kernel/amd_gfx.rs"]
pub mod amd_gfx;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod amdgpu;
pub mod bench;
pub mod cuda;
pub mod driver;
pub mod driver_cli;
pub mod fabric;
mod identity;
pub mod intel;
#[path = "../kernel/intel_xe.rs"]
pub mod intel_xe;
pub mod media_asic;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod native_queue;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod nouveau;
pub mod opencl;
#[cfg(target_os = "linux")]
pub mod pci;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod persistent;
pub mod pipe;
pub mod scheduler;
mod transfer;
pub mod vendor_hal;
pub mod vulkan;

/// One upload, ordered in-place dispatches, one completed readback.
pub trait ComputeQueue {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<(), String>;

    /// Advertise a single queue submission for multiple independent inputs.
    /// The pool checks this on the owning thread before assigning any work.
    fn supports_batch(&self) -> bool {
        false
    }

    /// Complete all jobs in one call. Queues without native multi-job
    /// support never reserve a group or emulate it with serial submissions.
    fn execute_batch(&mut self, jobs: &mut [Vec<u32>], steps: u32) -> Result<(), String> {
        match jobs {
            [data] => self.execute(data, steps),
            _ => Err("this queue supports only single-job submissions".into()),
        }
    }
}

pub fn input(words: usize, seed: u32) -> Vec<u32> {
    (0..words)
        .map(|i| (i as u32).wrapping_mul(0x9e37_79b9) ^ seed)
        .collect()
}

/// Independent scalar reference. Never used as a GPU fallback.
pub fn reference(data: &mut [u32], steps: u32) {
    for (i, x) in data.iter_mut().enumerate() {
        for _ in 0..steps {
            *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ i as u32;
        }
    }
}

pub fn validate(got: &[u32], expected: &[u32]) -> Result<(), String> {
    if got.is_empty() || got.len() != expected.len() {
        return Err(format!(
            "invalid readback length {} (expected {})",
            got.len(),
            expected.len()
        ));
    }
    if let Some(i) = got.iter().zip(expected).position(|(a, b)| a != b) {
        return Err(format!(
            "word {i}: got {:08x}, expected {:08x}",
            got[i], expected[i]
        ));
    }
    Ok(())
}
