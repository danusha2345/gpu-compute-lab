//! Private CUDA contexts. The only shared allocation is pinned host RAM.
use super::{Result, Sample, measure, pattern, verify};
use libloading::Library;
use std::{
    ffi::{c_char, c_void},
    ptr::{from_mut, null_mut},
};

type H = *mut c_void;
const PORTABLE: u32 = 1; // CU_MEMHOSTALLOC_PORTABLE
pub const GUARD: usize = 64; // u32 words at each end
pub const CANARY: u32 = 0x5a69_c3b4;
pub const MAX: usize = 64 << 20;
const EXTRA: usize = (2 * GUARD + 1) * 4; // last word holds GPU mismatch count

// A source generates a pattern. A receiver independently evaluates it
// at every index and counts mismatches without modifying the payload.
const PTX: &std::ffi::CStr = c"
.version 6.0
.target sm_50
.address_size 64
.visible .entry pattern(.param .u64 data, .param .u32 n, .param .u32 seed,
                        .param .u32 test, .param .u64 errors)
{
    .reg .pred p;
    .reg .b32 i, w, b, len, x, y, mode, old;
    .reg .b64 addr, off, counter;
    ld.param.u32 len, [n];
    mov.u32 i, %tid.x;
    mov.u32 w, %ntid.x;
    mov.u32 b, %ctaid.x;
    mad.lo.u32 i, b, w, i;
    setp.ge.u32 p, i, len;
    @p ret;
    ld.param.u64 addr, [data];
    mul.wide.u32 off, i, 4;
    add.u64 addr, addr, off;
    ld.param.u32 x, [seed];
    add.u32 x, x, i;
    shr.u32 y, x, 16;
    xor.b32 x, y, x;
    mul.lo.u32 x, x, 0x7feb352d;
    shr.u32 y, x, 15;
    xor.b32 x, y, x;
    mul.lo.u32 x, x, 0x846ca68b;
    shr.u32 y, x, 16;
    xor.b32 x, y, x;
    ld.param.u32 mode, [test];
    setp.eq.u32 p, mode, 0;
    @p st.global.u32 [addr], x;
    @p ret;
    ld.global.u32 y, [addr];
    setp.eq.u32 p, y, x;
    @p ret;
    ld.param.u64 counter, [errors];
    atom.global.add.u32 old, [counter], 1;
    ret;
}";

macro_rules! api {
    ($($name:ident($($arg:ty),*);)*) => {
        #[allow(non_snake_case)]
        struct Api {
            $($name: unsafe extern "system" fn($($arg),*) -> i32,)*
            _driver: Library,
        }
        impl Api {
            fn load(driver: Library) -> Result<Self> {
                // SAFETY: the caller passes the system CUDA Driver library.
                // Signatures use the 64-bit Driver API. Keep the DLL resident.
                Ok(Self {
                    $($name:unsafe{ *driver.get(concat!(stringify!($name),"\0").as_bytes())
                        .map_err(|e| e.to_string())? },)*
                    _driver:driver,
                })
            }
        }
    };
}
api! {
    cuCtxCreate_v2(*mut H,u32,i32);
    cuCtxPopCurrent_v2(*mut H);
    cuCtxSetCurrent(H);
    cuCtxSynchronize();
    cuCtxDestroy_v2(H);
    cuModuleLoadData(*mut H,*const c_void);
    cuModuleGetFunction(*mut H,H,*const c_char);
    cuMemAlloc_v2(*mut u64,usize);
    cuMemHostAlloc(*mut H,usize,u32);
    cuMemFreeHost(H);
    cuMemsetD32_v2(u64,u32,usize);
    cuMemcpyHtoD_v2(u64,*const c_void,usize);
    cuMemcpyDtoH_v2(H,u64,usize);
    cuLaunchKernel(H,u32,u32,u32,u32,u32,u32,u32,H,*mut H,*mut H);
}

macro_rules! call {
    ($api:expr, $name:ident($($arg:expr),*)) => {{
        // SAFETY: private handles are confined to this thread. Every operation
        // below selects its owning context and uses a checked allocation span.
        let rc = unsafe { ($api.$name)($($arg),*) };
        if rc != 0 { return Err(format!("{} status={rc}", stringify!($name))); }
    }};
}

#[derive(Default, Clone, Copy)]
struct Device {
    ctx: H,
    kernel: H,
    base: u64,
}
impl Device {
    fn data(self) -> u64 {
        self.base + (GUARD * 4) as u64
    }
    fn counter(self, bytes: usize) -> u64 {
        self.base + (bytes + EXTRA - 4) as u64
    }
}

pub struct Bench {
    api: Api,
    gpu: [Device; 2],
    pinned: H,
}

impl Bench {
    pub fn new(driver: Library, devices: [i32; 2]) -> Result<Self> {
        let mut b = Self {
            api: Api::load(driver)?,
            gpu: [Device::default(); 2],
            pinned: null_mut(),
        };
        let a = &b.api;
        for (d, id) in b.gpu.iter_mut().zip(devices) {
            let mut ctx = null_mut();
            call!(a, cuCtxCreate_v2(&mut ctx, 0, id));
            d.ctx = ctx;
            let mut module = null_mut();
            call!(a, cuModuleLoadData(&mut module, PTX.as_ptr().cast()));
            call!(
                a,
                cuModuleGetFunction(&mut d.kernel, module, c"pattern".as_ptr())
            );
            call!(a, cuMemAlloc_v2(&mut d.base, MAX + EXTRA));
            let mut popped = null_mut();
            call!(a, cuCtxPopCurrent_v2(&mut popped));
            if popped != ctx {
                return Err("unexpected CUDA context".into());
            }
        }
        call!(a, cuCtxSetCurrent(b.gpu[0].ctx));
        let mut host = null_mut();
        call!(a, cuMemHostAlloc(&mut host, MAX + EXTRA, PORTABLE));
        b.pinned = host;
        if host.is_null() || !host.cast::<u32>().is_aligned() {
            return Err("invalid pinned allocation".into());
        }
        Ok(b)
    }

    fn prepare(&self, d: Device, bytes: usize) -> Result<()> {
        if bytes == 0 || bytes > MAX || !bytes.is_multiple_of(4) {
            return Err("invalid payload".into());
        }
        call!(self.api, cuCtxSetCurrent(d.ctx));
        call!(
            self.api,
            cuMemsetD32_v2(d.base, CANARY, (bytes + EXTRA - 4) / 4)
        );
        call!(self.api, cuMemsetD32_v2(d.counter(bytes), 0, 1));
        call!(self.api, cuCtxSynchronize());
        Ok(())
    }
    fn launch(&self, d: Device, bytes: usize, mut seed: u32, verify: bool) -> Result<()> {
        let mut data = d.data();
        let mut n = (bytes / 4) as u32;
        let mut test = u32::from(verify);
        let mut errors = d.counter(bytes);
        let mut args = [
            from_mut(&mut data).cast(),
            from_mut(&mut n).cast(),
            from_mut(&mut seed).cast(),
            from_mut(&mut test).cast(),
            from_mut(&mut errors).cast(),
        ];
        call!(self.api, cuCtxSetCurrent(d.ctx));
        call!(
            self.api,
            cuLaunchKernel(
                d.kernel,
                n.div_ceil(256),
                1,
                1,
                256,
                1,
                1,
                0,
                null_mut(),
                args.as_mut_ptr(),
                null_mut()
            )
        );
        Ok(())
    }
    fn sync(&self, d: Device) -> Result<()> {
        call!(self.api, cuCtxSetCurrent(d.ctx));
        call!(self.api, cuCtxSynchronize());
        Ok(())
    }

    fn check(&mut self, d: Device, bytes: usize, seed: u32, damage: Option<usize>) -> Result<()> {
        self.launch(d, bytes, seed, true)?;
        self.sync(d)?;
        call!(
            self.api,
            cuMemcpyDtoH_v2(self.pinned, d.base, bytes + EXTRA)
        );
        // SAFETY: synchronous DtoH completed and initialized the entire span.
        // cuMemHostAlloc is aligned and this shared borrow ends before reuse.
        let words =
            unsafe { std::slice::from_raw_parts(self.pinned.cast::<u32>(), (bytes + EXTRA) / 4) };
        verify(words, seed, damage)
    }

    pub fn stage(
        &mut self,
        source: usize,
        bytes: usize,
        seed: u32,
        negative: bool,
    ) -> Result<Sample> {
        let src = self.gpu[source];
        let dst = self.gpu[1 - source];
        self.prepare(dst, bytes)?;
        self.prepare(src, bytes)?;
        self.launch(src, bytes, seed, false)?;
        self.sync(src)?;
        let sample = measure(|| {
            call!(self.api, cuMemcpyDtoH_v2(self.pinned, src.data(), bytes));
            call!(self.api, cuCtxSynchronize());
            let split = std::time::Instant::now();
            call!(self.api, cuCtxSetCurrent(dst.ctx));
            call!(self.api, cuMemcpyHtoD_v2(dst.data(), self.pinned, bytes));
            call!(self.api, cuCtxSynchronize());
            Ok(Some(split))
        })?;
        // The receiver never sees an address belonging to the source GPU.
        self.check(dst, bytes, seed, None)?;
        if negative {
            let i = bytes / 8;
            let bad = pattern(seed, i) ^ 1;
            call!(
                self.api,
                cuMemsetD32_v2(dst.data() + (4 * i) as u64, bad, 1)
            );
            self.check(dst, bytes, seed, Some(i))?;
        }
        Ok(sample)
    }

    pub fn independent(&mut self, bytes: usize, seeds: [u32; 2]) -> Result<Sample> {
        for d in self.gpu {
            self.prepare(d, bytes)?;
        }
        let sample = measure(|| {
            for (d, s) in self.gpu.into_iter().zip(seeds) {
                self.launch(d, bytes, s, false)?;
            }
            for d in self.gpu {
                self.sync(d)?;
            }
            Ok(None)
        })?;
        for (d, s) in self.gpu.into_iter().zip(seeds) {
            self.check(d, bytes, s, None)?;
        }
        Ok(sample)
    }

    pub fn close(&mut self) -> Result<()> {
        for d in self.gpu {
            if !d.ctx.is_null() {
                self.sync(d)?;
            }
        }
        if !self.pinned.is_null() {
            call!(self.api, cuCtxSetCurrent(self.gpu[0].ctx));
            let host = std::mem::replace(&mut self.pinned, null_mut());
            call!(self.api, cuMemFreeHost(host));
        }
        // Destroying a private context releases its module and device allocation.
        for d in &mut self.gpu {
            if !d.ctx.is_null() {
                let ctx = std::mem::replace(&mut d.ctx, null_mut());
                call!(self.api, cuCtxDestroy_v2(ctx));
            }
        }
        Ok(())
    }
}
impl Drop for Bench {
    fn drop(&mut self) {
        // If completion cannot be confirmed, leave resources to process exit.
        if let Err(error) = self.close() {
            eprintln!("CUDA cleanup incomplete: {error}");
        }
    }
}
