//! A worker owns its Vulkan queue and its application-supplied work. It
//! never asks another device or a central scheduler for the next range.
use super::{Assignment, Event, PACK, PAUSE_AFTER, Result, TIMEOUT, mining};
use gpu_compute_lab::{
    driver::Adapter,
    vulkan::{Pipeline, Queue},
};
use std::{
    collections::VecDeque,
    ops::Range,
    sync::mpsc::{Receiver, Sender},
    time::Instant,
};

const DEPTH: usize = 2;

fn open(adapter: Option<&Adapter>, work: &Assignment) -> Result<Pipeline> {
    let words = mining::COUNT / PACK;
    let mut q = match adapter {
        Some(a) => mining::queue(a, words)?,
        // SAFETY: validated in-tree pow.spv guards i<n and reads only
        // src[i] and the table. One bounded output per invocation.
        None => unsafe { Queue::software_with_spirv(words, include_bytes!("../shaders/pow.spv"))? },
    };
    q.set_group(128)?;
    q.set_table(&mining::job(&work.header(), PACK, false))?;
    q.into_pipeline(DEPTH, 1)
}

fn stream(
    pipe: &mut Pipeline,
    work: &Assignment,
    windows: Range<usize>,
    output: &Sender<(usize, Event)>,
) -> Result<()> {
    let mut pending = VecDeque::with_capacity(DEPTH);
    let mut raw = vec![0; mining::COUNT / PACK];
    let mut next = windows.start;
    for expected in windows.clone() {
        while next < windows.end && pending.len() < DEPTH {
            let base = work.base(next)?;
            let data = mining::bases(base, PACK, mining::COUNT);
            let issued = Instant::now();
            let ticket = pipe.submit(&[data], 1)?.ok_or("unexpected backpressure")?;
            pending.push_back((next, base, issued, ticket));
            next += 1;
        }
        let (index, base, issued, ticket) = pending.pop_front().ok_or("missing ticket")?;
        if index != expected {
            return Err("window order changed".into());
        }
        pipe.wait(ticket, std::slice::from_mut(&mut raw))?;
        let mut bits = vec![0; mining::WORDS];
        mining::merge_masks(&raw, PACK, &mut bits, |x| x)?;
        output
            .send((
                work.id,
                Event::Window {
                    index,
                    base,
                    issued,
                    bits,
                },
            ))
            .map_err(|_| "application closed")?;
    }
    if !pending.is_empty() || pipe.outstanding() != 0 {
        return Err("incomplete independent stream".into());
    }
    Ok(())
}

pub(super) fn run(
    work: Assignment,
    adapter: Option<Adapter>,
    gate: Receiver<()>,
    output: &Sender<(usize, Event)>,
) -> Result<()> {
    let mut pipe = open(adapter.as_ref(), &work)?;
    let start = pipe.submissions();
    // Exactly one control message per worker. Worker 0 pauses with no
    // outstanding tickets. Every peer gets a start signal, then runs freely.
    let cursor = if work.id == 0 {
        stream(&mut pipe, &work, 0..PAUSE_AFTER, output)?;
        output
            .send((work.id, Event::Paused(pipe.submissions() - start)))
            .map_err(|_| "application closed")?;
        PAUSE_AFTER
    } else {
        0
    };
    gate.recv_timeout(TIMEOUT)
        .map_err(|e| format!("control channel: {e}"))?;
    if pipe.submissions() - start != cursor as u64 {
        return Err("submission during pause".into());
    }
    stream(&mut pipe, &work, cursor..work.windows, output)?;
    if pipe.submissions() - start != work.windows as u64 {
        return Err("incorrect independent submission count".into());
    }
    Ok(())
}
