//! Unified cross-platform `gcl driver` CLI.
//!
//! Strictly non-destructive: inspects PCI GPUs / vendor compute stacks and
//! generates copy-pasteable driver bind/restore command plans for Windows and
//! Linux without ever mutating system drivers automatically.

use std::fmt::Write as _;

pub const DRIVER_USAGE: &str = "usage: gcl driver <status|plan-bind [windows|linux]|plan-restore [windows|linux]>";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetOs {
    Windows,
    Linux,
}

impl TargetOs {
    pub fn host_default() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(not(target_os = "windows"))]
        {
            Self::Linux
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "windows" | "win" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            other => Err(format!(
                "unsupported target platform '{other}' (expected 'windows' or 'linux')\n{DRIVER_USAGE}"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverCommand {
    Status,
    PlanBind(TargetOs),
    PlanRestore(TargetOs),
}

pub fn parse_args(args: &[String]) -> Result<DriverCommand, String> {
    match args {
        [sub] if sub == "status" => Ok(DriverCommand::Status),
        [sub] if sub == "plan-bind" => Ok(DriverCommand::PlanBind(TargetOs::host_default())),
        [sub, os] if sub == "plan-bind" => Ok(DriverCommand::PlanBind(TargetOs::parse(os)?)),
        [sub] if sub == "plan-restore" => Ok(DriverCommand::PlanRestore(TargetOs::host_default())),
        [sub, os] if sub == "plan-restore" => Ok(DriverCommand::PlanRestore(TargetOs::parse(os)?)),
        [] => Err(DRIVER_USAGE.to_string()),
        [sub, ..] => Err(format!("invalid 'gcl driver' arguments for '{sub}'\n{DRIVER_USAGE}")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PciGpuEntry {
    pub vendor: String,
    pub pci_id: String,
    pub device: String,
    pub driver: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorStackStatus {
    pub vendor: &'static str,
    pub status: String,
    pub summary: String,
}

pub fn vendor_name_from_pci_id(vendor_id: u16) -> &'static str {
    match vendor_id {
        0x10de => "nvidia",
        0x8086 => "intel",
        0x1002 => "amd",
        _ => "other",
    }
}

#[cfg(target_os = "linux")]
fn detect_pci_gpus() -> Vec<PciGpuEntry> {
    match crate::pci::discover(&[]) {
        Ok(cards) => cards
            .into_iter()
            .map(|c| PciGpuEntry {
                vendor: vendor_name_from_pci_id(c.vendor).to_string(),
                pci_id: c.bdf,
                device: format!("{:04x}:{:04x}", c.vendor, c.device),
                driver: c.driver.unwrap_or_else(|| "-".to_string()),
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[cfg(target_os = "windows")]
fn parse_windows_pnp_vendor(pnp_id: &str) -> &'static str {
    let upper = pnp_id.to_ascii_uppercase();
    if upper.contains("VEN_10DE") {
        "nvidia"
    } else if upper.contains("VEN_8086") {
        "intel"
    } else if upper.contains("VEN_1002") {
        "amd"
    } else {
        "other"
    }
}

#[cfg(target_os = "windows")]
fn detect_pci_gpus() -> Vec<PciGpuEntry> {
    use std::process::Command;

    // Non-destructive read-only WMI/CIM query for display adapters.
    let ps_cmd = "Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.PNPDeviceID)|$($_.Name)|$($_.DriverVersion)|$($_.Status)\" }";
    let output = match Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps_cmd])
        .output()
    {
        Ok(out) if out.status.success() => out,
        _ => return Vec::new(),
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut entries = Vec::new();
    for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut parts = line.splitn(4, '|');
        let pnp = parts.next().unwrap_or("-").trim();
        let name = parts.next().unwrap_or("Unknown GPU").trim();
        let drv_ver = parts.next().unwrap_or("-").trim();
        let status = parts.next().unwrap_or("-").trim();
        let vendor = parse_windows_pnp_vendor(pnp);
        let driver = if drv_ver.is_empty() || drv_ver == "-" {
            status.to_string()
        } else {
            format!("{drv_ver} ({status})")
        };
        entries.push(PciGpuEntry {
            vendor: vendor.to_string(),
            pci_id: pnp.to_string(),
            device: name.to_string(),
            driver,
        });
    }
    entries
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn detect_pci_gpus() -> Vec<PciGpuEntry> {
    Vec::new()
}

fn detect_vendor_stacks() -> Vec<VendorStackStatus> {
    let opencl_devs = crate::opencl::devices().unwrap_or_default();
    let vulkan_devs = crate::vulkan::devices().unwrap_or_default();

    let nvidia = match crate::cuda::devices() {
        Ok(devs) if !devs.is_empty() => VendorStackStatus {
            vendor: "nvidia",
            status: "ready".to_string(),
            summary: format!("CUDA {} device(s): {}", devs.len(), devs.join("; ")),
        },
        Ok(_) => VendorStackStatus {
            vendor: "nvidia",
            status: "no-devices".to_string(),
            summary: "CUDA runtime loaded, 0 devices".to_string(),
        },
        Err(e) => VendorStackStatus {
            vendor: "nvidia",
            status: "unavailable".to_string(),
            summary: format!("CUDA unavailable ({e})"),
        },
    };

    let intel_virt = crate::intel::virtual_devices();
    let intel_hw_count = opencl_devs
        .iter()
        .chain(vulkan_devs.iter())
        .filter(|d| {
            let l = d.to_ascii_lowercase();
            l.contains("intel") || l.contains("arc") || l.contains("xe")
        })
        .count();
    let intel = VendorStackStatus {
        vendor: "intel",
        status: if intel_hw_count > 0 {
            "hw+virtual".to_string()
        } else {
            "virtual-ready".to_string()
        },
        summary: format!(
            "hw_icd_matches={}, virtual_xe_fleet={} device(s)",
            intel_hw_count,
            intel_virt.len()
        ),
    };

    let amd_virt = crate::amd::virtual_devices();
    let amd_hw_count = opencl_devs
        .iter()
        .chain(vulkan_devs.iter())
        .filter(|d| {
            let l = d.to_ascii_lowercase();
            l.contains("amd") || l.contains("radeon") || l.contains("instinct")
        })
        .count();
    let amd = VendorStackStatus {
        vendor: "amd",
        status: if amd_hw_count > 0 {
            "hw+virtual".to_string()
        } else {
            "virtual-ready".to_string()
        },
        summary: format!(
            "hw_icd_matches={}, virtual_amd_fleet={} device(s)",
            amd_hw_count,
            amd_virt.len()
        ),
    };

    vec![nvidia, intel, amd]
}

pub fn format_status_table(gpus: &[PciGpuEntry], stacks: &[VendorStackStatus]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== GCL Driver & Vendor Stack Status (Read-Only) ===");
    let _ = writeln!(out);
    let _ = writeln!(out, "Detected PCI GPUs:");
    let _ = writeln!(
        out,
        "  {:<8}  {:<36}  {:<28}  {}",
        "VENDOR", "PCI / INSTANCE ID", "DEVICE", "DRIVER / STATUS"
    );
    let _ = writeln!(out, "  {}", "-".repeat(94));
    if gpus.is_empty() {
        let _ = writeln!(
            out,
            "  (no PCI display/accelerator devices detected via OS query)"
        );
    } else {
        for g in gpus {
            let _ = writeln!(
                out,
                "  {:<8}  {:<36}  {:<28}  {}",
                g.vendor, g.pci_id, g.device, g.driver
            );
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "Vendor Compute Stacks:");
    let _ = writeln!(
        out,
        "  {:<8}  {:<14}  {}",
        "VENDOR", "STATUS", "DETAILS"
    );
    let _ = writeln!(out, "  {}", "-".repeat(76));
    for s in stacks {
        let _ = writeln!(out, "  {:<8}  {:<14}  {}", s.vendor, s.status, s.summary);
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Note: read-only status inspection — no kernel drivers were modified."
    );
    out
}

pub fn render_plan_bind(os: TargetOs) -> String {
    match os {
        TargetOs::Windows => {
            [
                "=== GCL Driver Bind Plan [windows] ===",
                "[DRY-RUN PLAN ONLY — NO DRIVERS MODIFIED AUTOMATICALLY]",
                "",
                "Run in an elevated (Administrator) PowerShell / Developer Command Prompt:",
                "",
                "  1. Inspect current GPU PCI instance IDs:",
                "     Get-PnpDevice -Class Display | Format-Table Status, FriendlyName, InstanceId -Auto",
                "",
                "  2. Stage and bind the GCL KMDF driver (gcl_kmdf.inf) via bind_pci.exe:",
                "     pnputil /add-driver .\\win\\gcl_kmdf\\gcl_kmdf.inf /install",
                "     .\\win\\gcl_kmdf\\bind_pci.exe --inf .\\win\\gcl_kmdf\\gcl_kmdf.inf --pci \"PCI\\VEN_10DE&DEV_<DEV_ID>...\"",
                "",
                "  3. Verify the GCL KMDF binding:",
                "     Get-PnpDevice -Class Display | Where-Object { $_.InstanceId -like 'PCI\\VEN_10DE*' } | Format-Table Status, FriendlyName, InstanceId -Auto",
                "",
                "Safety: never bind the active primary display GPU without a secondary display or SSH/RDP recovery path.",
            ]
            .join("\n")
        }
        TargetOs::Linux => {
            [
                "=== GCL Driver Bind Plan [linux] ===",
                "[DRY-RUN PLAN ONLY — NO DRIVERS MODIFIED AUTOMATICALLY]",
                "",
                "Run as root (or with sudo) over SSH / serial console:",
                "",
                "  1. Stop the desktop display manager (gdm) to release GPU DRM handles:",
                "     sudo systemctl stop gdm",
                "",
                "  2. Unload stock NVIDIA kernel modules:",
                "     sudo rmmod nvidia_drm nvidia_modeset nvidia_uvm nvidia",
                "",
                "  3. Load the GCL kernel module (gcl_kmd.ko):",
                "     sudo insmod ./kernel/gcl_kmd.ko",
                "",
                "  4. Verify module load and device node:",
                "     lsmod | grep gcl_kmd",
                "     ls -l /dev/gcl*",
                "",
                "Safety: keep an active SSH session open before stopping gdm.",
            ]
            .join("\n")
        }
    }
}

pub fn render_plan_restore(os: TargetOs) -> String {
    match os {
        TargetOs::Windows => {
            [
                "=== GCL Driver Restore Plan [windows] ===",
                "[DRY-RUN PLAN ONLY — NO DRIVERS MODIFIED AUTOMATICALLY]",
                "",
                "Run in an elevated (Administrator) PowerShell / Developer Command Prompt:",
                "",
                "  1. Locate the installed NVIDIA display INF (nv_dispi.inf) in the Driver Store:",
                "     pnputil /enum-drivers | Select-String -Pattern \"nv_dispi.inf\" -Context 2,2",
                "",
                "  2. Re-bind the GPU back to the stock NVIDIA WDDM driver (nv_dispi.inf) via bind_pci.exe:",
                "     .\\win\\gcl_kmdf\\bind_pci.exe --inf C:\\Windows\\System32\\DriverStore\\FileRepository\\nv_dispi.inf_amd64_*\\nv_dispi.inf --pci \"PCI\\VEN_10DE&DEV_<DEV_ID>...\"",
                "",
                "  3. Verify NVIDIA driver and CUDA/NVML recovery:",
                "     nvidia-smi",
                "",
                "Safety: if the display stays blank after rebind, reboot cleanly via `shutdown /r /t 0` over SSH.",
            ]
            .join("\n")
        }
        TargetOs::Linux => {
            [
                "=== GCL Driver Restore Plan [linux] ===",
                "[DRY-RUN PLAN ONLY — NO DRIVERS MODIFIED AUTOMATICALLY]",
                "",
                "Run as root (or with sudo) over SSH / serial console:",
                "",
                "  1. Unload the GCL kernel module:",
                "     sudo rmmod gcl_kmd",
                "",
                "  2. Reload stock NVIDIA kernel modules:",
                "     sudo modprobe nvidia",
                "     sudo modprobe nvidia_uvm nvidia_modeset nvidia_drm",
                "",
                "  3. Restart the desktop display manager (gdm):",
                "     sudo systemctl start gdm",
                "",
                "  4. Verify NVIDIA driver and GPU health:",
                "     nvidia-smi",
                "",
                "Safety: check `dmesg | tail -n 30` if modprobe reports a busy device.",
            ]
            .join("\n")
        }
    }
}

pub fn run_cli(args: &[String]) -> Result<(), String> {
    match parse_args(args)? {
        DriverCommand::Status => {
            let gpus = detect_pci_gpus();
            let stacks = detect_vendor_stacks();
            print!("{}", format_status_table(&gpus, &stacks));
            Ok(())
        }
        DriverCommand::PlanBind(os) => {
            println!("{}", render_plan_bind(os));
            Ok(())
        }
        DriverCommand::PlanRestore(os) => {
            println!("{}", render_plan_restore(os));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn parse_args_supports_status_and_platform_plans() {
        assert_eq!(parse_args(&s(&["status"])), Ok(DriverCommand::Status));
        assert_eq!(
            parse_args(&s(&["plan-bind"])),
            Ok(DriverCommand::PlanBind(TargetOs::host_default()))
        );
        assert_eq!(
            parse_args(&s(&["plan-bind", "windows"])),
            Ok(DriverCommand::PlanBind(TargetOs::Windows))
        );
        assert_eq!(
            parse_args(&s(&["plan-bind", "LINUX"])),
            Ok(DriverCommand::PlanBind(TargetOs::Linux))
        );
        assert_eq!(
            parse_args(&s(&["plan-restore"])),
            Ok(DriverCommand::PlanRestore(TargetOs::host_default()))
        );
        assert_eq!(
            parse_args(&s(&["plan-restore", "Windows"])),
            Ok(DriverCommand::PlanRestore(TargetOs::Windows))
        );
        assert_eq!(
            parse_args(&s(&["plan-restore", "linux"])),
            Ok(DriverCommand::PlanRestore(TargetOs::Linux))
        );
    }

    #[test]
    fn parse_args_rejects_invalid_commands_and_platforms() {
        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&s(&["bind"])).is_err());
        assert!(parse_args(&s(&["status", "windows"])).is_err());
        assert!(parse_args(&s(&["plan-bind", "macos"])).is_err());
        assert!(parse_args(&s(&["plan-restore", "bsd"])).is_err());
        assert!(parse_args(&s(&["plan-bind", "windows", "extra"])).is_err());
    }

    #[test]
    fn windows_plans_contain_bind_pci_and_expected_infs() {
        let bind = render_plan_bind(TargetOs::Windows);
        assert!(bind.contains("DRY-RUN PLAN ONLY"));
        assert!(bind.contains("bind_pci.exe"));
        assert!(bind.contains("gcl_kmdf.inf"));

        let restore = render_plan_restore(TargetOs::Windows);
        assert!(restore.contains("DRY-RUN PLAN ONLY"));
        assert!(restore.contains("bind_pci.exe"));
        assert!(restore.contains("nv_dispi.inf"));
        assert!(restore.contains("nvidia-smi"));
    }

    #[test]
    fn linux_plans_contain_gdm_rmmod_insmod_and_modprobe() {
        let bind = render_plan_bind(TargetOs::Linux);
        assert!(bind.contains("DRY-RUN PLAN ONLY"));
        assert!(bind.contains("systemctl stop gdm"));
        assert!(bind.contains("rmmod"));
        assert!(bind.contains("insmod"));
        assert!(bind.contains("gcl_kmd.ko"));

        let restore = render_plan_restore(TargetOs::Linux);
        assert!(restore.contains("DRY-RUN PLAN ONLY"));
        assert!(restore.contains("rmmod gcl_kmd"));
        assert!(restore.contains("modprobe nvidia"));
        assert!(restore.contains("systemctl start gdm"));
    }

    #[test]
    fn status_table_formats_all_three_vendors_and_empty_pci() {
        let stacks = vec![
            VendorStackStatus {
                vendor: "nvidia",
                status: "ready".to_string(),
                summary: "CUDA 1 device(s)".to_string(),
            },
            VendorStackStatus {
                vendor: "intel",
                status: "virtual-ready".to_string(),
                summary: "virtual_xe_fleet=16 device(s)".to_string(),
            },
            VendorStackStatus {
                vendor: "amd",
                status: "virtual-ready".to_string(),
                summary: "virtual_amd_fleet=8 device(s)".to_string(),
            },
        ];
        let table = format_status_table(&[], &stacks);
        assert!(table.contains("nvidia"));
        assert!(table.contains("intel"));
        assert!(table.contains("amd"));
        assert!(table.contains("no kernel drivers were modified"));
        assert_eq!(vendor_name_from_pci_id(0x10de), "nvidia");
        assert_eq!(vendor_name_from_pci_id(0x8086), "intel");
        assert_eq!(vendor_name_from_pci_id(0x1002), "amd");
        assert_eq!(vendor_name_from_pci_id(0x1234), "other");
    }
}
