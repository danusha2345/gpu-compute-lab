//! Private, typed ioctl boundary. No arbitrary ioctl, handle or GPU address
//! is accepted from CLI input. All ioctl pointer arguments live until return.
use super::{Result, uapi::*};
use std::{ffi::c_void, fs::File, os::fd::AsRawFd, ptr};

unsafe extern "C" {
    fn ioctl(fd: i32, cmd: u64, ...) -> i32;
    fn clock_gettime(id: i32, ts: *mut [i64; 2]) -> i32;
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
}

pub(super) trait Device {
    fn file(&self) -> &File;
    fn call(&mut self, request: Request<'_>) -> Result<()>;
}

macro_rules! requests {
    ($($ty:ident => $code:ident),+ $(,)?) => {
        pub(super) enum Request<'a> { $($ty(&'a mut $ty)),+ }
        impl Device for File {
            fn file(&self) -> &File { self }
            fn call(&mut self, request: Request<'_>) -> Result<()> {
                let (number, name, data) = match request {
                    $(Request::$ty(args) => ($code, stringify!($ty), ptr::from_mut(args).cast::<c_void>())),+
                };
                // SAFETY: the match links each repr(C) value to its request number.
                // Nested buffers are owned by the submitting stack frame.
                let rc = unsafe { ioctl(self.as_raw_fd(), number, data) };
                if rc < 0 {
                    return Err(format!("{name}: {}", std::io::Error::last_os_error()));
                }
                Ok(())
            }
        }
    }
}

requests! {
    DrmVersion => DRM_IOCTL_VERSION,
    GetParam => DRM_IOCTL_NOUVEAU_GETPARAM,
    VmInit => DRM_IOCTL_NOUVEAU_VM_INIT,
    ChannelAlloc => DRM_IOCTL_NOUVEAU_CHANNEL_ALLOC,
    ChannelFree => DRM_IOCTL_NOUVEAU_CHANNEL_FREE,
    NvifSclass => DRM_IOCTL_NOUVEAU_NVIF_SCLASS,
    NvifNew => DRM_IOCTL_NOUVEAU_NVIF_NEW,
    NvifDel => DRM_IOCTL_NOUVEAU_NVIF_DEL,
    GemNew => DRM_IOCTL_NOUVEAU_GEM_NEW,
    GemClose => DRM_IOCTL_GEM_CLOSE,
    VmBind => DRM_IOCTL_NOUVEAU_VM_BIND,
    SyncobjCreate => DRM_IOCTL_SYNCOBJ_CREATE,
    SyncobjWait => DRM_IOCTL_SYNCOBJ_WAIT,
    SyncobjDestroy => DRM_IOCTL_SYNCOBJ_DESTROY,
    Exec => DRM_IOCTL_NOUVEAU_EXEC,
}

pub(super) fn deadline() -> Result<i64> {
    let mut ts = [0i64; 2];
    // SAFETY: CLOCK_MONOTONIC, x86_64 timespec has two signed longs.
    if unsafe { clock_gettime(1, &mut ts) } != 0 {
        return Err(format!(
            "clock_gettime: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok((ts[0] + 5) * 1_000_000_000 + ts[1])
}

pub(super) struct Mapping {
    addr: *mut u32,
    bytes: usize,
}
impl Mapping {
    pub(super) fn new(file: &File, offset: u64, bytes: usize) -> Result<Self> {
        if offset > i64::MAX as u64 || !offset.is_multiple_of(4096) {
            return Err("invalid GEM mmap offset".into());
        }
        // SAFETY: PROT_READ | PROT_WRITE, MAP_SHARED on the owned GART BO.
        let p = unsafe {
            mmap(
                ptr::null_mut(),
                bytes,
                3,
                1,
                file.as_raw_fd(),
                offset as i64,
            )
        };
        if p == (-1isize) as *mut c_void {
            return Err(format!("GART mmap: {}", std::io::Error::last_os_error()));
        }
        if p.is_null() {
            // SAFETY: successful zero-address mapping cannot be used by Rust.
            unsafe { munmap(p, bytes) };
            return Err("null GEM mapping".into());
        }
        Ok(Self {
            addr: p.cast(),
            bytes,
        })
    }
    pub(super) fn upload(&mut self, first: usize, words: &[u32]) {
        assert!(first <= self.bytes / 4 && words.len() <= self.bytes / 4 - first);
        for (i, &word) in words.iter().enumerate() {
            // SAFETY: aligned private mapping, no submission outstanding.
            unsafe { self.addr.add(first + i).write_volatile(word) };
        }
        // Drain x86 write-combining stores before entering the kernel.
        std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    }
    pub(super) fn read(&self, offset: usize) -> u32 {
        assert!(offset < self.bytes / 4);
        // SAFETY: read only after SYNCOBJ_WAIT on the submitting channel.
        unsafe { self.addr.add(offset).read_volatile() }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: only removes this process's CPU view, never frees GPU memory.
        unsafe { munmap(self.addr.cast(), self.bytes) };
    }
}
