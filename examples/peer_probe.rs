//! Physical device inventory only. No contexts, logical devices or transfers.
use ash::{Entry, vk};
#[path = "support/host_probe.rs"]
mod host_probe;
use host_probe::{Result, pci, selected};

fn groups(instance: &ash::Instance, pair: &[String; 2]) -> Result<()> {
    let mut devices = Vec::new();
    // SAFETY: live Vulkan 1.1 instance, initialized group records and pNext
    // chains. All physical handles come from this same instance.
    unsafe {
        let n = instance
            .enumerate_physical_device_groups_len()
            .map_err(|e| e.to_string())?;
        let mut groups = vec![vk::PhysicalDeviceGroupProperties::default(); n];
        if n == 0 {
            return Err("no Vulkan groups".into());
        }
        instance
            .enumerate_physical_device_groups(&mut groups)
            .map_err(|e| e.to_string())?;
        for (i, group) in groups.iter().enumerate() {
            for &device in &group.physical_devices[..group.physical_device_count as usize] {
                let ext = instance
                    .enumerate_device_extension_properties(device)
                    .map_err(|e| e.to_string())?;
                let has_pci = ext.iter().any(|e| {
                    e.extension_name_as_c_str().ok() == Some(ash::ext::pci_bus_info::NAME)
                });
                let mut bus = vk::PhysicalDevicePCIBusInfoPropertiesEXT::default();
                let mut id = vk::PhysicalDeviceIDProperties::default();
                let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                if has_pci {
                    props = props.push_next(&mut bus);
                }
                instance.get_physical_device_properties2(device, &mut props);
                let name = props
                    .properties
                    .device_name_as_c_str()
                    .map_err(|e| e.to_string())?
                    .to_string_lossy();
                let uuid: String = id.device_uuid.iter().map(|b| format!("{b:02x}")).collect();
                let addr = if has_pci {
                    let addr = pci(&format!(
                        "{:04x}:{:02x}:{:02x}.{:x}",
                        bus.pci_domain, bus.pci_bus, bus.pci_device, bus.pci_function
                    ))?;
                    devices.push((addr.clone(), i));
                    addr
                } else {
                    "UNKNOWN".into()
                };
                println!("VULKAN group={i} pci={addr} uuid={uuid} name={name:?}");
            }
        }
    }
    let same = selected(&devices, &pair[0])? == selected(&devices, &pair[1])?;
    println!("VULKAN same_group={same} peer_memory=UNKNOWN");
    Ok(())
}

fn vulkan(pair: &[String; 2]) -> Result<()> {
    // SAFETY: loader stays resident until after instance destruction. No
    // device objects or queues are created, even when a pair shares a group.
    unsafe {
        let entry = Entry::load().map_err(|e| e.to_string())?;
        let version = entry
            .try_enumerate_instance_version()
            .map_err(|e| e.to_string())?
            .unwrap_or(0);
        if version < vk::API_VERSION_1_1 {
            return Err("Vulkan 1.1 loader required".into());
        }
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let info = vk::InstanceCreateInfo::default().application_info(&app);
        let instance = entry
            .create_instance(&info, None)
            .map_err(|e| e.to_string())?;
        let result = groups(&instance, pair);
        instance.destroy_instance(None);
        result
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [a, b] = args.as_slice() else {
        return Err("usage: peer_probe <PCI-A> <PCI-B>".into());
    };
    let pair = [pci(a)?, pci(b)?];
    if pair[0] == pair[1] {
        return Err("two distinct PCI addresses required".into());
    }
    println!(
        "peer_probe a={} b={} contexts=0 logical_devices=0 peer_enable=0 transfer=NOT_RUN",
        pair[0], pair[1]
    );
    if let Err(reason) = host_probe::inspect(&pair) {
        println!("CUDA can_access_peer=UNKNOWN reason={reason:?}");
    }
    if let Err(reason) = vulkan(&pair) {
        println!("VULKAN same_group=UNKNOWN peer_memory=UNKNOWN reason={reason:?}");
    }
    Ok(())
}
