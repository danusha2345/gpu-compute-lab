// SPDX-License-Identifier: GPL-2.0-only
//! GA102 only. FWSEC runs on the Falcon in GSP, not the SEC2 booter.
//! The standalone FRTS probe uses only the verified ROM image. The
//! separate booter path also requires pinned R535 controller firmware.
//! Offsets are relative to the GSP Falcon. No user command stream is accepted.

#[path = "ga102_booter.rs"]
mod booter;

type Result<T> = core::result::Result<T, i32>;
type Meta = [u32; 16];
type Report = [u32; 12];
const IO: i32 = -5;
const RANGE: i32 = -34;
const TIMEOUT: i32 = -110;
const BUSY: i32 = -16;
const SEC2: u32 = 0x840000 - 0x110000;
const LIMIT: u32 = 0x108;
const DMA: u32 = 0x118;
const CTRL: u32 = 0x100;
// GA102 dev_falcon_v4.h: CPUCTL.STARTCPU (bit 1) is a write-only
// command. HALTED is readable and only proves completion after START.
const HALTED: u32 = 1 << 4;
const ALIAS: u32 = 0x130;
const RESET: u32 = 0x3c0;
const SELECT: u32 = 0x1668;
const HWCFG: u32 = 0xf4;
const RISCV: u32 = 0x1388;
const WPR_HI: u32 = 0x1fa828 - 0x110000;

trait Bus {
    fn read(&mut self, offset: u32) -> u32;
    fn write(&mut self, offset: u32, value: u32);
    fn wait_us(&mut self, delay: u32);
    fn now_us(&self) -> u64;
    fn master(&mut self, enable: bool) -> Result<()>;
}

fn rd(b: &mut impl Bus, r: u32) -> Result<u32> {
    let v = b.read(r);
    if v == u32::MAX || v >> 20 == 0xbad {
        Err(IO)
    } else {
        Ok(v)
    }
}
fn modify(b: &mut impl Bus, r: u32, mask: u32, value: u32) -> Result<()> {
    let v = rd(b, r)?;
    b.write(r, (v & !mask) | (value & mask));
    Ok(())
}
fn poll(b: &mut impl Bus, r: u32, mask: u32, want: u32, us: u64) -> Result<()> {
    let start = b.now_us();
    loop {
        if rd(b, r)? & mask == want {
            return Ok(());
        }
        if b.now_us().wrapping_sub(start) >= us {
            return Err(TIMEOUT);
        }
        b.wait_us(if us > 1000 { 20 } else { 1 });
    }
}
fn select(b: &mut impl Bus) -> Result<()> {
    if rd(b, SELECT)? & 0x10 != 0 {
        b.write(SELECT, 0);
        poll(b, SELECT, 1, 1, 10_000)?;
    }
    Ok(())
}
fn scrub(b: &mut impl Bus) -> Result<()> {
    modify(b, 0x40, 0, 0)?;
    poll(b, HWCFG, 0x1000, 0, 20_000)
}
fn pulse(b: &mut impl Bus) -> Result<()> {
    pulse_engine(b, false)
}
fn pulse_engine(b: &mut impl Bus, allow_held_reset: bool) -> Result<()> {
    pulse_reset(b, allow_held_reset)?;
    scrub(b)
}

fn pulse_reset(b: &mut impl Bus, allow_held_reset: bool) -> Result<()> {
    rd(b, HWCFG)?;
    // The idle hint may remain clear on a stopped engine. As in GA102
    // reset_prep it is advisory. Bus errors and scrub timeout are fatal.
    match poll(b, HWCFG, 1 << 31, 1 << 31, 150) {
        Ok(()) | Err(TIMEOUT) => (),
        Err(e) => return Err(e),
    }
    let old = rd(b, RESET)?;
    if old & 1 != 0 && !allow_held_reset {
        return Err(BUSY);
    }
    b.write(RESET, old | 1);
    b.wait_us(10);
    b.write(RESET, old & !1);
    if rd(b, RESET)? & 1 != 0 {
        return Err(IO);
    }
    Ok(())
}
fn reset_core(b: &mut impl Bus, boot0: u32, sec2: bool) -> Result<()> {
    select(b)?;
    modify(b, 0x48, 3, 0)?;
    b.write(0x14, u32::MAX);
    // The first SEC2 reset may already be asserted by the previous
    // owner. Pulse it as in gp102_flcn_reset_eng. The second pulse
    // requires confirmed release of the first.
    pulse_engine(b, sec2)?;
    pulse(b)?;
    select(b)?;
    scrub(b)?;
    b.write(0x84, boot0);
    Ok(())
}
fn reset(b: &mut impl Bus, boot0: u32) -> Result<()> {
    reset_core(b, boot0, false)?;
    if rd(b, RISCV)? & 128 != 0 {
        return Err(BUSY);
    }
    // Both controllers can already report HALTED while held in reset.
    rd(b, CTRL)?;
    Ok(())
}

// NVIDIA kflcnSecureReset_TU102 and kflcnSwitchToFalcon_GA10X. A live
// RISC-V can prevent reads of Falcon CPUCTL, interfaces and mailboxes.
// Reset via the engine registers, poll HWCFG2, and only then switch back
// to Falcon. A bad register read must never become a write mask.
fn reset_live(b: &mut impl Bus, boot0: u32) -> Result<()> {
    for _ in 0..2 {
        pulse_reset(b, false)?;
        poll(b, HWCFG, 0x1000, 0, 20_000)?;
        select(b)?;
        poll(b, SELECT, 0x10, 0, 10_000)?;
        poll(b, RISCV, 128, 0, 10_000)?;
    }
    poll(b, HWCFG, 0x1000, 0, 20_000)?;
    b.write(0x84, boot0);
    Ok(())
}

fn geometry(m: &Meta, dma: u64, step: u32, s: &Report) -> Result<()> {
    let (a, n, c, k) = (m[5], m[6], m[7], m[8]);
    if !(1..=3).contains(&step)
        || m[1] != 0x400
        || !(1..=16).contains(&m[2])
        || n == 0
        || k == 0
        || (a | n | c | k) & 255 != 0
        || a.checked_add(n).is_none_or(|v| v > s[0])
        || c.checked_add(k).is_none_or(|v| v > s[1])
        || s[2] < 33536
        || s[3] < 25088
        || m[9].checked_add(384).is_none_or(|v| v > k)
        || n.checked_add(k) != Some(m[10])
        || m[13] >= m[4]
        || (step == 3
            && (dma == 0
                || dma & 255 != 0
                || dma
                    .checked_add(u64::from(m[10]))
                    .is_none_or(|e| e > 1 << 40)))
    {
        return Err(RANGE);
    }
    Ok(())
}

fn copy_blocks(
    b: &mut impl Bus,
    regions: [(u64, u32, u32, u32, u32); 2],
    blocks: &mut u32,
) -> Result<()> {
    modify(b, 0x624, 0x80, 0x80)?;
    b.write(0x10c, 0);
    modify(b, 0x600, 0x10007, 5)?;
    let start = b.now_us();
    for (addr, base, src, len, cmd) in regions {
        b.write(0x110, (addr >> 8) as u32);
        b.write(0x128, 0);
        let mut i = 0;
        while i < len {
            if b.now_us().wrapping_sub(start) >= 2_000_000 {
                return Err(TIMEOUT);
            }
            b.write(0x114, base + i);
            b.write(0x11c, src + i);
            b.write(DMA, cmd);
            poll(b, DMA, 2, 2, 2_000_000)?;
            *blocks += 1;
            i += 256;
        }
    }
    Ok(())
}

fn transfer(b: &mut impl Bus, m: &Meta, dma: u64, s: &mut Report) -> Result<()> {
    // Both FWSEC sources start at relative offset zero.
    copy_blocks(
        b,
        [
            (dma, m[5], 0, m[6], 0x614),
            (dma + u64::from(m[6]), m[7], 0, m[8], 0x600),
        ],
        &mut s[5],
    )
}

fn run(b: &mut impl Bus, boot0: u32, m: &Meta, dma: u64, step: u32, s: &mut Report) -> Result<()> {
    if boot0 >> 20 & 0x1ff != 0x172 {
        return Err(-19);
    }
    s[8] = 1;
    let g = rd(b, LIMIT)?;
    let c = rd(b, SEC2 + LIMIT)?;
    s[0] = (g & 0x1ff) << 8;
    s[1] = (g & 0x3fe00) >> 1;
    s[2] = (c & 0x1ff) << 8;
    s[3] = (c & 0x3fe00) >> 1;
    geometry(m, dma, step, s)?;
    if rd(b, RISCV)? & 128 != 0 || rd(b, WPR_HI)? != 0 {
        return Err(BUSY);
    }
    if step == 1 {
        return Ok(());
    }
    s[8] = 2;
    reset(b, boot0)?;
    s[4] = 1;
    if step == 2 {
        return Ok(());
    }
    s[8] = 3;
    b.master(true)?;
    let result = transfer(b, m, dma, s);
    // Always drain PCI reads. The start command is unreachable if a
    // transfer, the master readback or the completion check failed.
    let drained = b.master(false);
    result?;
    drained?;
    if s[5] != m[10] / 256 {
        return Err(IO);
    }
    rd(b, CTRL)?;
    s[8] = 4;
    start_fwsec(b, m, s, false)?;
    s[8] = 5;
    Ok(())
}

fn issue_start(b: &mut impl Bus) -> Result<u32> {
    // NVIDIA kflcnStartCpu_TU102: select the write port after setting
    // boot parameters. Neither port's STARTCPU bit reports run state.
    let before = rd(b, CTRL)?;
    let start = if before & 0x40 != 0 { ALIAS } else { CTRL };
    b.write(start, 2);
    Ok(before)
}

fn start_cpu(b: &mut impl Bus) -> Result<()> {
    let before = issue_start(b)?;
    // HALTED may still reflect reset. Sample immediately, before sleeping,
    // until the new invocation leaves halt. Reject a stuck high status.
    if before & HALTED != 0 {
        let t = b.now_us();
        loop {
            if rd(b, CTRL)? & HALTED == 0 {
                break;
            }
            if b.now_us().wrapping_sub(t) >= 500 {
                return Err(-114);
            }
            b.wait_us(1);
        }
    }
    Ok(())
}

fn start_fwsec(b: &mut impl Bus, m: &Meta, s: &mut Report, sb: bool) -> Result<()> {
    for (off, v) in [
        (0x1210, m[9]),
        (0x119c, m[1]),
        (0x1198, m[2]),
        (0x1180, 1),
        (0x40, 0),
        (0x104, 0),
    ] {
        b.write(off, v);
    }
    if sb {
        start_cpu(b)?;
    } else {
        // Keep the original isolated FRTS probe's launch sequence.
        b.write(CTRL, 2);
    }
    poll(b, CTRL, HALTED, HALTED, 2_000_000)?;
    s[6] = 1;
    s[9] = rd(b, 0x40)?;
    if s[9] != 0 {
        return Err(IO);
    }
    if rd(b, RISCV)? & 128 != 0 {
        return Err(BUSY);
    }
    Ok(())
}

#[cfg(gcl_hardware)]
mod hw {
    use super::*;
    use core::ffi::c_void;
    struct Port(*mut c_void);
    unsafe extern "C" {
        fn gcl_engine_read(ctx: *mut c_void, offset: u32) -> u32;
        fn gcl_engine_write(ctx: *mut c_void, offset: u32, value: u32);
        fn gcl_engine_master(ctx: *mut c_void, enable: bool) -> i32;
        fn gcl_engine_wait(us: u32);
        fn gcl_engine_time() -> u64;
    }
    impl Bus for Port {
        fn read(&mut self, offset: u32) -> u32 {
            unsafe { gcl_engine_read(self.0, offset) }
        }
        fn write(&mut self, offset: u32, value: u32) {
            unsafe { gcl_engine_write(self.0, offset, value) }
        }
        fn master(&mut self, enable: bool) -> Result<()> {
            match unsafe { gcl_engine_master(self.0, enable) } {
                0 => Ok(()),
                e => Err(e),
            }
        }
        fn wait_us(&mut self, us: u32) {
            unsafe { gcl_engine_wait(us) }
        }
        fn now_us(&self) -> u64 {
            unsafe { gcl_engine_time() }
        }
    }

    /// # Safety
    /// Caller owns this device's live port, validates the whole sequencer
    /// program and transition order first, and supplies the same boot ID,
    /// pinned LibOS and version as for load. No address comes from the RPC.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_ga102_seq_core(
        ctx: *mut c_void,
        op: u32,
        boot0: u32,
        libos: u64,
        app: u32,
    ) -> i32 {
        if ctx.is_null() {
            return -22;
        }
        booter::core_command(&mut Port(ctx), op, boot0, libos, app)
            .err()
            .unwrap_or(0)
    }
    /// # Safety
    /// Kernel holds exclusive ownership, mappings and the per-device mutex
    /// until this returns. The coherent source is identical to verified FRTS.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_ga102_falcon(
        ctx: *mut c_void,
        boot0: u32,
        m: &Meta,
        dma: u64,
        step: u32,
        s: &mut Report,
    ) -> i32 {
        if ctx.is_null() || *s != [0; 12] {
            return -22;
        }
        run(&mut Port(ctx), boot0, m, dma, step, s)
            .err()
            .unwrap_or(0)
    }

    /// # Safety
    /// Caller holds exclusive BAR and DMA ownership under the stage lock.
    /// All input arrays are immutable, verified, aligned and disjoint from
    /// stats. Keep every DMA allocation pinned through confirmed shutdown.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gcl_ga102_booter(
        ctx: *mut c_void,
        boot0: u32,
        m: &Meta,
        desc: &[[u32; 8]; 2],
        dma: &[u64; 8],
        action: u32,
        stats: &mut [u32; 16],
    ) -> i32 {
        if ctx.is_null() || *stats != [0; 16] {
            return -22;
        }
        booter::execute(&mut Port(ctx), boot0, m, desc, dma, action, stats)
            .err()
            .unwrap_or(0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Sim {
        wait: u64,
        fault: u32,
        master: bool,
        starts: Vec<(u32, u32)>,
        transfers: u32,
    }
    const META: Meta = [
        0x8241e0, 0x400, 9, 7, 3, 0, 54784, 0, 2048, 1024, 56832, 0, 0, 2, 2, 2048,
    ];
    const BOOT: u32 = 0xb72000a1;
    const BASE: u64 = 0x1ff0_0000;
    impl Bus for Sim {
        fn read(&mut self, r: u32) -> u32 {
            if self.fault == r {
                return match r {
                    DMA => 0,
                    HWCFG => 0x80001000,
                    RISCV => 128,
                    WPR_HI => 1,
                    CTRL => 0,
                    SELECT => 16,
                    0x40 => 3,
                    _ => u32::MAX,
                };
            }
            match r {
                LIMIT => 256 | (64 << 9),
                v if v == SEC2 + LIMIT => 192 | (128 << 9),
                HWCFG => 1 << 31,
                DMA => 2,
                CTRL if self.starts.contains(&(CTRL, 2)) => 16,
                _ => 0,
            }
        }
        fn write(&mut self, r: u32, v: u32) {
            if r == DMA {
                assert!(self.master);
                self.transfers += 1;
            }
            if r == CTRL {
                assert!(!self.master);
                assert_eq!(self.transfers, 222);
            }
            self.starts.push((r, v));
        }
        fn master(&mut self, on: bool) -> Result<()> {
            assert_ne!(self.master, on);
            self.master = on;
            if self.fault == 99 && !on {
                return Err(IO);
            }
            Ok(())
        }
        fn wait_us(&mut self, us: u32) {
            self.wait += u64::from(us);
        }
        fn now_us(&self) -> u64 {
            self.wait
        }
    }
    #[test]
    fn preflight_and_reset_do_not_load_or_launch() {
        for step in [1, 2] {
            let mut b = Sim::default();
            let mut s = [0; 12];
            run(&mut b, BOOT, &META, 0, step, &mut s).unwrap();
            assert_eq!(b.starts.is_empty(), step == 1);
            assert_eq!(s[4], step - 1);
            assert_eq!(
                b.starts
                    .iter()
                    .filter(|&&(r, v)| r == RESET && v == 1)
                    .count(),
                (step as usize - 1) * 2
            );
            assert_eq!(b.transfers, 0);
            assert!(!b.starts.contains(&(CTRL, 2)));
        }
    }
    #[test]
    fn rebase_data_and_halt_before_readback() {
        let mut b = Sim::default();
        let mut s = [0; 12];
        run(&mut b, BOOT, &META, BASE, 3, &mut s).unwrap();
        assert_eq!(&s[4..7], &[1, 222, 1]);
        assert_eq!(
            b.starts
                .iter()
                .filter(|&&(r, v)| r == DMA && v == 0x614)
                .count(),
            214
        );
        assert!(b.starts.windows(5).any(|x| x
            == [
                (0x110, (BASE >> 8) as u32 + 214),
                (0x128, 0),
                (0x114, 0),
                (0x11c, 0),
                (DMA, 0x600)
            ]));
        assert_eq!(b.starts.last(), Some(&(CTRL, 2)));
        assert!(!b.master);
    }
    #[test]
    fn reject_before_mmio_writes() {
        let mut b = Sim::default();
        for a in [0, 1, 1 << 40, (1 << 40) - 256, u64::MAX - 255] {
            assert!(run(&mut b, BOOT, &META, a, 3, &mut [0; 12]).is_err());
        }
        for i in [1, 2, 5, 6, 7, 8, 9, 10, 13] {
            let mut m = META;
            m[i] = u32::MAX;
            assert!(run(&mut b, BOOT, &m, BASE, 3, &mut [0; 12]).is_err());
        }
        for fault in [WPR_HI, RISCV, LIMIT, SEC2 + LIMIT] {
            b.fault = fault;
            assert!(run(&mut b, BOOT, &META, BASE, 3, &mut [0; 12]).is_err());
        }
        assert!(b.starts.is_empty());
    }
    #[test]
    fn faults_bound_waits_and_drain_dma() {
        for fault in [SELECT, HWCFG, RESET, DMA, 99, CTRL, 0x40] {
            let mut b = Sim {
                fault,
                ..Default::default()
            };
            assert!(
                run(&mut b, BOOT, &META, BASE, 3, &mut [0; 12]).is_err(),
                "{fault}"
            );
            assert!(b.wait < 2_100_000);
            assert!(!b.master);
            assert_eq!(b.starts.contains(&(CTRL, 2)), matches!(fault, CTRL | 0x40));
        }
    }
}
