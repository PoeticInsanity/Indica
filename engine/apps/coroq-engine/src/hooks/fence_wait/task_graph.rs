use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, Once, OnceLock};
use std::time::Instant;

use coroq_game::task_graph::{CodeRange, TaskGraph, for_image};
use coroq_hle::diag::frame_chain;
use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, GetThreadPriority, SetThreadPriority};

mod pool;
mod watch;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Report,
    Demand,
    All,
}

impl Mode {
    fn parse(value: &str) -> Result<Option<Self>, &str> {
        match value.trim() {
            "" | "1" => Ok(Some(Self::Demand)),
            "report" => Ok(Some(Self::Report)),
            "all" => Ok(Some(Self::All)),
            "0" => Ok(None),
            other => Err(other),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Demand => "1",
            Self::All => "all",
        }
    }
}

struct Binding {
    title: usize,
    frame_return: usize,
    pools: usize,
    signal: unsafe extern "system" fn(usize, u32),
    mode: Mode,
    spill: bool,
}

fn spill_on(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0" | "off" | "false"))
}

static BINDING: OnceLock<Binding> = OnceLock::new();
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static FRAME_THREAD: AtomicU32 = AtomicU32::new(0);
static PATCHED: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

pub(crate) fn title_code_patched(rva: usize, len: usize) {
    PATCHED.lock().unwrap_or_else(|e| e.into_inner()).push((rva, len));
}

fn patched_by_us(rva: usize) -> bool {
    PATCHED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|&(at, len)| (at..at + len).contains(&rva))
}

fn ranges(table: &TaskGraph) -> impl Iterator<Item = CodeRange> {
    [table.finish, table.frame_call, table.signal]
        .into_iter()
        .chain(table.layout)
}

fn same_code(range: CodeRange, code: &[u8], ours: impl Fn(usize) -> bool) -> bool {
    code.len() == range.bytes.len()
        && code
            .iter()
            .zip(range.bytes)
            .enumerate()
            .all(|(at, (now, then))| now == then || ours(range.rva + at))
}

fn checked_install<'a>(
    digest: &str,
    read: impl Fn(CodeRange) -> &'a [u8],
    ours: impl Fn(usize) -> bool,
    place: impl FnOnce(&TaskGraph) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let table = for_image(digest).ok_or_else(|| anyhow::anyhow!("unknown executable"))?;
    for range in ranges(table) {
        let code = read(range);
        anyhow::ensure!(
            same_code(range, code, &ours),
            "different code at title+{:#x}",
            range.rva
        );
        if code != range.bytes {
            tracing::info!(
                "task graph: title+{:#x} carries our own replacement, checked by its installer",
                range.rva
            );
        }
    }
    place(table)
}

pub(super) fn install(hash: &str, base: usize) {
    let value = std::env::var("COROQ_JOIN_WAKE").unwrap_or_default();
    let mode = match Mode::parse(&value) {
        Ok(Some(mode)) => mode,
        Ok(None) => {
            tracing::info!(
                "task graph: join wake off (COROQ_JOIN_WAKE=0: the title's join alone, as before)"
            );
            return;
        }
        Err(other) => {
            tracing::warn!(
                "task graph: join wake off (COROQ_JOIN_WAKE={other} is not 0, 1, report or all)"
            );
            return;
        }
    };
    let spill = spill_on(std::env::var("COROQ_JOIN_WAKE_SPILL").ok().as_deref());
    let watched = watch::asked(std::env::var("COROQ_JOIN_WATCH").ok().as_deref());
    let read = |r: CodeRange| unsafe {
        std::slice::from_raw_parts((base + r.rva) as *const u8, r.bytes.len())
    };
    let result = checked_install(hash, read, patched_by_us, |table| {
        unsafe {
            coroq_loader::detour(
                base + table.finish.rva,
                &table.finish.bytes[..5],
                &[],
                entry as *const () as usize,
                &ORIGINAL,
            )?;
            let binding = Binding {
                title: base,
                frame_return: base + table.frame_call.rva + table.frame_call.bytes.len(),
                pools: base + table.pools,
                signal: std::mem::transmute::<usize, unsafe extern "system" fn(usize, u32)>(
                    base + table.signal.rva,
                ),
                mode,
                spill,
            };
            let _ = BINDING.set(binding);
            coroq_hle::diag::guest_waits::enable();
            if watched && let Some(binding) = BINDING.get() {
                watch::start(binding);
            }
        }
        Ok(())
    });
    match result {
        Ok(()) => tracing::info!(
            mode = mode.name(),
            spill,
            "task graph: join wake placed (COROQ_JOIN_WAKE=0: the title's join alone, as before; \
             COROQ_JOIN_WAKE_SPILL=0: no wake of the first pool's linked pool for its excess work)"
        ),
        Err(error) => {
            static WARNING: Once = Once::new();
            WARNING.call_once(|| tracing::warn!("task graph: join hook skipped ({error})"));
        }
    }
}

const MAIN_PRIORITY: i32 = 1;

fn main_priority(value: Option<&str>) -> Option<i32> {
    match value.map(str::trim) {
        Some("0" | "off" | "false" | "no") => None,
        _ => Some(MAIN_PRIORITY),
    }
}

#[cold]
fn raise_frame_thread() {
    let Some(target) = main_priority(std::env::var("COROQ_MAIN_PRIORITY").ok().as_deref()) else {
        return;
    };
    let saved = unsafe { GetLastError() };
    let thread = unsafe { GetCurrentThread() };
    let before = unsafe { GetThreadPriority(thread) };
    let raised = before < target && unsafe { SetThreadPriority(thread, target) } != 0;
    unsafe { SetLastError(saved) };
    tracing::info!(
        before,
        raised,
        "task graph: the title's frame thread runs above normal from its first join (COROQ_MAIN_PRIORITY=0: as the title sets it)"
    );
}

#[unsafe(naked)]
unsafe extern "system" fn entry(_graph: usize) -> usize {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {join}", join = sym finish)
}

unsafe extern "system" fn finish(graph: usize, caller: usize) -> usize {
    let original: unsafe extern "system" fn(usize) -> usize =
        unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    let run = || unsafe { original(graph) };
    let Some(binding) = BINDING.get() else {
        return run();
    };
    let tid = unsafe { GetCurrentThreadId() };
    if caller == binding.frame_return
        && FRAME_THREAD.load(Ordering::Relaxed) == 0
        && FRAME_THREAD.compare_exchange(0, tid, Ordering::Relaxed, Ordering::Relaxed).is_ok()
    {
        raise_frame_thread();
    }
    if tid != FRAME_THREAD.load(Ordering::Relaxed) {
        return run();
    }

    let start = Instant::now();
    let unfinished = || {
        unsafe { AtomicU32::from_ptr((graph + 0x48) as *mut u32) }.load(Ordering::Acquire) as i32
            > 0
    };
    let saved = unsafe { GetLastError() };
    let sample = pool::review(
        binding.mode,
        binding.spill,
        unfinished,
        |index, busy, beyond| unsafe { pool::snapshot(binding.pools, index, busy, beyond) },
        || unsafe { pool::linked(binding.pools) },
        |index, target| unsafe { (binding.signal)(binding.pools + index * pool::STRIDE, target) },
    );
    let watched = unfinished() && watch::begin(graph);
    unsafe { SetLastError(saved) };
    let (joining, from) = (frame_chain::span(frame_chain::Kind::Join), frame_chain::mark());
    let result = run();
    crate::hooks::update_lead::joined();
    crate::hooks::job_waits::opening::gathered(start);
    frame_chain::job_ran(from, caller.wrapping_sub(binding.title) as u32);
    drop(joining);
    if watched {
        watch::end();
    }
    coroq_hle::diag::guest_waits::join(
        start.elapsed(),
        sample.queued,
        sample.stranded,
        sample.asked,
        sample.additional,
    );
    result
}
