#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod device_db;
pub mod dispatch;
pub mod ffi;
pub mod spirv;
pub mod types;
pub mod state;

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
}
