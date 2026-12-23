// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Memory::{HEAP_NO_SERIALIZE, HeapAlloc, HeapFree, HeapReAlloc, HeapSize};

const MODULES: usize = 32;
const TOLD: usize = 10;

static HELD: [[AtomicI64; 2]; MODULES] = [const { [const { AtomicI64::new(0) }; 2] }; MODULES];
static ASKERS: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());

thread_local! {
    static HERE: Cell<i64> = const { Cell::new(0) };
}

pub(super) fn here() -> i64 {
    HERE.get()
}

macro_rules! hooks {
    ($($n:literal)*) => {
        [$([
            allocate::<$n> as *const () as usize,
            reallocate::<$n> as *const () as usize,
            free::<$n> as *const () as usize,
        ]),*]
    };
}

fn hooks() -> [[usize; 3]; MODULES] {
    hooks!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31)
}

fn call(name: &[u8]) -> Option<usize> {
    match name {
        b"HeapAlloc" | b"RtlAllocateHeap" => Some(0),
        b"HeapReAlloc" | b"RtlReAllocateHeap" => Some(1),
        b"HeapFree" | b"RtlFreeHeap" => Some(2),
        _ => None,
    }
}

fn watched(path: &str) -> Option<&str> {
    let mut parts = path.rsplit(['\\', '/']);
    let name = parts.next().filter(|name| !name.is_empty())?;
    let windows = parts.next().is_some_and(|folder| folder.eq_ignore_ascii_case("system32"));
    let lower = name.to_ascii_lowercase();
    (!windows || ["d3d", "dxgi", "ucrtbase"].iter().any(|&start| lower.starts_with(start))).then_some(name)
}

pub(super) fn hook(base: usize, name: &[u8], path: &str) -> Option<usize> {
    let (call, module) = (call(name)?, watched(path)?);
    let mut askers = ASKERS.lock().unwrap_or_else(|e| e.into_inner());
    let n = askers.iter().position(|a| a.0 == base).or_else(|| {
        (askers.len() < MODULES).then(|| {
            askers.push((base, module.to_owned()));
            askers.len() - 1
        })
    })?;
    Some(hooks()[n][call])
}

fn count(n: usize, bytes: i64, blocks: i64) {
    HELD[n][0].fetch_add(bytes, Relaxed);
    HELD[n][1].fetch_add(blocks, Relaxed);
    HERE.set(HERE.get() + bytes);
}

unsafe fn size(heap: HANDLE, flags: u32, block: *const c_void) -> i64 {
    if block.is_null() {
        return 0;
    }
    match unsafe { HeapSize(heap, flags & HEAP_NO_SERIALIZE, block) } {
        usize::MAX => 0,
        bytes => bytes as i64,
    }
}

unsafe extern "system" fn allocate<const N: usize>(heap: HANDLE, flags: u32, bytes: usize) -> *mut c_void {
    let made = unsafe { HeapAlloc(heap, flags, bytes) };
    if !made.is_null() {
        count(N, bytes as i64, 1);
    }
    made
}

unsafe extern "system" fn reallocate<const N: usize>(
    heap: HANDLE,
    flags: u32,
    block: *const c_void,
    bytes: usize,
) -> *mut c_void {
    let before = unsafe { size(heap, flags, block) };
    let made = unsafe { HeapReAlloc(heap, flags, block, bytes) };
    if !made.is_null() {
        count(N, bytes as i64 - before, 0);
    }
    made
}

unsafe extern "system" fn free<const N: usize>(heap: HANDLE, flags: u32, block: *const c_void) -> i32 {
    let bytes = unsafe { size(heap, flags, block) };
    let done = unsafe { HeapFree(heap, flags, block) };
    if done != 0 && !block.is_null() {
        count(N, -bytes, -1);
    }
    done
}

fn by_module() -> Vec<(String, i64, i64)> {
    let names: Vec<String> = ASKERS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|a| a.1.clone()).collect();
    let mut out: Vec<(String, i64, i64)> = names
        .into_iter()
        .zip(&HELD)
        .map(|(name, held)| (name, held[0].load(Relaxed), held[1].load(Relaxed)))
        .collect();
    out.sort_by_key(|m| std::cmp::Reverse(m.1));
    out
}

pub(super) fn line() {
    use std::fmt::Write;
    let modules = by_module();
    let mut text = String::new();
    for (name, bytes, blocks) in modules.iter().take(TOLD) {
        let _ = write!(text, "{}{name} {} in {blocks}", if text.is_empty() { "" } else { ", " }, bytes >> 20);
    }
    tracing::info!(
        "memory owners: the system's heaps by the module that asked, MB held in blocks: {text}; {} modules watched, \
         {} MB in all",
        modules.len(),
        modules.iter().map(|m| m.1).sum::<i64>() >> 20,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{HeapCreate, HeapDestroy};

    #[test]
    fn the_driver_and_the_graphics_runtime_are_watched_and_not_the_rest_of_windows() {
        let driver = r"C:\Windows\System32\DriverStore\FileRepository\nv_dispi.inf_amd64_0\nvwgf2umx.dll";
        assert_eq!(watched(driver), Some("nvwgf2umx.dll"));
        assert_eq!(watched(r"C:\Windows\SYSTEM32\d3d12.dll"), Some("d3d12.dll"));
        assert_eq!(watched(r"D:\Coroq\native\D3D12Core.dll"), Some("D3D12Core.dll"));
        assert_eq!(watched(r"C:\Windows\System32\combase.dll"), None);
        assert_eq!(watched(""), None);
    }

    #[test]
    fn each_module_is_told_what_it_holds_through_its_own_hooks() {
        type Allocate = unsafe extern "system" fn(HANDLE, u32, usize) -> *mut c_void;
        type Reallocate = unsafe extern "system" fn(HANDLE, u32, *const c_void, usize) -> *mut c_void;
        type Free = unsafe extern "system" fn(HANDLE, u32, *const c_void) -> i32;
        let (first, second) = (usize::MAX - 1, usize::MAX - 2);
        let name = |base: usize| format!("module-{base:x}.dll");
        let path = |base: usize| format!("C:\\Somewhere\\{}", name(base));
        let of = |base: usize, call: &str| hook(base, call.as_bytes(), &path(base)).unwrap();
        let held = |base: usize| {
            let told = by_module().into_iter().find(|m| m.0 == name(base)).unwrap();
            (told.1, told.2)
        };
        assert_eq!(hook(first, b"VirtualAlloc", &path(first)), None);
        assert_eq!(hook(first, b"HeapCreate", &path(first)), None);
        assert_eq!(of(first, "HeapAlloc"), of(first, "RtlAllocateHeap"));
        assert_ne!(of(first, "HeapAlloc"), of(second, "HeapAlloc"));
        let before = here();
        unsafe {
            let heap = HeapCreate(0, 0, 0);
            let allocate: Allocate = std::mem::transmute(of(first, "HeapAlloc"));
            let reallocate: Reallocate = std::mem::transmute(of(first, "HeapReAlloc"));
            let free: Free = std::mem::transmute(of(first, "HeapFree"));
            let other: Allocate = std::mem::transmute(of(second, "HeapAlloc"));
            let one = allocate(heap, 0, 1000);
            let two = allocate(heap, 0, 50);
            assert!(!other(heap, 0, 7).is_null());
            assert_eq!((held(first), held(second)), ((1050, 2), (7, 1)));
            assert_eq!(here() - before, 1057, "what both asked for in this thread");
            let one = reallocate(heap, 0, one, 3000);
            assert_eq!(held(first), (3050, 2));
            assert_ne!(free(heap, 0, one), 0);
            assert_ne!(free(heap, 0, two), 0);
            free(heap, 0, std::ptr::null());
            assert_eq!((held(first), held(second)), ((0, 0), (7, 1)));
            HeapDestroy(heap);
        }
    }
}
