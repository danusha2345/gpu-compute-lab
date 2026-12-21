#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod cond_graph;
pub mod ffi;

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
}