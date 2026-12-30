// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering::Acquire, Ordering::Release};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use coroq_hle::diag::{rested_frames, turns::Turns};
use coroq_hle::rested;

use super::title_has;

mod beat;
mod diffuse;
mod far_sun;
mod fog;
mod light;
mod probes;
mod reflections;
mod title;
mod view;
mod water;

use beat::{Beat, Pace, Rule, Seen, Step, Why};
use light::{Change, Light};
use title::{KNOWN, Title, UPDATE, UPDATE_ENTRY};
use view::View;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_CONSOLE_PACE";
const HALVED: &str = "half";
const HALF_SOONER: &str = "COROQ_REST_SOONER";
const FINER: &str = "COROQ_REST_FINER";
const TURNING: &str = "COROQ_REST_TURNING";
const TOLD_EVERY: Duration = Duration::from_secs(60);
const TOLD_EVERY_WHEN_ASKED: Duration = Duration::from_secs(10);
const MIXES_TOLD: usize = 8;

struct Lever {
    word: &'static str,
    name: &'static str,
    rank: u32,
    of_five: u32,
    unasked: bool,
    of_the_view: bool,
    place: unsafe fn(usize) -> Result<(), String>,
}

const PROBES: usize = 0;
const FAR_SUN: usize = 1;
const FOG: usize = 2;
const DIFFUSE: usize = 3;
const REFLECTIONS: usize = 4;
const WATER: usize = 5;
const LEVERS: [Lever; 6] = [
    Lever { word: "probes", name: "the light probes", rank: 0, of_five: 0, unasked: true, of_the_view: false, place: probes::place },
    Lever {
        word: "far-sun",
        name: "the sun's far shadows",
        rank: 1,
        of_five: 3,
        unasked: false,
        of_the_view: false,
        place: far_sun::place,
    },
    Lever { word: "fog", name: "the fog", rank: 4, of_five: 2, unasked: fog::UNASKED, of_the_view: false, place: fog::place },
    Lever {
        word: "diffuse",
        name: "the rays of the diffuse light",
        rank: 5,
        of_five: 1,
        unasked: diffuse::UNASKED,
        of_the_view: true,
        place: diffuse::place,
    },
    Lever {
        word: "reflections",
        name: "the rays of the reflections",
        rank: 7,
        of_five: 4,
        unasked: reflections::UNASKED,
        of_the_view: true,
        place: reflections::place,
    },
    Lever {
        word: "water",
        name: "the waves of the shallow water",
        rank: 0,
        of_five: 0,
        unasked: false,
        of_the_view: false,
        place: water::place,
    },
];
const NUMBERED: [usize; 2] = [PROBES, FAR_SUN];
const NONE: [Option<Step>; LEVERS.len()] = [None; LEVERS.len()];

const fn rules() -> [Rule; LEVERS.len()] {
    let mut rules = [const { Rule::of_rank(0) }; LEVERS.len()];
    let mut lever = 0;
    while lever < LEVERS.len() {
        rules[lever] = Rule::of_rank(LEVERS[lever].rank).of_five(LEVERS[lever].of_five);
        lever += 1;
    }
    rules[FOG] = Rule::of_rank(LEVERS[FOG].rank).of_five(LEVERS[FOG].of_five).in_quarters();
    rules
}

static UPDATE_BODY: AtomicUsize = AtomicUsize::new(0);
static TITLE: OnceLock<Title> = OnceLock::new();
static PLACED: AtomicU16 = AtomicU16::new(0);
static ON: Turns = Turns::of(SWITCH);
static SOONER: Turns = Turns::of(HALF_SOONER);
static FINER_ON: Turns = Turns::of(FINER);
static TURNING_ON: Turns = Turns::of(TURNING);
static STATE: Mutex<State> = Mutex::new(State::new());

struct State {
    begun: bool,
    beat: Beat,
    light: Light,
    view: View,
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
            view: View::new(),
            rules: rules(),
            far_sun: None,
            told: Told::new(),
        }
    }

    fn begins(&mut self, now: Instant) {
        if !std::mem::replace(&mut self.begun, true) {
            self.beat.halves_sooner(sooner_asked() && SOONER.on());
            self.beat.rests_finer(finer_asked() && FINER_ON.on());
            self.beat.begins(now);
        }
    }

    fn choose(&mut self, lever: usize, now: Instant, seen: Seen) -> Step {
        let rests_in_a_turn = turning_asked() >> lever & 1 == 1 && TURNING_ON.on();
        let waits = if rests_in_a_turn { self.view.jumps() } else { self.view.settles() };
        self.rules[lever].choose(now, &self.beat, Seen { turns: LEVERS[lever].of_the_view && waits, ..seen })
    }

    fn turn(&self, steps: &[Option<Step>]) -> Option<rested_frames::Turn> {
        let on = |step: &Option<Step>| step.is_some_and(|step| step != Step::Run(Why::Off));
        let aside = steps.iter().zip(&self.rules).any(|(step, rule)| on(step) && !rule.takes_the_turn_of(&self.beat));
        if aside { None } else { self.beat.turn(steps) }
    }
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn levers(which: u16) -> impl Iterator<Item = usize> + Clone {
    (0..LEVERS.len()).filter(move |lever| which >> lever & 1 == 1)
}

fn names(which: u16) -> String {
    let names: Vec<&str> = levers(which).map(|lever| LEVERS[lever].name).collect();
    if names.is_empty() { "nothing".to_owned() } else { names.join(", ") }
}

fn in_turn(placed: u16, turn: Option<u32>) -> u16 {
    match turn {
        None => placed,
        Some(turn) if turn % 2 == 1 || placed == 0 => 0,
        Some(turn) => levers(placed).cycle().nth((turn / 2) as usize % levers(placed).count()).map_or(0, |lever| 1 << lever),
    }
}

fn sooner_asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| !std::env::var(HALF_SOONER).is_ok_and(|value| value.trim() == "0"))
}

fn finer_asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| std::env::var(FINER).map_or_else(|_| FINER_ON.takes_turns(), |value| value.trim() == "1"))
}

fn turning(value: Option<&str>) -> u16 {
    let told = |word: &str| value.is_some_and(|value| value.split(',').any(|one| one.trim() == word));
    let rests = |lever: &usize| LEVERS[*lever].of_the_view && (told("1") || told(LEVERS[*lever].word));
    (0..LEVERS.len()).filter(rests).fold(0, |all, lever| all | 1 << lever)
}

fn turning_asked() -> u16 {
    static ASKED: OnceLock<u16> = OnceLock::new();
    let by_turns = || TURNING_ON.takes_turns().then(|| "1".to_owned());
    *ASKED.get_or_init(|| turning(std::env::var(TURNING).ok().or_else(by_turns).as_deref()))
}

fn leaves_the_hits() -> bool {
    std::env::var(rested::SHADES_SWITCH).is_ok_and(|value| value.trim() == "1")
}

fn own_turn(lever: usize) -> bool {
    static OWN: OnceLock<[Turns; LEVERS.len()]> = OnceLock::new();
    OWN.get_or_init(|| LEVERS.map(|lever| Turns::of(lever.word)))[lever].on()
}

fn those_in(which: u16, own_turn: impl Fn(usize) -> bool) -> u16 {
    levers(which).filter(|&lever| own_turn(lever)).fold(0, |all, lever| all | 1 << lever)
}

fn on() -> u16 {
    if ON.on() { those_in(in_turn(PLACED.load(Acquire), ON.turn()), own_turn) } else { 0 }
}

struct Told {
    every: Duration,
    since: Option<Instant>,
    on: u16,
    pictures: u32,
    ran: [[u32; 7]; LEVERS.len()],
    rested: [u32; LEVERS.len()],
    stood_for: f64,
    largest_share: f32,
}

impl Told {
    const fn new() -> Told {
        Told {
            every: TOLD_EVERY,
            since: None,
            on: 0,
            pictures: 0,
            ran: [[0; 7]; LEVERS.len()],
            rested: [0; LEVERS.len()],
            stood_for: 0.0,
            largest_share: 0.0,
        }
    }

    fn picture(&mut self, now: Instant, on: u16, steps: [Option<Step>; LEVERS.len()], (stood_for, share): (f64, f32)) -> Vec<String> {
        let since = *self.since.get_or_insert(now);
        let passed = now.saturating_duration_since(since);
        let mut lines = Vec::new();
        if passed >= self.every {
            lines = self.lines(passed.as_secs_f64(), &rested_frames::take());
            *self = Told { every: self.every, since: Some(now), on: self.on, ..Told::new() };
        }
        if std::mem::replace(&mut self.on, on) != on {
            lines.push(format!("console pace: kept to the console's pace from this picture on: {}", names(on)));
        }
        self.pictures += 1;
        self.stood_for += stood_for;
        self.largest_share = self.largest_share.max(share);
        for (lever, step) in steps.into_iter().enumerate() {
            match step {
                Some(Step::Run(why)) => self.ran[lever][why as usize] += 1,
                Some(Step::Rest) => self.rested[lever] += 1,
                None => {}
            }
        }
        lines
    }

    fn lines(&self, seconds: f64, card: &[(u16, rested_frames::Card)]) -> Vec<String> {
        let of_a_lever = |lever: usize| {
            let ran = self.ran[lever];
            let runs: u32 = ran.iter().sum();
            let of = |why: Why| ran[why as usize];
            let work = match lever {
                PROBES => {
                    let (stood_for, share) = (self.stood_for / seconds, self.largest_share);
                    format!(" with the work of {stood_for:.1} of the game's own runs (a run has {share:.2} budgets at most)")
                }
                _ => String::new(),
            };
            format!(
                "console pace: {} ran {:.1} times a second{work} in {:.1} pictures a second, and rested in {} of {} pictures \
                 (they ran at their turn {}, with the switch off {}, in the two seconds after a cut, a load or a change of the \
                 light {}, for a lamp or a change that could not wait {}, at a pace too slow to rest \
                 {}, after a long picture {}, while the view changed fast and in the fifteen after {})",
                LEVERS[lever].name,
                f64::from(runs) / seconds,
                f64::from(self.pictures) / seconds,
                self.rested[lever],
                self.rested[lever] + runs,
                of(Why::Due),
                of(Why::Off),
                of(Why::Calm),
                of(Why::Wanted),
                of(Why::Slow),
                of(Why::Late),
                of(Why::Turns),
            )
        };
        let worked = |(resting, card): (u16, rested_frames::Card)| {
            card.mean_ms().map(|ms| format!("{ms:.2} ms with {} at rest ({} pictures)", names(resting), card.frames))
        };
        let mut most = card.to_vec();
        most.sort_by_key(|&(resting, card)| (std::cmp::Reverse(card.frames), resting));
        let worked: Vec<String> = most.into_iter().take(MIXES_TOLD).filter_map(worked).collect();
        let of_the_card = (!worked.is_empty()).then(|| format!("console pace: the card worked {}", worked.join(", ")));
        levers(PLACED.load(Acquire)).map(of_a_lever).chain(of_the_card).collect()
    }
}

fn far_sun_made(sun: far_sun::FarSun) {
    let now = Instant::now();
    let mut state = state();
    state.begins(now);
    let seen = Seen { on: on() >> FAR_SUN & 1 == 1, unsettled: false, wanted_now: !unsafe { sun.can_be_kept() }, ..Seen::default() };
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
    unsafe { state.view.turns(title) };
    let (mut steps, mut work) = (NONE, (0.0, 0.0));
    steps[FAR_SUN] = far_sun::placed().map(|sun| far_sun_drawn(sun, &mut state, now));
    if fog::placed() {
        let seen = Seen { on: on >> FOG & 1 == 1 && fog::may_rest(), ..Seen::default() };
        let step = state.choose(FOG, now, seen);
        fog::goes(step, state.rules[FOG].rests_next(now, &state.beat));
        steps[FOG] = Some(step);
    }
    if let Some(probes) = probes::placed() {
        let on = on >> PROBES & 1 == 1;
        let look = on && state.beat.may_rest(now);
        let light = unsafe { state.light.changes(title, look) };
        let unsettled = light == Change::Whole || unsafe { probes.unsettled() };
        let wanted_now = light == Change::Lamp || unsafe { probes.wanted_now() };
        let step = state.choose(PROBES, now, Seen { on, unsettled, wanted_now, ..Seen::default() });
        work.0 = state.rules[PROBES].stands_for(now, &state.beat, step);
        match step {
            Step::Rest => unsafe { probes.rest() },
            Step::Run(_) => unsafe {
                work.1 = probes.looks_after(work.0);
                probes.run(original);
            },
        }
        steps[PROBES] = Some(step);
    } else {
        original();
    }
    if let Some(diffuse) = diffuse::placed() {
        let seen = Seen { on: on >> DIFFUSE & 1 == 1, unsettled: unsafe { diffuse.unsettled() }, ..Seen::default() };
        let step = state.choose(DIFFUSE, now, seen);
        unsafe { diffuse.picture(step == Step::Rest) };
        steps[DIFFUSE] = Some(step);
    }
    if let Some(reflections) = reflections::placed() {
        let seen = Seen { on: on >> REFLECTIONS & 1 == 1, unsettled: unsafe { reflections.unsettled() }, ..Seen::default() };
        let step = state.choose(REFLECTIONS, now, seen);
        unsafe { reflections.picture(step == Step::Rest) };
        steps[REFLECTIONS] = Some(step);
    }
    let mut resting = 0;
    for (lever, step) in steps.into_iter().enumerate() {
        if let Some(step) = step {
            state.rules[lever].did(now, step);
            resting |= u16::from(step == Step::Rest) << lever;
        }
    }
    rested_frames::resting(resting, state.turn(&steps));
    steps[WATER] = water::told(state.beat.calm(now));
    for line in state.told.picture(now, on, steps, work) {
        tracing::info!("{line}");
    }
    let every = state.told.every;
    if let Some(line) = state.beat.tells(now, every) {
        tracing::info!("{line}");
    }
}

fn lever_of(word: &str) -> Option<usize> {
    let numbered = word.parse::<usize>().ok().and_then(|number| NUMBERED.get(number.wrapping_sub(1)).copied());
    numbered.or_else(|| LEVERS.iter().position(|lever| lever.word == word))
}

fn unasked() -> u16 {
    (0..LEVERS.len()).filter(|&lever| LEVERS[lever].unasked).fold(0, |all, lever| all | 1 << lever)
}

fn asked(value: Option<&str>) -> (u16, Pace) {
    let Some(value) = value else { return (unasked(), Pace::Consoles) };
    let words = || value.split(',').map(str::trim);
    let pace = if words().any(|word| word == HALVED) { Pace::Halved } else { Pace::Consoles };
    (words().filter_map(lever_of).fold(0, |all, lever| all | 1 << lever), pace)
}

fn unknown(value: &str) -> Vec<&str> {
    let known = |word: &str| ["", "0", HALVED].contains(&word) || lever_of(word).is_some();
    value.split(',').map(str::trim).filter(|word| !known(word)).collect()
}

unsafe fn place(base: usize, asked: u16) -> Result<Vec<String>, String> {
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
    let unknown = unknown(value.as_deref().unwrap_or_default()).join(", ");
    if !unknown.is_empty() {
        let words = LEVERS.map(|lever| lever.word).join(", ");
        tracing::warn!("console pace: {SWITCH} does not know {unknown}: its words are {words} and {HALVED}");
    }
    let (asked, pace) = asked(value.as_deref());
    if asked == 0 {
        return;
    }
    let known = blake3_hex.eq_ignore_ascii_case(IMAGE);
    if !known && value.is_none() {
        return;
    }
    let switch = value.as_ref().map_or_else(|| format!("by default, {SWITCH}=0 for never"), |value| format!("{SWITCH}={value}"));
    if !known {
        tracing::warn!("console pace: no site for this build: everything is made in every picture ({switch})");
        return;
    }
    if value.is_some() {
        state().told.every = TOLD_EVERY_WHEN_ASKED;
    }
    match unsafe { place(base, asked) } {
        Ok(refused) => {
            refused.iter().for_each(|why| tracing::warn!("console pace: {why} ({switch})"));
            state().beat.keeps_to(pace);
            if leaves_the_hits() {
                rested::SHADES.asks();
                tracing::info!(
                    "console pace: while the light or the mirrors rest, the launches that shade what their rays hit are left out ({}=1)",
                    rested::SHADES_SWITCH
                );
            }
            let when = match pace {
                Pace::Consoles if sooner_asked() => {
                    "from eight sevenths of the console's pictures a second (30 with ray tracing, 60 without), these are made \
                     as often as on the console and rest in the pictures between, one picture in two from 28 runs for 30 of \
                     the console on and down to 27 (COROQ_REST_SOONER=0: from 30 on)"
                }
                Pace::Consoles => {
                    "from eight sevenths of the console's pictures a second (30 with ray tracing, 60 without), these are made \
                     as often as on the console and rest in the pictures between"
                }
                Pace::Halved => {
                    "from twenty of the game's pictures a second, these are made in one picture of two, or less often where the \
                     console's pace allows it, and a run looks after the light probes of up to two"
                }
            };
            tracing::info!("console pace: {when}: {} ({switch})", names(PLACED.load(Acquire)));
            if turning_asked() != 0 {
                tracing::info!("console pace: while the view changes fast, these rest as well: {} ({TURNING})", names(turning_asked()));
            }
            if finer_asked() {
                tracing::info!(
                    "console pace: under 56 pictures a second with ray tracing, 112 without, the least share of them that leaves \
                     28 runs for 30 of the console, kept down to 27, two pictures in five among them ({FINER}=1)"
                );
            }
        }
        Err(why) => tracing::warn!("console pace: {why}: everything is made in every picture ({switch})"),
    }
}

#[cfg(test)]
mod tests;
