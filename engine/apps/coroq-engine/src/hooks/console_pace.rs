// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Acquire, Ordering::Release};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use coroq_hle::diag::{rested_frames, turns::Turns};

use super::title_has;

mod beat;
mod far_sun;
mod light;
mod probes;
mod title;

use beat::{Beat, Rule, Seen, Step, Why};
use light::{Change, Light};
use title::{KNOWN, Title, UPDATE, UPDATE_ENTRY};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_CONSOLE_PACE";
const TOLD_EVERY: Duration = Duration::from_secs(10);

struct Lever {
    name: &'static str,
    rank: u32,
    place: unsafe fn(usize) -> Result<(), String>,
}

const PROBES: usize = 0;
const FAR_SUN: usize = 1;
const LEVERS: [Lever; 2] = [
    Lever { name: "the light probes", rank: 0, place: probes::place },
    Lever { name: "the sun's far shadows", rank: 1, place: far_sun::place },
];
const NONE: [Option<Step>; LEVERS.len()] = [None; LEVERS.len()];

static UPDATE_BODY: AtomicUsize = AtomicUsize::new(0);
static TITLE: OnceLock<Title> = OnceLock::new();
static PLACED: AtomicU8 = AtomicU8::new(0);
static ON: Turns = Turns::of(SWITCH);
static STATE: Mutex<State> = Mutex::new(State::new());

struct State {
    begun: bool,
    beat: Beat,
    light: Light,
    rules: [Rule; LEVERS.len()],
    far_sun: Option<Step>,
    told: Told,
}

impl State {
    const fn new() -> State {
        State {
            begun: false,
            beat: Beat::new(),
            light: Light::new(),
            rules: [Rule::of_rank(LEVERS[PROBES].rank), Rule::of_rank(LEVERS[FAR_SUN].rank)],
            far_sun: None,
            told: Told::new(),
        }
    }

    fn begins(&mut self, now: Instant) {
        if !std::mem::replace(&mut self.begun, true) {
            self.beat.begins(now);
        }
    }

    fn choose(&mut self, lever: usize, now: Instant, seen: Seen) -> Step {
        self.rules[lever].choose(now, &self.beat, seen)
    }
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn levers(which: u8) -> impl Iterator<Item = usize> + Clone {
    (0..LEVERS.len()).filter(move |lever| which >> lever & 1 == 1)
}

fn names(which: u8) -> String {
    let names: Vec<&str> = levers(which).map(|lever| LEVERS[lever].name).collect();
    if names.is_empty() { "nothing".to_owned() } else { names.join(", ") }
}

fn in_turn(placed: u8, turn: Option<u32>) -> u8 {
    match turn {
        None => placed,
        Some(turn) if turn % 2 == 1 || placed == 0 => 0,
        Some(turn) => levers(placed).cycle().nth((turn / 2) as usize % levers(placed).count()).map_or(0, |lever| 1 << lever),
    }
}

fn on() -> u8 {
    if ON.on() { in_turn(PLACED.load(Acquire), ON.turn()) } else { 0 }
}

struct Told {
    since: Option<Instant>,
    on: u8,
    pictures: u32,
    ran: [[u32; 6]; LEVERS.len()],
}

impl Told {
    const fn new() -> Told {
        Told { since: None, on: 0, pictures: 0, ran: [[0; 6]; LEVERS.len()] }
    }

    fn picture(&mut self, now: Instant, on: u8, steps: [Option<Step>; LEVERS.len()]) -> Vec<String> {
        let since = *self.since.get_or_insert(now);
        let passed = now.saturating_duration_since(since);
        let mut lines = Vec::new();
        if passed >= TOLD_EVERY {
            lines = self.lines(passed.as_secs_f64(), &rested_frames::take());
            *self = Told { since: Some(now), on: self.on, ..Told::new() };
        }
        if std::mem::replace(&mut self.on, on) != on {
            lines.push(format!("console pace: kept to the console's pace from this picture on: {}", names(on)));
        }
        self.pictures += 1;
        for (lever, step) in steps.into_iter().enumerate() {
            if let Some(Step::Run(why)) = step {
                self.ran[lever][why as usize] += 1;
            }
        }
        lines
    }

    fn lines(&self, seconds: f64, card: &[(u8, rested_frames::Card)]) -> Vec<String> {
        let of_a_lever = |lever: usize| {
            let ran = self.ran[lever];
            let runs: u32 = ran.iter().sum();
            let of = |why: Why| ran[why as usize];
            format!(
                "console pace: {} ran {:.1} times a second in {:.1} pictures a second, and rested in {} of {} pictures (they \
                 ran at their turn {}, with the switch off {}, in the two seconds after a cut, a load or a change of the \
                 light {}, for a lamp or a change that could not wait {}, under one and a half times the console's pace \
                 {}, after a long picture {})",
                LEVERS[lever].name,
                f64::from(runs) / seconds,
                f64::from(self.pictures) / seconds,
                self.pictures - runs,
                self.pictures,
                of(Why::Due),
                of(Why::Off),
                of(Why::Calm),
                of(Why::Wanted),
                of(Why::Slow),
                of(Why::Late),
            )
        };
        let worked = |&(resting, card): &(u8, rested_frames::Card)| {
            card.mean_ms().map(|ms| format!("{ms:.2} ms with {} at rest ({} pictures)", names(resting), card.frames))
        };
        let worked: Vec<String> = card.iter().filter_map(worked).collect();
        let of_the_card = (!worked.is_empty()).then(|| format!("console pace: the card worked {}", worked.join(", ")));
        levers(PLACED.load(Acquire)).map(of_a_lever).chain(of_the_card).collect()
    }
}

fn far_sun_made(sun: far_sun::FarSun) {
    let now = Instant::now();
    let mut state = state();
    state.begins(now);
    let seen = Seen { on: on() >> FAR_SUN & 1 == 1, unsettled: false, wanted_now: !unsafe { sun.can_be_kept() } };
    let step = state.choose(FAR_SUN, now, seen);
    if step == Step::Rest {
        unsafe { sun.keep() };
    }
    state.far_sun = Some(step);
}

fn far_sun_drawn(sun: far_sun::FarSun, state: &mut State, now: Instant) -> Step {
    let holds = sun.holds();
    let step = match state.far_sun.take() {
        Some(Step::Rest) if state.beat.calm(now) => Step::Run(Why::Calm),
        Some(Step::Rest) if !holds => Step::Run(Why::Wanted),
        Some(step) => step,
        None => Step::Run(Why::Wanted),
    };
    sun.rests(step == Step::Rest);
    step
}

extern "system" fn update() {
    let original: extern "system" fn() = unsafe { std::mem::transmute(UPDATE_BODY.load(Acquire)) };
    let Some(&title) = TITLE.get() else { return original() };
    let now = Instant::now();
    let on = on();
    let mut state = state();
    state.begins(now);
    state.begun = false;
    let (cut, rays) = unsafe { (title.cut(), title.rays()) };
    state.beat.settles(now, cut, rays);
    let mut steps = NONE;
    steps[FAR_SUN] = far_sun::placed().map(|sun| far_sun_drawn(sun, &mut state, now));
    if let Some(probes) = probes::placed() {
        let on = on >> PROBES & 1 == 1;
        let look = on && state.beat.may_rest(now);
        let light = unsafe { state.light.changes(title, look) };
        let unsettled = light == Change::Whole || unsafe { probes.unsettled() };
        let wanted_now = light == Change::Lamp || unsafe { probes.wanted_now() };
        let step = state.choose(PROBES, now, Seen { on, unsettled, wanted_now });
        match step {
            Step::Rest => unsafe { probes.rest() },
            Step::Run(_) => unsafe { probes.run(original) },
        }
        steps[PROBES] = Some(step);
    } else {
        original();
    }
    let mut resting = 0;
    for (lever, step) in steps.into_iter().enumerate() {
        if let Some(step) = step {
            state.rules[lever].did(now, step);
            resting |= u8::from(step == Step::Rest) << lever;
        }
    }
    rested_frames::resting(resting, state.beat.turn(&steps));
    for line in state.told.picture(now, on, steps) {
        tracing::info!("{line}");
    }
}

fn asked(value: Option<&str>) -> u8 {
    let numbers = value.unwrap_or_default().split(',').filter_map(|number| number.trim().parse::<usize>().ok());
    numbers.filter(|number| (1..=LEVERS.len()).contains(number)).fold(0, |all, number| all | 1 << (number - 1))
}

unsafe fn place(base: usize, asked: u8) -> Result<Vec<String>, String> {
    unsafe { title_has(base, &KNOWN)? };
    unsafe { coroq_loader::detour(base + UPDATE, &UPDATE_ENTRY, &[], update as *const () as usize, &UPDATE_BODY) }
        .map_err(|e| format!("title+{UPDATE:#x}: {e}"))?;
    let mut refused = Vec::new();
    for lever in levers(asked) {
        match unsafe { (LEVERS[lever].place)(base) } {
            Ok(()) => _ = PLACED.fetch_or(1 << lever, Release),
            Err(why) => refused.push(format!("{} are made in every picture: {why}", LEVERS[lever].name)),
        }
    }
    let _ = TITLE.set(Title(base));
    Ok(refused)
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let value = std::env::var(SWITCH).ok();
    let asked = asked(value.as_deref());
    if asked == 0 {
        return;
    }
    let value = value.unwrap_or_default();
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("console pace: no site for this build: everything is made in every picture ({SWITCH}={value})");
        return;
    }
    match unsafe { place(base, asked) } {
        Ok(refused) => {
            refused.iter().for_each(|why| tracing::warn!("console pace: {why} ({SWITCH}={value})"));
            tracing::info!(
                "console pace: from one and a half times the console's pictures a second (30 with ray tracing, 60 without), \
                 these are made at least as often as on the console and rest in the pictures between: {} ({SWITCH}={value})",
                names(PLACED.load(Acquire))
            );
        }
        Err(why) => tracing::warn!("console pace: {why}: everything is made in every picture ({SWITCH}={value})"),
    }
}

#[cfg(test)]
mod tests;
