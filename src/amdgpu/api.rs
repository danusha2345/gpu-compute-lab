//! libdrm 2.4.124 amdgpu/amdgpu.h and include/drm/amdgpu_drm.h, Linux LP64.
//! Only the fixed SDMA transaction in the parent module can reach this API.
use super::{Device, Ip, Result, sdma::BO_SIZE};
use libloading::Library;
use std::{
    ffi::c_void,
    fs::File,
    mem::{offset_of, size_of},
    os::fd::AsRawFd,
    ptr::null_mut,
    sync::atomic::{Ordering, fence},
};

type Handle = *mut c_void;
const DMA: u32 = 2;
const GTT: u32 = 2;
const VRAM: u32 = 4;
const CPU_ACCESS_REQUIRED: u64 = 1;
const RW: u64 = 2 | 4;
const EXEC: u64 = 8;
const MAP: u32 = 1;
const UNMAP: u32 = 2;
const SIZE: u64 = BO_SIZE as u64;
const WAIT_NS: u64 = 2_000_000_000;
const VIDEO_SENTINEL: u32 = 0x86ae_dd32;

#[repr(C)]
struct Allocation {
    size: u64,
    alignment: u64,
    heap: u32,
    pad: u32,
    flags: u64,
}

#[repr(C)]
struct Fence {
    ctx: Handle,
    ip: u32,
    instance: u32,
    ring: u32,
    pad: u32,
    sequence: u64,
}

#[repr(C)]
struct Ib {
    flags: u64,
    va: u64,
    words: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Default)]
struct Request {
    flags: u64,
    ip: u32,
    instance: u32,
    ring: u32,
    resources: Handle,
    num_dependencies: u32,
    dependencies: *mut Fence,
    num_ibs: u32,
    ibs: *mut Ib,
    seq: u64,
    fence_bo: Handle,
    fence_offset: u64,
}

const _: () = {
    assert!(size_of::<Ip>() == 32 && offset_of!(Ip, discovery) == 28);
    assert!(size_of::<Allocation>() == 32 && offset_of!(Allocation, flags) == 24);
    assert!(size_of::<Fence>() == 32 && offset_of!(Fence, sequence) == 24);
    assert!(size_of::<Ib>() == 24 && offset_of!(Ib, words) == 16);
    assert!(size_of::<Request>() == 88);
    assert!(offset_of!(Request, resources) == 24);
    assert!(offset_of!(Request, dependencies) == 40);
    assert!(offset_of!(Request, ibs) == 56);
    assert!(offset_of!(Request, seq) == 64);
    assert!(offset_of!(Request, fence_bo) == 72);
};

macro_rules! functions {
    ($($name:ident($($ty:ty),*);)*) => {
        struct Api {
            lib: Option<Library>,
            $($name: unsafe extern "C" fn($($ty),*) -> i32,)*
        }
        impl Api {
            fn load() -> Result<Self> {
                // SAFETY: use the system ABI major, with the signatures from
                // amdgpu.h. Keep the library alive as long as any handle exists.
                unsafe {
                    let lib = Library::new("libdrm_amdgpu.so.1").map_err(|e| e.to_string())?;
                    Ok(Self {
                        $($name: *lib.get::<unsafe extern "C" fn($($ty),*) -> i32>(
                            concat!("amdgpu_", stringify!($name), "\0").as_bytes()
                        ).map_err(|e| e.to_string())?,)*
                        lib: Some(lib),
                    })
                }
            }
        }
    };
}

functions! {
    device_initialize2(i32, bool, *mut u32, *mut u32, *mut Handle);
    device_deinitialize(Handle);
    query_hw_ip_info(Handle, u32, u32, *mut Ip);
    cs_ctx_create(Handle, *mut Handle);
    cs_ctx_free(Handle);
    bo_alloc(Handle, *mut Allocation, *mut Handle);
    bo_free(Handle);
    bo_cpu_map(Handle, *mut Handle);
    bo_cpu_unmap(Handle);
    va_range_alloc(Handle, u32, u64, u64, u64, *mut u64, *mut Handle, u64);
    va_range_free(Handle);
    bo_va_op_raw(Handle, Handle, u64, u64, u64, u64, u32);
    bo_list_create(Handle, u32, *mut Handle, *mut u8, *mut Handle);
    bo_list_destroy(Handle);
    cs_submit(Handle, u64, *mut Request, u32);
    cs_query_fence_status(*mut Fence, u64, u64, *mut u32);
}

fn status(name: &str, rc: i32) -> Result<()> {
    if rc == 0 {
        return Ok(());
    }
    let e = std::io::Error::from_raw_os_error(rc.saturating_abs());
    Err(format!("amdgpu_{name}: {e} ({rc})"))
}

// Some C functions leave a stale out pointer on failure. Commit only on success.
fn acquire(name: &str, call: impl FnOnce(*mut Handle) -> i32) -> Result<Handle> {
    let mut out = null_mut();
    status(name, call(&mut out))?;
    if out.is_null() {
        return Err(format!("amdgpu_{name}: null handle"));
    }
    Ok(out)
}

#[derive(Default)]
struct Buffer {
    bo: Handle,
    reservation: Handle,
    va: u64,
    bound: bool,
    mapping: Handle,
}

impl Buffer {
    fn allocate(&mut self, a: &Api, dev: Handle, heap: u32) -> Result<()> {
        let mut request = Allocation {
            size: SIZE,
            alignment: 4096,
            heap,
            pad: 0,
            flags: CPU_ACCESS_REQUIRED,
        };
        // SAFETY: all allocation arguments are valid until the synchronous
        // return. Each successful acquisition is owned by this session.
        unsafe {
            self.bo = acquire("bo_alloc", |out| (a.bo_alloc)(dev, &mut request, out))?;
            self.reservation = acquire("va_range_alloc", |out| {
                (a.va_range_alloc)(dev, 0, SIZE, SIZE, 0, &mut self.va, out, 0)
            })?;
            if self.va == 0 || self.va > (1u64 << 47) - SIZE || !self.va.is_multiple_of(4096) {
                return Err("unsupported amdgpu VA range".into());
            }
            // The plain bo_va_op wrapper hardcodes RWX. Only the GTT IB
            // needs instruction fetch, so use the explicit raw mapping API.
            let flags = if heap == GTT { RW | EXEC } else { RW };
            status(
                "bo_va_op_raw(map)",
                (a.bo_va_op_raw)(dev, self.bo, 0, SIZE, self.va, flags, MAP),
            )?;
            self.bound = true;
            self.mapping = acquire("bo_cpu_map", |out| (a.bo_cpu_map)(self.bo, out))?;
            if !self.mapping.cast::<u32>().is_aligned() {
                return Err("unaligned CPU mapping".into());
            }
        }
        Ok(())
    }
}

pub(super) struct Session {
    api: Api,
    dev: Handle,
    version: (u32, u32),
    ctx: Handle,
    host: Buffer,
    video: Buffer,
    list: Handle,
    pending: bool,
}

impl Session {
    pub(super) fn open(file: &File) -> Result<Self> {
        let api = Api::load()?;
        let (mut major, mut minor) = (0, 0);
        // SAFETY: libdrm duplicates this freshly verified render FD. Disable
        // per-GPU deduplication so no other client shares this VA allocator.
        let dev = acquire("device_initialize2", |out| unsafe {
            (api.device_initialize2)(file.as_raw_fd(), false, &mut major, &mut minor, out)
        })?;
        Ok(Self {
            api,
            dev,
            version: (major, minor),
            ctx: null_mut(),
            list: null_mut(),
            host: Buffer::default(),
            video: Buffer::default(),
            pending: false,
        })
    }
}

impl Device for Session {
    fn query(&self) -> Result<(u32, u32, Ip)> {
        let mut ip = Ip::default();
        if self.dev.is_null() {
            return Err("closed amdgpu device".into());
        }
        // SAFETY: a live device and an ABI-sized writable info record.
        status("query_hw_ip_info", unsafe {
            (self.api.query_hw_ip_info)(self.dev, DMA, 0, &mut ip)
        })?;
        Ok((self.version.0, self.version.1, ip))
    }

    fn allocate(&mut self) -> Result<(u64, u64)> {
        if self.dev.is_null() || !self.ctx.is_null() {
            return Err("invalid SDMA allocation state".into());
        }
        let a = &self.api;
        // SAFETY: an initialized device, two live BOs and the same device's
        // command context. The resource array is consumed synchronously.
        unsafe {
            self.ctx = acquire("cs_ctx_create", |out| (a.cs_ctx_create)(self.dev, out))?;
            self.host.allocate(a, self.dev, GTT)?;
            self.video.allocate(a, self.dev, VRAM)?;
            let mut handles = [self.host.bo, self.video.bo];
            self.list = acquire("bo_list_create", |out| {
                (a.bo_list_create)(self.dev, 2, handles.as_mut_ptr(), null_mut(), out)
            })?;
        }
        Ok((self.host.va, self.video.va))
    }

    fn roundtrip(&mut self, host: &mut [u32], ib_words: u32) -> Result<()> {
        if self.dev.is_null()
            || self.pending
            || self.list.is_null()
            || host.len() != BO_SIZE / 4
            || ib_words == 0
            || ib_words as usize > host.len()
        {
            return Err("invalid SDMA submission state or IB size".into());
        }
        let mut ib = Ib {
            flags: 0,
            va: self.host.va,
            words: ib_words,
            pad: 0,
        };
        let mut req = Request {
            ip: DMA,
            resources: self.list,
            num_ibs: 1,
            ibs: &mut ib,
            ..Default::default()
        };
        let gtt = self.host.mapping.cast::<u32>();
        let video = self.video.mapping.cast::<u32>();
        // SAFETY: independent 64 KiB CPU mappings. No Rust reference points
        // into GPU memory. No earlier job is pending and no CPU reads are
        // permitted until the matching fence expires. The last VRAM dword
        // lies beyond every transfer range in the fixed SDMA packet stream.
        unsafe {
            let guard = video.add(host.len() - 1);
            guard.write_volatile(VIDEO_SENTINEL);
            std::ptr::copy_nonoverlapping(host.as_ptr(), gtt, host.len());
            fence(Ordering::SeqCst);
            self.pending = true;
            status("cs_submit", (self.api.cs_submit)(self.ctx, 0, &mut req, 1))?;
            if req.seq == 0 {
                return Err("SDMA returned a null submission sequence".into());
            }
            let mut job = Fence {
                ctx: self.ctx,
                ip: DMA,
                instance: 0,
                ring: 0,
                pad: 0,
                sequence: req.seq,
            };
            let mut expired = 0;
            let rc = (self.api.cs_query_fence_status)(&mut job, WAIT_NS, 0, &mut expired);
            check_fence(rc, expired)?;
            fence(Ordering::SeqCst);
            self.pending = false;
            if guard.read_volatile() != VIDEO_SENTINEL {
                return Err("VRAM tail guard changed".into());
            }
            std::ptr::copy_nonoverlapping(gtt, host.as_mut_ptr(), host.len());
        }
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        if self.dev.is_null() {
            return Ok(());
        }
        if self.pending {
            // A timeout does not prove the DMA engine stopped. Pin the private
            // device (including libdrm's own FD) and all BOs until process exit.
            // Do not touch these mappings or make the address ranges reusable.
            std::mem::forget(self.api.lib.take());
            self.dev = null_mut();
            return Err(
                "unconfirmed SDMA completion; resources retained until process exit".into(),
            );
        }
        let a = &self.api;
        let mut errors = Vec::new();
        let mut release = |name: &str, rc| {
            if let Err(e) = status(name, rc) {
                errors.push(e);
            }
        };
        // SAFETY: only handles acquired in this session are released, once,
        // after confirmed completion or before the first submission.
        unsafe {
            if !self.list.is_null() {
                release("bo_list_destroy", (a.bo_list_destroy)(self.list));
            }
            for b in [&self.video, &self.host] {
                if !b.mapping.is_null() {
                    release("bo_cpu_unmap", (a.bo_cpu_unmap)(b.bo));
                }
                if b.bound {
                    release(
                        "bo_va_op_raw(unmap)",
                        (a.bo_va_op_raw)(self.dev, b.bo, 0, SIZE, b.va, 0, UNMAP),
                    );
                }
                if !b.reservation.is_null() {
                    release("va_range_free", (a.va_range_free)(b.reservation));
                }
                if !b.bo.is_null() {
                    release("bo_free", (a.bo_free)(b.bo));
                }
            }
            if !self.ctx.is_null() {
                release("cs_ctx_free", (a.cs_ctx_free)(self.ctx));
            }
            release("device_deinitialize", (a.device_deinitialize)(self.dev));
        }
        self.dev = null_mut();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join(", "))
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

pub(super) fn check_fence(rc: i32, expired: u32) -> Result<()> {
    status("cs_query_fence_status", rc)?;
    if expired == 0 {
        return Err("SDMA fence timed out after 2s".into());
    }
    Ok(())
}

#[test]
#[ignore = "requires libdrm_amdgpu.so.1, does not open a device"]
fn resolves_amdgpu_abi() {
    Api::load().unwrap();
}
