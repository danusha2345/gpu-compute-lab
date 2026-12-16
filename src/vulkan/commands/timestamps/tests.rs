use super::{Clock, GpuTiming, MAX_MARKS};

#[test]
fn queue_support_and_counter_width_are_checked() {
    for (bits, period) in [
        (0, 1.),
        (35, 1.),
        (65, 1.),
        (64, 0.),
        (64, -1.),
        (64, f32::NAN),
        (36, f32::INFINITY),
    ] {
        assert!(Clock::new(bits, period).is_err());
    }
    for bits in [36, 48, 64] {
        let clock = Clock::new(bits, 2.).unwrap();
        let m = u64::MAX >> (64 - bits);
        // One wrap in the upload interval. Ignore unused counter bits.
        let got = clock.decode(&[m - 1, 1, 6, 9]).unwrap();
        assert_eq!(
            got,
            GpuTiming {
                upload_ns: 6,
                compute_ns: 10,
                download_ns: 6,
                total_ns: 22
            }
        );
        assert_eq!(clock.decode(&[u64::MAX - 1, 1, 6, 9]).unwrap(), got);
    }
}

#[test]
fn every_batch_phase_contributes_and_fractional_ticks_are_conserved() {
    let clock = Clock::new(64, 0.5).unwrap();
    let got = clock.decode(&[0, 1, 4, 8, 10, 15, 17]).unwrap();
    assert_eq!(
        got,
        GpuTiming {
            upload_ns: 2,
            compute_ns: 4,
            download_ns: 3,
            total_ns: 9
        }
    );
    let marks = std::array::from_fn::<_, MAX_MARKS, _>(|i| i as u64 * 4);
    assert_eq!(
        clock.decode(&marks).unwrap(),
        GpuTiming {
            upload_ns: 16,
            compute_ns: 16,
            download_ns: 16,
            total_ns: 48
        }
    );
    for n in [0, 1, 3, 5, MAX_MARKS + 3] {
        assert!(clock.decode(&vec![0; n]).is_err());
    }
    assert!(
        Clock::new(64, 4.)
            .unwrap()
            .decode(&[0, 1, 2, u64::MAX])
            .is_err()
    );
}

#[test]
#[ignore = "requires a CPU Vulkan ICD with timestamp support"]
fn software_toggle_replay_rebatch_and_discard() {
    use crate::vulkan::{
        Queue,
        commands::{Flight, WAIT_NS},
    };
    let mut queue = Queue::software(257).unwrap();
    let index = queue.index;
    let e = queue.engine.as_mut().unwrap();
    let mut f = Flight::new(&e.ctx, &e.commands, &e.buffers.table, 257, 8).unwrap();
    let c = &mut e.commands;
    let q = e.ctx.queue;
    // This test directly owns a slot. Retain its shared engine on any
    // unexpected panic until every pending submission has been confirmed.
    c.pending = true;
    for (enabled, count, recordings) in [
        (false, 2, 1),
        (true, 2, 2),
        (true, 2, 2),
        (true, 1, 3),
        (true, 8, 4),
        (false, 8, 5),
        (false, 8, 5),
        (true, 8, 6),
    ] {
        f.set_timing(enabled).unwrap();
        let mut jobs: Vec<_> = (0..count).map(|i| crate::input(257, i)).collect();
        let mut expected = jobs.clone();
        f.submit(c, q, index, &jobs, 2).unwrap();
        assert_eq!(c.recordings, recordings);
        assert_eq!(f.timing(), None);
        assert!(f.set_timing(!enabled).is_err());
        assert!(f.wait(WAIT_NS).unwrap());
        assert!(f.set_timing(!enabled).is_err());
        assert_eq!(f.timing(), None);
        f.read(&mut jobs).unwrap();
        for job in &mut expected {
            crate::reference(job, 2);
        }
        assert_eq!(jobs, expected);
        assert_eq!(f.timing().is_some(), enabled);
        if let Some(t) = f.timing() {
            assert_eq!(t.total_ns, t.upload_ns + t.compute_ns + t.download_ns);
            assert!(t.total_ns > 0);
        }
    }
    f.submit(c, q, index, &[crate::input(257, 77)], 1).unwrap();
    assert!(f.wait(WAIT_NS).unwrap());
    f.discard().unwrap();
    assert_eq!(f.timing(), None);
    c.pending = false;
}
