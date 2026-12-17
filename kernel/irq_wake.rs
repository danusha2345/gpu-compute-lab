// SPDX-License-Identifier: GPL-2.0-only
/// Called after decoding the device-specific cause, before consuming it.
/// 0: unrelated, 1: acknowledge only, 2: acknowledge, advance seq and wake.
/// observed_generation comes from the source binding, never from a client.
/// An untagged delayed interrupt may still wake the task spuriously.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_gr_irq_route(
    owned: u32,
    observed_generation: u64,
    active_generation: u64,
) -> i32 {
    match owned {
        0 => 0,
        1 if active_generation != 0 && active_generation == observed_generation => 2,
        1 => 1,
        _ => -22,
    }
}

/// Predicate for the adapter's interruptible wait queue. Read the current
/// pair after wait queue insertion and again whenever the task wakes up.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_gr_irq_changed(expected: u64, before: u64, active: u64, current: u64) -> i32 {
    i32::from(expected == 0 || expected != active || before != current || current == u64::MAX)
}
