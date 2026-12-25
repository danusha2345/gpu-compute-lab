//! Explicitly selected, limited compute ABI. No global registration, implicit
//! device selection, or calls into an OpenCL / CUDA runtime.
mod cpu;
mod cuda;
mod kmd;
mod opencl;
mod placement;
mod transport;
mod um_ring;
mod vk;

use std::sync::{Arc, Mutex, OnceLock};
use transport::{Request, Route, Transport};

type Shared = Arc<Mutex<Transport>>;
struct Device {
    request: Request,
    actual: Route,
    engine: Shared,
}
static DEVICE: OnceLock<Result<Device, String>> = OnceLock::new();

fn initialize() -> Result<Device, String> {
    let trace = std::env::var("GCL_TRACE_TRANSPORT").as_deref() == Ok("1");
    let request = Request::read().inspect_err(|e| {
        eprintln!("GCL_TRANSPORT actual=NONE status=INVALID reason={e:?}");
    })?;
    let name = request.route.name();
    let engine = request.open(trace).inspect_err(|e| {
        eprintln!(
            "GCL_TRANSPORT requested={name} actual=NONE target={} status=UNAVAILABLE reason={e:?}",
            request.target
        );
    })?;
    let actual = engine.route();
    if actual != request.route {
        return Err("transport mismatch".into());
    }
    if trace || std::env::var_os("GCL_TRANSPORT").is_some() {
        eprintln!(
            "GCL_TRANSPORT requested={name} actual={} target={} pid={} status=READY",
            actual.name(),
            request.target,
            std::process::id()
        );
    }
    Ok(Device {
        request,
        actual,
        engine: Arc::new(Mutex::new(engine)),
    })
}

fn device() -> Result<&'static Device, String> {
    let found = DEVICE
        .get_or_init(initialize)
        .as_ref()
        .map_err(Clone::clone)?;
    if Request::read()? != found.request {
        return Err("transport or PCI changed during the session".into());
    }
    Ok(found)
}
fn selected() -> Result<String, String> {
    device().map(|d| d.request.target.clone())
}
fn active_route() -> Result<Route, String> {
    device().map(|d| d.actual)
}
fn engine() -> Result<Shared, String> {
    device().map(|d| d.engine.clone())
}
fn gpu_engine() -> Result<Shared, String> {
    let d = device()?;
    if d.actual == Route::Cpu {
        return Err("cpu-test is an OpenCL CPU only".into());
    }
    Ok(d.engine.clone())
}

/// Initialize the explicitly requested transport and return the actual route.
/// 0 unavailable, 1 system Vulkan, 2 GCL KMD, 3 OpenCL CPU test.
#[unsafe(no_mangle)]
pub extern "system" fn gclTransportV1() -> u32 {
    std::panic::catch_unwind(|| device().map_or(0, |d| d.actual as u32)).unwrap_or(0)
}

/// Optional diagnostic extension. Counts all successful queue submissions
/// in this process, including transfers. Never initializes a GPU on query.
/// u64::MAX indicates an uninitialized or unavailable arena.
#[unsafe(no_mangle)]
pub extern "system" fn gclQueueSubmissions() -> u64 {
    std::panic::catch_unwind(|| {
        let d = DEVICE.get()?.as_ref().ok()?;
        Some(d.engine.lock().ok()?.submissions())
    })
    .ok()
    .flatten()
    .unwrap_or(u64::MAX)
}
