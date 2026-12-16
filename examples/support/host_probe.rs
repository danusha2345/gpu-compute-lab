use libloading::Library;
use std::ffi::{CStr, c_char};

pub type Result<T> = std::result::Result<T, String>;

pub fn pci(s: &str) -> Result<String> {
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

pub fn selected<T: Copy>(devices: &[(String, T)], addr: &str) -> Result<T> {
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

pub fn inspect(pair: &[String; 2]) -> Result<(Library, [i32; 2])> {
    let node = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .or_else(|_| std::fs::read_to_string("/proc/sys/kernel/hostname"))
        .unwrap_or_else(|_| "UNKNOWN".into());
    println!(
        "HOST node={:?} os={} arch={} topology=UNKNOWN display_driver=UNKNOWN",
        node.trim(),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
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
    let version = symbol!(cuDriverGetVersion(*mut i32));
    let uuid = symbol!(cuDeviceGetUuid(*mut [u8; 16], i32));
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
        let mut api = 0;
        check("cuDriverGetVersion", version(&mut api))?;
        for (pci, d) in [(a, x), (b, y)] {
            let mut bytes = [0u8; 16];
            check("cuDeviceGetUuid", uuid(&mut bytes, d))?;
            let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            println!("CUDA pci={pci} uuid={id} driver_api={api}");
        }
        for (from, to, src, dst) in [(a, b, x, y), (b, a, y, x)] {
            let mut result = -1;
            let status = can(&mut result, src, dst);
            println!(
                "CUDA device={from} peer={to} can_access_peer={} initiator={from} owner={to} read_flow={to}->{from} write_flow={from}->{to} read=UNKNOWN write=UNKNOWN copy=UNKNOWN signal=UNKNOWN direct=NOT_RUN",
                access(status, result)
            );
        }
        Ok((driver, [x, y]))
    }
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
