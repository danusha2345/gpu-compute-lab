//! Opt-in integration test. Run only on an idle, explicitly selected test GPU.
use gpu_compute_lab::{
    ComputeQueue,
    cuda::{Mode, Queue},
    input, reference,
};
use std::ffi::CString;

#[test]
#[ignore = "needs GCL_REQUIRE_PCI and GCL_CUDA_INDEX on an idle GPU"]
fn vmm_write_only_remap_and_failed_views() {
    use gpu_compute_lab::cuda::vmm::with_pool;
    let index = std::env::var("GCL_CUDA_INDEX").unwrap().parse().unwrap();
    let err = with_pool(index, |p| {
        assert!(p.map(2, |_| Ok(())).is_err());
        let refused = p.map(0, |m| m.read().map(|_| ())).unwrap_err();
        assert!(refused.contains("uninitialized"));
        assert!(p.map(1, |m| m.fill(9)).is_err());
        Ok(())
    })
    .unwrap_err();
    assert_eq!(err, "VMM callback discarded a failed mapping");
    let err = with_pool(index, |p| p.map(0, |m| m.upload(&[1, 2, 3]))).unwrap_err();
    assert!(err.starts_with("VMM upload expected") && !err.contains("cleanup"));
    with_pool(index, |p| {
        let mut expected = input(p.words(), 0xabcd);
        p.map(0, |m| {
            m.upload(&expected)?;
            m.dispatch(5)
        })?;
        p.map(1, |m| m.fill(0xfeed))?;
        reference(&mut expected, 5);
        p.map(0, |m| m.verify(&expected))?;
        p.map(1, |m| {
            assert!(m.read()?.iter().all(|v| *v == 0xfeed));
            Ok(())
        })
    })
    .unwrap();
}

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
