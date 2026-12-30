#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod cond_graph;
pub mod ctx_stream;
pub mod cuda_helpers;
pub mod dev_arch;
pub mod device_attr;
pub mod elf_fatbin;
pub mod elf_info;
pub mod event_state;
pub mod export_tbl;
pub mod fatbin;
pub mod fatbin_parse;
pub mod ffi;
pub mod gemm_autotune;
pub mod buf_index;
pub mod graph_dag;
pub mod graph_exec;
pub mod graph_fuse;
pub mod graph_store;
pub mod graphics_interop;
pub mod jit_cache;
pub mod launch_pack;
pub mod lz4;
pub mod mem_ops;
pub mod mempool_mgr;
pub mod proc_addr;
pub mod prof;
pub mod ptx_jit_opt;
pub mod pushbuf;
pub mod qmd_v3;
pub mod tex_desc;
pub mod tex_ops;
pub mod tex_surf;
pub mod module_mgr;
pub mod ring_sched;
pub mod spinlock;
pub mod stream_mgr;
pub mod um_qmd;
pub mod vmm_ipc;
pub mod vmm_mgr;
pub mod uva_index;
pub mod vmm_pool;
pub mod vram_cache;
pub mod xfer_plan;

#[cfg(not(any(test, feature = "std")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::cond_graph::*;

    #[test]
    fn handle_va_roundtrip_and_bounds() {
        let base = 0x80_4260_0000u64;
        assert_eq!(handle_to_slab_offset(base, base), Some(0));
        assert_eq!(handle_to_slab_offset(base + 16 * 7, base), Some(112));
        assert_eq!(handle_to_slab_offset(base + 8, base), None); // unaligned
        assert_eq!(handle_to_slab_offset(base - 16, base), None); // underflow
        assert_eq!(
            handle_to_slab_offset(base + (GCL_COND_SLAB_MAX as u64) * 16, base),
            None
        );
        assert_eq!(handle_to_slab_offset(base, 0), None);
    }

    #[test]
    fn cond_node_validation() {
        assert!(valid_cond_node(0x1000, COND_TYPE_IF, 1));
        assert!(valid_cond_node(0x1000, COND_TYPE_IF, 2));
        assert!(!valid_cond_node(0x1000, COND_TYPE_IF, 3));
        assert!(valid_cond_node(0x1000, COND_TYPE_WHILE, 1));
        assert!(!valid_cond_node(0x1000, COND_TYPE_WHILE, 2));
        assert!(valid_cond_node(0x1000, COND_TYPE_SWITCH, 64));
        assert!(!valid_cond_node(0x1000, COND_TYPE_SWITCH, 65));
        assert!(!valid_cond_node(0, COND_TYPE_IF, 1));
        assert!(!valid_cond_node(0x1000, 3, 1));
    }

    #[test]
    fn branch_selection_semantics() {
        assert_eq!(select_body(COND_TYPE_IF, 2, 1), Some(0));
        assert_eq!(select_body(COND_TYPE_IF, 2, 99), Some(0));
        assert_eq!(select_body(COND_TYPE_IF, 2, 0), Some(1));
        assert_eq!(select_body(COND_TYPE_IF, 1, 0), None);
        assert_eq!(select_body(COND_TYPE_WHILE, 1, 1), Some(0));
        assert_eq!(select_body(COND_TYPE_WHILE, 1, 0), None);
        assert_eq!(select_body(COND_TYPE_SWITCH, 3, 2), Some(2));
        assert_eq!(select_body(COND_TYPE_SWITCH, 3, 3), None);
    }

    #[test]
    fn arch_stub_selection() {
        assert_eq!(cond_stub_for_cc(7, 5).map(|s| s.len()), Some(128));
        assert_eq!(cond_stub_for_cc(8, 6).map(|s| s.len()), Some(384));
        assert_eq!(cond_stub_for_cc(8, 9).map(|s| s.len()), Some(384));
        assert_eq!(cond_stub_for_cc(9, 0).map(|s| s.len()), Some(384));
        assert_eq!(cond_stub_for_cc(12, 0).map(|s| s.len()), Some(384));
        assert_eq!(cond_stub_for_cc(6, 1), None);
    }

    #[test]
    fn ffi_null_pointer_safety() {
        use super::elf_info::{GclElfInfoSummary, GclKernelParam};
        use super::ffi::*;
        use core::ptr;

        let mut summary = GclElfInfoSummary::default();
        assert_eq!(
            gcl_cuda_rs_elf_info_parse_fn(ptr::null(), 4, 0, ptr::null_mut(), 0, &mut summary),
            0
        );
        assert_eq!(
            gcl_cuda_rs_elf_info_parse_fn(ptr::null(), 0, 0, ptr::null_mut(), 0, ptr::null_mut()),
            0
        );
        let mut p = GclKernelParam::default();
        assert_eq!(
            gcl_cuda_rs_elf_info_parse_fn(ptr::null(), 0, 10, &mut p, 1, &mut summary),
            1
        );
        assert_eq!(summary.lmem_bytes, 32);
        assert_eq!(summary.barriers, 1);

        assert_eq!(
            gcl_cuda_rs_elf_info_apply_mod(ptr::null(), 1, ptr::null(), 0, 24, 1, 0, &mut summary),
            0
        );
        assert_eq!(
            gcl_cuda_rs_elf_info_apply_mod(
                ptr::null(),
                0,
                ptr::null(),
                0,
                24,
                1,
                0,
                ptr::null_mut()
            ),
            0
        );

        assert_eq!(
            gcl_cuda_rs_qmd_apply_prefetch(ptr::null_mut(), 64, 0x100, 256),
            0
        );
        let mut short_qmd = [0u32; 63];
        assert_eq!(
            gcl_cuda_rs_qmd_apply_prefetch(short_qmd.as_mut_ptr(), 63, 0x100, 256),
            0
        );
        let mut qmd = [0u32; 64];
        assert_eq!(
            gcl_cuda_rs_qmd_apply_prefetch(qmd.as_mut_ptr(), 64, 0x100, 256),
            1
        );
        assert_eq!(qmd[8], 1);
        assert_eq!(qmd[51], 1 << 9);

        assert_eq!(
            gcl_cuda_rs_pb_emit_sem_execute(ptr::null_mut(), 6, 0x1000, 1, 1),
            0
        );
        assert_eq!(
            gcl_cuda_rs_pb_emit_w32_batch(
                ptr::null_mut(),
                12,
                ptr::null(),
                ptr::null(),
                1,
                1,
                0x1000,
                1
            ),
            0
        );
        assert_eq!(
            gcl_cuda_rs_pb_emit_pcas2_launch(ptr::null_mut(), 10, 0x1000, 0x2000, 1, 1),
            0
        );

        use super::fatbin::{Elf64SectionInfo, FatbinHeader, FatbinRecordInfo};
        use super::graph_dag::{DagNodeDesc, DagScheduleStats};

        assert_eq!(gcl_cuda_rs_fatbin_detect(ptr::null(), 4), 0);
        let mut target_ptr = 0u64;
        assert_eq!(
            gcl_cuda_rs_fatbin_wrapper_target(ptr::null(), 16, &mut target_ptr),
            0
        );
        assert_eq!(
            gcl_cuda_rs_fatbin_wrapper_target(ptr::null(), 0, ptr::null_mut()),
            0
        );
        let mut fb_hdr = FatbinHeader::default();
        assert_eq!(gcl_cuda_rs_fatbin_parse_header(ptr::null(), 16, &mut fb_hdr), 0);
        assert_eq!(
            gcl_cuda_rs_fatbin_parse_header(ptr::null(), 0, ptr::null_mut()),
            0
        );
        let mut fb_rec = FatbinRecordInfo::default();
        assert_eq!(
            gcl_cuda_rs_fatbin_select_cubin(ptr::null(), 16, 86, &mut fb_rec),
            0
        );
        assert_eq!(
            gcl_cuda_rs_fatbin_select_cubin(ptr::null(), 0, 86, ptr::null_mut()),
            0
        );
        assert_eq!(
            gcl_cuda_rs_fatbin_probe_lazy(ptr::null(), 16, 86, &mut fb_rec),
            0
        );
        assert_eq!(
            gcl_cuda_rs_fatbin_probe_lazy(ptr::null(), 0, 86, ptr::null_mut()),
            0
        );
        assert_eq!(gcl_cuda_rs_fatbin_fnv1a64(ptr::null(), 4, 0), 0);
        assert_eq!(gcl_cuda_rs_fatbin_fnv1a64_cstr(ptr::null(), 4), 0);

        let mut sec = Elf64SectionInfo::default();
        assert_eq!(
            gcl_cuda_rs_elf64_find_section(ptr::null(), 64, b".text".as_ptr(), 5, &mut sec),
            0
        );
        assert_eq!(
            gcl_cuda_rs_elf64_find_section(b"x".as_ptr(), 1, ptr::null(), 5, &mut sec),
            0
        );
        assert_eq!(
            gcl_cuda_rs_elf64_find_section(ptr::null(), 0, ptr::null(), 0, ptr::null_mut()),
            0
        );

        let mut raw_dag = 0u64;
        let mut dag_desc = DagNodeDesc::new_valid();
        assert_eq!(gcl_cuda_rs_dag_pack(ptr::null(), &mut raw_dag), 0);
        assert_eq!(gcl_cuda_rs_dag_pack(&dag_desc, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_dag_pack(&dag_desc, &mut raw_dag), 1);
        assert_eq!(gcl_cuda_rs_dag_unpack(raw_dag, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_dag_validate(ptr::null()), 0);
        assert_eq!(gcl_cuda_rs_dag_validate(&dag_desc), 1);
        assert_eq!(gcl_cuda_rs_dag_validate_raw(raw_dag), 1);
        assert_eq!(gcl_cuda_rs_dag_validate_raw(1u64 << 60), 0);
        dag_desc.sem_slot = 16;
        assert_eq!(gcl_cuda_rs_dag_pack(&dag_desc, &mut raw_dag), 0);

        let mut stats = DagScheduleStats::default();
        assert_eq!(
            gcl_cuda_rs_dag_schedule_run(
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                2,
                0,
                0,
                &mut stats
            ),
            0
        );
        assert_eq!(
            gcl_cuda_rs_dag_schedule_run(
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                0,
                0,
                0,
                ptr::null_mut()
            ),
            0
        );

        use super::ring_sched::{
            UmBatchAlloc, UmCommitOut, UmEligibility, UmPrecond, UmRingState, UmTagStep,
        };
        use super::xfer_plan::{
            D2hAsyncPlanIn, D2hAsyncPlanOut, D2hPlanIn, D2hPlanOut, H2dAsyncPlanIn,
            H2dAsyncPlanOut, H2dPlanIn, H2dPlanOut, PeerPlanIn, PeerPlanOut, XFER_OP_STAGE_D2H,
        };

        let mut ring_st = UmRingState::default();
        let pre = UmPrecond::default();
        let mut elig = UmEligibility::default();
        assert_eq!(
            gcl_cuda_rs_ring_check_eligible(ptr::null(), ptr::null(), 0, &mut elig),
            0
        );
        assert_eq!(
            gcl_cuda_rs_ring_check_eligible(&pre, ptr::null(), 0, ptr::null_mut()),
            0
        );
        let mut alloc = UmBatchAlloc::default();
        assert_eq!(
            gcl_cuda_rs_ring_prepare_batch(ptr::null_mut(), 1, 0, 0, 0, 1, 0, &mut alloc),
            0
        );
        assert_eq!(
            gcl_cuda_rs_ring_prepare_batch(&mut ring_st, 1, 0, 0, 0, 1, 0, ptr::null_mut()),
            0
        );
        let mut step = UmTagStep::default();
        assert_eq!(gcl_cuda_rs_ring_step_tag(ptr::null_mut(), 0, 0, &mut step), 0);
        assert_eq!(
            gcl_cuda_rs_ring_step_tag(&mut ring_st, 0, 0, ptr::null_mut()),
            0
        );
        let mut commit = UmCommitOut::default();
        assert_eq!(
            gcl_cuda_rs_ring_commit_batch(ptr::null_mut(), 0, 0, 1, 1, ptr::null(), 0, &mut commit),
            0
        );
        assert_eq!(
            gcl_cuda_rs_ring_commit_batch(&mut ring_st, 0, 0, 1, 1, ptr::null(), 0, ptr::null_mut()),
            0
        );
        let mut eslot = 0u32;
        let mut ewt = 0u32;
        assert_eq!(
            gcl_cuda_rs_ring_alloc_ext_cb(ptr::null_mut(), &mut eslot, &mut ewt),
            0
        );
        assert_eq!(
            gcl_cuda_rs_ring_alloc_ext_cb(&mut ring_st, ptr::null_mut(), &mut ewt),
            0
        );
        assert_eq!(
            gcl_cuda_rs_ring_alloc_ext_cb(&mut ring_st, &mut eslot, ptr::null_mut()),
            0
        );

        let h2d_in = H2dPlanIn::default();
        let mut h2d_out = H2dPlanOut::default();
        assert_eq!(gcl_cuda_rs_xfer_plan_h2d(ptr::null(), &mut h2d_out), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_h2d(&h2d_in, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_h2d(&h2d_in, &mut h2d_out), 1);

        let d2h_in = D2hPlanIn::default();
        let mut d2h_out = D2hPlanOut::default();
        assert_eq!(gcl_cuda_rs_xfer_plan_d2h(ptr::null(), &mut d2h_out), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_d2h(&d2h_in, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_d2h(&d2h_in, &mut d2h_out), 1);

        let h2da_in = H2dAsyncPlanIn::default();
        let mut h2da_out = H2dAsyncPlanOut::default();
        assert_eq!(gcl_cuda_rs_xfer_plan_h2d_async(ptr::null(), &mut h2da_out), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_h2d_async(&h2da_in, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_h2d_async(&h2da_in, &mut h2da_out), 1);

        let d2ha_in = D2hAsyncPlanIn::default();
        let mut d2ha_out = D2hAsyncPlanOut::default();
        assert_eq!(gcl_cuda_rs_xfer_plan_d2h_async(ptr::null(), &mut d2ha_out), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_d2h_async(&d2ha_in, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_d2h_async(&d2ha_in, &mut d2ha_out), 1);

        let peer_in = PeerPlanIn::default();
        let mut peer_out = PeerPlanOut::default();
        assert_eq!(gcl_cuda_rs_xfer_plan_peer(ptr::null(), &mut peer_out), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_peer(&peer_in, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_xfer_plan_peer(&peer_in, &mut peer_out), 1);

        assert_eq!(
            gcl_cuda_rs_xfer_plan_peer_leg(0, 0, 64, 0, 0, 0),
            XFER_OP_STAGE_D2H
        );

        use super::graph_exec::{
            GraphActionSummary, GraphInstPlanIn, GraphInstPlanOut, GraphLaunchPathIn,
            GraphLaunchPathOut, GraphNodeMeta, GraphReplayRunPlan, GraphTopoResult,
            ACTION_CLASS_KERNEL, TOPO_OK,
        };

        assert_eq!(gcl_cuda_rs_graph_classify_action(0), ACTION_CLASS_KERNEL);
        let mut gsum = GraphActionSummary::default();
        assert_eq!(gcl_cuda_rs_graph_summarize_actions(ptr::null(), 4, &mut gsum), 0);
        assert_eq!(gcl_cuda_rs_graph_summarize_actions(ptr::null(), 0, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_graph_summarize_actions(ptr::null(), 0, &mut gsum), 1);

        let ginst_in = GraphInstPlanIn::default();
        let mut ginst_out = GraphInstPlanOut::default();
        assert_eq!(gcl_cuda_rs_graph_plan_instantiate(ptr::null(), &mut ginst_out), 0);
        assert_eq!(gcl_cuda_rs_graph_plan_instantiate(&ginst_in, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_graph_plan_instantiate(&ginst_in, &mut ginst_out), 1);

        let glp_in = GraphLaunchPathIn::default();
        let mut glp_out = GraphLaunchPathOut::default();
        assert_eq!(gcl_cuda_rs_graph_plan_launch_path(ptr::null(), &mut glp_out), 0);
        assert_eq!(gcl_cuda_rs_graph_plan_launch_path(&glp_in, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_graph_plan_launch_path(&glp_in, &mut glp_out), 1);

        let mut topo_res = GraphTopoResult::default();
        let mut topo_ord = [0u32; 4];
        assert_eq!(
            gcl_cuda_rs_graph_topo_sort(
                2,
                ptr::null(),
                1,
                topo_ord.as_mut_ptr(),
                4,
                ptr::null_mut(),
                0,
                &mut topo_res
            ),
            0
        );
        assert_eq!(
            gcl_cuda_rs_graph_topo_sort(
                0,
                ptr::null(),
                0,
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                0,
                ptr::null_mut()
            ),
            0
        );
        assert_eq!(
            gcl_cuda_rs_graph_topo_sort(
                0,
                ptr::null(),
                0,
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                0,
                &mut topo_res
            ),
            1
        );
        assert_eq!(topo_res.status, TOPO_OK);

        let gmeta = GraphNodeMeta::default();
        let mut rplan = GraphReplayRunPlan::default();
        assert_eq!(
            gcl_cuda_rs_graph_plan_replay_run(ptr::null(), 1, 0, 1, 64, 0, &mut rplan),
            0
        );
        assert_eq!(
            gcl_cuda_rs_graph_plan_replay_run(&gmeta, 1, 0, 1, 64, 0, ptr::null_mut()),
            0
        );
        assert_eq!(
            gcl_cuda_rs_graph_plan_replay_run(&gmeta, 1, 0, 1, 64, 0, &mut rplan),
            1
        );
    
        // Stage 4 & Stage 5 FFI safety checks (dev_arch, export_tbl, vmm_pool)
        assert_eq!(gcl_cuda_rs_mem_info_headroom(0), 0);
        assert_eq!(gcl_cuda_rs_mem_info_headroom(24 * 1024 * 1024 * 1024), 512 * 1024 * 1024);
        assert_eq!(gcl_cuda_rs_copy_sass_supported(0x1720_00A1), 1);
        assert_eq!(gcl_cuda_rs_copy_sass_supported(0x1900_00A1), 0);
        assert_eq!(gcl_cuda_rs_code_arena_chunks(24 * 1024 * 1024 * 1024), 64);
        assert_eq!(gcl_cuda_rs_code_arena_chunks(4 * 1024 * 1024 * 1024), 32);
        assert_eq!(gcl_cuda_rs_code_arena_chunks(2 * 1024 * 1024 * 1024), 16);

        assert_eq!(
            gcl_cuda_rs_export_table_lookup(ptr::null()),
            super::export_tbl::ET_ID_UNKNOWN
        );
        assert_eq!(
            gcl_cuda_rs_export_table_lookup(super::export_tbl::UUID_6E16.as_ptr()),
            super::export_tbl::ET_ID_6E16
        );
        assert_eq!(gcl_cuda_rs_cb_align(0), 0);
        assert_eq!(gcl_cuda_rs_cb_align(300), 512);

        assert_eq!(gcl_cuda_rs_vmm_granularity(0), super::vmm_pool::VMM_GRANULARITY);
        assert_eq!(gcl_cuda_rs_vmm_granularity(99), 0);
        assert_eq!(
            gcl_cuda_rs_vmm_validate_reserve(super::vmm_pool::VMM_GRANULARITY, 0, 0, 0),
            super::vmm_pool::CUDA_SUCCESS
        );
        assert_eq!(
            gcl_cuda_rs_vmm_validate_reserve(0, 0, 0, 0),
            super::vmm_pool::CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            gcl_cuda_rs_vmm_validate_map(0, super::vmm_pool::VMM_GRANULARITY, 0, super::vmm_pool::VMM_GRANULARITY, 0x80_0000_0000, super::vmm_pool::VMM_GRANULARITY),
            super::vmm_pool::CUDA_ERROR_INVALID_VALUE
        );
        assert_eq!(
            gcl_cuda_rs_vmm_validate_unmap(0, super::vmm_pool::VMM_GRANULARITY, 0x80_0000_0000, super::vmm_pool::VMM_GRANULARITY),
            super::vmm_pool::CUDA_ERROR_INVALID_VALUE
        );

        // Priority 2 & Priority 3 FFI safety checks (elf_info + mem_ops)
        assert_eq!(gcl_cuda_rs_elf64_image_extent(ptr::null(), 64), 0);
        assert_eq!(gcl_cuda_rs_elf64_image_extent(b"nope".as_ptr(), 4), 0);
        unsafe {
            assert_eq!(
                gcl_cuda_rs_patch_cb4_relocs(
                    ptr::null(),
                    16,
                    16,
                    0,
                    ptr::null(),
                    24,
                    24,
                    ptr::null(),
                    8,
                    ptr::null_mut(),
                    8,
                    None,
                    ptr::null_mut(),
                ),
                0
            );
        }
        assert_eq!(gcl_cuda_rs_array_bpe(0x20), 4);
        assert_eq!(gcl_cuda_rs_array_bpe(0x10), 2);
        assert_eq!(gcl_cuda_rs_array_bpe(0x01), 1);
        assert_eq!(
            gcl_cuda_rs_plan_d2d_2d_overlap(0x1000, 0x1000, 64, 64, 32, 4),
            super::mem_ops::D2D_2D_NOOP
        );
        let mut contig = 0i32;
        let mut total_elems = 0u64;
        assert_eq!(
            gcl_cuda_rs_plan_memset2d(0x1000, 64, 64, 4, 1, ptr::null_mut(), &mut total_elems),
            0
        );
        assert_eq!(
            gcl_cuda_rs_plan_memset2d(0x1000, 64, 64, 4, 1, &mut contig, ptr::null_mut()),
            0
        );
        assert_eq!(
            gcl_cuda_rs_plan_memset2d(0x1000, 64, 64, 4, 1, &mut contig, &mut total_elems),
            1
        );
        assert_eq!(contig, 1);
        assert_eq!(total_elems, 256);
        assert_eq!(
            gcl_cuda_rs_plan_memset_doubling(4096, 1, 65536, 4096, ptr::null_mut(), 4),
            0
        );
        let mut msteps = [super::mem_ops::GclMemsetStep::default(); 8];
        assert_eq!(
            gcl_cuda_rs_plan_memset_doubling(4096, 1, 65536, 4096, msteps.as_mut_ptr(), 8),
            1
        );

        // Built-in telemetry profiler FFI safety & roundtrip
        {
            let _prof_guard = super::prof::TEST_PROF_LOCK.lock();
            gcl_cuda_rs_prof_reset();
            assert_eq!(gcl_cuda_rs_prof_snapshot(ptr::null_mut()), 0);
            gcl_cuda_rs_prof_inc(super::prof::GCL_PROF_KERNEL_LAUNCHES, 3);
            gcl_cuda_rs_prof_inc(super::prof::GCL_PROF_SYNC_WAITS, 7);
            gcl_cuda_rs_prof_inc(99, 5);
            let mut psnap = super::prof::GclProfSnapshot::default();
            assert_eq!(gcl_cuda_rs_prof_snapshot(&mut psnap), 1);
            assert_eq!(psnap.kernel_launches, 3);
            assert_eq!(psnap.sync_waits, 7);
            gcl_cuda_rs_prof_reset();
            assert_eq!(gcl_cuda_rs_prof_snapshot(&mut psnap), 1);
            assert_eq!(psnap, super::prof::GclProfSnapshot::default());
        }
    }
}
