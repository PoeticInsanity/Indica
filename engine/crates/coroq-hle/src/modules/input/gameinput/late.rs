// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_game::hooks::{GuestFunction, NativeActions};
use coroq_gpu::diag::turns::Turns;

use super::driving::Title;
use super::native::table::{self, MOST, StickAxis};
use super::native::values::{VIEW, further};
use super::prompts::Hands;
use super::{PadState, fresh, harness, hook_stop, lock, native, now, prompts, script, sticks, truekeys};

const SWITCH: &str = "COROQ_STICK_LATE";
const MOST_WAIT: Duration = Duration::from_micros(300);
const MOST_AGE_US: u64 = 16_000;
const LEFT: usize = 0;
const RIGHT: usize = 1;

type Sticks = [[f32; 2]; 2];
type DeadZone = unsafe extern "win64" fn(*mut f32, *mut f32, f32, f32, f32, f32);
type Look = unsafe extern "win64" fn(usize, usize, usize);

struct Placed {
    dead_zone: DeadZone,
    looks: [Look; 2],
    layout: NativeActions,
    first_axis: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Polled {
    sticks: Sticks,
    at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Taken {
    step: u64,
    at: Option<u64>,
    zone: [f32; 2],
    made: [f32; 2],
}

struct Readings {
    newest: Option<Polled>,
    taken: [Option<Taken>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Moved {
    was: Sticks,
    now: Sticks,
}

struct Counts {
    steps: u64,
    moved: u64,
    given: u64,
    kept: u64,
    fresher_us: u64,
    most_us: u64,
    waited_us: u64,
    none_newer: u64,
    not_ours: u64,
}

static ON: Turns = Turns::of(SWITCH);
static PLACED: OnceLock<Placed> = OnceLock::new();
static READINGS: Mutex<Readings> = Mutex::new(Readings::NONE);
static AGAIN: Mutex<(Option<u64>, Option<Moved>)> = Mutex::new((None, None));
static PASSES: [AtomicBool; MOST] = [const { AtomicBool::new(false) }; MOST];
static COUNTS: Mutex<Counts> = Mutex::new(Counts::NONE);

thread_local! {
    static LOOKING: Cell<Option<Moved>> = const { Cell::new(None) };
}

impl Readings {
    const NONE: Readings = Readings { newest: None, taken: [None; 2] };

    fn polled(&mut self, pad: Option<&PadState>, at: u64) {
        self.newest =
            pad.map(|pad| Polled { sticks: [[pad.left_x, -pad.left_y], [pad.right_x, -pad.right_y]], at });
    }

    fn taken(&mut self, stick: usize, step: u64, read: [f32; 2], zone: [f32; 2], made: [f32; 2]) {
        let at = self.newest.filter(|newest| newest.sticks[stick] == read).map(|newest| newest.at);
        let kept = &mut self.taken[stick];
        if at.is_some() || kept.is_none_or(|kept| kept.step != step) {
            *kept = Some(Taken { step, at, zone, made });
        }
    }

    fn taken_in(&self, step: u64) -> Option<[Taken; 2]> {
        let [Some(left), Some(right)] = self.taken else { return None };
        (left.step == step && right.step == step).then_some([left, right])
    }

    fn newer_than(&self, read_at: u64, now: u64) -> Option<Polled> {
        self.newest.filter(|newest| newest.at > read_at && now.saturating_sub(newest.at) <= MOST_AGE_US)
    }
}

impl Moved {
    fn through(self, axes: &[StickAxis], own: f32, passes: &AtomicBool) -> Option<f32> {
        let furthest = |sticks: Sticks| axes.iter().map(|axis| axis.of(sticks)).reduce(further);
        if furthest(self.was)? != own {
            return None;
        }
        if own.fract() != 0.0 {
            passes.store(true, Relaxed);
        } else if !passes.load(Relaxed) {
            return None;
        }
        furthest(self.now)
    }
}

impl Counts {
    const NONE: Counts = Counts {
        steps: 0,
        moved: 0,
        given: 0,
        kept: 0,
        fresher_us: 0,
        most_us: 0,
        waited_us: 0,
        none_newer: 0,
        not_ours: 0,
    };

    fn line(&self) -> Option<String> {
        if self.steps + self.none_newer + self.not_ours == 0 {
            return None;
        }
        let ms = |us: u64| us as f64 / 1e3;
        let mean = |us: u64| ms(us) / self.steps.max(1) as f64;
        Some(format!(
            "read again as the camera moved in {} steps: {:.1} ms fresher on average, {:.1} at most, {:.2} ms waited; \
             it had moved in {}, where the camera took {} values from it and kept {}; {} steps without a newer reading \
             in time, {} with a stick that is not this pad's",
            self.steps,
            mean(self.fresher_us),
            ms(self.most_us),
            mean(self.waited_us),
            self.moved,
            self.given,
            self.kept,
            self.none_newer,
            self.not_ours,
        ))
    }
}

pub(super) fn line() {
    let counts = std::mem::replace(&mut *lock(&COUNTS), Counts::NONE);
    if let Some(line) = counts.line() {
        tracing::info!("late stick: {line}");
    }
}

pub(super) fn polled(pad: Option<&PadState>, now: u64) {
    if PLACED.get().is_some() {
        lock(&READINGS).polled(pad, now);
    }
}

unsafe extern "win64" fn taken<const STICK: usize>(
    out_x: *mut f32,
    out_y: *mut f32,
    x: f32,
    y: f32,
    inner: f32,
    outer: f32,
) {
    let Some(placed) = PLACED.get() else { hook_stop::unplaced("late stick") };
    unsafe { (placed.dead_zone)(out_x, out_y, x, y, inner, outer) };
    let made = unsafe { [out_x.read(), out_y.read()] };
    if let Some(step) = native::tick_now() {
        lock(&READINGS).taken(STICK, step, [x, y], [inner, outer], made);
    }
}

unsafe extern "win64" fn looked<const SITE: usize>(mapper: usize, out: usize, third: usize) {
    let Some(placed) = PLACED.get() else { hook_stop::unplaced("late stick") };
    LOOKING.set(read_again(placed));
    unsafe { (placed.looks[SITE])(mapper, out, third) };
    LOOKING.set(None);
}

fn in_play() -> bool {
    ON.on() && fresh::POLLING.load(Relaxed) && prompts::hands() == Hands::Pad && sticks::gameplay()
}

fn read_again(placed: &Placed) -> Option<Moved> {
    let step = native::tick_now()?;
    let mut again = lock(&AGAIN);
    if again.0 != Some(step) {
        let taken = lock(&READINGS).taken_in(step)?;
        *again = (Some(step), in_play().then(|| late(placed, taken)).flatten());
    }
    again.1
}

fn late(placed: &Placed, taken: [Taken; 2]) -> Option<Moved> {
    let [Some(left), Some(right)] = taken.map(|taken| taken.at) else {
        lock(&COUNTS).not_ours += 1;
        return None;
    };
    let _zone = coroq_telemetry::zone!("input: the stick read again as the camera moves");
    let (read_at, began) = (left.max(right), Instant::now());
    fresh::FRESH.ask(MOST_WAIT, MOST_WAIT);
    let waited = began.elapsed();
    let newer = lock(&READINGS).newer_than(read_at, now());
    let mut counts = lock(&COUNTS);
    let Some(newer) = newer else {
        counts.none_newer += 1;
        return None;
    };
    let zoned = |stick: usize| {
        let ([x, y], [inner, outer]) = (newer.sticks[stick], taken[stick].zone);
        let (mut out_x, mut out_y) = (0.0, 0.0);
        unsafe { (placed.dead_zone)(&mut out_x, &mut out_y, x, y, inner, outer) };
        [out_x, out_y]
    };
    let moved = Moved { was: taken.map(|taken| taken.made), now: [zoned(LEFT), zoned(RIGHT)] };
    let moved = (moved.was != moved.now).then_some(moved);
    let fresher = newer.at - read_at;
    counts.steps += 1;
    counts.moved += u64::from(moved.is_some());
    counts.fresher_us += fresher;
    counts.most_us = counts.most_us.max(fresher);
    counts.waited_us += waited.as_micros() as u64;
    moved
}

pub(super) fn instead(state: u64, own: f32) -> f32 {
    let Some(placed) = PLACED.get() else { return own };
    let Some(moved) = LOOKING.get() else { return own };
    let Some(index) = VIEW.index_of_state(state) else { return own };
    let action = state - placed.layout.state_at as u64;
    let axes = table::stick_axes(&Title, action, index as u16, &placed.layout, placed.first_axis);
    if axes.is_empty() {
        return own;
    }
    let given = moved.through(&axes, own, &PASSES[index]);
    let mut counts = lock(&COUNTS);
    counts.given += u64::from(given.is_some());
    counts.kept += u64::from(given.is_none());
    given.unwrap_or(own)
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn refused() -> Option<&'static str> {
    if truekeys::in_charge() {
        Some("TrueKeys sets the title's actions")
    } else if harness::real_input_kept() || script::plays() {
        Some("a scenario drives the title")
    } else if !native::readers_replaced() {
        Some("the title keeps its own action readers")
    } else {
        None
    }
}

unsafe fn place(blake3_hex: &str, base: usize) -> Result<(), String> {
    let hooks = coroq_game::hooks::find_build_hooks(blake3_hex);
    let (Some(l), Some(layout)) = (hooks.and_then(|h| h.late_sticks), hooks.and_then(|h| h.native_actions)) else {
        return Err("not known for this build".into());
    };
    let looks = l.looks.map(|(_, look)| look);
    let calls = [
        (l.taken[LEFT], taken::<LEFT> as *const () as usize),
        (l.taken[RIGHT], taken::<RIGHT> as *const () as usize),
        (l.looks[0].0, looked::<0> as *const () as usize),
        (l.looks[1].0, looked::<1> as *const () as usize),
    ];
    let functions = [l.dead_zone, looks[0], looks[1]];
    let mut known = calls.iter().map(|(call, _)| (call.rva, &call.bytes[..])).chain(functions.map(|f| (f.rva, f.entry)));
    let other = |&(rva, bytes): &(usize, &[u8])| {
        unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) != bytes }
    };
    if let Some((rva, _)) = known.find(other) {
        return Err(format!("the code at title+{rva:#x} is not this build's"));
    }
    let look = |f: GuestFunction| unsafe { std::mem::transmute::<usize, Look>(base + f.rva) };
    let placed = Placed {
        dead_zone: unsafe { std::mem::transmute::<usize, DeadZone>(base + l.dead_zone.rva) },
        looks: looks.map(look),
        layout,
        first_axis: l.first_source,
    };
    if PLACED.set(placed).is_err() {
        return Err("already placed".into());
    }
    for (call, hook) in calls {
        unsafe { coroq_loader::call_site(base + call.rva, &call.bytes, hook) }
            .map_err(|e| format!("title+{:#x}: {e}", call.rva))?;
    }
    Ok(())
}

pub(super) fn install(blake3_hex: &str, base: usize) {
    if !asked(std::env::var(SWITCH).ok().as_deref()) {
        return;
    }
    let placed = match refused() {
        Some(why) => Err(why.to_owned()),
        None => unsafe { place(blake3_hex, base) },
    };
    match placed {
        Ok(()) => tracing::info!(
            "late stick: with a controller in hand, the sticks are read once more in each update as the camera moves, for \
             the camera alone; buttons, triggers and what else reads the sticks keep the reading of the update's start \
             ({SWITCH}=1)"
        ),
        Err(why) => tracing::warn!(
            "late stick: {why}: the camera turns with the sticks as read at the start of the update ({SWITCH}=1)"
        ),
    }
}

#[cfg(test)]
mod tests;
