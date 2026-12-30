//! HIP / HSA runtime ABI types, [`AmdBackend`] trait, [`AmdRuntime`], and [`MockAmdBackend`].

use std::collections::BTreeMap;

use crate::hsaco::{HsacoModule, parse_hsaco};

pub const GIB: u64 = 1024 * 1024 * 1024;
pub const MIB: u64 = 1024 * 1024;

pub const HIP_DEVICE_P2P_ACCESS: u32 = 1 << 0;
pub const HIP_DEVICE_P2P_ATOMICS: u32 = 1 << 1;
pub const HIP_DEVICE_P2P_XGMI: u32 = 1 << 2;

/// HIP runtime error codes (`hipError_t`).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HipResult {
    Success = 0,
    ErrorInvalidValue = 1,
    ErrorOutOfMemory = 2,
    ErrorNotInitialized = 3,
    ErrorDeinitialized = 4,
    ErrorInvalidSymbol = 13,
    ErrorInvalidDevice = 101,
    ErrorInvalidImage = 200,
    ErrorInvalidContext = 201,
    ErrorInvalidHandle = 400,
    ErrorNotFound = 500,
    ErrorNotReady = 600,
    ErrorLaunchFailure = 719,
    ErrorNotSupported = 801,
    ErrorUnknown = 999,
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HipMemcpyKind {
    HostToHost = 0,
    HostToDevice = 1,
    DeviceToHost = 2,
    DeviceToDevice = 3,
    Default = 4,
}

impl HipMemcpyKind {
    pub fn from_raw(v: i32) -> Result<Self, HipResult> {
        match v {
            0 => Ok(Self::HostToHost),
            1 => Ok(Self::HostToDevice),
            2 => Ok(Self::DeviceToHost),
            3 => Ok(Self::DeviceToDevice),
            4 => Ok(Self::Default),
            _ => Err(HipResult::ErrorInvalidValue),
        }
    }
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HipStreamHandle(pub u64);
impl HipStreamHandle {
    pub fn raw(self) -> u64 {
        self.0
    }
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HipEventHandle(pub u64);
impl HipEventHandle {
    pub fn raw(self) -> u64 {
        self.0
    }
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HipModuleHandle(pub u64);
impl HipModuleHandle {
    pub fn raw(self) -> u64 {
        self.0
    }
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HipFunctionHandle(pub u64);
impl HipFunctionHandle {
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// Architectural descriptor for an AMD GPU device.
#[derive(Debug, Clone)]
pub struct AmdDeviceDescriptor {
    pub ordinal: usize,
    pub pci_vendor_id: u16,
    pub device_id: u16,
    pub name: String,
    pub gcn_arch_name: String,
    pub gcn_arch: i32,
    pub vram_bytes: u64,
    pub wave_size: u32,
    pub cu_count: u32,
    pub lds_bytes_per_cu: u32,
    pub clock_mhz: u32,
    pub num_xcds: u32,
    pub supports_xgmi: bool,
    pub full_rate_fp64: bool,
}

impl AmdDeviceDescriptor {
    pub fn rx_7900_xtx(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x744C,
            name: "AMD Radeon RX 7900 XTX".into(),
            gcn_arch_name: "gfx1100".into(),
            gcn_arch: 1100,
            vram_bytes: 24 * GIB,
            wave_size: 32,
            cu_count: 96,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2500,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn pro_w7900(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x7448,
            name: "AMD Radeon Pro W7900".into(),
            gcn_arch_name: "gfx1100".into(),
            gcn_arch: 1100,
            vram_bytes: 48 * GIB,
            wave_size: 32,
            cu_count: 96,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2500,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn rx_7800_xt(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x747E,
            name: "AMD Radeon RX 7800 XT".into(),
            gcn_arch_name: "gfx1101".into(),
            gcn_arch: 1101,
            vram_bytes: 16 * GIB,
            wave_size: 32,
            cu_count: 60,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2430,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn rx_9070_xt(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x7550,
            name: "AMD Radeon RX 9070 XT".into(),
            gcn_arch_name: "gfx1201".into(),
            gcn_arch: 1201,
            vram_bytes: 16 * GIB,
            wave_size: 32,
            cu_count: 64,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2970,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn rx_9070(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x7551,
            name: "AMD Radeon RX 9070".into(),
            gcn_arch_name: "gfx1201".into(),
            gcn_arch: 1201,
            vram_bytes: 16 * GIB,
            wave_size: 32,
            cu_count: 56,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2520,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn mi300x(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x74A1,
            name: "AMD Instinct MI300X".into(),
            gcn_arch_name: "gfx942".into(),
            gcn_arch: 942,
            vram_bytes: 192 * GIB,
            wave_size: 64,
            cu_count: 304,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2100,
            num_xcds: 8,
            supports_xgmi: true,
            full_rate_fp64: true,
        }
    }

    pub fn mi300a(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x74A0,
            name: "AMD Instinct MI300A".into(),
            gcn_arch_name: "gfx942".into(),
            gcn_arch: 942,
            vram_bytes: 128 * GIB,
            wave_size: 64,
            cu_count: 228,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2100,
            num_xcds: 6,
            supports_xgmi: true,
            full_rate_fp64: true,
        }
    }

    pub fn mi325x(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x74A5,
            name: "AMD Instinct MI325X".into(),
            gcn_arch_name: "gfx942".into(),
            gcn_arch: 942,
            vram_bytes: 256 * GIB,
            wave_size: 64,
            cu_count: 304,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2100,
            num_xcds: 8,
            supports_xgmi: true,
            full_rate_fp64: true,
        }
    }

    pub fn mi50(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x66A1,
            name: "AMD Instinct MI50 / Radeon VII".into(),
            gcn_arch_name: "gfx906".into(),
            gcn_arch: 906,
            vram_bytes: 32 * GIB,
            wave_size: 64,
            cu_count: 60,
            lds_bytes_per_cu: 65536,
            clock_mhz: 1725,
            num_xcds: 1,
            supports_xgmi: true,
            full_rate_fp64: true,
        }
    }

    pub fn mi100(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x738C,
            name: "AMD Instinct MI100".into(),
            gcn_arch_name: "gfx908".into(),
            gcn_arch: 908,
            vram_bytes: 32 * GIB,
            wave_size: 64,
            cu_count: 120,
            lds_bytes_per_cu: 65536,
            clock_mhz: 1502,
            num_xcds: 1,
            supports_xgmi: true,
            full_rate_fp64: true,
        }
    }

    pub fn mi250x(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x740C,
            name: "AMD Instinct MI250X".into(),
            gcn_arch_name: "gfx90a".into(),
            gcn_arch: 909,
            vram_bytes: 128 * GIB,
            wave_size: 64,
            cu_count: 220,
            lds_bytes_per_cu: 65536,
            clock_mhz: 1700,
            num_xcds: 2,
            supports_xgmi: true,
            full_rate_fp64: true,
        }
    }

    pub fn mi350x(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x75A0,
            name: "AMD Instinct MI350X".into(),
            gcn_arch_name: "gfx950".into(),
            gcn_arch: 950,
            vram_bytes: 288 * GIB,
            wave_size: 64,
            cu_count: 256,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2200,
            num_xcds: 8,
            supports_xgmi: true,
            full_rate_fp64: true,
        }
    }

    pub fn rx_5700_xt(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x731F,
            name: "AMD Radeon RX 5700 XT".into(),
            gcn_arch_name: "gfx1010".into(),
            gcn_arch: 1010,
            vram_bytes: 8 * GIB,
            wave_size: 32,
            cu_count: 40,
            lds_bytes_per_cu: 65536,
            clock_mhz: 1905,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn rx_6900_xt(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x73BF,
            name: "AMD Radeon RX 6900 XT".into(),
            gcn_arch_name: "gfx1030".into(),
            gcn_arch: 1030,
            vram_bytes: 16 * GIB,
            wave_size: 32,
            cu_count: 80,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2250,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn rx_6800(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x73A5,
            name: "AMD Radeon RX 6800".into(),
            gcn_arch_name: "gfx1030".into(),
            gcn_arch: 1030,
            vram_bytes: 16 * GIB,
            wave_size: 32,
            cu_count: 60,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2105,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn radeon_890m(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x150E,
            name: "AMD Radeon 890M".into(),
            gcn_arch_name: "gfx1150".into(),
            gcn_arch: 1150,
            vram_bytes: 16 * GIB,
            wave_size: 32,
            cu_count: 16,
            lds_bytes_per_cu: 65536,
            clock_mhz: 2900,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn rx_9060_xt(ordinal: usize) -> Self {
        Self {
            ordinal,
            pci_vendor_id: 0x1002,
            device_id: 0x7590,
            name: "AMD Radeon RX 9060 XT".into(),
            gcn_arch_name: "gfx1200".into(),
            gcn_arch: 1200,
            vram_bytes: 16 * GIB,
            wave_size: 32,
            cu_count: 32,
            lds_bytes_per_cu: 65536,
            clock_mhz: 3130,
            num_xcds: 1,
            supports_xgmi: false,
            full_rate_fp64: false,
        }
    }

    pub fn to_hip_prop(&self) -> HipDeviceProp {
        let mut prop = HipDeviceProp::default();
        let name_bytes = self.name.as_bytes();
        let ncopy = name_bytes.len().min(prop.name.len() - 1);
        prop.name[..ncopy].copy_from_slice(&name_bytes[..ncopy]);
        let arch_bytes = self.gcn_arch_name.as_bytes();
        let acopy = arch_bytes.len().min(prop.gcn_arch_name.len() - 1);
        prop.gcn_arch_name[..acopy].copy_from_slice(&arch_bytes[..acopy]);
        prop.total_global_mem = self.vram_bytes;
        prop.shared_mem_per_block = self.lds_bytes_per_cu as usize;
        prop.regs_per_block = 65536;
        prop.warp_size = self.wave_size as i32;
        prop.max_threads_per_block = 1024;
        prop.max_threads_dim = [1024, 1024, 1024];
        prop.max_grid_size = [i32::MAX, 65536, 65536];
        prop.clock_rate = (self.clock_mhz * 1000) as i32;
        prop.multi_processor_count = self.cu_count as i32;
        prop.pci_vendor_id = self.pci_vendor_id as i32;
        prop.pci_device_id = self.device_id as i32;
        prop.gcn_arch = self.gcn_arch;
        prop.is_multi_gpu_board = if self.num_xcds > 1 { 1 } else { 0 };
        prop
    }
}

/// C-ABI compatible HIP device properties (`hipDeviceProp_t` subset).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct HipDeviceProp {
    pub name: [u8; 256],
    pub total_global_mem: u64,
    pub shared_mem_per_block: usize,
    pub regs_per_block: i32,
    pub warp_size: i32,
    pub max_threads_per_block: i32,
    pub max_threads_dim: [i32; 3],
    pub max_grid_size: [i32; 3],
    pub clock_rate: i32,
    pub multi_processor_count: i32,
    pub pci_vendor_id: i32,
    pub pci_device_id: i32,
    pub gcn_arch: i32,
    pub gcn_arch_name: [u8; 256],
    pub is_multi_gpu_board: i32,
}

impl Default for HipDeviceProp {
    fn default() -> Self {
        Self {
            name: [0u8; 256],
            total_global_mem: 0,
            shared_mem_per_block: 0,
            regs_per_block: 0,
            warp_size: 64,
            max_threads_per_block: 1024,
            max_threads_dim: [1024, 1024, 1024],
            max_grid_size: [i32::MAX, 65536, 65536],
            clock_rate: 0,
            multi_processor_count: 0,
            pci_vendor_id: 0x1002,
            pci_device_id: 0,
            gcn_arch: 0,
            gcn_arch_name: [0u8; 256],
            is_multi_gpu_board: 0,
        }
    }
}

impl HipDeviceProp {
    pub fn name_str(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        std::str::from_utf8(&self.name[..len]).unwrap_or("")
    }

    pub fn gcn_arch_str(&self) -> &str {
        let len = self
            .gcn_arch_name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.gcn_arch_name.len());
        std::str::from_utf8(&self.gcn_arch_name[..len]).unwrap_or("")
    }
}

/// HSA AQL user-mode queue descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HsaAqlQueueDesc {
    pub ring_size: u32,
    pub wave_size: u32,
    pub flags: u32,
    pub priority: i32,
}

impl Default for HsaAqlQueueDesc {
    fn default() -> Self {
        Self {
            ring_size: 256,
            wave_size: 64,
            flags: 0,
            priority: 0,
        }
    }
}

/// Operations submitted to an [`AmdBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedAmdOp {
    Memcpy {
        dst: u64,
        src: u64,
        size: u64,
        kind: HipMemcpyKind,
    },
    Memset {
        dst: u64,
        value: u32,
        size: u64,
    },
    LaunchKernel {
        kernel_name: String,
        grid_dim: [u32; 3],
        block_dim: [u32; 3],
        shared_mem_bytes: u32,
        kernarg: Vec<u8>,
    },
    Barrier {
        dep_signals: [u64; 5],
        completion_signal: u64,
    },
}

/// Backend abstraction implemented by [`MockAmdBackend`] and [`crate::virtual_amd::VirtualAmdBackend`].
pub trait AmdBackend: Send + Sync {
    fn init(&mut self) -> Result<(), HipResult>;
    fn enumerate_devices(&self) -> Vec<AmdDeviceDescriptor>;
    fn device_properties(&self, device_idx: usize) -> Result<HipDeviceProp, HipResult>;
    fn alloc_device(&mut self, device_idx: usize, size: u64) -> Result<u64, HipResult>;
    fn alloc_host(&mut self, size: u64) -> Result<u64, HipResult>;
    fn free_mem(&mut self, ptr: u64) -> Result<(), HipResult>;
    fn create_aql_queue(&mut self, device_idx: usize, desc: &HsaAqlQueueDesc) -> Result<u64, HipResult>;
    fn destroy_aql_queue(&mut self, queue_token: u64) -> Result<(), HipResult>;
    fn submit_ops(
        &mut self,
        device_idx: usize,
        queue_token: u64,
        ops: &[RecordedAmdOp],
    ) -> Result<u64, HipResult>;
    fn sync_queue(&mut self, queue_token: u64) -> Result<(), HipResult>;
    fn can_access_peer(&self, device_idx: usize, peer_idx: usize) -> Result<(bool, u32), HipResult>;
    fn register_module(&mut self, _module: &HsacoModule) -> Result<(), HipResult> {
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct StreamState {
    device_idx: usize,
    queue_token: u64,
    pending_ops: Vec<RecordedAmdOp>,
}

#[derive(Debug, Clone)]
struct EventState {
    device_idx: usize,
    recorded: bool,
    signaled: bool,
}

#[derive(Debug, Clone)]
struct ModuleState {
    _device_idx: usize,
    parsed: HsacoModule,
}

#[derive(Debug, Clone)]
struct FunctionState {
    _module: HipModuleHandle,
    kernel_name: String,
}

/// Safe stateful HIP/HSA runtime orchestrating [`AmdBackend`].
pub struct AmdRuntime<B: AmdBackend> {
    backend: B,
    initialized: bool,
    active_device: usize,
    devices: Vec<AmdDeviceDescriptor>,
    default_queues: Vec<u64>,
    streams: BTreeMap<u64, StreamState>,
    events: BTreeMap<u64, EventState>,
    modules: BTreeMap<u64, ModuleState>,
    functions: BTreeMap<u64, FunctionState>,
    next_handle: u64,
}

impl<B: AmdBackend> AmdRuntime<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            initialized: false,
            active_device: 0,
            devices: Vec::new(),
            default_queues: Vec::new(),
            streams: BTreeMap::new(),
            events: BTreeMap::new(),
            modules: BTreeMap::new(),
            functions: BTreeMap::new(),
            next_handle: 1,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    fn alloc_handle(&mut self) -> u64 {
        let id = self.next_handle;
        self.next_handle += 1;
        id
    }

    fn ensure_init(&self) -> Result<(), HipResult> {
        if self.initialized {
            Ok(())
        } else {
            Err(HipResult::ErrorNotInitialized)
        }
    }

    pub fn hip_init(&mut self, flags: u32) -> Result<(), HipResult> {
        if flags != 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        if self.initialized {
            return Ok(());
        }
        self.backend.init()?;
        let devs = self.backend.enumerate_devices();
        if devs.is_empty() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        let mut queues = Vec::with_capacity(devs.len());
        for (i, d) in devs.iter().enumerate() {
            let q = self.backend.create_aql_queue(
                i,
                &HsaAqlQueueDesc {
                    ring_size: 256,
                    wave_size: d.wave_size,
                    flags: 0,
                    priority: 0,
                },
            )?;
            queues.push(q);
        }
        self.devices = devs;
        self.default_queues = queues;
        self.active_device = 0;
        self.initialized = true;
        Ok(())
    }

    pub fn hip_get_device_count(&self) -> Result<usize, HipResult> {
        self.ensure_init()?;
        Ok(self.devices.len())
    }

    pub fn hip_get_device_properties(&self, device_idx: i32) -> Result<HipDeviceProp, HipResult> {
        self.ensure_init()?;
        let idx = usize::try_from(device_idx).map_err(|_| HipResult::ErrorInvalidDevice)?;
        if idx >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        self.backend.device_properties(idx)
    }

    pub fn hip_set_device(&mut self, device_idx: i32) -> Result<(), HipResult> {
        self.ensure_init()?;
        let idx = usize::try_from(device_idx).map_err(|_| HipResult::ErrorInvalidDevice)?;
        if idx >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        self.active_device = idx;
        Ok(())
    }

    pub fn hip_get_device(&self) -> Result<i32, HipResult> {
        self.ensure_init()?;
        Ok(self.active_device as i32)
    }

    pub fn hip_malloc(&mut self, size: u64) -> Result<u64, HipResult> {
        self.ensure_init()?;
        if size == 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        self.backend.alloc_device(self.active_device, size)
    }

    pub fn hip_host_malloc(&mut self, size: u64) -> Result<u64, HipResult> {
        self.ensure_init()?;
        if size == 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        self.backend.alloc_host(size)
    }

    pub fn hip_free(&mut self, ptr: u64) -> Result<(), HipResult> {
        self.ensure_init()?;
        if ptr == 0 {
            return Ok(());
        }
        self.backend.free_mem(ptr)
    }

    pub fn hip_stream_create(&mut self) -> Result<HipStreamHandle, HipResult> {
        self.ensure_init()?;
        let dev = self.active_device;
        let wave = self.devices[dev].wave_size;
        let q = self.backend.create_aql_queue(
            dev,
            &HsaAqlQueueDesc {
                ring_size: 256,
                wave_size: wave,
                flags: 0,
                priority: 0,
            },
        )?;
        let id = self.alloc_handle();
        self.streams.insert(
            id,
            StreamState {
                device_idx: dev,
                queue_token: q,
                pending_ops: Vec::new(),
            },
        );
        Ok(HipStreamHandle(id))
    }

    pub fn hip_stream_synchronize(&mut self, stream: Option<HipStreamHandle>) -> Result<(), HipResult> {
        self.ensure_init()?;
        let (dev, q, ops) = match stream {
            None => (self.active_device, self.default_queues[self.active_device], Vec::new()),
            Some(h) => {
                let st = self
                    .streams
                    .get_mut(&h.0)
                    .ok_or(HipResult::ErrorInvalidHandle)?;
                (st.device_idx, st.queue_token, std::mem::take(&mut st.pending_ops))
            }
        };
        if !ops.is_empty() {
            self.backend.submit_ops(dev, q, &ops)?;
        }
        self.backend.sync_queue(q)
    }

    pub fn hip_stream_destroy(&mut self, stream: HipStreamHandle) -> Result<(), HipResult> {
        self.ensure_init()?;
        let st = self
            .streams
            .remove(&stream.0)
            .ok_or(HipResult::ErrorInvalidHandle)?;
        self.backend.destroy_aql_queue(st.queue_token)
    }

    pub fn hip_stream_wait_event(
        &mut self,
        stream: Option<HipStreamHandle>,
        event: HipEventHandle,
        flags: u32,
    ) -> Result<(), HipResult> {
        self.ensure_init()?;
        if flags != 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        let ev = self
            .events
            .get(&event.0)
            .ok_or(HipResult::ErrorInvalidHandle)?;
        if ev.recorded && !ev.signaled {
            return Err(HipResult::ErrorNotReady);
        }
        let barrier = RecordedAmdOp::Barrier {
            dep_signals: [event.0, 0, 0, 0, 0],
            completion_signal: 0,
        };
        match stream {
            Some(h) => {
                let st = self
                    .streams
                    .get_mut(&h.0)
                    .ok_or(HipResult::ErrorInvalidHandle)?;
                st.pending_ops.push(barrier);
            }
            None => {
                let dev = self.active_device;
                let q = self.default_queues[dev];
                self.backend.submit_ops(dev, q, &[barrier])?;
            }
        }
        Ok(())
    }

    pub fn hip_event_create(&mut self) -> Result<HipEventHandle, HipResult> {
        self.ensure_init()?;
        let id = self.alloc_handle();
        self.events.insert(
            id,
            EventState {
                device_idx: self.active_device,
                recorded: false,
                signaled: false,
            },
        );
        Ok(HipEventHandle(id))
    }

    pub fn hip_event_record(
        &mut self,
        event: HipEventHandle,
        stream: Option<HipStreamHandle>,
    ) -> Result<(), HipResult> {
        self.ensure_init()?;
        if let Some(sh) = stream {
            self.hip_stream_synchronize(Some(sh))?;
        } else {
            let q = self.default_queues[self.active_device];
            self.backend.sync_queue(q)?;
        }
        let ev = self
            .events
            .get_mut(&event.0)
            .ok_or(HipResult::ErrorInvalidHandle)?;
        ev.device_idx = self.active_device;
        ev.recorded = true;
        ev.signaled = true;
        Ok(())
    }

    pub fn hip_event_synchronize(&mut self, event: HipEventHandle) -> Result<(), HipResult> {
        self.ensure_init()?;
        let ev = self
            .events
            .get(&event.0)
            .ok_or(HipResult::ErrorInvalidHandle)?;
        if !ev.recorded {
            return Ok(());
        }
        if !ev.signaled {
            return Err(HipResult::ErrorNotReady);
        }
        Ok(())
    }

    pub fn hip_event_query(&self, event: HipEventHandle) -> Result<(), HipResult> {
        self.ensure_init()?;
        let ev = self
            .events
            .get(&event.0)
            .ok_or(HipResult::ErrorInvalidHandle)?;
        if ev.signaled || !ev.recorded {
            Ok(())
        } else {
            Err(HipResult::ErrorNotReady)
        }
    }

    pub fn hip_event_destroy(&mut self, event: HipEventHandle) -> Result<(), HipResult> {
        self.ensure_init()?;
        self.events
            .remove(&event.0)
            .map(|_| ())
            .ok_or(HipResult::ErrorInvalidHandle)
    }

    pub fn hip_module_load_data(&mut self, image: &[u8]) -> Result<HipModuleHandle, HipResult> {
        self.ensure_init()?;
        let parsed = parse_hsaco(image).map_err(|_| HipResult::ErrorInvalidImage)?;
        self.backend.register_module(&parsed)?;
        let id = self.alloc_handle();
        self.modules.insert(
            id,
            ModuleState {
                _device_idx: self.active_device,
                parsed,
            },
        );
        Ok(HipModuleHandle(id))
    }

    pub fn hip_module_unload(&mut self, module: HipModuleHandle) -> Result<(), HipResult> {
        self.ensure_init()?;
        self.modules
            .remove(&module.0)
            .ok_or(HipResult::ErrorInvalidHandle)?;
        self.functions.retain(|_, f| f._module != module);
        Ok(())
    }

    pub fn hip_module_get_function(
        &mut self,
        module: HipModuleHandle,
        name: &str,
    ) -> Result<HipFunctionHandle, HipResult> {
        self.ensure_init()?;
        let mod_state = self
            .modules
            .get(&module.0)
            .ok_or(HipResult::ErrorInvalidHandle)?;
        if mod_state.parsed.kernel(name).is_none() {
            return Err(HipResult::ErrorNotFound);
        }
        let id = self.alloc_handle();
        self.functions.insert(
            id,
            FunctionState {
                _module: module,
                kernel_name: name.to_string(),
            },
        );
        Ok(HipFunctionHandle(id))
    }

    pub fn hip_memcpy_async(
        &mut self,
        dst: u64,
        src: u64,
        size: u64,
        kind: HipMemcpyKind,
        stream: Option<HipStreamHandle>,
    ) -> Result<(), HipResult> {
        self.ensure_init()?;
        if dst == 0 || src == 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        let op = RecordedAmdOp::Memcpy {
            dst,
            src,
            size,
            kind,
        };
        match stream {
            Some(sh) => {
                let st = self
                    .streams
                    .get_mut(&sh.0)
                    .ok_or(HipResult::ErrorInvalidHandle)?;
                st.pending_ops.push(op);
                Ok(())
            }
            None => {
                let dev = self.active_device;
                let q = self.default_queues[dev];
                self.backend.submit_ops(dev, q, &[op])?;
                self.backend.sync_queue(q)
            }
        }
    }

    pub fn hip_memcpy(
        &mut self,
        dst: u64,
        src: u64,
        size: u64,
        kind: HipMemcpyKind,
    ) -> Result<(), HipResult> {
        self.hip_memcpy_async(dst, src, size, kind, None)
    }

    pub fn hip_memset(
        &mut self,
        dst: u64,
        value: u32,
        size: u64,
        stream: Option<HipStreamHandle>,
    ) -> Result<(), HipResult> {
        self.ensure_init()?;
        if dst == 0 {
            return Err(HipResult::ErrorInvalidValue);
        }
        let op = RecordedAmdOp::Memset { dst, value, size };
        match stream {
            Some(sh) => {
                let st = self
                    .streams
                    .get_mut(&sh.0)
                    .ok_or(HipResult::ErrorInvalidHandle)?;
                st.pending_ops.push(op);
                Ok(())
            }
            None => {
                let dev = self.active_device;
                let q = self.default_queues[dev];
                self.backend.submit_ops(dev, q, &[op])?;
                self.backend.sync_queue(q)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hip_module_launch_kernel(
        &mut self,
        func: HipFunctionHandle,
        grid_dim: [u32; 3],
        block_dim: [u32; 3],
        shared_mem_bytes: u32,
        stream: Option<HipStreamHandle>,
        kernarg: &[u8],
    ) -> Result<(), HipResult> {
        self.ensure_init()?;
        if grid_dim.contains(&0) || block_dim.contains(&0) {
            return Err(HipResult::ErrorInvalidValue);
        }
        let kernel_name = self
            .functions
            .get(&func.0)
            .ok_or(HipResult::ErrorInvalidHandle)?
            .kernel_name
            .clone();
        let op = RecordedAmdOp::LaunchKernel {
            kernel_name,
            grid_dim,
            block_dim,
            shared_mem_bytes,
            kernarg: kernarg.to_vec(),
        };
        match stream {
            Some(sh) => {
                let st = self
                    .streams
                    .get_mut(&sh.0)
                    .ok_or(HipResult::ErrorInvalidHandle)?;
                st.pending_ops.push(op);
                Ok(())
            }
            None => {
                let dev = self.active_device;
                let q = self.default_queues[dev];
                self.backend.submit_ops(dev, q, &[op])?;
                self.backend.sync_queue(q)
            }
        }
    }

    pub fn hip_device_can_access_peer(
        &self,
        device_idx: i32,
        peer_idx: i32,
    ) -> Result<(bool, u32), HipResult> {
        self.ensure_init()?;
        let d = usize::try_from(device_idx).map_err(|_| HipResult::ErrorInvalidDevice)?;
        let p = usize::try_from(peer_idx).map_err(|_| HipResult::ErrorInvalidDevice)?;
        if d >= self.devices.len() || p >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        self.backend.can_access_peer(d, p)
    }
}

/// Lightweight deterministic mock backend for unit-testing [`AmdRuntime`].
#[derive(Debug, Clone)]
pub struct MockAmdBackend {
    devices: Vec<AmdDeviceDescriptor>,
    next_va: u64,
    allocs: BTreeMap<u64, u64>,
    next_q: u64,
    pub submitted_ops: Vec<RecordedAmdOp>,
}

impl Default for MockAmdBackend {
    fn default() -> Self {
        Self {
            devices: vec![
                AmdDeviceDescriptor::rx_7900_xtx(0),
                AmdDeviceDescriptor::rx_9070_xt(1),
                AmdDeviceDescriptor::mi300x(2),
            ],
            next_va: 0x1000_0000,
            allocs: BTreeMap::new(),
            next_q: 1,
            submitted_ops: Vec::new(),
        }
    }
}

impl AmdBackend for MockAmdBackend {
    fn init(&mut self) -> Result<(), HipResult> {
        Ok(())
    }

    fn enumerate_devices(&self) -> Vec<AmdDeviceDescriptor> {
        self.devices.clone()
    }

    fn device_properties(&self, device_idx: usize) -> Result<HipDeviceProp, HipResult> {
        self.devices
            .get(device_idx)
            .map(AmdDeviceDescriptor::to_hip_prop)
            .ok_or(HipResult::ErrorInvalidDevice)
    }

    fn alloc_device(&mut self, device_idx: usize, size: u64) -> Result<u64, HipResult> {
        let dev = self
            .devices
            .get(device_idx)
            .ok_or(HipResult::ErrorInvalidDevice)?;
        if size > dev.vram_bytes {
            return Err(HipResult::ErrorOutOfMemory);
        }
        let va = self.next_va;
        self.next_va = self.next_va.saturating_add(size.max(4096));
        self.allocs.insert(va, size);
        Ok(va)
    }

    fn alloc_host(&mut self, size: u64) -> Result<u64, HipResult> {
        let va = self.next_va;
        self.next_va = self.next_va.saturating_add(size.max(4096));
        self.allocs.insert(va, size);
        Ok(va)
    }

    fn free_mem(&mut self, ptr: u64) -> Result<(), HipResult> {
        self.allocs
            .remove(&ptr)
            .map(|_| ())
            .ok_or(HipResult::ErrorInvalidValue)
    }

    fn create_aql_queue(&mut self, device_idx: usize, _desc: &HsaAqlQueueDesc) -> Result<u64, HipResult> {
        if device_idx >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        let q = self.next_q;
        self.next_q += 1;
        Ok(q)
    }

    fn destroy_aql_queue(&mut self, _queue_token: u64) -> Result<(), HipResult> {
        Ok(())
    }

    fn submit_ops(
        &mut self,
        device_idx: usize,
        _queue_token: u64,
        ops: &[RecordedAmdOp],
    ) -> Result<u64, HipResult> {
        if device_idx >= self.devices.len() {
            return Err(HipResult::ErrorInvalidDevice);
        }
        self.submitted_ops.extend_from_slice(ops);
        Ok(self.submitted_ops.len() as u64)
    }

    fn sync_queue(&mut self, _queue_token: u64) -> Result<(), HipResult> {
        Ok(())
    }

    fn can_access_peer(&self, device_idx: usize, peer_idx: usize) -> Result<(bool, u32), HipResult> {
        let a = self
            .devices
            .get(device_idx)
            .ok_or(HipResult::ErrorInvalidDevice)?;
        let b = self
            .devices
            .get(peer_idx)
            .ok_or(HipResult::ErrorInvalidDevice)?;
        if device_idx == peer_idx {
            return Ok((true, HIP_DEVICE_P2P_ACCESS | HIP_DEVICE_P2P_ATOMICS));
        }
        let flags = if a.supports_xgmi && b.supports_xgmi {
            HIP_DEVICE_P2P_ACCESS | HIP_DEVICE_P2P_ATOMICS | HIP_DEVICE_P2P_XGMI
        } else {
            HIP_DEVICE_P2P_ACCESS
        };
        Ok((true, flags))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hsaco::HsacoBuilder;

    #[test]
    fn mock_runtime_lifecycle_and_validation() {
        let mut rt = AmdRuntime::new(MockAmdBackend::default());
        assert_eq!(rt.hip_get_device_count(), Err(HipResult::ErrorNotInitialized));
        rt.hip_init(0).unwrap();
        assert_eq!(rt.hip_get_device_count().unwrap(), 3);
        rt.hip_set_device(2).unwrap();
        assert_eq!(rt.hip_get_device().unwrap(), 2);
        let prop = rt.hip_get_device_properties(2).unwrap();
        assert_eq!(prop.name_str(), "AMD Instinct MI300X");
        assert_eq!(prop.gcn_arch_str(), "gfx942");
        assert_eq!(prop.warp_size, 64);

        let dptr = rt.hip_malloc(4096).unwrap();
        let hptr = rt.hip_host_malloc(4096).unwrap();
        let st = rt.hip_stream_create().unwrap();
        let ev = rt.hip_event_create().unwrap();

        let img = HsacoBuilder::new()
            .add_simple_kernel("gcl_step", 64, 16, 0, vec![0x01; 16])
            .build();
        let module = rt.hip_module_load_data(&img).unwrap();
        let func = rt.hip_module_get_function(module, "gcl_step").unwrap();

        rt.hip_memcpy_async(dptr, hptr, 4096, HipMemcpyKind::HostToDevice, Some(st))
            .unwrap();
        rt.hip_module_launch_kernel(func, [4, 1, 1], [64, 1, 1], 0, Some(st), &[0u8; 16])
            .unwrap();
        rt.hip_event_record(ev, Some(st)).unwrap();
        rt.hip_event_synchronize(ev).unwrap();

        assert_eq!(rt.backend().submitted_ops.len(), 2);

        rt.hip_module_unload(module).unwrap();
        assert_eq!(
            rt.hip_module_launch_kernel(func, [1, 1, 1], [64, 1, 1], 0, None, &[]),
            Err(HipResult::ErrorInvalidHandle)
        );
        rt.hip_event_destroy(ev).unwrap();
        rt.hip_stream_destroy(st).unwrap();
        rt.hip_free(dptr).unwrap();
        rt.hip_free(hptr).unwrap();
    }
}
