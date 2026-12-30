// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::CStr;

use windows_sys::Wdk::System::Threading::{NtQueryInformationThread, ThreadBasicInformation};
use windows_sys::Win32::Foundation::{CloseHandle, FreeLibrary, HANDLE, HMODULE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT_FULL_AMD64, GetThreadContext, IMAGE_DIRECTORY_ENTRY_EXPORT, IMAGE_NT_HEADERS64,
};
use windows_sys::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW};
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_IMAGE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualQuery};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, GetProcessIdOfThread, OpenThread, ResumeThread, SuspendThread, THREAD_GET_CONTEXT,
    THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

use super::{Context16, STACK_BASE, STACK_RESERVED, ThreadBasics};
use crate::crash::{diagnostic_bytes, diagnostic_read, frames_while, locate, module_of};

const FRAMES: usize = 18;
const NEAR: usize = 0x400;
const COPIED: usize = 256 << 10;
const COPIED_OF_EACH: usize = 64 << 10;
const HEADERS_AT: usize = 0x3c;

#[repr(C)]
struct Exports {
    flags: u32,
    stamp: u32,
    version: [u16; 2],
    name: u32,
    base: u32,
    functions: u32,
    names: u32,
    functions_at: u32,
    names_at: u32,
    ordinals_at: u32,
}

pub fn stack_of(thread: u32) -> String {
    taken(thread, COPIED).map_or_else(String::new, Copy::read)
}

pub fn stacks_of(threads: &[u32]) -> Box<dyn FnOnce() -> Vec<(u32, String)> + Send> {
    let taken: Vec<(u32, Copy)> = threads.iter().filter_map(|&thread| Some((thread, taken(thread, COPIED_OF_EACH)?))).collect();
    Box::new(move || taken.into_iter().map(|(thread, copy)| (thread, copy.read())).collect())
}

fn taken(thread: u32, most: usize) -> Option<Copy> {
    if thread == unsafe { GetCurrentThreadId() } {
        return None;
    }
    let handle = unsafe { OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, thread) };
    if handle.is_null() {
        return None;
    }
    let copy = if unsafe { GetProcessIdOfThread(handle) == GetCurrentProcessId() } { Copy::of(handle, most) } else { None };
    unsafe { CloseHandle(handle) };
    copy
}

struct Kept(Vec<HMODULE>);

impl Kept {
    fn keeps(&mut self, address: usize) -> bool {
        let mut module: HMODULE = std::ptr::null_mut();
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
        let kept = unsafe { GetModuleHandleExW(flags, address as *const u16, &mut module) } != 0;
        self.0.extend(kept.then_some(module));
        kept || pages_at(address).is_some_and(|pages| pages.Type != MEM_IMAGE)
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.0.iter().for_each(|&module| _ = unsafe { FreeLibrary(module) });
    }
}

struct Copy {
    context: Context16,
    words: Vec<Sixteen>,
    from: usize,
    bytes: usize,
}

#[derive(Clone)]
#[repr(C, align(16))]
struct Sixteen([usize; 2]);

impl Copy {
    fn of(thread: HANDLE, most: usize) -> Option<Copy> {
        let mut copy = Copy {
            context: Context16(unsafe { std::mem::zeroed() }),
            words: vec![Sixteen([0; 2]); most / size_of::<Sixteen>()],
            from: 0,
            bytes: 0,
        };
        copy.context.0.ContextFlags = CONTEXT_FULL_AMD64;
        unsafe {
            if SuspendThread(thread) == u32::MAX {
                return None;
            }
            let whole = copy.take(thread);
            ResumeThread(thread);
            copy.words.truncate(copy.bytes.div_ceil(size_of::<Sixteen>()));
            copy.words.shrink_to_fit();
            whole.then_some(copy)
        }
    }

    fn read(self) -> String {
        let mut kept = Kept(Vec::with_capacity(FRAMES));
        let frames = self.walked(&mut kept);
        let places: Vec<String> = frames.iter().map(|&pc| named(pc as usize, &kept)).collect();
        places.join(" < ")
    }

    unsafe fn take(&mut self, thread: HANDLE) -> bool {
        let mut info: ThreadBasics = unsafe { std::mem::zeroed() };
        let (at, size) = ((&raw mut info).cast(), size_of::<ThreadBasics>() as u32);
        let status = unsafe { NtQueryInformationThread(thread, ThreadBasicInformation, at, size, std::ptr::null_mut()) };
        if status != 0 || info.teb.is_null() || unsafe { GetThreadContext(thread, &mut self.context.0) } == 0 {
            return false;
        }
        let of_the_teb = |at: usize| diagnostic_bytes(info.teb as usize + at * size_of::<usize>()).map(usize::from_le_bytes);
        let (Some(low), Some(high)) = (of_the_teb(STACK_RESERVED), of_the_teb(STACK_BASE)) else { return false };
        let from = self.context.0.Rsp as usize & !15;
        if !(low..high).contains(&from) {
            return false;
        }
        (self.from, self.bytes) = (from, (high - from).min(size_of_val(&self.words[..])).min(used_from(from)));
        let copy = unsafe { std::slice::from_raw_parts_mut(self.words.as_mut_ptr().cast(), self.bytes) };
        !copy.is_empty() && diagnostic_read(from, copy)
    }

    fn walked(mut self, kept: &mut Kept) -> Vec<u64> {
        let to = self.words.as_ptr() as usize;
        let was = self.from..self.from + self.bytes;
        let here = |at: usize| if was.contains(&at) { at - was.start + to } else { at };
        self.words.iter_mut().flat_map(|two| &mut two.0).for_each(|word| *word = here(*word));
        let c = &mut self.context.0;
        for register in
            [&mut c.Rsp, &mut c.Rbp, &mut c.Rbx, &mut c.Rsi, &mut c.Rdi, &mut c.R12, &mut c.R13, &mut c.R14, &mut c.R15]
        {
            *register = here(*register as usize) as u64;
        }
        frames_while(self.context.0, to..to + self.bytes, FRAMES, |pc| kept.keeps(pc as usize))
    }
}

fn used_from(at: usize) -> usize {
    let used = pages_at(at).filter(|pages| pages.State == MEM_COMMIT && pages.Protect == PAGE_READWRITE);
    used.map_or(0, |pages| pages.BaseAddress as usize + pages.RegionSize - at)
}

fn pages_at(address: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut pages: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let read = unsafe { VirtualQuery(address as *const _, &mut pages, size_of::<MEMORY_BASIC_INFORMATION>()) };
    (read != 0).then_some(pages)
}

fn named(address: usize, kept: &Kept) -> String {
    let place = locate(address);
    let base = module_of(address).filter(|module| kept.0.contains(module)).map(|module| module as usize);
    match base.and_then(|base| unsafe { export_before(base, address - base) }) {
        Some((name, past)) if past < NEAR => format!("{place} ({name}+{past:#x})"),
        _ => place,
    }
}

unsafe fn export_before(base: usize, rva: usize) -> Option<(String, usize)> {
    unsafe {
        let headers = &*((base + ((base + HEADERS_AT) as *const u32).read() as usize) as *const IMAGE_NT_HEADERS64);
        let room = headers.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT as usize];
        if room.VirtualAddress == 0 {
            return None;
        }
        let exports = &*((base + room.VirtualAddress as usize) as *const Exports);
        let count = exports.names as usize;
        let names = std::slice::from_raw_parts((base + exports.names_at as usize) as *const u32, count);
        let places = std::slice::from_raw_parts((base + exports.ordinals_at as usize) as *const u16, count);
        let functions =
            std::slice::from_raw_parts((base + exports.functions_at as usize) as *const u32, exports.functions as usize);
        let at = |n: usize| functions.get(usize::from(places[n])).map(|&at| at as usize);
        let nearest = (0..count).filter(|&n| at(n).is_some_and(|at| at <= rva)).max_by_key(|&n| at(n))?;
        let name = CStr::from_ptr((base + names[nearest] as usize) as *const i8);
        Some((name.to_string_lossy().into_owned(), rva - at(nearest)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use std::sync::mpsc::channel;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};

    #[test]
    fn an_export_is_found_by_an_address_inside_it() {
        let module = unsafe { GetModuleHandleW(windows_sys::w!("ntdll.dll")) };
        let at = unsafe { GetProcAddress(module, c"NtDelayExecution".as_ptr().cast()) }.expect("it is there") as usize;
        let (name, past) = unsafe { export_before(module as usize, at + 0x12 - module as usize) }.expect("one is before it");
        assert_eq!((&name[2..], past), ("DelayExecution", 0x12));
        assert!(unsafe { export_before(module as usize, 0) }.is_none());
    }

    #[test]
    fn a_thread_that_waits_is_seen_in_the_call_it_waits_in() {
        let (tell, told) = channel();
        let (let_go, held) = channel::<()>();
        let waiting = std::thread::spawn(move || {
            tell.send(unsafe { GetCurrentThreadId() }).unwrap();
            let _ = held.recv();
        });
        let thread = told.recv().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut stack = stack_of(thread);
        while !stack.contains("Wait") && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
            stack = stack_of(thread);
        }
        drop(let_go);
        waiting.join().unwrap();
        assert!(stack.starts_with("ntdll.dll+") && stack.contains(" < "), "{stack}");
        assert!(stack.split(" < ").next().unwrap().contains("Wait"), "{stack}");
        assert_eq!(stack_of(unsafe { GetCurrentThreadId() }), "", "its own stack is not taken");
        assert_eq!(stack_of(u32::MAX), "");
    }

    #[test]
    fn the_stacks_of_many_threads_are_taken_together_and_read_later() {
        static OVER: AtomicBool = AtomicBool::new(false);
        let (tell, told) = channel();
        let threads: Vec<_> = (0..40)
            .map(|_| {
                let tell = tell.clone();
                std::thread::spawn(move || {
                    tell.send(unsafe { GetCurrentThreadId() }).unwrap();
                    while !OVER.load(Relaxed) {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                })
            })
            .collect();
        let mut ids: Vec<u32> = threads.iter().map(|_| told.recv().unwrap()).collect();
        std::thread::sleep(std::time::Duration::from_millis(30));
        ids.extend([unsafe { GetCurrentThreadId() }, u32::MAX]);
        let read = stacks_of(&ids);
        OVER.store(true, Relaxed);
        threads.into_iter().for_each(|thread| thread.join().unwrap());
        let read = std::thread::spawn(read).join().unwrap();
        assert_eq!(read.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ids[..40], "neither its own nor one that is not there");
        let asleep = read.iter().filter(|(_, stack)| stack.starts_with("ntdll.dll+") && stack.contains("Wait")).count();
        assert!(asleep >= 36, "{asleep} of 40 seen asleep though all have ended: {:?}", read[0]);
    }

    #[test]
    fn a_thread_that_loads_modules_all_the_time_never_holds_the_one_that_reads_it() {
        static OVER: AtomicBool = AtomicBool::new(false);
        let (tell, told) = channel();
        let loads = std::thread::spawn(move || {
            tell.send(unsafe { GetCurrentThreadId() }).unwrap();
            let mut loaded = 0;
            while !OVER.load(Relaxed) {
                let module = unsafe { LoadLibraryW(windows_sys::w!("msimg32.dll")) };
                assert!(!module.is_null());
                unsafe { FreeLibrary(module) };
                loaded += 1;
            }
            loaded
        });
        let thread = told.recv().unwrap();
        let began = std::time::Instant::now();
        let mut read = 0;
        while began.elapsed() < std::time::Duration::from_secs(2) {
            read += u32::from(stack_of(thread).contains("ntdll"));
        }
        OVER.store(true, Relaxed);
        assert!(loads.join().unwrap() > 100, "it did load");
        assert!(read > 100, "read {read} times");
    }

    #[test]
    fn the_page_that_guards_a_stack_is_never_touched() {
        use windows_sys::Win32::System::Memory::{
            MEM_RELEASE, MEM_RESERVE, PAGE_GUARD, VirtualAlloc, VirtualFree, VirtualProtect,
        };
        const PAGE: usize = 4096;
        unsafe {
            let at = VirtualAlloc(std::ptr::null(), 4 * PAGE, MEM_RESERVE, PAGE_READWRITE) as usize;
            assert!(!VirtualAlloc((at + PAGE) as *const _, 3 * PAGE, MEM_COMMIT, PAGE_READWRITE).is_null());
            let mut was = 0;
            assert!(VirtualProtect((at + PAGE) as *const _, PAGE, PAGE_READWRITE | PAGE_GUARD, &mut was) != 0);
            assert_eq!([0, PAGE + 16, 2 * PAGE, 3 * PAGE + 64].map(|past| used_from(at + past)), [0, 0, 2 * PAGE, PAGE - 64]);
            assert!(VirtualProtect((at + PAGE) as *const _, PAGE, PAGE_READWRITE, &mut was) != 0);
            assert_eq!(was, PAGE_READWRITE | PAGE_GUARD, "it still guards");
            VirtualFree(at as *mut _, 0, MEM_RELEASE);
        }
    }

    #[test]
    fn a_thread_that_ends_while_it_is_read_stops_nothing() {
        for _ in 0..300 {
            let (tell, told) = channel();
            let ends = std::thread::spawn(move || tell.send(unsafe { GetCurrentThreadId() }).unwrap());
            let thread = told.recv().unwrap();
            let _ = (stack_of(thread), stack_of(thread));
            ends.join().unwrap();
            assert_eq!(stack_of(thread), "");
        }
    }

    #[test]
    fn a_thread_of_another_program_is_left_alone() {
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        };
        let mine = unsafe { GetCurrentProcessId() };
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..unsafe { std::mem::zeroed() } };
        let all = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        let mut more = unsafe { Thread32First(all, &mut entry) } != 0;
        let mut others = 0;
        while more && others < 200 {
            if entry.th32OwnerProcessID != mine && entry.th32OwnerProcessID != 0 {
                others += 1;
                assert_eq!(stack_of(entry.th32ThreadID), "");
            }
            more = unsafe { Thread32Next(all, &mut entry) } != 0;
        }
        unsafe { CloseHandle(all) };
        assert!(others > 0);
    }
}
