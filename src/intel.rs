//! Virtual Intel Xe2 (Battlemage B570/B580/Pro B60/Pro B70) & Xe3P (Crescent Island D270
//! 160–480 GiB) `ComputeQueue` backed by `gcl_intel_rs` (`LevelZeroRuntime<VirtualXeBackend>` +
//! ZEBin ELF64 + `kernel/intel_xe.rs` 57-bit/48-bit PPGTT, GuC CTB, `COMPUTE_WALKER`, `BCS_MEM_COPY`).

use gcl_intel_rs::{
    CommandListHandle, CommandQueueHandle, ContextHandle, DeviceHandle, FenceHandle, KernelHandle,
    LevelZeroRuntime, ModuleHandle, VirtualXeBackend, VirtualXeStats, ZeBinBuilder,
    ZeCommandListDesc, ZeCommandQueueDesc, ZeContextDesc, ZeDeviceMemAllocDesc, ZeFenceDesc,
    ZeGroupCount, ZeHostMemAllocDesc, ZeModuleFormat,
};

use crate::ComputeQueue;

const STEP_ZE_INFO: &str = r#"
kernels:
  - name: gcl_step
    execution_env:
      grf_count: 128
      simd_size: 32
      slm_size: 0
      private_size: 0
      has_barriers: false
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 1
        offset: 8
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 2
        offset: 12
        size: 4
        addrmode: stateless
"#;

/// Enumerate the virtual Intel Xe fleet (D270/Xe3P, Xe3 Celestial, Battlemage, Xe-HPC Max, Flex, Alchemist).
pub fn virtual_devices() -> Vec<String> {
    let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
    if rt.ze_init(0).is_err() {
        return Vec::new();
    }
    let Ok(drvs) = rt.ze_driver_get() else {
        return Vec::new();
    };
    let Ok(devs) = rt.ze_device_get(drvs[0]) else {
        return Vec::new();
    };
    devs.into_iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let p = rt.ze_device_get_properties(h).ok()?;
            let va_bits = rt.backend().device_va_bits(i).unwrap_or(48);
            let vram_gib = p.max_mem_alloc_size / (1024 * 1024 * 1024);
            Some(format!(
                "{} [pci=8086:{:04x}, vram={}GiB, va={}b, simd={}]",
                p.name_str(),
                p.device_id,
                vram_gib,
                va_bits,
                p.physical_eu_simd_width
            ))
        })
        .collect()
}

/// Virtual Intel Xe2/Xe3P compute queue executing ZEBin kernels over PPGTT + GuC CTB + CCS/BCS.
pub struct IntelVirtualQueue {
    rt: LevelZeroRuntime<VirtualXeBackend>,
    device_index: usize,
    adapter: String,
    max_words: usize,
    ctx: ContextHandle,
    _dev: DeviceHandle,
    _module: ModuleHandle,
    kernel: KernelHandle,
    queue: CommandQueueHandle,
    cmd_list: CommandListHandle,
    fence: FenceHandle,
    dev_buf: u64,
    host_buf: u64,
}

impl IntelVirtualQueue {
    pub fn new(index: usize, max_words: usize) -> Result<Self, String> {
        if max_words == 0 {
            return Err("max_words must be > 0".into());
        }
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).map_err(|e| format!("ze_init: {e:?}"))?;
        let drv = rt
            .ze_driver_get()
            .map_err(|e| format!("ze_driver_get: {e:?}"))?[0];
        let devs = rt
            .ze_device_get(drv)
            .map_err(|e| format!("ze_device_get: {e:?}"))?;
        let dev = *devs
            .get(index)
            .ok_or_else(|| format!("virtual Intel device index {index} out of range (0..{})", devs.len()))?;
        let props = rt
            .ze_device_get_properties(dev)
            .map_err(|e| format!("ze_device_get_properties: {e:?}"))?;
        let va_bits = rt.backend().device_va_bits(index).unwrap_or(48);
        let adapter = format!(
            "{} [pci=8086:{:04x}, vram={}GiB, va={}b]",
            props.name_str(),
            props.device_id,
            props.max_mem_alloc_size / (1024 * 1024 * 1024),
            va_bits
        );

        let ctx = rt
            .ze_context_create(drv, &ZeContextDesc::default())
            .map_err(|e| format!("ze_context_create: {e:?}"))?;

        let zebin = ZeBinBuilder::new()
            .add_kernel("gcl_step", vec![0x61; 64])
            .ze_info(STEP_ZE_INFO)
            .build();
        let module = rt
            .ze_module_create(ctx, dev, ZeModuleFormat::Native, &zebin)
            .map_err(|e| format!("ze_module_create: {e:?}"))?;
        let kernel = rt
            .ze_kernel_create(module, "gcl_step")
            .map_err(|e| format!("ze_kernel_create: {e:?}"))?;
        rt.ze_kernel_set_group_size(kernel, 64, 1, 1)
            .map_err(|e| format!("ze_kernel_set_group_size: {e:?}"))?;

        let queue = rt
            .ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default())
            .map_err(|e| format!("ze_command_queue_create: {e:?}"))?;
        let cmd_list = rt
            .ze_command_list_create(ctx, dev, &ZeCommandListDesc::default())
            .map_err(|e| format!("ze_command_list_create: {e:?}"))?;
        let fence = rt
            .ze_fence_create(queue, &ZeFenceDesc::default())
            .map_err(|e| format!("ze_fence_create: {e:?}"))?;

        let buf_bytes = (max_words as u64)
            .checked_mul(4)
            .ok_or("buffer size overflow")?
            .max(4096);
        let dev_buf = rt
            .ze_mem_alloc_device(ctx, &ZeDeviceMemAllocDesc::default(), buf_bytes, 4096, dev)
            .map_err(|e| format!("ze_mem_alloc_device: {e:?}"))?;
        let host_buf = rt
            .ze_mem_alloc_host(ctx, &ZeHostMemAllocDesc::default(), buf_bytes, 4096)
            .map_err(|e| format!("ze_mem_alloc_host: {e:?}"))?;

        Ok(Self {
            rt,
            device_index: index,
            adapter,
            max_words,
            ctx,
            _dev: dev,
            _module: module,
            kernel,
            queue,
            cmd_list,
            fence,
            dev_buf,
            host_buf,
        })
    }

    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    pub fn stats(&self) -> &VirtualXeStats {
        self.rt.backend().stats()
    }
}

impl ComputeQueue for IntelVirtualQueue {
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
        let groups_x = n_words.div_ceil(64).max(1);

        self.rt
            .ze_kernel_set_argument_value(self.kernel, 0, &self.dev_buf.to_le_bytes())
            .map_err(|e| format!("set arg 0: {e:?}"))?;
        self.rt
            .ze_kernel_set_argument_value(self.kernel, 1, &n_words.to_le_bytes())
            .map_err(|e| format!("set arg 1: {e:?}"))?;
        self.rt
            .ze_kernel_set_argument_value(self.kernel, 2, &steps.to_le_bytes())
            .map_err(|e| format!("set arg 2: {e:?}"))?;

        self.rt
            .ze_command_list_reset(self.cmd_list)
            .map_err(|e| format!("cmd_list reset: {e:?}"))?;
        self.rt
            .ze_command_list_append_memory_copy(
                self.cmd_list,
                self.dev_buf,
                self.host_buf,
                byte_len,
                None,
                &[],
            )
            .map_err(|e| format!("append H2D copy: {e:?}"))?;
        self.rt
            .ze_command_list_append_barrier(self.cmd_list, None, &[])
            .map_err(|e| format!("append barrier: {e:?}"))?;
        self.rt
            .ze_command_list_append_launch_kernel(
                self.cmd_list,
                self.kernel,
                ZeGroupCount {
                    group_count_x: groups_x,
                    group_count_y: 1,
                    group_count_z: 1,
                },
                None,
                &[],
            )
            .map_err(|e| format!("append launch: {e:?}"))?;
        self.rt
            .ze_command_list_append_barrier(self.cmd_list, None, &[])
            .map_err(|e| format!("append barrier2: {e:?}"))?;
        self.rt
            .ze_command_list_append_memory_copy(
                self.cmd_list,
                self.host_buf,
                self.dev_buf,
                byte_len,
                None,
                &[],
            )
            .map_err(|e| format!("append D2H copy: {e:?}"))?;
        self.rt
            .ze_command_list_close(self.cmd_list)
            .map_err(|e| format!("cmd_list close: {e:?}"))?;

        self.rt
            .ze_fence_reset(self.fence)
            .map_err(|e| format!("fence reset: {e:?}"))?;
        self.rt
            .ze_command_queue_execute_command_lists(self.queue, &[self.cmd_list], Some(self.fence))
            .map_err(|e| format!("execute: {e:?}"))?;
        self.rt
            .ze_fence_host_synchronize(self.fence, u64::MAX)
            .map_err(|e| format!("fence sync: {e:?}"))?;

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

        // Allocate temporary per-job host/device slices and submit ALL jobs in one GuC H2G batch.
        // All temporary allocations are unconditionally freed even if an error occurs mid-batch.
        let mut temp_allocs: Vec<(u64, u64)> = Vec::with_capacity(jobs.len());
        let res: Result<(), String> = (|| {
            self.rt
                .ze_command_list_reset(self.cmd_list)
                .map_err(|e| format!("cmd_list reset: {e:?}"))?;

            let ddesc = ZeDeviceMemAllocDesc::default();
            let hdesc = ZeHostMemAllocDesc::default();

            for job in jobs.iter() {
                let byte_len = (job.len() * 4) as u64;
                let d_va = self
                    .rt
                    .ze_mem_alloc_device(self.ctx, &ddesc, byte_len.max(4096), 4096, self._dev)
                    .map_err(|e| format!("batch alloc_device: {e:?}"))?;
                let h_va = match self
                    .rt
                    .ze_mem_alloc_host(self.ctx, &hdesc, byte_len.max(4096), 4096)
                {
                    Ok(va) => va,
                    Err(e) => {
                        let _ = self.rt.ze_mem_free(self.ctx, d_va);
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
                let groups_x = n_words.div_ceil(64).max(1);
                self.rt
                    .ze_kernel_set_argument_value(self.kernel, 0, &d_va.to_le_bytes())
                    .map_err(|e| format!("batch arg0: {e:?}"))?;
                self.rt
                    .ze_kernel_set_argument_value(self.kernel, 1, &n_words.to_le_bytes())
                    .map_err(|e| format!("batch arg1: {e:?}"))?;
                self.rt
                    .ze_kernel_set_argument_value(self.kernel, 2, &steps.to_le_bytes())
                    .map_err(|e| format!("batch arg2: {e:?}"))?;

                self.rt
                    .ze_command_list_append_memory_copy(self.cmd_list, d_va, h_va, byte_len, None, &[])
                    .map_err(|e| format!("batch H2D: {e:?}"))?;
                self.rt
                    .ze_command_list_append_barrier(self.cmd_list, None, &[])
                    .map_err(|e| format!("batch barrier: {e:?}"))?;
                self.rt
                    .ze_command_list_append_launch_kernel(
                        self.cmd_list,
                        self.kernel,
                        ZeGroupCount {
                            group_count_x: groups_x,
                            group_count_y: 1,
                            group_count_z: 1,
                        },
                        None,
                        &[],
                    )
                    .map_err(|e| format!("batch launch: {e:?}"))?;
                self.rt
                    .ze_command_list_append_barrier(self.cmd_list, None, &[])
                    .map_err(|e| format!("batch barrier2: {e:?}"))?;
                self.rt
                    .ze_command_list_append_memory_copy(self.cmd_list, h_va, d_va, byte_len, None, &[])
                    .map_err(|e| format!("batch D2H: {e:?}"))?;
            }

            self.rt
                .ze_command_list_close(self.cmd_list)
                .map_err(|e| format!("batch close: {e:?}"))?;
            self.rt
                .ze_fence_reset(self.fence)
                .map_err(|e| format!("batch fence reset: {e:?}"))?;
            self.rt
                .ze_command_queue_execute_command_lists(self.queue, &[self.cmd_list], Some(self.fence))
                .map_err(|e| format!("batch exec: {e:?}"))?;
            self.rt
                .ze_fence_host_synchronize(self.fence, u64::MAX)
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
            let _ = self.rt.ze_mem_free(self.ctx, d_va);
            let _ = self.rt.ze_mem_free(self.ctx, h_va);
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input, reference, validate};

    #[test]
    fn virtual_intel_fleet_enumerates_all_19_gpus() {
        let devs = virtual_devices();
        assert_eq!(devs.len(), 19);
        assert!(devs[0].contains("D270") && devs[0].contains("160GiB") && devs[0].contains("va=57b"));
        assert!(devs[1].contains("D270") && devs[1].contains("480GiB") && devs[1].contains("va=57b"));
        assert!(devs[2].contains("B70") && devs[2].contains("32GiB") && devs[2].contains("va=48b"));
        assert!(devs[3].contains("B60") && devs[3].contains("24GiB") && devs[3].contains("va=48b"));
        assert!(devs[4].contains("B580") && devs[4].contains("12GiB") && devs[4].contains("va=48b"));
        assert!(devs[5].contains("B570") && devs[5].contains("10GiB") && devs[5].contains("va=48b"));
        assert!(devs[6].contains("Max 1550") && devs[6].contains("128GiB") && devs[6].contains("va=57b"));
        assert!(devs[7].contains("Max 1100") && devs[7].contains("48GiB") && devs[7].contains("va=57b"));
        assert!(devs[8].contains("Flex 170") && devs[8].contains("16GiB") && devs[8].contains("va=48b"));
        assert!(devs[9].contains("Flex 140") && devs[9].contains("12GiB") && devs[9].contains("va=48b"));
        assert!(devs[10].contains("A770") && devs[10].contains("16GiB") && devs[10].contains("va=48b"));
        assert!(devs[11].contains("A750") && devs[11].contains("8GiB") && devs[11].contains("va=48b"));
        assert!(devs[12].contains("Pro A60") && devs[12].contains("6GiB") && devs[12].contains("va=48b"));
        assert!(devs[13].contains("Celestial") && devs[13].contains("24GiB") && devs[13].contains("va=48b"));
        assert!(devs[14].contains("Xe3P Server") && devs[14].contains("288GiB") && devs[14].contains("va=57b"));
        assert!(devs[15].contains("Xe3P Pro") && devs[15].contains("64GiB") && devs[15].contains("va=57b"));
        assert!(devs[16].contains("Iris") && devs[16].contains("4GiB") && devs[16].contains("va=48b"));
        assert!(devs[17].contains("A380") && devs[17].contains("6GiB") && devs[17].contains("va=48b"));
        assert!(devs[18].contains("A580") && devs[18].contains("8GiB") && devs[18].contains("va=48b"));
    }

    #[test]
    fn intel_virtual_queue_single_and_batch_match_reference_on_all_19_gpus() {
        for dev_idx in 0..19 {
            let mut q = IntelVirtualQueue::new(dev_idx, 1024).unwrap();
            assert!(q.supports_batch());

            // Reject invalid inputs cleanly
            assert!(q.execute(&mut [], 1).is_err());
            assert!(q.execute(&mut [0u32; 4], 0).is_err());
            assert!(q.execute(&mut [0u32; 1025], 1).is_err());

            // Single-job non-power-of-two test
            for &(n, steps) in &[(1, 1), (63, 7), (257, 13)] {
                let mut data = input(n, 0x1234 ^ (dev_idx as u32));
                let mut expected = data.clone();
                reference(&mut expected, steps);
                q.execute(&mut data, steps).unwrap();
                validate(&data, &expected).unwrap();
            }

            // Native multi-job single-submission batch test
            let batches_before = q.stats().batches_executed;
            let mut jobs = vec![input(17, 1), input(64, 2), input(129, 3)];
            let mut expected_jobs = jobs.clone();
            for ej in &mut expected_jobs {
                reference(ej, 9);
            }
            q.execute_batch(&mut jobs, 9).unwrap();
            for (got, exp) in jobs.iter().zip(expected_jobs.iter()) {
                validate(got, exp).unwrap();
            }
            // All 3 jobs executed in ONE GuC H2G batch submission!
            assert_eq!(q.stats().batches_executed, batches_before + 1);
            assert_eq!(q.stats().ccs_walkers_executed, 3 + 3);
        }
    }
    #[test]
    fn virtual_intel_pci_ids_match_vendor_hal_classification() {
        use crate::vendor_hal::{IntelXeArch, classify_intel_xe};
        use gcl_intel_rs::XeBackend;
        let backend = VirtualXeBackend::default();
        let devs = backend.enumerate_devices();
        assert_eq!(devs.len(), 19);
        assert_eq!(classify_intel_xe(devs[0].device_id as u16), IntelXeArch::Xe3pD270);
        assert_eq!(classify_intel_xe(devs[1].device_id as u16), IntelXeArch::Xe3pD270);
        assert_eq!(classify_intel_xe(devs[2].device_id as u16), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(devs[3].device_id as u16), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(devs[4].device_id as u16), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(devs[5].device_id as u16), IntelXeArch::Battlemage);
        assert_eq!(classify_intel_xe(devs[6].device_id as u16), IntelXeArch::XeHpc);
        assert_eq!(classify_intel_xe(devs[7].device_id as u16), IntelXeArch::XeHpc);
        assert_eq!(classify_intel_xe(devs[8].device_id as u16), IntelXeArch::XeFlex);
        assert_eq!(classify_intel_xe(devs[9].device_id as u16), IntelXeArch::XeFlex);
        assert_eq!(classify_intel_xe(devs[10].device_id as u16), IntelXeArch::Alchemist);
        assert_eq!(classify_intel_xe(devs[11].device_id as u16), IntelXeArch::Alchemist);
        assert_eq!(classify_intel_xe(devs[12].device_id as u16), IntelXeArch::Alchemist);
        assert_eq!(classify_intel_xe(devs[13].device_id as u16), IntelXeArch::Xe3);
        assert_eq!(classify_intel_xe(devs[14].device_id as u16), IntelXeArch::Xe3p);
        assert_eq!(classify_intel_xe(devs[15].device_id as u16), IntelXeArch::Xe3p);
        assert_eq!(classify_intel_xe(devs[16].device_id as u16), IntelXeArch::XeLp);
        assert_eq!(classify_intel_xe(devs[17].device_id as u16), IntelXeArch::Alchemist);
        assert_eq!(classify_intel_xe(devs[18].device_id as u16), IntelXeArch::Alchemist);
    }
}
