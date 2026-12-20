// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ported from the community fix by sov87
//! (<https://github.com/sov87/larp-weather-fix>, commit 4a675df,
//! GPL-3.0-or-later), whose own patch targets `larp-dilih` `rel/1.2.2`, with
//! the scripted-weather, mission/preset and weather-mutex follow-ups of
//! larp-more-better v0.7.0 (GPL-3.0-or-later); the
//! hooks here are rebased onto this tree's build table.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_game::hooks::{GuestFunction, PatchedLoad};
use coroq_game::weather::{ScheduleFix, TitleWeather};

const SWITCH: &str = "COROQ_WEATHER_FIX";

const MAX_WEATHER_TYPES: usize = 256;
const MAX_SUBSEASONS: usize = 8;

const POST_MISSION_GRACE_SEC: f32 = 15.0;
const POST_SAVE_GRACE_SEC: f32 = 30.0;
const FREEROAM_TIMEOUT_SEC: f32 = 120.0;
const RECENT_WINDOW: Duration = Duration::from_secs(600);
const CLOCK_RUNNING_WINDOW: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
struct Globals {
    story_cond_slots: usize,
    story_cond_table_ptr: usize,
    script_mutex: usize,
    weather_mutex: usize,
    atmos_preset_mgr_ptr: usize,
    on_mission_flag: usize,
    clock_paused_flag: usize,
    clock: usize,
    frame_dt: usize,
    clock_time_scale: usize,
    day_offset: usize,
    time_offset: usize,
    over_type_idx: usize,
    over_dur_ms: usize,
    over_rem_ms: usize,
    release_dur: usize,
    persist_after_over: usize,
    release_pending: usize,
    hold_until_epoch_sec: usize,
    force_type_idx: usize,
    freeze_weather: usize,
    script_trans_prev: usize,
    script_trans_next: usize,
    override_type_idx: usize,
    transition_frac: usize,
    day_patterns_ptr: usize,
    day_patterns_count: usize,
    weather_sets_ptr: usize,
    weather_set_count: usize,
    active_cycle_idx: usize,
    active_season_idx: usize,
}

#[derive(Clone, Copy)]
struct Calls {
    lock_mutex: usize,
    unlock_mutex: usize,
    condition_is_active: usize,
    get_ms_per_game_min: usize,
    eval_dynamic_at_date: usize,
    set_weather_cycle_season: usize,
    clear_forced_weather: usize,
    start_overtime_weather: usize,
    find_segment_end_time: usize,
    find_segment_start_time: usize,
    get_time_scale_for_tod: usize,
    frac_day_to_hms: usize,
    diff_seconds: usize,
    add_seconds: usize,
    add_days: usize,
    epoch_seconds: usize,
    days_since_year: usize,
}

struct At {
    g: Globals,
    c: Calls,
    story_stages: [(u32, u32, u32); 5],
}

impl At {
    fn new(base: usize, t: &TitleWeather, s: &ScheduleFix) -> At {
        let g = &s.globals;
        let c = &s.calls;
        At {
            g: Globals {
                story_cond_slots: base + g.story_cond_slots,
                story_cond_table_ptr: base + g.story_cond_table_ptr,
                script_mutex: base + g.script_mutex,
                weather_mutex: base + g.weather_mutex,
                atmos_preset_mgr_ptr: base + g.atmos_preset_mgr_ptr,
                on_mission_flag: base + g.on_mission_flag,
                clock_paused_flag: base + g.clock_paused_flag,
                clock: base + t.clock,
                frame_dt: base + g.frame_dt,
                clock_time_scale: base + g.clock_time_scale,
                day_offset: base + g.day_offset,
                time_offset: base + g.time_offset,
                over_type_idx: base + t.timed_target,
                over_dur_ms: base + g.over_dur_ms,
                over_rem_ms: base + g.over_rem_ms,
                release_dur: base + g.release_dur,
                persist_after_over: base + g.persist_after_over,
                release_pending: base + g.release_pending,
                hold_until_epoch_sec: base + t.hold_until,
                force_type_idx: base + t.forced,
                freeze_weather: base + t.frozen,
                script_trans_prev: base + t.scripted,
                script_trans_next: base + t.scripted + 4,
                override_type_idx: base + g.override_type_idx,
                transition_frac: base + g.transition_frac,
                day_patterns_ptr: base + g.day_patterns_ptr,
                day_patterns_count: base + g.day_patterns_count,
                weather_sets_ptr: base + g.weather_sets_ptr,
                weather_set_count: base + g.weather_set_count,
                active_cycle_idx: base + g.active_cycle_idx,
                active_season_idx: base + g.active_season_idx,
            },
            c: Calls {
                lock_mutex: base + c.lock_mutex,
                unlock_mutex: base + c.unlock_mutex,
                condition_is_active: base + c.condition_is_active,
                get_ms_per_game_min: base + c.get_ms_per_game_min,
                eval_dynamic_at_date: base + c.eval_dynamic_at_date,
                set_weather_cycle_season: base + c.set_weather_cycle_season,
                clear_forced_weather: base + t.drop_forced.rva,
                start_overtime_weather: base + c.start_overtime_weather,
                find_segment_end_time: base + c.find_segment_end_time,
                find_segment_start_time: base + c.find_segment_start_time,
                get_time_scale_for_tod: base + c.get_time_scale_for_tod,
                frac_day_to_hms: base + c.frac_day_to_hms,
                diff_seconds: base + c.diff_seconds,
                add_seconds: base + c.add_seconds,
                add_days: base + c.add_days,
                epoch_seconds: base + c.epoch_seconds,
                days_since_year: base + c.days_since_year,
            },
            story_stages: s.story_stages,
        }
    }
}

static AT: OnceLock<At> = OnceLock::new();

pub(super) fn installed() -> bool {
    AT.get().is_some()
}

fn at() -> &'static At {
    AT.get().expect("weather schedule hooks installed before the title runs")
}

static ORIG_CLEAR_WEATHER_PERSIST: AtomicUsize = AtomicUsize::new(0);
static ORIG_RESET_WEATHER_OVERRIDES: AtomicUsize = AtomicUsize::new(0);
static ORIG_FIND_WEATHER_IN_SEASON: AtomicUsize = AtomicUsize::new(0);
static ORIG_HANDOFF_TO_DYNAMIC: AtomicUsize = AtomicUsize::new(0);
static ORIG_EVAL_OFFSET_HOURS: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_PREV_DAY_PATTERN: AtomicUsize = AtomicUsize::new(0);
static ORIG_UPDATE_OVERTIME: AtomicUsize = AtomicUsize::new(0);
static ORIG_WEATHER_CLOCK_SAVE: AtomicUsize = AtomicUsize::new(0);
static ORIG_WEATHER_CLOCK_LOAD: AtomicUsize = AtomicUsize::new(0);

struct RuntimeSeasonMap {
    b_to_a: [i16; MAX_WEATHER_TYPES],
    a_to_b: [[i16; MAX_SUBSEASONS]; MAX_WEATHER_TYPES],
    in_schedule: [bool; MAX_WEATHER_TYPES],
    any_populated: bool,
}

impl RuntimeSeasonMap {
    fn is_scripted_only_weather(&self, type_idx: i32) -> bool {
        if !self.any_populated || type_idx < 0 {
            return false;
        }
        let idx = type_idx as usize;
        idx < MAX_WEATHER_TYPES && !self.in_schedule[idx]
    }
}

static SEASON_MAP: OnceLock<RuntimeSeasonMap> = OnceLock::new();

static DAY0_WRAPS_FIXED: AtomicU32 = AtomicU32::new(0);

static PENDING_SEASON_SYNC: AtomicBool = AtomicBool::new(true);
static EXPLICIT_OVER_CLEAR: AtomicI32 = AtomicI32::new(-1);

struct WatchdogState {
    last_story_rank: i32,
    prev_on_mission: u8,
    prev_active_presets: u32,
    mission_ended_at: Option<Instant>,
    last_save_at: Option<Instant>,
    last_clock_sec_key: i32,
    last_clock_adv_at: Option<Instant>,
    last_tick_at: Option<Instant>,
    lock_accum_sec: f32,
    tracked_lock_type: i32,
    tracked_frozen: u8,
}

impl Default for WatchdogState {
    fn default() -> Self {
        Self {
            last_story_rank: -2,
            prev_on_mission: 0,
            prev_active_presets: 0,
            mission_ended_at: None,
            last_save_at: None,
            last_clock_sec_key: -1,
            last_clock_adv_at: None,
            last_tick_at: None,
            lock_accum_sec: 0.0,
            tracked_lock_type: -2,
            tracked_frozen: 0,
        }
    }
}

static WATCHDOG: OnceLock<Mutex<WatchdogState>> = OnceLock::new();

fn watchdog() -> &'static Mutex<WatchdogState> {
    WATCHDOG.get_or_init(|| Mutex::new(WatchdogState::default()))
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DateTime {
    _weekday: i32,
    day: i32,
    month: i32,
    year: i32,
    hour: i32,
    minute: i32,
    second: i32,
    ms: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SeasonDayState {
    cycle_idx: u32,
    season_idx: u32,
    day_idx: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WeatherEvalOut {
    _prev_type: u32,
    next_type: u32,
    interp: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CycleEntry {
    hash: u32,
    day_of_year: i32,
    days: *const u32,
    count: u16,
    _capacity: u16,
    _pad: [u8; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SetEntry {
    hash: u32,
    _pad0: u32,
    cycles: *const CycleEntry,
    count: u16,
    _capacity: u16,
    _pad1: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DayPattern {
    _header: [u8; 16],
    arr_a: *const u32,
    count_a: u16,
    _cap_a: u16,
    _pad_a: u32,
    arr_b: *const u32,
    count_b: u16,
    _cap_b: u16,
    _pad_b: u32,
    cum_times: *const f32,
    count_t: u16,
    _cap_t: u16,
    _pad_t: u32,
    _tail: [u8; 16],
}

const _: () = assert!(std::mem::size_of::<DateTime>() == 32);
const _: () = assert!(std::mem::size_of::<CycleEntry>() == 40);
const _: () = assert!(std::mem::size_of::<SetEntry>() == 24);
const _: () = assert!(std::mem::size_of::<DayPattern>() == 80);

unsafe fn get<T: Copy>(addr: usize) -> T {
    unsafe { (addr as *const T).read_unaligned() }
}

unsafe fn put<T>(addr: usize, value: T) {
    unsafe { (addr as *mut T).write_unaligned(value) }
}

impl At {
    unsafe fn lock_mutex(&self) {
        let f: extern "system" fn(usize) = unsafe { std::mem::transmute(self.c.lock_mutex) };
        f(self.g.script_mutex);
    }

    unsafe fn unlock_mutex(&self) {
        let f: extern "system" fn(usize) = unsafe { std::mem::transmute(self.c.unlock_mutex) };
        f(self.g.script_mutex);
    }

    unsafe fn lock_weather_mutex(&self) {
        let f: extern "system" fn(usize) = unsafe { std::mem::transmute(self.c.lock_mutex) };
        f(self.g.weather_mutex);
    }

    unsafe fn unlock_weather_mutex(&self) {
        let f: extern "system" fn(usize) = unsafe { std::mem::transmute(self.c.unlock_mutex) };
        f(self.g.weather_mutex);
    }

    unsafe fn condition_is_active(&self, hash: u32) -> bool {
        let f: extern "system" fn(u32) -> u8 = unsafe { std::mem::transmute(self.c.condition_is_active) };
        f(hash) != 0
    }

    unsafe fn get_ms_per_game_min(&self) -> i32 {
        let f: extern "system" fn() -> i32 = unsafe { std::mem::transmute(self.c.get_ms_per_game_min) };
        f()
    }

    unsafe fn eval_dynamic_at_date(&self, dt: *mut DateTime, sd: *mut SeasonDayState, out: *mut WeatherEvalOut) {
        let f: extern "system" fn(*mut DateTime, *mut SeasonDayState, *mut WeatherEvalOut) -> u64 =
            unsafe { std::mem::transmute(self.c.eval_dynamic_at_date) };
        f(dt, sd, out);
    }

    unsafe fn set_weather_cycle_season(&self, cycle_hash: u32, season_hash: u32) {
        let f: extern "system" fn(u32, u32) = unsafe { std::mem::transmute(self.c.set_weather_cycle_season) };
        f(cycle_hash, season_hash);
    }

    unsafe fn clear_forced_weather(&self) {
        let f: extern "system" fn() -> u64 = unsafe { std::mem::transmute(self.c.clear_forced_weather) };
        f();
    }

    unsafe fn start_overtime_weather(&self, type_idx: u32, dur_sec: f32, persist_after: u8) {
        let f: extern "system" fn(u32, f32, u8) = unsafe { std::mem::transmute(self.c.start_overtime_weather) };
        f(type_idx, dur_sec, persist_after);
    }

    unsafe fn find_segment_end_time(&self, state: *const SeasonDayState, frac_day: f32) -> f32 {
        let f: extern "system" fn(*const SeasonDayState, f32) -> f32 =
            unsafe { std::mem::transmute(self.c.find_segment_end_time) };
        f(state, frac_day)
    }

    unsafe fn find_segment_start_time(&self, state: *const SeasonDayState, frac_day: f32) -> f32 {
        let f: extern "system" fn(*const SeasonDayState, f32) -> f32 =
            unsafe { std::mem::transmute(self.c.find_segment_start_time) };
        f(state, frac_day)
    }

    unsafe fn get_time_scale_for_tod(&self, frac_day: f32) -> f32 {
        let f: extern "system" fn(f32) -> f32 = unsafe { std::mem::transmute(self.c.get_time_scale_for_tod) };
        f(frac_day)
    }

    unsafe fn frac_day_to_hms(&self, frac_day: f32, h: *mut u32, m: *mut u32, s: *mut u32) {
        let f: extern "system" fn(f32, *mut u32, *mut u32, *mut u32) =
            unsafe { std::mem::transmute(self.c.frac_day_to_hms) };
        f(frac_day, h, m, s);
    }

    unsafe fn diff_seconds(&self, a: *const DateTime, b: *const DateTime) -> i32 {
        let f: extern "system" fn(*const DateTime, *const DateTime) -> i32 =
            unsafe { std::mem::transmute(self.c.diff_seconds) };
        f(a, b)
    }

    unsafe fn add_seconds(&self, dt: *mut DateTime, seconds: i32) {
        let f: extern "system" fn(*mut DateTime, i32) -> u64 = unsafe { std::mem::transmute(self.c.add_seconds) };
        f(dt, seconds);
    }

    unsafe fn add_days(&self, dt: *mut DateTime, days: i32) {
        let f: extern "system" fn(*mut DateTime, i32) -> u64 = unsafe { std::mem::transmute(self.c.add_days) };
        f(dt, days);
    }

    unsafe fn epoch_seconds(&self, dt: *const DateTime, epoch_year: u32) -> i32 {
        let f: extern "system" fn(*const DateTime, u32) -> i32 = unsafe { std::mem::transmute(self.c.epoch_seconds) };
        f(dt, epoch_year)
    }

    unsafe fn days_since_year(&self, dt: *const DateTime, epoch_year: u32) -> i32 {
        let f: extern "system" fn(*const DateTime, u32) -> i32 =
            unsafe { std::mem::transmute(self.c.days_since_year) };
        f(dt, epoch_year)
    }
}

fn time_of_day_fraction(dt: &DateTime) -> f32 {
    let h = dt.hour as f32 + (dt.minute as f32) / 60.0 + (dt.second as f32) / 3600.0 + (dt.ms as f32) / 3_600_000.0;
    h / 24.0
}

fn clock_is_valid(c: &DateTime) -> bool {
    (1970..2600).contains(&c.year)
        && (0..12).contains(&c.month)
        && (1..=31).contains(&c.day)
        && (0..24).contains(&c.hour)
        && (0..60).contains(&c.minute)
        && (0..60).contains(&c.second)
}

unsafe fn weather_tables_ready(t: &At) -> bool {
    let g = &t.g;
    let set_count = unsafe { get::<u16>(g.weather_set_count) };
    let pat_count = unsafe { get::<u16>(g.day_patterns_count) };
    let sets = unsafe { get::<*const SetEntry>(g.weather_sets_ptr) };
    let pats = unsafe { get::<*const DayPattern>(g.day_patterns_ptr) };
    if set_count < 4 || pat_count == 0 || sets.is_null() || pats.is_null() {
        return false;
    }
    let ci = unsafe { get::<u32>(g.active_cycle_idx) };
    let si = unsafe { get::<u32>(g.active_season_idx) };
    if ci >= u32::from(set_count) {
        return false;
    }
    let set = unsafe { *sets.add(ci as usize) };
    if set.cycles.is_null() || si >= u32::from(set.count) {
        return false;
    }
    let cyc = unsafe { *set.cycles.add(si as usize) };
    !cyc.days.is_null() && cyc.count > 0
}

unsafe fn get_active_preset_count(t: &At) -> u32 {
    let mgr = unsafe { get::<usize>(t.g.atmos_preset_mgr_ptr) };
    if mgr == 0 {
        return 0;
    }
    unsafe { get::<u32>(mgr + 4) }
}

unsafe fn ensure_season_map(t: &At) -> &'static RuntimeSeasonMap {
    SEASON_MAP.get_or_init(|| {
        let mut map = RuntimeSeasonMap {
            b_to_a: [-1; MAX_WEATHER_TYPES],
            a_to_b: [[-1; MAX_SUBSEASONS]; MAX_WEATHER_TYPES],
            in_schedule: [false; MAX_WEATHER_TYPES],
            any_populated: false,
        };
        let g = &t.g;
        let set_count = unsafe { get::<u16>(g.weather_set_count) }.min(4);
        let pat_count = usize::from(unsafe { get::<u16>(g.day_patterns_count) });
        let sets = unsafe { get::<*const SetEntry>(g.weather_sets_ptr) };
        let pats = unsafe { get::<*const DayPattern>(g.day_patterns_ptr) };
        if sets.is_null() || pats.is_null() || pat_count == 0 {
            return map;
        }
        for ci in 0..usize::from(set_count) {
            let set = unsafe { *sets.add(ci) };
            if set.cycles.is_null() {
                continue;
            }
            let sub_count = usize::from(set.count).min(2);
            for si in 0..sub_count {
                let rank = ci * 2 + si;
                if rank >= MAX_SUBSEASONS {
                    continue;
                }
                let cyc = unsafe { *set.cycles.add(si) };
                if cyc.days.is_null() {
                    continue;
                }
                for d in 0..usize::from(cyc.count) {
                    let pat_idx = unsafe { *cyc.days.add(d) } as usize;
                    if pat_idx >= pat_count {
                        continue;
                    }
                    let pat = unsafe { *pats.add(pat_idx) };
                    if !pat.arr_a.is_null() {
                        for j in 0..usize::from(pat.count_a) {
                            let a = unsafe { *pat.arr_a.add(j) } as usize;
                            if a < MAX_WEATHER_TYPES {
                                map.in_schedule[a] = true;
                                map.any_populated = true;
                            }
                        }
                    }
                    if !pat.arr_b.is_null() {
                        for j in 0..usize::from(pat.count_b) {
                            let b = unsafe { *pat.arr_b.add(j) } as usize;
                            if b < MAX_WEATHER_TYPES {
                                map.in_schedule[b] = true;
                                map.any_populated = true;
                            }
                        }
                    }
                    if pat.arr_a.is_null() || pat.arr_b.is_null() {
                        continue;
                    }
                    let n = usize::from(pat.count_a.min(pat.count_b));
                    for j in 0..n {
                        let a = unsafe { *pat.arr_a.add(j) } as usize;
                        let b = unsafe { *pat.arr_b.add(j) } as usize;
                        if a < MAX_WEATHER_TYPES && b < MAX_WEATHER_TYPES {
                            if map.b_to_a[b] < 0 {
                                map.b_to_a[b] = a as i16;
                            }
                            if map.a_to_b[a][rank] < 0 {
                                map.a_to_b[a][rank] = b as i16;
                            }
                        }
                    }
                }
            }
        }
        map
    })
}

unsafe fn is_scripted_only_weather(t: &At, type_idx: i32) -> bool {
    if type_idx < 0 || !unsafe { weather_tables_ready(t) } {
        return false;
    }
    unsafe { ensure_season_map(t) }.is_scripted_only_weather(type_idx)
}

#[inline]
fn is_mission_or_preset_active(on_mission: u8, active_presets: u32) -> bool {
    on_mission != 0 || active_presets > 0
}

#[inline]
fn overtime_will_complete(over_rem_ms: f32, dur_ms: f32, dt: f32) -> bool {
    let next_rem = over_rem_ms - 1000.0 * dt;
    let ratio = next_rem / dur_ms;
    let interp = if ratio < 0.0 { 1.0 } else { 1.0 - ratio.min(1.0) };
    interp >= 1.0
}

#[inline]
fn should_preserve_overtime_as_persist(
    on_mission: u8,
    active_presets: u32,
    rel_pending: u8,
    pers_before: u8,
    over_type: i32,
    is_scripted_only: bool,
    explicitly_cleared: bool,
) -> bool {
    rel_pending == 0
        && pers_before == 0
        && over_type >= 0
        && !explicitly_cleared
        && (is_mission_or_preset_active(on_mission, active_presets) || is_scripted_only)
}

#[inline]
fn should_fallback_unmapped_handoff(
    allow_fallback: u8,
    force: i32,
    over: i32,
    on_mission: u8,
    active_presets: u32,
    is_scripted_only: bool,
) -> bool {
    allow_fallback == 0
        && force >= 0
        && over == -1
        && !is_mission_or_preset_active(on_mission, active_presets)
        && !is_scripted_only
}

#[inline]
fn should_reset_overrides_run(on_mission: u8, active_presets: u32) -> bool {
    !is_mission_or_preset_active(on_mission, active_presets)
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn should_sync_season(
    cur_ci: u32,
    override_type: i32,
    on_mission: u8,
    active_presets: u32,
    force_type: i32,
    frozen: u8,
    over_type: i32,
    script_trans_active: bool,
) -> bool {
    cur_ci < 4
        && override_type < 0
        && !is_mission_or_preset_active(on_mission, active_presets)
        && force_type < 0
        && frozen == 0
        && over_type == -1
        && !script_trans_active
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn watchdog_policy(
    cur_ci: u32,
    on_mission: u8,
    active_presets: u32,
    release_in_flight: bool,
    script_trans_active: bool,
    force_type: i32,
    frozen: u8,
    is_scripted_only_lock: bool,
    recent_mission: bool,
    recent_save: bool,
) -> Option<(f32, &'static str)> {
    let has_lock = force_type >= 0 || frozen != 0;
    if !has_lock
        || cur_ci >= 4
        || is_mission_or_preset_active(on_mission, active_presets)
        || release_in_flight
        || script_trans_active
    {
        return None;
    }
    if is_scripted_only_lock && !recent_mission {
        return None;
    }
    if recent_mission {
        Some((POST_MISSION_GRACE_SEC, "post-mission grace elapsed"))
    } else if recent_save {
        Some((POST_SAVE_GRACE_SEC, "post-save grace elapsed"))
    } else {
        Some((FREEROAM_TIMEOUT_SEC, "free-roam timeout elapsed"))
    }
}

unsafe fn find_in_season_array_a(t: &At, type_idx: i32, out_day_off: *mut i32, out_time_off: *mut f32) -> bool {
    if type_idx < 0 || out_day_off.is_null() || out_time_off.is_null() || !unsafe { weather_tables_ready(t) } {
        return false;
    }
    let g = &t.g;
    let ci = unsafe { get::<u32>(g.active_cycle_idx) } as usize;
    let si = unsafe { get::<u32>(g.active_season_idx) } as usize;
    let sets = unsafe { get::<*const SetEntry>(g.weather_sets_ptr) };
    let pats = unsafe { get::<*const DayPattern>(g.day_patterns_ptr) };
    let pat_count = usize::from(unsafe { get::<u16>(g.day_patterns_count) });
    let cyc = unsafe { *(*sets.add(ci)).cycles.add(si) };
    let num_days = u32::from(cyc.count);
    if num_days == 0 {
        return false;
    }

    let clk = unsafe { get::<DateTime>(g.clock) };
    if !clock_is_valid(&clk) {
        return false;
    }
    let raw_days = unsafe { t.days_since_year(&clk, 1970) }.max(0);
    let base_idx = (raw_days as u32) % num_days;
    let cur_frac = time_of_day_fraction(&clk);

    for d in 0..num_days {
        let idx = ((base_idx + d) % num_days) as usize;
        let pat_idx = unsafe { *cyc.days.add(idx) } as usize;
        if pat_idx >= pat_count {
            continue;
        }
        let pat = unsafe { *pats.add(pat_idx) };
        if pat.arr_a.is_null() || pat.cum_times.is_null() || pat.count_a == 0 || pat.count_t < pat.count_a {
            continue;
        }
        let mut found = false;
        let mut best_time = 0.0f32;
        let mut best_dist = 2.0f32;
        for j in 0..usize::from(pat.count_a) {
            if unsafe { *pat.arr_a.add(j) } as i32 == type_idx {
                let frac = unsafe { *pat.cum_times.add(j) };
                let dist = (frac - cur_frac).abs();
                if dist < best_dist {
                    best_dist = dist;
                    best_time = frac;
                    found = true;
                }
            }
        }
        if found {
            let mut diff = best_time - cur_frac;
            if diff.abs() < 0.01 {
                diff = 0.0;
            }
            unsafe {
                *out_day_off = d as i32;
                *out_time_off = diff;
            }
            return true;
        }
    }
    false
}

unsafe fn query_story_min_rank(t: &At) -> i32 {
    let g = &t.g;
    let slots = unsafe { get::<u32>(g.story_cond_slots) };
    let table = unsafe { get::<usize>(g.story_cond_table_ptr) };
    if slots == 0 || table == 0 {
        return 0;
    }
    for &(cond_hash, ci, si) in &t.story_stages {
        if unsafe { t.condition_is_active(cond_hash) } {
            return (ci * 2 + si) as i32;
        }
    }
    0
}

extern "system" fn hook_find_weather_in_season(type_idx: i32, out_day_off: *mut i32, out_time_off: *mut f32) -> u8 {
    let t = at();
    let orig: extern "system" fn(i32, *mut i32, *mut f32) -> u8 =
        unsafe { std::mem::transmute(ORIG_FIND_WEATHER_IN_SEASON.load(Ordering::Acquire)) };
    let mut ok = orig(type_idx, out_day_off, out_time_off);

    unsafe {
        if ok == 0 && weather_tables_ready(t) {
            let g = &t.g;
            let ci = get::<u32>(g.active_cycle_idx) as usize;
            let si = get::<u32>(g.active_season_idx) as usize;
            let rank = ci * 2 + si;

            if find_in_season_array_a(t, type_idx, out_day_off, out_time_off) {
                ok = 1;
                tracing::debug!("weather: matched type #{type_idx} via active subseason arr_a (cycle={ci}, sub={si})");
            }

            if ok == 0 && type_idx >= 0 && (type_idx as usize) < MAX_WEATHER_TYPES && rank < MAX_SUBSEASONS {
                let map = ensure_season_map(t);
                let mut candidate = i32::from(map.a_to_b[type_idx as usize][rank]);
                if candidate < 0 {
                    let canon = map.b_to_a[type_idx as usize];
                    if canon >= 0 && (canon as usize) < MAX_WEATHER_TYPES {
                        candidate = i32::from(map.a_to_b[canon as usize][rank]);
                        if candidate < 0 && find_in_season_array_a(t, i32::from(canon), out_day_off, out_time_off) {
                            ok = 1;
                            tracing::debug!(
                                "weather: remapped type #{type_idx} via canonical #{canon} in arr_a (cycle={ci}, sub={si})"
                            );
                        }
                    }
                }
                if ok == 0 && candidate >= 0 && candidate != type_idx {
                    ok = orig(candidate, out_day_off, out_time_off);
                    if ok != 0 {
                        tracing::debug!("weather: remapped type #{type_idx} -> #{candidate} (cycle={ci}, sub={si})");
                    }
                }
            }
        }

        if ok != 0 && !out_day_off.is_null() && !out_time_off.is_null() && weather_tables_ready(t) {
            let g = &t.g;
            let ci = get::<u32>(g.active_cycle_idx) as usize;
            let si = get::<u32>(g.active_season_idx) as usize;
            let sets = get::<*const SetEntry>(g.weather_sets_ptr);
            let num_days = i32::from((*(*sets.add(ci)).cycles.add(si)).count);
            if num_days > 0 {
                let mut day_off = *out_day_off;
                while day_off < 0 {
                    day_off += num_days;
                }
                let clk = get::<DateTime>(g.clock);
                let raw_days = t.days_since_year(&clk, 1970);
                if raw_days + day_off <= 0 && *out_time_off < 0.0 {
                    day_off += num_days;
                }
                *out_day_off = day_off;
            }
        }
    }
    ok
}

extern "system" fn hook_handoff_to_dynamic(type_idx: i32, allow_fallback: u8) {
    let t = at();
    let orig: extern "system" fn(i32, u8) = unsafe { std::mem::transmute(ORIG_HANDOFF_TO_DYNAMIC.load(Ordering::Acquire)) };
    orig(type_idx, allow_fallback);

    unsafe {
        let g = &t.g;
        let force = get::<i32>(g.force_type_idx);
        let over = get::<i32>(g.over_type_idx);
        let on_mission = get::<u8>(g.on_mission_flag);
        let active_presets = get_active_preset_count(t);
        let scripted_only = is_scripted_only_weather(t, type_idx) || is_scripted_only_weather(t, force);
        if should_fallback_unmapped_handoff(allow_fallback, force, over, on_mission, active_presets, scripted_only) {
            tracing::debug!("weather: unmapped handoff for type #{type_idx}, falling back to dynamic");
            orig(type_idx, 1);
            if get::<i32>(g.force_type_idx) >= 0 && get::<i32>(g.over_type_idx) == -1 {
                t.clear_forced_weather();
            }
        }
    }
}

extern "system" fn hook_clear_weather_persist() {
    let t = at();
    unsafe {
        let g = &t.g;
        let force = get::<i32>(g.force_type_idx);
        let over = get::<i32>(g.over_type_idx);
        let pers_after = get::<u8>(g.persist_after_over);
        if over != -1 {
            EXPLICIT_OVER_CLEAR.store(over, Ordering::Release);
        }
        if force < 0 && over != -1 && pers_after == 1 {
            put::<u8>(g.persist_after_over, 0);
            tracing::debug!("weather: cleared mid-overtime persist flag for type #{over}");
        }
    }
    let orig: extern "system" fn() = unsafe { std::mem::transmute(ORIG_CLEAR_WEATHER_PERSIST.load(Ordering::Acquire)) };
    orig();
}

extern "system" fn hook_reset_weather_overrides(ctx: usize) -> i64 {
    let t = at();
    let orig: extern "system" fn(usize) -> i64 =
        unsafe { std::mem::transmute(ORIG_RESET_WEATHER_OVERRIDES.load(Ordering::Acquire)) };
    let ret = orig(ctx);
    if ctx == 0 {
        return ret;
    }

    unsafe {
        let arg_count = get::<i32>(ctx + 16);
        if arg_count < 0 {
            return ret;
        }
        t.lock_mutex();
        let g = &t.g;
        let on_mission = get::<u8>(g.on_mission_flag);
        let active_presets = get_active_preset_count(t);
        if should_reset_overrides_run(on_mission, active_presets) {
            let force = get::<i32>(g.force_type_idx);
            let over = get::<i32>(g.over_type_idx);
            let freeze = get::<u8>(g.freeze_weather);
            let pers_after = get::<u8>(g.persist_after_over);
            if force >= 0 || freeze != 0 || (over != -1 && pers_after == 1) {
                put::<u8>(g.freeze_weather, 0);
                if over != -1 && pers_after == 1 {
                    put::<u8>(g.persist_after_over, 0);
                }
                hook_clear_weather_persist();
                if get::<i32>(g.force_type_idx) >= 0 && get::<i32>(g.over_type_idx) == -1 {
                    t.clear_forced_weather();
                }
                tracing::debug!("weather: _RESET_WEATHER_OVERRIDES cleared residual lock/freeze");
            }
        }
        t.unlock_mutex();
    }
    ret
}

extern "system" fn hook_get_prev_day_pattern(state: *const SeasonDayState) -> usize {
    let t = at();
    let orig: extern "system" fn(*const SeasonDayState) -> usize =
        unsafe { std::mem::transmute(ORIG_GET_PREV_DAY_PATTERN.load(Ordering::Acquire)) };
    if state.is_null() || !unsafe { weather_tables_ready(t) } {
        return orig(state);
    }

    unsafe {
        let g = &t.g;
        let s = *state;
        let set_count = get::<u16>(g.weather_set_count);
        if s.cycle_idx >= u32::from(set_count) {
            return orig(state);
        }
        let sets = get::<*const SetEntry>(g.weather_sets_ptr);
        let set = *sets.add(s.cycle_idx as usize);
        if set.cycles.is_null() || s.season_idx >= u32::from(set.count) {
            return orig(state);
        }
        let cyc = *set.cycles.add(s.season_idx as usize);
        let num_days = u32::from(cyc.count);
        if cyc.days.is_null() || num_days == 0 {
            return orig(state);
        }

        if s.day_idx == 0 {
            let n = DAY0_WRAPS_FIXED.fetch_add(1, Ordering::Relaxed) + 1;
            if n == 1 || n.is_power_of_two() {
                tracing::debug!("weather: day-0 previous-day wraparound prevented ({n}x)");
            }
        }
        let prev_idx = (s.day_idx + num_days - 1) % num_days;
        let pat_idx = *cyc.days.add(prev_idx as usize) as usize;
        let pat_count = usize::from(get::<u16>(g.day_patterns_count));
        if pat_idx >= pat_count {
            return orig(state);
        }
        let pat_base = get::<usize>(g.day_patterns_ptr);
        pat_base + pat_idx * std::mem::size_of::<DayPattern>()
    }
}

extern "system" fn hook_eval_offset_hours(hours_ahead: f32, out: *mut WeatherEvalOut) {
    let t = at();
    let time_off_hours = unsafe { get::<f32>(t.g.time_offset) } * 24.0;
    let orig: extern "system" fn(f32, *mut WeatherEvalOut) =
        unsafe { std::mem::transmute(ORIG_EVAL_OFFSET_HOURS.load(Ordering::Acquire)) };
    orig(hours_ahead + time_off_hours, out);
}

extern "system" fn hook_update_overtime(allow_complete: u8) -> u8 {
    let t = at();
    let orig: extern "system" fn(u8) -> u8 = unsafe { std::mem::transmute(ORIG_UPDATE_OVERTIME.load(Ordering::Acquire)) };

    unsafe {
        let g = &t.g;
        let over_before = get::<i32>(g.over_type_idx);
        if over_before == -1 {
            EXPLICIT_OVER_CLEAR.store(-1, Ordering::Release);
            return 0;
        }
        let saved_clear = EXPLICIT_OVER_CLEAR.load(Ordering::Acquire);
        if saved_clear != -1 && saved_clear != over_before {
            EXPLICIT_OVER_CLEAR.store(-1, Ordering::Release);
        }

        let mut dur_ms = get::<f32>(g.over_dur_ms);
        if !(dur_ms > 0.0) {
            dur_ms = 1.0;
            put::<f32>(g.over_dur_ms, dur_ms);
            put::<f32>(g.over_rem_ms, 0.0);
        }

        let pers_before = get::<u8>(g.persist_after_over);
        let rel_pending_before = get::<u8>(g.release_pending);
        let dt = get::<f32>(g.frame_dt);
        let rem_before = get::<f32>(g.over_rem_ms);

        if allow_complete == 0 || rel_pending_before != 1 {
            let on_mission = get::<u8>(g.on_mission_flag);
            let active_presets = get_active_preset_count(t);
            let scripted_only = is_scripted_only_weather(t, over_before);
            let explicitly_cleared = EXPLICIT_OVER_CLEAR.load(Ordering::Acquire) == over_before;

            let promoted_persist = allow_complete != 0
                && overtime_will_complete(rem_before, dur_ms, dt)
                && should_preserve_overtime_as_persist(
                    on_mission,
                    active_presets,
                    rel_pending_before,
                    pers_before,
                    over_before,
                    scripted_only,
                    explicitly_cleared,
                );
            if promoted_persist {
                put::<u8>(g.persist_after_over, 1);
            }

            let done = orig(allow_complete);
            if done != 0 {
                EXPLICIT_OVER_CLEAR.store(-1, Ordering::Release);
                if promoted_persist {
                    tracing::debug!("weather: preserved scripted/mission overtime type #{over_before} as persistent");
                }
            } else if promoted_persist {
                put::<u8>(g.persist_after_over, 0);
            }

            if done != 0 && !promoted_persist && allow_complete != 0 && rel_pending_before == 0 && pers_before == 0 {
                let force_after = get::<i32>(g.force_type_idx);
                let over_after = get::<i32>(g.over_type_idx);
                let scripted_after = scripted_only || is_scripted_only_weather(t, force_after);
                if should_fallback_unmapped_handoff(0, force_after, over_after, on_mission, active_presets, scripted_after)
                {
                    let handoff: extern "system" fn(i32, u8) =
                        std::mem::transmute(ORIG_HANDOFF_TO_DYNAMIC.load(Ordering::Acquire));
                    handoff(over_before, 1);
                    if get::<i32>(g.force_type_idx) >= 0 && get::<i32>(g.over_type_idx) == -1 {
                        t.clear_forced_weather();
                    }
                    tracing::debug!("weather: released unmapped overtime handoff for type #{over_before}");
                }
            }
            return done;
        }

        if !overtime_will_complete(rem_before, dur_ms, dt) {
            return orig(allow_complete);
        }

        let rel_dur = get::<f32>(g.release_dur);
        put::<u8>(g.release_pending, 0);
        let done = orig(allow_complete);
        if done == 0 {
            put::<u8>(g.release_pending, 1);
            return 0;
        }
        EXPLICIT_OVER_CLEAR.store(-1, Ordering::Release);

        let cur_clock = get::<DateTime>(g.clock);
        if !clock_is_valid(&cur_clock) {
            return 1;
        }

        let mut ms_per_min = t.get_ms_per_game_min();
        if ms_per_min <= 0 {
            ms_per_min = 5000;
        }
        let base_game_sec = (rel_dur * 60_000.0) / (ms_per_min as f32);
        let mut cur_scale = get::<f32>(g.clock_time_scale);
        if cur_scale <= 0.0 {
            cur_scale = 1.0;
        }

        let day_off = get::<i32>(g.day_offset);
        let time_off = get::<f32>(g.time_offset);
        let time_off_sec = (time_off * 86_400.0) as i32;

        let mut probe = cur_clock;
        t.add_seconds(&mut probe, (cur_scale * base_game_sec) as i32);
        let future_scale = t.get_time_scale_for_tod(time_of_day_fraction(&probe));
        if future_scale > cur_scale {
            probe = cur_clock;
            t.add_seconds(&mut probe, (future_scale * base_game_sec) as i32);
        }

        t.add_seconds(&mut probe, time_off_sec);
        let mut probe_copy = probe;
        let mut sd_state = SeasonDayState::default();
        let mut eval_out = WeatherEvalOut::default();
        t.eval_dynamic_at_date(&mut probe_copy, &mut sd_state, &mut eval_out);

        t.start_overtime_weather(eval_out.next_type, rel_dur, 0);
        put::<u8>(g.release_pending, 0);
        put::<i32>(g.hold_until_epoch_sec, 0);

        if eval_out.interp < 1.0 {
            let shifted_frac = time_of_day_fraction(&probe_copy);
            let seg_end = t.find_segment_end_time(&sd_state, shifted_frac);
            let seg_start = t.find_segment_start_time(&sd_state, shifted_frac);
            let trans_frac = get::<f32>(g.transition_frac);
            let hold_frac = (seg_start + trans_frac * (seg_end - seg_start)).clamp(0.0, 0.9999);

            let (mut h, mut m, mut s) = (0u32, 0u32, 0u32);
            t.frac_day_to_hms(hold_frac, &mut h, &mut m, &mut s);

            let mut shifted_now = cur_clock;
            t.add_days(&mut shifted_now, day_off);
            t.add_seconds(&mut shifted_now, time_off_sec);

            let mut hold_date = shifted_now;
            hold_date.hour = h.min(23) as i32;
            hold_date.minute = m.min(59) as i32;
            hold_date.second = s.min(59) as i32;
            hold_date.ms = 0;

            if t.diff_seconds(&shifted_now, &hold_date) < 0 {
                t.add_days(&mut hold_date, 1);
            }
            put::<i32>(g.hold_until_epoch_sec, t.epoch_seconds(&hold_date, 1970));
        }

        tracing::debug!(
            "weather: synced Stage-2 release -> type #{} (rel={rel_dur:.0}s, hold={})",
            eval_out.next_type,
            get::<i32>(g.hold_until_epoch_sec)
        );
    }
    1
}

extern "system" fn hook_weather_clock_save(save_buf: usize) -> i64 {
    let orig: extern "system" fn(usize) -> i64 =
        unsafe { std::mem::transmute(ORIG_WEATHER_CLOCK_SAVE.load(Ordering::Acquire)) };
    let ret = orig(save_buf);
    if let Ok(mut wd) = watchdog().lock() {
        wd.last_save_at = Some(Instant::now());
    }
    ret
}

extern "system" fn hook_weather_clock_load(save_buf: usize) -> u64 {
    let orig: extern "system" fn(usize) -> u64 =
        unsafe { std::mem::transmute(ORIG_WEATHER_CLOCK_LOAD.load(Ordering::Acquire)) };
    let ret = orig(save_buf);
    PENDING_SEASON_SYNC.store(true, Ordering::Release);
    EXPLICIT_OVER_CLEAR.store(-1, Ordering::Release);
    if let Ok(mut wd) = watchdog().lock() {
        wd.lock_accum_sec = 0.0;
        wd.mission_ended_at = None;
    }
    ret
}

unsafe fn release_weather_lock_on_game_thread(t: &At, reason: &str) {
    unsafe {
        t.lock_mutex();
        let g = &t.g;
        let old_force = get::<i32>(g.force_type_idx);
        let old_freeze = get::<u8>(g.freeze_weather);

        put::<u8>(g.freeze_weather, 0);
        put::<i32>(g.override_type_idx, -1);
        put::<u8>(g.release_pending, 0);
        if get::<i32>(g.over_type_idx) != -1 && get::<u8>(g.persist_after_over) == 1 {
            put::<u8>(g.persist_after_over, 0);
        }
        if get::<i32>(g.force_type_idx) >= 0 {
            hook_clear_weather_persist();
            if get::<i32>(g.force_type_idx) >= 0 && get::<i32>(g.over_type_idx) == -1 {
                t.clear_forced_weather();
            }
        }
        t.unlock_mutex();
        tracing::info!("weather: released orphaned lock (force=#{old_force}, frozen={old_freeze}): {reason}");
    }
}

unsafe fn sync_season_on_game_thread(t: &At, target_rank: i32) {
    if !(0..MAX_SUBSEASONS as i32).contains(&target_rank) {
        return;
    }
    let dst_ci = (target_rank as usize) / 2;
    let dst_si = (target_rank as usize) % 2;
    unsafe {
        let g = &t.g;
        let set_count = usize::from(get::<u16>(g.weather_set_count));
        let sets = get::<*const SetEntry>(g.weather_sets_ptr);
        if sets.is_null() || dst_ci >= set_count {
            return;
        }
        let set = *sets.add(dst_ci);
        if set.cycles.is_null() || dst_si >= usize::from(set.count) {
            return;
        }
        let cyc = *set.cycles.add(dst_si);
        let cur_ci = get::<u32>(g.active_cycle_idx);
        let cur_si = get::<u32>(g.active_season_idx);

        t.lock_weather_mutex();
        t.set_weather_cycle_season(set.hash, cyc.hash);
        t.unlock_weather_mutex();
        tracing::info!("weather: synced season ({cur_ci}, {cur_si}) -> ({dst_ci}, {dst_si}) (DOY {})", cyc.day_of_year);
    }
}

pub(super) unsafe fn before_update() {
    let Some(t) = AT.get() else {
        return;
    };
    unsafe {
        let g = &t.g;
        let hold = get::<i32>(g.hold_until_epoch_sec);
        if hold > 0 {
            let clk = get::<DateTime>(g.clock);
            if clock_is_valid(&clk) {
                let mut shifted = clk;
                let day_off = get::<i32>(g.day_offset);
                let time_off = get::<f32>(g.time_offset);
                t.add_days(&mut shifted, day_off);
                t.add_seconds(&mut shifted, (time_off * 86_400.0) as i32);
                let now_sec = i64::from(t.epoch_seconds(&shifted, 1970));
                let hold64 = i64::from(hold);
                if hold64 < now_sec || hold64 > now_sec + 86_400 {
                    put::<i32>(g.hold_until_epoch_sec, 0);
                    tracing::debug!("weather: cleared stale/mismatched hold timer ({:+}h)", (hold64 - now_sec) / 3600);
                }
            }
        }
    }
}

pub(super) unsafe fn after_update() {
    let Some(t) = AT.get() else {
        return;
    };
    unsafe {
        if !weather_tables_ready(t) {
            return;
        }
        let g = &t.g;
        let clk = get::<DateTime>(g.clock);
        if !clock_is_valid(&clk) {
            return;
        }

        let _ = ensure_season_map(t);

        let now = Instant::now();
        let on_mission = get::<u8>(g.on_mission_flag);
        let active_presets = get_active_preset_count(t);
        let clock_paused = get::<u8>(g.clock_paused_flag);
        let force_type = get::<i32>(g.force_type_idx);
        let over_type = get::<i32>(g.over_type_idx);
        let pers_after = get::<u8>(g.persist_after_over);
        let rel_pending = get::<u8>(g.release_pending);
        let frozen = get::<u8>(g.freeze_weather);
        let override_type = get::<i32>(g.override_type_idx);
        let script_prev = get::<i32>(g.script_trans_prev);
        let script_next = get::<i32>(g.script_trans_next);
        let cur_ci = get::<u32>(g.active_cycle_idx);
        let cur_si = get::<u32>(g.active_season_idx);
        let cur_rank = (cur_ci * 2 + cur_si) as i32;
        let story_min_rank = query_story_min_rank(t);
        let is_scripted_only_lock = force_type >= 0 && is_scripted_only_weather(t, force_type);

        let release_in_flight = rel_pending != 0 || (over_type != -1 && pers_after == 0);
        let script_trans_active = script_prev != -1 && script_next != -1;

        let mut release_reason: Option<&'static str> = None;
        let mut sync_target: Option<i32> = None;

        if let Ok(mut wd) = watchdog().lock() {
            let elapsed_sec = wd
                .last_tick_at
                .map(|prev| now.saturating_duration_since(prev).as_secs_f32().min(0.25))
                .unwrap_or(0.0);
            wd.last_tick_at = Some(now);

            let sec_key = clk.hour * 3600 + clk.minute * 60 + clk.second;
            if sec_key != wd.last_clock_sec_key {
                wd.last_clock_sec_key = sec_key;
                wd.last_clock_adv_at = Some(now);
            }
            let clock_running = clock_paused == 0
                && wd.last_clock_adv_at.is_some_and(|t0| now.saturating_duration_since(t0) < CLOCK_RUNNING_WINDOW);

            if (wd.prev_on_mission != 0 && on_mission == 0) || (wd.prev_active_presets > 0 && active_presets == 0) {
                wd.mission_ended_at = Some(now);
                wd.lock_accum_sec = 0.0;
            }
            wd.prev_on_mission = on_mission;
            wd.prev_active_presets = active_presets;

            if story_min_rank != wd.last_story_rank {
                if wd.last_story_rank >= 0 && story_min_rank > wd.last_story_rank {
                    PENDING_SEASON_SYNC.store(true, Ordering::Release);
                }
                wd.last_story_rank = story_min_rank;
            }

            if PENDING_SEASON_SYNC.load(Ordering::Acquire) {
                if cur_ci < 4 && story_min_rank <= cur_rank {
                    PENDING_SEASON_SYNC.store(false, Ordering::Release);
                } else if should_sync_season(
                    cur_ci,
                    override_type,
                    on_mission,
                    active_presets,
                    force_type,
                    frozen,
                    over_type,
                    script_trans_active,
                ) {
                    PENDING_SEASON_SYNC.store(false, Ordering::Release);
                    sync_target = Some(story_min_rank);
                }
            }

            let recent_mission = wd.mission_ended_at.is_some_and(|t0| now.saturating_duration_since(t0) < RECENT_WINDOW);
            let recent_save = wd.last_save_at.is_some_and(|t0| now.saturating_duration_since(t0) < RECENT_WINDOW);
            if let Some((target_sec, why)) = watchdog_policy(
                cur_ci,
                on_mission,
                active_presets,
                release_in_flight,
                script_trans_active,
                force_type,
                frozen,
                is_scripted_only_lock,
                recent_mission,
                recent_save,
            ) {
                if force_type != wd.tracked_lock_type || frozen != wd.tracked_frozen {
                    wd.tracked_lock_type = force_type;
                    wd.tracked_frozen = frozen;
                    wd.lock_accum_sec = 0.0;
                }
                if clock_running {
                    wd.lock_accum_sec += elapsed_sec;
                    if wd.lock_accum_sec >= target_sec {
                        wd.lock_accum_sec = 0.0;
                        wd.tracked_lock_type = -2;
                        wd.tracked_frozen = 0;
                        wd.mission_ended_at = None;
                        release_reason = Some(why);
                    }
                }
            } else {
                wd.lock_accum_sec = 0.0;
                wd.tracked_lock_type = -2;
                wd.tracked_frozen = 0;
            }
        }

        if let Some(target_rank) = sync_target {
            sync_season_on_game_thread(t, target_rank);
        }
        if let Some(why) = release_reason {
            release_weather_lock_on_game_thread(t, why);
        }
    }
}

fn parse_enabled(value: Option<&str>) -> bool {
    match value.map(str::trim) {
        None | Some("") => true,
        Some(v) => !matches!(v.to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"),
    }
}

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| parse_enabled(std::env::var(SWITCH).ok().as_deref()))
}

pub(super) fn verified(base: usize, t: &TitleWeather, s: &ScheduleFix) -> bool {
    for (name, rva, want) in s.sites(t) {
        let got = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, want.len()) };
        if got != want {
            tracing::warn!(
                "weather: title+{rva:#x} ({name}) is not the shape this table has for this build; \
                 the schedule fix is left out"
            );
            return false;
        }
    }
    true
}

type Detour<'a> = (&'static str, GuestFunction, usize, &'a AtomicUsize);

fn install_all_atomic<FPatch, FDetour, FRestore>(
    patch: PatchedLoad,
    base: usize,
    detours: &[Detour<'_>],
    mut apply_patch: FPatch,
    mut apply_detour: FDetour,
    mut restore_bytes: FRestore,
) -> Result<usize, String>
where
    FPatch: FnMut(usize, &[u8], &[u8]) -> Result<(), String>,
    FDetour: FnMut(usize, &[u8], &[usize], usize, &AtomicUsize) -> Result<(), String>,
    FRestore: FnMut(usize, &[u8]),
{
    apply_patch(base + patch.rva, patch.old, patch.new)
        .map_err(|e| format!("overtime persist patch at title+{:#x} failed: {e}", patch.rva))?;

    let mut placed: Vec<(usize, &'static [u8], &AtomicUsize)> = Vec::with_capacity(detours.len());
    for &(name, f, hook, original) in detours {
        if let Err(e) = apply_detour(base + f.rva, f.entry, f.rip_relative, hook, original) {
            for (addr, bytes, tramp) in placed.into_iter().rev() {
                restore_bytes(addr, bytes);
                tramp.store(0, Ordering::Release);
            }
            restore_bytes(base + patch.rva, patch.old);
            return Err(format!("{name} at title+{:#x} not detoured: {e}; every schedule hook rolled back", f.rva));
        }
        placed.push((base + f.rva, f.entry, original));
    }

    Ok(1 + placed.len())
}

unsafe fn restore_code_bytes(target: usize, orig: &[u8]) {
    let mut current = vec![0u8; orig.len()];
    unsafe { std::ptr::copy_nonoverlapping(target as *const u8, current.as_mut_ptr(), orig.len()) };
    if current != orig
        && let Err(e) = unsafe { coroq_loader::patch(target, &current, orig) }
    {
        tracing::error!("weather: rollback at {target:#x} failed: {e}");
    }
}

pub(super) fn install(
    base: usize,
    t: &TitleWeather,
    s: &ScheduleFix,
    update_hook: usize,
    update_original: &'static AtomicUsize,
) -> bool {
    let detours: [Detour<'static>; 10] = [
        (
            "clear_weather_persist",
            t.drop_persistent,
            hook_clear_weather_persist as *const () as usize,
            &ORIG_CLEAR_WEATHER_PERSIST,
        ),
        (
            "reset_weather_overrides",
            s.reset_weather_overrides,
            hook_reset_weather_overrides as *const () as usize,
            &ORIG_RESET_WEATHER_OVERRIDES,
        ),
        (
            "find_weather_in_season",
            s.find_weather_in_season,
            hook_find_weather_in_season as *const () as usize,
            &ORIG_FIND_WEATHER_IN_SEASON,
        ),
        (
            "handoff_to_dynamic",
            s.handoff_to_dynamic,
            hook_handoff_to_dynamic as *const () as usize,
            &ORIG_HANDOFF_TO_DYNAMIC,
        ),
        (
            "eval_offset_hours",
            s.eval_offset_hours,
            hook_eval_offset_hours as *const () as usize,
            &ORIG_EVAL_OFFSET_HOURS,
        ),
        (
            "get_prev_day_pattern",
            s.get_prev_day_pattern,
            hook_get_prev_day_pattern as *const () as usize,
            &ORIG_GET_PREV_DAY_PATTERN,
        ),
        ("update_dynamic", t.update, update_hook, update_original),
        (
            "update_overtime",
            s.update_overtime,
            hook_update_overtime as *const () as usize,
            &ORIG_UPDATE_OVERTIME,
        ),
        (
            "weather_clock_save",
            s.weather_clock_save,
            hook_weather_clock_save as *const () as usize,
            &ORIG_WEATHER_CLOCK_SAVE,
        ),
        (
            "weather_clock_load",
            s.weather_clock_load,
            hook_weather_clock_load as *const () as usize,
            &ORIG_WEATHER_CLOCK_LOAD,
        ),
    ];
    if AT.get().is_some() {
        tracing::warn!("weather: the schedule fix was placed before: not placed again");
        return false;
    }
    let at = At::new(base, t, s);
    match install_all_atomic(
        s.overtime_persist_patch,
        base,
        &detours,
        |addr, old, new| unsafe { coroq_loader::patch(addr, old, new) }.map_err(|e| e.to_string()),
        |addr, entry, rip_rel, hook, orig| {
            unsafe { coroq_loader::detour(addr, entry, rip_rel, hook, orig) }.map_err(|e| e.to_string())
        },
        |addr, orig| unsafe { restore_code_bytes(addr, orig) },
    ) {
        Ok(placed) => {
            let _ = AT.set(at);
            tracing::info!(
                "weather: schedule fix placed ({placed}/11 sites): seasonal weather and its transitions follow the \
                 schedule, scripted, mission and preset weather keep their hold ({SWITCH}=0 turns it off)"
            );
            true
        }
        Err(why) => {
            tracing::warn!("weather: {why}; the schedule fix is left out");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AT, AtomicUsize, FREEROAM_TIMEOUT_SEC, MAX_SUBSEASONS, MAX_WEATHER_TYPES, Ordering, POST_MISSION_GRACE_SEC,
        POST_SAVE_GRACE_SEC, RuntimeSeasonMap, install_all_atomic, overtime_will_complete, parse_enabled,
        should_fallback_unmapped_handoff, should_preserve_overtime_as_persist, should_reset_overrides_run,
        should_sync_season, watchdog_policy,
    };

    const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    #[test]
    fn weather_fix_defaults_on_and_allows_opt_out() {
        assert!(parse_enabled(None));
        assert!(parse_enabled(Some("")));
        assert!(parse_enabled(Some("1")));
        assert!(parse_enabled(Some(" 1 ")));
        assert!(parse_enabled(Some("true")));
        assert!(parse_enabled(Some("classic")));
        assert!(!parse_enabled(Some("0")));
        assert!(!parse_enabled(Some("off")));
        assert!(!parse_enabled(Some("OFF")));
        assert!(!parse_enabled(Some("false")));
        assert!(!parse_enabled(Some("No")));
    }

    #[test]
    fn partial_detour_failure_rolls_back_all_sites_and_leaves_at_unset() {
        let t = coroq_game::hooks::find_build_hooks(IMAGE)
            .and_then(|h| h.weather.as_ref())
            .expect("weather hook table");
        let s = t.schedule.as_ref().expect("weather schedule table");
        let origs: [AtomicUsize; 10] = std::array::from_fn(|_| AtomicUsize::new(0));
        let detours = [
            ("clear_weather_persist", t.drop_persistent, 1, &origs[0]),
            ("reset_weather_overrides", s.reset_weather_overrides, 2, &origs[1]),
            ("find_weather_in_season", s.find_weather_in_season, 3, &origs[2]),
            ("handoff_to_dynamic", s.handoff_to_dynamic, 4, &origs[3]),
            ("eval_offset_hours", s.eval_offset_hours, 5, &origs[4]),
            ("get_prev_day_pattern", s.get_prev_day_pattern, 6, &origs[5]),
            ("update_dynamic", t.update, 7, &origs[6]),
            ("update_overtime", s.update_overtime, 8, &origs[7]),
            ("weather_clock_save", s.weather_clock_save, 9, &origs[8]),
            ("weather_clock_load", s.weather_clock_load, 10, &origs[9]),
        ];

        let patched: std::cell::RefCell<std::collections::BTreeMap<usize, Vec<u8>>> =
            std::cell::RefCell::new(std::collections::BTreeMap::new());
        let mut detour_calls = 0usize;
        let base = 0x1000_0000;
        let result = install_all_atomic(
            s.overtime_persist_patch,
            base,
            &detours,
            |addr, _old, new| {
                patched.borrow_mut().insert(addr, new.to_vec());
                Ok(())
            },
            |addr, entry, _rip_rel, _hook, orig| {
                detour_calls += 1;
                if detour_calls == 4 {
                    return Err("injected failure on detour #4".to_owned());
                }
                patched.borrow_mut().insert(addr, vec![0xE9; entry.len()]);
                orig.store(0xDEAD_0000 + detour_calls, Ordering::Release);
                Ok(())
            },
            |addr, orig_bytes| {
                patched.borrow_mut().insert(addr, orig_bytes.to_vec());
            },
        );

        assert!(result.is_err());
        assert!(AT.get().is_none());
        let patched = patched.borrow();
        let p = s.overtime_persist_patch;
        assert_eq!(patched.get(&(base + p.rva)).map(Vec::as_slice), Some(p.old));
        assert_eq!(patched.get(&(base + t.drop_persistent.rva)).map(Vec::as_slice), Some(t.drop_persistent.entry));
        assert_eq!(
            patched.get(&(base + s.reset_weather_overrides.rva)).map(Vec::as_slice),
            Some(s.reset_weather_overrides.entry)
        );
        assert_eq!(
            patched.get(&(base + s.find_weather_in_season.rva)).map(Vec::as_slice),
            Some(s.find_weather_in_season.entry)
        );
        for orig in &origs {
            assert_eq!(orig.load(Ordering::Acquire), 0);
        }
    }

    #[test]
    fn hurricane_and_mission_overtime_preserved_unless_explicitly_cleared() {
        assert!(should_preserve_overtime_as_persist(1, 0, 0, 0, 12, false, false));
        assert!(should_preserve_overtime_as_persist(0, 1, 0, 0, 42, true, false));
        assert!(should_preserve_overtime_as_persist(0, 0, 0, 0, 42, true, false));
        assert!(!should_preserve_overtime_as_persist(1, 1, 0, 0, 42, true, true));
        assert!(!should_preserve_overtime_as_persist(1, 0, 1, 0, 42, true, false));
        assert!(!should_preserve_overtime_as_persist(1, 0, 0, 1, 42, true, false));
        assert!(!should_preserve_overtime_as_persist(0, 0, 0, 0, 5, false, false));
    }

    #[test]
    fn overtime_completion_matches_title_threshold() {
        assert!(!overtime_will_complete(1000.0, 5000.0, 0.016));
        assert!(overtime_will_complete(16.0, 5000.0, 0.016));
        assert!(overtime_will_complete(10.0, 5000.0, 0.016));
        assert!(overtime_will_complete(0.0, 1.0, 0.0));
    }

    #[test]
    fn handoff_fallback_respects_missions_presets_and_scripted_weather() {
        assert!(should_fallback_unmapped_handoff(0, 7, -1, 0, 0, false));
        assert!(!should_fallback_unmapped_handoff(0, 7, -1, 1, 0, false));
        assert!(!should_fallback_unmapped_handoff(0, 7, -1, 0, 2, false));
        assert!(!should_fallback_unmapped_handoff(0, 42, -1, 0, 0, true));
        assert!(!should_fallback_unmapped_handoff(1, 7, -1, 0, 0, false));
        assert!(!should_fallback_unmapped_handoff(0, -1, -1, 0, 0, false));
        assert!(!should_fallback_unmapped_handoff(0, 7, 3, 0, 0, false));
    }

    #[test]
    fn reset_overrides_skips_active_mission_or_preset() {
        assert!(should_reset_overrides_run(0, 0));
        assert!(!should_reset_overrides_run(1, 0));
        assert!(!should_reset_overrides_run(0, 1));
    }

    #[test]
    fn season_sync_guards_special_cycles_and_overrides() {
        assert!(should_sync_season(1, -1, 0, 0, -1, 0, -1, false));
        assert!(!should_sync_season(4, -1, 0, 0, -1, 0, -1, false));
        assert!(!should_sync_season(1, 15, 0, 0, -1, 0, -1, false));
        assert!(!should_sync_season(1, -1, 1, 0, -1, 0, -1, false));
        assert!(!should_sync_season(1, -1, 0, 1, -1, 0, -1, false));
        assert!(!should_sync_season(1, -1, 0, 0, 3, 0, -1, false));
        assert!(!should_sync_season(1, -1, 0, 0, -1, 1, -1, false));
        assert!(!should_sync_season(1, -1, 0, 0, -1, 0, 4, false));
        assert!(!should_sync_season(1, -1, 0, 0, -1, 0, -1, true));
    }

    #[test]
    fn watchdog_protects_scripted_hurricane_but_releases_orphans() {
        assert_eq!(watchdog_policy(1, 1, 0, false, false, 42, 0, true, false, false), None);
        assert_eq!(watchdog_policy(1, 0, 1, false, false, 42, 0, true, false, false), None);
        assert_eq!(watchdog_policy(4, 0, 0, false, false, 42, 0, true, true, false), None);
        assert_eq!(watchdog_policy(1, 0, 0, false, false, 42, 0, true, false, false), None);
        assert_eq!(watchdog_policy(1, 0, 0, false, false, 42, 0, true, false, true), None);
        assert_eq!(
            watchdog_policy(1, 0, 0, false, false, 42, 0, true, true, false),
            Some((POST_MISSION_GRACE_SEC, "post-mission grace elapsed"))
        );
        assert_eq!(
            watchdog_policy(1, 0, 0, false, false, 5, 0, false, false, true),
            Some((POST_SAVE_GRACE_SEC, "post-save grace elapsed"))
        );
        assert_eq!(
            watchdog_policy(1, 0, 0, false, false, 5, 0, false, false, false),
            Some((FREEROAM_TIMEOUT_SEC, "free-roam timeout elapsed"))
        );
    }

    #[test]
    fn season_map_distinguishes_seasonal_and_scripted_only_weather() {
        let mut map = RuntimeSeasonMap {
            b_to_a: [-1; MAX_WEATHER_TYPES],
            a_to_b: [[-1; MAX_SUBSEASONS]; MAX_WEATHER_TYPES],
            in_schedule: [false; MAX_WEATHER_TYPES],
            any_populated: false,
        };
        assert!(!map.is_scripted_only_weather(42));
        map.in_schedule[3] = true;
        map.any_populated = true;
        assert!(!map.is_scripted_only_weather(3));
        assert!(map.is_scripted_only_weather(42));
        assert!(!map.is_scripted_only_weather(-1));
        assert!(!map.is_scripted_only_weather(MAX_WEATHER_TYPES as i32));
    }
}
