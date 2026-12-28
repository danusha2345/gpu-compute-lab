#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod dispatch;
pub mod ffi;
pub mod format;
pub mod gpu_info;
pub mod types;

#[cfg(not(any(test, feature = "std")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use core::ffi::c_void;

    use crate::dispatch::{
        ALL_INTERFACE_IDS, ENDPOINT_COUNT, ID_GPU_GET_ADAPTER_ID_FROM_PHYSICAL_GPU,
        ID_GPU_GET_BUS_SLOT_ID, ID_GPU_GET_BUS_SLOT_ID_LEGACY, ID_GPU_GET_BUS_TYPE,
        ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX, ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX_LEGACY,
        ID_GPU_GET_GPU_CORE_COUNT, ID_GPU_GET_GPU_CORE_COUNT_LEGACY, ID_GPU_GET_GPU_TYPE,
        ID_GPU_GET_MEMORY_INFO, ID_GPU_GET_MEMORY_INFO_EX,
        ID_GPU_GET_MEMORY_INFO_LEGACY, ID_GPU_GET_PHYSICAL_FRAME_BUFFER_SIZE,
        ID_GPU_GET_VBIOS_VERSION_STRING, ID_GPU_GET_VBIOS_VERSION_STRING_LEGACY,
        ID_GPU_GET_VIRTUAL_FRAME_BUFFER_SIZE, NvApiEndpoint, dispatch_from_table,
        lookup_interface_id,
    };
    use crate::format::{
        bytes_to_kb_u32, error_message, fill_dynamic_pstates_info_ex, fill_memory_info_ex,
        fill_memory_info_raw, fill_thermal_settings_raw, write_short_string,
    };
    use crate::gpu_info::{
        compute_core_count, cores_per_sm, decode_display_handle, decode_logical_handle,
        decode_physical_handle, default_vbios_for_arch, encode_display_handle,
        encode_logical_handle, encode_physical_handle, pack_pci_identifiers, parse_pci_bus_id,
    };
    use crate::types::{
        NVAPI_END_ENUMERATION, NVAPI_INCOMPATIBLE_STRUCT_VERSION, NVAPI_INVALID_ARGUMENT,
        NVAPI_INVALID_HANDLE, NVAPI_OK, NVAPI_SHORT_STRING_MAX,
        NVAPI_THERMAL_CONTROLLER_GPU_INTERNAL, NVAPI_THERMAL_TARGET_ALL, NVAPI_THERMAL_TARGET_GPU,
        NV_DISPLAY_DRIVER_MEMORY_INFO_VER_1, NV_DISPLAY_DRIVER_MEMORY_INFO_VER_2,
        NV_DISPLAY_DRIVER_MEMORY_INFO_VER_3, NV_DISPLAY_DRIVER_MEMORY_INFO_VER_4,
        NV_GPU_DYNAMIC_PSTATES_INFO_EX_VER,
        NV_GPU_MEMORY_INFO_EX_VER_1, NV_GPU_THERMAL_SETTINGS_VER_1, NV_GPU_THERMAL_SETTINGS_VER_2,
        NvDisplayDriverMemoryInfoV1, NvDisplayDriverMemoryInfoV2, NvDisplayDriverMemoryInfoV3,
        NvDisplayDriverMemoryInfoV4,
        NvGpuDynamicPstatesInfoEx, NvGpuMemoryInfoExV1, NvGpuThermalSettingsV1,
        NvGpuThermalSettingsV2,
    };

    #[test]
    fn test_all_21_interface_ids_lookup_and_unique() {
        assert_eq!(ALL_INTERFACE_IDS.len(), ENDPOINT_COUNT);
        for (i, &(id, ep, _name)) in ALL_INTERFACE_IDS.iter().enumerate() {
            assert_eq!(lookup_interface_id(id), Some(ep));
            assert_eq!(ep as usize, i);
            for &(other_id, _, _) in &ALL_INTERFACE_IDS[i + 1..] {
                assert_ne!(id, other_id, "duplicate NVAPI interface ID");
            }
        }
        assert_eq!(lookup_interface_id(ID_GPU_GET_MEMORY_INFO), Some(NvApiEndpoint::GpuGetMemoryInfo));
        assert_eq!(lookup_interface_id(ID_GPU_GET_MEMORY_INFO_LEGACY), Some(NvApiEndpoint::GpuGetMemoryInfo));
        assert_eq!(lookup_interface_id(ID_GPU_GET_MEMORY_INFO_EX), Some(NvApiEndpoint::GpuGetMemoryInfoEx));
        assert_eq!(
            lookup_interface_id(ID_GPU_GET_PHYSICAL_FRAME_BUFFER_SIZE),
            Some(NvApiEndpoint::GpuGetPhysicalFrameBufferSize)
        );
        assert_eq!(
            lookup_interface_id(ID_GPU_GET_VIRTUAL_FRAME_BUFFER_SIZE),
            Some(NvApiEndpoint::GpuGetVirtualFrameBufferSize)
        );
        assert_eq!(
            lookup_interface_id(ID_GPU_GET_ADAPTER_ID_FROM_PHYSICAL_GPU),
            Some(NvApiEndpoint::GpuGetAdapterIdFromPhysicalGpu)
        );
        // Official NVAPI hashes + legacy aliases
        assert_eq!(ID_GPU_GET_BUS_SLOT_ID, 0x2A0A_350F);
        assert_eq!(lookup_interface_id(0x2A0A_1BBA), Some(NvApiEndpoint::GpuGetBusSlotId));
        assert_eq!(lookup_interface_id(ID_GPU_GET_BUS_SLOT_ID_LEGACY), Some(NvApiEndpoint::GpuGetBusSlotId));
        assert_eq!(ID_GPU_GET_BUS_TYPE, 0x1BB1_8724);
        assert_eq!(lookup_interface_id(0x1BB1_8724), Some(NvApiEndpoint::GpuGetBusType));
        assert_eq!(ID_GPU_GET_GPU_TYPE, 0xC33B_AEB1);
        assert_eq!(lookup_interface_id(0xC33B_AEB1), Some(NvApiEndpoint::GpuGetGpuType));
        assert_eq!(ID_GPU_GET_GPU_CORE_COUNT, 0xC702_6A87);
        assert_eq!(lookup_interface_id(ID_GPU_GET_GPU_CORE_COUNT_LEGACY), Some(NvApiEndpoint::GpuGetGpuCoreCount));
        assert_eq!(ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX, 0x60DE_D2ED);
        assert_eq!(
            lookup_interface_id(ID_GPU_GET_DYNAMIC_PSTATES_INFO_EX_LEGACY),
            Some(NvApiEndpoint::GpuGetDynamicPstatesInfoEx)
        );
        assert_eq!(ID_GPU_GET_VBIOS_VERSION_STRING, 0xA561_FD7D);
        assert_eq!(
            lookup_interface_id(ID_GPU_GET_VBIOS_VERSION_STRING_LEGACY),
            Some(NvApiEndpoint::GpuGetVbiosVersionString)
        );
        assert_eq!(lookup_interface_id(0x0000_0000), None);
        assert_eq!(lookup_interface_id(0xDEAD_BEEF), None);
    }

    #[test]
    fn test_four_vram_query_ids_and_rtx3090_24gib() {
        assert_eq!(ID_GPU_GET_MEMORY_INFO, 0x07F9_B368);
        assert_eq!(ID_GPU_GET_MEMORY_INFO_EX, 0xC059_9498);
        assert_eq!(ID_GPU_GET_PHYSICAL_FRAME_BUFFER_SIZE, 0x46FB_EB03);
        assert_eq!(ID_GPU_GET_VIRTUAL_FRAME_BUFFER_SIZE, 0x5A04_B644);

        let vram_bytes = 24576u64 * 1024 * 1024;
        let expected_kb = 24576u32 * 1024;
        assert_eq!(bytes_to_kb_u32(vram_bytes), expected_kb);

        let mut v4 = NvDisplayDriverMemoryInfoV4 {
            version: NV_DISPLAY_DRIVER_MEMORY_INFO_VER_4,
            ..Default::default()
        };
        assert_eq!(core::mem::size_of::<NvDisplayDriverMemoryInfoV4>(), 40);
        assert_eq!(NV_DISPLAY_DRIVER_MEMORY_INFO_VER_4, 0x0004_0028);
        assert_eq!(
            unsafe { fill_memory_info_raw(&mut v4 as *mut _ as *mut u8, vram_bytes, vram_bytes) },
            NVAPI_OK
        );
        assert_eq!(v4.dedicated_video_memory, expected_kb);
        assert_eq!(v4.available_dedicated_video_memory, expected_kb);
        assert_eq!(v4.cur_available_dedicated_video_memory, expected_kb);

        let mut ex = NvGpuMemoryInfoExV1 {
            version: NV_GPU_MEMORY_INFO_EX_VER_1,
            ..Default::default()
        };
        assert_eq!(fill_memory_info_ex(&mut ex, vram_bytes, vram_bytes), NVAPI_OK);
        assert_eq!(ex.dedicated_video_memory, vram_bytes);
        assert_eq!(ex.cur_available_dedicated_video_memory, vram_bytes);
    }

    #[test]
    fn test_dispatch_from_table_resolves_exact_pointers() {
        let mut table: [*const c_void; ENDPOINT_COUNT] = [core::ptr::null(); ENDPOINT_COUNT];
        for (i, slot) in table.iter_mut().enumerate() {
            *slot = (0x1000 + i * 0x10) as *const c_void;
        }
        for (i, &(id, _, _)) in ALL_INTERFACE_IDS.iter().enumerate() {
            let ptr = dispatch_from_table(id, &table);
            assert_eq!(ptr, (0x1000 + i * 0x10) as *const c_void);
        }
        assert!(dispatch_from_table(0xBAD0_C0DE, &table).is_null());
        assert!(dispatch_from_table(ALL_INTERFACE_IDS[0].0, &[]).is_null());
    }

    #[test]
    fn test_memory_info_v1_v2_v3_sizes_and_packing() {
        assert_eq!(core::mem::size_of::<NvDisplayDriverMemoryInfoV1>(), 20);
        assert_eq!(core::mem::size_of::<NvDisplayDriverMemoryInfoV2>(), 24);
        assert_eq!(core::mem::size_of::<NvDisplayDriverMemoryInfoV3>(), 32);
        assert_eq!(NV_DISPLAY_DRIVER_MEMORY_INFO_VER_1, 0x0001_0014);
        assert_eq!(NV_DISPLAY_DRIVER_MEMORY_INFO_VER_2, 0x0002_0018);
        assert_eq!(NV_DISPLAY_DRIVER_MEMORY_INFO_VER_3, 0x0003_0020);

        let total = 24u64 * 1024 * 1024 * 1024;
        let free = 20u64 * 1024 * 1024 * 1024;

        let mut v1 = NvDisplayDriverMemoryInfoV1 {
            version: NV_DISPLAY_DRIVER_MEMORY_INFO_VER_1,
            ..Default::default()
        };
        assert_eq!(
            unsafe { fill_memory_info_raw(&mut v1 as *mut _ as *mut u8, total, free) },
            NVAPI_OK
        );
        assert_eq!(v1.dedicated_video_memory, 24 * 1024 * 1024);

        let mut v2 = NvDisplayDriverMemoryInfoV2 {
            version: NV_DISPLAY_DRIVER_MEMORY_INFO_VER_2,
            ..Default::default()
        };
        assert_eq!(
            unsafe { fill_memory_info_raw(&mut v2 as *mut _ as *mut u8, total, free) },
            NVAPI_OK
        );
        assert_eq!(v2.cur_available_dedicated_video_memory, 20 * 1024 * 1024);

        let mut v3 = NvDisplayDriverMemoryInfoV3 {
            version: NV_DISPLAY_DRIVER_MEMORY_INFO_VER_3,
            ..Default::default()
        };
        assert_eq!(
            unsafe { fill_memory_info_raw(&mut v3 as *mut _ as *mut u8, total, free) },
            NVAPI_OK
        );
        assert_eq!(v3.cur_available_dedicated_video_memory, 20 * 1024 * 1024);
        assert_eq!(v3.dedicated_video_memory_eviction_count, 0);
    }

    #[test]
    fn test_memory_info_rejects_bad_version_and_null() {
        assert_eq!(unsafe { fill_memory_info_raw(core::ptr::null_mut(), 1024, 512) }, NVAPI_INVALID_ARGUMENT);
        let mut v3 = NvDisplayDriverMemoryInfoV3 {
            version: 0x0004_0020,
            ..Default::default()
        };
        assert_eq!(
            unsafe { fill_memory_info_raw(&mut v3 as *mut _ as *mut u8, 1024, 512) },
            NVAPI_INCOMPATIBLE_STRUCT_VERSION
        );
    }

    #[test]
    fn test_memory_info_ex_64bit_and_version_check() {
        assert_eq!(core::mem::size_of::<NvGpuMemoryInfoExV1>(), 80);
        assert_eq!(NV_GPU_MEMORY_INFO_EX_VER_1, 0x0001_0050);

        let total = 32u64 * 1024 * 1024 * 1024; // 32 GiB > 4 GiB
        let free = 28u64 * 1024 * 1024 * 1024;
        let mut ex = NvGpuMemoryInfoExV1 {
            version: NV_GPU_MEMORY_INFO_EX_VER_1,
            ..Default::default()
        };
        assert_eq!(fill_memory_info_ex(&mut ex, total, free), NVAPI_OK);
        assert_eq!(ex.dedicated_video_memory, total);
        assert_eq!(ex.cur_available_dedicated_video_memory, free);

        ex.version = NV_GPU_MEMORY_INFO_EX_VER_1 ^ 0x0001_0000;
        assert_eq!(fill_memory_info_ex(&mut ex, total, free), NVAPI_INCOMPATIBLE_STRUCT_VERSION);
    }

    #[test]
    fn test_thermal_settings_v1_v2_and_sensor_validation() {
        assert_eq!(core::mem::size_of::<NvGpuThermalSettingsV1>(), 68);
        assert_eq!(core::mem::size_of::<NvGpuThermalSettingsV2>(), 68);
        assert_eq!(NV_GPU_THERMAL_SETTINGS_VER_1, 0x0001_0044);
        assert_eq!(NV_GPU_THERMAL_SETTINGS_VER_2, 0x0002_0044);

        let mut v1 = NvGpuThermalSettingsV1 {
            version: NV_GPU_THERMAL_SETTINGS_VER_1,
            ..Default::default()
        };
        assert_eq!(
            unsafe { fill_thermal_settings_raw(&mut v1 as *mut _ as *mut u8, NVAPI_THERMAL_TARGET_ALL as u32, 54) },
            NVAPI_OK
        );
        assert_eq!(v1.count, 1);
        assert_eq!(v1.sensor[0].controller, NVAPI_THERMAL_CONTROLLER_GPU_INTERNAL);
        assert_eq!(v1.sensor[0].target, NVAPI_THERMAL_TARGET_GPU);
        assert_eq!(v1.sensor[0].current_temp, 54);

        // V1 clamps negative temps to 0, V2 preserves signed negative temps
        assert_eq!(
            unsafe { fill_thermal_settings_raw(&mut v1 as *mut _ as *mut u8, 0, -5) },
            NVAPI_OK
        );
        assert_eq!(v1.sensor[0].current_temp, 0);

        let mut v2 = NvGpuThermalSettingsV2 {
            version: NV_GPU_THERMAL_SETTINGS_VER_2,
            ..Default::default()
        };
        assert_eq!(
            unsafe { fill_thermal_settings_raw(&mut v2 as *mut _ as *mut u8, NVAPI_THERMAL_TARGET_GPU as u32, -5) },
            NVAPI_OK
        );
        assert_eq!(v2.sensor[0].current_temp, -5);

        // Invalid sensor index
        assert_eq!(
            unsafe { fill_thermal_settings_raw(&mut v2 as *mut _ as *mut u8, 99, 50) },
            NVAPI_INVALID_ARGUMENT
        );

        // Bad version
        v2.version = 0x0003_0044;
        assert_eq!(
            unsafe { fill_thermal_settings_raw(&mut v2 as *mut _ as *mut u8, 0, 50) },
            NVAPI_INCOMPATIBLE_STRUCT_VERSION
        );
    }

    #[test]
    fn test_dynamic_pstates_info_ex_and_clamping() {
        assert_eq!(core::mem::size_of::<NvGpuDynamicPstatesInfoEx>(), 72);
        assert_eq!(NV_GPU_DYNAMIC_PSTATES_INFO_EX_VER, 0x0001_0048);

        let mut ps = NvGpuDynamicPstatesInfoEx {
            version: NV_GPU_DYNAMIC_PSTATES_INFO_EX_VER,
            ..Default::default()
        };
        assert_eq!(fill_dynamic_pstates_info_ex(&mut ps, 77, 150, 12, 3), NVAPI_OK);
        assert_eq!(ps.flags, 1);
        assert_eq!(ps.utilization[0].b_is_present, 1);
        assert_eq!(ps.utilization[0].percentage, 77);
        assert_eq!(ps.utilization[1].percentage, 100); // clamped
        assert_eq!(ps.utilization[2].percentage, 12);
        assert_eq!(ps.utilization[3].percentage, 3);
        assert_eq!(ps.utilization[4].b_is_present, 0);

        ps.version = 0x0002_0048;
        assert_eq!(
            fill_dynamic_pstates_info_ex(&mut ps, 10, 10, 0, 0),
            NVAPI_INCOMPATIBLE_STRUCT_VERSION
        );
    }

    #[test]
    fn test_universal_turing_to_blackwell_core_counts() {
        // Turing RTX 2080 Ti (sm_75, 68 SMs * 64 = 4352)
        assert_eq!(cores_per_sm(7, 5), 64);
        assert_eq!(compute_core_count(7, 5, 68), 4352);
        // Ampere A100 (sm_80, 108 SMs * 64 = 6912)
        assert_eq!(compute_core_count(8, 0, 108), 6912);
        // Ampere RTX 3080 (sm_86, 68 SMs * 128 = 8704)
        assert_eq!(compute_core_count(8, 6, 68), 8704);
        // Ada RTX 4090 (sm_89, 128 SMs * 128 = 16384)
        assert_eq!(compute_core_count(8, 9, 128), 16384);
        // Hopper H100 (sm_90, 132 SMs * 128 = 16896)
        assert_eq!(compute_core_count(9, 0, 132), 16896);
        // Blackwell B200 / RTX 5090 (sm_100 / sm_120, 170 SMs * 128 = 21760)
        assert_eq!(compute_core_count(10, 0, 148), 18944);
        assert_eq!(compute_core_count(12, 0, 170), 21760);
    }

    #[test]
    fn test_universal_vbios_defaults() {
        assert_eq!(default_vbios_for_arch(7, 5), b"90.02.00.00.00");
        assert_eq!(default_vbios_for_arch(8, 6), b"94.02.00.00.00");
        assert_eq!(default_vbios_for_arch(8, 9), b"95.02.00.00.00");
        assert_eq!(default_vbios_for_arch(9, 0), b"96.00.00.00.00");
        assert_eq!(default_vbios_for_arch(12, 0), b"98.02.00.00.00");
    }

    #[test]
    fn test_pci_bus_id_parsing() {
        assert_eq!(parse_pci_bus_id(b"0000:01:00.0"), Some((0, 0x01, 0x00, 0)));
        assert_eq!(parse_pci_bus_id(b"00000000:81:0A.1\0"), Some((0, 0x81, 0x0A, 1)));
        assert_eq!(parse_pci_bus_id(b"0001:ff:1f.7"), Some((1, 0xFF, 0x1F, 7)));
        assert_eq!(parse_pci_bus_id(b"invalid"), None);
        assert_eq!(parse_pci_bus_id(b"0000:100:00.0"), None);
        assert_eq!(parse_pci_bus_id(b"0000:01:20.0"), None);
    }

    #[test]
    fn test_pci_identifiers_packing() {
        // Raw 16-bit device ID
        let (dev, subsys, rev, ext) = pack_pci_identifiers(0x2206, 0x1467_10DE, 0);
        assert_eq!(dev, 0x2206_10DE);
        assert_eq!(subsys, 0x1467_10DE);
        assert_eq!(rev, 0xA1);
        assert_eq!(ext, 0x2206);

        // Already-packed 32-bit device ID (as returned by gclQueryPciIds)
        let (dev2, subsys2, rev2, ext2) = pack_pci_identifiers(0x2B85_10DE, 0x1234_10DE, 0xB1);
        assert_eq!(dev2, 0x2B85_10DE);
        assert_eq!(subsys2, 0x1234_10DE);
        assert_eq!(rev2, 0xB1);
        assert_eq!(ext2, 0x2B85);
    }

    #[test]
    fn test_typed_handle_encode_decode_isolation() {
        let p0 = encode_physical_handle(0);
        let p1 = encode_physical_handle(1);
        let l0 = encode_logical_handle(0);
        let d0 = encode_display_handle(0);

        assert_ne!(p0, 0);
        assert_eq!(decode_physical_handle(p0, 2), Some(0));
        assert_eq!(decode_physical_handle(p1, 2), Some(1));
        assert_eq!(decode_physical_handle(p1, 1), None); // out of range
        assert_eq!(decode_physical_handle(l0, 2), None); // wrong tag
        assert_eq!(decode_physical_handle(d0, 2), None); // wrong tag
        assert_eq!(decode_physical_handle(0, 2), None);

        assert_eq!(decode_logical_handle(l0, 2), Some(0));
        assert_eq!(decode_display_handle(d0, 2), Some(0));
        assert_eq!(decode_display_handle(p0, 2), None);
    }

    #[test]
    fn test_short_string_truncation_and_nul_termination() {
        let mut buf = [0xAAu8; NVAPI_SHORT_STRING_MAX];
        write_short_string(&mut buf, b"NVIDIA GeForce RTX 5090");
        assert_eq!(&buf[..23], b"NVIDIA GeForce RTX 5090");
        assert_eq!(buf[23], 0);

        let long = [b'X'; 100];
        write_short_string(&mut buf, &long);
        assert!(buf[..63].iter().all(|&b| b == b'X'));
        assert_eq!(buf[63], 0);
    }

    #[test]
    fn test_error_messages_known_and_unknown() {
        assert_eq!(error_message(NVAPI_OK), b"NVAPI_OK");
        assert_eq!(error_message(NVAPI_INVALID_HANDLE), b"NVAPI_INVALID_HANDLE");
        assert_eq!(error_message(NVAPI_END_ENUMERATION), b"NVAPI_END_ENUMERATION");
        assert_eq!(
            error_message(NVAPI_INCOMPATIBLE_STRUCT_VERSION),
            b"NVAPI_INCOMPATIBLE_STRUCT_VERSION"
        );
        assert_eq!(error_message(-9999), b"NVAPI_UNKNOWN_ERROR");
    }
}
