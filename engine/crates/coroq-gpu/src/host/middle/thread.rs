// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Given, fail, lock};
use crate::diag::frame_chain;
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_THREAD";

static RELAY: Relay<Given> = Relay::new();
static GIVEN: AtomicU64 = AtomicU64::new(0);
static LISTS_STOOD: Stood = Stood::new();
static PRESENTS_STOOD: Stood = Stood::new();

thread_local! {
    static STOOD_HERE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Over,
    Sent,
    Unsent,
}

struct Handed<T> {
    work: Option<T>,
    stage: Stage,
}

pub(super) struct Relay<T> {
    handed: Mutex<Handed<T>>,
    moved: Condvar,
}

impl<T> Relay<T> {
    pub(super) const fn new() -> Relay<T> {
        Relay { handed: Mutex::new(Handed { work: None, stage: Stage::Over }), moved: Condvar::new() }
    }

    pub(super) fn gives(&self, work: T) {
        *lock(&self.handed) = Handed { work: Some(work), stage: Stage::Unsent };
        self.moved.notify_all();
    }

    pub(super) fn takes(&self) -> T {
        let mut handed = lock(&self.handed);
        loop {
            if let Some(work) = handed.work.take() {
                return work;
            }
            handed = self.moved.wait(handed).unwrap_or_else(|e| e.into_inner());
        }
    }

    #[cfg(test)]
    pub(super) fn holds_for_test(&self, what: impl Fn(&T) -> bool) {
        let handed = lock(&self.handed);
        drop(self.moved.wait_while(handed, |handed| !handed.work.as_ref().is_some_and(&what)));
    }

    fn reaches(&self, stage: Stage) {
        {
            let mut handed = lock(&self.handed);
            handed.stage = handed.stage.min(stage);
        }
        self.moved.notify_all();
    }

    fn stands_until(&self, stage: Stage) -> Option<Duration> {
        let mut handed = lock(&self.handed);
        if handed.stage <= stage {
            return None;
        }
        let since = Instant::now();
        while handed.stage > stage {
            handed = self.moved.wait(handed).unwrap_or_else(|e| e.into_inner());
        }
        Some(since.elapsed())
    }
}

struct Over<'a, T>(&'a Relay<T>);

impl<T> Drop for Over<'_, T> {
    fn drop(&mut self) {
        frame_chain::wakes(frame_chain::key::TURN);
        self.0.reaches(Stage::Over);
    }
}

struct Stood([AtomicU64; 2]);

impl Stood {
    const fn new() -> Stood {
        Stood([const { AtomicU64::new(0) }; 2])
    }

    fn add(&self, time: Duration) {
        let [times, us] = &self.0;
        times.fetch_add(1, Ordering::Relaxed);
        us.fetch_add(time.as_micros() as u64, Ordering::Relaxed);
    }

    fn taken(&self) -> (u64, f64) {
        let [times, us] = self.0.each_ref().map(|count| count.swap(0, Ordering::Relaxed));
        (times, us as f64 / 1e3)
    }
}

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    super::asked()
        && *ASKED.get_or_init(|| {
            let on = std::env::var(SWITCH).is_ok_and(|asked| matches!(asked.trim(), "1" | "on" | "true"));
            tracing::info!(
                target: "coroq_gpu::host",
                on,
                "the image in the middle: sent to the card and shown by a thread of its own, the title goes on at once and only \
                 its next lists stand behind it ({SWITCH}: off unless 1)"
            );
            on
        })
}

fn there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| {
        let works = || {
            crate::host::frame_thread();
            let _priority = crate::host::landing::priority::enter();
            loop {
                let given = RELAY.takes();
                let _over = Over(&RELAY);
                if catch_unwind(AssertUnwindSafe(|| given.goes())).is_err() {
                    fail(format_args!("the image in the middle could not be sent by its own thread ({SWITCH})"));
                }
            }
        };
        let started = std::thread::Builder::new().name("coroq-middle-image".into()).spawn(works);
        if let Err(e) = &started {
            tracing::warn!(target: "coroq_gpu::host", error = %e, "the image in the middle: no thread of its own ({SWITCH})");
        }
        started.is_ok()
    })
}

pub(super) fn takes(given: Given) -> Option<Given> {
    static TURNS: Turns = Turns::of(SWITCH);
    if !(asked() && TURNS.on() && there()) {
        return Some(given);
    }
    GIVEN.fetch_add(1, Ordering::Relaxed);
    RELAY.gives(given);
    None
}

pub(in crate::host) fn lists_are_sent() {
    frame_chain::wakes(frame_chain::key::TURN);
    RELAY.reaches(Stage::Sent);
}

fn stands<T>(relay: &Relay<T>, until: Stage, stood: &Stood) {
    let chained = frame_chain::mark();
    if let Some(time) = relay.stands_until(until) {
        frame_chain::waited_by(chained, frame_chain::key::TURN, frame_chain::Kind::Turn);
        STOOD_HERE.set(STOOD_HERE.get() + time);
        stood.add(time);
    }
}

pub(in crate::host) fn goes_first() {
    if asked() {
        stands(&RELAY, Stage::Sent, &LISTS_STOOD);
    }
}

pub(super) fn stood_for(time: Duration) {
    STOOD_HERE.set(STOOD_HERE.get() + time);
}

pub(in crate::host) fn stood_on_this_thread() -> Duration {
    STOOD_HERE.take()
}

pub(crate) fn is_over() {
    if asked() {
        stands(&RELAY, Stage::Over, &PRESENTS_STOOD);
    }
}

pub(super) fn taken() -> String {
    let given = GIVEN.swap(0, Ordering::Relaxed);
    let [(lists, lists_ms), (presents, presents_ms)] = [&LISTS_STOOD, &PRESENTS_STOOD].map(Stood::taken);
    if given == 0 {
        return String::new();
    }
    let each = |ms: f64| ms / given as f64;
    format!(
        "; {given} given to a thread of their own, the title's next lists stood behind {lists} of them ({:.2} ms an image) and \
         its next present behind {presents} ({:.2} ms) ({SWITCH})",
        each(lists_ms),
        each(presents_ms),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    const A_WHILE: Duration = Duration::from_millis(20);
    const TOO_LONG: Duration = Duration::from_secs(60);

    fn both(relay: &Relay<u32>) -> [bool; 2] {
        [Stage::Sent, Stage::Over].map(|stage| relay.stands_until(stage).is_some())
    }

    #[test]
    fn the_next_lists_stand_until_the_image_is_sent_and_the_next_present_until_it_is_shown() {
        let relay: Relay<u32> = Relay::new();
        assert_eq!(both(&relay), [false; 2], "nothing was given");
        relay.gives(7);
        let (went, order) = channel();
        let goes = || order.recv_timeout(TOO_LONG);
        std::thread::scope(|s| {
            let over = Over(&relay);
            for (stage, name) in [(Stage::Sent, "lists"), (Stage::Over, "present")] {
                let (went, relay) = (went.clone(), &relay);
                s.spawn(move || {
                    relay.stands_until(stage);
                    went.send(name).expect("the test still looks");
                });
            }
            assert_eq!(relay.takes(), 7);
            std::thread::sleep(A_WHILE);
            assert!(order.try_recv().is_err(), "both stand behind the image");
            relay.reaches(Stage::Sent);
            assert_eq!(goes(), Ok("lists"));
            std::thread::sleep(A_WHILE);
            assert!(order.try_recv().is_err(), "the present still stands");
            drop(over);
            assert_eq!(goes(), Ok("present"));
        });
    }

    #[test]
    fn an_image_that_is_not_drawn_lets_both_go() {
        let relay: Relay<u32> = Relay::new();
        relay.gives(1);
        assert_eq!(relay.takes(), 1);
        drop(Over(&relay));
        assert_eq!(both(&relay), [false; 2]);
        relay.reaches(Stage::Sent);
        assert_eq!(both(&relay), [false; 2], "it stays over");
    }

    #[test]
    fn what_a_thread_stood_is_its_own_and_told_once() {
        let (relay, stood): (Relay<u32>, _) = (Relay::new(), Stood::new());
        relay.gives(1);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(A_WHILE);
                relay.reaches(Stage::Over);
                assert_eq!(stood_on_this_thread(), Duration::ZERO);
            });
            stands(&relay, Stage::Sent, &stood);
            stands(&relay, Stage::Over, &stood);
        });
        let ([here, again], (times, ms)) = ([(); 2].map(|()| stood_on_this_thread()), stood.taken());
        assert_eq!((times, again), (u64::from(!here.is_zero()), Duration::ZERO));
        assert!((1e3 * here.as_secs_f64() - ms).abs() < 0.01, "{here:?} here, {ms} ms in all");
    }

    #[test]
    fn a_thread_that_dies_with_an_image_lets_the_title_go() {
        let relay: Relay<u32> = Relay::new();
        relay.gives(1);
        std::thread::scope(|s| {
            let died = s.spawn(|| {
                let _over = Over(&relay);
                relay.takes();
                std::panic::resume_unwind(Box::new(()));
            });
            assert!(died.join().is_err());
        });
        assert_eq!(both(&relay), [false; 2]);
    }
}
