//! The same application, input and CPU reference on all supported GPU vendors.
//! Run with an explicit PCI address, optionally followed by opencl or cuda.
use gpu_compute_lab::{
    driver::{Adapter, Backend, Program},
    input, validate,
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
    let api = match args.next().as_deref() {
        None | Some("auto") => None,
        Some("opencl") => Some(Backend::OpenCl),
        Some("cuda") => Some(Backend::Cuda),
        _ => return Err("expected auto, opencl or cuda".into()),
    };
    if args.next().is_some() {
        return Err("too many arguments".into());
    }
    let adapter = Adapter::select(&pci, api)?;
    const N: usize = 65537;
    // SAFETY: both embedded kernels use one word per thread. The PTX kernel
    // checks the tail explicitly. OpenCL dispatches precisely N work items.
    let mut queue = unsafe { adapter.queue_with_program(N, WORK)? };
    let mut checksum = 0u64;
    for steps in [1, 3, 17] {
        let mut got = input(N, steps);
        let mut expected = got.clone();
        for (i, x) in expected.iter_mut().enumerate() {
            for _ in 0..steps {
                *x = (*x ^ i as u32).rotate_left(9).wrapping_add(0x61c88647);
            }
        }
        queue.execute(&mut got, steps)?;
        validate(&got, &expected)?;
        for x in got {
            checksum = checksum.rotate_left(7) ^ u64::from(x);
        }
    }
    println!(
        "PASS portable pci={} backend={} words={} checksum={checksum:016x}",
        adapter.pci(),
        adapter.backend().name(),
        3 * N
    );
    Ok(())
}
