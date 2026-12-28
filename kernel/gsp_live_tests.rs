// SPDX-License-Identifier: GPL-2.0-only
//! CPU-only peer for testing the same private workspace and volatile queue
//! operations as PCI. No C symbols or device backends are linked here.
use super::*;
use crate::gsp::{INIT_DONE, RUN_SEQUENCE, cold, lab};
use core::cell::{Cell, RefCell};

const ARGS: Args = [
    0xc0000000,
    0xd0000000,
    0xe0000000,
    0x100,
    0x800000000000,
    24 << 30,
    0x5_f580_0000,
    0x20000000,
    (1 << 40) - 1,
    0x1_0000_1000,
    42,
];

#[derive(PartialEq, Eq, Copy, Clone, Debug)]
enum Mode {
    Good,
    Vm,
    Ce,
    CeDenied,
    CeOnePage,
    Ch,
    Bind,
    Obj,
    Mapped,
    Scheduled,
    Copy,
    Roundtrip,
    Burst2,
    Burst16,
    Burst1040,
    BurstError,
    Pair,
    Batch,
    BatchWrap,
    Split,
    BatchError,
    BatchStopLost,
    Wide {
        step: u64,
        jobs: u32,
        depth: u32,
        pages: u32,
    },
    WideShort,
    WideMapError,
    WideError,
    WideStopLost,
    Gr,
    GrPromoteDenied,
    GrBadResult,
    BadReadback,
    EnableDenied,
    DisableDenied,
    ProbeTimeout,
    BindDenied,
    ObjDenied,
    ObjBusy,
    ChShortFree,
    ChBadDma,
    ChDeny,
    ChShort,
    ChFree,
    ChForeign,
    Context,
    ContextBad,
    ContextNoMem,
    PrRead,
    PrWrite,
    PrBus,
    PrTorn,
    PrPartial,
    PrMismatch,
    PrRestore,
    PrTimeout,
    PrClose,
    VmDenied,
    VmRpcError,
    VmDrift,
    VmForeign,
    VmEmpty,
    VmUnsetShort,
    VmRevokeFailed,
    VmWrongSeq,
    VmCollision,
    EmptyEvents,
    ShortInit,
    EmptyConfig,
    ShortAck,
    WrongEmptyAckSeq,
    Drift,
    Dirty,
    Failure,
    NoInit,
    Unknown,
    Sequencer,
    SequenceDelay,
    SequenceExpired,
    MsgCorrupt,
    BadConfig,
    RejectedUnread,
    RejectedExtra,
    RejectedExpired,
    RejectedGeometry,
    RejectedChecksum,
    RejectedSeq,
    RejectedRpcSeq,
    RejectedResult,
    RejectedType,
    AckCorrupt,
    NoHalt,
    BadSequence,
    Extra,
    Unsupported,
    BadCursor,
}

impl Mode {
    fn gr(self) -> bool {
        matches!(self, Self::Gr | Self::GrPromoteDenied | Self::GrBadResult)
    }

    fn depth(self) -> u32 {
        match self {
            Self::Pair => 2,
            Self::Batch | Self::BatchWrap | Self::BatchError | Self::BatchStopLost => 8,
            Self::Split => 7,
            Self::Wide { depth, .. } => depth,
            Self::WideShort | Self::WideMapError | Self::WideError | Self::WideStopLost => 4,
            _ => 1,
        }
    }

    fn data_pages(self) -> u32 {
        match self {
            Self::Wide { pages, .. } => pages,
            Self::WideShort | Self::WideMapError | Self::WideError | Self::WideStopLost => 64,
            _ => self.depth(),
        }
    }

    fn roundtrip(self) -> bool {
        self.depth() > 1
            || matches!(
                self,
                Self::Roundtrip
                    | Self::Burst2
                    | Self::Burst16
                    | Self::Burst1040
                    | Self::BurstError
                    | Self::BadReadback
            )
    }
    fn scheduled(self) -> bool {
        self.roundtrip()
            || matches!(
                self,
                Self::Scheduled
                    | Self::Copy
                    | Self::EnableDenied
                    | Self::DisableDenied
                    | Self::ProbeTimeout
            )
    }
    fn pdb(self) -> u32 {
        // The populated directory must replace the empty root in both
        // SET_PAGE_DIRECTORY and RAMIN before the channel is allocated.
        if self == Self::Mapped || self.scheduled() || self.gr() {
            0x1000_6000
        } else {
            0x1000_2000
        }
    }
    fn channel(self) -> bool {
        self.gr()
            || self.scheduled()
            || matches!(
                self,
                Self::Ch
                    | Self::Bind
                    | Self::Obj
                    | Self::Mapped
                    | Self::BindDenied
                    | Self::ObjDenied
                    | Self::ObjBusy
                    | Self::ChShortFree
                    | Self::ChBadDma
                    | Self::ChDeny
                    | Self::ChShort
                    | Self::ChFree
                    | Self::ChForeign
            )
    }
    fn retained(self) -> bool {
        matches!(
            self,
            Self::ChDeny
                | Self::ChShort
                | Self::ChFree
                | Self::ChForeign
                | Self::BindDenied
                | Self::ObjDenied
                | Self::ObjBusy
                | Self::EnableDenied
                | Self::DisableDenied
                | Self::ProbeTimeout
                | Self::BurstError
                | Self::BatchError
                | Self::BatchStopLost
                | Self::WideError
                | Self::WideStopLost
                | Self::GrPromoteDenied
                | Self::GrBadResult
                | Self::ChShortFree
        )
    }
    fn vm(self) -> bool {
        if self.channel() {
            return true;
        }
        matches!(
            self,
            Self::Vm
                | Self::Ce
                | Self::CeDenied
                | Self::CeOnePage
                | Self::Context
                | Self::ContextBad
                | Self::ContextNoMem
                | Self::PrRead
                | Self::PrWrite
                | Self::PrBus
                | Self::PrTorn
                | Self::PrPartial
                | Self::PrMismatch
                | Self::PrRestore
                | Self::PrTimeout
                | Self::PrClose
                | Self::VmDenied
                | Self::VmRpcError
                | Self::VmDrift
                | Self::VmForeign
                | Self::VmEmpty
                | Self::VmUnsetShort
                | Self::VmRevokeFailed
                | Self::VmWrongSeq
                | Self::VmCollision
        )
    }
}

struct Peer {
    ptr: *mut u8,
    mode: Mode,
    tick: Cell<u64>,
    seq: Cell<u32>,
    syncs: RefCell<Vec<u32>>,
    access: Cell<u32>,
    // None before ce_run, then the number of completed jobs.
    probe: Cell<Option<u32>>,
    data: Cell<u32>,
    memory: RefCell<Vec<u8>>,
    gr: RefCell<GrProbe>,
}

// Step 36, one active word. Independent GA102 GR0 buffer sizes and expected
// layout for this fixture. The last four VRAM pages back the golden PDB.
const GR_SIZES: [u32; 8] = [
    1_398_272, 20_480, 12_288, 131_072, 8_720_896, 524_288, 65_536, 524_288,
];
const GR_PD: u32 = 0x0108_a000;
const GR_RAMIN: u32 = GR_PD + 261 * 4096;
const GR_TABLES: u64 = 0x3100_0000;
const GR_TAG: u32 = 0x9c31_0086;

#[derive(Default)]
struct GrProbe {
    phase: u32,
    recorded: bool,
    tables: Vec<u64>,
    image: Vec<u64>,
}

impl GrProbe {
    fn check(&mut self, pdb: u32, mode: u32) -> i32 {
        // SAFETY: two disjoint, aligned host allocations owned by this
        // synthetic peer. No access to hardware or to the model IOVAs.
        unsafe {
            assert_eq!(
                crate::gr_context::gcl_gr_tables(
                    self.tables.as_mut_ptr().cast(),
                    self.tables.len() * 8,
                    GR_TABLES,
                    0x100000,
                    GR_SIZES.as_ptr(),
                    u32::from(mode == 1),
                ),
                0
            );
            crate::gr_stage::gcl_gr_stage(
                self.image.as_mut_ptr().cast(),
                self.image.len() * 8,
                u64::from(pdb),
                ARGS[8],
                mode,
                1,
                0xffff_fffe,
                GR_TAG,
                GR_TABLES,
            )
        }
    }
}

impl Peer {
    // Check the actual request taken from the command ring, independent of
    // gr_wire::encode. A retained session may only send UNLOAD after STOP
    // or a rejected promotion. In particular no FREE or UNSET may follow.
    fn gr_reply(&self, put: u32, function: u32, reply: &mut Vec<u8>) {
        const CLIENT: u32 = 0xc1d0_0001;
        const DEV: u32 = 0xde1d_0000;
        const SUB: u32 = 0x5d1d_0000;
        const USER_VA: u32 = 0x90f1_0000;
        const GOLD_VA: u32 = 0x90f1_0001;
        const CH: u32 = 0xf1f0_0000;
        const GOLD: u32 = 0x9700_0000;
        const COMPUTE: u32 = 0x1_c7c0;
        const CE2_CH: u32 = 0xf1f0_0001;
        const CE2_CHILD: u32 = (5 << 16) | 0xc7b5;
        assert_eq!(self.seq.get(), put - 2);
        if put == 6 {
            assert_eq!((function, reply.len()), (76, 1624));
            assert_eq!(
                [get(reply, 0), get(reply, 4), get(reply, 8)],
                [1, 3, 0x2080_0a32]
            );
            assert_eq!(get(reply, 16), 1600);
            assert!(reply[24..].iter().all(|&b| b == 0));
            for (index, size) in [0, 16, 17, 13, 19, 20, 23, 24].into_iter().zip(GR_SIZES) {
                set(reply, 24 + 8 * index, size);
            }
            return;
        }
        let (rpc, parent, object, bytes) = match put {
            7 => (103, CLIENT, CLIENT, 140),
            8 => (103, CLIENT, DEV, 88),
            9 => (103, DEV, SUB, 36),
            10 => (103, DEV, USER_VA, 80),
            11 => (76, DEV, 0x801813, 56),
            12 => (103, DEV, GOLD_VA, 80),
            13 => (76, GOLD_VA, 0x90f1_0106, 208),
            14 | 20 => (103, DEV, CH, 392),
            15 | 22 => (76, SUB, 0x2080_012b, 584),
            16 => (103, CH, GOLD, 32),
            17 => (10, 0, GOLD, 16),
            18 | 37 => (10, 0, CH, 16),
            19 => (10, 0, GOLD_VA, 16),
            21 => (76, CH, 0xa06f_0104, 28),
            23 => (103, CH, COMPUTE, 32),
            24 | 32 => (76, CH, 0xa06f_0103, 26),
            25 => (76, 3, 0x2080_205b, 28),
            26 => (76, SUB, 0x2080_0a9a, 32),
            27 => (103, DEV, CE2_CH, 392),
            28 => (76, CE2_CH, 0xa06f_0104, 28),
            29 => (103, CE2_CH, CE2_CHILD, 40),
            30 | 33 => (76, CE2_CH, 0xa06f_0103, 26),
            31 => (76, CE2_CH, 0xc36f_0108, 28),
            34 => (10, 0, CE2_CHILD, 16),
            35 => (10, 0, CE2_CH, 16),
            36 => (10, 0, COMPUTE, 16),
            38 => (76, DEV, 0x801814, 32),
            39 => (10, 0, USER_VA, 16),
            40 => (10, 0, SUB, 16),
            41 => (10, 0, DEV, 16),
            42 => (10, 0, CLIENT, 16),
            _ => panic!("unexpected GR request {put}"),
        };
        assert_eq!((function, reply.len()), (rpc, bytes));
        assert_eq!(
            [get(reply, 0), get(reply, 4), get(reply, 8)],
            [if put == 25 { 1 } else { CLIENT }, parent, object]
        );
        let phase = match put {
            7..=19 => 1,
            20..=31 => 5,
            32..=37 => 10,
            _ => 13,
        };
        assert_eq!(self.gr.borrow().phase, phase);
        assert!(self.mode != Mode::GrPromoteDenied || put <= 22);
        assert!(self.mode != Mode::GrBadResult || put <= 35);
        if (12..=37).contains(&put) {
            assert_eq!(self.access.get(), 19);
        }
        match put {
            10 | 12 => {
                assert_eq!(get(reply, 12), 0x90f1);
                assert_eq!(get(reply, 36), if put == 10 { 8 } else { 0 });
            }
            11 => {
                assert_eq!(get(reply, 24), self.mode.pdb());
                assert_eq!(get(reply, 40), USER_VA);
            }
            13 => {
                let p = &reply[24..];
                assert_eq!(
                    [get(p, 8), get(p, 20), get(p, 24), get(p, 28), get(p, 32)],
                    [1 << 29, 1, 0x1fff_ffff, 1, 3]
                );
                for (i, shift) in [47, 38, 29].into_iter().enumerate() {
                    let row = &p[40 + 24 * i..];
                    assert_eq!(
                        [
                            get(row, 0),
                            get(row, 4),
                            get(row, 8),
                            get(row, 16),
                            get(row, 20)
                        ],
                        [
                            GR_PD + i as u32 * 4096,
                            0,
                            if i == 0 { 32 } else { 4096 },
                            1,
                            shift
                        ]
                    );
                }
            }
            14 | 20 => {
                let golden = put == 14;
                let mut m = self.memory.borrow_mut();
                assert_eq!(m[7], 0);
                assert_eq!(get(&m, 512), self.mode.pdb() | 0xc06);
                assert!(m[PAGE..].iter().all(|&b| b == 0));
                assert_eq!(get(reply, 12), 0xc56f);
                assert_eq!(get(reply, 60), if golden { GOLD_VA } else { USER_VA });
                assert_eq!(get(reply, 52), if golden { 0x200020 } else { 0x200040 });
                assert_eq!(get(reply, 276), if golden { 0x15 } else { 0x14 });
                assert_eq!(get(reply, 40), if golden { 0 } else { 0x4020_1000 });
                assert_eq!(get(reply, 44), if golden { 0 } else { 0x80 });
                assert_eq!(get(reply, 160), 1);
                assert_eq!(
                    [get(reply, 176), get(reply, 200)],
                    [GR_RAMIN, GR_RAMIN + 4096]
                );
                assert_eq!([get(reply, 248), get(reply, 256)], [0x3000_0000, 20480]);
                m[7] = 0xc5; // emulate an RM-owned RAMFC field
                set(reply, 164, 0x108);
                set(reply, 272, 0x55aa);
            }
            15 | 22 => {
                let golden = put == 15;
                let p = &reply[24..];
                assert_eq!([get(p, 0), get(p, 12), get(p, 16)], [1, CLIENT, CH]);
                assert_eq!(get(p, 40), if golden { 9 } else { 8 });
                // Private MAIN and PATCH differ. The attribute pool is shared.
                assert_eq!(get(p, 48), if golden { 0x200000 } else { 0xdf0000 });
                assert_eq!(get(p, 80), if golden { 0x396000 } else { 0xf86000 });
                assert_eq!(get(p, 48 + 4 * 32 + 8), 0x6100_0000);
                assert_eq!(p[48 + 7 * 32 + 31], u8::from(golden));
                if !golden && self.mode == Mode::GrPromoteDenied {
                    set(reply, 12, 0x56);
                }
            }
            16 => assert_eq!(get(reply, 12), 0xc797),
            21 => assert_eq!(get(reply, 24), 1),
            23 => assert_eq!(get(reply, 12), 0xc7c0),
            24 | 32 => assert_eq!(&reply[24..], &[u8::from(put == 24), 0]),
            25 => {
                assert_eq!(get(reply, 16), 4);
                assert_eq!(&reply[24..28], &[0; 4]);
            }
            26 => {
                assert_eq!(get(reply, 16), 8);
                assert_eq!([get(reply, 24), get(reply, 28)], [0x42, u32::MAX]);
            }
            27 => assert_eq!(get(reply, 12), 0xc56f),
            28 => assert_eq!(get(reply, 24), 11),
            29 => assert_eq!(get(reply, 12), 0xc7b5),
            30 | 33 => assert_eq!(&reply[24..], &[u8::from(put == 30), 0]),
            31 => assert_eq!(&reply[24..28], &[0; 4]),
            38 => {
                assert_eq!(get(reply, 24), USER_VA);
                assert!(self.memory.borrow().is_empty());
            }
            _ => (),
        }
        if function == 10 {
            reply.clear();
        }
    }

    fn frame(&self, image: &mut [u8], function: u32, body: &[u8]) {
        let seq = self.seq.get();
        let put = get(image, MSG + WRITE) as usize;
        let off = page_at(MSG, put, 0);
        let bytes = packet::encoded_len(body.len()).unwrap();
        let dst = &mut image[off..off + bytes];
        assert_eq!(
            packet::encode_reply(dst, function, seq, 0, body),
            Some(bytes)
        );
        if function == UNLOAD
            && !self.mode.vm()
            && !matches!(self.mode, Mode::BadSequence | Mode::EmptyEvents)
        {
            // Inner synchronous sequence = 1. Its XOR delta also changes
            // the checksum, independently of the outer queue sequence.
            dst[72] ^= 1;
            dst[32] ^= 1;
        }
        if function == 76 && self.mode == Mode::VmRpcError && get(body, 8) == 0x801813 {
            dst[64] ^= 0x56;
            dst[32] ^= 0x56;
        }
        if function == 103 && self.mode == Mode::VmWrongSeq {
            dst[72] ^= 2;
            dst[32] ^= 2;
        }
        if function == INIT_DONE && self.mode == Mode::MsgCorrupt {
            dst[100] ^= 1;
        }
        if function == info::GET {
            let change = match self.mode {
                Mode::RejectedChecksum => Some(32),
                Mode::RejectedSeq => Some(36),
                Mode::RejectedRpcSeq => Some(72),
                Mode::RejectedResult => Some(64),
                Mode::RejectedType => Some(60),
                _ => None,
            };
            if let Some(at) = change {
                dst[at] ^= 1;
                if at != 32 {
                    dst[32] ^= 1;
                }
            }
        }
        self.seq.set(seq + 1);
        set(image, MSG + WRITE, (put + bytes / PAGE) as u32);
    }

    fn ring(&self) {
        // SAFETY: bus uses raw volatile accesses only after start, and
        // does not access the allocation during this synchronous callback.
        let image = unsafe { core::slice::from_raw_parts_mut(self.ptr, libos::BYTES) };
        let put = get(image, CMD + WRITE);
        assert!(
            matches!(put, 3 | 4)
                || self.mode.vm() && (5..=if self.mode.gr() { 43 } else { 23 }).contains(&put)
        );
        let off = page_at(CMD, (put - 1) as usize, 0);
        let req = &image[off..off + PAGE];
        assert_eq!(get(req, 36), put - 1);
        assert_eq!(get(req, 72), put - 3);
        assert_eq!(get(req, 64), u32::MAX);
        assert_eq!(get(req, 68), u32::MAX);
        assert_eq!(
            req.as_chunks::<4>()
                .0
                .iter()
                .fold(0u32, |a, b| a ^ u32::from_le_bytes(*b)),
            0
        );
        if self.mode.vm() && matches!(get(req, 60), 10 | 76 | 103) {
            let function = get(req, 60);
            let mut reply = req[80..48 + get(req, 56) as usize].to_vec();
            if function == 76 && matches!(get(&reply, 8), 0x20801112 | 0x20802a08) {
                assert_eq!((get(&reply, 0), get(&reply, 4)), (1, 3));
                assert_eq!(
                    get(&reply, 8),
                    if put == 4 { 0x20801112 } else { 0x20802a08 }
                );
                assert!(reply[24..].iter().all(|&b| b == 0));
                if put == 4 {
                    assert_eq!(reply.len(), 3236);
                    set(&mut reply, 28, 1);
                    set(&mut reply, 44, 11);
                    set(&mut reply, 48, 3);
                    set(&mut reply, 80, 0x106000);
                    set(&mut reply, 116, 1);
                    if self.mode.gr() {
                        // GR0 has its own runlist, distinct from COPY2's.
                        set(&mut reply, 28, 2);
                        set(&mut reply, 144, 1);
                        set(&mut reply, 148, 7);
                        set(&mut reply, 180, 0x108000);
                    }
                } else {
                    assert_eq!((put, reply.len()), (5, 28));
                    if self.mode == Mode::CeDenied {
                        set(&mut reply, 12, 0x56);
                    } else if self.mode.gr() {
                        set(&mut reply, 24, 20480);
                    } else {
                        set(&mut reply, 24, 4096);
                    }
                }
                set(image, MSG + READ, put);
                self.frame(image, function, &reply);
                return;
            }
            if self.mode.gr() {
                self.gr_reply(put, function, &mut reply);
                set(image, MSG + READ, put);
                self.frame(image, function, &reply);
                return;
            }
            let client = 0xc1d0_0001;
            assert_eq!(get(&reply, 0), client);
            if self.mode.channel() && get(&reply, 8) == 0xf1f0_0000 {
                // Both pages must still contain the staged context. Alter
                // RAMFC like firmware would, to expose premature restoration.
                let mut m = self.memory.borrow_mut();
                assert_eq!(m.len(), 2 * PAGE);
                assert_eq!(self.access.get(), 19);
                assert_eq!(get(&m, 512), self.mode.pdb() | 0xc06);
                assert!(m[PAGE..].iter().all(|&x| x == 0));
                if function == 103 {
                    assert_eq!((put, reply.len(), get(&reply, 12)), (11, 392, 0xc56f));
                    assert_eq!(get(&reply, 32 + 128), 11);
                    assert_eq!(get(&reply, 32 + 144), 0x100000);
                    assert_eq!(get(&reply, 32 + 168), 0x101000);
                    assert_eq!(get(&reply, 32 + 216), 0x30000000);
                    m[7] = 0xc5;
                    set(&mut reply, 164, 0x108);
                    set(&mut reply, 272, 0x55AA);
                    if self.mode == Mode::ChDeny {
                        set(&mut reply, 16, 0x56);
                    }
                    if self.mode == Mode::ChShort {
                        reply.clear();
                    }
                } else {
                    let last = match self.mode {
                        Mode::Bind => 13,
                        Mode::Obj | Mode::Mapped => 15,
                        mode if mode.scheduled() && !mode.retained() => 17,
                        _ => 12,
                    };
                    assert_eq!((put, function, reply.len()), (last, 10, 16));
                    assert_eq!(m[7], 0xc5);
                    match self.mode {
                        Mode::ChFree => set(&mut reply, 12, 0x56),
                        Mode::ChForeign => set(&mut reply, 8, 0xf1f00001),
                        Mode::ChShortFree => reply.clear(),
                        _ => (),
                    }
                }
            } else if self.mode.channel() && get(&reply, 8) == 0xa06f0104 {
                assert_eq!((put, function, reply.len()), (12, 76, 28));
                assert_eq!(get(&reply, 4), 0xf1f00000);
                assert_eq!(get(&reply, 24), 11);
                if self.mode == Mode::BindDenied {
                    set(&mut reply, 12, 0x56);
                }
            } else if get(&reply, 8) == 0xa06f0103 {
                assert!(self.mode.scheduled());
                assert_eq!((function, reply.len()), (76, 26));
                assert_eq!(get(&reply, 4), 0xf1f0_0000);
                assert_eq!(
                    (get(&reply, 12), get(&reply, 16), get(&reply, 20)),
                    (0, 2, 0)
                );
                assert_eq!(self.access.get(), 19);
                assert_eq!(self.memory.borrow()[7], 0xc5);
                let denied = match put {
                    14 => {
                        assert_eq!(&reply[24..], &[1, 0]);
                        assert_eq!(self.probe.get(), None);
                        self.mode == Mode::EnableDenied
                    }
                    15 => {
                        assert_eq!(&reply[24..], &[0, 0]);
                        assert!(self.probe.get().is_some());
                        if matches!(self.mode, Mode::BatchStopLost | Mode::WideStopLost) {
                            // The device consumed STOP but never replied.
                            set(image, MSG + READ, put);
                            return;
                        }
                        self.mode == Mode::DisableDenied
                    }
                    _ => panic!("unexpected schedule RPC"),
                };
                if denied {
                    set(&mut reply, 12, 0x40);
                }
            } else if self.mode.channel() && get(&reply, 8) == 0x4c7b5 {
                assert_eq!(self.access.get(), 19);
                assert_eq!(self.memory.borrow()[7], 0xc5);
                match put {
                    13 => {
                        assert_eq!((function, reply.len()), (103, 40));
                        assert_eq!(get(&reply, 4), 0xf1f00000);
                        assert_eq!(get(&reply, 12), 0xc7b5);
                        assert_eq!((get(&reply, 32), get(&reply, 36)), (1, 11));
                        if self.mode == Mode::ObjDenied {
                            set(&mut reply, 16, 0x56);
                        }
                    }
                    14 | 16 => {
                        assert_eq!(put, if self.mode.scheduled() { 16 } else { 14 });
                        assert!(!self.mode.retained() || self.mode == Mode::ObjBusy);
                        assert_eq!((function, reply.len()), (10, 16));
                        if self.mode == Mode::ObjBusy {
                            set(&mut reply, 12, 0x55);
                        }
                    }
                    _ => panic!("unexpected child RPC"),
                }
            } else if function == 76 && get(&reply, 8) == 0x801813 {
                if self.mode.roundtrip() {
                    assert_eq!(self.data.get(), 1);
                }
                assert_eq!(get(&reply, 24), self.mode.pdb());
                assert_eq!(get(&reply, 32), 4);
                assert_eq!(get(&reply, 36), 1);
                match self.mode {
                    Mode::VmDenied => set(&mut reply, 12, 0x56),
                    Mode::VmEmpty => reply.clear(),
                    Mode::VmForeign => set(&mut reply, 24, 0x1000_3000),
                    _ => {}
                }
            } else if function == 76 && self.mode == Mode::VmUnsetShort {
                reply.truncate(24);
            } else if function == 76 && self.mode == Mode::VmRevokeFailed {
                set(&mut reply, 12, 0x56);
            } else if function == 10 {
                reply.clear();
            }
            set(image, MSG + READ, put);
            self.frame(image, function, &reply);
            return;
        }
        assert!(req[80..].iter().all(|&b| b == 0));
        let function = get(req, 60);
        let len = get(req, 56);
        set(image, MSG + READ, put);
        if put == 3 {
            assert_eq!((function, len), (info::GET, 32 + info::BYTES as u32));
            let mut cfg = [0; info::BYTES];
            lab::static_body(
                &mut cfg,
                platform(&ARGS).unwrap(),
                self.mode == Mode::BadConfig,
            );
            if self.mode == Mode::CeOnePage {
                // Leave one usable page. Even after a partial reservation
                // the entire VM must be revoked before the normal unload.
                cfg[904..912].copy_from_slice(&((1u64 << 20) + 4095).to_le_bytes());
            }
            if self.mode == Mode::WideShort {
                // 64 data pages and only one of the two context pages.
                let last = (1u64 << 20) + 65 * 4096 - 1;
                cfg[904..912].copy_from_slice(&last.to_le_bytes());
            }
            if self.mode == Mode::VmCollision {
                set(&mut cfg, 2152, 0xc1d0_0001);
            }
            if self.mode != Mode::Unsupported {
                cfg[924..926].fill(1);
            }
            if self.mode == Mode::Extra {
                self.frame(image, 0x100f, &[1; 8]);
            }
            if matches!(
                self.mode,
                Mode::EmptyConfig
                    | Mode::RejectedUnread
                    | Mode::RejectedExtra
                    | Mode::RejectedExpired
                    | Mode::RejectedGeometry
                    | Mode::RejectedChecksum
                    | Mode::RejectedSeq
                    | Mode::RejectedRpcSeq
                    | Mode::RejectedResult
                    | Mode::RejectedType
            ) {
                self.frame(image, info::GET, &[]);
                if self.mode == Mode::RejectedUnread {
                    set(image, MSG + READ, 2);
                }
                if self.mode == Mode::RejectedExtra {
                    self.frame(image, 0x100f, &[0; 8]);
                }
            } else {
                self.frame(image, info::GET, &cfg);
            }
        } else {
            assert_eq!((function, len), (UNLOAD, 40));
            let ack: &[u8] = match self.mode {
                mode if mode.vm() => &[],
                Mode::EmptyEvents | Mode::WrongEmptyAckSeq => &[],
                Mode::ShortAck => &[0; 4],
                Mode::AckCorrupt => &[1; 8],
                _ => &[0; 8],
            };
            self.frame(image, UNLOAD, ack);
        }
    }
}

fn set(image: &mut [u8], off: usize, value: u32) {
    image[off..off + 4].copy_from_slice(&value.to_le_bytes());
}
fn get(image: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(image[off..off + 4].try_into().unwrap())
}

impl Port for &Peer {
    fn gr_restore(&mut self) -> i32 {
        0
    }
    fn gr_prepare(&mut self, pa: u64, len: u64, sizes: &[u32; 8], mapped: u32) -> i32 {
        assert!(self.mode.gr());
        assert_eq!(self.seq.get(), 5);
        assert_eq!(self.access.get(), 0);
        assert_eq!(sizes, &GR_SIZES);
        assert_eq!(
            (pa, pa + len, mapped),
            (0x100000, u64::from(GR_RAMIN), 3387)
        );
        let mut gr = self.gr.borrow_mut();
        assert_eq!(gr.phase, 0);
        gr.tables.resize(257 * PAGE / 8, u64::MAX);
        gr.image.resize(14 * PAGE / 8, u64::MAX);
        gr.phase = 1;
        gr.check(self.mode.pdb(), 1)
    }

    fn gr_event(&mut self, phase: u32, runlist: u32) -> i32 {
        assert!(self.mode.gr());
        if matches!(phase, 18 | 19 | 20 | 21 | 22 | 24 | 26 | 29) {
            return 0;
        }
        assert_eq!(runlist, 7);
        assert_eq!(self.access.get(), 19);
        let mut gr = self.gr.borrow_mut();
        let mut m = self.memory.borrow_mut();
        assert_eq!(m[7], 0xc5);
        assert_eq!(
            (gr.phase, self.seq.get()),
            match phase {
                5 => (1, 18),   // FREE golden channel and its private VASpace
                10 => (5, 30),  // SCHEDULE(true) acknowledged
                13 => (10, 36), // SCHEDULE(false) and both FREEs acknowledged
                _ => panic!("unexpected callback {phase}"),
            }
        );
        gr.phase = phase;
        if phase == 5 {
            m[7] = 0; // reset RAMFC for the second allocation
            return gr.check(self.mode.pdb(), 0);
        }
        if phase == 10 {
            assert_ne!(self.mode, Mode::GrPromoteDenied);
            assert_eq!(gr.check(self.mode.pdb(), 0), 0);
            // Model a single GPU write and RELEASE0. A tag with a stale
            // result must still cause STOP and retirement, not a FREE.
            if self.mode != Mode::GrBadResult {
                let dst = &mut gr.image[9 * 512];
                *dst = (*dst & !0xffff_ffff) | 0x05b3_1af0;
            }
            gr.image[7 * 512] = u64::from(GR_TAG);
        }
        gr.check(self.mode.pdb(), 2)
    }

    fn ce_data(&mut self, vram: u64, pages: u32) -> i32 {
        assert!(self.mode.roundtrip() && self.mode != Mode::WideShort);
        assert_eq!(vram, 0x102000);
        assert_eq!(pages, self.mode.data_pages());
        assert_eq!(self.seq.get(), 4);
        assert_eq!(self.data.replace(1), 0);
        if self.mode == Mode::WideMapError {
            IO
        } else {
            0
        }
    }
    fn ce_restore(&mut self) -> i32 {
        assert!(self.mode.roundtrip() && !self.mode.retained());
        assert_eq!(self.seq.get(), 16);
        assert_eq!(self.access.get(), 19);
        assert_eq!(self.data.replace(2), 1);
        assert!(self.probe.get().is_some_and(|completed| completed > 0));
        if self.mode == Mode::BadReadback {
            BAD
        } else {
            0
        }
    }
    fn ce_run(&mut self, runlist: u32, jobs: u32, depth: u32) -> i32 {
        assert!(self.mode.scheduled() && self.mode != Mode::EnableDenied);
        assert_eq!(runlist, 3);
        assert_eq!(depth, self.mode.depth());
        let expected = match self.mode {
            Mode::Scheduled | Mode::DisableDenied => 0,
            Mode::Copy | Mode::ProbeTimeout | Mode::Roundtrip | Mode::BadReadback => 1,
            Mode::Burst2 | Mode::Pair => 2,
            Mode::Burst16 | Mode::BurstError | Mode::Batch | Mode::BatchStopLost => 16,
            Mode::Burst1040 | Mode::BatchWrap | Mode::Split | Mode::BatchError => 1040,
            Mode::Wide { jobs, .. } => jobs,
            Mode::WideError | Mode::WideStopLost => 128,
            _ => panic!("unexpected CE probe"),
        };
        assert_eq!(jobs, expected);
        assert_eq!(self.data.get(), u32::from(self.mode.roundtrip()));
        assert_eq!(self.probe.replace(Some(0)), None);
        assert_eq!(self.seq.get(), 13); // INIT_DONE, GET, then 11 RM replies.
        assert_eq!(self.access.get(), 19);
        assert_eq!(self.memory.borrow()[7], 0xc5);
        if self.mode == Mode::ProbeTimeout {
            return TIMEOUT;
        }
        for job in 0..jobs {
            if self.mode == Mode::BurstError && job == 8 {
                return IO;
            }
            if self.mode == Mode::BatchError && job == 520 {
                // First ring wrap completed. One more batch failed to fence.
                return TIMEOUT;
            }
            if self.mode == Mode::WideError && job == 64 {
                return TIMEOUT;
            }
            self.probe.set(Some(job + 1));
        }
        0
    }
    fn channel_ready(&mut self, method: &mut u64) -> i32 {
        assert!(self.mode.channel());
        assert_eq!(self.access.get(), 19);
        *method = if self.mode == Mode::ChBadDma {
            0x1000_2000
        } else {
            0x30000000
        };
        0
    }
    fn pramin_open(&mut self, pages: [u64; 2], write: bool, methods: u32) -> i32 {
        let a = if self.mode.gr() {
            u64::from(GR_RAMIN)
        } else {
            0x100000
        };
        assert_eq!(pages, [a, a + 4096]);
        assert_eq!(write, self.mode != Mode::PrRead);
        assert_eq!(
            methods,
            if self.mode.gr() {
                20480
            } else if self.mode.channel()
                || matches!(
                    self.mode,
                    Mode::Context | Mode::ContextBad | Mode::ContextNoMem
                )
            {
                4096
            } else {
                0
            }
        );
        if self.mode == Mode::ContextNoMem {
            return -12;
        }
        assert!(self.memory.borrow().is_empty());
        let mut m = self.memory.borrow_mut();
        m.extend((0..2 * PAGE).map(|i| (i / PAGE + i % 251) as u8));
        if self.mode == Mode::PrBus {
            m.fill(0xff);
        }
        0
    }
    fn pramin_io(&mut self, op: u32, slot: u32, data: Option<&mut [u8; PAGE]>) -> i32 {
        let n = self.access.get() + 1;
        self.access.set(n);
        let mut m = self.memory.borrow_mut();
        assert_eq!(m.len(), 2 * PAGE);
        assert!(slot <= 1);
        let offset = slot as usize * PAGE;
        match op {
            0 => {
                let out = data.unwrap();
                out.copy_from_slice(&m[offset..offset + PAGE]);
                if (self.mode == Mode::ContextBad && n == 18)
                    || (self.mode == Mode::PrTorn && n == 4)
                    || (self.mode == Mode::PrMismatch && n == 9)
                    || (self.mode == Mode::PrRestore && n == 19)
                {
                    out[PAGE - 1] ^= 0x80;
                }
            }
            1 => {
                assert_ne!(self.mode, Mode::PrRead);
                let buf = data.unwrap();
                if self.mode == Mode::PrPartial && n == 6 {
                    m[offset..offset + 28].copy_from_slice(&buf[..28]);
                    return IO;
                }
                m[offset..offset + PAGE].copy_from_slice(buf);
            }
            2 => {
                assert!(data.is_none());
                if self.mode == Mode::PrTimeout && n == 7 {
                    return TIMEOUT;
                }
            }
            3 => {
                assert!(data.is_none());
                if self.mode.retained() {
                    assert_eq!(n, 20);
                    assert_eq!(m[7], 0xc5);
                } else if self.mode != Mode::PrBus {
                    assert!(
                        m.iter()
                            .copied()
                            .enumerate()
                            .all(|(i, x)| x == (i / PAGE + i % 251) as u8)
                    );
                }
                m.clear();
                if self.mode == Mode::PrClose {
                    return IO;
                }
            }
            _ => panic!(),
        }
        0
    }
    fn vm_root(&self, out: &mut [u64; 3]) -> i32 {
        if self.mode.vm() {
            *out = [
                u64::from(self.mode.pdb()),
                4,
                match self.mode {
                    Mode::Ce | Mode::CeDenied | Mode::CeOnePage => 1,
                    Mode::Bind | Mode::BindDenied => 6,
                    Mode::Obj | Mode::ObjDenied | Mode::ObjBusy => 7,
                    Mode::Mapped => 8,
                    Mode::Scheduled | Mode::EnableDenied | Mode::DisableDenied => 9,
                    Mode::Copy | Mode::ProbeTimeout => 10,
                    Mode::Roundtrip | Mode::BadReadback => 11,
                    Mode::Burst2 => 12,
                    Mode::Burst16 | Mode::BurstError => 13,
                    Mode::Burst1040 => 14,
                    Mode::Pair => 15,
                    Mode::Batch | Mode::BatchStopLost => 16,
                    Mode::BatchWrap | Mode::BatchError => 17,
                    Mode::Split => 18,
                    mode if mode.gr() => 36 - 6,
                    Mode::Wide { step, .. } => step - 6,
                    Mode::WideShort | Mode::WideMapError | Mode::WideError | Mode::WideStopLost => {
                        23
                    }
                    m if m.channel() => 5,
                    Mode::Context | Mode::ContextBad | Mode::ContextNoMem => 4,
                    Mode::PrRead => 2,
                    Mode::PrWrite
                    | Mode::PrBus
                    | Mode::PrTorn
                    | Mode::PrPartial
                    | Mode::PrMismatch
                    | Mode::PrRestore
                    | Mode::PrTimeout
                    | Mode::PrClose => 3,
                    _ => 0,
                },
            ];
            if self.mode == Mode::VmDrift && self.seq.get() > 2 {
                out[0] += 4096;
            }
        }
        0
    }
    fn vm_record(&self, t: &vm::Trace) {
        if self.mode.gr() {
            assert_eq!(t[13..17], [1, 2, 7, 20480]);
            assert_eq!(t[18], 56);
            assert_eq!(t[29], 1); // closed PRAMIN window
            assert!(self.memory.borrow().is_empty());
            let mut gr = self.gr.borrow_mut();
            assert!(!gr.recorded);
            gr.recorded = true;
            let phase = gr.phase;
            match self.mode {
                Mode::Gr => {
                    let free = ((ARGS[6] - (1 << 20)) / 4096) as u32;
                    let pinned = (GR_RAMIN - 0x100000) / 4096 + 4;
                    assert_eq!(phase, 13);
                    assert_eq!(t[..6], [0, 0x17ff, 0x17ff, 3, 4, 1]);
                    assert_eq!(t[19..25], [32, 0, free, free - pinned, free, 3]);
                    assert_eq!(t[28], 8192);
                    assert_eq!(t[41..43], [0, 0]);
                }
                Mode::GrPromoteDenied | Mode::GrBadResult => {
                    let denied = self.mode == Mode::GrPromoteDenied;
                    let rc = if denied { -121 } else { -84 };
                    assert_eq!(phase, if denied { 5 } else { 10 });
                    let mask = if denied { 0x1f } else { 0x141f }; assert_eq!(t[..6], [if denied { 38 } else { 60 }, mask, mask, 2, 4, 1]);
                    if denied {
                        assert_eq!(t[6..10], [0, 0x56, 76, 584]);
                    }
                    assert_eq!([t[12], t[20], t[41]], [rc as u32; 3]);
                    assert_eq!([t[19], t[28], t[42]], [0, 0, 1]);
                    assert_eq!(t[21..25], [0; 4]);
                }
                _ => unreachable!(),
            }
            return;
        }
        let schedule = match self.mode {
            Mode::EnableDenied => [0, 26, 0, 0],
            Mode::DisableDenied => [1, 26, 0, 26],
            Mode::BatchStopLost | Mode::WideStopLost => [1, 26, 0, 0],
            Mode::WideShort | Mode::WideMapError => [0; 4],
            mode if mode.scheduled() => [1, 26, 1, 26],
            _ => [0; 4],
        };
        assert_eq!(t[57..61], schedule);
        assert_eq!(self.probe.get().is_some(), t[57] == 1);
        let (failed, sent, confirmed, checks) = match self.mode {
            Mode::BadReadback => {
                assert_eq!(self.data.get(), 2);
                assert_eq!(t[28], 8192);
                assert_eq!(t[37..43], [1, 1, 392, 16, BAD as u32, 0]);
                assert_eq!(t[20], BAD as u32);
                (22, 0x3ff, 0x3ff, 3)
            }
            mode if mode.retained() => {
                let alloc = u32::from(!matches!(mode, Mode::ChDeny | Mode::ChShort));
                assert_eq!((t[37], t[38], t[42]), (alloc, 0, 1));
                assert_eq!(t[21..25], [0; 4]);
                assert_eq!(t[28], 0);
                assert_eq!(t[29], 1);
                assert_ne!(t[41], 0);
                if mode.scheduled() {
                    // A timed-out copy still has to request STOP, but its
                    // successful STOP alone cannot release either object.
                    assert_eq!(t[51..57], [1, 28, 1, 40, 0, 0]);
                    let retained_data = |done, code| {
                        assert_eq!(self.probe.get(), Some(done));
                        assert_eq!(self.data.get(), 1); // No restore after partial DMA or lost STOP.
                        (0, code)
                    };
                    let (status, rc) = match mode {
                        Mode::ProbeTimeout => (0, TIMEOUT),
                        Mode::BurstError => retained_data(8, IO),
                        Mode::BatchError => retained_data(520, TIMEOUT),
                        Mode::BatchStopLost => retained_data(16, TIMEOUT),
                        Mode::WideError => retained_data(64, TIMEOUT),
                        Mode::WideStopLost => retained_data(128, TIMEOUT),
                        _ => (0x40, -121),
                    };
                    assert_eq!(t[6..8], [0, status]);
                    assert_eq!([t[12], t[20], t[41]], [rc as u32; 3]);
                }
                let fail = match mode {
                    Mode::BindDenied => 16,
                    Mode::ObjDenied => 17,
                    Mode::ObjBusy => 18,
                    Mode::EnableDenied => 19,
                    Mode::DisableDenied | Mode::BatchStopLost | Mode::WideStopLost => 20,
                    Mode::ProbeTimeout | Mode::BurstError | Mode::BatchError | Mode::WideError => {
                        21
                    }
                    _ => 14 + alloc,
                };
                (fail, 0x1f, 0x1f, 2)
            }
            Mode::ChBadDma => {
                assert_eq!(t[37..43], [0, 0, 0, 0, BAD as u32, 0]);
                assert_eq!(t[28], 8192);
                (13, 0x3ff, 0x3ff, 3)
            }
            Mode::Ce
            | Mode::PrRead
            | Mode::PrWrite
            | Mode::Context
            | Mode::Ch
            | Mode::Bind
            | Mode::Obj
            | Mode::Mapped
            | Mode::Scheduled
            | Mode::Copy
            | Mode::Burst2
            | Mode::Burst16
            | Mode::Burst1040
            | Mode::Pair
            | Mode::Batch
            | Mode::BatchWrap
            | Mode::Split
            | Mode::Wide { .. }
            | Mode::Roundtrip => {
                match self.mode {
                    mode if mode == Mode::Context || mode.channel() => {
                        if self.mode.channel() {
                            assert_eq!(t[37..43], [1, 1, 392, 16, 0, 0]);
                            let expected = match self.mode {
                                Mode::Obj | Mode::Mapped => [1, 28, 1, 40, 1, 16],
                                mode if mode.scheduled() => [1, 28, 1, 40, 1, 16],
                                Mode::Bind => [1, 28, 0, 0, 0, 0],
                                _ => [0; 6],
                            };
                            assert_eq!(t[51..57], expected);
                        }
                        assert_eq!(t[25..33], [1, 2, 16384, 8192, 1, 4, 1, 0]);
                        assert_eq!(t[33..37], [4096, 4096, 1, 1]);
                    }
                    Mode::PrRead => assert_eq!(t[25..33], [1, 0, 0, 0, 1, 0, 0, 0]),
                    Mode::PrWrite => assert_eq!(t[25..33], [1, 2, 16384, 8192, 1, 3, 1, 0]),
                    _ => assert_eq!(t[25..33], [0; 8]),
                }
                assert_eq!(t[13..17], [1, 2, 3, 4096]);
                let free = ((ARGS[6] - (1 << 20)) / 4096) as u32;
                let (pinned, busy) = if self.mode.roundtrip() {
                    assert_eq!(self.data.get(), 2);
                    (2 + self.mode.data_pages(), 3)
                } else {
                    (2, 2)
                };
                assert_eq!(t[20..25], [0, free, free - pinned, free, busy]);
                (0, 0x3ff, 0x3ff, 3)
            }
            Mode::ContextBad
            | Mode::ContextNoMem
            | Mode::PrBus
            | Mode::PrTorn
            | Mode::PrPartial
            | Mode::PrMismatch
            | Mode::PrRestore
            | Mode::PrTimeout
            | Mode::PrClose => {
                assert_ne!(t[32], 0);
                assert_eq!(t[32], t[20]);
                assert!(self.memory.borrow().is_empty());
                match self.mode {
                    Mode::ContextNoMem | Mode::PrTorn | Mode::PrBus => assert_eq!(t[31], 0),
                    Mode::PrRestore => assert_eq!(t[28], 4096),
                    Mode::PrClose => assert_eq!(t[29], 0),
                    _ => assert_eq!(t[28], 8192),
                }
                (13, 0x3ff, 0x3ff, 3)
            }
            Mode::CeDenied => (12, 0, 0, 1),
            Mode::WideShort | Mode::WideMapError => {
                let mapped = self.mode == Mode::WideMapError;
                assert_eq!(self.data.get(), u32::from(mapped));
                assert_eq!(self.access.get(), 0);
                assert_eq!(t[20] as i32, if mapped { IO } else { -12 });
                assert_eq!(t[21..25], [0; 4]);
                (13, 0, 0, 1)
            }
            Mode::CeOnePage => {
                assert_eq!(t[20] as i32, -12);
                assert_eq!(t[21..25], [0; 4]);
                (13, 0x3ff, 0x3ff, 3)
            }
            Mode::Vm => (0, 0x3ff, 0x3ff, 3),
            Mode::VmDenied => (5, 0x3df, 0x3cf, 2),
            Mode::VmDrift => (5, 0x3cf, 0x3cf, 1),
            Mode::VmEmpty | Mode::VmForeign | Mode::VmRpcError => (5, 0x1f, 0xf, 2),
            Mode::VmUnsetShort | Mode::VmRevokeFailed => (6, 0x3f, 0x1f, 2),
            Mode::VmWrongSeq => (1, 1, 0, 1),
            _ => panic!("unexpected VM record"),
        };
        assert_eq!(t[..6], [failed, sent, confirmed, checks, 4, 1]);
    }
    fn snapshot(&self, out: &mut Args) -> i32 {
        *out = ARGS;
        if self.mode == Mode::Drift {
            out[3] ^= 0x100;
        }
        0
    }

    fn start(&mut self, lo: u32, hi: u32) -> i32 {
        assert_eq!((lo, hi), (0x1000, 1));
        assert_eq!(*self.syncs.borrow(), [1]);
        if self.mode == Mode::Failure {
            return IO;
        }
        // SAFETY: the CPU-validated prefix is relinquished before start.
        let image = unsafe { core::slice::from_raw_parts_mut(self.ptr, libos::BYTES) };
        assert_eq!(get(image, CMD + WRITE), 2);
        for (i, f) in [72, 73].into_iter().enumerate() {
            let off = page_at(CMD, i, 0);
            let req = packet::decode(&image[off..off + PAGE]).unwrap();
            assert_eq!((req.function, req.sequence), (f, i as u32));
        }
        image.copy_within(CMD..CMD + 32, MSG);
        set(image, MSG + WRITE, 0);
        set(image, MSG + READ, 2);
        match self.mode {
            Mode::NoInit => {}
            Mode::EmptyEvents => {
                // Reproduce the observed GA102 INIT_DONE header: length 32,
                // MQ sequence 4 and RPC sequence 0 after four prior events.
                for _ in 0..4 {
                    self.frame(image, 0x100f, &[0; 8]);
                }
                self.frame(image, INIT_DONE, &[]);
            }
            Mode::ShortInit => self.frame(image, INIT_DONE, &[0; 3]),
            Mode::Unknown => self.frame(image, 0x1234, &[]),
            Mode::BadCursor => set(image, MSG + WRITE, 63),
            Mode::Sequencer => {
                let mut body = [0; 52];
                set(&mut body, 0, 4);
                set(&mut body, 4, 3);
                set(&mut body, 44, 0x110c00);
                set(&mut body, 48, 0xffffffff);
                self.frame(image, RUN_SEQUENCE, &body);
                self.frame(image, INIT_DONE, &[0; 4]);
            }
            Mode::SequenceDelay | Mode::SequenceExpired => {
                // Match the observed 6256-byte RPC envelope, without
                // replaying any real firmware command or address.
                let mut body = vec![0; 6256 - packet::RPC_HEADER];
                let capacity = ((body.len() - 40) / 4) as u32;
                set(&mut body, 0, capacity);
                set(&mut body, 4, 2);
                set(&mut body, 40, 3);
                set(&mut body, 44, 4);
                self.frame(image, RUN_SEQUENCE, &body);
                self.frame(image, INIT_DONE, &[0; 4]);
            }
            _ => {
                if self.mode == Mode::Extra {
                    self.frame(image, 0x100c, &[0; 8]);
                }
                self.frame(image, INIT_DONE, &[0; 4]);
            }
        }
        0
    }

    fn sync(&self, op: u32) {
        assert!(op <= 3);
        self.syncs.borrow_mut().push(op);
        if op == 2 {
            self.ring();
        }
        if op == 3 && self.mode == Mode::SequenceExpired {
            self.tick.set(15_000_000);
        }
        // Change state after staging the unload, before its publication.
        if op == 1 && self.seq.get() == 2 {
            match self.mode {
                Mode::RejectedExpired => self.tick.set(5_000_000),
                Mode::RejectedGeometry => {
                    // SAFETY: only the emulated firmware touches this MSG header.
                    unsafe {
                        self.ptr.add(MSG + 12).cast::<u32>().write_volatile(62);
                    }
                }
                _ => {}
            }
        }
    }
    fn now(&self) -> u64 {
        self.tick.get()
    }
    fn wait(&self, us: u32) {
        assert!(us <= 1000);
        self.tick.set(self.tick.get() + 1_000_000);
    }
    fn mailbox(&self) -> u32 {
        if self.mode == Mode::NoHalt {
            0x80000001
        } else {
            0x80000000
        }
    }
}

fn exercise(mode: Mode, expected: i32) -> (Report, Vec<u64>, Vec<u32>) {
    let mut image = vec![0; libos::BYTES];
    assert!(libos::init(&mut image, ARGS[7], ARGS[8]));
    let mut scratch = vec![0u8; 3 * PAGE];
    let mut report = [0; 24];
    let mut work = vec![u64::MAX; WORK / 8];
    // SAFETY: nonoverlapping host allocations retained throughout the test.
    let rc = unsafe {
        cold::gcl_gsp_host_prefix(
            image.as_mut_ptr(),
            image.len(),
            ARGS[7],
            ARGS[8],
            ARGS.as_ptr(),
            scratch.as_mut_ptr(),
            scratch.len(),
            ARGS[5],
            ARGS[6],
            1,
        )
    };
    assert_eq!(rc, 0);
    if mode == Mode::Dirty {
        image[MSG + PAGE] ^= 1;
    }
    let ptr = image.as_mut_ptr();
    let peer = Peer {
        ptr,
        mode,
        tick: Cell::new(0),
        seq: Cell::new(0),
        syncs: RefCell::new(vec![]),
        access: Cell::new(0),
        probe: Cell::new(None),
        data: Cell::new(0),
        memory: RefCell::new(vec![]),
        gr: RefCell::default(),
    };
    let rc = unsafe {
        invoke(
            &peer,
            ptr,
            image.len(),
            &ARGS,
            work.as_mut_ptr().cast(),
            WORK,
            &mut report,
        )
    };
    assert_eq!(rc, expected, "{mode:?} {report:x?}");
    assert_eq!(peer.gr.borrow().recorded, mode.gr());
    let out = work[17 * PAGE / 8..17 * PAGE / 8 + 32].to_vec();
    if rc != 0 {
        assert!(out.iter().all(|w| *w == 0));
        assert_eq!(report[10], 0);
    }
    (report, out, peer.syncs.into_inner())
}

#[test]
fn gr_step36_acknowledges_split_golden_vas_before_compute_and_unload() {
    let (r, ranges, ops) = exercise(Mode::Gr, 0);
    assert_eq!(r[..7], [9, 1, 1, 1, 1, 1, 1]);
    assert_eq!(r[10..17], [1, 43, 42, 43, 43, 42, 42]);
    assert_eq!(ranges[..2], [1 << 20, ARGS[6]]);
    assert_eq!(ops.iter().filter(|&&op| op == 2).count(), 41);
}

#[test]
fn gr_step36_refuses_promotion_or_bad_result_and_holds_backing_until_unload() {
    for (mode, rc, tx) in [
        (Mode::GrPromoteDenied, -121, 23),
        (Mode::GrBadResult, -84, 36),
    ] {
        let (r, _, ops) = exercise(mode, rc);
        assert_eq!(r[0], 12);
        assert_eq!(r[4..7], [1, 1, 1]);
        assert_eq!(r[10..15], [0, tx, tx - 1, tx, tx]);
        assert_eq!(ops.iter().filter(|&&op| op == 2).count() as u32, tx - 2);
    }
}

#[test]
fn vm_lifetime_across_get_and_unload() {
    for (mode, rc, tx) in [
        (Mode::Ce, 0, 16),
        (Mode::Ch, 0, 18),
        (Mode::ChShortFree, BAD, 13),
        (Mode::Bind, 0, 19),
        (Mode::Obj, 0, 21),
        (Mode::Mapped, 0, 21),
        (Mode::Scheduled, 0, 23),
        (Mode::Copy, 0, 23),
        (Mode::Roundtrip, 0, 23),
        (Mode::BadReadback, BAD, 23),
        (Mode::EnableDenied, -121, 15),
        (Mode::DisableDenied, -121, 16),
        (Mode::ProbeTimeout, TIMEOUT, 16),
        (Mode::BindDenied, -121, 13),
        (Mode::ObjDenied, -121, 14),
        (Mode::ObjBusy, -121, 15),
        (Mode::ChBadDma, BAD, 16),
        (Mode::ChShort, BAD, 12),
        (Mode::ChDeny, -121, 12),
        (Mode::ChFree, -121, 13),
        (Mode::ChForeign, BAD, 13),
        (Mode::Context, 0, 16),
        (Mode::ContextBad, -84, 16),
        (Mode::ContextNoMem, -12, 16),
        (Mode::PrRead, 0, 16),
        (Mode::PrWrite, 0, 16),
        (Mode::PrBus, IO, 16),
        (Mode::PrTorn, BAD, 16),
        (Mode::PrPartial, IO, 16),
        (Mode::PrMismatch, BAD, 16),
        (Mode::PrRestore, BAD, 16),
        (Mode::PrTimeout, TIMEOUT, 16),
        (Mode::PrClose, IO, 16),
        (Mode::CeDenied, -121, 6),
        (Mode::CeOnePage, -12, 16),
        (Mode::Vm, 0, 14),
        (Mode::VmDenied, -121, 13),
        (Mode::VmDrift, STALE, 12),
        (Mode::VmForeign, BAD, 9),
        (Mode::VmEmpty, BAD, 9),
        (Mode::VmUnsetShort, BAD, 10),
        (Mode::VmRpcError, -121, 9),
        (Mode::VmRevokeFailed, -121, 10),
        (Mode::VmCollision, BAD, 4),
    ] {
        let (r, _, ops) = exercise(mode, rc);
        assert_eq!(r[4..7], [1, 1, 1]);
        assert_eq!(r[11], tx);
        assert_eq!(r[13..15], [tx, tx]);
        assert_eq!(ops.iter().filter(|&&op| op == 2).count() as u32, tx - 2);
    }
}

#[test]
fn vram_series_share_one_schedule_and_one_lease() {
    for mode in [
        Mode::Burst2,
        Mode::Burst16,
        Mode::Burst1040,
        Mode::Pair,
        Mode::Batch,
        Mode::BatchWrap,
        Mode::Split,
    ] {
        let (r, _, ops) = exercise(mode, 0);
        assert_eq!(r[4..7], [1, 1, 1]);
        assert_eq!(r[11..15], [23, 22, 23, 23]);
        assert_eq!(ops.iter().filter(|&&op| op == 2).count(), 21);
    }
}

#[test]
fn multipage_series_reserve_the_whole_extent_once_and_submit_by_lane() {
    // Independent expectations for CE submission (depth) and for the
    // contiguous VRAM extent (pages) passed to the mapping callback.
    for (step, jobs, depth, pages) in [
        (25, 2, 2, 4),
        (26, 16, 4, 8),
        (27, 128, 4, 64),
        (28, 1040, 3, 48),
        (29, 128, 4, 64),
        (30, 4, 2, 4),
        (31, 16, 2, 4),
        (32, 1040, 2, 4),
    ] {
        let mode = Mode::Wide {
            step,
            jobs,
            depth,
            pages,
        };
        let (r, _, ops) = exercise(mode, 0);
        assert_eq!(r[4..7], [1, 1, 1]);
        assert_eq!(r[11..15], [23, 22, 23, 23]);
        assert_eq!(ops.iter().filter(|&&op| op == 2).count(), 21);
    }
}

#[test]
fn invalid_multipage_requests_never_reach_set_or_create_a_channel() {
    for (mode, code) in [(Mode::WideShort, -12), (Mode::WideMapError, IO)] {
        let (r, _, _) = exercise(mode, code);
        assert_eq!(r[11..15], [6, 5, 6, 6]); // Discovery only, then unload.
    }
    let unknown = Mode::Wide {
        step: 62,
        jobs: 128,
        depth: 4,
        pages: 64,
    };
    let (r, _, _) = exercise(unknown, BAD);
    assert_eq!(r[11..15], [4, 3, 4, 4]); // No discovery or mapping.
}

#[test]
fn partial_vram_series_disables_then_unloads_without_restore_or_free() {
    for (mode, code) in [
        (Mode::BurstError, IO),
        (Mode::BatchError, TIMEOUT),
        (Mode::WideError, TIMEOUT),
    ] {
        let (r, _, ops) = exercise(mode, code);
        assert_eq!(r[4..7], [1, 1, 1]);
        // STOP is the final RM request. The only remaining RPC is UNLOAD.
        assert_eq!(r[11..15], [16, 15, 16, 16]);
        assert_eq!(r[17], UNLOAD);
        assert_eq!(ops.iter().filter(|&&op| op == 2).count(), 14);
    }
}

#[test]
fn missing_batch_stop_ack_retires_all_backing_without_another_request() {
    for mode in [Mode::BatchStopLost, Mode::WideStopLost] {
        let (r, _, ops) = exercise(mode, TIMEOUT);
        assert_eq!(r[4..7], [0, 0, 0]);
        assert_eq!(r[11..15], [15, 13, 15, 15]);
        assert_eq!(ops.iter().filter(|&&op| op == 2).count(), 13);
    }
}

#[test]
fn vm_wrong_inner_sequence_poisons_channel_before_reuse() {
    let (r, _, _) = exercise(Mode::VmWrongSeq, BAD);
    assert_eq!(r[4..7], [0, 0, 0]);
    assert_eq!(r[11], 4);
}

#[test]
fn rejected_get_only_submits_fixed_unload_without_claiming_ack_or_ranges() {
    for mode in [Mode::BadConfig, Mode::EmptyConfig] {
        let (r, ranges, ops) = exercise(mode, BAD);
        assert_eq!(r[..7], [5, 1, 1, 0, 1, 0, 0]);
        assert_eq!(r[7..11], [0; 4]);
        assert_eq!(r[11..17], [3, 1, 3, 3, 2, 1]);
        assert_eq!(r[17], info::GET);
        let bit = if mode == Mode::EmptyConfig { 28 } else { 23 };
        assert_eq!(r[23], 6 | (1 << bit));
        assert_eq!(ops.iter().filter(|&&op| op == 2).count(), 2);
        assert_eq!(ops.iter().filter(|&&op| op == 3).count(), 1);
        assert!(ranges.iter().all(|w| *w == 0));
    }
}

#[test]
fn rejected_get_never_retries_corrupt_stale_unread_or_queued_replies() {
    for mode in [
        Mode::RejectedUnread,
        Mode::RejectedExtra,
        Mode::RejectedExpired,
        Mode::RejectedGeometry,
        Mode::RejectedChecksum,
        Mode::RejectedSeq,
        Mode::RejectedRpcSeq,
        Mode::RejectedResult,
        Mode::RejectedType,
    ] {
        let (r, _, ops) = exercise(mode, BAD);
        assert_eq!(r[..7], [5, 1, 1, 0, 0, 0, 0], "{mode:?}");
        assert_eq!(ops.iter().filter(|&&op| op == 2).count(), 1, "{mode:?}");
        assert_eq!(ops.iter().filter(|&&op| op == 3).count(), 1, "{mode:?}");
    }
}

#[test]
fn live_r535_header_only_init_and_unload_keep_full_static_reply() {
    let (r, ranges, _) = exercise(Mode::EmptyEvents, 0);
    assert_eq!(r[..7], [9, 1, 1, 1, 1, 1, 1]);
    assert_eq!(r[11..17], [4, 7, 4, 4, 7, 7]);
    assert_eq!(r[17..], [UNLOAD, 32, 0, 0, 6, 0, 0]);
    assert_eq!(ranges[..2], [1 << 20, ARGS[6]]);
    for (mode, phase, f, len, flag) in [
        (Mode::ShortInit, 3, INIT_DONE, 35, 28),
        (Mode::EmptyConfig, 5, info::GET, 32, 28),
        (Mode::ShortAck, 7, UNLOAD, 36, 28),
        (Mode::WrongEmptyAckSeq, 7, UNLOAD, 32, 15),
    ] {
        let (r, _, _) = exercise(mode, BAD);
        assert_eq!((r[0], r[17], r[18]), (phase, f, len));
        assert_ne!(r[23] & (1 << flag), 0);
        assert_eq!(r[16] + 1, r[15]);
        assert_eq!(r[5], 0);
    }
}

#[test]
fn live_prefix_to_config_to_halt_obeys_dma_order() {
    for mode in [Mode::Good, Mode::Extra, Mode::Unsupported] {
        let (r, out, ops) = exercise(mode, 0);
        assert_eq!(r[..10], [9, 1, 1, 1, 1, 1, 1, 5, 5, 3]);
        assert_eq!(r[11], 4);
        let received = if mode == Mode::Extra { 5 } else { 3 };
        assert_eq!(r[12..17], [received, 4, 4, received, received]);
        assert_eq!(r[17..], [UNLOAD, 40, 0, 0, received - 1, 1, 0]);
        if mode == Mode::Unsupported {
            assert_eq!(r[10], 0);
            assert_eq!(out, [0; 32]);
        } else {
            assert_eq!(r[10], 1);
            assert_eq!(out[..2], [1 << 20, ARGS[6]]);
            assert_eq!(out[2..], [0; 30]);
        }
        assert_eq!(ops.iter().filter(|&&v| v == 3).count(), received as usize);
        assert_eq!(ops.windows(2).filter(|v| *v == [1, 2]).count(), 2);
        assert!(ops.contains(&0));
    }
}

#[test]
fn live_unimplemented_sequencer_callbacks_fail_closed() {
    let peer = Peer {
        ptr: core::ptr::null_mut(),
        mode: Mode::Good,
        tick: Cell::new(0),
        seq: Cell::new(0),
        syncs: RefCell::new(vec![]),
        access: Cell::new(0),
        probe: Cell::new(None),
        data: Cell::new(0),
        memory: RefCell::new(vec![]),
        gr: RefCell::default(),
    };
    let mut port = &peer;
    port.trace(0, 0, 0);
    assert_eq!(port.core(5), -95);
    assert_eq!(port.reg(0), u32::MAX);
    assert_eq!(port.put(0, 1), -95);
    assert!(peer.syncs.borrow().is_empty());
}

#[test]
fn live_two_page_sequence_keeps_one_rpc_number_and_original_boot_deadline() {
    let (r, _, _) = exercise(Mode::SequenceDelay, 0);
    assert_eq!(r[..7], [9, 1, 1, 1, 1, 1, 1]);
    // Four messages, five pages: sequence, INIT_DONE, config and unload.
    assert_eq!(r[11..17], [4, 4, 4, 4, 5, 5]);
    assert_eq!(r[23], 0);
    let (r, _, ops) = exercise(Mode::SequenceExpired, TIMEOUT);
    assert_eq!(r[..7], [3, 1, 0, 0, 0, 0, 0]);
    assert_eq!(r[11..17], [2, 1, 2, 2, 3, 2]);
    assert_eq!(r[17..19], [RUN_SEQUENCE, 6256]);
    assert_eq!(r[23], 4);
    assert!(!ops.contains(&2));
}

#[test]
fn live_rejects_bad_headers_unknown_events_sequencer_and_late_shutdown() {
    for (mode, rc, phase) in [
        (Mode::Drift, STALE, 1),
        (Mode::Dirty, BAD, 1),
        (Mode::Failure, IO, 2),
        (Mode::NoInit, TIMEOUT, 3),
        (Mode::BadCursor, BAD, 3),
        (Mode::Unknown, BAD, 3),
        (Mode::Sequencer, -95, 3),
        (Mode::MsgCorrupt, BAD, 3),
        (Mode::BadConfig, BAD, 5),
        (Mode::AckCorrupt, BAD, 7),
        (Mode::BadSequence, BAD, 7),
        (Mode::NoHalt, TIMEOUT, 8),
    ] {
        let (r, _, ops) = exercise(mode, rc);
        assert_eq!(r[0], phase, "{mode:?}");
        assert_eq!(r[1], u32::from(phase > 1));
        assert_eq!(r[6], 0);
        if phase <= 3 {
            assert!(!ops.contains(&2));
        }
        if mode == Mode::Unknown {
            assert_eq!(r[17], 0x1234);
            assert_eq!(r[16], 0);
        }
        if mode == Mode::Sequencer {
            assert_eq!(r[17], RUN_SEQUENCE);
            assert_eq!(r[23], 3);
        }
        if mode == Mode::BadSequence {
            assert_eq!(r[23], 2 | (1 << 15));
        }
        let flag = match mode {
            Mode::BadCursor => 29,
            Mode::Unknown => 19,
            Mode::MsgCorrupt => 16,
            Mode::BadConfig => 23,
            Mode::AckCorrupt => 28,
            _ => continue,
        };
        assert_ne!(r[23] & (1 << flag), 0, "{mode:?}");
    }
}

#[test]
fn live_workspace_rejects_short_unaligned_and_aliased_buffers() {
    let mut bytes = vec![0u64; libos::BYTES / 8];
    let ptr = bytes.as_mut_ptr().cast::<u8>();
    let peer = Peer {
        ptr,
        mode: Mode::Good,
        tick: Cell::new(0),
        seq: Cell::new(0),
        syncs: RefCell::new(vec![]),
        access: Cell::new(0),
        probe: Cell::new(None),
        data: Cell::new(0),
        memory: RefCell::new(vec![]),
        gr: RefCell::default(),
    };
    let mut work = vec![0u64; WORK / 8 + 1];
    let w = work.as_mut_ptr().cast::<u8>();
    let mut out = [0x55; 24];
    for (p, n) in [(ptr, WORK), (w, WORK - 1), (w.wrapping_add(1), WORK)] {
        let rc = unsafe { invoke(&peer, ptr, libos::BYTES, &ARGS, p, n, &mut out) };
        assert_eq!(rc, INVALID);
    }
    assert!(peer.syncs.borrow().is_empty());
    assert_eq!(out, [0x55; 24]);
}
