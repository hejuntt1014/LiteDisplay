#![cfg_attr(not(test), no_std)]
// WDF serializes access through the per-device lock in Driver.cpp.
// 0 = no change, 1 = attach, 2 = detach, 3 = busy, 4 = denied.
#[unsafe(no_mangle)]
pub extern "C" fn lite_action(owner: usize, caller: usize, create: bool) -> u32 {
    match (owner, caller, create) {
        (_, 0, _) => 4,
        (0, _, true) => 1,
        (0, _, false) => 0,
        (a, b, true) if a == b => 0,
        (_, _, true) => 3,
        (a, b, false) if a == b => 2,
        _ => 4,
    }
}
#[test]
fn isolation() {
    assert_eq!(lite_action(1, 2, false), 4);
    assert_eq!(lite_action(1, 2, true), 3);
    assert_eq!(lite_action(1, 1, false), 2)
}
#[test]
fn lifecycle() {
    assert_eq!(lite_action(0, 1, true), 1);
    assert_eq!(lite_action(1, 1, true), 0);
    assert_eq!(lite_action(0, 1, false), 0);
    assert_eq!(lite_action(0, 0, true), 4)
}

type Step = extern "C" fn(usize) -> i32;
/// The native bridge owns all COM references. 0 = processed, 1 = pending,
/// negative = abandoned. Check cancellation even on a continuously busy chain.
#[unsafe(no_mangle)]
pub extern "C" fn lite_pump(ctx: usize, stopped: Step, acquire: Step, wait: Step) -> u64 {
    let mut processed = 0u64;
    while stopped(ctx) == 0 {
        match acquire(ctx) {
            0 => processed = processed.wrapping_add(1),
            1 if wait(ctx) == 0 => continue,
            _ => break,
        }
    }
    processed
}

#[cfg(test)]
mod pump_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    extern "C" fn ok(_: usize) -> i32 {
        0
    }
    extern "C" fn stop(_: usize) -> i32 {
        -1
    }
    extern "C" fn pending(_: usize) -> i32 {
        1
    }
    #[test]
    fn busy_cancel() {
        static N: AtomicUsize = AtomicUsize::new(0);
        extern "C" fn cancelled(_: usize) -> i32 {
            (N.fetch_add(1, SeqCst) >= 5) as i32
        }
        assert_eq!(lite_pump(0, cancelled, ok, stop), 5);
    }
    #[test]
    fn pending_cancel() {
        assert_eq!(lite_pump(0, ok, pending, stop), 0)
    }
    #[test]
    fn lost() {
        assert_eq!(lite_pump(0, ok, stop, ok), 0)
    }
}
mod limits;
