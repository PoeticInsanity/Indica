// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{At, Board, Call, Slot};

const READS_STACKS: &str = "COROQ_LONG_SEND_STACKS";
const STACKS: u32 = 24;
const WHOLE_STACKS: u32 = 6;
const STOOD_STACKS: u32 = 4;
const BEHIND_IT: usize = 6;
const WORKS_FROM: u64 = 10;

type Ticks = Vec<(u32, u64)>;

pub(super) trait Evidence {
    fn stack(&mut self, thread: u32) -> String;
    fn others(&mut self, thread: u32) -> String;
    fn driver(&mut self, known: Option<&Ticks>) -> Ticks;
    fn whole(&mut self, why: &str);
}

pub(super) struct Process;

fn some_left(of: &AtomicU32, most: u32) -> bool {
    of.fetch_add(1, Relaxed) < most
}

fn stacks_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn stacks_asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| stacks_by(std::env::var(READS_STACKS).ok().as_deref()))
}

fn in_one_line(all: &mut String, thread: u32, name: &str, stack: &str) {
    let _ = write!(all, "\n  {thread} \"{name}\" {stack}");
}

pub(super) fn place_by_place(all: &mut String, thread: u32, name: &str, stack: &str) {
    let _ = write!(all, "\n  thread {thread} \"{name}\"");
    for (nth, place) in stack.split(" < ").enumerate() {
        let _ = write!(all, "\n    #{nth:<2} {place}");
    }
}

pub(super) fn stood(why: &str) -> bool {
    static WALKED: AtomicU32 = AtomicU32::new(0);
    let reads = stacks_asked() && some_left(&WALKED, STOOD_STACKS);
    if reads {
        every_stack_later(why, "every thread's stack follows", place_by_place);
    }
    reads
}

fn every_stack_later(why: &str, head: &'static str, each: fn(&mut String, u32, &str, &str)) {
    let threads = crate::host::background_threads::our_threads();
    let began = Instant::now();
    let Some(read) = crate::diag::stall::stacks_of(&threads) else { return };
    let took_ms = began.elapsed().as_secs_f64() * 1e3;
    let why = why.to_owned();
    let say = move || {
        let mut all = String::new();
        for (thread, stack) in read().into_iter().filter(|(_, stack)| !stack.is_empty()) {
            each(&mut all, thread, &crate::diag::stall::query_thread_name(thread), &stack);
        }
        tracing::info!(target: "coroq_gpu::host", "{why}; {head}, all within {took_ms:.1} ms:{all}");
    };
    let _ = std::thread::Builder::new().name("coroq-stacks".into()).spawn(say);
}

impl Evidence for Process {
    fn stack(&mut self, thread: u32) -> String {
        static WALKED: AtomicU32 = AtomicU32::new(0);
        if stacks_asked() && some_left(&WALKED, STACKS) { crate::diag::stall::stack_of(thread) } else { String::new() }
    }

    fn others(&mut self, thread: u32) -> String {
        crate::diag::stall::others_at(thread)
    }

    fn driver(&mut self, known: Option<&Ticks>) -> Ticks {
        crate::host::background_threads::ticks_of_each(known.map(|known| known.iter().map(|(id, _)| *id).collect()))
    }

    fn whole(&mut self, why: &str) {
        static WALKED: AtomicU32 = AtomicU32::new(0);
        if stacks_asked() && some_left(&WALKED, WHOLE_STACKS) {
            every_stack_later(why, "where every thread stood then", in_one_line);
        }
    }
}

#[derive(Default)]
struct Driver {
    first: Ticks,
    last: Ticks,
    at_first: Option<usize>,
    at_last: usize,
}

impl Driver {
    const fn new() -> Driver {
        Driver { first: Vec::new(), last: Vec::new(), at_first: None, at_last: 0 }
    }

    fn since(now: &Ticks, before: &Ticks) -> Vec<u64> {
        now.iter()
            .filter_map(|(id, ticks)| before.iter().find(|(known, _)| known == id).map(|(_, then)| ticks.saturating_sub(*then)))
            .collect()
    }

    fn next(&mut self, now: Ticks, interval_us: u64) {
        let at_work = Driver::since(&now, &self.last).into_iter().filter(|ticks| ticks * WORKS_FROM >= interval_us * 10).count();
        self.at_first.get_or_insert(at_work);
        self.at_last = at_work;
        self.last = now;
    }

    fn said(&self) -> String {
        let ran: u64 = Driver::since(&self.last, &self.first).iter().sum();
        match self.at_first {
            None if self.first.is_empty() => "the driver's own compiles not looked at yet".to_owned(),
            None => format!("{} threads of the driver's own compiles", self.first.len()),
            Some(at_first) => format!(
                "of the {} threads of the driver's own compiles {at_first} worked at first and {} at the last look, {:.0} ms in all",
                self.first.len(),
                self.at_last,
                ran as f64 / 1e4
            ),
        }
    }
}

pub(super) struct Seen {
    of: Option<At>,
    first_us: u64,
    last_us: u64,
    looks: u32,
    told_elsewhere: bool,
    text: String,
    behind_it: usize,
    driver: Driver,
}

pub(super) struct Told {
    pub(super) told_elsewhere: bool,
    pub(super) text: String,
}

impl Seen {
    pub(super) const fn new() -> Seen {
        Seen {
            of: None,
            first_us: 0,
            last_us: 0,
            looks: 0,
            told_elsewhere: false,
            text: String::new(),
            behind_it: 0,
            driver: Driver::new(),
        }
    }

    pub(super) fn said_of(&self, at: &At) -> Option<Told> {
        if self.of != Some(*at) {
            return None;
        }
        let mut text = format!("{:.0} ms in, {}", (self.first_us - at.since_us) as f64 / 1e3, self.text);
        if self.behind_it != 0 {
            let _ = write!(text, "; {} of our threads stood behind it", self.behind_it);
        }
        let _ = write!(text, "; {}, {} look(s)", self.driver.said(), self.looks);
        Some(Told { told_elsewhere: self.told_elsewhere, text })
    }
}

fn long(at: &At, longer_us: u64, now_us: u64) -> bool {
    now_us.saturating_sub(at.since_us) >= longer_us
}

fn first_look(at: At, others: &[At], longer_us: u64, now_us: u64, evidence: &mut impl Evidence) -> Seen {
    let holder = others.iter().find(|other| other.thread == at.behind && at.behind != 0);
    let told_elsewhere =
        at.call.is_a_turn() && holder.is_some_and(|holder| !holder.call.is_a_turn() && long(holder, longer_us, now_us));
    if told_elsewhere {
        return Seen { of: Some(at), first_us: now_us, last_us: now_us, looks: 1, told_elsewhere, ..Seen::new() };
    }
    let stood = if at.behind != 0 { at.behind } else { at.thread };
    let stack = evidence.stack(stood);
    let mut text = if stack.is_empty() { format!("its stack not read ({READS_STACKS}=1)") } else { format!("it was at {stack}") };
    if at.behind != 0 {
        let doing = holder.map_or("none of these calls", |holder| holder.call.name());
        text = format!("thread {stood}, which held it, was in {doing}, {text}");
    }
    let others = evidence.others(at.thread);
    if !others.is_empty() {
        let _ = write!(text, "; others: {others}");
    }
    Seen { of: Some(at), first_us: now_us, last_us: now_us, looks: 1, text, ..Seen::new() }
}

fn look_at(slot: &Slot, at: At, others: &[At], longer_us: u64, now_us: u64, evidence: &mut impl Evidence) {
    let behind_it = others.iter().filter(|other| other.call.is_a_turn() && other.behind == at.thread).count().min(BEHIND_IT);
    let known = {
        let seen = slot.seen.lock().unwrap_or_else(|e| e.into_inner());
        (seen.of == Some(at)).then(|| (seen.told_elsewhere, seen.last_us, seen.driver.last.clone()))
    };
    match known {
        None => {
            let mut fresh = first_look(at, others, longer_us, now_us, evidence);
            fresh.behind_it = behind_it;
            let told_elsewhere = fresh.told_elsewhere;
            *slot.seen.lock().unwrap_or_else(|e| e.into_inner()) = fresh;
            if told_elsewhere {
                return;
            }
            if at.call != Call::Making {
                evidence.whole(&format!(
                    "a call stood: {}, for {} ms",
                    at.call.name(),
                    now_us.saturating_sub(at.since_us) / 1_000
                ));
            }
            let first = evidence.driver(None);
            let mut seen = slot.seen.lock().unwrap_or_else(|e| e.into_inner());
            seen.driver = Driver { last: first.clone(), first, ..Driver::new() };
        }
        Some((true, ..)) => {}
        Some((false, last_us, last)) => {
            let now = evidence.driver(Some(&last));
            let mut seen = slot.seen.lock().unwrap_or_else(|e| e.into_inner());
            seen.driver.next(now, now_us.saturating_sub(last_us));
            seen.looks += 1;
            seen.last_us = now_us;
            seen.behind_it = seen.behind_it.max(behind_it);
        }
    }
}

pub(super) fn look(board: &Board, longer_than: Duration, now_us: u64, evidence: &mut impl Evidence) {
    board.watched.store(true, Relaxed);
    let longer_us = longer_than.as_micros() as u64;
    let used = board.used();
    if !used.iter().filter_map(Slot::at).any(|at| long(&at, longer_us, now_us)) {
        return;
    }
    let all: Vec<At> = used.iter().filter_map(Slot::at).collect();
    for slot in used {
        if let Some(at) = slot.at().filter(|at| long(at, longer_us, now_us)) {
            look_at(slot, at, &all, longer_us, now_us, evidence);
        }
    }
}

#[cfg(test)]
#[test]
fn stacks_are_read_only_where_it_is_asked() {
    assert_eq!([None, Some(""), Some("0"), Some("yes"), Some(" 1 ")].map(stacks_by), [false, false, false, false, true]);
    assert_eq!(Process.stack(super::this_thread()), "");
}

const _: () = assert!(Call::ALL.len() == Call::Reset as usize);
