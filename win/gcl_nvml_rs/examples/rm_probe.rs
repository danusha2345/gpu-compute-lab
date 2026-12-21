//! Pure-Rust live GSP-RM control probe (zero external dependencies).
use std::ffi::c_void;

type FnCuInit = unsafe extern "C" fn(u32) -> i32;
type FnCuDeviceGet = unsafe extern "C" fn(*mut i32, i32) -> i32;
type FnCuCtxCreate = unsafe extern "C" fn(*mut *mut c_void, u32, i32) -> i32;
type FnCuCtxDestroy = unsafe extern "C" fn(*mut c_void) -> i32;
type FnGclRmControlEx = unsafe extern "C" fn(i32, u32, *mut u8, u32, *mut u32, *mut u32) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

unsafe fn proc<T>(h: *mut c_void, sym: &[u8]) -> T {
    let p = unsafe { GetProcAddress(h, sym.as_ptr()) };
    assert!(!p.is_null(), "missing symbol {}", String::from_utf8_lossy(sym));
    unsafe { core::mem::transmute_copy(&p) }
}

fn rd32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}

fn fmt_dq(dq: u32) -> String {
    format!(
        "cmd={}/{} msg={}/{}",
        dq & 0xFF,
        (dq >> 8) & 0xFF,
        (dq >> 16) & 0xFF,
        (dq >> 24) & 0xFF
    )
}

fn sweep(rm: FnGclRmControlEx, buf: &mut [u8], name: &str, cmd: u32, lo: u32, hi: u32) {
    for sz in (lo..=hi).step_by(4) {
        buf[..sz as usize].fill(0);
        let mut nv = 0xdead_beefu32;
        let mut out_len = 0u32;
        let rc = unsafe { rm(0, cmd, buf.as_mut_ptr(), sz, &mut nv, &mut out_len) };
        if rc != 0 {
            println!("{name} 0x{cmd:08x} sz={sz} rc={rc} last_rx_fn={nv} (0x{nv:08x}) {}", fmt_dq(out_len));
            return;
        }
        if nv != 0x3a {
            let w0 = if sz >= 4 { rd32(buf, 0) } else { 0 };
            let w1 = if sz >= 8 { rd32(buf, 4) } else { 0 };
            let w2 = if sz >= 12 { rd32(buf, 8) } else { 0 };
            println!("{name} 0x{cmd:08x} sz={sz} -> nv=0x{nv:08x} out={out_len} w0=0x{w0:08x} w1=0x{w1:08x} w2=0x{w2:08x}");
            return;
        }
    }
    println!("{name} 0x{cmd:08x} no match in [{lo}..{hi}]");
}

fn main() {
    let dll = unsafe { LoadLibraryA(b"E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvcuda.dll\0".as_ptr()) };
    assert!(!dll.is_null(), "LoadLibraryA(nvcuda.dll) failed");
    unsafe {
        let cu_init: FnCuInit = proc(dll, b"cuInit\0");
        let cu_dev_get: FnCuDeviceGet = proc(dll, b"cuDeviceGet\0");
        let cu_ctx_create: FnCuCtxCreate = proc(dll, b"cuCtxCreate_v2\0");
        let cu_ctx_destroy: FnCuCtxDestroy = proc(dll, b"cuCtxDestroy_v2\0");
        let rm: FnGclRmControlEx = proc(dll, b"gclRmControlEx\0");

        let r0 = cu_init(0);
        assert_eq!(r0, 0, "cuInit failed: {r0}");
        let mut dev = 0i32;
        assert_eq!(cu_dev_get(&mut dev, 0), 0, "cuDeviceGet failed");
        let mut ctx: *mut c_void = core::ptr::null_mut();
        assert_eq!(cu_ctx_create(&mut ctx, 0, dev), 0, "cuCtxCreate_v2 failed");

        let mut buf = vec![0u8; 90_112];

        // --- Single-frame probes FIRST ---
        // 1. Live voltage (0x2080b201 / 0x2080b202)
        buf[..1676].fill(0);
        let (mut nv, mut out_len) = (0xdead_beefu32, 0u32);
        let rc = rm(0, 0x2080_b201, buf.as_mut_ptr(), 1676, &mut nv, &mut out_len);
        let vmask = rd32(&buf, 4);
        println!("VOLT_INFO 0x2080b201(1676) rc={rc} nv=0x{nv:08x} out={out_len} mask=0x{vmask:x}");
        if rc == 0 && nv == 0 && vmask != 0 {
            buf[..2208].fill(0);
            buf[0..4].copy_from_slice(&0xffu32.to_le_bytes());
            buf[4..8].copy_from_slice(&vmask.to_le_bytes());
            let (mut nv2, mut out2) = (0xdead_beefu32, 0u32);
            let rc2 = rm(0, 0x2080_b202, buf.as_mut_ptr(), 2208, &mut nv2, &mut out2);
            let uv = rd32(&buf, 0x24);
            println!("VOLT_STAT 0x2080b202(2208) rc={rc2} nv=0x{nv2:08x} out={out2} rail0_uv={uv} ({} mV)", uv / 1000);
        }

        // 2. P-state getter sweep
        sweep(rm, &mut buf, "PSTATE_2068", 0x2080_2068, 4, 32);
        sweep(rm, &mut buf, "PSTATE_A009", 0x2080_a009, 4, 32);
        sweep(rm, &mut buf, "PERF_2069",   0x2080_2069, 4, 32);
        sweep(rm, &mut buf, "PERF_A060",   0x2080_a060, 4, 64);
        sweep(rm, &mut buf, "PERF_A069",   0x2080_a069, 4, 64);
        sweep(rm, &mut buf, "PERF_A080",   0x2080_a080, 4, 96);

        // 3. Thermal thresholds (0x20808546) & thermal policy (0x2080852a / 0x2080852c)
        for &(id, lbl) in &[(0x0au8, "SHUTDOWN?"), (0x0cu8, "GPUMAX?"), (0x0du8, "SLOWDOWN?"), (0x16u8, "SHUTDOWN_ALT?")] {
            buf[..24].fill(0);
            buf[0] = id;
            let (mut nv3, mut out3) = (0xdead_beefu32, 0u32);
            let rc3 = rm(0, 0x2080_8546, buf.as_mut_ptr(), 24, &mut nv3, &mut out3);
            let raw = rd32(&buf, 4) as i32;
            println!("THERM_EV 0x20808546 id=0x{id:02x} ({lbl}) rc={rc3} nv=0x{nv3:08x} out={out3} temp={} C (raw=0x{raw:08x})", raw / 256);
        }
        sweep(rm, &mut buf, "THERM_POL_INFO", 0x2080_852a, 1400, 1850);
        sweep(rm, &mut buf, "THERM_POL_CTRL", 0x2080_852c, 1000, 1500);

        // 4. Rigel commands
        sweep(rm, &mut buf, "CLK_900A", 0x2080_900a, 4, 128);
        sweep(rm, &mut buf, "GPU_0122", 0x2080_0122, 4, 128);

        // 5. Continuation-record RM control 0x2080e0af LAST (numLimits = 0 safe no-op!)
        let cands: &[u32] = &[
            80904, 80900, 80896, 79880, 78856, 76808, 74760, 72712,
            70664, 68616, 66568, 65608, 65544, 65536, 64520, 62472, 60424,
        ];
        for &sz in cands {
            buf[..sz as usize].fill(0);
            let (mut nvc, mut outc) = (0xdead_beefu32, 0u32);
            let rcc = rm(0, 0x2080_e0af, buf.as_mut_ptr(), sz, &mut nvc, &mut outc);
            if rcc == 0 {
                println!("CONT 0x2080e0af sz={sz} rc=0 nv=0x{nvc:08x} out={outc}");
            } else {
                println!("CONT 0x2080e0af sz={sz} rc={rcc} last_rx_fn={nvc} (0x{nvc:08x}) {}", fmt_dq(outc));
                break;
            }
            if nvc == 0 {
                break;
            }
        }

        cu_ctx_destroy(ctx);
    }
}