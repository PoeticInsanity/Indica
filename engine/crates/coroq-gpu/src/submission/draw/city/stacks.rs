// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, EXCEPTION_ACCESS_VIOLATION, EXCEPTION_ILLEGAL_INSTRUCTION, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, CONTEXT, CONTEXT_CONTROL_AMD64, CONTEXT_INTEGER_AMD64, EXCEPTION_CONTINUE_SEARCH,
    EXCEPTION_POINTERS, GetThreadContext, RtlLookupFunctionEntry, RtlVirtualUnwind, SYMBOL_INFOW, SYMOPT_LOAD_LINES,
    SYMOPT_UNDNAME, SymAddrIncludeInlineTrace, SymFromAddrW, SymFromInlineContextW, SymInitializeW, SymQueryInlineTrace,
    SymSetOptions, UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentProcess, GetCurrentProcessId, GetCurrentThread,
    GetCurrentThreadId, GetThreadDescription, INFINITE, OpenThread, ResumeThread, SetThreadAffinityMask, SetThreadPriority,
    SetWaitableTimer, SuspendThread, THREAD_GET_CONTEXT, THREAD_PRIORITY_HIGHEST, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
    TIMER_ALL_ACCESS, WaitForSingleObject,
};
use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;

const DEPTH: usize = 48;
const PERIOD: i64 = -2_500;
const LEAST: u64 = 20_000;
const MOST: u64 = 20_000_000;
const WAIT: &str = "Barrier::wait";
const THREADS_EVERY: Duration = Duration::from_millis(500);

#[repr(C, align(16))]
struct Place(CONTEXT);

struct Thread {
    id: u32,
    handle: HANDLE,
    name: usize,
    cycles: u64,
}

pub(super) struct Stacks {
    kept: HashMap<Vec<u64>, (u64, u32)>,
    spent: HashMap<usize, u64>,
    names: Vec<String>,
    looks: u32,
    wall: Duration,
}

fn cycles(thread: HANDLE) -> u64 {
    let mut cycles = 0;
    unsafe { QueryThreadCycleTime(thread, &mut cycles) };
    cycles
}

fn name_of(thread: HANDLE) -> String {
    let mut text = null_mut();
    unsafe {
        if GetThreadDescription(thread, &mut text) < 0 || text.is_null() {
            return String::new();
        }
        let len = (0..256).take_while(|&k| *text.add(k) != 0).count();
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        name.replace(' ', "_")
    }
}

fn threads(known: &mut Vec<Thread>, names: &mut Vec<String>) {
    let (process, me) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
    let all = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if all == INVALID_HANDLE_VALUE {
        return;
    }
    let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
    let mut more = unsafe { Thread32First(all, &mut entry) } != 0;
    while more {
        let id = entry.th32ThreadID;
        if entry.th32OwnerProcessID == process && id != me && known.iter().all(|t| t.id != id) {
            let handle = unsafe { OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, id) };
            if !handle.is_null() {
                let name = match name_of(handle) {
                    name if name.is_empty() => format!("unnamed_{id}"),
                    name => name,
                };
                let name = names.iter().position(|n| *n == name).unwrap_or_else(|| {
                    names.push(name);
                    names.len() - 1
                });
                known.push(Thread { id, handle, name, cycles: cycles(handle) });
            }
        }
        more = unsafe { Thread32Next(all, &mut entry) } != 0;
    }
    unsafe { CloseHandle(all) };
}

pub(super) fn spent() -> HashMap<u32, (String, u64)> {
    let (mut known, mut names) = (Vec::new(), Vec::new());
    threads(&mut known, &mut names);
    let all = known.iter().map(|thread| (thread.id, (names[thread.name].clone(), thread.cycles))).collect();
    known.iter().for_each(|thread| unsafe {
        CloseHandle(thread.handle);
    });
    all
}

unsafe fn unwound(context: &mut CONTEXT, frames: &mut [u64; DEPTH]) -> usize {
    let mut depth = 0;
    while depth < DEPTH && context.Rip != 0 {
        frames[depth] = context.Rip;
        depth += 1;
        let mut base = 0;
        unsafe {
            let entry = RtlLookupFunctionEntry(context.Rip, &mut base, null_mut());
            if entry.is_null() {
                if depth > 1 {
                    return depth - 1;
                }
                context.Rip = (context.Rsp as *const u64).read();
                context.Rsp += 8;
                continue;
            }
            let (mut data, mut frame) = (null_mut(), 0);
            RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, context.Rip, entry, context, &mut data, &mut frame, null_mut());
        }
    }
    depth
}

unsafe fn walk(thread: HANDLE, place: &mut Place, frames: &mut [u64; DEPTH]) -> usize {
    let context = &mut place.0;
    context.ContextFlags = CONTEXT_CONTROL_AMD64 | CONTEXT_INTEGER_AMD64;
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return 0;
        }
        let depth = if GetThreadContext(thread, context) != 0 { unwound(context, frames) } else { 0 };
        ResumeThread(thread);
        depth
    }
}

unsafe extern "system" fn fell(what: *mut EXCEPTION_POINTERS) -> i32 {
    unsafe {
        let record = &*(*what).ExceptionRecord;
        if record.ExceptionCode != EXCEPTION_ACCESS_VIOLATION && record.ExceptionCode != EXCEPTION_ILLEGAL_INSTRUCTION {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let mut place = Place((*what).ContextRecord.read());
        let mut frames = [0; DEPTH];
        let rip = place.0.Rip;
        let depth = unwound(&mut place.0, &mut frames);
        println!("city: fell at {rip:#x}, code {:#x}, {:x?}", record.ExceptionCode, &record.ExceptionInformation[..2]);
        let mut names = Names::new();
        for (k, &at) in frames[..depth].iter().enumerate() {
            let ids: Vec<u32> = names.at(if k == 0 { at } else { at - 1 }).to_vec();
            ids.iter().for_each(|&id| println!("  {at:#x} {}", names.all[id as usize]));
        }
        std::process::exit(102);
    }
}

pub(super) fn tell_falls() {
    unsafe { AddVectoredExceptionHandler(1, Some(fell)) };
    let limit = super::number("COROQ_TEST_CITY_LIMIT", 60) as u64;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(limit));
        println!("city: not over after {limit} s; where each thread is, and its million cycles so far:");
        let (mut known, mut names) = (Vec::new(), Vec::new());
        threads(&mut known, &mut names);
        let mut place = Place(unsafe { std::mem::zeroed() });
        let mut frames = [0; DEPTH];
        let looks: Vec<(&Thread, Vec<u64>)> = known
            .iter()
            .map(|thread| {
                let depth = unsafe { walk(thread.handle, &mut place, &mut frames) };
                (thread, frames[..depth].to_vec())
            })
            .collect();
        let mut table = Names::new();
        for (thread, frames) in looks {
            println!("{} {}", names[thread.name], thread.cycles / 1_000_000);
            for at in frames {
                let ids: Vec<u32> = table.at(at - 1).to_vec();
                ids.iter().for_each(|&id| println!("  {}", table.all[id as usize]));
            }
        }
        std::process::exit(103);
    });
}

impl Stacks {
    pub(super) fn taken(over: &AtomicBool) -> Stacks {
        let mut stacks = Stacks {
            kept: HashMap::with_capacity(1 << 16),
            spent: HashMap::new(),
            names: Vec::new(),
            looks: 0,
            wall: Duration::ZERO,
        };
        let mut known = Vec::with_capacity(256);
        let mut frames = [0u64; DEPTH];
        let mut place = Place(unsafe { std::mem::zeroed() });
        let timer = unsafe {
            SetThreadAffinityMask(GetCurrentThread(), 1 << 20);
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            CreateWaitableTimerExW(null(), null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)
        };
        threads(&mut known, &mut stacks.names);
        let (begun, mut listed) = (Instant::now(), Instant::now());
        while !over.load(Relaxed) {
            unsafe {
                SetWaitableTimer(timer, &PERIOD, 0, None, null(), 0);
                WaitForSingleObject(timer, INFINITE);
            }
            if listed.elapsed() > THREADS_EVERY {
                threads(&mut known, &mut stacks.names);
                listed = Instant::now();
            }
            stacks.looks += 1;
            for thread in &mut known {
                let now = cycles(thread.handle);
                let spent = now.saturating_sub(thread.cycles);
                if spent < LEAST {
                    continue;
                }
                thread.cycles = now;
                *stacks.spent.entry(thread.name).or_default() += spent;
                let depth = unsafe { walk(thread.handle, &mut place, &mut frames) };
                if depth > 0 {
                    let mut key = Vec::with_capacity(depth + 1);
                    key.push(thread.name as u64);
                    key.extend_from_slice(&frames[..depth]);
                    let kept = stacks.kept.entry(key).or_default();
                    kept.0 += spent.min(MOST);
                    kept.1 += 1;
                }
            }
        }
        stacks.wall = begun.elapsed();
        known.iter().for_each(|t| unsafe {
            CloseHandle(t.handle);
        });
        stacks
    }

    pub(super) fn text(&self, hz: f64, frames: usize) -> String {
        let mut names = Names::new();
        let mut text = String::new();
        let mut rows: BTreeMap<(usize, Vec<u32>), (u64, u32)> = BTreeMap::new();
        for (key, &(cycles, count)) in &self.kept {
            let mut functions = Vec::with_capacity(key.len() * 2);
            for (k, &at) in key[1..].iter().enumerate() {
                functions.extend_from_slice(names.at(if k == 0 { at } else { at - 1 }));
            }
            let row = rows.entry((key[0] as usize, functions)).or_default();
            row.0 += cycles;
            row.1 += count;
        }
        let waits: Vec<bool> = names.all.iter().map(|name| name.contains(WAIT)).collect();
        rows.retain(|(_, functions), _| !functions.iter().any(|&id| waits[id as usize]));
        let mut told: HashMap<usize, u64> = HashMap::new();
        for ((thread, _), (cycles, _)) in &rows {
            *told.entry(*thread).or_default() += cycles;
        }
        for (id, name) in names.all.iter().enumerate() {
            let _ = writeln!(text, "N {id} {name}");
        }
        let _ = writeln!(text, "# tsc_hz {hz:.0}\n# frames {frames}\n# looks {}\nW 2 {:.3}", self.looks, self.wall.as_secs_f64());
        for ((thread, functions), (cycles, count)) in rows {
            let whole = self.spent[&thread] as f64 / told[&thread] as f64;
            let _ = write!(text, "S {:.0} {count} 0 2 {}", cycles as f64 * whole, self.names[thread]);
            for id in functions {
                let _ = write!(text, " {id}");
            }
            text.push('\n');
        }
        text
    }
}

struct Names {
    process: HANDLE,
    all: Vec<String>,
    ids: HashMap<String, u32>,
    places: HashMap<u64, Vec<u32>>,
}

#[repr(C)]
struct Symbol {
    info: SYMBOL_INFOW,
    room: [u16; 1024],
}

impl Names {
    fn new() -> Names {
        let process = unsafe { GetCurrentProcess() };
        let folder: Vec<u16> = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.to_string_lossy().encode_utf16().chain([0]).collect()))
            .unwrap_or_else(|| vec![0]);
        unsafe {
            SymSetOptions(SYMOPT_UNDNAME | SYMOPT_LOAD_LINES);
            SymInitializeW(process, folder.as_ptr(), 1);
        }
        Names { process, all: Vec::new(), ids: HashMap::new(), places: HashMap::new() }
    }

    fn id(&mut self, name: String) -> u32 {
        *self.ids.entry(name).or_insert_with_key(|name| {
            self.all.push(name.clone());
            self.all.len() as u32 - 1
        })
    }

    fn symbol(&self, at: u64, inlined: Option<u32>) -> Option<String> {
        let mut symbol: Symbol = unsafe { std::mem::zeroed() };
        symbol.info.SizeOfStruct = size_of::<SYMBOL_INFOW>() as u32;
        symbol.info.MaxNameLen = 1000;
        let mut past = 0;
        let found = unsafe {
            match inlined {
                Some(context) => SymFromInlineContextW(self.process, at, context, &mut past, &mut symbol.info),
                None => SymFromAddrW(self.process, at, &mut past, &mut symbol.info),
            }
        };
        (found != 0).then(|| unsafe {
            let start = (&raw const symbol).cast::<u8>().add(std::mem::offset_of!(SYMBOL_INFOW, Name)).cast::<u16>();
            String::from_utf16_lossy(std::slice::from_raw_parts(start, (symbol.info.NameLen as usize).min(1000)))
        })
    }

    fn at(&mut self, at: u64) -> &[u32] {
        if !self.places.contains_key(&at) {
            let mut ids = Vec::new();
            unsafe {
                let count = SymAddrIncludeInlineTrace(self.process, at);
                let (mut context, mut index) = (0, 0);
                if count > 0 && SymQueryInlineTrace(self.process, at, 0, at, at, &mut context, &mut index) != 0 {
                    for k in 0..count {
                        if let Some(name) = self.symbol(at, Some(context + k)) {
                            ids.push(self.id(name));
                        }
                    }
                }
            }
            let whole = self.symbol(at, None).unwrap_or_else(|| "outside".to_owned());
            let whole = self.id(whole);
            if ids.last() != Some(&whole) {
                ids.push(whole);
            }
            self.places.insert(at, ids);
        }
        &self.places[&at]
    }
}
