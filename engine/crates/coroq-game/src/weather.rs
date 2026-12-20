// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::hooks::{GuestFunction, PatchedLoad};

pub const AFTER_SAVE: i64 = 10 * 60;

pub const WHOLE_DAY: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy)]
pub struct Pin {
    pub rva: usize,
    pub bytes: &'static [u8],
    pub disp_at: usize,
    pub names: usize,
}

impl Pin {
    pub fn resolves(&self) -> Option<usize> {
        let disp = self.bytes.get(self.disp_at..self.disp_at + 4)?;
        let disp = i32::from_le_bytes(disp.try_into().ok()?);
        (self.rva + self.bytes.len()).checked_add_signed(disp as isize)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TitleWeather {
    pub update: GuestFunction,
    pub hold_elapsed: GuestFunction,
    pub drop_persistent: GuestFunction,
    pub drop_forced: GuestFunction,
    pub clock: usize,
    pub forced: usize,
    pub frozen: usize,
    pub hold_until: usize,
    pub timed_target: usize,
    pub scripted: usize,
    pub dynamic_off: usize,
    pub pins: &'static [Pin],
    pub save_slots: &'static str,
    pub schedule: Option<ScheduleFix>,
}

impl TitleWeather {
    pub fn functions(&self) -> [&GuestFunction; 4] {
        [
            &self.update,
            &self.hold_elapsed,
            &self.drop_persistent,
            &self.drop_forced,
        ]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ScheduleFix {
    pub overtime_persist_patch: PatchedLoad,
    pub reset_weather_overrides: GuestFunction,
    pub find_weather_in_season: GuestFunction,
    pub handoff_to_dynamic: GuestFunction,
    pub eval_offset_hours: GuestFunction,
    pub get_prev_day_pattern: GuestFunction,
    pub update_overtime: GuestFunction,
    pub weather_clock_save: GuestFunction,
    pub weather_clock_load: GuestFunction,
    pub calls: ScheduleCalls,
    pub globals: ScheduleGlobals,
    pub story_stages: [(u32, u32, u32); 5],
}

#[derive(Debug, Clone, Copy)]
pub struct ScheduleCalls {
    pub lock_mutex: usize,
    pub unlock_mutex: usize,
    pub condition_is_active: usize,
    pub get_ms_per_game_min: usize,
    pub eval_dynamic_at_date: usize,
    pub set_weather_cycle_season: usize,
    pub start_overtime_weather: usize,
    pub find_segment_end_time: usize,
    pub find_segment_start_time: usize,
    pub get_time_scale_for_tod: usize,
    pub frac_day_to_hms: usize,
    pub diff_seconds: usize,
    pub add_seconds: usize,
    pub add_days: usize,
    pub epoch_seconds: usize,
    pub days_since_year: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct ScheduleGlobals {
    pub story_cond_slots: usize,
    pub story_cond_table_ptr: usize,
    pub script_mutex: usize,
    pub weather_mutex: usize,
    pub atmos_preset_mgr_ptr: usize,
    pub on_mission_flag: usize,
    pub clock_paused_flag: usize,
    pub frame_dt: usize,
    pub clock_time_scale: usize,
    pub day_offset: usize,
    pub time_offset: usize,
    pub over_dur_ms: usize,
    pub over_rem_ms: usize,
    pub release_dur: usize,
    pub persist_after_over: usize,
    pub release_pending: usize,
    pub override_type_idx: usize,
    pub transition_frac: usize,
    pub day_patterns_ptr: usize,
    pub day_patterns_count: usize,
    pub weather_sets_ptr: usize,
    pub weather_set_count: usize,
    pub active_cycle_idx: usize,
    pub active_season_idx: usize,
}

impl ScheduleFix {
    pub fn sites(&self, weather: &TitleWeather) -> [(&'static str, usize, &'static [u8]); 11] {
        let p = &self.overtime_persist_patch;
        [
            ("overtime_persist_patch", p.rva, p.old),
            ("clear_weather_persist", weather.drop_persistent.rva, weather.drop_persistent.entry),
            ("reset_weather_overrides", self.reset_weather_overrides.rva, self.reset_weather_overrides.entry),
            ("find_weather_in_season", self.find_weather_in_season.rva, self.find_weather_in_season.entry),
            ("handoff_to_dynamic", self.handoff_to_dynamic.rva, self.handoff_to_dynamic.entry),
            ("eval_offset_hours", self.eval_offset_hours.rva, self.eval_offset_hours.entry),
            ("get_prev_day_pattern", self.get_prev_day_pattern.rva, self.get_prev_day_pattern.entry),
            ("update_dynamic", weather.update.rva, weather.update.entry),
            ("update_overtime", self.update_overtime.rva, self.update_overtime.entry),
            ("weather_clock_save", self.weather_clock_save.rva, self.weather_clock_save.entry),
            ("weather_clock_load", self.weather_clock_load.rva, self.weather_clock_load.entry),
        ]
    }
}

pub fn game_seconds(clock: &[u8; 32]) -> i64 {
    let field = |at: usize| {
        i64::from(i32::from_le_bytes(
            clock[at..at + 4].try_into().unwrap_or_default(),
        ))
    };
    let days = days_since_1970(field(0xC), field(0x8) + 1, field(0x4));
    days * 86_400 + field(0x10) * 3_600 + field(0x14) * 60 + field(0x18)
}

fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lock {
    pub forced: Option<u32>,
    pub frozen: bool,
}

impl Lock {
    pub fn of(forced: i32, frozen: u8) -> Option<Lock> {
        let lock = Lock {
            forced: u32::try_from(forced).ok(),
            frozen: frozen != 0,
        };
        (lock.forced.is_some() || lock.frozen).then_some(lock)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub now: i64,
    pub lock: Option<Lock>,
    pub moving: bool,
    pub blending: bool,
    pub saves: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    AfterSave,
    WholeDay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    pub lock: Lock,
    pub why: Why,
    pub held: i64,
}

#[derive(Debug, Clone, Copy)]
struct Held {
    lock: Lock,
    since: i64,
    saved_at: Option<i64>,
}

#[derive(Debug, Default)]
pub struct Watch {
    held: Option<Held>,
    last: Option<i64>,
    saves: Option<u64>,
}

impl Watch {
    pub const fn new() -> Watch {
        Watch {
            held: None,
            last: None,
            saves: None,
        }
    }

    pub fn sample(&mut self, s: Sample) -> Option<Release> {
        let saved = self.saves.is_some_and(|before| s.saves != before);
        self.saves = Some(s.saves);
        let went_back = self.last.is_some_and(|last| s.now < last);
        self.last = Some(s.now);
        let Some(lock) = s.lock else {
            self.held = None;
            return None;
        };
        let held = match &mut self.held {
            Some(held) if held.lock == lock && !went_back && !s.blending => held,
            slot => slot.insert(Held {
                lock,
                since: s.now,
                saved_at: None,
            }),
        };
        if saved && held.saved_at.is_none() {
            held.saved_at = Some(s.now);
        }
        let why = if held.saved_at.is_some_and(|at| s.now - at >= AFTER_SAVE) {
            Why::AfterSave
        } else if s.now - held.since >= WHOLE_DAY {
            Why::WholeDay
        } else {
            return None;
        };
        if s.moving {
            return None;
        }
        let release = Release {
            lock,
            why,
            held: s.now - held.since,
        };
        self.held = None;
        Some(release)
    }
}

#[cfg(test)]
mod tests {
    const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    fn table() -> &'static super::TitleWeather {
        crate::hooks::find_build_hooks(IMAGE)
            .and_then(|h| h.weather.as_ref())
            .expect("the build's weather entry")
    }

    #[test]
    fn weather_schedule_table_is_consistent() {
        let t = table();
        let s = t.schedule.as_ref().expect("the build's weather schedule entry");

        let p = s.overtime_persist_patch;
        assert_eq!(p.old, &[0x41, 0xB0, 0x01]);
        assert_eq!(p.new, &[0x41, 0x88, 0xD8]);
        assert_eq!(p.old.len(), p.new.len());
        assert_eq!(p.old[0], p.new[0]);

        let disp = i32::from_le_bytes(t.drop_persistent.entry[2..6].try_into().unwrap()) as isize;
        let target = (t.drop_persistent.rva + 6).wrapping_add_signed(disp);
        assert_eq!(target, t.forced);

        let f = s.get_prev_day_pattern;
        let disp = i32::from_le_bytes(f.entry[5..9].try_into().unwrap()) as isize;
        let target = (f.rva + 9).wrapping_add_signed(disp);
        assert_eq!(target, s.globals.weather_sets_ptr);

        assert_eq!(t.scripted, 0xAB4_61E8);
        assert_eq!(t.timed_target, 0xAB4_61B0);
        assert_eq!(t.hold_until, 0xAB4_61C8);
        assert_eq!(t.forced, 0xAB4_61CC);
        assert_eq!(t.frozen, 0xAB4_61D0);
        assert_eq!(t.drop_forced.rva, 0x237_0E70);

        let functions = [
            ("reset_weather_overrides", s.reset_weather_overrides),
            ("find_weather_in_season", s.find_weather_in_season),
            ("handoff_to_dynamic", s.handoff_to_dynamic),
            ("eval_offset_hours", s.eval_offset_hours),
            ("get_prev_day_pattern", s.get_prev_day_pattern),
            ("update_overtime", s.update_overtime),
            ("weather_clock_save", s.weather_clock_save),
            ("weather_clock_load", s.weather_clock_load),
        ];
        for (name, f) in functions {
            assert!((5..=19).contains(&f.entry.len()), "{name}: entry length");
            for &off in f.rip_relative {
                assert!(off + 4 <= f.entry.len(), "{name}: RIP-relative read at {off} past entry");
            }
        }
        let mut rvas: Vec<usize> = s.sites(t).iter().map(|&(_, rva, _)| rva).collect();
        let named = rvas.len();
        rvas.sort_unstable();
        rvas.dedup();
        assert_eq!(rvas.len(), named, "two hook sites share one offset");
        assert_eq!(named, 11);
    }

    #[test]
    fn weather_mutex_is_distinct_from_script_mutex() {
        let s = table().schedule.as_ref().expect("the build's weather schedule entry");
        assert_eq!(s.globals.script_mutex, 0xAAD_44E0);
        assert_eq!(s.globals.weather_mutex, 0xAB4_5E60);
    }

    #[test]
    fn no_schedule_detour_overlaps_a_pin() {
        let t = table();
        let s = t.schedule.as_ref().expect("the build's weather schedule entry");
        for (name, rva, bytes) in s.sites(t) {
            let end = rva + bytes.len();
            for pin in t.pins {
                let pin_end = pin.rva + pin.bytes.len();
                let overlaps = pin.rva < end && rva < pin_end;
                let same = pin.rva == rva && pin.bytes == bytes;
                assert!(!overlaps || same, "{name} overlaps the pin at {:#x}", pin.rva);
            }
        }
    }
}
