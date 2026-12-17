// SPDX-License-Identifier: GPL-2.0-only
//! Linux x86-64 acceptance of the project's SM86 machine code via NVIDIA.
//! No gcl_pci attachment, custom GR/QMD submission, or claims about P2P.
//! Build with python3 lab/build-ga102-smoke.py [--reuse].
//! Only --run <BDF> with matching GCL_REQUIRE_PCI may touch hardware.
#[path = "../src/identity.rs"]
mod identity;
#[allow(dead_code)]
#[path = "../src/native_queue.rs"]
mod native_queue;
use native_queue::{
    BinaryOp::*,
    Instruction::{self, Binary, Imm, Return},
};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    mem::size_of_val,
    process::Command,
    ptr::null_mut,
};

type Result<T> = std::result::Result<T, String>;
type Handle = *mut c_void;
const TRANSFORM: &[u8] = include_bytes!(concat!(env!("GCL_CUBIN_DIR"), "/transform.cubin"));
const INTERPRETER: &[u8] = include_bytes!(concat!(env!("GCL_CUBIN_DIR"), "/interpreter.cubin"));
const CASES: &[(usize, u32)] = &[
    (1, 0),
    (127, 31),
    (128, 32),
    (129, 4095),
    (2051, 65536),
    (8195, 0xffff_fff0),
];
const PAD: usize = 128;
const GUARD: u32 = 0xbad0_cafe;

// Same two client programs as lab/programs.rs. Together they cover every op.
fn programs() -> Result<Vec<Vec<u8>>> {
    let first = vec![
        Imm(2, 0x9e37_79b1),
        Binary(Mul, 3, 0, 2),
        Binary(Add, 3, 3, 1),
        Imm(4, 0x1357_9bdf),
        Binary(Sub, 3, 3, 4),
        Binary(Rotr, 5, 3, 1),
        Binary(Xor, 5, 5, 0),
        Return(5),
    ];
    let second = vec![
        Imm(2, 0x8000_0000),
        Binary(Lt, 2, 0, 2),
        Binary(Shl, 3, 0, 1),
        Binary(Shr, 4, 0, 1),
        Imm(5, 0xf0f0_0f0f),
        Binary(And, 3, 3, 5),
        Binary(Or, 4, 4, 3),
        Binary(Xor, 6, 0, 1),
        Binary(Or, 6, 6, 7),
        Binary(Select, 2, 4, 6),
        Return(2),
    ];
    let mut full = vec![Binary(Add, 0, 0, 1); 255];
    full.push(Return(0));
    [first, second, full, vec![Return(0)]]
        .iter()
        .map(|p| encode(p))
        .collect()
}

fn encode(p: &[Instruction]) -> Result<Vec<u8>> {
    if !(1..=256).contains(&p.len()) {
        return Err("invalid length".into());
    }
    let mut bytes = Vec::new();
    for (i, &ins) in p.iter().enumerate() {
        if matches!(ins, Return(_)) != (i + 1 == p.len()) {
            return Err("invalid return".into());
        }
        bytes.extend(ins.encode().map_err(|e| e.to_string())?);
    }
    Ok(bytes)
}

// Independent formulas, not the driver's instruction evaluator. Six fully
// guarded snapshots: input, transform, two programs, max and min programs.
fn reference(n: usize, base: u32) -> Vec<Vec<u32>> {
    let mut images = vec![vec![GUARD; n + 2 * PAD]; 6];
    for t in 0..n {
        let i = base.wrapping_add(t as u32);
        let x = (t as u32).wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
        let y = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) ^ i;
        let a = y
            .wrapping_mul(0x9e37_79b1)
            .wrapping_add(i)
            .wrapping_sub(0x1357_9bdf)
            .rotate_right(i)
            ^ y;
        let b = if a < 0x8000_0000 {
            (a.wrapping_shl(i) & 0xf0f0_0f0f) | a.wrapping_shr(i)
        } else {
            a ^ i
        };
        let c = b.wrapping_add(255u32.wrapping_mul(i));
        for (buf, value) in images.iter_mut().zip([x, y, a, b, c, c]) {
            buf[PAD + t] = value;
        }
    }
    images
}

// Exercise the client wire format independently of the direct reference
// formulas, even on a build host without a driver. Only our fixed programs
// enter this check. There are no user-supplied executable inputs.
fn evaluate(code: &[u8], x: u32, index: u32) -> Result<u32> {
    let mut regs = [x, index, 0, 0, 0, 0, 0, 0];
    for &[op, d, l, r, u, v, w, z] in code.as_chunks::<8>().0 {
        if (d | l | r) >= 8 {
            return Err("invalid register".into());
        }
        let (a, b) = (regs[l as usize], regs[r as usize]);
        let dst = &mut regs[d as usize];
        *dst = match op {
            0 => return Ok(a),
            1 => u32::from_le_bytes([u, v, w, z]),
            2 => a.wrapping_add(b),
            3 => a.wrapping_sub(b),
            4 => a.wrapping_mul(b),
            5 => a ^ b,
            6 => a & b,
            7 => a | b,
            8 => a << (b & 31),
            9 => a >> (b & 31),
            10 => a.rotate_right(b & 31),
            11 => u32::from(a < b),
            12 => {
                if *dst != 0 {
                    a
                } else {
                    b
                }
            }
            _ => return Err("invalid opcode".into()),
        };
    }
    Err("missing return".into())
}

fn compare(n: usize, j: usize, actual: &[u32], want: &[u32]) -> Result<()> {
    if actual.len() != want.len() {
        return Err("short readback".into());
    }
    if let Some(i) = actual.iter().zip(want).position(|(a, b)| a != b) {
        return Err(format!(
            "n={n} stage={j} padded_index={i} actual={:08x} want={:08x}",
            actual[i], want[i]
        ));
    }
    Ok(())
}

fn offline() -> Result<()> {
    let codes = programs()?;
    for (blob, text) in [
        (
            TRANSFORM,
            include_bytes!("../kernel/transform.sm86").as_slice(),
        ),
        (
            INTERPRETER,
            include_bytes!("../kernel/interpreter.sm86").as_slice(),
        ),
    ] {
        if !blob.windows(text.len()).any(|s| s == text) {
            return Err("missing project text".into());
        }
    }
    if codes.iter().map(Vec::len).collect::<Vec<_>>() != [64, 88, 2048, 8] {
        return Err("wrong bytecode lengths".into());
    }
    let mut words = 0;
    for &(n, base) in CASES {
        let images = reference(n, base);
        for t in 0..n {
            let i = base.wrapping_add(t as u32);
            let mut x = ((u64::from(images[0][PAD + t]) * 1_664_525 + 1_013_904_223) as u32) ^ i;
            if x != images[1][PAD + t] {
                return Err("transform oracle".into());
            }
            for (p, code) in codes.iter().enumerate() {
                x = evaluate(code, x, i)?;
                if x != images[p + 2][PAD + t] {
                    return Err(format!("bytecode oracle n={n} t={t} program={p}"));
                }
            }
        }
        words += n;
    }
    println!(
        "PASS cpu cases={} words={words} programs=4 hardware=0",
        CASES.len()
    );
    Ok(())
}

fn parse_idle(bdf: &str, line: &str, before: Option<u32>) -> Result<(String, u32)> {
    let fields: Vec<_> = line.trim().split(',').map(str::trim).collect();
    // EPYC, driver 580.178.04: cuInit itself raised usage from 31 to 34 MiB.
    // Apply the original 32 MiB cap before loading CUDA. Only allow a small
    // delta after that, still requiring zero clients, activity and sessions.
    let limit = before.map_or(32, |mib| mib.min(32) + 4);
    let used = fields.get(6).and_then(|v| v.parse::<u32>().ok());
    if fields.len() != 8
        || line.trim().contains(['\r', '\n'])
        || identity::canonical_pci(fields[0])? != bdf
        || fields[2..6] != ["0"; 4]
        || !fields[6].bytes().all(|c| c.is_ascii_digit())
        || !used.is_some_and(|v| v <= limit)
        || fields[7] != "Disabled"
    {
        let values = fields.get(2..8).unwrap_or_default();
        return Err(format!(
            "busy GPU or incomplete idle report at {bdf} (GPU%, NVENC%, NVDEC%, sessions, MiB, display): {values:?}"
        ));
    }
    let uuid = fields[1].strip_prefix("GPU-").unwrap_or("");
    let parts: Vec<_> = uuid.split('-').map(str::len).collect();
    let hex = uuid.replace('-', "").to_ascii_lowercase();
    if parts != [8, 4, 4, 4, 12]
        || !hex.bytes().all(|v| v.is_ascii_hexdigit())
        || hex == "0".repeat(32)
    {
        return Err("missing GPU UUID".into());
    }
    Ok((hex, used.unwrap()))
}

fn idle(bdf: &str, before: Option<u32>) -> Result<(String, u32)> {
    let query = |fields: &str| -> Result<String> {
        let out = Command::new("nvidia-smi")
            .args([
                &format!("--id=0000{bdf}"),
                "--format=csv,noheader,nounits",
                fields,
            ])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() || !out.stderr.is_empty() {
            return Err("nvidia-smi query failed".into());
        }
        String::from_utf8(out.stdout).map_err(|e| e.to_string())
    };
    let row = query(
        "--query-gpu=pci.bus_id,uuid,utilization.gpu,utilization.encoder,utilization.decoder,encoder.stats.sessionCount,memory.used,display_active",
    )?;
    let sample = parse_idle(bdf, &row, before)?;
    if !query("--query-compute-apps=pid")?.trim().is_empty() {
        return Err("compute clients or unknown process report".into());
    }
    Ok(sample)
}

// Bind only on an explicit live run. Keep libcuda loaded until process exit.
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> Handle;
    fn dlsym(lib: Handle, name: *const c_char) -> Handle;
}
macro_rules! api {
    ($($name:ident($($arg:ty),*);)*) => {
        #[allow(non_snake_case)]
        struct Api { $($name:unsafe extern "C" fn($($arg),*)->i32,)* }
        impl Api {
            fn open() -> Result<Self> {
                // SAFETY: Linux CUDA driver ABI from cuda.h, RTLD_NOW.
                let lib=unsafe{dlopen(c"libcuda.so.1".as_ptr(),2)};
                if lib.is_null(){return Err("libcuda.so.1 unavailable".into());}
                Ok(Self{$($name:{
                    let p=unsafe{dlsym(lib,concat!(stringify!($name),"\0").as_ptr().cast())};
                    if p.is_null(){return Err(concat!("missing ",stringify!($name)).into());}
                    unsafe{std::mem::transmute::<Handle,unsafe extern "C" fn($($arg),*)->i32>(p)}
                },)*})
            }
        }
    }
}
api! {
    cuInit(u32);
    cuDriverGetVersion(*mut i32);
    cuDeviceGetByPCIBusId(*mut i32,*const c_char);
    cuDeviceGetPCIBusId(*mut c_char,i32,i32);
    cuDeviceGetAttribute(*mut i32,i32,i32);
    cuDeviceGetUuid_v2(*mut [u8;16],i32);
    cuCtxCreate_v2(*mut Handle,u32,i32);
    cuCtxDestroy_v2(Handle);
    cuModuleLoadData(*mut Handle,*const c_void);
    cuModuleGetFunction(*mut Handle,Handle,*const c_char);
    cuMemAlloc_v2(*mut u64,usize);
    cuMemcpyHtoD_v2(u64,*const c_void,usize);
    cuMemcpyDtoH_v2(*mut c_void,u64,usize);
    cuLaunchKernel(Handle,u32,u32,u32,u32,u32,u32,u32,Handle,*mut Handle,*mut Handle);
    cuCtxSynchronize();
}

macro_rules! cu {
    ($a:expr,$name:ident($($arg:expr),*)) => {{
        // SAFETY: Handles belong to the private context. All buffers and
        // parameter storage remain live through their synchronous API calls.
        let rc=unsafe{($a.$name)($($arg),*)};
        if rc!=0 {return Err(format!("{} failed: CUDA {rc}",stringify!($name)));}
    }}
}

impl Api {
    fn kernel(&self, image: &'static [u8], name: &CStr) -> Result<Handle> {
        let mut module = null_mut();
        let mut func = null_mut();
        cu!(self, cuModuleLoadData(&mut module, image.as_ptr().cast()));
        cu!(self, cuModuleGetFunction(&mut func, module, name.as_ptr()));
        Ok(func)
    }

    fn upload<T: Copy>(&self, bytes: &[T]) -> Result<u64> {
        let mut dst = 0;
        cu!(self, cuMemAlloc_v2(&mut dst, size_of_val(bytes)));
        cu!(
            self,
            cuMemcpyHtoD_v2(dst, bytes.as_ptr().cast(), size_of_val(bytes))
        );
        Ok(dst)
    }

    fn exercise(&self) -> Result<()> {
        let fixed = self.kernel(TRANSFORM, c"gcl_transform")?;
        let interp = self.kernel(INTERPRETER, c"gcl_interpreter")?;
        let code = programs()?
            .iter()
            .map(|p| self.upload(p))
            .collect::<Result<Vec<_>>>()?;
        for &(n, mut base) in CASES {
            let expected = reference(n, base);
            let mut device = vec![self.upload(&expected[0])?];
            for want in &expected[1..] {
                let mut blank = want.clone();
                for word in &mut blank[PAD..PAD + n] {
                    *word = !*word;
                }
                device.push(self.upload(&blank)?);
            }
            // Same stream, no host readback or synchronization between stages.
            for (j, pair) in device.windows(2).enumerate() {
                let mut src = pair[0] + 4 * PAD as u64;
                let mut dst = pair[1] + 4 * PAD as u64;
                let mut count = n as u32;
                let mut program = if j == 0 { 0 } else { code[j - 1] };
                let mut args = [
                    (&raw mut src).cast(),
                    (&raw mut dst).cast(),
                    (&raw mut count).cast(),
                    (&raw mut base).cast(),
                    (&raw mut program).cast(),
                ];
                let func = if j == 0 { fixed } else { interp };
                cu!(
                    self,
                    cuLaunchKernel(
                        func,
                        count.div_ceil(128),
                        1,
                        1,
                        128,
                        1,
                        1,
                        0,
                        null_mut(),
                        args.as_mut_ptr(),
                        null_mut()
                    )
                );
            }
            cu!(self, cuCtxSynchronize());
            for (j, (&address, want)) in device.iter().zip(&expected).enumerate() {
                let mut actual = vec![0u32; want.len()];
                cu!(
                    self,
                    cuMemcpyDtoH_v2(
                        actual.as_mut_ptr().cast(),
                        address,
                        size_of_val(actual.as_slice())
                    )
                );
                compare(n, j, &actual, want)?;
            }
            println!(
                "SM86 count={n} base={base} launches=5 guarded_buffers=6 checked_words={}",
                6 * expected[0].len()
            );
        }
        Ok(())
    }
}

fn run(address: &str) -> Result<()> {
    let bdf = identity::canonical_pci(address)?;
    if std::env::var_os("GCL_REQUIRE_PCI").is_none() {
        return Err("GCL_REQUIRE_PCI required".into());
    }
    identity::require_pci(Some(&bdf))?;
    let desc = identity::verify(&bdf, None)?;
    let device = std::fs::read_to_string(format!("/sys/bus/pci/devices/{bdf}/device"))
        .map_err(|e| e.to_string())?;
    let id = u16::from_str_radix(
        device
            .trim()
            .strip_prefix("0x")
            .ok_or("PCI device ID unavailable")?,
        16,
    )
    .map_err(|e| e.to_string())?;
    let (expected, before) = idle(&bdf, None).map_err(|e| format!("before cuInit: {e}"))?;
    let api = Api::open()?;
    cu!(api, cuInit(0));
    let mut dev = 0;
    let request = CString::new(bdf.as_str()).unwrap();
    cu!(api, cuDeviceGetByPCIBusId(&mut dev, request.as_ptr()));
    let mut bus = [0i8; 32];
    cu!(api, cuDeviceGetPCIBusId(bus.as_mut_ptr(), 31, dev));
    // SAFETY: Last byte remains zero, even for an unexpectedly long address.
    let observed = unsafe { CStr::from_ptr(bus.as_ptr()) }
        .to_str()
        .map_err(|e| e.to_string())?;
    identity::check_pin(&bdf, Some(observed))?;
    let mut uuid = [0u8; 16];
    cu!(api, cuDeviceGetUuid_v2(&mut uuid, dev));
    let hex: String = uuid.iter().map(|b| format!("{b:02x}")).collect();
    let (mut major, mut minor) = (0, 0);
    cu!(api, cuDeviceGetAttribute(&mut major, 75, dev));
    cu!(api, cuDeviceGetAttribute(&mut minor, 76, dev));
    let (again, after) = idle(&bdf, Some(before)).map_err(|e| format!("after cuInit: {e}"))?;
    if (major, minor) != (8, 6) || hex != expected || again != expected {
        return Err("expected same idle SM86 GPU, UUID and BDF".into());
    }
    let mut version = 0;
    cu!(api, cuDriverGetVersion(&mut version));
    println!(
        "SM86 {desc} device={id:04x} driver_api={version} uuid_match=1 before_mib={before} initialized_mib={after}"
    );
    let mut ctx = null_mut();
    cu!(api, cuCtxCreate_v2(&mut ctx, 0, dev));
    // A single short-lived context owns all modules and allocations. Destroy
    // it on both success and failure, without resetting the device.
    let result = api.exercise();
    cu!(api, cuCtxDestroy_v2(ctx));
    result?;
    println!(
        "PASS sm86 pci={bdf} backend=cuda cases={} launches={} native_gr=0 cleanup=ok",
        CASES.len(),
        5 * CASES.len()
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "--self-test" => offline(),
        [arg, bdf] if arg == "--run" => {
            offline()?;
            run(bdf)
        }
        _ => Err("expected --self-test or --run dddd:bb:dd.f".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_programs_never_reach_a_launch() {
        for bad in [
            vec![],
            vec![Return(8)],
            vec![Imm(1, 0)],
            vec![Return(0), Return(1)],
            vec![Return(0); 257],
        ] {
            assert!(encode(&bad).is_err());
        }
        assert_eq!(
            encode(&[Imm(3, 0x76543210), Return(3)]).unwrap(),
            [1, 3, 0, 0, 0x10, 0x32, 0x54, 0x76, 0, 0, 3, 0, 0, 0, 0, 0]
        );
    }
    #[test]
    fn corruption_including_tail_and_guard_is_rejected() {
        let n = 129;
        for (stage, expected) in reference(n, 9).iter().enumerate() {
            assert!(compare(n, stage, expected, expected).is_ok());
            for i in [0, PAD - 1, PAD, PAD + n - 1, PAD + n, expected.len() - 1] {
                let mut wrong = expected.clone();
                wrong[i] ^= 1;
                assert!(compare(n, stage, &wrong, expected).is_err());
            }
        }
    }
    #[test]
    fn idle_must_be_unambiguous_and_include_video() {
        let bdf = "0000:22:00.0";
        let good =
            "00000000:22:00.0, GPU-11111111-2222-3333-4444-555555555555, 0, 0, 0, 0, 32, Disabled";
        assert!(parse_idle(bdf, good, None).is_ok());
        let initialized = good.replace(", 32,", ", 34,");
        assert!(parse_idle(bdf, &initialized, None).is_err());
        assert!(parse_idle(bdf, &initialized, Some(31)).is_ok());
        assert!(parse_idle(bdf, &initialized, Some(29)).is_err());
        for i in 2..=6 {
            for invalid in ["N/A", "[Not Supported]", "33"] {
                let mut bad: Vec<_> = good.split(", ").collect();
                bad[i] = invalid;
                assert!(parse_idle(bdf, &bad.join(", "), None).is_err());
                assert!(parse_idle(bdf, &bad.join(", "), Some(28)).is_err());
            }
        }
        for bad in [
            good.replace("22:", "11:"),
            good.replace("Disabled", "Enabled"),
            good.replace("GPU-", ""),
            format!("{good}\n{good}"),
        ] {
            assert!(parse_idle(bdf, &bad, None).is_err());
        }
    }
}
