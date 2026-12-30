// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::submission::spread_counts::Spread;

const LENGTHS: [u32; 6] = [0, 1, 16, 64, 256, 1024];
const LONG: Duration = Duration::from_millis(5);
const MOST_SAID: u32 = 16;

#[derive(Clone, Copy)]
pub(super) enum N {
    Lists,
    Few,
    Asked,
    AtOnce,
    SubmitWaits,
    SubmitWaitNs,
    SubmitLong,
    TitleWaits,
    TitleWaitNs,
    TitleLong,
    Ends,
    EndWaitNs,
    EndLong,
    EndsBelow,
    EndBelowNs,
    EndBelowLong,
    CarriedNs,
    Works,
    LookedAgain,
    Changed,
    Rewritten,
    PhaseNoted,
    PhaseNotedNs,
    PhaseDirect,
    PhaseDirectNs,
    EndedNoted,
    EndedNotedHere,
    EndedDirect,
    EndedDirectHere,
    PutOff,
    PutOffNs,
    LookedForLate,
    BuffersOver,
    WentFirst,
    Length,
}

const COUNT: usize = N::Length as usize + LENGTHS.len();

static COUNTS: Spread<COUNT> = Spread::new();
static LONGEST: AtomicU32 = AtomicU32::new(0);
static LONGEST_WAIT_NS: AtomicU64 = AtomicU64::new(0);
static LONGEST_PUT_OFF_NS: AtomicU64 = AtomicU64::new(0);

pub(super) fn add(n: N, by: u64) {
    COUNTS.add(n as usize, by);
}

pub(super) fn recorded(works: u32) {
    add(N::Works, works.into());
    let length = LENGTHS.iter().rposition(|&from| works >= from).unwrap_or(0);
    COUNTS.add(N::Length as usize + length, 1);
    if works > LONGEST.load(Relaxed) {
        LONGEST.fetch_max(works, Relaxed);
    }
}

pub(super) fn phase(noted: bool, took: Duration) {
    let (times, ns) = if noted { (N::PhaseNoted, N::PhaseNotedNs) } else { (N::PhaseDirect, N::PhaseDirectNs) };
    add(times, 1);
    add(ns, took.as_nanos() as u64);
}

pub(super) fn waited(times: N, from: Instant) {
    let took = from.elapsed();
    let below = matches!(times, N::Ends) && priority() < 0;
    let (spent, long) = match times {
        N::SubmitWaits => (N::SubmitWaitNs, N::SubmitLong),
        N::TitleWaits => (N::TitleWaitNs, N::TitleLong),
        _ if below => (N::EndBelowNs, N::EndBelowLong),
        _ => (N::EndWaitNs, N::EndLong),
    };
    add(if below { N::EndsBelow } else { times }, 1);
    add(spent, took.as_nanos() as u64);
    if took > LONG {
        add(long, 1);
        say(long, took);
    }
    if !below {
        LONGEST_WAIT_NS.fetch_max(took.as_nanos() as u64, Relaxed);
    }
}

pub(super) fn put_off(since: Instant) {
    let ns = since.elapsed().as_nanos() as u64;
    add(N::PutOff, 1);
    add(N::PutOffNs, ns);
    LONGEST_PUT_OFF_NS.fetch_max(ns, Relaxed);
}

pub(super) fn priority() -> i32 {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
    unsafe { GetThreadPriority(GetCurrentThread()) }
}

#[cold]
fn say(long: N, took: Duration) {
    static SAID: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
    let (kind, who) = match long {
        N::SubmitLong => (0, "a submission"),
        N::TitleLong => (1, "a call whose answer the title reads"),
        N::EndLong => (2, "the end of an object"),
        _ => (3, "the end of an object, on a thread that runs below the others,"),
    };
    if SAID[kind].fetch_add(1, Relaxed) < MOST_SAID {
        tracing::info!(
            ms = format_args!("{:.2}", took.as_secs_f64() * 1e3),
            thread = crate::host::background_threads::this_thread_name(),
            priority = priority(),
            "command lists noted: {who} waited for calls noted before it ({MOST_SAID} at most of each kind are said)"
        );
    }
}

pub(super) fn stack() {
    thread_local!(static SAID: Cell<bool> = const { Cell::new(false) });
    if !SAID.replace(true) {
        let [left, whole] = stack_left().map(|bytes| bytes >> 10);
        tracing::info!(
            left,
            whole,
            thread = crate::host::background_threads::this_thread_name(),
            priority = priority(),
            "command lists noted: a thread of the title carries out calls noted before; its stack has {left} KB left of {whole}"
        );
    }
}

pub(super) fn stack_left() -> [usize; 2] {
    use windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits;
    let (mut low, mut high) = (0, 0);
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    let here = (&raw const low).addr();
    [here.saturating_sub(low), high.saturating_sub(low)]
}

pub(super) fn ended(noted: bool, here: bool) {
    let (all, own) = if noted { (N::EndedNoted, N::EndedNotedHere) } else { (N::EndedDirect, N::EndedDirectHere) };
    add(all, 1);
    if here {
        add(own, 1);
    }
}

fn text(seen: &Mutex<[u64; COUNT]>, frames: f64) -> String {
    let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
    let each: [f64; COUNT] = std::array::from_fn(|k| {
        let now = COUNTS.get(k);
        (now - std::mem::replace(&mut seen[k], now)) as f64 / frames.max(1.0)
    });
    let of = |n: N| each[n as usize];
    let long = |n: N| COUNTS.get(n as usize);
    let phase = |times: N, ns: N| format!("{:.2} ms over {:.0}", of(ns) / of(times).max(1e-9) / 1e6, of(times) * frames);
    let ended = |times: N, all: N, own: N| {
        let each = |n: N| of(n) / of(times).max(1e-9);
        format!("{:.2} each ({:.2} by the thread that records it)", each(all), each(own))
    };
    let lengths: Vec<String> = LENGTHS
        .iter()
        .enumerate()
        .map(|(k, from)| format!("{from}+ {:.1}", each[N::Length as usize + k]))
        .collect();
    let looked_again = if super::again::on() {
        format!(
            "tables and blocks of constants looked at again at the end of their list {:.1}: from the start, views changed since \
             their call in {}, constants written after it in {} (what the card reads of those is taken when the list is sent)",
            of(N::LookedAgain),
            long(N::Changed),
            long(N::Rewritten)
        )
    } else {
        format!("tables and blocks of constants not looked at again at the end of their list ({}=1)", super::again::SWITCH)
    };
    format!(
        "the chosen phases took, on the title's thread, {} noted and {} not noted; objects that ended while one of them ran, \
         {} noted and {} not noted; lists {:.1} ({:.0} draws and dispatches; by their number: {}; the longest {}), carried out \
         by the title's thread at the close {:.1}, handed over {:.1} ({:.2} ms of the threads that carry them out), made to go \
         on at once {:.1}; the submissions waited {:.1} times {:.3} ms, the \
         title's threads {:.1} times {:.3} ms, the end of an object {:.1} times {:.3} ms; longer than 5 ms from the start: {} \
         waits of a submission, {} of the title's threads, {} at the end of an object, the longest {:.2} ms; threads that run \
         below the others waited at the end of an object {:.1} times {:.3} ms, longer than 5 ms {} times from the start; \
         {looked_again}; objects let go while calls noted before were still to be carried out, ended after them without a wait \
         {:.2}, {:.3} ms later, \
         the longest {:.2} ms from the start; calls noted before that looked for one of them at its address {} from the start, \
         buffers among them that left theirs sooner to another made there {}; threads that carry calls out put first for one that \
         waited {:.2} times",
        phase(N::PhaseNoted, N::PhaseNotedNs),
        phase(N::PhaseDirect, N::PhaseDirectNs),
        ended(N::PhaseNoted, N::EndedNoted, N::EndedNotedHere),
        ended(N::PhaseDirect, N::EndedDirect, N::EndedDirectHere),
        of(N::Lists),
        of(N::Works),
        lengths.join(", "),
        LONGEST.swap(0, Relaxed),
        of(N::Few),
        of(N::Asked),
        of(N::CarriedNs) / 1e6,
        of(N::AtOnce),
        of(N::SubmitWaits),
        of(N::SubmitWaitNs) / 1e6,
        of(N::TitleWaits),
        of(N::TitleWaitNs) / 1e6,
        of(N::Ends),
        of(N::EndWaitNs) / 1e6,
        long(N::SubmitLong),
        long(N::TitleLong),
        long(N::EndLong),
        LONGEST_WAIT_NS.load(Relaxed) as f64 / 1e6,
        of(N::EndsBelow),
        of(N::EndBelowNs) / 1e6,
        long(N::EndBelowLong),
        of(N::PutOff),
        of(N::PutOffNs) / of(N::PutOff).max(1e-9) / 1e6,
        LONGEST_PUT_OFF_NS.load(Relaxed) as f64 / 1e6,
        long(N::LookedForLate),
        long(N::BuffersOver),
        of(N::WentFirst)
    )
}

pub(crate) fn report(frames: f64) {
    static SEEN: Mutex<[u64; COUNT]> = Mutex::new([0; COUNT]);
    if super::on() {
        tracing::info!("command lists noted, per frame over {frames:.0} frames: {}", text(&SEEN, frames));
    }
}

#[cfg(test)]
pub(super) fn of(n: N) -> u64 {
    COUNTS.get(n as usize)
}

#[cfg(test)]
pub(crate) fn text_for_test(frames: f64) -> String {
    static SEEN: Mutex<[u64; COUNT]> = Mutex::new([0; COUNT]);
    text(&SEEN, frames)
}
