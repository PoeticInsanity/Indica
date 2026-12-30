// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub const MOST: u8 = 4;

pub const FAR_MOST: u8 = 2;

pub(crate) fn near_by(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub fn most() -> u8 {
    static MOST_NOW: OnceLock<u8> = OnceLock::new();
    *MOST_NOW.get_or_init(|| {
        if near_by(std::env::var("COROQ_SMALL_PROFILE_NEAR").ok().as_deref()) {
            MOST
        } else {
            FAR_MOST
        }
    })
}

pub fn band_drop(level: u8, band: u32) -> u32 {
    const DROPS: [[u32; 4]; MOST as usize + 1] = [
        [0, 0, 0, 0],
        [1, 1, 0, 0],
        [2, 1, 1, 0],
        [3, 2, 1, 1],
        [3, 2, 2, 2],
    ];
    DROPS[usize::from(level.min(MOST))][band.min(3) as usize]
}

pub(crate) const HOT_S: u32 = 5;
pub(crate) const SLOW_S: u32 = 15;
pub(crate) const SETTLE_S: u32 = 10;
pub(crate) const CALM_S: u32 = 10;

pub(crate) fn calm_s() -> u32 {
    static CALM: OnceLock<u32> = OnceLock::new();
    *CALM.get_or_init(|| {
        let calm = calm_by(std::env::var("COROQ_SMALL_PROFILE_CALM_S").ok().as_deref());
        tracing::info!(
            calm_s = calm,
            "small configuration profile: a step given back after {calm} s in a row with room for it \
             (COROQ_SMALL_PROFILE_CALM_S=<1..300>; 30 before)"
        );
        calm
    })
}

pub(crate) fn calm_by(value: Option<&str>) -> u32 {
    value
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|s| (1..=300).contains(s))
        .unwrap_or(CALM_S)
}
pub(crate) const WINDOW_S: usize = 10;
pub(crate) const FRAME_MS: f32 = 1000.0 / 30.0;
pub(crate) const SLOW_MS: f32 = 1.0;
pub(crate) const HEADROOM_MS: f32 = 2.0;
pub(crate) const MIN_GAIN_MS: f32 = 1.0;
pub(crate) const BLOCK_S: u32 = 300;
pub(crate) const ROOM_MARGIN: u64 = 256 << 20;
pub(crate) const UNMEASURED_SAVING: u64 = 512 << 20;
pub(crate) const SOON_S: u32 = 60;
pub(crate) const MOVED_PRESSING: u64 = 256 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    Memory,
    CardTime,
}

impl Cause {
    fn name(self) -> &'static str {
        match self {
            Cause::Memory => "video memory",
            Cause::CardTime => "card time",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Sample {
    pub(crate) used: u64,
    pub(crate) target: u64,
    pub(crate) over: bool,
    pub(crate) moved: u64,
    pub(crate) giving: bool,
    pub(crate) commit: bool,
    pub(crate) busy_ms: Option<f32>,
}

impl Sample {
    pub(crate) fn pressing(&self) -> bool {
        self.over
            || (self.giving && self.moved >= MOVED_PRESSING)
            || (self.commit && self.used > self.target)
    }

    pub(crate) fn unless_held(self, for_windows: bool) -> Self {
        if for_windows {
            Self { over: false, giving: false, commit: false, ..self }
        } else {
            self
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Taken {
    cause: Cause,
    used_before: u64,
    busy_before: Option<f32>,
    saved: Option<u64>,
    gain: Option<f32>,
    whole_until: u32,
}

impl Taken {
    fn whole_room(&self) -> u64 {
        self.saved.filter(|&b| b > 0).unwrap_or(UNMEASURED_SAVING) + ROOM_MARGIN
    }

    fn room(&self, clock: u32, early: bool) -> u64 {
        if early && clock >= self.whole_until {
            self.whole_room().min(UNMEASURED_SAVING + ROOM_MARGIN)
        } else {
            self.whole_room()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tally {
    pub(crate) taken: u32,
    pub(crate) back: u32,
    pub(crate) back_early: u32,
    pub(crate) taken_again: u32,
}

impl std::fmt::Display for Tally {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { taken, back, back_early, taken_again } = self;
        write!(
            f,
            "{taken} taken, {taken_again} of them within {SOON_S} s of one given back; {back} given back, {back_early} of \
             them with less room than they had saved"
        )
    }
}

pub(crate) fn asked_by_hand(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

fn early_back() -> bool {
    static EARLY: OnceLock<bool> = OnceLock::new();
    *EARLY.get_or_init(|| {
        let early = asked_by_hand(std::env::var("COROQ_TEXTURES_BACK_EARLY").ok().as_deref());
        tracing::info!(
            early,
            "small configuration profile: a step comes back {} (COROQ_TEXTURES_BACK_EARLY: 1 with 768 MB of room, off \
             otherwise)",
            if early { "with 768 MB of room" } else { "with room for all it had saved" }
        );
        early
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    Stay,
    Up(Cause),
    Down,
    Revert,
}

#[derive(Debug)]
pub(crate) struct Controller {
    taken: Vec<Taken>,
    since: u32,
    hot: u32,
    slow: u32,
    calm: u32,
    clock: u32,
    blocked_until: u32,
    back_at: Option<u32>,
    misses: u32,
    measured: bool,
    busy: VecDeque<f32>,
    card_time: bool,
    most: u8,
    calm_after: u32,
    early: bool,
    tally: Tally,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            taken: Vec::new(),
            since: SETTLE_S,
            hot: 0,
            slow: 0,
            calm: 0,
            clock: 0,
            blocked_until: 0,
            back_at: None,
            misses: 0,
            measured: true,
            busy: VecDeque::new(),
            card_time: false,
            most: FAR_MOST,
            calm_after: CALM_S,
            early: false,
            tally: Tally::default(),
        }
    }
}

impl Controller {
    pub(crate) fn with(card_time: bool, most: u8) -> Self {
        Self {
            card_time,
            most: most.min(MOST),
            ..Self::default()
        }
    }

    pub(crate) fn calm_after(mut self, seconds: u32) -> Self {
        self.calm_after = seconds.max(1);
        self
    }

    pub(crate) fn back_early(mut self, early: bool) -> Self {
        self.early = early;
        self
    }

    pub(crate) fn step(&self) -> u8 {
        self.taken.len() as u8
    }

    fn busy_mean(&self) -> Option<f32> {
        (self.busy.len() * 4 >= WINDOW_S * 3)
            .then(|| self.busy.iter().sum::<f32>() / self.busy.len() as f32)
    }

    pub(crate) fn second(&mut self, s: &Sample) -> Move {
        self.clock = self.clock.saturating_add(1);
        self.since = self.since.saturating_add(1);
        if let Some(b) = s.busy_ms.filter(|b| b.is_finite() && *b > 0.0) {
            self.busy.push_back(b);
            if self.busy.len() > WINDOW_S {
                self.busy.pop_front();
            }
        }
        let busy = self.busy_mean();
        let pressing = s.pressing();
        self.hot = if pressing {
            self.hot.saturating_add(1)
        } else {
            0
        };
        self.slow = if busy.is_some_and(|b| b > FRAME_MS + SLOW_MS) {
            self.slow.saturating_add(1)
        } else {
            0
        };

        if !self.measured && self.since >= SETTLE_S {
            self.measured = true;
            if let Some(t) = self.taken.last_mut() {
                t.saved = Some(t.used_before.saturating_sub(s.used));
                t.gain = match (t.busy_before, busy) {
                    (Some(before), Some(now)) => Some(before - now),
                    _ => None,
                };
                if t.cause == Cause::CardTime && !pressing && t.gain.is_none_or(|g| g < MIN_GAIN_MS)
                {
                    self.taken.pop();
                    self.blocked_until = self.clock + (BLOCK_S << self.misses.min(4));
                    self.misses = self.misses.saturating_add(1);
                    self.changed();
                    return Move::Revert;
                }
                if t.cause == Cause::CardTime {
                    self.misses = 0;
                }
            }
        }
        if self.since < SETTLE_S {
            return Move::Stay;
        }

        let card_time = self.card_time;
        let room_for_last = self.taken.last().is_some_and(|t| {
            let room = s.target.saturating_sub(s.used) >= t.room(self.clock, self.early);
            let time = match (busy, t.cause) {
                (_, Cause::Memory) if !card_time => true,
                (Some(b), _) => b + t.gain.unwrap_or(0.0).max(0.0) <= FRAME_MS - HEADROOM_MS,
                (None, Cause::Memory) => true,
                (None, Cause::CardTime) => false,
            };
            room && time
        });
        self.calm = if !pressing && room_for_last {
            self.calm.saturating_add(1)
        } else {
            0
        };

        if self.step() < self.most {
            let cause = if self.hot >= HOT_S {
                Some(Cause::Memory)
            } else if self.card_time && self.slow >= SLOW_S && self.clock >= self.blocked_until {
                Some(Cause::CardTime)
            } else {
                None
            };
            if let Some(cause) = cause {
                let soon = self.back_at.is_some_and(|at| self.clock - at < SOON_S);
                self.tally.taken += 1;
                self.tally.taken_again += u32::from(soon);
                self.taken.push(Taken {
                    cause,
                    used_before: s.used,
                    busy_before: busy,
                    saved: None,
                    gain: None,
                    whole_until: if soon { self.clock + BLOCK_S } else { 0 },
                });
                self.measured = false;
                self.changed();
                return Move::Up(cause);
            }
        }
        if !self.taken.is_empty() && self.calm >= self.calm_after {
            let whole = self.taken.pop().map_or(0, |t| t.whole_room());
            self.tally.back += 1;
            self.tally.back_early += u32::from(s.target.saturating_sub(s.used) < whole);
            self.back_at = Some(self.clock);
            self.changed();
            return Move::Down;
        }
        Move::Stay
    }

    pub(crate) fn clear(&mut self) {
        self.taken.clear();
        self.changed();
    }

    fn changed(&mut self) {
        self.since = 0;
        self.hot = 0;
        self.slow = 0;
        self.calm = 0;
    }
}

pub(crate) fn armed_by(value: Option<&str>) -> bool {
    !matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("0" | "off")
    )
}

pub(crate) fn card_time_by(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub fn card_time_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        card_time_by(
            std::env::var("COROQ_SMALL_PROFILE_CARD_TIME")
                .ok()
                .as_deref(),
        )
    })
}

pub fn card_time_in_force() -> bool {
    card_time_on()
        && armed()
        && !(crate::presentation::upscale::dlss::precedence()
            && crate::presentation::upscale::dlss::chain::frame_generation_governs())
}

pub fn armed() -> bool {
    static ARMED: OnceLock<bool> = OnceLock::new();
    *ARMED.get_or_init(|| {
        let on = armed_by(std::env::var("COROQ_SMALL_PROFILE").ok().as_deref());
        tracing::info!(
            on,
            "small configuration profile {} (COROQ_SMALL_PROFILE: unset or auto armed, 0 off): the streamed textures \
             go down by up to {} steps, the far bands first (the nearest band only with \
             COROQ_SMALL_PROFILE_NEAR=1), while the video memory runs short{}, each step kept only if it pays \
             and given back when the room returns",
            if on { "armed" } else { "off" },
            most(),
            if card_time_on() {
                " or the card's time stays over 30 frames a second (COROQ_SMALL_PROFILE_CARD_TIME=1)"
            } else {
                ""
            }
        );
        on
    })
}

static PLAYER_FULL: AtomicBool = AtomicBool::new(false);
static ONLY_ADVISED: AtomicBool = AtomicBool::new(false);
static LARGE_TOO: AtomicBool = AtomicBool::new(false);
const LARGE_UNDER: u64 = 17 << 30;
static STEP: AtomicU8 = AtomicU8::new(0);
static STATE: Mutex<Option<Controller>> = Mutex::new(None);

fn stays_full(full: bool, only_advised: bool, may_fill: impl FnOnce() -> bool) -> bool {
    full && !(only_advised && may_fill())
}

fn may_fill_of(size: u64, large_too: bool) -> bool {
    size > 0 && (super::rules::up_to_ten_gb(size) || large_too && size < LARGE_UNDER)
}

fn may_fill() -> bool {
    static MAY: OnceLock<bool> = OnceLock::new();
    if let Some(&may) = MAY.get() {
        return may;
    }
    let size = crate::memory::ballast::effective_size();
    size > 0 && *MAY.get_or_init(|| may_fill_of(size, LARGE_TOO.load(Relaxed)))
}

fn full_for_good() -> bool {
    stays_full(PLAYER_FULL.load(Relaxed), ONLY_ADVISED.load(Relaxed), may_fill)
}

pub(crate) fn only_advised(large_too: bool) {
    tracing::info!(
        "texture detail: full, as the launcher advises for this card, not a choice of the player's own: on a card of {} GB \
         or less the far textures still go down by themselves while the video memory runs short (COROQ_TEXTURES_ADVISED: \
         10 or 16 GB; never by default, as when the player chooses it)",
        if large_too { 16 } else { 10 }
    );
    LARGE_TOO.store(large_too, Relaxed);
    ONLY_ADVISED.store(true, Relaxed);
}

pub(crate) fn player_chose(explicit_full: bool) {
    let was = full_for_good();
    ONLY_ADVISED.store(false, Relaxed);
    PLAYER_FULL.store(explicit_full, Relaxed);
    if explicit_full && !was {
        if let Some(c) = STATE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            c.clear();
        }
        if STEP.swap(0, Relaxed) != 0 {
            tracing::info!(
                "small configuration profile: the player chose full texture detail, its levels given back"
            );
        }
    }
}

pub fn step() -> u8 {
    if full_for_good() {
        0
    } else {
        STEP.load(Relaxed)
    }
}

pub(crate) fn lowers(step: u8, drop: u32) -> bool {
    (1..=3u32).any(|band| band.saturating_sub(band_drop(step, band)) < band.saturating_sub(drop))
}

pub fn lowering() -> Option<u8> {
    let step = step();
    lowers(step, super::texture_drop()).then_some(step)
}

pub(crate) fn second(s: &Sample) {
    if !armed() || full_for_good() {
        return;
    }
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let c = state.get_or_insert_with(|| {
        Controller::with(card_time_on(), most()).calm_after(calm_s()).back_early(early_back())
    });
    let card_time = card_time_in_force();
    if c.card_time != card_time && card_time_on() {
        tracing::info!(
            card_time,
            "small configuration profile: the card-time steps {} (a frame generation governor the player picked {})",
            if card_time { "act again" } else { "stand down" },
            if card_time { "no longer acts" } else { "acts on the frame time" }
        );
    }
    c.card_time = card_time;
    let decision = c.second(s);
    let (step, tally) = (c.step(), c.tally);
    STEP.store(step, Relaxed);
    let busy = c
        .busy_mean()
        .map_or_else(|| "not measured".to_owned(), |b| format!("{b:.1} ms"));
    match decision {
        Move::Stay => {}
        Move::Up(cause) => tracing::info!(
            step,
            "small configuration profile: streamed textures at step {step} of {} for the {}: {} MB in use for a \
             target of {} MB, {} MB moved out lately, card busy {busy} a frame; since the start {tally}",
            most(),
            cause.name(),
            s.used >> 20,
            s.target >> 20,
            s.moved >> 20
        ),
        Move::Down => tracing::info!(
            step,
            "small configuration profile: a step given back, the room is there again: {} MB in use for a target of {} \
             MB, card busy {busy} a frame; since the start {tally}",
            s.used >> 20,
            s.target >> 20
        ),
        Move::Revert => tracing::info!(
            step,
            "small configuration profile: the step taken for the card's time saved under {MIN_GAIN_MS} ms, given back \
             and not tried again for {BLOCK_S} s (card busy {busy} a frame)"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn moves(c: &mut Controller, seconds: u32, s: &Sample) -> Vec<(u32, Move)> {
        (1..=seconds).map(|n| (n, c.second(s))).filter(|&(_, m)| m != Move::Stay).collect()
    }

    #[test]
    fn full_textures_only_advised_give_way_on_a_card_of_ten_gigabytes_or_less() {
        let of = |full, only_advised| [true, false].map(|small| stays_full(full, only_advised, || small));
        assert_eq!(of(true, false), [true; 2], "the player's own choice");
        assert_eq!(of(true, true), [false, true], "the launcher's advice");
        assert_eq!([of(false, false), of(false, true)], [[false; 2]; 2], "another level");
        let never = || -> bool { panic!("the card's size is asked for only where it matters") };
        assert!(stays_full(true, false, never) && !stays_full(false, true, never));
    }

    #[test]
    fn a_large_card_is_counted_among_those_that_may_fill_only_when_asked() {
        const MB: u64 = 1 << 20;
        for (what, size, small, large) in [
            ("not known yet", 0, false, false),
            ("8 GB", 7_957, true, true),
            ("10 GB", 10_053, true, true),
            ("12 GB", 11_994, false, true),
            ("16 GB", 15_977, false, true),
            ("20 GB", 20_096, false, false),
            ("24 GB", 24_156, false, false),
        ] {
            assert_eq!([false, true].map(|too| may_fill_of(size * MB, too)), [small, large], "{what}");
        }
    }

    #[test]
    fn the_nearest_textures_are_never_among_those_that_go_down_by_themselves() {
        for step in 0..=FAR_MOST {
            assert_eq!(band_drop(step, 3), 0, "step {step}");
        }
    }

    #[test]
    fn a_step_counts_only_where_it_goes_below_the_level_chosen() {
        let counts = |drop: u32| (0..=MOST).map(|step| lowers(step, drop)).collect::<Vec<_>>();
        assert_eq!(counts(0), [false, true, true, true, true]);
        assert_eq!(counts(1), [false, false, false, false, true], "only the near steps go below one level less");
        assert_eq!(counts(2), [false; 5]);
    }

    #[test]
    fn a_card_with_room_keeps_its_textures_while_the_pc_runs_short() {
        let free = Sample { used: 10_000 * MB, target: 11_200 * MB, commit: true, ..Sample::default() };
        let held = Sample { target: 9_300 * MB, over: true, giving: true, moved: 400 * MB, ..free };
        let mut c = Controller::with(false, FAR_MOST);
        for _ in 0..4 {
            assert!(moves(&mut c, 20, &held.unless_held(true)).is_empty(), "its budget is held for the PC's sake");
            assert!(moves(&mut c, 60, &free.unless_held(false)).is_empty(), "the hold is lifted for a minute");
        }
        assert_eq!(moves(&mut c, 9, &held.unless_held(false)), [(5, Move::Up(Cause::Memory))], "a card truly short");
    }

    #[test]
    fn a_full_card_lowers_its_textures_though_the_pc_runs_short_too() {
        use super::super::{Figures, pressure::held_only_for_windows};
        let taken = |used: u64, system: u64, held: bool| {
            let f = Figures { budget: 6_300 * MB, system: system * MB, used: used * MB, shared: 0 };
            let s = Sample { used: f.used, target: f.target(), over: true, commit: true, ..Sample::default() };
            let mut c = Controller::with(false, FAR_MOST);
            !moves(&mut c, 9, &s.unless_held(held_only_for_windows(&f, f.used, held))).is_empty()
        };
        assert!(taken(7_300, 7_200, true), "over what Windows leaves the game");
        assert!(taken(6_900, 7_200, true), "past the share at which the engine calls a card full");
        assert!(!taken(6_500, 7_200, true), "over the held budget alone");
        assert!(!taken(10_000, 14_800, true), "gigabytes to spare");
        assert!(taken(6_500, 7_200, false), "not held for the PC");
    }

    #[test]
    fn a_step_comes_back_though_the_use_fell_by_far_more_than_it_saved() {
        let early = |on| Controller::with(false, FAR_MOST).back_early(on);
        let mut c = early(true);
        let changing = Sample { used: 14_700 * MB, target: 13_690 * MB, over: true, ..Sample::default() };
        assert_eq!(moves(&mut c, 9, &changing), [(5, Move::Up(Cause::Memory))]);

        let settled = Sample { used: 12_900 * MB, over: false, ..changing };
        let back = moves(&mut c, 60, &settled);
        assert!(matches!(back[..], [(at, Move::Down)] if at <= 20), "{back:?}");
        assert_eq!(c.tally, Tally { taken: 1, back: 1, back_early: 1, taken_again: 0 });

        let mut c = early(false);
        moves(&mut c, 9, &changing);
        assert!(moves(&mut c, 60, &settled).is_empty(), "room for all that left, unless asked");
        assert!([None, Some("0"), Some("")].iter().all(|v| !asked_by_hand(*v)) && asked_by_hand(Some("1")));

        let mut c = early(true);
        moves(&mut c, 9, &changing);
        let near = Sample { used: 13_000 * MB, ..settled };
        assert!(moves(&mut c, 60, &near).is_empty(), "too little room for what a step may save");
    }

    fn times_back(early: bool, seconds: u32, wanted: u64, saves: u64, target: u64) -> usize {
        let mut c = Controller::with(false, 1).back_early(early);
        let played = (0..seconds).filter(|_| {
            let used = if c.step() == 0 { wanted } else { wanted - saves } * MB;
            c.second(&Sample { used, target: target * MB, over: used > target * MB, ..Sample::default() }) == Move::Down
        });
        let back = played.count();
        assert!(c.tally.back as usize == back && c.tally.taken_again < c.tally.taken.max(1), "{:?}", c.tally);
        back
    }

    #[test]
    fn a_step_whose_room_is_a_little_short_does_not_come_and_go() {
        let (target, over, saves) = (9_283, 132, 900);
        let back = times_back(true, 1_800, target + over, saves, target);
        assert!((2..=7).contains(&back), "{back} times in half an hour");
        assert_eq!(times_back(true, 1_800, target + 300, saves, target), 0, "never the room a step may ask for");
        assert_eq!(times_back(false, 1_800, target + over, saves, target), 0, "all it saved, unless asked");
    }
}
