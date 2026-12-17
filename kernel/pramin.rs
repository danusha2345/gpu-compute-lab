// SPDX-License-Identifier: GPL-2.0-only
//! Reversible CPU test on two pinned GA102 VRAM pages.
use super::{BAD, Bus, IO, PAGE, Port, Result, status};
use crate::ce_vram::Finish;
const READ: u32 = 0;
const WRITE: u32 = 1;
const FLUSH: u32 = 2;
const CLOSE: u32 = 3;
type Block = [u8; PAGE];
// stable, patterns, verified bytes, restored bytes, selector restored,
// completed PFLUSH operations, write attempted, first error
// RAMIN bytes, USERD bytes, bound PDB and verified zero PUT
pub(super) type Report = [u32; 12];

#[derive(Clone, Copy)]
pub(super) enum Target {
    Read,
    Patterns,
    Context { root: u64, methods: u32 },
}
const _: () = assert!(PAGE == 4096);

fn pattern(data: &mut Block, slot: u32, pass: u32, nonce: u32) {
    for (i, dst) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let ix = slot * 1024 + i as u32;
        let x = ix.wrapping_mul(0x9e37_79b9).rotate_left(11) ^ nonce ^ 0x1357_9bdf;
        *dst = (if pass == 1 { x } else { !x }).to_le_bytes();
    }
}

fn transfer(p: &mut impl Port, op: u32, index: usize, block: &mut Block) -> Result<()> {
    status(p.pramin_io(op, index as u32, Some(block)))
}

fn flush(p: &mut impl Port, t: &mut Report) -> Result<()> {
    status(p.pramin_io(FLUSH, 0, None))?;
    t[5] += 1;
    Ok(())
}

#[inline(never)]
fn exercise<'a, P: Port>(
    bus: &mut Bus<'a, P>,
    action: impl FnOnce(&mut Bus<'a, P>) -> Finish,
    mut original: [&mut Block; 2],
    expected: &mut Block,
    actual: &mut Block,
    target: Target,
    nonce: u32,
    t: &mut Report,
) -> Result<()> {
    let p = &mut bus.port;
    // Capture both before comparing either. Reject floating-bus signatures.
    for (i, page) in original.iter_mut().enumerate() {
        transfer(p, READ, i, page)?;
        if page.as_chunks::<4>().0.iter().all(|w| {
            let v = u32::from_le_bytes(*w);
            v == u32::MAX || v >> 16 == 0xbadf
        }) {
            return Err(IO);
        }
    }
    for (i, page) in original.iter().enumerate() {
        transfer(p, READ, i, actual)?;
        if **page != *actual {
            return Err(BAD);
        }
    }
    t[0] = 1;
    if matches!(target, Target::Read) {
        return Ok(());
    }

    let mut dirty = 0usize;
    let tested: Result<()> = (|| {
        for pass in 1..=2 {
            // Different words in each page expose aliases. Issue both
            // writes before verifying the first page.
            for i in 0..2 {
                pattern(expected, i as u32, pass, nonce);
                dirty = dirty.max(i + 1);
                t[6] = 1;
                transfer(p, WRITE, i, expected)?;
            }
            flush(p, t)?;
            for i in 0..2 {
                pattern(expected, i as u32, pass, nonce);
                transfer(p, READ, i, actual)?;
                if actual != expected {
                    return Err(BAD);
                }
                t[2] += PAGE as u32;
            }
            t[1] = pass;
        }
        if let Target::Context { root, .. } = target {
            // Exercise the exact empty-directory image after verifying the
            // two pages do not alias. Nothing is submitted to the FIFO.
            crate::ce_context::instance(root, expected)?;
            transfer(p, WRITE, 0, expected)?;
            expected.fill(0);
            transfer(p, WRITE, 1, expected)?;
            flush(p, t)?;
            transfer(p, READ, 0, actual)?;
            crate::ce_context::verify(root, actual)?;
            t[8] = PAGE as u32;
            t[10] = 1;
            transfer(p, READ, 1, actual)?;
            if actual.iter().any(|&v| v != 0) {
                return Err(BAD);
            }
            t[9] = PAGE as u32;
            t[11] = 1;
        }
        Ok(())
    })();

    // Invoke the RM transaction only after both context pages have been
    // independently verified. An uncertain FREE forbids any VRAM write.
    let tested = if tested.is_ok() && matches!(target, Target::Context { .. }) {
        match action(bus) {
            Finish::Reclaim(result) => result,
            Finish::Retire(code) => return Err(code),
        }
    } else {
        tested
    };
    let p = &mut bus.port;
    // Include a possibly partially written page. Try both restorations.
    // The adapter vetoes further writes if the selector or device was lost.
    let mut cleanup = Ok(());
    for (i, saved) in original.iter().enumerate().take(dirty) {
        expected.copy_from_slice(&saved[..]);
        cleanup = cleanup.and(transfer(p, WRITE, i, expected));
    }
    cleanup = cleanup.and(flush(p, t));
    if cleanup.is_ok() {
        for (i, saved) in original.iter().enumerate().take(dirty) {
            let check = transfer(p, READ, i, actual)
                .and_then(|_| if *actual == **saved { Ok(()) } else { Err(BAD) });
            if check.is_ok() {
                t[3] += PAGE as u32;
            }
            cleanup = cleanup.and(check);
        }
    }
    tested.and(cleanup)
}

// Dedicated scratch is disjoint from the RPC receive frame and from
// all DMA objects. It survives the ALLOC and FREE exchanges.
#[inline(never)]
pub(super) fn probe<'a, P: Port>(
    bus: &mut Bus<'a, P>,
    action: impl FnOnce(&mut Bus<'a, P>) -> Finish,
    pages: [u64; 2],
    target: Target,
    nonce: u64,
    scratch: &mut [u8],
    t: &mut Report,
) -> Result<()> {
    *t = [0; 12];
    let (blocks, _) = scratch.as_chunks_mut::<PAGE>();
    let [a, b, expected, actual, ..] = blocks else {
        return Err(BAD);
    };
    if pages[0] == pages[1]
        || nonce == 0
        || pages
            .iter()
            .any(|&v| !(1 << 20..1 << 37).contains(&v) || !v.is_multiple_of(PAGE as u64))
    {
        return Err(BAD);
    }
    let methods = match target {
        Target::Context { root, methods } => {
            if !(1..=65536).contains(&methods) {
                return Err(BAD);
            }
            // Reject invalid roots before opening the aperture.
            crate::ce_context::instance(root, expected)?;
            crate::ce_context::verify(root, expected)?;
            methods
        }
        _ => 0,
    };
    status(
        bus.port
            .pramin_open(pages, !matches!(target, Target::Read), methods),
    )?;
    let result = exercise(
        bus,
        action,
        [a, b],
        expected,
        actual,
        target,
        (nonce ^ (nonce >> 32)) as u32,
        t,
    );
    let close = status(bus.port.pramin_io(CLOSE, 0, None));
    if close.is_ok() {
        t[4] = 1;
    }
    for page in blocks.iter_mut().take(4) {
        page.fill(0);
    }
    result.and(close)
}
