//! Vendor-neutral GPU compute HAL descriptors for NVIDIA, AMD, and Intel.
//! Keeps core memory, VASpace, batch-queue, and P2P routing free of
//! single-vendor or fixed-VRAM assumptions.

pub const PCI_VENDOR_NVIDIA: u16 = 0x10de;
pub const PCI_VENDOR_AMD: u16 = 0x1002;
pub const PCI_VENDOR_INTEL: u16 = 0x8086;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Unknown(u16),
}

impl GpuVendor {
    pub const fn from_pci_id(vendor_id: u16) -> Self {
        match vendor_id {
            PCI_VENDOR_NVIDIA => Self::Nvidia,
            PCI_VENDOR_AMD => Self::Amd,
            PCI_VENDOR_INTEL => Self::Intel,
            other => Self::Unknown(other),
        }
    }

    pub const fn pci_id(self) -> u16 {
        match self {
            Self::Nvidia => PCI_VENDOR_NVIDIA,
            Self::Amd => PCI_VENDOR_AMD,
            Self::Intel => PCI_VENDOR_INTEL,
            Self::Unknown(v) => v,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Unknown(_) => "Unknown",
        }
    }

    pub const fn queue_model(self) -> QueueModel {
        match self {
            Self::Nvidia => QueueModel::GpfifoQmd,
            Self::Amd => QueueModel::AqlPm4,
            Self::Intel => QueueModel::XeCommandStreamer,
            Self::Unknown(_) => QueueModel::Generic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueModel {
    /// NVIDIA GPFIFO ring + QMDV03_00 compute launch descriptors.
    GpfifoQmd,
    /// AMD HSA/AQL packet queue + SDMA copy rings.
    AqlPm4,
    /// Intel Xe/Arc GuC-scheduled command streamer (CS) + EU batch buffers.
    XeCommandStreamer,
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntelXeArch {
    /// Integrated/early Xe-LP (Tiger Lake / Alder Lake / Raptor Lake).
    XeLp,
    /// Intel Arc A-series (DG2 / Alchemist, e.g. 0x5690..0x56c1).
    Alchemist,
    /// Intel Arc B-series (Xe2 / Battlemage, e.g. 0xe202..0xe223).
    Battlemage,
    /// Intel Core Ultra Xe-LPG / Xe2-LPG.
    XeLpg,
    Unknown(u16),
}

pub const fn classify_intel_xe(device_id: u16) -> IntelXeArch {
    match device_id {
        0x5690..=0x56c1 => IntelXeArch::Alchemist,
        0xe202..=0xe223 => IntelXeArch::Battlemage,
        0x7d40..=0x7d67 => IntelXeArch::XeLpg,
        0x9a40..=0x9a78 | 0x4680..=0x46d4 | 0xa780..=0xa7ab => IntelXeArch::XeLp,
        other => IntelXeArch::Unknown(other),
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmdGfxArch {
    /// RDNA2 (Navi 21/22/23/24, GFX10.3)
    Rdna2,
    /// RDNA3 (Navi 31/32/33, GFX11)
    Rdna3,
    /// RDNA4 (Navi 44/48, GFX12)
    Rdna4,
    /// CDNA2 / CDNA3 (MI200 / MI300, GFX90A / GFX942)
    Cdna,
    Unknown(u16),
}

pub const fn classify_amd_gfx(device_id: u16) -> AmdGfxArch {
    match device_id {
        0x73a0..=0x73ff => AmdGfxArch::Rdna2,
        0x7440..=0x748f => AmdGfxArch::Rdna3,
        0x7550..=0x759f => AmdGfxArch::Rdna4,
        0x7408..=0x743f | 0x74a0..=0x74bf => AmdGfxArch::Cdna,
        other => AmdGfxArch::Unknown(other),
    }
}

/// Runtime NVIDIA compute class dispatch from PMC_BOOT_0 (Turing through Blackwell).
pub const fn nvidia_compute_class(boot0: u32) -> u32 {
    let arch = (boot0 >> 20) & 0x1ff;
    if arch >= 0x1b0 {
        0xcdc0 // Blackwell
    } else if arch >= 0x190 {
        0xc9c0 // Ada Lovelace
    } else if arch >= 0x180 {
        0xcbc0 // Hopper
    } else if arch == 0x170 {
        0xc6c0 // Ampere GA100
    } else if arch >= 0x171 {
        0xc7c0 // Ampere GA10x
    } else if arch >= 0x160 {
        0xc5c0 // Turing
    } else {
        0xc7c0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P2pRoute {
    /// Direct GPU-to-GPU BAR1 write when Resizable BAR covers the allocation.
    DirectBar1,
    /// Double-buffered zero-copy pinned host staging (used when BAR1 is 256 MiB or non-contiguous).
    StagedMdlDoubleBuffer { chunk_bytes: usize },
    /// Same device local VRAM copy engine / compute copy kernel.
    LocalD2d,
}

/// Hardware capabilities discovered dynamically per PCI function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceCaps {
    pub vendor: GpuVendor,
    pub device_id: u16,
    pub vram_bytes: u64,
    pub bar1_bytes: u64,
    pub page_size: u64,
    pub compute_units: u32,
    pub shared_mem_per_cu: u32,
    pub max_batch_slots: u32,
    pub supports_zero_copy_mdl: bool,
    pub supports_graphs: bool,
    pub supports_vmm: bool,
    pub arch_major: u16,
    pub arch_minor: u16,
}

impl DeviceCaps {
    pub const fn rebar_enabled(&self) -> bool {
        self.vram_bytes > 0 && self.bar1_bytes >= self.vram_bytes
    }

    pub const fn select_p2p_route(&self, same_device: bool, peer: &DeviceCaps, bytes: u64) -> P2pRoute {
        if same_device {
            return P2pRoute::LocalD2d;
        }
        if peer.rebar_enabled() && peer.bar1_bytes >= bytes {
            return P2pRoute::DirectBar1;
        }
        // Double-buffered 15 MiB ping-pong staging fits inside a 16 MiB MDL DMA window.
        let chunk = 15 * 1024 * 1024;
        P2pRoute::StagedMdlDoubleBuffer { chunk_bytes: chunk }
    }

    pub const fn supports_media_engine(&self) -> bool {
        matches!(self.vendor, GpuVendor::Nvidia | GpuVendor::Amd | GpuVendor::Intel)
    }

    /// Build portable capability descriptors from discovered PCI + memory bounds.
    pub const fn from_probe(
        vendor_id: u16,
        device_id: u16,
        vram_bytes: u64,
        bar1_bytes: u64,
        compute_units: u32,
        shared_mem_per_cu: u32,
    ) -> Self {
        let vendor = GpuVendor::from_pci_id(vendor_id);
        let max_batch_slots = match vendor {
            GpuVendor::Nvidia => 64,
            GpuVendor::Amd => 64,
            GpuVendor::Intel => 32,
            GpuVendor::Unknown(_) => 1,
        };
        Self {
            vendor,
            device_id,
            vram_bytes,
            bar1_bytes,
            page_size: 4096,
            compute_units,
            shared_mem_per_cu,
            max_batch_slots,
            supports_zero_copy_mdl: true,
            supports_graphs: matches!(vendor, GpuVendor::Nvidia | GpuVendor::Amd | GpuVendor::Intel),
            supports_vmm: matches!(vendor, GpuVendor::Nvidia | GpuVendor::Amd | GpuVendor::Intel),
            arch_major: match vendor {
                GpuVendor::Nvidia => 8,
                GpuVendor::Amd => 11,
                GpuVendor::Intel => 12,
                GpuVendor::Unknown(_) => 0,
            },
            arch_minor: match vendor {
                GpuVendor::Nvidia => 6,
                _ => 0,
            },
        }
    }

    /// Concise `doctor`-style capability summary for multi-vendor diagnostics.
    pub fn doctor_line(&self) -> String {
        format!(
            "{} dev=0x{:04x} vram={}MiB bar1={}MiB rebar={} queue={:?} batch={} graphs={} vmm={}",
            self.vendor.name(),
            self.device_id,
            self.vram_bytes >> 20,
            self.bar1_bytes >> 20,
            self.rebar_enabled(),
            self.vendor.queue_model(),
            self.max_batch_slots,
            self.supports_graphs,
            self.supports_vmm
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_three_vendors() {
        assert_eq!(GpuVendor::from_pci_id(0x10de), GpuVendor::Nvidia);
        assert_eq!(GpuVendor::from_pci_id(0x1002), GpuVendor::Amd);
        assert_eq!(GpuVendor::from_pci_id(0x8086), GpuVendor::Intel);
        assert_eq!(GpuVendor::Nvidia.queue_model(), QueueModel::GpfifoQmd);
        assert_eq!(GpuVendor::Amd.queue_model(), QueueModel::AqlPm4);
        assert_eq!(GpuVendor::Intel.queue_model(), QueueModel::XeCommandStreamer);
    }

    #[test]
    fn classifies_intel_xe_families() {
        assert_eq!(classify_intel_xe(0x56a0), IntelXeArch::Alchemist);
        assert_eq!(classify_intel_xe(0xe20b), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(0x7d55), IntelXeArch::XeLpg);
        assert_eq!(classify_intel_xe(0x9a49), IntelXeArch::XeLp);
    }

    #[test]
    fn selects_p2p_route_dynamically_without_fixed_vram_assumptions() {
        let nv_no_rebar = DeviceCaps::from_probe(PCI_VENDOR_NVIDIA, 0x2204, 24 << 30, 256 << 20, 82, 100 << 10);
        let nv_rebar = DeviceCaps::from_probe(PCI_VENDOR_NVIDIA, 0x2684, 24 << 30, 32 << 30, 128, 100 << 10);
        let amd_rdna3 = DeviceCaps::from_probe(PCI_VENDOR_AMD, 0x744c, 24 << 30, 24 << 30, 96, 64 << 10);
        let intel_arc = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0x56a0, 16 << 30, 16 << 30, 32, 128 << 10);

        assert!(!nv_no_rebar.rebar_enabled());
        assert!(nv_rebar.rebar_enabled());
        assert!(amd_rdna3.rebar_enabled());
        assert!(intel_arc.rebar_enabled());

        assert_eq!(nv_no_rebar.select_p2p_route(true, &nv_no_rebar, 1 << 20), P2pRoute::LocalD2d);
        assert_eq!(
            nv_no_rebar.select_p2p_route(false, &nv_no_rebar, 128 << 20),
            P2pRoute::StagedMdlDoubleBuffer { chunk_bytes: 15 << 20 }
        );
        assert_eq!(nv_rebar.select_p2p_route(false, &nv_rebar, 128 << 20), P2pRoute::DirectBar1);
        assert_eq!(amd_rdna3.select_p2p_route(false, &intel_arc, 64 << 20), P2pRoute::DirectBar1);
        assert_eq!(intel_arc.max_batch_slots, 32);
        let line = nv_no_rebar.doctor_line();
        assert!(line.contains("NVIDIA") && line.contains("graphs=true") && line.contains("rebar=false"));
    }
}
