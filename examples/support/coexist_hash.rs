//! Child process. Keep compact mask submissions in flight, validating
//! every completed range through an independent CPU double SHA-256.
use super::{MODES, Result, mining};
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    vulkan::{Pipeline, Queue, Ticket},
};
use std::{
    collections::VecDeque,
    io::{self, BufRead, Write},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const REGION: u64 = 1 << 30;

fn nonce(mode: usize, chunk: usize, index: u64) -> Result<u32> {
    let start = index
        .checked_mul(chunk as u64)
        .ok_or("nonce offset overflow")?;
    // Keep the last range for untimed warm-up.
    if mode >= 4 || start > REGION - 2 * chunk as u64 {
        return Err("coexist nonce space exhausted".into());
    }
    Ok((REGION * mode as u64 + start) as u32)
}

fn submit(q: &mut Pipeline, base: u32, chunk: usize) -> Result<Ticket> {
    let input = mining::bases(base, 32, chunk);
    q.submit(&[input], 1)?
        .ok_or_else(|| "SHA pipeline unexpectedly full".into())
}

fn verify(q: &mut Pipeline, ticket: Ticket, base: u32, chunk: usize) -> Result<u64> {
    let hashes = mining::prefixes(&mining::template(), base, chunk)?;
    let expected = mining::masks(&hashes, 32);
    let mut output = vec![0; chunk / 32];
    q.wait(ticket, std::slice::from_mut(&mut output))?;
    if output != expected {
        return Err(format!("SHA mask mismatch at {base:#x}"));
    }
    Ok(output.iter().map(|v| u64::from(v.count_ones())).sum())
}

fn emit(line: &str) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{line}")
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

pub(super) fn worker(device: &str, chunk: usize, depth: usize) -> Result<()> {
    let mode = MODES
        .iter()
        .position(|&m| m == (chunk, depth))
        .ok_or("wrong SHA mode")?;
    let mut queue = if device == "--software" {
        // SAFETY: same verified pow kernel as mining::queue. ID 0, push n,
        // exactly one guarded source and destination word per invocation.
        unsafe { Queue::software_with_spirv(chunk / 32, include_bytes!("../shaders/pow.spv"))? }
    } else {
        let a = Adapter::select(device, Some(Backend::Vulkan))?;
        mining::queue(&a, chunk / 32)?
    };
    queue.set_group(128)?;
    queue.set_table(&mining::job(&mining::template(), 32, false))?;
    let mut q = queue.into_pipeline(depth, 1)?;
    let warm = ((mode as u64 + 1) * REGION - chunk as u64) as u32;
    let ticket = submit(&mut q, warm, chunk)?;
    verify(&mut q, ticket, warm, chunk)?;
    let before = q.submissions();
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .spawn(move || {
            for msg in io::stdin().lock().lines().take(3) {
                let Ok(line) = msg else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    emit("READY")?;
    if rx.recv_timeout(Duration::from_secs(12)).as_deref() != Ok("GO") {
        return Err("no GO".into());
    }
    let start = Instant::now();
    let mut progress = start;
    let mut marker = None;
    let mut issued = 0u64;
    let mut checked = 0u64;
    let mut hits = 0u64;
    let mut stopping = false;
    let mut pending = VecDeque::new();
    loop {
        if start.elapsed() > Duration::from_secs(15) {
            return Err("SHA worker deadline".into());
        }
        if !stopping {
            match rx.try_recv() {
                Ok(cmd) if cmd == "BEGIN" && marker.is_none() => marker = Some(issued),
                Ok(cmd) if cmd == "STOP" && marker.is_some() => stopping = true,
                Err(mpsc::TryRecvError::Empty) => {}
                _ => return Err("foreground exited or invalid control command".into()),
            }
        }
        while !stopping && pending.len() < depth {
            let base = nonce(mode, chunk, issued)?;
            let ticket = submit(&mut q, base, chunk)?;
            pending.push_back((base, ticket));
            issued += 1;
            if issued == 1 {
                emit("LIVE")?;
            }
        }
        let Some((base, ticket)) = pending.pop_front() else {
            break;
        };
        if nonce(mode, chunk, checked)? != base {
            return Err("noncontiguous SHA result".into());
        }
        hits += verify(&mut q, ticket, base, chunk)?;
        checked += 1;
        if let Some(first) = marker
            && checked > first
            && progress.elapsed() >= Duration::from_millis(10)
        {
            emit(&format!("P {}", checked - first))?;
            progress = Instant::now();
        }
    }
    if q.outstanding() != 0 || checked != issued || q.submissions() - before != checked {
        return Err("unconfirmed SHA submission".into());
    }
    emit(&format!("END {checked} {hits}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_are_unique_and_do_not_reuse_warmup() {
        for (mode, (chunk, _)) in MODES.iter().copied().enumerate() {
            let warm = REGION * (mode as u64 + 1) - chunk as u64;
            let limit = REGION / (chunk as u64) - 1;
            assert_eq!(
                u64::from(nonce(mode, chunk, 0).unwrap()),
                mode as u64 * REGION
            );
            assert_eq!(
                u64::from(nonce(mode, chunk, limit - 1).unwrap()) + chunk as u64,
                warm
            );
            assert!(nonce(mode, chunk, limit).is_err());
            assert!(nonce(mode, chunk, u64::MAX).is_err());
        }
    }
}
