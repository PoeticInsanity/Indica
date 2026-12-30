// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::gate::Gate;
use super::*;
use crate::diag::rested_frames::{self, Turn};
use crate::diag::turns::Turns;
use crate::host::frame_time::recent;

const SWITCH: &str = "COROQ_EVEN_PICTURES";
const MOST: Duration = Duration::from_millis(1);
const LEAST: Duration = Duration::from_micros(100);
const PLACES: usize = Turn::MOST as usize;
const KEPT: usize = 32;
const KNOWN_FROM: usize = 8;
const ANOTHER_CAUSE: f64 = 0.2;
const CARD_IS_THE_LIMIT: f64 = 0.85;

static ON: Turns = Turns::of(SWITCH);
static STATE: Mutex<State> = Mutex::new(State::new());
static GATE: OnceLock<windows::core::Result<Arc<Gate>>> = OnceLock::new();

pub(super) fn holds_one() -> bool {
    matches!(GATE.get(), Some(Ok(gate)) if gate.holds_one())
}

pub(super) fn lets_all_go() -> u32 {
    GATE.get().and_then(|gate| gate.as_ref().ok()).map_or(0, |gate| gate.lets_all_go())
}

pub(super) fn holds_by(fence: &ID3D12Fence) -> bool {
    matches!(GATE.get(), Some(Ok(gate)) if gate.is(fence))
}

fn asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(SWITCH).ok().as_deref());
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "even pictures: while some of the card's work rests in turn (COROQ_CONSOLE_PACE), the pictures it finishes \
                 early are shown up to {} ms later, so that they follow each other at one pace; the card does not wait \
                 ({SWITCH}=1)",
                MOST.as_millis()
            );
        }
        asked
    })
}

struct Place {
    took_s: [f64; KEPT],
    seen: usize,
    usual_s: f64,
}

impl Place {
    const NEW: Place = Place { took_s: [0.0; KEPT], seen: 0, usual_s: 0.0 };

    fn note(&mut self, took_s: f64) {
        self.took_s[self.seen % KEPT] = took_s;
        self.seen += 1;
        let mut known = self.took_s;
        let known = &mut known[..self.seen.min(KEPT)];
        known.sort_unstable_by(f64::total_cmp);
        self.usual_s = (known[(known.len() - 1) / 2] + known[known.len() / 2]) / 2.0;
    }

    fn known(&self) -> bool {
        self.seen >= KNOWN_FROM
    }
}

struct Cycle {
    of: u8,
    places: [Place; PLACES],
    before: Option<(Instant, Turn)>,
    followed: u32,
}

impl Cycle {
    const fn new(of: u8) -> Cycle {
        Cycle { of, places: [Place::NEW; PLACES], before: None, followed: 0 }
    }

    fn places(&self) -> &[Place] {
        &self.places[..usize::from(self.of)]
    }

    fn picture_s(&self) -> f64 {
        self.places().iter().map(|place| place.usual_s).sum::<f64>() / f64::from(self.of.max(1))
    }

    fn drawn(&mut self, at: Instant, turn: Option<Turn>) -> Option<f64> {
        let before = std::mem::replace(&mut self.before, turn.map(|turn| (at, turn)));
        let Some(turn) = turn else {
            self.followed = 0;
            return None;
        };
        if turn.of != self.of {
            *self = Cycle { before: self.before, ..Cycle::new(turn.of) };
            return None;
        }
        let follows = |then: Turn| then.of == turn.of && (then.place + 1) % turn.of == turn.place;
        let Some((then, _)) = before.filter(|&(_, then)| follows(then)) else {
            self.followed = 0;
            return None;
        };
        let took_s = at.saturating_duration_since(then).as_secs_f64();
        let place = &mut self.places[usize::from(turn.place)];
        let as_usual = !place.known() || (took_s - place.usual_s).abs() <= ANOTHER_CAUSE * place.usual_s;
        place.note(took_s);
        self.followed = if as_usual { self.followed + 1 } else { 0 };
        Some(took_s)
    }

    fn follows_its_turns(&self) -> bool {
        self.of > 1 && self.followed >= u32::from(self.of) && self.places().iter().all(Place::known)
    }

    fn hold(&self, turn: Turn) -> Duration {
        if turn.of != self.of || !self.follows_its_turns() {
            return Duration::ZERO;
        }
        let picture_s = self.picture_s();
        let mut behind_s = 0.0;
        let (mut least_s, mut its_own_s) = (0.0f64, 0.0);
        for (place, known) in self.places().iter().enumerate().skip(1) {
            behind_s += picture_s - known.usual_s;
            least_s = least_s.min(behind_s);
            if place == usize::from(turn.place) {
                its_own_s = behind_s;
            }
        }
        let hold = Duration::from_secs_f64((its_own_s - least_s).max(0.0)).min(MOST);
        if hold < LEAST { Duration::ZERO } else { hold }
    }
}

#[derive(Clone, Copy)]
struct Apart {
    s: [f64; PLACES],
    pictures: [u32; PLACES],
}

impl Apart {
    const NONE: Apart = Apart { s: [0.0; PLACES], pictures: [0; PLACES] };

    fn add(&mut self, turn: Turn, s: f64) {
        self.s[usize::from(turn.place)] += s;
        self.pictures[usize::from(turn.place)] += 1;
    }

    fn told(&self) -> String {
        let means = self.s.iter().zip(self.pictures).filter(|(_, pictures)| *pictures > 0);
        let means: Vec<String> = means.map(|(s, pictures)| format!("{:.2}", 1e3 * s / f64::from(pictures))).collect();
        means.join(" / ")
    }
}

#[derive(Clone, Copy)]
struct Side {
    of: u8,
    pictures: u32,
    in_turn: u32,
    held: u32,
    held_s: f64,
    longest_s: f64,
    waited_for: u32,
    apart: [Apart; 2],
}

impl Side {
    const NONE: Side = Side {
        of: 0,
        pictures: 0,
        in_turn: 0,
        held: 0,
        held_s: 0.0,
        longest_s: 0.0,
        waited_for: 0,
        apart: [Apart::NONE; 2],
    };
}

struct State {
    cycle: Cycle,
    shown: Option<Instant>,
    sides: [Side; 2],
}

struct Seen {
    turn: Option<Turn>,
    on: bool,
    gated: bool,
}

impl State {
    const fn new() -> State {
        State { cycle: Cycle::new(0), shown: None, sides: [Side::NONE; 2] }
    }

    fn drawn(&mut self, at: Instant, Seen { turn, on, gated }: Seen, card_busy_s: Option<f64>) -> Option<Instant> {
        let took_s = self.cycle.drawn(at, turn);
        let card_is_the_limit = card_busy_s.is_some_and(|busy_s| busy_s >= CARD_IS_THE_LIMIT * self.cycle.picture_s());
        let hold = turn.filter(|_| on && gated && card_is_the_limit).map_or(Duration::ZERO, |turn| self.cycle.hold(turn));
        let shown = at + hold;
        let before = self.shown.replace(shown);
        let side = &mut self.sides[usize::from(on)];
        side.pictures += 1;
        side.in_turn += u32::from(self.cycle.follows_its_turns() && turn.is_some());
        side.waited_for += u32::from(turn.is_some() && !card_is_the_limit);
        if !hold.is_zero() {
            side.held += 1;
            side.held_s += hold.as_secs_f64();
            side.longest_s = side.longest_s.max(hold.as_secs_f64());
        }
        if let (Some(turn), Some(took_s), Some(before)) = (turn, took_s, before)
            && self.cycle.follows_its_turns()
        {
            if std::mem::replace(&mut side.of, turn.of) != turn.of {
                side.apart = [Apart::NONE; 2];
            }
            side.apart[0].add(turn, took_s);
            side.apart[1].add(turn, shown.saturating_duration_since(before).as_secs_f64());
        }
        (!hold.is_zero()).then_some(shown)
    }
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn drawn(at: Instant, seen: Seen) -> Option<Instant> {
    let card_busy_s = recent::mean().map(|card| f64::from(card.busy) / 1e3);
    state().drawn(at, seen, card_busy_s)
}

fn not_held(e: &windows::core::Error) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            target: "coroq_gpu::host",
            error = %e,
            "even pictures: a picture is shown as soon as it is drawn ({SWITCH}; said once)"
        );
    }
}

pub(in crate::host) fn presents(queue: &PresentQueue, picture: (&ID3D12Fence, u64), free: bool) {
    if !asked() {
        return;
    }
    let turn = if free { rested_frames::turn() } else { None };
    if turn.is_none() && GATE.get().is_none() {
        return;
    }
    let on = ON.on();
    let gated = on && turn.is_some_and(|turn| !state().cycle.hold(turn).is_zero());
    let seen = Seen { turn, on, gated };
    let told = match GATE.get_or_init(|| Gate::start(queue, MOST)) {
        Ok(gate) if gated => gate.hold(queue, picture, move |at| drawn(at, seen)),
        Ok(gate) => gate.watch(picture, move |at| _ = drawn(at, seen)),
        Err(e) => Err(e.clone()),
    };
    if let Err(e) = told {
        not_held(&e);
    }
}

pub(super) fn line() {
    let Some(Ok(gate)) = GATE.get() else { return };
    let gate = gate.take_told();
    let sides = std::mem::replace(&mut state().sides, [Side::NONE; 2]);
    for (side, on) in sides.iter().zip(["off", "on"]).filter(|(side, _)| side.pictures > 0) {
        let ms = 1e3 / f64::from(side.pictures);
        tracing::info!(
            target: "coroq_gpu::host",
            "even pictures, {on} ({SWITCH}): {} of {} pictures held, {:.2} ms at most, {:.2} ms on average over them all; from \
             one to the next, by place in the turn of {}: {} ms as the card draws them, {} ms as they are shown ({} followed \
             the turn, {} came while the card was not the limit)",
            side.held,
            side.pictures,
            1e3 * side.longest_s,
            side.held_s * ms,
            side.of,
            side.apart[0].told(),
            side.apart[1].told(),
            side.in_turn,
            side.waited_for,
        );
    }
    if gate.opened + gate.late > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            "even pictures: the queue that shows them went on {:.2} ms after it was told to, {:.2} ms at most; {} times it had \
             not gone on then, and {} pictures were let go by a later one; a call to the card kept the thread that tells it \
             {:.2} ms at most, another thread {:.2} ms ({SWITCH})",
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
