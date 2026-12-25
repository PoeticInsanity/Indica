// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use super::{LOCKS, Lock, NAMES};

const LONG: Duration = Duration::from_micros(500);
const SAMPLE_EVERY: Duration = Duration::from_micros(50);
const PLACES_MOST: usize = 48;
const PLACES_SAID: usize = 8;

pub(crate) type Site = &'static Location<'static>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Holder {
    site: Site,
    thread: &'static str,
}

#[derive(Clone, Debug)]
struct Long {
    lock: usize,
    by: Holder,
    times: u64,
    held: u64,
    ran: u64,
    longest: [u64; 2],
}

#[derive(Clone, Debug)]
struct Behind {
    lock: usize,
    by: Holder,
    ahead: Option<Holder>,
    times: u64,
    waited: u64,
    longest: u64,
}

pub(super) struct Book {
    holders: [Mutex<Option<Holder>>; LOCKS],
    totals: [[AtomicU64; 3]; LOCKS],
    long: Mutex<Vec<Long>>,
    behind: Mutex<Vec<Behind>>,
}

impl Book {
    const fn new() -> Book {
        Book {
            holders: [const { Mutex::new(None) }; LOCKS],
            totals: [const { [const { AtomicU64::new(0) }; 3] }; LOCKS],
            long: Mutex::new(Vec::new()),
            behind: Mutex::new(Vec::new()),
        }
    }

    fn holder(&self, lock: usize) -> MutexGuard<'_, Option<Holder>> {
        let mutex = if lock == Lock::StorageWorkers as usize { Lock::Storage as usize } else { lock };
        self.holders[mutex].lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn held(&self, lock: usize, by: Holder, held: u64, ran: impl FnOnce() -> u64) {
        let [times, total, longest] = &self.totals[lock];
        times.fetch_add(1, Relaxed);
        total.fetch_add(held, Relaxed);
        longest.fetch_max(held, Relaxed);
        if held < LONG.as_nanos() as u64 {
            return;
        }
        let ran = ran().min(held);
        let mut long = self.long.lock().unwrap_or_else(PoisonError::into_inner);
        let at = long.iter().position(|l| l.lock == lock && l.by == by).or_else(|| {
            (long.len() < PLACES_MOST).then(|| {
                long.push(Long { lock, by, times: 0, held: 0, ran: 0, longest: [0; 2] });
                long.len() - 1
            })
        });
        let Some(l) = at.map(|i| &mut long[i]) else { return };
        l.times += 1;
        l.held += held;
        l.ran += ran;
        if held > l.longest[0] {
            l.longest = [held, ran];
        }
    }

    fn waited(&self, lock: usize, by: Holder, ahead: Option<Holder>, waited: u64) {
        if waited < LONG.as_nanos() as u64 {
            return;
        }
        let mut behind = self.behind.lock().unwrap_or_else(PoisonError::into_inner);
        let at = behind.iter().position(|b| b.lock == lock && b.by == by && b.ahead == ahead).or_else(|| {
            (behind.len() < PLACES_MOST).then(|| {
                behind.push(Behind { lock, by, ahead, times: 0, waited: 0, longest: 0 });
                behind.len() - 1
            })
        });
        let Some(b) = at.map(|i| &mut behind[i]) else { return };
        b.times += 1;
        b.waited += waited;
        b.longest = b.longest.max(waited);
    }

    fn said(&self, frames: f64) -> [Option<String>; 3] {
        let all: Vec<String> = (0..LOCKS)
            .filter_map(|i| {
                let [times, held, longest] = self.totals[i].each_ref().map(|c| c.swap(0, Relaxed));
                (times != 0).then(|| {
                    format!(
                        "{} {:.1} ({:.3} ms, the longest {:.2} ms)",
                        NAMES[i],
                        times as f64 / frames,
                        ms(held) / frames,
                        ms(longest)
                    )
                })
            })
            .collect();
        let mut long = std::mem::take(&mut *self.long.lock().unwrap_or_else(PoisonError::into_inner));
        long.sort_by_key(|l| std::cmp::Reverse(l.held));
        let long: Vec<String> = long
            .iter()
            .take(PLACES_SAID)
            .map(|l| {
                format!(
                    "{} by {} {} times ({:.1} ms, {:.1} of them on a processor; the longest {:.2} ms, {:.2} on a \
                     processor)",
                    NAMES[l.lock],
                    place(l.by),
                    l.times,
                    ms(l.held),
                    ms(l.ran),
                    ms(l.longest[0]),
                    ms(l.longest[1])
                )
            })
            .collect();
        let mut behind = std::mem::take(&mut *self.behind.lock().unwrap_or_else(PoisonError::into_inner));
        behind.sort_by_key(|b| std::cmp::Reverse(b.waited));
        let behind: Vec<String> = behind
            .iter()
            .take(PLACES_SAID)
            .map(|b| {
                format!(
                    "{}, {} behind {} {} times ({:.1} ms, the longest {:.2} ms)",
                    NAMES[b.lock],
                    place(b.by),
                    b.ahead.map_or_else(|| "a thread not seen".to_owned(), place),
                    b.times,
                    ms(b.waited),
                    ms(b.longest)
                )
            })
            .collect();
        [all, long, behind].map(|parts| (!parts.is_empty()).then(|| parts.join("; ")))
    }
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

fn place(by: Holder) -> String {
    let file = by.site.file();
    let from = file.find("src").map_or(0, |at| at + 4);
    format!("{} at {}:{}", by.thread, file.get(from..).unwrap_or(file).replace('\\', "/"), by.site.line())
}

static BOOK: Book = Book::new();

fn role(name: &str) -> &str {
    let role = name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '-' | '_' | ' ' | '#'));
    if role.is_empty() { "a thread without a name" } else { role }
}

fn thread_here() -> &'static str {
    thread_local! {
        static NAME: Cell<Option<&'static str>> = const { Cell::new(None) };
    }
    if let Some(name) = NAME.get() {
        return name;
    }
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    let name: &'static str = Box::leak(role(&crate::diag::stall::query_thread_name(id)).to_owned().into_boxed_str());
    NAME.set(Some(name));
    name
}

#[derive(Clone, Copy)]
struct Sample {
    at: Instant,
    tsc: u64,
    ran: u64,
}

fn tsc() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

fn sample(now: Instant) -> Sample {
    thread_local! {
        static LAST: Cell<Option<Sample>> = const { Cell::new(None) };
    }
    if let Some(last) = LAST.get().filter(|l| now.saturating_duration_since(l.at) < SAMPLE_EVERY) {
        return last;
    }
    let new = Sample { at: now, tsc: tsc(), ran: crate::diag::frame_chain::cycles() };
    LAST.set(Some(new));
    new
}

fn ran_since(from: Sample, taken: u64, held: u64) -> u64 {
    let (now, ran) = (tsc(), crate::diag::frame_chain::cycles());
    let off = now.saturating_sub(from.tsc).saturating_sub(ran.saturating_sub(from.ran));
    let ticks = now.saturating_sub(taken).max(1);
    (held as f64 * ticks.saturating_sub(off) as f64 / ticks as f64) as u64
}

pub(crate) struct Since {
    book: &'static Book,
    lock: usize,
    by: Holder,
    alone: bool,
    at: Instant,
    taken: u64,
    sample: Sample,
}

impl Since {
    fn now(book: &'static Book, lock: usize, by: Holder, alone: bool) -> Since {
        if alone {
            *book.holder(lock) = Some(by);
        }
        let at = Instant::now();
        Since { book, lock, by, alone, at, sample: sample(at), taken: tsc() }
    }
}

impl Drop for Since {
    fn drop(&mut self) {
        let held = self.at.elapsed().as_nanos() as u64;
        self.book.held(self.lock, self.by, held, || ran_since(self.sample, self.taken, held));
        if self.alone {
            *self.book.holder(self.lock) = None;
        }
    }
}

#[inline]
pub(crate) fn since(lock: Lock, alone: bool, site: Site) -> Option<Since> {
    super::line_on().then(|| Since::now(&BOOK, lock as usize, Holder { site, thread: thread_here() }, alone))
}

pub(crate) struct Ahead(Option<Holder>);

pub(crate) fn ahead(lock: Lock) -> Ahead {
    Ahead(super::line_on().then(|| *BOOK.holder(lock as usize)).flatten())
}

pub(crate) fn waited_behind(lock: Lock, since: Instant, ahead: Ahead, site: Site) {
    super::waited(lock, since);
    if super::line_on() {
        let by = Holder { site, thread: thread_here() };
        BOOK.waited(lock as usize, by, ahead.0, since.elapsed().as_nanos() as u64);
    }
}

pub struct Held<'a, T> {
    _since: Option<Since>,
    guard: MutexGuard<'a, T>,
}

impl<'a, T> Held<'a, T> {
    pub fn wait(self, on: &Condvar) -> Held<'a, T> {
        self.asleep(|guard| on.wait(guard).unwrap_or_else(PoisonError::into_inner))
    }

    pub fn wait_at_most(self, on: &Condvar, at_most: Duration) -> Held<'a, T> {
        self.asleep(|guard| on.wait_timeout(guard, at_most).unwrap_or_else(PoisonError::into_inner).0)
    }

    fn asleep(self, sleep: impl FnOnce(MutexGuard<'a, T>) -> MutexGuard<'a, T>) -> Held<'a, T> {
        let Held { _since: since, guard } = self;
        let again = since.map(|s| (s.book, s.lock, s.by));
        let guard = sleep(guard);
        Held { _since: again.map(|(book, lock, by)| Since::now(book, lock, by, true)), guard }
    }
}

impl<T> Deref for Held<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for Held<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

#[inline]
#[track_caller]
pub fn hold<T>(lock: Lock, mutex: &Mutex<T>) -> Held<'_, T> {
    if super::line_on() {
        return hold_in(&BOOK, lock, mutex, Location::caller());
    }
    Held { _since: None, guard: super::lock(lock, mutex) }
}

fn hold_in<'a, T>(book: &'static Book, lock: Lock, mutex: &'a Mutex<T>, site: Site) -> Held<'a, T> {
    let by = Holder { site, thread: thread_here() };
    let guard = match mutex.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let ahead = *book.holder(lock as usize);
            let since = Instant::now();
            let guard = mutex.lock().unwrap_or_else(PoisonError::into_inner);
            super::waited(lock, since);
            book.waited(lock as usize, by, ahead, since.elapsed().as_nanos() as u64);
            guard
        }
    };
    Held { _since: Some(Since::now(book, lock as usize, by, true)), guard }
}

pub(super) fn line(frames: f64) {
    let [all, long, behind] = BOOK.said(frames);
    if let Some(all) = all {
        tracing::info!(target: "coroq_gpu::host", "lock holds per frame over {frames:.0} frames, takes (milliseconds held): {all}");
    }
    if let Some(long) = long {
        tracing::info!(target: "coroq_gpu::host", "locks held 0.5 ms or more over {frames:.0} frames: {long}");
    }
    if let Some(behind) = behind {
        tracing::info!(target: "coroq_gpu::host", "locks waited for 0.5 ms or more over {frames:.0} frames: {behind}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> &'static Book {
        Box::leak(Box::new(Book::new()))
    }

    #[test]
    fn a_long_hold_is_told_with_its_place_its_thread_and_what_it_ran() {
        let book = book();
        let mutex: &'static Mutex<u32> = Box::leak(Box::new(Mutex::new(7)));
        let site = Location::caller();
        std::thread::Builder::new()
            .name("coroq-holder-3".into())
            .spawn(move || {
                let mut held = hold_in(book, Lock::Structures, mutex, site);
                *held += 1;
                std::thread::sleep(Duration::from_millis(20));
            })
            .expect("a thread")
            .join()
            .expect("it ends");
        assert_eq!(*mutex.lock().expect("not poisoned"), 8);
        let long = book.long.lock().expect("not poisoned").clone();
        assert_eq!(long.len(), 1);
        assert_eq!(long[0].lock, Lock::Structures as usize);
        assert_eq!(long[0].by, Holder { site, thread: "coroq-holder" });
        assert_eq!(long[0].times, 1);
        assert!(long[0].held >= 19_000_000, "{long:?}");
        assert!(long[0].ran < long[0].held / 2, "a thread asleep does not run: {long:?}");
        assert_eq!(long[0].longest, [long[0].held, long[0].ran]);
        assert_eq!(*book.holder(Lock::Structures as usize), None);
        let [all, long, behind] = book.said(2.0);
        assert!(all.expect("one hold").starts_with("ray tracing structures 0.5 ("));
        let long = long.expect("one long hold");
        assert!(long.starts_with("ray tracing structures by coroq-holder at diag/lock_waits/holds.rs:"), "{long}");
        assert!(behind.is_none());
        assert!(book.said(2.0).iter().all(Option::is_none), "each line starts afresh");
    }

    #[test]
    fn a_wait_names_the_thread_that_held_the_lock() {
        let book = book();
        let mutex: &'static Mutex<()> = Box::leak(Box::new(Mutex::new(())));
        let (told, taken) = std::sync::mpsc::channel();
        let ahead = Location::caller();
        let holder = std::thread::Builder::new()
            .name("coroq-holder-1".into())
            .spawn(move || {
                let _held = hold_in(book, Lock::StructureSlabs, mutex, ahead);
                told.send(()).expect("somebody listens");
                std::thread::sleep(Duration::from_millis(30));
            })
            .expect("a thread");
        taken.recv().expect("taken");
        let site = Location::caller();
        drop(hold_in(book, Lock::StructureSlabs, mutex, site));
        holder.join().expect("it ends");
        let behind = book.behind.lock().expect("not poisoned").clone();
        assert_eq!(behind.len(), 1, "{behind:?}");
        assert_eq!(behind[0].lock, Lock::StructureSlabs as usize);
        assert_eq!(behind[0].by.site, site);
        assert_eq!(behind[0].ahead, Some(Holder { site: ahead, thread: "coroq-holder" }));
        assert!(behind[0].waited >= 10_000_000, "{behind:?}");
    }

    #[test]
    fn a_worker_asleep_on_the_queues_does_not_hold_them_and_the_title_sees_it_ahead_once_awake() {
        let book = book();
        let (mutex, woken) = (Mutex::new(()), Condvar::new());
        let site = Location::caller();
        let ahead = || book.holder(Lock::Storage as usize).map(|holder| holder.site);
        let held = hold_in(book, Lock::StorageWorkers, &mutex, site);
        assert_eq!(ahead(), Some(site));
        let held = held.wait_at_most(&woken, Duration::from_millis(400));
        assert_eq!(ahead(), Some(site));
        drop(held);
        assert_eq!(ahead(), None);
        let [times, total, _] = book.totals[Lock::StorageWorkers as usize].each_ref().map(|c| c.load(Relaxed));
        assert_eq!(times, 2);
        assert!(total < 300_000_000, "{total}");
    }

    #[test]
    fn a_reader_among_others_is_listed_without_standing_for_the_lock() {
        let book = book();
        let site = Location::caller();
        let by = |thread| Holder { site, thread };
        let writer = Since::now(book, Lock::Copies as usize, by("a writer"), true);
        assert_eq!(*book.holder(Lock::Copies as usize), Some(by("a writer")));
        drop(writer);
        let reader = Since::now(book, Lock::Copies as usize, by("a reader"), false);
        assert_eq!(*book.holder(Lock::Copies as usize), None);
        std::thread::sleep(Duration::from_millis(2));
        drop(reader);
        let long = book.long.lock().expect("not poisoned").clone();
        assert!(long.iter().any(|l| l.by == by("a reader") && l.held >= 1_500_000), "{long:?}");
    }

    #[test]
    fn short_holds_are_counted_and_not_listed() {
        let book = book();
        let mutex = Mutex::new(0u64);
        for _ in 0..100 {
            *hold_in(book, Lock::GeometryPieces, &mutex, Location::caller()) += 1;
        }
        assert_eq!(*mutex.lock().expect("not poisoned"), 100);
        assert_eq!(book.totals[Lock::GeometryPieces as usize][0].load(Relaxed), 100);
        assert!(book.behind.lock().expect("not poisoned").is_empty());
    }

    #[test]
    fn the_time_run_leaves_out_what_the_thread_did_not_run() {
        let from = sample(Instant::now());
        std::thread::sleep(Duration::from_millis(5));
        let ran = ran_since(from, from.tsc, 5_000_000);
        assert!(ran < 2_500_000, "{ran}");
        assert_eq!(role("coroq-lists-12"), "coroq-lists");
        assert_eq!(role("RenderThread"), "RenderThread");
        assert_eq!(role("42"), "a thread without a name");
    }
}
