//! Linux PCI discovery without any graphics runtime or device handles.
//! A snapshot says nothing about supported commands or exclusive access.
use crate::identity::canonical_pci;
use std::{collections::BTreeSet, fmt, fs, io, path::Path};

const DEVICES: &str = "/sys/bus/pci/devices";
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub bdf: String,
    pub vendor: u16,
    pub device: u16,
    pub class: u32,
    pub subsystem: (u16, u16),
    pub driver: Option<String>,
}

impl fmt::Display for Candidate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = if self.class >> 16 == 3 {
            "display"
        } else {
            "accelerator"
        };
        write!(
            f,
            "bdf={} vendor={:04x} device={:04x} class={:06x} subsystem={:04x}:{:04x} kind={} driver={}",
            self.bdf,
            self.vendor,
            self.device,
            self.class,
            self.subsystem.0,
            self.subsystem.1,
            kind,
            self.driver.as_deref().unwrap_or("-")
        )
    }
}

fn hex(path: &Path, name: &str, width: usize) -> Result<u32> {
    let file = path.join(name);
    let s = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    s.trim_end()
        .strip_prefix("0x")
        .filter(|v| v.len() == width && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .ok_or_else(|| format!("invalid PCI attribute {}", file.display()))
}

fn read(root: &Path, bdf: &str) -> Result<Option<Candidate>> {
    let path = root.join(bdf);
    let class = hex(&path, "class", 6)?;
    if !matches!(class >> 16, 0x03 | 0x12) {
        return Ok(None);
    }
    let id = |name| hex(&path, name, 4).map(|v| v as u16);
    let vendor = id("vendor")?;
    let device = id("device")?;
    if matches!(vendor, 0 | 0xffff) || device == 0xffff {
        return Err(format!("invalid PCI identity at {bdf}"));
    }
    let subsystem = (id("subsystem_vendor")?, id("subsystem_device")?);
    let driver = match fs::read_link(path.join("driver")) {
        Ok(link) => Some(
            link.file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.contains(char::is_whitespace) && *s != "-")
                .ok_or_else(|| format!("invalid driver name at {bdf}"))?
                .to_owned(),
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("driver at {bdf}: {e}")),
    };
    Ok(Some(Candidate {
        bdf: bdf.into(),
        vendor,
        device,
        class,
        subsystem,
        driver,
    }))
}

/// Empty selection lists all PCI display and processing accelerator functions
/// by address. Otherwise preserve the caller's order and require every match.
/// A processing accelerator is not necessarily a GPU.
pub fn discover(selection: &[String]) -> Result<Vec<Candidate>> {
    discover_at(Path::new(DEVICES), selection)
}

fn discover_at(root: &Path, selection: &[String]) -> Result<Vec<Candidate>> {
    let mut found = Vec::new();
    if selection.is_empty() {
        let err = |e| format!("{}: {e}", root.display());
        for entry in fs::read_dir(root).map_err(err)? {
            let name = entry.map_err(err)?.file_name();
            let bdf = canonical_pci(name.to_str().ok_or("invalid PCI entry")?)?;
            if let Some(card) = read(root, &bdf)? {
                found.push(card);
            }
        }
        found.sort_unstable_by(|a, b| a.bdf.cmp(&b.bdf));
    } else {
        let mut seen = BTreeSet::new();
        for address in selection {
            let bdf = canonical_pci(address)?;
            if !seen.insert(bdf.clone()) {
                return Err(format!("duplicate PCI address {bdf}"));
            }
            found.push(
                read(root, &bdf)?.ok_or_else(|| format!("not a display or accelerator: {bdf}"))?,
            );
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::fs::symlink, path::PathBuf};
    struct Tree(PathBuf);
    impl Tree {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!("gcl-pci-{}-{tag}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn add(&self, bdf: &str, vendor: &str, class: &str) -> PathBuf {
            let p = self.0.join(bdf);
            fs::create_dir(&p).unwrap();
            for (file, value) in [
                ("vendor", vendor),
                ("device", "2204"),
                ("class", class),
                ("subsystem_vendor", "abcd"),
                ("subsystem_device", "1234"),
            ] {
                fs::write(p.join(file), format!("0x{value}\n")).unwrap();
            }
            p
        }
        fn list(&self, ids: &[&str]) -> Result<Vec<Candidate>> {
            discover_at(
                &self.0,
                &ids.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn mixed_domains_and_explicit_order() {
        let tree = Tree::new("mixed");
        for i in 0..64 {
            let addr = format!("{i:04x}:af:1f.7");
            let path = tree.add(
                &addr,
                ["10de", "1002", "8086", "4321"][i % 4],
                ["030000", "030200", "038000", "120000"][i % 4],
            );
            if i == 0 {
                symlink("../../drivers/nvidia", path.join("driver")).unwrap();
            }
        }
        tree.add("0000:01:00.1", "10de", "040300");
        let all = tree.list(&[]).unwrap();
        assert_eq!(all.len(), 64);
        assert_eq!(all[0].driver.as_deref(), Some("nvidia"));
        assert_eq!(
            all[63].to_string(),
            "bdf=003f:af:1f.7 vendor=4321 device=2204 class=120000 subsystem=abcd:1234 kind=accelerator driver=-"
        );
        let order = tree
            .list(&["0000003F:AF:1F.7", "0001:af:1f.7", "0000:af:1f.7"])
            .unwrap();
        assert_eq!(order, [all[63].clone(), all[1].clone(), all[0].clone()]);
    }

    #[test]
    fn reject_ambiguous_or_incomplete_requests() {
        let tree = Tree::new("errors");
        let good = "0000:01:00.0";
        tree.add(good, "8086", "030000");
        let other = tree.add("0000:02:00.0", "1002", "030200");
        fs::write(other.join("device"), "0x12204").unwrap();
        tree.add("0000:01:00.1", "8086", "040300");
        assert!(tree.list(&[]).is_err());
        assert_eq!(tree.list(&[good]).unwrap().len(), 1);
        for bad in [
            "00000000:01:00.0",
            "0000:01:00.1",
            "0000:02:00.0",
            "0000:03:00.0",
            "../devices",
        ] {
            assert!(tree.list(&[good, bad]).is_err(), "{bad}");
        }
    }
}
