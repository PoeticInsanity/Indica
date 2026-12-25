// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::time::{Duration, Instant};

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::fast;
use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, GetLastError, HANDLE, SetLastError};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, GetThreadPriority, SetThreadPriority};

use super::ROOM_FROM;
use super::seat::{self, FIRST, POOLS, Place, pool_of};
use crate::hooks::world_loader;

const SWITCH: &str = "COROQ_JOB_OPENING";
const FRONT_SWITCH: &str = "COROQ_JOB_FRONT";
const MOST_GATHERINGS: u32 = 8;
const USUAL: u32 = 2;
const USUAL_FROM: usize = 12;
const MOST_WORKERS: usize = 24;
const MOST_IN_FRONT: u32 = 8;
const LONG: Duration = Duration::from_micros(200);
const NOT_RAISED: i32 = i32::MIN;
const TOLD_AFTER: u32 = 1_024;

struct Worker {
    thread: AtomicUsize,
    left: AtomicI32,
    pool: AtomicU32,
    number: AtomicU32,
}

struct Workers {
    known: [Worker; MOST_WORKERS],
    places: AtomicUsize,
    to_gather: AtomicU32,
    front: [AtomicU32; POOLS as usize],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Front([u32; POOLS as usize]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Opening {
    until: u32,
    front: Front,
}

impl Front {
    fn of(asked: &str) -> Option<Front> {
        let many = |asked: &str| asked.trim().parse().ok().filter(|many| (0..=MOST_IN_FRONT).contains(many));
        let (first, second) = asked.split_once('+').unwrap_or((asked, "0"));
        Some(Front([many(first)?, many(second)?]))
    }

    fn all_of(asked: &str) -> Option<Vec<Front>> {
        let mut fronts = asked.split('/').map(Front::of).collect::<Option<Vec<_>>>()?;
        if fronts.iter().all(|front| *front == Front::default()) {
            return None;
        }
        if fronts.len() == 1 {
            fronts.push(Front::default());
        }
        Some(fronts)
    }

    fn in_turn(fronts: &[Front], turn: Option<u32>) -> Front {
        match fronts {
            [] => Front::default(),
            fronts => fronts[turn.unwrap_or(0) as usize % fronts.len()],
        }
    }

    fn has(self, Place { pool, number }: Place) -> bool {
        self.0.get(pool as usize).is_some_and(|&many| number < many)
    }
}

impl Worker {
    const fn new() -> Worker {
        Worker {
            thread: AtomicUsize::new(0),
            left: AtomicI32::new(NOT_RAISED),
            pool: AtomicU32::new(POOLS),
            number: AtomicU32::new(0),
        }
    }

    fn place(&self) -> Place {
        Place { pool: self.pool.load(Relaxed), number: self.number.load(Relaxed) }
    }
}

static WORKERS: Workers = Workers::new();

impl Workers {
    const fn new() -> Workers {
        Workers {
            known: [const { Worker::new() }; MOST_WORKERS],
            places: AtomicUsize::new(0),
            to_gather: AtomicU32::new(0),
            front: [const { AtomicU32::new(0) }; POOLS as usize],
        }
    }

    fn enlist(&self, Place { pool, number }: Place) {
        let Some(worker) = self.known.get(self.places.fetch_add(1, Relaxed)) else {
            return;
        };
        let mut thread = std::ptr::null_mut();
        let copied = unsafe {
            let process = GetCurrentProcess();
            DuplicateHandle(process, GetCurrentThread(), process, &mut thread, 0, 0, DUPLICATE_SAME_ACCESS)
        };
        if copied != 0 {
            worker.pool.store(pool, Relaxed);
            worker.number.store(number, Relaxed);
            worker.thread.store(thread as usize, Release);
        }
    }

    fn go_first(&self, first: impl Fn(Place) -> bool) -> u32 {
        let mut changed = 0;
        for worker in &self.known {
            let thread = worker.thread.load(Acquire) as HANDLE;
            let left = worker.left.load(Relaxed);
            let first = first(worker.place());
            if thread.is_null() || !first && left == NOT_RAISED {
                continue;
            }
            let now = unsafe { GetThreadPriority(thread) };
            if first && now < FIRST && unsafe { SetThreadPriority(thread, FIRST) } != 0 {
                worker.left.store(now, Relaxed);
                changed += 1;
            }
            if !first {
                worker.left.store(NOT_RAISED, Relaxed);
                changed += u32::from(now == FIRST && unsafe { SetThreadPriority(thread, left) } != 0);
            }
        }
        changed
    }

    fn begins(&self, opens: Option<Opening>, whole: bool) -> u32 {
        let Opening { until, front } = opens.unwrap_or(Opening { until: 0, front: Front::default() });
        self.to_gather.store(until, Relaxed);
        self.front.iter().zip(front.0).for_each(|(kept, many)| kept.store(many, Relaxed));
        self.go_first(|_| opens.is_some() || whole)
    }

    fn all_leave_but_the_front(&self) {
        let front = Front(self.front.each_ref().map(|many| many.load(Relaxed)));
        self.go_first(|place| front.has(place));
    }

    fn in_front(&self) -> u32 {
        self.known.iter().filter(|worker| worker.left.load(Relaxed) != NOT_RAISED).count() as u32
    }

    fn gathered(&self, took: Duration) -> bool {
        let to_gather = self.to_gather.load(Relaxed);
        if to_gather == 0 || took < LONG {
            return false;
        }
        self.to_gather.store(to_gather - 1, Relaxed);
        if to_gather == 1 {
            self.all_leave_but_the_front();
        }
        to_gather == 1
    }

    fn ends(&self) {
        if self.to_gather.swap(0, Relaxed) != 0 {
            self.all_leave_but_the_front();
        }
    }
}

fn until_of(asked: &str, priority_asked: bool, lists_noted: bool, world_on_time: bool, fast: usize) -> Option<u32> {
    match asked.trim() {
        "" => {
            let six_cores = (USUAL_FROM..ROOM_FROM).contains(&fast);
            (six_cores && lists_noted && world_on_time && !priority_asked).then_some(USUAL)
        }
        asked => asked.parse().ok().filter(|until| (1..=MOST_GATHERINGS).contains(until)),
    }
}

fn until() -> Option<u32> {
    static UNTIL: OnceLock<Option<u32>> = OnceLock::new();
    *UNTIL.get_or_init(|| {
        let asked = std::env::var(SWITCH).unwrap_or_default();
        let lists_noted = coroq_hle::lists_noted::by_phase();
        let world_on_time = world_loader::kept_on_time();
        let until = until_of(&asked, seat::asked(), lists_noted, world_on_time, fast());
        tracing::info!(
            %asked,
            lists_noted,
            world_on_time,
            gatherings = until.unwrap_or(0),
            "SysDependency workers: the threads of the game's update go first ({FIRST:+}) from the start of each update to \
             the end of so many of its gatherings, those of {LONG:?} or more, and then leave the place to the threads that \
             record the picture ({SWITCH}: 1 to {MOST_GATHERINGS}; unset, {USUAL} while other threads record the lighting, \
             COROQ_LISTS_NOTED, and the thread that brings the world in is kept on time, COROQ_WORLD_LOADER_PRIORITY, where \
             the fast cores have {USUAL_FROM} logical processors or more and fewer than {ROOM_FROM}, unless \
             COROQ_JOB_PRIORITY is set; 0: never)"
        );
        until
    })
}

fn fronts() -> &'static [Front] {
    static FRONTS: OnceLock<Vec<Front>> = OnceLock::new();
    FRONTS.get_or_init(|| {
        let asked = std::env::var(FRONT_SWITCH).unwrap_or_default();
        let fronts = Front::all_of(&asked).unwrap_or_default();
        if !asked.trim().is_empty() {
            tracing::info!(
                %asked,
                fronts = ?fronts.iter().map(|front| front.0).collect::<Vec<_>>(),
                "SysDependency workers: so many of the first pool and of the second, those that are asked first, stay in \
                 front until the next update when the others leave the place ({FRONT_SWITCH}: 2 or 2+1, 0 to \
                 {MOST_IN_FRONT} of each; several between slashes take turns; unset or 0: all leave; no effect without \
                 {SWITCH})"
            );
        }
        fronts
    })
}

fn front() -> Front {
    static TURNS: Turns = Turns::of(FRONT_SWITCH);
    match fronts() {
        [] => Front::default(),
        fronts => Front::in_turn(fronts, TURNS.turn()),
    }
}

fn error_kept<T>(does: impl FnOnce() -> T) -> T {
    let error = unsafe { GetLastError() };
    let done = does();
    unsafe { SetLastError(error) };
    done
}

pub(super) fn seats(slot: usize) -> bool {
    thread_local! {
        static KNOWN: Cell<bool> = const { Cell::new(false) };
    }
    if until().is_none() {
        return false;
    }
    if !KNOWN.get() {
        if pool_of(slot).is_some() {
            KNOWN.set(true);
            if let Some(place) = Place::of(slot) {
                error_kept(|| WORKERS.enlist(place));
            }
        }
    }
    true
}

#[derive(Clone, Copy)]
struct Seen {
    openings: u32,
    workers: u32,
    moving: Duration,
    open: Duration,
}

thread_local! {
    static BEGAN: Cell<Option<Instant>> = const { Cell::new(None) };
    static SEEN: Cell<Seen> =
        const { Cell::new(Seen { openings: 0, workers: 0, moving: Duration::ZERO, open: Duration::ZERO }) };
}

pub(in crate::hooks) fn begins() {
    static TURNS: Turns = Turns::of(SWITCH);
    let Some(until) = until() else {
        return;
    };
    let began = Instant::now();
    let opens = TURNS.on().then(|| Opening { until, front: front() });
    let workers = error_kept(|| WORKERS.begins(opens, opens.is_none() && seat::whole_update()));
    BEGAN.set(opens.map(|_| began));
    let seen = SEEN.get();
    if opens.is_some() && seen.openings < TOLD_AFTER {
        SEEN.set(Seen { workers: seen.workers.max(workers), moving: seen.moving + began.elapsed(), ..seen });
    }
}

pub(in crate::hooks) fn gathered(from: Instant) {
    if until().is_none() || !error_kept(|| WORKERS.gathered(from.elapsed())) {
        return;
    }
    let seen = SEEN.get();
    let Some(began) = BEGAN.take().filter(|_| seen.openings < TOLD_AFTER) else {
        return;
    };
    let seen = Seen { openings: seen.openings + 1, open: seen.open + began.elapsed(), ..seen };
    SEEN.set(seen);
    if seen.openings == TOLD_AFTER {
        let each_ms = |all: Duration| all.as_secs_f32() * 1e3 / TOLD_AFTER as f32;
        tracing::info!(
            workers = seen.workers,
            opening_ms = each_ms(seen.open),
            moving_ms = each_ms(seen.moving),
            "SysDependency workers: {TOLD_AFTER} updates have begun with their threads first ({SWITCH})"
        );
    }
}

pub(in crate::hooks) fn ends() {
    thread_local! {
        static TOLD: Cell<u32> = const { Cell::new(0) };
    }
    if until().is_none() {
        return;
    }
    error_kept(|| WORKERS.ends());
    if fronts().is_empty() {
        return;
    }
    let in_front = WORKERS.in_front();
    if TOLD.get() & (1 << in_front) == 0 {
        TOLD.set(TOLD.get() | 1 << in_front);
        tracing::info!(in_front, "SysDependency workers: so many were in front as an update ended ({FRONT_SWITCH})");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    const SHORT: Duration = Duration::from_micros(199);

    const PLACES: [Place; 3] =
        [Place { pool: 1, number: 0 }, Place { pool: 0, number: 1 }, Place { pool: 0, number: 0 }];

    fn front(asked: &str) -> Front {
        Front::of(asked).unwrap()
    }

    fn with_front(asked: &str, until: u32) -> Option<Opening> {
        Some(Opening { until, front: front(asked) })
    }

    fn with_workers(own: [i32; 3], does: impl FnOnce(&Workers, &dyn Fn() -> Vec<i32>, &dyn Fn(usize, i32))) {
        let workers = Workers::new();
        std::thread::scope(|threads| {
            let (enlisted, all_enlisted) = mpsc::channel();
            let mut places = PLACES.into_iter();
            let stops = own.map(|priority| {
                let (stop, stopped) = mpsc::channel::<()>();
                let place = places.next().unwrap();
                let (workers, enlisted) = (&workers, enlisted.clone());
                threads.spawn(move || {
                    assert_ne!(unsafe { SetThreadPriority(GetCurrentThread(), priority) }, 0);
                    workers.enlist(place);
                    enlisted.send(()).unwrap();
                    let _ = stopped.recv();
                });
                all_enlisted.recv().unwrap();
                stop
            });
            let thread = |n: usize| workers.known[n].thread.load(Acquire) as HANDLE;
            let now = || (0..own.len()).map(|n| unsafe { GetThreadPriority(thread(n)) }).collect::<Vec<_>>();
            let title_sets = |n: usize, priority: i32| {
                assert_ne!(unsafe { SetThreadPriority(thread(n), priority) }, 0);
            };
            does(&workers, &now, &title_sets);
            drop(stops);
        });
    }

    #[test]
    fn the_switch_says_how_many_gatherings() {
        for (lists_noted, fast) in [(false, 8), (true, 32)] {
            let until = |asked| until_of(asked, false, lists_noted, lists_noted, fast);
            assert_eq!(["0", "off", "9", "-1", "2.0"].map(until), [None; 5]);
            assert_eq!([" 1 ", "2", "8"].map(until), [1, 2, 8].map(Some));
        }
    }

    #[test]
    fn by_itself_the_update_opens_first_on_six_cores_alone_while_other_threads_record_the_lighting() {
        for asked in ["", " "] {
            let until = |priority_asked, lists_noted, world_on_time| {
                [4, 8, 11, 12, 15, 16, 24, 32]
                    .map(|fast| until_of(asked, priority_asked, lists_noted, world_on_time, fast))
            };
            let six_cores = [None, None, None, Some(2), Some(2), None, None, None];
            assert_eq!(until(false, true, true), six_cores);
            assert_eq!(until(false, false, true), [None; 8]);
            assert_eq!(until(false, true, false), [None; 8], "the world would come in later still");
            assert_eq!(until(true, true, true), [None; 8], "its priority was set by hand");
        }
    }

    #[test]
    fn the_workers_own_seat_decides_unless_this_is_asked() {
        let slot = [0u64; 4];
        assert_eq!(seats(slot.as_ptr() as usize), until().is_some());
    }

    #[test]
    fn the_workers_go_first_until_the_last_long_gathering_asked_and_then_as_before() {
        let own = [0, -1, 1];
        with_workers(own, |workers, now, _| {
            for _ in 0..3 {
                assert_eq!(workers.begins(with_front("0", 2), false), 3);
                assert_eq!(now(), [2; 3]);
                for took in [SHORT, LONG, SHORT] {
                    workers.gathered(took);
                    assert_eq!(now(), [2; 3], "one that lasts and two that do not");
                }
                workers.gathered(LONG);
                assert_eq!(now(), own);
                workers.gathered(LONG);
                workers.ends();
                assert_eq!(now(), own);
            }
        });
    }

    #[test]
    fn those_that_are_asked_first_stay_in_front_until_the_next_update() {
        let own = [0, -1, 1];
        with_workers(own, |workers, now, _| {
            let first = ("1", [0, -1, 2]);
            for (asked, after) in
                [first, ("2", [0, 2, 2]), ("0+1", [2, -1, 1]), ("1+1", [2, -1, 2]), ("0", own), ("2+1", [2; 3]), first]
            {
                for _ in 0..2 {
                    workers.begins(with_front(asked, 1), false);
                    assert_eq!(now(), [2; 3]);
                    for took in [LONG, SHORT, LONG] {
                        workers.gathered(took);
                        assert_eq!(now(), after, "{asked}");
                    }
                    workers.ends();
                    assert_eq!(now(), after, "{asked}, and the next update begins at once");
                    assert_eq!(workers.in_front(), front(asked).0.iter().sum::<u32>());
                }
            }
        });
    }

    #[test]
    fn nobody_stays_in_front_of_an_update_that_does_not_open() {
        let own = [0, 1, -1];
        with_workers(own, |workers, now, _| {
            for (whole, meanwhile) in [(false, own), (true, [2; 3]), (false, own)] {
                workers.begins(with_front("2+1", 1), false);
                workers.gathered(LONG);
                workers.ends();
                assert_eq!(now(), [2; 3]);
                workers.begins(None, whole);
                assert_eq!(now(), meanwhile);
                workers.gathered(LONG);
                workers.ends();
                assert_eq!(now(), meanwhile);
            }
        });
    }

    #[test]
    fn one_in_front_goes_back_to_what_the_title_asked_of_it_meanwhile() {
        with_workers([0, 0, 1], |workers, now, title_sets| {
            workers.begins(with_front("1", 1), false);
            workers.gathered(LONG);
            title_sets(2, -1);
            workers.ends();
            workers.begins(with_front("1", 1), false);
            workers.gathered(LONG);
            assert_eq!(now(), [0, 0, 2]);
            workers.begins(None, false);
            assert_eq!(now(), [0, 0, -1]);
        });
    }

    #[test]
    fn how_many_stay_in_front_is_read_from_the_switch_and_several_take_turns() {
        let none = ["", "0", " 0+0 ", "0/0+0", "9", "-1", "two", "2/", "1/9", "2+", "+1", "1+1+1"];
        assert_eq!(none.map(Front::all_of), [const { None }; 12]);
        let all = |asked: &str| Front::all_of(asked).unwrap().iter().map(|front| front.0).collect::<Vec<_>>();
        assert_eq!(all(" 2 "), [[2, 0], [0, 0]]);
        assert_eq!(all("0/2 + 1/8+8"), [[0, 0], [2, 1], [8, 8]]);
        let fronts = Front::all_of("0/2+1/3").unwrap();
        let met = [None, Some(0), Some(1), Some(2), Some(3), Some(8)].map(|turn| Front::in_turn(&fronts, turn).0);
        assert_eq!(met, [[0, 0], [0, 0], [2, 1], [3, 0], [0, 0], [3, 0]]);
        assert_eq!(Front::in_turn(&[], Some(1)), Front::default());
    }

    #[test]
    fn an_update_with_fewer_gatherings_leaves_the_front_as_it_ends() {
        let own = [0, 0, -2];
        with_workers(own, |workers, now, _| {
            for (asked, after) in [("0", own), ("1", [0, 0, 2])] {
                workers.begins(with_front(asked, 3), false);
                workers.gathered(LONG);
                assert_eq!(now(), [2; 3]);
                workers.ends();
                assert_eq!(now(), after);
            }
        });
    }

    #[test]
    fn the_other_turn_keeps_the_front_for_the_whole_update_where_that_is_the_rule_and_only_there() {
        let own = [0, -1, 1];
        with_workers(own, |workers, now, _| {
            for whole in [false, true, true, false, true] {
                workers.begins(None, whole);
                workers.gathered(LONG);
                workers.ends();
                assert_eq!(now(), if whole { [2; 3] } else { own });
                workers.begins(with_front("0", 1), whole);
                assert_eq!(now(), [2; 3]);
                workers.gathered(LONG);
                assert_eq!(now(), own);
            }
        });
    }

    #[test]
    fn what_the_title_asks_meanwhile_is_kept() {
        with_workers([0, 0, 2], |workers, now, title_sets| {
            assert_eq!(workers.begins(with_front("0", 1), false), 2, "one was there already");
            title_sets(1, -1);
            workers.gathered(LONG);
            assert_eq!(now(), [0, -1, 2]);
            workers.begins(None, true);
            title_sets(0, 1);
            assert_eq!(workers.begins(None, true), 1);
            workers.begins(None, false);
            assert_eq!(now(), [1, -1, 2]);
        });
    }

    #[test]
    fn more_threads_than_there_are_places_keep_their_priority() {
        let workers = Workers::new();
        std::thread::scope(|threads| {
            for _ in 0..MOST_WORKERS + 2 {
                threads.spawn(|| workers.enlist(PLACES[0])).join().unwrap();
            }
        });
        assert!(workers.known.iter().all(|worker| worker.thread.load(Relaxed) != 0));
        workers.begins(with_front("0", 1), false);
        workers.ends();
        assert!(workers.known.iter().all(|worker| worker.left.load(Relaxed) == NOT_RAISED));
    }
}
