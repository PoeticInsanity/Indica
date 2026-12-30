// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod seen;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use seen::Seen;

const SWITCH: &str = "COROQ_LONG_SEND_MS";
const LONG: Duration = Duration::from_millis(200);
const LINES: u32 = 60;
const SLOTS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub(crate) enum Call {
    Execute = 1,
    Signal,
    Present,
    Generator,
    Making,
    EveryTurn,
    GraphicsTurn,
    LibraryTurn,
    Reset,
}

impl Call {
    const ALL: [(Call, &'static str); 9] = [
        (Call::Execute, "ExecuteCommandLists"),
        (Call::Signal, "a Signal or a Wait"),
        (Call::Present, "the swap chain's Present"),
        (Call::Generator, "DLSS frame generation's own call"),
        (Call::Making, "the making of DLSS frame generation"),
        (Call::EveryTurn, "our turn on every queue"),
        (Call::GraphicsTurn, "our turn on the graphics queue"),
        (Call::LibraryTurn, "our turn on NVIDIA's library"),
        (Call::Reset, "the reset of a command allocator"),
    ];

    fn from(n: u32) -> Option<Call> {
        Call::ALL.iter().find(|(call, _)| *call as u32 == n).map(|(call, _)| *call)
    }

    fn name(self) -> &'static str {
        Call::ALL[self as usize - 1].1
    }

    fn is_a_turn(self) -> bool {
        matches!(self, Call::EveryTurn | Call::GraphicsTurn | Call::LibraryTurn)
    }
}

#[repr(align(64))]
struct Slot {
    thread: AtomicU32,
    call: AtomicU32,
    behind: AtomicU32,
    since_us: AtomicU64,
    seen: Mutex<Seen>,
}

struct Board {
    slots: [Slot; SLOTS],
    taken: AtomicU32,
    watched: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct At {
    thread: u32,
    call: Call,
    behind: u32,
    since_us: u64,
}

impl Slot {
    const fn new() -> Slot {
        Slot {
            thread: AtomicU32::new(0),
            call: AtomicU32::new(0),
            behind: AtomicU32::new(0),
            since_us: AtomicU64::new(0),
            seen: Mutex::new(Seen::new()),
        }
    }

    fn at(&self) -> Option<At> {
        let since_us = self.since_us.load(Acquire);
        let call = Call::from(self.call.load(Relaxed))?;
        let at = At { thread: self.thread.load(Relaxed), call, behind: self.behind.load(Relaxed), since_us };
        (since_us != 0 && self.since_us.load(Acquire) == since_us).then_some(at)
    }
}

impl Board {
    const fn new() -> Board {
        Board { slots: [const { Slot::new() }; SLOTS], taken: AtomicU32::new(0), watched: AtomicBool::new(false) }
    }

    fn slot_for(&self, thread: u32) -> Option<&Slot> {
        let slot = self.slots.get(self.taken.fetch_add(1, Relaxed) as usize)?;
        slot.thread.store(thread, Relaxed);
        Some(slot)
    }

    fn used(&self) -> &[Slot] {
        &self.slots[..(self.taken.load(Relaxed) as usize).min(self.slots.len())]
    }

    fn not_seen(&self) -> &'static str {
        if self.watched.load(Relaxed) { "over before it was looked at" } else { "nothing looks at them (COROQ_STALL_S=0)" }
    }

    fn of(&self, thread: u32) -> Option<At> {
        self.used().iter().filter_map(Slot::at).find(|at| at.thread == thread)
    }
}

static BOARD: Board = Board::new();
static SAID: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static OWN: Option<&'static Slot> = BOARD.slot_for(this_thread());
}

pub(crate) fn this_thread() -> u32 {
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

fn us_at(now: Instant) -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    now.saturating_duration_since(*ORIGIN.get_or_init(|| now)).as_micros() as u64 + 1
}

fn long_by(value: Option<&str>) -> Option<Duration> {
    match value.map(|value| value.trim().parse::<u64>()) {
        Some(Ok(0)) => None,
        Some(Ok(ms)) => Some(Duration::from_millis(ms)),
        _ => Some(LONG),
    }
}

fn longer_than() -> Option<Duration> {
    static ASKED: OnceLock<Option<Duration>> = OnceLock::new();
    *ASKED.get_or_init(|| long_by(std::env::var(SWITCH).ok().as_deref()))
}

#[must_use]
pub(crate) struct Inside(Option<Open>);

struct Open {
    board: &'static Board,
    slot: &'static Slot,
    at: At,
    began: Instant,
    longer_than: Duration,
    queue: &'static str,
    of: &'static str,
    lists: usize,
}

pub(crate) fn inside(call: Call, queue: &'static str, of: &'static str, lists: usize) -> Inside {
    Inside(open(call, 0, queue, of, lists))
}

pub(crate) fn behind(call: Call, holder: u32) -> Inside {
    Inside(open(call, holder, "", "", 0))
}

fn open(call: Call, holder: u32, queue: &'static str, of: &'static str, lists: usize) -> Option<Open> {
    let longer_than = longer_than()?;
    let slot = OWN.try_with(|own| *own).ok().flatten()?;
    Open::begin(&BOARD, slot, longer_than, (call, holder), (queue, of, lists))
}

impl Open {
    fn begin(
        board: &'static Board,
        slot: &'static Slot,
        longer_than: Duration,
        (call, behind): (Call, u32),
        (queue, of, lists): (&'static str, &'static str, usize),
    ) -> Option<Open> {
        if slot.since_us.load(Relaxed) != 0 {
            return None;
        }
        let began = Instant::now();
        let at = At { thread: slot.thread.load(Relaxed), call, behind, since_us: us_at(began) };
        slot.call.store(call as u32, Relaxed);
        slot.behind.store(behind, Relaxed);
        slot.since_us.store(at.since_us, Release);
        Some(Open { board, slot, at, began, longer_than, queue, of, lists })
    }

    fn over(&self) -> Option<String> {
        self.slot.since_us.store(0, Release);
        let took = self.began.elapsed();
        if took < self.longer_than {
            return None;
        }
        let holder = self.board.of(self.at.behind);
        let told = holder.is_some_and(|at| !at.call.is_a_turn() && at.since_us <= self.at.since_us + 1_000);
        let seen = match self.slot.seen.try_lock() {
            Ok(seen) => seen.said_of(&self.at),
            Err(TryLockError::Poisoned(_) | TryLockError::WouldBlock) => None,
        };
        if self.at.call.is_a_turn() && (told || seen.as_ref().is_some_and(|seen| seen.told_elsewhere)) {
            return None;
        }
        let which = match self.at.call {
            Call::Execute => format!(" on the {} queue, {} list(s), {}", self.queue, self.lists, self.of),
            _ if self.queue.is_empty() => String::new(),
            _ => format!(" on the {} queue, {}", self.queue, self.of),
        };
        let held = match self.at.behind {
            0 => String::new(),
            holder => format!(", held by thread {holder} as the wait began"),
        };
        Some(format!(
            "a long call: {:.1} ms in {}{which}{held}; {} ({SWITCH}, 0 for none)",
            took.as_secs_f64() * 1e3,
            self.at.call.name(),
            seen.map_or_else(|| self.board.not_seen().to_owned(), |seen| seen.text)
        ))
    }
}

impl Inside {
    pub(crate) fn ended(mut self, more: impl FnOnce() -> Option<String>) {
        self.says(more);
    }

    fn says(&mut self, more: impl FnOnce() -> Option<String>) {
        let Some(line) = self.0.take().and_then(|open| open.over()) else { return };
        if SAID.fetch_add(1, Relaxed) < LINES {
            let name = crate::host::background_threads::this_thread_name();
            let more = more().map(|more| format!("; {more}")).unwrap_or_default();
            tracing::info!(target: "coroq_gpu::host", "{line}; on thread {} \"{name}\"{more}", this_thread());
        }
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        self.says(|| None);
    }
}

pub fn every_stack(why: &str) -> bool {
    seen::stood(why)
}

pub(crate) fn look() {
    let Some(longer_than) = longer_than() else { return };
    if SAID.load(Relaxed) < LINES {
        seen::look(&BOARD, longer_than, us_at(Instant::now()), &mut seen::Process);
    }
}

#[cfg(test)]
mod tests;
