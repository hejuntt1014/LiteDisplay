//! Measurements belong to the entire stdio process, never a single monitor.
use serde_json::{Value, json};
use std::ffi::c_void;
#[derive(Default)]
#[repr(C)]
struct ProcessMemory {
    size: u32,
    faults: u32,
    peak: usize,
    working: usize,
    peak_paged: usize,
    paged: usize,
    peak_nonpaged: usize,
    nonpaged: usize,
    pagefile: usize,
    peak_pagefile: usize,
    private: usize,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn K32GetProcessMemoryInfo(h: *mut c_void, out: *mut ProcessMemory, size: u32) -> i32;
    fn GetProcessTimes(
        h: *mut c_void,
        start: *mut u64,
        end: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn GetProcessHandleCount(h: *mut c_void, count: *mut u32) -> i32;
}
pub(super) fn stats() -> Value {
    let mut value = json!({"pid":std::process::id()});
    unsafe {
        let p = GetCurrentProcess();
        let mut m = ProcessMemory {
            size: size_of::<ProcessMemory>() as u32,
            ..Default::default()
        };
        if K32GetProcessMemoryInfo(p, &mut m, m.size) != 0 {
            value["working_set_bytes"] = json!(m.working);
            value["private_bytes"] = json!(m.private);
        }
        let (mut a, mut b, mut k, mut u) = (0, 0, 0, 0);
        if GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u) != 0 {
            value["cpu_ms"] = json!((k + u) / 10000);
        }
        let mut count = 0;
        if GetProcessHandleCount(p, &mut count) != 0 {
            value["handles"] = json!(count);
        }
    }
    value
}
