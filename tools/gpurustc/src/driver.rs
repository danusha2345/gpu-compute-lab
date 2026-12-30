//! Zero link-time CUDA Driver API loader (`nvcuda.dll` on Windows, `libcuda.so.1` on Linux).
//! Works seamlessly on both Native NVIDIA drivers and GCL6 (`3.3.0.0`) PTX->CUBIN JIT.

use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::ptr;

pub type CUresult = c_int;
pub type CUdevice = c_int;
pub type CUcontext = *mut c_void;
pub type CUmodule = *mut c_void;
pub type CUfunction = *mut c_void;
pub type CUdeviceptr = u64;
pub type CUstream = *mut c_void;
pub type CUevent = *mut c_void;

pub const CUDA_SUCCESS: CUresult = 0;

type FnCuInit = unsafe extern "C" fn(flags: c_uint) -> CUresult;
type FnCuDeviceGetCount = unsafe extern "C" fn(count: *mut c_int) -> CUresult;
type FnCuDeviceGet = unsafe extern "C" fn(device: *mut CUdevice, ordinal: c_int) -> CUresult;
type FnCuDeviceGetName =
    unsafe extern "C" fn(name: *mut c_char, len: c_int, dev: CUdevice) -> CUresult;
type FnCuCtxCreateV2 =
    unsafe extern "C" fn(pctx: *mut CUcontext, flags: c_uint, dev: CUdevice) -> CUresult;
type FnCuCtxDestroyV2 = unsafe extern "C" fn(ctx: CUcontext) -> CUresult;
type FnCuCtxSynchronize = unsafe extern "C" fn() -> CUresult;
type FnCuModuleLoadData =
    unsafe extern "C" fn(module: *mut CUmodule, image: *const c_void) -> CUresult;
type FnCuModuleUnload = unsafe extern "C" fn(module: CUmodule) -> CUresult;
type FnCuModuleGetFunction = unsafe extern "C" fn(
    hfunc: *mut CUfunction,
    hmod: CUmodule,
    name: *const c_char,
) -> CUresult;
type FnCuMemAllocV2 = unsafe extern "C" fn(dptr: *mut CUdeviceptr, bytesize: usize) -> CUresult;
type FnCuMemFreeV2 = unsafe extern "C" fn(dptr: CUdeviceptr) -> CUresult;
type FnCuMemcpyHtoDV2 = unsafe extern "C" fn(
    dst_device: CUdeviceptr,
    src_host: *const c_void,
    byte_count: usize,
) -> CUresult;
type FnCuMemcpyDtoHV2 = unsafe extern "C" fn(
    dst_host: *mut c_void,
    src_device: CUdeviceptr,
    byte_count: usize,
) -> CUresult;
type FnCuMemsetD8V2 =
    unsafe extern "C" fn(dst_device: CUdeviceptr, uc: u8, n: usize) -> CUresult;
type FnCuLaunchKernel = unsafe extern "C" fn(
    f: CUfunction,
    grid_dim_x: c_uint,
    grid_dim_y: c_uint,
    grid_dim_z: c_uint,
    block_dim_x: c_uint,
    block_dim_y: c_uint,
    block_dim_z: c_uint,
    shared_mem_bytes: c_uint,
    h_stream: CUstream,
    kernel_params: *mut *mut c_void,
    extra: *mut *mut c_void,
) -> CUresult;
type FnCuEventCreate = unsafe extern "C" fn(ph_event: *mut CUevent, flags: c_uint) -> CUresult;
type FnCuEventDestroyV2 = unsafe extern "C" fn(h_event: CUevent) -> CUresult;
type FnCuEventRecord = unsafe extern "C" fn(h_event: CUevent, h_stream: CUstream) -> CUresult;
type FnCuEventSynchronize = unsafe extern "C" fn(h_event: CUevent) -> CUresult;
type FnCuEventElapsedTime =
    unsafe extern "C" fn(p_ms: *mut f32, h_start: CUevent, h_end: CUevent) -> CUresult;

#[cfg(windows)]
mod dynlib {
    use std::ffi::{c_char, c_void, CString};

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const c_char) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
        fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
    }

    pub struct Lib(*mut c_void);

    impl Lib {
        pub fn open() -> Result<Self, String> {
            let candidates = ["nvcuda.dll"];
            for name in candidates {
                let c = CString::new(name).unwrap();
                let h = unsafe { LoadLibraryA(c.as_ptr()) };
                if !h.is_null() {
                    return Ok(Self(h));
                }
            }
            Err("failed to load nvcuda.dll".to_string())
        }

        pub unsafe fn sym(&self, name: &str) -> Result<*mut c_void, String> {
            let c = CString::new(name).unwrap();
            let p = GetProcAddress(self.0, c.as_ptr());
            if p.is_null() {
                Err(format!("missing CUDA driver symbol: {name}"))
            } else {
                Ok(p)
            }
        }
    }

    impl Drop for Lib {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    FreeLibrary(self.0);
                }
            }
        }
    }
}

#[cfg(unix)]
mod dynlib {
    use std::ffi::{c_char, c_int, c_void, CString};

    const RTLD_LAZY: c_int = 1;

    extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    pub struct Lib(*mut c_void);

    impl Lib {
        pub fn open() -> Result<Self, String> {
            let candidates = ["libcuda.so.1", "libcuda.so"];
            for name in candidates {
                let c = CString::new(name).unwrap();
                let h = unsafe { dlopen(c.as_ptr(), RTLD_LAZY) };
                if !h.is_null() {
                    return Ok(Self(h));
                }
            }
            Err("failed to load libcuda.so.1 / libcuda.so".to_string())
        }

        pub unsafe fn sym(&self, name: &str) -> Result<*mut c_void, String> {
            let c = CString::new(name).unwrap();
            let p = dlsym(self.0, c.as_ptr());
            if p.is_null() {
                Err(format!("missing CUDA driver symbol: {name}"))
            } else {
                Ok(p)
            }
        }
    }

    impl Drop for Lib {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    dlclose(self.0);
                }
            }
        }
    }
}

pub struct CudaApi {
    _lib: dynlib::Lib,
    cu_init: FnCuInit,
    cu_device_get_count: Option<FnCuDeviceGetCount>,
    cu_device_get: FnCuDeviceGet,
    cu_device_get_name: FnCuDeviceGetName,
    cu_ctx_create_v2: FnCuCtxCreateV2,
    cu_ctx_destroy_v2: FnCuCtxDestroyV2,
    cu_ctx_synchronize: FnCuCtxSynchronize,
    cu_module_load_data: FnCuModuleLoadData,
    cu_module_unload: Option<FnCuModuleUnload>,
    cu_module_get_function: FnCuModuleGetFunction,
    cu_mem_alloc_v2: FnCuMemAllocV2,
    cu_mem_free_v2: FnCuMemFreeV2,
    cu_memcpy_htod_v2: FnCuMemcpyHtoDV2,
    cu_memcpy_dtoh_v2: FnCuMemcpyDtoHV2,
    cu_memset_d8_v2: Option<FnCuMemsetD8V2>,
    cu_launch_kernel: FnCuLaunchKernel,
    cu_event_create: Option<FnCuEventCreate>,
    cu_event_destroy_v2: Option<FnCuEventDestroyV2>,
    cu_event_record: Option<FnCuEventRecord>,
    cu_event_synchronize: Option<FnCuEventSynchronize>,
    cu_event_elapsed_time: Option<FnCuEventElapsedTime>,
}

macro_rules! load_req {
    ($lib:expr, $name:expr, $ty:ty) => {
        unsafe { std::mem::transmute::<*mut c_void, $ty>($lib.sym($name)?) }
    };
}

macro_rules! load_opt {
    ($lib:expr, $name:expr, $ty:ty) => {
        unsafe {
            $lib.sym($name)
                .ok()
                .map(|p| std::mem::transmute::<*mut c_void, $ty>(p))
        }
    };
}

impl CudaApi {
    pub fn load() -> Result<Self, String> {
        let lib = dynlib::Lib::open()?;
        Ok(Self {
            cu_init: load_req!(lib, "cuInit", FnCuInit),
            cu_device_get_count: load_opt!(lib, "cuDeviceGetCount", FnCuDeviceGetCount),
            cu_device_get: load_req!(lib, "cuDeviceGet", FnCuDeviceGet),
            cu_device_get_name: load_req!(lib, "cuDeviceGetName", FnCuDeviceGetName),
            cu_ctx_create_v2: load_req!(lib, "cuCtxCreate_v2", FnCuCtxCreateV2),
            cu_ctx_destroy_v2: load_req!(lib, "cuCtxDestroy_v2", FnCuCtxDestroyV2),
            cu_ctx_synchronize: load_req!(lib, "cuCtxSynchronize", FnCuCtxSynchronize),
            cu_module_load_data: load_req!(lib, "cuModuleLoadData", FnCuModuleLoadData),
            cu_module_unload: load_opt!(lib, "cuModuleUnload", FnCuModuleUnload),
            cu_module_get_function: load_req!(lib, "cuModuleGetFunction", FnCuModuleGetFunction),
            cu_mem_alloc_v2: load_req!(lib, "cuMemAlloc_v2", FnCuMemAllocV2),
            cu_mem_free_v2: load_req!(lib, "cuMemFree_v2", FnCuMemFreeV2),
            cu_memcpy_htod_v2: load_req!(lib, "cuMemcpyHtoD_v2", FnCuMemcpyHtoDV2),
            cu_memcpy_dtoh_v2: load_req!(lib, "cuMemcpyDtoH_v2", FnCuMemcpyDtoHV2),
            cu_memset_d8_v2: load_opt!(lib, "cuMemsetD8_v2", FnCuMemsetD8V2),
            cu_launch_kernel: load_req!(lib, "cuLaunchKernel", FnCuLaunchKernel),
            cu_event_create: load_opt!(lib, "cuEventCreate", FnCuEventCreate),
            cu_event_destroy_v2: load_opt!(lib, "cuEventDestroy_v2", FnCuEventDestroyV2),
            cu_event_record: load_opt!(lib, "cuEventRecord", FnCuEventRecord),
            cu_event_synchronize: load_opt!(lib, "cuEventSynchronize", FnCuEventSynchronize),
            cu_event_elapsed_time: load_opt!(lib, "cuEventElapsedTime", FnCuEventElapsedTime),
            _lib: lib,
        })
    }

    pub fn has_events(&self) -> bool {
        self.cu_event_create.is_some()
            && self.cu_event_destroy_v2.is_some()
            && self.cu_event_record.is_some()
            && self.cu_event_synchronize.is_some()
            && self.cu_event_elapsed_time.is_some()
    }
}

pub fn check_cu(rc: CUresult, op: &str) -> Result<(), String> {
    if rc == CUDA_SUCCESS {
        Ok(())
    } else {
        Err(format!("CUDA error {rc} in {op}"))
    }
}

pub struct CudaContext {
    pub api: CudaApi,
    pub device: CUdevice,
    pub device_name: String,
    pub ctx: CUcontext,
}

impl CudaContext {
    pub fn new(device_ordinal: i32) -> Result<Self, String> {
        let api = CudaApi::load()?;
        check_cu(unsafe { (api.cu_init)(0) }, "cuInit")?;
        if let Some(get_count) = api.cu_device_get_count {
            let mut count = 0;
            check_cu(unsafe { get_count(&mut count) }, "cuDeviceGetCount")?;
            if device_ordinal < 0 || device_ordinal >= count {
                return Err(format!(
                    "device ordinal {device_ordinal} out of range (count={count})"
                ));
            }
        }
        let mut dev: CUdevice = 0;
        check_cu(
            unsafe { (api.cu_device_get)(&mut dev, device_ordinal) },
            "cuDeviceGet",
        )?;
        let mut name_buf = [0u8; 256];
        check_cu(
            unsafe {
                (api.cu_device_get_name)(
                    name_buf.as_mut_ptr() as *mut c_char,
                    name_buf.len() as c_int,
                    dev,
                )
            },
            "cuDeviceGetName",
        )?;
        let device_name = unsafe { CStr::from_ptr(name_buf.as_ptr() as *const c_char) }
            .to_string_lossy()
            .into_owned();

        let mut ctx: CUcontext = ptr::null_mut();
        check_cu(
            unsafe { (api.cu_ctx_create_v2)(&mut ctx, 0, dev) },
            "cuCtxCreate_v2",
        )?;

        Ok(Self {
            api,
            device: dev,
            device_name,
            ctx,
        })
    }

    pub fn load_ptx(&self, ptx: &str) -> Result<CUmodule, String> {
        let c_ptx = CString::new(ptx).map_err(|e| format!("PTX contains NUL byte: {e}"))?;
        let mut module: CUmodule = ptr::null_mut();
        check_cu(
            unsafe { (self.api.cu_module_load_data)(&mut module, c_ptx.as_ptr() as *const c_void) },
            "cuModuleLoadData",
        )?;
        Ok(module)
    }

    pub fn unload_module(&self, module: CUmodule) {
        if let Some(unload) = self.api.cu_module_unload {
            unsafe {
                let _ = unload(module);
            }
        }
    }

    pub fn get_function(&self, module: CUmodule, name: &str) -> Result<CUfunction, String> {
        let c_name = CString::new(name).unwrap();
        let mut func: CUfunction = ptr::null_mut();
        check_cu(
            unsafe { (self.api.cu_module_get_function)(&mut func, module, c_name.as_ptr()) },
            &format!("cuModuleGetFunction({name})"),
        )?;
        Ok(func)
    }

    pub fn alloc(&self, bytes: usize) -> Result<DeviceBuf, String> {
        let actual = bytes.max(16);
        let mut dptr: CUdeviceptr = 0;
        check_cu(
            unsafe { (self.api.cu_mem_alloc_v2)(&mut dptr, actual) },
            &format!("cuMemAlloc_v2({actual})"),
        )?;
        Ok(DeviceBuf {
            dptr,
            len: actual,
            free_fn: self.api.cu_mem_free_v2,
        })
    }

    pub fn zero_buf(&self, buf: &DeviceBuf, bytes: usize) -> Result<(), String> {
        if let Some(memset) = self.api.cu_memset_d8_v2 {
            check_cu(unsafe { memset(buf.dptr, 0, bytes) }, "cuMemsetD8_v2")
        } else {
            let zeros = vec![0u8; bytes];
            self.htod_bytes(buf, &zeros)
        }
    }

    pub fn htod_bytes(&self, dst: &DeviceBuf, src: &[u8]) -> Result<(), String> {
        if src.is_empty() {
            return Ok(());
        }
        check_cu(
            unsafe { (self.api.cu_memcpy_htod_v2)(dst.dptr, src.as_ptr() as *const c_void, src.len()) },
            "cuMemcpyHtoD_v2",
        )
    }

    pub fn dtoh_bytes(&self, dst: &mut [u8], src: &DeviceBuf) -> Result<(), String> {
        if dst.is_empty() {
            return Ok(());
        }
        check_cu(
            unsafe { (self.api.cu_memcpy_dtoh_v2)(dst.as_mut_ptr() as *mut c_void, src.dptr, dst.len()) },
            "cuMemcpyDtoH_v2",
        )
    }

    pub fn htod<T: Copy>(&self, dst: &DeviceBuf, src: &[T]) -> Result<(), String> {
        if src.is_empty() {
            return Ok(());
        }
        let nbytes = std::mem::size_of_val(src);
        check_cu(
            unsafe { (self.api.cu_memcpy_htod_v2)(dst.dptr, src.as_ptr() as *const c_void, nbytes) },
            "cuMemcpyHtoD_v2",
        )
    }

    pub fn dtoh<T: Copy>(&self, dst: &mut [T], src: &DeviceBuf) -> Result<(), String> {
        if dst.is_empty() {
            return Ok(());
        }
        let nbytes = std::mem::size_of_val(dst);
        check_cu(
            unsafe { (self.api.cu_memcpy_dtoh_v2)(dst.as_mut_ptr() as *mut c_void, src.dptr, nbytes) },
            "cuMemcpyDtoH_v2",
        )
    }

    pub fn launch(
        &self,
        func: CUfunction,
        grid: (u32, u32, u32),
        block: (u32, u32, u32),
        params: &mut [*mut c_void],
    ) -> Result<(), String> {
        check_cu(
            unsafe {
                (self.api.cu_launch_kernel)(
                    func,
                    grid.0,
                    grid.1,
                    grid.2,
                    block.0,
                    block.1,
                    block.2,
                    0,
                    ptr::null_mut(),
                    params.as_mut_ptr(),
                    ptr::null_mut(),
                )
            },
            "cuLaunchKernel",
        )
    }

    pub fn sync(&self) -> Result<(), String> {
        check_cu(unsafe { (self.api.cu_ctx_synchronize)() }, "cuCtxSynchronize")
    }

    pub fn time_gpu<F: FnOnce() -> Result<(), String>>(&self, f: F) -> Result<f64, String> {
        if self.api.has_events() {
            let mut ev_start: CUevent = ptr::null_mut();
            let mut ev_end: CUevent = ptr::null_mut();
            let ev_create = self.api.cu_event_create.unwrap();
            let ev_destroy = self.api.cu_event_destroy_v2.unwrap();
            let ev_record = self.api.cu_event_record.unwrap();
            let ev_sync = self.api.cu_event_synchronize.unwrap();
            let ev_elapsed = self.api.cu_event_elapsed_time.unwrap();

            check_cu(unsafe { ev_create(&mut ev_start, 0) }, "cuEventCreate")?;
            check_cu(unsafe { ev_create(&mut ev_end, 0) }, "cuEventCreate")?;
            check_cu(unsafe { ev_record(ev_start, ptr::null_mut()) }, "cuEventRecord")?;
            let res = f();
            let r2 = unsafe { ev_record(ev_end, ptr::null_mut()) };
            let r3 = unsafe { ev_sync(ev_end) };
            let mut ms: f32 = 0.0;
            let r4 = unsafe { ev_elapsed(&mut ms, ev_start, ev_end) };
            unsafe {
                let _ = ev_destroy(ev_start);
                let _ = ev_destroy(ev_end);
            }
            res?;
            check_cu(r2, "cuEventRecord")?;
            check_cu(r3, "cuEventSynchronize")?;
            check_cu(r4, "cuEventElapsedTime")?;
            Ok(ms as f64)
        } else {
            let t0 = std::time::Instant::now();
            f()?;
            self.sync()?;
            Ok(t0.elapsed().as_secs_f64() * 1000.0)
        }
    }
}

impl Drop for CudaContext {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe {
                let _ = (self.api.cu_ctx_destroy_v2)(self.ctx);
            }
        }
    }
}

pub struct DeviceBuf {
    pub dptr: CUdeviceptr,
    pub len: usize,
    free_fn: FnCuMemFreeV2,
}

impl Drop for DeviceBuf {
    fn drop(&mut self) {
        if self.dptr != 0 {
            unsafe {
                let _ = (self.free_fn)(self.dptr);
            }
        }
    }
}
