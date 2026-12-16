use super::{COUNT, PACK, Result, WORDS, compact_result::*, mining};
use gpu_compute_lab::{scheduler::JobEpoch, vulkan::Arena};
use std::{collections::HashMap, io::Cursor, time::Instant};

#[derive(Clone, Copy)]
pub struct Mode {
    pub resident: bool,
    pub compact: bool,
}

impl Mode {
    pub fn input(self) -> &'static str {
        if self.resident { "base" } else { "array" }
    }

    pub fn output(self) -> &'static str {
        if self.compact { "list" } else { "mask" }
    }
}

pub const MODES: [Mode; 4] = [
    Mode {
        resident: false,
        compact: false,
    },
    Mode {
        resident: false,
        compact: true,
    },
    Mode {
        resident: true,
        compact: false,
    },
    Mode {
        resident: true,
        compact: true,
    },
];

#[derive(Default, Clone, Copy)]
pub struct Sample {
    pub ns: u64,
    pub reset_ns: u64,
    pub counter_ns: u64,
    pub retry_ns: u64,
    pub submissions: u64,
    pub upload: usize,
    pub download: usize,
    pub reads: usize,
    pub retry: bool,
}

pub struct Bench {
    arena: Arena,
    src: u64,
    dst: u64,
    tables: [u64; 2],
    kernels: [u64; 4],
    input: Vec<u32>,
    output: Vec<u32>,
    active: Option<(Task, JobEpoch)>,
    // Four independent benchmark streams, one publication per fixed range
    // and generation in each stream. Keep the gate across repeated calls.
    publications: HashMap<(usize, u32), Publication>,
}

fn bytes(words: &mut [u32]) -> &mut [u8] {
    // SAFETY: u32 has no padding, any bit pattern is valid and the exclusive
    // borrow covers only this live slice. Vulkan here is little endian.
    unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), size_of_val(words)) }
}

fn elapsed(t: Instant) -> u64 {
    t.elapsed().as_nanos() as u64
}

impl Bench {
    pub fn new(mut arena: Arena) -> Result<Self> {
        let mut kernel = |shader: &[u8]| {
            let spirv = ash::util::read_spv(&mut Cursor::new(shader)).map_err(|e| e.to_string())?;
            // SAFETY: validated Vulkan 1.1 kernels with the Arena ABI. Each
            // invocation is bounded by n. List slots are disjoint, with
            // atomic updates confined to header words cleared before launch.
            unsafe { arena.create_kernel(&spirv, 128) }
        };
        let compact = include_bytes!("../shaders/compact_hits.spv");
        // Independent recordings avoid rebinding the table when alternating modes.
        let kernels = [
            kernel(include_bytes!("../shaders/pow.spv"))?,
            kernel(compact)?,
            kernel(include_bytes!("../shaders/resident_range.spv"))?,
            kernel(compact)?,
        ];
        Ok(Self {
            src: arena.alloc(WORDS * 4)?,
            dst: arena.alloc(WORDS * 4)?,
            tables: [arena.alloc(1024)?, arena.alloc(1024)?],
            kernels,
            arena,
            input: vec![0; WORDS],
            output: vec![0; WORDS],
            active: None,
            publications: HashMap::new(),
        })
    }

    pub fn load(&mut self, task: Task) -> Result<()> {
        if task.capacity > LIMIT {
            return Err("list exceeds output buffer".into());
        }
        if let Some((old, epoch)) = &self.active {
            if task.generation <= old.generation {
                return Err("generation must advance".into());
            }
            epoch.cancel();
        }
        self.active = None;
        self.publications.clear();
        let mut table = mining::job(&task.header, PACK, false);
        table[12] = task.target;
        table[14] = task.generation;
        table[15] = task.capacity as u32;
        let before = self.arena.submissions();
        for (resident, id) in self.tables.into_iter().enumerate() {
            table[16] = resident as u32;
            self.arena.write(id, 0, bytes(&mut table))?;
        }
        if self.arena.submissions() - before != 2 {
            return Err("missing table upload".into());
        }
        self.active = Some((task, JobEpoch::default()));
        Ok(())
    }

    pub fn run(
        &mut self,
        index: usize,
        base: u32,
        expected: &[u32],
        switch: Option<Task>,
    ) -> Result<Sample> {
        if u64::from(base) + COUNT as u64 > 1 << 32 {
            return Err("nonce range wraps".into());
        }
        let (task, epoch) = self.active.clone().ok_or("no active task")?;
        let mode = MODES[index];
        let ids = [self.src, self.dst, self.tables[mode.resident as usize]];
        let input = if mode.resident {
            &mut self.input[..1]
        } else {
            &mut self.input
        };
        let mut s = Sample {
            upload: input.len() * 4,
            ..Sample::default()
        };
        let before = self.arena.submissions();
        let start = Instant::now();
        for (i, word) in input.iter_mut().enumerate() {
            *word = base + (i * PACK) as u32;
        }
        self.arena.write(self.src, 0, bytes(input))?;
        if mode.compact {
            let reset = Instant::now();
            self.arena.fill(self.dst, 0, HEADER * 4, 0)?;
            s.reset_ns = elapsed(reset);
        }
        self.arena
            .dispatch(self.kernels[index], ids, WORDS as u32)?;
        let mut count = WORDS;
        let mut offset = 0;
        let mut total = None;
        let mut retry_start = None;
        if mode.compact {
            let mut header = [0; HEADER];
            let counter = Instant::now();
            self.arena.read(self.dst, 0, bytes(&mut header))?;
            s.counter_ns = elapsed(counter);
            s.download = HEADER * 4;
            s.reads = 1;
            let receipt = task.decode(base, header)?;
            total = Some(receipt.total);
            s.retry = receipt.retry;
            if s.retry {
                // Throw away the entire partial list. Reuse the exact input
                // and table for an ordinary mask dispatch on the same queue.
                retry_start = Some(Instant::now());
                self.arena
                    .dispatch(self.kernels[index - 1], ids, WORDS as u32)?;
                if let Some(next) = switch {
                    // Controlled race: replace the job after retry execution
                    // but before fetching and publishing its result.
                    self.load(next)?;
                }
            } else {
                offset = HEADER * 4;
                count = receipt.total;
            }
        }
        if count != 0 {
            self.arena
                .read(self.dst, offset, bytes(&mut self.output[..count]))?;
            s.download += count * 4;
            s.reads += 1;
        }
        s.ns = elapsed(start);
        if let Some(t) = retry_start {
            s.retry_ns = elapsed(t);
        }
        s.submissions = self.arena.submissions() - before;
        let required = 2
            + u64::from(mode.compact)
            + s.reads as u64
            + u64::from(s.retry)
            + 2 * u64::from(switch.is_some());
        if s.submissions != required || total.is_some_and(|n| n != expected.len()) {
            return Err(format!(
                "submits {}/{required}, total {total:?}, expected {}",
                s.submissions,
                expected.len()
            ));
        }
        let hits = if mode.compact && !s.retry {
            self.output[..count].to_vec()
        } else {
            expand(base, &self.output)?
        };
        let publication = self.publications.entry((index, base)).or_default();
        let accepted = publication.verify_and_publish(&epoch, hits, expected)?;
        if accepted != switch.is_none() || publication.hits.is_some() != accepted {
            return Err("wrong publication after job switch".into());
        }
        Ok(s)
    }
}
