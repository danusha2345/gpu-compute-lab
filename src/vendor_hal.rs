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
    /// Intel Arc A-series (DG2 / Alchemist, 0x5690..=0x56bf: A770/A750/Pro A60).
    Alchemist,
    /// Intel Data Center GPU Flex (ATS-M, 0x56c0..=0x56c2: Flex 170/140).
    XeFlex,
    /// Intel Data Center GPU Max / Ponte Vecchio (Xe-HPC, 0x0bd0..=0x0bdf: Max 1550/1100).
    XeHpc,
    /// Intel Arc B-series (Xe2 / Battlemage G21 & G31: B570/B580/Pro B60/Pro B70).
    Battlemage,
    /// Intel Core Ultra Xe-LPG / Xe2-LPG (Meteor Lake / Lunar Lake).
    XeLpg,
    /// Intel Xe3 (Panther Lake 0xb080..=0xb0bf, Celestial discrete 0xe300..=0xe37f).
    Xe3,
    /// Intel Xe3P GPU D270 "Crescent Island" (160-480 GiB LPDDR5X, 57-bit VA, full-rate FP64).
    Xe3pD270,
    /// Intel Xe3P Server / Pro Workstation variants (0xd280..=0xd29f, 0xe3c0..=0xe3ff, 57-bit VA, full-rate FP64).
    Xe3p,
    Unknown(u16),
}

/// Static architectural profile for an Intel Xe generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntelXeProfile {
    pub arch: IntelXeArch,
    pub va_bits: u8,
    pub max_huge_page_bytes: u64,
    pub native_simd_widths: [u8; 2],
    pub supports_fp64: bool,
    pub full_rate_fp64: bool,
    pub default_guc_fw: &'static str,
}

pub const fn classify_intel_xe(device_id: u16) -> IntelXeArch {
    match device_id {
        // Xe-HPC Ponte Vecchio (Max 1550 0x0BD5, Max 1100 0x0BD6/0x0BDA, 0x0BD9).
        0x0bd0..=0x0bdf => IntelXeArch::XeHpc,
        // Data Center GPU Flex (Flex 170 0x56C0, Flex 140 0x56C1).
        0x56c0..=0x56c2 => IntelXeArch::XeFlex,
        // Xe-HPG Alchemist (Arc A770 0x56A0, A750 0x56A1, Pro A60 0x56B1).
        0x5690..=0x56bf => IntelXeArch::Alchemist,
        // Battlemage G21 (B570 0xE20B, B580 0xE20C, 0xE20D..=0xE216 incl. Pro B60 0xE211)
        // and Battlemage G31 (Pro B60 0xE221, Pro B70 0xE223).
        0xe202..=0xe20a
        | 0xe20b
        | 0xe20c
        | 0xe20d..=0xe216
        | 0xe217..=0xe220
        | 0xe221
        | 0xe222
        | 0xe223 => IntelXeArch::Battlemage,
        // Xe3 (Panther Lake 0xB080..=0xB0BF, Celestial 0xE300..=0xE37F).
        0xb080..=0xb0bf | 0xe300..=0xe37f => IntelXeArch::Xe3,
        // Xe3P D270 "Crescent Island" (160-480 GiB LPDDR5X, 57-bit VA, full-rate FP64).
        0xd270..=0xd27f | 0xe380..=0xe3bf => IntelXeArch::Xe3pD270,
        // Additional Xe3P Server (0xE3C0, 288 GiB HBM3e) & Xe3P Pro Workstation (0xE3D0, 64 GiB).
        0xd280..=0xd29f | 0xe3c0..=0xe3ff => IntelXeArch::Xe3p,
        0x64a0..=0x64b0 | 0x7d40..=0x7d67 => IntelXeArch::XeLpg,
        0x9a40..=0x9a78 | 0x4680..=0x46d4 | 0xa780..=0xa7ab => IntelXeArch::XeLp,
        other => IntelXeArch::Unknown(other),
    }
}

/// Return VA width, huge-page ceiling, native SIMD widths, FP64 capability, and default GuC firmware.
pub const fn intel_xe_profile(arch: IntelXeArch) -> IntelXeProfile {
    match arch {
        IntelXeArch::XeLp => IntelXeProfile {
            arch,
            va_bits: 48,
            max_huge_page_bytes: 2 * 1024 * 1024,
            native_simd_widths: [8, 16],
            supports_fp64: false,
            full_rate_fp64: false,
            default_guc_fw: "tgl_guc_70.bin",
        },
        IntelXeArch::Alchemist => IntelXeProfile {
            arch,
            va_bits: 48,
            max_huge_page_bytes: 2 * 1024 * 1024,
            native_simd_widths: [8, 16],
            supports_fp64: false,
            full_rate_fp64: false,
            default_guc_fw: "dg2_guc_70.bin",
        },
        IntelXeArch::XeFlex => IntelXeProfile {
            arch,
            va_bits: 48,
            max_huge_page_bytes: 2 * 1024 * 1024,
            native_simd_widths: [8, 16],
            supports_fp64: false,
            full_rate_fp64: false,
            default_guc_fw: "ats_m_guc_70.bin",
        },
        IntelXeArch::XeHpc => IntelXeProfile {
            arch,
            va_bits: 57,
            max_huge_page_bytes: 1024 * 1024 * 1024,
            native_simd_widths: [16, 32],
            supports_fp64: true,
            full_rate_fp64: true,
            default_guc_fw: "pvc_guc_70.bin",
        },
        IntelXeArch::XeLpg => IntelXeProfile {
            arch,
            va_bits: 48,
            max_huge_page_bytes: 2 * 1024 * 1024,
            native_simd_widths: [16, 32],
            supports_fp64: false,
            full_rate_fp64: false,
            default_guc_fw: "lnl_guc_70.bin",
        },
        IntelXeArch::Battlemage => IntelXeProfile {
            arch,
            va_bits: 48,
            max_huge_page_bytes: 2 * 1024 * 1024,
            native_simd_widths: [16, 32],
            supports_fp64: true,
            full_rate_fp64: false,
            default_guc_fw: "bmg_guc_70.bin",
        },
        IntelXeArch::Xe3 => IntelXeProfile {
            arch,
            va_bits: 48,
            max_huge_page_bytes: 2 * 1024 * 1024,
            native_simd_widths: [16, 32],
            supports_fp64: true,
            full_rate_fp64: false,
            default_guc_fw: "ptl_guc_70.bin",
        },
        IntelXeArch::Xe3pD270 | IntelXeArch::Xe3p => IntelXeProfile {
            arch,
            va_bits: 57,
            max_huge_page_bytes: 1024 * 1024 * 1024,
            native_simd_widths: [16, 32],
            supports_fp64: true,
            full_rate_fp64: true,
            default_guc_fw: "xe3p_guc_70.bin",
        },
        IntelXeArch::Unknown(_) => IntelXeProfile {
            arch,
            va_bits: 48,
            max_huge_page_bytes: 2 * 1024 * 1024,
            native_simd_widths: [16, 32],
            supports_fp64: false,
            full_rate_fp64: false,
            default_guc_fw: "bmg_guc_70.bin",
        },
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

    /// Resolve the universal hardware media ASIC profile (NVDEC/NVENC, AMD VCN, Intel VDBOX)
    /// from discovered PCI vendor/device IDs.
    pub const fn media_asic_profile(&self) -> crate::media_asic::MediaAsicProfile {
        crate::media_asic::MediaAsicProfile::from_pci(self.vendor.pci_id(), self.device_id)
    }

    /// Resolve the hardware media ASIC profile using `PMC_BOOT_0` on NVIDIA GPUs
    /// (falling back to PCI classification for AMD and Intel).
    pub const fn media_asic_profile_with_boot0(&self, boot0: u32) -> crate::media_asic::MediaAsicProfile {
        match self.vendor {
            GpuVendor::Nvidia => crate::media_asic::MediaAsicProfile::from_nvidia_boot0(boot0),
            _ => self.media_asic_profile(),
        }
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
                GpuVendor::Intel => match classify_intel_xe(device_id) {
                    IntelXeArch::Battlemage => 20,
                    IntelXeArch::Xe3 => 30,
                    IntelXeArch::Xe3pD270 | IntelXeArch::Xe3p => 35,
                    _ => 12,
                },
                GpuVendor::Unknown(_) => 0,
            },
            arch_minor: match vendor {
                GpuVendor::Nvidia => 6,
                GpuVendor::Intel => match classify_intel_xe(device_id) {
                    IntelXeArch::Battlemage => 1,
                    IntelXeArch::Alchemist | IntelXeArch::XeFlex => 55,
                    IntelXeArch::XeHpc => 60,
                    IntelXeArch::XeLpg => 70,
                    IntelXeArch::Xe3p => 1,
                    _ => 0,
                },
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


/* ==================== Cross-Vendor Bare-Metal Command Builders ==================== */

/// NVIDIA Blackwell (NVCDC0, sm_100/sm_120) 512-byte QMDV05_00 compute launch descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvidiaQmdV5 {
    pub words: [u32; 128],
}

impl NvidiaQmdV5 {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        code_va: u64,
        grid: [u32; 3],
        block: [u32; 3],
        regs: u32,
        smem_bytes: u32,
        cb0_va: u64,
        cb0_bytes: u32,
        sem_va: u64,
        sem_tag: u32,
    ) -> Self {
        let mut w = [0u32; 128];
        w[4] = 2u32 << 23;  // NVCDC0_QMDV05_00_QMD_TYPE_GRID_CTA
        w[14] = 5u32 << 20; // NVCDC0_QMDV05_00_QMD_MAJOR_VERSION = 5
        if sem_va != 0 {
            w[9] = 1u32 | (1u32 << 1) | (1u32 << 3); // ENABLE | ONE_WORD | FE_SYSMEMBAR
            w[15] = sem_va as u32;
            w[16] = ((sem_va >> 32) as u32) & 0x01ff_ffff;
            w[17] = sem_tag;
        }
        w[32] = (code_va >> 4) as u32;
        w[33] = ((code_va >> 36) as u32) & 0x001f_ffff;
        w[34] = (block[0] & 0xffff) | ((block[1] & 0xffff) << 16);
        w[35] = (block[2] & 0xff) | ((regs & 0x1ff) << 8) | (1u32 << 17);
        w[36] = (smem_bytes.saturating_add(127) >> 7) & 0x7ff;
        w[39] = grid[0].max(1);
        w[40] = grid[1].max(1) & 0xffff;
        w[41] = grid[2].max(1) & 0xffff;
        if cb0_va != 0 && cb0_bytes != 0 {
            w[42] = (cb0_va >> 6) as u32;
            w[43] = (((cb0_va >> 38) as u32) & 0x7_ffff)
                | (((cb0_bytes.saturating_add(15) >> 4) & 0x1fff) << 19);
            w[58] = 1u32; // CONSTANT_BUFFER_VALID(0)
        }
        Self { words: w }
    }
}

/// AMD HSA/AQL 64-byte Kernel Dispatch Packet (RDNA2/3/4 & CDNA2/3 user-mode AQL ring).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmdAqlKernelDispatch {
    pub header: u16,
    pub setup: u16,
    pub workgroup_size_x: u16,
    pub workgroup_size_y: u16,
    pub workgroup_size_z: u16,
    pub reserved0: u16,
    pub grid_size_x: u32,
    pub grid_size_y: u32,
    pub grid_size_z: u32,
    pub private_segment_size: u32,
    pub group_segment_size: u32,
    pub kernel_object: u64,
    pub kernarg_address: u64,
    pub reserved2: u64,
    pub completion_signal: u64,
}

impl AmdAqlKernelDispatch {
    pub const PACKET_TYPE_KERNEL_DISPATCH: u16 = 2;
    pub const FENCE_SCOPE_SYSTEM: u16 = 2;

    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        dims: u16,
        workgroup: [u16; 3],
        grid_threads: [u32; 3],
        lds_bytes: u32,
        scratch_bytes: u32,
        kernel_object: u64,
        kernarg_address: u64,
        completion_signal: u64,
    ) -> Self {
        // Header: [7:0]=type(2), [8]=barrier(1), [10:9]=acquire(2), [12:11]=release(2)
        let header = Self::PACKET_TYPE_KERNEL_DISPATCH
            | (1u16 << 8)
            | (Self::FENCE_SCOPE_SYSTEM << 9)
            | (Self::FENCE_SCOPE_SYSTEM << 11);
        Self {
            header,
            setup: dims & 3,
            workgroup_size_x: workgroup[0],
            workgroup_size_y: workgroup[1],
            workgroup_size_z: workgroup[2],
            reserved0: 0,
            grid_size_x: grid_threads[0],
            grid_size_y: grid_threads[1],
            grid_size_z: grid_threads[2],
            private_segment_size: scratch_bytes,
            group_segment_size: lds_bytes,
            kernel_object,
            kernarg_address,
            reserved2: 0,
            completion_signal,
        }
    }
}

/// AMD PM4 TYPE-3 packet helper (MEC compute rings) & SDMA v5/v6 linear DMA packet.
pub mod amd_packets {
    pub const PM4_TYPE3: u32 = 3 << 30;
    pub const IT_DISPATCH_DIRECT: u32 = 0x15;
    pub const IT_RELEASE_MEM: u32 = 0x49;
    pub const IT_SET_SH_REG: u32 = 0x76;
    pub const SDMA_OP_COPY: u32 = 0x01;

    pub const fn pm4_type3_header(opcode: u32, body_dwords: u32) -> u32 {
        PM4_TYPE3 | (((body_dwords.saturating_sub(1)) & 0x3fff) << 16) | ((opcode & 0xff) << 8)
    }

    pub const fn dispatch_direct(gx: u32, gy: u32, gz: u32, initiator: u32) -> [u32; 5] {
        [pm4_type3_header(IT_DISPATCH_DIRECT, 4), gx, gy, gz, initiator]
    }

    /// 7-dword SDMA linear copy packet (RDNA2/3/4 & CDNA2/3 async DMA engine).
    pub const fn sdma_copy_linear(src_va: u64, dst_va: u64, bytes: u32) -> [u32; 7] {
        let count_m1 = bytes.saturating_sub(1);
        [
            SDMA_OP_COPY, // opcode=COPY(1), sub_op=LINEAR(0)
            count_m1,
            0, // parameter
            src_va as u32,
            (src_va >> 32) as u32,
            dst_va as u32,
            (dst_va >> 32) as u32,
        ]
    }
}

/// Intel Xe / Arc (Alchemist, Battlemage, Xe-LPG) GuC Command Streamer & Blitter packets.
pub mod intel_xe_packets {
    pub const MI_BATCH_BUFFER_END: u32 = 0x0a << 23;
    pub const MI_BATCH_BUFFER_START_2ND: u32 = (0x31 << 23) | (1 << 8) | 1; // 3 dwords (len-2 = 1)
    pub const PIPE_CONTROL_HDR: u32 = (0x3 << 29) | (0x3 << 27) | (0x2 << 24) | 4; // 6 dwords
    pub const MEM_COPY_HDR: u32 = (0x2 << 29) | (0x42 << 22) | 8; // BCS linear MEM_COPY (10 dwords)

    pub const fn mi_batch_buffer_start(batch_gpu_va: u64) -> [u32; 3] {
        [
            MI_BATCH_BUFFER_START_2ND,
            (batch_gpu_va as u32) & !3u32,
            (batch_gpu_va >> 32) as u32,
        ]
    }

    /// Intel Xe PIPE_CONTROL with CS_STALL + DC_FLUSH + Post-Sync immediate 64-bit write.
    pub const fn pipe_control_signal(sem_gpu_va: u64, value: u64) -> [u32; 6] {
        // Bit 20 = CS_STALL, Bit 14 = Post-Sync Write Immediate Data (1 << 14), Bit 5 = DC_FLUSH
        let flags = (1u32 << 20) | (1u32 << 14) | (1u32 << 5);
        [
            PIPE_CONTROL_HDR,
            flags,
            (sem_gpu_va as u32) & !7u32,
            (sem_gpu_va >> 32) as u32,
            value as u32,
            (value >> 32) as u32,
        ]
    }

    /// Intel Xe BCS (Blitter Copy Engine) linear MEM_COPY packet (10 dwords).
    pub const fn bcs_mem_copy(src_va: u64, dst_va: u64, bytes: u32) -> [u32; 10] {
        [
            MEM_COPY_HDR,
            bytes.saturating_sub(1), // width in bytes - 1
            0,                       // height - 1 = 0 (1D linear)
            0,                       // src/dst pitch
            src_va as u32,
            (src_va >> 32) as u32,
            dst_va as u32,
            (dst_va >> 32) as u32,
            0, // MOCS
            0,
        ]
    }
}

/// Vendor-neutral hardware video codec identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
    Av1,
    Vp9,
    Vp8,
}

/// Official NVIDIA NVDEC (NVC5B0..NVCBB0) & NVENC (NVC7B7/NVC9B7) pushbuffer method builders.
/// Accepts dynamic `class_id` discovered from GSP-RM/Boot0 - zero GPU-generation hardcodes.
pub mod nvidia_media_packets {
    use super::VideoCodec;

    /// Default free subchannel for NVDEC/NVENC on NVC56F+ (slots 0..4 are fixed 3D/GR/I2M/2D/CE).
    pub const MEDIA_SUBCH: u32 = 5;
    pub const SET_OBJECT: u32 = 0x0000;
    pub const SET_APPLICATION_ID: u32 = 0x0200;
    pub const SEMAPHORE_A: u32 = 0x0240;
    pub const EXECUTE: u32 = 0x0300;
    pub const NVDEC_SET_CONTROL_PARAMS: u32 = 0x0400;
    pub const NVENC_SET_CONTROL_PARAMS: u32 = 0x0700;

    #[inline]
    pub const fn method_hdr(subch: u32, method_off: u32, count: u32) -> u32 {
        (1u32 << 29) | ((count & 0x1fff) << 16) | ((subch & 7) << 13) | ((method_off >> 2) & 0xfff)
    }

    pub const fn nvdec_app_id(codec: VideoCodec) -> u32 {
        match codec {
            VideoCodec::H264 => 0x03,
            VideoCodec::Vp8 => 0x05,
            VideoCodec::Hevc => 0x07,
            VideoCodec::Vp9 => 0x09,
            VideoCodec::Av1 => 0x12, // AVD / AV1 unified decode ID on NVC7B0+
        }
    }

    pub const fn nvdec_codec_type(codec: VideoCodec) -> u32 {
        match codec {
            VideoCodec::H264 => 0x03,
            VideoCodec::Vp8 => 0x05,
            VideoCodec::Hevc => 0x07,
            VideoCodec::Vp9 => 0x09,
            VideoCodec::Av1 => 0x0a,
        }
    }

    pub const fn nvenc_app_id(codec: VideoCodec) -> u32 {
        match codec {
            VideoCodec::H264 => 0x01,
            VideoCodec::Vp8 => 0x02,
            VideoCodec::Hevc => 0x03,
            VideoCodec::Vp9 => 0x04,
            VideoCodec::Av1 => 0x07, // AV1 on Ada+ (NVC9B7+)
        }
    }

    /// Encode SET_OBJECT + SET_APPLICATION_ID + SET_CONTROL_PARAMS for NVDEC/NVENC.
    pub const fn setup_push(is_enc: bool, subch: u32, class_id: u32, codec: VideoCodec) -> [u32; 6] {
        let app = if is_enc { nvenc_app_id(codec) } else { nvdec_app_id(codec) };
        let ctrl_off = if is_enc { NVENC_SET_CONTROL_PARAMS } else { NVDEC_SET_CONTROL_PARAMS };
        let ctrl_val = if is_enc { 0x03 } else { nvdec_codec_type(codec) };
        [
            method_hdr(subch, SET_OBJECT, 1),
            class_id,
            method_hdr(subch, SET_APPLICATION_ID, 1),
            app,
            method_hdr(subch, ctrl_off, 1),
            ctrl_val,
        ]
    }

    /// Encode EXECUTE(NOTIFY_ENABLE | AWAKEN_ENABLE) + host-coherent semaphore release words.
    pub const fn execute_and_release(subch: u32, sem_va: u64, tag: u32) -> [u32; 6] {
        [
            method_hdr(subch, EXECUTE, 1),
            0x0101, // NOTIFY_ENABLE (bit 0) | AWAKEN_ENABLE (bit 8)
            method_hdr(subch, SEMAPHORE_A, 3),
            ((sem_va >> 32) as u32) & 0xff,
            sem_va as u32,
            tag,
        ]
    }
}

/// AMD VCN (Video Core Next, RDNA2/3/4) unified ring IB packet builders.
pub mod amd_vcn_packets {
    use super::VideoCodec;

    pub const VCN_CMD_SESSION_INFO: u32 = 0x0000_0001;
    pub const VCN_CMD_DECODE_IB: u32 = 0x0000_0003;
    pub const VCN_CMD_ENCODE_IB: u32 = 0x0000_0004;
    pub const VCN_CMD_CODEC_H264: u32 = 0x00;
    pub const VCN_CMD_CODEC_HEVC: u32 = 0x01;
    pub const VCN_CMD_CODEC_AV1: u32 = 0x02;
    pub const VCN_CMD_CODEC_VP9: u32 = 0x03;

    pub const fn codec_id(codec: VideoCodec) -> u32 {
        match codec {
            VideoCodec::H264 => VCN_CMD_CODEC_H264,
            VideoCodec::Hevc => VCN_CMD_CODEC_HEVC,
            VideoCodec::Av1 => VCN_CMD_CODEC_AV1,
            VideoCodec::Vp9 | VideoCodec::Vp8 => VCN_CMD_CODEC_VP9,
        }
    }

    /// 6-dword AMD VCN unified queue command header (length, cmd_id, codec, session_va lo/hi, flags).
    pub const fn unified_ib_cmd(is_enc: bool, codec: VideoCodec, session_va: u64, payload_bytes: u32) -> [u32; 6] {
        [
            payload_bytes,
            if is_enc { VCN_CMD_ENCODE_IB } else { VCN_CMD_DECODE_IB },
            codec_id(codec),
            session_va as u32,
            (session_va >> 32) as u32,
            VCN_CMD_SESSION_INFO,
        ]
    }
}

/// Intel Xe VDBox (MFX / HCP / AVP) hardware media pipe mode headers.
pub mod intel_vdbox_packets {
    use super::VideoCodec;

    pub const MFX_PIPE_MODE_SELECT: u32 = (0x3 << 29) | (0x3 << 27) | (0x0 << 24) | 3; // H.264/VP8 (5 dwords)
    pub const HCP_PIPE_MODE_SELECT: u32 = (0x3 << 29) | (0x3 << 27) | (0x7 << 24) | 4; // HEVC/VP9 (6 dwords)
    pub const AVP_PIPE_MODE_SELECT: u32 = (0x3 << 29) | (0x3 << 27) | (0x8 << 24) | 4; // AV1 (6 dwords)

    pub const fn pipe_mode_select(is_enc: bool, codec: VideoCodec) -> [u32; 2] {
        let hdr = match codec {
            VideoCodec::H264 | VideoCodec::Vp8 => MFX_PIPE_MODE_SELECT,
            VideoCodec::Hevc | VideoCodec::Vp9 => HCP_PIPE_MODE_SELECT,
            VideoCodec::Av1 => AVP_PIPE_MODE_SELECT,
        };
        let mode = if is_enc { 1u32 } else { 0u32 };
        [hdr, mode]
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
        // Xe-HPC Ponte Vecchio (Max 1550 / Max 1100)
        assert_eq!(classify_intel_xe(0x0bd5), IntelXeArch::XeHpc);
        assert_eq!(classify_intel_xe(0x0bd6), IntelXeArch::XeHpc);
        assert_eq!(classify_intel_xe(0x0bd9), IntelXeArch::XeHpc);
        assert_eq!(classify_intel_xe(0x0bda), IntelXeArch::XeHpc);
        // Data Center GPU Flex (Flex 170 / Flex 140)
        assert_eq!(classify_intel_xe(0x56c0), IntelXeArch::XeFlex);
        assert_eq!(classify_intel_xe(0x56c1), IntelXeArch::XeFlex);
        // Alchemist (Arc A770 / A750 / Pro A60)
        assert_eq!(classify_intel_xe(0x56a0), IntelXeArch::Alchemist);
        assert_eq!(classify_intel_xe(0x56a1), IntelXeArch::Alchemist);
        assert_eq!(classify_intel_xe(0x56b1), IntelXeArch::Alchemist);
        // Battlemage G21: B570, B580, 0xE20D..=0xE216 (incl. Pro B60 0xE211)
        assert_eq!(classify_intel_xe(0xe20b), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(0xe20c), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(0xe20d), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(0xe211), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(0xe216), IntelXeArch::Battlemage);
        // Battlemage G31: Pro B60 0xE221, Pro B70 0xE223
        assert_eq!(classify_intel_xe(0xe221), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(0xe223), IntelXeArch::Battlemage);
        // Xe3 (Panther Lake / Celestial discrete) & Xe3P D270 / Xe3P Server / Pro
        assert_eq!(classify_intel_xe(0xb080), IntelXeArch::Xe3);
        assert_eq!(classify_intel_xe(0xe300), IntelXeArch::Xe3);
        assert_eq!(classify_intel_xe(0xe310), IntelXeArch::Xe3);
        assert_eq!(classify_intel_xe(0xe320), IntelXeArch::Xe3);
        assert_eq!(classify_intel_xe(0xd270), IntelXeArch::Xe3pD270);
        assert_eq!(classify_intel_xe(0xe380), IntelXeArch::Xe3pD270);
        assert_eq!(classify_intel_xe(0xd280), IntelXeArch::Xe3p);
        assert_eq!(classify_intel_xe(0xe3c0), IntelXeArch::Xe3p);
        assert_eq!(classify_intel_xe(0xe3d0), IntelXeArch::Xe3p);
        assert_eq!(classify_intel_xe(0x7d55), IntelXeArch::XeLpg);
        assert_eq!(classify_intel_xe(0x9a49), IntelXeArch::XeLp);
    }

    #[test]
    fn intel_xe_profile_covers_xe2_and_xe3p_d270_specs() {
        let hpc = intel_xe_profile(IntelXeArch::XeHpc);
        assert_eq!(hpc.va_bits, 57);
        assert_eq!(hpc.max_huge_page_bytes, 1024 * 1024 * 1024);
        assert_eq!(hpc.native_simd_widths, [16, 32]);
        assert!(hpc.supports_fp64);
        assert!(hpc.full_rate_fp64);
        assert_eq!(hpc.default_guc_fw, "pvc_guc_70.bin");

        let flex = intel_xe_profile(IntelXeArch::XeFlex);
        assert_eq!(flex.va_bits, 48);
        assert_eq!(flex.max_huge_page_bytes, 2 * 1024 * 1024);
        assert_eq!(flex.native_simd_widths, [8, 16]);
        assert!(!flex.supports_fp64);
        assert!(!flex.full_rate_fp64);
        assert_eq!(flex.default_guc_fw, "ats_m_guc_70.bin");

        let alc = intel_xe_profile(IntelXeArch::Alchemist);
        assert_eq!(alc.va_bits, 48);
        assert_eq!(alc.max_huge_page_bytes, 2 * 1024 * 1024);
        assert_eq!(alc.native_simd_widths, [8, 16]);
        assert_eq!(alc.default_guc_fw, "dg2_guc_70.bin");

        let bmg = intel_xe_profile(IntelXeArch::Battlemage);
        assert_eq!(bmg.va_bits, 48);
        assert_eq!(bmg.max_huge_page_bytes, 2 * 1024 * 1024);
        assert_eq!(bmg.native_simd_widths, [16, 32]);
        assert!(bmg.supports_fp64);
        assert!(!bmg.full_rate_fp64);
        assert_eq!(bmg.default_guc_fw, "bmg_guc_70.bin");

        let d270 = intel_xe_profile(IntelXeArch::Xe3pD270);
        assert_eq!(d270.va_bits, 57);
        assert_eq!(d270.max_huge_page_bytes, 1024 * 1024 * 1024);
        assert_eq!(d270.native_simd_widths, [16, 32]);
        assert!(d270.supports_fp64);
        assert!(d270.full_rate_fp64);
        assert_eq!(d270.default_guc_fw, "xe3p_guc_70.bin");

        let xe3p = intel_xe_profile(IntelXeArch::Xe3p);
        assert_eq!(xe3p.va_bits, 57);
        assert_eq!(xe3p.max_huge_page_bytes, 1024 * 1024 * 1024);
        assert_eq!(xe3p.native_simd_widths, [16, 32]);
        assert!(xe3p.supports_fp64);
        assert!(xe3p.full_rate_fp64);
        assert_eq!(xe3p.default_guc_fw, "xe3p_guc_70.bin");
    }

    #[test]
    fn intel_xe_hpc_flex_alchemist_celestial_xe3p_caps_and_routing() {
        let max1550 = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0x0bd5, 128 << 30, 128 << 30, 128, 128 << 10);
        let max1100 = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0x0bd6, 48 << 30, 48 << 30, 56, 128 << 10);
        let flex170 = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0x56c0, 16 << 30, 16 << 30, 32, 64 << 10);
        let a770 = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0x56a0, 16 << 30, 16 << 30, 32, 64 << 10);
        let pro_a60 = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0x56b1, 6 << 30, 6 << 30, 16, 64 << 10);
        let cel = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0xe310, 24 << 30, 24 << 30, 32, 128 << 10);
        let xe3p_srv = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0xe3c0, 288 << 30, 288 << 30, 128, 128 << 10);
        let xe3p_pro = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0xe3d0, 64 << 30, 64 << 30, 40, 128 << 10);

        assert_eq!((max1550.arch_major, max1550.arch_minor), (12, 60));
        assert_eq!((max1100.arch_major, max1100.arch_minor), (12, 60));
        assert_eq!((flex170.arch_major, flex170.arch_minor), (12, 55));
        assert_eq!((a770.arch_major, a770.arch_minor), (12, 55));
        assert_eq!((pro_a60.arch_major, pro_a60.arch_minor), (12, 55));
        assert_eq!((cel.arch_major, cel.arch_minor), (30, 0));
        assert_eq!((xe3p_srv.arch_major, xe3p_srv.arch_minor), (35, 1));
        assert_eq!((xe3p_pro.arch_major, xe3p_pro.arch_minor), (35, 1));

        assert_eq!(max1550.select_p2p_route(false, &xe3p_srv, 128 << 30), P2pRoute::DirectBar1);
        assert_eq!(
            xe3p_srv.select_p2p_route(false, &max1100, 128 << 30),
            P2pRoute::StagedMdlDoubleBuffer { chunk_bytes: 15 << 20 }
        );
    }

    #[test]
    fn d270_160gib_and_480gib_vram_p2p_routing_has_no_overflow() {
        let d270_160g = DeviceCaps::from_probe(
            PCI_VENDOR_INTEL,
            0xd270,
            160u64 << 30,
            160u64 << 30,
            128,
            128 << 10,
        );
        let d270_480g = DeviceCaps::from_probe(
            PCI_VENDOR_INTEL,
            0xd270,
            480u64 << 30,
            480u64 << 30,
            256,
            128 << 10,
        );
        let d270_small_bar = DeviceCaps::from_probe(
            PCI_VENDOR_INTEL,
            0xd270,
            480u64 << 30,
            256u64 << 20,
            256,
            128 << 10,
        );
        assert!(d270_160g.rebar_enabled());
        assert!(d270_480g.rebar_enabled());
        assert!(!d270_small_bar.rebar_enabled());
        assert_eq!(d270_480g.arch_major, 35);
        assert_eq!(
            d270_160g.select_p2p_route(false, &d270_480g, 200u64 << 30),
            P2pRoute::DirectBar1
        );
        assert_eq!(
            d270_480g.select_p2p_route(false, &d270_160g, 200u64 << 30),
            P2pRoute::StagedMdlDoubleBuffer { chunk_bytes: 15 << 20 }
        );
        assert_eq!(
            d270_480g.select_p2p_route(true, &d270_480g, 480u64 << 30),
            P2pRoute::LocalD2d
        );
        let line = d270_480g.doctor_line();
        assert!(line.contains("vram=491520MiB") && line.contains("bar1=491520MiB"));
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

    #[test]
    fn nvidia_blackwell_qmd_v5_bitfields_match_spec() {
        let q = NvidiaQmdV5::build(
            0x80_0000_1000,
            [128, 4, 2],
            [256, 2, 1],
            64,
            16384,
            0x80_0001_0000,
            1024,
            0x80_0002_0000,
            42,
        );
        assert_eq!(q.words[4] >> 23, 2); // GRID_CTA
        assert_eq!((q.words[14] >> 20) & 0xf, 5); // QMD_MAJOR_VERSION = 5
        assert_eq!(q.words[17], 42); // RELEASE_SEMAPHORE0_PAYLOAD
        assert_eq!(q.words[32], (0x80_0000_1000u64 >> 4) as u32);
        assert_eq!(q.words[34], 256 | (2 << 16));
        assert_eq!(q.words[36], 16384 >> 7);
        assert_eq!(q.words[39], 128);
        assert_eq!(q.words[58], 1);
    }

    #[test]
    fn amd_aql_pm4_and_sdma_packets_encode_cleanly() {
        assert_eq!(core::mem::size_of::<AmdAqlKernelDispatch>(), 64);
        let aql = AmdAqlKernelDispatch::new(
            1,
            [256, 1, 1],
            [65536, 1, 1],
            8192,
            0,
            0xdead_beef_0000,
            0xfeed_face_0000,
            0x1234_5678,
        );
        assert_eq!(aql.header & 0xff, 2); // HSA_PACKET_TYPE_KERNEL_DISPATCH
        assert_eq!(aql.group_segment_size, 8192);
        let pm4 = amd_packets::dispatch_direct(256, 1, 1, 1);
        assert_eq!(pm4[0], (3u32 << 30) | (3u32 << 16) | (0x15u32 << 8));
        let sdma = amd_packets::sdma_copy_linear(0x1_0000_0000, 0x2_0000_0000, 4096);
        assert_eq!(sdma[0], 0x01);
        assert_eq!(sdma[1], 4095);
        assert_eq!(sdma[4], 1);
        assert_eq!(sdma[6], 2);
    }

    #[test]
    fn intel_xe_cs_and_bcs_packets_encode_cleanly() {
        let bb = intel_xe_packets::mi_batch_buffer_start(0x1_2345_6000);
        assert_eq!(bb[0] >> 23, 0x31);
        assert_eq!(bb[1], 0x2345_6000);
        assert_eq!(bb[2], 1);
        let pc = intel_xe_packets::pipe_control_signal(0x0_8000_1000, 99);
        assert_eq!(pc[4], 99);
        assert_ne!(pc[1] & (1 << 20), 0); // CS_STALL
        let cp = intel_xe_packets::bcs_mem_copy(0x1000_0000, 0x2000_0000, 65536);
        assert_eq!(cp[1], 65535);
        assert_eq!(cp[4], 0x1000_0000);
        assert_eq!(cp[6], 0x2000_0000);
    }

    #[test]
    fn universal_media_packets_nv_amd_intel_encode_cleanly() {
        let nv = nvidia_media_packets::setup_push(false, nvidia_media_packets::MEDIA_SUBCH, 0xc7b0, VideoCodec::Hevc);
        assert_eq!((nv[0] >> 13) & 7, nvidia_media_packets::MEDIA_SUBCH);
        assert_eq!(nv[1], 0xc7b0);
        assert_eq!(nv[3], 0x07); // NVC7B0_SET_APPLICATION_ID_ID_HEVC
        assert_eq!(nv[5], 0x07); // NVC7B0_SET_CONTROL_PARAMS_CODEC_TYPE_HEVC
        let ex = nvidia_media_packets::execute_and_release(0, 0x80_0000_13c0, 7);
        assert_eq!(ex[1], 0x0101); // NOTIFY | AWAKEN
        assert_eq!(ex[5], 7);

        let amd = amd_vcn_packets::unified_ib_cmd(true, VideoCodec::Av1, 0x2_0000_4000, 4096);
        assert_eq!(amd[0], 4096);
        assert_eq!(amd[1], amd_vcn_packets::VCN_CMD_ENCODE_IB);
        assert_eq!(amd[2], amd_vcn_packets::VCN_CMD_CODEC_AV1);
        assert_eq!(amd[4], 2);

        let xe_h = intel_vdbox_packets::pipe_mode_select(false, VideoCodec::Hevc);
        assert_eq!(xe_h[0], intel_vdbox_packets::HCP_PIPE_MODE_SELECT);
        assert_eq!(xe_h[1], 0);
        let xe_a = intel_vdbox_packets::pipe_mode_select(true, VideoCodec::Av1);
        assert_eq!(xe_a[0], intel_vdbox_packets::AVP_PIPE_MODE_SELECT);
        assert_eq!(xe_a[1], 1);
    }

    #[test]
    fn device_caps_resolves_media_asic_profiles_for_all_vendors() {
        let nv = DeviceCaps::from_probe(PCI_VENDOR_NVIDIA, 0x2684, 24 << 30, 24 << 30, 128, 100 << 10);
        assert_eq!(nv.media_asic_profile().codename, "ad102");
        assert_eq!(nv.media_asic_profile_with_boot0(0x1b20_00a1).codename, "gb202");

        let amd = DeviceCaps::from_probe(PCI_VENDOR_AMD, 0x744c, 24 << 30, 24 << 30, 96, 64 << 10);
        assert_eq!(amd.media_asic_profile().codename, "vcn4");

        let intel = DeviceCaps::from_probe(PCI_VENDOR_INTEL, 0xe20c, 12 << 30, 12 << 30, 20, 128 << 10);
        assert_eq!(intel.media_asic_profile().codename, "xe2");
    }
}
