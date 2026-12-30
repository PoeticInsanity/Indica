// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{
    AFTER_SLEEPS, GIVEN_BACK, LEFT_BEHIND, LEFT_LOCKED, LOCK_OF_NODE, NEVER_LOCKED, SLEEP, SLEEPS, STEPS, Step,
    TASKS_LEFT_OUT, TIMED_SLEEPS, UNDER_WAY, locked, thread,
};

const EVERY: Duration = Duration::from_millis(500);
const LONG: Duration = Duration::from_secs(3);
const COUNTS_EVERY: Duration = Duration::from_secs(60);
const CALL_LEN: usize = 5;

type Sleep = unsafe extern "system" fn(usize, u32, *mut i64) -> u8;

static SLEEP_AT: AtomicUsize = AtomicUsize::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
static NUMBER: AtomicU64 = AtomicU64::new(0);
static LONG_SLEEPS: AtomicU64 = AtomicU64::new(0);
static ASLEEP: Mutex<Vec<Sleeper>> = Mutex::new(Vec::new());

#[derive(Debug, Clone, Copy)]
pub(super) struct Sleeper {
    number: u64,
    lock: usize,
    from: usize,
    thread: u32,
    since: Instant,
    told: bool,
}

extern "system" fn falls_asleep(lock: usize, count: u32, seen: *mut i64, back: usize) -> u8 {
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let from = back.wrapping_sub(BASE.load(Ordering::Relaxed) + CALL_LEN);
    locked(&ASLEEP).push(Sleeper { number, lock, from, thread: thread(), since: Instant::now(), told: false });
    let sleep: Sleep = unsafe { std::mem::transmute(SLEEP_AT.load(Ordering::Acquire)) };
    let got = unsafe { sleep(lock, count, seen) };
    let woken = {
        let mut asleep = locked(&ASLEEP);
        let at = asleep.iter().position(|s| s.number == number);
        at.map(|at| asleep.swap_remove(at))
    };
    if let Some(slept) = woken.filter(|s| s.told) {
        tracing::warn!(
            "step lock: thread {} goes on after {:.1} s on the lock of node {:#x}",
            slept.thread,
            slept.since.elapsed().as_secs_f64(),
            slept.lock - LOCK_OF_NODE
        );
    }
    got
}

#[unsafe(naked)]
extern "system" fn sleeps() {
    core::arch::naked_asm!("mov r9, qword ptr [rsp]", "jmp {to}", to = sym falls_asleep)
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    BASE.store(base, Ordering::Relaxed);
    SLEEP_AT.store(base + SLEEP, Ordering::Release);
    for (rva, bytes) in &SLEEPS {
        unsafe { coroq_loader::call_site(base + rva, bytes, sleeps as *const () as usize) }
            .map_err(|e| format!("title+{rva:#x}: {e}"))?;
    }
    Ok(())
}

pub(super) fn long_asleep(asleep: &mut [Sleeper], now: Instant) -> Vec<Sleeper> {
    let due = asleep.iter_mut().filter(|s| !s.told && now.saturating_duration_since(s.since) >= LONG);
    due.map(|s| {
        s.told = true;
        *s
    })
    .collect()
}

fn asks_for_it(sleeper: &Sleeper) -> bool {
    [TIMED_SLEEPS, AFTER_SLEEPS].contains(&sleeper.from)
}

pub(super) fn who_has_it(node: usize) -> String {
    let told = |step: &Step, what: &str| {
        let ms = step.since.elapsed().as_millis();
        format!("the step of task {:#x}, begun {ms} ms ago on thread {}, {what}", step.task, step.thread)
    };
    let of_node = |step: &&Step| step.node == node;
    let mut steps: Vec<Step> =
        UNDER_WAY.iter().flat_map(|steps| locked(steps).iter().filter(of_node).copied().collect::<Vec<_>>()).collect();
    steps.sort_by_key(|step| step.since);
    for sleeper in locked(&ASLEEP).iter().filter(|s| s.lock == node + LOCK_OF_NODE && asks_for_it(s)) {
        if let Some(own) = steps.iter().rposition(|step| step.thread == sleeper.thread) {
            steps.remove(own);
        }
    }
    const FAULT: &str = "this is the title's fault that COROQ_STEP_LOCK=1 corrects";
    match (steps.first(), locked(&LEFT_BEHIND).iter().rev().find(of_node)) {
        (Some(step), _) if step.left_out => told(step, &format!("is put off, then left out with the lock: {FAULT}")),
        (Some(step), _) => told(step, "has it and is still under way"),
        (None, Some(step)) => told(step, &format!("was left out before it gave it back: {FAULT}")),
        (None, None) => "no step of a motion task has it: another part of the title took it".to_owned(),
    }
}

fn told_now(now: Instant) -> Vec<(Sleeper, i64)> {
    let mut asleep = locked(&ASLEEP);
    let word = |s: &Sleeper| unsafe { AtomicI64::from_ptr(s.lock as *mut i64) }.load(Ordering::Acquire);
    long_asleep(&mut asleep, now).into_iter().map(|s| (s, word(&s))).collect()
}

fn say((sleeper, word): (Sleeper, i64), now: Instant) {
    let node = sleeper.lock - LOCK_OF_NODE;
    tracing::warn!(
        "step lock: thread {} has slept {:.1} s at title+{:#x} on the lock of node {node:#x} ({word:#x}, {} asleep); {}; \
         nothing is done about it",
        sleeper.thread,
        now.saturating_duration_since(sleeper.since).as_secs_f64(),
        sleeper.from,
        (-(word >> 32)).max(0),
        who_has_it(node),
    );
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Counted {
    pub(super) steps: u64,
    pub(super) sleeps: Option<u64>,
    pub(super) long_sleeps: u64,
    pub(super) left_locked: u64,
    pub(super) given_back: u64,
    pub(super) never_locked: u64,
    pub(super) tasks_left_out: u64,
}

pub(super) fn counted() -> Counted {
    let of = |count: &AtomicU64| count.load(Ordering::Relaxed);
    Counted {
        steps: of(&STEPS),
        sleeps: (SLEEP_AT.load(Ordering::Relaxed) != 0).then(|| of(&NUMBER)),
        long_sleeps: of(&LONG_SLEEPS),
        left_locked: of(&LEFT_LOCKED),
        given_back: of(&GIVEN_BACK),
        never_locked: of(&NEVER_LOCKED),
        tasks_left_out: of(&TASKS_LEFT_OUT),
    }
}

pub(super) fn line(counted: Counted) -> String {
    let Counted { steps, sleeps, long_sleeps, left_locked, given_back, never_locked, tasks_left_out } = counted;
    let sleeps = match sleeps {
        Some(sleeps) => format!("{sleeps} sleeps on such a lock watched, {long_sleeps} of three seconds or more"),
        None => "sleeps on such a lock not watched".to_owned(),
    };
    format!(
        "step lock: {left_locked} left out with the lock taken, {given_back} given back; {never_locked} left out in their \
         first half alone; looked at: {steps} steps, {tasks_left_out} times a task left out, {sleeps}"
    )
}

pub(super) fn start() {
    let looks = || {
        let mut last = Instant::now();
        loop {
            std::thread::sleep(EVERY);
            let now = Instant::now();
            let long = told_now(now);
            LONG_SLEEPS.fetch_add(long.len() as u64, Ordering::Relaxed);
            for sleeper in long {
                say(sleeper, now);
            }
            if now.saturating_duration_since(last) >= COUNTS_EVERY {
                last = now;
                tracing::info!("{}", line(counted()));
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("coroq step lock".into()).spawn(looks) {
        tracing::warn!("step lock: nobody looks at who sleeps: {e}");
    }
}

#[cfg(test)]
pub(super) fn sleeper(thread: u32, since: Instant) -> Sleeper {
    Sleeper { number: 0, lock: LOCK_OF_NODE, from: 0, thread, since, told: false }
}

#[cfg(test)]
pub(super) fn asleep_now() -> Vec<(usize, usize)> {
    locked(&ASLEEP).iter().map(|s| (s.lock, s.from)).collect()
}
