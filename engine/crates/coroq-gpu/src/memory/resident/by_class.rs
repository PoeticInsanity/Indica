// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;

const CLASSES: usize = 5;
const PROCESS_SEGMENT_GROUP: u32 = 9;
const PROCESS_QUERY_INFORMATION: u32 = 0x400;

#[repr(C)]
struct Statistics {
    kind: u32,
    luid: [u32; 2],
    process: *mut c_void,
    result: [u64; 97],
    asked_for: [u32; 2],
    room: [u64; 32],
}

const _: () = assert!(std::mem::offset_of!(Statistics, process) == 0x10);
const _: () = assert!(std::mem::offset_of!(Statistics, result) == 0x18);
const _: () = assert!(std::mem::offset_of!(Statistics, asked_for) == 0x320);

struct System {
    query: unsafe extern "system" fn(*mut Statistics) -> i32,
    process: *mut c_void,
}

unsafe impl Send for System {}
unsafe impl Sync for System {}

fn system() -> Option<&'static System> {
    static SYSTEM: OnceLock<Option<System>> = OnceLock::new();
    SYSTEM
        .get_or_init(|| {
            use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess};
            type Query = unsafe extern "system" fn(*mut Statistics) -> i32;
            unsafe {
                let query = crate::platform::proc_address("gdi32.dll", c"D3DKMTQueryStatistics")?;
                let process = OpenProcess(PROCESS_QUERY_INFORMATION, 0, GetCurrentProcessId());
                let query = std::mem::transmute::<*const c_void, Query>(query);
                (!process.is_null()).then_some(System { query, process })
            }
        })
        .as_ref()
}

fn moved_out_of(result: &[u64]) -> [u64; CLASSES] {
    std::array::from_fn(|class| result[3 + class])
}

fn moved_out() -> Option<[u64; CLASSES]> {
    let system = system()?;
    let luid = unsafe { crate::host::host()?.device.GetAdapterLuid() };
    let mut asked = Statistics {
        kind: PROCESS_SEGMENT_GROUP,
        luid: [luid.LowPart, luid.HighPart as u32],
        process: system.process,
        result: [0; 97],
        asked_for: [0; 2],
        room: [0; 32],
    };
    (unsafe { (system.query)(&mut asked) } >= 0).then(|| moved_out_of(&asked.result))
}

pub(super) fn shown() -> Option<u64> {
    if !crate::memory::hybrid::residency_priority() || !crate::memory::card_budget::by_class() {
        return None;
    }
    moved_out().map(|[_, low, ..]| low)
}

fn told(out: [u64; CLASSES], by_class: bool) -> String {
    let [lowest, low, normal, high, _] = out.map(|bytes| bytes >> 20);
    let [aside, shown, unnamed, ours] = if by_class {
        ["copies unused and textures kept aside", "textures shown", "what the driver keeps", "buffers and targets"]
    } else {
        ["copies unused", "textures kept aside", "textures shown, buffers and what the driver keeps", "targets"]
    };
    format!(
        "; out of it by the system's classes: lowest {lowest} MB ({aside}), low {low} ({shown}), normal {normal} \
         ({unnamed}), high {high} ({ours})"
    )
}

pub(super) fn text() -> String {
    if !crate::memory::hybrid::residency_priority() {
        return String::new();
    }
    moved_out().map_or_else(String::new, |out| told(out, crate::memory::card_budget::by_class()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_classes_follow_the_budget_the_demand_and_the_use() {
        let mut result = [0u64; 97];
        result[..8].copy_from_slice(&[14_687, 15_599, 14_323, 723, 0, 578, 0, 0]);
        assert_eq!(moved_out_of(&result), [723, 0, 578, 0, 0]);
    }

    #[test]
    fn a_line_names_what_each_class_holds() {
        let out = [768, 832, 181, 0, 0].map(|mb: u64| mb << 20);
        let line = told(out, true);
        assert!(line.contains("low 832 (textures shown), normal 181 (what the driver keeps), high 0 (buffers"), "{line}");
        let line = told(out, false);
        assert!(line.contains("normal 181 (textures shown, buffers and what the driver keeps), high 0 (targets)"), "{line}");
    }
}
