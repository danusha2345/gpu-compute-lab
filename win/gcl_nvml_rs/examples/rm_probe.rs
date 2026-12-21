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

        // 3b. Clock domains (0x20809029 INFO 904B & 0x20809030 GET_CTRL 1032B)
        buf[..904].fill(0);
        let (mut nv_cd, mut out_cd) = (0xdead_beefu32, 0u32);
        let rc_cd = rm(0, 0x2080_9029, buf.as_mut_ptr(), 904, &mut nv_cd, &mut out_cd);
        let obj_mask = rd32(&buf, 0);
        let prog_mask = rd32(&buf, 4);
        println!("CLK_DOM_INFO 0x20809029(904) rc={rc_cd} nv=0x{nv_cd:08x} out={out_cd} obj=0x{obj_mask:08x} prog=0x{prog_mask:08x}");
        if rc_cd == 0 && nv_cd == 0 {
            for i in 0..32usize {
                if (obj_mask & (1u32 << i)) == 0 { continue; }
                let b = 8 + i * 28;
                let dom = rd32(&buf, b + 4);
                let mx = rd32(&buf, b + 0x10) as i32;
                let mn = rd32(&buf, b + 0x14) as i32;
                let in_prog = (prog_mask >> i) & 1;
                println!("  CLK_DOM[{i:2}] in_prog={in_prog} dom=0x{dom:02x} min_khz={mn} max_khz={mx}");
            }
            for (lbl, mask) in [("obj", obj_mask), ("prog", prog_mask & obj_mask)] {
                if mask == 0 { continue; }
                buf[..1032].fill(0);
                buf[4..8].copy_from_slice(&mask.to_le_bytes());
                let (mut nv_gc, mut out_gc) = (0xdead_beefu32, 0u32);
                let rc_gc = rm(0, 0x2080_9030, buf.as_mut_ptr(), 1032, &mut nv_gc, &mut out_gc);
                println!("CLK_DOM_GET_CTRL({lbl}=0x{mask:08x}) 0x20809030(1032) rc={rc_gc} nv=0x{nv_gc:08x} out={out_gc}");
                if rc_gc == 0 && nv_gc == 0 {
                    for i in 0..32usize {
                        if (mask & (1u32 << i)) == 0 { continue; }
                        let off = 8 + i * 0x20;
                        let delta_khz = rd32(&buf, off + 0x08) as i32;
                        let raw0 = rd32(&buf, off);
                        println!("  CTRL[{i:2}] w0=0x{raw0:08x} delta_khz={delta_khz}");
                    }
                }
            }
        }

        // 4. Rigel commands
        sweep(rm, &mut buf, "CLK_900A", 0x2080_900a, 4, 128);
        sweep(rm, &mut buf, "GPU_0122", 0x2080_0122, 4, 128);

        // 4b. FAN_COOLER_GET_STATUS (0x2080852f, 776B) & GET_CONTROL (0x20808530, 912B) raw slot 0 dump
        buf[..776].fill(0);
        buf[4..8].copy_from_slice(&0x3u32.to_le_bytes());
        let (mut nvf, mut outf) = (0xdead_beefu32, 0u32);
        let rcf = rm(0, 0x2080_852f, buf.as_mut_ptr(), 776, &mut nvf, &mut outf);
        println!("FAN_STATUS 0x2080852f rc={rcf} nv=0x{nvf:08x} out={outf} mask=0x{:x}", rd32(&buf, 4));
        if rcf == 0 && nvf == 0 {
            let mut s = String::from("  STAT[0]:");
            for w in 0..12usize { s.push_str(&format!(" +{:02x}=0x{:08x}", w * 4, rd32(&buf, 8 + w * 4))); }
            println!("{s}");
        }
        buf[..912].fill(0);
        buf[4..8].copy_from_slice(&0x3u32.to_le_bytes());
        let (mut nvfc, mut outfc) = (0xdead_beefu32, 0u32);
        let rcfc = rm(0, 0x2080_8530, buf.as_mut_ptr(), 912, &mut nvfc, &mut outfc);
        println!("FAN_CTRL 0x20808530 rc={rcfc} nv=0x{nvfc:08x} out={outfc} mask=0x{:x}", rd32(&buf, 4));
        if rcfc == 0 && nvfc == 0 {
            let mut s = String::from("  CTRL[0]:");
            for w in 0..14usize { s.push_str(&format!(" +{:02x}=0x{:08x}", w * 4, rd32(&buf, 8 + w * 4))); }
            println!("{s}");
        }

        // 4c. Voltage cap (0x2080e0af) nvStatus sweep (safe 950 mV -> reset disabled)
        for &(lid, itype) in &[(0x76u32, 4u32), (0x76, 5), (0x79, 4), (0x79, 5)] {
            buf[..80_904].fill(0);
            buf[0..4].copy_from_slice(&1u32.to_le_bytes());
            buf[8..12].copy_from_slice(&lid.to_le_bytes());
            buf[12..16].copy_from_slice(&itype.to_le_bytes());
            buf[20..24].copy_from_slice(&1u32.to_le_bytes());
            buf[24..28].copy_from_slice(&1u32.to_le_bytes());
            buf[28..32].copy_from_slice(&950_000u32.to_le_bytes());
            let (mut nvv, mut outv) = (0xdead_beefu32, 0u32);
            let rcv = rm(0, 0x2080_e0af, buf.as_mut_ptr(), 80_904, &mut nvv, &mut outv);
            println!("VCAP_PROBE lid=0x{lid:02x} type={itype} rc={rcv} nv=0x{nvv:08x} out={outv}");
        }
        // Reset 0x76 & 0x79 to DISABLED
        buf[..80_904].fill(0);
        buf[0..4].copy_from_slice(&2u32.to_le_bytes());
        buf[8..12].copy_from_slice(&0x76u32.to_le_bytes());
        buf[8 + 0x13c..8 + 0x13c + 4].copy_from_slice(&0x79u32.to_le_bytes());
        let (mut nvr, mut outr) = (0xdead_beefu32, 0u32);
        let rcr = rm(0, 0x2080_e0af, buf.as_mut_ptr(), 80_904, &mut nvr, &mut outr);
        println!("VCAP_RESET rc={rcr} nv=0x{nvr:08x} out={outr}");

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