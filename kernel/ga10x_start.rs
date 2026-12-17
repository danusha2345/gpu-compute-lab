// SPDX-License-Identifier: GPL-2.0-only
//! Read-only admission report and a separately exercised startup ledger.
//! There is no physical start entry point or hardware transport here.
use super::gcl_ga10x_chip;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Board {
    pub bdf: u32, // domain:16, bus:8, devfn:8
    pub class: u32,
    pub revision: u32,
    pub vendor: u16,
    pub device: u16,
    pub subvendor: u16,
    pub subdevice: u16,
}

// Keep in sync with struct gcl_ga10x_snapshot in bridge.c.
#[repr(C)]
pub struct Snapshot {
    pub board: Board,
    pub profile: u32,
    pub owner: u32,
    pub display: u32, // 0 unknown, 1 primary, 2 secondary
    pub bars: u32,
    pub iommu_group: i32,
    pub headers: u32,
}
const _: () = assert!(size_of::<Snapshot>() == 44);

// A diagnostic snapshot cannot provide these independent assurances.
// Only the private laboratory model below supplies an active plan.
struct Plan {
    board: Board,
    recovery: bool,
    isolation: bool,
    trusted: bool,
    compatible: bool,
    service_layout: bool,
    transport: bool,
}

const SELECTION: u32 = 1;
const CHIP: u32 = 1 << 1;
const OWNER: u32 = 1 << 2;
const DISPLAY: u32 = 1 << 3;
const APERTURES: u32 = 1 << 4;
const GROUP: u32 = 1 << 5;
const FILES: u32 = 1 << 6;
const DIAGNOSTIC: u32 = 1 << 7;
const BOARD: u32 = 1 << 8;
const RECOVERY: u32 = 1 << 9;
const ISOLATION: u32 = 1 << 10;
const TRUST: u32 = 1 << 11;
const PROTOCOL: u32 = 1 << 12;
const LAYOUT: u32 = 1 << 13;
const TRANSPORT: u32 = 1 << 14;

fn blockers(s: &Snapshot, plan: Option<&Plan>) -> u32 {
    let id = s.board;
    let mut b = 0;
    if s.profile != 2 {
        b |= SELECTION;
    }
    if gcl_ga10x_chip(id.vendor, id.device, id.class) == 0 {
        b |= CHIP;
    }
    if s.owner != 1 {
        b |= OWNER;
    }
    if s.display != 2 {
        b |= DISPLAY;
    }
    if s.bars & 3 != 3 {
        b |= APERTURES;
    }
    if s.iommu_group < 0 {
        b |= GROUP;
    }
    if s.headers != 0xf {
        b |= FILES;
    }
    let Some(p) = plan else {
        return b
            | DIAGNOSTIC
            | BOARD
            | RECOVERY
            | ISOLATION
            | TRUST
            | PROTOCOL
            | LAYOUT
            | TRANSPORT;
    };
    if id != p.board
        || id.revision > u8::MAX as u32
        || matches!(id.subvendor, 0 | 0xffff)
        || matches!(id.subdevice, 0 | 0xffff)
    {
        b |= BOARD;
    }
    if !p.recovery {
        b |= RECOVERY;
    }
    if !p.isolation {
        b |= ISOLATION;
    }
    if !p.trusted {
        b |= TRUST;
    }
    if !p.compatible {
        b |= PROTOCOL;
    }
    if !p.service_layout {
        b |= LAYOUT;
    }
    if !p.transport {
        b |= TRANSPORT;
    }
    b
}

/// Diagnostic-only ABI. The C bridge supplies a private immutable snapshot,
/// never a hardware address. There is deliberately no plan argument.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_ga10x_blockers(snapshot: &Snapshot) -> u32 {
    blockers(snapshot, None)
}

// A step is committed only after its own positive completion. The final
// step denotes acceptance of a compatible handshake, not a compute queue.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Stage {
    Claim = 1,
    ServiceMemory,
    DmaMap,
    Interrupts,
    Gsp,
    Handshake,
}
const STAGES: u8 = Stage::Handshake as u8;

impl Stage {
    fn at(n: u8) -> Option<Self> {
        match n {
            1 => Some(Self::Claim),
            2 => Some(Self::ServiceMemory),
            3 => Some(Self::DmaMap),
            4 => Some(Self::Interrupts),
            5 => Some(Self::Gsp),
            6 => Some(Self::Handshake),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Diagnostic,
    Preparing,
    Negotiated,
    Stopping,
    Quarantined,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    serial: u64,
    stage: Stage,
    release: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Confirmed,
    Refused, // operation definitely did not take effect
    Unknown, // timeout, lost response or indeterminate partial action
}

struct Ledger {
    state: State,
    // The confirmed resources are always a contiguous prefix of Stage.
    held: u8,
    serial: u64,
    pending: Option<Request>,
    failure: Option<Request>,
    // A timed-out acquisition may have completed outside the known prefix.
    // Never reclaim this stage or any of its dependencies on a late reply.
    retained: Option<Request>,
}

impl Ledger {
    fn new() -> Self {
        Self {
            state: State::Diagnostic,
            held: 0,
            serial: 0,
            pending: None,
            failure: None,
            retained: None,
        }
    }
    fn begin(&mut self, s: &Snapshot, plan: Option<&Plan>) -> bool {
        if self.state != State::Diagnostic
            || self.held != 0
            || self.pending.is_some()
            || self.retained.is_some()
            || self.serial == u64::MAX
            || blockers(s, plan) != 0
        {
            return false;
        }
        self.failure = None;
        self.state = State::Preparing;
        true
    }
    fn stop(&mut self) -> bool {
        if self.state != State::Negotiated || self.pending.is_some() {
            return false;
        }
        self.state = State::Stopping;
        true
    }
    fn issue(&mut self) -> Option<Request> {
        if self.pending.is_some() {
            return None;
        }
        let (stage, release) = match self.state {
            State::Preparing => (Stage::at(self.held.checked_add(1)?)?, false),
            State::Stopping => (Stage::at(self.held)?, true),
            _ => return None,
        };
        let Some(serial) = self.serial.checked_add(1) else {
            self.state = State::Quarantined;
            return None;
        };
        let request = Request {
            serial,
            stage,
            release,
        };
        self.serial = serial;
        self.pending = Some(request);
        Some(request)
    }
    fn complete(&mut self, r: Request, outcome: Outcome) -> bool {
        if self.pending != Some(r) {
            return false;
        }
        self.pending = None;
        if outcome != Outcome::Confirmed {
            if self.failure.is_none() {
                self.failure = Some(r);
            }
            if r.release || outcome == Outcome::Unknown {
                // Even a *definite* failure to release means the resource
                // is still live. There is no recovery proof in this build.
                self.retained = Some(r);
                self.state = State::Quarantined;
            } else {
                self.state = if self.held == 0 {
                    State::Diagnostic
                } else {
                    State::Stopping
                };
            }
        } else if r.release {
            self.held -= 1;
            if self.held == 0 {
                self.state = State::Diagnostic;
            }
        } else {
            self.held += 1;
            if self.held == STAGES {
                self.state = State::Negotiated;
            }
        }
        true
    }
}

// The fixture is intentionally synthetic. It cannot be selected by a PCI
// parameter. These tests exercise protocol bookkeeping only, with no I/O.
fn fixture() -> (Snapshot, Plan) {
    let board = Board {
        bdf: 0x0012_3400,
        class: 0x030200,
        revision: 0x42,
        vendor: 0x10de,
        device: 0x2204,
        subvendor: 0x1234,
        subdevice: 0x5678,
    };
    (
        Snapshot {
            board,
            profile: 2,
            owner: 1,
            display: 2,
            bars: 3,
            iommu_group: 7,
            headers: 15,
        },
        Plan {
            board,
            recovery: true,
            isolation: true,
            trusted: true,
            compatible: true,
            service_layout: true,
            transport: true,
        },
    )
}

fn exercise_step(l: &mut Ledger, n: u8, release: bool, answer: Outcome) -> bool {
    let Some(r) = l.issue() else {
        return false;
    };
    let stale = Request {
        serial: r.serial.wrapping_sub(1),
        ..r
    };
    r.stage as u8 == n
        && r.release == release
        && l.issue().is_none()
        && !l.stop()
        && !l.complete(stale, Outcome::Confirmed)
        && l.complete(r, answer)
        && !l.complete(r, Outcome::Confirmed)
}

fn blocked(l: &mut Ledger, s: &Snapshot, p: &Plan, n: u8, release: bool) -> bool {
    let Some(r) = l.retained else {
        return false;
    };
    l.state == State::Quarantined
        && r.stage as u8 == n
        && r.release == release
        && l.held == if release { n } else { n - 1 }
        && !l.complete(r, Outcome::Confirmed)
        && !l.begin(s, Some(p))
        && !l.stop()
        && l.issue().is_none()
}

// Inject one failure into a real ledger transition and verify both the exact
// reverse order of the known prefix and which operations must now be denied.
fn scenario(
    l: &mut Ledger,
    s: &Snapshot,
    p: &Plan,
    at: u8,
    release: bool,
    answer: Outcome,
) -> bool {
    if !l.begin(s, Some(p)) || l.begin(s, Some(p)) {
        return false;
    }
    let mut depth = 0;
    for n in 1..=STAGES {
        let inject = n == at && !release;
        if !exercise_step(
            l,
            n,
            false,
            if inject { answer } else { Outcome::Confirmed },
        ) {
            return false;
        }
        if inject {
            if answer == Outcome::Unknown {
                return blocked(l, s, p, n, false);
            }
            break;
        }
        depth = n;
    }
    if depth == STAGES && (l.state != State::Negotiated || l.issue().is_some() || !l.stop()) {
        return false;
    }
    while depth != 0 {
        let inject = release && depth == at;
        if !exercise_step(
            l,
            depth,
            true,
            if inject { answer } else { Outcome::Confirmed },
        ) {
            return false;
        }
        if inject {
            return blocked(l, s, p, depth, true);
        }
        depth -= 1;
    }
    l.state == State::Diagnostic
        && l.held == 0
        && l.pending.is_none()
        && l.retained.is_none()
        && l.failure.map_or(0, |r| r.stage as u8) == at
        && l.issue().is_none()
}

/// Mandatory lab-only gate. Nonzero results locate the failing case.
/// No function here starts a device, allocates memory or calls Linux.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_ga10x_start_selftest() -> u32 {
    let (s, p) = core::hint::black_box(fixture());
    let mut cycles = Ledger::new();
    if gcl_ga10x_blockers(&s) & DIAGNOSTIC == 0
        || cycles.begin(&s, None)
        || cycles.issue().is_some()
    {
        return 1;
    }
    for n in 1..=STAGES {
        let mut refused = Ledger::new();
        if !scenario(&mut refused, &s, &p, n, false, Outcome::Refused)
            || !scenario(&mut refused, &s, &p, 0, false, Outcome::Confirmed)
        {
            return 0x100 + u32::from(n);
        }
        for (tag, release, answer) in [
            (0x200, false, Outcome::Unknown),
            (0x300, true, Outcome::Refused),
            (0x400, true, Outcome::Unknown),
        ] {
            if !scenario(&mut Ledger::new(), &s, &p, n, release, answer) {
                return tag + u32::from(n);
            }
        }
    }
    for i in 0..10 {
        if !scenario(&mut cycles, &s, &p, 0, false, Outcome::Confirmed) {
            return 0x500 + i;
        }
    }
    if cycles.serial != 10 * 2 * u64::from(STAGES) {
        return 2;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_chip_different_boards_cannot_reuse_start_plan() {
        // PnP + PCI IDs captured on EPYC, 2026-12-17. Windows inventory
        // provides identity only. It cannot grant Linux ownership or DMA.
        let boards = [(0x0100, 0x1569, 0x2204), (0x2100, 0x1043, 0x87b5)].map(
            |(bdf, subvendor, subdevice)| Board {
                bdf,
                class: 0x030000,
                revision: 0xa1,
                vendor: 0x10de,
                device: 0x2204,
                subvendor,
                subdevice,
            },
        );
        for board in boards {
            let profile = crate::gcl_profile(board.vendor, board.device, board.class, false, true);
            assert_eq!(profile, 2);
            assert_eq!(gcl_ga10x_chip(board.vendor, board.device, board.class), 102);
            let observed = Snapshot {
                board,
                profile,
                owner: 0,
                display: 0,
                bars: 0,
                iommu_group: -1,
                headers: 0,
            };
            assert_eq!(gcl_ga10x_blockers(&observed), 0x7ffc);
            let mut ledger = Ledger::new();
            assert!(!ledger.begin(&observed, None));

            // Hold the simulated lab conditions constant. Exercise both
            // relocation of a board and replacement in the same slot.
            let (s, p) = fixture();
            let plan = Plan { board, ..p };
            for other in boards.iter().filter(|b| **b != board) {
                for changed in [
                    *other,
                    Board {
                        bdf: board.bdf,
                        ..*other
                    },
                    Board {
                        bdf: other.bdf,
                        ..board
                    },
                ] {
                    let mismatch = Snapshot {
                        board: changed,
                        ..s
                    };
                    assert_eq!(blockers(&mismatch, Some(&plan)), BOARD);
                    assert!(!ledger.begin(&mismatch, Some(&plan)));
                    assert!(ledger.issue().is_none());
                }
            }
            assert!(ledger.begin(&Snapshot { board, ..s }, Some(&plan)));
        }
    }

    #[test]
    fn lab_gate_and_no_production_start() {
        assert_eq!(gcl_ga10x_start_selftest(), 0);
        let (s, p) = fixture();
        assert_eq!(gcl_ga10x_blockers(&s), 0x7f80);
        assert_eq!(blockers(&s, Some(&p)), 0);
        let mut l = Ledger::new();
        assert!(!l.begin(&s, None));
        assert!(l.issue().is_none() && l.held == 0 && l.serial == 0);
    }
    #[test]
    fn physical_evidence_is_checked_independently() {
        let (s, p) = fixture();
        let mut l = Ledger::new();
        for (bad, bit) in [
            (Snapshot { profile: 0, ..s }, SELECTION),
            (Snapshot { owner: 0, ..s }, OWNER),
            (Snapshot { display: 1, ..s }, DISPLAY),
            (Snapshot { display: 0, ..s }, DISPLAY),
            (Snapshot { bars: 1, ..s }, APERTURES),
            (
                Snapshot {
                    iommu_group: -1,
                    ..s
                },
                GROUP,
            ),
            (Snapshot { headers: 0xe, ..s }, FILES),
        ] {
            assert_eq!(blockers(&bad, Some(&p)), bit);
            assert_ne!(gcl_ga10x_blockers(&bad) & bit, 0);
            assert!(!l.begin(&bad, Some(&p)));
        }
        for board in [
            Board { bdf: 0, ..s.board },
            Board {
                revision: 0,
                ..s.board
            },
            Board {
                subdevice: 0,
                ..s.board
            },
            Board {
                subvendor: 0,
                ..s.board
            },
            Board {
                device: 0x2203,
                ..s.board
            },
            Board {
                device: 0x2684,
                ..s.board
            },
        ] {
            let b = Snapshot { board, ..s };
            assert_ne!(blockers(&b, Some(&p)) & BOARD, 0);
            assert!(!l.begin(&b, Some(&p)));
        }
        assert_eq!(l.serial, 0);
        assert!(l.issue().is_none());
    }
    #[test]
    fn header_success_cannot_replace_independent_assurances() {
        let (s, p) = fixture();
        for (plan, reason) in [
            (
                Plan {
                    recovery: false,
                    ..p
                },
                RECOVERY,
            ),
            (
                Plan {
                    isolation: false,
                    ..p
                },
                ISOLATION,
            ),
            (
                Plan {
                    trusted: false,
                    ..p
                },
                TRUST,
            ),
            (
                Plan {
                    compatible: false,
                    ..p
                },
                PROTOCOL,
            ),
            (
                Plan {
                    service_layout: false,
                    ..p
                },
                LAYOUT,
            ),
            (
                Plan {
                    transport: false,
                    ..p
                },
                TRANSPORT,
            ),
        ] {
            assert_eq!(blockers(&s, Some(&plan)), reason);
            assert!(!Ledger::new().begin(&s, Some(&plan)));
        }
    }
    #[test]
    fn second_fault_preserves_original_failure_and_dependencies() {
        let (s, p) = fixture();
        let mut l = Ledger::new();
        assert!(l.begin(&s, Some(&p)));
        for i in 1..=4 {
            assert!(exercise_step(&mut l, i, false, Outcome::Confirmed));
        }
        assert!(exercise_step(&mut l, 5, false, Outcome::Refused));
        assert!(exercise_step(&mut l, 4, true, Outcome::Confirmed));
        assert!(exercise_step(&mut l, 3, true, Outcome::Unknown));
        assert!(blocked(&mut l, &s, &p, 3, true));
        assert!(l.failure.is_some_and(|r| r.stage == Stage::Gsp));
        assert!(l.retained.is_some_and(|r| r.stage == Stage::DmaMap));
    }
    #[test]
    fn ticket_exhaustion_cannot_recycle_a_live_resource() {
        let (s, p) = fixture();
        let mut l = Ledger::new();
        l.serial = u64::MAX - 1;
        assert!(l.begin(&s, Some(&p)));
        assert!(exercise_step(&mut l, 1, false, Outcome::Confirmed));
        assert!(l.issue().is_none());
        assert!(l.state == State::Quarantined && l.held == 1);
        assert!(!l.begin(&s, Some(&p)));
    }
}
