//! Fixed Linux x86_64 SDMA diagnostic. The kernel driver owns firmware,
//! scheduling, memory placement and page tables. No user-provided IBs.
mod api;
mod sdma;
#[cfg(test)]
mod tests;

use crate::{identity, transfer::plan};
use std::{
    fs::{self, File},
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
};

type Result<T> = std::result::Result<T, String>;

fn render_minor(name: &str) -> Option<u8> {
    let n: u8 = name.strip_prefix("renderD")?.parse().ok()?;
    (n >= 128 && name == format!("renderD{n}")).then_some(n)
}

fn check_binding(vendor: &str, driver: &str, boot: Option<&str>) -> Result<()> {
    if !vendor.trim().eq_ignore_ascii_case("0x1002") || driver != "amdgpu" {
        return Err("PCI adapter is not AMD bound to amdgpu".into());
    }
    if boot.is_some_and(|state| state.trim() != "0") {
        return Err("SDMA copy requires a confirmed non-boot GPU".into());
    }
    Ok(())
}

fn open_render(bdf: &str, copy: bool) -> Result<File> {
    let err = |e| format!("amdgpu {bdf}: {e}");
    let root = Path::new("/sys/bus/pci/devices").join(bdf);
    let vendor = fs::read_to_string(root.join("vendor")).map_err(err)?;
    let link = fs::read_link(root.join("driver")).map_err(err)?;
    let driver = link
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid PCI driver")?;
    let boot = copy
        .then(|| fs::read_to_string(root.join("boot_vga")))
        .transpose()
        .map_err(err)?;
    check_binding(&vendor, driver, boot.as_deref())?;
    let mut node = None;
    for entry in fs::read_dir(root.join("drm")).map_err(err)? {
        let name = entry.map_err(err)?.file_name();
        if let Some(minor) = name.to_str().and_then(render_minor)
            && node.replace((name, minor)).is_some()
        {
            return Err("ambiguous amdgpu render node".into());
        }
    }
    let (name, minor) = node.ok_or("no amdgpu render node")?;
    let file = File::options()
        .read(true)
        .write(true)
        .open(Path::new("/dev/dri").join(name))
        .map_err(err)?;
    let meta = file.metadata().map_err(err)?;
    if !meta.file_type().is_char_device()
        || meta.rdev() != (226 << 8) + u64::from(minor)
        || fs::canonicalize(format!("/sys/dev/char/226:{minor}/device")).map_err(err)?
            != fs::canonicalize(root).map_err(err)?
    {
        return Err("opened render node does not belong to the selected PCI adapter".into());
    }
    Ok(file)
}

// Linux amdgpu_kms.c amdgpu_hw_ip_info: discovery reports the specific
// silicon revision, while the generic driver block can cover multiple minors.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct Ip {
    major: u32,
    minor: u32,
    capabilities: u64,
    start_alignment: u32,
    size_alignment: u32,
    rings: u32,
    discovery: u32,
}

impl Ip {
    fn version(self) -> (u32, u32) {
        if self.discovery == 0 {
            (self.major, self.minor)
        } else {
            ((self.discovery >> 16) & 255, (self.discovery >> 8) & 255)
        }
    }

    fn check(self) -> Result<()> {
        let (major, minor) = self.version();
        if !sdma::supported(major, minor) || self.major != major || self.discovery >> 24 != 0 {
            return Err(format!("unsupported SDMA version {self:?}"));
        }
        if self.rings & 1 == 0 {
            return Err("SDMA ring 0 unavailable".into());
        }
        if !self.start_alignment.is_power_of_two() || !self.size_alignment.is_power_of_two() {
            return Err("invalid SDMA IB alignment".into());
        }
        Ok(())
    }
}

trait Device {
    fn query(&self) -> Result<(u32, u32, Ip)>;
    fn allocate(&mut self) -> Result<(u64, u64)>;
    fn roundtrip(&mut self, host: &mut [u32], ib_words: u32) -> Result<()>;
    fn close(&mut self) -> Result<()>;
}

fn perform(d: &mut impl Device, copy: bool) -> Result<String> {
    let (major, minor, ip) = d.query()?;
    let (dma_major, dma_minor) = ip.version();
    let info = format!(
        "amdgpu={major}.{minor} sdma={dma_major}.{dma_minor} discovery={:#x} rings={:#x} ib_start={} ib_size={}",
        ip.discovery, ip.rings, ip.start_alignment, ip.size_alignment
    );
    if !copy {
        return Ok(format!("{info} submissions=0"));
    }
    if major != 3 {
        return Err(format!("unsupported amdgpu DRM major {major}"));
    }
    ip.check()?;
    let (host_va, video_va) = d.allocate()?;
    let size = sdma::BO_SIZE as u64;
    if host_va == 0
        || video_va == 0
        || host_va % u64::from(ip.start_alignment) != 0
        || host_va.abs_diff(video_va) < size
        || host_va.max(video_va).checked_add(size).is_none()
    {
        return Err("invalid, overlapping or misaligned SDMA VA ranges".into());
    }
    let mut host = vec![0; sdma::BO_SIZE / 4];
    for wave in 0..plan::WAVES {
        let words = sdma::prepare(dma_major, dma_minor, host_va, video_va, wave, &mut host)?;
        if words == 0
            || words > host.len()
            || !(words * 4).is_multiple_of(ip.size_alignment as usize)
        {
            return Err("invalid SDMA IB length or padding".into());
        }
        d.roundtrip(&mut host, words as u32)
            .map_err(|e| format!("SDMA wave {wave}: {e}"))?;
        sdma::verify(wave, &host).map_err(|e| format!("SDMA readback wave {wave}: {e}"))?;
    }
    Ok(format!(
        "{info} ring=0 submissions={} payload_bytes={} guards=ok",
        plan::WAVES,
        plan::PAYLOAD_BYTES
    ))
}

fn execute(d: &mut impl Device, copy: bool) -> Result<String> {
    match (perform(d, copy), d.close()) {
        (Ok(info), Ok(())) => Ok(format!("{info} cleanup=ok")),
        (Err(e), Ok(())) => Err(e),
        (Ok(_), Err(c)) => Err(format!("cleanup: {c}")),
        (Err(e), Err(c)) => Err(format!("{e}, cleanup: {c}")),
    }
}

/// A probe only queries capabilities. Copy requires an explicit PCI pin.
pub fn run(pci: &str, copy: bool) -> Result<String> {
    let bdf = identity::canonical_pci(pci)?;
    if copy && std::env::var_os("GCL_REQUIRE_PCI").is_none() {
        return Err("amd-copy requires GCL_REQUIRE_PCI".into());
    }
    identity::require_pci(Some(&bdf))?;
    let file = open_render(&bdf, copy)?;
    let mut device = api::Session::open(&file)?;
    let report = execute(&mut device, copy)?;
    Ok(format!("pci={bdf} {report}"))
}
