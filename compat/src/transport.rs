//! Only this module can open a system Vulkan device. Transport selection
//! precedes enumeration. A failed request is never retried on another route.
use crate::{cpu::Cpu, kmd::KmdBackend, um_ring::UmEventTracker};
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    vulkan::Arena,
};
use std::{ptr::NonNull, sync::Arc};
type Result<T> = std::result::Result<T, String>;
pub const CPU_ID: &str = "cpu-test";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Route {
    Vulkan = 1,
    Kmd = 2,
    Cpu = 3,
}
impl Route {
    pub fn name(self) -> &'static str {
        match self {
            Self::Vulkan => "system-vulkan",
            Self::Kmd => "gcl-kmd",
            Self::Cpu => CPU_ID,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub route: Route,
    pub target: String,
}
impl Request {
    pub fn read() -> Result<Self> {
        fn var(key: &str) -> Result<Option<String>> {
            std::env::var_os(key)
                .map(|v| v.into_string().map_err(|_| format!("non-Unicode {key}")))
                .transpose()
        }
        Self::parse(
            var("GCL_TRANSPORT")?.as_deref(),
            var("GCL_REQUIRE_PCI")?.as_deref(),
        )
    }
    fn parse(mode: Option<&str>, pin: Option<&str>) -> Result<Self> {
        let route = match mode {
            None | Some("system-vulkan") => Route::Vulkan,
            Some("gcl-kmd") => Route::Kmd,
            Some(CPU_ID) => Route::Cpu,
            _ => return Err("expected GCL_TRANSPORT=system-vulkan, gcl-kmd or cpu-test".into()),
        };
        if route == Route::Cpu {
            if pin.is_some() {
                return Err("cpu-test has no PCI address, remove GCL_REQUIRE_PCI".into());
            }
            return Ok(Self {
                route,
                target: CPU_ID.into(),
            });
        }
        let address = pin.ok_or("GCL_REQUIRE_PCI is required")?;
        let address = if address.len() == 16 {
            address.strip_prefix("0000").ok_or("invalid PCI domain")?
        } else {
            address
        };
        let b = address.as_bytes();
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
            return Err("invalid GCL_REQUIRE_PCI".into());
        }
        Ok(Self {
            route,
            target: address.to_ascii_lowercase(),
        })
    }
    pub fn open(&self, trace: bool) -> Result<Transport> {
        self.open_with(trace, |target| {
            let adapter = Adapter::select(target, Some(Backend::Vulkan))?;
            if adapter.pci() != target {
                return Err("Vulkan PCI selection mismatch".into());
            }
            Arena::open(target)
        })
    }
    fn open_with(
        &self,
        trace: bool,
        system: impl FnOnce(&str) -> Result<Arena>,
    ) -> Result<Transport> {
        let backend = match self.route {
            Route::Kmd => BackendImpl::Kmd(Box::new(KmdBackend::open(&self.target, trace)?)),
            Route::Vulkan => BackendImpl::Vulkan(Box::new(system(&self.target)?)),
            Route::Cpu => BackendImpl::Cpu(Cpu::default()),
        };
        Ok(Transport {
            backend,
            target: self.target.clone(),
            trace,
            seq: 0,
        })
    }
}

enum BackendImpl {
    Vulkan(Box<Arena>),
    Kmd(Box<KmdBackend>),
    Cpu(Cpu),
}
impl BackendImpl {
    fn gpu(&mut self) -> Result<&mut Arena> {
        match self {
            Self::Vulkan(gpu) => Ok(gpu),
            Self::Kmd(_) => Err("gcl-kmd uses native compute rings, not Vulkan SPIR-V".into()),
            Self::Cpu(_) => Err("cpu-test has no GPU".into()),
        }
    }
}
pub struct Transport {
    backend: BackendImpl,
    target: String,
    trace: bool,
    seq: u64,
}
macro_rules! memory {
    ($($name:ident($($arg:ident:$ty:ty),*) -> $ret:ty;)*)=>{
        $(pub fn $name(&mut self,$($arg:$ty),*)->Result<$ret>{
            self.run(stringify!($name),|b| match b {
                BackendImpl::Vulkan(g)=>g.$name($($arg),*),
                BackendImpl::Kmd(k)=>k.$name($($arg),*),
                BackendImpl::Cpu(c)=>c.$name($($arg),*),
            })
        })*
    }
}
impl Transport {
    #[cfg(test)]
    pub(crate) fn from_kmd(kmd: KmdBackend, trace: bool) -> Self {
        let target = kmd.pci_bdf().to_string();
        Self {
            backend: BackendImpl::Kmd(Box::new(kmd)),
            target,
            trace,
            seq: 0,
        }
    }

    pub fn route(&self) -> Route {
        match self.backend {
            BackendImpl::Vulkan(_) => Route::Vulkan,
            BackendImpl::Kmd(_) => Route::Kmd,
            BackendImpl::Cpu(_) => Route::Cpu,
        }
    }

    #[allow(dead_code)]
    pub fn event_tracker(&self) -> Option<Arc<UmEventTracker>> {
        match &self.backend {
            BackendImpl::Kmd(k) => Some(k.event_tracker()),
            _ => None,
        }
    }

    fn run<T>(&mut self, op: &str, f: impl FnOnce(&mut BackendImpl) -> Result<T>) -> Result<T> {
        if !self.trace {
            return f(&mut self.backend);
        }
        self.seq = self.seq.checked_add(1).ok_or("transport trace exhausted")?;
        let result = f(&mut self.backend);
        eprintln!(
            "GCL_OP pid={} seq={} actual={} target={} op={op} status={} gpu_submissions={}",
            std::process::id(),
            self.seq,
            self.route().name(),
            self.target,
            if result.is_ok() { "OK" } else { "ERROR" },
            self.submissions()
        );
        result
    }
    memory! {
        alloc(bytes:usize)->u64;
        free(id:u64)->();
        write(id:u64,offset:usize,data:&[u8])->();
        read(id:u64,offset:usize,out:&mut [u8])->();
        fill(id:u64,offset:usize,bytes:usize,value:u32)->();
        copy(src:u64,dst:u64,from:usize,to:usize,bytes:usize)->();
    }
    pub fn synchronize(&mut self) -> Result<()> {
        self.run("synchronize", |b| match b {
            BackendImpl::Vulkan(g) => g.synchronize(),
            BackendImpl::Kmd(k) => k.synchronize(),
            BackendImpl::Cpu(_) => Ok(()),
        })
    }
    pub fn submissions(&self) -> u64 {
        match &self.backend {
            BackendImpl::Vulkan(g) => g.submissions(),
            BackendImpl::Kmd(k) => k.submissions(),
            BackendImpl::Cpu(_) => 0,
        }
    }
    pub fn alloc_shared(&mut self, bytes: usize) -> Result<u64> {
        self.run("alloc_shared", |b| match b {
            BackendImpl::Vulkan(g) => g.alloc_shared(bytes),
            BackendImpl::Kmd(k) => k.alloc_shared(bytes),
            BackendImpl::Cpu(_) => Err("cpu-test has no GPU".into()),
        })
    }
    // The Vulkan frontend holds the exclusive mapping until unmap or release.
    pub fn map_shared(&mut self, id: u64) -> Result<NonNull<u8>> {
        self.run("map_shared", |b| match b {
            BackendImpl::Vulkan(g) => g.map_shared(id),
            BackendImpl::Kmd(k) => k.map_shared(id),
            BackendImpl::Cpu(_) => Err("cpu-test has no GPU".into()),
        })
    }
    pub fn unmap_shared(&mut self, id: u64) -> Result<()> {
        self.run("unmap_shared", |b| match b {
            BackendImpl::Vulkan(g) => g.unmap_shared(id),
            BackendImpl::Kmd(k) => k.unmap_shared(id),
            BackendImpl::Cpu(_) => Err("cpu-test has no GPU".into()),
        })
    }
    /// # Safety
    /// The frontend must validate the exact shader and its descriptor ABI.
    pub unsafe fn create_kernel(&mut self, code: &[u32], local_x: u32) -> Result<u64> {
        // SAFETY: forwarded unchanged from the validated Vulkan frontend.
        self.run("create_kernel", |b| unsafe {
            b.gpu()?.create_kernel(code, local_x)
        })
    }
    pub fn dispatch(&mut self, id: u64, buffers: [u64; 3], words: u32) -> Result<()> {
        self.run("dispatch", |b| b.gpu()?.dispatch(id, buffers, words))
    }
    pub fn drop_kernel(&mut self, id: u64) -> Result<()> {
        self.run("drop_kernel", |b| b.gpu()?.drop_kernel(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kmd::KmdDeviceNode;
    const PCI: &str = "0000:21:00.0";
    #[test]
    fn strict_selection_and_pin() {
        let default = Request::parse(None, Some(PCI)).unwrap();
        assert_eq!(default.route, Route::Vulkan);
        assert_eq!(
            Request::parse(Some("system-vulkan"), Some("00000000:21:00.0")).unwrap(),
            default
        );
        assert_ne!(Request::parse(None, Some("0000:01:00.0")).unwrap(), default);
        for bad in [
            None,
            Some(""),
            Some("0000:ff:20.0"),
            Some("0000:00:00.8"),
            Some("00010000:21:00.0"),
        ] {
            assert!(Request::parse(None, bad).is_err());
        }
        assert!(Request::parse(Some(CPU_ID), Some(PCI)).is_err());
        assert!(Request::parse(Some("auto"), Some(PCI)).is_err());
    }
    #[test]
    fn unavailable_routes_never_fall_back() {
        let req = Request::parse(Some("gcl-kmd"), Some(PCI)).unwrap();
        let err = req
            .open_with(false, |_| panic!("unexpected system API"))
            .err()
            .unwrap();
        assert!(err.contains("gcl-kmd"));
        let req = Request::parse(None, Some(PCI)).unwrap();
        assert!(
            req.open_with(false, |p| {
                assert_eq!(p, PCI);
                Err("no Vulkan".into())
            })
            .is_err()
        );
    }
    #[test]
    fn kmd_route_selection_and_memory_ops() {
        let req = Request::parse(Some("gcl-kmd"), Some(PCI)).unwrap();
        assert_eq!(req.route, Route::Kmd);
        assert_eq!(req.target, PCI);

        let nodes = vec![KmdDeviceNode {
            dev_path: "/dev/gcl0".into(),
            pci_bdf: PCI.into(),
            dev_index: 0,
        }];
        let kmd = KmdBackend::open_from_nodes(&req.target, &nodes, false).unwrap();
        let mut t = Transport::from_kmd(kmd, false);
        assert_eq!(t.route(), Route::Kmd);
        assert!(t.event_tracker().is_some());

        let a = t.alloc(64).unwrap();
        let b = t.alloc(64).unwrap();
        t.write(a, 0, &[0x42; 64]).unwrap();
        t.copy(a, b, 0, 0, 64).unwrap();
        let mut out = [0u8; 64];
        t.read(b, 0, &mut out).unwrap();
        assert_eq!(out, [0x42; 64]);
        t.synchronize().unwrap();
        assert!(t.submissions() >= 3);
        t.free(a).unwrap();
        t.free(b).unwrap();
    }
    #[test]
    fn cpu_memory_is_bounded_explicit_and_never_submits() {
        let req = Request::parse(Some(CPU_ID), None).unwrap();
        let mut t = req.open_with(false, |_| panic!("unexpected GPU")).unwrap();
        assert_eq!(t.route(), Route::Cpu);
        assert!(t.alloc(usize::MAX).is_err());
        assert!(t.alloc_shared(16).is_err());
        assert!(t.dispatch(1, [1, 2, 3], 1).is_err());
        let a = t.alloc(16).unwrap();
        let b = t.alloc(16).unwrap();
        t.write(a, 4, &[2; 8]).unwrap();
        t.fill(b, 0, 16, 0x09090909).unwrap();
        t.copy(a, b, 4, 8, 8).unwrap();
        assert!(t.copy(b, b, 0, 4, 8).is_err());
        assert!(t.copy(a, b, 4, 12, 8).is_err());
        assert!(t.write(b, usize::MAX - 3, &[1; 4]).is_err());
        let mut data = [0; 16];
        t.read(b, 0, &mut data).unwrap();
        assert_eq!(&data[..8], &[9; 8]);
        assert_eq!(&data[8..], &[2; 8]);
        t.copy(b, b, 8, 0, 8).unwrap();
        t.read(b, 0, &mut data).unwrap();
        assert_eq!(data, [2; 16]);
        t.free(a).unwrap();
        assert!(t.free(a).is_err());
        assert!(t.read(a, 0, &mut data).is_err());
        let new = t.alloc(16).unwrap();
        assert_ne!(a, new);
        t.read(new, 0, &mut data).unwrap();
        assert_eq!(data, [0; 16]);
        t.synchronize().unwrap();
        assert_eq!(t.submissions(), 0);
    }
}
