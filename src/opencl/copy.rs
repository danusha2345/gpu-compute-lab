//! OpenCL 1.2 in-order buffer copies. The 4 KiB boundary is a logical
//! offset in each buffer. The ICD chooses placement and execution engine.
use super::{
    Api, CL_CONTEXT_PLATFORM, CL_MEM_READ_WRITE, CL_TRUE, Handle, Result, check, pci_address,
};
use crate::transfer::{DST_BACK, FRAME, GUARD, LENGTH, SRC_BACK, WAVES, Wave};
use std::ffi::c_void;
use std::ptr::{null, null_mut};

const PAGE: usize = 4096;
const CAPACITY: usize = 2 * PAGE;
const SRC: usize = PAGE - SRC_BACK;
const DST: usize = PAGE - DST_BACK;
const READ: usize = DST - size_of::<u32>();
const _: () = {
    assert!(FRAME.is_multiple_of(size_of::<u32>()));
    assert!(SRC + FRAME <= CAPACITY && READ + FRAME <= CAPACITY);
    assert!(LENGTH > 0 && LENGTH + size_of::<u32>() <= FRAME);
};

type Fill = unsafe extern "system" fn(
    Handle,
    Handle,
    *const c_void,
    usize,
    usize,
    usize,
    u32,
    *const Handle,
    *mut Handle,
) -> i32;
type CopyBuffer = unsafe extern "system" fn(
    Handle,
    Handle,
    Handle,
    usize,
    usize,
    usize,
    u32,
    *const Handle,
    *mut Handle,
) -> i32;

struct Transfer<'a> {
    api: &'a Api,
    context: Handle,
    queue: Handle,
    src: Handle,
    dst: Handle,
}

impl Transfer<'_> {
    fn run(&self, fill: Fill, copy: CopyBuffer, wave: &Wave) -> Result<()> {
        if size_of_val(&wave.source) != FRAME
            || wave
                .offsets
                .iter()
                .any(|&off| off > FRAME - LENGTH - size_of::<u32>())
        {
            return Err("OpenCL copy exceeds guarded frame".into());
        }
        let mut out = [!GUARD; FRAME / size_of::<u32>()];
        // SAFETY: both host transfers block. OpenCL copies the fill pattern
        // at enqueue time. Device buffers are distinct, live, and in bounds.
        unsafe {
            check(
                "clEnqueueWriteBuffer",
                (self.api.clEnqueueWriteBuffer)(
                    self.queue,
                    self.src,
                    CL_TRUE,
                    SRC,
                    FRAME,
                    wave.source.as_ptr().cast(),
                    0,
                    null(),
                    null_mut(),
                ),
            )?;
            check(
                "clEnqueueFillBuffer",
                fill(
                    self.queue,
                    self.dst,
                    (&GUARD as *const u32).cast(),
                    size_of::<u32>(),
                    READ,
                    FRAME,
                    0,
                    null(),
                    null_mut(),
                ),
            )?;
            for &offset in &wave.offsets {
                check(
                    "clEnqueueCopyBuffer",
                    copy(
                        self.queue,
                        self.src,
                        self.dst,
                        SRC + offset,
                        DST + offset,
                        LENGTH,
                        0,
                        null(),
                        null_mut(),
                    ),
                )?;
            }
            check(
                "clEnqueueReadBuffer",
                (self.api.clEnqueueReadBuffer)(
                    self.queue,
                    self.dst,
                    CL_TRUE,
                    READ,
                    FRAME,
                    out.as_mut_ptr().cast(),
                    0,
                    null(),
                    null_mut(),
                ),
            )?;
        }
        wave.verify(&out)
    }

    fn close(&mut self) -> Result<()> {
        let a = self.api;
        let mut result = Ok(());
        // SAFETY: partial setup is valid. Drain before releasing buffers.
        // Always attempt all releases, preserving the first error.
        unsafe {
            if !self.queue.is_null() {
                result = check("clFinish", (a.clFinish)(self.queue));
            }
            for (handle, release, op) in [
                (&mut self.dst, a.clReleaseMemObject, "release OpenCL dst"),
                (&mut self.src, a.clReleaseMemObject, "release OpenCL src"),
                (
                    &mut self.queue,
                    a.clReleaseCommandQueue,
                    "release OpenCL queue",
                ),
                (
                    &mut self.context,
                    a.clReleaseContext,
                    "release OpenCL context",
                ),
            ] {
                if !handle.is_null() {
                    result = result.and(check(op, release(std::mem::replace(handle, null_mut()))));
                }
            }
        }
        result
    }
}

impl Drop for Transfer<'_> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

pub(crate) fn execute(index: usize, pci: &str) -> Result<()> {
    let api = Api::load()?;
    let (platform, d) = api
        .gpus()?
        .get(index)
        .copied()
        .ok_or_else(|| format!("OpenCL GPU {index} not found"))?;
    let actual = pci_address(&api, d);
    crate::identity::check_pin(pci, actual.as_deref())?;
    crate::identity::require_pci(actual.as_deref())?;

    let mut tx = Transfer {
        api: &api,
        context: null_mut(),
        queue: null_mut(),
        src: null_mut(),
        dst: null_mut(),
    };
    let props = [CL_CONTEXT_PLATFORM, platform as isize, 0];
    let mut rc = 0;
    // SAFETY: cl.h signatures. Api and its ICD outlive all objects and
    // calls. Only the selected, PCI-verified device enters this context.
    let (fill, copy) = unsafe {
        let fill = *api
            ._library
            .get::<Fill>(b"clEnqueueFillBuffer\0")
            .map_err(|e| format!("OpenCL 1.2 clEnqueueFillBuffer: {e}"))?;
        let copy = *api
            ._library
            .get::<CopyBuffer>(b"clEnqueueCopyBuffer\0")
            .map_err(|e| format!("clEnqueueCopyBuffer: {e}"))?;
        tx.context = (api.clCreateContext)(props.as_ptr(), 1, &d, None, null_mut(), &mut rc);
        check("clCreateContext", rc)?;
        tx.queue = (api.clCreateCommandQueue)(tx.context, d, 0, &mut rc);
        check("clCreateCommandQueue", rc)?;
        for buffer in [&mut tx.src, &mut tx.dst] {
            *buffer =
                (api.clCreateBuffer)(tx.context, CL_MEM_READ_WRITE, CAPACITY, null_mut(), &mut rc);
            check("clCreateBuffer", rc)?;
        }
        (fill, copy)
    };
    for wave in 0..WAVES {
        tx.run(fill, copy, &Wave::new(wave))
            .map_err(|e| format!("OpenCL wave {wave}: {e}"))?;
    }
    tx.close()
}
