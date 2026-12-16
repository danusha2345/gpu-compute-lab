//! Three clients sharing one explicit Vulkan buffer budget. Every copy and
//! host readback is verified. No memory stress test or memory exhaustion.
use gpu_compute_lab::vulkan::{Arena, ArenaBudgetStats, DeviceBudget};

type Result<T> = std::result::Result<T, String>;
const SIZE: usize = 4100;

fn check(condition: bool, message: &str) -> Result<()> {
    condition.then_some(()).ok_or_else(|| message.to_owned())
}

fn inspect(arena: &Arena) -> Result<ArenaBudgetStats> {
    let s = arena.budget_stats().ok_or("missing client budget")?;
    check(
        s.logical_bytes <= s.live_allocation_bytes
            && s.live_allocation_bytes + s.cached_bytes + s.staging_bytes
                == s.client.reserved_bytes
            && s.client.reserved_bytes <= s.client.limit_bytes,
        "inconsistent allocation accounting",
    )?;
    Ok(s)
}

fn expect_limit<T>(result: Result<T>, scope: &str) -> Result<()> {
    match result {
        Err(e) if e.starts_with(&format!("Vulkan {scope} memory budget exceeded")) => Ok(()),
        Err(e) => Err(format!("unexpected allocation error: {e}")),
        Ok(_) => Err(format!("exceeded {scope} budget")),
    }
}

fn account(pci: Option<&str>, bytes: u64) -> Result<DeviceBudget> {
    match pci {
        Some(pin) => DeviceBudget::for_pci(pin, bytes),
        None => DeviceBudget::software(bytes),
    }
}

// Learn driver-specific VkMemoryRequirements sizes from a small probe.
// Its arena is destroyed before the three-client trial starts.
fn geometry(pci: Option<&str>) -> Result<(u64, u64)> {
    let probe = account(pci, 8 << 20)?;
    let mut arena = probe.arena(8 << 20)?;
    let src = arena.alloc(SIZE)?;
    arena.write(src, 0, &[0x5a; SIZE])?;
    let s = inspect(&arena)?;
    check(
        s.logical_bytes == SIZE as u64 && s.staging_bytes >= SIZE as u64,
        "invalid probe",
    )?;
    let shared = arena.alloc_shared(SIZE)?;
    arena.free(shared)?;
    check(
        inspect(&arena)?.cached_bytes == s.live_allocation_bytes,
        "shared cache unavailable or different buffer geometry",
    )?;
    drop(arena);
    check(probe.stats().reserved_bytes == 0, "probe left a charge")?;
    Ok((s.live_allocation_bytes, s.staging_bytes))
}

fn verify_copy(arena: &mut Arena, src: u64, dst: u64, salt: u8) -> Result<()> {
    let bytes: Vec<_> = (0..SIZE)
        .map(|i| (i as u8).wrapping_mul(37) ^ salt)
        .collect();
    arena.write(src, 0, &bytes)?;
    arena.copy(src, dst, 0, 0, SIZE)?;
    let mut output = vec![0u8; SIZE];
    arena.read(dst, 0, &mut output)?;
    check(output == bytes, "copy readback mismatch")
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [target] = args.as_slice() else {
        return Err("usage: budget <PCI> | --software".into());
    };
    let pci = if target == "--software" {
        None
    } else {
        std::env::var("GCL_REQUIRE_PCI")
            .map_err(|_| "set GCL_REQUIRE_PCI to the selected adapter")?;
        Some(target.as_str())
    };
    let (q, stage) = geometry(pci)?;
    let limit = 5 * q + stage;
    let budget = account(pci, limit)?;
    let mut a = budget.arena(2 * q + stage)?;
    let mut b = budget.clone().arena(2 * q)?;
    let mut c = budget.arena(2 * q)?;

    let src = a.alloc(SIZE)?;
    let dst = a.alloc(SIZE)?;
    verify_copy(&mut a, src, dst, 0x53)?;
    let a_before = inspect(&a)?;
    check(
        a_before.client.reserved_bytes == 2 * q + stage,
        "unaccounted copy staging",
    )?;

    let first = b.alloc_shared(SIZE)?;
    let second = b.alloc_shared(SIZE)?;
    b.write(first, 0, &[0x97; SIZE])?;
    let b_before = inspect(&b)?;
    expect_limit(b.alloc_shared(SIZE), "client")?;
    check(
        inspect(&b)? == b_before,
        "failed request leaked client credit",
    )?;
    b.map_shared(first)?;
    check(
        b.free(first).is_err() && inspect(&b)? == b_before,
        "borrowed memory refunded",
    )?;
    b.unmap_shared(first)?;
    b.free(first)?;
    check(
        inspect(&b)?.cached_bytes == q && b.free(first).is_err(),
        "invalid cache charge",
    )?;

    // A cached allocation in B still occupies device credit. C has local
    // room for a second buffer but may not spend B's cache reservation.
    let held = c.alloc_shared(SIZE)?;
    let c_before = inspect(&c)?;
    check(
        budget.stats().reserved_bytes == limit,
        "device limit not reached",
    )?;
    expect_limit(c.alloc_shared(SIZE), "device")?;
    check(
        inspect(&c)? == c_before && budget.stats().reserved_bytes == limit,
        "device rejection leaked credit",
    )?;
    verify_copy(&mut a, src, dst, 0xea)?;
    check(inspect(&a)? == a_before, "other client changed A")?;

    let replacement = b.alloc_shared(SIZE)?;
    let mut bytes = [0xff; SIZE];
    b.read(replacement, 0, &mut bytes)?;
    check(
        replacement != first
            && bytes == [0; SIZE]
            && b.reuse_stats().hits == 1
            && inspect(&b)? == b_before
            && budget.stats().reserved_bytes == limit,
        "cached allocation reused incorrectly",
    )?;
    expect_limit(b.alloc_shared(SIZE), "client")?;
    b.free(replacement)?;
    b.release_idle()?;
    check(
        budget.stats().reserved_bytes == limit - q,
        "trim did not release memory",
    )?;
    let extra = c.alloc_shared(SIZE)?;
    c.free(held)?;
    c.free(extra)?;
    drop(c);
    check(
        budget.stats().reserved_bytes == 3 * q + stage,
        "idle memory survived teardown",
    )?;

    // A fresh staging allocation is subject to the very same client limit.
    b.free(second)?;
    b.release_idle()?;
    let left = b.alloc(SIZE)?;
    let right = b.alloc(SIZE)?;
    let before = b.submissions();
    expect_limit(b.write(left, 0, &[1; SIZE]), "client")?;
    check(
        b.submissions() == before && inspect(&b)?.staging_bytes == 0,
        "failed staging submitted work",
    )?;
    b.free(left)?;
    b.free(right)?;
    a.free(src)?;
    a.free(dst)?;
    check(
        budget.stats().reserved_bytes == stage,
        "staging credit missing",
    )?;
    a.release_idle()?;
    check(
        inspect(&a)?.client.reserved_bytes == 0
            && inspect(&b)?.client.reserved_bytes == 0
            && budget.stats().reserved_bytes == 0,
        "budget leak",
    )?;
    println!(
        "PASS budget target={target} clients=3 logical_buffer_bytes={SIZE} allocation_bytes={q} staging_bytes={stage} device_limit_bytes={limit} client_rejections=3 device_rejections=1 reuse_hits=1 copies_verified=2 final_reserved_bytes=0"
    );
    Ok(())
}
