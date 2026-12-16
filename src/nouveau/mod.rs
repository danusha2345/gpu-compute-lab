//! Linux x86_64 userspace driver for a fixed GA10x copy diagnostic.
//! nouveau owns RAMFC, GSP, channel scheduling, page tables and doorbells.
//! Each invocation uses a fresh DRM file. No bare physical addresses.
mod batch;
#[path = "../../kernel/ce.rs"]
mod ce;
mod io;
use crate::transfer::plan;
#[cfg(test)]
mod tests;
mod uapi;

use self::{
    batch::*,
    io::{Device, Mapping, Request},
    uapi::*,
};
use std::{
    fs::{self, File},
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    time::Instant,
};
type Result<T> = std::result::Result<T, String>;

// File-private NVIF object identity. This is not an address or a doorbell token.
const COPY_OBJECT: u64 = 1;
const KERNEL_BASE: u64 = 1 << 39;

fn open_render(pci: &str, active: bool) -> Result<File> {
    let root = Path::new("/sys/bus/pci/devices").join(pci);
    let error = |e| format!("PCI {pci}: {e}");
    let vendor = fs::read_to_string(root.join("vendor")).map_err(error)?;
    if vendor.trim() != "0x10de" {
        return Err(format!("PCI {pci} is not NVIDIA"));
    }
    let driver = fs::read_link(root.join("driver")).map_err(error)?;
    if driver.file_name().and_then(|s| s.to_str()) != Some("nouveau") {
        return Err(format!("PCI {pci} is not bound to nouveau"));
    }
    if active
        && fs::read_to_string(root.join("boot_vga"))
            .map_err(error)?
            .trim()
            != "0"
    {
        return Err("refusing to submit on the boot VGA adapter".into());
    }
    let entries = fs::read_dir(root.join("drm")).map_err(error)?;
    let mut found = None;
    for entry in entries {
        let name = entry.map_err(error)?.file_name();
        let Some(minor) = name.to_str().and_then(render_minor) else {
            continue;
        };
        if found.replace((name, minor)).is_some() {
            return Err("ambiguous DRM render node".into());
        }
    }
    let (name, minor) = found.ok_or("no native DRM render node for that PCI address")?;
    let file = File::options()
        .read(true)
        .write(true)
        .open(Path::new("/dev/dri").join(name))
        .map_err(error)?;
    let meta = file.metadata().map_err(error)?;
    let device = fs::canonicalize(format!("/sys/dev/char/226:{minor}/device")).map_err(error)?;
    if !meta.file_type().is_char_device()
        || meta.rdev() != (226 << 8) + u64::from(minor)
        || device != fs::canonicalize(root).map_err(error)?
    {
        return Err("DRM render node does not match selected PCI device".into());
    }
    Ok(file)
}

fn render_minor(s: &str) -> Option<u8> {
    let n: u8 = s.strip_prefix("renderD")?.parse().ok()?;
    (n >= 128 && s == format!("renderD{n}")).then_some(n)
}

fn capabilities(d: &mut impl Device) -> Result<String> {
    let mut name = [0u8; 32];
    let mut v = DrmVersion {
        name_len: name.len(),
        name: name.as_mut_ptr() as u64,
        ..Default::default()
    };
    d.call(Request::DrmVersion(&mut v))?;
    let version = (v.version_major, v.version_minor, v.version_patchlevel);
    if name.get(..v.name_len) != Some(b"nouveau".as_slice()) {
        return Err("DRM driver is not nouveau".into());
    }
    // Same minimum as Mesa's transfer-only queue (IRQ and fence fixes).
    if version < (1, 4, 1) || version.0 != 1 {
        return Err(format!(
            "dedicated copy channel requires nouveau DRM 1.4.1+ (got {version:?})"
        ));
    }
    let mut chip = GetParam {
        param: NOUVEAU_GETPARAM_CHIPSET_ID,
        value: 0,
    };
    d.call(Request::GetParam(&mut chip))?;
    if !matches!(chip.value, 0x172..=0x174 | 0x176 | 0x177) {
        return Err(format!(
            "unsupported chipset {:#x}, expected GA10x",
            chip.value
        ));
    }
    let mut limit = GetParam {
        param: NOUVEAU_GETPARAM_EXEC_PUSH_MAX,
        value: 0,
    };
    d.call(Request::GetParam(&mut limit))?;
    if limit.value == 0 {
        return Err("DRM EXEC unavailable".into());
    }
    Ok(format!(
        "nouveau={}.{}.{} chipset={:#x} exec_max={}",
        version.0, version.1, version.2, chip.value, limit.value
    ))
}

fn selected(pci: &str, active: Option<&str>) -> Result<(File, String)> {
    let bdf = crate::identity::canonical_pci(pci)?;
    if let Some(mode) = active
        && std::env::var_os("GCL_REQUIRE_PCI").is_none()
    {
        return Err(format!("{mode} requires GCL_REQUIRE_PCI"));
    }
    crate::identity::require_pci(Some(&bdf))?;
    let mut device = open_render(&bdf, active.is_some())?;
    let info = capabilities(&mut device)?;
    Ok((device, format!("pci={bdf} {info}")))
}

/// A probe queries the driver only. Active paths additionally require
/// GCL_REQUIRE_PCI to match the explicit BDF. They never change driver bindings.
pub fn run(pci: &str, copy: bool) -> Result<String> {
    let (mut device, info) = selected(pci, copy.then_some("nouveau-copy"))?;
    if !copy {
        return Ok(format!("{info} submissions=0"));
    }
    execute(&mut device)?;
    Ok(format!(
        "{info} class=c7b5 submissions={} copies={} semaphores={} payload_bytes={} checked_bytes={CHECKED} cleanup=ok",
        plan::WAVES,
        plan::WAVES * plan::BATCH,
        plan::WAVES * PACKETS,
        plan::PAYLOAD_BYTES
    ))
}

/// Reuse one VM, CE channel, object and pair of BOs across all submissions.
pub fn stress(pci: &str) -> Result<String> {
    let (mut device, info) = selected(pci, Some("nouveau-stress"))?;
    let stats = exercise(&mut device, true)?;
    Ok(format!("{info} {}", stats.report()))
}

#[derive(Default)]
struct Session {
    channel: Option<ChannelAlloc>,
    engine: bool,
    buffers: [Option<GemInfo>; 2],
    mapped: usize,
    sync: Option<u32>,
    pending: bool,
}

fn bind(d: &mut impl Device, addr: u64, handle: Option<u32>) -> Result<()> {
    let op = VmBindOp {
        op: if handle.is_some() {
            DRM_NOUVEAU_VM_BIND_OP_MAP
        } else {
            DRM_NOUVEAU_VM_BIND_OP_UNMAP
        },
        handle: handle.unwrap_or_default(),
        addr,
        range: SIZE as u64,
        ..Default::default()
    };
    // Synchronous VM_BIND. The kernel copies the operation during the call.
    d.call(Request::VmBind(&mut VmBind {
        op_count: 1,
        op_ptr: std::ptr::from_ref(&op) as u64,
        ..Default::default()
    }))
}

impl Session {
    fn start(&mut self, d: &mut impl Device) -> Result<(u32, Mapping)> {
        d.call(Request::VmInit(&mut VmInit {
            kernel_managed_addr: KERNEL_BASE,
            kernel_managed_size: KERNEL_BASE,
        }))?;
        let mut ch = ChannelAlloc {
            fb_ctxdma_handle: u32::MAX,
            tt_ctxdma_handle: NOUVEAU_FIFO_ENGINE_CE,
            ..Default::default()
        };
        d.call(Request::ChannelAlloc(&mut ch))?;
        self.channel = Some(ch);
        let id = u32::try_from(ch.channel).map_err(|_| "negative channel ID")?;
        if ch.pushbuf_domains & NOUVEAU_GEM_DOMAIN_GART == 0 {
            return Err("channel does not support GART command buffers".into());
        }
        let header = |kind| NvifHeader {
            kind,
            route: NVIF_IOCTL_V0_ROUTE_HIDDEN,
            token: u64::from(id),
            ..Default::default()
        };
        let mut list = NvifSclass {
            header: header(NVIF_IOCTL_V0_SCLASS),
            count: NVIF_CLASS_CAPACITY as u8,
            ..Default::default()
        };
        d.call(Request::NvifSclass(&mut list))?;
        let classes = list
            .classes
            .get(..usize::from(list.count))
            .ok_or("truncated NVIF class list")?;
        if !classes.iter().any(|c| c.oclass == ce::CLASS as i32) {
            return Err("channel does not advertise C7B5".into());
        }
        d.call(Request::NvifNew(&mut NvifNew {
            header: header(NVIF_IOCTL_V0_NEW),
            object: COPY_OBJECT,
            token: COPY_OBJECT,
            oclass: ce::CLASS as i32,
            ..Default::default()
        }))?;
        self.engine = true;
        let mut offset = 0;
        for (i, (addr, domain)) in [
            (HOST, NOUVEAU_GEM_DOMAIN_GART),
            (VIDEO, NOUVEAU_GEM_DOMAIN_VRAM),
        ]
        .into_iter()
        .enumerate()
        {
            let flags = if i == 0 {
                NOUVEAU_GEM_DOMAIN_COHERENT | NOUVEAU_GEM_DOMAIN_MAPPABLE
            } else {
                0
            };
            let mut alloc = GemNew {
                info: GemInfo {
                    domain: domain | flags,
                    size: SIZE as u64,
                    ..Default::default()
                },
                ..Default::default()
            };
            d.call(Request::GemNew(&mut alloc))?;
            let bo = alloc.info;
            self.buffers[i] = Some(bo);
            if bo.handle == 0 || bo.size < SIZE as u64 || bo.domain & domain == 0 {
                return Err(format!("invalid GEM allocation {i}"));
            }
            if i == 0 {
                offset = bo.map_handle;
            }
            bind(d, addr, Some(bo.handle))?;
            self.mapped += 1;
        }
        Ok((id, Mapping::new(d.file(), offset, SIZE)?))
    }

    fn submit(&mut self, d: &mut impl Device, channel: u32, batch: &Batch) -> Result<()> {
        let mut sync = SyncobjCreate::default();
        d.call(Request::SyncobjCreate(&mut sync))?;
        self.sync = Some(sync.handle);
        let push = ExecPush {
            va: batch.push_va(),
            va_len: PUSH_BYTES,
            flags: 0,
        };
        let signal = NvSync {
            flags: DRM_NOUVEAU_SYNC_SYNCOBJ,
            handle: sync.handle,
            timeline_value: 0,
        };
        let mut exec = Exec {
            channel,
            push_count: 1,
            sig_count: 1,
            push_ptr: std::ptr::from_ref(&push) as u64,
            sig_ptr: std::ptr::from_ref(&signal) as u64,
            ..Default::default()
        };
        // An interrupted submit may already be visible to the scheduler.
        // Never resubmit it or tear down individual mappings on uncertainty.
        self.pending = true;
        d.call(Request::Exec(&mut exec))?;
        let mut wait = SyncobjWait {
            handles: std::ptr::from_ref(&sync.handle) as u64,
            count_handles: 1,
            timeout_nsec: io::deadline()?,
            flags: DRM_SYNCOBJ_WAIT_FLAGS_WAIT_ALL,
            ..Default::default()
        };
        d.call(Request::SyncobjWait(&mut wait))?;
        self.pending = false;
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        self.destroy_sync(d)
    }

    fn destroy_sync(&mut self, d: &mut impl Device) -> Result<()> {
        if let Some(handle) = self.sync.take() {
            d.call(Request::SyncobjDestroy(&mut SyncobjDestroy {
                handle,
                pad: 0,
            }))?;
        }
        Ok(())
    }

    fn close(&mut self, d: &mut impl Device) -> Result<()> {
        if self.pending {
            return Err(
                "unconfirmed EXEC, leaving channel and mappings to private DRM file teardown"
                    .into(),
            );
        }
        self.destroy_sync(d)?;
        for i in (0..self.mapped).rev() {
            bind(d, [HOST, VIDEO][i], None)?;
        }
        for bo in self.buffers.iter().rev().flatten() {
            d.call(Request::GemClose(&mut GemClose {
                handle: bo.handle,
                pad: 0,
            }))?;
        }
        if self.engine {
            d.call(Request::NvifDel(&mut NvifHeader {
                kind: NVIF_IOCTL_V0_DEL,
                owner: NVIF_IOCTL_V0_OWNER_ANY,
                object: COPY_OBJECT,
                ..Default::default()
            }))?;
        }
        if let Some(ch) = self.channel {
            d.call(Request::ChannelFree(&mut ChannelFree {
                channel: ch.channel,
            }))?;
            if ch.notifier_handle != 0 {
                d.call(Request::GemClose(&mut GemClose {
                    handle: ch.notifier_handle,
                    pad: 0,
                }))?;
            }
        }
        Ok(())
    }
}

fn execute(d: &mut impl Device) -> Result<()> {
    exercise(d, false).map(drop)
}

#[derive(Debug)]
struct Stats {
    elapsed: u128,
    waits: Vec<u128>,
}
impl Stats {
    fn report(&self) -> String {
        let mut samples = self.waits.clone();
        samples.sort_unstable();
        let n = samples.len();
        let copies = n * plan::BATCH;
        format!(
            "class=c7b5 channels=1 push_slots={PUSH_SLOTS} slot_cycles={} submissions={n} sync_waits={n} copies={copies} semaphores={} payload_bytes={} checked_bytes={} gart_audited_bytes={} first_sequence={} last_sequence={} loop_ns={} submit_wait_p50_ns={} submit_wait_p95_ns={} cleanup=ok",
            n / PUSH_SLOTS,
            n * PACKETS,
            copies * plan::LENGTH as usize,
            n * FRAME,
            n * SIZE,
            plan::START + 1,
            plan::START + copies as u64,
            self.elapsed,
            samples[n.div_ceil(2) - 1],
            samples[(95 * n).div_ceil(100) - 1]
        )
    }
}

fn exercise(d: &mut impl Device, rotate: bool) -> Result<Stats> {
    let mut s = Session::default();
    let result = (|| -> Result<Stats> {
        let (channel, mut map) = s.start(d)?;
        let waves = if rotate { STRESS_WAVES } else { plan::WAVES };
        let mut shadow = rotate.then(|| vec![plan::GUARD; SIZE / 4]);
        if let Some(words) = &shadow {
            map.upload(0, words);
        }
        let mut waits = Vec::with_capacity(waves);
        let start = Instant::now();
        for wave in 0..waves {
            let b = Batch::new(wave, rotate)?;
            b.publish(&mut map);
            let submitted = Instant::now();
            s.submit(d, channel, &b)
                .map_err(|e| format!("wave {wave}: {e}"))?;
            waits.push(submitted.elapsed().as_nanos());
            b.verify(&map).map_err(|e| format!("wave {wave}: {e}"))?;
            if let Some(words) = &mut shadow {
                b.audit(&map, words)
                    .map_err(|e| format!("wave {wave}: {e}"))?;
            }
        }
        Ok(Stats {
            elapsed: start.elapsed().as_nanos(),
            waits,
        })
    })();
    match (result, s.close(d)) {
        (Err(e), Err(c)) => Err(format!("{e}, cleanup: {c}")),
        (Err(e), _) => Err(e),
        (_, Err(c)) => Err(format!("cleanup: {c}")),
        (Ok(stats), Ok(())) => Ok(stats),
    }
}
