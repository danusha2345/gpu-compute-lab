//! Explicitly selected, limited compute ABI. No global registration, implicit
//! device selection, or calls into an OpenCL / CUDA runtime.
mod cuda;
mod opencl;
mod placement;
mod vk;

use gpu_compute_lab::{
    driver::{Adapter, Backend},
    vulkan::Arena,
};
use std::sync::{Arc, Mutex, OnceLock};

type Shared = Arc<Mutex<Arena>>;
static DEVICE: OnceLock<Result<(String, Shared), String>> = OnceLock::new();

fn device() -> Result<&'static (String, Shared), String> {
    let pin = std::env::var("GCL_REQUIRE_PCI").map_err(|_| "GCL_REQUIRE_PCI is required")?;
    let result = DEVICE.get_or_init(|| {
        let a = Adapter::select(&pin, Some(Backend::Vulkan))?;
        let arena = Arena::open(a.pci())?;
        Ok((a.pci().to_owned(), Arc::new(Mutex::new(arena))))
    });
    let found = result.as_ref().map_err(Clone::clone)?;
    if !pin.eq_ignore_ascii_case(&found.0) && !pin.eq_ignore_ascii_case(&format!("0000{}", found.0))
    {
        return Err("GCL_REQUIRE_PCI changed during the session".into());
    }
    Ok(found)
}
fn selected() -> Result<String, String> {
    device().map(|(pci, _)| pci.clone())
}
fn engine() -> Result<Shared, String> {
    device().map(|(_, a)| a.clone())
}

/// Optional diagnostic extension. Counts all successful queue submissions
/// in this process, including transfers. Never initializes a GPU on query.
/// u64::MAX indicates an uninitialized or unavailable arena.
#[unsafe(no_mangle)]
pub extern "system" fn gclQueueSubmissions() -> u64 {
    std::panic::catch_unwind(|| {
        let (_, arena) = DEVICE.get()?.as_ref().ok()?;
        Some(arena.lock().ok()?.submissions())
    })
    .ok()
    .flatten()
    .unwrap_or(u64::MAX)
}
