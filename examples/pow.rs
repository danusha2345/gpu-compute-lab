//! Local fixed SHA-256d test. No pool, network client, wallet or external work.
#[path = "support/mining.rs"]
mod mining;
#[path = "support/probes.rs"]
mod probes;
#[path = "support/scanner.rs"]
mod scanner;
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    scheduler::{self, Device, Pool},
};

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, target] if cmd == "queue" => scanner::run(target),
        [cmd, mode, a, b] if cmd == "queue" && mode == "--pair" => scanner::pair(a, b),
        [cmd, pci] if cmd == "compare" => {
            probes::compare(&Adapter::select(pci, Some(Backend::Vulkan))?)
        }
        [cmd, pci] if cmd == "switch" => {
            probes::switch(Adapter::select(pci, Some(Backend::Vulkan))?)
        }
        [pci] if pci != "multi" => {
            let gpu = Adapter::select(pci, Some(Backend::Vulkan))?;
            mining::calibrate(&gpu, true)?;
            Ok(())
        }
        [cmd, addresses @ ..]
            if cmd == "multi" && !addresses.is_empty() && addresses.len() <= 16 =>
        {
            let specs: Vec<_> = addresses.iter().map(|p| format!("vulkan@{p}")).collect();
            let adapters = scheduler::select(&specs)?;
            let devices = adapters
                .iter()
                .map(|a| Device {
                    node: "local".into(),
                    pci: a.pci().to_string(),
                    backend: a.backend(),
                })
                .collect();
            let pool = Pool::build(devices, mining::WORDS, move |i| {
                mining::calibrate(&adapters[i], false)
            })?;
            mining::verify(pool)
        }
        _ => Err(
            "usage: pow [compare|switch] <PCI> | pow multi <PCI> ... | pow queue <PCI|--software> | pow queue --pair <PCI-A> <PCI-B>"
                .into(),
        ),
    }
}
