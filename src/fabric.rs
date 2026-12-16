//! Inventory and directed GPU routes. Enumeration never creates compute queues.
//! CUDA access queries and host transfers are distinct, pair-local observations.
use crate::{
    cuda,
    driver::{Adapter, Backend},
    identity, opencl, vulkan,
};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;
type Observation = (Option<String>, Option<u32>);
const BACKENDS: [Backend; 3] = [Backend::OpenCl, Backend::Cuda, Backend::Vulkan];

/// A physical PCI function. Backend order follows the driver's automatic choice.
#[derive(Debug)]
pub struct Node {
    pub pci: String,
    pub vendor_id: Option<u32>,
    pub available: Vec<Backend>,
    pub selected: Backend,
}
impl Node {
    /// Recheck the selected identity before using an adapter in another API.
    pub fn adapter(&self) -> Result<Adapter> {
        Adapter::select(&self.pci, Some(self.selected))
    }
}

/// CUDA access from initiator to owner. No value implies a measured direct copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CudaPeer {
    Unknown,
    Unsupported,
    Advertised,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measurement {
    pub bytes: u64,
    pub median_ns: u64,
    pub p95_ns: u64,
}

/// The identity level and driver version refer only to the imported run.
#[derive(Debug)]
pub struct Evidence<'a> {
    pub verified_in_report: bool,
    pub cuda_api: Option<u32>,
    pub vulkan_same_group: Option<bool>,
    pub cuda_peer: CudaPeer,
    pub pinned_host: &'a [Measurement],
    /// A pair-wide workload. Shared between both directions.
    pub independent: &'a [Measurement],
}
#[derive(Debug)]
pub struct Edge<'a> {
    pub source: &'a Node,
    pub destination: &'a Node,
    pub evidence: Option<Evidence<'a>>,
}

#[derive(Debug)]
struct Report {
    api: Option<u32>,
    same_group: Option<bool>,
    access: [CudaPeer; 2],
    // A -> B, B -> A, independent generation on A and B.
    timings: [Vec<Measurement>; 3],
}

/// O(N + number of measured pairs) storage. Edges are generated lazily.
#[derive(Debug)]
pub struct Fabric {
    nodes: Vec<Node>,
    reports: BTreeMap<(usize, usize), Report>,
    unavailable: Vec<(Backend, String)>,
    unidentified: usize,
}

fn enumerate(api: Backend) -> Result<Vec<Observation>> {
    let plain = match api {
        Backend::Cuda => cuda::addresses()?,
        Backend::OpenCl => opencl::addresses()?,
        Backend::Vulkan => {
            return Ok(vulkan::pci_vendors()?
                .into_iter()
                .map(|(pci, id)| (pci, Some(id)))
                .collect());
        }
    };
    Ok(plain.into_iter().map(|pci| (pci, None)).collect())
}

impl Fabric {
    /// An empty selection enumerates all addressable devices. Each requested
    /// PCI appears once, optionally pinned to a specific API. No queue is opened.
    pub fn discover(selection: &[(&str, Option<Backend>)]) -> Result<Self> {
        let fabric = Self::collect(selection, enumerate)?;
        for node in fabric.nodes() {
            identity::require_pci(Some(&node.pci))?;
            if !selection.is_empty() {
                node.adapter()?;
            }
        }
        Ok(fabric)
    }

    fn collect(
        selection: &[(&str, Option<Backend>)],
        mut probe: impl FnMut(Backend) -> Result<Vec<Observation>>,
    ) -> Result<Self> {
        let mut requested = BTreeMap::new();
        for &(addr, api) in selection {
            let pci = identity::canonical_pci(addr)?;
            if requested.insert(pci.clone(), api).is_some() {
                return Err(format!("duplicate selection {pci}"));
            }
        }
        let mut found = BTreeMap::<String, Node>::new();
        let mut unavailable = Vec::new();
        let mut unidentified = 0;
        for api in BACKENDS {
            let entries = match probe(api) {
                Ok(rows) => rows,
                Err(e) => {
                    unavailable.push((api, e));
                    continue;
                }
            };
            for (addr, vendor) in entries {
                let Some(addr) = addr else {
                    unidentified += 1;
                    continue;
                };
                let pci = identity::canonical_pci(&addr)?;
                if !requested.is_empty() && !requested.contains_key(&pci) {
                    continue;
                }
                let node = found.entry(pci.clone()).or_insert_with(|| Node {
                    pci: pci.clone(),
                    vendor_id: None,
                    available: Vec::new(),
                    selected: api,
                });
                if node.available.contains(&api) {
                    return Err(format!("ambiguous {} PCI {pci}", api.name()));
                }
                if let Some(id) = vendor
                    && node.vendor_id.replace(id).is_some_and(|old| old != id)
                {
                    return Err(format!("conflicting vendor IDs for {pci}"));
                }
                node.available.push(api);
            }
        }
        for (pci, preferred) in requested {
            let node = found
                .get_mut(&pci)
                .ok_or_else(|| format!("no verified match for {pci}"))?;
            if let Some(api) = preferred {
                if !node.available.contains(&api) {
                    return Err(format!("{} unavailable for {pci}", api.name()));
                }
                node.selected = api;
            }
        }
        if found.is_empty() {
            return Err(format!(
                "no GPUs with usable PCI identity ({unidentified} unidentified, {} unavailable APIs)",
                unavailable.len()
            ));
        }
        Ok(Self {
            nodes: found.into_values().collect(),
            reports: BTreeMap::new(),
            unavailable,
            unidentified,
        })
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
    pub fn unavailable(&self) -> &[(Backend, String)] {
        &self.unavailable
    }
    /// Number of unaddressable API observations, possibly of the same GPU.
    pub fn unidentified(&self) -> usize {
        self.unidentified
    }

    fn indices(&self, a: &str, b: &str) -> Result<(usize, usize)> {
        let index = |addr: &str| {
            let pci = identity::canonical_pci(addr)?;
            self.nodes
                .binary_search_by(|n| n.pci.cmp(&pci))
                .map_err(|_| format!("PCI {pci} outside inventory"))
        };
        let (i, j) = (index(a)?, index(b)?);
        if i == j {
            return Err("route requires distinct PCI addresses".into());
        }
        Ok((i, j))
    }
    /// Bind a complete route_report v1 JSONL to a declared, ordered pair.
    /// Reject re-import in either direction. Never infer data for other pairs.
    pub fn attach_report(&mut self, a: &str, b: &str, jsonl: &str) -> Result<()> {
        let (i, j) = self.indices(a, b)?;
        if self.reports.contains_key(&(i, j)) || self.reports.contains_key(&(j, i)) {
            return Err("pair already has a report".into());
        }
        for node in [&self.nodes[i], &self.nodes[j]] {
            if !node.available.contains(&Backend::Cuda)
                || node.vendor_id.is_some_and(|id| id != 0x10de)
            {
                return Err(format!(
                    "CUDA report conflicts with current inventory at {}",
                    node.pci
                ));
            }
        }
        let report = Report::parse([&self.nodes[i].pci, &self.nodes[j].pci], jsonl)?;
        self.reports.insert((i, j), report);
        Ok(())
    }
    fn link(&self, i: usize, j: usize) -> Edge<'_> {
        let measured = self
            .reports
            .get(&(i, j))
            .map(|r| (r, 0))
            .or_else(|| self.reports.get(&(j, i)).map(|r| (r, 1)));
        Edge {
            source: &self.nodes[i],
            destination: &self.nodes[j],
            evidence: measured.map(|(r, k)| Evidence {
                verified_in_report: r.api.is_some(),
                cuda_api: r.api,
                vulkan_same_group: r.same_group,
                cuda_peer: r.access[k],
                pinned_host: &r.timings[k],
                independent: &r.timings[2],
            }),
        }
    }
    pub fn edge(&self, source: &str, destination: &str) -> Result<Edge<'_>> {
        let (i, j) = self.indices(source, destination)?;
        Ok(self.link(i, j))
    }
    pub fn edges(&self) -> impl Iterator<Item = Edge<'_>> {
        (0..self.nodes.len()).flat_map(move |i| {
            (0..self.nodes.len())
                .filter(move |&j| i != j)
                .map(move |j| self.link(i, j))
        })
    }
}

// The producer has one compact, ordered, flat schema. Accept only its exact
// tokens instead of silently handling arbitrary JSON (duplicates, escapes, etc.).
const SIZES: [u64; 5] = [4096, 65536, 1048576, 16777216, 67108864];
const BAD: &str = "malformed or inconsistent route_report v1";
struct Row<'a>(std::str::Split<'a, char>);
impl<'a> Row<'a> {
    fn next(lines: &mut std::str::Lines<'a>) -> Result<Self> {
        let s = lines
            .next()
            .and_then(|s| s.strip_prefix('{'))
            .and_then(|s| s.strip_suffix('}'))
            .ok_or(BAD)?;
        Ok(Self(s.split(',')))
    }
    fn value(&mut self, key: &str) -> Result<&'a str> {
        self.0
            .next()
            .and_then(|s| s.strip_prefix(&format!("\"{key}\":")))
            .ok_or_else(|| BAD.into())
    }
    fn expect(&mut self, key: &str, want: &str) -> Result<()> {
        if self.value(key)? != want {
            return Err(format!("route_report mismatch for {key}"));
        }
        Ok(())
    }
    fn text(&mut self, key: &str, want: &str) -> Result<()> {
        self.expect(key, &format!("\"{want}\""))
    }
    fn number(&mut self, key: &str) -> Result<u64> {
        let s = self.value(key)?;
        let n = s.parse::<u64>().map_err(|_| BAD)?;
        if n.to_string() != s {
            return Err(BAD.into());
        }
        Ok(n)
    }
    fn finish(mut self) -> Result<()> {
        if self.0.next().is_some() {
            return Err(BAD.into());
        }
        Ok(())
    }
}

impl Report {
    fn parse(pair: [&str; 2], text: &str) -> Result<Self> {
        if text.len() > 65536 {
            return Err("oversized route_report".into());
        }
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        let mut h = Row::next(&mut lines)?;
        h.expect("schema", "1")?;
        h.text("a", pair[0])?;
        h.text("b", pair[1])?;
        let api = match h.value("identity")? {
            "\"verified\"" => {
                let v = u32::try_from(h.number("cuda_api")?).map_err(|_| BAD)?;
                if v == 0 {
                    return Err(BAD.into());
                }
                Some(v)
            }
            "\"pci_only\"" => {
                h.expect("cuda_api", "null")?;
                None
            }
            _ => return Err(BAD.into()),
        };
        let same_group = match h.value("vulkan_same_group")? {
            "true" => Some(true),
            "false" => Some(false),
            "null" => None,
            _ => return Err(BAD.into()),
        };
        h.expect("samples", "21")?;
        h.expect("warmup", "1")?;
        let windows = match h.value("cpu_clock")? {
            "\"GetThreadTimes\"" => true,
            "\"CLOCK_THREAD_CPUTIME_ID\"" => false,
            _ => return Err(BAD.into()),
        };
        h.expect("corruption_rejected", "2")?;
        h.finish()?;
        let mut access = [CudaPeer::Unknown; 2];
        for (i, slot) in access.iter_mut().enumerate() {
            let mut r = Row::next(&mut lines)?;
            r.text("route", "DIRECT")?;
            r.text("initiator", pair[i])?;
            r.text("owner", pair[1 - i])?;
            let (cap, reason) = match r.value("can_access_peer")? {
                "\"SUPPORTED\"" => (CudaPeer::Advertised, "NOT_MEASURED"),
                "\"UNSUPPORTED\"" => (CudaPeer::Unsupported, "CUDA_UNSUPPORTED"),
                "\"UNKNOWN\"" => (CudaPeer::Unknown, "CUDA_UNKNOWN"),
                _ => return Err(BAD.into()),
            };
            r.text("status", "NOT_RUN")?;
            r.text("reason", reason)?;
            r.finish()?;
            *slot = cap;
        }
        let mut timings: [Vec<Measurement>; 3] = Default::default();
        for bytes in SIZES {
            for (i, dst) in timings.iter_mut().enumerate() {
                let mut r = Row::next(&mut lines)?;
                if i == 2 {
                    r.text("route", "INDEPENDENT")?;
                    r.text("work", "generate_per_gpu")?;
                } else {
                    r.text("route", "PINNED_HOST")?;
                    r.text("src", pair[i])?;
                    r.text("dst", pair[1 - i])?;
                }
                r.text("status", "PASS")?;
                if r.number("bytes")? != bytes
                    || r.number("timed_copy_bytes")? != if i == 2 { 0 } else { 42 * bytes }
                {
                    return Err("unexpected route size or traffic".into());
                }
                let median_ns = r.number("median_ns")?;
                let p95_ns = r.number("p95_ns")?;
                let cpu = r.number("thread_cpu_ns")?;
                let zeros = r.number("cpu_zero_samples")?;
                if median_ns == 0
                    || median_ns > p95_ns
                    || zeros > 21
                    || (zeros == 21) != (cpu == 0)
                    || cpu < 21 - zeros
                {
                    return Err(BAD.into());
                }
                if windows {
                    r.number("thread_cycles")?;
                }
                if i != 2 {
                    r.expect(
                        "payload_GBs",
                        &format!("{:.5}", bytes as f64 / median_ns as f64),
                    )?;
                }
                r.finish()?;
                dst.push(Measurement {
                    bytes,
                    median_ns,
                    p95_ns,
                });
            }
        }
        if lines.next().is_some() {
            return Err("unexpected extra route_report record".into());
        }
        Ok(Self {
            api,
            same_group,
            access,
            timings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Backend::*;
    const A: &str = "0000:01:00.0";
    const B: &str = "0000:21:00.0";
    const C: &str = "0000:31:00.0";
    const AMD: &str = "0000:0a:00.0";
    const INTEL: &str = "0001:0a:00.0";
    const OTHER: &str = "0000:54:02.5";

    fn snapshot(api: Backend) -> Result<Vec<Observation>> {
        let rows = match api {
            Cuda => vec![(C, None), (B, None), ("00000000:01:00.0", None)],
            OpenCl => vec![(INTEL, None), (AMD, None), (A, None)],
            Vulkan => vec![
                (AMD, Some(0x1002)),
                (A, Some(0x10de)),
                (B, Some(0x10de)),
                (C, Some(0x10de)),
                (INTEL, Some(0x8086)),
                (OTHER, Some(0x1234)),
            ],
        };
        Ok(rows.into_iter().map(|(p, v)| (Some(p.into()), v)).collect())
    }
    #[test]
    fn single_gpu_without_cuda_has_no_edges() {
        let f = Fabric::collect(&[], |api| match api {
            Vulkan => Ok(vec![(Some(AMD.into()), Some(0x1002)), (None, None)]),
            _ => Err("API unavailable".into()),
        })
        .unwrap();
        assert_eq!(f.nodes().len(), 1);
        assert_eq!(f.unavailable().len(), 2);
        assert_eq!(f.unidentified(), 1);
        assert_eq!(f.edges().count(), 0);
        assert!(f.edge(AMD, AMD).is_err());
    }
    #[test]
    fn discover_all_vendors_without_inventing_connectivity() {
        let f = Fabric::collect(&[], snapshot).unwrap();
        assert_eq!(f.nodes().len(), 6);
        let e = f.edge(AMD, INTEL).unwrap();
        assert_eq!(
            (e.source.vendor_id, e.destination.vendor_id),
            (Some(0x1002), Some(0x8086))
        );
        assert_eq!(
            f.edge(A, OTHER).unwrap().destination.vendor_id,
            Some(0x1234)
        );
        assert_eq!(
            f.edge(A, OTHER).unwrap().source.available,
            [OpenCl, Cuda, Vulkan]
        );
        let mut links = std::collections::BTreeSet::new();
        for edge in f.edges() {
            assert!(edge.evidence.is_none());
            assert_ne!(edge.source.pci, edge.destination.pci);
            assert!(links.insert((&edge.source.pci, &edge.destination.pci)));
        }
        assert_eq!(links.len(), 30);
        let f = Fabric::collect(
            &[(A, Some(Cuda)), (AMD, Some(OpenCl)), (INTEL, Some(Vulkan))],
            snapshot,
        )
        .unwrap();
        assert_eq!(f.edges().count(), 6);
        for (pci, api) in [(A, Cuda), (AMD, OpenCl), (INTEL, Vulkan)] {
            assert_eq!(
                f.nodes().iter().find(|n| n.pci == pci).unwrap().selected,
                api
            );
        }
        assert!(f.edge(A, B).is_err());
    }
    #[test]
    fn reject_ambiguous_or_missing_pins() {
        for bad in [
            [(AMD, None), ("00000000:0A:00.0", Some(Vulkan))],
            [(INTEL, Some(Cuda)), (A, None)],
            [(A, None), ("0000:33:00.0", None)],
        ] {
            assert!(Fabric::collect(&bad, snapshot).is_err());
        }
        assert!(Fabric::collect(&[], |_| Ok(vec![(None, None)])).is_err());
        assert!(Fabric::collect(&[], |_| Ok(vec![(Some(A.into()), None); 2])).is_err());
        assert!(
            Fabric::collect(&[], |api| Ok(vec![(
                Some(A.into()),
                Some(if api == Vulkan { 0x1002 } else { 0x10de })
            )]))
            .is_err()
        );
    }

    fn sample(a: &str, b: &str) -> String {
        let mut lines = vec![
            format!(
                r#"{{"schema":1,"a":"{a}","b":"{b}","identity":"pci_only","cuda_api":null,"vulkan_same_group":true,"samples":21,"warmup":1,"cpu_clock":"CLOCK_THREAD_CPUTIME_ID","corruption_rejected":2}}"#
            ),
            format!(
                r#"{{"route":"DIRECT","initiator":"{a}","owner":"{b}","can_access_peer":"SUPPORTED","status":"NOT_RUN","reason":"NOT_MEASURED"}}"#
            ),
            format!(
                r#"{{"route":"DIRECT","initiator":"{b}","owner":"{a}","can_access_peer":"UNSUPPORTED","status":"NOT_RUN","reason":"CUDA_UNSUPPORTED"}}"#
            ),
        ];
        for bytes in SIZES {
            for (src, dst, median) in [(a, b, 128), (b, a, 256)] {
                let rate = bytes as f64 / median as f64;
                let traffic = 42 * bytes;
                lines.push(format!(r#"{{"route":"PINNED_HOST","src":"{src}","dst":"{dst}","status":"PASS","bytes":{bytes},"timed_copy_bytes":{traffic},"median_ns":{median},"p95_ns":512,"thread_cpu_ns":21,"cpu_zero_samples":0,"payload_GBs":{rate:.5}}}"#));
            }
            lines.push(format!(r#"{{"route":"INDEPENDENT","work":"generate_per_gpu","status":"PASS","bytes":{bytes},"timed_copy_bytes":0,"median_ns":22,"p95_ns":44,"thread_cpu_ns":0,"cpu_zero_samples":21}}"#));
        }
        lines.join("\n")
    }
    #[test]
    fn evidence_is_directional_and_never_transitive() {
        let mut f = Fabric::collect(&[], snapshot).unwrap();
        f.attach_report(A, B, &sample(A, B)).unwrap();
        let bc = sample(B, C)
            .replace("\"SUPPORTED\"", "\"UNKNOWN\"")
            .replace("NOT_MEASURED", "CUDA_UNKNOWN");
        f.attach_report(B, C, &bc).unwrap();
        assert_eq!(f.edges().filter(|e| e.evidence.is_some()).count(), 4);
        assert!(f.edge(A, C).unwrap().evidence.is_none());
        assert!(f.edge(AMD, OTHER).unwrap().evidence.is_none());
        assert_eq!(
            f.edge(B, C).unwrap().evidence.unwrap().cuda_peer,
            CudaPeer::Unknown
        );
        let ab = f.edge(A, B).unwrap().evidence.unwrap();
        let ba = f.edge(B, A).unwrap().evidence.unwrap();
        assert!(!ab.verified_in_report);
        assert_eq!(ab.cuda_peer, CudaPeer::Advertised);
        assert_eq!(ba.cuda_peer, CudaPeer::Unsupported);
        assert_eq!(ab.pinned_host[0].median_ns, 128);
        assert_eq!(ba.pinned_host[0].median_ns, 256);
        assert_eq!(ab.independent, ba.independent);
        assert!(f.attach_report(B, A, &sample(B, A)).is_err());
    }
    #[test]
    fn conflicting_reports_leave_no_partial_state() {
        let mut f = Fabric::collect(&[], snapshot).unwrap();
        let source = sample(A, B);
        for bad in [
            sample(B, A),
            sample(A, C),
            source.replace("NOT_RUN", "PASS"),
            source.replace("\"bytes\":4096", "\"bytes\":2048"),
            source.replace("512", "1"),
            source.replace("32.00000", "99.00000"),
            source.replace("\"schema\":1", "\"schema\":1,\"schema\":1"),
            source.replace("\"pci_only\"", "\"verified\""),
            source.lines().take(17).collect::<Vec<_>>().join("\n"),
            format!("{source}\n{source}"),
        ] {
            assert!(f.attach_report(A, B, &bad).is_err());
        }
        assert!(f.attach_report(A, AMD, &sample(A, AMD)).is_err());
        assert!(f.edges().all(|e| e.evidence.is_none()));
        f.attach_report(A, B, &source).unwrap();
    }

    #[test]
    #[ignore = "offline replay of a verified 2G routes.jsonl supplied via GCL_ROUTES_V1"]
    fn archived_report() {
        let text = std::fs::read_to_string(std::env::var_os("GCL_ROUTES_V1").unwrap()).unwrap();
        let mut f = Fabric::collect(&[], snapshot).unwrap();
        f.attach_report(A, B, &text).unwrap();
        assert_eq!(f.edges().filter(|e| e.evidence.is_some()).count(), 2);
        for (a, b) in [(A, B), (B, A)] {
            let e = f.edge(a, b).unwrap().evidence.unwrap();
            assert!(e.verified_in_report);
            assert_eq!(e.pinned_host.len(), 5);
            assert_eq!(e.cuda_peer, CudaPeer::Unsupported);
        }
    }
}
