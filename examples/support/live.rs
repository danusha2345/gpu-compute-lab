//! One synchronous Arena, persistent work buffers, and a separate scheduler
//! thread for cancellation and the hand-off of fully checked 32-bit masks.
use super::{Result, mining, ns};
use gpu_compute_lab::{scheduler::JobEpoch, vulkan::Arena};
use std::{
    collections::HashSet,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread::JoinHandle,
    time::Instant,
};

pub const GROUP: u32 = 128;

pub fn kernels(gpu: &mut Arena) -> Result<[u64; 2]> {
    let mut ids = [0; 2];
    for (id, code) in ids.iter_mut().zip([
        &include_bytes!("../shaders/pow.spv")[..],
        &include_bytes!("../shaders/resident_range.spv")[..],
    ]) {
        let (words, tail) = code.as_chunks::<4>();
        if !tail.is_empty() {
            return Err("bad shader length".into());
        }
        let words: Vec<_> = words.iter().copied().map(u32::from_le_bytes).collect();
        // SAFETY: these exact spirv-val checked Vulkan 1.1 modules guard i<n,
        // read src[i] or src[0] and table[0..14], and write only mask[i].
        // Set 0, specialization constant 0 and push n match the Arena ABI.
        *id = unsafe { gpu.create_kernel(&words, GROUP)? };
    }
    Ok(ids)
}

pub struct Route {
    kernel: u64,
    ids: [u64; 3],
    pub pack: usize,
    input: Vec<[u8; 4]>,
    output: Vec<[u8; 4]>,
    pub masks: Vec<u32>,
}

#[derive(Default, Copy, Clone)]
pub struct Sample {
    pub prep: u64,
    pub transfer_compute: u64,
    pub fold: u64,
    pub valid: bool,
}

impl Sample {
    pub fn total(self) -> u64 {
        self.prep + self.transfer_compute + self.fold
    }
}

impl Route {
    pub fn new(
        gpu: &mut Arena,
        kernels: [u64; 2],
        scalar: bool,
        count: usize,
        pack: usize,
    ) -> Result<Self> {
        if ![1, 4, 8, 32].contains(&pack)
            || !(32..=mining::COUNT).contains(&count)
            || !count.is_multiple_of(32)
        {
            return Err("invalid live range".into());
        }
        let n = count / pack;
        Ok(Self {
            kernel: kernels[usize::from(scalar)],
            ids: [gpu.alloc(n * 4)?, gpu.alloc(n * 4)?, gpu.alloc(1024)?],
            pack,
            input: vec![[0; 4]; if scalar { 1 } else { n }],
            output: vec![[0; 4]; n],
            masks: vec![0; count / 32],
        })
    }

    pub fn storage_bytes(&self) -> usize {
        self.output.len() * 8 + 1024
    }
    pub fn host_bytes(&self) -> usize {
        (self.input.len() + self.output.len() + self.masks.len()) * 4
    }

    pub fn load(&self, gpu: &mut Arena, header: &[u8; 76]) -> Result<()> {
        // Arena::synchronize rejects a poisoned or pending queue.
        gpu.synchronize()?;
        let table = mining::job(header, self.pack, false).map(u32::to_le_bytes);
        gpu.write(self.ids[2], 0, table.as_flattened())
    }

    pub fn run(
        &mut self,
        gpu: &mut Arena,
        base: u32,
        signal: Option<(&Sink, &JobEpoch)>,
    ) -> Result<Sample> {
        let before = gpu.submissions();
        let start = Instant::now();
        if u64::from(base) + (self.output.len() * self.pack) as u64 > (1u64 << 32) {
            return Err("nonce range wraps".into());
        }
        for (i, x) in self.input.iter_mut().enumerate() {
            *x = (base + (i * self.pack) as u32).to_le_bytes();
        }
        let prep = ns(start);
        gpu.write(self.ids[0], 0, self.input.as_flattened())?;
        if let Some((sink, epoch)) = signal {
            // A real range is already in service. Request cancellation from
            // the scheduler, then drain dispatch and readback unconditionally.
            sink.send(Event::Cancel(epoch.clone()))?;
        }
        gpu.dispatch(self.kernel, self.ids, self.output.len() as u32)?;
        gpu.read(self.ids[1], 0, self.output.as_flattened_mut())?;
        let ready = ns(start);
        let valid =
            mining::merge_masks(&self.output, self.pack, &mut self.masks, u32::from_le_bytes)
                .is_ok();
        let elapsed = ns(start);
        if gpu.submissions() != before + 3 || elapsed == 0 {
            return Err("bad live submission or timer".into());
        }
        Ok(Sample {
            prep,
            transfer_compute: ready - prep,
            fold: elapsed - ready,
            valid,
        })
    }
}

enum Event {
    Cancel(JobEpoch),
    Publish(JobEpoch, u32, u32, Vec<u32>),
}
enum Reply {
    Canceled(Instant),
    Accepted(u64),
}

pub struct Sink {
    tx: SyncSender<Event>,
    rx: Receiver<Result<Reply>>,
    thread: JoinHandle<()>,
}

impl Sink {
    pub fn new() -> Self {
        let (tx, requests) = sync_channel(1);
        let (replies, rx) = sync_channel(1);
        let thread = std::thread::spawn(move || {
            let mut seen = HashSet::new();
            for message in requests {
                let result = match message {
                    Event::Cancel(epoch) => {
                        let at = Instant::now();
                        epoch.cancel();
                        Ok(Reply::Canceled(at))
                    }
                    Event::Publish(epoch, generation, base, masks) => epoch
                        .publish_if_current(|| {
                            if !seen.insert((generation, base)) {
                                return Err("duplicate range".into());
                            }
                            Ok(Reply::Accepted(
                                masks.iter().map(|x| u64::from(x.count_ones())).sum(),
                            ))
                        })
                        .unwrap_or_else(|| Err("stale publication".into())),
                };
                if replies.send(result).is_err() {
                    break;
                }
            }
        });
        Self { tx, rx, thread }
    }

    fn send(&self, event: Event) -> Result<()> {
        self.tx.send(event).map_err(|_| "scheduler offline".into())
    }
    fn reply(&self) -> Result<Reply> {
        self.rx.recv().map_err(|_| "scheduler stopped")?
    }
    pub fn canceled(&self, epoch: &JobEpoch) -> Result<Instant> {
        let Reply::Canceled(at) = self.reply()? else {
            return Err("missing cancel ack".into());
        };
        if epoch.publish_if_current(|| ()).is_some() {
            return Err("stale range still publishable".into());
        }
        Ok(at)
    }
    pub fn publish(
        &self,
        epoch: &JobEpoch,
        generation: u32,
        base: u32,
        masks: &[u32],
    ) -> Result<u64> {
        let event = Event::Publish(epoch.clone(), generation, base, masks.to_vec());
        epoch
            .publish_if_current(|| self.send(event))
            .ok_or("canceled before handoff")??;
        match self.reply()? {
            Reply::Accepted(hits) => Ok(hits),
            _ => Err("missing publication ack".into()),
        }
    }
    pub fn close(self) -> Result<()> {
        drop(self.tx);
        self.thread.join().map_err(|_| "scheduler panicked".into())
    }
}
