//! Pure-Rust live NVML verification against `win\gcl_kmdf\nvml.dll`.
use std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
struct FieldValue {
    field_id: u32,
    scope_id: u32,
    timestamp: i64,
    latency_usec: i64,
    value_type: i32,
    nvml_return: i32,
    value: u64,
}

#[repr(C)]
#[derive(Default)]
struct ClockOffset {
    version: u32,
    kind: i32,
    pstate: i32,
    offset_mhz: i32,
    min_offset_mhz: i32,
    max_offset_mhz: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

unsafe fn sym<T>(h: *mut c_void, name: &[u8]) -> T {
    let p = unsafe { GetProcAddress(h, name.as_ptr()) };
    assert!(!p.is_null(), "missing NVML symbol {}", String::from_utf8_lossy(name));
    unsafe { core::mem::transmute_copy(&p) }
}

fn main() {
    let h = unsafe { LoadLibraryA(b"E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvml.dll\0".as_ptr()) };
    assert!(!h.is_null(), "LoadLibraryA(nvml.dll) failed");
    unsafe {
        let init: extern "C" fn() -> i32 = sym(h, b"nvmlInit_v2\0");
        let shutdown: extern "C" fn() -> i32 = sym(h, b"nvmlShutdown\0");
        let get_handle: extern "C" fn(u32, *mut *mut c_void) -> i32 =
            sym(h, b"nvmlDeviceGetHandleByIndex_v2\0");
        let get_power: extern "C" fn(*mut c_void, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetPowerUsage\0");
        let get_pl: extern "C" fn(*mut c_void, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetPowerManagementLimit\0");
        let get_pl_bounds: extern "C" fn(*mut c_void, *mut u32, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetPowerManagementLimitConstraints\0");
        let set_pl: extern "C" fn(*mut c_void, u32) -> i32 =
            sym(h, b"nvmlDeviceSetPowerManagementLimit\0");
        let get_temp: extern "C" fn(*mut c_void, i32, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetTemperature\0");
        let get_temp_thr: extern "C" fn(*mut c_void, i32, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetTemperatureThreshold\0");
        let get_pstate: extern "C" fn(*mut c_void, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetPerformanceState\0");
        let get_clk: extern "C" fn(*mut c_void, i32, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetClockInfo\0");
        let set_lgc: extern "C" fn(*mut c_void, u32, u32) -> i32 =
            sym(h, b"nvmlDeviceSetGpuLockedClocks\0");
        let rst_lgc: extern "C" fn(*mut c_void) -> i32 =
            sym(h, b"nvmlDeviceResetGpuLockedClocks\0");
        let set_lmc: extern "C" fn(*mut c_void, u32, u32) -> i32 =
            sym(h, b"nvmlDeviceSetMemoryLockedClocks\0");
        let rst_lmc: extern "C" fn(*mut c_void) -> i32 =
            sym(h, b"nvmlDeviceResetMemoryLockedClocks\0");
        let get_num_fans: extern "C" fn(*mut c_void, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetNumFans\0");
        let get_fan: extern "C" fn(*mut c_void, u32, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetFanSpeed_v2\0");
        let get_fan_rpm: extern "C" fn(*mut c_void, *mut [u32; 3]) -> i32 =
            sym(h, b"nvmlDeviceGetFanSpeedRPM\0");
        let get_fan_pol: extern "C" fn(*mut c_void, u32, *mut u32) -> i32 =
            sym(h, b"nvmlDeviceGetFanControlPolicy_v2\0");
        let set_fan: extern "C" fn(*mut c_void, u32, u32) -> i32 =
            sym(h, b"nvmlDeviceSetFanSpeed_v2\0");
        let rst_fan: extern "C" fn(*mut c_void, u32) -> i32 =
            sym(h, b"nvmlDeviceSetDefaultFanSpeed_v2\0");
        let get_fv: extern "C" fn(*mut c_void, i32, *mut FieldValue) -> i32 =
            sym(h, b"nvmlDeviceGetFieldValues\0");
        let get_clk_off: extern "C" fn(*mut c_void, *mut ClockOffset) -> i32 =
            sym(h, b"nvmlDeviceGetClockOffsets\0");

        let mut dev: *mut c_void = core::ptr::null_mut();
        assert_eq!(init(), 0);
        assert_eq!(get_handle(0, &mut dev), 0);

        let (mut pwr, mut pl, mut pl_mn, mut pl_mx) = (0u32, 0u32, 0u32, 0u32);
        println!("PowerUsage rc={} mw={pwr}", get_power(dev, &mut pwr));
        println!("PLGet rc={} mw={pl} bounds rc={} [{pl_mn}..{pl_mx}]",
            get_pl(dev, &mut pl), get_pl_bounds(dev, &mut pl_mn, &mut pl_mx));
        if pl > pl_mn + 10_000 {
            let tmp = pl - 10_000;
            let mut rb = 0u32;
            let r1 = set_pl(dev, tmp);
            let _ = get_pl(dev, &mut rb);
            let r2 = set_pl(dev, pl);
            println!("PLSet({tmp}->restore {pl}) r1={r1} rb={rb} r2={r2}");
        }

        let (mut tc, mut ts, mut td, mut tg, mut ps) = (0u32, 0u32, 0u32, 0u32, 0u32);
        println!("TempCore rc={} {tc}C", get_temp(dev, 0, &mut tc));
        println!("ThrShutdown(0) rc={} {ts}C | ThrSlowdown(1) rc={} {td}C | ThrGpuMax(3) rc={} {tg}C",
            get_temp_thr(dev, 0, &mut ts),
            get_temp_thr(dev, 1, &mut td),
            get_temp_thr(dev, 3, &mut tg));
        println!("PState rc={} P{ps}", get_pstate(dev, &mut ps));

        let mut fvs = [
            FieldValue { field_id: 82, ..Default::default() },  // memTemp
            FieldValue { field_id: 186, ..Default::default() }, // pwrInstant
            FieldValue { field_id: 204, ..Default::default() }, // custom? check live voltage via GCL FI or direct export
        ];
        let rfv = get_fv(dev, 2, fvs.as_mut_ptr());
        println!("FieldValues rc={rfv} memTemp(rc={} val={}C) pwrInst(rc={} val={}mW)",
            fvs[0].nvml_return, fvs[0].value, fvs[1].nvml_return, fvs[1].value);

        // Optional direct voltage query helper exported by nvml.dll
        let get_volt_p = GetProcAddress(h, b"gclNvmlGetCoreVoltageMv\0".as_ptr());
        if !get_volt_p.is_null() {
            let get_volt: extern "C" fn(*mut c_void, *mut u32) -> i32 = core::mem::transmute_copy(&get_volt_p);
            let mut mv = 0u32;
            println!("CoreVoltage rc={} {mv} mV", get_volt(dev, &mut mv));
        }

        let (mut cg, mut cm) = (0u32, 0u32);
        println!("ClkGPC rc={} {cg}MHz | ClkMEM rc={} {cm}MHz",
            get_clk(dev, 0, &mut cg), get_clk(dev, 2, &mut cm));

        // Locked GPU clocks set -> readback -> reset
        let rl1 = set_lgc(dev, 1200, 1200);
        let mut cg_lock = 0u32;
        let _ = get_clk(dev, 0, &mut cg_lock);
        let rl2 = rst_lgc(dev);
        println!("LockGPU(1200..1200) rc={rl1} readback={cg_lock}MHz reset_rc={rl2}");

        // Locked MEM clocks set -> reset
        let rm1 = set_lmc(dev, 5001, 5001);
        let rm2 = rst_lmc(dev);
        println!("LockMEM(5001..5001) rc={rm1} reset_rc={rm2}");

        // Fans
        let mut nf = 0u32;
        println!("NumFans rc={} count={nf}", get_num_fans(dev, &mut nf));
        for fi in 0..nf {
            let (mut sp, rpm, mut pol); sp = 0u32; pol = 0u32;
            println!("Fan[{fi}] pct(rc={} {}%) rpm(rc={} {}) pol(rc={} {})",
                get_fan(dev, fi, &mut sp), sp,
                { let mut fsi = [((1u32 << 24) | 12), fi, 0]; let rc = get_fan_rpm(dev, &mut fsi); rpm = fsi[2]; rc }, rpm,
                get_fan_pol(dev, fi, &mut pol), pol);
        }
        if nf > 0 {
            let rs1 = set_fan(dev, 0, 55);
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let mut sp2 = 0u32;
            let mut pol2 = 0u32;
            let _ = get_fan(dev, 0, &mut sp2);
            let _ = get_fan_pol(dev, 0, &mut pol2);
            let rs2 = rst_fan(dev, 0);
            println!("Fan0 set(55%) rc={rs1} rb={sp2}% pol={pol2} restore_rc={rs2}");
        }

        let set_clk_off: extern "C" fn(*mut c_void, *mut ClockOffset) -> i32 = sym(h, b"nvmlDeviceSetClockOffsets\0");
        let get_gpc_vf: extern "C" fn(*mut c_void, *mut i32) -> i32 = sym(h, b"nvmlDeviceGetGpcClkVfOffset\0");
        let get_mem_vf: extern "C" fn(*mut c_void, *mut i32) -> i32 = sym(h, b"nvmlDeviceGetMemClkVfOffset\0");
        let set_mem_vf: extern "C" fn(*mut c_void, i32) -> i32 = sym(h, b"nvmlDeviceSetMemClkVfOffset\0");
        let get_gpc_mm: extern "C" fn(*mut c_void, *mut i32, *mut i32) -> i32 = sym(h, b"nvmlDeviceGetGpcClkMinMaxVfOffset\0");
        let get_mem_mm: extern "C" fn(*mut c_void, *mut i32, *mut i32) -> i32 = sym(h, b"nvmlDeviceGetMemClkMinMaxVfOffset\0");
        let get_max_clk: extern "C" fn(*mut c_void, i32, *mut u32) -> i32 = sym(h, b"nvmlDeviceGetMaxClockInfo\0");
        let get_mem_info: extern "C" fn(*mut c_void, *mut [u64; 3]) -> i32 = sym(h, b"nvmlDeviceGetMemoryInfo\0");
        let get_util: extern "C" fn(*mut c_void, *mut [u32; 2]) -> i32 = sym(h, b"nvmlDeviceGetUtilizationRates\0");

        let (mut mxg, mut mxm) = (0u32, 0u32);
        println!("MaxClkGPC rc={} {mxg}MHz | MaxClkMEM rc={} {mxm}MHz",
            get_max_clk(dev, 0, &mut mxg), get_max_clk(dev, 2, &mut mxm));
        let mut mi = [0u64; 3];
        println!("MemInfo rc={} total={}MiB free={}MiB used={}MiB",
            get_mem_info(dev, &mut mi), mi[0] >> 20, mi[1] >> 20, mi[2] >> 20);
        let mut ut = [0u32; 2];
        println!("Util rc={} gpu={}% mem={}%", get_util(dev, &mut ut), ut[0], ut[1]);

        for &(sym_name, lbl) in &[
            (b"nvmlDeviceGetCurrPcieLinkGeneration\0".as_slice(), "PcieLinkGen"),
            (b"nvmlDeviceGetCurrPcieLinkWidth\0".as_slice(), "PcieLinkWidth"),
        ] {
            let p = GetProcAddress(h, sym_name.as_ptr());
            if p.is_null() {
                println!("{lbl} MISSING_EXPORT");
            } else {
                let f: extern "C" fn(*mut c_void, *mut u32) -> i32 = core::mem::transmute_copy(&p);
                let mut v = 0u32;
                println!("{lbl} rc={} val={v}", f(dev, &mut v));
            }
        }

        let set_vcap_p = GetProcAddress(h, b"gclNvmlSetVoltageCapUv\0".as_ptr());
        if !set_vcap_p.is_null() {
            let set_vcap: extern "C" fn(*mut c_void, u32) -> i32 = core::mem::transmute_copy(&set_vcap_p);
            let r1 = set_vcap(dev, 950_000);
            let r2 = set_vcap(dev, 0);
            println!("VoltageCap(950mV->0) rc_set={r1} rc_rst={r2}");
        }

        let (mut gv, mut gmn, mut gmx) = (0i32, 0i32, 0i32);
        println!("GpcVfOffset rc={} cur={gv}MHz bounds_rc={} [{gmn}, {gmx}]",
            get_gpc_vf(dev, &mut gv), get_gpc_mm(dev, &mut gmn, &mut gmx));
        let (mut mv, mut mmn, mut mmx) = (0i32, 0i32, 0i32);
        println!("MemVfOffset rc={} cur={mv}MHz bounds_rc={} [{mmn}, {mmx}]",
            get_mem_vf(dev, &mut mv), get_mem_mm(dev, &mut mmn, &mut mmx));
        let rm0 = set_mem_vf(dev, 0);
        let rm100 = set_mem_vf(dev, 100);
        let mut mrb = -999i32;
        let _ = get_mem_vf(dev, &mut mrb);
        let rmr = set_mem_vf(dev, 0);
        println!("MemVfOffsetSet(0,+100->0) rc0={rm0} rc100={rm100} rb={mrb}MHz rcr={rmr}");

        let mut co = ClockOffset { version: (1 << 24) | 24, kind: 1, pstate: 0, ..Default::default() };
        let rg = get_clk_off(dev, &mut co);
        println!("ClockOffsets(GPC) rc={rg} cur={} [{}, {}]", co.offset_mhz, co.min_offset_mhz, co.max_offset_mhz);
        let mut co_gset = ClockOffset { version: (1 << 24) | 24, kind: 1, pstate: 0, offset_mhz: 15, ..Default::default() };
        let rg_s = set_clk_off(dev, &mut co_gset);
        let mut co_grb = ClockOffset { version: (1 << 24) | 24, kind: 1, pstate: 0, ..Default::default() };
        let _ = get_clk_off(dev, &mut co_grb);
        let mut co_grst = ClockOffset { version: (1 << 24) | 24, kind: 1, pstate: 0, offset_mhz: 0, ..Default::default() };
        let rg_r = set_clk_off(dev, &mut co_grst);
        println!("ClockOffsets(GPC set +15->0) rc_set={rg_s} rb={}MHz rc_rst={rg_r}", co_grb.offset_mhz);

        let mut com = ClockOffset { version: (1 << 24) | 24, kind: 2, pstate: 0, ..Default::default() };
        let rm_g = get_clk_off(dev, &mut com);
        println!("ClockOffsets(MEM) rc={rm_g} cur={} [{}, {}]", com.offset_mhz, com.min_offset_mhz, com.max_offset_mhz);
        let mut com_s = ClockOffset { version: (1 << 24) | 24, kind: 2, pstate: 0, offset_mhz: 100, ..Default::default() };
        let rm_s = set_clk_off(dev, &mut com_s);
        let mut com_rb = ClockOffset { version: (1 << 24) | 24, kind: 2, pstate: 0, ..Default::default() };
        let _ = get_clk_off(dev, &mut com_rb);
        let mut com_r = ClockOffset { version: (1 << 24) | 24, kind: 2, pstate: 0, offset_mhz: 0, ..Default::default() };
        let rm_rst = set_clk_off(dev, &mut com_r);
        println!("ClockOffsets(MEM set +100->0) rc_set={rm_s} rb={}MHz rc_rst={rm_rst}", com_rb.offset_mhz);

        let _ = shutdown();
    }
}