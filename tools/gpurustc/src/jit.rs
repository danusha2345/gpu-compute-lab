//! Executable memory mapper for JIT-executing GPU-emitted x86-64 machine code.
//! Uses `VirtualAlloc(PAGE_EXECUTE_READWRITE)` on Windows and `mmap(PROT_READ|PROT_WRITE|PROT_EXEC)` on Linux.

use std::ptr;

#[cfg(windows)]
mod mem {
    use std::ffi::c_void;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_RELEASE: u32 = 0x8000;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    #[link(name = "kernel32")]
    extern "system" {
        fn VirtualAlloc(
            lp_address: *mut c_void,
            dw_size: usize,
            fl_allocation_type: u32,
            fl_protect: u32,
        ) -> *mut c_void;
        fn VirtualFree(lp_address: *mut c_void, dw_size: usize, dw_free_type: u32) -> i32;
        fn FlushInstructionCache(
            h_process: *mut c_void,
            lp_base_address: *const c_void,
            dw_size: usize,
        ) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }

    pub unsafe fn alloc_rwx(len: usize) -> Result<*mut u8, String> {
        let p = VirtualAlloc(
            std::ptr::null_mut(),
            len,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        );
        if p.is_null() {
            Err(format!("VirtualAlloc({len}) failed"))
        } else {
            Ok(p as *mut u8)
        }
    }

    pub unsafe fn flush_icache(ptr: *mut u8, len: usize) {
        let _ = FlushInstructionCache(GetCurrentProcess(), ptr as *const c_void, len);
    }

    pub unsafe fn free_rwx(ptr: *mut u8, _len: usize) {
        let _ = VirtualFree(ptr as *mut c_void, 0, MEM_RELEASE);
    }
}

#[cfg(unix)]
mod mem {
    use std::ffi::{c_int, c_void};

    const PROT_READ: c_int = 1;
    const PROT_WRITE: c_int = 2;
    const PROT_EXEC: c_int = 4;
    const MAP_PRIVATE: c_int = 0x02;
    const MAP_ANONYMOUS: c_int = 0x20;
    const MAP_FAILED: *mut c_void = (!0usize) as *mut c_void;

    extern "C" {
        fn mmap(
            addr: *mut c_void,
            len: usize,
            prot: c_int,
            flags: c_int,
            fd: c_int,
            offset: isize,
        ) -> *mut c_void;
        fn munmap(addr: *mut c_void, len: usize) -> c_int;
    }

    pub unsafe fn alloc_rwx(len: usize) -> Result<*mut u8, String> {
        let p = mmap(
            std::ptr::null_mut(),
            len,
            PROT_READ | PROT_WRITE | PROT_EXEC,
            MAP_PRIVATE | MAP_ANONYMOUS,
            -1,
            0,
        );
        if p == MAP_FAILED {
            Err(format!("mmap({len}) failed"))
        } else {
            Ok(p as *mut u8)
        }
    }

    pub unsafe fn flush_icache(_ptr: *mut u8, _len: usize) {}

    pub unsafe fn free_rwx(ptr: *mut u8, len: usize) {
        let _ = munmap(ptr as *mut c_void, len);
    }
}

pub struct JitBuffer {
    ptr: *mut u8,
    len: usize,
}

impl JitBuffer {
    pub fn from_code(code: &[u8]) -> Result<Self, String> {
        let len = code.len().max(4096);
        let ptr = unsafe { mem::alloc_rwx(len)? };
        unsafe {
            ptr::copy_nonoverlapping(code.as_ptr(), ptr, code.len());
            mem::flush_icache(ptr, code.len());
        }
        Ok(Self { ptr, len })
    }

    #[inline]
    pub fn base_ptr(&self) -> *const u8 {
        self.ptr
    }

    /// # Safety
    /// Caller must ensure `offset` points to a valid compiled function matching `fn(u64) -> u64`
    /// in the host ABI.
    pub unsafe fn call_u64_1(&self, offset: u32, a: u64) -> u64 {
        let f: extern "C" fn(u64) -> u64 = std::mem::transmute(self.ptr.add(offset as usize));
        f(a)
    }

    /// # Safety
    /// Caller must ensure `offset` points to a valid compiled function matching `fn(u64, u64) -> u64`
    /// in the host ABI.
    pub unsafe fn call_u64_2(&self, offset: u32, a: u64, b: u64) -> u64 {
        let f: extern "C" fn(u64, u64) -> u64 = std::mem::transmute(self.ptr.add(offset as usize));
        f(a, b)
    }

    /// # Safety
    /// Caller must ensure `offset` points to a valid compiled function matching `fn(i64, i64) -> i64`
    /// in the host ABI.
    pub unsafe fn call_i64_2(&self, offset: u32, a: i64, b: i64) -> i64 {
        let f: extern "C" fn(i64, i64) -> i64 = std::mem::transmute(self.ptr.add(offset as usize));
        f(a, b)
    }

    /// # Safety
    /// Caller must ensure `offset` points to a valid compiled function matching
    /// `fn(u64, u64, u64, u64, u64, u64) -> u64` in the host ABI.
    pub unsafe fn call_u64_6(
        &self,
        offset: u32,
        a: u64,
        b: u64,
        c: u64,
        d: u64,
        e: u64,
        f_: u64,
    ) -> u64 {
        let f: extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            std::mem::transmute(self.ptr.add(offset as usize));
        f(a, b, c, d, e, f_)
    }
}

impl Drop for JitBuffer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                mem::free_rwx(self.ptr, self.len);
            }
        }
    }
}
