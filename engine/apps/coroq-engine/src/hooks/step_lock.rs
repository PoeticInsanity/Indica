// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

mod watch;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const LEFT_OUT: usize = 0x50E_49A0;
const LEFT_OUT_BYTES: [u8; 9] = [0x48, 0x85, 0xC9, 0x74, 0x44, 0x48, 0x8B, 0x42, 0x38];
const WAKE: usize = 0x62D0;
const WAKE_BYTES: [u8; 9] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xD6];
const SLEEP: usize = 0x6180;
const SLEEP_BYTES: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20];

const DRIVER: usize = 0x50E_4750;
const DRIVER_BYTES: [u8; 54] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8B, 0x41, 0x50, 0x40,
    0xB5, 0x01, 0x48, 0x85, 0xC0, 0x0F, 0x84, 0xEB, 0x01, 0x00, 0x00, 0x48, 0x89, 0xD7, 0x48, 0x89, 0xCE, 0x48, 0x8B,
    0x48, 0x20, 0x48, 0x8B, 0x50, 0x28, 0x45, 0x89, 0xC7, 0xE8, 0x1C, 0x02, 0x00, 0x00, 0x84, 0xC0,
];
const DRIVER_ASKS: usize = 47;
const TIMED: usize = 0x21_7E10;
const TIMED_BYTES: [u8; 48] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x50, 0xC5, 0xF8, 0x29, 0x74, 0x24,
    0x40, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x49, 0x20, 0x44, 0x89, 0xC3, 0xC5, 0xF8, 0x28, 0xF1, 0x48, 0x8B, 0x57, 0x28,
    0xE8, 0x65, 0xCB, 0xEC, 0x04, 0x40, 0xB6, 0x01, 0x84, 0xC0,
];
const TIMED_ASKS: usize = 38;
const AFTER: usize = 0x50E_4B70;
const AFTER_BYTES: [u8; 31] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x48, 0x89, 0xCE, 0x89, 0xD3, 0x48, 0x8B, 0x49,
    0x20, 0x48, 0x8B, 0x56, 0x28, 0xE8, 0x13, 0xFE, 0xFF, 0xFF, 0x84, 0xC0,
];
const AFTER_ASKS: usize = 24;

const TIMED_SLEEPS: usize = 0x21_7F59;
const AFTER_SLEEPS: usize = 0x50E_4C16;
const SLEEPS: [(usize, [u8; 5]); 7] = [
    (TIMED_SLEEPS, [0xE8, 0x22, 0xE2, 0xDE, 0xFF]),
    (0x495_35FC, [0xE8, 0x7F, 0x2B, 0x6B, 0xFB]),
    (0x4F6_5C3C, [0xE8, 0x3F, 0x05, 0x0A, 0xFB]),
    (AFTER_SLEEPS, [0xE8, 0x65, 0x15, 0xF2, 0xFA]),
    (0x527_3040, [0xE8, 0x3B, 0x31, 0xD9, 0xFA]),
    (0x53E_5C3B, [0xE8, 0x40, 0x05, 0xC2, 0xFA]),
    (0x542_26BF, [0xE8, 0xBC, 0x3A, 0xBE, 0xFA]),
];

const NODE_OF_TASK: usize = 0x50;
const STATE_OF_TASK: usize = 0x60;
const NO_STEP_UNDER_WAY: u8 = 0b11;
const LOCK_OF_NODE: usize = 0x8;
const FREE: i64 = 1 << 32;

type LeftOut = unsafe extern "system" fn(usize, usize) -> u8;
type Wake = unsafe extern "system" fn(usize, u32, *mut i64) -> u8;

static LEFT_OUT_AT: AtomicUsize = AtomicUsize::new(0);
static WAKE_AT: AtomicUsize = AtomicUsize::new(0);
static GIVES_BACK: AtomicBool = AtomicBool::new(false);

static STEPS: AtomicU64 = AtomicU64::new(0);
static TASKS_LEFT_OUT: AtomicU64 = AtomicU64::new(0);
static LEFT_LOCKED: AtomicU64 = AtomicU64::new(0);
static NEVER_LOCKED: AtomicU64 = AtomicU64::new(0);
static GIVEN_BACK: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy)]
struct Step {
    task: usize,
    node: usize,
    thread: u32,
    since: Instant,
    left_out: bool,
}

const SHARDS: usize = 64;
static UNDER_WAY: [Mutex<Vec<Step>>; SHARDS] = [const { Mutex::new(Vec::new()) }; SHARDS];
const KEPT: usize = 64;
static LEFT_BEHIND: Mutex<Vec<Step>> = Mutex::new(Vec::new());

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn shard(task: usize) -> MutexGuard<'static, Vec<Step>> {
    locked(&UNDER_WAY[(task >> 4 ^ task >> 10) % SHARDS])
}

fn begun(step: Step) {
    let mut steps = shard(step.task);
    match steps.iter_mut().find(|known| known.task == step.task) {
        Some(known) => *known = step,
        None => steps.push(step),
    }
}

fn ended(task: usize) -> Option<Step> {
    let mut steps = shard(task);
    let at = steps.iter().position(|known| known.task == task)?;
    Some(steps.swap_remove(at))
}

fn left_out_again(task: usize) -> Option<Step> {
    let mut steps = shard(task);
    let step = steps.iter_mut().find(|known| known.task == task)?;
    let before = *step;
    step.left_out = true;
    Some(before).filter(|step| !step.left_out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    LeftLocked,
    NeverLocked,
}

fn second_half(left_out: bool, holds_the_lock: bool) -> Option<Fault> {
    match (left_out, holds_the_lock) {
        (true, true) => Some(Fault::LeftLocked),
        (false, false) => Some(Fault::NeverLocked),
        _ => None,
    }
}

unsafe fn give_back(lock: usize, wake: Wake) -> bool {
    let word = unsafe { AtomicI64::from_ptr(lock as *mut i64) };
    let mut seen = word.load(Ordering::Acquire);
    loop {
        if seen >= FREE {
            return false;
        }
        if seen < 0 {
            if unsafe { wake(lock, 1, &mut seen) } != 0 {
                return true;
            }
            continue;
        }
        match word.compare_exchange(seen, seen + FREE, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(now) => seen = now,
        }
    }
}

fn thread() -> u32 {
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

fn worth_a_line(count: u64) -> bool {
    count <= 8 || count.is_power_of_two()
}

fn left_locked(step: Step, place: &str) {
    let word = unsafe { AtomicI64::from_ptr((step.node + LOCK_OF_NODE) as *mut i64) }.load(Ordering::Acquire);
    let gives_back = GIVES_BACK.load(Ordering::Relaxed);
    let given = gives_back && {
        let wake: Wake = unsafe { std::mem::transmute(WAKE_AT.load(Ordering::Acquire)) };
        unsafe { give_back(step.node + LOCK_OF_NODE, wake) }
    };
    if given {
        GIVEN_BACK.fetch_add(1, Ordering::Relaxed);
    }
    let count = LEFT_LOCKED.fetch_add(1, Ordering::Relaxed) + 1;
    if worth_a_line(count) {
        tracing::warn!(
            "step lock: the step of task {:#x} is left out {place}, with the lock of its node {:#x} still taken \
             ({word:#x}) since {:.3} ms, by thread {}; {} ({count} so far)",
            step.task,
            step.node,
            step.since.elapsed().as_secs_f64() * 1e3,
            step.thread,
            match (gives_back, given) {
                (true, true) => "given back",
                (true, false) => "but it is free: nothing done",
                _ => "nothing done, the next to ask for it sleeps (COROQ_STEP_LOCK=1 gives it back)",
            },
        );
    }
}

fn left_behind(step: Step) {
    let mut left = locked(&LEFT_BEHIND);
    if left.len() == KEPT {
        left.remove(0);
    }
    left.push(step);
}

fn never_locked(task: usize, node: usize) -> bool {
    let word = unsafe { AtomicI64::from_ptr((node + LOCK_OF_NODE) as *mut i64) }.load(Ordering::Acquire);
    let gives_back = GIVES_BACK.load(Ordering::Relaxed);
    let skipped = gives_back && word >= FREE;
    let count = NEVER_LOCKED.fetch_add(1, Ordering::Relaxed) + 1;
    if worth_a_line(count) {
        tracing::warn!(
            "step lock: the second half of the step of task {task:#x} would give back the lock of node {node:#x} \
             ({word:#x}), which its first half was not seen to take; {} ({count} so far)",
            match (gives_back, skipped) {
                (_, true) => "the lock is free: this half is left out too",
                (true, false) => "the lock is held, so the title's own way stays",
                _ => "nothing done (COROQ_STEP_LOCK=1 leaves this half out too when the lock is free)",
            },
        );
    }
    skipped
}

fn is_left_out(a: usize, b: usize) -> bool {
    let left_out: LeftOut = unsafe { std::mem::transmute(LEFT_OUT_AT.load(Ordering::Acquire)) };
    unsafe { left_out(a, b) != 0 }
}

extern "system" fn asked_by_the_driver(a: usize, b: usize, task: usize) -> bool {
    let left_out = is_left_out(a, b);
    if left_out {
        TASKS_LEFT_OUT.fetch_add(1, Ordering::Relaxed);
        let node = unsafe { ((task + NODE_OF_TASK) as *const usize).read() };
        let state = unsafe { AtomicU8::from_ptr((task + STATE_OF_TASK) as *mut u8) };
        let under_way = state.load(Ordering::Relaxed) & NO_STEP_UNDER_WAY != NO_STEP_UNDER_WAY;
        let gives_back = GIVES_BACK.load(Ordering::Relaxed);
        let step = if under_way && !gives_back { left_out_again(task) } else { ended(task) };
        if let Some(step) = step.filter(|step| under_way && step.node == node) {
            if gives_back {
                state.fetch_or(NO_STEP_UNDER_WAY, Ordering::Relaxed);
            }
            left_locked(step, "when it is taken up again");
        }
    }
    left_out
}

extern "system" fn asked_by_a_half(a: usize, b: usize, task: usize, node_and_takes: usize) -> bool {
    let left_out = is_left_out(a, b);
    let (node, takes) = (node_and_takes & !1, node_and_takes & 1 != 0);
    if unsafe { ((task + NODE_OF_TASK) as *const usize).read() } != node {
        return left_out;
    }
    if takes {
        if left_out {
            ended(task);
        } else {
            STEPS.fetch_add(1, Ordering::Relaxed);
            begun(Step { task, node, thread: thread(), since: Instant::now(), left_out: false });
        }
        return left_out;
    }
    let step = ended(task).filter(|step| step.node == node);
    match (second_half(left_out, step.is_some()), step) {
        (Some(Fault::LeftLocked), Some(step)) => {
            if !GIVES_BACK.load(Ordering::Relaxed) {
                left_behind(step);
            }
            left_locked(step, "between its two halves");
        }
        (Some(Fault::NeverLocked), _) => {
            return never_locked(task, node);
        }
        _ => {}
    }
    left_out
}

#[unsafe(naked)]
extern "system" fn driver_asks() {
    core::arch::naked_asm!("mov r8, rsi", "jmp {to}", to = sym asked_by_the_driver)
}

#[unsafe(naked)]
extern "system" fn timed_asks() {
    core::arch::naked_asm!(
        "movzx eax, bl",
        "lea r9, [rdi + rax]",
        "mov r8, qword ptr [rsp + 0x70]",
        "jmp {to}",
        to = sym asked_by_a_half
    )
}

#[unsafe(naked)]
extern "system" fn after_asks() {
    core::arch::naked_asm!(
        "movzx eax, bl",
        "lea r9, [rsi + rax]",
        "mov r8, qword ptr [rsp + 0x58]",
        "jmp {to}",
        to = sym asked_by_a_half
    )
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn five(bytes: &[u8], at: usize) -> [u8; 5] {
    bytes[at..at + 5].try_into().expect("five bytes")
}

unsafe fn place(base: usize, gives_back: bool, watched: bool) -> Result<(), String> {
    let read: [(usize, &[u8]); 6] = [
        (LEFT_OUT, &LEFT_OUT_BYTES),
        (WAKE, &WAKE_BYTES),
        (SLEEP, &SLEEP_BYTES),
        (DRIVER, &DRIVER_BYTES),
        (TIMED, &TIMED_BYTES),
        (AFTER, &AFTER_BYTES),
    ];
    let of_sleeps = SLEEPS.iter().map(|(rva, bytes)| (*rva, &bytes[..]));
    let other = read
        .into_iter()
        .chain(of_sleeps)
        .find(|(rva, bytes)| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) } != *bytes);
    if let Some((rva, _)) = other {
        return Err(format!("title+{rva:#x} is not the code read for this"));
    }
    LEFT_OUT_AT.store(base + LEFT_OUT, Ordering::Release);
    WAKE_AT.store(base + WAKE, Ordering::Release);
    let calls: [(usize, [u8; 5], usize); 3] = [
        (TIMED + TIMED_ASKS, five(&TIMED_BYTES, TIMED_ASKS), timed_asks as *const () as usize),
        (AFTER + AFTER_ASKS, five(&AFTER_BYTES, AFTER_ASKS), after_asks as *const () as usize),
        (DRIVER + DRIVER_ASKS, five(&DRIVER_BYTES, DRIVER_ASKS), driver_asks as *const () as usize),
    ];
    for (rva, bytes, hook) in calls {
        unsafe { coroq_loader::call_site(base + rva, &bytes, hook) }.map_err(|e| format!("title+{rva:#x}: {e}"))?;
    }
    if watched {
        unsafe { watch::place(base) }?;
    }
    GIVES_BACK.store(gives_back, Ordering::Release);
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let on = |name: &str| asked(std::env::var(name).ok().as_deref());
    let (gives_back, watched) = (on("COROQ_STEP_LOCK"), on("COROQ_STEP_LOCK_WATCH"));
    if !gives_back && !watched {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("step lock: no site for this build: COROQ_STEP_LOCK and COROQ_STEP_LOCK_WATCH do nothing");
        return;
    }
    match unsafe { place(base, gives_back, watched) } {
        Ok(()) => {
            tracing::info!(
                "step lock: {}; {}",
                if gives_back {
                    "a step of a motion task left out after it took its node's lock gives it back (COROQ_STEP_LOCK=1)"
                } else {
                    "steps of motion tasks are counted, none is changed"
                },
                if watched {
                    "who sleeps three seconds on such a lock is named here (COROQ_STEP_LOCK_WATCH=1)"
                } else {
                    "nobody watches who sleeps on such a lock (COROQ_STEP_LOCK_WATCH=1)"
                },
            );
            watch::start();
        }
        Err(why) => tracing::warn!("step lock: {why}: the title's own way stays"),
    }
}

#[cfg(test)]
mod tests;
