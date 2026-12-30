// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::Acquire};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_hle::diag::turns::Turns;

use super::title_has;

mod rule;
mod title;

use rule::{Rule, Seen, Step, Why};
use title::{KNOWN, STAGE, STAGE_ENTRY, Title};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_STREAM_PACE";
const CONSOLE: u32 = 30;
const MOST: u32 = 240;
const TOLD_EVERY: Duration = Duration::from_secs(10);

static BODY: AtomicUsize = AtomicUsize::new(0);
static PLACED: OnceLock<(Title, f64)> = OnceLock::new();
static ON: Turns = Turns::of(SWITCH);
static STATE: Mutex<State> = Mutex::new(State::new());

struct State {
    rule: Rule,
    at: Option<[f32; 3]>,
    rested: u32,
    run: Option<Run>,
    told: Told,
}

#[derive(Clone, Copy)]
struct Run {
    done_before: u64,
    late: bool,
}

struct Told {
    since: Option<Instant>,
    pictures: u32,
    ran: [u32; 4],
    longest_rest: u32,
    done: u64,
    late: u64,
}

impl State {
    const fn new() -> State {
        State { rule: Rule::new(), at: None, rested: 0, run: None, told: Told::new() }
    }

    fn picture(&mut self, now: Instant, seen: Seen, done: u64, a_second: f64) -> (Step, Option<String>) {
        let step = self.rule.step(now, seen, a_second);
        if let Some(run) = self.run.take() {
            self.told.count(done.saturating_sub(run.done_before), run.late);
        }
        let line = self.told.picture(now, step);
        match step {
            Step::Rest => self.rested += 1,
            Step::Run(_) => {
                self.run = Some(Run { done_before: done, late: self.rested > 0 });
                self.rested = 0;
            }
        }
        self.told.longest_rest = self.told.longest_rest.max(self.rested);
        (step, line)
    }
}

impl Told {
    const fn new() -> Told {
        Told { since: None, pictures: 0, ran: [0; 4], longest_rest: 0, done: 0, late: 0 }
    }

    fn count(&mut self, done: u64, late: bool) {
        self.done += done;
        self.late += if late { done } else { 0 };
    }

    fn picture(&mut self, now: Instant, step: Step) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        let passed = now.saturating_duration_since(since);
        let line = (passed >= TOLD_EVERY).then(|| self.line(passed.as_secs_f64()));
        if line.is_some() {
            *self = Told { since: Some(now), ..Told::new() };
        }
        self.pictures += 1;
        if let Step::Run(why) = step {
            self.ran[why as usize] += 1;
        }
        line
    }

    fn line(&self, seconds: f64) -> String {
        let runs: u32 = self.ran.iter().sum();
        let of = |why: Why| self.ran[why as usize];
        format!(
            "stream pace: the title looked for what to bring in {:.1} times a second in {:.1} pictures a second, and rested in {} \
             of {} pictures, {} in a row at most (it ran at its turn {}, with the switch off {}, in the two seconds after a load, \
             a cut or a jump {}, because the title was in a hurry {}); of {} things it brought in or gave back, {} waited for the \
             end of a rest",
            f64::from(runs) / seconds,
            f64::from(self.pictures) / seconds,
            self.pictures - runs,
            self.pictures,
            self.longest_rest,
            of(Why::Due),
            of(Why::Off),
            of(Why::Calm),
            of(Why::Wanted),
            self.done,
            self.late,
        )
    }
}

extern "system" fn stage() {
    let original: extern "system" fn() = unsafe { std::mem::transmute(BODY.load(Acquire)) };
    let Some(&(title, a_second)) = PLACED.get() else { return original() };
    let step = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let at = unsafe { title.focus() };
        let jumped = state.at.replace(at).is_none_or(|before| title::jumped(before, at));
        let seen = unsafe { Seen { on: ON.on(), unsettled: jumped || title.cut(), wanted: title.in_a_hurry() } };
        let (step, line) = state.picture(Instant::now(), seen, unsafe { title.done() }, a_second);
        if let Some(line) = line {
            tracing::info!("{line}");
        }
        step
    };
    match step {
        Step::Rest => unsafe { title.say_done() },
        Step::Run(_) => original(),
    }
}

fn asked(value: Option<&str>) -> Option<u32> {
    value?.trim().parse().ok().filter(|a_second| (CONSOLE..=MOST).contains(a_second))
}

unsafe fn place(base: usize, a_second: u32) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    let _ = PLACED.set((Title { base }, f64::from(a_second)));
    unsafe { coroq_loader::detour(base + STAGE, &STAGE_ENTRY, &[], stage as *const () as usize, &BODY) }
        .map_err(|e| format!("title+{STAGE:#x}: {e}"))
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let value = std::env::var(SWITCH).ok();
    let Some(a_second) = asked(value.as_deref()) else {
        if let Some(value) = value.filter(|value| !matches!(value.trim(), "" | "0")) {
            tracing::warn!(
                "stream pace: {SWITCH}={value} is not a number from {CONSOLE} to {MOST}: every picture, as the title does"
            );
        }
        return;
    };
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!(
            "stream pace: no site for this build: the title looks for what to bring in at every picture ({SWITCH})"
        );
        return;
    }
    match unsafe { place(base, a_second) } {
        Ok(()) => tracing::info!(
            "stream pace: the title looks for what to bring in {a_second} times a second, and in every picture after a load, a \
             cut or a jump ({SWITCH}={a_second})"
        ),
        Err(why) => {
            tracing::warn!("stream pace: {why}: the title looks for what to bring in at every picture ({SWITCH})")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_off_unless_a_number_is_asked_and_never_under_the_consoles() {
        let values =
            [None, Some(""), Some("0"), Some("1"), Some("29"), Some("30"), Some(" 45 "), Some("240"), Some("241")];
        assert_eq!(values.map(asked), [None, None, None, None, None, Some(30), Some(45), Some(240), None]);
    }

    #[test]
    fn it_tells_every_ten_seconds_how_often_it_ran_and_what_waited() {
        let (mut state, start, mut done) = (State::new(), Instant::now(), 0);
        state.rule = rule::settled(start);
        let mut lines = Vec::new();
        for k in 1..=1001 {
            let (step, line) = state.picture(start + Duration::from_millis(10) * k, rule::ON, done, 30.0);
            done += if step == Step::Rest { 0 } else { 5 };
            lines.extend(line);
        }
        let [line] = &lines[..] else { panic!("{lines:?}") };
        assert!(
            line.contains("bring in 30.3 times a second in 100.0 pictures a second, and rested in 697 of 1000"),
            "{line}"
        );
        assert!(line.contains("3 in a row at most (it ran at its turn 303, with the switch off 0,"), "{line}");
        assert!(line.contains("of 1515 things it brought in or gave back, 1515 waited"), "{line}");
    }

    #[test]
    fn a_title_that_rests_does_not_begin_its_search_and_begins_it_at_its_turn() {
        let base = title::fake::a_title();
        unsafe { place(base, 30) }.expect("a title that is as it was read");
        let picture = || {
            let before = title::fake::begun(base);
            title::fake::the_next_awaits_two(base);
            let code: extern "system" fn() = unsafe { std::mem::transmute(base + STAGE) };
            code();
            assert_eq!(title::fake::still_awaited(base), 1, "the graph after it waits for the scripts only");
            title::fake::begun(base) - before
        };
        assert_eq!([picture(), picture()], [1, 1], "the start: two calm seconds");
        let settle = || STATE.lock().unwrap().rule = rule::settled(Instant::now());
        let begun = |pictures: usize| (0..pictures).map(|_| picture()).sum::<u32>();
        let begun_at_once = |pictures: usize| loop {
            settle();
            let from = Instant::now();
            let begun = begun(pictures);
            if from.elapsed() < Duration::from_millis(25) {
                return begun;
            }
        };
        assert_eq!(begun_at_once(50), 0, "pictures of no length owe nothing");
        for hurry in title::fake::HURRIES {
            title::fake::hurry(base, hurry, true);
            assert_eq!(begun(3), 3, "{hurry:?}");
            title::fake::hurry(base, hurry, false);
            assert_eq!(begun_at_once(3), 0, "{hurry:?} is over");
        }
        title::fake::walk(base, 1.5);
        assert_eq!(begun_at_once(3), 0, "a walk");
        title::fake::walk(base, 40.0);
        assert_eq!(begun(3), 3, "a jump");
        settle();
        std::thread::sleep(Duration::from_millis(35));
        assert_eq!(begun(1), 1, "a thirtieth of a second has passed");
    }
}
