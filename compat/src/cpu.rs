//! Explicit OpenCL CPU memory test. No GPU, PCI ID, kernels or GPU submissions.
use std::{collections::HashMap, ops::Range};

type Result<T> = std::result::Result<T, String>;
const MAX_BYTES: usize = 128 << 20;
const MAX_OBJECTS: usize = 1024;

#[derive(Default)]
pub(super) struct Cpu {
    buffers: HashMap<u64, Vec<u8>>,
    next: u64,
    bytes: usize,
}

impl Cpu {
    pub fn alloc(&mut self, bytes: usize) -> Result<u64> {
        if bytes == 0
            || bytes & 3 != 0
            || bytes > MAX_BYTES - self.bytes
            || self.buffers.len() >= MAX_OBJECTS
        {
            return Err("invalid CPU allocation or budget exhausted".into());
        }
        let id = self.next.checked_add(1).ok_or("CPU handle overflow")?;
        self.buffers.try_reserve(1).map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        data.try_reserve_exact(bytes).map_err(|e| e.to_string())?;
        data.resize(bytes, 0);
        self.buffers.insert(id, data);
        self.next = id;
        self.bytes += bytes;
        Ok(id)
    }
    pub fn free(&mut self, id: u64) -> Result<()> {
        self.bytes -= self.buffers.remove(&id).ok_or("unknown CPU buffer")?.len();
        Ok(())
    }
    fn span(&self, id: u64, start: usize, len: usize) -> Result<Range<usize>> {
        let size = self.buffers.get(&id).ok_or("unknown CPU buffer")?.len();
        if len == 0 || (start | len) & 3 != 0 || start > size || len > size - start {
            return Err("invalid CPU range".into());
        }
        Ok(start..start + len)
    }
    pub fn read(&self, id: u64, start: usize, dst: &mut [u8]) -> Result<()> {
        let span = self.span(id, start, dst.len())?;
        dst.copy_from_slice(&self.buffers[&id][span]);
        Ok(())
    }
    pub fn write(&mut self, id: u64, start: usize, src: &[u8]) -> Result<()> {
        let span = self.span(id, start, src.len())?;
        self.buffers.get_mut(&id).ok_or("unknown CPU buffer")?[span].copy_from_slice(src);
        Ok(())
    }
    pub fn fill(&mut self, id: u64, start: usize, len: usize, value: u32) -> Result<()> {
        let span = self.span(id, start, len)?;
        for word in self.buffers.get_mut(&id).ok_or("unknown CPU buffer")?[span]
            .as_chunks_mut::<4>()
            .0
        {
            word.copy_from_slice(&value.to_ne_bytes());
        }
        Ok(())
    }
    pub fn copy(&mut self, src: u64, dst: u64, from: usize, to: usize, len: usize) -> Result<()> {
        let a = self.span(src, from, len)?;
        let b = self.span(dst, to, len)?;
        if src == dst {
            if from.abs_diff(to) < len {
                return Err("overlapping CPU copy".into());
            }
            self.buffers
                .get_mut(&src)
                .ok_or("unknown CPU buffer")?
                .copy_within(a, to);
        } else {
            let [Some(input), Some(output)] = self.buffers.get_disjoint_mut([&src, &dst]) else {
                return Err("unknown CPU copy buffer".into());
            };
            output[b].copy_from_slice(&input[a]);
        }
        Ok(())
    }
}
