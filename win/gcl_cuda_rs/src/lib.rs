#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod cond_graph;
pub mod dev_arch;
pub mod elf_info;
pub mod fatbin;
pub mod ffi;
pub mod buf_index;
pub mod graph_dag;
pub mod graph_fuse;
pub mod lz4;
pub mod mem_ops;
pub mod pushbuf;
pub mod qmd_v3;
pub mod tex_desc;
pub mod um_qmd;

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
    }
}
