//! Virtual AMD RDNA3 / RDNA4 / CDNA3 (MI300X / MI300A / MI325X) `ComputeQueue` backed by
//! `gcl_amd_rs` (`AmdRuntime<VirtualAmdBackend>` + HSACO ELF64 + `kernel/amd_gfx.rs` 4-level
//! GPUVM, HSA AQL ring, PM4 EOP fences, and SDMA copy engines).

use gcl_amd_rs::{
    AmdRuntime, HipFunctionHandle, HipMemcpyKind, HipModuleHandle, HipStreamHandle, HsacoBuilder,
    VirtualAmdBackend, VirtualAmdStats,
};

use crate::ComputeQueue;

/// Enumerate the virtual AMD fleet (RDNA3, RDNA4, CDNA3 MI300X/MI300A/MI325X).
pub fn virtual_devices() -> Vec<String> {
    let mut rt = AmdRuntime::new(VirtualAmdBackend::default());
    if rt.hip_init(0).is_err() {
        return Vec::new();
    }
    let Ok(count) = rt.hip_get_device_count() else {
        return Vec::new();
    };
    (0..count)
        .filter_map(|i| {
            let p = rt.hip_get_device_properties(i as i32).ok()?;
            let va_bits = rt.backend().device_va_bits(i).unwrap_or(48);
            let vram_gib = p.total_global_mem / (1024 * 1024 * 1024);
            Some(format!(
                "{} [pci=1002:{:04x}, arch={}, vram={}GiB, va={}b, wave={}, cus={}]",
                p.name_str(),
                p.pci_device_id as u16,
                p.gcn_arch_str(),
                vram_gib,
                va_bits,
                p.warp_size,
                p.multi_processor_count
            ))
        })
        .collect()
}

/// Virtual AMD RDNA3/RDNA4/CDNA3 compute queue executing HSACO kernels over GPUVM + AQL + SDMA.
pub struct AmdVirtualQueue {
    rt: AmdRuntime<VirtualAmdBackend>,
    device_index: usize,
    adapter: String,
    max_words: usize,
    wave_size: u32,
    _module: HipModuleHandle,
    func: HipFunctionHandle,
    stream: HipStreamHandle,
    dev_buf: u64,
    host_buf: u64,
}

impl AmdVirtualQueue {
    pub fn new(index: usize, max_words: usize) -> Result<Self, String> {
        if max_words == 0 {
            return Err("max_words must be > 0".into());
        }
        let mut rt = AmdRuntime::new(VirtualAmdBackend::default());
        rt.hip_init(0).map_err(|e| format!("hip_init: {e:?}"))?;
        let count = rt
            .hip_get_device_count()
            .map_err(|e| format!("hip_get_device_count: {e:?}"))?;
        if index >= count {
            return Err(format!(
                "virtual AMD device index {index} out of range (0..{count})"
            ));
        }
        rt.hip_set_device(index as i32)
            .map_err(|e| format!("hip_set_device: {e:?}"))?;
        let props = rt
            .hip_get_device_properties(index as i32)
            .map_err(|e| format!("hip_get_device_properties: {e:?}"))?;
        let va_bits = rt.backend().device_va_bits(index).unwrap_or(48);
        let wave_size = props.warp_size.max(32) as u32;
        let adapter = format!(
            "{} [pci=1002:{:04x}, arch={}, vram={}GiB, va={}b, wave={}]",
            props.name_str(),
            props.pci_device_id as u16,
            props.gcn_arch_str(),
            props.total_global_mem / (1024 * 1024 * 1024),
            va_bits,
            wave_size
        );

        let hsaco = HsacoBuilder::new()
            .add_simple_kernel("gcl_step", wave_size, 16, 0, vec![0xbf; 64])
            .build();
        let module = rt
            .hip_module_load_data(&hsaco)
            .map_err(|e| format!("hip_module_load_data: {e:?}"))?;
        let func = rt
            .hip_module_get_function(module, "gcl_step")
            .map_err(|e| format!("hip_module_get_function: {e:?}"))?;
        let stream = rt
            .hip_stream_create()
            .map_err(|e| format!("hip_stream_create: {e:?}"))?;

        let buf_bytes = (max_words as u64)
            .checked_mul(4)
            .ok_or("buffer size overflow")?
            .max(4096);
        let dev_buf = rt
            .hip_malloc(buf_bytes)
            .map_err(|e| format!("hip_malloc: {e:?}"))?;
        let host_buf = rt
            .hip_host_malloc(buf_bytes)
            .map_err(|e| format!("hip_host_malloc: {e:?}"))?;

        Ok(Self {
            rt,
            device_index: index,
            adapter,
            max_words,
            wave_size,
            _module: module,
            func,
            stream,
            dev_buf,
            host_buf,
        })
    }

    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    pub fn stats(&self) -> &VirtualAmdStats {
        self.rt.backend().stats()
    }
}

impl ComputeQueue for AmdVirtualQueue {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<(), String> {
        if data.is_empty() || steps == 0 {
            return Err("empty data or zero steps".into());
        }
        if data.len() > self.max_words {
            return Err(format!(
                "input length {} exceeds queue capacity {}",
                data.len(),
                self.max_words
            ));
        }
        let byte_len = (data.len() * 4) as u64;
        let mut raw = Vec::with_capacity(data.len() * 4);
        for &w in data.iter() {
            raw.extend_from_slice(&w.to_le_bytes());
        }
        self.rt
            .backend_mut()
            .write_va(self.device_index, self.host_buf, &raw)
            .map_err(|e| format!("write host_buf: {e:?}"))?;

        let n_words = data.len() as u32;
        let block_x = self.wave_size;
        let groups_x = n_words.div_ceil(block_x).max(1);
        let mut kernarg = [0u8; 16];
        kernarg[0..8].copy_from_slice(&self.dev_buf.to_le_bytes());
        kernarg[8..12].copy_from_slice(&n_words.to_le_bytes());
        kernarg[12..16].copy_from_slice(&steps.to_le_bytes());

        self.rt
            .hip_memcpy_async(
                self.dev_buf,
                self.host_buf,
                byte_len,
                HipMemcpyKind::HostToDevice,
                Some(self.stream),
            )
            .map_err(|e| format!("H2D copy: {e:?}"))?;
        self.rt
            .hip_module_launch_kernel(
                self.func,
                [groups_x, 1, 1],
                [block_x, 1, 1],
                0,
                Some(self.stream),
                &kernarg,
            )
            .map_err(|e| format!("launch: {e:?}"))?;
        self.rt
            .hip_memcpy_async(
                self.host_buf,
                self.dev_buf,
                byte_len,
                HipMemcpyKind::DeviceToHost,
                Some(self.stream),
            )
            .map_err(|e| format!("D2H copy: {e:?}"))?;
        self.rt
            .hip_stream_synchronize(Some(self.stream))
            .map_err(|e| format!("stream sync: {e:?}"))?;

        let mut out_raw = vec![0u8; data.len() * 4];
        self.rt
            .backend_mut()
            .read_va(self.device_index, self.host_buf, &mut out_raw)
            .map_err(|e| format!("read host_buf: {e:?}"))?;
        for (dst, chunk) in data.iter_mut().zip(out_raw.chunks_exact(4)) {
            *dst = u32::from_le_bytes(chunk.try_into().unwrap());
        }
        Ok(())
    }

    fn supports_batch(&self) -> bool {
        true
    }

    fn execute_batch(&mut self, jobs: &mut [Vec<u32>], steps: u32) -> Result<(), String> {
        if jobs.is_empty() || steps == 0 {
            return Err("empty batch or zero steps".into());
        }
        for (idx, job) in jobs.iter().enumerate() {
            if job.is_empty() || job.len() > self.max_words {
                return Err(format!(
                    "batch job {idx} invalid length {} (cap {})",
                    job.len(),
                    self.max_words
                ));
            }
        }

        let mut temp_allocs: Vec<(u64, u64)> = Vec::with_capacity(jobs.len());
        let res: Result<(), String> = (|| {
            for job in jobs.iter() {
                let byte_len = (job.len() * 4) as u64;
                let d_va = self
                    .rt
                    .hip_malloc(byte_len.max(4096))
                    .map_err(|e| format!("batch alloc_device: {e:?}"))?;
                let h_va = match self.rt.hip_host_malloc(byte_len.max(4096)) {
                    Ok(va) => va,
                    Err(e) => {
                        let _ = self.rt.hip_free(d_va);
                        return Err(format!("batch alloc_host: {e:?}"));
                    }
                };
                temp_allocs.push((d_va, h_va));

                let mut raw = Vec::with_capacity(job.len() * 4);
                for &w in job {
                    raw.extend_from_slice(&w.to_le_bytes());
                }
                self.rt
                    .backend_mut()
                    .write_va(self.device_index, h_va, &raw)
                    .map_err(|e| format!("batch write: {e:?}"))?;

                let n_words = job.len() as u32;
                let block_x = self.wave_size;
                let groups_x = n_words.div_ceil(block_x).max(1);
                let mut kernarg = [0u8; 16];
                kernarg[0..8].copy_from_slice(&d_va.to_le_bytes());
                kernarg[8..12].copy_from_slice(&n_words.to_le_bytes());
                kernarg[12..16].copy_from_slice(&steps.to_le_bytes());

                self.rt
                    .hip_memcpy_async(
                        d_va,
                        h_va,
                        byte_len,
                        HipMemcpyKind::HostToDevice,
                        Some(self.stream),
                    )
                    .map_err(|e| format!("batch H2D: {e:?}"))?;
                self.rt
                    .hip_module_launch_kernel(
                        self.func,
                        [groups_x, 1, 1],
                        [block_x, 1, 1],
                        0,
                        Some(self.stream),
                        &kernarg,
                    )
                    .map_err(|e| format!("batch launch: {e:?}"))?;
                self.rt
                    .hip_memcpy_async(
                        h_va,
                        d_va,
                        byte_len,
                        HipMemcpyKind::DeviceToHost,
                        Some(self.stream),
                    )
                    .map_err(|e| format!("batch D2H: {e:?}"))?;
            }

            self.rt
                .hip_stream_synchronize(Some(self.stream))
                .map_err(|e| format!("batch sync: {e:?}"))?;

            for (job, &(_d_va, h_va)) in jobs.iter_mut().zip(temp_allocs.iter()) {
                let mut out_raw = vec![0u8; job.len() * 4];
                self.rt
                    .backend_mut()
                    .read_va(self.device_index, h_va, &mut out_raw)
                    .map_err(|e| format!("batch read: {e:?}"))?;
                for (dst, chunk) in job.iter_mut().zip(out_raw.chunks_exact(4)) {
                    *dst = u32::from_le_bytes(chunk.try_into().unwrap());
                }
            }
            Ok(())
        })();

        for (d_va, h_va) in temp_allocs {
            let _ = self.rt.hip_free(d_va);
            let _ = self.rt.hip_free(h_va);
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input, reference, validate};

    #[test]
    fn virtual_amd_fleet_enumerates_all_16_gpus() {
        let devs = virtual_devices();
        assert_eq!(devs.len(), 16);
        assert!(devs[0].contains("RX 7900 XTX") && devs[0].contains("24GiB") && devs[0].contains("wave=32"));
        assert!(devs[1].contains("Pro W7900") && devs[1].contains("48GiB"));
        assert!(devs[2].contains("RX 7800 XT") && devs[2].contains("16GiB"));
        assert!(devs[3].contains("RX 9070 XT") && devs[3].contains("16GiB") && devs[3].contains("gfx1201"));
        assert!(devs[4].contains("RX 9070") && devs[4].contains("16GiB"));
        assert!(devs[5].contains("MI300X") && devs[5].contains("192GiB") && devs[5].contains("wave=64") && devs[5].contains("cus=304"));
        assert!(devs[6].contains("MI300A") && devs[6].contains("128GiB"));
        assert!(devs[7].contains("MI325X") && devs[7].contains("256GiB"));
        assert!(devs[8].contains("MI50") && devs[8].contains("gfx906"));
        assert!(devs[9].contains("MI100") && devs[9].contains("gfx908"));
        assert!(devs[10].contains("MI250X") && devs[10].contains("gfx90a"));
        assert!(devs[11].contains("MI350X") && devs[11].contains("gfx950"));
        assert!(devs[12].contains("RX 5700 XT") && devs[12].contains("gfx1010"));
        assert!(devs[13].contains("RX 6900 XT") && devs[13].contains("gfx1030"));
        assert!(devs[14].contains("890M") && devs[14].contains("gfx1150"));
        assert!(devs[15].contains("RX 9060 XT") && devs[15].contains("gfx1200"));
    }

    #[test]
    fn amd_virtual_queue_single_and_batch_match_reference_on_all_16_gpus() {
        for dev_idx in 0..16 {
            let mut q = AmdVirtualQueue::new(dev_idx, 1024).unwrap();
            assert!(q.supports_batch());

            assert!(q.execute(&mut [], 1).is_err());
            assert!(q.execute(&mut [0u32; 4], 0).is_err());
            assert!(q.execute(&mut [0u32; 1025], 1).is_err());

            for &(n, steps) in &[(1, 1), (63, 7), (257, 13)] {
                let mut data = input(n, 0x2468 ^ (dev_idx as u32));
                let mut expected = data.clone();
                reference(&mut expected, steps);
                q.execute(&mut data, steps).unwrap();
                validate(&data, &expected).unwrap();
            }

            let dispatches_before = q.stats().aql_dispatches;
            let mut jobs = vec![input(17, 1), input(64, 2), input(129, 3)];
            let mut expected_jobs = jobs.clone();
            for ej in &mut expected_jobs {
                reference(ej, 9);
            }
            q.execute_batch(&mut jobs, 9).unwrap();
            for (got, exp) in jobs.iter().zip(expected_jobs.iter()) {
                validate(got, exp).unwrap();
            }
            assert_eq!(q.stats().aql_dispatches, dispatches_before + 3);
        }
    }

    #[test]
    fn virtual_amd_pci_ids_match_vendor_hal_classification() {
        use crate::vendor_hal::{AmdGfxArch, classify_amd_gfx};
        use gcl_amd_rs::AmdBackend;

        let backend = VirtualAmdBackend::default();
        let devs = backend.enumerate_devices();
        assert_eq!(devs.len(), 16);
        assert_eq!(classify_amd_gfx(devs[0].device_id), AmdGfxArch::Rdna3);
        assert_eq!(classify_amd_gfx(devs[1].device_id), AmdGfxArch::Rdna3);
        assert_eq!(classify_amd_gfx(devs[2].device_id), AmdGfxArch::Rdna3);
        assert_eq!(classify_amd_gfx(devs[3].device_id), AmdGfxArch::Rdna4);
        assert_eq!(classify_amd_gfx(devs[4].device_id), AmdGfxArch::Rdna4);
        assert_eq!(classify_amd_gfx(devs[5].device_id), AmdGfxArch::Cdna);
        assert_eq!(classify_amd_gfx(devs[6].device_id), AmdGfxArch::Cdna);
        assert_eq!(classify_amd_gfx(devs[7].device_id), AmdGfxArch::Cdna);
        assert_eq!(classify_amd_gfx(devs[10].device_id), AmdGfxArch::Cdna);
        assert_eq!(classify_amd_gfx(devs[13].device_id), AmdGfxArch::Rdna2);
        assert_eq!(classify_amd_gfx(devs[15].device_id), AmdGfxArch::Rdna4);
    }
}
