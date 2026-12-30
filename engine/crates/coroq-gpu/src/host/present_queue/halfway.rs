// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::answer::Answer;
use super::gate::Gate;
use super::*;
use crate::diag::frame_file::ShownLater;
use crate::host::middle::{film, image_waits, middle_goes, middle_is_drawn, presenting, refreshes_are_foreseen, refreshes_are_wanted, title_image_is_drawn};

const HELD_AT_MOST: Duration = Duration::from_millis(12);
const LET_GO_AFTER: Duration = Duration::from_millis(16);
const LET_GO_FOR_A_REFRESH_AFTER: Duration = Duration::from_millis(24);
const KEPT: usize = 8;
const KNOWN_FROM: usize = 3;
const FORGOTTEN_AFTER: Duration = Duration::from_secs(1);

static PACE: Mutex<Pace> = Mutex::new(Pace::new());
static GATE: OnceLock<windows::core::Result<Arc<Gate>>> = OnceLock::new();
static FOLLOWED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct Told {
    whole: u32,
    middle: u32,
    refused: u32,
    steps: u32,
    step_s: f64,
    first_half_s: f64,
    held: u32,
    held_s: f64,
    longest_s: f64,
    late: u32,
}

impl Told {
    const NONE: Told =
        Told { whole: 0, middle: 0, refused: 0, steps: 0, step_s: 0.0, first_half_s: 0.0, held: 0, held_s: 0.0, longest_s: 0.0, late: 0 };
}

struct Pace {
    whole: Option<Instant>,
    whole_was_drawn: Option<Instant>,
    middle: Option<Instant>,
    took_s: [f64; KEPT],
    seen: usize,
    seen_at: Option<Instant>,
    drawn_s: [f64; KEPT],
    drawn: usize,
    one_is_on_its_way: bool,
    told: Told,
}

impl Pace {
    const fn new() -> Pace {
        Pace {
            whole: None,
            whole_was_drawn: None,
            middle: None,
            took_s: [0.0; KEPT],
            seen: 0,
            seen_at: None,
            drawn_s: [0.0; KEPT],
            drawn: 0,
            one_is_on_its_way: false,
            told: Told::NONE,
        }
    }

    fn whole(&mut self, drawn: Instant, at: Instant) {
        self.told.whole += 1;
        let before = self.whole.replace(at).zip(self.whole_was_drawn.replace(drawn));
        let Some(((before, was_drawn), middle)) = before.zip(self.middle.take()) else { return };
        let took = drawn.saturating_duration_since(was_drawn);
        if took >= FORGOTTEN_AFTER {
            return;
        }
        let took_s = took.as_secs_f64();
        self.took_s[self.seen % KEPT] = took_s;
        self.seen += 1;
        self.seen_at = Some(at);
        self.told.steps += 1;
        self.told.step_s += took_s;
        self.told.first_half_s += middle.saturating_duration_since(before).as_secs_f64();
    }

    fn expects(&mut self, step: Duration, now: Instant) {
        (self.took_s, self.seen, self.seen_at) = ([step.as_secs_f64(); KEPT], KNOWN_FROM, Some(now));
    }

    fn step(&self) -> Option<Duration> {
        median(self.took_s, self.seen)
    }

    fn card_has_room_at(&self) -> Option<Instant> {
        if !self.one_is_on_its_way {
            return None;
        }
        let whole_is_drawn = match self.middle {
            Some(_) => self.whole_was_drawn? + self.step()?,
            None => self.whole_was_drawn?,
        };
        Some(whole_is_drawn + median(self.drawn_s, self.drawn)?)
    }

    fn middle(&mut self, at: Instant, on_time: Option<Option<Instant>>) -> Option<Instant> {
        if self.seen_at.is_some_and(|seen_at| at.saturating_duration_since(seen_at) >= FORGOTTEN_AFTER) {
            (self.seen, self.drawn) = (0, 0);
        }
        self.one_is_on_its_way = false;
        if let Some(whole) = self.whole_was_drawn.filter(|_| self.middle.is_none()) {
            self.drawn_s[self.drawn % KEPT] = at.saturating_duration_since(whole).as_secs_f64();
            self.drawn += 1;
        }
        self.told.middle += 1;
        let halfway = self.whole.zip(self.step()).map(|(whole, step)| whole + step / 2);
        let until = halfway.filter(|&halfway| halfway > at).map(|halfway| halfway.min(at + HELD_AT_MOST));
        let until = on_time.unwrap_or(until);
        self.middle = Some(until.unwrap_or(at));
        match until {
            Some(until) => {
                let held_s = (until - at).as_secs_f64();
                self.told.held += 1;
                self.told.held_s += held_s;
                self.told.longest_s = self.told.longest_s.max(held_s);
            }
            None => self.told.late += u32::from(halfway.is_some()),
        }
        until
    }
}

fn median(mut known: [f64; KEPT], seen: usize) -> Option<Duration> {
    if seen < KNOWN_FROM {
        return None;
    }
    let known = &mut known[..seen.min(KEPT)];
    known.sort_unstable_by(f64::total_cmp);
    Some(Duration::from_secs_f64((known[(known.len() - 1) / 2] + known[known.len() / 2]) / 2.0))
}

fn pace() -> std::sync::MutexGuard<'static, Pace> {
    PACE.lock().unwrap_or_else(|e| e.into_inner())
}

type Timed = (ShownLater, Instant);
pub(in crate::host) type OfWindows = Answer<Timed>;

fn counts((row, at): Timed, middle: bool) {
    row.at(at);
    crate::overlay::perf::shown(at, middle);
}

struct Row {
    row: Option<ShownLater>,
    asks: Option<OfWindows>,
}

impl Row {
    fn shown(&mut self, at: Instant) {
        let Some(row) = self.row.take() else { return };
        match &self.asks {
            None => counts((row, at), false),
            Some(answer) => answer.timed((row, at)).into_iter().for_each(|timed| counts(timed, true)),
        }
    }
}

impl Drop for Row {
    fn drop(&mut self) {
        self.shown(Instant::now());
    }
}

fn gated(queue: &PresentQueue, tell: impl FnOnce(&Gate) -> windows::core::Result<()>) {
    let start = || match refreshes_are_wanted() {
        true => Gate::that_sees_each(queue, LET_GO_FOR_A_REFRESH_AFTER),
        false => Gate::start(queue, LET_GO_AFTER),
    };
    let told = match GATE.get_or_init(start) {
        Ok(gate) => tell(gate),
        Err(e) => Err(e.clone()),
    };
    if let Err(e) = told {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                target: "coroq_gpu::host",
                error = %e,
                "the image in the middle: shown as soon as it is drawn, nothing says when that is (said once)"
            );
        }
    }
}

fn goes_at(until: Option<Instant>, drawn: Instant) -> Instant {
    until.unwrap_or(drawn).max(Instant::now())
}

pub(crate) fn followed() -> bool {
    FOLLOWED.load(Ordering::Relaxed)
}

pub(in crate::host) fn not_followed() {
    FOLLOWED.store(false, Ordering::Relaxed);
}

pub(in crate::host) fn followed_by_the_generator() {
    FOLLOWED.store(true, Ordering::Relaxed);
}

pub(in crate::host) fn card_has_room_at() -> Option<Instant> {
    pace().card_has_room_at()
}

pub(in crate::host) fn step() -> Option<Duration> {
    pace().step()
}

pub(in crate::host) fn expects(step: Duration, now: Instant) {
    pace().expects(step, now);
}

pub(in crate::host) fn whole(queue: &PresentQueue, drawn: (&ID3D12Fence, u64), row: ShownLater) {
    FOLLOWED.store(true, Ordering::Relaxed);
    let mut row = Row { row: Some(row), asks: None };
    let (film, image) = (film::whole(), presenting());
    let mut when = move |drawn| {
        let until = title_image_is_drawn(image, drawn);
        let at = goes_at(until, drawn);
        pace().whole(drawn, at);
        row.shown(at);
        film.into_iter().for_each(|shot| shot.at(at));
        until
    };
    let waits = image_waits(image);
    gated(queue, |gate| if waits { gate.hold(queue, drawn, when) } else { gate.watch(drawn, move |at| _ = when(at)) });
}

pub(in crate::host) fn alone(queue: &PresentQueue, drawn: (&ID3D12Fence, u64)) {
    let (film, image) = (film::whole(), presenting());
    if refreshes_are_foreseen() {
        let when = move |drawn| {
            let until = title_image_is_drawn(image, drawn);
            film.into_iter().for_each(|shot| shot.at(goes_at(until, drawn)));
            until
        };
        let waits = image_waits(image);
        gated(queue, |gate| if waits { gate.hold(queue, drawn, when) } else { gate.watch(drawn, move |at| _ = when(at)) });
    } else if let Some(shot) = film {
        gated(queue, |gate| gate.watch(drawn, move |at| shot.at(at)));
    }
}

pub(in crate::host) fn middle(queue: &PresentQueue, drawn: (&ID3D12Fence, u64), row: ShownLater) -> OfWindows {
    let [answer, asks] = Answer::two_ends();
    let mut row = Row { row: Some(row), asks: Some(asks) };
    let film = film::middle();
    pace().one_is_on_its_way = true;
    let when = move |at| {
        let until = pace().middle(at, middle_is_drawn(at));
        let goes = goes_at(until, at);
        middle_goes(goes);
        row.shown(goes);
        film.into_iter().for_each(|shot| shot.at(goes));
        until
    };
    gated(queue, |gate| gate.hold(queue, drawn, when));
    answer
}

pub(in crate::host) fn middle_presented(answer: &OfWindows, taken: bool) {
    pace().told.refused += u32::from(!taken);
    answer.answered(taken).into_iter().for_each(|timed| counts(timed, true));
}

pub(in crate::host) fn holds_one() -> bool {
    super::even::holds_one() || matches!(GATE.get(), Some(Ok(gate)) if gate.holds_one())
}

pub(in crate::host) fn lets_all_go() -> u32 {
    let middle = GATE.get().and_then(|gate| gate.as_ref().ok()).map_or(0, |gate| gate.lets_all_go());
    middle + super::even::lets_all_go()
}

pub(in crate::host) fn holds_by(fence: &ID3D12Fence) -> bool {
    super::even::holds_by(fence) || matches!(GATE.get(), Some(Ok(gate)) if gate.is(fence))
}

#[cfg(test)]
pub(in crate::host) fn longest_call() -> Option<Duration> {
    GATE.get()?.as_ref().ok().map(|gate| gate.take_told().call)
}

#[cfg(test)]
pub(in crate::host) fn none_waits() -> bool {
    matches!(GATE.get(), Some(Ok(gate)) if gate.none_waits())
}

fn said(told: Told, over: Duration) -> String {
    let Told { whole, middle: held_back, refused, steps, step_s, first_half_s, held, held_s, longest_s, late } = told;
    let middle = held_back.saturating_sub(refused);
    let refused = if refused == 0 { String::new() } else { format!(", {refused} more were not taken by Windows and are not counted") };
    let a_second = |pictures: u32| f64::from(pictures) / over.as_secs_f64().max(f64::MIN_POSITIVE);
    let mean_ms = |sum_s: f64, of: u32| 1e3 * sum_s / f64::from(of.max(1));
    format!(
        "{:.1} images calculated and shown a second, {:.1} at the game's own steps and {:.1} between two of them; a step with \
         one lasts {:.2} ms and shows it after {:.2} ms, at {:.0} % of the step; {held} of {held_back} were held, {:.2} ms on \
         average and {:.2} ms at most, and {late} were drawn after the middle of their step{refused}",
        a_second(whole + middle),
        a_second(whole),
        a_second(middle),
        mean_ms(step_s, steps),
        mean_ms(first_half_s, steps),
        100.0 * first_half_s / step_s.max(f64::MIN_POSITIVE),
        mean_ms(held_s, held),
        1e3 * longest_s,
    )
}

pub(super) fn line() {
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    let Some(Ok(gate)) = GATE.get() else { return };
    let now = Instant::now();
    let since = SINCE.lock().unwrap_or_else(|e| e.into_inner()).replace(now);
    let told = std::mem::replace(&mut pace().told, Told::NONE);
    let gate = gate.take_told();
    if told.middle > 0
        && let Some(since) = since
    {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: {}; the queue that shows it went on {:.2} ms after it was told to, {:.2} ms at most, {} \
             times it had not gone on then, and {} were let go by a later one; a call to the card kept the thread that tells it \
             {:.2} ms at most, another thread {:.2} ms",
            said(told, now - since),
            1e3 * gate.went_on.as_secs_f64() / f64::from(gate.opened.max(1)),
            1e3 * gate.longest.as_secs_f64(),
            gate.stayed,
            gate.late,
            1e3 * gate.call.as_secs_f64(),
            1e3 * gate.kept.as_secs_f64(),
        );
    }
}

#[cfg(test)]
mod tests;
