// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use super::dlssfg;

pub const WINDOW_S: f64 = 10.0;
pub const SUSPEND_UNDER_FPS: f64 = 30.0;
pub const SUSPEND_AFTER: u32 = 3;
pub const REARM_FROM_FPS: f64 = 40.0;
pub const REARM_AFTER: u32 = 2;
const HELD_SHARE: f64 = 0.95;
const LEAST_ALLOWED: f64 = SUSPEND_UNDER_FPS * HELD_SHARE;

const FOOTPRINT_4K_MB: u64 = 630;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    Generating,
    Suspended,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Off => "off",
            State::Generating => "generating",
            State::Suspended => "suspended",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    LowBase,
    VramShort,
    Rearmed,
}

impl Reason {
    pub fn word(self) -> &'static str {
        match self {
            Reason::LowBase => "low_base",
            Reason::VramShort => "vram_short",
            Reason::Rearmed => "rearmed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub free_mb: i64,
    pub reserve_mb: u64,
}

impl Room {
    pub(crate) fn of(f: &crate::memory::card_budget::Figures) -> Room {
        const MB: i64 = 1 << 20;
        Room {
            free_mb: (f.budget as i64 - f.used as i64) / MB,
            reserve_mb: (f.budget - f.target()) >> 20,
        }
    }

    pub fn holds(self, footprint_mb: u64) -> bool {
        self.free_mb >= (self.reserve_mb + footprint_mb) as i64
    }
}

pub fn footprint_mb(output: [u32; 2]) -> u64 {
    let pixels = u64::from(output[0]) * u64::from(output[1]);
    (FOOTPRINT_4K_MB * pixels).div_ceil(3840 * 2160)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Suspended { base: f64 },
    Short { base: f64, room: Option<Room> },
    Rearmed { base: f64, room: Option<Room> },
    LetGo,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    rates: Vec<f32>,
    length: f64,
    low: u32,
    high: u32,
    suspended: bool,
    reason: Option<Reason>,
    base: Option<f64>,
    suspended_s: f64,
    beside: bool,
}

impl Machine {
    pub const fn new() -> Machine {
        Machine {
            rates: Vec::new(),
            length: 0.0,
            low: 0,
            high: 0,
            suspended: false,
            reason: None,
            base: None,
            suspended_s: 0.0,
            beside: false,
        }
    }

    pub fn suspended(&self) -> bool {
        self.suspended
    }

    pub fn reason(&self) -> Option<Reason> {
        self.reason
    }

    pub fn base(&self) -> Option<f64> {
        self.base
    }

    pub fn suspended_s(&self) -> u64 {
        self.suspended_s as u64
    }

    pub fn calculated(&mut self, steps: f64, middles: f64, wanted: bool) -> f64 {
        if !self.suspended {
            self.beside = middles * 2.0 > steps;
        }
        match (self.beside && wanted, self.suspended) {
            (false, _) => steps,
            (true, false) => steps + middles,
            (true, true) => steps * 2.0,
        }
    }

    pub fn let_go(&mut self) -> bool {
        let was = self.suspended;
        *self = Machine {
            suspended_s: self.suspended_s,
            ..Machine::new()
        };
        was
    }

    pub fn second(
        &mut self,
        active: bool,
        (fps, seconds, world): (f64, f64, bool),
        allowed: Option<f64>,
        room: impl FnOnce() -> Option<Room>,
        footprint_mb: u64,
    ) -> Option<Change> {
        if !active {
            return self.let_go().then_some(Change::LetGo);
        }
        if self.suspended {
            self.suspended_s += seconds;
        }
        if !world {
            return None;
        }
        self.rates.push(fps as f32);
        self.length += seconds;
        if self.length < WINDOW_S {
            return None;
        }
        let base = median(&mut self.rates);
        self.rates.clear();
        self.length = 0.0;
        self.base = Some(base);
        if !self.suspended {
            self.low = if base < suspends_under(allowed) {
                self.low + 1
            } else {
                0
            };
            if self.low < SUSPEND_AFTER {
                return None;
            }
            (self.suspended, self.reason, self.low, self.high) =
                (true, Some(Reason::LowBase), 0, 0);
            return Some(Change::Suspended { base });
        }
        let too_little = allowed.filter(|&rate| rate < LEAST_ALLOWED);
        if base < REARM_FROM_FPS || too_little.is_some() {
            self.base = Some(too_little.map_or(base, |rate| rate.min(base)));
            self.high = 0;
            self.reason = Some(Reason::LowBase);
            return None;
        }
        self.high += 1;
        if self.high < REARM_AFTER {
            return None;
        }
        let room = room();
        if room.is_none_or(|r| r.holds(footprint_mb)) {
            (self.suspended, self.reason, self.low, self.high) =
                (false, Some(Reason::Rearmed), 0, 0);
            return Some(Change::Rearmed { base, room });
        }
        let first = self.reason != Some(Reason::VramShort);
        self.reason = Some(Reason::VramShort);
        first.then_some(Change::Short { base, room })
    }
}

fn suspends_under(allowed: Option<f64>) -> f64 {
    let held = allowed.filter(|&rate| rate >= LEAST_ALLOWED);
    held.map_or(SUSPEND_UNDER_FPS, |rate| (rate * HELD_SHARE).min(SUSPEND_UNDER_FPS))
}

fn median(rates: &mut [f32]) -> f64 {
    rates.sort_unstable_by(f32::total_cmp);
    let n = rates.len();
    if n % 2 == 1 {
        f64::from(rates[n / 2])
    } else {
        (f64::from(rates[n / 2 - 1]) + f64::from(rates[n / 2])) / 2.0
    }
}

static SETTING: AtomicBool = AtomicBool::new(false);
static MACHINE: Mutex<Machine> = Mutex::new(Machine::new());
static HOLDING: AtomicBool = AtomicBool::new(false);

fn machine() -> std::sync::MutexGuard<'static, Machine> {
    MACHINE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn forced_of(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("0") => Some(false),
        Some("1") => Some(true),
        _ => None,
    }
}

pub fn forced() -> Option<bool> {
    static FORCED: OnceLock<Option<bool>> = OnceLock::new();
    *FORCED.get_or_init(|| forced_of(std::env::var("COROQ_FG_AUTO").ok().as_deref()))
}

pub fn on() -> bool {
    in_force(forced(), SETTING.load(Relaxed))
}

pub fn in_force(forced: Option<bool>, setting: bool) -> bool {
    forced.unwrap_or(setting)
}

pub fn set_setting(asked: bool) {
    if SETTING.swap(asked, Relaxed) != asked {
        tracing::info!(
            on = on(),
            asked,
            "frame generation: the automatic mode set (COROQ_FG_AUTO=0 or 1 over the file)"
        );
    }
    if !on() {
        let_go();
    }
}

pub fn holding() -> bool {
    HOLDING.load(Relaxed) && on()
}

const WITH_THE_MIDDLE: &str = "COROQ_FG_AUTO_MIDDLE";

pub(crate) fn knows_the_middle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = forced_of(std::env::var(WITH_THE_MIDDLE).ok().as_deref()).unwrap_or(true);
        tracing::info!(
            on,
            "frame generation: the automatic mode {} ({WITH_THE_MIDDLE})",
            if on {
                "counts the images in the middle that the generator is fed, and leaves them on their own while it suspends it"
            } else {
                "counts the title's steps alone, and the image in the middle waits while it suspends it"
            }
        );
        on
    })
}

#[cfg(test)]
pub(crate) fn holds_for_test(held: bool) {
    SETTING.store(true, Relaxed);
    let mut m = machine();
    (m.suspended, m.reason) = (held, held.then_some(Reason::LowBase));
    HOLDING.store(held, Relaxed);
}

pub fn suspension() -> Option<Reason> {
    if !holding() {
        return None;
    }
    Some(suspension_of(machine().reason()))
}

pub fn suspension_of(reason: Option<Reason>) -> Reason {
    match reason {
        Some(Reason::VramShort) => Reason::VramShort,
        _ => Reason::LowBase,
    }
}

pub(crate) fn let_go() {
    let mut m = machine();
    if m.let_go() {
        HOLDING.store(false, Relaxed);
        tracing::info!(
            "frame generation: the automatic mode lets go: frames as the player asks for them"
        );
    }
}

pub(super) fn room_now() -> Option<Room> {
    crate::memory::card_budget::figures().map(|f| Room::of(&f))
}

fn knows_the_limit() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = forced_of(std::env::var("COROQ_FG_AUTO_LIMIT").ok().as_deref()).unwrap_or(true);
        tracing::info!(
            on,
            "frame generation: the automatic mode {} a rate that the frame limit itself holds (COROQ_FG_AUTO_LIMIT)",
            if on { "knows" } else { "takes for a slow PC" }
        );
        on
    })
}

fn middles_since_the_last_second(seconds: f64) -> f64 {
    static BEFORE: AtomicU64 = AtomicU64::new(0);
    let taken = crate::presentation::middle_image::taken();
    let since = taken.saturating_sub(BEFORE.swap(taken, Relaxed));
    since as f64 / seconds.max(1e-3)
}

pub(crate) fn second(steps: f64, seconds: f64, world: bool) {
    let middles = middles_since_the_last_second(seconds);
    let active = on() && dlssfg::requested();
    let footprint = footprint_mb(crate::presentation::upscale::dlss::output_size()).saturating_sub(dlssfg::kept_mb());
    let allowed = (active && knows_the_limit())
        .then(|| crate::submission::frame::title_rate_allowed(dlssfg::each_once_asked()))
        .flatten();
    let mut m = machine();
    let counted = active && knows_the_middle();
    let fps = if counted { m.calculated(steps, middles, crate::host::middle::shown()) } else { steps };
    let rate = if counted && m.beside { "own rate with the images in the middle" } else { "own rate" };
    let change = m.second(active, (fps, seconds, world), allowed, room_now, footprint);
    HOLDING.store(m.suspended(), Relaxed);
    drop(m);
    dlssfg::kept_second(room_now);
    let room = |r: Option<Room>| {
        r.map_or_else(
            || "no figures".to_owned(),
            |r| format!("{} MB free, {} MB of reserve", r.free_mb, r.reserve_mb),
        )
    };
    match change {
        Some(Change::Suspended { base }) => tracing::info!(
            "frame generation: suspended by the automatic mode: the title's {rate} {base:.1} fps, under \
             {SUSPEND_UNDER_FPS} fps for {SUSPEND_AFTER} windows of {WINDOW_S} s in the world; card {}; asked again at \
             {REARM_FROM_FPS} fps for {REARM_AFTER} windows with {footprint} MB of room over the reserve",
            room(room_now())
        ),
        Some(Change::Short { base, room: r }) => tracing::info!(
            "frame generation: stays suspended: the title's {rate} {base:.1} fps holds, the card lacks room ({}; \
             {footprint} MB asked over the reserve)",
            room(r)
        ),
        Some(Change::Rearmed { base, room: r }) => tracing::info!(
            "frame generation: asked again by the automatic mode: the title's {rate} {base:.1} fps for {REARM_AFTER} \
             windows; card {}",
            room(r)
        ),
        Some(Change::LetGo) => {
            tracing::info!(
                "frame generation: the automatic mode lets go: frames as the player asks for them"
            )
        }
        None => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub setting: bool,
    pub state: State,
    pub reason: Option<Reason>,
    pub base_fps: Option<f64>,
    pub suspended_s: u64,
}

pub fn report_of(on: bool, asked: bool, m: &Machine) -> Report {
    let state = match (on && asked, m.suspended()) {
        (false, _) => State::Off,
        (true, true) => State::Suspended,
        (true, false) => State::Generating,
    };
    Report {
        setting: on,
        state,
        reason: if state == State::Off {
            None
        } else {
            m.reason()
        },
        base_fps: if state == State::Off { None } else { m.base() },
        suspended_s: m.suspended_s(),
    }
}

pub fn report() -> Report {
    report_of(on(), dlssfg::requested(), &machine())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Title {
        alone: f64,
        limit: Option<f64>,
        each: u32,
    }

    impl Title {
        fn allowed(&self) -> Option<f64> {
            self.limit.map(|limit| limit / f64::from(1 + self.each))
        }

        fn rate(&self, generating: bool) -> f64 {
            let most = if generating { self.allowed() } else { self.limit };
            most.map_or(self.alone, |most| self.alone.min(most * 0.9995))
        }

        fn minutes(&self, m: &mut Machine, minutes: u32, told: bool) -> Vec<Change> {
            let allowed = self.allowed().filter(|_| told);
            let mut changes = Vec::new();
            for _ in 0..minutes * 60 {
                let rate = self.rate(!m.suspended());
                changes.extend(m.second(true, (rate, 1.0, true), allowed, || None, 200));
            }
            changes
        }
    }

    #[test]
    fn a_limit_that_holds_the_title_at_thirty_does_not_stop_the_generation() {
        let sixty = Title { alone: 47.0, limit: Some(60.0), each: 1 };
        assert_eq!(sixty.minutes(&mut Machine::new(), 10, true), []);
        assert_eq!(sixty.minutes(&mut Machine::new(), 10, false).len(), 24);
        let a_television = Title { alone: 47.0, limit: Some(59.0), each: 1 };
        assert_eq!(a_television.minutes(&mut Machine::new(), 10, true), []);
    }

    #[test]
    fn a_limit_that_leaves_the_title_under_thirty_stops_the_generation_once() {
        let mut m = Machine::new();
        let three = Title { alone: 47.0, limit: Some(60.0), each: 2 };
        let changes = three.minutes(&mut m, 10, true);
        assert!(matches!(changes[..], [Change::Suspended { base }] if base < 20.0), "{changes:?}");
        assert_eq!(m.base(), Some(20.0));
        let raised = Title { limit: Some(120.0), ..three };
        assert!(matches!(raised.minutes(&mut m, 1, true)[..], [Change::Rearmed { .. }]));
    }

    #[test]
    fn the_images_in_the_middle_that_the_generator_is_fed_keep_it_running() {
        let minutes = |m: &mut Machine, minutes: u32, (steps, middles, wanted): (f64, f64, bool)| -> Vec<Change> {
            let second = |m: &mut Machine| {
                let fps = m.calculated(steps, middles, wanted);
                m.second(true, (fps, 1.0, true), None, || None, 200)
            };
            (0..minutes * 60).filter_map(|_| second(m)).collect()
        };
        let mut fed = Machine::new();
        assert_eq!(minutes(&mut fed, 10, (22.0, 22.0, true)), [], "44 images a second reach the generator");
        assert_eq!(minutes(&mut fed, 1, (14.0, 14.0, true)), [Change::Suspended { base: 28.0 }]);
        assert_eq!(minutes(&mut fed, 10, (22.0, 0.0, false)), [], "the player turned them off meanwhile");
        let back = minutes(&mut fed.clone(), 1, (22.0, 22.0, true));
        assert!(matches!(back[..], [Change::Rearmed { base: 44.0, .. }]), "{back:?}");
        let held_by_its_runtime = minutes(&mut fed, 1, (22.0, 0.0, true));
        assert!(matches!(held_by_its_runtime[..], [Change::Rearmed { base: 44.0, .. }, ..]), "{held_by_its_runtime:?}");
        let mut never_beside = Machine::new();
        assert_eq!(minutes(&mut never_beside, 1, (22.0, 0.0, true)), [Change::Suspended { base: 22.0 }]);
        assert_eq!(minutes(&mut never_beside, 10, (22.0, 22.0, true)), [], "it would be suspended again at once");
        assert!(matches!(minutes(&mut never_beside, 1, (41.0, 41.0, true))[..], [Change::Rearmed { base: 41.0, .. }]));
    }

    #[test]
    fn a_title_too_slow_for_its_limit_still_stops_the_generation() {
        for limit in [None, Some(60.0), Some(120.0)] {
            let slow = Title { alone: 27.0, limit, each: 1 };
            let mut m = Machine::new();
            assert_eq!(slow.minutes(&mut m, 10, true), [Change::Suspended { base: 27.0 }], "{limit:?}");
            assert_eq!(m.base(), Some(27.0));
        }
        let close = Title { alone: 29.0, limit: Some(120.0), each: 1 };
        assert_eq!(close.minutes(&mut Machine::new(), 1, true), [Change::Suspended { base: 29.0 }]);
    }
}
