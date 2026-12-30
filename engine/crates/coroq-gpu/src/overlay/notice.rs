// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::signs::ms;

const SHOWN_FOR: Duration = Duration::from_secs(8);
const AGAIN: Duration = Duration::from_secs(3);
const SETTLE: Duration = Duration::from_secs(6);
const AFTER_GAUGE: Duration = Duration::from_secs(2);
const ON_SCREEN: Duration = Duration::from_millis(250);
const LONGEST_STEP: Duration = Duration::from_millis(100);
const MOST_WAITING: usize = 4;
const WORLD_DRAWS: u64 = super::curtain::WORLD_DRAWS;
const BREAK_FRAMES: u32 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub id: String,
    pub version: String,
    pub texts: Vec<(String, String)>,
}

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("COROQ_NOTICES").is_ok_and(|v| v.trim() == "0"))
}

pub fn on_shown(f: fn(&str)) {
    let _ = ON_SHOWN.set(f);
}

static ON_SHOWN: OnceLock<fn(&str)> = OnceLock::new();

pub(crate) fn pick<'a>(texts: &'a [(String, String)], code: &str) -> Option<&'a str> {
    let primary = |c: &str| c.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    let usable = |t: &&(String, String)| !t.1.trim().is_empty();
    let exact = |c: &str| texts.iter().filter(usable).find(|(l, _)| l.eq_ignore_ascii_case(c));
    let near = |c: &str| texts.iter().filter(usable).find(|(l, _)| primary(l.as_str()) == primary(c));
    exact(code)
        .or_else(|| near(code))
        .or_else(|| exact("en"))
        .or_else(|| texts.iter().find(usable))
        .map(|(_, t)| t.trim())
}

static WORLD_SINCE: AtomicU64 = AtomicU64::new(0);
static UNDER: AtomicU32 = AtomicU32::new(0);

fn follow_world(draws: u64) {
    if draws >= WORLD_DRAWS {
        UNDER.store(0, Ordering::Relaxed);
        if WORLD_SINCE.load(Ordering::Relaxed) == 0 {
            WORLD_SINCE.store(ms(Instant::now()), Ordering::Relaxed);
        }
        return;
    }
    let under = UNDER.load(Ordering::Relaxed);
    if under < BREAK_FRAMES {
        UNDER.store(under + 1, Ordering::Relaxed);
        if under + 1 == BREAK_FRAMES {
            WORLD_SINCE.store(0, Ordering::Relaxed);
        }
    }
}

fn world_for(now: Instant) -> Option<Duration> {
    let since = WORLD_SINCE.load(Ordering::Relaxed);
    (since != 0).then(|| Duration::from_millis(ms(now).saturating_sub(since)))
}

pub(super) fn in_world() -> bool {
    WORLD_SINCE.load(Ordering::Relaxed) != 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hold {
    why: &'static str,
    rest: Duration,
}

fn hold() -> Option<Hold> {
    if super::signs::in_benchmark() {
        Some(Hold { why: "benchmark", rest: SETTLE })
    } else if super::curtain::holds() {
        Some(Hold { why: "curtain", rest: SETTLE })
    } else if super::menu_visible() {
        Some(Hold { why: "menu", rest: SETTLE })
    } else if super::gauge::level().is_some() {
        Some(Hold { why: "gauge", rest: AFTER_GAUGE })
    } else {
        None
    }
}

struct Entry {
    notice: Notice,
    text: String,
    shown_for: Duration,
    seen: bool,
    answer: bool,
}

struct Queue {
    entries: VecDeque<Entry>,
    showing: bool,
    rests_until: Option<Instant>,
    last: Option<Instant>,
    said: Option<&'static str>,
    done: Vec<String>,
}

impl Queue {
    const fn new() -> Queue {
        Queue { entries: VecDeque::new(), showing: false, rests_until: None, last: None, said: None, done: Vec::new() }
    }

    fn offer(&mut self, notice: Notice) {
        let known = self.done.contains(&notice.id) || self.entries.iter().any(|e| e.notice.id == notice.id);
        if !known && self.entries.len() < MOST_WAITING {
            self.entries.push_back(Entry { notice, text: String::new(), shown_for: Duration::ZERO, seen: false, answer: false });
        }
    }

    fn answer(&mut self, notice: Notice) {
        self.entries.retain(|e| !e.answer);
        if let Some(replaced) = self.entries.front_mut().filter(|_| self.showing) {
            replaced.shown_for = replaced.shown_for.min(SHOWN_FOR - AGAIN);
        }
        self.entries.push_front(Entry { notice, text: String::new(), shown_for: SHOWN_FOR - AGAIN, seen: true, answer: true });
        (self.showing, self.rests_until) = (false, None);
    }

    fn withdraw(&mut self, id: &str) {
        let shown = usize::from(self.showing);
        if let Some(at) = self.entries.iter().skip(shown).position(|e| e.notice.id == id) {
            self.entries.remove(at + shown);
        }
    }

    fn dismiss(&mut self, prefix: &str, now: Instant) -> Option<String> {
        let shown = self.entries.front().filter(|_| self.showing).map(|e| e.notice.id.clone());
        let ours = shown.filter(|id| id.starts_with(prefix))?;
        self.finish(now, "dismissed");
        Some(ours)
    }

    fn finish(&mut self, now: Instant, how: &str) {
        self.showing = false;
        self.rests_until = Some(now + SETTLE);
        if let Some(entry) = self.entries.pop_front() {
            tracing::info!("notice: {how} id={} after {:.1} s shown", entry.notice.id, entry.shown_for.as_secs_f32());
            if !entry.answer {
                self.done.push(entry.notice.id);
            }
        }
    }

    fn step(&mut self, now: Instant, world: Option<Duration>, hold: Option<Hold>, on_screen: bool) -> Option<String> {
        let passed = self.last.replace(now).map_or(Duration::ZERO, |last| now.saturating_duration_since(last)).min(LONGEST_STEP);
        if let Some(hold) = hold {
            self.rests_until = self.rests_until.max(Some(now + hold.rest));
        }
        let rests = self.rests_until.is_some_and(|until| now < until);
        let why = match hold {
            Some(hold) => Some(hold.why),
            None if world.is_none_or(|since| since < SETTLE) => Some("world"),
            None if rests && !self.showing => Some("rest"),
            None => None,
        };
        if why.is_some() && self.entries.pop_front_if(|e| e.answer).is_some() {
            self.showing = false;
        }
        let Some(entry) = self.entries.front_mut() else {
            self.showing = false;
            return None;
        };
        match (self.showing, why) {
            (false, Some(why)) => {
                if self.said.replace(why) != Some(why) {
                    tracing::info!("notice: waiting ({why}) id={}", entry.notice.id);
                }
                None
            }
            (false, None) => {
                let language = crate::presentation::window::language().unwrap_or_else(|| "en".to_owned());
                pick(&entry.notice.texts, &language).unwrap_or_default().clone_into(&mut entry.text);
                self.said = None;
                self.showing = true;
                None
            }
            (true, Some(why)) => {
                tracing::info!("notice: held back ({why}) id={} after {:.1} s shown", entry.notice.id, entry.shown_for.as_secs_f32());
                entry.shown_for = entry.shown_for.min(SHOWN_FOR - AGAIN);
                self.showing = false;
                None
            }
            (true, None) if on_screen => {
                entry.shown_for += passed;
                let first = !std::mem::replace(&mut entry.seen, true);
                let id = first.then(|| entry.notice.id.clone());
                if first {
                    tracing::info!("notice: shown id={} version={}", entry.notice.id, entry.notice.version);
                }
                if entry.shown_for >= SHOWN_FOR {
                    self.finish(now, "done");
                }
                id
            }
            (true, None) => None,
        }
    }
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
static PENDING: AtomicBool = AtomicBool::new(false);
static SHOWING: AtomicBool = AtomicBool::new(false);
static DRAWN_AT: AtomicU64 = AtomicU64::new(0);

fn with<T>(f: impl FnOnce(&mut Queue) -> T) -> T {
    let mut queue: MutexGuard<'_, Queue> = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let out = f(&mut queue);
    PENDING.store(!queue.entries.is_empty(), Ordering::Release);
    SHOWING.store(queue.showing, Ordering::Release);
    out
}

pub fn offer(notice: Notice) {
    if enabled() {
        with(|queue| queue.offer(notice));
    }
}

pub fn answer(notice: Notice) {
    if enabled() {
        with(|queue| queue.answer(notice));
    }
}

pub fn withdraw(id: &str) {
    with(|queue| queue.withdraw(id));
}

pub(crate) fn dismiss(prefix: &str) -> Option<String> {
    with(|queue| queue.dismiss(prefix, Instant::now()))
}

pub(crate) fn frame(draws: u64) {
    if !enabled() {
        return;
    }
    follow_world(draws);
    if !PENDING.load(Ordering::Acquire) {
        return;
    }
    let (now, hold) = (Instant::now(), hold());
    let drawn_at = DRAWN_AT.load(Ordering::Acquire);
    let on_screen = drawn_at != 0 && ms(now).saturating_sub(drawn_at) < ON_SCREEN.as_millis() as u64;
    let seen = with(|queue| queue.step(now, world_for(now), hold, on_screen));
    if let (Some(id), Some(f)) = (seen.filter(|id| !id.starts_with(super::advisor::PREFIX)), ON_SHOWN.get()) {
        f(&id);
    }
}

pub(super) fn current() -> Option<(String, String)> {
    if !SHOWING.load(Ordering::Acquire) {
        return None;
    }
    with(|queue| queue.entries.front().filter(|_| queue.showing).map(|e| (e.notice.id.clone(), e.text.clone())))
        .filter(|(_, text)| !text.is_empty())
}

pub(super) fn drawn() {
    DRAWN_AT.store(ms(Instant::now()), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(id: &str) -> Notice {
        Notice { id: id.to_owned(), version: String::new(), texts: vec![("en".to_owned(), "Text".to_owned())] }
    }

    struct Play {
        queue: Queue,
        now: Instant,
        hold: Option<Hold>,
        world: Option<Duration>,
    }

    impl Play {
        fn new(ids: &[&str]) -> Play {
            let mut queue = Queue::new();
            for id in ids {
                queue.offer(notice(id));
            }
            Play { queue, now: Instant::now(), hold: None, world: Some(SETTLE) }
        }

        fn run(&mut self, seconds: f32) -> Vec<Option<String>> {
            (0..(seconds * 20.0) as u32)
                .map(|_| {
                    self.now += Duration::from_millis(50);
                    self.queue.step(self.now, self.world, self.hold, self.queue.showing);
                    self.queue.entries.front().filter(|_| self.queue.showing).map(|e| e.notice.id.clone())
                })
                .collect()
        }
    }

    #[test]
    fn a_notice_stays_eight_seconds_and_does_not_come_back() {
        let mut play = Play::new(&["a"]);
        let shown = play.run(20.0).iter().filter(|s| s.is_some()).count();
        assert!((159..=161).contains(&shown), "{shown}");
        play.queue.offer(notice("a"));
        assert!(play.run(20.0).iter().all(Option::is_none));
    }

    #[test]
    fn the_newer_notice_waits_for_the_older_one() {
        let mut play = Play::new(&["a", "b", "a"]);
        let seen = play.run(40.0);
        let first_b = seen.iter().position(|s| s.as_deref() == Some("b")).unwrap();
        let last_a = seen.iter().rposition(|s| s.as_deref() == Some("a")).unwrap();
        assert!(first_b > last_a);
        let gap = first_b - last_a;
        assert!((119..=123).contains(&gap), "{gap}");
        assert_eq!(play.queue.done, ["a", "b"]);
    }

    #[test]
    fn a_notice_waits_under_the_menu_and_comes_back_for_three_seconds() {
        let mut play = Play::new(&["a"]);
        play.run(7.0);
        play.hold = Some(Hold { why: "menu", rest: SETTLE });
        assert!(play.run(2.0).iter().all(Option::is_none));
        play.hold = None;
        let after = play.run(20.0);
        let (first, shown) = (after.iter().position(Option::is_some).unwrap(), after.iter().filter(|s| s.is_some()).count());
        assert!((118..=122).contains(&first), "{first}");
        assert!((59..=62).contains(&shown), "{shown}");
    }

    #[test]
    fn an_answer_is_said_at_once_for_three_seconds_or_not_at_all() {
        let mut play = Play::new(&["a"]);
        assert!(play.run(1.0).iter().any(|s| s.as_deref() == Some("a")));
        for _ in 0..2 {
            play.queue.answer(notice("key"));
            assert_eq!(play.run(0.1)[1].as_deref(), Some("key"));
        }
        let seen = play.run(20.0);
        let said = seen.iter().filter(|s| s.as_deref() == Some("key")).count();
        assert!((56..=61).contains(&said), "{said}");
        assert!(seen.iter().any(|s| s.as_deref() == Some("a")), "the notice it stood before comes back");
        assert_eq!(play.queue.done, ["a"]);
        play.hold = Some(Hold { why: "menu", rest: SETTLE });
        play.queue.answer(notice("key"));
        play.run(0.5);
        play.hold = None;
        assert!(play.run(10.0).iter().all(Option::is_none));
    }

    #[test]
    fn a_notice_that_an_answer_replaced_near_its_end_comes_back_for_three_seconds() {
        let mut play = Play::new(&["a"]);
        assert_eq!(play.run(7.8).last().unwrap().as_deref(), Some("a"));
        play.queue.answer(notice("key"));
        let back = play.run(30.0).iter().filter(|s| s.as_deref() == Some("a")).count();
        assert!((59..=61).contains(&back), "{back}");
    }

    #[test]
    fn the_clock_runs_only_while_the_notice_is_drawn() {
        let mut play = Play::new(&["a"]);
        for _ in 0..400 {
            play.now += Duration::from_millis(50);
            play.queue.step(play.now, play.world, None, false);
        }
        assert!(play.queue.showing && play.queue.done.is_empty());
        assert!(!play.queue.entries[0].seen);
    }

    #[test]
    fn a_waiting_notice_can_be_taken_back_and_a_shown_one_dismissed() {
        let mut play = Play::new(&["a", "b"]);
        play.queue.withdraw("b");
        play.run(1.0);
        play.queue.withdraw("a");
        assert_eq!(play.queue.entries.len(), 1);
        assert_eq!(play.queue.dismiss("b", play.now), None);
        assert_eq!(play.queue.dismiss("a", play.now).as_deref(), Some("a"));
        assert!(play.run(10.0).iter().all(Option::is_none));
    }

    #[test]
    fn nothing_is_shown_before_the_world_is_there() {
        let mut play = Play::new(&["a"]);
        play.world = None;
        assert!(play.run(10.0).iter().all(Option::is_none));
        play.world = Some(Duration::from_secs(5));
        assert!(play.run(10.0).iter().all(Option::is_none));
        play.world = Some(SETTLE);
        assert!(play.run(1.0).iter().any(Option::is_some));
    }
}
