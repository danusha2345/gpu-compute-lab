// SPDX-License-Identifier: GPL-2.0-only
//! GA102, cold R535.113.01 only. Sequence references in Linux v7.3 nvkm:
//! subdev/gsp/{ga102,tu102,fwsec,rm/r535/gsp}.c and falcon/{base,ga102}.c.
//! The caller verifies the exact signed images and coherent byte copies.
//! Device-side authentication remains mandatory for each Falcon start.

use super::*;

type Descs = [[u32; 8]; 2];
type Addresses = [u64; 8];
type Stats = [u32; 16];
const LOAD: u32 = 1;
const STOP: u32 = 2;
const RECOVER: u32 = 3;
const FRTS_ONLY: u32 = 4;
const DRAIN_AFTER_ERROR: u32 = 5;
const WPR_LO: u32 = WPR_HI - 4;
// This one BOOT register is below GSP. The port explicitly translates
// this token to absolute BAR0 + 0x1454, without general negative offsets.
const SB_STATUS: u32 = 0x1454u32.wrapping_sub(0x110000);
const HANDOFF: u32 = 0x1180f8 - 0x110000;
const MIB: u64 = 1 << 20;
const GRANULE: u64 = 1 << 17;
const WPR_INVALID: i32 = -71;
const FW_ERROR: i32 = -121;
const DESCS: Descs = [
    [256, 33536, 33792, 25088, 16, 0, 1, 3],
    [256, 18688, 18944, 19712, 16, 0, 1, 3],
];

// Only the Falcon register bank changes. Never route device-wide WPR
// or GSP RISC-V registers through this window.
struct Sec2<'a, B>(&'a mut B);
impl<B: Bus> Bus for Sec2<'_, B> {
    fn read(&mut self, r: u32) -> u32 {
        self.0.read(SEC2 + r)
    }
    fn write(&mut self, r: u32, v: u32) {
        self.0.write(SEC2 + r, v)
    }
    fn wait_us(&mut self, us: u32) {
        self.0.wait_us(us)
    }
    fn now_us(&self) -> u64 {
        self.0.now_us()
    }
    fn master(&mut self, enable: bool) -> Result<()> {
        self.0.master(enable)
    }
}

// a = load, unload, SB, WPR metadata, expanded WPR start, exclusive
// WPR end, LibOS, bootloader appVersion. The last field is zero on 535.
fn validate(m: &Meta, desc: &Descs, a: &Addresses, action: u32) -> Result<()> {
    let &[load, unload, sb, meta, start, end, libos, app] = a;
    let probe = action == FRTS_ONLY;
    if !matches!(
        action,
        LOAD | STOP | RECOVER | FRTS_ONLY | DRAIN_AFTER_ERROR
    ) || *desc != DESCS
        || start == 0
        || !start.is_multiple_of(MIB)
        || end > 1 << 40
        || !end.is_multiple_of(GRANULE)
        || end.saturating_sub(start) <= MIB
        || app > u32::MAX as u64
        || probe && (load | meta | libos | app) != 0
    {
        return Err(RANGE);
    }
    // Include all seven pages of the staging allocation. The metadata
    // occupies its last page. Controller DMA bases only encode 40 bits.
    let spans = [
        (unload, 38656, 256, 40),
        (sb, u64::from(m[10]), 256, 40),
        (load, 58880, 256, 40),
        (meta.saturating_sub(6 * 4096), 7 * 4096, 4096, 47),
        (libos, 179 * 4096, 4096, 47),
    ];
    for (i, &(base, len, align, bits)) in spans.iter().take(if probe { 2 } else { 5 }).enumerate() {
        let last = base.checked_add(len).ok_or(RANGE)?;
        if base == 0
            || !base.is_multiple_of(align)
            || len == 0
            || last > 1u64 << bits
            || spans
                .iter()
                .take(i)
                .any(|&(p, size, _, _)| p < last && base < p + size)
        {
            return Err(RANGE);
        }
    }
    // The verified BIOS plan includes the production signature selection
    // and the unpadded DMEM limit, not just the DMA transfer size.
    let revision = 1u32.checked_shl(m[14]).ok_or(RANGE)?;
    if !(1..=16).contains(&m[2])
        || m[0] != 0x8241c0 + (m[2] - 1) * 4
        || m[3] > 0xffff
        || m[3].count_ones() != m[4]
        || m[3] & revision == 0
        || (m[3] & (revision - 1)).count_ones() != m[13]
        || m[15].checked_next_multiple_of(256) != Some(m[8])
        || m[9].checked_add(384).is_none_or(|v| v > m[15])
        || m[12].checked_add(48).is_none_or(|v| v > m[15])
    {
        return Err(RANGE);
    }
    Ok(())
}

fn check_wpr(
    b: &mut impl Bus,
    a: &Addresses,
    s: &mut Stats,
    frts: bool,
    expanded: bool,
) -> Result<()> {
    s[9] = rd(b, WPR_LO)?;
    s[10] = rd(b, WPR_HI)?;
    let lo = u64::from(s[9]) << 8;
    if (u64::from(s[10]) << 8) + GRANULE != a[5]
        || !(frts && lo == a[5] - MIB || expanded && lo == a[4])
    {
        return Err(WPR_INVALID);
    }
    Ok(())
}

fn drain(b: &mut impl Bus, s: &mut Stats) -> Result<()> {
    let result = b.master(false);
    if let Err(e) = result
        && s[15] == 0
    {
        s[15] = e as u32;
    }
    result
}

fn sec2(
    bus: &mut impl Bus,
    boot0: u32,
    d: &[u32; 8],
    image: u64,
    mail: [u32; 2],
    s: &mut Stats,
) -> Result<()> {
    let b = &mut Sec2(bus);
    // In the GSP-RM configuration ga100_mc_new does not create an MC
    // subdevice. Use the SEC2 engine reset, never a global PMC mask.
    s[0] = 30;
    reset_core(b, boot0, true)?;
    s[0] = 31;
    b.master(true)?;
    s[0] = 32;
    // IMEM and DMEM both target offset 0. IMEM uses the whole image
    // base with the application source offset. DMEM rebases the DMA
    // address instead and starts at relative source offset zero.
    copy_blocks(
        b,
        [
            (image, 0, d[0], d[1], 0x614),
            (image + u64::from(d[2]), 0, 0, d[3], 0x600),
        ],
        &mut s[1],
    )?;
    s[0] = 33;
    if s[1] != (d[1] + d[3]) / 256 {
        return Err(IO);
    }
    for (r, v) in [
        (0x1210, d[4]),
        (0x119c, d[6]),
        (0x1198, d[7]),
        (0x1180, 1),
        (0x040, mail[0]),
        (0x044, mail[1]),
        (0x104, d[0]),
    ] {
        b.write(r, v);
    }
    s[13] = 1;
    start_cpu(b)?;
    s[0] = 34;
    poll(b, CTRL, HALTED, HALTED, 2_000_000)?;
    s[2] = 1;
    s[0] = 35;
    s[3] = rd(b, 0x040)?;
    s[4] = rd(b, 0x044)?;
    if s[3] != 0 {
        return Err(FW_ERROR);
    }
    Ok(())
}

fn sb(b: &mut impl Bus, boot0: u32, m: &Meta, address: u64, s: &mut Stats) -> Result<()> {
    // tu102_gsp_fini resets GSP, then FWSEC's own boot op resets its
    // Falcon again before loading the signed SB image.
    s[0] = 21;
    if s[11] != 0 {
        reset_live(b, boot0)?;
    } else {
        reset(b, boot0)?;
    }
    s[0] = 22;
    reset(b, boot0)?;
    s[0] = 23;
    b.master(true)?;
    s[0] = 24;
    let mut report = [0; 12];
    let copied = transfer(b, m, address, &mut report);
    s[5] = report[5];
    let drained = drain(b, s);
    copied?;
    s[0] = 25;
    drained?;
    if s[5] != m[10] / 256 {
        return Err(IO);
    }
    s[0] = 26;
    s[14] = 1;
    let result = start_fwsec(b, m, &mut report, true);
    s[6] = report[6];
    s[7] = report[9];
    result?;
    s[0] = 27;
    s[8] = rd(b, SB_STATUS)? & 0xffff;
    if s[8] != 0 {
        return Err(FW_ERROR);
    }
    Ok(())
}

// Linux v7.3 r535_gsp_msg_run_cpu_sequencer. The host validates the
// enclosing RPC before dispatch. These four commands have no operands.
// Keep PCI master and the existing queue addresses intact during handoff.
pub(super) fn core_command(
    b: &mut impl Bus,
    op: u32,
    boot0: u32,
    libos: u64,
    app: u32,
) -> Result<()> {
    if boot0 >> 20 & 0x1ff != 0x172 {
        return Err(-19);
    }
    if libos == 0
        || !libos.is_multiple_of(4096)
        || libos.checked_add(179 * 4096).is_none_or(|v| v > 1 << 47)
    {
        return Err(RANGE);
    }
    match op {
        5 => {
            reset_live(b, boot0)?;
            modify(b, 0x624, 0x80, 0x80)?;
            b.write(0x10c, 0);
        }
        6 => {
            // CORE_WAIT_FOR_HALT is a separate command. A short job can
            // finish before the first host read following STARTCPU.
            issue_start(b)?;
        }
        7 => poll(b, CTRL, HALTED, HALTED, 2_000_000)?,
        8 => {
            // ga102_gsp_reset, then resume the already prepared SEC2
            // firmware. No second booter load or host queue publication.
            pulse_reset(b, false)?;
            poll(b, HWCFG, 0x1000, 0, 20_000)?;
            modify(b, SELECT, 0x111, 0x111)?;
            b.write(0x40, libos as u32);
            b.write(0x44, (libos >> 32) as u32);
            issue_start(&mut Sec2(b))?;
            poll(b, HANDOFF, 1 << 26, 1 << 26, 2_000_000)?;
            if rd(b, SEC2 + 0x40)? != 0 {
                return Err(FW_ERROR);
            }
            b.write(0x80, app);
            poll(b, RISCV, 128, 128, 2_000_000)?;
        }
        _ => return Err(-22),
    }
    Ok(())
}

fn operation(
    b: &mut impl Bus,
    boot0: u32,
    m: &Meta,
    desc: &Descs,
    a: &Addresses,
    action: u32,
    s: &mut Stats,
) -> Result<()> {
    s[0] = 1;
    if boot0 >> 20 & 0x1ff != 0x172 {
        return Err(-19);
    }
    validate(m, desc, a, action)?;
    s[0] = 2;
    let mut caps = [0; 12];
    for (i, r) in [(0, LIMIT), (2, SEC2 + LIMIT)] {
        let v = rd(b, r)?;
        caps[i] = (v & 0x1ff) << 8;
        caps[i + 1] = (v & 0x3fe00) >> 1;
    }
    geometry(m, a[2], 3, &caps)?;
    s[0] = 3;
    s[11] = (rd(b, RISCV)? >> 7) & 1;
    let after_frts = matches!(action, LOAD | FRTS_ONLY);
    if after_frts && (s[11] != 0 || rd(b, CTRL)? & HALTED == 0 || rd(b, 0x040)? != 0) {
        return Err(BUSY);
    }
    check_wpr(
        b,
        a,
        s,
        !matches!(action, STOP | DRAIN_AFTER_ERROR),
        !after_frts,
    )?;
    if action == LOAD {
        // ga102_gsp_reset pulses only once, then selects the RISC-V core.
        // No PCI reset is allowed between FRTS and SEC2.
        s[0] = 10;
        pulse(b)?;
        modify(b, SELECT, 0x111, 0x111)?;
        b.write(0x040, a[6] as u32);
        b.write(0x044, (a[6] >> 32) as u32);
        sec2(
            b,
            boot0,
            &desc[0],
            a[0],
            [a[3] as u32, (a[3] >> 32) as u32],
            s,
        )?;
        s[0] = 11;
        b.write(0x080, a[7] as u32);
        poll(b, RISCV, 128, 128, 2_000_000)?;
        s[11] = 1;
        s[0] = 12;
        return check_wpr(b, a, s, false, true);
    }

    if matches!(action, STOP | DRAIN_AFTER_ERROR) {
        // STOP includes a verified RPC reply. DRAIN_AFTER_ERROR only
        // checks physical quiescence. It cannot turn a failed run into success.
        s[0] = 18;
        poll(b, 0x040, u32::MAX, 0x80000000, 2_000_000)?;
        s[12] = 1;
    }
    s[0] = 19;
    drain(b, s)?;
    // A timed-out load can still be active. Only a confirmed halt lets
    // recovery proceed. In FRTS_ONLY no load was launched and SEC2 may
    // still be in reset, with HALTED clear.
    s[0] = 20;
    if action == RECOVER && rd(b, SEC2 + CTRL)? & HALTED == 0 {
        return Err(BUSY);
    }
    sb(b, boot0, m, a[2], s)?;
    s[0] = 28;
    if rd(b, WPR_HI)? != 0 {
        check_wpr(b, a, s, true, action != FRTS_ONLY)?;
        // Non-suspend unload receives sentinel words, never a DMA address.
        sec2(b, boot0, &desc[1], a[1], [0xff, 0xff], s)?;
    }
    s[0] = 36;
    drain(b, s)?;
    s[0] = 37;
    s[9] = rd(b, WPR_LO)?;
    s[10] = rd(b, WPR_HI)?;
    s[11] = (rd(b, RISCV)? >> 7) & 1;
    if s[10] != 0 {
        return Err(WPR_INVALID);
    }
    if s[11] != 0 {
        return Err(BUSY);
    }
    Ok(())
}

/// stats: phase, SEC2 blocks/halted/mailboxes, SB blocks/halted/mailbox0/
/// status, raw WPR lo/hi, active RISC-V, unload ACK, SEC2 and SB start
/// attempts, first drain errno. A failed operation requires caller recovery
/// or confirmed function reset before the backing allocations can be freed.
pub(super) fn execute(
    b: &mut impl Bus,
    boot0: u32,
    m: &Meta,
    desc: &Descs,
    a: &Addresses,
    action: u32,
    s: &mut Stats,
) -> Result<()> {
    let result = operation(b, boot0, m, desc, a, action, s);
    if result.is_err() {
        // Preserve the primary phase and error even if the drain fails.
        let _ = drain(b, s);
    } else {
        s[0] = 100;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT: u32 = 0xb720_00a1;
    const M: Meta = [
        0x8241e0, 0x400, 9, 7, 3, 0, 54784, 0, 2048, 1024, 56832, 96, 512, 2, 2, 2048,
    ];
    const A: Addresses = [
        0x1_1000_0000,
        0x2_1000_0000,
        0x3_1000_0000,
        0x4_1000_6000,
        0x5_d000_0000,
        0x5_ffe0_0000,
        0x6_1000_0000,
        0,
    ];
    const PROBE: Addresses = [0, A[1], A[2], 0, A[4], A[5], 0, 0];

    struct Model {
        clock: u64,
        enabled: bool,
        rv: bool,
        gsp: u32,
        sec: u32,
        held: bool,
        running: Option<u32>,
        alias: u32,
        low: u32,
        high: u32,
        ack: bool,
        sb_clears: bool,
        keep_wpr: bool,
        sec_error: u32,
        fault: Option<(u32, u32)>,
        drain_error: bool,
        writes: Vec<(u32, u32)>,
    }

    fn frts() -> Model {
        Model {
            clock: 0,
            enabled: false,
            rv: false,
            gsp: 16,
            sec: HALTED,
            held: false,
            running: None,
            alias: 0,
            low: ((A[5] - MIB) >> 8) as u32,
            high: ((A[5] - GRANULE) >> 8) as u32,
            ack: false,
            sb_clears: false,
            keep_wpr: false,
            sec_error: 0,
            fault: None,
            drain_error: false,
            writes: Vec::new(),
        }
    }

    impl Bus for Model {
        fn read(&mut self, r: u32) -> u32 {
            if let Some((reg, value)) = self.fault
                && reg == r
            {
                return value;
            }
            if self.running == Some(r) {
                self.running = None;
                return self.alias;
            }
            match r {
                LIMIT => 256 | (32 << 9),
                WPR_LO => self.low,
                WPR_HI => self.high,
                RISCV => (self.rv as u32) << 7,
                CTRL => self.gsp | self.alias,
                0x40 if self.ack => 0x80000000,
                r if r == SEC2 + LIMIT => 256 | (128 << 9),
                r if r == SEC2 + CTRL => self.sec | self.alias,
                r if r == SEC2 + RESET => self.held as u32,
                r if r == SEC2 + 0x40 && self.sec == 16 => self.sec_error,
                r if r == HWCFG || r == SEC2 + HWCFG => 1 << 31,
                r if r == DMA || r == SEC2 + DMA => 2,
                _ => 0,
            }
        }
        fn write(&mut self, r: u32, value: u32) {
            if r == DMA || r == SEC2 + DMA {
                assert!(self.enabled);
            }
            if r == RESET && value == 1 {
                self.gsp = HALTED;
                self.ack = false;
                self.rv = false;
            }
            if r == SEC2 + RESET {
                self.held = value & 1 != 0;
                self.sec = HALTED;
            }
            if (r == CTRL || r == ALIAS) && value == 2 {
                assert!(!self.enabled);
                self.running = Some(CTRL);
                self.gsp = 16;
                if self.sb_clears {
                    self.high = 0;
                }
            }
            if (r == SEC2 + CTRL || r == SEC2 + ALIAS) && value == 2 {
                assert!(self.enabled);
                assert!(!self.held);
                self.running = Some(SEC2 + CTRL);
                self.sec = 16;
                if self.sec_error == 0 {
                    let mail = self
                        .writes
                        .iter()
                        .rev()
                        .find(|w| w.0 == SEC2 + 0x40)
                        .unwrap()
                        .1;
                    if mail == 0xff {
                        if !self.keep_wpr {
                            self.high = 0;
                        }
                    } else {
                        self.rv = true;
                        if !self.keep_wpr {
                            self.low = (A[4] >> 8) as u32;
                        }
                    }
                }
            }
            self.writes.push((r, value));
        }
        fn master(&mut self, enable: bool) -> Result<()> {
            assert!(!enable || !self.enabled);
            self.enabled = enable;
            if !enable && self.drain_error {
                Err(TIMEOUT)
            } else {
                Ok(())
            }
        }
        fn wait_us(&mut self, us: u32) {
            self.clock += u64::from(us);
        }
        fn now_us(&self) -> u64 {
            self.clock
        }
    }

    fn op(b: &mut Model, action: u32) -> (Result<()>, Stats) {
        let mut s = [0; 16];
        let a = if action == FRTS_ONLY { &PROBE } else { &A };
        let rc = execute(b, BOOT, &M, &DESCS, a, action, &mut s);
        assert_eq!(b.enabled, action == LOAD && rc.is_ok());
        (rc, s)
    }

    fn check_copy(b: &Model, image: u64, d: [u32; 8], mail: [u32; 2]) {
        let writes: Vec<_> = b
            .writes
            .iter()
            .filter(|w| w.0 >= SEC2)
            .map(|w| (w.0 - SEC2, w.1))
            .collect();
        let mut expected = Vec::new();
        for (addr, src, len, cmd) in [
            (image, 256, d[1], 0x614),
            (image + 256 + u64::from(d[1]), 0, d[3], 0x600),
        ] {
            expected.extend([(0x110, (addr >> 8) as u32), (0x128, 0)]);
            for i in (0..len).step_by(256) {
                expected.extend([(0x114, i), (0x11c, src + i), (DMA, cmd)]);
            }
        }
        expected.extend([
            (0x1210, 16),
            (0x119c, 1),
            (0x1198, 3),
            (0x1180, 1),
            (0x40, mail[0]),
            (0x44, mail[1]),
            (0x104, 256),
            (CTRL, 2),
        ]);
        assert!(writes.ends_with(&expected));
    }

    #[test]
    fn launch_and_stop_without_flr() {
        let mut b = frts();
        let (rc, s) = op(&mut b, LOAD);
        assert_eq!(rc, Ok(()));
        assert_eq!(&s[..4], &[100, 229, 1, 0]);
        assert_eq!(&s[11..], &[1, 0, 1, 0, 0]);
        assert!(
            b.writes
                .windows(3)
                .any(|w| w == [(SELECT, 0x111), (0x40, A[6] as u32), (0x44, 6)])
        );
        check_copy(&b, A[0], DESCS[0], [A[3] as u32, 4]);
        assert_eq!(b.writes.last(), Some(&(0x80, 0)));
        b.writes.clear();
        b.ack = true;
        let (rc, s) = op(&mut b, STOP);
        assert_eq!(rc, Ok(()));
        assert_eq!(&s[..9], &[100, 150, 1, 0, 0, 222, 1, 0, 0]);
        assert_eq!(&s[10..], &[0, 0, 1, 1, 1, 0]);
        check_copy(&b, A[1], DESCS[1], [0xff, 0xff]);
        assert_eq!(b.writes.iter().filter(|w| **w == (RESET, 1)).count(), 4);
    }

    #[test]
    fn sb_probe_never_publishes_gsp_or_metadata() {
        for clear in [true, false] {
            let mut b = frts();
            b.sb_clears = clear;
            let (rc, s) = op(&mut b, FRTS_ONLY);
            assert_eq!(rc, Ok(()));
            assert_eq!(&s[5..9], &[222, 1, 0, 0]);
            assert_eq!(s[1], if clear { 0 } else { 150 });
            assert_eq!(s[13], u32::from(!clear));
            assert!(!b.writes.iter().any(|w| matches!(w.0, 0x44 | 0x80)));
            if clear {
                assert!(!b.writes.iter().any(|w| w.0 >= SEC2));
            } else {
                check_copy(&b, A[1], DESCS[1], [0xff, 0xff]);
            }
        }
    }

    #[test]
    fn fail_closed_before_controller_writes() {
        let mut b = frts();
        for i in 0..16 {
            let mut desc = DESCS;
            desc[i / 8][i % 8] ^= 1;
            assert_eq!(
                execute(&mut b, BOOT, &M, &desc, &A, LOAD, &mut [0; 16]),
                Err(RANGE)
            );
        }
        for (i, v) in [
            (0, 1 << 40),
            (1, (1 << 40) - 256),
            (2, A[0]),
            (3, A[6] + 4096),
            (3, 6 * 4096),
            (4, A[5]),
            (5, 1),
            (6, u64::MAX),
            (7, 1 << 32),
        ] {
            let mut a = A;
            a[i] = v;
            assert_eq!(
                execute(&mut b, BOOT, &M, &DESCS, &a, LOAD, &mut [0; 16]),
                Err(RANGE)
            );
        }
        assert_eq!(
            execute(&mut b, BOOT, &M, &DESCS, &A, FRTS_ONLY, &mut [0; 16]),
            Err(RANGE)
        );
        for i in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15] {
            let mut meta = M;
            meta[i] = u32::MAX;
            assert!(execute(&mut b, BOOT, &meta, &DESCS, &A, LOAD, &mut [0; 16]).is_err());
        }
        for r in [WPR_HI, WPR_LO, RISCV, CTRL, LIMIT, SEC2 + LIMIT] {
            b.fault = Some((r, 0xbad00001));
            assert_eq!(op(&mut b, LOAD).0, Err(IO));
        }
        b.fault = None;
        b.low += 1;
        assert_eq!(op(&mut b, LOAD).0, Err(WPR_INVALID));
        assert!(b.writes.is_empty());
    }

    #[test]
    fn failures_are_attributed_and_master_is_drained() {
        for (action, reg, value, phase, err) in [
            (LOAD, SEC2 + DMA, 0, 32, TIMEOUT),
            (LOAD, SEC2 + CTRL, 0, 34, TIMEOUT),
            (LOAD, RISCV, 0, 11, TIMEOUT),
            (FRTS_ONLY, DMA, 0, 24, TIMEOUT),
            (FRTS_ONLY, SB_STATUS, 2, 27, FW_ERROR),
            (FRTS_ONLY, SEC2 + SELECT, 0x10, 30, TIMEOUT),
        ] {
            let mut b = frts();
            b.fault = Some((reg, value));
            let (rc, s) = op(&mut b, action);
            assert_eq!((rc, s[0]), (Err(err), phase));
            assert!(b.clock < 2_100_000);
            if phase == 27 || phase == 24 {
                assert_eq!(s[13], 0);
            }
        }
        let mut b = frts();
        b.sec_error = 7;
        b.drain_error = true;
        let (rc, s) = op(&mut b, LOAD);
        assert_eq!(
            (rc, s[0], s[3], s[15] as i32),
            (Err(FW_ERROR), 35, 7, TIMEOUT)
        );
        for action in [LOAD, FRTS_ONLY] {
            let mut b = frts();
            b.keep_wpr = true;
            assert_eq!(op(&mut b, action).0, Err(WPR_INVALID));
        }
    }

    #[test]
    fn sequencer_uses_live_reset_before_falcon_registers() {
        struct Live {
            writes: Vec<(u32, u32)>,
            locked: bool,
            select: u32,
            rv: bool,
            running: bool,
            resumed: bool,
            now: u64,
        }
        impl Bus for Live {
            fn read(&mut self, r: u32) -> u32 {
                if self.locked && !matches!(r, RESET | HWCFG | SELECT | RISCV) {
                    return 0xbadf5720;
                }
                match r {
                    HWCFG => 1 << 31,
                    SELECT => self.select,
                    RISCV => (self.rv as u32) << 7,
                    0x624 => 0x0210,
                    CTRL if self.running => {
                        self.running = false;
                        0
                    }
                    CTRL => HALTED | 0x40,
                    r if r == SEC2 + CTRL => HALTED | 0x40,
                    HANDOFF if self.resumed => 1 << 26,
                    _ => 0,
                }
            }
            fn write(&mut self, r: u32, v: u32) {
                assert!(!self.locked || matches!(r, RESET | SELECT));
                self.writes.push((r, v));
                match r {
                    RESET if v == 1 => {
                        self.rv = false;
                        self.locked = true;
                        self.select = 0x10;
                    }
                    SELECT => {
                        self.select = v | 1;
                        self.locked = false;
                    }
                    ALIAS => self.running = true,
                    r if r == SEC2 + ALIAS => {
                        self.rv = true;
                        self.resumed = true;
                    }
                    _ => (),
                }
            }
            fn wait_us(&mut self, delay: u32) {
                self.now += u64::from(delay);
            }
            fn now_us(&self) -> u64 {
                self.now
            }
            fn master(&mut self, _: bool) -> Result<()> {
                panic!("PCI master changed during sequence")
            }
        }
        let mut b = Live {
            writes: Vec::new(),
            locked: true,
            select: 0x111,
            rv: true,
            running: false,
            resumed: false,
            now: 0,
        };
        for op in 5..=8 {
            core_command(&mut b, op, BOOT, A[6], 0).unwrap();
        }
        assert!(b.rv && b.resumed);
        assert_eq!(
            b.writes,
            [
                (RESET, 1),
                (RESET, 0),
                (SELECT, 0),
                (RESET, 1),
                (RESET, 0),
                (SELECT, 0),
                (0x84, BOOT),
                (0x624, 0x290),
                (0x10c, 0),
                (ALIAS, 2),
                (RESET, 1),
                (RESET, 0),
                (SELECT, 0x111),
                (0x40, A[6] as u32),
                (0x44, 6),
                (SEC2 + ALIAS, 2),
                (0x80, 0)
            ]
        );
    }

    #[test]
    fn sequencer_errors_never_publish_unconfirmed_resume() {
        let mut b = frts();
        for op in [0, 4, 9, u32::MAX] {
            assert_eq!(core_command(&mut b, op, BOOT, A[6], 0), Err(-22));
        }
        for lib in [0, A[6] + 1, (1 << 47) - 4096, u64::MAX] {
            assert_eq!(core_command(&mut b, 8, BOOT, lib, 0), Err(RANGE));
        }
        assert_eq!(core_command(&mut b, 5, 0, A[6], 0), Err(-19));
        assert!(b.writes.is_empty());
        for (reg, op, val, rc) in [
            (0x624, 5, 0xbadf5720, IO),
            (CTRL, 6, 0xbadf5720, IO),
            (CTRL, 7, 0, TIMEOUT),
            (HANDOFF, 8, 0, TIMEOUT),
            (HANDOFF, 8, u32::MAX, IO),
        ] {
            let mut b = frts();
            b.enabled = true;
            b.fault = Some((reg, val));
            // A resume starts the preloaded SEC2, preserving its mailboxes.
            b.writes.push((SEC2 + 0x40, 0));
            assert_eq!(core_command(&mut b, op, BOOT, A[6], 0), Err(rc));
            assert!(b.enabled && b.clock <= 2_100_000);
            assert!(!b.writes.iter().any(|w| matches!(w.0, 0x80 | 0x624 | 0x10c)));
        }
        let mut b = frts();
        b.enabled = true;
        b.sec_error = 41;
        b.writes.push((SEC2 + 0x40, 0));
        b.fault = Some((HANDOFF, 1 << 26));
        assert_eq!(core_command(&mut b, 8, BOOT, A[6], 0), Err(FW_ERROR));
        assert!(!b.writes.contains(&(0x80, 0)));
    }

    #[test]
    fn sec2_reset_state_and_fresh_halt() {
        let mut b = frts();
        b.sec = 0;
        b.held = true;
        b.alias = 0x40;
        assert_eq!(op(&mut b, FRTS_ONLY).0, Ok(()));
        assert!(b.writes.contains(&(ALIAS, 2)));
        assert!(b.writes.contains(&(SEC2 + ALIAS, 2)));
        for (reg, phase) in [(CTRL, 26), (SEC2 + CTRL, 33)] {
            let mut b = frts();
            b.fault = Some((reg, HALTED));
            let (rc, s) = op(&mut b, FRTS_ONLY);
            assert_eq!((rc, s[0]), (Err(-114), phase));
        }
    }

    #[test]
    fn drain_after_rpc_error_requires_device_acknowledgement() {
        for ack in [false, true] {
            let mut b = frts();
            assert_eq!(op(&mut b, LOAD).0, Ok(()));
            b.writes.clear();
            b.ack = ack;
            let (rc, s) = op(&mut b, DRAIN_AFTER_ERROR);
            assert_eq!(rc, if ack { Ok(()) } else { Err(TIMEOUT) });
            assert_eq!(s[12], u32::from(ack));
            assert_eq!(b.writes.is_empty(), !ack);
        }
    }

    #[test]
    fn missing_ack_and_partial_launch_have_distinct_recovery() {
        let mut b = frts();
        assert_eq!(op(&mut b, LOAD).0, Ok(()));
        b.writes.clear();
        let (rc, s) = op(&mut b, STOP);
        assert_eq!((rc, s[0], s[12]), (Err(TIMEOUT), 18, 0));
        assert!(b.writes.is_empty());
        let (rc, s) = op(&mut b, RECOVER);
        assert_eq!((rc, s[12], s[13], s[14]), (Ok(()), 0, 1, 1));
        for status in [0, 2] {
            let mut b = frts();
            b.sec = status;
            assert_eq!(op(&mut b, RECOVER).0, Err(BUSY));
            assert!(b.writes.is_empty());
        }
    }
}
