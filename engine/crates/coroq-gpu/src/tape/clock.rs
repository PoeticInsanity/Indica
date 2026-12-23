// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::CStr;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

const COUNTER: &CStr = c"QueryPerformanceCounter";

static STATE: AtomicI64 = AtomicI64::new(0);

fn counted() -> i64 {
    let mut now = 0;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut now) };
    now
}

fn title_now() -> i64 {
    let state = STATE.load(Relaxed);
    if state < 0 { -state } else { counted() - state }
}

extern "system" fn title_counter(out: *mut i64) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe { out.write(title_now()) };
    1
}

pub(super) struct Stopped;

pub(super) fn stopped() -> Stopped {
    STATE.store(-title_now(), Relaxed);
    Stopped
}

pub(super) fn is_stopped() -> bool {
    STATE.load(Relaxed) < 0
}

impl Drop for Stopped {
    fn drop(&mut self) {
        STATE.store(counted() + STATE.load(Relaxed), Relaxed);
    }
}

pub fn counter_for(name: &str) -> Option<usize> {
    (super::on() && name.as_bytes() == COUNTER.to_bytes()).then_some(title_counter as *const () as usize)
}

unsafe fn slot_of(module: *const u8, name: &CStr) -> Option<*mut usize> {
    const DIRECTORIES: usize = 24 + 112;
    const IMPORTS: usize = 1;
    const DESCRIPTOR: usize = 20;
    const BY_NUMBER: u64 = 1 << 63;
    let word = |at: usize| unsafe { module.add(at).cast::<u32>().read_unaligned() } as usize;
    let mut descriptor = word(word(0x3c) + DIRECTORIES + 8 * IMPORTS);
    while descriptor != 0 && word(descriptor + 16) != 0 {
        let names = if word(descriptor) != 0 { word(descriptor) } else { word(descriptor + 16) };
        for n in 0.. {
            let thunk = unsafe { module.add(names + 8 * n).cast::<u64>().read_unaligned() };
            if thunk == 0 {
                break;
            }
            if thunk & BY_NUMBER == 0 && unsafe { CStr::from_ptr(module.add(thunk as usize + 2).cast()) } == name {
                return Some(unsafe { module.add(word(descriptor + 16) + 8 * n) }.cast_mut().cast());
            }
        }
        descriptor += DESCRIPTOR;
    }
    None
}

pub fn give_counter(module: *const u8) {
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    if !super::on() {
        return;
    }
    let Some(slot) = (unsafe { slot_of(module, COUNTER) }) else { return };
    let mut before = 0;
    unsafe {
        if VirtualProtect(slot.cast(), size_of::<usize>(), PAGE_READWRITE, &mut before) != 0 {
            slot.write(title_counter as *const () as usize);
            VirtualProtect(slot.cast(), size_of::<usize>(), before, &mut before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_titles_clock_stands_still_while_it_is_stopped() {
        let read = || {
            let mut now = 0;
            assert_eq!(title_counter(&mut now), 1);
            now
        };
        let before = read();
        let stopped = stopped();
        let still = read();
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(read(), still);
        assert!(is_stopped() && crate::diag::stall::feeds_title_watchdog());
        drop(stopped);
        assert!(!is_stopped());
        let after = read();
        let mut hz = 0;
        unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut hz) };
        assert!(before <= still && still <= after && after - still < hz / 50, "{before} {still} {after}");
        assert_eq!(title_counter(std::ptr::null_mut()), 0);
    }

    #[test]
    fn an_import_is_found_by_its_name() {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        let module = unsafe { GetModuleHandleW(std::ptr::null()) }.cast::<u8>().cast_const();
        let slot = unsafe { slot_of(module, COUNTER) }.expect("this program reads the counter");
        let kernel: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
        let known = unsafe { GetProcAddress(GetModuleHandleW(kernel.as_ptr()), COUNTER.as_ptr().cast()) };
        assert_eq!(Some(unsafe { slot.read() }), known.map(|f| f as *const () as usize));
        assert!(unsafe { slot_of(module, c"NoSuchFunctionIsThere") }.is_none());
    }
}
