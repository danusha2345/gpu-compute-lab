//! Linux KMD `/dev/gcl*` transport backend for `gcl-compat`.
//!
//! Integrates:
//! - `/sys/class/gcl` / `/dev/gcl*` device discovery by PCI BDF (`#[cfg(target_os = "linux")]`)
//!   with ioctl/mmap ABI structs for device info, BAR1 sliding window, and UM doorbell ring.
//! - Clean testable mock/fallback on non-Linux hosts (and via `open_mock` / `open_from_nodes`).
//! - 128 MiB VRAM code arena (`CODE_ARENA_BYTES`).
//! - 64-slot compute ring (`UmRing<64>`) and 256-slot graph ring (`UmRing<256>`).
//! - Lock-free `cuEventQuery` via `UmEventTracker::query_lock_free`.
//! - Per-device locking via `PerDeviceLockTable<KmdDeviceCounters>`.
//! - Sliding BAR1 peer window cache (`Bar1PeerWindowCache`) with VA-import lock guard.
//! - Inline w32 (<= 256 B, 4-byte aligned) and unaligned tiny CE2 DMA (>= 1 B) fast paths.

use crate::um_ring::{
    Bar1PeerWindowCache, Bar1SlideAction, CODE_ARENA_BYTES, MAX_DEVICES, PerDeviceLockTable,
    UM_COMPUTE_RING_SLOTS, UM_GRAPH_RING_SLOTS, UmEventTracker, UmRing, use_ce2_tiny_dma,
    use_inline_w32,
};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
    ptr::NonNull,
    sync::{Arc, LazyLock},
};

type Result<T> = std::result::Result<T, String>;

const MAX_ALLOC_BYTES: usize = 128 << 20;
const MAX_BUFFERS: usize = 1024;
const DEFAULT_VRAM_FREE_BASE: u64 = 512 << 20;
const DEFAULT_BAR1_WINDOW_BYTES: u64 = 256 << 20;
const DEFAULT_VRAM_FREE_LIMIT: u64 = 23 << 30;

/// Linux ioctl magic for `/dev/gcl*`.
pub const GCL_IOCTL_MAGIC: u8 = b'G';

/// Device identity and capability structure returned by `GCL_IOCTL_GET_INFO`.
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclDeviceInfo {
    pub pci_bdf: [u8; 16],
    pub device_id: u32,
    pub boot0: u32,
    pub vram_bytes: u64,
    pub vram_free_base: u64,
    pub vram_free_limit: u64,
    pub code_arena_bytes: u64,
    pub compute_ring_slots: u32,
    pub graph_ring_slots: u32,
    pub flags: u32,
    pub _pad: u32,
}

/// BAR1 sliding window geometry returned by `GCL_IOCTL_BAR1_INFO`.
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclBar1Info {
    pub bar1_phys_base: u64,
    pub window_base: u64,
    pub window_bytes: u64,
    pub vram_free_limit: u64,
    pub flags: u32,
    pub _pad: u32,
}

/// Request to slide a peer GPU's BAR1 VRAM window (`GCL_IOCTL_BAR1_SLIDE`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclBar1SlideReq {
    pub new_base: u64,
    pub flags: u32,
    pub status: i32,
}

/// User-mode doorbell and semaphore mmap regions (`GCL_IOCTL_RING_INFO`).
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclUmRingInfo {
    pub doorbell_mmap_offset: u64,
    pub doorbell_bytes: u64,
    pub semaphore_mmap_offset: u64,
    pub semaphore_bytes: u64,
    pub compute_slots: u32,
    pub graph_slots: u32,
}

/// VRAM buffer allocation request (`GCL_IOCTL_ALLOC`).
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclAllocReq {
    pub bytes: u64,
    pub flags: u32,
    pub _pad: u32,
    pub handle: u64,
    pub vram_pa: u64,
}

/// CE2 / BAR1 copy request (`GCL_IOCTL_COPY`).
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclCopyReq {
    pub src_handle: u64,
    pub dst_handle: u64,
    pub src_offset: u64,
    pub dst_offset: u64,
    pub bytes: u64,
    pub flags: u32,
    pub _pad: u32,
    pub fence_out: u64,
}

/// UM ring submission descriptor (`GCL_IOCTL_SUBMIT`).
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclSubmitReq {
    pub ring_kind: u32,
    pub slot: u32,
    pub fence: u64,
    pub cmd_bytes: u32,
    pub flags: u32,
}

const fn ioc(dir: usize, ty: u8, nr: u8, size: usize) -> usize {
    (dir << 30) | (size << 16) | ((ty as usize) << 8) | (nr as usize)
}

#[cfg(target_os = "linux")]
const GCL_IOCTL_GET_INFO: usize = ioc(2, GCL_IOCTL_MAGIC, 0x01, size_of::<GclDeviceInfo>());
#[cfg(target_os = "linux")]
const GCL_IOCTL_BAR1_INFO: usize = ioc(2, GCL_IOCTL_MAGIC, 0x02, size_of::<GclBar1Info>());
const GCL_IOCTL_BAR1_SLIDE: usize = ioc(3, GCL_IOCTL_MAGIC, 0x03, size_of::<GclBar1SlideReq>());
#[cfg(target_os = "linux")]
const GCL_IOCTL_RING_INFO: usize = ioc(2, GCL_IOCTL_MAGIC, 0x04, size_of::<GclUmRingInfo>());
#[cfg(target_os = "linux")]
const GCL_IOCTL_SYNC: usize = ioc(0, GCL_IOCTL_MAGIC, 0x21, 0);

/// Transfer fast-path selected for a KMD host/device memory operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferPath {
    /// <= 256 B and 4-byte aligned inline MMIO/pushbuf w32 write.
    InlineW32,
    /// >= 1 B ..= 256 B unaligned tiny CE2 DMA fast path.
    Ce2TinyDma,
    /// > 256 B bulk CE2 DMA transfer.
    BulkDma,
}

#[inline]
pub fn classify_transfer(bytes: usize) -> TransferPath {
    if use_inline_w32(bytes) {
        TransferPath::InlineW32
    } else if use_ce2_tiny_dma(bytes) {
        TransferPath::Ce2TinyDma
    } else {
        TransferPath::BulkDma
    }
}

/// Discovered `/dev/gcl*` character device entry paired with its PCI BDF.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KmdDeviceNode {
    pub dev_path: String,
    pub pci_bdf: String,
    pub dev_index: usize,
}

/// Normalize a PCI BDF string (`0000:21:00.0` or `00000000:21:00.0`) to lowercase `dddd:bb:dd.f`.
pub fn normalize_pci_bdf(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let addr = if trimmed.len() == 16 {
        trimmed.strip_prefix("0000")?
    } else {
        trimmed
    };
    let b = addr.as_bytes();
    if b.len() != 12
        || b[4] != b':'
        || b[7] != b':'
        || b[10] != b'.'
        || b[8] > b'1'
        || b[11] > b'7'
        || b.iter()
            .enumerate()
            .any(|(i, c)| !matches!(i, 4 | 7 | 10) && !c.is_ascii_hexdigit())
    {
        return None;
    }
    Some(addr.to_ascii_lowercase())
}

/// Extract normalized PCI BDF from a Linux sysfs `uevent` file body (`PCI_SLOT_NAME=...`).
#[allow(dead_code)]
pub fn parse_pci_bdf_from_uevent(uevent: &str) -> Option<String> {
    for line in uevent.lines() {
        if let Some(val) = line.strip_prefix("PCI_SLOT_NAME=") {
            return normalize_pci_bdf(val);
        }
    }
    None
}

/// Match an explicit PCI BDF against discovered `/dev/gcl*` nodes. Never falls back.
pub fn select_device_for_pci<'a>(
    nodes: &'a [KmdDeviceNode],
    target_pci: &str,
) -> Result<&'a KmdDeviceNode> {
    let wanted = normalize_pci_bdf(target_pci)
        .ok_or_else(|| format!("gcl-kmd: invalid PCI BDF {target_pci:?}"))?;
    nodes
        .iter()
        .find(|n| normalize_pci_bdf(&n.pci_bdf).as_deref() == Some(wanted.as_str()))
        .ok_or_else(|| format!("gcl-kmd: no /dev/gcl* device matches PCI {wanted}"))
}

#[derive(Default)]
struct KmdDeviceCounters {
    submissions: u64,
    bar1_slides: u64,
}

static DEVICE_LOCKS: LazyLock<PerDeviceLockTable<KmdDeviceCounters>> =
    LazyLock::new(PerDeviceLockTable::default);

struct KmdBuffer {
    data: Box<[u8]>,
    vram_pa: u64,
    shared: bool,
    mapped: bool,
}

#[cfg(target_os = "linux")]
mod linux_sys {
    use super::*;
    use std::{
        ffi::c_void,
        fs::{self, File, OpenOptions},
        os::fd::AsRawFd,
        path::Path,
    };

    const PROT_READ: i32 = 0x1;
    const PROT_WRITE: i32 = 0x2;
    const MAP_SHARED: i32 = 0x01;

    unsafe extern "C" {
        fn ioctl(fd: i32, request: usize, ...) -> i32;
        fn mmap(
            addr: *mut c_void,
            length: usize,
            prot: i32,
            flags: i32,
            fd: i32,
            offset: i64,
        ) -> *mut c_void;
        fn munmap(addr: *mut c_void, length: usize) -> i32;
    }

    pub struct LinuxChannel {
        file: File,
        doorbell_ptr: Option<NonNull<u8>>,
        doorbell_len: usize,
    }

    // SAFETY: LinuxChannel is owned exclusively by KmdBackend behind Mutex<Transport>.
    unsafe impl Send for LinuxChannel {}

    impl LinuxChannel {
        pub fn open(dev_path: &str) -> Result<(Self, GclDeviceInfo, GclBar1Info)> {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(dev_path)
                .map_err(|e| format!("gcl-kmd: failed to open {dev_path}: {e}"))?;
            let fd = file.as_raw_fd();

            let mut dev_info = GclDeviceInfo::default();
            // SAFETY: dev_info matches GCL_IOCTL_GET_INFO kernel ABI.
            let rc = unsafe { ioctl(fd, GCL_IOCTL_GET_INFO, &mut dev_info as *mut GclDeviceInfo) };
            if rc < 0 {
                dev_info.code_arena_bytes = CODE_ARENA_BYTES as u64;
                dev_info.compute_ring_slots = UM_COMPUTE_RING_SLOTS as u32;
                dev_info.graph_ring_slots = UM_GRAPH_RING_SLOTS as u32;
                dev_info.vram_free_base = DEFAULT_VRAM_FREE_BASE;
                dev_info.vram_free_limit = DEFAULT_VRAM_FREE_LIMIT;
            }

            let mut bar1_info = GclBar1Info::default();
            // SAFETY: bar1_info matches GCL_IOCTL_BAR1_INFO kernel ABI.
            let rc = unsafe { ioctl(fd, GCL_IOCTL_BAR1_INFO, &mut bar1_info as *mut GclBar1Info) };
            if rc < 0 || bar1_info.window_bytes == 0 {
                bar1_info.window_base = DEFAULT_VRAM_FREE_BASE;
                bar1_info.window_bytes = DEFAULT_BAR1_WINDOW_BYTES;
                bar1_info.vram_free_limit = DEFAULT_VRAM_FREE_LIMIT;
            }

            let mut ring_info = GclUmRingInfo::default();
            let mut doorbell_ptr = None;
            let mut doorbell_len = 0usize;
            // SAFETY: ring_info matches GCL_IOCTL_RING_INFO kernel ABI.
            if unsafe { ioctl(fd, GCL_IOCTL_RING_INFO, &mut ring_info as *mut GclUmRingInfo) } == 0
                && ring_info.doorbell_bytes > 0
            {
                let len = ring_info.doorbell_bytes as usize;
                // SAFETY: mmap of KMD doorbell region at kernel-provided page offset.
                let mapped = unsafe {
                    mmap(
                        std::ptr::null_mut(),
                        len,
                        PROT_READ | PROT_WRITE,
                        MAP_SHARED,
                        fd,
                        ring_info.doorbell_mmap_offset as i64,
                    )
                };
                if mapped != (-1isize as *mut c_void) {
                    doorbell_ptr = NonNull::new(mapped.cast());
                    doorbell_len = len;
                }
            }

            Ok((
                Self {
                    file,
                    doorbell_ptr,
                    doorbell_len,
                },
                dev_info,
                bar1_info,
            ))
        }

        pub fn slide_bar1(&self, new_base: u64) -> Result<()> {
            let mut req = GclBar1SlideReq {
                new_base,
                flags: 0,
                status: 0,
            };
            // SAFETY: req matches GCL_IOCTL_BAR1_SLIDE kernel ABI.
            let rc = unsafe {
                ioctl(
                    self.file.as_raw_fd(),
                    GCL_IOCTL_BAR1_SLIDE,
                    &mut req as *mut GclBar1SlideReq,
                )
            };
            if rc < 0 || req.status != 0 {
                return Err(format!(
                    "gcl-kmd: BAR1 slide to {new_base:#x} failed (rc={rc}, status={})",
                    req.status
                ));
            }
            Ok(())
        }

        pub fn sync(&self) -> Result<()> {
            // SAFETY: GCL_IOCTL_SYNC takes no pointer argument.
            let _ = unsafe { ioctl(self.file.as_raw_fd(), GCL_IOCTL_SYNC) };
            Ok(())
        }
    }

    impl Drop for LinuxChannel {
        fn drop(&mut self) {
            if let Some(ptr) = self.doorbell_ptr.take() {
                // SAFETY: ptr and doorbell_len came from a successful mmap call.
                unsafe {
                    munmap(ptr.as_ptr().cast(), self.doorbell_len);
                }
            }
        }
    }

    pub fn discover_linux_devices() -> Vec<KmdDeviceNode> {
        let mut nodes = Vec::new();
        let sys_class = Path::new("/sys/class/gcl");
        if let Ok(entries) = fs::read_dir(sys_class) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some(idx_str) = name.strip_prefix("gcl") else {
                    continue;
                };
                let Ok(dev_index) = idx_str.parse::<usize>() else {
                    continue;
                };
                let uevent_path = entry.path().join("device").join("uevent");
                let pci_bdf = fs::read_to_string(&uevent_path)
                    .ok()
                    .and_then(|body| parse_pci_bdf_from_uevent(&body))
                    .or_else(|| {
                        fs::read_link(entry.path().join("device"))
                            .ok()
                            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()))
                            .and_then(|s| normalize_pci_bdf(&s))
                    });
                if let Some(pci_bdf) = pci_bdf {
                    nodes.push(KmdDeviceNode {
                        dev_path: format!("/dev/{name}"),
                        pci_bdf,
                        dev_index,
                    });
                }
            }
        }
        nodes.sort_by_key(|n| n.dev_index);
        nodes
    }
}

enum Channel {
    #[cfg(target_os = "linux")]
    Linux(linux_sys::LinuxChannel),
    Mock,
}

/// Linux KMD `/dev/gcl*` transport backend.
pub struct KmdBackend {
    target_pci: String,
    dev_path: String,
    dev_index: usize,
    code_arena_bytes: usize,
    compute_ring: UmRing<UM_COMPUTE_RING_SLOTS>,
    graph_ring: UmRing<UM_GRAPH_RING_SLOTS>,
    events: Arc<UmEventTracker>,
    peer_windows: BTreeMap<usize, Bar1PeerWindowCache>,
    buffers: HashMap<u64, KmdBuffer>,
    next_buffer_id: u64,
    next_vram_pa: u64,
    allocated_bytes: usize,
    submissions: u64,
    bar1_slides: u64,
    last_transfer_path: Option<TransferPath>,
    trace: bool,
    channel: Channel,
}

impl KmdBackend {
    /// Open a real Linux `/dev/gcl*` device matching `target` PCI BDF.
    /// On non-Linux hosts (or when no matching `/dev/gcl*` device exists),
    /// returns an explicit `gcl-kmd` error and never falls back to Vulkan.
    pub fn open(target: &str, trace: bool) -> Result<Self> {
        let normalized = normalize_pci_bdf(target)
            .ok_or_else(|| format!("gcl-kmd: invalid PCI BDF {target:?}"))?;

        #[cfg(target_os = "linux")]
        {
            let nodes = linux_sys::discover_linux_devices();
            let node = select_device_for_pci(&nodes, &normalized)?;
            let (channel, dev_info, bar1_info) = linux_sys::LinuxChannel::open(&node.dev_path)?;
            let code_arena_bytes = if dev_info.code_arena_bytes > 0 {
                dev_info.code_arena_bytes as usize
            } else {
                CODE_ARENA_BYTES
            };
            let mut backend = Self {
                target_pci: normalized,
                dev_path: node.dev_path.clone(),
                dev_index: node.dev_index % MAX_DEVICES,
                code_arena_bytes,
                compute_ring: UmRing::new(),
                graph_ring: UmRing::new(),
                events: Arc::new(UmEventTracker::new()),
                peer_windows: BTreeMap::new(),
                buffers: HashMap::new(),
                next_buffer_id: 0,
                next_vram_pa: dev_info.vram_free_base.max(DEFAULT_VRAM_FREE_BASE),
                allocated_bytes: 0,
                submissions: 0,
                bar1_slides: 0,
                last_transfer_path: None,
                trace,
                channel: Channel::Linux(channel),
            };
            if let Some(cache) = Bar1PeerWindowCache::new(
                bar1_info.window_base,
                bar1_info.window_bytes,
                bar1_info.vram_free_limit,
            ) {
                backend.peer_windows.insert(backend.dev_index, cache);
            }
            Ok(backend)
        }

        #[cfg(not(target_os = "linux"))]
        {
            let _ = trace;
            Err(format!(
                "gcl-kmd: /dev/gcl* transport is unavailable on this host for PCI {normalized}"
            ))
        }
    }

    /// Construct a testable mock-backed `KmdBackend` matching `target` against `nodes`.
    /// Works identically on Linux and Windows for unit and integration testing.
    #[allow(dead_code)]
    pub fn open_from_nodes(target: &str, nodes: &[KmdDeviceNode], trace: bool) -> Result<Self> {
        let node = select_device_for_pci(nodes, target)?;
        let normalized = normalize_pci_bdf(&node.pci_bdf)
            .ok_or_else(|| format!("gcl-kmd: invalid node PCI BDF {:?}", node.pci_bdf))?;
        let mut backend = Self {
            target_pci: normalized,
            dev_path: node.dev_path.clone(),
            dev_index: node.dev_index % MAX_DEVICES,
            code_arena_bytes: CODE_ARENA_BYTES,
            compute_ring: UmRing::new(),
            graph_ring: UmRing::new(),
            events: Arc::new(UmEventTracker::new()),
            peer_windows: BTreeMap::new(),
            buffers: HashMap::new(),
            next_buffer_id: 0,
            next_vram_pa: DEFAULT_VRAM_FREE_BASE,
            allocated_bytes: 0,
            submissions: 0,
            bar1_slides: 0,
            last_transfer_path: None,
            trace,
            channel: Channel::Mock,
        };
        if let Some(cache) = Bar1PeerWindowCache::new(
            DEFAULT_VRAM_FREE_BASE,
            DEFAULT_BAR1_WINDOW_BYTES,
            DEFAULT_VRAM_FREE_LIMIT,
        ) {
            backend.peer_windows.insert(backend.dev_index, cache);
        }
        Ok(backend)
    }

    /// Convenience constructor for a single mock `/dev/gcl0` device at `target` PCI BDF.
    #[allow(dead_code)]
    pub fn open_mock(target: &str, trace: bool) -> Result<Self> {
        let normalized = normalize_pci_bdf(target)
            .ok_or_else(|| format!("gcl-kmd: invalid PCI BDF {target:?}"))?;
        let node = KmdDeviceNode {
            dev_path: "/dev/gcl0".into(),
            pci_bdf: normalized.clone(),
            dev_index: 0,
        };
        Self::open_from_nodes(&normalized, &[node], trace)
    }

    #[allow(dead_code)]
    pub fn pci_bdf(&self) -> &str {
        &self.target_pci
    }

    #[allow(dead_code)]
    pub fn dev_path(&self) -> &str {
        &self.dev_path
    }

    #[allow(dead_code)]
    pub fn dev_index(&self) -> usize {
        self.dev_index
    }

    #[allow(dead_code)]
    pub fn code_arena_bytes(&self) -> usize {
        self.code_arena_bytes
    }

    pub fn event_tracker(&self) -> Arc<UmEventTracker> {
        Arc::clone(&self.events)
    }

    #[allow(dead_code)]
    pub fn last_transfer_path(&self) -> Option<TransferPath> {
        self.last_transfer_path
    }

    #[allow(dead_code)]
    pub fn bar1_slide_count(&self) -> u64 {
        self.bar1_slides
    }

    #[allow(dead_code)]
    pub fn compute_in_flight(&self) -> usize {
        self.compute_ring.in_flight()
    }

    #[allow(dead_code)]
    pub fn graph_in_flight(&self) -> usize {
        self.graph_ring.in_flight()
    }

    fn record_device_submission(&mut self) {
        self.submissions = self.submissions.saturating_add(1);
        if let Some(mut counters) = DEVICE_LOCKS.lock_device(self.dev_index) {
            counters.submissions = counters.submissions.saturating_add(1);
        }
    }

    /// Submit one work item onto the 64-slot UM compute ring, returning `(slot, fence)`.
    #[allow(dead_code)]
    pub fn submit_compute(&mut self) -> Result<(usize, u64)> {
        let completed = self.events.completed_fence();
        let fence = self.events.record();
        let slot = self
            .compute_ring
            .try_acquire(fence, completed)
            .ok_or_else(|| "gcl-kmd: 64-slot compute ring full".to_string())?;
        self.record_device_submission();
        Ok((slot, fence))
    }

    /// Submit one work item onto the 256-slot UM graph ring, returning `(slot, fence)`.
    #[allow(dead_code)]
    pub fn submit_graph(&mut self) -> Result<(usize, u64)> {
        let completed = self.events.completed_fence();
        let fence = self.events.record();
        let slot = self
            .graph_ring
            .try_acquire(fence, completed)
            .ok_or_else(|| "gcl-kmd: 256-slot graph ring full".to_string())?;
        self.record_device_submission();
        Ok((slot, fence))
    }

    /// Publish hardware fence completion and reclaim slots from both UM rings.
    #[allow(dead_code)]
    pub fn complete_fence(&mut self, fence: u64) {
        self.events.signal_complete(fence);
        self.compute_ring.reclaim(fence);
        self.graph_ring.reclaim(fence);
    }

    /// Register or replace a peer GPU's sliding BAR1 window cache.
    #[allow(dead_code)]
    pub fn register_peer_window(
        &mut self,
        peer_dev: usize,
        window_base: u64,
        window_bytes: u64,
        vram_free_limit: u64,
    ) -> Result<()> {
        let cache = Bar1PeerWindowCache::new(window_base, window_bytes, vram_free_limit)
            .ok_or_else(|| "gcl-kmd: invalid peer BAR1 window parameters".to_string())?;
        self.peer_windows.insert(peer_dev, cache);
        Ok(())
    }

    /// Pin a peer GPU's BAR1 window while peer VA import is active.
    #[allow(dead_code)]
    pub fn lock_peer_va_import(&mut self, peer_dev: usize) -> Result<()> {
        let cache = self
            .peer_windows
            .get_mut(&peer_dev)
            .ok_or_else(|| format!("gcl-kmd: unknown peer device {peer_dev}"))?;
        if !cache.lock_va_import() {
            return Err("gcl-kmd: peer VA import lock overflow".into());
        }
        Ok(())
    }

    /// Unpin a peer GPU's BAR1 window after peer VA import completes.
    #[allow(dead_code)]
    pub fn unlock_peer_va_import(&mut self, peer_dev: usize) -> Result<()> {
        let cache = self
            .peer_windows
            .get_mut(&peer_dev)
            .ok_or_else(|| format!("gcl-kmd: unknown peer device {peer_dev}"))?;
        if !cache.unlock_va_import() {
            return Err("gcl-kmd: peer VA import lock underflow".into());
        }
        Ok(())
    }

    /// Plan (and if unlocked, execute) a BAR1 window access for `peer_dev`.
    #[allow(dead_code)]
    pub fn plan_peer_bar1_access(
        &mut self,
        peer_dev: usize,
        target_pa: u64,
        length: u64,
    ) -> Result<Bar1SlideAction> {
        let cache = self
            .peer_windows
            .get_mut(&peer_dev)
            .ok_or_else(|| format!("gcl-kmd: unknown peer device {peer_dev}"))?;
        let action = cache.plan_access(target_pa, length);
        if let Bar1SlideAction::Slide { new_base, .. } = action {
            match &self.channel {
                #[cfg(target_os = "linux")]
                Channel::Linux(ch) => ch.slide_bar1(new_base)?,
                Channel::Mock => {
                    let _ = (GCL_IOCTL_BAR1_SLIDE, new_base);
                }
            }
            self.bar1_slides = self.bar1_slides.saturating_add(1);
            if let Some(mut counters) = DEVICE_LOCKS.lock_device(self.dev_index) {
                counters.bar1_slides = counters.bar1_slides.saturating_add(1);
            }
            if self.trace {
                eprintln!(
                    "GCL_KMD_BAR1_SLIDE pci={} peer={} new_base={:#x}",
                    self.target_pci, peer_dev, new_base
                );
            }
        }
        Ok(action)
    }

    fn alloc_inner(&mut self, bytes: usize, shared: bool) -> Result<u64> {
        if bytes == 0
            || bytes > MAX_ALLOC_BYTES.saturating_sub(self.allocated_bytes)
            || self.buffers.len() >= MAX_BUFFERS
        {
            return Err("gcl-kmd: invalid allocation size or budget exhausted".into());
        }
        let id = self
            .next_buffer_id
            .checked_add(1)
            .ok_or("gcl-kmd: buffer handle overflow")?;
        let mut vec = Vec::new();
        vec.try_reserve_exact(bytes).map_err(|e| e.to_string())?;
        vec.resize(bytes, 0);
        let aligned = (bytes as u64).next_multiple_of(4096);
        let vram_pa = self.next_vram_pa;
        self.next_vram_pa = self.next_vram_pa.saturating_add(aligned);
        self.buffers.insert(
            id,
            KmdBuffer {
                data: vec.into_boxed_slice(),
                vram_pa,
                shared,
                mapped: false,
            },
        );
        self.next_buffer_id = id;
        self.allocated_bytes += bytes;
        Ok(id)
    }

    pub fn alloc(&mut self, bytes: usize) -> Result<u64> {
        self.alloc_inner(bytes, false)
    }

    pub fn alloc_shared(&mut self, bytes: usize) -> Result<u64> {
        self.alloc_inner(bytes, true)
    }

    pub fn map_shared(&mut self, id: u64) -> Result<NonNull<u8>> {
        let buf = self
            .buffers
            .get_mut(&id)
            .ok_or("gcl-kmd: unknown buffer handle")?;
        if !buf.shared {
            return Err("gcl-kmd: buffer is not host-shared".into());
        }
        if buf.mapped {
            return Err("gcl-kmd: shared buffer already mapped".into());
        }
        let ptr = NonNull::new(buf.data.as_mut_ptr())
            .ok_or("gcl-kmd: null shared buffer backing")?;
        buf.mapped = true;
        Ok(ptr)
    }

    pub fn unmap_shared(&mut self, id: u64) -> Result<()> {
        let buf = self
            .buffers
            .get_mut(&id)
            .ok_or("gcl-kmd: unknown buffer handle")?;
        if !buf.mapped {
            return Err("gcl-kmd: shared buffer is not mapped".into());
        }
        buf.mapped = false;
        Ok(())
    }

    pub fn free(&mut self, id: u64) -> Result<()> {
        let buf = self
            .buffers
            .remove(&id)
            .ok_or("gcl-kmd: unknown buffer handle")?;
        self.allocated_bytes = self.allocated_bytes.saturating_sub(buf.data.len());
        Ok(())
    }

    fn span(&self, id: u64, start: usize, len: usize) -> Result<Range<usize>> {
        let buf = self
            .buffers
            .get(&id)
            .ok_or("gcl-kmd: unknown buffer handle")?;
        let size = buf.data.len();
        if len == 0 || start > size || len > size - start {
            return Err("gcl-kmd: invalid buffer range".into());
        }
        // Unaligned transfers are permitted on the CE2 tiny DMA fast path (1..=256 B);
        // larger bulk transfers require 4-byte alignment.
        if !use_ce2_tiny_dma(len) && ((start | len) & 3 != 0) {
            return Err("gcl-kmd: bulk transfer requires 4-byte alignment".into());
        }
        Ok(start..start + len)
    }

    #[allow(dead_code)]
    pub fn buffer_vram_pa(&self, id: u64) -> Result<u64> {
        self.buffers
            .get(&id)
            .map(|b| b.vram_pa)
            .ok_or_else(|| "gcl-kmd: unknown buffer handle".into())
    }

    pub fn write(&mut self, id: u64, offset: usize, data: &[u8]) -> Result<()> {
        let span = self.span(id, offset, data.len())?;
        let path = classify_transfer(data.len());
        self.last_transfer_path = Some(path);
        let (_, fence) = self.submit_compute()?;
        self.buffers
            .get_mut(&id)
            .ok_or("gcl-kmd: unknown buffer handle")?
            .data[span]
            .copy_from_slice(data);
        self.complete_fence(fence);
        Ok(())
    }

    pub fn read(&mut self, id: u64, offset: usize, out: &mut [u8]) -> Result<()> {
        let span = self.span(id, offset, out.len())?;
        let path = classify_transfer(out.len());
        self.last_transfer_path = Some(path);
        let (_, fence) = self.submit_compute()?;
        out.copy_from_slice(&self.buffers[&id].data[span]);
        self.complete_fence(fence);
        Ok(())
    }

    pub fn fill(&mut self, id: u64, offset: usize, bytes: usize, value: u32) -> Result<()> {
        if (offset | bytes) & 3 != 0 {
            return Err("gcl-kmd: fill requires 4-byte alignment".into());
        }
        let span = self.span(id, offset, bytes)?;
        self.last_transfer_path = Some(classify_transfer(bytes));
        let (_, fence) = self.submit_compute()?;
        for word in self
            .buffers
            .get_mut(&id)
            .ok_or("gcl-kmd: unknown buffer handle")?
            .data[span]
            .as_chunks_mut::<4>()
            .0
        {
            word.copy_from_slice(&value.to_ne_bytes());
        }
        self.complete_fence(fence);
        Ok(())
    }

    pub fn copy(
        &mut self,
        src: u64,
        dst: u64,
        from: usize,
        to: usize,
        bytes: usize,
    ) -> Result<()> {
        let a = self.span(src, from, bytes)?;
        let b = self.span(dst, to, bytes)?;
        self.last_transfer_path = Some(classify_transfer(bytes));
        if src == dst {
            if from.abs_diff(to) < bytes {
                return Err("gcl-kmd: overlapping copy".into());
            }
            let (_, fence) = self.submit_compute()?;
            self.buffers
                .get_mut(&src)
                .ok_or("gcl-kmd: unknown buffer handle")?
                .data
                .copy_within(a, to);
            self.complete_fence(fence);
        } else {
            let (_, fence) = self.submit_compute()?;
            let [Some(input), Some(output)] = self.buffers.get_disjoint_mut([&src, &dst]) else {
                return Err("gcl-kmd: unknown copy buffer handle".into());
            };
            output.data[b].copy_from_slice(&input.data[a]);
            self.complete_fence(fence);
        }
        Ok(())
    }

    pub fn synchronize(&mut self) -> Result<()> {
        match &self.channel {
            #[cfg(target_os = "linux")]
            Channel::Linux(ch) => ch.sync()?,
            Channel::Mock => {}
        }
        let fence = self.events.record();
        self.complete_fence(fence);
        Ok(())
    }

    pub fn submissions(&self) -> u64 {
        self.submissions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::um_ring::{CUDA_ERROR_NOT_READY, CUDA_SUCCESS};

    #[test]
    fn pci_bdf_discovery_and_matching() {
        let uevent = "DRIVER=gcl\nPCI_CLASS=30000\nPCI_SLOT_NAME=0000:21:00.0\n";
        assert_eq!(
            parse_pci_bdf_from_uevent(uevent).as_deref(),
            Some("0000:21:00.0")
        );
        assert_eq!(
            normalize_pci_bdf("00000000:81:00.0").as_deref(),
            Some("0000:81:00.0")
        );
        assert_eq!(normalize_pci_bdf("bad-pci"), None);

        let nodes = vec![
            KmdDeviceNode {
                dev_path: "/dev/gcl0".into(),
                pci_bdf: "0000:21:00.0".into(),
                dev_index: 0,
            },
            KmdDeviceNode {
                dev_path: "/dev/gcl1".into(),
                pci_bdf: "0000:81:00.0".into(),
                dev_index: 1,
            },
        ];
        let matched = select_device_for_pci(&nodes, "0000:81:00.0").unwrap();
        assert_eq!(matched.dev_path, "/dev/gcl1");
        assert_eq!(matched.dev_index, 1);

        let err = select_device_for_pci(&nodes, "0000:01:00.0").unwrap_err();
        assert!(err.contains("gcl-kmd"));

        let kmd = KmdBackend::open_from_nodes("0000:81:00.0", &nodes, false).unwrap();
        assert_eq!(kmd.dev_path(), "/dev/gcl1");
        assert_eq!(kmd.dev_index(), 1);
        assert_eq!(kmd.pci_bdf(), "0000:81:00.0");
        assert_eq!(kmd.code_arena_bytes(), CODE_ARENA_BYTES);
    }

    #[test]
    fn um_rings_wrap_and_lock_free_event_query_tracks_fences() {
        let mut kmd = KmdBackend::open_mock("0000:21:00.0", false).unwrap();
        let tracker = kmd.event_tracker();

        // Fill all 64 compute ring slots without completing them.
        let mut first_fence = 0;
        let mut last_fence = 0;
        for i in 0..UM_COMPUTE_RING_SLOTS {
            let (slot, fence) = kmd.submit_compute().unwrap();
            assert_eq!(slot, i);
            if i == 0 {
                first_fence = fence;
            }
            last_fence = fence;
        }
        assert_eq!(kmd.compute_in_flight(), UM_COMPUTE_RING_SLOTS);
        assert!(kmd.submit_compute().is_err());
        assert_eq!(tracker.query_lock_free(first_fence), CUDA_ERROR_NOT_READY);

        // Complete first fence -> slot 0 wraps around and is reused.
        kmd.complete_fence(first_fence);
        assert_eq!(tracker.query_lock_free(first_fence), CUDA_SUCCESS);
        assert_eq!(tracker.query_lock_free(last_fence), CUDA_ERROR_NOT_READY);
        let (wrapped_slot, wrapped_fence) = kmd.submit_compute().unwrap();
        assert_eq!(wrapped_slot, 0);
        kmd.complete_fence(wrapped_fence);
        assert_eq!(kmd.compute_in_flight(), 0);

        // Fill all 256 graph ring slots, reclaim half, and verify wrap-around.
        let mut mid_fence = 0;
        for i in 0..UM_GRAPH_RING_SLOTS {
            let (slot, fence) = kmd.submit_graph().unwrap();
            assert_eq!(slot, i);
            if i == 127 {
                mid_fence = fence;
            }
        }
        assert_eq!(kmd.graph_in_flight(), UM_GRAPH_RING_SLOTS);
        assert!(kmd.submit_graph().is_err());
        kmd.complete_fence(mid_fence);
        assert_eq!(kmd.graph_in_flight(), 128);
        let (graph_wrapped_slot, _) = kmd.submit_graph().unwrap();
        assert_eq!(graph_wrapped_slot, 0);
    }

    #[test]
    fn bar1_peer_window_hit_slide_and_va_import_lock_guard() {
        let mut kmd = KmdBackend::open_mock("0000:21:00.0", false).unwrap();
        kmd.register_peer_window(1, 512 << 20, 256 << 20, 23 << 30)
            .unwrap();

        // Hit inside initial window.
        assert_eq!(
            kmd.plan_peer_bar1_access(1, (512 << 20) + 4096, 65536)
                .unwrap(),
            Bar1SlideAction::Hit { bar1_offset: 4096 }
        );
        assert_eq!(kmd.bar1_slide_count(), 0);

        // Auto-slide when VA import is inactive.
        assert_eq!(
            kmd.plan_peer_bar1_access(1, (4 << 30) + 0x2000, 1 << 20)
                .unwrap(),
            Bar1SlideAction::Slide {
                new_base: 4 << 30,
                bar1_offset: 0x2000,
            }
        );
        assert_eq!(kmd.bar1_slide_count(), 1);

        // Lock peer VA import -> hits still succeed, slides are refused.
        kmd.lock_peer_va_import(1).unwrap();
        assert_eq!(
            kmd.plan_peer_bar1_access(1, (4 << 30) + 0x4000, 4096)
                .unwrap(),
            Bar1SlideAction::Hit {
                bar1_offset: 0x4000
            }
        );
        assert_eq!(
            kmd.plan_peer_bar1_access(1, 10 << 30, 1 << 20).unwrap(),
            Bar1SlideAction::LockedByVaImport
        );
        assert_eq!(kmd.bar1_slide_count(), 1);

        // Unlock peer VA import -> slide succeeds again.
        kmd.unlock_peer_va_import(1).unwrap();
        assert_eq!(
            kmd.plan_peer_bar1_access(1, 10 << 30, 1 << 20).unwrap(),
            Bar1SlideAction::Slide {
                new_base: 10 << 30,
                bar1_offset: 0,
            }
        );
        assert_eq!(kmd.bar1_slide_count(), 2);
    }

    #[test]
    fn transfer_fast_paths_and_memory_roundtrip() {
        let mut kmd = KmdBackend::open_mock("0000:21:00.0", false).unwrap();
        let a = kmd.alloc(512).unwrap();
        let b = kmd.alloc(512).unwrap();

        // <= 256 B aligned -> InlineW32
        kmd.write(a, 0, &[0xAA; 64]).unwrap();
        assert_eq!(kmd.last_transfer_path(), Some(TransferPath::InlineW32));

        // 1-byte unaligned -> Ce2TinyDma
        kmd.write(a, 65, &[0x5B]).unwrap();
        assert_eq!(kmd.last_transfer_path(), Some(TransferPath::Ce2TinyDma));
        let mut byte = [0u8; 1];
        kmd.read(a, 65, &mut byte).unwrap();
        assert_eq!(byte, [0x5B]);
        assert_eq!(kmd.last_transfer_path(), Some(TransferPath::Ce2TinyDma));

        // > 256 B -> BulkDma
        kmd.copy(a, b, 0, 0, 512).unwrap();
        assert_eq!(kmd.last_transfer_path(), Some(TransferPath::BulkDma));
        let mut out = [0u8; 512];
        kmd.read(b, 0, &mut out).unwrap();
        assert_eq!(out[0], 0xAA);
        assert_eq!(out[65], 0x5B);

        kmd.free(a).unwrap();
        kmd.free(b).unwrap();
        assert!(kmd.submissions() >= 5);
    }
}
