//! OpenCL 1.2 ICD. One context and one in-order queue per selected GPU.
//! GPU indices are local to this backend, not CUDA ordinals.
use libloading::Library;
use std::ffi::{c_char, c_void};
use std::mem::{size_of, size_of_val};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
type ContextNotify = unsafe extern "system" fn(*const c_char, *const c_void, usize, Handle);
type BuildNotify = unsafe extern "system" fn(Handle, Handle);
type Result<T> = std::result::Result<T, String>;

const CL_DEVICE_TYPE_GPU: u64 = 1 << 2;
const CL_CONTEXT_PLATFORM: isize = 0x1084;
const CL_MEM_READ_WRITE: u64 = 1;
const CL_TRUE: u32 = 1;
const CL_DEVICE_NAME: u32 = 0x102b;
const CL_DEVICE_VENDOR: u32 = 0x102c;
const CL_DRIVER_VERSION: u32 = 0x102d;
const CL_DEVICE_PCI_BUS_INFO_KHR: u32 = 0x410f;
const CL_PROGRAM_BUILD_LOG: u32 = 0x1183;

const SOURCE: &str = r#"
__kernel void step(__global uint *data) {
    uint i = (uint)get_global_id(0);
    data[i] = (data[i] * 1664525u + 1013904223u) ^ i;
}
"#;

fn library() -> Result<Library> {
    // SAFETY: use the OS ICD loader, not a DLL from the working directory.
    #[cfg(windows)]
    unsafe {
        use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library as Dll};
        Dll::load_with_flags("OpenCL.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)
            .map(Into::into)
            .map_err(|e| format!("OpenCL.dll: {e}"))
    }
    #[cfg(not(windows))]
    unsafe {
        Library::new("libOpenCL.so.1").map_err(|e| format!("libOpenCL.so.1: {e}"))
    }
}

// Each name appears exactly once with the ABI from CL/cl.h. Keep the ICD
// loaded for the lifetime of all function pointers and GPU resources.
macro_rules! icd {
    ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
        #[allow(non_snake_case)]
        struct Api {
            $($name: unsafe extern "system" fn($($arg),*) -> $ret,)*
            _library: Library,
        }
        impl Api {
            fn load() -> Result<Self> {
                let library = library()?;
                Ok(Self {
                    $($name: unsafe { *library.get(concat!(stringify!($name), "\0").as_bytes())
                        .map_err(|e| format!("{}: {e}", stringify!($name)))? },)*
                    _library: library,
                })
            }
        }
    };
}

icd! {
    clGetPlatformIDs(u32, *mut Handle, *mut u32) -> i32;
    clGetDeviceIDs(Handle, u64, u32, *mut Handle, *mut u32) -> i32;
    clGetDeviceInfo(Handle, u32, usize, Handle, *mut usize) -> i32;
    clCreateContext(*const isize, u32, *const Handle, Option<ContextNotify>, Handle, *mut i32) -> Handle;
    clCreateCommandQueue(Handle, Handle, u64, *mut i32) -> Handle;
    clCreateBuffer(Handle, u64, usize, Handle, *mut i32) -> Handle;
    clCreateProgramWithSource(Handle, u32, *const *const c_char, *const usize, *mut i32) -> Handle;
    clBuildProgram(Handle, u32, *const Handle, *const c_char, Option<BuildNotify>, Handle) -> i32;
    clGetProgramBuildInfo(Handle, Handle, u32, usize, Handle, *mut usize) -> i32;
    clCreateKernel(Handle, *const c_char, *mut i32) -> Handle;
    clSetKernelArg(Handle, u32, usize, *const c_void) -> i32;
    clEnqueueWriteBuffer(Handle, Handle, u32, usize, usize, *const c_void, u32, *const Handle, *mut Handle) -> i32;
    clEnqueueNDRangeKernel(Handle, Handle, u32, *const usize, *const usize, *const usize, u32, *const Handle, *mut Handle) -> i32;
    clEnqueueReadBuffer(Handle, Handle, u32, usize, usize, Handle, u32, *const Handle, *mut Handle) -> i32;
    clFinish(Handle) -> i32;
    clReleaseMemObject(Handle) -> i32;
    clReleaseKernel(Handle) -> i32;
    clReleaseProgram(Handle) -> i32;
    clReleaseCommandQueue(Handle) -> i32;
    clReleaseContext(Handle) -> i32;
}

fn check(what: &str, rc: i32) -> Result<()> {
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("{what}: OpenCL error {rc}"))
    }
}

fn text_info(query: impl Fn(usize, Handle, *mut usize) -> i32) -> Result<String> {
    let mut len = 0;
    check("OpenCL info size", query(0, null_mut(), &mut len))?;
    if !(1..=1024 * 1024).contains(&len) {
        return Err(format!("invalid OpenCL string length {len}"));
    }
    let mut bytes = vec![0u8; len];
    check(
        "OpenCL info",
        query(len, bytes.as_mut_ptr().cast(), null_mut()),
    )?;
    Ok(String::from_utf8_lossy(&bytes)
        .trim_end_matches('\0')
        .trim()
        .to_owned())
}

impl Api {
    fn gpus(&self) -> Result<Vec<(Handle, Handle)>> {
        let mut count = 0;
        let mut out = Vec::new();
        // SAFETY: two-call enumeration, with each array sized for its count.
        unsafe {
            let rc = (self.clGetPlatformIDs)(0, null_mut(), &mut count);
            if rc == -1001 {
                // CL_PLATFORM_NOT_FOUND_KHR
                return Ok(out);
            }
            check("clGetPlatformIDs", rc)?;
            if count == 0 {
                return Ok(out);
            }
            let mut platforms = vec![null_mut(); count as usize];
            check(
                "clGetPlatformIDs",
                (self.clGetPlatformIDs)(count, platforms.as_mut_ptr(), null_mut()),
            )?;
            for p in platforms.into_iter().filter(|p| !p.is_null()) {
                let mut n = 0;
                let rc = (self.clGetDeviceIDs)(p, CL_DEVICE_TYPE_GPU, 0, null_mut(), &mut n);
                if rc == -1 {
                    // CL_DEVICE_NOT_FOUND
                    continue;
                }
                check("clGetDeviceIDs", rc)?;
                if n == 0 {
                    continue;
                }
                let mut devices = vec![null_mut(); n as usize];
                check(
                    "clGetDeviceIDs",
                    (self.clGetDeviceIDs)(
                        p,
                        CL_DEVICE_TYPE_GPU,
                        n,
                        devices.as_mut_ptr(),
                        null_mut(),
                    ),
                )?;
                out.extend(devices.into_iter().filter(|d| !d.is_null()).map(|d| (p, d)));
            }
        }
        Ok(out)
    }
}

fn pci_address(api: &Api, d: Handle) -> Option<String> {
    // Optional cl_khr_pci_bus_info: four consecutive cl_uint fields.
    let mut ids = [0u32; 4];
    let mut bytes = 0;
    let rc = unsafe {
        (api.clGetDeviceInfo)(
            d,
            CL_DEVICE_PCI_BUS_INFO_KHR,
            size_of_val(&ids),
            ids.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if rc != 0 || bytes != size_of_val(&ids) {
        return None;
    }
    let [domain, bus, device, function] = ids;
    Some(format!("{domain:04x}:{bus:02x}:{device:02x}.{function}"))
}

pub fn devices() -> Result<Vec<String>> {
    let api = Api::load()?;
    api.gpus()?
        .into_iter()
        .map(|(_, d)| {
            let info = |key| {
                text_info(|n, buf, size| unsafe { (api.clGetDeviceInfo)(d, key, n, buf, size) })
            };
            let pci = pci_address(&api, d)
                .map(|p| format!(" pci={p}"))
                .unwrap_or_default();
            Ok(format!(
                "{} {} driver={}{}",
                info(CL_DEVICE_VENDOR)?,
                info(CL_DEVICE_NAME)?,
                info(CL_DRIVER_VERSION)?,
                pci
            ))
        })
        .collect()
}

pub struct Queue {
    api: Api,
    words: usize,
    context: Handle,
    queue: Handle,
    program: Handle,
    kernel: Handle,
    buffer: Handle,
}

impl Queue {
    pub fn new(index: usize, words: usize) -> Result<Self> {
        if !(1..=16_777_216).contains(&words) {
            return Err("OpenCL words must be in 1..=16777216".into());
        }
        let api = Api::load()?;
        let (platform, device) = api
            .gpus()?
            .get(index)
            .copied()
            .ok_or_else(|| format!("OpenCL GPU {index} not found"))?;
        crate::identity::require_pci(pci_address(&api, device).as_deref())?;
        let mut q = Self {
            api,
            words,
            context: null_mut(),
            queue: null_mut(),
            program: null_mut(),
            kernel: null_mut(),
            buffer: null_mut(),
        };
        let a = &q.api;
        let mut rc = 0;
        let properties = [CL_CONTEXT_PLATFORM, platform as isize, 0];
        // SAFETY: platform and device come from the same ICD. Synchronous build
        // and explicit source length. Every acquired handle is owned by q.
        unsafe {
            q.context =
                (a.clCreateContext)(properties.as_ptr(), 1, &device, None, null_mut(), &mut rc);
            check("clCreateContext", rc)?;
            q.queue = (a.clCreateCommandQueue)(q.context, device, 0, &mut rc);
            check("clCreateCommandQueue", rc)?;
            q.program = (a.clCreateProgramWithSource)(
                q.context,
                1,
                &SOURCE.as_ptr().cast(),
                &SOURCE.len(),
                &mut rc,
            );
            check("clCreateProgramWithSource", rc)?;
            rc = (a.clBuildProgram)(q.program, 1, &device, null(), None, null_mut());
            if rc != 0 {
                let log = text_info(|n, buf, size| {
                    (a.clGetProgramBuildInfo)(q.program, device, CL_PROGRAM_BUILD_LOG, n, buf, size)
                })
                .unwrap_or_else(|e| e);
                return Err(format!("clBuildProgram: OpenCL error {rc}: {log}"));
            }
            q.kernel = (a.clCreateKernel)(q.program, c"step".as_ptr(), &mut rc);
            check("clCreateKernel", rc)?;
            q.buffer = (a.clCreateBuffer)(
                q.context,
                CL_MEM_READ_WRITE,
                words * size_of::<u32>(),
                null_mut(),
                &mut rc,
            );
            check("clCreateBuffer", rc)?;
            check(
                "clSetKernelArg",
                (a.clSetKernelArg)(
                    q.kernel,
                    0,
                    size_of::<Handle>(),
                    (&raw const q.buffer).cast(),
                ),
            )?;
        }
        Ok(q)
    }

    pub fn run(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        if data.len() != self.words || !(1..=4096).contains(&steps) {
            return Err(format!(
                "OpenCL expected {} words and 1..=4096 steps",
                self.words
            ));
        }
        let a = &self.api;
        let bytes = size_of_val(data);
        // SAFETY: both copies block, so the ICD never retains a pointer to
        // data after the call. The NDRange exactly matches buffer capacity.
        unsafe {
            check(
                "clEnqueueWriteBuffer",
                (a.clEnqueueWriteBuffer)(
                    self.queue,
                    self.buffer,
                    CL_TRUE,
                    0,
                    bytes,
                    data.as_ptr().cast(),
                    0,
                    null(),
                    null_mut(),
                ),
            )?;
            for _ in 0..steps {
                check(
                    "clEnqueueNDRangeKernel",
                    (a.clEnqueueNDRangeKernel)(
                        self.queue,
                        self.kernel,
                        1,
                        null(),
                        &self.words,
                        null(),
                        0,
                        null(),
                        null_mut(),
                    ),
                )?;
            }
            check(
                "clEnqueueReadBuffer",
                (a.clEnqueueReadBuffer)(
                    self.queue,
                    self.buffer,
                    CL_TRUE,
                    0,
                    bytes,
                    data.as_mut_ptr().cast(),
                    0,
                    null(),
                    null_mut(),
                ),
            )
        }
    }
}

impl crate::ComputeQueue for Queue {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        self.run(data, steps)
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: includes partially initialized queues after construction errors.
        let a = &self.api;
        unsafe {
            if !self.queue.is_null() {
                (a.clFinish)(self.queue);
            }
            for (handle, release) in [
                (self.kernel, a.clReleaseKernel),
                (self.program, a.clReleaseProgram),
                (self.buffer, a.clReleaseMemObject),
                (self.queue, a.clReleaseCommandQueue),
                (self.context, a.clReleaseContext),
            ] {
                if !handle.is_null() {
                    release(handle);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_bad_sizes_before_loading_driver() {
        for words in [0, 16_777_217, usize::MAX] {
            let Err(err) = Queue::new(0, words) else {
                panic!("invalid size accepted")
            };
            assert!(err.contains("words"));
        }
    }
}
