//! Opt-in integration test. Run only on an idle, explicitly selected test GPU.
use gpu_compute_lab::{
    ComputeQueue,
    cuda::{Mode, Queue},
    input, reference,
};
use std::ffi::CString;

#[test]
#[ignore = "needs GCL_REQUIRE_PCI and GCL_CUDA_INDEX on an idle GPU"]
fn two_contexts_custom_ptx_and_recapture() {
    assert!(!std::env::var("GCL_REQUIRE_PCI").unwrap().is_empty());
    let i = std::env::var("GCL_CUDA_INDEX")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let words = 257;
    let mut a = Queue::new(i, words, Mode::Direct).unwrap();
    // Valid PTX module with a missing entry must unwind the partial context.
    let wrong =
        CString::new(include_str!("../src/step.ptx").replace(".entry step(", ".entry other("))
            .unwrap();
    // SAFETY: same checked kernel ABI. Missing symbol is never launched.
    let rejected = unsafe { Queue::with_ptx(i, words, Mode::Graph, &wrong) };
    assert!(matches!(rejected,Err(ref e) if e.contains("cuModuleGetFunction")));

    let code = include_str!("../src/step.ptx").replace("xor.b32 x, x, idx;", "add.u32 x, x, idx;");
    let alt = CString::new(code).unwrap();
    // SAFETY: changes arithmetic only, preserving memory bounds and signature.
    let mut b = unsafe { Queue::with_ptx(i, words, Mode::Graph, &alt) }.unwrap();
    for k in [1, 7, 7, 2, 1] {
        let mut x = input(words, k);
        let mut y = x.clone();
        let mut expected_a = x.clone();
        let mut expected_b = x.clone();
        reference(&mut expected_a, k);
        for (j, v) in expected_b.iter_mut().enumerate() {
            for _ in 0..k {
                *v = v
                    .wrapping_mul(1664525)
                    .wrapping_add(1013904223)
                    .wrapping_add(j as u32);
            }
        }
        b.execute(&mut y, k).unwrap();
        a.execute(&mut x, k).unwrap();
        assert_eq!(x, expected_a);
        assert_eq!(y, expected_b);
        assert_ne!(x, y);
    }
    drop(a);
    let mut z = input(words, 1);
    b.execute(&mut z, 1).unwrap();
    assert_eq!(z[0], 1015568748);
}
