//! Bind a CUDA device to the OS adapter before submitting any work.
//! CUDA ordinals can change between processes (e.g. CUDA_VISIBLE_DEVICES).

#[derive(Debug, PartialEq, Eq)]
struct Pci {
    domain: u16,
    bus: u8,
    device: u8,
    function: u8,
}

impl Pci {
    fn parse(pci: &str) -> Result<Self, String> {
        let invalid = || format!("invalid PCI address: {pci:?}");
        let (domain, rest) = pci.split_once(':').ok_or_else(invalid)?;
        let (bus, rest) = rest.split_once(':').ok_or_else(invalid)?;
        let (device, function) = rest.split_once('.').ok_or_else(invalid)?;
        if !matches!(domain.len(), 4 | 8)
            || bus.len() != 2
            || device.len() != 2
            || function.len() != 1
            || ![domain, bus, device, function]
                .iter()
                .all(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(invalid());
        }
        let addr = Self {
            domain: u16::from_str_radix(domain, 16).map_err(|_| invalid())?,
            bus: u8::from_str_radix(bus, 16).map_err(|_| invalid())?,
            device: u8::from_str_radix(device, 16).map_err(|_| invalid())?,
            function: u8::from_str_radix(function, 16).map_err(|_| invalid())?,
        };
        if addr.device > 31 || addr.function > 7 {
            return Err(invalid());
        }
        Ok(addr)
    }

    fn address(&self) -> String {
        format!(
            "{:04x}:{:02x}:{:02x}.{:x}",
            self.domain, self.bus, self.device, self.function
        )
    }
}

pub(crate) fn canonical_pci(pci: &str) -> Result<String, String> {
    Ok(Pci::parse(pci)?.address())
}

pub(crate) fn check_pin(request: &str, actual: Option<&str>) -> Result<(), String> {
    let observed = actual.ok_or("selected GPU has no PCI identity")?;
    if Pci::parse(request)? != Pci::parse(observed)? {
        return Err(format!("requested PCI {request}, selected {observed}"));
    }
    Ok(())
}

pub fn require_pci(actual: Option<&str>) -> Result<(), String> {
    match std::env::var("GCL_REQUIRE_PCI") {
        Ok(s) => check_pin(&s, actual),
        Err(std::env::VarError::NotPresent) => Ok(()),
        Err(_) => Err("non-Unicode GCL_REQUIRE_PCI".into()),
    }
}

pub fn verify(pci: &str, luid: Option<[u8; 8]>) -> Result<String, String> {
    let addr = Pci::parse(pci)?;
    #[cfg(windows)]
    {
        let id = luid.ok_or("CUDA device has no WDDM LUID")?;
        windows::verify_adapter(&addr, id)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = luid;
        let path = std::path::Path::new("/sys/bus/pci/devices").join(addr.address());
        let vendor = std::fs::read_to_string(path.join("vendor"))
            .map_err(|err| format!("PCI identity unavailable at {} (native Linux sysfs required, WSL unsupported): {err}", path.display()))?;
        let driver = std::fs::read_link(path.join("driver"))
            .map_err(|err| format!("missing driver binding at {}: {err}", path.display()))?;
        let name = driver
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("invalid PCI driver name")?;
        verify_binding(&vendor, name)?;
        Ok(format!(
            "sysfs pci={} vendor=10de driver={name}",
            addr.address()
        ))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = luid;
        Err(format!(
            "OS adapter verification unavailable for {}",
            addr.address()
        ))
    }
}

#[cfg(any(target_os = "linux", test))]
fn verify_binding(vendor: &str, name: &str) -> Result<(), String> {
    if !vendor.trim().eq_ignore_ascii_case("0x10de") || name != "nvidia" {
        return Err(format!(
            "expected NVIDIA PCI device bound to nvidia, got vendor={vendor:?} driver={name:?}"
        ));
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn match_wddm(addr: &Pci, bdf: [u32; 3]) -> Result<(), String> {
    // D3DKMT_ADAPTERADDRESS reports bus/device/function only. The LUID selects
    // the adapter, so never use a BDF alone to open a device across domains.
    if bdf != [addr.bus.into(), addr.device.into(), addr.function.into()] {
        return Err(format!(
            "CUDA {} does not match WDDM BDF {:02x}:{:02x}.{:x}",
            addr.address(),
            bdf[0],
            bdf[1],
            bdf[2]
        ));
    }
    Ok(())
}

#[cfg(windows)]
mod windows {
    use super::{Pci, match_wddm};
    use std::ffi::c_void;

    // Windows SDK d3dkmthk.h. These calls only query a local adapter handle.
    const KMTQAITYPE_ADAPTERADDRESS: u32 = 6;
    const KMTQAITYPE_DRIVERVERSION: u32 = 13;

    #[repr(C)]
    struct Open {
        luid_low: u32,
        luid_high: i32,
        adapter: u32,
    }
    #[repr(C)]
    struct Query {
        adapter: u32,
        kind: u32,
        output: *mut c_void,
        bytes: u32,
    }
    #[repr(C)]
    struct Close {
        adapter: u32,
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn D3DKMTOpenAdapterFromLuid(open: *mut Open) -> i32;
        fn D3DKMTQueryAdapterInfo(query: *mut Query) -> i32;
        fn D3DKMTCloseAdapter(close: *const Close) -> i32;
    }

    fn check(call: &str, status: i32) -> Result<(), String> {
        if status < 0 {
            return Err(format!("{call} returned NTSTATUS 0x{status:08x}"));
        }
        Ok(())
    }

    fn query(adapter: u32, kind: u32, words: &mut [u32]) -> Result<(), String> {
        let mut data = Query {
            adapter,
            kind,
            output: words.as_mut_ptr().cast(),
            bytes: std::mem::size_of_val(words) as u32,
        };
        // SAFETY: the mutable word buffer is live for the synchronous query.
        let status = unsafe { D3DKMTQueryAdapterInfo(&mut data) };
        check(&format!("D3DKMTQueryAdapterInfo({kind})"), status)
    }

    pub(super) fn verify_adapter(addr: &Pci, luid: [u8; 8]) -> Result<String, String> {
        let id = u64::from_le_bytes(luid);
        let mut open = Open {
            luid_low: id as u32,
            luid_high: (id >> 32) as i32,
            adapter: 0,
        };
        // SAFETY: Open has the SDK layout and remains valid for the call.
        check("D3DKMTOpenAdapterFromLuid", unsafe {
            D3DKMTOpenAdapterFromLuid(&mut open)
        })?;
        let adapter = open.adapter;
        let mut bdf = [0; 3];
        let mut version = [0];
        let result = query(adapter, KMTQAITYPE_ADAPTERADDRESS, &mut bdf)
            .and_then(|()| query(adapter, KMTQAITYPE_DRIVERVERSION, &mut version));
        // SAFETY: release exactly the successful open, including on query errors.
        let closed = unsafe { D3DKMTCloseAdapter(&Close { adapter }) };
        result?;
        check("D3DKMTCloseAdapter", closed)?;
        match_wddm(addr, bdf)?;
        Ok(format!(
            "d3dkmt luid={id:016x} pci={} wddm_raw={}",
            addr.address(),
            version[0]
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pci_pin_fails_closed() {
        let pci = "0000:21:00.0";
        assert!(check_pin(pci, None).is_err());
        assert!(check_pin(pci, Some("0000:01:00.0")).is_err());
        assert!(check_pin(pci, Some("00000000:21:00.0")).is_ok());
        assert!(check_pin("", Some(pci)).is_err());
    }

    #[test]
    fn normalize_cuda_and_smi_bdf() {
        let addr = Pci::parse("0000000A:AF:1F.7").unwrap();
        assert_eq!(addr.address(), "000a:af:1f.7");
        assert_eq!(addr, Pci::parse("000a:af:1f.7").unwrap());
    }

    #[test]
    fn reject_invalid_pci_identifiers() {
        for bad in [
            "",
            "00:00.0",
            "0000:21:20.0",
            "0000:21:00.8",
            "0000:+1:00.0",
            "0000:21:00.0/..",
            "10000000:21:00.0",
        ] {
            assert!(Pci::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn wddm_rejects_other_card_and_truncation() {
        let addr = Pci::parse("0000:21:01.2").unwrap();
        match_wddm(&addr, [0x21, 1, 2]).unwrap();
        for bdf in [[1, 1, 2], [0x21, 0, 2], [0x21, 1, 0], [0x121, 1, 2]] {
            assert!(match_wddm(&addr, bdf).is_err());
        }
    }

    #[test]
    fn sysfs_checks_both_vendor_and_binding() {
        verify_binding("0x10de\n", "nvidia").unwrap();
        assert!(verify_binding("0x1002", "nvidia").is_err());
        assert!(verify_binding("0x10de", "vfio-pci").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn refuses_to_open_without_luid() {
        assert!(verify("0000:21:00.0", None).is_err());
    }
}
