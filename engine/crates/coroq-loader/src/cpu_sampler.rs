// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod report;

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Wdk::System::Threading::{NtQueryInformationThread, ThreadBasicInformation, ThreadQuerySetWin32StartAddress};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, CONTEXT_INTEGER_AMD64, GetThreadContext, IMAGE_DIRECTORY_ENTRY_EXCEPTION,
    IMAGE_NT_HEADERS64, IMAGE_RUNTIME_FUNCTION_ENTRY, ReadProcessMemory, RtlVirtualUnwind, UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleFileNameW, GetModuleHandleExW};
use windows_sys::Win32::System::ProcessStatus::{K32EnumProcessModulesEx, LIST_MODULES_ALL};
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentProcess, GetCurrentProcessId,
    GetCurrentThread, GetCurrentThreadId, INFINITE, OpenThread, ResumeThread, SetThreadPriority, SetWaitableTimer,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_PRIORITY_HIGHEST, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
    TIMER_ALL_ACCESS, WaitForSingleObject,
};

const DEPTH: usize = 32;
const IDLE_CYCLES: u64 = 10_000;
const SHORT_SHARE: u64 = 50;
const THREADS_EVERY: Duration = Duration::from_millis(500);
const MODULES_EVERY: Duration = Duration::from_secs(2);
const REPORT_EVERY: Duration = Duration::from_secs(60);
pub(crate) const PHASES: usize = 16;

static RUNNING: AtomicBool = AtomicBool::new(false);
static FLUSH: AtomicU8 = AtomicU8::new(0);
static FLUSHED: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

pub fn cpu_sampler_flush(wait: Duration) {
    if !RUNNING.load(Ordering::Acquire) {
        return;
    }
    let deadline = Instant::now() + wait;
    let (lock, done) = &FLUSHED;
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    FLUSH.store(1, Ordering::Release);
    while FLUSH.load(Ordering::Acquire) != 2 {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        guard = done.wait_timeout(guard, left).unwrap_or_else(|e| e.into_inner()).0;
    }
}

pub fn start_cpu_sampler() {
    let asked = std::env::var("COROQ_CPU_SAMPLER").unwrap_or_default();
    if !matches!(asked.trim(), "1" | "on" | "true") {
        return;
    }
    let hz = std::env::var("COROQ_CPU_SAMPLER_HZ")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(1000)
        .clamp(10, 4000);
    let out = std::env::var_os("COROQ_CPU_SAMPLER_OUT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| coroq_base::logging::log_dir().map(|d| d.join("cpu-samples.txt")))
        .or_else(|| std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("cpu-samples.txt"))));
    let Some(out) = out else {
        return;
    };
    tracing::info!(hz, report = %out.display(), "cpu sampler: on (COROQ_CPU_SAMPLER)");
    RUNNING.store(true, Ordering::Release);
    let spawned = std::thread::Builder::new()
        .name("coroq-cpu-sampler".into())
        .spawn(move || Sampler::new(hz, out).run());
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "cpu sampler: no thread");
    }
}

#[repr(C, align(16))]
struct Context16(CONTEXT);

struct Thread {
    id: u32,
    handle: HANDLE,
    teb: usize,
    group: u16,
    cycles: u64,
}

pub(crate) struct Module {
    pub(crate) base: usize,
    pub(crate) end: usize,
    table: *const IMAGE_RUNTIME_FUNCTION_ENTRY,
    count: usize,
    pub(crate) path: String,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Weight {
    pub(crate) cycles: u64,
    pub(crate) samples: u32,
}

impl Weight {
    fn add(&mut self, cycles: u64) {
        self.cycles += cycles;
        self.samples += 1;
    }
}

pub(crate) struct Samples {
    pub(crate) stacks: HashMap<Box<[u64]>, Weight>,
    pub(crate) blocked: HashMap<Box<[u64]>, Weight>,
    pub(crate) groups: Vec<String>,
    pub(crate) idle: HashMap<(u16, u8), u64>,
    pub(crate) wall: [Duration; PHASES],
    pub(crate) rounds: [(u64, Duration); PHASES],
    pub(crate) modules: Vec<Module>,
    pub(crate) started: (Instant, u64),
    pub(crate) hz: u32,
}

struct Sampler {
    samples: Samples,
    threads: Vec<Thread>,
    names: HashMap<String, u16>,
    pinned: HashSet<usize>,
    me: u32,
    out: PathBuf,
    report: Option<report::Symbols>,
}

impl Sampler {
    fn new(hz: u32, out: PathBuf) -> Sampler {
        Sampler {
            samples: Samples {
                stacks: HashMap::with_capacity(1 << 16),
                blocked: HashMap::with_capacity(1 << 12),
                groups: Vec::new(),
                idle: HashMap::new(),
                wall: [Duration::ZERO; PHASES],
                rounds: [(0, Duration::ZERO); PHASES],
                modules: Vec::new(),
                started: (Instant::now(), tsc()),
                hz,
            },
            threads: Vec::new(),
            names: HashMap::new(),
            pinned: HashSet::new(),
            me: unsafe { GetCurrentThreadId() },
            out,
            report: None,
        }
    }

    fn run(mut self) {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        let timer = unsafe { CreateWaitableTimerExW(null(), null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS) };
        let period = -(10_000_000 / i64::from(self.samples.hz));
        let wait = |timer: HANDLE| unsafe {
            if timer.is_null() || SetWaitableTimer(timer, &period, 0, None, null(), 0) == 0 {
                std::thread::sleep(Duration::from_millis(1));
            } else {
                WaitForSingleObject(timer, INFINITE);
            }
        };
        let mut threads_at = Instant::now() - THREADS_EVERY;
        let mut modules_at = Instant::now() - MODULES_EVERY;
        let mut reported_at = Instant::now();
        let mut last = Instant::now();
        let mut phase_before = 0u8;
        let mut round_stamp = tsc();
        let mut unreported = false;
        let mut frames = [0u64; DEPTH];
        let mut key: Vec<u64> = Vec::with_capacity(DEPTH + 1);
        let mut context = Context16(unsafe { std::mem::zeroed() });
        loop {
            wait(timer);
            let now = Instant::now();
            if now - modules_at >= MODULES_EVERY {
                modules_at = now;
                self.refresh_modules();
            }
            if now - threads_at >= THREADS_EVERY {
                threads_at = now;
                self.refresh_threads();
            }
            if FLUSH.load(Ordering::Acquire) == 1 {
                self.write_report();
                let _guard = FLUSHED.0.lock().unwrap_or_else(|e| e.into_inner());
                FLUSH.store(2, Ordering::Release);
                FLUSHED.1.notify_all();
                unreported = false;
                last = Instant::now();
                continue;
            }
            let phase = (coroq_base::cpu_phase::get() as usize).min(PHASES - 1) as u8;
            if phase != phase_before {
                if phase_before != 0 && unreported {
                    self.write_report();
                    reported_at = Instant::now();
                    unreported = false;
                }
                phase_before = phase;
                last = Instant::now();
                continue;
            }
            if phase == 0 && unreported && now - reported_at >= REPORT_EVERY {
                self.write_report();
                reported_at = Instant::now();
                unreported = false;
                last = Instant::now();
                continue;
            }
            self.samples.wall[phase as usize] += now - last;
            last = now;
            let began = Instant::now();
            let stamp = tsc();
            let interval = stamp.wrapping_sub(round_stamp).max(1);
            round_stamp = stamp;
            let short = IDLE_CYCLES.max(interval / SHORT_SHARE);
            for t in &mut self.threads {
                let cycles = thread_cycles(t.handle);
                let spent = cycles.saturating_sub(t.cycles);
                t.cycles = cycles;
                if spent == 0 {
                    continue;
                }
                if spent < short {
                    *self.samples.idle.entry((t.group, phase)).or_default() += spent;
                    continue;
                }
                let depth = unsafe { sample(t, &self.samples.modules, &mut context, &mut frames) };
                if depth == 0 {
                    continue;
                }
                let waiting = spent < interval / 10 * 9 && after_syscall(&self.samples.modules, frames[0]);
                key.clear();
                key.push(u64::from(t.group) << 8 | u64::from(phase));
                key.extend_from_slice(&frames[..depth]);
                let table = if waiting { &mut self.samples.blocked } else { &mut self.samples.stacks };
                match table.get_mut(key.as_slice()) {
                    Some(w) => w.add(spent),
                    None => {
                        let mut w = Weight::default();
                        w.add(spent);
                        table.insert(key.as_slice().into(), w);
                    }
                }
                unreported = true;
            }
            let round = &mut self.samples.rounds[phase as usize];
            round.0 += 1;
            round.1 += began.elapsed();
        }
    }

    fn write_report(&mut self) {
        self.refresh_modules();
        let symbols = self.report.get_or_insert_with(report::Symbols::open);
        let (text, raw) = report::text(&self.samples, symbols);
        let tmp = self.out.with_extension("txt.tmp");
        let written = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &self.out));
        let stem = self.out.file_stem().map_or_else(|| "cpu-samples".into(), |s| s.to_string_lossy().into_owned());
        let _ = std::fs::write(self.out.with_file_name(format!("{stem}-stacks.txt")), raw);
        match written {
            Ok(()) => tracing::info!(stacks = self.samples.stacks.len(), "cpu sampler: {} written", self.out.display()),
            Err(e) => tracing::warn!(error = %e, "cpu sampler: {} not written", self.out.display()),
        }
    }

    fn refresh_threads(&mut self) {
        let process = unsafe { GetCurrentProcessId() };
        let Some(ids) = crate::threads::thread_ids_of(process) else {
            return;
        };
        self.threads.retain(|t| {
            let gone = unsafe { WaitForSingleObject(t.handle, 0) } == WAIT_OBJECT_0;
            if gone {
                unsafe { CloseHandle(t.handle) };
            }
            !gone
        });
        for t in &mut self.threads {
            let name = group_name(t.handle, t.id, &self.samples.modules);
            t.group = intern(&mut self.names, &mut self.samples.groups, name);
        }
        for id in ids {
            if id == self.me || self.threads.iter().any(|t| t.id == id) {
                continue;
            }
            let access = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
            let handle = unsafe { OpenThread(access, 0, id) };
            if handle.is_null() {
                continue;
            }
            let Some(teb) = teb_of(handle) else {
                unsafe { CloseHandle(handle) };
                continue;
            };
            let name = group_name(handle, id, &self.samples.modules);
            let group = intern(&mut self.names, &mut self.samples.groups, name);
            self.threads.push(Thread { id, handle, teb, group, cycles: thread_cycles(handle) });
        }
    }

    fn refresh_modules(&mut self) {
        let process = unsafe { GetCurrentProcess() };
        let mut handles: Vec<HMODULE> = vec![null_mut(); 1024];
        loop {
            let mut needed = 0u32;
            let room = (handles.len() * size_of::<HMODULE>()) as u32;
            if unsafe { K32EnumProcessModulesEx(process, handles.as_mut_ptr(), room, &mut needed, LIST_MODULES_ALL) } == 0 {
                return;
            }
            let count = needed as usize / size_of::<HMODULE>();
            if count <= handles.len() {
                handles.truncate(count);
                break;
            }
            handles.resize(count + 64, null_mut());
        }
        let mut modules = Vec::with_capacity(handles.len());
        for module in handles {
            let base = module as usize;
            if !self.pinned.contains(&base) {
                let mut pinned: HMODULE = null_mut();
                let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
                if unsafe { GetModuleHandleExW(flags, base as *const u16, &mut pinned) } == 0 || pinned as usize != base {
                    continue;
                }
                self.pinned.insert(base);
            }
            if let Some(m) = unsafe { module_table(base) } {
                modules.push(m);
            }
        }
        modules.sort_by_key(|m| m.base);
        self.samples.modules = modules;
    }
}

fn intern(names: &mut HashMap<String, u16>, groups: &mut Vec<String>, name: String) -> u16 {
    if let Some(&id) = names.get(&name) {
        return id;
    }
    let id = groups.len().min(u16::MAX as usize) as u16;
    groups.push(name.clone());
    names.insert(name, id);
    id
}

fn group_name(handle: HANDLE, id: u32, modules: &[Module]) -> String {
    let name = crate::stacks::read_thread_name(handle);
    if name.is_empty() {
        let start = start_address(handle);
        let module = find_module(modules, start as u64).map_or("?", |m| report::short_module(&m.path));
        return format!("(unnamed {id}, starts in {module})");
    }
    let mut folded = String::with_capacity(name.len());
    let mut digits = false;
    for c in name.chars() {
        if c.is_ascii_digit() {
            if !digits {
                folded.push('#');
            }
            digits = true;
        } else {
            folded.push(c);
            digits = false;
        }
    }
    folded
}

fn start_address(thread: HANDLE) -> usize {
    let mut start = 0usize;
    unsafe {
        NtQueryInformationThread(
            thread,
            ThreadQuerySetWin32StartAddress,
            (&raw mut start).cast(),
            size_of::<usize>() as u32,
            null_mut(),
        )
    };
    start
}

fn teb_of(thread: HANDLE) -> Option<usize> {
    #[repr(C)]
    struct Basics {
        exit_status: i32,
        teb: usize,
        client_id: [usize; 2],
        affinity: usize,
        priority: i32,
        base_priority: i32,
    }
    let mut info: Basics = unsafe { std::mem::zeroed() };
    let status = unsafe {
        NtQueryInformationThread(thread, ThreadBasicInformation, (&raw mut info).cast(), size_of::<Basics>() as u32, null_mut())
    };
    (status == 0 && info.teb != 0).then_some(info.teb)
}

fn thread_cycles(thread: HANDLE) -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
    }
    let mut n = 0u64;
    unsafe { QueryThreadCycleTime(thread, &mut n) };
    n
}

pub(crate) fn tsc() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

unsafe fn module_table(base: usize) -> Option<Module> {
    let mut path = [0u16; 1024];
    let len = unsafe { GetModuleFileNameW(base as HMODULE, path.as_mut_ptr(), path.len() as u32) } as usize;
    let path = String::from_utf16_lossy(&path[..len.min(path.len())]);
    let nt = unsafe { base + (base as *const u8).add(0x3C).cast::<u32>().read_unaligned() as usize };
    let headers = unsafe { &*(nt as *const IMAGE_NT_HEADERS64) };
    if headers.Signature != 0x4550 || headers.OptionalHeader.Magic != 0x20B {
        return None;
    }
    let end = base + headers.OptionalHeader.SizeOfImage as usize;
    let directory = headers.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXCEPTION as usize];
    let count = directory.Size as usize / size_of::<IMAGE_RUNTIME_FUNCTION_ENTRY>();
    let table = if count == 0 { null() } else { (base + directory.VirtualAddress as usize) as *const IMAGE_RUNTIME_FUNCTION_ENTRY };
    Some(Module { base, end, table, count, path })
}

pub(crate) fn find_module(modules: &[Module], pc: u64) -> Option<&Module> {
    let pc = pc as usize;
    let i = modules.partition_point(|m| m.base <= pc).checked_sub(1)?;
    let m = &modules[i];
    (pc < m.end).then_some(m)
}

pub(crate) fn function_entry(modules: &[Module], pc: u64) -> Option<(u64, *const IMAGE_RUNTIME_FUNCTION_ENTRY)> {
    let m = find_module(modules, pc)?;
    if m.count == 0 {
        return None;
    }
    let rva = (pc as usize - m.base) as u32;
    let table = unsafe { std::slice::from_raw_parts(m.table, m.count) };
    let at = table.partition_point(|f| f.BeginAddress <= rva).checked_sub(1)?;
    let mut entry = &table[at];
    if rva >= entry.EndAddress {
        return None;
    }
    let unwind = unsafe { entry.Anonymous.UnwindData };
    if unwind & 1 != 0 {
        entry = unsafe { &*((m.base + (unwind & !1) as usize) as *const IMAGE_RUNTIME_FUNCTION_ENTRY) };
    }
    Some((m.base as u64, entry))
}

unsafe fn sample(t: &Thread, modules: &[Module], context: &mut Context16, frames: &mut [u64; DEPTH]) -> usize {
    if unsafe { SuspendThread(t.handle) } == u32::MAX {
        return 0;
    }
    context.0.ContextFlags = CONTEXT_CONTROL_AMD64 | CONTEXT_INTEGER_AMD64;
    let mut depth = 0;
    if unsafe { GetThreadContext(t.handle, &mut context.0) } != 0 {
        frames[0] = context.0.Rip;
        depth = 1;
        let mut bounds = [0u64; 2];
        let mut read = 0usize;
        let ok = unsafe {
            ReadProcessMemory(GetCurrentProcess(), (t.teb + 8) as *const c_void, bounds.as_mut_ptr().cast(), 16, &mut read)
        };
        if ok != 0 && read == 16 {
            let [high, low] = bounds;
            depth = unsafe { walk(&mut context.0, low, high, modules, frames) };
        }
    }
    unsafe { ResumeThread(t.handle) };
    depth
}

unsafe fn walk(c: &mut CONTEXT, low: u64, high: u64, modules: &[Module], frames: &mut [u64; DEPTH]) -> usize {
    let mut depth = 1;
    while depth < DEPTH {
        let sp = c.Rsp;
        if sp < low || sp.saturating_add(8) > high || sp & 7 != 0 {
            break;
        }
        match function_entry(modules, c.Rip) {
            Some((base, entry)) => {
                if !unsafe { frame_fits(base, entry, c, low, high) } {
                    break;
                }
                let (mut handler, mut frame) = (null_mut(), 0u64);
                unsafe { RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, c.Rip, entry, c, &mut handler, &mut frame, null_mut()) };
            }
            None if depth == 1 => {
                c.Rip = unsafe { (sp as *const u64).read() };
                c.Rsp = sp + 8;
            }
            None => break,
        }
        if c.Rip == 0 || c.Rsp <= sp {
            break;
        }
        frames[depth] = c.Rip;
        depth += 1;
    }
    depth
}

unsafe fn frame_fits(base: u64, entry: *const IMAGE_RUNTIME_FUNCTION_ENTRY, c: &CONTEXT, low: u64, high: u64) -> bool {
    let mut extent = 8u64;
    let mut reach = 0u64;
    let mut register: Option<(u8, u64)> = None;
    let mut entry = entry;
    for _ in 0..8 {
        let info = (base + u64::from(unsafe { (*entry).Anonymous.UnwindInfoAddress })) as *const u8;
        let (flags, count, frame) = unsafe { (*info >> 3, usize::from(*info.add(2)), *info.add(3)) };
        if frame & 0xF != 0 && register.is_none() {
            register = Some((frame & 0xF, u64::from(frame >> 4) * 16));
        }
        let codes = unsafe { info.add(4) }.cast::<u16>();
        let slot = |i: usize| u64::from(unsafe { codes.add(i).read_unaligned() });
        let mut i = 0;
        while i < count {
            let code = slot(i);
            let (op, op_info) = ((code >> 8) & 0xF, code >> 12);
            i += match op {
                0 => {
                    extent += 8;
                    1
                }
                1 if op_info == 0 => {
                    extent += slot(i + 1) * 8;
                    2
                }
                1 => {
                    extent += slot(i + 1) | slot(i + 2) << 16;
                    3
                }
                2 => {
                    extent += op_info * 8 + 8;
                    1
                }
                3 => 1,
                4 => {
                    reach = reach.max(slot(i + 1) * 8 + 8);
                    2
                }
                5 => {
                    reach = reach.max((slot(i + 1) | slot(i + 2) << 16) + 8);
                    3
                }
                6 => 2,
                7 => 3,
                8 => {
                    reach = reach.max(slot(i + 1) * 16 + 16);
                    2
                }
                9 => {
                    reach = reach.max((slot(i + 1) | slot(i + 2) << 16) + 16);
                    3
                }
                10 => {
                    extent += 48;
                    1
                }
                _ => return false,
            };
        }
        if flags & 0x4 == 0 {
            break;
        }
        entry = unsafe { info.add(4 + ((count + 1) & !1) * 2) }.cast::<IMAGE_RUNTIME_FUNCTION_ENTRY>();
    }
    let extent = extent.max(reach + 8) + 8;
    let fits = |from: u64| from >= low && from.checked_add(extent).is_some_and(|end| end <= high);
    if !fits(c.Rsp) {
        return false;
    }
    match register {
        None => true,
        Some((r, offset)) => {
            let value = match r {
                0 => c.Rax,
                1 => c.Rcx,
                2 => c.Rdx,
                3 => c.Rbx,
                4 => c.Rsp,
                5 => c.Rbp,
                6 => c.Rsi,
                7 => c.Rdi,
                8 => c.R8,
                9 => c.R9,
                10 => c.R10,
                11 => c.R11,
                12 => c.R12,
                13 => c.R13,
                14 => c.R14,
                _ => c.R15,
            };
            value.checked_sub(offset).is_some_and(fits)
        }
    }
}

fn after_syscall(modules: &[Module], pc: u64) -> bool {
    find_module(modules, pc).is_some_and(|m| {
        pc as usize >= m.base + 2 && unsafe { ((pc - 2) as *const [u8; 2]).read_unaligned() } == [0x0F, 0x05]
    })
}
