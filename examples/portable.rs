//! The same application, input and CPU reference on all supported GPU vendors.
//! Run with a PCI address or comma-separated list, optionally followed by opencl, cuda or vulkan.
use gpu_compute_lab::{
    driver::Program,
    input,
    scheduler::{self, Job, Pool},
    validate,
};

const WORK: Program<'static> = Program {
    opencl: r#"
        __kernel void step(__global uint *data) {
            uint i = get_global_id(0);
            data[i] = rotate(data[i] ^ i, 9u) + 0x61c88647u;
        }
    "#,
    ptx: Some(
        c"
.version 6.0
.target sm_50
.address_size 64
.visible .entry step(.param .u64 data, .param .u32 n)
{
    .reg .pred done;
    .reg .b32 i, width, block, count, x, y;
    .reg .b64 ptr, offset;
    ld.param.u64 ptr, [data];
    ld.param.u32 count, [n];
    mov.u32 i, %tid.x;
    mov.u32 width, %ntid.x;
    mov.u32 block, %ctaid.x;
    mad.lo.u32 i, block, width, i;
    setp.ge.u32 done, i, count;
    @done ret;
    mul.wide.u32 offset, i, 4;
    add.u64 ptr, ptr, offset;
    ld.global.u32 x, [ptr];
    xor.b32 x, x, i;
    shr.u32 y, x, 23;
    shl.b32 x, x, 9;
    or.b32 x, x, y;
    add.u32 x, x, 0x61c88647;
    st.global.u32 [ptr], x;
    ret;
}",
    ),
};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let pci = args.next().ok_or("expected PCI address")?;
    let api = args.next();
    if args.next().is_some() {
        return Err("too many arguments".into());
    }
    let specs: Vec<_> = pci
        .split(',')
        .map(|addr| match &api {
            Some(mode) => format!("{mode}@{addr}"),
            None => addr.to_owned(),
        })
        .collect();
    let adapters = scheduler::select(&specs)?;
    if adapters.len() > 3 {
        return Err("this example provides only three independent jobs".into());
    }
    const N: usize = 65537;
    // SAFETY: the three embedded kernels process one word per thread.
    // PTX and SPIR-V guard the tail. The SPIR-V kernel uses the identity
    // table and writes the opposite buffer. OpenCL dispatches exactly N items.
    let mut pool = unsafe {
        Pool::with_program_spirv(
            adapters,
            N,
            WORK,
            Some(include_bytes!("shaders/portable.spv")),
        )?
    };
    let steps = [1, 3, 17];
    let batch = pool.execute(
        steps
            .map(|steps| Job {
                data: input(N, steps),
                steps,
            })
            .into(),
    )?;
    let mut checksum = 0u64;
    for (steps, record) in steps.into_iter().zip(batch.jobs) {
        let mut expected = input(N, steps);
        for (i, x) in expected.iter_mut().enumerate() {
            for _ in 0..steps {
                *x = (*x ^ i as u32).rotate_left(9).wrapping_add(0x61c88647);
            }
        }
        validate(&record.data, &expected)?;
        for x in record.data {
            checksum = checksum.rotate_left(7) ^ u64::from(x);
        }
    }
    println!(
        "PASS portable pci={} backend={} words={} checksum={checksum:016x}",
        pool.devices()
            .iter()
            .map(|d| d.pci.as_str())
            .collect::<Vec<_>>()
            .join(","),
        pool.devices()
            .iter()
            .map(|d| d.backend.name())
            .collect::<Vec<_>>()
            .join(","),
        3 * N
    );
    Ok(())
}
