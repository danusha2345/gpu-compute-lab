use super::*;

struct Stub {
    ip: Ip,
    va: (u64, u64),
    opens: usize,
    runs: usize,
    closes: usize,
    timeout: bool,
    corrupt: bool,
    cleanup_error: bool,
}

impl Default for Stub {
    fn default() -> Self {
        Self {
            ip: Ip {
                major: 5,
                minor: 0,
                discovery: 0x05_02_01,
                start_alignment: 256,
                size_alignment: 4,
                rings: 1,
                capabilities: 0,
            },
            va: (0x10_0000, 0x80_0000),
            opens: 0,
            runs: 0,
            closes: 0,
            timeout: false,
            corrupt: false,
            cleanup_error: false,
        }
    }
}

impl Device for Stub {
    fn query(&self) -> Result<(u32, u32, Ip)> {
        Ok((3, 60, self.ip))
    }
    fn allocate(&mut self) -> Result<(u64, u64)> {
        self.opens += 1;
        Ok(self.va)
    }
    fn roundtrip(&mut self, host: &mut [u32], words: u32) -> Result<()> {
        assert!(words > 0 && (words as usize) < host.len());
        let wave = self.runs;
        self.runs += 1;
        api::check_fence(0, u32::from(!self.timeout))?;
        // Model the final GTT readback. The SDMA packet tests separately
        // interpret the contents of the IB in CPU-owned memory.
        let expected = crate::transfer::Wave::new(wave).expected;
        let dst = 16384 / 4;
        host[dst..dst + expected.len()].copy_from_slice(&expected);
        if self.corrupt {
            host[dst] ^= 1;
        }
        Ok(())
    }
    fn close(&mut self) -> Result<()> {
        self.closes += 1;
        if self.cleanup_error {
            return Err("close failed".into());
        }
        Ok(())
    }
}

#[test]
fn restricts_driver_and_render_nodes() {
    assert_eq!(render_minor("renderD128"), Some(128));
    for name in [
        "card0",
        "renderD127",
        "renderD256",
        "renderD0128",
        "renderD128/..",
    ] {
        assert_eq!(render_minor(name), None);
    }
    check_binding("0x1002\n", "amdgpu", Some("0\n")).unwrap();
    assert!(check_binding("0x1002", "radeon", None).is_err());
    assert!(check_binding("0x10de", "amdgpu", None).is_err());
    assert!(check_binding("0x1002", "amdgpu", Some("1")).is_err());
    assert!(check_binding("0x1002", "amdgpu", Some("")).is_err());
}

#[test]
fn probe_never_allocates_or_submits() {
    let mut d = Stub::default();
    assert_eq!(d.ip.version(), (5, 2));
    d.ip.rings = 0;
    assert!(execute(&mut d, false).unwrap().contains("submissions=0"));
    assert_eq!((d.opens, d.runs, d.closes), (0, 0, 1));
}

#[test]
fn rejects_unsupported_ip_ring_and_alignment_before_allocation() {
    let ip = Stub::default().ip;
    for ip in [
        Ip { rings: 2, ..ip },
        Ip {
            discovery: 0x05_01_00,
            ..ip
        },
        Ip { major: 6, ..ip },
        Ip {
            start_alignment: 0,
            ..ip
        },
        Ip {
            size_alignment: 3,
            ..ip
        },
    ] {
        let mut d = Stub {
            ip,
            ..Stub::default()
        };
        assert!(execute(&mut d, true).is_err());
        assert_eq!((d.opens, d.runs, d.closes), (0, 0, 1));
    }
}

#[test]
fn invalid_addresses_fail_before_submission() {
    for va in [
        (0, 0x10_0000),
        (0x20_0000, 0x20_1000),
        (4097, 0x50_0000),
        (4096, u64::MAX),
    ] {
        let mut d = Stub {
            va,
            ..Stub::default()
        };
        assert!(execute(&mut d, true).is_err());
        assert_eq!((d.opens, d.runs, d.closes), (1, 0, 1));
    }
}

#[test]
fn stops_after_first_timeout_or_guard_mismatch() {
    assert!(api::check_fence(-5, 1).is_err());
    for timeout in [false, true] {
        let mut d = Stub {
            timeout,
            corrupt: !timeout,
            cleanup_error: true,
            ..Stub::default()
        };
        let msg = execute(&mut d, true).unwrap_err();
        assert!(msg.contains(if timeout { "timed out" } else { "readback" }));
        assert!(msg.contains("close failed"));
        assert_eq!((d.opens, d.runs, d.closes), (1, 1, 1));
    }
}

#[test]
fn requires_complete_waves_and_successful_teardown() {
    for cleanup_error in [false, true] {
        let mut d = Stub {
            cleanup_error,
            ..Stub::default()
        };
        assert_eq!(execute(&mut d, true).is_err(), cleanup_error);
        assert_eq!((d.opens, d.runs, d.closes), (1, plan::WAVES, 1));
    }
}
