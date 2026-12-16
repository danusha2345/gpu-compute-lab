//! Offline replay on one or more pinned Vulkan adapters or a CPU ICD.
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;
#[path = "support/scanner.rs"]
mod scanner;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    scanner::command(&args)
}
