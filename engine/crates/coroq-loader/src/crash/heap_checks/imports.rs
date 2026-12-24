// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CStr, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW, GetModuleHandleW, GetProcAddress,
};
use windows_sys::Win32::System::Memory::{
    MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualProtect, VirtualQuery,
};
use windows_sys::core::{PCWSTR, w};

const LIBRARIES: [&[u8]; 4] = [b"kernel32", b"kernelbase", b"api-ms-win-core-heap", b"ntdll"];
const DESCRIPTOR: usize = 20;
const MOST_MODULES: usize = 1024;
const RUNS: u32 = 0xF0;

pub(super) type Names = [&'static CStr; 2];

struct Call {
    names: Names,
    places: Vec<usize>,
    hook: usize,
}

struct Bound {
    calls: Vec<Call>,
    left_alone: [usize; 4],
}

static BOUND: OnceLock<Bound> = OnceLock::new();
static SLOTS: AtomicUsize = AtomicUsize::new(0);

fn module(name: PCWSTR) -> usize {
    unsafe { GetModuleHandleW(name) as usize }
}

pub(super) fn found_in(module: usize, name: &CStr) -> Option<usize> {
    unsafe { GetProcAddress(module as *mut c_void, name.as_ptr().cast()) }.map(|at| at as usize)
}

pub(super) fn system() -> [usize; 3] {
    [module(w!("ntdll.dll")), module(w!("kernel32.dll")), module(w!("kernelbase.dll"))]
}

pub(super) fn hook(calls: impl Iterator<Item = (Names, usize)>, ours_too: bool) -> (usize, usize) {
    let system = system();
    let places = |names: Names| {
        let all = system.iter().flat_map(|&module| names.map(|name| found_in(module, name)));
        all.flatten().collect()
    };
    let calls = calls.map(|(names, hook)| Call { names, places: places(names), hook }).collect();
    let [ntdll, kernel32, kernelbase] = system;
    let ours = if ours_too { 0 } else { module(std::ptr::null()) };
    let left_alone = [ntdll, kernel32, kernelbase, ours];
    if BOUND.set(Bound { calls, left_alone }).is_err() {
        return (0, 0);
    }
    watch_loads();
    let modules = loaded();
    modules.iter().for_each(|&module| patch_if_still_there(module));
    (modules.len(), slots())
}

pub(super) fn slots() -> usize {
    SLOTS.load(Relaxed)
}

fn patch_if_still_there(module: usize) {
    let mut held = std::ptr::null_mut();
    if unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, module as PCWSTR, &mut held) } != 0 {
        unsafe {
            patch(held as usize);
            FreeLibrary(held);
        }
    }
}

fn loaded() -> Vec<usize> {
    use windows_sys::Win32::System::ProcessStatus::K32EnumProcessModules;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut modules = vec![0usize; MOST_MODULES];
    let (bytes, mut needed) = (size_of_val(&modules[..]) as u32, 0);
    if unsafe { K32EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr().cast(), bytes, &mut needed) } == 0 {
        return Vec::new();
    }
    modules.truncate(needed as usize / size_of::<usize>());
    modules
}

fn watch_loads() {
    type Register = unsafe extern "system" fn(u32, usize, *mut c_void, *mut *mut c_void) -> i32;
    let Some(register) = found_in(module(w!("ntdll.dll")), c"LdrRegisterDllNotification") else { return };
    let register: Register = unsafe { std::mem::transmute(register) };
    let mut cookie = std::ptr::null_mut();
    unsafe { register(0, on_load as *const () as usize, std::ptr::null_mut(), &mut cookie) };
}

unsafe extern "system" fn on_load(reason: u32, data: *const usize, _context: *mut c_void) {
    const LOADED: u32 = 1;
    const BASE: usize = 3;
    if reason == LOADED && !data.is_null() {
        unsafe { patch(data.add(BASE).read()) };
    }
}

unsafe fn text<'a>(at: usize) -> &'a [u8] {
    unsafe { CStr::from_ptr(at as *const _) }.to_bytes()
}

unsafe fn patch(base: usize) {
    let Some(bound) = BOUND.get() else { return };
    if base == 0 || bound.left_alone.contains(&base) {
        return;
    }
    let half = |at: usize| unsafe { (at as *const u32).read_unaligned() } as usize;
    let nt = base + half(base + 0x3C);
    let (rva, len) = (half(nt + 0x90), half(nt + 0x94));
    if rva == 0 {
        return;
    }
    for descriptor in (base + rva..base + rva + len).step_by(DESCRIPTOR) {
        let [names, library, slots] = [0, 12, 16].map(|field| half(descriptor + field));
        if library == 0 || slots == 0 {
            break;
        }
        let library = unsafe { text(base + library) }.to_ascii_lowercase();
        if names == 0 || !LIBRARIES.iter().any(|start| library.starts_with(start)) {
            continue;
        }
        for i in 0.. {
            let name = unsafe { ((base + names + 8 * i) as *const usize).read_unaligned() };
            if name == 0 {
                break;
            }
            if name >> 63 == 0 {
                unsafe { replace(bound, text(base + name + 2), base + slots + 8 * i) };
            }
        }
    }
}

unsafe fn replace(bound: &Bound, name: &[u8], slot: usize) {
    let named = |call: &&Call| call.names.iter().any(|known| known.to_bytes() == name);
    let Some(call) = bound.calls.iter().find(named) else { return };
    let cell = unsafe { &*(slot as *const AtomicUsize) };
    if !call.places.contains(&cell.load(Relaxed)) {
        return;
    }
    let at = slot as *const c_void;
    let mut page = MEMORY_BASIC_INFORMATION::default();
    unsafe { VirtualQuery(at, &mut page, size_of::<MEMORY_BASIC_INFORMATION>()) };
    let open = if page.Protect & RUNS != 0 { PAGE_EXECUTE_READWRITE } else { PAGE_READWRITE };
    let mut before = 0;
    if unsafe { VirtualProtect(at, 8, open, &mut before) } != 0 {
        cell.store(call.hook, Relaxed);
        unsafe { VirtualProtect(at, 8, before, &mut before) };
        SLOTS.fetch_add(1, Relaxed);
    }
}
