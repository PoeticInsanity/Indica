// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::CStr;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_A as Item, PDH_FMT_LARGE, PDH_HCOUNTER,
    PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterA, PdhCloseQuery, PdhCollectQueryData,
    PdhGetFormattedCounterArrayA, PdhOpenQueryA,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Figures {
    pub(crate) ours_card: u64,
    pub(crate) ours_pc: u64,
    pub(crate) every_card: u64,
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_MOVED_BY_KERNEL").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "card memory: what of this process lies on the card is read from the system's own counters of the \
             card's memory by process (GPU Process Memory, GPU Adapter Memory), and the memory moved out is what the \
             system counts for this process on the card and those counters do not; NVML's figure less the others' at \
             the first line where they cannot be read (COROQ_MOVED_BY_KERNEL: on unless 0)"
        );
        on
    })
}

struct Query {
    handle: PDH_HQUERY,
    counters: [PDH_HCOUNTER; 3],
    buffer: Vec<u64>,
}

unsafe impl Send for Query {}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.handle) };
    }
}

const PATHS: [&CStr; 3] = [
    c"\\GPU Process Memory(*)\\Dedicated Usage",
    c"\\GPU Process Memory(*)\\Shared Usage",
    c"\\GPU Adapter Memory(*)\\Dedicated Usage",
];

impl Query {
    fn open() -> Option<Query> {
        let mut handle = null_mut();
        if unsafe { PdhOpenQueryA(null(), 0, &mut handle) } != 0 {
            return None;
        }
        let mut query = Query { handle, counters: [null_mut(); 3], buffer: Vec::new() };
        for (path, counter) in PATHS.iter().zip(query.counters.iter_mut()) {
            if unsafe { PdhAddEnglishCounterA(handle, path.as_ptr().cast(), 0, counter) } != 0 {
                return None;
            }
        }
        Some(query)
    }

    fn rows(&mut self, which: usize, mut each: impl FnMut(&str, i64)) -> bool {
        let counter = self.counters[which];
        let (mut bytes, mut count) = (0u32, 0u32);
        let status = unsafe { PdhGetFormattedCounterArrayA(counter, PDH_FMT_LARGE, &mut bytes, &mut count, null_mut()) };
        if status != PDH_MORE_DATA || bytes == 0 || bytes > 16 << 20 {
            return false;
        }
        let capacity = bytes as usize;
        self.buffer.resize(capacity.div_ceil(size_of::<u64>()), 0);
        let items = self.buffer.as_mut_ptr().cast::<Item>();
        let status = unsafe { PdhGetFormattedCounterArrayA(counter, PDH_FMT_LARGE, &mut bytes, &mut count, items) };
        let (used, count) = (bytes as usize, count as usize);
        if status != 0 || used > capacity || count > used / size_of::<Item>() {
            return false;
        }
        let rows = unsafe { std::slice::from_raw_parts(items, count) };
        let names = items.addr() + size_of_val(rows)..items.addr() + used;
        for row in rows {
            if !matches!(row.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA)
                || !names.contains(&row.szName.addr())
            {
                continue;
            }
            let tail = unsafe { std::slice::from_raw_parts(row.szName, names.end - row.szName.addr()) };
            if let Some(name) = CStr::from_bytes_until_nul(tail).ok().and_then(|n| n.to_str().ok()) {
                each(name, unsafe { row.FmtValue.Anonymous.largeValue });
            }
        }
        true
    }
}

pub(crate) fn luid_text(high: i32, low: u32) -> String {
    format!("luid_0x{:08x}_0x{low:08x}_", high as u32)
}

pub(crate) fn of_process(name: &str, pid: u32, luid: &str) -> bool {
    name.strip_prefix("pid_")
        .and_then(|rest| rest.split_once('_'))
        .is_some_and(|(id, rest)| id.parse::<u32>().ok() == Some(pid) && rest.to_ascii_lowercase().starts_with(luid))
}

pub(crate) fn of_adapter(name: &str, luid: &str) -> bool {
    name.to_ascii_lowercase().starts_with(luid)
}

static QUERY: Mutex<Option<Query>> = Mutex::new(None);
static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn read() -> Option<Figures> {
    use std::sync::atomic::Ordering::Relaxed;
    if FAILED.load(Relaxed) || !on() {
        return None;
    }
    let mut query = QUERY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if query.is_none() {
        *query = Query::open();
        if query.is_none() {
            FAILED.store(true, Relaxed);
            tracing::info!("card memory: the system's counters of the card's memory by process cannot be read; NVML's figure is used where there is one");
            return None;
        }
    }
    figures(query.as_mut()?)
}

pub(crate) fn read_if_open() -> Option<Figures> {
    figures(QUERY.try_lock().ok()?.as_mut()?)
}

fn figures(q: &mut Query) -> Option<Figures> {
    let host = crate::host::host()?;
    let luid = unsafe { host.device.GetAdapterLuid() };
    let luid = luid_text(luid.HighPart, luid.LowPart);
    let pid = std::process::id();
    if unsafe { PdhCollectQueryData(q.handle) } != 0 {
        return None;
    }
    let mut f = Figures::default();
    let mut seen = [false; 3];
    for (which, seen) in seen.iter_mut().enumerate() {
        *seen = q.rows(which, |name, value| {
            let value = value.max(0) as u64;
            match which {
                0 if of_process(name, pid, &luid) => f.ours_card += value,
                1 if of_process(name, pid, &luid) => f.ours_pc += value,
                2 if of_adapter(name, &luid) => f.every_card += value,
                _ => {}
            }
        });
    }
    believed(seen, f)
}

fn believed(seen: [bool; 3], f: Figures) -> Option<Figures> {
    (seen.iter().all(|&s| s) && f.every_card > 0 && f.ours_card > 0).then_some(f)
}

pub(crate) fn moved(ours_by_system: u64, f: &Figures) -> u64 {
    ours_by_system.saturating_sub(f.ours_card)
}

#[test]
fn the_counters_names_are_matched_to_this_process_and_card() {
    let luid = luid_text(0, 0x11e33);
    assert_eq!(luid, "luid_0x00000000_0x00011e33_");
    assert!(of_process("pid_4242_luid_0x00000000_0x00011E33_phys_0", 4242, &luid));
    assert!(!of_process("pid_4243_luid_0x00000000_0x00011E33_phys_0", 4242, &luid));
    assert!(!of_process("pid_4242_luid_0x00000000_0x0001B394_phys_0", 4242, &luid));
    assert!(of_adapter("luid_0x00000000_0x00011E33_phys_0", &luid));
    assert!(!of_adapter("luid_0x00000000_0x0001B394_phys_0", &luid));
    let f = Figures { ours_card: 9000 << 20, ours_pc: 700 << 20, every_card: 12000 << 20 };
    assert_eq!(moved(9100 << 20, &f), 100 << 20);
    assert_eq!(moved(8000 << 20, &f), 0);
    assert_eq!(believed([true; 3], f), Some(f));
    assert_eq!(believed([true, false, true], f), None);
    assert_eq!(believed([true; 3], Figures { every_card: 0, ..f }), None, "no program on the card");
    assert_eq!(believed([true; 3], Figures { ours_card: 0, ..f }), None, "this process not among them");
}
