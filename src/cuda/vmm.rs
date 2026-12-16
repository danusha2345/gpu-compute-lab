//! Explicit CUDA virtual memory. Reuse a single VA or map four adjacent
//! allocations for boundary tests. No CPU emulation or cuMemAlloc fallback.
use super::{Api, BLOCK, H, Result, null_mut};
use std::ptr;

const VMM_SUPPORTED: i32 = 102;
const DEVICE: u32 = 1;
const ALLOCATION_PINNED: u32 = 1;
const ACCESS_RW: u32 = 3;
const STREAM_NON_BLOCKING: u32 = 1;
const EVENT_DISABLE_TIMING: u32 = 2;
const PATTERNS: [u32; 2] = [0xa55a_3cc3, 0x5aa5_c33c];

#[repr(C)]
#[derive(Clone, Copy)]
struct Location {
    kind: u32,
    id: i32,
}

#[repr(C)]
struct AllocationProp {
    kind: u32,
    handle_types: u32,
    location: Location,
    win32_metadata: H,
    alloc_flags: [u8; 8],
}

#[repr(C)]
struct AccessDesc {
    location: Location,
    flags: u32,
}

const _: () = {
    assert!(size_of::<Location>() == 8);
    assert!(size_of::<AllocationProp>() == 32);
    assert!(size_of::<AccessDesc>() == 12);
};

// Load optional symbols only for this probe. The borrowed Api owns the DLL.
macro_rules! vmm_api {
    ($($name:ident($($arg:ty),*);)*) => {
        #[allow(non_snake_case)]
        struct Vmm<'a> {
            api: &'a Api,
            $($name: unsafe extern "system" fn($($arg),*) -> i32,)*
        }
        impl<'a> Vmm<'a> {
            fn load(api: &'a Api) -> Result<Self> {
                Ok(Self {
                    api,
                    // SAFETY: 64-bit CUDA Driver API signatures from cuda.h.
                    $($name: unsafe { *api._lib.get(concat!(stringify!($name), "\0").as_bytes())
                        .map_err(|e|format!("{}: {e}", stringify!($name)))? },)*
                })
            }
            fn check(&self, name: &str, rc: i32) -> Result<()> {
                self.api.check(name, rc)
            }
        }
    };
}

vmm_api! {
    cuDeviceGetAttribute(*mut i32,i32,i32);
    cuMemGetAllocationGranularity(*mut usize,*const AllocationProp,u32);
    cuMemAddressReserve(*mut u64,usize,usize,u64,u64);
    cuMemAddressFree(u64,usize);
    cuMemCreate(*mut u64,usize,*const AllocationProp,u64);
    cuMemRelease(u64);
    cuMemMap(u64,usize,usize,u64,u64);
    cuMemUnmap(u64,usize);
    cuMemSetAccess(u64,usize,*const AccessDesc,usize);
    cuMemGetAccess(*mut u64,*const Location,u64);
    cuMemsetD32Async(u64,u32,usize,H);
    cuMemcpyDtoDAsync_v2(u64,u64,usize,H);
    cuStreamWaitEvent(H,H,u32);
    cuEventDestroy_v2(H);
    cuCtxGetCurrent(*mut H);
}

fn allocation_size(granule: usize) -> Result<usize> {
    // One minimum granule per allocation. Reject unusually large allocations
    // instead of silently raising the smoke test's VRAM and pinned RAM budget.
    if !(4096..=16 * 1024 * 1024).contains(&granule) || !granule.is_multiple_of(4096) {
        return Err(format!("unsupported VMM granularity {granule} bytes"));
    }
    Ok(granule)
}

fn check_pattern(words: &[u32], expected: u32) -> Result<()> {
    if words.is_empty() {
        return Err("empty VMM readback".into());
    }
    if let Some((i, got)) = words.iter().enumerate().find(|(_, x)| **x != expected) {
        return Err(format!(
            "VMM word {i}: got {got:08x}, expected {expected:08x}"
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Remap,
    Adjacent,
}

impl Layout {
    fn ranges(self) -> usize {
        match self {
            Self::Remap => 1,
            Self::Adjacent => 4,
        }
    }
}

/// Public pools expose two physical allocations and one shared VA.
/// Accessible only from the callback passed to [`with_pool`].
pub struct Pool<'a> {
    v: Vmm<'a>,
    adapter: String,
    location: Location,
    ctx: H,
    writer: H,
    reader: H,
    ready: [H; 2],
    kernel: H,
    host: H,
    bytes: usize,
    va: u64,
    reserved: bool,
    layout: Layout,
    mapped: usize,
    handles: [u64; 4],
    created: usize,
    initialized: [bool; 2],
    poisoned: bool,
}

impl<'a> Pool<'a> {
    fn initialize(&mut self) -> Result<()> {
        let v = &self.v;
        let a = v.api;
        let prop = AllocationProp {
            kind: ALLOCATION_PINNED,
            handle_types: 0,
            location: self.location,
            win32_metadata: null_mut(),
            alloc_flags: [0; 8],
        };
        call!(a, cuCtxCreate_v2(&mut self.ctx, 0, self.location.id))?;
        let mut granule = 0;
        call!(v, cuMemGetAllocationGranularity(&mut granule, &prop, 0))?;
        let n = allocation_size(granule)?;
        self.bytes = n;
        let ranges = self.layout.ranges();
        call!(v, cuMemAddressReserve(&mut self.va, n * ranges, 0, 0, 0))?;
        self.reserved = true;
        for handle in &mut self.handles[..ranges.max(2)] {
            call!(v, cuMemCreate(handle, n, &prop, 0))?;
            self.created += 1;
        }
        call!(a, cuMemHostAlloc(&mut self.host, n, 0))?;
        call!(a, cuStreamCreate(&mut self.writer, STREAM_NON_BLOCKING))?;
        call!(a, cuStreamCreate(&mut self.reader, STREAM_NON_BLOCKING))?;
        for ready in &mut self.ready {
            call!(a, cuEventCreate(ready, EVENT_DISABLE_TIMING))?;
        }
        Ok(())
    }

    pub fn words(&self) -> usize {
        self.bytes / size_of::<u32>()
    }

    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    fn check_current(&self) -> Result<()> {
        let mut current = null_mut();
        call!(self.v, cuCtxGetCurrent(&mut current))?;
        if current != self.ctx {
            return Err("VMM pool context is not current".into());
        }
        Ok(())
    }

    fn map_next(&mut self, slot: usize) -> Result<()> {
        if self.mapped >= self.layout.ranges() || slot >= self.created {
            return Err("VMM mapping out of range".into());
        }
        let address = self.va + (self.bytes * self.mapped) as u64;
        let access = AccessDesc {
            location: self.location,
            flags: ACCESS_RW,
        };
        call!(
            self.v,
            cuMemMap(address, self.bytes, 0, self.handles[slot], 0)
        )?;
        // Track a successful map even if permission setup or readback fails.
        self.mapped += 1;
        call!(self.v, cuMemSetAccess(address, self.bytes, &access, 1))?;
        let mut flags = 0;
        call!(self.v, cuMemGetAccess(&mut flags, &self.location, address))?;
        if flags != u64::from(ACCESS_RW) {
            return Err(format!("VMM expected read/write, got {flags:#x}"));
        }
        Ok(())
    }

    /// Attach slot 0 or 1 for the duration of `f`. On success all writes
    /// are complete and the VA is unmapped. Any failed operation poisons
    /// this pool, even when the callback catches the error or unwinds.
    pub fn map<T>(
        &mut self,
        slot: usize,
        f: impl FnOnce(&mut Mapping<'_, 'a>) -> Result<T>,
    ) -> Result<T> {
        if self.poisoned {
            return Err("discard VMM pool after failed mapping".into());
        }
        if self.layout != Layout::Remap || slot >= self.initialized.len() {
            return Err("VMM slot must be 0 or 1".into());
        }
        self.poisoned = true;
        self.check_current()?;
        self.map_next(slot)?;
        let mut view = Mapping {
            slot,
            state: State {
                initialized: self.initialized[slot],
                ..State::default()
            },
            pool: self,
        };
        let result = f(&mut view)?;
        if view.state.failed {
            return Err("VMM operation failed inside mapping".into());
        }
        let state = view.state;
        self.check_current()?;
        // Reads always block, but a write-only callback can leave work pending.
        if state.pending {
            call!(self.v.api, cuStreamSynchronize(self.writer))?;
        }
        call!(self.v, cuMemUnmap(self.va, self.bytes))?;
        self.mapped = 0;
        self.initialized[slot] = state.initialized;
        self.poisoned = false;
        Ok(result)
    }

    fn close(&mut self) -> Result<()> {
        if self.ctx.is_null() {
            return Ok(());
        }
        let v = &self.v;
        let a = v.api;
        let mut errors = Vec::new();
        let mut attempt = |result| {
            if let Err(e) = result {
                errors.push(e);
            }
        };
        // Finish in-flight work even if submission failed before the event.
        for stream in [self.writer, self.reader] {
            if !stream.is_null() {
                attempt(call!(a, cuStreamSynchronize(stream)));
            }
        }
        for ready in self.ready {
            if !ready.is_null() {
                attempt(call!(v, cuEventDestroy_v2(ready)));
            }
        }
        for stream in [self.reader, self.writer] {
            if !stream.is_null() {
                attempt(call!(a, cuStreamDestroy_v2(stream)));
            }
        }
        if !self.host.is_null() {
            attempt(call!(a, cuMemFreeHost(self.host)));
        }
        for i in (0..self.mapped).rev() {
            let address = self.va + (self.bytes * i) as u64;
            attempt(call!(v, cuMemUnmap(address, self.bytes)));
        }
        for handle in &self.handles[..self.created] {
            attempt(call!(v, cuMemRelease(*handle)));
        }
        if self.reserved {
            attempt(call!(
                v,
                cuMemAddressFree(self.va, self.bytes * self.layout.ranges())
            ));
        }
        // Destroying the current context also pops it from this thread.
        attempt(call!(a, cuCtxDestroy_v2(self.ctx)));
        self.ctx = null_mut();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("VMM cleanup: {}", errors.join(", ")))
        }
    }
}

impl Drop for Pool<'_> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    initialized: bool,
    pending: bool,
    failed: bool,
}

impl State {
    fn begin(&mut self, needs_data: bool) -> Result<()> {
        if self.failed {
            return Err("discard failed VMM mapping".into());
        }
        self.failed = true;
        if needs_data && !self.initialized {
            return Err("uninitialized VMM allocation: fill or upload before use".into());
        }
        Ok(())
    }

    fn finish(&mut self, pending: bool) {
        self.initialized = true;
        self.pending = pending;
        self.failed = false;
    }
}

/// Borrowed view of one allocation. No VA or CUDA handle escapes the pool.
pub struct Mapping<'p, 'a> {
    pool: &'p mut Pool<'a>,
    slot: usize,
    state: State,
}

impl Mapping<'_, '_> {
    /// Replace the entire mapped allocation. Upload uses the same pinned
    /// storage as readback, so finish DMA before letting a caller reuse it.
    pub fn upload(&mut self, data: &[u32]) -> Result<()> {
        self.state.begin(false)?;
        let p = &self.pool;
        p.check_current()?;
        if data.len() != p.words() {
            return Err(format!(
                "VMM upload expected {} words, got {}",
                p.words(),
                data.len()
            ));
        }
        // SAFETY: no outstanding read owns the staging buffer and earlier
        // uploads completed. The length matches the pinned allocation.
        unsafe { ptr::copy_nonoverlapping(data.as_ptr(), p.host.cast(), data.len()) };
        call!(
            p.v.api,
            cuMemcpyHtoDAsync_v2(p.va, p.host, p.bytes, p.writer)
        )?;
        call!(p.v.api, cuStreamSynchronize(p.writer))?;
        self.state.finish(false);
        Ok(())
    }

    /// Initialize the entire allocation on the writer stream.
    pub fn fill(&mut self, value: u32) -> Result<()> {
        self.state.begin(false)?;
        let p = &self.pool;
        p.check_current()?;
        call!(p.v, cuMemsetD32Async(p.va, value, p.words(), p.writer))?;
        self.state.finish(true);
        Ok(())
    }

    /// Enqueue 1..=4096 in-place launches of the built-in step kernel.
    pub fn dispatch(&mut self, steps: u32) -> Result<()> {
        self.state.begin(true)?;
        if !(1..=4096).contains(&steps) {
            return Err("VMM steps must be in 1..=4096".into());
        }
        let p = &mut self.pool;
        p.check_current()?;
        let a = p.v.api;
        if p.kernel.is_null() {
            // The module is owned and unloaded by the pool's private context.
            let mut module = null_mut();
            let ptx = concat!(include_str!("../step.ptx"), "\0");
            call!(a, cuModuleLoadData(&mut module, ptx.as_ptr().cast()))?;
            call!(
                a,
                cuModuleGetFunction(&mut p.kernel, module, c"step".as_ptr())
            )?;
        }
        let mut address = p.va;
        let mut count = p.words() as u32;
        let mut args = [
            ptr::from_mut(&mut address).cast(),
            ptr::from_mut(&mut count).cast(),
        ];
        for _ in 0..steps {
            call!(
                a,
                cuLaunchKernel(
                    p.kernel,
                    count.div_ceil(BLOCK),
                    1,
                    1,
                    BLOCK,
                    1,
                    1,
                    0,
                    p.writer,
                    args.as_mut_ptr(),
                    null_mut()
                )
            )?;
        }
        self.state.finish(true);
        Ok(())
    }

    /// Wait for pending GPU writes and borrow the completed pinned readback.
    pub fn read(&mut self) -> Result<&[u32]> {
        self.state.begin(true)?;
        let p = &self.pool;
        p.check_current()?;
        let a = p.v.api;
        if self.state.pending {
            let event = p.ready[self.slot];
            call!(a, cuEventRecord(event, p.writer))?;
            call!(p.v, cuStreamWaitEvent(p.reader, event, 0))?;
        }
        // SAFETY: all earlier reads have completed. The exclusive borrow
        // prevents another operation while the returned slice is in use.
        unsafe { p.host.cast::<u8>().write_bytes(0, p.bytes) };
        call!(a, cuMemcpyDtoHAsync_v2(p.host, p.va, p.bytes, p.reader))?;
        call!(a, cuStreamSynchronize(p.reader))?;
        self.state.finish(false);
        // SAFETY: CUDA page-locked storage is aligned and fully initialized.
        Ok(unsafe { std::slice::from_raw_parts(p.host.cast::<u32>(), p.words()) })
    }

    /// Compare every word, including the last one, with CPU input.
    pub fn verify(&mut self, expected: &[u32]) -> Result<()> {
        let result = crate::validate(self.read()?, expected);
        self.state.failed = result.is_err();
        result
    }
}

/// Opens one isolated CUDA context. Requires an explicit GCL_REQUIRE_PCI
/// pin. Keep CUDA context changes balanced within the callback.
///
/// ```no_run
/// use gpu_compute_lab::cuda::vmm::with_pool;
/// let output = with_pool(0, |pool| {
///     pool.map(0, |m| { m.fill(42)?; m.dispatch(3) })?;
///     pool.map(0, |m| Ok(m.read()?.to_vec()))
/// })?;
/// # Ok::<(), String>(())
/// ```
pub fn with_pool<T>(index: usize, f: impl FnOnce(&mut Pool<'_>) -> Result<T>) -> Result<T> {
    with_layout(index, Layout::Remap, None, f)
}

fn with_layout<T>(
    index: usize,
    layout: Layout,
    pin: Option<&str>,
    f: impl FnOnce(&mut Pool<'_>) -> Result<T>,
) -> Result<T> {
    if pin.is_none() && std::env::var_os("GCL_REQUIRE_PCI").is_none() {
        return Err("VMM requires GCL_REQUIRE_PCI=<domain:bus:device.function>".into());
    }
    let api = Api::load()?;
    let (dev, pci, name) = api.device(index)?;
    if let Some(request) = pin {
        crate::identity::check_pin(request, Some(&pci))?;
    }
    crate::identity::require_pci(Some(&pci))?;
    let adapter = api.verify(dev, &pci)?;
    let v = Vmm::load(&api)?;
    let mut supported = 0;
    call!(v, cuDeviceGetAttribute(&mut supported, VMM_SUPPORTED, dev))?;
    if supported == 0 {
        return Err(format!("GPU {pci} lacks CUDA VMM support"));
    }
    let mut pool = Pool {
        v,
        adapter: format!("{name} {adapter}"),
        location: Location {
            kind: DEVICE,
            id: dev,
        },
        ctx: null_mut(),
        writer: null_mut(),
        reader: null_mut(),
        ready: [null_mut(); 2],
        kernel: null_mut(),
        host: null_mut(),
        bytes: 0,
        va: 0,
        reserved: false,
        layout,
        mapped: 0,
        handles: [0; 4],
        created: 0,
        initialized: [false; 2],
        poisoned: false,
    };
    let result = pool.initialize().and_then(|()| f(&mut pool)).and_then(|x| {
        if pool.poisoned {
            Err("VMM callback discarded a failed mapping".into())
        } else {
            Ok(x)
        }
    });
    let cleanup = pool.close();
    match (result, cleanup) {
        (Err(e), Err(c)) => Err(format!("{e}, {c}")),
        (Err(e), _) | (_, Err(e)) => Err(e),
        (Ok(x), Ok(())) => Ok(x),
    }
}

mod crossing;
pub use crossing::crossing_check;
pub(crate) use crossing::pinned_crossing;

/// Fill A and B separately, then recheck both after remapping without a write.
pub fn exercise(index: usize) -> Result<String> {
    with_pool(index, |pool| {
        for phase in 0..4 {
            let slot = phase % 2;
            let value = PATTERNS[slot];
            pool.map(slot, |m| {
                if phase < 2 {
                    m.fill(value)?;
                }
                check_pattern(m.read()?, value)
            })
            .map_err(|e| format!("pass {phase}: {e}"))?;
        }
        Ok(format!(
            "{} granule_bytes={} handles=2 va_ranges=1 maps=4 streams=2 event_waits=2 verified_bytes={} cleanup=ok",
            pool.adapter(),
            pool.bytes,
            pool.bytes * 4
        ))
    })
}

/// Launch in-place work on A/B, then resume it on A/B without reinitializing.
/// Verify retained data before the resumed dispatch and its final result after.
pub fn compute_check(index: usize) -> Result<String> {
    with_pool(index, |pool| {
        let mut expected = PATTERNS.map(|x| vec![x; pool.words()]);
        let mut launches = 0;
        let mut checks = 0;
        for (phase, steps) in [3, 5, 2, 2].into_iter().enumerate() {
            let slot = phase % 2;
            pool.map(slot, |m| {
                if phase < 2 {
                    m.fill(PATTERNS[slot])?;
                } else {
                    m.verify(&expected[slot])?;
                    checks += 1;
                }
                m.dispatch(steps)?;
                launches += steps;
                crate::reference(&mut expected[slot], steps);
                m.verify(&expected[slot])?;
                checks += 1;
                Ok(())
            })
            .map_err(|e| format!("compute pass {phase}: {e}"))?;
        }
        Ok(format!(
            "{} granule_bytes={} handles=2 va_ranges=1 maps=4 streams=2 event_waits=4 kernels={launches} cpu_checks={checks} verified_bytes={} cleanup=ok",
            pool.adapter(),
            pool.bytes,
            pool.bytes * checks
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_aligned_vmm_allocations() {
        for bytes in [0, 1, 4095, 4097, 16 * 1024 * 1024 + 4096, usize::MAX] {
            assert!(allocation_size(bytes).is_err());
        }
        for bytes in [4096, 65536, 2 << 20, 16 << 20] {
            assert_eq!(allocation_size(bytes).unwrap(), bytes);
        }
    }

    #[test]
    fn vmm_check_rejects_stale_or_missing_data() {
        let [a, b] = PATTERNS;
        assert!(check_pattern(&[a; 17], a).is_ok());
        assert!(check_pattern(&[a; 17], b).is_err());
        assert!(check_pattern(&[b, b, a], b).unwrap_err().contains("word 2"));
        assert!(check_pattern(&[0; 17], b).is_err());
        assert!(check_pattern(&[], a).is_err());
    }

    #[test]
    fn uninitialized_and_partial_writes_cannot_be_reused() {
        let mut uninitialized = State::default();
        assert!(uninitialized.begin(true).is_err());
        assert!(uninitialized.begin(false).is_err());
        let mut submitted = State::default();
        submitted.begin(false).unwrap();
        // No finish: a CUDA call failed mid-operation.
        assert!(submitted.begin(true).is_err());
    }

    #[test]
    fn writes_and_reads_maintain_event_dependency_state() {
        let mut state = State::default();
        state.begin(false).unwrap();
        state.finish(true);
        assert!(state.pending);
        state.begin(true).unwrap();
        state.finish(false);
        assert!(state.initialized && !state.pending && !state.failed);
    }
}
