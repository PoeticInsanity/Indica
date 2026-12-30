// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod one;

pub use one::{stack_of, stacks_of};

use std::ffi::c_void;
use std::fmt::Write as _;

use windows_sys::Wdk::System::Threading::{
    NtQueryInformationThread, ThreadBasicInformation, ThreadQuerySetWin32StartAddress,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, CONTEXT_FULL_AMD64, GetThreadContext,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, GetThreadDescription, OpenThread, ResumeThread,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

use crate::crash::{MAX_FRAMES, Stack, diagnostic_bytes, locate};

pub fn dump_stacks_on_schedule() {
    let Ok(list) = std::env::var("COROQ_STACKS") else {
        return;
    };
    let mut times: Vec<f64> = list
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    times.sort_by(f64::total_cmp);
    let start = std::time::Instant::now();
    std::thread::spawn(move || {
        for t in times {
            let at = std::time::Duration::from_secs_f64(t.max(0.0));
            std::thread::sleep(at.saturating_sub(start.elapsed()));
            dump_stacks();
        }
    });
}

const STACK_BASE: usize = 1;
const STACK_RESERVED: usize = 0x1478 / size_of::<usize>();

#[repr(C)]
struct ThreadBasics {
    exit_status: i32,
    teb: *const usize,
    client_id: [usize; 2],
    affinity: usize,
    priority: i32,
    base_priority: i32,
}

#[repr(C, align(16))]
struct Context16(CONTEXT);

fn dump_stacks() {
    let ids = other_threads();
    eprintln!("Indica: stacks of {} threads", ids.len());
    let title = crate::threads::title_bounds();
    for id in ids {
        let mut report = String::new();
        each_stack(
            id,
            title,
            |line| {
                if !report.is_empty() {
                    report.push('\n');
                }
                report.push_str(&line);
            },
            MAX_FRAMES,
        );
        if !report.is_empty() {
            eprintln!("{report}");
        }
    }
}

pub fn stacks_report() -> String {
    let mut text = String::new();
    let samples = sample_count(std::env::var("COROQ_STALL_SAMPLES").ok().as_deref());
    if samples != 0 {
        running_text(&mut text, samples);
    }
    stacks_text(&mut text, MAX_FRAMES);
    text
}

fn sample_count(value: Option<&str>) -> usize {
    value
        .map_or(Some(32), |v| v.trim().parse().ok())
        .unwrap_or(32)
        .min(SAMPLES_MOST)
}

const SAMPLES_MOST: usize = 256;

const SAMPLE_GAP: std::time::Duration = std::time::Duration::from_millis(2);

const TIGHT_BYTES: u64 = 0x100;

const RUNNING_MOST: usize = 16;

fn ran(cycles: u64, window: std::time::Duration) -> bool {
    cycles >= (window.as_micros() as u64).saturating_mul(250)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spin {
    lo: u64,
    hi: u64,
    distinct: usize,
}

impl Spin {
    fn of(rips: &[u64]) -> Option<Spin> {
        let mut seen = rips.to_vec();
        seen.sort_unstable();
        seen.dedup();
        Some(Spin {
            lo: *seen.first()?,
            hi: *seen.last()?,
            distinct: seen.len(),
        })
    }

    fn tight(&self) -> bool {
        self.hi - self.lo <= TIGHT_BYTES
    }
}

fn running_text(out: &mut String, samples: usize) {
    let threads: Vec<(u32, HANDLE)> = other_threads()
        .into_iter()
        .filter_map(|id| {
            let handle = unsafe {
                OpenThread(
                    THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                    0,
                    id,
                )
            };
            (!handle.is_null()).then_some((id, handle))
        })
        .collect();
    let handles: Vec<HANDLE> = threads.iter().map(|&(_, h)| h).collect();
    let (taken, window) = sample_threads(&handles, samples, SAMPLE_GAP);
    let mut running: Vec<(Spin, usize, u64)> = taken
        .iter()
        .enumerate()
        .filter(|(_, (_, cycles))| ran(*cycles, window))
        .filter_map(|(i, (rips, cycles))| Some((Spin::of(rips)?, i, *cycles)))
        .collect();
    running.sort_by_key(|&(spin, _, cycles)| (!spin.tight(), std::cmp::Reverse(cycles)));
    let (gap, ms) = (SAMPLE_GAP.as_millis(), window.as_millis());
    if running.is_empty() {
        let _ = writeln!(
            out,
            "  no thread ran through {samples} samples of its instruction pointer {gap} ms apart ({ms} ms)"
        );
    } else {
        let _ = writeln!(
            out,
            "  threads that ran through {samples} samples of their instruction pointer {gap} ms apart ({ms} ms; {} of {}):",
            running.len(),
            threads.len()
        );
    }
    for &(spin, i, cycles) in running.iter().take(RUNNING_MOST) {
        let (id, handle) = threads[i];
        let place = match (spin.distinct, spin.tight()) {
            (1, _) => format!("a tight loop at {}", locate(spin.lo as usize)),
            (n, true) => format!(
                "a tight loop in {}..{} ({n} addresses)",
                locate(spin.lo as usize),
                locate(spin.hi as usize)
            ),
            (n, false) => format!(
                "spread over {}..{} ({n} addresses)",
                locate(spin.lo as usize),
                locate(spin.hi as usize)
            ),
        };
        let _ = writeln!(
            out,
            "    thread {id} \"{}\": {place}, {} M cycles",
            read_thread_name(handle),
            cycles / 1_000_000
        );
    }
    for (_, handle) in threads {
        unsafe { CloseHandle(handle) };
    }
}

fn sample_threads(
    threads: &[HANDLE],
    samples: usize,
    gap: std::time::Duration,
) -> (Vec<(Vec<u64>, u64)>, std::time::Duration) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
    }
    let cycles = |thread: HANDLE| {
        let mut n = 0u64;
        unsafe { QueryThreadCycleTime(thread, &mut n) };
        n
    };
    let began = std::time::Instant::now();
    let before: Vec<u64> = threads.iter().map(|&t| cycles(t)).collect();
    let mut rips: Vec<Vec<u64>> = threads
        .iter()
        .map(|_| Vec::with_capacity(samples))
        .collect();
    let mut context = Context16(unsafe { std::mem::zeroed() });
    for round in 0..samples {
        if round != 0 {
            std::thread::sleep(gap);
        }
        for (&thread, taken) in threads.iter().zip(&mut rips) {
            context.0.ContextFlags = CONTEXT_CONTROL_AMD64;
            unsafe {
                if SuspendThread(thread) == u32::MAX {
                    continue;
                }
                if GetThreadContext(thread, &mut context.0) != 0 {
                    taken.push(context.0.Rip);
                }
                ResumeThread(thread);
            }
        }
    }
    let taken = threads
        .iter()
        .zip(before)
        .zip(rips)
        .map(|((&t, before), rips)| (rips, cycles(t).saturating_sub(before)))
        .collect();
    (taken, began.elapsed())
}

pub(crate) fn stacks_text(out: &mut String, frames: usize) {
    let title = crate::threads::title_bounds();
    for id in other_threads() {
        each_stack(
            id,
            title,
            |line| {
                out.push_str(&line);
                out.push('\n');
            },
            frames,
        );
    }
}

fn each_stack(id: u32, title: Option<(usize, usize)>, mut line: impl FnMut(String), most: usize) {
    let thread = unsafe {
        OpenThread(
            THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
            0,
            id,
        )
    };
    if thread.is_null() {
        return;
    }
    let mut context = Context16(unsafe { std::mem::zeroed() });
    let (stack, (priority, base)) = unwind_thread(thread, &mut context);
    line(format!(
        "  thread {id} \"{}\" start {} priority {priority} (base {base})",
        read_thread_name(thread),
        locate(query_start_address(thread))
    ));
    if let Some((image, size)) = title
        && let Some(&pc) = stack.frames.first()
        && let Some(rva) = title_frame(pc as usize, image, size)
    {
        let mut text = String::new();
        let _ = report_title(&mut text, &context.0, image, rva);
        for part in text.lines() {
            line(part.to_owned());
        }
    }
    for (i, &pc) in stack.frames.iter().take(most).enumerate() {
        line(format!("    #{i:<2} {}", locate(pc as usize)));
    }
    if stack.frames.len() <= most {
        let mut text = String::new();
        stack.write_rest(&mut text, "    ", |_| String::new());
        for part in text.lines() {
            line(part.to_owned());
        }
    }
    unsafe { CloseHandle(thread) };
}

fn other_threads() -> Vec<u32> {
    let (process, me) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
    let mut ids = crate::threads::thread_ids_of(process).unwrap_or_default();
    ids.retain(|&id| id != me);
    ids
}

fn unwind_thread(thread: HANDLE, context: &mut Context16) -> (Stack, (i32, i32)) {
    let mut stack = Stack::new();
    let mut info: ThreadBasics = ThreadBasics {
        exit_status: 0,
        teb: std::ptr::null(),
        client_id: [0; 2],
        affinity: 0,
        priority: 0,
        base_priority: 0,
    };
    let status = unsafe {
        NtQueryInformationThread(
            thread,
            ThreadBasicInformation,
            (&raw mut info).cast(),
            size_of::<ThreadBasics>() as u32,
            std::ptr::null_mut(),
        )
    };
    if status != 0 || info.teb.is_null() {
        return (stack, (0, 0));
    }
    context.0.ContextFlags = CONTEXT_FULL_AMD64;
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return (stack, (info.priority, info.base_priority));
        }
        if GetThreadContext(thread, &mut context.0) != 0 {
            let (low, high) = (info.teb.add(STACK_RESERVED).read(), info.teb.add(STACK_BASE).read());
            stack.walk(context.0, low, high);
        }
        ResumeThread(thread);
    }
    (stack, (info.priority, info.base_priority))
}

fn query_start_address(thread: HANDLE) -> usize {
    let mut start = 0usize;
    unsafe {
        NtQueryInformationThread(
            thread,
            ThreadQuerySetWin32StartAddress,
            (&raw mut start).cast(),
            size_of::<usize>() as u32,
            std::ptr::null_mut(),
        )
    };
    start
}

pub(crate) fn read_thread_name(thread: HANDLE) -> String {
    let mut name = std::ptr::null_mut();
    unsafe {
        if GetThreadDescription(thread, &mut name) < 0 || name.is_null() {
            return String::new();
        }
        let len = (0..).take_while(|&i| *name.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(name, len));
        LocalFree(name.cast::<c_void>());
        text
    }
}

fn title_frame(pc: usize, base: usize, size: usize) -> Option<usize> {
    pc.checked_sub(base).filter(|&rva| rva < size)
}

const GROUP_BYTES: usize = 0x510;
const SAMPLE_LIMIT: usize = 256;

#[derive(Default, Debug, PartialEq)]
struct Histogram {
    empty: usize,
    deleted: usize,
    zero: usize,
}

impl Histogram {
    fn add(&mut self, controls: [u8; 16]) {
        for byte in controls {
            match byte {
                0x80 => self.empty += 1,
                0xfe => self.deleted += 1,
                0 => self.zero += 1,
                _ => {}
            }
        }
    }
}

fn data_register(code: &[u8]) -> Option<usize> {
    use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind};
    let mut offset = None;
    for ins in Decoder::new(64, code, DecoderOptions::NONE) {
        if ins.mnemonic() == Mnemonic::Imul && ins.op_count() == 3 && ins.immediate(2) == GROUP_BYTES as u64 {
            offset = Some(ins.op0_register().full_register());
        }
        if matches!(ins.mnemonic(), Mnemonic::Vmovdqa | Mnemonic::Vmovdqu)
            && ins.op1_kind() == OpKind::Memory
            && ins.memory_index_scale() == 1
            && ins.memory_displacement64() == 0
        {
            let (a, b) = (ins.memory_base(), ins.memory_index());
            let data = if a == offset? {
                b
            } else if b == offset? {
                a
            } else {
                return None;
            };
            return data.is_gpr64().then(|| data.number());
        }
    }
    None
}

fn report_title(out: &mut String, c: &CONTEXT, base: usize, rva: usize) -> std::fmt::Result {
    let regs = [
        c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10, c.R11, c.R12, c.R13, c.R14, c.R15,
    ];
    let names = ["rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15"];
    write!(out, "    title+{rva:#x}")?;
    for (name, value) in names.into_iter().zip(regs) {
        write!(out, " {name}={value:#x}")?;
    }
    writeln!(out)?;
    let (start, index, mask) = match rva {
        0x1c607..=0x1c658 => (0x1c607, c.Rcx as u32, c.Rdx as u32),
        0x73b1..=0x7400 => (0x73b1, c.R10 as u32, c.R8 as u32),
        _ => return Ok(()),
    };
    let Some(reg) = diagnostic_bytes::<32>(base + start).and_then(|code| data_register(&code)) else {
        return writeln!(out, "    table probe: unrecognized group load");
    };
    report_table(out, regs[reg] as usize, index & mask, mask)
}

fn report_table(out: &mut String, data: usize, index: u32, mask: u32) -> std::fmt::Result {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let queried = unsafe { VirtualQuery(data as *const _, &mut info, size_of_val(&info)) };
    write!(out, "    table probe data={data:#x} group={index} mask={mask:#x}")?;
    if queried == 0 {
        write!(out, " VirtualQuery failed")?;
    } else {
        write!(out, " state={:#x} protection={:#x}", info.State, info.Protect)?;
    }
    let read = |i: usize| data.checked_add(i.checked_mul(GROUP_BYTES)?).and_then(diagnostic_bytes::<16>);
    match read(index as usize) {
        Some(bytes) => write!(out, " controls={bytes:02x?}")?,
        None => write!(out, " controls=unreadable")?,
    }
    let groups = mask as usize + 1;
    let mut sampled = 0;
    let mut counts = Histogram::default();
    for i in 0..groups.min(SAMPLE_LIMIT) {
        let Some(bytes) = read(i) else { break };
        counts.add(bytes);
        sampled += 1;
    }
    writeln!(out, " sampled={sampled}/{groups} 0x80={} 0xfe={} 0x00={}", counts.empty, counts.deleted, counts.zero)
}

#[cfg(test)]
mod healthy_stack_tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    const LOOKS: usize = 20_000;
    const LONGEST: Duration = Duration::from_secs(2);

    fn told(stack: &Stack) -> String {
        let mut text = String::new();
        for &pc in &stack.frames {
            let _ = writeln!(text, "  {}", locate(pc as usize));
        }
        stack.write_rest(&mut text, "  ", |_| String::new());
        text
    }

    #[test]
    fn a_healthy_thread_stopped_anywhere_has_no_damaged_stack() {
        static STOP: AtomicBool = AtomicBool::new(false);
        static TURNS: AtomicU32 = AtomicU32::new(0);
        let busy = std::thread::spawn(|| {
            while !STOP.load(Ordering::Relaxed) {
                let text = format!("{:?} {:.3}", Instant::now(), std::hint::black_box(0.1f64));
                let _ = std::hint::black_box(std::fs::metadata(text));
                TURNS.fetch_add(1, Ordering::Relaxed);
            }
        });
        while TURNS.load(Ordering::Relaxed) < 2 {
            std::thread::yield_now();
        }
        let mut context = Context16(unsafe { std::mem::zeroed() });
        let started = Instant::now();
        let looks = (0..LOOKS)
            .take_while(|_| started.elapsed() < LONGEST)
            .map(|_| unwind_thread(busy.as_raw_handle(), &mut context).0);
        let damaged: Vec<String> = looks.filter(Stack::damaged).map(|stack| told(&stack)).take(4).collect();
        STOP.store(true, Ordering::Relaxed);
        busy.join().unwrap();
        assert!(damaged.is_empty(), "{}", damaged.join("\n"));
    }
}

#[cfg(test)]
mod table_probe_tests {
    use super::*;

    #[test]
    fn title_frame_leaves_out_other_images_and_the_end() {
        assert_eq!(title_frame(99, 100, 10), None);
        assert_eq!(title_frame(100, 100, 10), Some(0));
        assert_eq!(title_frame(109, 100, 10), Some(9));
        assert_eq!(title_frame(110, 100, 10), None);
    }

    #[test]
    fn the_histogram_counts_only_exact_markers() {
        let mut h = Histogram::default();
        h.add([0; 16]);
        h.add([0x80, 0xfe, 0xfe, 0xff, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        assert_eq!(h, Histogram { empty: 1, deleted: 2, zero: 16 });
    }

    #[test]
    fn an_unreadable_group_stops_the_sample() {
        assert_eq!(diagnostic_bytes::<16>(1), None);
        let mut log = String::new();
        report_table(&mut log, 1, 0, u32::MAX).unwrap();
        assert!(log.contains("controls=unreadable sampled=0/"));
    }

    #[test]
    fn the_group_load_and_controls_use_the_masked_index() {
        let mut code = [0u8; 32];
        code[..15].copy_from_slice(&[0x21, 0xd1, 0x4c, 0x69, 0xc1, 0x10, 5, 0, 0, 0xc4, 0xa1, 0x79, 0x6f, 4, 0]);
        let mut groups = [0u8; GROUP_BYTES * 2];
        groups[GROUP_BYTES] = 0x80;
        let mut c: CONTEXT = unsafe { std::mem::zeroed() };
        c.Rax = groups.as_ptr() as u64;
        c.Rcx = 3;
        c.Rdx = 1;
        let mut log = String::new();
        report_title(&mut log, &c, code.as_ptr() as usize - 0x1c607, 0x1c658).unwrap();
        assert!(log.contains("controls=[80, 00"), "{log}");
        assert!(log.contains("sampled=2/2 0x80=1 0xfe=0 0x00=31"));

        code[..16].copy_from_slice(&[0x45, 0x21, 0xc2, 0x4d, 0x69, 0xda, 0x10, 5, 0, 0, 0xc4, 0xa1, 0x79, 0x6f, 0x0c, 0x19]);
        c.Rcx = c.Rax;
        c.R10 = 2;
        c.R8 = 1;
        let mut log = String::new();
        report_title(&mut log, &c, code.as_ptr() as usize - 0x73b1, 0x73b1).unwrap();
        assert!(log.contains("group=0 mask=0x1"), "{log}");
        assert!(log.contains("controls=[00, 00"));
        assert!(log.contains("sampled=2/2 0x80=1 0xfe=0 0x00=31"));
    }
}
