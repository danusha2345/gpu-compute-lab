//! CUDA Driver API, no CUDA runtime or SDK link dependency.
use crate::ComputeQueue;
use libloading::Library;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{self, null_mut};

type H = *mut c_void;
type Result<T> = std::result::Result<T, String>;
const BLOCK: u32 = 256;

macro_rules! driver {
    ($($(#[$meta:meta])* $name:ident($($arg:ty),*);)*) => {
        #[allow(non_snake_case)]
        struct Api {
            $($(#[$meta])* $name: unsafe extern "system" fn($($arg),*)->i32,)*
            _lib:Library,
        }
        impl Api {
            fn load() -> Result<Self> {
                // SAFETY: system driver library, signatures from cuda.h. Keep it
                // alive for every function pointer and handle obtained from it.
                #[cfg(windows)]
                let lib:Library=unsafe {
                    use libloading::os::windows::{Library as Dll,LOAD_LIBRARY_SEARCH_SYSTEM32};
                    Dll::load_with_flags("nvcuda.dll",LOAD_LIBRARY_SEARCH_SYSTEM32)
                        .map_err(|e| format!("nvcuda.dll: {e}"))?.into()
                };
                #[cfg(not(windows))]
                let lib=unsafe {Library::new("libcuda.so.1").map_err(|e|format!("libcuda: {e}"))?};
                let api=Self {
                    $($(#[$meta])* $name: unsafe{*lib.get(concat!(stringify!($name),"\0").as_bytes())
                        .map_err(|e|format!("{}: {e}", stringify!($name)))?},)*
                    _lib:lib,
                };
                api.check("cuInit",unsafe{(api.cuInit)(0)})?;
                Ok(api)
            }
        }
    }
}

driver! {
    cuInit(u32);
    cuGetErrorName(i32,*mut *const c_char);
    cuDriverGetVersion(*mut i32);
    cuDeviceGetCount(*mut i32);
    cuDeviceGet(*mut i32,i32);
    cuDeviceGetName(*mut c_char,i32,i32);
    cuDeviceGetPCIBusId(*mut c_char,i32,i32);
    #[cfg(windows)]
    cuDeviceGetLuid(*mut c_char,*mut u32,i32);
    cuCtxCreate_v2(*mut H,u32,i32);
    cuCtxDestroy_v2(H);
    cuCtxPopCurrent_v2(*mut H);
    cuCtxPushCurrent_v2(H);
    cuStreamCreate(*mut H,u32);
    cuStreamDestroy_v2(H);
    cuStreamSynchronize(H);
    cuModuleLoadData(*mut H,*const c_void);
    cuModuleGetFunction(*mut H,H,*const c_char);
    cuMemAlloc_v2(*mut u64,usize);
    cuMemHostAlloc(*mut H,usize,u32);
    cuMemFreeHost(H);
    cuMemcpyHtoDAsync_v2(u64,*const c_void,usize,H);
    cuMemcpyDtoHAsync_v2(H,u64,usize,H);
    cuLaunchKernel(H,u32,u32,u32,u32,u32,u32,u32,H,*mut H,*mut H);
    cuStreamBeginCapture_v2(H,i32);
    cuStreamEndCapture(H,*mut H);
    cuGraphInstantiateWithFlags(*mut H,H,u64);
    cuGraphLaunch(H,H);
    cuGraphDestroy(H);
    cuGraphExecDestroy(H);
    cuEventCreate(*mut H,u32);
    cuEventRecord(H,H);
    cuEventElapsedTime(*mut f32,H,H);
}
macro_rules! call {
    ($a:expr,$name:ident($($arg:expr),*)) => {
        $a.check(stringify!($name),unsafe{($a.$name)($($arg),*)})
    };
}

pub mod peer;
pub mod timeline;
pub mod vmm;

impl Api {
    fn check(&self, name: &str, rc: i32) -> Result<()> {
        if rc == 0 {
            return Ok(());
        }
        let mut message = ptr::null();
        // SAFETY: static string owned by libcuda on success.
        let error = unsafe {
            if (self.cuGetErrorName)(rc, &mut message) == 0 && !message.is_null() {
                CStr::from_ptr(message).to_string_lossy()
            } else {
                "unknown".into()
            }
        };
        Err(format!("{name}: {error} ({rc})"))
    }

    fn device(&self, index: usize) -> Result<(i32, String, String)> {
        let mut d = 0;
        let mut pci = [0 as c_char; 32];
        let mut name = [0 as c_char; 256];
        let mut version = 0;
        call!(
            self,
            cuDeviceGet(
                &mut d,
                index.try_into().map_err(|_| "GPU index out of range")?
            )
        )?;
        call!(
            self,
            cuDeviceGetPCIBusId(pci.as_mut_ptr(), pci.len() as i32, d)
        )?;
        call!(
            self,
            cuDeviceGetName(name.as_mut_ptr(), name.len() as i32, d)
        )?;
        call!(self, cuDriverGetVersion(&mut version))?;
        let text = |s: &[c_char]| {
            String::from_utf8_lossy(
                &s.iter()
                    .take_while(|x| **x != 0)
                    .map(|x| *x as u8)
                    .collect::<Vec<_>>(),
            )
            .into_owned()
        };
        Ok((d, text(&pci), format!("{} cuda_api={version}", text(&name))))
    }

    fn verify(&self, dev: i32, pci: &str) -> Result<String> {
        #[cfg(windows)]
        let luid = {
            let mut bytes = [0u8; 8];
            let mut mask = 0;
            call!(
                self,
                cuDeviceGetLuid(bytes.as_mut_ptr().cast(), &mut mask, dev)
            )?;
            Some(bytes)
        };
        #[cfg(not(windows))]
        let luid = {
            let _ = dev;
            None
        };
        crate::identity::verify(pci, luid)
    }
}

pub(crate) fn addresses() -> Result<Vec<Option<String>>> {
    let api = Api::load()?;
    let mut n = 0;
    call!(api, cuDeviceGetCount(&mut n))?;
    (0..n as usize)
        .map(|i| api.device(i).map(|(_, pci, _)| Some(pci)))
        .collect()
}

pub fn devices() -> Result<Vec<String>> {
    let a = Api::load()?;
    let mut n = 0;
    call!(a, cuDeviceGetCount(&mut n))?;
    (0..n as usize)
        .map(|i| {
            let (d, pci, name) = a.device(i)?;
            let state = a
                .verify(d, &pci)
                .unwrap_or_else(|e| format!("unverified: {e}"));
            Ok(format!("{name} pci={pci} {state}"))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Direct,
    Graph,
}

/// An isolated context with a fixed allocation and a single cached graph.
/// Raw handles intentionally keep the queue local to its owning thread.
pub struct Queue {
    api: Api,
    ctx: H,
    stream: H,
    start: H,
    end: H,
    func: H,
    host: H,
    buffer: u64,
    words: u32,
    graph: H,
    captured: u32,
    mode: Mode,
    device_ms: Option<f32>,
    poisoned: bool,
    pub adapter: String,
}

struct Current<'a>(&'a Api);
impl Drop for Current<'_> {
    fn drop(&mut self) {
        let mut previous = null_mut();
        // SAFETY: scoped to exactly one successful push or context creation.
        unsafe {
            (self.0.cuCtxPopCurrent_v2)(&mut previous);
        }
    }
}

impl Queue {
    pub fn new(index: usize, words: usize, mode: Mode) -> Result<Self> {
        Self::pinned(index, words, mode, None)
    }

    pub(crate) fn pinned(
        index: usize,
        words: usize,
        mode: Mode,
        pin: Option<&str>,
    ) -> Result<Self> {
        // SAFETY: bundled kernel checks n and has the specified ABI.
        unsafe {
            Self::load_ptx(
                index,
                words,
                mode,
                CStr::from_bytes_with_nul(concat!(include_str!("step.ptx"), "\0").as_bytes())
                    .unwrap(),
                pin,
            )
        }
    }

    /// Load a trusted caller-provided kernel instead of the test workload.
    /// # Safety
    /// PTX must expose step(u64 data, u32 n), use 256-thread 1D blocks, guard
    /// the tail, terminate and access only the n allocated u32 elements in place.
    pub unsafe fn with_ptx(index: usize, words: usize, mode: Mode, ptx: &CStr) -> Result<Self> {
        // SAFETY: forwarded with the same PTX preconditions as above.
        unsafe { Self::load_ptx(index, words, mode, ptx, None) }
    }

    pub(crate) unsafe fn load_ptx(
        index: usize,
        words: usize,
        mode: Mode,
        ptx: &CStr,
        pin: Option<&str>,
    ) -> Result<Self> {
        if !(1..=16_777_216).contains(&words) {
            return Err("words must be in 1..=16777216".into());
        }
        let api = Api::load()?;
        let (dev, pci, name) = api.device(index)?;
        if let Some(request) = pin {
            crate::identity::check_pin(request, Some(&pci))?;
        }
        crate::identity::require_pci(Some(&pci))?;
        let adapter = format!("{name} {}", api.verify(dev, &pci)?);
        let mut q = Self {
            api,
            ctx: null_mut(),
            stream: null_mut(),
            start: null_mut(),
            end: null_mut(),
            func: null_mut(),
            host: null_mut(),
            buffer: 0,
            words: words as u32,
            graph: null_mut(),
            captured: 0,
            mode,
            device_ms: None,
            poisoned: false,
            adapter,
        };
        let a = &q.api;
        let mut module = null_mut();
        call!(a, cuCtxCreate_v2(&mut q.ctx, 0, dev))?;
        let scope = Current(a);
        call!(a, cuStreamCreate(&mut q.stream, 1))?;
        call!(a, cuModuleLoadData(&mut module, ptx.as_ptr().cast()))?;
        call!(
            a,
            cuModuleGetFunction(&mut q.func, module, c"step".as_ptr())
        )?;
        call!(a, cuMemAlloc_v2(&mut q.buffer, words * 4))?;
        call!(a, cuMemHostAlloc(&mut q.host, words * 4, 0))?;
        call!(a, cuEventCreate(&mut q.start, 0))?;
        call!(a, cuEventCreate(&mut q.end, 0))?;
        drop(scope);
        Ok(q)
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }
    pub fn device_ms(&self) -> Option<f32> {
        self.device_ms
    }

    fn launch(&self, steps: u32) -> Result<()> {
        let mut buffer = self.buffer;
        let mut count = self.words;
        let mut args = [
            ptr::from_mut(&mut buffer).cast(),
            ptr::from_mut(&mut count).cast(),
        ];
        for _ in 0..steps {
            call!(
                self.api,
                cuLaunchKernel(
                    self.func,
                    count.div_ceil(BLOCK),
                    1,
                    1,
                    BLOCK,
                    1,
                    1,
                    0,
                    self.stream,
                    args.as_mut_ptr(),
                    null_mut()
                )
            )?;
        }
        Ok(())
    }

    fn prepare(&mut self, steps: u32) -> Result<()> {
        if self.mode != Mode::Graph || self.captured == steps {
            return Ok(());
        }
        let a = &self.api;
        if !self.graph.is_null() {
            call!(a, cuGraphExecDestroy(self.graph))?;
            self.graph = null_mut();
            self.captured = 0;
        }
        // Thread-local capture. Always end a started capture even if launch fails.
        call!(a, cuStreamBeginCapture_v2(self.stream, 1))?;
        let launches = self.launch(steps);
        let mut graph = null_mut();
        let end = call!(a, cuStreamEndCapture(self.stream, &mut graph));
        let result = launches
            .and(end)
            .and_then(|()| call!(a, cuGraphInstantiateWithFlags(&mut self.graph, graph, 0)));
        if !graph.is_null() {
            call!(a, cuGraphDestroy(graph))?;
        }
        result?;
        self.captured = steps;
        Ok(())
    }

    fn submit(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        self.prepare(steps)?;
        let a = &self.api;
        let n = std::mem::size_of_val(data);
        // SAFETY: sizes were checked. Host memory is queue-owned and pinned,
        // so even a failed asynchronous submission cannot retain a Rust slice.
        unsafe { ptr::copy_nonoverlapping(data.as_ptr(), self.host.cast(), data.len()) };
        call!(
            a,
            cuMemcpyHtoDAsync_v2(self.buffer, self.host, n, self.stream)
        )?;
        call!(a, cuEventRecord(self.start, self.stream))?;
        match self.mode {
            Mode::Direct => self.launch(steps)?,
            Mode::Graph => call!(a, cuGraphLaunch(self.graph, self.stream))?,
        }
        call!(a, cuEventRecord(self.end, self.stream))?;
        call!(
            a,
            cuMemcpyDtoHAsync_v2(self.host, self.buffer, n, self.stream)
        )?;
        call!(a, cuStreamSynchronize(self.stream))?;
        let mut ms = 0.0;
        call!(a, cuEventElapsedTime(&mut ms, self.start, self.end))?;
        self.device_ms = Some(ms);
        unsafe { ptr::copy_nonoverlapping(self.host.cast(), data.as_mut_ptr(), data.len()) };
        Ok(())
    }
}

impl ComputeQueue for Queue {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        self.device_ms = None;
        if self.poisoned {
            return Err("discard queue after previous driver failure".into());
        }
        if data.len() != self.words as usize || !(1..=4096).contains(&steps) {
            return Err("wrong buffer length or steps outside 1..=4096".into());
        }
        call!(self.api, cuCtxPushCurrent_v2(self.ctx))?;
        self.poisoned = true;
        let result = self.submit(data, steps);
        let mut popped = null_mut();
        let pop = call!(self.api, cuCtxPopCurrent_v2(&mut popped));
        result?;
        pop?;
        self.poisoned = false;
        Ok(())
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        if self.ctx.is_null() {
            return;
        }
        let a = &self.api;
        // SAFETY: destroy only our private context, never the application's
        // primary context. Context teardown frees its modules, events and VRAM.
        unsafe {
            if (a.cuCtxPushCurrent_v2)(self.ctx) == 0 {
                let _scope = Current(a);
                if !self.stream.is_null() {
                    (a.cuStreamSynchronize)(self.stream);
                }
                if !self.graph.is_null() {
                    (a.cuGraphExecDestroy)(self.graph);
                }
                if !self.stream.is_null() {
                    (a.cuStreamDestroy_v2)(self.stream);
                }
                if !self.host.is_null() {
                    (a.cuMemFreeHost)(self.host);
                }
            }
            (a.cuCtxDestroy_v2)(self.ctx);
        }
    }
}
