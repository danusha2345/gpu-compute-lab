//! Offline replay on a pinned Vulkan adapter or an isolated CPU ICD.
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;
#[path = "support/scanner.rs"]
mod scanner;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [arg] => scanner::run(arg),
        [mode, a, b] if mode == "--pair" => scanner::pair(a, b),
        _ => Err("usage: scanner_queue --software | <PCI> | --pair <PCI-A> <PCI-B>".into()),
    }
}
