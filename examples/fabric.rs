//! Enumerate verified PCI functions and attach optional, explicitly bound measurements.
use gpu_compute_lab::{
    driver::Backend,
    fabric::{CudaPeer, Fabric, Measurement},
};
use std::{fs::File, io::Read};

const USAGE: &str = "usage: fabric [--device PCI[=opencl|cuda|vulkan] ... | --pair PCI PCI] [--report PCI-A PCI-B routes.jsonl ...]";
type Selection<'a> = (&'a str, Option<Backend>);
type Attachment<'a> = (&'a str, &'a str, &'a str);

#[derive(Default)]
struct Options<'a> {
    selection: Vec<Selection<'a>>,
    reports: Vec<Attachment<'a>>,
}
fn parse(args: &[String]) -> Result<Options<'_>, String> {
    let mut options = Options::default();
    let mut args = args.iter().map(String::as_str);
    let mut pair = false;
    while let Some(option) = args.next() {
        match option {
            "--device" if !pair => {
                let arg = args.next().ok_or(USAGE)?;
                let sel = match arg.split_once('=') {
                    None => (arg, None),
                    Some((pci, name)) => (
                        pci,
                        Some(match name {
                            "opencl" => Backend::OpenCl,
                            "cuda" => Backend::Cuda,
                            "vulkan" => Backend::Vulkan,
                            _ => return Err(USAGE.into()),
                        }),
                    ),
                };
                options.selection.push(sel);
            }
            "--pair" if options.selection.is_empty() => {
                pair = true;
                for _ in 0..2 {
                    options.selection.push((args.next().ok_or(USAGE)?, None));
                }
            }
            "--report" => options.reports.push((
                args.next().ok_or(USAGE)?,
                args.next().ok_or(USAGE)?,
                args.next().ok_or(USAGE)?,
            )),
            _ => return Err(USAGE.into()),
        }
    }
    Ok(options)
}
fn values(timings: &[Measurement]) -> String {
    timings
        .iter()
        .map(|m| format!("[{},{},{}]", m.bytes, m.median_ns, m.p95_ns))
        .collect::<Vec<_>>()
        .join(",")
}
fn show(fabric: &Fabric) {
    let nodes = fabric.nodes();
    let count = nodes.len();
    let missing = fabric
        .unavailable()
        .iter()
        .map(|(api, _)| format!("\"{}\"", api.name()))
        .collect::<Vec<_>>()
        .join(",");
    println!(
        r#"{{"fabric":1,"nodes":{count},"edges":{},"unavailable":[{missing}],"unidentified":{},"transfer":"NOT_RUN"}}"#,
        count * (count - 1),
        fabric.unidentified()
    );
    for n in nodes {
        let apis = n
            .available
            .iter()
            .map(|api| format!("\"{}\"", api.name()))
            .collect::<Vec<_>>()
            .join(",");
        let vendor = n
            .vendor_id
            .map_or("null".into(), |id| format!("\"{id:04x}\""));
        println!(
            r#"{{"pci":"{}","vendor_id":{vendor},"selected":"{}","apis":[{apis}]}}"#,
            n.pci,
            n.selected.name()
        );
    }
    for e in fabric.edges() {
        let edge = format!(r#""src":"{}","dst":"{}""#, e.source.pci, e.destination.pci);
        let Some(v) = e.evidence else {
            println!(r#"{{{edge},"report":null,"direct":"UNKNOWN","pinned_host":"UNKNOWN"}}"#);
            continue;
        };
        let identity = if v.verified_in_report {
            "verified"
        } else {
            "pci_only"
        };
        let access = match v.cuda_peer {
            CudaPeer::Unknown => "UNKNOWN",
            CudaPeer::Advertised => "SUPPORTED",
            CudaPeer::Unsupported => "UNSUPPORTED",
        };
        let api = v.cuda_api.map_or("null".into(), |n| n.to_string());
        let group = v.vulkan_same_group.map_or("null".into(), |g| g.to_string());
        let host = values(v.pinned_host);
        let independent = values(v.independent);
        println!(
            r#"{{{edge},"report":"{identity}","cuda_api":{api},"vulkan_same_group":{group},"can_access_peer":"{access}","direct":"NOT_RUN","pinned_host":[{host}],"pair_independent":[{independent}]}}"#
        );
    }
}
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    let opts = parse(&args)?;
    let mut fabric = Fabric::discover(&opts.selection)?;
    for (a, b, path) in opts.reports {
        let mut text = String::new();
        File::open(path)
            .and_then(|f| f.take(65537).read_to_string(&mut text))
            .map_err(|e| format!("route_report input: {e}"))?;
        fabric.attach_report(a, b, &text)?;
    }
    show(&fabric);
    Ok(())
}

#[test]
fn accept_per_device_apis_and_multiple_reports() {
    let args = "--device A=cuda --device B --device C=vulkan --report A B one --report C B two"
        .split_whitespace()
        .map(String::from)
        .collect::<Vec<_>>();
    let options = parse(&args).unwrap();
    assert_eq!(
        options.selection,
        [
            ("A", Some(Backend::Cuda)),
            ("B", None),
            ("C", Some(Backend::Vulkan))
        ]
    );
    assert_eq!(options.reports, [("A", "B", "one"), ("C", "B", "two")]);
    for invalid in [
        "--device A=other",
        "--pair A B --device C",
        "--report A B",
        "--pair A",
        "A",
    ] {
        let args = invalid
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        assert!(parse(&args).is_err());
    }
}
