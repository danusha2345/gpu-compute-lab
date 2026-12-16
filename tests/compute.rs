use gpu_compute_lab::{
    cuda::{Mode, Queue},
    input, reference, validate,
};

#[test]
fn reference_known_values_and_wrap() {
    let mut data = [0, 1, u32::MAX];
    reference(&mut data, 1);
    assert_eq!(data, [1013904223, 1015568748 ^ 1, 1012239698 ^ 2]);
}
#[test]
fn composition() {
    let mut data = input(257, 4);
    let mut split = data.clone();
    reference(&mut data, 33);
    reference(&mut split, 17);
    reference(&mut split, 16);
    assert_eq!(data, split);
}
#[test]
fn no_empty_or_partial_success() {
    assert!(validate(&[], &[]).is_err());
    assert!(validate(&[0], &[0, 1]).is_err());
    assert!(validate(&[0, 1], &[0, 2]).unwrap_err().contains("word 1"));
}
#[test]
fn reject_sizes_before_ffi() {
    for n in [0, 16_777_217, usize::MAX] {
        assert!(Queue::new(0, n, Mode::Direct).is_err());
    }
}

#[test]
fn cli_rejects_invalid_requests() {
    for args in [
        &["check", "unknown", "0"][..],
        &["compare", "0", "1", "1", "0"],
        &["check", "cuda", "-1"],
        &[],
    ] {
        let run = std::process::Command::new(env!("CARGO_BIN_EXE_gcl"))
            .args(args)
            .output()
            .unwrap();
        assert!(!run.status.success());
        assert!(run.stdout.is_empty());
    }
}
