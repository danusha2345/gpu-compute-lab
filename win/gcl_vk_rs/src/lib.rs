#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod cuda_backend;
pub mod device_db;
pub mod dispatch;
pub mod ffi;
pub mod icd_abi;
pub mod raster;
pub mod rt_pipeline;
pub mod spirv;
pub mod spirv_to_ptx;
pub mod state;
pub mod types;
pub mod wsi;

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
    use core::ptr;

    use crate::device_db::{
        AdapterProfile, GIB, QUEUE_FAMILY_COUNT, make_device_luid, make_driver_uuid, parse_pci_bdf,
        preset_amd_rdna, preset_intel_xe_d270, preset_nvidia_blackwell_480gb,
        preset_nvidia_turing_4gb,
    };
    use crate::dispatch::{
        ALL_PROCS, VK_PROC_COUNT, VkProcId, lookup_device_proc, lookup_instance_proc,
        lookup_physical_device_proc, resolve_from_table,
    };
    use crate::spirv::{SPIRV_MAGIC, SpirvError, validate_spirv_words};
    use crate::state::{DEVICE_EXTENSIONS, INSTANCE_EXTENSIONS, VkState};
    use crate::types::{
        ICD_LOADER_MAGIC, SUPPORTED_ICD_VERSION, VENDOR_ID_AMD, VENDOR_ID_INTEL, VENDOR_ID_NVIDIA,
        VK_API_VERSION_1_3_290, VK_ERROR_DEVICE_LOST, VK_ERROR_INCOMPATIBLE_DRIVER,
        VK_ERROR_INITIALIZATION_FAILED, VK_ERROR_INVALID_SHADER_NV, VK_ERROR_MEMORY_MAP_FAILED,
        VK_FENCE_CREATE_SIGNALED_BIT, VK_MEMORY_HEAP_DEVICE_LOCAL_BIT,
        VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
        VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT, VK_NOT_READY, VK_PIPELINE_BIND_POINT_COMPUTE,
        VK_QUEUE_COMPUTE_BIT, VK_QUEUE_GRAPHICS_BIT, VK_QUEUE_TRANSFER_BIT,
        VK_QUEUE_VIDEO_DECODE_BIT_KHR, VK_QUEUE_VIDEO_ENCODE_BIT_KHR,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2, VK_SUCCESS, VK_TRUE, VK_WHOLE_SIZE,
        VkBufferCopy, VkDispatchHeader, VkExtent3D, VkMemoryRequirements,
        VkPhysicalDeviceIDProperties, VkPhysicalDeviceMemoryProperties,
        VkPhysicalDevicePCIBusInfoPropertiesEXT, VkPhysicalDeviceProperties,
        VkPhysicalDeviceProperties2, VkQueueFamilyProperties,
    };

    /// Minimal valid SPIR-V 1.3 compute shader:
    /// Header (5 words) + OpCapability Shader + OpMemoryModel Logical GLSL450
    /// + OpEntryPoint GLCompute %1 "main"
    fn sample_valid_spirv_1_3() -> [u32; 15] {
        [
            SPIRV_MAGIC,
            0x0001_0300, // SPIR-V 1.3
            0x000D_0001, // generator
            4,           // bound
            0,           // schema
            (2 << 16) | 17, // OpCapability (2 words)
            1,              // Shader
            (3 << 16) | 14, // OpMemoryModel (3 words)
            0,              // Logical
            1,              // GLSL450
            (5 << 16) | 15, // OpEntryPoint (5 words)
            5,              // GLCompute
            1,              // id %1
            u32::from_le_bytes(*b"main"),
            0,
        ]
    }

    #[test]
    fn test_01_icd_v5_negotiation() {
        assert_eq!(
            VkState::negotiate_icd_version(ptr::null_mut()),
            VK_ERROR_INITIALIZATION_FAILED
        );
        let mut v0 = 0u32;
        assert_eq!(
            VkState::negotiate_icd_version(&mut v0),
            VK_ERROR_INCOMPATIBLE_DRIVER
        );
        let mut v3 = 3u32;
        assert_eq!(VkState::negotiate_icd_version(&mut v3), VK_SUCCESS);
        assert_eq!(v3, 3);
        let mut v5 = 5u32;
        assert_eq!(VkState::negotiate_icd_version(&mut v5), VK_SUCCESS);
        assert_eq!(v5, SUPPORTED_ICD_VERSION);
        let mut v7 = 7u32;
        assert_eq!(VkState::negotiate_icd_version(&mut v7), VK_SUCCESS);
        assert_eq!(v7, SUPPORTED_ICD_VERSION);
    }

    #[test]
    fn test_02_proc_dispatch_scoping_and_table() {
        assert_eq!(ALL_PROCS.len(), VK_PROC_COUNT);
        // Global works without instance
        assert_eq!(
            lookup_instance_proc(false, b"vkCreateInstance"),
            Some(VkProcId::CreateInstance)
        );
        assert_eq!(
            lookup_instance_proc(false, b"vkEnumerateInstanceVersion"),
            Some(VkProcId::EnumerateInstanceVersion)
        );
        // Non-global rejected when instance == NULL
        assert_eq!(lookup_instance_proc(false, b"vkEnumeratePhysicalDevices"), None);
        assert_eq!(lookup_instance_proc(false, b"vkQueueSubmit"), None);
        // Non-global resolved when instance != NULL
        assert_eq!(
            lookup_instance_proc(true, b"vkEnumeratePhysicalDevices"),
            Some(VkProcId::EnumeratePhysicalDevices)
        );
        assert_eq!(
            lookup_instance_proc(true, b"vkQueueSubmit"),
            Some(VkProcId::QueueSubmit)
        );
        // PhysicalDevice proc scope
        assert_eq!(
            lookup_physical_device_proc(b"vkGetPhysicalDeviceProperties2"),
            Some(VkProcId::GetPhysicalDeviceProperties2)
        );
        assert_eq!(lookup_physical_device_proc(b"vkQueueSubmit"), None);
        // Device proc scope
        assert_eq!(
            lookup_device_proc(b"vkCmdDispatch"),
            Some(VkProcId::CmdDispatch)
        );
        assert_eq!(lookup_device_proc(b"vkCreateInstance"), None);
        assert_eq!(lookup_device_proc(b"vkDoesNotExist"), None);

        let mut table = [ptr::null::<c_void>(); VK_PROC_COUNT];
        for (i, slot) in table.iter_mut().enumerate() {
            *slot = (0x1000 + i * 8) as *const c_void;
        }
        let p = resolve_from_table(lookup_device_proc(b"vkQueueSubmit"), &table);
        assert_eq!(p, (0x1000 + (VkProcId::QueueSubmit as usize) * 8) as *const c_void);
        assert!(resolve_from_table(None, &table).is_null());
    }

    #[test]
    fn test_03_multi_vendor_virtual_enumeration() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        assert!(!inst.is_null());

        // Check ICD_LOADER_MAGIC in dispatchable header
        let hdr = unsafe { *(inst as *const VkDispatchHeader) };
        assert_eq!(hdr.loader_magic, ICD_LOADER_MAGIC);

        let mut count = 0u32;
        assert_eq!(
            st.enumerate_physical_devices(inst, &mut count, ptr::null_mut()),
            VK_SUCCESS
        );
        assert_eq!(count, 3);

        let mut devs = [ptr::null_mut::<c_void>(); 3];
        assert_eq!(
            st.enumerate_physical_devices(inst, &mut count, devs.as_mut_ptr()),
            VK_SUCCESS
        );

        let mut props = VkPhysicalDeviceProperties::default();
        assert_eq!(st.get_physical_device_properties(devs[0], &mut props), VK_SUCCESS);
        assert_eq!(props.api_version, VK_API_VERSION_1_3_290);
        assert_eq!(props.vendor_id, VENDOR_ID_NVIDIA);

        assert_eq!(st.get_physical_device_properties(devs[1], &mut props), VK_SUCCESS);
        assert_eq!(props.vendor_id, VENDOR_ID_INTEL);

        assert_eq!(st.get_physical_device_properties(devs[2], &mut props), VK_SUCCESS);
        assert_eq!(props.vendor_id, VENDOR_ID_AMD);

        st.destroy_instance(inst);
    }

    #[test]
    fn test_04_turing_to_blackwell_vram_and_vendor_presets() {
        let mut st = Box::new(VkState::new());
        st.clear_adapters();
        assert_eq!(st.register_adapter(preset_nvidia_turing_4gb(0)), VK_SUCCESS);
        assert_eq!(
            st.register_adapter(preset_nvidia_blackwell_480gb(1)),
            VK_SUCCESS
        );
        assert_eq!(st.register_adapter(preset_intel_xe_d270(2)), VK_SUCCESS);
        assert_eq!(st.register_adapter(preset_amd_rdna(3)), VK_SUCCESS);

        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 4u32;
        let mut devs = [ptr::null_mut::<c_void>(); 4];
        assert_eq!(
            st.enumerate_physical_devices(inst, &mut count, devs.as_mut_ptr()),
            VK_SUCCESS
        );
        assert_eq!(count, 4);

        let expected_vram = [4 * GIB, 480 * GIB, 48 * GIB, 24 * GIB];
        for i in 0..4 {
            let mut mp = VkPhysicalDeviceMemoryProperties::default();
            assert_eq!(
                st.get_physical_device_memory_properties(devs[i], &mut mp),
                VK_SUCCESS
            );
            assert_eq!(mp.memory_heaps[0].size, expected_vram[i]);
            assert_ne!(mp.memory_heaps[0].flags & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT, 0);
        }
    }

    #[test]
    fn test_05_luid_uuid_and_pci_bus_info_pnext_chain() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 3u32;
        let mut devs = [ptr::null_mut::<c_void>(); 3];
        assert_eq!(
            st.enumerate_physical_devices(inst, &mut count, devs.as_mut_ptr()),
            VK_SUCCESS
        );

        let mut pci_info = VkPhysicalDevicePCIBusInfoPropertiesEXT {
            s_type: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT,
            p_next: ptr::null_mut(),
            pci_domain: 0xFFFF,
            pci_bus: 0xFFFF,
            pci_device: 0xFFFF,
            pci_function: 0xFFFF,
        };
        let mut id_props = VkPhysicalDeviceIDProperties {
            s_type: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES,
            p_next: (&mut pci_info as *mut VkPhysicalDevicePCIBusInfoPropertiesEXT) as *mut c_void,
            device_uuid: [0u8; 16],
            driver_uuid: [0u8; 16],
            device_luid: [0u8; 8],
            device_node_mask: 0,
            device_luid_valid: 0,
        };
        let mut props2 = VkPhysicalDeviceProperties2 {
            s_type: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
            p_next: (&mut id_props as *mut VkPhysicalDeviceIDProperties) as *mut c_void,
            properties: VkPhysicalDeviceProperties::default(),
        };

        assert_eq!(
            st.get_physical_device_properties2(devs[0], &mut props2),
            VK_SUCCESS
        );
        assert_eq!(id_props.device_luid_valid, VK_TRUE);
        assert_eq!(id_props.device_node_mask, 1);
        assert_eq!(id_props.device_luid, make_device_luid(0, 1, 0, 0, 0));
        assert_eq!(id_props.driver_uuid, make_driver_uuid());
        assert_ne!(id_props.device_uuid, [0u8; 16]);
        assert_eq!(pci_info.pci_domain, 0);
        assert_eq!(pci_info.pci_bus, 1);
        assert_eq!(pci_info.pci_device, 0);
        assert_eq!(pci_info.pci_function, 0);

        // Verify distinct LUIDs across adapters
        let luid0 = id_props.device_luid;
        assert_eq!(
            st.get_physical_device_properties2(devs[1], &mut props2),
            VK_SUCCESS
        );
        assert_ne!(id_props.device_luid, luid0);
        assert_eq!(pci_info.pci_bus, 2);
    }

    #[test]
    fn test_06_pci_bdf_parser() {
        assert_eq!(parse_pci_bdf(b"0000:01:00.0"), Some((0, 1, 0, 0)));
        assert_eq!(parse_pci_bdf(b"0001:0A:1f.3\0"), Some((1, 0x0A, 0x1F, 3)));
        assert_eq!(parse_pci_bdf(b"05:00.1"), Some((0, 5, 0, 1)));
        assert_eq!(parse_pci_bdf(b""), None);
        assert_eq!(parse_pci_bdf(b"not-a-bdf"), None);
    }

    #[test]
    fn test_07_memory_properties_device_local_and_host_coherent() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut dev0: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut dev0);

        let mut mp = VkPhysicalDeviceMemoryProperties::default();
        assert_eq!(st.get_physical_device_memory_properties(dev0, &mut mp), VK_SUCCESS);
        assert_eq!(mp.memory_heap_count, 2);
        assert_eq!(mp.memory_type_count, 4);
        assert_ne!(
            mp.memory_types[0].property_flags & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
            0
        );
        let host_flags = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
        assert_eq!(mp.memory_types[1].property_flags & host_flags, host_flags);
    }

    #[test]
    fn test_08_four_queue_families() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut dev0: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut dev0);

        let mut qcount = 0u32;
        assert_eq!(
            st.get_physical_device_queue_family_properties(dev0, &mut qcount, ptr::null_mut()),
            VK_SUCCESS
        );
        assert_eq!(qcount as usize, QUEUE_FAMILY_COUNT);

        let mut qprops = [VkQueueFamilyProperties::default(); QUEUE_FAMILY_COUNT];
        assert_eq!(
            st.get_physical_device_queue_family_properties(dev0, &mut qcount, qprops.as_mut_ptr()),
            VK_SUCCESS
        );
        assert_eq!(
            qprops[0].queue_flags,
            VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT | VK_QUEUE_TRANSFER_BIT
        );
        assert_eq!(
            qprops[1].queue_flags,
            VK_QUEUE_COMPUTE_BIT | VK_QUEUE_TRANSFER_BIT
        );
        assert_eq!(qprops[2].queue_flags, VK_QUEUE_TRANSFER_BIT);
        assert_eq!(
            qprops[3].queue_flags,
            VK_QUEUE_VIDEO_DECODE_BIT_KHR | VK_QUEUE_VIDEO_ENCODE_BIT_KHR
        );
    }

    #[test]
    fn test_09_spirv_validation() {
        let valid = sample_valid_spirv_1_3();
        let info = validate_spirv_words(&valid).expect("valid SPIR-V 1.3");
        assert_eq!(info.version_major, 1);
        assert_eq!(info.version_minor, 3);
        assert_eq!(info.bound, 4);
        assert_eq!(info.instruction_count, 3);
        assert!(info.has_entry_point);

        // Bad magic
        let mut bad_magic = valid;
        bad_magic[0] = 0xDEADBEEF;
        assert_eq!(validate_spirv_words(&bad_magic), Err(SpirvError::BadMagic(0xDEADBEEF)));

        // Unsupported version (2.0)
        let mut bad_ver = valid;
        bad_ver[1] = 0x0002_0000;
        assert_eq!(
            validate_spirv_words(&bad_ver),
            Err(SpirvError::UnsupportedVersion(0x0002_0000))
        );

        // Zero bound
        let mut zero_bound = valid;
        zero_bound[3] = 0;
        assert_eq!(validate_spirv_words(&zero_bound), Err(SpirvError::ZeroBound));

        // Non-zero schema
        let mut bad_schema = valid;
        bad_schema[4] = 1;
        assert_eq!(validate_spirv_words(&bad_schema), Err(SpirvError::NonZeroSchema(1)));

        // Truncated instruction
        let mut trunc = [SPIRV_MAGIC, 0x0001_0000, 0, 2, 0, (4 << 16) | 17];
        assert_eq!(validate_spirv_words(&trunc), Err(SpirvError::TruncatedInstruction));
        trunc[5] = 17; // word_count == 0
        assert_eq!(validate_spirv_words(&trunc), Err(SpirvError::InvalidWordCount));
    }

    #[test]
    fn test_10_device_and_queues_across_all_families() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);

        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);
        assert!(!dev.is_null());

        for (fam, idx) in [(0, 0), (1, 0), (1, 1), (2, 0), (2, 1), (3, 0)] {
            let mut q: *mut c_void = ptr::null_mut();
            assert_eq!(st.get_device_queue(dev, fam, idx, &mut q), VK_SUCCESS);
            assert!(!q.is_null());
            let qhdr = unsafe { *(q as *const VkDispatchHeader) };
            assert_eq!(qhdr.loader_magic, ICD_LOADER_MAGIC);
        }

        let mut bad_q: *mut c_void = ptr::null_mut();
        assert_ne!(st.get_device_queue(dev, 4, 0, &mut bad_q), VK_SUCCESS);
        assert_ne!(st.get_device_queue(dev, 0, 1, &mut bad_q), VK_SUCCESS);

        st.destroy_device(dev);
    }

    #[test]
    fn test_11_memory_map_unmap_and_guards() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let mut mem = 0u64;
        assert_eq!(
            st.allocate_memory(dev, 1024, 1, ptr::null_mut(), 0, &mut mem),
            VK_SUCCESS
        );
        assert_ne!(mem, 0);

        let mut mapped: *mut c_void = ptr::null_mut();
        assert_eq!(st.map_memory(dev, mem, 0, VK_WHOLE_SIZE, &mut mapped), VK_SUCCESS);
        assert!(!mapped.is_null());

        // Double map rejected
        let mut mapped2: *mut c_void = ptr::null_mut();
        assert_eq!(
            st.map_memory(dev, mem, 0, 64, &mut mapped2),
            VK_ERROR_MEMORY_MAP_FAILED
        );

        unsafe {
            *(mapped as *mut u32) = 0xCAFE_BABE;
        }
        assert_eq!(st.unmap_memory(dev, mem), VK_SUCCESS);

        // Remap and read back
        assert_eq!(st.map_memory(dev, mem, 0, 16, &mut mapped2), VK_SUCCESS);
        assert_eq!(unsafe { *(mapped2 as *const u32) }, 0xCAFE_BABE);
        assert_eq!(st.unmap_memory(dev, mem), VK_SUCCESS);

        st.free_memory(dev, mem);
        // Mapping freed memory fails
        assert_eq!(
            st.map_memory(dev, mem, 0, 16, &mut mapped2),
            VK_ERROR_MEMORY_MAP_FAILED
        );
    }

    #[test]
    fn test_12_buffer_bind_and_copy_execution() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);
        let mut queue: *mut c_void = ptr::null_mut();
        assert_eq!(st.get_device_queue(dev, 0, 0, &mut queue), VK_SUCCESS);

        let mut src_buf = 0u64;
        let mut dst_buf = 0u64;
        assert_eq!(st.create_buffer(dev, 256, 0x3, &mut src_buf), VK_SUCCESS);
        assert_eq!(st.create_buffer(dev, 256, 0x3, &mut dst_buf), VK_SUCCESS);

        let mut req = VkMemoryRequirements::default();
        assert_eq!(st.get_buffer_memory_requirements(dev, src_buf, &mut req), VK_SUCCESS);
        assert_eq!(req.size, 256);
        assert_eq!(req.alignment, 256);

        let mut src_mem = 0u64;
        let mut dst_mem = 0u64;
        assert_eq!(st.allocate_memory(dev, 512, 1, ptr::null_mut(), 0, &mut src_mem), VK_SUCCESS);
        assert_eq!(st.allocate_memory(dev, 512, 1, ptr::null_mut(), 0, &mut dst_mem), VK_SUCCESS);
        assert_eq!(st.bind_buffer_memory(dev, src_buf, src_mem, 0), VK_SUCCESS);
        assert_eq!(st.bind_buffer_memory(dev, dst_buf, dst_mem, 0), VK_SUCCESS);

        let mut p_src: *mut c_void = ptr::null_mut();
        assert_eq!(st.map_memory(dev, src_mem, 0, 256, &mut p_src), VK_SUCCESS);
        for i in 0..64usize {
            unsafe {
                *((p_src as *mut u8).add(i)) = (i as u8).wrapping_mul(3).wrapping_add(7);
            }
        }
        assert_eq!(st.unmap_memory(dev, src_mem), VK_SUCCESS);

        let mut pool = 0u64;
        assert_eq!(st.create_command_pool(dev, 0, &mut pool), VK_SUCCESS);
        let mut cmd: *mut c_void = ptr::null_mut();
        assert_eq!(st.allocate_command_buffers(dev, pool, 1, &mut cmd), VK_SUCCESS);
        assert_eq!(st.begin_command_buffer(cmd), VK_SUCCESS);
        let region = VkBufferCopy {
            src_offset: 0,
            dst_offset: 0,
            size: 64,
        };
        assert_eq!(st.cmd_copy_buffer(cmd, src_buf, dst_buf, 1, &region), VK_SUCCESS);
        assert_eq!(st.end_command_buffer(cmd), VK_SUCCESS);

        assert_eq!(
            st.queue_submit_batch(queue, 1, &cmd, 0, ptr::null(), 0),
            VK_SUCCESS
        );
        assert_eq!(st.queue_wait_idle(queue), VK_SUCCESS);

        let mut p_dst: *mut c_void = ptr::null_mut();
        assert_eq!(st.map_memory(dev, dst_mem, 0, 256, &mut p_dst), VK_SUCCESS);
        for i in 0..64usize {
            let expected = (i as u8).wrapping_mul(3).wrapping_add(7);
            let actual = unsafe { *((p_dst as *const u8).add(i)) };
            assert_eq!(actual, expected);
        }
        assert_eq!(st.unmap_memory(dev, dst_mem), VK_SUCCESS);
    }

    #[test]
    fn test_13_image_create_requirements_and_bind() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let mut img = 0u64;
        assert_eq!(
            st.create_image(
                dev,
                1,
                37, // VK_FORMAT_R8G8B8A8_UNORM
                VkExtent3D {
                    width: 64,
                    height: 64,
                    depth: 1,
                },
                1,
                1,
                0x10,
                &mut img,
            ),
            VK_SUCCESS
        );
        assert_ne!(img, 0);

        let mut req = VkMemoryRequirements::default();
        assert_eq!(st.get_image_memory_requirements(dev, img, &mut req), VK_SUCCESS);
        assert_eq!(req.size, 64 * 64 * 4);
        assert_eq!(req.alignment, 4096);

        let mut mem = 0u64;
        assert_eq!(st.allocate_memory(dev, req.size, 0, ptr::null_mut(), 0, &mut mem), VK_SUCCESS);
        assert_eq!(st.bind_image_memory(dev, img, mem, 0), VK_SUCCESS);

        st.destroy_image(dev, img);
        st.free_memory(dev, mem);
    }

    #[test]
    fn test_14_shader_module_and_compute_pipeline_lifecycle() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        // Invalid SPIR-V rejected
        let bad_spv = [0x11223344u32; 8];
        let mut bad_mod = 0u64;
        assert_eq!(
            st.create_shader_module(dev, bad_spv.len() * 4, bad_spv.as_ptr(), &mut bad_mod),
            VK_ERROR_INVALID_SHADER_NV
        );

        // Unaligned size rejected
        let valid_spv = sample_valid_spirv_1_3();
        assert_eq!(
            st.create_shader_module(dev, valid_spv.len() * 4 - 2, valid_spv.as_ptr(), &mut bad_mod),
            VK_ERROR_INVALID_SHADER_NV
        );

        // Valid SPIR-V accepted
        let mut shader = 0u64;
        assert_eq!(
            st.create_shader_module(dev, valid_spv.len() * 4, valid_spv.as_ptr(), &mut shader),
            VK_SUCCESS
        );
        let mut layout = 0u64;
        assert_eq!(st.create_pipeline_layout(dev, &mut layout), VK_SUCCESS);
        let mut pipe = 0u64;
        assert_eq!(st.create_compute_pipeline(dev, shader, layout, &mut pipe), VK_SUCCESS);
        assert_ne!(pipe, 0);

        st.destroy_pipeline(dev, pipe);
        st.destroy_pipeline_layout(dev, layout);
        st.destroy_shader_module(dev, shader);
    }

    #[test]
    fn test_15_full_compute_dispatch_submit_sync_lifecycle() {
        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);
        let mut queue: *mut c_void = ptr::null_mut();
        assert_eq!(st.get_device_queue(dev, 1, 0, &mut queue), VK_SUCCESS); // Async compute queue

        let spv = sample_valid_spirv_1_3();
        let mut shader = 0u64;
        let mut layout = 0u64;
        let mut pipe = 0u64;
        assert_eq!(st.create_shader_module(dev, spv.len() * 4, spv.as_ptr(), &mut shader), VK_SUCCESS);
        assert_eq!(st.create_pipeline_layout(dev, &mut layout), VK_SUCCESS);
        assert_eq!(st.create_compute_pipeline(dev, shader, layout, &mut pipe), VK_SUCCESS);

        let mut pool = 0u64;
        assert_eq!(st.create_command_pool(dev, 1, &mut pool), VK_SUCCESS);
        let mut cmd: *mut c_void = ptr::null_mut();
        assert_eq!(st.allocate_command_buffers(dev, pool, 1, &mut cmd), VK_SUCCESS);
        assert_eq!(st.begin_command_buffer(cmd), VK_SUCCESS);
        assert_eq!(st.cmd_bind_pipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipe), VK_SUCCESS);
        assert_eq!(st.cmd_dispatch(cmd, 8, 2, 1), VK_SUCCESS);
        assert_eq!(st.end_command_buffer(cmd), VK_SUCCESS);

        let mut fence = 0u64;
        let mut sem = 0u64;
        assert_eq!(st.create_fence(dev, 0, &mut fence), VK_SUCCESS);
        assert_eq!(st.create_semaphore(dev, &mut sem), VK_SUCCESS);
        assert_eq!(st.get_fence_status(dev, fence), VK_NOT_READY);

        assert_eq!(
            st.queue_submit_batch(queue, 1, &cmd, 1, &sem, fence),
            VK_SUCCESS
        );
        assert_eq!(st.get_fence_status(dev, fence), VK_SUCCESS);
        assert_eq!(st.wait_for_fences(dev, 1, &fence, VK_TRUE), VK_SUCCESS);
        assert_eq!(st.reset_fences(dev, 1, &fence), VK_SUCCESS);
        assert_eq!(st.get_fence_status(dev, fence), VK_NOT_READY);
        assert_eq!(st.queue_wait_idle(queue), VK_SUCCESS);
        assert_eq!(st.device_wait_idle(dev), VK_SUCCESS);

        let stats = st.device_stats(dev).unwrap();
        assert_eq!(stats.submit_count, 1);
        assert_eq!(stats.dispatch_count, 1);

        // Signaled fence creation flag
        let mut sfence = 0u64;
        assert_eq!(st.create_fence(dev, VK_FENCE_CREATE_SIGNALED_BIT, &mut sfence), VK_SUCCESS);
        assert_eq!(st.get_fence_status(dev, sfence), VK_SUCCESS);
    }

    #[test]
    fn test_16_null_invalid_guards_and_extensions() {
        let mut st = Box::new(VkState::new());
        assert_eq!(st.create_instance(ptr::null_mut()), VK_ERROR_INITIALIZATION_FAILED);
        assert_eq!(
            VkState::enumerate_instance_version(ptr::null_mut()),
            VK_ERROR_INITIALIZATION_FAILED
        );
        let mut ver = 0u32;
        assert_eq!(VkState::enumerate_instance_version(&mut ver), VK_SUCCESS);
        assert_eq!(ver, VK_API_VERSION_1_3_290);

        let mut ext_count = 0u32;
        assert_eq!(
            VkState::enumerate_extensions(INSTANCE_EXTENSIONS, &mut ext_count, ptr::null_mut()),
            VK_SUCCESS
        );
        assert_eq!(ext_count as usize, INSTANCE_EXTENSIONS.len());
        assert_eq!(
            VkState::enumerate_extensions(DEVICE_EXTENSIONS, &mut ext_count, ptr::null_mut()),
            VK_SUCCESS
        );
        assert_eq!(ext_count as usize, DEVICE_EXTENSIONS.len());

        assert_eq!(st.device_wait_idle(ptr::null()), VK_ERROR_DEVICE_LOST);
        assert_eq!(st.queue_wait_idle(ptr::null()), VK_ERROR_DEVICE_LOST);
        assert_eq!(
            st.queue_submit_batch(ptr::null_mut(), 0, ptr::null(), 0, ptr::null(), 0),
            VK_ERROR_DEVICE_LOST
        );

        // Live adapter registration override
        st.clear_adapters();
        let live = AdapterProfile::from_parts(
            VENDOR_ID_NVIDIA,
            0x2684,
            b"NVIDIA GeForce RTX 4090 (Live)",
            24 * GIB,
            0,
            0x01,
            0,
            0,
            0,
            false,
        );
        assert_eq!(st.register_adapter(live), VK_SUCCESS);
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut cnt = 0u32;
        assert_eq!(st.enumerate_physical_devices(inst, &mut cnt, ptr::null_mut()), VK_SUCCESS);
        assert_eq!(cnt, 1);
    }

    #[test]
    fn test_17_wsi_and_ext_mem_extensions_and_dispatch() {
        use crate::types::VkExtensionProperties;

        let mut icnt = 0u32;
        assert_eq!(
            VkState::enumerate_extensions(INSTANCE_EXTENSIONS, &mut icnt, ptr::null_mut()),
            VK_SUCCESS
        );
        let mut iprops = [VkExtensionProperties::default(); 16];
        assert_eq!(
            VkState::enumerate_extensions(INSTANCE_EXTENSIONS, &mut icnt, iprops.as_mut_ptr()),
            VK_SUCCESS
        );
        let has_inst_ext = |target: &[u8]| {
            iprops[..icnt as usize]
                .iter()
                .any(|e| e.extension_name.starts_with(target) && e.extension_name[target.len()] == 0)
        };
        assert!(has_inst_ext(b"VK_KHR_surface"));
        assert!(has_inst_ext(b"VK_KHR_win32_surface"));
        assert!(has_inst_ext(b"VK_KHR_external_memory_capabilities"));

        let mut dcnt = 0u32;
        assert_eq!(
            VkState::enumerate_extensions(DEVICE_EXTENSIONS, &mut dcnt, ptr::null_mut()),
            VK_SUCCESS
        );
        let mut dprops = [VkExtensionProperties::default(); 16];
        assert_eq!(
            VkState::enumerate_extensions(DEVICE_EXTENSIONS, &mut dcnt, dprops.as_mut_ptr()),
            VK_SUCCESS
        );
        let has_dev_ext = |target: &[u8]| {
            dprops[..dcnt as usize]
                .iter()
                .any(|e| e.extension_name.starts_with(target) && e.extension_name[target.len()] == 0)
        };
        assert!(has_dev_ext(b"VK_KHR_swapchain"));
        assert!(has_dev_ext(b"VK_KHR_external_memory"));
        assert!(has_dev_ext(b"VK_KHR_external_memory_win32"));
        assert!(has_dev_ext(b"VK_EXT_pci_bus_info"));

        assert_eq!(
            lookup_instance_proc(true, b"vkCreateWin32SurfaceKHR"),
            Some(VkProcId::CreateWin32SurfaceKHR)
        );
        assert_eq!(
            lookup_instance_proc(false, b"vkCreateWin32SurfaceKHR"),
            None
        );
        assert_eq!(
            lookup_physical_device_proc(b"vkGetPhysicalDeviceSurfaceFormatsKHR"),
            Some(VkProcId::GetPhysicalDeviceSurfaceFormatsKHR)
        );
        assert_eq!(
            lookup_physical_device_proc(b"vkGetPhysicalDeviceSurfacePresentModesKHR"),
            Some(VkProcId::GetPhysicalDeviceSurfacePresentModesKHR)
        );
        assert_eq!(
            lookup_device_proc(b"vkCreateSwapchainKHR"),
            Some(VkProcId::CreateSwapchainKHR)
        );
        assert_eq!(
            lookup_device_proc(b"vkQueuePresentKHR"),
            Some(VkProcId::QueuePresentKHR)
        );
        assert_eq!(
            lookup_device_proc(b"vkGetMemoryWin32HandleKHR"),
            Some(VkProcId::GetMemoryWin32HandleKHR)
        );
        assert_eq!(
            lookup_device_proc(b"vkGetMemoryWin32HandlePropertiesKHR"),
            Some(VkProcId::GetMemoryWin32HandlePropertiesKHR)
        );
    }

    #[test]
    fn test_18_win32_surface_create_capabilities_and_support() {
        use crate::types::{VK_FALSE, VkExtent2D};
        use crate::wsi::{
            VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR, VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR,
            VkSurfaceCapabilitiesKHR,
        };

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);

        let mut surf = 0u64;
        assert_eq!(
            st.create_win32_surface(inst, 0x1000, 0x2000, 1280, 720, &mut surf),
            VK_SUCCESS
        );
        assert_ne!(surf, 0);

        let mut caps = VkSurfaceCapabilitiesKHR::default();
        assert_eq!(
            st.get_physical_device_surface_capabilities(phys, surf, &mut caps),
            VK_SUCCESS
        );
        assert_eq!(caps.min_image_count, 2);
        assert_eq!(caps.max_image_count, 8);
        assert_eq!(caps.current_extent, VkExtent2D { width: 1280, height: 720 });
        assert_eq!(caps.current_transform, VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR);
        assert_eq!(caps.supported_composite_alpha, VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR);

        let mut supported = 0u32;
        assert_eq!(
            st.get_physical_device_surface_support(phys, 0, surf, &mut supported),
            VK_SUCCESS
        );
        assert_eq!(supported, VK_TRUE);
        assert_eq!(
            st.get_physical_device_surface_support(phys, 1, surf, &mut supported),
            VK_SUCCESS
        );
        assert_eq!(supported, VK_TRUE);
        assert_eq!(
            st.get_physical_device_surface_support(phys, 2, surf, &mut supported),
            VK_SUCCESS
        );
        assert_eq!(supported, VK_FALSE);
        assert_ne!(
            st.get_physical_device_surface_support(phys, 4, surf, &mut supported),
            VK_SUCCESS
        );

        st.destroy_surface(inst, surf);
        assert_ne!(
            st.get_physical_device_surface_capabilities(phys, surf, &mut caps),
            VK_SUCCESS
        );
    }

    #[test]
    fn test_19_surface_formats_and_present_modes() {
        use crate::types::VK_INCOMPLETE;
        use crate::wsi::{
            VK_COLOR_SPACE_SRGB_NONLINEAR_KHR, VK_FORMAT_A2B10G10R10_UNORM_PACK32,
            VK_FORMAT_B8G8R8A8_UNORM, VK_FORMAT_R16G16B16A16_SFLOAT, VK_FORMAT_R8G8B8A8_UNORM,
            VK_PRESENT_MODE_FIFO_KHR, VK_PRESENT_MODE_IMMEDIATE_KHR, VK_PRESENT_MODE_MAILBOX_KHR,
            VkSurfaceFormatKHR,
        };

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);

        let mut surf = 0u64;
        assert_eq!(
            st.create_win32_surface(inst, 0x10, 0x20, 0, 0, &mut surf),
            VK_SUCCESS
        );

        let mut fcnt = 0u32;
        assert_eq!(
            st.get_physical_device_surface_formats(phys, surf, &mut fcnt, ptr::null_mut()),
            VK_SUCCESS
        );
        assert_eq!(fcnt, 4);

        let mut partial = [VkSurfaceFormatKHR::default(); 2];
        let mut pcnt = 2u32;
        assert_eq!(
            st.get_physical_device_surface_formats(phys, surf, &mut pcnt, partial.as_mut_ptr()),
            VK_INCOMPLETE
        );
        assert_eq!(pcnt, 2);

        let mut formats = [VkSurfaceFormatKHR::default(); 4];
        assert_eq!(
            st.get_physical_device_surface_formats(phys, surf, &mut fcnt, formats.as_mut_ptr()),
            VK_SUCCESS
        );
        assert_eq!(formats[0].format, VK_FORMAT_B8G8R8A8_UNORM);
        assert_eq!(formats[1].format, VK_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(formats[2].format, VK_FORMAT_A2B10G10R10_UNORM_PACK32);
        assert_eq!(formats[3].format, VK_FORMAT_R16G16B16A16_SFLOAT);
        for f in &formats {
            assert_eq!(f.color_space, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR);
        }

        let mut mcnt = 0u32;
        assert_eq!(
            st.get_physical_device_surface_present_modes(phys, surf, &mut mcnt, ptr::null_mut()),
            VK_SUCCESS
        );
        assert_eq!(mcnt, 3);
        let mut modes = [99u32; 3];
        assert_eq!(
            st.get_physical_device_surface_present_modes(phys, surf, &mut mcnt, modes.as_mut_ptr()),
            VK_SUCCESS
        );
        assert_eq!(
            modes,
            [
                VK_PRESENT_MODE_FIFO_KHR,
                VK_PRESENT_MODE_IMMEDIATE_KHR,
                VK_PRESENT_MODE_MAILBOX_KHR
            ]
        );
    }

    #[test]
    fn test_20_swapchain_create_images_and_destroy() {
        use crate::types::{VK_ERROR_FORMAT_NOT_SUPPORTED, VK_ERROR_OUT_OF_DATE_KHR, VK_INCOMPLETE};
        use crate::wsi::{
            VK_COLOR_SPACE_SRGB_NONLINEAR_KHR, VK_FORMAT_B8G8R8A8_UNORM,
            VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT, VK_PRESENT_MODE_FIFO_KHR,
        };

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let mut surf = 0u64;
        assert_eq!(
            st.create_win32_surface(inst, 1, 2, 1920, 1080, &mut surf),
            VK_SUCCESS
        );

        // Unsupported format rejected
        let mut bad_sc = 0u64;
        assert_eq!(
            st.create_swapchain(
                dev,
                surf,
                3,
                999,
                VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
                1920,
                1080,
                VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
                VK_PRESENT_MODE_FIFO_KHR,
                &mut bad_sc,
            ),
            VK_ERROR_FORMAT_NOT_SUPPORTED
        );

        let mut sc = 0u64;
        assert_eq!(
            st.create_swapchain(
                dev,
                surf,
                3,
                VK_FORMAT_B8G8R8A8_UNORM,
                VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
                1920,
                1080,
                VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
                VK_PRESENT_MODE_FIFO_KHR,
                &mut sc,
            ),
            VK_SUCCESS
        );
        assert_ne!(sc, 0);

        let mut icnt = 0u32;
        assert_eq!(st.get_swapchain_images(dev, sc, &mut icnt, ptr::null_mut()), VK_SUCCESS);
        assert_eq!(icnt, 3);

        let mut one_img = [0u64; 1];
        let mut one_cnt = 1u32;
        assert_eq!(
            st.get_swapchain_images(dev, sc, &mut one_cnt, one_img.as_mut_ptr()),
            VK_INCOMPLETE
        );
        assert_eq!(one_cnt, 1);

        let mut imgs = [0u64; 3];
        assert_eq!(st.get_swapchain_images(dev, sc, &mut icnt, imgs.as_mut_ptr()), VK_SUCCESS);
        assert_ne!(imgs[0], 0);
        assert_ne!(imgs[1], 0);
        assert_ne!(imgs[2], 0);
        assert_ne!(imgs[0], imgs[1]);
        assert_ne!(imgs[1], imgs[2]);

        let mut req = VkMemoryRequirements::default();
        assert_eq!(st.get_image_memory_requirements(dev, imgs[0], &mut req), VK_SUCCESS);
        assert_eq!(req.size, 1920 * 1080 * 4);

        st.destroy_swapchain(dev, sc);
        assert_eq!(
            st.get_swapchain_images(dev, sc, &mut icnt, ptr::null_mut()),
            VK_ERROR_OUT_OF_DATE_KHR
        );
    }

    #[test]
    fn test_21_swapchain_acquire_present_cycling_and_sync() {
        use crate::wsi::{
            VK_COLOR_SPACE_SRGB_NONLINEAR_KHR, VK_FORMAT_R8G8B8A8_UNORM,
            VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT, VK_PRESENT_MODE_MAILBOX_KHR,
        };

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);
        let mut queue: *mut c_void = ptr::null_mut();
        assert_eq!(st.get_device_queue(dev, 0, 0, &mut queue), VK_SUCCESS);

        let mut surf = 0u64;
        assert_eq!(st.create_win32_surface(inst, 1, 2, 800, 600, &mut surf), VK_SUCCESS);
        let mut sc = 0u64;
        assert_eq!(
            st.create_swapchain(
                dev,
                surf,
                3,
                VK_FORMAT_R8G8B8A8_UNORM,
                VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
                800,
                600,
                VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
                VK_PRESENT_MODE_MAILBOX_KHR,
                &mut sc,
            ),
            VK_SUCCESS
        );

        let mut sem = 0u64;
        let mut fence = 0u64;
        assert_eq!(st.create_semaphore(dev, &mut sem), VK_SUCCESS);
        assert_eq!(st.create_fence(dev, 0, &mut fence), VK_SUCCESS);

        for frame in 0..6u32 {
            assert_eq!(st.reset_fences(dev, 1, &fence), VK_SUCCESS);
            assert_eq!(st.get_fence_status(dev, fence), VK_NOT_READY);

            let mut img_idx = 99u32;
            assert_eq!(
                st.acquire_next_image(dev, sc, sem, fence, &mut img_idx),
                VK_SUCCESS
            );
            assert_eq!(img_idx, frame % 3);
            assert_eq!(st.get_fence_status(dev, fence), VK_SUCCESS);

            let mut present_rc = -1;
            assert_eq!(
                st.queue_present(queue, 1, &sem, 1, &sc, &img_idx, &mut present_rc),
                VK_SUCCESS
            );
            assert_eq!(present_rc, VK_SUCCESS);
        }

        let stats = st.swapchain_stats(dev, sc).unwrap();
        assert_eq!(stats.image_count, 3);
        assert_eq!(stats.acquire_count, 6);
        assert_eq!(stats.present_count, 6);
        assert_eq!(stats.next_acquire_index, 0);
    }

    #[test]
    fn test_22_external_memory_win32_handle_export_and_properties() {
        use crate::types::VK_ERROR_INVALID_EXTERNAL_HANDLE;
        use crate::wsi::{
            VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D11_TEXTURE_BIT,
            VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT,
            VK_STRUCTURE_TYPE_MEMORY_WIN32_HANDLE_PROPERTIES_KHR,
            VkMemoryWin32HandlePropertiesKHR,
        };

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let mut mem = 0u64;
        assert_eq!(
            st.allocate_memory(dev, 4096, 0, ptr::null_mut(), 0, &mut mem),
            VK_SUCCESS
        );

        let mut win32_handle: *mut c_void = ptr::null_mut();
        assert_eq!(
            st.get_memory_win32_handle(
                dev,
                mem,
                VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT,
                &mut win32_handle,
            ),
            VK_SUCCESS
        );
        assert!(!win32_handle.is_null());

        let mut props = VkMemoryWin32HandlePropertiesKHR::default();
        assert_eq!(
            st.get_memory_win32_handle_properties(
                dev,
                VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT,
                win32_handle,
                &mut props,
            ),
            VK_SUCCESS
        );
        assert_eq!(props.s_type, VK_STRUCTURE_TYPE_MEMORY_WIN32_HANDLE_PROPERTIES_KHR);
        assert_eq!(props.memory_type_bits, 0x0F);

        // D3D11 texture handle also supported for zero-copy interop
        let mut d3d11_handle: *mut c_void = ptr::null_mut();
        assert_eq!(
            st.get_memory_win32_handle(
                dev,
                mem,
                VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D11_TEXTURE_BIT,
                &mut d3d11_handle,
            ),
            VK_SUCCESS
        );
        assert!(!d3d11_handle.is_null());

        // Null handle and invalid handle type rejected
        assert_eq!(
            st.get_memory_win32_handle_properties(
                dev,
                VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT,
                ptr::null(),
                &mut props,
            ),
            VK_ERROR_INVALID_EXTERNAL_HANDLE
        );
        assert_eq!(
            st.get_memory_win32_handle(dev, mem, 0x8000_0000, &mut win32_handle),
            VK_ERROR_INVALID_EXTERNAL_HANDLE
        );
    }

    #[test]
    fn test_23_swapchain_present_modes_immediate_and_hdr_formats() {
        use crate::wsi::{
            VK_COLOR_SPACE_SRGB_NONLINEAR_KHR, VK_FORMAT_A2B10G10R10_UNORM_PACK32,
            VK_FORMAT_R16G16B16A16_SFLOAT, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
            VK_PRESENT_MODE_IMMEDIATE_KHR,
        };

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let mut surf = 0u64;
        assert_eq!(st.create_win32_surface(inst, 1, 2, 2560, 1440, &mut surf), VK_SUCCESS);

        let mut sc_hdr10 = 0u64;
        assert_eq!(
            st.create_swapchain(
                dev,
                surf,
                2,
                VK_FORMAT_A2B10G10R10_UNORM_PACK32,
                VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
                2560,
                1440,
                VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
                VK_PRESENT_MODE_IMMEDIATE_KHR,
                &mut sc_hdr10,
            ),
            VK_SUCCESS
        );
        let mut sc_fp16 = 0u64;
        assert_eq!(
            st.create_swapchain(
                dev,
                surf,
                2,
                VK_FORMAT_R16G16B16A16_SFLOAT,
                VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
                2560,
                1440,
                VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
                VK_PRESENT_MODE_IMMEDIATE_KHR,
                &mut sc_fp16,
            ),
            VK_SUCCESS
        );
        assert_ne!(sc_hdr10, sc_fp16);
        st.destroy_swapchain(dev, sc_hdr10);
        st.destroy_swapchain(dev, sc_fp16);
    }

    #[test]
    fn test_24_spirv_compute_entrypoint_localsize_and_bindings() {
        use crate::spirv::{
            SPIRV_DECORATION_BINDING, SPIRV_DECORATION_DESCRIPTOR_SET, SPIRV_EXEC_MODE_LOCAL_SIZE,
            SPIRV_EXEC_MODEL_GL_COMPUTE, SPIRV_OP_DECORATE, SPIRV_OP_ENTRY_POINT,
            SPIRV_OP_EXECUTION_MODE, SpirvExecutionModel,
        };

        // Compute shader with OpEntryPoint GLCompute %1 "vec_add",
        // OpExecutionMode %1 LocalSize 64 1 1,
        // and two SSBOs: %2 (set=0, binding=0), %3 (set=1, binding=2).
        let spv: [u32; 38] = [
            SPIRV_MAGIC,
            0x0001_0500, // SPIR-V 1.5
            0x000D_0001, // generator
            10,          // bound
            0,           // schema
            (2 << 16) | 17, // OpCapability Shader
            1,
            (3 << 16) | 14, // OpMemoryModel Logical GLSL450
            0,
            1,
            (5 << 16) | (SPIRV_OP_ENTRY_POINT as u32), // OpEntryPoint GLCompute %1 "vec_add"
            SPIRV_EXEC_MODEL_GL_COMPUTE,
            1,
            u32::from_le_bytes(*b"vec_"),
            u32::from_le_bytes(*b"add\0"),
            (6 << 16) | (SPIRV_OP_EXECUTION_MODE as u32), // OpExecutionMode %1 LocalSize 64 1 1
            1,
            SPIRV_EXEC_MODE_LOCAL_SIZE,
            64,
            1,
            1,
            (4 << 16) | (SPIRV_OP_DECORATE as u32), // OpDecorate %2 DescriptorSet 0
            2,
            SPIRV_DECORATION_DESCRIPTOR_SET,
            0,
            (4 << 16) | (SPIRV_OP_DECORATE as u32), // OpDecorate %2 Binding 0
            2,
            SPIRV_DECORATION_BINDING,
            0,
            (4 << 16) | (SPIRV_OP_DECORATE as u32), // OpDecorate %3 Binding 2
            3,
            SPIRV_DECORATION_BINDING,
            2,
            (4 << 16) | (SPIRV_OP_DECORATE as u32), // OpDecorate %3 DescriptorSet 1
            3,
            SPIRV_DECORATION_DESCRIPTOR_SET,
            1,
            (1 << 16) | 0, // OpNop
        ];

        let info = validate_spirv_words(&spv).expect("valid compute SPIR-V");
        assert_eq!(info.version_major, 1);
        assert_eq!(info.version_minor, 5);
        assert!(info.has_entry_point);
        assert_eq!(info.entry_point_count, 1);
        assert_eq!(info.execution_model, SPIRV_EXEC_MODEL_GL_COMPUTE);
        assert_eq!(info.execution_model_kind(), Some(SpirvExecutionModel::Compute));
        assert_eq!(info.entry_point_id, 1);
        assert_eq!(info.entry_name_str(), Some("vec_add"));
        assert!(info.has_local_size);
        assert_eq!(info.local_size, [64, 1, 1]);
        assert_eq!(info.binding_count, 2);

        let b2 = info.find_binding(2).expect("binding %2");
        assert!(b2.has_descriptor_set && b2.has_binding);
        assert_eq!(b2.descriptor_set, 0);
        assert_eq!(b2.binding, 0);

        let b3 = info.find_binding(3).expect("binding %3");
        assert!(b3.has_descriptor_set && b3.has_binding);
        assert_eq!(b3.descriptor_set, 1);
        assert_eq!(b3.binding, 2);
    }

    #[test]
    fn test_25_spirv_vertex_and_fragment_execution_models() {
        use crate::spirv::{
            SPIRV_EXEC_MODEL_FRAGMENT, SPIRV_EXEC_MODEL_VERTEX, SPIRV_OP_ENTRY_POINT,
            SpirvExecutionModel,
        };

        let vs_spv: [u32; 11] = [
            SPIRV_MAGIC,
            0x0001_0300,
            0,
            8,
            0,
            (6 << 16) | (SPIRV_OP_ENTRY_POINT as u32),
            SPIRV_EXEC_MODEL_VERTEX,
            2,
            u32::from_le_bytes(*b"vs_m"),
            u32::from_le_bytes(*b"ain\0"),
            3, // interface id %3
        ];
        let vs_info = validate_spirv_words(&vs_spv).expect("valid vertex SPIR-V");
        assert_eq!(vs_info.execution_model_kind(), Some(SpirvExecutionModel::Vertex));
        assert_eq!(vs_info.entry_name_str(), Some("vs_main"));
        assert!(!vs_info.has_local_size);

        let fs_spv: [u32; 10] = [
            SPIRV_MAGIC,
            0x0001_0600,
            0,
            8,
            0,
            (5 << 16) | (SPIRV_OP_ENTRY_POINT as u32),
            SPIRV_EXEC_MODEL_FRAGMENT,
            4,
            u32::from_le_bytes(*b"frag"),
            0,
        ];
        let fs_info = validate_spirv_words(&fs_spv).expect("valid fragment SPIR-V");
        assert_eq!(fs_info.execution_model_kind(), Some(SpirvExecutionModel::Fragment));
        assert_eq!(fs_info.entry_name_str(), Some("frag"));
        assert_eq!(fs_info.entry_point_id, 4);
    }

    #[test]
    fn test_26_spirv_malformed_entrypoint_execmode_decorate_bounds() {
        use crate::spirv::{
            SPIRV_DECORATION_BINDING, SPIRV_EXEC_MODE_LOCAL_SIZE, SPIRV_EXEC_MODEL_GL_COMPUTE,
            SPIRV_OP_DECORATE, SPIRV_OP_ENTRY_POINT, SPIRV_OP_EXECUTION_MODE,
        };

        // OpEntryPoint too short (word_count == 3 < 4)
        let short_ep = [
            SPIRV_MAGIC,
            0x0001_0300,
            0,
            4,
            0,
            (3 << 16) | (SPIRV_OP_ENTRY_POINT as u32),
            SPIRV_EXEC_MODEL_GL_COMPUTE,
            1,
        ];
        assert_eq!(validate_spirv_words(&short_ep), Err(SpirvError::MalformedEntryPoint));

        // OpEntryPoint missing NUL terminator in name
        let unterminated_ep = [
            SPIRV_MAGIC,
            0x0001_0300,
            0,
            4,
            0,
            (4 << 16) | (SPIRV_OP_ENTRY_POINT as u32),
            SPIRV_EXEC_MODEL_GL_COMPUTE,
            1,
            u32::from_le_bytes(*b"main"), // no NUL!
        ];
        assert_eq!(
            validate_spirv_words(&unterminated_ep),
            Err(SpirvError::MalformedEntryPoint)
        );

        // OpEntryPoint id >= bound
        let oob_ep = [
            SPIRV_MAGIC,
            0x0001_0300,
            0,
            4,
            0,
            (5 << 16) | (SPIRV_OP_ENTRY_POINT as u32),
            SPIRV_EXEC_MODEL_GL_COMPUTE,
            4, // == bound (out of range)
            u32::from_le_bytes(*b"main"),
            0,
        ];
        assert_eq!(validate_spirv_words(&oob_ep), Err(SpirvError::MalformedEntryPoint));

        // OpExecutionMode LocalSize missing Z operand (word_count == 5 < 6)
        let short_ls = [
            SPIRV_MAGIC,
            0x0001_0300,
            0,
            4,
            0,
            (5 << 16) | (SPIRV_OP_EXECUTION_MODE as u32),
            1,
            SPIRV_EXEC_MODE_LOCAL_SIZE,
            64,
            1,
        ];
        assert_eq!(
            validate_spirv_words(&short_ls),
            Err(SpirvError::MalformedExecutionMode)
        );

        // OpDecorate Binding missing literal operand (word_count == 3 < 4)
        let short_dec = [
            SPIRV_MAGIC,
            0x0001_0300,
            0,
            4,
            0,
            (3 << 16) | (SPIRV_OP_DECORATE as u32),
            2,
            SPIRV_DECORATION_BINDING,
        ];
        assert_eq!(validate_spirv_words(&short_dec), Err(SpirvError::MalformedDecoration));
    }

    #[test]
    fn test_27_shader_module_inspection_ffi_struct() {
        use crate::spirv::{
            GclSpirvInspection, SPIRV_DECORATION_BINDING, SPIRV_DECORATION_DESCRIPTOR_SET,
            SPIRV_EXEC_MODE_LOCAL_SIZE, SPIRV_EXEC_MODEL_GL_COMPUTE, SPIRV_OP_DECORATE,
            SPIRV_OP_ENTRY_POINT, SPIRV_OP_EXECUTION_MODE,
        };

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let spv: [u32; 24] = [
            SPIRV_MAGIC,
            0x0001_0400,
            0,
            8,
            0,
            (5 << 16) | (SPIRV_OP_ENTRY_POINT as u32),
            SPIRV_EXEC_MODEL_GL_COMPUTE,
            1,
            u32::from_le_bytes(*b"cs_0"),
            0,
            (6 << 16) | (SPIRV_OP_EXECUTION_MODE as u32),
            1,
            SPIRV_EXEC_MODE_LOCAL_SIZE,
            64,
            1,
            1,
            (4 << 16) | (SPIRV_OP_DECORATE as u32),
            2,
            SPIRV_DECORATION_DESCRIPTOR_SET,
            0,
            (4 << 16) | (SPIRV_OP_DECORATE as u32),
            2,
            SPIRV_DECORATION_BINDING,
            0,
        ];
        let mut shader = 0u64;
        assert_eq!(
            st.create_shader_module(dev, spv.len() * 4, spv.as_ptr(), &mut shader),
            VK_SUCCESS
        );

        let mut insp = GclSpirvInspection {
            version_major: 0,
            version_minor: 0,
            has_entry_point: 0,
            has_local_size: 0,
            execution_model: 0,
            entry_point_id: 0,
            local_size: [0; 3],
            binding_count: 0,
            entry_name: [0; 64],
        };
        assert_eq!(st.inspect_shader_module(dev, shader, &mut insp), VK_SUCCESS);
        assert_eq!(insp.version_major, 1);
        assert_eq!(insp.version_minor, 4);
        assert_eq!(insp.has_entry_point, 1);
        assert_eq!(insp.has_local_size, 1);
        assert_eq!(insp.execution_model, SPIRV_EXEC_MODEL_GL_COMPUTE);
        assert_eq!(insp.local_size, [64, 1, 1]);
        assert_eq!(insp.binding_count, 1);
        assert_eq!(&insp.entry_name[..5], b"cs_0\0");
    }

    /// Real SPIR-V 1.3 compute shader: `c[i] = a[i] + b[i]` for f32 StorageBuffers
    /// at set=0, bindings 0, 1, 2 with LocalSize(64, 1, 1).
    fn sample_vec_add_f32_spirv() -> Vec<u32> {
        let mut w = Vec::new();
        // Header: magic, SPIR-V 1.3, generator, bound=32, schema=0
        w.extend_from_slice(&[SPIRV_MAGIC, 0x0001_0300, 0x000D_0001, 32, 0]);
        // OpCapability Shader
        w.extend_from_slice(&[(2 << 16) | 17, 1]);
        // OpMemoryModel Logical GLSL450
        w.extend_from_slice(&[(3 << 16) | 14, 0, 1]);
        // OpEntryPoint GLCompute %1 "vec_add" %14
        w.extend_from_slice(&[
            (6 << 16) | 15,
            5,
            1,
            u32::from_le_bytes(*b"vec_"),
            u32::from_le_bytes(*b"add\0"),
            14,
        ]);
        // OpExecutionMode %1 LocalSize 64 1 1
        w.extend_from_slice(&[(6 << 16) | 16, 1, 17, 64, 1, 1]);
        // Decorations
        w.extend_from_slice(&[(4 << 16) | 71, 5, 6, 4]); // %5 ArrayStride 4
        w.extend_from_slice(&[(3 << 16) | 71, 6, 2]); // %6 Block
        w.extend_from_slice(&[(5 << 16) | 72, 6, 0, 35, 0]); // MemberDecorate %6 0 Offset 0
        w.extend_from_slice(&[(4 << 16) | 71, 8, 34, 0]); // %8 DescriptorSet 0
        w.extend_from_slice(&[(4 << 16) | 71, 8, 33, 0]); // %8 Binding 0
        w.extend_from_slice(&[(4 << 16) | 71, 9, 34, 0]); // %9 DescriptorSet 0
        w.extend_from_slice(&[(4 << 16) | 71, 9, 33, 1]); // %9 Binding 1
        w.extend_from_slice(&[(4 << 16) | 71, 10, 34, 0]); // %10 DescriptorSet 0
        w.extend_from_slice(&[(4 << 16) | 71, 10, 33, 2]); // %10 Binding 2
        w.extend_from_slice(&[(4 << 16) | 71, 14, 11, 28]); // %14 BuiltIn GlobalInvocationId
        // Types & constants
        w.extend_from_slice(&[(2 << 16) | 19, 2]); // %2 = OpTypeVoid
        w.extend_from_slice(&[(3 << 16) | 33, 3, 2]); // %3 = OpTypeFunction %2
        w.extend_from_slice(&[(3 << 16) | 22, 4, 32]); // %4 = OpTypeFloat 32
        w.extend_from_slice(&[(3 << 16) | 29, 5, 4]); // %5 = OpTypeRuntimeArray %4
        w.extend_from_slice(&[(3 << 16) | 30, 6, 5]); // %6 = OpTypeStruct %5
        w.extend_from_slice(&[(4 << 16) | 32, 7, 12, 6]); // %7 = OpTypePointer StorageBuffer %6
        w.extend_from_slice(&[(4 << 16) | 59, 7, 8, 12]); // %8 = OpVariable StorageBuffer (A)
        w.extend_from_slice(&[(4 << 16) | 59, 7, 9, 12]); // %9 = OpVariable StorageBuffer (B)
        w.extend_from_slice(&[(4 << 16) | 59, 7, 10, 12]); // %10 = OpVariable StorageBuffer (C)
        w.extend_from_slice(&[(4 << 16) | 21, 11, 32, 0]); // %11 = OpTypeInt 32 0 (u32)
        w.extend_from_slice(&[(4 << 16) | 23, 12, 11, 3]); // %12 = OpTypeVector %11 3
        w.extend_from_slice(&[(4 << 16) | 32, 13, 1, 12]); // %13 = OpTypePointer Input %12
        w.extend_from_slice(&[(4 << 16) | 59, 13, 14, 1]); // %14 = OpVariable Input (GID)
        w.extend_from_slice(&[(4 << 16) | 43, 11, 15, 0]); // %15 = OpConstant %11 0
        w.extend_from_slice(&[(4 << 16) | 32, 16, 1, 11]); // %16 = OpTypePointer Input %11
        w.extend_from_slice(&[(4 << 16) | 32, 17, 12, 4]); // %17 = OpTypePointer StorageBuffer %4
        // Function %1
        w.extend_from_slice(&[(5 << 16) | 54, 2, 1, 0, 3]); // OpFunction %2 %1 None %3
        w.extend_from_slice(&[(2 << 16) | 248, 18]); // %18 = OpLabel
        w.extend_from_slice(&[(5 << 16) | 65, 16, 19, 14, 15]); // %19 = OpAccessChain %16 %14 %15
        w.extend_from_slice(&[(4 << 16) | 61, 11, 20, 19]); // %20 = OpLoad %11 %19 (gid.x)
        w.extend_from_slice(&[(6 << 16) | 65, 17, 21, 8, 15, 20]); // %21 = &a[i]
        w.extend_from_slice(&[(4 << 16) | 61, 4, 22, 21]); // %22 = a[i]
        w.extend_from_slice(&[(6 << 16) | 65, 17, 23, 9, 15, 20]); // %23 = &b[i]
        w.extend_from_slice(&[(4 << 16) | 61, 4, 24, 23]); // %24 = b[i]
        w.extend_from_slice(&[(5 << 16) | 129, 4, 25, 22, 24]); // %25 = OpFAdd a[i] b[i]
        w.extend_from_slice(&[(6 << 16) | 65, 17, 26, 10, 15, 20]); // %26 = &c[i]
        w.extend_from_slice(&[(3 << 16) | 62, 26, 25]); // OpStore c[i] = %25
        w.extend_from_slice(&[(1 << 16) | 253]); // OpReturn
        w.extend_from_slice(&[(1 << 16) | 56]); // OpFunctionEnd
        w
    }

    #[test]
    fn test_28_spirv_to_ptx_vec_add_f32() {
        use crate::spirv_to_ptx::translate_spirv_to_ptx;

        let spv = sample_vec_add_f32_spirv();
        let mut ptx_buf = [0u8; 4096];
        let (len, meta) = translate_spirv_to_ptx(&spv, &mut ptx_buf).expect("translate vec_add");
        assert!(len > 0);
        assert_eq!(ptx_buf[len], 0);
        assert_eq!(meta.local_size, [64, 1, 1]);
        assert_eq!(meta.binding_count, 3);
        assert_eq!(meta.bindings[0].descriptor_set, 0);
        assert_eq!(meta.bindings[0].binding, 0);
        assert_eq!(meta.bindings[1].binding, 1);
        assert_eq!(meta.bindings[2].binding, 2);
        assert_eq!(&meta.entry_name[..8], b"vec_add\0");

        let ptx = core::str::from_utf8(&ptx_buf[..len]).expect("valid utf8 PTX");
        assert!(ptx.contains(".version 7.8"));
        assert!(ptx.contains(".target sm_75"));
        assert!(ptx.contains(".address_size 64"));
        assert!(ptx.contains(".visible .entry vec_add("));
        assert!(ptx.contains(".param .u64 p_buf_0"));
        assert!(ptx.contains(".param .u64 p_buf_1"));
        assert!(ptx.contains(".param .u64 p_buf_2"));
        assert!(ptx.contains(".param .u32 p_count"));
        assert!(ptx.contains("mad.lo.u32 %r3, %r0, %r1, %r2;"));
        assert!(ptx.contains("setp.ge.u32 %p1, %r3, %r4;"));
        assert!(ptx.contains("@%p1 bra L_exit;"));
        assert!(ptx.contains("ld.global.f32"));
        assert!(ptx.contains("add.f32"));
        assert!(ptx.contains("st.global.f32"));
        assert!(ptx.contains("L_exit:\n    ret;"));
    }

    #[test]
    fn test_29_spirv_to_ptx_u32_arith_and_composite_extract() {
        use crate::spirv_to_ptx::translate_spirv_to_ptx;

        // c[i] = (a[i] + b[i]) - 1u using OpLoad(v3u32) + OpCompositeExtract(0)
        let mut w = Vec::new();
        w.extend_from_slice(&[SPIRV_MAGIC, 0x0001_0300, 0, 32, 0]);
        w.extend_from_slice(&[(2 << 16) | 17, 1]);
        w.extend_from_slice(&[(3 << 16) | 14, 0, 1]);
        w.extend_from_slice(&[
            (6 << 16) | 15,
            5,
            1,
            u32::from_le_bytes(*b"iadd"),
            0,
            14,
        ]);
        w.extend_from_slice(&[(6 << 16) | 16, 1, 17, 32, 1, 1]);
        w.extend_from_slice(&[(4 << 16) | 71, 8, 34, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 8, 33, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 9, 34, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 9, 33, 1]);
        w.extend_from_slice(&[(4 << 16) | 71, 10, 34, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 10, 33, 2]);
        w.extend_from_slice(&[(4 << 16) | 71, 14, 11, 28]);
        w.extend_from_slice(&[(2 << 16) | 19, 2]);
        w.extend_from_slice(&[(3 << 16) | 33, 3, 2]);
        w.extend_from_slice(&[(4 << 16) | 21, 4, 32, 0]); // %4 = u32
        w.extend_from_slice(&[(3 << 16) | 29, 5, 4]);
        w.extend_from_slice(&[(3 << 16) | 30, 6, 5]);
        w.extend_from_slice(&[(4 << 16) | 32, 7, 12, 6]);
        w.extend_from_slice(&[(4 << 16) | 59, 7, 8, 12]);
        w.extend_from_slice(&[(4 << 16) | 59, 7, 9, 12]);
        w.extend_from_slice(&[(4 << 16) | 59, 7, 10, 12]);
        w.extend_from_slice(&[(4 << 16) | 23, 12, 4, 3]);
        w.extend_from_slice(&[(4 << 16) | 32, 13, 1, 12]);
        w.extend_from_slice(&[(4 << 16) | 59, 13, 14, 1]);
        w.extend_from_slice(&[(4 << 16) | 43, 4, 15, 0]); // 0u
        w.extend_from_slice(&[(4 << 16) | 43, 4, 16, 1]); // 1u
        w.extend_from_slice(&[(4 << 16) | 32, 17, 12, 4]);
        w.extend_from_slice(&[(5 << 16) | 54, 2, 1, 0, 3]);
        w.extend_from_slice(&[(2 << 16) | 248, 18]);
        w.extend_from_slice(&[(4 << 16) | 61, 12, 19, 14]); // OpLoad v3u32
        w.extend_from_slice(&[(5 << 16) | 81, 4, 20, 19, 0]); // OpCompositeExtract 0
        w.extend_from_slice(&[(6 << 16) | 65, 17, 21, 8, 15, 20]);
        w.extend_from_slice(&[(4 << 16) | 61, 4, 22, 21]);
        w.extend_from_slice(&[(6 << 16) | 65, 17, 23, 9, 15, 20]);
        w.extend_from_slice(&[(4 << 16) | 61, 4, 24, 23]);
        w.extend_from_slice(&[(5 << 16) | 128, 4, 25, 22, 24]); // OpIAdd
        w.extend_from_slice(&[(5 << 16) | 130, 4, 26, 25, 16]); // OpISub %25 1u
        w.extend_from_slice(&[(6 << 16) | 65, 17, 27, 10, 15, 20]);
        w.extend_from_slice(&[(3 << 16) | 62, 27, 26]);
        w.extend_from_slice(&[(1 << 16) | 253]);
        w.extend_from_slice(&[(1 << 16) | 56]);

        let mut ptx_buf = [0u8; 4096];
        let (len, meta) = translate_spirv_to_ptx(&w, &mut ptx_buf).expect("translate u32");
        assert_eq!(meta.local_size, [32, 1, 1]);
        let ptx = core::str::from_utf8(&ptx_buf[..len]).unwrap();
        assert!(ptx.contains("ld.global.u32"));
        assert!(ptx.contains("add.u32"));
        assert!(ptx.contains("sub.u32"));
        assert!(ptx.contains("st.global.u32"));
    }

    #[test]
    fn test_30_spirv_to_ptx_malformed_and_error_cases() {
        use crate::spirv_to_ptx::{PtxTranslateError, translate_spirv_to_ptx};

        let mut out = [0u8; 2048];
        // Bad magic
        let bad = [0xDEADBEEFu32, 0x0001_0300, 0, 4, 0];
        assert!(matches!(
            translate_spirv_to_ptx(&bad, &mut out),
            Err(PtxTranslateError::InvalidSpirv(SpirvError::BadMagic(_)))
        ));

        // Non-compute (Vertex = 0)
        let vertex_spv = [
            SPIRV_MAGIC,
            0x0001_0300,
            0,
            4,
            0,
            (5 << 16) | 15,
            0, // Vertex
            1,
            u32::from_le_bytes(*b"main"),
            0,
        ];
        assert_eq!(
            translate_spirv_to_ptx(&vertex_spv, &mut out),
            Err(PtxTranslateError::NotComputeShader)
        );

        // Header-only GLCompute without OpFunction body
        let stub = sample_valid_spirv_1_3();
        assert_eq!(
            translate_spirv_to_ptx(&stub, &mut out),
            Err(PtxTranslateError::MissingEntryFunction)
        );
    }

    #[test]
    fn test_31_spirv_to_ptx_ffi_export_and_small_buffer() {
        use crate::ffi::gcl_vk_translate_spirv_to_ptx;
        use crate::spirv_to_ptx::GclPtxMeta;
        use crate::types::VK_ERROR_OUT_OF_HOST_MEMORY;

        let spv = sample_vec_add_f32_spirv();
        let mut tiny = [0u8; 16];
        let mut out_len = 0usize;
        let mut meta = GclPtxMeta::empty();
        let rc_small = unsafe {
            gcl_vk_translate_spirv_to_ptx(
                spv.as_ptr(),
                spv.len(),
                tiny.as_mut_ptr(),
                tiny.len(),
                &mut out_len,
                &mut meta,
            )
        };
        assert_eq!(rc_small, VK_ERROR_OUT_OF_HOST_MEMORY);

        let mut ptx = [0u8; 4096];
        let rc_ok = unsafe {
            gcl_vk_translate_spirv_to_ptx(
                spv.as_ptr(),
                spv.len(),
                ptx.as_mut_ptr(),
                ptx.len(),
                &mut out_len,
                &mut meta,
            )
        };
        assert_eq!(rc_ok, VK_SUCCESS);
        assert!(out_len > 100);
        assert_eq!(meta.binding_count, 3);
    }

    #[test]
    fn test_32_descriptor_set_lifecycle_and_binding_table() {
        use crate::state::DescriptorBindingDesc;

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let mut buf_a = 0u64;
        let mut buf_b = 0u64;
        let mut buf_c = 0u64;
        assert_eq!(st.create_buffer(dev, 1024, 0x80, &mut buf_a), VK_SUCCESS);
        assert_eq!(st.create_buffer(dev, 1024, 0x80, &mut buf_b), VK_SUCCESS);
        assert_eq!(st.create_buffer(dev, 1024, 0x80, &mut buf_c), VK_SUCCESS);

        let bindings = [
            DescriptorBindingDesc { binding: 0, descriptor_type: 7, descriptor_count: 1, stage_flags: 0x20 },
            DescriptorBindingDesc { binding: 1, descriptor_type: 7, descriptor_count: 1, stage_flags: 0x20 },
            DescriptorBindingDesc { binding: 2, descriptor_type: 7, descriptor_count: 1, stage_flags: 0x20 },
        ];
        let mut dsl = 0u64;
        assert_eq!(
            st.create_descriptor_set_layout(dev, 3, bindings.as_ptr(), &mut dsl),
            VK_SUCCESS
        );
        let mut dpool = 0u64;
        assert_eq!(st.create_descriptor_pool(dev, 4, &mut dpool), VK_SUCCESS);
        let mut dset = 0u64;
        assert_eq!(
            st.allocate_descriptor_sets(dev, dpool, 1, &dsl, &mut dset),
            VK_SUCCESS
        );

        assert_eq!(st.update_descriptor_set_buffer(dev, dset, 0, buf_a, 0, 1024), VK_SUCCESS);
        assert_eq!(st.update_descriptor_set_buffer(dev, dset, 1, buf_b, 0, 1024), VK_SUCCESS);
        assert_eq!(st.update_descriptor_set_buffer(dev, dset, 2, buf_c, 0, 1024), VK_SUCCESS);

        let mut got_buf = 0u64;
        let mut got_off = 99u64;
        let mut got_rng = 0u64;
        assert_eq!(
            st.get_descriptor_set_buffer(dev, dset, 1, &mut got_buf, &mut got_off, &mut got_rng),
            VK_SUCCESS
        );
        assert_eq!(got_buf, buf_b);
        assert_eq!(got_off, 0);
        assert_eq!(got_rng, 1024);

        let mut cpool = 0u64;
        assert_eq!(st.create_command_pool(dev, 0, &mut cpool), VK_SUCCESS);
        let mut cmd: *mut c_void = ptr::null_mut();
        assert_eq!(st.allocate_command_buffers(dev, cpool, 1, &mut cmd), VK_SUCCESS);
        assert_eq!(st.begin_command_buffer(cmd), VK_SUCCESS);
        assert_eq!(
            st.cmd_bind_descriptor_sets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, 0, 0, 1, &dset),
            VK_SUCCESS
        );
        assert_eq!(st.end_command_buffer(cmd), VK_SUCCESS);

        st.destroy_descriptor_pool(dev, dpool);
        st.destroy_descriptor_set_layout(dev, dsl);
    }

    #[test]
    fn test_33_descriptor_set_dispatch_proc_lookup() {
        assert_eq!(
            lookup_device_proc(b"vkCreateDescriptorSetLayout"),
            Some(VkProcId::CreateDescriptorSetLayout)
        );
        assert_eq!(
            lookup_device_proc(b"vkDestroyDescriptorSetLayout"),
            Some(VkProcId::DestroyDescriptorSetLayout)
        );
        assert_eq!(
            lookup_device_proc(b"vkCreateDescriptorPool"),
            Some(VkProcId::CreateDescriptorPool)
        );
        assert_eq!(
            lookup_device_proc(b"vkDestroyDescriptorPool"),
            Some(VkProcId::DestroyDescriptorPool)
        );
        assert_eq!(
            lookup_device_proc(b"vkAllocateDescriptorSets"),
            Some(VkProcId::AllocateDescriptorSets)
        );
        assert_eq!(
            lookup_device_proc(b"vkUpdateDescriptorSets"),
            Some(VkProcId::UpdateDescriptorSets)
        );
        assert_eq!(
            lookup_device_proc(b"vkCmdBindDescriptorSets"),
            Some(VkProcId::CmdBindDescriptorSets)
        );
    }

    #[test]
    fn test_34_spirv_to_ptx_2d_global_invocation_push_constants_and_fclamp() {
        use crate::spirv_to_ptx::translate_spirv_to_ptx;

        // out[y * width + x] = clamp(in[y * width + x] * gain + bias, 0.0, 1.0)
        // PushConstants { u32 width; f32 gain; f32 bias; }
        let mut w = Vec::new();
        w.extend_from_slice(&[SPIRV_MAGIC, 0x0001_0300, 0x000D_0001, 64, 0]);
        w.extend_from_slice(&[(2 << 16) | 17, 1]); // OpCapability Shader
        // %40 = OpExtInstImport "GLSL.std.450"
        w.extend_from_slice(&[
            (6 << 16) | 11,
            40,
            u32::from_le_bytes(*b"GLSL"),
            u32::from_le_bytes(*b".std"),
            u32::from_le_bytes(*b".450"),
            0,
        ]);
        w.extend_from_slice(&[(3 << 16) | 14, 0, 1]); // OpMemoryModel Logical GLSL450
        w.extend_from_slice(&[
            (7 << 16) | 15,
            5,
            1,
            u32::from_le_bytes(*b"img_"),
            u32::from_le_bytes(*b"filt"),
            u32::from_le_bytes(*b"er\0\0"),
            14,
        ]);
        w.extend_from_slice(&[(6 << 16) | 16, 1, 17, 16, 16, 1]); // LocalSize(16, 16, 1)
        // Decorations
        w.extend_from_slice(&[(4 << 16) | 71, 5, 6, 4]); // %5 ArrayStride 4
        w.extend_from_slice(&[(3 << 16) | 71, 6, 2]); // %6 Block
        w.extend_from_slice(&[(5 << 16) | 72, 6, 0, 35, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 8, 34, 0]); // %8 set=0
        w.extend_from_slice(&[(4 << 16) | 71, 8, 33, 0]); // %8 binding=0 (in)
        w.extend_from_slice(&[(4 << 16) | 71, 9, 34, 0]); // %9 set=0
        w.extend_from_slice(&[(4 << 16) | 71, 9, 33, 1]); // %9 binding=1 (out)
        w.extend_from_slice(&[(4 << 16) | 71, 14, 11, 28]); // %14 GlobalInvocationId
        w.extend_from_slice(&[(3 << 16) | 71, 20, 2]); // %20 PushConstant struct Block
        w.extend_from_slice(&[(5 << 16) | 72, 20, 0, 35, 0]); // width @ 0
        w.extend_from_slice(&[(5 << 16) | 72, 20, 1, 35, 4]); // gain  @ 4
        w.extend_from_slice(&[(5 << 16) | 72, 20, 2, 35, 8]); // bias  @ 8
        // Types
        w.extend_from_slice(&[(2 << 16) | 19, 2]); // %2 void
        w.extend_from_slice(&[(3 << 16) | 33, 3, 2]); // %3 fn()
        w.extend_from_slice(&[(3 << 16) | 22, 4, 32]); // %4 f32
        w.extend_from_slice(&[(3 << 16) | 29, 5, 4]); // %5 []f32
        w.extend_from_slice(&[(3 << 16) | 30, 6, 5]); // %6 struct { []f32 }
        w.extend_from_slice(&[(4 << 16) | 32, 7, 12, 6]); // %7 ptr StorageBuffer %6
        w.extend_from_slice(&[(4 << 16) | 59, 7, 8, 12]); // %8 in_buf
        w.extend_from_slice(&[(4 << 16) | 59, 7, 9, 12]); // %9 out_buf
        w.extend_from_slice(&[(4 << 16) | 21, 11, 32, 0]); // %11 u32
        w.extend_from_slice(&[(4 << 16) | 23, 12, 11, 3]); // %12 uvec3
        w.extend_from_slice(&[(4 << 16) | 32, 13, 1, 12]); // %13 ptr Input uvec3
        w.extend_from_slice(&[(4 << 16) | 59, 13, 14, 1]); // %14 GID
        w.extend_from_slice(&[(4 << 16) | 43, 11, 15, 0]); // %15 = 0u
        w.extend_from_slice(&[(4 << 16) | 43, 11, 16, 1]); // %16 = 1u
        w.extend_from_slice(&[(4 << 16) | 43, 11, 17, 2]); // %17 = 2u
        w.extend_from_slice(&[(4 << 16) | 32, 18, 1, 11]); // %18 ptr Input u32
        w.extend_from_slice(&[(4 << 16) | 32, 19, 12, 4]); // %19 ptr StorageBuffer f32
        // PushConstant types & var
        w.extend_from_slice(&[(5 << 16) | 30, 20, 11, 4, 4]); // %20 = struct { u32, f32, f32 }
        w.extend_from_slice(&[(4 << 16) | 32, 21, 9, 20]); // %21 = ptr PushConstant %20
        w.extend_from_slice(&[(4 << 16) | 59, 21, 22, 9]); // %22 = OpVariable PushConstant
        w.extend_from_slice(&[(4 << 16) | 32, 23, 9, 11]); // %23 = ptr PushConstant u32
        w.extend_from_slice(&[(4 << 16) | 32, 24, 9, 4]); // %24 = ptr PushConstant f32
        w.extend_from_slice(&[(4 << 16) | 43, 4, 25, 0.0f32.to_bits()]); // %25 = 0.0f
        w.extend_from_slice(&[(4 << 16) | 43, 4, 26, 1.0f32.to_bits()]); // %26 = 1.0f
        // Entry function %1
        w.extend_from_slice(&[(5 << 16) | 54, 2, 1, 0, 3]);
        w.extend_from_slice(&[(2 << 16) | 248, 30]);
        w.extend_from_slice(&[(5 << 16) | 65, 18, 31, 14, 15]); // &gid.x
        w.extend_from_slice(&[(4 << 16) | 61, 11, 32, 31]); // %32 = gid.x
        w.extend_from_slice(&[(5 << 16) | 65, 18, 33, 14, 16]); // &gid.y
        w.extend_from_slice(&[(4 << 16) | 61, 11, 34, 33]); // %34 = gid.y
        w.extend_from_slice(&[(5 << 16) | 65, 23, 35, 22, 15]); // &pc.width
        w.extend_from_slice(&[(4 << 16) | 61, 11, 36, 35]); // %36 = width
        w.extend_from_slice(&[(5 << 16) | 132, 11, 37, 34, 36]); // %37 = y * width
        w.extend_from_slice(&[(5 << 16) | 128, 11, 38, 37, 32]); // %38 = y * width + x
        w.extend_from_slice(&[(6 << 16) | 65, 19, 39, 8, 15, 38]); // &in[idx]
        w.extend_from_slice(&[(4 << 16) | 61, 4, 41, 39]); // %41 = in[idx]
        w.extend_from_slice(&[(5 << 16) | 65, 24, 42, 22, 16]); // &pc.gain
        w.extend_from_slice(&[(4 << 16) | 61, 4, 43, 42]); // %43 = gain
        w.extend_from_slice(&[(5 << 16) | 65, 24, 44, 22, 17]); // &pc.bias
        w.extend_from_slice(&[(4 << 16) | 61, 4, 45, 44]); // %45 = bias
        w.extend_from_slice(&[(5 << 16) | 133, 4, 46, 41, 43]); // %46 = in * gain
        w.extend_from_slice(&[(5 << 16) | 129, 4, 47, 46, 45]); // %47 = in * gain + bias
        w.extend_from_slice(&[(8 << 16) | 12, 4, 48, 40, 43, 47, 25, 26]); // FClamp(%47, 0.0, 1.0)
        w.extend_from_slice(&[(6 << 16) | 65, 19, 49, 9, 15, 38]); // &out[idx]
        w.extend_from_slice(&[(3 << 16) | 62, 49, 48]); // out[idx] = %48
        w.extend_from_slice(&[(1 << 16) | 253]);
        w.extend_from_slice(&[(1 << 16) | 56]);

        let mut ptx_buf = [0u8; 8192];
        let (len, meta) = translate_spirv_to_ptx(&w, &mut ptx_buf).expect("translate 2D image filter");
        assert_eq!(meta.local_size, [16, 16, 1]);
        assert_eq!(meta.binding_count, 2);
        assert_eq!(meta.has_push_constants, 1);
        assert_eq!(meta.push_constant_size, 12);
        assert_eq!(&meta.entry_name[..11], b"img_filter\0");

        let ptx = core::str::from_utf8(&ptx_buf[..len]).unwrap();
        assert!(ptx.contains(".param .u64 p_pc"));
        assert!(ptx.contains("mad.lo.u32 %r8, %r5, %r6, %r7;"));
        assert!(ptx.contains("mad.lo.u32 %r12, %r9, %r10, %r11;"));
        assert!(ptx.contains("ld.param.u64 %rd2, [p_pc];"));
        assert!(ptx.contains("ld.global.u32 %r13, [%rd2];"));
        assert!(ptx.contains("ld.global.f32 %f1, [%rd2+4];"));
        assert!(ptx.contains("ld.global.f32 %f2, [%rd2+8];"));
        assert!(ptx.contains("mul.rn.f32"));
        assert!(ptx.contains("add.f32"));
        assert!(ptx.contains("max.f32"));
        assert!(ptx.contains("min.f32"));
    }

    #[test]
    fn test_35_spirv_to_ptx_glsl_std450_math_ops() {
        use crate::spirv_to_ptx::translate_spirv_to_ptx;

        // Exercises GLSL.std.450 FAbs(4), Sqrt(31), FMin(37), FMax(40), Fma(50), plus NumWorkgroups
        let mut w = Vec::new();
        w.extend_from_slice(&[SPIRV_MAGIC, 0x0001_0300, 0, 64, 0]);
        w.extend_from_slice(&[(2 << 16) | 17, 1]);
        w.extend_from_slice(&[
            (6 << 16) | 11,
            40,
            u32::from_le_bytes(*b"GLSL"),
            u32::from_le_bytes(*b".std"),
            u32::from_le_bytes(*b".450"),
            0,
        ]);
        w.extend_from_slice(&[(3 << 16) | 14, 0, 1]);
        w.extend_from_slice(&[
            (7 << 16) | 15,
            5,
            1,
            u32::from_le_bytes(*b"math"),
            u32::from_le_bytes(*b"_ops"),
            0,
            14,
        ]);
        w.extend_from_slice(&[(6 << 16) | 16, 1, 17, 8, 8, 1]);
        w.extend_from_slice(&[(4 << 16) | 71, 8, 34, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 8, 33, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 9, 34, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 9, 33, 1]);
        w.extend_from_slice(&[(4 << 16) | 71, 14, 11, 28]); // GlobalInvocationId
        w.extend_from_slice(&[(4 << 16) | 71, 20, 11, 24]); // NumWorkgroups
        w.extend_from_slice(&[(2 << 16) | 19, 2]);
        w.extend_from_slice(&[(3 << 16) | 33, 3, 2]);
        w.extend_from_slice(&[(3 << 16) | 22, 4, 32]); // f32
        w.extend_from_slice(&[(3 << 16) | 29, 5, 4]);
        w.extend_from_slice(&[(3 << 16) | 30, 6, 5]);
        w.extend_from_slice(&[(4 << 16) | 32, 7, 12, 6]);
        w.extend_from_slice(&[(4 << 16) | 59, 7, 8, 12]);
        w.extend_from_slice(&[(4 << 16) | 59, 7, 9, 12]);
        w.extend_from_slice(&[(4 << 16) | 21, 11, 32, 0]); // u32
        w.extend_from_slice(&[(4 << 16) | 23, 12, 11, 3]); // uvec3
        w.extend_from_slice(&[(4 << 16) | 32, 13, 1, 12]);
        w.extend_from_slice(&[(4 << 16) | 59, 13, 14, 1]); // GID
        w.extend_from_slice(&[(4 << 16) | 59, 13, 20, 1]); // NumWorkgroups
        w.extend_from_slice(&[(4 << 16) | 43, 11, 15, 0]);
        w.extend_from_slice(&[(4 << 16) | 43, 4, 16, 2.0f32.to_bits()]);
        w.extend_from_slice(&[(4 << 16) | 43, 4, 17, 0.5f32.to_bits()]);
        w.extend_from_slice(&[(4 << 16) | 32, 19, 12, 4]);
        w.extend_from_slice(&[(5 << 16) | 54, 2, 1, 0, 3]);
        w.extend_from_slice(&[(2 << 16) | 248, 30]);
        w.extend_from_slice(&[(4 << 16) | 61, 12, 31, 14]); // load GID
        w.extend_from_slice(&[(5 << 16) | 81, 11, 32, 31, 0]); // gid.x
        w.extend_from_slice(&[(4 << 16) | 61, 12, 33, 20]); // load NumWorkgroups
        w.extend_from_slice(&[(5 << 16) | 81, 11, 34, 33, 0]); // num_wg.x
        w.extend_from_slice(&[(5 << 16) | 128, 11, 35, 32, 34]); // gid.x + num_wg.x
        w.extend_from_slice(&[(6 << 16) | 65, 19, 36, 8, 15, 35]);
        w.extend_from_slice(&[(4 << 16) | 61, 4, 37, 36]); // x = in[idx]
        w.extend_from_slice(&[(6 << 16) | 12, 4, 38, 40, 4, 37]); // FAbs(x)
        w.extend_from_slice(&[(6 << 16) | 12, 4, 39, 40, 31, 38]); // Sqrt(|x|)
        w.extend_from_slice(&[(7 << 16) | 12, 4, 41, 40, 37, 39, 16]); // FMin(sqrt, 2.0)
        w.extend_from_slice(&[(7 << 16) | 12, 4, 42, 40, 40, 41, 17]); // FMax(..., 0.5)
        w.extend_from_slice(&[(8 << 16) | 12, 4, 43, 40, 50, 42, 16, 17]); // Fma(..., 2.0, 0.5)
        w.extend_from_slice(&[(6 << 16) | 65, 19, 44, 9, 15, 32]);
        w.extend_from_slice(&[(3 << 16) | 62, 44, 43]);
        w.extend_from_slice(&[(1 << 16) | 253]);
        w.extend_from_slice(&[(1 << 16) | 56]);

        let mut ptx_buf = [0u8; 8192];
        let (len, _) = translate_spirv_to_ptx(&w, &mut ptx_buf).expect("translate GLSL.std.450");
        let ptx = core::str::from_utf8(&ptx_buf[..len]).unwrap();
        assert!(ptx.contains("%nctaid.x"));
        assert!(ptx.contains("abs.f32"));
        assert!(ptx.contains("sqrt.rn.f32"));
        assert!(ptx.contains("min.f32"));
        assert!(ptx.contains("max.f32"));
        assert!(ptx.contains("fma.rn.f32"));
    }

    #[test]
    fn test_36_spirv_to_ptx_alu_div_neg_cmp_select_and_converts() {
        use crate::spirv_to_ptx::translate_spirv_to_ptx;

        // Exercises OpFDiv(136), OpFNegate(127), OpFOrdLessThan(184), OpFOrdGreaterThan(186),
        // OpSelect(169), OpConvertUToF(112), OpConvertFToU(109)
        let mut w = Vec::new();
        w.extend_from_slice(&[SPIRV_MAGIC, 0x0001_0300, 0, 64, 0]);
        w.extend_from_slice(&[(2 << 16) | 17, 1]);
        w.extend_from_slice(&[(3 << 16) | 14, 0, 1]);
        w.extend_from_slice(&[
            (6 << 16) | 15,
            5,
            1,
            u32::from_le_bytes(*b"alu_"),
            u32::from_le_bytes(*b"op\0\0"),
            14,
        ]);
        w.extend_from_slice(&[(6 << 16) | 16, 1, 17, 32, 1, 1]);
        w.extend_from_slice(&[(4 << 16) | 71, 8, 34, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 8, 33, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 9, 34, 0]);
        w.extend_from_slice(&[(4 << 16) | 71, 9, 33, 1]);
        w.extend_from_slice(&[(4 << 16) | 71, 14, 11, 28]);
        w.extend_from_slice(&[(2 << 16) | 19, 2]);
        w.extend_from_slice(&[(3 << 16) | 33, 3, 2]);
        w.extend_from_slice(&[(3 << 16) | 22, 4, 32]); // f32
        w.extend_from_slice(&[(3 << 16) | 29, 5, 4]);
        w.extend_from_slice(&[(3 << 16) | 30, 6, 5]);
        w.extend_from_slice(&[(4 << 16) | 32, 7, 12, 6]);
        w.extend_from_slice(&[(4 << 16) | 59, 7, 8, 12]);
        w.extend_from_slice(&[(4 << 16) | 21, 11, 32, 0]); // u32
        w.extend_from_slice(&[(3 << 16) | 29, 20, 11]); // []u32
        w.extend_from_slice(&[(3 << 16) | 30, 21, 20]); // struct { []u32 }
        w.extend_from_slice(&[(4 << 16) | 32, 22, 12, 21]);
        w.extend_from_slice(&[(4 << 16) | 59, 22, 9, 12]); // out u32 buf
        w.extend_from_slice(&[(2 << 16) | 20, 23]); // bool
        w.extend_from_slice(&[(4 << 16) | 23, 12, 11, 3]);
        w.extend_from_slice(&[(4 << 16) | 32, 13, 1, 12]);
        w.extend_from_slice(&[(4 << 16) | 59, 13, 14, 1]);
        w.extend_from_slice(&[(4 << 16) | 43, 11, 15, 0]);
        w.extend_from_slice(&[(4 << 16) | 43, 4, 16, 4.0f32.to_bits()]);
        w.extend_from_slice(&[(4 << 16) | 43, 4, 17, 0.0f32.to_bits()]);
        w.extend_from_slice(&[(4 << 16) | 32, 18, 1, 11]);
        w.extend_from_slice(&[(4 << 16) | 32, 19, 12, 4]);
        w.extend_from_slice(&[(4 << 16) | 32, 24, 12, 11]);
        w.extend_from_slice(&[(5 << 16) | 54, 2, 1, 0, 3]);
        w.extend_from_slice(&[(2 << 16) | 248, 30]);
        w.extend_from_slice(&[(5 << 16) | 65, 18, 31, 14, 15]);
        w.extend_from_slice(&[(4 << 16) | 61, 11, 32, 31]); // gid.x
        w.extend_from_slice(&[(4 << 16) | 112, 4, 33, 32]); // OpConvertUToF(gid.x)
        w.extend_from_slice(&[(5 << 16) | 136, 4, 34, 33, 16]); // OpFDiv(f, 4.0)
        w.extend_from_slice(&[(4 << 16) | 127, 4, 35, 34]); // OpFNegate
        w.extend_from_slice(&[(5 << 16) | 184, 23, 36, 35, 17]); // OpFOrdLessThan
        w.extend_from_slice(&[(5 << 16) | 186, 23, 37, 34, 17]); // OpFOrdGreaterThan
        w.extend_from_slice(&[(6 << 16) | 169, 4, 38, 36, 34, 35]); // OpSelect f32
        w.extend_from_slice(&[(6 << 16) | 169, 4, 39, 37, 38, 17]); // OpSelect f32
        w.extend_from_slice(&[(4 << 16) | 109, 11, 40, 39]); // OpConvertFToU
        w.extend_from_slice(&[(6 << 16) | 65, 24, 41, 9, 15, 32]);
        w.extend_from_slice(&[(3 << 16) | 62, 41, 40]);
        w.extend_from_slice(&[(1 << 16) | 253]);
        w.extend_from_slice(&[(1 << 16) | 56]);

        let mut ptx_buf = [0u8; 8192];
        let (len, _) = translate_spirv_to_ptx(&w, &mut ptx_buf).expect("translate ALU ops");
        let ptx = core::str::from_utf8(&ptx_buf[..len]).unwrap();
        assert!(ptx.contains("cvt.rn.f32.u32"));
        assert!(ptx.contains("div.rn.f32"));
        assert!(ptx.contains("neg.f32"));
        assert!(ptx.contains("setp.lt.f32"));
        assert!(ptx.contains("setp.gt.f32"));
        assert!(ptx.contains("selp.f32"));
        assert!(ptx.contains("cvt.rzi.u32.f32"));
    }

    #[test]
    fn test_37_cmd_push_constants_state_and_dispatch() {
        use crate::state::MAX_PUSH_CONSTANTS_SIZE;

        assert_eq!(ALL_PROCS.len(), VK_PROC_COUNT);
        assert_eq!(
            lookup_device_proc(b"vkCmdPushConstants"),
            Some(VkProcId::CmdPushConstants)
        );
        assert_eq!(
            lookup_instance_proc(true, b"vkCmdPushConstants"),
            Some(VkProcId::CmdPushConstants)
        );
        assert_eq!(lookup_instance_proc(false, b"vkCmdPushConstants"), None);

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);
        let mut layout = 0u64;
        assert_eq!(st.create_pipeline_layout(dev, &mut layout), VK_SUCCESS);
        let mut pool = 0u64;
        assert_eq!(st.create_command_pool(dev, 0, &mut pool), VK_SUCCESS);
        let mut cmd: *mut c_void = ptr::null_mut();
        assert_eq!(st.allocate_command_buffers(dev, pool, 1, &mut cmd), VK_SUCCESS);
        assert_eq!(st.begin_command_buffer(cmd), VK_SUCCESS);

        #[repr(C)]
        struct Pc {
            width: u32,
            gain: f32,
            bias: f32,
        }
        let pc = Pc {
            width: 32,
            gain: 1.5,
            bias: 0.1,
        };
        assert_eq!(
            st.cmd_push_constants(
                cmd,
                layout,
                0x20,
                0,
                core::mem::size_of::<Pc>() as u32,
                (&pc as *const Pc) as *const u8,
            ),
            VK_SUCCESS
        );
        // Out-of-bounds push constant range rejected
        assert_ne!(
            st.cmd_push_constants(
                cmd,
                layout,
                0x20,
                MAX_PUSH_CONSTANTS_SIZE as u32,
                4,
                (&pc as *const Pc) as *const u8,
            ),
            VK_SUCCESS
        );
        // Null pointer rejected when size > 0
        assert_ne!(st.cmd_push_constants(cmd, layout, 0x20, 0, 4, ptr::null()), VK_SUCCESS);
        assert_eq!(st.end_command_buffer(cmd), VK_SUCCESS);
        assert_eq!(st.cmd_buffers[0].push_constants_size, 12);
        assert_eq!(
            u32::from_le_bytes([
                st.cmd_buffers[0].push_constants[0],
                st.cmd_buffers[0].push_constants[1],
                st.cmd_buffers[0].push_constants[2],
                st.cmd_buffers[0].push_constants[3],
            ]),
            32
        );
    }

    #[test]
    fn test_38_graphics_dispatch_table_and_proc_scoping() {
        assert_eq!(ALL_PROCS.len(), VK_PROC_COUNT);
        let gfx_procs: &[(&[u8], VkProcId)] = &[
            (b"vkCreateImageView", VkProcId::CreateImageView),
            (b"vkDestroyImageView", VkProcId::DestroyImageView),
            (b"vkCreateRenderPass", VkProcId::CreateRenderPass),
            (b"vkDestroyRenderPass", VkProcId::DestroyRenderPass),
            (b"vkCreateFramebuffer", VkProcId::CreateFramebuffer),
            (b"vkDestroyFramebuffer", VkProcId::DestroyFramebuffer),
            (b"vkCreateGraphicsPipelines", VkProcId::CreateGraphicsPipelines),
            (b"vkCmdBeginRenderPass", VkProcId::CmdBeginRenderPass),
            (b"vkCmdBindVertexBuffers", VkProcId::CmdBindVertexBuffers),
            (b"vkCmdDraw", VkProcId::CmdDraw),
            (b"vkCmdEndRenderPass", VkProcId::CmdEndRenderPass),
        ];
        for &(name, id) in gfx_procs {
            assert_eq!(lookup_device_proc(name), Some(id));
            assert_eq!(lookup_instance_proc(true, name), Some(id));
            assert_eq!(lookup_instance_proc(false, name), None);
        }
    }

    #[test]
    fn test_39_image_view_render_pass_and_framebuffer_lifecycle() {
        use crate::types::{VK_ATTACHMENT_LOAD_OP_CLEAR, VK_FORMAT_R8G8B8A8_UNORM};

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let mut img = 0u64;
        assert_eq!(
            st.create_image(
                dev,
                1,
                VK_FORMAT_R8G8B8A8_UNORM,
                VkExtent3D { width: 64, height: 64, depth: 1 },
                1,
                1,
                0x10,
                &mut img,
            ),
            VK_SUCCESS
        );
        let mut view = 0u64;
        assert_eq!(st.create_image_view(dev, img, 1, VK_FORMAT_R8G8B8A8_UNORM, &mut view), VK_SUCCESS);
        assert_ne!(view, 0);

        let mut rp = 0u64;
        assert_eq!(
            st.create_render_pass(dev, 1, VK_FORMAT_R8G8B8A8_UNORM, VK_ATTACHMENT_LOAD_OP_CLEAR, 0, &mut rp),
            VK_SUCCESS
        );
        assert_ne!(rp, 0);

        let mut fb = 0u64;
        assert_eq!(st.create_framebuffer(dev, rp, 1, &view, 64, 64, 1, &mut fb), VK_SUCCESS);
        assert_ne!(fb, 0);

        // Zero-dimension framebuffer rejected
        let mut bad_fb = 0u64;
        assert_ne!(st.create_framebuffer(dev, rp, 1, &view, 0, 64, 1, &mut bad_fb), VK_SUCCESS);

        st.destroy_framebuffer(dev, fb);
        st.destroy_render_pass(dev, rp);
        st.destroy_image_view(dev, view);
        st.destroy_image(dev, img);
        // Stale image view rejected for framebuffer
        assert_ne!(st.create_framebuffer(dev, rp, 1, &view, 64, 64, 1, &mut bad_fb), VK_SUCCESS);
    }

    #[test]
    fn test_40_graphics_pipeline_lifecycle_and_validation() {
        use crate::types::{VK_ATTACHMENT_LOAD_OP_CLEAR, VK_FORMAT_R8G8B8A8_UNORM, VK_PIPELINE_BIND_POINT_GRAPHICS};

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);

        let spv = sample_valid_spirv_1_3();
        let mut vsh = 0u64;
        let mut fsh = 0u64;
        let mut layout = 0u64;
        let mut rp = 0u64;
        assert_eq!(st.create_shader_module(dev, spv.len() * 4, spv.as_ptr(), &mut vsh), VK_SUCCESS);
        assert_eq!(st.create_shader_module(dev, spv.len() * 4, spv.as_ptr(), &mut fsh), VK_SUCCESS);
        assert_eq!(st.create_pipeline_layout(dev, &mut layout), VK_SUCCESS);
        assert_eq!(
            st.create_render_pass(dev, 1, VK_FORMAT_R8G8B8A8_UNORM, VK_ATTACHMENT_LOAD_OP_CLEAR, 0, &mut rp),
            VK_SUCCESS
        );

        // Missing render pass rejected
        let mut bad_pipe = 0u64;
        assert_ne!(st.create_graphics_pipeline(dev, vsh, fsh, layout, 0, &mut bad_pipe), VK_SUCCESS);

        // Valid graphics pipeline succeeds
        let mut gpipe = 0u64;
        assert_eq!(st.create_graphics_pipeline(dev, vsh, fsh, layout, rp, &mut gpipe), VK_SUCCESS);
        assert_ne!(gpipe, 0);

        let mut pool = 0u64;
        assert_eq!(st.create_command_pool(dev, 0, &mut pool), VK_SUCCESS);
        let mut cmd: *mut c_void = ptr::null_mut();
        assert_eq!(st.allocate_command_buffers(dev, pool, 1, &mut cmd), VK_SUCCESS);
        assert_eq!(st.begin_command_buffer(cmd), VK_SUCCESS);
        assert_eq!(st.cmd_bind_pipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, gpipe), VK_SUCCESS);
        assert_eq!(st.cmd_buffers[0].bound_graphics_pipeline, gpipe);
        assert_eq!(st.end_command_buffer(cmd), VK_SUCCESS);

        st.destroy_pipeline(dev, gpipe);
        st.destroy_render_pass(dev, rp);
        st.destroy_pipeline_layout(dev, layout);
        st.destroy_shader_module(dev, fsh);
        st.destroy_shader_module(dev, vsh);
    }

    #[test]
    fn test_41_raster_clear_and_triangle_unit() {
        use crate::raster::{clear_rgba8_unorm, default_triangle_vertices, rasterize_triangle_rgba8};
        use crate::types::VK_FORMAT_R8G8B8A8_UNORM;

        let mut pixels = vec![0u8; 64 * 64 * 4];
        let cleared = clear_rgba8_unorm(&mut pixels, 64, 64, VK_FORMAT_R8G8B8A8_UNORM, [0.05, 0.10, 0.35, 1.0]);
        assert_eq!(cleared, 64 * 64);
        assert_eq!(&pixels[0..4], &[13, 26, 89, 255]);

        let tri = default_triangle_vertices();
        let shaded = rasterize_triangle_rgba8(&mut pixels, 64, 64, VK_FORMAT_R8G8B8A8_UNORM, tri[0], tri[1], tri[2]);
        assert!(shaded > 400, "expected triangle to cover >400 pixels, got {}", shaded);

        // Corner (0, 0) remains dark blue clear color
        assert_eq!(&pixels[0..4], &[13, 26, 89, 255]);
        // Center (32, 32) is inside triangle with interpolated RGBA
        let center_idx = (32 * 64 + 32) * 4;
        assert!(pixels[center_idx] > 100, "center R={}", pixels[center_idx]);
        assert!(pixels[center_idx + 1] > 50, "center G={}", pixels[center_idx + 1]);
        assert!(pixels[center_idx + 2] > 50, "center B={}", pixels[center_idx + 2]);
        assert_eq!(pixels[center_idx + 3], 255);
    }

    #[test]
    fn test_42_render_pass_begin_draw_end_submit_pixel_verification() {
        use crate::types::{VK_ATTACHMENT_LOAD_OP_CLEAR, VK_FORMAT_R8G8B8A8_UNORM, VK_PIPELINE_BIND_POINT_GRAPHICS};

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);
        let mut queue: *mut c_void = ptr::null_mut();
        assert_eq!(st.get_device_queue(dev, 0, 0, &mut queue), VK_SUCCESS);

        let mut backing = vec![0u8; 64 * 64 * 4];
        let mut img = 0u64;
        assert_eq!(
            st.create_image(
                dev,
                1,
                VK_FORMAT_R8G8B8A8_UNORM,
                VkExtent3D { width: 64, height: 64, depth: 1 },
                1,
                1,
                0x10,
                &mut img,
            ),
            VK_SUCCESS
        );
        let mut mem = 0u64;
        assert_eq!(
            st.allocate_memory(dev, backing.len() as u64, 1, backing.as_mut_ptr(), backing.len(), &mut mem),
            VK_SUCCESS
        );
        assert_eq!(st.bind_image_memory(dev, img, mem, 0), VK_SUCCESS);

        let mut view = 0u64;
        let mut rp = 0u64;
        let mut fb = 0u64;
        let mut layout = 0u64;
        let mut gpipe = 0u64;
        assert_eq!(st.create_image_view(dev, img, 1, VK_FORMAT_R8G8B8A8_UNORM, &mut view), VK_SUCCESS);
        assert_eq!(
            st.create_render_pass(dev, 1, VK_FORMAT_R8G8B8A8_UNORM, VK_ATTACHMENT_LOAD_OP_CLEAR, 0, &mut rp),
            VK_SUCCESS
        );
        assert_eq!(st.create_framebuffer(dev, rp, 1, &view, 64, 64, 1, &mut fb), VK_SUCCESS);
        assert_eq!(st.create_pipeline_layout(dev, &mut layout), VK_SUCCESS);
        assert_eq!(st.create_graphics_pipeline(dev, 0, 0, layout, rp, &mut gpipe), VK_SUCCESS);

        let mut pool = 0u64;
        assert_eq!(st.create_command_pool(dev, 0, &mut pool), VK_SUCCESS);
        let mut cmd: *mut c_void = ptr::null_mut();
        assert_eq!(st.allocate_command_buffers(dev, pool, 1, &mut cmd), VK_SUCCESS);
        assert_eq!(st.begin_command_buffer(cmd), VK_SUCCESS);

        // Draw outside render pass must be rejected
        assert_ne!(st.cmd_draw(cmd, 3, 1, 0, 0), VK_SUCCESS);

        let clear_blue = [0.05f32, 0.10f32, 0.35f32, 1.0f32];
        assert_eq!(st.cmd_begin_render_pass(cmd, rp, fb, true, clear_blue.as_ptr()), VK_SUCCESS);
        assert_eq!(st.cmd_bind_pipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, gpipe), VK_SUCCESS);
        assert_eq!(st.cmd_draw(cmd, 3, 1, 0, 0), VK_SUCCESS);
        assert_eq!(st.cmd_end_render_pass(cmd), VK_SUCCESS);
        assert_eq!(st.end_command_buffer(cmd), VK_SUCCESS);

        assert_eq!(st.queue_submit_batch(queue, 1, &cmd, 0, ptr::null(), 0), VK_SUCCESS);
        let stats = st.device_stats(dev).unwrap();
        assert_eq!(stats.render_pass_count, 1);
        assert_eq!(stats.draw_count, 1);

        // Verify background pixel (0,0) and (63,63)
        assert_eq!(&backing[0..4], &[13, 26, 89, 255]);
        let br = (63 * 64 + 63) * 4;
        assert_eq!(&backing[br..br + 4], &[13, 26, 89, 255]);

        // Verify rasterized center pixel (32,32)
        let center = (32 * 64 + 32) * 4;
        assert_ne!(&backing[center..center + 4], &[13, 26, 89, 255]);
        assert!(backing[center] > 100);
        assert_eq!(backing[center + 3], 255);
    }

    #[test]
    fn test_43_cmd_bind_vertex_buffers_custom_solid_green_triangle() {
        use crate::raster::RasterVertex;
        use crate::types::{VK_ATTACHMENT_LOAD_OP_CLEAR, VK_FORMAT_R8G8B8A8_UNORM};

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);
        let mut count = 1u32;
        let mut phys: *mut c_void = ptr::null_mut();
        let _ = st.enumerate_physical_devices(inst, &mut count, &mut phys);
        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_device(phys, &mut dev), VK_SUCCESS);
        let mut queue: *mut c_void = ptr::null_mut();
        assert_eq!(st.get_device_queue(dev, 0, 0, &mut queue), VK_SUCCESS);

        // 32x32 framebuffer (fits inside 4096-byte internal arena!)
        let mut img = 0u64;
        assert_eq!(
            st.create_image(
                dev,
                1,
                VK_FORMAT_R8G8B8A8_UNORM,
                VkExtent3D { width: 32, height: 32, depth: 1 },
                1,
                1,
                0x10,
                &mut img,
            ),
            VK_SUCCESS
        );
        let mut imem = 0u64;
        assert_eq!(st.allocate_memory(dev, 32 * 32 * 4, 1, ptr::null_mut(), 0, &mut imem), VK_SUCCESS);
        assert_eq!(st.bind_image_memory(dev, img, imem, 0), VK_SUCCESS);

        // Vertex buffer with a solid green fullscreen-ish triangle
        let verts = [
            RasterVertex { x: 0.0, y: -0.8, r: 0.0, g: 1.0, b: 0.0, a: 1.0 },
            RasterVertex { x: 0.8, y: 0.8, r: 0.0, g: 1.0, b: 0.0, a: 1.0 },
            RasterVertex { x: -0.8, y: 0.8, r: 0.0, g: 1.0, b: 0.0, a: 1.0 },
        ];
        let vbytes = core::mem::size_of_val(&verts) as u64;
        let mut vbuf = 0u64;
        let mut vmem = 0u64;
        assert_eq!(st.create_buffer(dev, vbytes, 0x80, &mut vbuf), VK_SUCCESS);
        assert_eq!(st.allocate_memory(dev, 256, 1, ptr::null_mut(), 0, &mut vmem), VK_SUCCESS);
        assert_eq!(st.bind_buffer_memory(dev, vbuf, vmem, 0), VK_SUCCESS);
        let mut p_v: *mut c_void = ptr::null_mut();
        assert_eq!(st.map_memory(dev, vmem, 0, vbytes, &mut p_v), VK_SUCCESS);
        unsafe {
            core::ptr::copy_nonoverlapping(verts.as_ptr() as *const u8, p_v as *mut u8, vbytes as usize);
        }
        assert_eq!(st.unmap_memory(dev, vmem), VK_SUCCESS);

        let mut view = 0u64;
        let mut rp = 0u64;
        let mut fb = 0u64;
        assert_eq!(st.create_image_view(dev, img, 1, VK_FORMAT_R8G8B8A8_UNORM, &mut view), VK_SUCCESS);
        assert_eq!(
            st.create_render_pass(dev, 1, VK_FORMAT_R8G8B8A8_UNORM, VK_ATTACHMENT_LOAD_OP_CLEAR, 0, &mut rp),
            VK_SUCCESS
        );
        assert_eq!(st.create_framebuffer(dev, rp, 1, &view, 32, 32, 1, &mut fb), VK_SUCCESS);

        let mut pool = 0u64;
        assert_eq!(st.create_command_pool(dev, 0, &mut pool), VK_SUCCESS);
        let mut cmd: *mut c_void = ptr::null_mut();
        assert_eq!(st.allocate_command_buffers(dev, pool, 1, &mut cmd), VK_SUCCESS);
        assert_eq!(st.begin_command_buffer(cmd), VK_SUCCESS);
        let clear_black = [0.0f32, 0.0f32, 0.0f32, 1.0f32];
        assert_eq!(st.cmd_begin_render_pass(cmd, rp, fb, true, clear_black.as_ptr()), VK_SUCCESS);
        let off0 = 0u64;
        assert_eq!(st.cmd_bind_vertex_buffers(cmd, 0, 1, &vbuf, &off0), VK_SUCCESS);
        assert_eq!(st.cmd_draw(cmd, 3, 1, 0, 0), VK_SUCCESS);
        assert_eq!(st.cmd_end_render_pass(cmd), VK_SUCCESS);
        assert_eq!(st.end_command_buffer(cmd), VK_SUCCESS);

        assert_eq!(st.queue_submit_batch(queue, 1, &cmd, 0, ptr::null(), 0), VK_SUCCESS);

        let mut p_img: *mut c_void = ptr::null_mut();
        assert_eq!(st.map_memory(dev, imem, 0, 32 * 32 * 4, &mut p_img), VK_SUCCESS);
        let px = unsafe { core::slice::from_raw_parts(p_img as *const u8, 32 * 32 * 4) };
        // Corner (0,0) is cleared black
        assert_eq!(&px[0..4], &[0, 0, 0, 255]);
        // Center (16,16) is solid green from custom vertex buffer
        let c = (16 * 32 + 16) * 4;
        assert_eq!(&px[c..c + 4], &[0, 255, 0, 255]);
        assert_eq!(st.unmap_memory(dev, imem), VK_SUCCESS);
    }

    #[test]
    fn test_44_physical_device_features_and_properties2_multi_vendor() {
        use crate::types::{
            VkPhysicalDeviceFeatures, VkPhysicalDeviceFeatures2,
            VkPhysicalDeviceMemoryProperties2, VkQueueFamilyProperties2,
        };

        let mut st = Box::new(VkState::new());
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!(st.create_instance(&mut inst), VK_SUCCESS);

        let mut count = 3u32;
        let mut devs = [ptr::null_mut::<c_void>(); 3];
        assert_eq!(
            st.enumerate_physical_devices(inst, &mut count, devs.as_mut_ptr()),
            VK_SUCCESS
        );
        assert_eq!(count, 3);

        // Verify NVIDIA, Intel Xe, and AMD GFX adapters all populate features & properties2
        for &phys in &devs {
            let mut feats = VkPhysicalDeviceFeatures::default();
            assert_eq!(st.get_physical_device_features(phys, &mut feats), VK_SUCCESS);
            assert!(feats.features.iter().all(|&v| v == 1));

            let mut feats2 = VkPhysicalDeviceFeatures2 {
                s_type: 0,
                p_next: ptr::null_mut(),
                features: VkPhysicalDeviceFeatures::default(),
            };
            assert_eq!(st.get_physical_device_features2(phys, &mut feats2), VK_SUCCESS);
            assert!(feats2.features.features.iter().all(|&v| v == 1));

            let mut mp2 = VkPhysicalDeviceMemoryProperties2 {
                s_type: 0,
                p_next: ptr::null_mut(),
                memory_properties: VkPhysicalDeviceMemoryProperties::default(),
            };
            assert_eq!(
                st.get_physical_device_memory_properties2(phys, &mut mp2),
                VK_SUCCESS
            );
            assert_eq!(mp2.memory_properties.memory_heap_count, 2);
            assert_eq!(mp2.memory_properties.memory_type_count, 4);

            let mut qcnt = 0u32;
            assert_eq!(
                st.get_physical_device_queue_family_properties2(phys, &mut qcnt, ptr::null_mut()),
                VK_SUCCESS
            );
            assert_eq!(qcnt, QUEUE_FAMILY_COUNT as u32);
            let mut qprops2 = [VkQueueFamilyProperties2 {
                s_type: 0,
                p_next: ptr::null_mut(),
                queue_family_properties: VkQueueFamilyProperties::default(),
            }; QUEUE_FAMILY_COUNT];
            assert_eq!(
                st.get_physical_device_queue_family_properties2(
                    phys,
                    &mut qcnt,
                    qprops2.as_mut_ptr()
                ),
                VK_SUCCESS
            );
            assert_eq!(qcnt, QUEUE_FAMILY_COUNT as u32);
            assert_ne!(
                qprops2[0].queue_family_properties.queue_flags & VK_QUEUE_GRAPHICS_BIT,
                0
            );
        }

        // Invalid handle / null checks
        let mut feats = VkPhysicalDeviceFeatures::default();
        assert_eq!(
            st.get_physical_device_features(ptr::null(), &mut feats),
            VK_ERROR_INITIALIZATION_FAILED
        );
        assert_eq!(
            st.get_physical_device_features(devs[0], ptr::null_mut()),
            VK_ERROR_INITIALIZATION_FAILED
        );
        st.destroy_instance(inst);
    }

    #[test]
    fn test_45_cuda_backend_vram_copy_and_lifecycle() {
        use crate::cuda_backend::{CuContext, CuDevicePtr, GclCudaVtable, GlobalCudaState};
        use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

        static MOCK_NEXT_DPTR: AtomicU64 = AtomicU64::new(0x1000_0000);
        static MOCK_FREE_CNT: AtomicUsize = AtomicUsize::new(0);
        static MOCK_HTOD_CNT: AtomicUsize = AtomicUsize::new(0);
        static MOCK_DTOD_CNT: AtomicUsize = AtomicUsize::new(0);
        static MOCK_DTOH_CNT: AtomicUsize = AtomicUsize::new(0);
        static MOCK_SYNC_CNT: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn mock_ctx_set(_ctx: CuContext) -> i32 {
            0
        }
        unsafe extern "C" fn mock_ctx_get(out: *mut CuContext) -> i32 {
            unsafe { *out = 0xCAFE as CuContext };
            0
        }
        unsafe extern "C" fn mock_ctx_sync() -> i32 {
            MOCK_SYNC_CNT.fetch_add(1, Ordering::Relaxed);
            0
        }
        unsafe extern "C" fn mock_mem_alloc(out: *mut CuDevicePtr, sz: usize) -> i32 {
            let p = MOCK_NEXT_DPTR.fetch_add((sz as u64).max(256), Ordering::Relaxed);
            unsafe { *out = p };
            0
        }
        unsafe extern "C" fn mock_mem_free(_p: CuDevicePtr) -> i32 {
            MOCK_FREE_CNT.fetch_add(1, Ordering::Relaxed);
            0
        }
        unsafe extern "C" fn mock_htod(_dst: CuDevicePtr, _src: *const c_void, _sz: usize) -> i32 {
            MOCK_HTOD_CNT.fetch_add(1, Ordering::Relaxed);
            0
        }
        unsafe extern "C" fn mock_dtoh(dst: *mut c_void, _src: CuDevicePtr, sz: usize) -> i32 {
            MOCK_DTOH_CNT.fetch_add(1, Ordering::Relaxed);
            unsafe { ptr::write_bytes(dst as *mut u8, 0x5A, sz) };
            0
        }
        unsafe extern "C" fn mock_dtod(_dst: CuDevicePtr, _src: CuDevicePtr, _sz: usize) -> i32 {
            MOCK_DTOD_CNT.fetch_add(1, Ordering::Relaxed);
            0
        }

        static TEST_CUDA: GlobalCudaState = GlobalCudaState::new();
        let cuda = &TEST_CUDA;
        let vt = GclCudaVtable {
            dev: 0,
            ctx: 0xCAFE as CuContext,
            f_ctx_set_current: Some(mock_ctx_set),
            f_ctx_get_current: Some(mock_ctx_get),
            f_ctx_sync: Some(mock_ctx_sync),
            f_mem_alloc: Some(mock_mem_alloc),
            f_mem_free: Some(mock_mem_free),
            f_memcpy_htod: Some(mock_htod),
            f_memcpy_dtoh: Some(mock_dtoh),
            f_memcpy_dtod: Some(mock_dtod),
            f_mod_load_data: None,
            f_mod_unload: None,
            f_mod_get_func: None,
            f_launch_kernel: None,
        };
        assert!(cuda.init(&vt));

        let dev = 0xDEAD_BEEF as *const c_void;
        let cmd = 0x1111_2222 as *mut c_void;
        let mut host_src = [0x11u8; 256];
        let mut host_dst = [0x00u8; 256];

        // Allocate 2 DEVICE_LOCAL memories (type 0) + 2 HOST memories (type 1, not VRAM-backed)
        cuda.on_allocate_memory(dev, 1, 256, 0);
        cuda.on_allocate_memory(dev, 2, 256, 0);
        cuda.on_allocate_memory(dev, 3, 256, 1);
        cuda.on_allocate_memory(dev, 4, 256, 1);
        assert_eq!(cuda.stats().vram_alloc_count, 2);

        // Bind buffers: 10->mem3 (host), 11->mem1 (vram), 12->mem2 (vram), 13->mem4 (host)
        cuda.on_bind_buffer_memory(dev, 10, 3, 0);
        cuda.on_bind_buffer_memory(dev, 11, 1, 0);
        cuda.on_bind_buffer_memory(dev, 12, 2, 0);
        cuda.on_bind_buffer_memory(dev, 13, 4, 0);

        cuda.on_allocate_command_buffers(dev, 1, &cmd);
        cuda.on_begin_command_buffer(cmd);
        let r = VkBufferCopy {
            src_offset: 0,
            dst_offset: 0,
            size: 128,
        };
        cuda.on_cmd_copy_buffer(cmd, 10, 11, 1, &r); // HtoD
        cuda.on_cmd_copy_buffer(cmd, 11, 12, 1, &r); // DtoD
        cuda.on_cmd_copy_buffer(cmd, 12, 13, 1, &r); // DtoH

        cuda.execute_cb_with(
            cmd,
            |_d, _s, _b| None,
            |_d, mem| match mem {
                3 => Some((host_src.as_mut_ptr(), host_src.len())),
                4 => Some((host_dst.as_mut_ptr(), host_dst.len())),
                _ => None,
            },
        );
        cuda.on_wait_idle();

        let st = cuda.stats();
        assert_eq!(st.cuda_active, 1);
        assert_eq!(st.vram_alloc_count, 2);
        assert_eq!(st.htod_count, 1);
        assert_eq!(st.dtod_count, 1);
        assert_eq!(st.dtoh_count, 1);
        assert_eq!(st.sync_count, 1);
        assert_eq!(&host_dst[..128], &[0x5Au8; 128]);
        assert_eq!(&host_dst[128..], &[0x00u8; 128]);

        // Destroy device frees both VRAM allocations
        let before_free = MOCK_FREE_CNT.load(Ordering::Relaxed);
        cuda.on_destroy_device(dev);
        assert_eq!(MOCK_FREE_CNT.load(Ordering::Relaxed) - before_free, 2);
    }

    #[test]
    fn test_rt_01_multi_vendor_hw_caps() {
        use crate::rt_pipeline::{RtArchKind, RtHardwareCaps};

        // NVIDIA Turing (Gen 1) -> Ampere (Gen 2) -> Ada (Gen 3) -> Blackwell (Gen 4)
        let turing = RtHardwareCaps::for_adapter(VENDOR_ID_NVIDIA, 0x1E04);
        assert_eq!(turing.arch, RtArchKind::NvidiaTuringRtGen1);
        assert_eq!(turing.rt_core_gen, 1);
        assert_eq!(turing.shader_group_handle_size, 32);
        assert_eq!(turing.max_ray_recursion_depth, 31);
        assert_eq!(turing.min_acceleration_structure_scratch_offset_alignment, 128);
        assert_eq!(turing.supports_opacity_micromap, 0);

        let ampere = RtHardwareCaps::for_adapter(VENDOR_ID_NVIDIA, 0x2204);
        assert_eq!(ampere.arch, RtArchKind::NvidiaAmpereRtGen2);
        assert_eq!(ampere.rt_core_gen, 2);

        let ada = RtHardwareCaps::for_adapter(VENDOR_ID_NVIDIA, 0x2684);
        assert_eq!(ada.arch, RtArchKind::NvidiaAdaRtGen3);
        assert_eq!(ada.rt_core_gen, 3);
        assert_eq!(ada.supports_opacity_micromap, 1);
        assert_eq!(ada.supports_shader_execution_reordering, 1);

        let blackwell = RtHardwareCaps::for_adapter(VENDOR_ID_NVIDIA, 0x2900);
        assert_eq!(blackwell.arch, RtArchKind::NvidiaBlackwellRtGen4);
        assert_eq!(blackwell.rt_core_gen, 4);
        assert_eq!(blackwell.supports_linear_swept_spheres, 1);

        // AMD RDNA2..4 Ray Accelerators
        let rdna2 = RtHardwareCaps::for_adapter(VENDOR_ID_AMD, 0x73BF);
        assert_eq!(rdna2.arch, RtArchKind::AmdRdna2RaGen1);
        assert_eq!(rdna2.rt_core_gen, 1);

        let rdna3 = RtHardwareCaps::for_adapter(VENDOR_ID_AMD, 0x744C);
        assert_eq!(rdna3.arch, RtArchKind::AmdRdna3RaGen2);
        assert_eq!(rdna3.rt_core_gen, 2);

        let rdna4 = RtHardwareCaps::for_adapter(VENDOR_ID_AMD, 0x7550);
        assert_eq!(rdna4.arch, RtArchKind::AmdRdna4RaGen3);
        assert_eq!(rdna4.rt_core_gen, 3);
        assert_eq!(rdna4.supports_opacity_micromap, 1);

        // Intel Xe / Xe2 RTU
        let xe1 = RtHardwareCaps::for_adapter(VENDOR_ID_INTEL, 0x56A0);
        assert_eq!(xe1.arch, RtArchKind::IntelXeHpgRtuGen1);
        assert_eq!(xe1.rt_core_gen, 1);

        let xe2 = RtHardwareCaps::for_adapter(VENDOR_ID_INTEL, 0xE20B);
        assert_eq!(xe2.arch, RtArchKind::IntelXe2RtuGen2);
        assert_eq!(xe2.rt_core_gen, 2);
        assert_eq!(xe2.supports_shader_execution_reordering, 1);
    }

    #[test]
    fn test_rt_02_sah_bvh_build_and_exact_ray_triangle_traversal() {
        use crate::rt_pipeline::{BvhTree, Ray, Triangle, build_bvh_aabb, trace_ray_bvh};

        // Build a 12-triangle scene spread along X and Z to force multi-level SAH splits
        let mut tris = [Triangle::zeroed(); 12];
        for i in 0..12usize {
            let x0 = (i as f32) * 3.0;
            let z = 5.0 + (i as f32) * 1.5;
            tris[i] = Triangle {
                v0: [x0, 0.0, z],
                v1: [x0 + 2.0, 0.0, z],
                v2: [x0, 2.0, z],
                prim_id: i as u32,
            };
        }

        let mut tree = BvhTree::empty();
        let node_count = build_bvh_aabb(&mut tree, &tris);
        assert!(node_count >= 5, "SAH BVH should split 12 triangles into multiple nodes");
        assert_eq!(tree.tri_count, 12);

        // Exact hit on triangle #4 (x in [12, 14], y in [0, 2], z = 11.0)
        // Point (12.5, 0.5, 11.0) => u = 0.25, v = 0.25, t = 11.0
        let hit_ray = Ray {
            origin: [12.5, 0.5, 0.0],
            dir: [0.0, 0.0, 1.0],
            t_min: 0.001,
            t_max: 100.0,
        };
        let hit = trace_ray_bvh(&tree, &hit_ray);
        assert_eq!(hit.hit, 1);
        assert_eq!(hit.prim_id, 4);
        assert!((hit.t - 11.0).abs() < 1e-4);
        assert!((hit.u - 0.25).abs() < 1e-4);
        assert!((hit.v - 0.25).abs() < 1e-4);
        assert!(hit.tris_tested < 12, "BVH should prune most triangles");

        // Closest-hit ordering: add an occluder in front of triangle #4 at z = 6.0
        tris[11] = Triangle {
            v0: [12.0, 0.0, 6.0],
            v1: [14.0, 0.0, 6.0],
            v2: [12.0, 2.0, 6.0],
            prim_id: 99,
        };
        build_bvh_aabb(&mut tree, &tris);
        let front_hit = trace_ray_bvh(&tree, &hit_ray);
        assert_eq!(front_hit.hit, 1);
        assert_eq!(front_hit.prim_id, 99);
        assert!((front_hit.t - 6.0).abs() < 1e-4);

        // Miss ray shooting into empty space
        let miss_ray = Ray {
            origin: [-5.0, 5.0, 0.0],
            dir: [0.0, 0.0, 1.0],
            t_min: 0.001,
            t_max: 100.0,
        };
        let miss = trace_ray_bvh(&tree, &miss_ray);
        assert_eq!(miss.hit, 0);
        assert_eq!(miss.prim_id, u32::MAX);
    }

    #[test]
    fn test_rt_03_as_handle_lifecycle_and_ffi_roundtrip() {
        use crate::device_db::{RT_DEVICE_EXTENSIONS, enumerate_device_extensions_with_rt};
        use crate::ffi::{
            gcl_vk_build_as_host_khr, gcl_vk_create_as_khr, gcl_vk_destroy_as_khr,
            gcl_vk_get_as_build_sizes_khr, gcl_vk_get_as_device_address_khr,
            gcl_vk_trace_ray_test_khr,
        };
        use crate::rt_pipeline::GclRayHit;
        use crate::types::{
            VK_ACCELERATION_STRUCTURE_BUILD_TYPE_HOST_KHR,
            VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR,
            VkAccelerationStructureBuildSizesInfoKHR, VkExtensionProperties,
        };

        // Verify all 4 RT extensions are advertised via enumerate_device_extensions_with_rt
        let mut ext_count = 0u32;
        assert_eq!(
            enumerate_device_extensions_with_rt(DEVICE_EXTENSIONS, &mut ext_count, ptr::null_mut()),
            VK_SUCCESS
        );
        assert_eq!(
            ext_count as usize,
            DEVICE_EXTENSIONS.len() + RT_DEVICE_EXTENSIONS.len()
        );
        let mut props = [VkExtensionProperties::default(); 32];
        let mut cap = 32u32;
        assert_eq!(
            enumerate_device_extensions_with_rt(DEVICE_EXTENSIONS, &mut cap, props.as_mut_ptr()),
            VK_SUCCESS
        );
        for &(expected, _) in RT_DEVICE_EXTENSIONS {
            let found = props[..cap as usize].iter().any(|p| {
                let len = p.extension_name.iter().position(|&b| b == 0).unwrap_or(256);
                &p.extension_name[..len] == expected
            });
            assert!(found, "missing advertised RT extension");
        }

        // Full FFI lifecycle: build sizes -> create -> device address -> host build -> trace -> destroy
        let fake_dev = 0x1234usize as *const c_void;
        let mut sizes = VkAccelerationStructureBuildSizesInfoKHR::default();
        assert_eq!(
            unsafe {
                gcl_vk_get_as_build_sizes_khr(
                    fake_dev,
                    VK_ACCELERATION_STRUCTURE_BUILD_TYPE_HOST_KHR,
                    VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR,
                    2,
                    &mut sizes,
                )
            },
            VK_SUCCESS
        );
        assert!(sizes.acceleration_structure_size >= 256);
        assert_eq!(sizes.acceleration_structure_size % 256, 0);
        assert!(sizes.build_scratch_size >= 4096);

        let mut as_handle = 0u64;
        assert_eq!(
            unsafe {
                gcl_vk_create_as_khr(
                    fake_dev,
                    VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR,
                    0x100,
                    0,
                    sizes.acceleration_structure_size,
                    &mut as_handle,
                )
            },
            VK_SUCCESS
        );
        assert_ne!(as_handle, 0);

        let addr = unsafe { gcl_vk_get_as_device_address_khr(fake_dev, as_handle) };
        assert_ne!(addr, 0);
        assert_eq!(addr & 0xFF, 0);

        // Build 2-triangle quad on z = 4.0 via indexed vertices
        let verts: [f32; 12] = [
            -1.0, -1.0, 4.0,
             1.0, -1.0, 4.0,
             1.0,  1.0, 4.0,
            -1.0,  1.0, 4.0,
        ];
        let indices: [u32; 6] = [0, 1, 2, 0, 2, 3];
        assert_eq!(
            unsafe {
                gcl_vk_build_as_host_khr(
                    fake_dev,
                    as_handle,
                    verts.as_ptr(),
                    4,
                    12,
                    indices.as_ptr(),
                    6,
                )
            },
            VK_SUCCESS
        );

        let origin = [0.25f32, -0.25, 0.0];
        let dir = [0.0f32, 0.0, 1.0];
        let mut hit = GclRayHit::miss();
        assert_eq!(
            unsafe {
                gcl_vk_trace_ray_test_khr(
                    fake_dev,
                    as_handle,
                    origin.as_ptr(),
                    dir.as_ptr(),
                    0.001,
                    50.0,
                    &mut hit,
                )
            },
            VK_SUCCESS
        );
        assert_eq!(hit.hit, 1);
        assert_eq!(hit.prim_id, 0);
        assert!((hit.t - 4.0).abs() < 1e-4);

        // Destroy and verify stale handle returns 0 device address and fails trace
        unsafe { gcl_vk_destroy_as_khr(fake_dev, as_handle) };
        assert_eq!(unsafe { gcl_vk_get_as_device_address_khr(fake_dev, as_handle) }, 0);
        assert_ne!(
            unsafe {
                gcl_vk_trace_ray_test_khr(
                    fake_dev,
                    as_handle,
                    origin.as_ptr(),
                    dir.as_ptr(),
                    0.001,
                    50.0,
                    &mut hit,
                )
            },
            VK_SUCCESS
        );
    }

    #[test]
    fn test_rt_04_ptx_kernel_and_cpu_raytrace_image_parity() {
        use crate::rt_pipeline::{
            AsRegistry, RT_BVH2_PTX, RT_BVH2_PTX_ENTRY, RT_MISS_RGBA8, generate_primary_ray,
            shade_ray_multibounce,
        };
        use crate::types::VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR;

        // Verify universal PTX 7.8 sm_75 kernel header and NUL termination
        assert_eq!(*RT_BVH2_PTX.last().unwrap(), 0);
        let ptx_str = core::str::from_utf8(&RT_BVH2_PTX[..RT_BVH2_PTX.len() - 1]).unwrap();
        assert!(ptx_str.contains(".version 7.8"));
        assert!(ptx_str.contains(".target sm_75"));
        assert!(ptx_str.contains(".address_size 64"));
        assert!(ptx_str.contains(".visible .entry gcl_rt_trace_bvh2("));
        assert_eq!(RT_BVH2_PTX_ENTRY, b"gcl_rt_trace_bvh2\0");

        // Build a 3-triangle scene: background quad at z=4.0 + front occluder triangle at z=2.0
        let mut reg = Box::new(AsRegistry::new());
        let handle = reg
            .create_as(VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR, 1, 0, 4096)
            .unwrap();
        let verts: [f32; 21] = [
            // Background quad at z = 4.0 (x,y in [-1.5, 1.5])
            -1.5, -1.5, 4.0,
             1.5, -1.5, 4.0,
             1.5,  1.5, 4.0,
            -1.5,  1.5, 4.0,
            // Front occluder triangle at z = 2.0 covering center
            -0.6, -0.6, 2.0,
             0.8, -0.4, 2.0,
             0.0,  0.8, 2.0,
        ];
        let indices: [u32; 9] = [0, 1, 2, 0, 2, 3, 4, 5, 6];
        assert_eq!(
            unsafe {
                reg.build_as_host(handle, verts.as_ptr(), 7, 12, indices.as_ptr(), 9)
            },
            VK_SUCCESS
        );

        let w = 16u32;
        let h = 16u32;
        let mut img = [0u32; 256];
        assert!(reg.trace_image_cpu(handle, w, h, &mut img));

        // Corners shoot toward (+/-1, +/-1, 1) which misses [-1.5, 1.5] at z=4.0 (needs +/-4.0)
        assert_eq!(img[0], RT_MISS_RGBA8);
        assert_eq!(img[(h * w - 1) as usize], RT_MISS_RGBA8);

        // Center pixel (8, 8) hits the front occluder triangle (prim_id == 2) at z = 2.0
        let center_ray = generate_primary_ray(8, 8, w, h);
        let center_hit = reg.trace_ray(handle, &center_ray).unwrap();
        assert_eq!(center_hit.hit, 1);
        assert_eq!(center_hit.prim_id, 2);
        assert_eq!(img[(8 * w + 8) as usize], shade_ray_multibounce(reg.bvh_ref(handle).unwrap(), &center_ray, &center_hit));
        assert_ne!(img[(8 * w + 8) as usize], RT_MISS_RGBA8);

        // Count distinct non-miss colors across the image
        let mut hit_count = 0usize;
        for &px in &img {
            if px != RT_MISS_RGBA8 {
                hit_count += 1;
            }
        }
        assert!(hit_count >= 16, "expected multiple hit pixels, got {hit_count}");
    }

    #[test]
    fn test_rt_05_cmd_trace_rays_gpu_mock_and_cpu_fallback() {
        use crate::cuda_backend::{
            CuContext, CuDevicePtr, CuFunction, CuModule, CuStream, GclCudaVtable, GlobalCudaState,
        };
        use crate::rt_pipeline::{
            GLOBAL_RT, RT_MISS_RGBA8, VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR,
        };
        use crate::types::VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR;
        use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

        // 1) Create and build an AS in GLOBAL_RT
        let dev_cpu = 0xCAFE_1001usize as *const c_void;
        let cmd_cpu = 0xCAFE_2001usize as *mut c_void;
        let dset = 0x5555u64;
        let as_handle = GLOBAL_RT
            .with_lock(|rt| {
                rt.create_as(VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR, 1, 0, 4096)
            })
            .unwrap();
        let verts: [f32; 9] = [-1.0, -1.0, 2.0, 1.0, -1.0, 2.0, 0.0, 1.0, 2.0];
        assert_eq!(
            GLOBAL_RT.with_lock(|rt| unsafe {
                rt.build_as_host(as_handle, verts.as_ptr(), 3, 12, ptr::null(), 0)
            }),
            VK_SUCCESS
        );
        assert_eq!(
            GLOBAL_RT.with_lock(|rt| rt.bind_descriptor_as(dev_cpu as usize, dset, 0, as_handle)),
            VK_SUCCESS
        );

        // 2) Test automatic CPU SAH-BVH2 fallback when CUDA is inactive + staging copy
        static CPU_ONLY_CUDA: GlobalCudaState = GlobalCudaState::new();
        let mut dev_out = [0u32; 64]; // 8x8 RGBA8
        let mut host_out = [0u32; 64];
        CPU_ONLY_CUDA.on_bind_buffer_memory(dev_cpu, 100, 1, 0);
        CPU_ONLY_CUDA.on_bind_buffer_memory(dev_cpu, 101, 2, 0);
        CPU_ONLY_CUDA.on_allocate_command_buffers(dev_cpu, 1, &cmd_cpu);
        CPU_ONLY_CUDA.on_begin_command_buffer(cmd_cpu);
        CPU_ONLY_CUDA.on_cmd_bind_descriptor_sets(
            cmd_cpu,
            VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR,
            0,
            1,
            &dset,
        );
        CPU_ONLY_CUDA.on_cmd_trace_rays(cmd_cpu, 8, 8, 1);
        let cp = VkBufferCopy {
            src_offset: 0,
            dst_offset: 0,
            size: 256,
        };
        CPU_ONLY_CUDA.on_cmd_copy_buffer(cmd_cpu, 100, 101, 1, &cp);
        CPU_ONLY_CUDA.execute_cb_with(
            cmd_cpu,
            |_d, s, b| if s == dset && b == 1 { Some((100, 0, 256)) } else { None },
            |_d, mem| match mem {
                1 => Some((dev_out.as_mut_ptr() as *mut u8, 256)),
                2 => Some((host_out.as_mut_ptr() as *mut u8, 256)),
                _ => None,
            },
        );
        let cpu_stats = CPU_ONLY_CUDA.rt_stats();
        assert_eq!(cpu_stats.cpu_rt_fallbacks, 1);
        assert_eq!(cpu_stats.gpu_rt_dispatches, 0);
        assert_eq!(cpu_stats.rays_traced, 64);
        assert_eq!(cpu_stats.last_backend, 2);
        assert_eq!(host_out[0], RT_MISS_RGBA8);
        assert_ne!(host_out[4 * 8 + 4], RT_MISS_RGBA8);
        assert_eq!(host_out[4 * 8 + 4], dev_out[4 * 8 + 4]);

        // 3) Test GPU PTX SAH-BVH2 dispatch path via mock CUDA vtable
        static MOCK_RT_DPTR: AtomicU64 = AtomicU64::new(0x2000_0000);
        static MOCK_RT_MOD_LOADS: AtomicUsize = AtomicUsize::new(0);
        static MOCK_RT_LAUNCHES: AtomicUsize = AtomicUsize::new(0);
        static MOCK_RT_FREES: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn rt_ctx_set(_c: CuContext) -> i32 { 0 }
        unsafe extern "C" fn rt_ctx_get(o: *mut CuContext) -> i32 {
            unsafe { *o = 0xBEEF as CuContext };
            0
        }
        unsafe extern "C" fn rt_ctx_sync() -> i32 { 0 }
        unsafe extern "C" fn rt_alloc(o: *mut CuDevicePtr, sz: usize) -> i32 {
            unsafe { *o = MOCK_RT_DPTR.fetch_add((sz as u64).max(256), Ordering::Relaxed) };
            0
        }
        unsafe extern "C" fn rt_free(_p: CuDevicePtr) -> i32 {
            MOCK_RT_FREES.fetch_add(1, Ordering::Relaxed);
            0
        }
        unsafe extern "C" fn rt_htod(_d: CuDevicePtr, _s: *const c_void, _sz: usize) -> i32 { 0 }
        unsafe extern "C" fn rt_dtoh(_d: *mut c_void, _s: CuDevicePtr, _sz: usize) -> i32 { 0 }
        unsafe extern "C" fn rt_dtod(_d: CuDevicePtr, _s: CuDevicePtr, _sz: usize) -> i32 { 0 }
        unsafe extern "C" fn rt_mod_load(o: *mut CuModule, _img: *const c_void) -> i32 {
            MOCK_RT_MOD_LOADS.fetch_add(1, Ordering::Relaxed);
            unsafe { *o = 0x7001 as CuModule };
            0
        }
        unsafe extern "C" fn rt_mod_unload(_m: CuModule) -> i32 { 0 }
        unsafe extern "C" fn rt_get_func(o: *mut CuFunction, _m: CuModule, _n: *const u8) -> i32 {
            unsafe { *o = 0x7002 as CuFunction };
            0
        }
        unsafe extern "C" fn rt_launch(
            _f: CuFunction,
            _gx: u32, _gy: u32, _gz: u32,
            _bx: u32, _by: u32, _bz: u32,
            _smem: u32, _stream: CuStream, _params: *mut *mut c_void, _extra: *mut *mut c_void,
        ) -> i32 {
            MOCK_RT_LAUNCHES.fetch_add(1, Ordering::Relaxed);
            0
        }

        static GPU_MOCK_CUDA: GlobalCudaState = GlobalCudaState::new();
        let vt = GclCudaVtable {
            dev: 0,
            ctx: 0xBEEF as CuContext,
            f_ctx_set_current: Some(rt_ctx_set),
            f_ctx_get_current: Some(rt_ctx_get),
            f_ctx_sync: Some(rt_ctx_sync),
            f_mem_alloc: Some(rt_alloc),
            f_mem_free: Some(rt_free),
            f_memcpy_htod: Some(rt_htod),
            f_memcpy_dtoh: Some(rt_dtoh),
            f_memcpy_dtod: Some(rt_dtod),
            f_mod_load_data: Some(rt_mod_load),
            f_mod_unload: Some(rt_mod_unload),
            f_mod_get_func: Some(rt_get_func),
            f_launch_kernel: Some(rt_launch),
        };
        assert!(GPU_MOCK_CUDA.init(&vt));

        let dev_gpu = 0xCAFE_3001usize as *const c_void;
        let cmd_gpu = 0xCAFE_4001usize as *mut c_void;
        assert_eq!(
            GLOBAL_RT.with_lock(|rt| rt.bind_descriptor_as(dev_gpu as usize, dset, 0, as_handle)),
            VK_SUCCESS
        );
        GPU_MOCK_CUDA.on_allocate_memory(dev_gpu, 10, 4096, 0);
        GPU_MOCK_CUDA.on_bind_buffer_memory(dev_gpu, 200, 10, 0);
        GPU_MOCK_CUDA.on_allocate_command_buffers(dev_gpu, 1, &cmd_gpu);
        GPU_MOCK_CUDA.on_begin_command_buffer(cmd_gpu);
        GPU_MOCK_CUDA.on_cmd_bind_descriptor_sets(
            cmd_gpu,
            VK_PIPELINE_BIND_POINT_RAY_TRACING_KHR,
            0,
            1,
            &dset,
        );
        GPU_MOCK_CUDA.on_cmd_trace_rays(cmd_gpu, 32, 32, 1);
        let frees_before = MOCK_RT_FREES.load(Ordering::Relaxed);
        GPU_MOCK_CUDA.execute_cb_with(
            cmd_gpu,
            |_d, s, b| if s == dset && b == 1 { Some((200, 0, 4096)) } else { None },
            |_d, _m| None,
        );

        let gpu_stats = GPU_MOCK_CUDA.rt_stats();
        assert_eq!(gpu_stats.gpu_rt_dispatches, 1);
        assert_eq!(gpu_stats.cpu_rt_fallbacks, 0);
        assert_eq!(gpu_stats.rays_traced, 1024);
        assert_eq!(gpu_stats.last_backend, 1);
        assert_eq!(MOCK_RT_MOD_LOADS.load(Ordering::Relaxed), 1);
        assert_eq!(MOCK_RT_LAUNCHES.load(Ordering::Relaxed), 1);
        assert_eq!(MOCK_RT_FREES.load(Ordering::Relaxed) - frees_before, 2);

        GLOBAL_RT.with_lock(|rt| rt.destroy_as(as_handle));
    }

    #[test]
    fn test_46_icd_abi_direct_proc_dispatch_and_rt_resolution() {
        use crate::icd_abi::{
            vkGetDeviceProcAddr, vk_icdGetInstanceProcAddr, vk_icdGetPhysicalDeviceProcAddr,
            vk_icdNegotiateLoaderICDInterfaceVersion,
        };

        let mut ver = 5u32;
        assert_eq!(
            unsafe { vk_icdNegotiateLoaderICDInterfaceVersion(&mut ver) },
            VK_SUCCESS
        );
        assert_eq!(ver, SUPPORTED_ICD_VERSION);

        // Global proc with NULL instance succeeds; instance/device procs with NULL fail.
        assert!(!unsafe {
            vk_icdGetInstanceProcAddr(ptr::null(), b"vkCreateInstance\0".as_ptr())
        }
        .is_null());
        assert!(unsafe {
            vk_icdGetInstanceProcAddr(ptr::null(), b"vkQueueSubmit\0".as_ptr())
        }
        .is_null());

        // Non-null instance resolves instance, physical device, device, and RT procs.
        let fake_inst = 0x1000usize as *const c_void;
        let fake_dev = 0x2000usize as *const c_void;
        assert!(!unsafe {
            vk_icdGetInstanceProcAddr(fake_inst, b"vkEnumeratePhysicalDevices\0".as_ptr())
        }
        .is_null());
        assert!(!unsafe {
            vk_icdGetPhysicalDeviceProcAddr(fake_inst, b"vkGetPhysicalDeviceProperties2\0".as_ptr())
        }
        .is_null());
        assert!(unsafe {
            vk_icdGetPhysicalDeviceProcAddr(fake_inst, b"vkQueueSubmit\0".as_ptr())
        }
        .is_null());
        assert!(!unsafe {
            vkGetDeviceProcAddr(fake_dev, b"vkCmdTraceRaysKHR\0".as_ptr())
        }
        .is_null());
        assert!(!unsafe {
            vkGetDeviceProcAddr(fake_dev, b"vkBuildAccelerationStructuresKHR\0".as_ptr())
        }
        .is_null());
        assert!(!unsafe {
            vkGetDeviceProcAddr(fake_dev, b"gclVkTraceRayTestKHR\0".as_ptr())
        }
        .is_null());
        assert!(unsafe { vkGetDeviceProcAddr(ptr::null(), b"vkCmdTraceRaysKHR\0".as_ptr()) }
            .is_null());
    }
}
