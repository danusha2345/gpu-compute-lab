//! A headless Vulkan 1.1 compute queue. Two work buffers alternate between
//! dispatches. A third, read-only lookup table stays resident across jobs.
//! No OpenCL or CUDA dependency. The OS Vulkan driver owns the physical ring.
mod arena;
pub use arena::{Arena, ArenaBudgetStats, BudgetUsage, DeviceBudget, ReuseStats};
mod calibration;
pub use calibration::{StreamPlan, StreamProfile, StreamTrial};
mod commands;
pub use commands::GpuTiming;
mod device;
pub(crate) use device::pci_vendors;
mod memory;
mod pipeline;
pub use pipeline::{Pipeline, Ticket, WaitPolicy, WaitStats};
mod placement;
pub use placement::{Placement, PlacementReport};
pub mod range_policy;
mod tune;

use crate::{ComputeQueue, transfer};
use commands::Commands;
use device::Context;
use memory::Buffer;
pub use tune::Tuning;

type Result<T> = std::result::Result<T, String>;
const MAX_JOBS: usize = 8;
const BATCH_BYTES: usize = 64 << 20;

fn check_batch(words: usize, count: usize, steps: u32) -> Result<()> {
    if !(1..=MAX_JOBS).contains(&count)
        || !(1..=4096).contains(&steps)
        || !(1..=BATCH_BYTES / size_of::<u32>() / count).contains(&words)
    {
        return Err(
            "Vulkan batch requires 1..=8 jobs, 1..=4096 steps and at most 64 MiB total".into(),
        );
    }
    Ok(())
}

// Only constructed from the checked-in kernel or by an unsafe ABI contract.
struct Shader<'a>(&'a [u8]);

pub fn devices() -> Result<Vec<String>> {
    device::devices()
}
pub(crate) fn addresses() -> Result<Vec<Option<String>>> {
    device::addresses()
}

fn allowed(words: usize, max_size: u32, max_groups: u32) -> Result<Vec<u32>> {
    if !(1..=16_777_216).contains(&words) {
        return Err("invalid Vulkan word count".into());
    }
    let groups: Vec<_> = [32, 64, 128, 256]
        .into_iter()
        .filter(|&g| g <= max_size && (words as u32).div_ceil(g) <= max_groups)
        .collect();
    if groups.is_empty() {
        return Err("Vulkan grid exceeds device limits".into());
    }
    Ok(groups)
}

struct Buffers {
    data: [Buffer; 2],
    table: Buffer,
    input: Buffer,
    output: Buffer,
    lookup: Buffer,
    // For batches, the first two staging allocations are input and output.
    // Each job reuses its own allocation for readback after its upload.
    extra: Vec<Buffer>,
}

impl Buffers {
    fn batch_mut(&mut self) -> impl Iterator<Item = &mut Buffer> {
        [&mut self.input, &mut self.output]
            .into_iter()
            .chain(&mut self.extra)
    }

    fn io(&self, job: usize, count: usize) -> (&Buffer, &Buffer) {
        if count == 1 {
            return (&self.input, &self.output);
        }
        let staging = match job {
            0 => &self.input,
            1 => &self.output,
            i => &self.extra[i - 2],
        };
        (staging, staging)
    }
}

// Declaration order matters: commands first, then the buffers they reference,
// and finally the VkDevice and loader shared by all these objects.
struct Engine {
    commands: Commands,
    buffers: Buffers,
    ctx: Context,
}

pub struct Queue {
    engine: Option<Box<Engine>>,
    words: usize,
    groups: Vec<u32>,
    index: usize,
    failed: bool,
    builtin: bool,
}

impl Queue {
    /// Built-in shader on a CPU Vulkan ICD only. A physical PCI pin rejects
    /// this path, including when a hardware device is also present.
    pub fn software(words: usize) -> Result<Self> {
        Self::build(Context::software()?, words)
    }

    pub(crate) fn pinned(index: usize, pci: &str, words: usize) -> Result<Self> {
        Self::build(Context::open(index, pci)?, words)
    }

    fn build(ctx: Context, words: usize) -> Result<Self> {
        Self::initialize(ctx, words, Shader(include_bytes!("step.spv")), true)
    }

    /// # Safety
    /// The binary must meet the full Adapter::vulkan_with_spirv contract.
    pub(crate) unsafe fn custom(
        index: usize,
        pci: &str,
        words: usize,
        spirv: &[u8],
    ) -> Result<Self> {
        Self::check_header(spirv)?;
        Self::initialize(Context::open(index, pci)?, words, Shader(spirv), false)
    }

    /// Explicit CPU Vulkan test path. Never falls back to a physical GPU
    /// and rejects a process with a physical PCI requirement.
    ///
    /// # Safety
    /// The binary must meet the full Adapter::vulkan_with_spirv contract.
    pub unsafe fn software_with_spirv(words: usize, spirv: &[u8]) -> Result<Self> {
        Self::check_header(spirv)?;
        Self::initialize(Context::software()?, words, Shader(spirv), false)
    }

    fn check_header(spirv: &[u8]) -> Result<()> {
        if spirv.len() < 20
            || !spirv.len().is_multiple_of(4)
            || !spirv.starts_with(&0x07230203u32.to_le_bytes())
        {
            return Err("invalid SPIR-V header or length".into());
        }
        Ok(())
    }

    fn initialize(ctx: Context, words: usize, shader: Shader<'_>, builtin: bool) -> Result<Self> {
        let limits = &ctx.limits;
        let groups = allowed(
            words,
            limits.max_compute_work_group_size[0].min(limits.max_compute_work_group_invocations),
            limits.max_compute_work_group_count[0],
        )?;
        let buffers = Buffers {
            data: [Buffer::storage(&ctx, words)?, Buffer::storage(&ctx, words)?],
            table: Buffer::storage(&ctx, 256)?,
            input: Buffer::staging(&ctx, words)?,
            output: Buffer::staging(&ctx, words)?,
            lookup: Buffer::staging(&ctx, 256)?,
            extra: Vec::new(),
        };
        let commands = Commands::new(&ctx, &buffers, &groups, shader)?;
        let index = groups
            .iter()
            .position(|&g| g == 128)
            .unwrap_or(groups.len() - 1);
        let mut q = Self {
            engine: Some(Box::new(Engine {
                commands,
                buffers,
                ctx,
            })),
            words,
            groups,
            index,
            failed: false,
            builtin,
        };
        q.set_table(&std::array::from_fn(|i| i as u32))?;
        Ok(q)
    }

    pub fn groups(&self) -> &[u32] {
        &self.groups
    }
    pub fn group(&self) -> u32 {
        self.groups[self.index]
    }
    pub fn words(&self) -> usize {
        self.words
    }

    /// Successful submissions, including pending work, the initial lookup
    /// upload and each subsequent table replacement.
    pub fn submissions(&self) -> u64 {
        self.engine.as_ref().unwrap().commands.submissions
    }

    /// Run 1..=8 independent, equally sized jobs in one submission, with a
    /// single fence wait. Combined job payload is limited to 64 MiB. Reuse
    /// the same two device work buffers and the currently resident table.
    pub fn execute_batch(&mut self, jobs: &mut [Vec<u32>], steps: u32) -> Result<()> {
        let count = jobs.len();
        check_batch(self.words, count, steps)?;
        if jobs.iter().any(|j| j.len() != self.words) {
            return Err("Vulkan batch job length differs from queue word count".into());
        }
        if count == 1 {
            return self.execute(&mut jobs[0], steps);
        }
        let (index, words) = (self.index, self.words);
        self.with_engine(|e| {
            let b = &mut e.buffers;
            // Only grow: every cached recording retains valid VkBuffer handles
            // until the command pool is destroyed, even if this Vec moves.
            while b.extra.len() < count - 2 {
                b.extra.push(Buffer::staging(&e.ctx, words)?);
            }
            for (stage, job) in b.batch_mut().zip(jobs.iter()) {
                stage.write(job)?;
            }
            e.commands.run(e.ctx.queue, b, index, steps, count)?;
            for (stage, job) in b.batch_mut().zip(jobs) {
                stage.read(job)?;
            }
            Ok(())
        })
    }

    pub fn set_group(&mut self, group: u32) -> Result<()> {
        self.index = self
            .groups
            .iter()
            .position(|&g| g == group)
            .ok_or("unsupported workgroup size")?;
        Ok(())
    }

    fn with_engine<T>(&mut self, run: impl FnOnce(&mut Engine) -> Result<T>) -> Result<T> {
        if self.failed {
            return Err("Vulkan queue closed after a failure".into());
        }
        self.failed = true;
        let output = run(self.engine.as_mut().unwrap())?;
        self.failed = false;
        Ok(output)
    }

    /// Replace all 256 lookup entries. Entry i is XORed into each update
    /// with word index congruent to i modulo 256. Identity restores the
    /// built-in workload. Existing recorded commands remain valid.
    pub fn set_table(&mut self, table: &[u32; 256]) -> Result<()> {
        self.with_engine(|e| {
            e.buffers.lookup.write(table)?;
            e.commands.load_table(e.ctx.queue, &e.buffers)
        })
    }

    pub fn info(&self) -> String {
        let e = self.engine.as_ref().unwrap();
        format!(
            "{} family={} heaps={},{},{} data_bytes={} table_bytes={} group={} submissions={} compute_recordings={}",
            e.ctx.name,
            e.ctx.family,
            e.buffers.data[0].heap(),
            e.buffers.data[1].heap(),
            e.buffers.table.heap(),
            e.buffers.data[0].bytes + e.buffers.data[1].bytes,
            e.buffers.table.bytes,
            self.group(),
            e.commands.submissions,
            e.commands.recordings
        )
    }

    fn copies(&mut self) -> Result<()> {
        if self.words != transfer::FRAME / 4 {
            return Err("incorrect Vulkan copy size".into());
        }
        self.with_engine(|e| {
            for i in 0..transfer::WAVES {
                let wave = transfer::Wave::new(i);
                e.buffers.input.write(&wave.source)?;
                e.commands.copies(e.ctx.queue, &e.buffers, &wave)?;
                let mut got = [0; transfer::FRAME / 4];
                e.buffers.output.read(&mut got)?;
                wave.verify(&got)?;
            }
            Ok(())
        })
    }

    /// Diagnostic for table residency, reuse of the same command buffer after
    /// table replacement, and the odd/even output side. Resets to identity.
    pub fn check_residency(&mut self) -> Result<usize> {
        if !self.builtin {
            return Err("residency diagnostic requires the built-in shader".into());
        }
        let mut checked = 0;
        for (salt, steps) in [(0x1eab_0031, 2), (0x609a_35ff, 2), (0x609a_35ff, 3), (0, 3)] {
            let table = std::array::from_fn(|i| i as u32 ^ salt);
            self.set_table(&table)?;
            let mut data = crate::input(self.words, 0x91b5_210d ^ salt ^ steps);
            let mut expected = data.clone();
            for (i, x) in expected.iter_mut().enumerate() {
                for _ in 0..steps {
                    *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ i as u32 ^ salt;
                }
            }
            self.execute(&mut data, steps)?;
            crate::validate(&data, &expected)?;
            checked += data.len();
        }
        Ok(checked)
    }
}

impl ComputeQueue for Queue {
    fn supports_batch(&self) -> bool {
        true
    }

    fn execute_batch(&mut self, jobs: &mut [Vec<u32>], steps: u32) -> Result<()> {
        Queue::execute_batch(self, jobs, steps)
    }

    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        if data.len() != self.words || !(1..=4096).contains(&steps) {
            return Err("wrong Vulkan buffer length or step count".into());
        }
        let index = self.index;
        self.with_engine(|e| {
            e.buffers.input.write(data)?;
            e.commands.run(e.ctx.queue, &e.buffers, index, steps, 1)?;
            e.buffers.output.read(data)
        })
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        if self.engine.as_ref().is_some_and(|e| e.commands.pending) {
            // If completion is unknown none of the GPU-visible memory, command
            // resources, device or loader may be released/reused by this process.
            std::mem::forget(self.engine.take());
        }
    }
}

pub(crate) fn check_copies(index: usize, pci: &str) -> Result<()> {
    Queue::pinned(index, pci, transfer::FRAME / 4)?.copies()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_payload_and_grid_limits() {
        for count in 1..=MAX_JOBS {
            let largest = BATCH_BYTES / count / size_of::<u32>();
            assert!(check_batch(largest, count, 4096).is_ok());
            assert!(check_batch(largest + 1, count, 1).is_err());
        }
        for (n, count, steps) in [
            (1, 0, 1),
            (0, 1, 1),
            (1, 9, 1),
            (1, 1, 0),
            (1, 1, 4097),
            (usize::MAX, 8, 1),
        ] {
            assert!(check_batch(n, count, steps).is_err());
        }
    }

    #[test]
    #[ignore = "explicit CPU Vulkan ICD required, never selects a physical GPU"]
    fn software_batches_reuse_and_refresh() {
        const N: usize = 257;
        let mut q = Queue::build(Context::software().unwrap(), N).unwrap();
        let recordings = |q: &Queue| q.engine.as_ref().unwrap().commands.recordings;
        let inputs = |count: usize, seed: u32| {
            (0..count)
                .map(|i| crate::input(N, seed + i as u32))
                .collect::<Vec<_>>()
        };
        let mut wrong = inputs(3, 1);
        wrong[2].pop();
        let saved = wrong.clone();
        assert!(q.execute_batch(&mut wrong, 2).is_err());
        assert_eq!(wrong, saved);
        assert!(q.execute_batch(&mut [], 1).is_err());
        assert!(q.execute_batch(&mut inputs(9, 2), 1).is_err());
        assert!(q.execute_batch(&mut inputs(2, 2), 0).is_err());
        assert_eq!(q.submissions(), 1);
        assert_eq!(recordings(&q), 0);

        // Warm all eight slots, grow staging, then replay in reverse order
        // on different data after a table upload. One submit per batch.
        for salt in [0, 0x963a_c018] {
            if salt != 0 {
                q.set_table(&std::array::from_fn(|i| i as u32 ^ salt))
                    .unwrap();
            }
            for i in 1..=MAX_JOBS {
                let count = if salt == 0 { i } else { MAX_JOBS + 1 - i };
                let mut jobs = inputs(count, salt);
                let mut expected = jobs.clone();
                let steps = 1 + count as u32 % 3;
                for job in &mut expected {
                    for _ in 0..steps {
                        for (i, x) in job.iter_mut().enumerate() {
                            *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ i as u32 ^ salt;
                        }
                    }
                }
                let before = q.submissions();
                q.execute_batch(&mut jobs, steps).unwrap();
                assert_eq!(q.submissions(), before + 1);
                assert_eq!(jobs, expected);
            }
            assert_eq!(recordings(&q), MAX_JOBS);
        }

        // Changing either steps or width replaces the corresponding batch
        // recording. Compare each output to a separate one-job submission.
        let mut jobs = inputs(8, 42);
        for group in q.groups().to_vec() {
            q.set_group(group).unwrap();
            for steps in [4, 7] {
                let mut separate = jobs.clone();
                for job in &mut separate {
                    q.execute(job, steps).unwrap();
                }
                let before = recordings(&q);
                q.execute_batch(&mut jobs, steps).unwrap();
                assert_eq!(recordings(&q), before + 1);
                assert_eq!(jobs, separate);
            }
        }
        if q.groups().len() > 1 {
            q.set_group(q.groups()[0]).unwrap();
            let before = recordings(&q);
            q.execute_batch(&mut jobs, 7).unwrap();
            assert_eq!(recordings(&q), before + 1);
        }
    }

    #[test]
    fn device_limits_are_checked_before_allocation() {
        assert_eq!(allowed(65537, 128, 1024).unwrap(), [128]);
        assert_eq!(allowed(257, 256, 3).unwrap(), [128, 256]);
        for n in [0, 16_777_217, usize::MAX] {
            assert!(allowed(n, 256, u32::MAX).is_err());
        }
        assert!(allowed(1, 31, 100).is_err());
        assert!(allowed(16_777_216, 256, 65535).is_err());
    }

    #[test]
    #[ignore = "explicit CPU Vulkan ICD required, never selects a physical GPU"]
    fn software_dispatches_and_guards() {
        let mut custom = Queue::initialize(
            Context::software().unwrap(),
            257,
            Shader(include_bytes!("../../examples/shaders/portable.spv")),
            false,
        )
        .unwrap();
        assert!(custom.check_residency().is_err());
        assert!(custom.tune().is_err());
        let mut data = crate::input(257, 42);
        let table = std::array::from_fn(|i| (255 - i) as u32);
        custom.set_table(&table).unwrap();
        let mut expected = data.clone();
        for _ in 0..4 {
            for (i, x) in expected.iter_mut().enumerate() {
                *x = (*x ^ i as u32 ^ 255)
                    .rotate_left(9)
                    .wrapping_add(0x61c88647);
            }
        }
        custom.execute(&mut data, 4).unwrap();
        crate::validate(&data, &expected).unwrap();
        Queue::build(Context::software().unwrap(), transfer::FRAME / 4)
            .unwrap()
            .copies()
            .unwrap();
        for n in [1, 31, 32, 33, 255, 256, 257, 65537] {
            let mut q = Queue::build(Context::software().unwrap(), n).unwrap();
            assert!(q.set_group(0).is_err());
            assert!(q.execute(&mut vec![1; n + 1], 1).is_err());
            assert!(q.execute(&mut vec![1; n], 0).is_err());
            assert!(q.execute(&mut vec![1; n], 4097).is_err());
            for g in q.groups().to_vec() {
                q.set_group(g).unwrap();
                for steps in [1, 2, 7, 7] {
                    let mut got = crate::input(n, g + steps);
                    let mut expected = got.clone();
                    crate::reference(&mut expected, steps);
                    q.execute(&mut got, steps).unwrap();
                    crate::validate(&got, &expected).unwrap();
                }
            }
            assert_eq!(
                q.engine.as_ref().unwrap().commands.recordings,
                3 * q.groups().len()
            );
            assert_eq!(q.check_residency().unwrap(), 4 * n);
            if n == 65537 {
                let tuning = q.tune().unwrap();
                assert_eq!(q.group(), tuning.selected);
                assert_eq!(tuning.checked_words, 8 * n * q.groups().len());
            }
        }
    }
}
