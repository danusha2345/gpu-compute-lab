//! Standalone `#![no_std]` WDDM 3.x User-Mode Display Driver (UMD) core crate for GCL6.
//!
//! Provides:
//! - Multi-vendor adapter lifecycle (`open_adapter`, `close_adapter`, `query_adapter_caps`)
//!   for D3D9/10/11 (`OpenAdapter`, `OpenAdapter10`, `OpenAdapter10_2`) and D3D12 (`OpenAdapter12`)
//!   covering NVIDIA Turing..Blackwell (`4..480 GiB`), Intel Xe, and AMD GFX.
//! - Resource / Texture / Buffer / Heap sizing & alignment planner (256-byte row pitch,
//!   64 KiB tile alignment, full mip-chain & planar YUV support).
//! - DXGI Swapchain & Present descriptor planner (double/triple buffering, tearing/VSync, HDR10/FP16).
//! - `D3DKMTEscape` `'GCL6'` (`0x364C4347`) packet encoder/decoder matching `kernel/wddm_vidpn.rs`.

#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod adapter;
pub mod escape;
pub mod ffi;
pub mod resource;
pub mod swapchain;

pub const GCL_UMD_OK: u32 = 0;
pub const GCL_UMD_ERR_NULL: u32 = 1;
pub const GCL_UMD_ERR_INVALID_ARG: u32 = 2;
pub const GCL_UMD_ERR_UNSUPPORTED: u32 = 3;
pub const GCL_UMD_ERR_BUFFER_TOO_SMALL: u32 = 4;
pub const GCL_UMD_ERR_BAD_MAGIC: u32 = 5;
pub const GCL_UMD_ERR_OVERFLOW: u32 = 6;
pub const GCL_UMD_ERR_CAPACITY: u32 = 7;
pub const GCL_UMD_ERR_NOT_FOUND: u32 = 8;

#[cfg(not(any(test, feature = "std")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use crate::adapter::{
        ARCH_AMD_CDNA3, ARCH_AMD_RDNA3, ARCH_INTEL_XE_HPC, ARCH_INTEL_XE_HPG, ARCH_NV_BLACKWELL,
        ARCH_NV_TURING, CAP_COMPUTE, CAP_HDR10, CAP_MESH_SHADERS, CAP_RAYTRACING, CAP_TEARING,
        GCL_UMD_API_D3D10_2, GCL_UMD_API_D3D12, GclUmdAdapterCaps, PCI_VENDOR_AMD,
        PCI_VENDOR_INTEL, PCI_VENDOR_NVIDIA, close_adapter, open_adapter, query_adapter_caps,
    };
    use crate::escape::{
        GCL_ESC_COMPUTE_SUBMIT, GCL_ESC_QUERY_INFO, GCL_ESC_QUERY_NODE, GCL_ESC_QUERY_VIDPN,
        GCL_ESC_SYNC_FENCE, GCL_ESCAPE_HEADER_BYTES, GCL_ESCAPE_MAGIC, GclUmdComputeSubmitPayload,
        GclUmdEscapeHeader, GclUmdSyncFencePayload, decode_compute_submit, decode_escape_header,
        decode_sync_fence, encode_compute_submit, encode_escape_packet, encode_sync_fence,
        escape_packet_min_sizes,
    };
    use crate::resource::{
        FMT_BGRA8_UNORM, FMT_D24S8, FMT_D32F, FMT_NV12, FMT_P010, FMT_P016, FMT_RGB10A2_UNORM,
        FMT_RGBA8_UNORM, FMT_RGBA16F, GclUmdResourceDesc, RES_BUFFER, RES_TEXTURE2D, RES_TEXTURE3D,
        ROW_PITCH_ALIGN, TILE_ALIGN_BYTES, plan_resource,
    };
    use crate::swapchain::{
        COLORSPACE_HDR_SCRGB_FP16, COLORSPACE_HDR10_ST2084, COLORSPACE_SRGB_8BIT,
        GclUmdSwapchainDesc, PRESENT_FLAG_ALLOW_TEARING, PRESENT_FLAG_FLIP_DISCARD,
        PRESENT_FLAG_HDR, PRESENT_FLAG_VSYNC, plan_swapchain,
    };
    use crate::{
        GCL_UMD_ERR_BAD_MAGIC, GCL_UMD_ERR_BUFFER_TOO_SMALL, GCL_UMD_ERR_INVALID_ARG,
        GCL_UMD_ERR_NOT_FOUND, GCL_UMD_ERR_NULL, GCL_UMD_ERR_UNSUPPORTED, GCL_UMD_OK,
    };

    #[test]
    fn test_adapter_lifecycle_d3d11_and_d3d12_nvidia_turing_to_blackwell() {
        let mut h_turing = 0u64;
        let mut caps_turing = GclUmdAdapterCaps::zeroed();
        assert_eq!(
            open_adapter(
                GCL_UMD_API_D3D10_2,
                PCI_VENDOR_NVIDIA,
                0x1E04, // Turing RTX 2080 Ti
                11,
                &mut h_turing,
                &mut caps_turing,
            ),
            GCL_UMD_OK
        );
        assert_ne!(h_turing, 0);
        assert_eq!(caps_turing.arch_family, ARCH_NV_TURING);
        assert_eq!(caps_turing.d3d_feature_level, 0xB100);
        assert_eq!(caps_turing.vram_bytes, 11u64 * 1024 * 1024 * 1024);

        let mut h_bw = 0u64;
        let mut caps_bw = GclUmdAdapterCaps::zeroed();
        assert_eq!(
            open_adapter(
                GCL_UMD_API_D3D12,
                PCI_VENDOR_NVIDIA,
                0x2900, // Blackwell B200 / GB300
                480,
                &mut h_bw,
                &mut caps_bw,
            ),
            GCL_UMD_OK
        );
        assert_ne!(h_bw, 0);
        assert_ne!(h_bw, h_turing);
        assert_eq!(caps_bw.arch_family, ARCH_NV_BLACKWELL);
        assert_eq!(caps_bw.d3d_feature_level, 0xC200);
        assert_eq!(caps_bw.vram_bytes, 480u64 * 1024 * 1024 * 1024);
        assert_ne!(caps_bw.flags & (CAP_COMPUTE | CAP_RAYTRACING | CAP_MESH_SHADERS), 0);

        let mut queried = GclUmdAdapterCaps::zeroed();
        assert_eq!(query_adapter_caps(h_bw, &mut queried), GCL_UMD_OK);
        assert_eq!(queried, caps_bw);

        assert_eq!(close_adapter(h_turing), GCL_UMD_OK);
        assert_eq!(close_adapter(h_bw), GCL_UMD_OK);
        // Double close fails with NOT_FOUND
        assert_eq!(close_adapter(h_bw), GCL_UMD_ERR_NOT_FOUND);
        assert_eq!(query_adapter_caps(h_bw, &mut queried), GCL_UMD_ERR_NOT_FOUND);
    }

    #[test]
    fn test_adapter_multi_vendor_intel_xe_and_amd_gfx() {
        let mut h_intel = 0u64;
        let mut caps_intel = GclUmdAdapterCaps::zeroed();
        assert_eq!(
            open_adapter(
                GCL_UMD_API_D3D12,
                PCI_VENDOR_INTEL,
                0xE20B, // Arc B580 Battlemage Xe2-HPG
                12,
                &mut h_intel,
                &mut caps_intel,
            ),
            GCL_UMD_OK
        );
        assert_eq!(caps_intel.vendor_id, PCI_VENDOR_INTEL);
        assert_eq!(caps_intel.arch_family, ARCH_INTEL_XE_HPG);
        assert_eq!(caps_intel.vram_bytes, 12u64 << 30);

        let mut h_pvc = 0u64;
        let mut caps_pvc = GclUmdAdapterCaps::zeroed();
        assert_eq!(
            open_adapter(
                GCL_UMD_API_D3D12,
                PCI_VENDOR_INTEL,
                0x0BD5, // Data Center GPU Max (Ponte Vecchio Xe-HPC)
                128,
                &mut h_pvc,
                &mut caps_pvc,
            ),
            GCL_UMD_OK
        );
        assert_eq!(caps_pvc.arch_family, ARCH_INTEL_XE_HPC);

        let mut h_amd = 0u64;
        let mut caps_amd = GclUmdAdapterCaps::zeroed();
        assert_eq!(
            open_adapter(
                GCL_UMD_API_D3D12,
                PCI_VENDOR_AMD,
                0x744C, // Radeon RX 7900 XTX (RDNA3)
                24,
                &mut h_amd,
                &mut caps_amd,
            ),
            GCL_UMD_OK
        );
        assert_eq!(caps_amd.vendor_id, PCI_VENDOR_AMD);
        assert_eq!(caps_amd.arch_family, ARCH_AMD_RDNA3);

        let mut h_mi300 = 0u64;
        let mut caps_mi300 = GclUmdAdapterCaps::zeroed();
        assert_eq!(
            open_adapter(
                GCL_UMD_API_D3D12,
                PCI_VENDOR_AMD,
                0x74A1, // Instinct MI300X (CDNA3)
                192,
                &mut h_mi300,
                &mut caps_mi300,
            ),
            GCL_UMD_OK
        );
        assert_eq!(caps_mi300.arch_family, ARCH_AMD_CDNA3);
        assert_eq!(caps_mi300.vram_bytes, 192u64 << 30);

        assert_eq!(close_adapter(h_intel), GCL_UMD_OK);
        assert_eq!(close_adapter(h_pvc), GCL_UMD_OK);
        assert_eq!(close_adapter(h_amd), GCL_UMD_OK);
        assert_eq!(close_adapter(h_mi300), GCL_UMD_OK);
    }

    #[test]
    fn test_adapter_rejects_invalid_vendor_api_and_vram_bounds() {
        let mut h = 0u64;
        let mut caps = GclUmdAdapterCaps::zeroed();
        // Unsupported vendor
        assert_eq!(
            open_adapter(GCL_UMD_API_D3D12, 0x1234, 0x0001, 16, &mut h, &mut caps),
            GCL_UMD_ERR_UNSUPPORTED
        );
        // Unsupported API version
        assert_eq!(
            open_adapter(99, PCI_VENDOR_NVIDIA, 0x2684, 24, &mut h, &mut caps),
            GCL_UMD_ERR_UNSUPPORTED
        );
        // NVIDIA VRAM below 4 GiB or above 480 GiB
        assert_eq!(
            open_adapter(GCL_UMD_API_D3D12, PCI_VENDOR_NVIDIA, 0x2684, 2, &mut h, &mut caps),
            GCL_UMD_ERR_INVALID_ARG
        );
        assert_eq!(
            open_adapter(GCL_UMD_API_D3D12, PCI_VENDOR_NVIDIA, 0x2684, 512, &mut h, &mut caps),
            GCL_UMD_ERR_INVALID_ARG
        );
    }

    #[test]
    fn test_resource_planner_rgba8_bgra8_rgb10a2_rgba16f_pitch_and_tile_alignment() {
        // 1920x1080 RGBA8: raw row = 7680 (already multiple of 256)
        let desc = GclUmdResourceDesc {
            kind: RES_TEXTURE2D,
            format: FMT_RGBA8_UNORM,
            width: 1920,
            height: 1080,
            depth_or_array: 1,
            mip_levels: 1,
            sample_count: 1,
            heap_type: 0,
        };
        let layout = plan_resource(&desc).expect("RGBA8 1080p");
        assert_eq!(layout.row_pitch_bytes, 7680);
        assert_eq!(layout.row_pitch_bytes % ROW_PITCH_ALIGN, 0);
        assert_eq!(layout.mip0_bytes, 7680 * 1080);
        assert_eq!(layout.aligned_size_bytes % TILE_ALIGN_BYTES, 0);
        assert!(layout.aligned_size_bytes >= layout.mip0_bytes);

        // 1000x500 BGRA8: raw row = 4000 -> aligned up to 4096
        let desc_odd = GclUmdResourceDesc {
            format: FMT_BGRA8_UNORM,
            width: 1000,
            height: 500,
            ..desc
        };
        let l_odd = plan_resource(&desc_odd).expect("BGRA8 1000x500");
        assert_eq!(l_odd.row_pitch_bytes, 4096);

        // 3840x2160 RGBA16F (8 bpp): row = 30720
        let desc_fp16 = GclUmdResourceDesc {
            format: FMT_RGBA16F,
            width: 3840,
            height: 2160,
            ..desc
        };
        let l_fp16 = plan_resource(&desc_fp16).expect("RGBA16F 4K");
        assert_eq!(l_fp16.bytes_per_pixel, 8);
        assert_eq!(l_fp16.row_pitch_bytes, 30720);
        assert_eq!(l_fp16.mip0_bytes, 30720 * 2160);

        // RGB10A2 (4 bpp)
        let desc_hdr10 = GclUmdResourceDesc {
            format: FMT_RGB10A2_UNORM,
            width: 2560,
            height: 1440,
            ..desc
        };
        let l_hdr10 = plan_resource(&desc_hdr10).expect("RGB10A2 1440p");
        assert_eq!(l_hdr10.bytes_per_pixel, 4);
        assert_eq!(l_hdr10.row_pitch_bytes, 10240);
    }

    #[test]
    fn test_resource_planner_depth_formats_and_msaa() {
        let desc_d24s8 = GclUmdResourceDesc {
            kind: RES_TEXTURE2D,
            format: FMT_D24S8,
            width: 1920,
            height: 1080,
            depth_or_array: 1,
            mip_levels: 1,
            sample_count: 4,
            heap_type: 0,
        };
        let l_d24 = plan_resource(&desc_d24s8).expect("D24S8 4x MSAA");
        assert_eq!(l_d24.plane_count, 2);
        assert_eq!(l_d24.bytes_per_pixel, 4);
        assert_eq!(l_d24.mip0_bytes, 7680 * 1080 * 4);

        let desc_d32f = GclUmdResourceDesc {
            format: FMT_D32F,
            sample_count: 1,
            ..desc_d24s8
        };
        let l_d32 = plan_resource(&desc_d32f).expect("D32F");
        assert_eq!(l_d32.plane_count, 1);
        assert_eq!(l_d32.mip0_bytes, 7680 * 1080);
    }

    #[test]
    fn test_resource_planner_planar_yuv_nv12_p010_p016() {
        // NV12 1920x1080: Y pitch = align256(1920) = 2048; Y = 2048*1080, UV = 2048*540
        let desc_nv12 = GclUmdResourceDesc {
            kind: RES_TEXTURE2D,
            format: FMT_NV12,
            width: 1920,
            height: 1080,
            depth_or_array: 1,
            mip_levels: 1,
            sample_count: 1,
            heap_type: 0,
        };
        let l_nv12 = plan_resource(&desc_nv12).expect("NV12 1080p");
        assert_eq!(l_nv12.plane_count, 2);
        assert_eq!(l_nv12.row_pitch_bytes, 2048);
        assert_eq!(l_nv12.uv_plane_offset_bytes, 2048 * 1080);
        assert_eq!(l_nv12.mip0_bytes, 2048 * 1620);
        assert_eq!(l_nv12.aligned_size_bytes % TILE_ALIGN_BYTES, 0);

        // P010 & P016 3840x2160: Y bpp=2, raw row = 7680 (256-aligned)
        for fmt in [FMT_P010, FMT_P016] {
            let desc = GclUmdResourceDesc {
                format: fmt,
                width: 3840,
                height: 2160,
                ..desc_nv12
            };
            let l = plan_resource(&desc).expect("P010/P016 4K");
            assert_eq!(l.plane_count, 2);
            assert_eq!(l.bytes_per_pixel, 2);
            assert_eq!(l.row_pitch_bytes, 7680);
            assert_eq!(l.uv_plane_offset_bytes, 7680 * 2160);
            assert_eq!(l.mip0_bytes, 7680 * 3240);
        }

        // Odd dimensions rejected for 4:2:0 planar
        let bad_nv12 = GclUmdResourceDesc {
            width: 1921,
            ..desc_nv12
        };
        assert_eq!(plan_resource(&bad_nv12), Err(GCL_UMD_ERR_INVALID_ARG));
    }

    #[test]
    fn test_resource_planner_full_mip_chain_and_3d_and_buffer() {
        // 1024x1024 RGBA8 with mip_levels=0 => 11 mip levels (1024..1)
        let desc = GclUmdResourceDesc {
            kind: RES_TEXTURE2D,
            format: FMT_RGBA8_UNORM,
            width: 1024,
            height: 1024,
            depth_or_array: 1,
            mip_levels: 0,
            sample_count: 1,
            heap_type: 0,
        };
        let l = plan_resource(&desc).expect("1024x1024 full mip chain");
        assert_eq!(l.resolved_mip_levels, 11);
        assert!(l.total_unaligned_bytes > l.mip0_bytes);
        assert_eq!(l.aligned_size_bytes % TILE_ALIGN_BYTES, 0);

        // 3D volume 128x128x64 RGBA8
        let desc_3d = GclUmdResourceDesc {
            kind: RES_TEXTURE3D,
            format: FMT_RGBA8_UNORM,
            width: 128,
            height: 128,
            depth_or_array: 64,
            mip_levels: 1,
            sample_count: 1,
            heap_type: 0,
        };
        let l_3d = plan_resource(&desc_3d).expect("3D texture");
        assert_eq!(l_3d.row_pitch_bytes, 512);
        assert_eq!(l_3d.mip0_bytes, 512 * 128 * 64);

        // Raw buffer 1 MiB + 17 bytes -> aligned to 64 KiB
        let desc_buf = GclUmdResourceDesc {
            kind: RES_BUFFER,
            format: FMT_RGBA8_UNORM,
            width: (1024 * 1024) + 17,
            height: 1,
            depth_or_array: 1,
            mip_levels: 1,
            sample_count: 1,
            heap_type: 1,
        };
        let l_buf = plan_resource(&desc_buf).expect("Buffer");
        assert_eq!(l_buf.aligned_size_bytes, 1024 * 1024 + TILE_ALIGN_BYTES);
    }

    #[test]
    fn test_swapchain_double_triple_vsync_tearing_and_hdr() {
        // Double-buffered 1080p60 VSync sRGB
        let d_vsync = GclUmdSwapchainDesc {
            width: 1920,
            height: 1080,
            refresh_hz: 60,
            format: FMT_BGRA8_UNORM,
            buffer_count: 2,
            sync_interval: 1,
            color_space: COLORSPACE_SRGB_8BIT,
            flags: PRESENT_FLAG_VSYNC | PRESENT_FLAG_FLIP_DISCARD,
        };
        let p_vsync = plan_swapchain(&d_vsync).expect("1080p60 double vsync");
        assert_eq!(p_vsync.buffer_count, 2);
        assert_eq!(p_vsync.tearing_enabled, 0);
        assert_eq!(p_vsync.hdr_enabled, 0);
        assert_eq!(p_vsync.frame_budget_us, 16_666);
        assert_eq!(p_vsync.total_vram_bytes, p_vsync.single_buffer_bytes * 2);

        // Triple-buffered 4K120 HDR10 with tearing enabled (sync_interval = 0)
        let d_hdr10 = GclUmdSwapchainDesc {
            width: 3840,
            height: 2160,
            refresh_hz: 120,
            format: FMT_RGB10A2_UNORM,
            buffer_count: 3,
            sync_interval: 0,
            color_space: COLORSPACE_HDR10_ST2084,
            flags: PRESENT_FLAG_ALLOW_TEARING | PRESENT_FLAG_HDR | PRESENT_FLAG_FLIP_DISCARD,
        };
        let p_hdr10 = plan_swapchain(&d_hdr10).expect("4K120 triple HDR10 tearing");
        assert_eq!(p_hdr10.tearing_enabled, 1);
        assert_eq!(p_hdr10.hdr_enabled, 1);
        assert_eq!(p_hdr10.total_vram_bytes, p_hdr10.single_buffer_bytes * 3);
        assert_ne!(p_hdr10.effective_flags & (PRESENT_FLAG_ALLOW_TEARING | PRESENT_FLAG_HDR), 0);

        // Triple-buffered 1440p144 scRGB FP16 HDR
        let d_fp16 = GclUmdSwapchainDesc {
            width: 2560,
            height: 1440,
            refresh_hz: 144,
            format: FMT_RGBA16F,
            buffer_count: 3,
            sync_interval: 1,
            color_space: COLORSPACE_HDR_SCRGB_FP16,
            flags: PRESENT_FLAG_VSYNC | PRESENT_FLAG_HDR,
        };
        let p_fp16 = plan_swapchain(&d_fp16).expect("1440p144 FP16");
        assert_eq!(p_fp16.hdr_enabled, 1);
        assert_eq!(p_fp16.tearing_enabled, 0);
    }

    #[test]
    fn test_swapchain_validation_guards() {
        // Tearing with sync_interval > 0 must be rejected per DXGI spec
        let bad_tear = GclUmdSwapchainDesc {
            width: 1920,
            height: 1080,
            refresh_hz: 60,
            format: FMT_RGBA8_UNORM,
            buffer_count: 2,
            sync_interval: 1,
            color_space: COLORSPACE_SRGB_8BIT,
            flags: PRESENT_FLAG_ALLOW_TEARING,
        };
        assert_eq!(plan_swapchain(&bad_tear), Err(GCL_UMD_ERR_INVALID_ARG));

        // Mismatched HDR10 color space with RGBA8
        let bad_hdr = GclUmdSwapchainDesc {
            sync_interval: 0,
            color_space: COLORSPACE_HDR10_ST2084,
            flags: PRESENT_FLAG_HDR,
            ..bad_tear
        };
        assert_eq!(plan_swapchain(&bad_hdr), Err(GCL_UMD_ERR_INVALID_ARG));

        // Buffer count 1 (not double/triple) rejected
        let bad_buf = GclUmdSwapchainDesc {
            buffer_count: 1,
            sync_interval: 1,
            color_space: COLORSPACE_SRGB_8BIT,
            flags: PRESENT_FLAG_VSYNC,
            ..bad_tear
        };
        assert_eq!(plan_swapchain(&bad_buf), Err(GCL_UMD_ERR_INVALID_ARG));
    }

    #[test]
    fn test_escape_min_sizes_match_kernel_wddm_vidpn() {
        assert_eq!(escape_packet_min_sizes(GCL_ESC_QUERY_INFO), Some((16, 64)));
        assert_eq!(escape_packet_min_sizes(GCL_ESC_QUERY_NODE), Some((16, 72)));
        assert_eq!(escape_packet_min_sizes(GCL_ESC_COMPUTE_SUBMIT), Some((48, 48)));
        assert_eq!(escape_packet_min_sizes(GCL_ESC_SYNC_FENCE), Some((40, 40)));
        assert_eq!(escape_packet_min_sizes(GCL_ESC_QUERY_VIDPN), Some((16, 64)));
        assert_eq!(escape_packet_min_sizes(99), None);
    }

    #[test]
    fn test_escape_encode_decode_compute_submit_and_sync_fence() {
        let submit = GclUmdComputeSubmitPayload {
            node_index: 1,
            flags: 0x05,
            cmd_gpu_va: 0x0000_0001_8000_0000,
            cmd_bytes: 4096,
            fence_value: 42,
        };
        let mut buf = [0u8; 64];
        let mut written = 0u32;
        assert_eq!(
            encode_compute_submit(1, &submit, &mut buf, &mut written),
            GCL_UMD_OK
        );
        assert_eq!(written, 48);
        assert_eq!(&buf[0..4], b"GCL6");

        let mut hdr = GclUmdEscapeHeader::zeroed();
        assert_eq!(decode_escape_header(&buf[..written as usize], &mut hdr), GCL_UMD_OK);
        assert_eq!(hdr.magic, GCL_ESCAPE_MAGIC);
        assert_eq!(hdr.opcode, GCL_ESC_COMPUTE_SUBMIT);
        assert_eq!(hdr.arg0, 1);
        assert_eq!(hdr.status, 0);

        let decoded = decode_compute_submit(&buf[..written as usize]).expect("decode submit");
        assert_eq!(decoded, submit);

        let fence = GclUmdSyncFencePayload {
            node_index: 2,
            wait_flags: 1,
            fence_value: 999,
            timeout_ns: 5_000_000_000,
        };
        let mut fbuf = [0u8; 64];
        let mut fwritten = 0u32;
        assert_eq!(
            encode_sync_fence(2, &fence, &mut fbuf, &mut fwritten),
            GCL_UMD_OK
        );
        assert_eq!(fwritten, 40);
        let fdec = decode_sync_fence(&fbuf[..fwritten as usize]).expect("decode fence");
        assert_eq!(fdec, fence);
    }

    #[test]
    fn test_escape_generic_query_packets_and_error_guards() {
        let mut buf = [0u8; 72];
        let mut written = 0u32;
        assert_eq!(
            encode_escape_packet(GCL_ESC_QUERY_INFO, 0, &[], &mut buf, &mut written),
            GCL_UMD_OK
        );
        assert_eq!(written, 64);

        assert_eq!(
            encode_escape_packet(GCL_ESC_QUERY_NODE, 3, &[], &mut buf, &mut written),
            GCL_UMD_OK
        );
        assert_eq!(written, 72);

        assert_eq!(
            encode_escape_packet(GCL_ESC_QUERY_VIDPN, 0, &[], &mut buf, &mut written),
            GCL_UMD_OK
        );
        assert_eq!(written, 64);

        // Too small output buffer
        let mut tiny = [0u8; 12];
        assert_eq!(
            encode_escape_packet(GCL_ESC_QUERY_INFO, 0, &[], &mut tiny, &mut written),
            GCL_UMD_ERR_BUFFER_TOO_SMALL
        );

        // Bad magic decode
        let mut bad = [0u8; GCL_ESCAPE_HEADER_BYTES as usize];
        bad[0..4].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        let mut hdr = GclUmdEscapeHeader::zeroed();
        assert_eq!(decode_escape_header(&bad, &mut hdr), GCL_UMD_ERR_BAD_MAGIC);

        // FFI null pointer guard smoke test
        unsafe {
            assert_eq!(
                crate::ffi::gcl_umd_rs_plan_resource(core::ptr::null(), core::ptr::null_mut()),
                GCL_UMD_ERR_NULL
            );
        }
    }

    #[test]
    fn test_caps_flags_include_hdr10_and_tearing() {
        let mut h = 0u64;
        let mut caps = GclUmdAdapterCaps::zeroed();
        assert_eq!(
            open_adapter(GCL_UMD_API_D3D12, PCI_VENDOR_NVIDIA, 0x2684, 24, &mut h, &mut caps),
            GCL_UMD_OK
        );
        assert_ne!(caps.flags & CAP_HDR10, 0);
        assert_ne!(caps.flags & CAP_TEARING, 0);
        assert_eq!(close_adapter(h), GCL_UMD_OK);
    }
}
