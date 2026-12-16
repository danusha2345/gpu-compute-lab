//! Physical device inventory only. No contexts, logical devices or transfers.
use ash::{Entry, vk};
use libloading::Library;
use std::ffi::{CStr, c_char};

type Result<T> = std::result::Result<T, String>;

fn pci(s: &str) -> Result<String> {
    let invalid = || format!("invalid PCI address {s:?}");
    let s = if s.len() == 16 {
        s.strip_prefix("0000").ok_or_else(invalid)?
    } else {
        s
    };
    let (domain, rest) = s.split_once(':').ok_or_else(invalid)?;
    let (bus, rest) = rest.split_once(':').ok_or_else(invalid)?;
    let (device, function) = rest.split_once('.').ok_or_else(invalid)?;
    let fields = [domain, bus, device, function];
    if fields.map(str::len) != [4, 2, 2, 1]
        || !fields
            .iter()
            .all(|f| f.bytes().all(|b| b.is_ascii_hexdigit()))
        || device.as_bytes()[0] > b'1'
        || function.as_bytes()[0] > b'7'
    {
        return Err(invalid());
    }
    Ok(s.to_ascii_lowercase())
}

fn selected<T: Copy>(devices: &[(String, T)], addr: &str) -> Result<T> {
    let mut matches = devices.iter().filter(|(s, _)| s == addr);
    let &(_, value) = matches
        .next()
        .ok_or_else(|| format!("no matching PCI {addr}"))?;
    if matches.next().is_some() {
        return Err(format!("ambiguous PCI {addr}"));
    }
    Ok(value)
}

fn access(status: i32, yes: i32) -> String {
    match (status, yes) {
        (0, 1) => "SUPPORTED".into(),
        (0, 0) => "UNSUPPORTED".into(),
        _ => format!("UNKNOWN status={status} result={yes}"),
    }
}

fn cuda(pair: &[String; 2]) -> Result<()> {
    // SAFETY: resolve CUDA Driver ABI symbols from the system driver only.
    // Retain the library for the entire lifetime of all borrowed symbols.
    #[cfg(windows)]
    let driver = unsafe {
        use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library as Dll};
        Dll::load_with_flags("nvcuda.dll", LOAD_LIBRARY_SEARCH_SYSTEM32).map(Library::from)
    };
    #[cfg(not(windows))]
    let driver = unsafe { Library::new("libcuda.so.1") };
    let driver = driver.map_err(|e| e.to_string())?;
    macro_rules! symbol {
        ($name:ident($($arg:ty),*)) => {
            unsafe { driver.get::<unsafe extern "system" fn($($arg),*)->i32>(
                concat!(stringify!($name), "\0").as_bytes()) }.map_err(|e| e.to_string())?
        };
    }
    let init = symbol!(cuInit(u32));
    let count = symbol!(cuDeviceGetCount(*mut i32));
    let get = symbol!(cuDeviceGet(*mut i32, i32));
    let bus = symbol!(cuDeviceGetPCIBusId(*mut c_char, i32, i32));
    let can = symbol!(cuDeviceCanAccessPeer(*mut i32, i32, i32));
    let check = |name, rc| {
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("{name} status={rc}"))
        }
    };
    let mut devices = Vec::new();
    let mut n = 0;
    // SAFETY: all out pointers have the declared size and are consumed only
    // after success. Never assume a CUDA ordinal equals a Vulkan group index.
    unsafe {
        check("cuInit", init(0))?;
        check("cuDeviceGetCount", count(&mut n))?;
        for ordinal in 0..n {
            let mut device = 0;
            check("cuDeviceGet", get(&mut device, ordinal))?;
            let mut buf = [0u8; 32];
            check(
                "cuDeviceGetPCIBusId",
                bus(buf.as_mut_ptr().cast(), buf.len() as i32, device),
            )?;
            let name = CStr::from_bytes_until_nul(&buf).map_err(|e| e.to_string())?;
            devices.push((pci(name.to_str().map_err(|e| e.to_string())?)?, device));
        }
        let [a, b] = pair;
        let x = selected(&devices, a)?;
        let y = selected(&devices, b)?;
        for (from, to, src, dst) in [(a, b, x, y), (b, a, y, x)] {
            let mut result = -1;
            let status = can(&mut result, src, dst);
            println!(
                "CUDA device={from} peer={to} can_access_peer={}",
                access(status, result)
            );
        }
    }
    Ok(())
}

fn groups(instance: &ash::Instance, pair: &[String; 2]) -> Result<()> {
    let mut devices = Vec::new();
    // SAFETY: live Vulkan 1.1 instance, initialized group records and pNext
    // chains. All physical handles come from this same instance.
    unsafe {
        let n = instance
            .enumerate_physical_device_groups_len()
            .map_err(|e| e.to_string())?;
        let mut groups = vec![vk::PhysicalDeviceGroupProperties::default(); n];
        if n == 0 {
            return Err("no Vulkan groups".into());
        }
        instance
            .enumerate_physical_device_groups(&mut groups)
            .map_err(|e| e.to_string())?;
        for (i, group) in groups.iter().enumerate() {
            for &device in &group.physical_devices[..group.physical_device_count as usize] {
                let ext = instance
                    .enumerate_device_extension_properties(device)
                    .map_err(|e| e.to_string())?;
                let has_pci = ext.iter().any(|e| {
                    e.extension_name_as_c_str().ok() == Some(ash::ext::pci_bus_info::NAME)
                });
                let mut bus = vk::PhysicalDevicePCIBusInfoPropertiesEXT::default();
                let mut id = vk::PhysicalDeviceIDProperties::default();
                let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                if has_pci {
                    props = props.push_next(&mut bus);
                }
                instance.get_physical_device_properties2(device, &mut props);
                let name = props
                    .properties
                    .device_name_as_c_str()
                    .map_err(|e| e.to_string())?
                    .to_string_lossy();
                let uuid: String = id.device_uuid.iter().map(|b| format!("{b:02x}")).collect();
                let addr = if has_pci {
                    let addr = pci(&format!(
                        "{:04x}:{:02x}:{:02x}.{:x}",
                        bus.pci_domain, bus.pci_bus, bus.pci_device, bus.pci_function
                    ))?;
                    devices.push((addr.clone(), i));
                    addr
                } else {
                    "UNKNOWN".into()
                };
                println!("VULKAN group={i} pci={addr} uuid={uuid} name={name:?}");
            }
        }
    }
    let same = selected(&devices, &pair[0])? == selected(&devices, &pair[1])?;
    println!("VULKAN same_group={same} peer_memory=UNKNOWN");
    Ok(())
}

fn vulkan(pair: &[String; 2]) -> Result<()> {
    // SAFETY: loader stays resident until after instance destruction. No
    // device objects or queues are created, even when a pair shares a group.
    unsafe {
        let entry = Entry::load().map_err(|e| e.to_string())?;
        let version = entry
            .try_enumerate_instance_version()
            .map_err(|e| e.to_string())?
            .unwrap_or(0);
        if version < vk::API_VERSION_1_1 {
            return Err("Vulkan 1.1 loader required".into());
        }
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let info = vk::InstanceCreateInfo::default().application_info(&app);
        let instance = entry
            .create_instance(&info, None)
            .map_err(|e| e.to_string())?;
        let result = groups(&instance, pair);
        instance.destroy_instance(None);
        result
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [a, b] = args.as_slice() else {
        return Err("usage: peer_probe <PCI-A> <PCI-B>".into());
    };
    let pair = [pci(a)?, pci(b)?];
    if pair[0] == pair[1] {
        return Err("two distinct PCI addresses required".into());
    }
    println!(
        "peer_probe a={} b={} contexts=0 logical_devices=0 peer_enable=0 transfer=NOT_RUN",
        pair[0], pair[1]
    );
    if let Err(reason) = cuda(&pair) {
        println!("CUDA can_access_peer=UNKNOWN reason={reason:?}");
    }
    if let Err(reason) = vulkan(&pair) {
        println!("VULKAN same_group=UNKNOWN peer_memory=UNKNOWN reason={reason:?}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_pci_match() {
        assert_eq!(pci("00000000:AB:1F.7").unwrap(), "0000:ab:1f.7");
        for s in [
            "00:01.0",
            "0000:00:20.0",
            "0000:00:00.8",
            "00010000:00:00.0",
        ] {
            assert!(pci(s).is_err());
        }
        let devices = [("A".into(), 3), ("A".into(), 4), ("B".into(), 5)];
        assert!(selected(&devices, "A").is_err());
        assert!(selected(&devices, "C").is_err());
        assert_eq!(selected(&devices, "B"), Ok(5));
    }

    #[test]
    fn distinguish_driver_error_from_no_access() {
        assert_eq!(access(0, 0), "UNSUPPORTED");
        assert_eq!(access(0, 1), "SUPPORTED");
        assert!(access(0, -1).starts_with("UNKNOWN"));
        assert!(access(100, 0).starts_with("UNKNOWN"));
    }
}
