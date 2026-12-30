// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod card;
mod context;
mod lease;
mod notes;
mod profile;
mod progress;
mod stand;

pub(crate) use context::{bench_phase, game_tick};
pub(crate) use lease::feeds_title_watchdog;

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use crate::host::batch_lifetime::{self, Event as BatchEvent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub(crate) enum Doing {
    Nothing = 0,
    Idle,
    GuardsLock,
    JournalLock,
    ReadingWait,
    ChangeWait,
    Handler,
    CardWait,
    LineWait,
    WideWait,
    PipelineWait,
    PipelineMake,
    CardSubmit,
}

impl Doing {
    fn from(n: u32) -> Doing {
        const ALL: [Doing; 13] = [
            Doing::Nothing,
            Doing::Idle,
            Doing::GuardsLock,
            Doing::JournalLock,
            Doing::ReadingWait,
            Doing::ChangeWait,
            Doing::Handler,
            Doing::CardWait,
            Doing::LineWait,
            Doing::WideWait,
            Doing::PipelineWait,
            Doing::PipelineMake,
            Doing::CardSubmit,
        ];
        ALL.get(n as usize).copied().unwrap_or(Doing::Nothing)
    }
}

const WAIT_SLOT_COUNT: usize = 256;

#[repr(align(64))]
struct WaitSlot {
    thread: AtomicU32,
    what: AtomicU32,
    arg: AtomicU64,
    since: AtomicU64,
    #[cfg(feature = "diagnostics")]
    counts: [AtomicU64; 2],
}

static WAIT_SLOTS: [WaitSlot; WAIT_SLOT_COUNT] = [const {
    WaitSlot {
        thread: AtomicU32::new(0),
        what: AtomicU32::new(0),
        arg: AtomicU64::new(0),
        since: AtomicU64::new(0),
        #[cfg(feature = "diagnostics")]
        counts: [const { AtomicU64::new(0) }; 2],
    }
}; WAIT_SLOT_COUNT];

static COARSE_CLOCK_MS: AtomicU64 = AtomicU64::new(0);

fn read_coarse_clock() -> u64 {
    match COARSE_CLOCK_MS.load(Relaxed) {
        0 => read_clock_ms(),
        at => at,
    }
}
static TAKEN: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static OWN_SLOT_INDEX: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) };
}

fn read_clock_ms() -> u64 {
    static CLOCK_ORIGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let ms = CLOCK_ORIGIN.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64;
    #[cfg(test)]
    let ms = ms + tests::LEAPT_MS.load(Relaxed);
    ms
}

fn query_thread_id() -> u32 {
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

fn slot() -> Option<&'static WaitSlot> {
    let i = OWN_SLOT_INDEX.try_with(|m| {
        if m.get() == u32::MAX {
            let i = TAKEN.fetch_add(1, Relaxed).min(WAIT_SLOT_COUNT as u32);
            if (i as usize) < WAIT_SLOT_COUNT {
                WAIT_SLOTS[i as usize].thread.store(query_thread_id(), Relaxed);
            }
            m.set(i);
        }
        m.get()
    });
    i.ok().and_then(|i| WAIT_SLOTS.get(i as usize))
}

pub(crate) struct Noted {
    before: Option<(u32, u64, u64)>,
    #[allow(dead_code)]
    zone: coroq_telemetry::Zone,
}

fn zone(what: Doing) -> coroq_telemetry::Zone {
    use coroq_telemetry::location as at;
    if !coroq_telemetry::connected() {
        return coroq_telemetry::Zone::off();
    }
    coroq_telemetry::Zone::at(match what {
        Doing::Nothing => return coroq_telemetry::Zone::off(),
        Doing::Idle => at!("idle"),
        Doing::GuardsLock => at!("wait: the guards' lock"),
        Doing::JournalLock => at!("wait: the write-watch journal's lock"),
        Doing::ReadingWait => at!("wait: reading in place while the mapping changes"),
        Doing::ChangeWait => at!("wait: a mapping change until reads in place end"),
        Doing::Handler => at!("guard fault: a write to a guarded block"),
        Doing::CardWait => at!("wait: the card (a fence)"),
        Doing::LineWait => at!("wait: the line of flights"),
        Doing::WideWait => at!("wait: the other threads' refresh jobs"),
        Doing::PipelineWait => at!("pipeline: wait for another thread's"),
        Doing::PipelineMake => at!("pipeline: make here"),
        Doing::CardSubmit => at!("submit: lists to the card's driver"),
    })
}

impl Drop for Noted {
    fn drop(&mut self) {
        if let (Some((what, arg, since)), Some(s)) = (self.before, slot()) {
            s.what.store(what, Relaxed);
            s.arg.store(arg, Relaxed);
            s.since.store(since, Relaxed);
        }
    }
}

pub(crate) fn doing(what: Doing, arg: u64) -> Noted {
    let zone = zone(what);
    let Some(s) = slot() else {
        return Noted { before: None, zone };
    };
    #[cfg(feature = "diagnostics")]
    s.counts[0].store(s.counts[0].load(Relaxed) + 1, Relaxed);
    let before = (s.what.load(Relaxed), s.arg.load(Relaxed), s.since.load(Relaxed));
    s.arg.store(arg, Relaxed);
    s.since.store(lease::noted_since(Doing::from(before.0), before.2, what, read_coarse_clock()), Relaxed);
    s.what.store(what as u32, Relaxed);
    Noted { before: Some(before), zone }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn notes() -> [u64; 2] {
    static NOTE_COUNTS_SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let taken = (TAKEN.load(Relaxed) as usize).min(WAIT_SLOT_COUNT);
    std::array::from_fn(|i| {
        let all: u64 = WAIT_SLOTS[..taken].iter().map(|s| s.counts[i].load(Relaxed)).sum();
        all.saturating_sub(NOTE_COUNTS_SEEN[i].swap(all, Relaxed))
    })
}

fn slot_notes() -> impl Iterator<Item = (Doing, u64)> {
    let taken = (TAKEN.load(Relaxed) as usize).min(WAIT_SLOT_COUNT);
    WAIT_SLOTS[..taken].iter().map(|s| (Doing::from(s.what.load(Relaxed)), s.since.load(Relaxed)))
}

pub(crate) static LOCK_LAST_TAKER: [[AtomicU64; 2]; 2] = [const { [const { AtomicU64::new(0) }; 2] }; 2];

pub(crate) fn took(which: usize) {
    #[cfg(feature = "diagnostics")]
    if let Some(s) = slot() {
        s.counts[1].store(s.counts[1].load(Relaxed) + 1, Relaxed);
    }
    let (thread, at) = (u64::from(query_thread_id()), read_coarse_clock());
    if LOCK_LAST_TAKER[which][0].load(Relaxed) != thread {
        LOCK_LAST_TAKER[which][0].store(thread, Relaxed);
    }
    if LOCK_LAST_TAKER[which][1].load(Relaxed) != at {
        LOCK_LAST_TAKER[which][1].store(at, Relaxed);
    }
}

fn read_stall_seconds() -> u64 {
    static S: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *S.get_or_init(|| std::env::var("COROQ_STALL_S").ok().and_then(|v| v.parse().ok()).unwrap_or(20))
}

fn hang_s() -> u64 {
    static S: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *S.get_or_init(|| std::env::var("COROQ_HANG_S").ok().and_then(|v| v.parse().ok()).unwrap_or(3 * read_stall_seconds()))
}

static ON_HANG: std::sync::OnceLock<fn(u64, &str) -> !> = std::sync::OnceLock::new();

pub fn on_hang(report: fn(u64, &str) -> !) {
    let _ = ON_HANG.set(report);
}

static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn last_report() -> String {
    match LAST.try_lock() {
        Ok(last) if !last.is_empty() => last.clone(),
        Ok(_) => "none".to_owned(),
        Err(_) => "being written when the run stopped".to_owned(),
    }
}

fn debugged() -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::CheckRemoteDebuggerPresent;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut there = 0;
    unsafe { CheckRemoteDebuggerPresent(GetCurrentProcess(), &mut there) != 0 && there != 0 }
}

pub(crate) fn start() {
    static WATCH_STARTED: std::sync::Once = std::sync::Once::new();
    if read_stall_seconds() == 0 {
        lease::start(false);
        return;
    }
    WATCH_STARTED.call_once(|| {
        COARSE_CLOCK_MS.store(read_clock_ms(), Relaxed);
        lease::start(true);
        let _ = stalls_log();
        notes::start();
        let mut progress = progress::Progress::from_env();
        let _ = std::thread::Builder::new().name("coroq-stall".into()).spawn(move || {
            let mut frame = crate::submission::frame::current();
            let mut stand = stand::Stand::new(frame, read_clock_ms());
            let mut made = crate::pipeline::splash_counts().0;
            let mut quiet = read_clock_ms();
            let mut looks = stand::Looks::new(quiet, stand::away_counts());
            let mut card = card::Card::from_env(quiet);
            let mut images = crate::host::stuck::Watch::new();
            let mut profile_progress = profile::start(made);
            let mut said = 0;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let clock = read_clock_ms();
                COARSE_CLOCK_MS.store(clock, Relaxed);
                #[cfg(test)]
                tests::LOOKS.fetch_add(1, Relaxed);
                crate::host::tick();
                lease::tell_pending();
                if let Some(ms) = looks.away(clock) {
                    stand.anew(clock);
                    card.awake(clock);
                    images.awake(clock);
                    (quiet, said) = (clock, 0);
                    tracing::warn!(
                        "stall watch: nothing of the game ran for {ms} ms, as on a PC that sleeps; that time does not count as a stall \
                         (COROQ_STALL_AWAY=0: it does)"
                    );
                }
                match card.look(clock, slot_notes()) {
                    Some(card::Turn::Stands(ms)) => {
                        if !crate::host::card_stands(ms) {
                            card.not_yet(clock);
                        }
                    }
                    Some(card::Turn::GoesOn(ms)) => crate::host::card_goes_on(ms),
                    None => {}
                }
                images.look(clock);
                super::long_send::look();
                let now = crate::submission::frame::current();
                let now_made = crate::pipeline::splash_counts().0;
                super::dark_entry::poll();
                if now != frame || now_made != made {
                    progress.observe(clock, made, now_made);
                    (made, quiet) = (now_made, clock);
                }
                let stood = stand.stood_ms(clock);
                let detail = profile::observe(profile_progress.as_mut(), stood, now_made, now != frame);
                let due = stand.tick(now, clock);
                if due.notes || (now != frame && stood >= stand::STEP_MS) {
                    detail.report();
                }
                let describe = |why| progress.describe(why, &stand, clock, made);
                if now != frame {
                    if stood >= stand::STEP_MS {
                        batch_lifetime::report(BatchEvent::Resume);
                    }
                    if stood >= stand::STEP_MS && context::on() {
                        context::resumed(clock, stood);
                        let back = describe(format!(
                            "stall watch: frames resumed (frame {now}) after {stood} ms{detail}"
                        ));
                        notes::later(move || {
                            tracing::warn!("{back}");
                            keep_in_stalls_log(&back, std::iter::empty());
                        });
                    }
                    (frame, said) = (now, 0);
                    continue;
                }
                if let Some(ms) = due.warn {
                    if due.notes {
                        batch_lifetime::report(BatchEvent::Stall);
                    }
                    harness_stand(frame, ms);
                }
                if due.notes || due.stacks {
                    let why = describe(format!("no frame begun for {stood} ms (frame {frame}){detail}"));
                    if due.notes {
                        say(&why);
                    }
                    if due.stacks {
                        print_all_stacks(&why);
                    }
                }
                let s = stand.stood_ms(clock) / 1000;
                if (said == 0 && s >= read_stall_seconds()) || (said == 1 && s >= 3 * read_stall_seconds()) {
                    said += 1;
                    say(&describe(format!("no frame begun for {s} s (frame {frame}){detail}")));
                }
                let still = clock.saturating_sub(quiet) / 1000;
                if hang_s() != 0 && still >= hang_s() && !debugged() && !lease::feeds_title_watchdog()
                    && let Some(report) = ON_HANG.get()
                {
                    let why = describe(format!(
                        "no frame begun and no pipeline made for {still} s (frame {frame}); the run is hung and ends{detail}"
                    ));
                    let text = say_now(&why);
                    report(still, &text);
                }
            }
        });
    });
}

fn harness_stand(frame: u64, ms: u64) {
    let removed = crate::host::host().and_then(|h| unsafe { h.device.GetDeviceRemovedReason() }.err());
    match &removed {
        Some(e) => tracing::warn!("stall watch: the submitting thread stands: no frame begun (frame {frame}) for {ms} ms; device removed: {e}"),
        None => tracing::warn!("stall watch: the submitting thread stands: no frame begun (frame {frame}) for {ms} ms"),
    }
    if removed.is_some() && ms >= 10_000 {
        crate::host::fail(format_args!("no frame begun for {ms} ms (frame {frame}) and the host device is removed"));
    }
}

static STACK_WALKER: std::sync::OnceLock<fn() -> String> = std::sync::OnceLock::new();

pub(crate) fn set_stack_walker(walk: fn() -> String) {
    let _ = STACK_WALKER.set(walk);
}

pub type StacksRead = Box<dyn FnOnce() -> Vec<(u32, String)> + Send>;

static STACK_OF_ONE: std::sync::OnceLock<(fn(u32) -> String, fn(&[u32]) -> StacksRead)> = std::sync::OnceLock::new();

pub fn stack_of_one(walk: fn(u32) -> String, together: fn(&[u32]) -> StacksRead) {
    let _ = STACK_OF_ONE.set((walk, together));
}

pub(crate) fn stack_of(thread: u32) -> String {
    STACK_OF_ONE.get().map_or_else(String::new, |(walk, _)| walk(thread))
}

pub(crate) fn stacks_of(threads: &[u32]) -> Option<StacksRead> {
    STACK_OF_ONE.get().map(|(_, together)| together(threads))
}

pub(crate) fn others_at(thread: u32) -> String {
    const SAID: usize = 6;
    let taken = (TAKEN.load(Relaxed) as usize).min(WAIT_SLOT_COUNT);
    let now = read_clock_ms();
    let at = |slot: &WaitSlot| {
        let (id, doing) = (slot.thread.load(Relaxed), Doing::from(slot.what.load(Relaxed)));
        let ms = now.saturating_sub(slot.since.load(Relaxed));
        (id != thread && !matches!(doing, Doing::Nothing | Doing::Idle)).then_some((ms, id, doing))
    };
    let mut all: Vec<_> = WAIT_SLOTS[..taken].iter().filter_map(at).collect();
    all.sort_by_key(|&(ms, ..)| std::cmp::Reverse(ms));
    let said = |&(ms, id, doing): &(u64, u32, Doing)| format!("{id} \"{}\" {doing:?} for {ms} ms", query_thread_name(id));
    all.iter().take(SAID).map(said).collect::<Vec<_>>().join(", ")
}

fn print_all_stacks(why: &str) {
    let Some(&walk) = STACK_WALKER.get() else {
        return;
    };
    let head = format!("stall: {why}; every thread's stack follows (once per run)");
    let _ = std::thread::Builder::new()
        .name("coroq-stall-stacks".into())
        .spawn(move || {
            let stacks = walk();
            tracing::warn!("{head}\n{}", stacks.trim_end());
            keep_in_stalls_log(&head, stacks.lines());
        });
}

fn stalls_log() -> Option<&'static std::path::Path> {
    static PATH: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let path = std::path::Path::new(&std::env::var_os("COROQ_DATA_DIR")?).join("stalls.log");
        started(&path, coroq_base::bounded::on());
        Some(path)
    })
    .as_deref()
}

fn started(path: &std::path::Path, on: bool) -> bool {
    let moved = coroq_base::bounded::start_log(path, on);
    if moved {
        tracing::info!("stall watch: stalls.log past 8 MiB moved to stalls.1.log (COROQ_STORE_CLEAN)");
    }
    moved
}

fn keep_in_stalls_log<'a>(head: &str, lines: impl Iterator<Item = &'a str>) {
    use std::io::Write;
    let Some(path) = stalls_log() else { return };
    let mut text = format!("{head}\n");
    for line in lines {
        text.push_str("  ");
        text.push_str(line);
        text.push('\n');
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(text.as_bytes());
    }
}

pub(crate) fn query_thread_name(thread: u32) -> String {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetThreadDescription, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
    unsafe {
        let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, thread);
        if handle.is_null() {
            return String::new();
        }
        let mut text: *mut u16 = std::ptr::null_mut();
        let ok = GetThreadDescription(handle, &mut text) >= 0 && !text.is_null();
        let mut name = String::new();
        if ok {
            let mut n = 0;
            while *text.add(n) != 0 && n < 256 {
                n += 1;
            }
            name = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
            windows_sys::Win32::Foundation::LocalFree(text.cast());
        }
        CloseHandle(handle);
        name
    }
}

struct Waits {
    thread: u32,
    what: Doing,
    arg: u64,
    ms: u64,
}

struct Seen {
    head: String,
    waits: Vec<Waits>,
    idle: usize,
    queues: Vec<String>,
    held: [bool; 2],
    takers: [(u32, u64); 2],
    spans: String,
    at_ms: u64,
}

impl Seen {
    fn now(why: &str) -> Seen {
        let now = read_clock_ms();
        let taken = (TAKEN.load(Relaxed) as usize).min(WAIT_SLOT_COUNT);
        let mut waits = Vec::new();
        let mut idle = 0;
        for s in &WAIT_SLOTS[..taken] {
            match Doing::from(s.what.load(Relaxed)) {
                Doing::Nothing => {}
                Doing::Idle => idle += 1,
                what => waits.push(Waits {
                    thread: s.thread.load(Relaxed),
                    what,
                    arg: s.arg.load(Relaxed),
                    ms: now.saturating_sub(s.since.load(Relaxed)),
                }),
            }
        }
        let mut queues = crate::submission::queue::held_report();
        queues.extend(crate::memory::pager::refusals_said());
        let (guards, journal, spans) = crate::memory::watch::locks_state();
        let setting = if context::on() { format!("{}; ", context::describe(now)) } else { String::new() };
        let head = format!(
            "stall: {why}; {setting}probing_driver_cache={}; {}",
            crate::pipeline::driver_cache::is_probing(),
            crate::host::submitting_now()
        );
        let taker = |of: &[AtomicU64; 2]| (of[0].load(Relaxed) as u32, now.saturating_sub(of[1].load(Relaxed)));
        let takers = LOCK_LAST_TAKER.each_ref().map(taker);
        Seen { head, waits, idle, queues, held: [guards, journal], takers, spans, at_ms: now }
    }

    fn text(&self, name: impl Fn(u32) -> String) -> (String, Vec<String>) {
        let lock = |which: usize| {
            let (state, (thread, ms)) = (if self.held[which] { "held" } else { "free" }, self.takers[which]);
            format!("{state} (last taken by thread {thread} \"{}\" {ms} ms ago)", name(thread))
        };
        let head = format!(
            "{}; {} threads of ours noted a wait ({} more idle); guards' lock {}, journal's {}; {}",
            self.head,
            self.waits.len(),
            self.idle,
            lock(0),
            lock(1),
            self.spans
        );
        let waits = self.waits.iter().map(|w| {
            format!("thread {} \"{}\": {:?} at {:#x} for {} ms", w.thread, name(w.thread), w.what, w.arg, w.ms)
        });
        let lines = waits.chain(self.queues.iter().cloned()).collect();
        (head, lines)
    }

    fn told(&self) -> String {
        let (head, lines) = self.text(query_thread_name);
        let named_ms = read_clock_ms();
        tracing::warn!("{head}");
        for line in &lines {
            tracing::warn!("  stall: {line}");
        }
        let text = whole(&head, &lines);
        keep_last(&text);
        keep_in_stalls_log(&head, lines.iter().map(String::as_str));
        let (named, kept) = (named_ms.saturating_sub(self.at_ms), read_clock_ms().saturating_sub(named_ms));
        if named + kept >= LATE_NOTES_MS {
            tracing::warn!(
                "stall watch: its own notes took long: {named} ms to name the threads, {kept} ms to write stalls.log, \
                 so the game may not be all that stood on this PC"
            );
        }
        text
    }
}

const LATE_NOTES_MS: u64 = 1000;

fn whole(head: &str, lines: &[String]) -> String {
    let mut text = head.to_owned();
    for line in lines {
        text.push_str("\n  ");
        text.push_str(line);
    }
    text
}

fn keep_last(text: &str) {
    if let Ok(mut last) = LAST.try_lock() {
        text.clone_into(&mut last);
    }
}

fn nameless(seen: &Seen) -> String {
    let (head, lines) = seen.text(|_| String::new());
    whole(&head, &lines)
}

fn say(why: &str) {
    let seen = Seen::now(why);
    keep_last(&nameless(&seen));
    notes::later(move || _ = seen.told());
}

fn say_now(why: &str) -> String {
    let seen = Seen::now(why);
    let plain = nameless(&seen);
    keep_last(&plain);
    notes::within(notes::HUNG_WAITS, move || seen.told()).unwrap_or(plain)
}

#[cfg(test)]
mod tests;
