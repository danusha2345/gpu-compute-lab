//! Vulkan 1.1 headless enumeration and an exclusive logical compute queue.
//! Never bind by vendor name or by an index from a different API.
use crate::identity;
use ash::{Entry, vk};
type Result<T> = std::result::Result<T, String>;

// ash loaders are not owning handles. Keep the loader resident until after
// vkDestroyInstance, including when device enumeration/creation fails.
struct Instance {
    raw: ash::Instance,
    _entry: Entry,
}

impl Instance {
    fn load() -> Result<Self> {
        // SAFETY: use the platform Vulkan loader and keep it alive in Self.
        let entry = unsafe { Entry::load() }.map_err(|e| format!("Vulkan loader: {e}"))?;
        // SAFETY: ash checks the presence of vkEnumerateInstanceVersion.
        let version = unsafe { entry.try_enumerate_instance_version() }
            .map_err(|e| format!("vkEnumerateInstanceVersion: {e}"))?
            .unwrap_or(vk::API_VERSION_1_0);
        if !supports_11(version) {
            return Err("Vulkan 1.1 loader required".into());
        }
        let app = vk::ApplicationInfo::default()
            .application_name(c"gpu-compute-lab")
            .api_version(vk::API_VERSION_1_1);
        let info = vk::InstanceCreateInfo::default().application_info(&app);
        // SAFETY: application metadata outlives the call. No surface or layers.
        let raw = unsafe { entry.create_instance(&info, None) }
            .map_err(|e| format!("vkCreateInstance: {e}"))?;
        Ok(Self { raw, _entry: entry })
    }

    fn enumerate(&self, software: bool) -> Result<Vec<Adapter>> {
        // SAFETY: all physical handles stay local to the originating instance.
        let handles = unsafe { self.raw.enumerate_physical_devices() }
            .map_err(|e| format!("vkEnumeratePhysicalDevices: {e}"))?;
        let mut devices = Vec::new();
        for handle in handles {
            // SAFETY: query only enumerated handles, no device created yet.
            let props = unsafe { self.raw.get_physical_device_properties(handle) };
            if (props.device_type == vk::PhysicalDeviceType::CPU) != software
                || !supports_11(props.api_version)
            {
                continue;
            }
            // SAFETY: family indices are specific to this physical device.
            let families = unsafe { self.raw.get_physical_device_queue_family_properties(handle) };
            let Some(family) = compute_family(&families) else {
                continue;
            };
            let name = props
                .device_name_as_c_str()
                .map_err(|e| format!("invalid Vulkan device name: {e}"))?
                .to_string_lossy();
            let mut name = format!(
                "{name} vendor={:04x} device={:04x} api={}.{}.{} queue_family={family}",
                props.vendor_id,
                props.device_id,
                vk::api_version_major(props.api_version),
                vk::api_version_minor(props.api_version),
                vk::api_version_patch(props.api_version)
            );
            let pci = if software {
                name.push_str(" software");
                None
            } else {
                match self.address(handle, props.vendor_id) {
                    Ok((addr, source)) => {
                        name.push_str(&format!(" identity={source} pci={addr}"));
                        Some(addr)
                    }
                    Err(e) => {
                        name.push_str(&format!(" unverified: {e}"));
                        None
                    }
                }
            };
            devices.push(Adapter {
                handle,
                vendor_id: props.vendor_id,
                family,
                timestamp_valid_bits: families[family as usize].timestamp_valid_bits,
                name,
                pci,
                limits: props.limits,
            });
        }
        Ok(devices)
    }

    fn address(&self, handle: vk::PhysicalDevice, _vendor: u32) -> Result<(String, &'static str)> {
        // SAFETY: physical device supports 1.1. Only chain the PCI properties
        // when the driver actually advertises the device extension.
        let extensions = unsafe { self.raw.enumerate_device_extension_properties(handle) }
            .map_err(|e| format!("vkEnumerateDeviceExtensionProperties: {e}"))?;
        if extensions
            .iter()
            .any(|p| p.extension_name_as_c_str().ok() == Some(ash::ext::pci_bus_info::NAME))
        {
            let mut pci = vk::PhysicalDevicePCIBusInfoPropertiesEXT::default();
            let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut pci);
            // SAFETY: props and its extension record live throughout the call.
            unsafe { self.raw.get_physical_device_properties2(handle, &mut props) };
            return Ok((ext_address(&pci)?, "VK_EXT_pci_bus_info"));
        }
        #[cfg(target_os = "linux")]
        if extensions
            .iter()
            .any(|p| p.extension_name_as_c_str().ok() == Some(ash::ext::physical_device_drm::NAME))
        {
            let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
            let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut drm);
            // SAFETY: extension present, output structures borrowed through return.
            unsafe { self.raw.get_physical_device_properties2(handle, &mut props) };
            if drm.has_render == vk::TRUE
                && drm.render_major == 226
                && (128..=255).contains(&drm.render_minor)
            {
                let path =
                    std::fs::canonicalize(format!("/sys/dev/char/226:{}/device", drm.render_minor))
                        .map_err(|e| format!("DRM render device: {e}"))?;
                let value =
                    std::fs::read_to_string(path.join("vendor")).map_err(|e| e.to_string())?;
                let pci = drm_pci(&path, _vendor, &value)?;
                let actual =
                    std::fs::canonicalize(std::path::Path::new("/sys/bus/pci/devices").join(&pci))
                        .map_err(|e| e.to_string())?;
                if actual != path {
                    return Err("DRM PCI link mismatch".into());
                }
                return Ok((pci, "VK_EXT_physical_device_drm"));
            }
        }
        #[cfg(windows)]
        {
            let mut id = vk::PhysicalDeviceIDProperties::default();
            let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
            // SAFETY: VkPhysicalDeviceIDProperties is core in Vulkan 1.1.
            unsafe { self.raw.get_physical_device_properties2(handle, &mut props) };
            if id.device_luid_valid == vk::TRUE && id.device_node_mask.count_ones() == 1 {
                // D3DKMT supplies BDF only. The WDDM fallback assumes domain zero.
                return Ok((identity::wddm_pci(id.device_luid)?, "WDDM-LUID-domain0"));
            }
        }
        Err("no usable Vulkan PCI identity".into())
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: no live child device; same allocator as create_instance.
        unsafe { self.raw.destroy_instance(None) }
    }
}

#[cfg(any(target_os = "linux", test))]
fn drm_pci(path: &std::path::Path, vendor: u32, value: &str) -> Result<String> {
    if !value
        .trim()
        .eq_ignore_ascii_case(&format!("0x{vendor:04x}"))
    {
        return Err("DRM PCI vendor mismatch".into());
    }
    identity::canonical_pci(
        path.file_name()
            .and_then(|n| n.to_str())
            .ok_or("missing PCI address")?,
    )
}

fn supports_11(version: u32) -> bool {
    vk::api_version_variant(version) == 0 && version >= vk::API_VERSION_1_1
}

fn ext_address(info: &vk::PhysicalDevicePCIBusInfoPropertiesEXT<'_>) -> Result<String> {
    // Do not truncate malformed u32 values into otherwise valid addresses.
    if info.pci_domain > 65535
        || info.pci_bus > 255
        || info.pci_device > 31
        || info.pci_function > 7
    {
        return Err("invalid VK_EXT_pci_bus_info fields".into());
    }
    Ok(format!(
        "{:04x}:{:02x}:{:02x}.{:x}",
        info.pci_domain, info.pci_bus, info.pci_device, info.pci_function
    ))
}

fn compute_family(families: &[vk::QueueFamilyProperties]) -> Option<u32> {
    families
        .iter()
        .enumerate()
        .filter(|(_, f)| f.queue_count != 0 && f.queue_flags.contains(vk::QueueFlags::COMPUTE))
        .min_by_key(|(_, f)| f.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .map(|(i, _)| i as u32)
}

struct Adapter {
    handle: vk::PhysicalDevice,
    vendor_id: u32,
    family: u32,
    timestamp_valid_bits: u32,
    name: String,
    pci: Option<String>,
    limits: vk::PhysicalDeviceLimits,
}

pub(crate) fn pci_vendors() -> Result<Vec<(Option<String>, u32)>> {
    Ok(Instance::load()?
        .enumerate(false)?
        .into_iter()
        .map(|a| (a.pci, a.vendor_id))
        .collect())
}

pub(super) fn addresses() -> Result<Vec<Option<String>>> {
    Ok(Instance::load()?
        .enumerate(false)?
        .into_iter()
        .map(|a| a.pci)
        .collect())
}

pub(super) fn devices() -> Result<Vec<String>> {
    Ok(Instance::load()?
        .enumerate(false)?
        .into_iter()
        .map(|a| a.name)
        .collect())
}

fn select(mut all: Vec<Adapter>, index: usize, pin: &str) -> Result<Adapter> {
    let adapter = all.get(index).ok_or("Vulkan compute index out of range")?;
    identity::check_pin(pin, adapter.pci.as_deref())?;
    if all.iter().filter(|a| a.pci == adapter.pci).count() != 1 {
        return Err(format!("ambiguous Vulkan PCI address {pin}"));
    }
    Ok(all.swap_remove(index))
}

pub(super) struct Context {
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub family: u32,
    pub timestamp_valid_bits: u32,
    pub limits: vk::PhysicalDeviceLimits,
    pub memory: vk::PhysicalDeviceMemoryProperties,
    pub name: String,
    _instance: Instance,
}

impl Context {
    pub fn open(index: usize, pin: &str) -> Result<Self> {
        let pin = identity::canonical_pci(pin)?;
        identity::require_pci(Some(&pin))?;
        let instance = Instance::load()?;
        let adapter = select(instance.enumerate(false)?, index, &pin)?;
        identity::require_pci(adapter.pci.as_deref())?;
        Self::create(instance, adapter)
    }

    pub fn software() -> Result<Self> {
        // A software ICD can never satisfy a physical PCI requirement.
        identity::require_pci(None)?;
        let instance = Instance::load()?;
        let adapter = instance
            .enumerate(true)?
            .into_iter()
            .next()
            .ok_or("no Vulkan CPU device")?;
        Self::create(instance, adapter)
    }

    fn create(instance: Instance, adapter: Adapter) -> Result<Self> {
        let family = adapter.family;
        let priorities = [1.0f32];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&priorities)];
        let info = vk::DeviceCreateInfo::default().queue_create_infos(&queues);
        // SAFETY: this instance enumerated the adapter and a nonempty compute
        // family. Only queue 0 is requested. All metadata lives through creation.
        let (memory, device, queue) = unsafe {
            let memory = instance
                .raw
                .get_physical_device_memory_properties(adapter.handle);
            let device = instance
                .raw
                .create_device(adapter.handle, &info, None)
                .map_err(|e| format!("vkCreateDevice: {e}"))?;
            let queue = device.get_device_queue(family, 0);
            (memory, device, queue)
        };
        Ok(Self {
            device,
            queue,
            family,
            timestamp_valid_bits: adapter.timestamp_valid_bits,
            memory,
            limits: adapter.limits,
            name: adapter.name,
            _instance: instance,
        })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the queue owner must drain work and destroy its children
        // before dropping the context. Instance::drop runs after this method.
        unsafe { self.device.destroy_device(None) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_only_is_preferred_and_empty_families_are_skipped() {
        let make = |flags, count| {
            vk::QueueFamilyProperties::default()
                .queue_flags(flags)
                .queue_count(count)
        };
        let compute = vk::QueueFlags::COMPUTE;
        let choices = [
            make(compute, 0),
            make(vk::QueueFlags::TRANSFER, 2),
            make(compute | vk::QueueFlags::GRAPHICS, 1),
            make(compute, 1),
        ];
        assert_eq!(compute_family(&choices), Some(3));
        assert_eq!(compute_family(&choices[..3]), Some(2));
        assert_eq!(compute_family(&choices[..2]), None);
    }

    #[test]
    fn drm_pci_covers_intel_integrated_arc_and_mixed_vendors() {
        for (bdf, vendor) in [
            ("0000:00:02.0", 0x8086),
            ("0001:03:00.0", 0x8086),
            ("0000:74:00.0", 0x1002),
            ("0000:21:00.0", 0x10de),
        ] {
            let path = std::path::Path::new("/devices").join(bdf);
            let sample = format!("0x{vendor:04x}\n");
            assert_eq!(drm_pci(&path, vendor, &sample).unwrap(), bdf);
            assert!(drm_pci(&path, vendor ^ 1, &sample).is_err());
        }
        assert!(
            drm_pci(
                std::path::Path::new("/devices/renderD128"),
                0x8086,
                "0x8086"
            )
            .is_err()
        );
    }
    #[test]
    fn pci_extension_keeps_domain_and_rejects_truncation() {
        let mut pci = vk::PhysicalDevicePCIBusInfoPropertiesEXT::default()
            .pci_domain(0x513)
            .pci_bus(0x21)
            .pci_device(0x1a)
            .pci_function(7);
        assert_eq!(ext_address(&pci).unwrap(), "0513:21:1a.7");
        pci.pci_domain = 65536;
        assert!(ext_address(&pci).is_err());
        pci.pci_domain = 0;
        pci.pci_bus = 0x121;
        assert!(ext_address(&pci).is_err());
        pci.pci_bus = 0x21;
        pci.pci_device = 32;
        assert!(ext_address(&pci).is_err());
        pci.pci_device = 0;
        pci.pci_function = 8;
        assert!(ext_address(&pci).is_err());
    }

    #[test]
    fn replaces_neither_stale_index_nor_missing_identity() {
        fn fake(addr: Option<&str>) -> Adapter {
            Adapter {
                handle: vk::PhysicalDevice::null(),
                vendor_id: 0,
                family: 0,
                timestamp_valid_bits: 0,
                name: String::new(),
                pci: addr.map(String::from),
                limits: Default::default(),
            }
        }
        let pin = "0000:12:00.0";
        let a = || fake(Some(pin));
        let b = || fake(Some("0000:21:00.0"));
        assert!(select(vec![a(), b()], 0, pin).is_ok());
        assert!(select(vec![a(), a()], 0, pin).is_err());
        assert!(select(vec![b(), a()], 0, pin).is_err());
        assert!(select(vec![fake(None)], 0, pin).is_err());
        assert!(select(vec![a()], 1, pin).is_err());
    }
}
