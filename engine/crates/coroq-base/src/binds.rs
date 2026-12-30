// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::asm;
use std::arch::x86_64::_rdtsc;
use std::cell::Cell;
use std::fmt;
use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicU8, AtomicU32, AtomicU64, AtomicUsize,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};
use std::time::Instant;

pub const SWITCH: &str = "COROQ_PSO_BINDS_NOTED";
const THREADS: usize = 64;
const KEPT: usize = 64;
const NAME: usize = 24;
const TOLD: usize = 12;
const NO_SEAT: usize = usize::MAX;
const NOT_ASKED: usize = usize::MAX - 1;

pub type Namer = fn(usize, &mut dyn fmt::Write) -> fmt::Result;

struct Bind {
    pipeline: AtomicUsize,
    list: AtomicUsize,
    began: AtomicU64,
    ended: AtomicU64,
}

#[repr(align(64))]
struct Seat {
    thread: AtomicU32,
    count: AtomicU64,
    name: [AtomicU8; NAME],
    binds: [Bind; KEPT],
}

static SEATS: [Seat; THREADS] = [const {
    Seat {
        thread: AtomicU32::new(0),
        count: AtomicU64::new(0),
        name: [const { AtomicU8::new(0) }; NAME],
        binds: [const {
            Bind {
                pipeline: AtomicUsize::new(0),
                list: AtomicUsize::new(0),
                began: AtomicU64::new(0),
                ended: AtomicU64::new(0),
            }
        }; KEPT],
    }
}; THREADS];

static FOUND_AT: AtomicU64 = AtomicU64::new(0);
static DRIVER_TOLD: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static PACE: OnceLock<Option<(u64, Instant)>> = OnceLock::new();
static NAMER: OnceLock<Namer> = OnceLock::new();

struct Held(Cell<usize>);

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(seat) = SEATS.get(self.0.replace(NO_SEAT)) {
            seat.thread.store(0, Release);
        }
    }
}

thread_local! {
    static HELD: Held = const { Held(Cell::new(NOT_ASKED)) };
}

fn ticks() -> u64 {
    unsafe { _rdtsc() }
}

fn this_thread() -> u32 {
    let id: u32;
    unsafe { asm!("mov {:e}, gs:[0x48]", out(reg) id, options(nostack, preserves_flags, readonly)) };
    id
}

fn on() -> bool {
    PACE.get_or_init(|| {
        let on = std::env::var(SWITCH).map_or(true, |value| value.trim() != "0");
        tracing::info!(
            on,
            "pipelines: the last {KEPT} each thread bound are {} for the report of a damaged memory ({SWITCH})",
            if on { "kept" } else { "not kept" }
        );
        on.then(|| (ticks(), Instant::now()))
    })
    .is_some()
}

fn take(thread: u32) -> usize {
    let free = |seat: &Seat| seat.thread.compare_exchange(0, thread, AcqRel, Relaxed).is_ok();
    let Some(at) = SEATS.iter().position(free) else { return NO_SEAT };
    SEATS[at].count.store(0, Relaxed);
    let current = std::thread::current();
    let bytes = current.name().unwrap_or("").bytes().chain(std::iter::repeat(0));
    SEATS[at].name.iter().zip(bytes).for_each(|(kept, byte)| kept.store(byte, Relaxed));
    at
}

fn seat() -> Option<&'static Seat> {
    let at = HELD
        .try_with(|held| {
            if held.0.get() == NOT_ASKED {
                held.0.set(if on() { take(this_thread()) } else { NO_SEAT });
            }
            held.0.get()
        })
        .unwrap_or(NO_SEAT);
    SEATS.get(at)
}

fn begin(pipeline: usize, list: usize) -> Option<&'static Bind> {
    let seat = seat()?;
    if FOUND_AT.load(Relaxed) != 0 {
        return None;
    }
    let n = seat.count.load(Relaxed);
    let bind = &seat.binds[n as usize % KEPT];
    bind.ended.store(0, Relaxed);
    bind.pipeline.store(pipeline, Relaxed);
    bind.list.store(list, Relaxed);
    bind.began.store(ticks(), Relaxed);
    seat.count.store(n + 1, Release);
    Some(bind)
}

#[inline]
pub fn around<R>(pipeline: usize, list: usize, bind: impl FnOnce() -> R) -> R {
    let noted = begin(pipeline, list);
    let result = bind();
    if let Some(noted) = noted {
        noted.ended.store(ticks(), Release);
    }
    result
}

pub fn telling_the_driver<R>(tell: impl FnOnce() -> R) -> R {
    let [began, ended, times] = &DRIVER_TOLD;
    if FOUND_AT.load(Relaxed) != 0 {
        return tell();
    }
    ended.store(0, Relaxed);
    began.store(ticks(), Release);
    times.fetch_add(1, Relaxed);
    let result = tell();
    ended.store(ticks(), Release);
    result
}

pub fn named_by(namer: Namer) {
    let _ = NAMER.set(namer);
}

pub fn found_damage() {
    let _ = FOUND_AT.compare_exchange(0, ticks().max(1), AcqRel, Relaxed);
}

#[derive(Clone, Copy)]
struct Seen {
    pipeline: usize,
    list: usize,
    began: u64,
    ended: Option<u64>,
}

impl Seat {
    fn seen(&self) -> impl Iterator<Item = Seen> {
        let count = self.count.load(Acquire);
        (count.saturating_sub(KEPT as u64)..count).rev().map(move |n| {
            let bind = &self.binds[n as usize % KEPT];
            let ended = bind.ended.load(Acquire);
            Seen {
                pipeline: bind.pipeline.load(Relaxed),
                list: bind.list.load(Relaxed),
                began: bind.began.load(Relaxed),
                ended: (ended != 0).then_some(ended),
            }
        })
    }

    fn tell_name(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        write!(out, "thread {}", self.thread.load(Relaxed))?;
        let mut bytes = self.name.iter().map(|byte| byte.load(Relaxed)).take_while(|&byte| byte != 0).peekable();
        if bytes.peek().is_none() {
            return Ok(());
        }
        out.write_str(" \"")?;
        bytes.try_for_each(|byte| out.write_char(if matches!(byte, b' '..=b'~') { char::from(byte) } else { '?' }))?;
        out.write_str("\"")
    }
}

struct Clock {
    zero: u64,
    a_microsecond: f64,
}

impl Clock {
    fn at(&self, ticks: u64) -> f64 {
        ticks.wrapping_sub(self.zero).cast_signed() as f64 / self.a_microsecond
    }

    fn tell(&self, seen: &Seen, out: &mut dyn fmt::Write) -> fmt::Result {
        write!(out, " on the list {:#x}, ", seen.list)?;
        self.tell_span(seen.began, seen.ended, out)
    }

    fn tell_span(&self, began: u64, ended: Option<u64>, out: &mut dyn fmt::Write) -> fmt::Result {
        write!(out, "from {:.1} ", self.at(began))?;
        match ended {
            Some(ended) => writeln!(out, "to {:.1}", self.at(ended)),
            None => out.write_str("on, not over\n"),
        }
    }
}

pub fn tell(out: &mut dyn fmt::Write) -> fmt::Result {
    let Some(&Some((first, since))) = PACE.get() else { return Ok(()) };
    let me = this_thread();
    let mine = SEATS.iter().find(|seat| seat.thread.load(Acquire) == me);
    let last = mine.and_then(|seat| seat.seen().next());
    let found = match FOUND_AT.load(Relaxed) {
        0 => ticks(),
        at => at,
    };
    let us = since.elapsed().as_secs_f64() * 1e6;
    let a_microsecond = if us > 0.0 { ticks().wrapping_sub(first) as f64 / us } else { 1.0 };
    let clock = Clock { zero: last.map_or(found, |last| last.began), a_microsecond };
    let others = || {
        SEATS
            .iter()
            .filter(move |seat| mine.is_none_or(|mine| !std::ptr::eq(*seat, mine)) && seat.thread.load(Acquire) != 0)
    };
    match &last {
        Some(last) => {
            out.write_str("pipelines bound, in microseconds from this thread's last one; the damage was found at ")?;
            writeln!(out, "{:.1}:", clock.at(found))?;
            write!(out, "  this thread: {:#x}", last.pipeline)?;
            clock.tell(last, out)?;
            let same = others().flat_map(|seat| seat.seen().map(move |seen| (seat, seen)));
            let mut told = 0;
            for (seat, seen) in same.filter(|(_, seen)| seen.pipeline == last.pipeline) {
                told += 1;
                if told <= TOLD {
                    out.write_str("  ")?;
                    seat.tell_name(out)?;
                    out.write_str(": the same one")?;
                    clock.tell(&seen, out)?;
                }
            }
            match told {
                0 => out.write_str("  no other thread bound that one among its last ones\n")?,
                _ if told > TOLD => writeln!(out, "  and {} times more, by the other threads", told - TOLD)?,
                _ => {}
            }
        }
        None => out.write_str(
            "pipelines bound, in microseconds from where the damage was found:\n  this thread bound none\n",
        )?,
    }
    for seat in others() {
        let Some(then) = seat.seen().find(|seen| seen.began <= found) else { continue };
        out.write_str("  ")?;
        seat.tell_name(out)?;
        write!(out, ", its last one by then: {:#x}", then.pipeline)?;
        clock.tell(&then, out)?;
    }
    let [began, ended, times] = DRIVER_TOLD.each_ref().map(|told| told.load(Acquire));
    if began != 0 {
        write!(out, "  the driver was told what its background threads may do, times: {times}, the last ")?;
        clock.tell_span(began, (ended != 0).then_some(ended), out)?;
    }
    if let Some((last, namer)) = last.zip(NAMER.get()) {
        write!(out, "  {:#x} is ", last.pipeline)?;
        namer(last.pipeline, out)?;
        out.write_str("\n")?;
    }
    out.write_str("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::Mutex;

    static ALONE: Mutex<()> = Mutex::new(());

    fn told() -> String {
        let mut text = String::new();
        tell(&mut text).expect("written");
        text
    }

    #[test]
    fn the_report_names_the_threads_that_bound_the_same_pipeline_at_the_same_time() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let (inside, done) = (Barrier::new(2), Barrier::new(2));
        std::thread::scope(|scope| {
            let (inside, done) = (&inside, &done);
            std::thread::Builder::new()
                .name("coroq-stream-7".into())
                .spawn_scoped(scope, move || {
                    around(0x7100, 0x20, || ());
                    around(0x7110, 0x21, || inside.wait());
                    around(0x7120, 0x22, || ());
                    done.wait();
                })
                .expect("a thread");
            let text = around(0x7110, 0x30, || {
                inside.wait();
                told()
            });
            done.wait();
            assert!(text.contains("  this thread: 0x7110 on the list 0x30, from 0.0 on, not over\n"), "{text}");
            let other = text.lines().find(|line| line.contains(": the same one")).unwrap_or_else(|| panic!("{text}"));
            assert!(other.contains("\"coroq-stream-7\": the same one on the list 0x21, from "), "{other}");
            assert!(text.contains("\"coroq-stream-7\", its last one by then: 0x71"), "{text}");
        });
    }

    #[test]
    fn a_thread_keeps_its_last_ones_and_gives_its_seat_back() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let text = std::thread::spawn(|| {
            (0..KEPT + 5).for_each(|n| around(0x9000 + n, 0x50, || ()));
            let seat = seat().expect("a seat");
            let kept: Vec<usize> = seat.seen().map(|seen| seen.pipeline).collect();
            assert_eq!(kept, (5..KEPT + 5).rev().map(|n| 0x9000 + n).collect::<Vec<_>>());
            assert!(seat.seen().all(|seen| seen.ended.is_some_and(|ended| ended >= seen.began)));
            told()
        })
        .join()
        .expect("the thread");
        let last = format!("  this thread: {:#x} on the list 0x50, from 0.0 to ", 0x9000 + KEPT + 4);
        assert!(text.contains(&last), "{text}");
        assert!(text.contains("  no other thread bound that one among its last ones\n"), "{text}");
        for _ in 0..THREADS * 2 {
            let seated = std::thread::spawn(|| seat().is_some()).join().expect("the thread");
            assert!(seated, "a thread that ends leaves its seat");
        }
    }

    #[test]
    fn a_thread_that_bound_none_tells_what_the_others_did() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        around(0x100, 0x200, || ());
        let text = std::thread::spawn(told).join().expect("the thread");
        let begins =
            "pipelines bound, in microseconds from where the damage was found:\n  this thread bound none\n  thread ";
        assert!(text.starts_with(begins), "{text}");
        assert!(text.contains(", its last one by then: 0x100 on the list 0x200, from -"), "{text}");
        assert!(!text.contains(" is the game's ") && !text.contains("the same one"), "{text}");
    }

    #[test]
    fn the_report_says_when_the_driver_was_last_told_what_to_do() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let last = |text: &str| {
            let line = text.lines().find(|line| line.starts_with("  the driver was told ")).map(str::to_owned);
            line.unwrap_or_else(|| panic!("{text}"))
        };
        let within = telling_the_driver(|| {
            around(0x300, 0x400, || ());
            told()
        });
        assert!(last(&within).ends_with(" on, not over"), "{within}");
        let after = last(&told());
        let (began, ended) =
            after.split_once(", the last from ").and_then(|(_, span)| span.split_once(" to ")).expect("a span");
        let [began, ended] = [began, ended].map(|at| at.parse::<f64>().expect("microseconds"));
        assert!(began <= 0.0 && ended >= 0.0, "the bind stands inside the call: {after}");
    }

    #[test]
    #[ignore = "times what a note costs, run alone with --ignored --nocapture"]
    fn what_a_note_costs() {
        const TIMES: usize = 20_000_000;
        fn each(bind: impl Fn(usize)) -> f64 {
            let began = Instant::now();
            (0..TIMES).for_each(|n| bind(std::hint::black_box(n)));
            began.elapsed().as_nanos() as f64 / TIMES as f64
        }
        let bare = each(|n| _ = std::hint::black_box(n));
        let noted = each(|n| around(0x1000 + n % 100, 0x2000, || _ = std::hint::black_box(n)));
        println!("a bind: {noted:.1} ns with its note, {bare:.1} without");
    }
}
