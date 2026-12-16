//! Linux only. The real MAP_SHARED mapping is backed by a private memfd.
//! No render node or kernel DRM ioctl is used by this transport.
use super::*;
use std::os::{fd::FromRawFd, unix::fs::FileExt};

unsafe extern "C" {
    fn memfd_create(name: *const std::ffi::c_char, flags: u32) -> i32;
}

// Independent test layout. A nonzero mmap offset catches use of bo.offset
// or the GPU VA in place of bo.map_handle.
const GART: u64 = 0x1_0000_0000;
const VRAM: u64 = 0x2_0000_0000;
const GART_FILE: u64 = 4096;
const VRAM_FILE: u64 = GART_FILE + 65536;
const CH: u32 = 17;
const NOTIFIER: u32 = 73;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    None,
    OtherDriver,
    OldDrm,
    OtherChip,
    NoPush,
    NoGart,
    WrongClass,
    Truncated,
    New,
    BindVideo,
    MmapOffset,
    Submit(usize),
    Timeout(usize),
    Marker(usize, usize),
    Stale(usize),
    OtherSlot(usize),
    Data(usize),
    Unmap,
}

struct Fake {
    file: File,
    fault: Fault,
    log: Vec<&'static str>,
    wave: usize,
    rotate: bool,
    allocated: usize,
    tags: Vec<u32>,
}

impl Fake {
    fn new(fault: Fault) -> Self {
        // SAFETY: a static, terminated name. The new descriptor has one owner.
        let fd = unsafe { memfd_create(c"gcl-fake-ce".as_ptr(), 1) };
        assert!(fd >= 0, "memfd_create: {}", std::io::Error::last_os_error());
        // SAFETY: ownership of the successful memfd_create result passes to File.
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(VRAM_FILE + 65536).unwrap();
        Self {
            file,
            fault,
            log: vec![],
            wave: 0,
            rotate: false,
            allocated: 0,
            tags: vec![],
        }
    }

    fn long(fault: Fault) -> Self {
        let mut d = Self::new(fault);
        d.rotate = true;
        d
    }

    fn push(&self) -> u64 {
        GART + if self.rotate {
            (self.wave % 3) as u64 * 20480
        } else {
            0
        }
    }

    fn offset(va: u64, size: usize) -> u64 {
        for (base, file) in [(GART, GART_FILE), (VRAM, VRAM_FILE)] {
            if (base..base + 65536).contains(&va) {
                assert!(va + size as u64 <= base + 65536);
                return file + (va - base);
            }
        }
        panic!("unmapped test VA {va:#x}")
    }

    fn word(&self, va: u64) -> u32 {
        let mut b = [0; 4];
        self.file
            .read_exact_at(&mut b, Self::offset(va, 4))
            .unwrap();
        u32::from_le_bytes(b)
    }

    fn put(&self, va: u64, val: u32) {
        self.file
            .write_all_at(&val.to_le_bytes(), Self::offset(va, 4))
            .unwrap();
    }

    // Decode the serialized push independently of Batch, ce::packet and plan.
    // Do not fabricate the readback: each copy reads the previous copy's bytes.
    fn execute_push(&mut self) {
        let mut pb = [0u8; 9 * 17 * 4];
        let push = self.push();
        self.file
            .read_exact_at(&mut pb, Self::offset(push, 612))
            .unwrap();
        let in_vram = VRAM + 8192 - 128;
        let out_vram = VRAM + 24576 - 192;
        let wave_tag = 0x5100_0000 | ((self.wave as u32) << 8);
        for (i, packet) in pb.as_chunks::<68>().0.iter().enumerate() {
            let w: [u32; 17] = std::array::from_fn(|j| {
                u32::from_le_bytes(packet[j * 4..j * 4 + 4].try_into().unwrap())
            });
            assert_eq!(&w[..3], &[0x2001_8000, 0xc7b5, 0x2004_8100]);
            assert_eq!(w[7], 0x2001_8106);
            assert_eq!(&w[9..12], &[0x2001_80c0, 0x186, 0x2003_8090]);
            assert_eq!(&w[15..], &[0x2001_80c0, 0xc]);
            let addr = |j: usize| (u64::from(w[j]) << 32) | u64::from(w[j + 1]);
            let (src, dst, marker, len, tag) = (addr(3), addr(5), addr(12), w[8] as usize, w[14]);
            let expected = match i {
                0 => (push + 8192, in_vram, 3200, wave_tag),
                1 => (push + 12288, out_vram - 4, 3200, wave_tag + 1),
                8 => (out_vram - 4, push + 16384, 3200, wave_tag + 2),
                _ => {
                    let n = self.wave * 6 + i - 2;
                    let offset = ((6 + n) % 8) as u64 * 400;
                    let seq = u32::MAX.wrapping_add(n as u32);
                    (in_vram + offset, out_vram + offset, 384, seq)
                }
            };
            assert_eq!((src, dst, len, tag), expected);
            assert_eq!(marker, push + 4096 + i as u64 * 16);
            assert_eq!(self.word(marker), !tag);
            let mut data = vec![0; len];
            self.file
                .read_exact_at(&mut data, Self::offset(src, len))
                .unwrap();
            if (2..8).contains(&i) {
                for (word, &raw) in data.as_chunks::<4>().0.iter().enumerate() {
                    let expected = tag.wrapping_mul(0x0819_0155) ^ word as u32 ^ 0xabba_cafe;
                    assert_eq!(u32::from_le_bytes(raw), expected);
                }
            }
            self.file
                .write_all_at(&data, Self::offset(dst, len))
                .unwrap();
            if self.fault != Fault::Marker(self.wave, i) {
                self.put(marker, tag);
            }
            self.tags.push(tag);
        }
        if let Fault::Data(i) = self.fault {
            let addr = push + 16384 + i as u64 * 4;
            self.put(addr, self.word(addr) ^ 1);
        }
        if self.fault == Fault::Stale(self.wave) {
            // Twelve submissions ago, both the host slot and VRAM offsets
            // coincided. Replay a word while leaving all current tags valid.
            let n = (self.wave - 12) * 6;
            let pos = (6 + n) % 8;
            let old = (n as u32).wrapping_sub(1).wrapping_mul(0x0819_0155) ^ 0xabba_cafe;
            self.put(push + 16388 + pos as u64 * 400, old);
        }
        if self.fault == Fault::OtherSlot(self.wave) {
            let addr = GART + ((self.wave + 2) % 3) as u64 * 20480 + 8;
            self.put(addr, self.word(addr) ^ 1);
        }
    }
}

impl Device for Fake {
    fn file(&self) -> &File {
        &self.file
    }

    fn call(&mut self, request: Request<'_>) -> Result<()> {
        let sync = 100 + self.wave as u32;
        match request {
            Request::DrmVersion(v) => {
                self.log.push("version");
                let name: &[u8] = if self.fault == Fault::OtherDriver {
                    b"nvidia"
                } else {
                    b"nouveau"
                };
                assert!(v.name != 0 && v.name_len >= name.len());
                // SAFETY: capabilities() lends its writable name array for this call.
                unsafe {
                    std::ptr::copy_nonoverlapping(name.as_ptr(), v.name as *mut u8, name.len())
                };
                v.name_len = name.len();
                v.version_major = 1;
                v.version_minor = 4;
                v.version_patchlevel = i32::from(self.fault != Fault::OldDrm);
            }
            Request::GetParam(p) => match p.param {
                11 => {
                    self.log.push("chip");
                    p.value = if self.fault == Fault::OtherChip {
                        0x170
                    } else {
                        0x172
                    };
                }
                17 => {
                    self.log.push("limit");
                    p.value = if self.fault == Fault::NoPush { 0 } else { 512 };
                }
                other => panic!("unexpected parameter {other}"),
            },
            Request::VmInit(v) => {
                self.log.push("vm");
                assert_eq!(
                    (v.kernel_managed_addr, v.kernel_managed_size),
                    (1 << 39, 1 << 39)
                );
            }
            Request::ChannelAlloc(ch) => {
                self.log.push("channel");
                assert_eq!((ch.fb_ctxdma_handle, ch.tt_ctxdma_handle), (u32::MAX, 0x30));
                ch.channel = CH as i32;
                ch.pushbuf_domains = if self.fault == Fault::NoGart { 2 } else { 6 };
                ch.notifier_handle = NOTIFIER;
            }
            Request::NvifSclass(s) => {
                self.log.push("classes");
                assert_eq!(
                    (s.header.kind, s.header.route, s.header.token),
                    (1, 0xff, u64::from(CH))
                );
                assert_eq!(usize::from(s.count), s.classes.len());
                s.classes[0].oclass = 0xc6b5;
                s.classes[1] = NvifClass {
                    oclass: 0xc7b5,
                    minver: -1,
                    maxver: -1,
                };
                s.count = match self.fault {
                    Fault::WrongClass => 1, // C7B5 is outside the returned prefix.
                    Fault::Truncated => s.count + 1,
                    _ => 2,
                };
            }
            Request::NvifNew(n) => {
                self.log.push("new");
                assert_eq!(
                    (n.header.kind, n.header.route, n.header.token),
                    (2, 0xff, u64::from(CH))
                );
                assert_eq!((n.version, n.handle, n.route, n.oclass), (0, 0, 0, 0xc7b5));
                assert_eq!((n.object, n.token), (1, 1));
                if self.fault == Fault::New {
                    return Err("NVIF NEW".into());
                }
            }
            Request::GemNew(g) => {
                let i = self.allocated;
                self.log.push(["gart", "video"][i]);
                assert_eq!((g.info.size, g.info.domain), (65536, [4 | 8 | 16, 2][i]));
                g.info.handle = [27, 28][i];
                g.info.map_handle =
                    [GART_FILE, VRAM_FILE][i] + u64::from(self.fault == Fault::MmapOffset);
                self.allocated += 1;
            }
            Request::VmBind(b) => {
                assert_eq!(
                    (b.op_count, b.flags, b.wait_count, b.sig_count),
                    (1, 0, 0, 0)
                );
                // SAFETY: bind() lends exactly one stack-resident operation.
                let op = unsafe { *(b.op_ptr as *const VmBindOp) };
                assert_eq!((op.flags, op.bo_offset, op.range), (0, 0, 65536));
                match (op.op, op.addr, op.handle) {
                    (0, GART, 27) => self.log.push("map-g"),
                    (0, VRAM, 28) => {
                        self.log.push("map-v");
                        if self.fault == Fault::BindVideo {
                            return Err("VRAM MAP".into());
                        }
                    }
                    (1, VRAM, 0) => {
                        self.log.push("unmap-v");
                        if self.fault == Fault::Unmap {
                            return Err("VRAM UNMAP".into());
                        }
                    }
                    (1, GART, 0) => self.log.push("unmap-g"),
                    _ => panic!("unexpected mapping: {op:?}"),
                }
            }
            Request::SyncobjCreate(s) => {
                self.log.push("sync");
                assert_eq!(s.flags, 0);
                s.handle = sync;
            }
            Request::Exec(e) => {
                self.log.push("exec");
                assert_eq!(
                    (e.channel, e.push_count, e.sig_count, e.wait_count),
                    (CH, 1, 1, 0)
                );
                // SAFETY: submit() lends one push and one signal for this synchronous call.
                let (p, s) = unsafe {
                    (
                        *(e.push_ptr as *const ExecPush),
                        *(e.sig_ptr as *const NvSync),
                    )
                };
                assert_eq!((p.va, p.va_len, p.flags), (self.push(), 612, 0));
                assert_eq!((s.flags, s.handle, s.timeline_value), (0, sync, 0));
                if self.fault == Fault::Submit(self.wave) {
                    return Err("EXEC interrupted".into());
                }
            }
            Request::SyncobjWait(w) => {
                self.log.push("wait");
                assert_eq!((w.count_handles, w.flags), (1, 1));
                assert!(w.timeout_nsec > 0 && w.timeout_nsec <= io::deadline()?);
                // SAFETY: submit() lends the syncobj handle until this call returns.
                assert_eq!(unsafe { *(w.handles as *const u32) }, sync);
                if self.fault == Fault::Timeout(self.wave) {
                    return Err("SYNCOBJ timeout".into());
                }
                // Make results visible only at completion, never on EXEC.
                self.execute_push();
            }
            Request::SyncobjDestroy(s) => {
                self.log.push("destroy");
                assert_eq!(s.handle, sync);
                self.wave += 1;
            }
            Request::GemClose(c) => self.log.push(match c.handle {
                27 => "close-g",
                28 => "close-v",
                NOTIFIER => "close-notifier",
                _ => panic!("unexpected handle"),
            }),
            Request::NvifDel(n) => {
                self.log.push("del");
                assert_eq!((n.kind, n.owner, n.route, n.object), (3, 0xff, 0, 1));
            }
            Request::ChannelFree(c) => {
                self.log.push("free");
                assert_eq!(c.channel, CH as i32);
            }
        }
        Ok(())
    }
}

const START: &[&str] = &[
    "vm", "channel", "classes", "new", "gart", "map-g", "video", "map-v",
];
const ROUND: &[&str] = &["sync", "exec", "wait", "destroy"];
const END: &[&str] = &[
    "unmap-v",
    "unmap-g",
    "close-v",
    "close-g",
    "del",
    "free",
    "close-notifier",
];

#[test]
fn query_does_not_create_a_channel() {
    let mut d = Fake::new(Fault::None);
    assert_eq!(
        capabilities(&mut d).unwrap(),
        "nouveau=1.4.1 chipset=0x172 exec_max=512"
    );
    assert_eq!(d.log, ["version", "chip", "limit"]);
    for (fault, count) in [
        (Fault::OtherDriver, 1),
        (Fault::OldDrm, 1),
        (Fault::OtherChip, 2),
        (Fault::NoPush, 3),
    ] {
        let mut d = Fake::new(fault);
        assert!(capabilities(&mut d).is_err());
        assert_eq!(d.log.len(), count);
    }
}

#[test]
fn mmap_roundtrip_decodes_all_packets_and_checks_rollover() {
    let mut d = Fake::new(Fault::None);
    execute(&mut d).unwrap();
    assert_eq!(d.log, [START, ROUND, ROUND, ROUND, END].concat());
    assert_eq!(d.tags.len(), 27);
    assert_eq!(&d.tags[2..5], &[u32::MAX, 0, 1]);
    assert_eq!(d.tags[25], 16);
    for i in 0..800 {
        assert_eq!(d.word(GART + 16384 + i * 4), d.word(VRAM + 24380 + i * 4));
    }
    assert_eq!(d.word(GART + 16384), 0x3157_8ace);
    assert_eq!(
        d.word(GART + 16384 + 4 + 2 * 400),
        11u32.wrapping_mul(0x0819_0155) ^ 0xabba_cafe
    );
}

#[test]
fn unconfirmed_exec_never_releases_any_gpu_resource() {
    for (fault, n) in [(Fault::Submit(0), 2), (Fault::Timeout(0), 3)] {
        let mut d = Fake::new(fault);
        let e = execute(&mut d).unwrap_err();
        assert!(e.contains("unconfirmed EXEC"), "{e}");
        assert_eq!(d.log, [START, &ROUND[..n]].concat());
        assert!(d.tags.is_empty());
    }
}

#[test]
fn stress_one_channel_rotates_slots_with_unique_sequences() {
    let mut d = Fake::long(Fault::None);
    let stats = exercise(&mut d, true).unwrap();
    assert_eq!(d.wave, 256);
    assert_eq!(d.allocated, 2);
    assert_eq!(d.log, [START, &ROUND.repeat(256), END].concat());
    assert_eq!(d.tags.len(), 2304);
    assert_eq!(
        d.tags
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        2304
    );
    let report = stats.report();
    assert!(report.starts_with("class=c7b5 channels=1 push_slots=3 slot_cycles=85 submissions=256 sync_waits=256 copies=1536 semaphores=2304 payload_bytes=589824 checked_bytes=819200 gart_audited_bytes=16777216 first_sequence=4294967295 last_sequence=4294968830 "),"{report}");
    assert!(report.ends_with("cleanup=ok"));
    assert!(Batch::new(3, false).is_err());
    assert!(Batch::new(256, true).is_err());
}

#[test]
fn stress_detects_old_payload_other_slot_writes_and_stale_completion() {
    for (fault, wave, message) in [
        (Fault::Stale(12), 12, "VRAM readback word"),
        (Fault::OtherSlot(91), 91, "GART word"),
        (Fault::Marker(255, 8), 255, "C7B5 semaphore 8"),
    ] {
        let mut d = Fake::long(fault);
        let error = exercise(&mut d, true).unwrap_err();
        assert!(
            error.contains(&format!("wave {wave}: {message}")),
            "{error}"
        );
        assert_eq!(d.wave, wave + 1);
        assert!(d.log.ends_with(END));
    }
}

#[test]
fn stress_late_uncertainty_never_reuses_the_slot_or_unbinds() {
    for (fault, wave, count) in [(Fault::Submit(103), 103, 2), (Fault::Timeout(251), 251, 3)] {
        let mut d = Fake::long(fault);
        let error = exercise(&mut d, true).unwrap_err();
        assert!(error.contains(&format!("wave {wave}:")), "{error}");
        assert!(error.contains("unconfirmed EXEC"), "{error}");
        assert_eq!(
            d.log,
            [START, &ROUND.repeat(wave), &ROUND[..count]].concat()
        );
        assert_eq!(d.wave, wave);
        assert_eq!(d.tags.len(), wave * 9);
    }
}

#[test]
fn setup_failure_unwinds_only_successful_acquisitions() {
    for (fault, prefix, suffix) in [
        (Fault::NoGart, 2, 5),
        (Fault::WrongClass, 3, 5),
        (Fault::Truncated, 3, 5),
        (Fault::New, 4, 5),
        (Fault::BindVideo, 8, 1),
        (Fault::MmapOffset, 8, 0),
    ] {
        let mut d = Fake::new(fault);
        assert!(execute(&mut d).is_err(), "{fault:?}");
        assert_eq!(
            d.log,
            [&START[..prefix], &END[suffix..]].concat(),
            "{fault:?}"
        );
    }
    let mut d = Fake::new(Fault::Unmap);
    assert!(execute(&mut d).unwrap_err().contains("cleanup"));
    assert_eq!(d.log, [START, ROUND, ROUND, ROUND, &END[..1]].concat());
}

#[test]
fn every_marker_is_required_even_with_a_signaled_syncobj() {
    for wave in 0..3 {
        for marker in 0..9 {
            let mut d = Fake::new(Fault::Marker(wave, marker));
            let e = execute(&mut d).unwrap_err();
            assert!(
                e.contains(&format!("wave {wave}: C7B5 semaphore {marker}:")),
                "{e}"
            );
            assert_eq!(d.wave, wave + 1);
            assert!(d.log.ends_with(END));
        }
    }
}

#[test]
fn readback_checks_payload_and_both_guard_edges() {
    for i in [0, 1, 96, 97, 799] {
        let mut d = Fake::new(Fault::Data(i));
        let e = execute(&mut d).unwrap_err();
        assert!(e.contains(&format!("VRAM readback word {i}:")), "{e}");
        assert_eq!(d.wave, 1);
        assert!(d.log.ends_with(END));
    }
}
