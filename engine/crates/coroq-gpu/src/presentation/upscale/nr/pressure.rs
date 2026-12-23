// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};

use super::pace::{At, Away, Pace};
use crate::memory::card_budget::Figures;
use crate::memory::card_budget::pressure::GIVE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rules {
    over_slack: u64,
    severe_over: u64,
    card_frames: u16,
    level_frames: u16,
    room_excuses_level: bool,
    margin: u64,
    quick: u16,
    resume: u16,
    slow: u16,
    thrash: u64,
    by_its_time: bool,
}

const RIDE_OUT: Rules = Rules {
    over_slack: 64 << 20,
    severe_over: 256 << 20,
    card_frames: 12,
    level_frames: 12,
    room_excuses_level: true,
    margin: 256 << 20,
    quick: 75,
    resume: 120,
    slow: 300,
    thrash: 1800,
    by_its_time: true,
};

const MOST_DOUBLINGS: u16 = 4;

const AT_ONCE: Rules = Rules {
    over_slack: 0,
    severe_over: 0,
    card_frames: 1,
    level_frames: 1,
    room_excuses_level: false,
    margin: 0,
    quick: 300,
    resume: 300,
    slow: 300,
    thrash: 0,
    by_its_time: false,
};

pub(super) fn on_unless_off(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

pub(super) fn rules() -> &'static Rules {
    static RULES: OnceLock<Rules> = OnceLock::new();
    RULES.get_or_init(|| {
        let on = on_unless_off(std::env::var("COROQ_DLSS_NR_RIDE_OUT").ok().as_deref());
        let rules = if on { RIDE_OUT } else { AT_ONCE };
        tracing::info!(
            on,
            card_frames = rules.card_frames,
            level_frames = rules.level_frames,
            quick = rules.quick,
            resume = rules.resume,
            slow = rules.slow,
            longest = rules.slow << MOST_DOUBLINGS,
            "DLSS 5 neural rendering: a running feature rides out short memory pressure (the in-game phone, a menu) and \
             resumes after fewer frames once the card is calm; one that takes five times its usual time, its memory \
             being off the card, is paused at once; each return that does not last doubles the wait before the next \
             one (COROQ_DLSS_NR_RIDE_OUT=0 pauses at the first pressured frame and waits 300)"
        );
        rules
    })
}

fn over_by(memory: Option<Figures>, by: u64) -> bool {
    memory.is_some_and(|f| f.budget != 0 && f.used > f.budget.saturating_add(by))
}

fn roomy(memory: Option<Figures>, margin: u64) -> bool {
    memory.is_some_and(|f| f.budget != 0 && f.budget.saturating_sub(f.used) >= margin)
}

fn under_target(memory: Option<Figures>) -> bool {
    memory.is_some_and(|f| f.budget != 0 && f.used <= f.target())
}

fn streaming_tight(r: &Rules, level: u8, memory: Option<Figures>) -> bool {
    level >= GIVE && !(r.room_excuses_level && roomy(memory, r.margin))
}

fn pressured(r: &Rules, level: u8, memory: Option<Figures>) -> bool {
    streaming_tight(r, level, memory) || memory.is_some_and(|f| f.over_budget())
}

fn fits_to_resume(r: &Rules, memory: Option<Figures>, sizes: [[u32; 2]; 2], model: u64) -> bool {
    let with = |bytes: u64| memory.map(|f| Figures { used: f.used.saturating_add(bytes), ..f });
    super::fits_budget(with(r.margin.saturating_add(model)), sizes)
}

#[derive(Default)]
struct Recovery {
    good: u16,
    clean: u16,
    last: Option<u64>,
    slow: Option<u16>,
}

impl Recovery {
    fn waits_for(&self, r: &Rules) -> u16 {
        self.slow.unwrap_or(r.quick)
    }

    fn observe(&mut self, r: &Rules, frame: u64, good: bool, clean: bool) -> bool {
        if !good {
            self.good = 0;
            self.clean = 0;
        } else if self.last != Some(frame) {
            self.good = self.good.saturating_add(1);
            self.clean = if clean { self.clean.saturating_add(1) } else { 0 };
        }
        self.last = Some(frame);
        match self.slow {
            Some(frames) => self.good >= frames,
            None => self.clean >= r.quick || self.good >= r.resume,
        }
    }
}

#[derive(Clone, Copy)]
struct Strain {
    frames: u16,
    last: Option<u64>,
}

impl Strain {
    const NEW: Self = Self { frames: 0, last: None };

    fn observe(&mut self, frame: u64, bad: bool) -> u16 {
        if !bad {
            self.frames = 0;
        } else if self.last != Some(frame) {
            self.frames = self.frames.saturating_add(1);
        }
        self.last = Some(frame);
        self.frames
    }
}

pub(super) struct Pressure {
    recovery: Option<Recovery>,
    resumed: Option<u64>,
    brief: u16,
    sizes: [[u32; 2]; 2],
    card: Strain,
    level: Strain,
    models: Vec<([u32; 2], u64)>,
    pace: Pace,
    away: bool,
}

pub(super) static PRESSURE: Mutex<Pressure> = Mutex::new(Pressure::NEW);

impl Pressure {
    const NEW: Self = Self {
        recovery: None,
        resumed: None,
        brief: 0,
        sizes: [[0; 2]; 2],
        card: Strain::NEW,
        level: Strain::NEW,
        models: Vec::new(),
        pace: Pace::NEW,
        away: false,
    };

    pub(super) fn timed(&mut self, r: &Rules, at: Option<At>, measure: (u32, f32)) -> Option<Away> {
        let away = if r.by_its_time { self.pace.observe(at, measure) } else { None };
        self.away = away.is_some();
        away
    }

    pub(super) fn blocked(
        &mut self,
        r: &Rules,
        running: bool,
        frame: u64,
        level: u8,
        memory: Option<Figures>,
        sizes: [[u32; 2]; 2],
    ) -> bool {
        let card = self.card.observe(frame, over_by(memory, r.over_slack));
        let level_frames = self.level.observe(frame, streaming_tight(r, level, memory));
        let bad = pressured(r, level, memory);
        if std::mem::replace(&mut self.sizes, sizes) != sizes {
            self.afresh(r);
        }
        if self.recovery.is_none() {
            let pause = if running {
                self.away || over_by(memory, r.severe_over) || card >= r.card_frames || level_frames >= r.level_frames
            } else {
                bad
            };
            if !pause {
                return false;
            }
        }
        let good = !bad && !running && fits_to_resume(r, memory, sizes, self.model_at(sizes[1]));
        let severe = self.away || over_by(memory, r.severe_over);
        if self.recovery(r, frame, severe).observe(r, frame, good, under_target(memory)) {
            self.recovery = None;
            self.resumed = Some(frame);
            return false;
        }
        true
    }

    pub(super) fn measured(&mut self, work: [u32; 2], model: u64) {
        self.models.retain(|(at, _)| *at != work);
        self.models.push((work, model));
    }

    fn model_at(&self, work: [u32; 2]) -> u64 {
        self.models.iter().find(|(at, _)| *at == work).map_or(0, |(_, model)| *model)
    }

    pub(super) fn relent(&mut self) {
        (self.recovery, self.card, self.level) = (None, Strain::NEW, Strain::NEW);
    }

    pub(super) fn turned_off(&mut self, r: &Rules) {
        self.afresh(r);
        (self.pace, self.away) = (Pace::NEW, false);
    }

    fn afresh(&mut self, r: &Rules) {
        self.brief = 0;
        if let Some(slow) = self.recovery.as_mut().and_then(|recovery| recovery.slow.as_mut()) {
            *slow = (*slow).min(r.slow);
        }
    }

    fn recovery(&mut self, r: &Rules, frame: u64, severe: bool) -> &mut Recovery {
        let (resumed, brief) = (self.resumed, &mut self.brief);
        self.recovery.get_or_insert_with(|| {
            let repeat = resumed.is_some_and(|at| frame.saturating_sub(at) <= r.thrash);
            *brief = if repeat { brief.saturating_add(1) } else { 0 };
            let slow = (severe || repeat).then(|| r.slow << brief.saturating_sub(1).min(MOST_DOUBLINGS));
            Recovery { slow, ..Recovery::default() }
        })
    }

    pub(super) fn waits_for(&self, r: &Rules) -> Option<u16> {
        self.recovery.as_ref().map(|recovery| recovery.waits_for(r))
    }

    pub(super) fn calm(&self) -> bool {
        self.recovery.as_ref().is_some_and(|recovery| recovery.good != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::texture_bytes;
    use super::*;
    use crate::memory::card_budget::limits::ACardOf;
    use crate::memory::card_budget::pressure::{CALM, LOWER};

    fn figures(budget: u64, used: u64) -> Option<Figures> {
        Some(Figures { budget, system: budget, used, shared: 0 })
    }

    #[test]
    fn riding_out_is_on_unless_turned_off() {
        assert!(on_unless_off(None) && on_unless_off(Some("1")) && on_unless_off(Some("")));
        for value in ["0", " off ", "FALSE", "no"] {
            assert!(!on_unless_off(Some(value)), "{value}");
        }
    }

    #[test]
    fn turned_off_a_pause_comes_at_the_first_pressured_frame_and_waits_300() {
        const GIB: u64 = 1 << 30;
        let r = &AT_ONCE;
        let sizes = [[3840, 2160], [3840, 2160]];
        let mut p = Pressure::NEW;
        assert!(!p.blocked(r, true, 1, CALM, figures(8 * GIB, 6 * GIB), sizes));
        assert!(p.blocked(r, true, 2, CALM, figures(8 * GIB, 9 * GIB), sizes));
        for frame in 3..3 + 299 {
            assert!(p.blocked(r, false, frame, CALM, figures(8 * GIB, 6 * GIB), sizes));
            assert!(p.blocked(r, false, frame, CALM, figures(8 * GIB, 6 * GIB), sizes), "same frame");
        }
        assert!(!p.blocked(r, false, 1000, CALM, figures(8 * GIB, 6 * GIB), sizes));
        assert!(p.recovery.is_none());
        assert!(p.blocked(r, true, 1001, GIVE, figures(8 * GIB, GIB), sizes));
        assert!(p.blocked(r, false, 1002, CALM, figures(8 * GIB, 8 * GIB - 1), sizes), "no room");
    }

    #[test]
    fn recovery_requires_distinct_good_frames_and_room_for_the_current_size() {
        let r = &RIDE_OUT;
        let mut p = Pressure::NEW;
        let size = [128, 128];
        let sizes = [size, size];
        let need = texture_bytes(sizes);
        let big = 16 << 30;
        let fit = figures(big, big - (need + r.margin + 1));
        assert!(!under_target(fit));
        let last = u64::from(r.resume);
        assert!(!p.blocked(r, false, 0, LOWER, None, sizes));
        assert!(!p.blocked(r, false, 0, LOWER, figures(1, 1), sizes));
        assert!(p.blocked(r, false, 0, LOWER, figures(1, 2), sizes));
        for frame in 1..last {
            assert!(p.blocked(r, false, frame, LOWER, fit, sizes));
            assert!(p.blocked(r, false, frame, LOWER, fit, sizes));
        }
        assert_eq!(u64::from(p.recovery.as_ref().unwrap().good), last - 1);
        let short = figures(r.margin, 1);
        assert!(p.blocked(r, false, last, GIVE, short, sizes));
        assert_eq!(p.recovery.as_ref().unwrap().good, 0);
        for bad in [None, figures(0, 0), figures(1, 1), figures(need, 1), figures(need + 1, 1), short] {
            assert!(p.blocked(r, false, last + 1, LOWER, bad, sizes));
        }
        assert!(p.blocked(r, false, last + 2, LOWER, fit, [[256, 128], size]));
        assert_eq!(p.recovery.as_ref().unwrap().good, 0);
        assert!(p.blocked(r, true, last + 3, LOWER, fit, sizes));
        assert_eq!(p.recovery.as_ref().unwrap().good, 0);
        for frame in last + 4..2 * last + 3 {
            assert!(p.blocked(r, false, frame, GIVE, fit, sizes));
        }
        assert!(!p.blocked(r, false, 2 * last + 3, LOWER, fit, sizes));
        assert!(p.recovery.is_none());
    }

    #[test]
    fn a_paused_feature_comes_back_only_where_its_measured_model_would_be_let_run() {
        const MB: u64 = 1 << 20;
        let sizes = [[2560, 1440], [2560, 1440]];
        let textures = texture_bytes(sizes);
        assert_eq!(textures, 2560 * 1440 * 12);
        let (budget, model) = (10_770 * MB, 544 * MB);
        let r = &RIDE_OUT;
        let with_it = |used: u64| figures(budget, used - textures - model);
        let most = budget - r.margin;
        assert!(fits_to_resume(r, with_it(most), sizes, model));
        assert!(!fits_to_resume(r, with_it(most + 1), sizes, model));
        assert!(fits_to_resume(r, with_it(most + 1), sizes, 0), "not measured yet");
        assert!(!fits_to_resume(r, None, sizes, model));
        assert!(!streaming_tight(r, GIVE, figures(budget, most)) && streaming_tight(r, GIVE, figures(budget, most + 1)));

        let mut p = Pressure::NEW;
        p.measured(sizes[1], model);
        assert_eq!([p.model_at(sizes[1]), p.model_at([1920, 1080])], [model, 0], "another size is not measured yet");
        let severe = figures(budget, budget + r.severe_over + 1);
        assert!(p.blocked(r, true, 0, CALM, severe, sizes));
        let left = with_it(budget + r.severe_over + 1);
        for frame in 1..4 * u64::from(r.slow) {
            assert!(p.blocked(r, false, frame, CALM, left, sizes) && !p.calm());
        }
        let at = 4 * u64::from(r.slow);
        let resumed = (at..at + u64::from(r.slow)).find(|&frame| !p.blocked(r, false, frame, CALM, with_it(most), sizes));
        assert_eq!(resumed, Some(at + u64::from(r.slow) - 1));
        assert!(p.blocked(r, true, 0, CALM, severe, sizes) && !p.calm());
        assert!(p.blocked(r, false, 1, CALM, with_it(most), sizes) && p.calm());
    }

    #[test]
    fn while_a_pause_cannot_end_the_room_kept_for_it_takes_nothing_from_the_copies() {
        use crate::memory::card_budget::copy_placement_cap;
        const MB: u64 = 1 << 20;
        let r = &RIDE_OUT;
        for budget_mb in [5_300, 7_209, 8_192, 10_240, 10_770, 14_600, 22_000] {
            for (size, model_mb) in [([1920, 1080], 269), ([2560, 1440], 384), ([3840, 2160], 705)] {
                let budget = budget_mb * MB;
                let copies_stop_at = copy_placement_cap(budget, false, 0, None);
                let there = figures(budget, copies_stop_at);
                assert!(
                    fits_to_resume(r, there, [size, size], model_mb * MB),
                    "{budget_mb} MB, {size:?}: the copies stop with nothing kept before the model lacks room"
                );
            }
        }
    }

    #[test]
    fn a_full_card_of_8_gb_waits_for_room_the_model_can_stay_in() {
        const MB: u64 = 1 << 20;
        let _card = ACardOf::mib(8192);
        let r = &RIDE_OUT;
        let sizes = [[2560, 1440], [2560, 1440]];
        let at = |used: u64| figures(8192 * MB, used * MB);
        let mut p = Pressure::NEW;
        p.measured(sizes[1], 375 * MB);
        let paused = (0..100).find(|&frame| p.blocked(r, true, frame, GIVE, at(8092), sizes));
        assert_eq!(paused, Some(u64::from(r.level_frames) - 1));
        for frame in 100..100 + 4 * u64::from(r.slow) {
            assert!(p.blocked(r, false, frame, GIVE, at(7687), sizes) && !p.calm());
        }
        let back = (2000..4000).find(|&frame| !p.blocked(r, false, frame, GIVE, at(7500), sizes));
        assert_eq!(back, Some(2000 + u64::from(r.quick) - 1));
        assert!((4000..5000).all(|frame| !p.blocked(r, true, frame, GIVE, at(7500 + 375 + 43), sizes)), "and it stays");
    }

    #[test]
    fn running_nr_rides_out_short_pressure_and_pauses_on_lasting_or_severe() {
        let r = &RIDE_OUT;
        let size = [128, 128];
        let sizes = [size, size];
        let need = texture_bytes(sizes);
        let budget = 13 << 30;
        let phone = figures(budget, budget - (800 << 20));
        let mut p = Pressure::NEW;
        for frame in 0..1000 {
            assert!(!p.blocked(r, true, frame, GIVE, phone, sizes));
        }
        assert!(p.recovery.is_none());

        let wobble = figures(budget, budget + r.over_slack);
        let over = figures(budget, budget + r.over_slack + 1);
        let calm = figures(budget, budget - (100 << 20));
        let card = u64::from(r.card_frames);
        for round in 0..100u64 {
            let at = 1000 + round * card;
            for frame in at..at + card - 1 {
                assert!(!p.blocked(r, true, frame, CALM, over, sizes));
            }
            assert!(!p.blocked(r, true, at + card - 1, CALM, wobble, sizes));
        }
        assert!(p.recovery.is_none());
        let at = 1000 + 100 * card;
        for _ in 0..2 * card {
            assert!(!p.blocked(r, true, at, CALM, over, sizes));
        }
        for frame in at + 1..at + card - 1 {
            assert!(!p.blocked(r, true, frame, CALM, over, sizes));
        }
        assert!(p.blocked(r, true, at + card - 1, CALM, over, sizes));
        assert!(p.recovery.is_some());
        let at = at + card;
        assert!(p.blocked(r, true, at, CALM, calm, sizes));
        assert_eq!(p.recovery.as_ref().unwrap().good, 0);

        let level = u64::from(r.level_frames);
        let mut p = Pressure::NEW;
        for frame in 0..level - 1 {
            assert!(!p.blocked(r, true, frame, GIVE, calm, sizes));
        }
        assert!(!p.blocked(r, true, level - 1, LOWER, calm, sizes));
        for frame in level..2 * level - 1 {
            assert!(!p.blocked(r, true, frame, GIVE, calm, sizes));
        }
        assert!(p.blocked(r, true, 2 * level - 1, GIVE, calm, sizes));

        let mut p = Pressure::NEW;
        assert!(!p.blocked(r, true, 0, CALM, figures(budget, budget + r.severe_over), sizes));
        let mut p = Pressure::NEW;
        assert!(p.blocked(r, true, 0, CALM, figures(budget, budget + r.severe_over + 1), sizes));
        assert!(!over_by(figures(0, 1), 0));
        assert!(!over_by(None, 0));
        assert!(!roomy(None, r.margin) && !roomy(figures(0, 0), r.margin));

        assert!(!fits_to_resume(r, figures(need + r.margin - 1, 0), sizes, 0));
        assert!(fits_to_resume(r, figures(need + r.margin, 0), sizes, 0));
        assert!(super::super::fits_budget(figures(need + 1, 0), sizes));
        assert!(!fits_to_resume(r, None, sizes, 0));
    }

    #[test]
    fn what_was_given_back_buys_the_running_feature_the_same_patience_again() {
        let r = &RIDE_OUT;
        let sizes = [[2560, 1440], [2560, 1440]];
        let budget = 13_100 << 20;
        let over = figures(budget, budget + r.over_slack + 1);
        let mut p = Pressure::NEW;
        let mut frame = 0;
        for _ in 0..2 {
            for n in 1..=r.card_frames {
                assert_eq!(p.blocked(r, true, frame, CALM, over, sizes), n == r.card_frames);
                frame += 1;
            }
            p.relent();
            assert_eq!(p.waits_for(r), None);
        }
        assert!(!p.blocked(r, true, frame, CALM, figures(budget, budget / 2), sizes));
        assert!(p.resumed.is_none(), "it never paused");
    }

    #[test]
    fn opening_the_phone_rides_out_its_transient_bump_and_lasting_pressure_still_pauses() {
        let r = &RIDE_OUT;
        let sizes = [[2560, 1440], [2560, 1440]];
        let budget = 13_100 << 20;
        let calm = figures(budget, 11_500 << 20);
        let bump = figures(budget, budget + r.severe_over - (6 << 20));
        let tight = figures(budget, budget - (100 << 20));
        let mut p = Pressure::NEW;
        let mut frame = 0;
        for _ in 0..20 {
            for _ in 1..r.card_frames {
                assert!(!p.blocked(r, true, frame, LOWER, bump, sizes), "phone bump at {frame}");
                frame += 1;
            }
            for _ in 1..r.level_frames {
                assert!(!p.blocked(r, true, frame, GIVE, tight, sizes), "phone load at {frame}");
                frame += 1;
            }
            for _ in 0..30 {
                assert!(!p.blocked(r, true, frame, GIVE, calm, sizes));
                frame += 1;
            }
        }
        assert!(p.recovery.is_none());

        for n in 1..=r.card_frames {
            assert_eq!(p.blocked(r, true, frame, CALM, bump, sizes), n == r.card_frames);
            frame += 1;
        }
        let mut p = Pressure::NEW;
        assert!(p.blocked(r, true, 0, CALM, figures(budget, budget + r.severe_over + 1), sizes));
        assert_eq!(p.recovery.as_ref().unwrap().slow, Some(r.slow));
        let mut p = Pressure::NEW;
        assert!(p.blocked(r, false, 0, CALM, figures(budget, budget + 1), sizes));
    }

    #[test]
    fn a_clean_pause_resumes_quickly_and_a_severe_or_repeated_one_waits_longest() {
        let _card = ACardOf::mib(16_384);
        let r = &RIDE_OUT;
        let sizes = [[2560, 1440], [2560, 1440]];
        let budget = 13_100 << 20;
        let calm = figures(budget, 11_500 << 20);
        let over = figures(budget, budget + r.over_slack + 1);
        let near = figures(budget, budget - (r.margin + texture_bytes(sizes) + (1 << 20)));
        assert!(under_target(calm) && !under_target(near) && fits_to_resume(r, near, sizes, 0));
        assert!(!under_target(None) && !under_target(figures(0, 0)));

        let mut p = Pressure::NEW;
        let mut frame = 0;
        let pause = |p: &mut Pressure, frame: &mut u64, memory: Option<Figures>| {
            while !p.blocked(r, true, *frame, CALM, memory, sizes) {
                *frame += 1;
            }
            *frame += 1;
        };
        let resume = |p: &mut Pressure, frame: &mut u64, memory: Option<Figures>| {
            let from = *frame;
            while p.blocked(r, false, *frame, CALM, memory, sizes) {
                *frame += 1;
            }
            *frame += 1;
            *frame - from
        };
        pause(&mut p, &mut frame, over);
        assert_eq!(p.waits_for(r), Some(r.quick));
        assert!(p.recovery.as_ref().unwrap().slow.is_none());
        assert_eq!(resume(&mut p, &mut frame, calm), u64::from(r.quick));
        assert_eq!(p.resumed, Some(frame - 1));
        assert_eq!(p.waits_for(r), None);
        pause(&mut p, &mut frame, over);
        assert_eq!(p.waits_for(r), Some(r.slow));
        assert_eq!(resume(&mut p, &mut frame, calm), u64::from(r.slow));
        frame += r.thrash + 1;
        pause(&mut p, &mut frame, over);
        assert!(p.recovery.as_ref().unwrap().slow.is_none());
        for _ in 0..r.quick - 1 {
            assert!(p.blocked(r, false, frame, CALM, calm, sizes));
            frame += 1;
        }
        assert!(p.blocked(r, false, frame, CALM, near, sizes));
        assert_eq!(p.recovery.as_ref().unwrap().clean, 0);
        frame += 1;
        assert_eq!(resume(&mut p, &mut frame, near), u64::from(r.resume - r.quick));
        frame += r.thrash + 1;
        pause(&mut p, &mut frame, over);
        for _ in 0..r.quick - 1 {
            assert!(p.blocked(r, false, frame, CALM, calm, sizes));
            frame += 1;
        }
        assert!(p.blocked(r, false, frame, CALM, over, sizes));
        let recovery = p.recovery.as_ref().unwrap();
        assert_eq!((recovery.good, recovery.clean), (0, 0));
        frame += 1;
        assert_eq!(resume(&mut p, &mut frame, calm), u64::from(r.quick));
    }

    #[test]
    fn a_model_that_never_stays_is_loaded_less_and_less_often() {
        let sizes = [[2560, 1440], [2560, 1440]];
        let budget = 8_192 << 20;
        let calm = figures(budget, budget / 2);
        let over = figures(budget, budget + RIDE_OUT.over_slack + 1);
        let play = |p: &mut Pressure, r: &Rules, frame: &mut u64, lasts: u64, sizes| {
            *frame += lasts;
            while !p.blocked(r, true, *frame, CALM, over, sizes) {
                *frame += 1;
            }
            let asked = p.waits_for(r).unwrap();
            while p.blocked(r, false, *frame, CALM, calm, sizes) {
                *frame += 1;
            }
            asked
        };
        let (mut p, mut frame) = (Pressure::NEW, 0);
        let r = &RIDE_OUT;
        let waits: Vec<u16> = (0..8).map(|_| play(&mut p, r, &mut frame, 30, sizes)).collect();
        assert_eq!(waits, [75, 300, 600, 1200, 2400, 4800, 4800, 4800]);
        assert_eq!(play(&mut p, r, &mut frame, r.thrash, sizes), 75, "it stayed: the next pause is a first one");
        let waits: Vec<u16> = (0..3).map(|_| play(&mut p, r, &mut frame, 30, sizes)).collect();
        assert_eq!(waits, [300, 600, 1200]);
        assert_eq!(play(&mut p, r, &mut frame, 30, [sizes[0], [1280, 720]]), 300, "another size is another matter");

        let (mut p, mut frame) = (Pressure::NEW, 0);
        for _ in 0..8 {
            assert_eq!(play(&mut p, &AT_ONCE, &mut frame, 30, sizes), 300);
        }
    }

    #[test]
    fn a_model_off_the_card_is_paused_though_windows_says_there_is_room() {
        let sizes = [[2560, 1440], [2560, 1440]];
        let at = Some((sizes[1], 1));
        let calm = figures(8_192 << 20, 4_096 << 20);
        let play = |r: &Rules, p: &mut Pressure, frame: &mut u32, ms: f32, frames: u32| {
            (0..frames).find(|_| {
                *frame += 1;
                p.timed(r, at, (*frame, ms));
                p.blocked(r, true, u64::from(*frame), CALM, calm, sizes)
            })
        };
        let r = &RIDE_OUT;
        let (mut p, mut frame) = (Pressure::NEW, 0);
        assert_eq!(play(r, &mut p, &mut frame, 4.1, 100), None);
        for wait in [r.slow, r.slow, 2 * r.slow, 4 * r.slow] {
            assert!(play(r, &mut p, &mut frame, 80.0, 60).is_some_and(|frames| frames < 16));
            assert_eq!(p.waits_for(r), Some(wait));
            p.timed(r, None, (frame, 80.0));
            while p.blocked(r, false, u64::from(frame), CALM, calm, sizes) {
                frame += 1;
            }
        }
        p.turned_off(r);
        assert_eq!(play(r, &mut p, &mut frame, 80.0, 100), None, "off and on again, it has no usual time yet");
        let (mut p, mut frame) = (Pressure::NEW, 0);
        assert_eq!(play(&AT_ONCE, &mut p, &mut frame, 4.1, 100), None);
        assert_eq!(play(&AT_ONCE, &mut p, &mut frame, 80.0, 100), None, "COROQ_DLSS_NR_RIDE_OUT=0: as before");
    }

    #[test]
    fn a_choice_of_the_player_ends_a_long_wait() {
        let r = &RIDE_OUT;
        let (large, small) = ([[2560, 1440], [2560, 1440]], [[2560, 1440], [1280, 720]]);
        let budget = 8_192 << 20;
        let calm = figures(budget, budget / 2);
        let severe = figures(budget, budget + r.severe_over + 1);
        let waiting = || {
            let mut p = Pressure { resumed: Some(0), brief: 7, sizes: large, ..Pressure::NEW };
            assert!(p.blocked(r, true, 1, CALM, severe, large));
            assert_eq!(p.waits_for(r), Some(r.slow << MOST_DOUBLINGS));
            p
        };
        let back = |mut p: Pressure, sizes| (2..).find(|&frame| !p.blocked(r, false, frame, CALM, calm, sizes)).unwrap() - 1;
        assert_eq!(back(waiting(), large), u64::from(r.slow << MOST_DOUBLINGS));
        assert_eq!(back(waiting(), small), u64::from(r.slow), "a smaller size is chosen");
        let mut p = waiting();
        p.turned_off(r);
        assert_eq!(back(p, large), u64::from(r.slow), "it is turned off and on again");
        let mut quick = Pressure::NEW;
        quick.recovery = Some(Recovery::default());
        quick.afresh(r);
        assert_eq!(quick.waits_for(r), Some(r.quick));
    }
}
