// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use super::choices::SCALES;
use crate::host::frame_time::recent;
use crate::submission::frame::{paced_interval, pictures_now};

const SMALLEST: f32 = 0.5;

const LATE: f32 = 1.04;
const CARD_BOUND: f32 = 0.85;
const ROOM: f32 = 0.85;

const DOWN_AFTER: f32 = 2.0;
const UP_AFTER: f32 = 8.0;
const LONGEST_WAIT: f32 = 120.0;
const SETTLES_FOR: f32 = 2.0;
const UNDONE_WITHIN: f32 = 30.0;

const SCREEN_READ_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Figures {
    frame_ms: f32,
    load_ms: f32,
    own_ms: f32,
    wanted_ms: f32,
}

impl Figures {
    fn short(&self) -> bool {
        self.frame_ms > self.wanted_ms * LATE && self.load_ms >= self.frame_ms * CARD_BOUND
    }

    fn room_for(&self, from: f32, to: f32) -> bool {
        let grown = self.own_ms * ((to / from).powi(2) - 1.0);
        self.load_ms + grown <= self.wanted_ms * ROOM
    }
}

#[derive(Debug, PartialEq)]
struct Machine {
    chosen: f32,
    at: f32,
    short_for: f32,
    room_for: f32,
    settling: f32,
    wait: f32,
    since_up: Option<f32>,
}

impl Machine {
    fn new(chosen: f32) -> Machine {
        Machine { chosen, at: chosen, short_for: 0.0, room_for: 0.0, settling: SETTLES_FOR, wait: UP_AFTER, since_up: None }
    }

    fn scale(&mut self, chosen: f32) -> f32 {
        if chosen != self.chosen {
            *self = Machine::new(chosen);
        }
        self.at
    }

    fn next_down(&self) -> Option<f32> {
        SCALES.into_iter().find(|&s| s < self.at && s >= SMALLEST)
    }

    fn next_up(&self) -> Option<f32> {
        SCALES.into_iter().rev().find(|&s| s > self.at && s <= self.chosen)
    }

    fn serves(&self, scale: f32) -> bool {
        scale == self.chosen || (SMALLEST..self.chosen).contains(&scale)
    }

    fn others(&self) -> Vec<f32> {
        let far = |scale: f32| (scale - self.at).abs();
        let mut sizes: Vec<f32> = SCALES.into_iter().filter(|&s| s != self.at && self.serves(s)).collect();
        sizes.sort_by(|&a, &b| far(a).total_cmp(&far(b)).then(a.total_cmp(&b)));
        sizes
    }

    fn refused(&mut self, running: f32) {
        (self.at, self.since_up) = (running, None);
        self.wait = (self.wait * 2.0).min(LONGEST_WAIT);
        self.restart(self.wait);
    }

    fn restart(&mut self, settling: f32) {
        (self.short_for, self.room_for, self.settling) = (0.0, 0.0, settling);
    }

    fn round(
        &mut self,
        seconds: f32,
        running: Option<f32>,
        figures: Option<Figures>,
        fits: impl FnOnce(f32) -> bool,
    ) -> Option<f32> {
        if let Some(held) = self.since_up.as_mut() {
            *held += seconds;
            if *held > UNDONE_WITHIN {
                (self.since_up, self.wait) = (None, UP_AFTER);
            }
        }
        if running != Some(self.at) {
            self.restart(SETTLES_FOR);
            return None;
        }
        let Some(f) = figures else {
            self.restart(self.settling);
            return None;
        };
        if self.settling > 0.0 {
            self.settling -= seconds;
            return None;
        }
        if self.at > self.chosen {
            return if fits(self.chosen) { self.go(self.chosen) } else { None };
        }
        if f.short() {
            self.room_for = 0.0;
            self.short_for += seconds;
            let next = self.next_down().filter(|_| self.short_for >= DOWN_AFTER)?;
            if !fits(next) {
                return None;
            }
            if self.since_up.take().is_some() {
                self.wait = (self.wait * 2.0).min(LONGEST_WAIT);
            }
            return self.go(next);
        }
        self.short_for = 0.0;
        let Some(next) = self.next_up().filter(|&next| f.room_for(self.at, next)) else {
            self.room_for = 0.0;
            return None;
        };
        self.room_for += seconds;
        if self.room_for < self.wait || !fits(next) {
            return None;
        }
        self.since_up = Some(0.0);
        self.go(next)
    }

    fn go(&mut self, next: f32) -> Option<f32> {
        self.at = next;
        self.restart(SETTLES_FOR);
        Some(next)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Open,
    KeptSizeFirst,
    Shut,
}

pub(super) fn way(to: f32, running: Option<f32>, kept: &[f32], room_for_both: impl FnOnce() -> bool) -> Way {
    if kept.contains(&to) || room_for_both() {
        Way::Open
    } else if !kept.is_empty() {
        Way::KeptSizeFirst
    } else if running.is_some_and(|running| to < running) {
        Way::Open
    } else {
        Way::Shut
    }
}

pub(super) struct Automatic {
    machine: Machine,
    round: u64,
    since: Instant,
    presents: u32,
    evaluated: u32,
    middles: u32,
    screen: Option<(Instant, Option<Duration>)>,
}

fn with_the_middle(alone: f32, middle: f32, middles: f32) -> f32 {
    alone + middle * middles
}

impl Automatic {
    pub(super) fn new(chosen: f32) -> Automatic {
        Automatic {
            machine: Machine::new(chosen),
            round: recent::rounds(),
            since: Instant::now(),
            presents: 0,
            evaluated: 0,
            middles: 0,
            screen: None,
        }
    }

    pub(super) fn scale(&mut self, chosen: f32) -> f32 {
        self.machine.scale(chosen)
    }

    pub(super) fn serves(&self, scale: f32) -> bool {
        self.machine.serves(scale)
    }

    pub(super) fn others(&self) -> Vec<f32> {
        self.machine.others()
    }

    pub(super) fn refused(&mut self, running: f32) {
        self.machine.refused(running);
        tracing::info!(
            "DLSS 5 neural rendering (automatic): back to {:.0} %, no other size is tried for {:.0} s",
            running * 100.0,
            self.machine.wait,
        );
    }

    pub(super) fn presented(&mut self, [evaluated, middles]: [u32; 2], running: Option<f32>, fits: impl FnOnce(f32) -> bool) {
        self.presents += 1;
        self.evaluated += evaluated;
        self.middles += middles;
        let round = recent::rounds();
        if round == self.round {
            return;
        }
        self.round = round;
        let took = std::mem::replace(&mut self.since, Instant::now()).elapsed();
        let [presents, evaluated, middles] = [&mut self.presents, &mut self.evaluated, &mut self.middles].map(std::mem::take);
        let whole = evaluated * 10 >= presents * 9
            && crate::diag::capture::world_drawn_for().is_some_and(|world| world >= took);
        let figures = if whole { self.figures(took / presents, middles as f32 / presents as f32) } else { None };
        let from = self.machine.at;
        let step = self.machine.round(took.as_secs_f32().min(1.0), running, figures, fits);
        if let (Some(to), Some(f)) = (step, figures) {
            tracing::info!(
                "DLSS 5 neural rendering (automatic): the working size goes from {:.0} to {:.0} %: a frame takes {:.1} ms \
                 of the {:.1} wanted, the card works {:.1} ms on it, {:.1} of them for DLSS 5",
                from * 100.0,
                to * 100.0,
                f.frame_ms,
                f.wanted_ms,
                f.load_ms,
                f.own_ms,
            );
        }
    }

    fn figures(&mut self, frame: Duration, middles: f32) -> Option<Figures> {
        let card = recent::mean().filter(|card| card.neural > 0.0)?;
        let screen = match self.screen {
            Some((read, interval)) if read.elapsed() < SCREEN_READ_EVERY => interval,
            _ => self.screen.insert((Instant::now(), crate::host::screen_interval())).1,
        };
        let shown = screen.unwrap_or_default() * pictures_now();
        let wanted = paced_interval().max(shown);
        let ms = |time: Duration| time.as_secs_f32() * 1000.0;
        (!wanted.is_zero()).then(|| Figures {
            frame_ms: ms(frame),
            load_ms: with_the_middle(card.load, recent::again().unwrap_or_default(), middles),
            own_ms: with_the_middle(card.neural, card.neural, middles),
            wanted_ms: ms(wanted),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: f32 = 0.5;

    fn heavy() -> Option<Figures> {
        Some(Figures { frame_ms: 32.0, load_ms: 31.0, own_ms: 3.6, wanted_ms: 24.0 })
    }

    fn light() -> Option<Figures> {
        Some(Figures { frame_ms: 24.0, load_ms: 12.0, own_ms: 0.9, wanted_ms: 24.0 })
    }

    fn run(m: &mut Machine, seconds: f32, figures: Option<Figures>) -> Vec<(f32, f32)> {
        let mut steps = Vec::new();
        let mut running = m.at;
        for round in 1..=(seconds / HALF) as u32 {
            if let Some(next) = m.round(HALF, Some(running), figures, |_| true) {
                steps.push((round as f32 * HALF, next));
                running = next;
            }
        }
        steps
    }

    #[test]
    fn the_image_in_the_middle_and_its_own_pass_count_with_the_title_s_image() {
        let (title, own, middle) = (14.0, 4.0, 9.0);
        assert_eq!([0.0, 1.0].map(|middles| with_the_middle(title, middle, middles)), [14.0, 23.0]);
        let of = |middles: f32| {
            Some(Figures {
                frame_ms: 24.0,
                load_ms: with_the_middle(title, middle, middles),
                own_ms: with_the_middle(own, own, middles),
                wanted_ms: 16.7,
            })
        };
        assert_eq!(run(&mut Machine::new(1.0), 60.0, of(0.0)), [], "the card is not what makes it late");
        assert!(!run(&mut Machine::new(1.0), 60.0, of(1.0)).is_empty(), "with both images it is, and a smaller size helps");
    }

    #[test]
    fn a_card_that_falls_short_goes_down_one_size_at_a_time_and_never_under_half() {
        let mut m = Machine::new(1.0);
        assert_eq!(run(&mut m, 60.0, heavy()), [(4.0, 0.75), (8.0, 0.5)]);
        assert_eq!(m.scale(1.0), 0.5);
    }

    #[test]
    fn a_choice_under_half_is_the_players_own_and_stays() {
        let mut m = Machine::new(0.25);
        assert_eq!(run(&mut m, 60.0, heavy()), []);
        assert_eq!(run(&mut m, 60.0, light()), []);
        assert_eq!(m.scale(0.25), 0.25);
    }

    #[test]
    fn a_late_frame_the_card_does_not_make_late_changes_nothing() {
        let mut m = Machine::new(1.0);
        let processor = Figures { frame_ms: 32.0, load_ms: 20.0, own_ms: 3.6, wanted_ms: 24.0 };
        assert_eq!(run(&mut m, 60.0, Some(processor)), []);
        let held = Figures { frame_ms: 24.1, load_ms: 23.5, own_ms: 3.6, wanted_ms: 24.0 };
        assert_eq!(run(&mut m, 60.0, Some(held)), []);
        assert_eq!(run(&mut m, 60.0, None), []);
    }

    #[test]
    fn a_short_strain_is_let_pass() {
        let mut m = Machine::new(1.0);
        run(&mut m, 4.0, light());
        for _ in 0..20 {
            assert_eq!(run(&mut m, DOWN_AFTER - HALF, heavy()), []);
            assert_eq!(run(&mut m, HALF, light()), []);
        }
        assert_eq!(m.scale(1.0), 1.0);
    }

    #[test]
    fn it_goes_back_up_when_the_next_size_fits_with_room_to_spare() {
        let mut m = Machine::new(1.0);
        run(&mut m, 20.0, heavy());
        assert_eq!(run(&mut m, 60.0, light()), [(8.0, 0.75), (18.0, 1.0)]);

        let mut m = Machine::new(1.0);
        run(&mut m, 20.0, heavy());
        let near = Figures { frame_ms: 24.0, load_ms: 20.0, own_ms: 0.9, wanted_ms: 24.0 };
        assert!(!near.room_for(0.5, 0.75) && !near.short());
        assert_eq!(run(&mut m, 60.0, Some(near)), [], "it neither goes up nor down near the edge");
    }

    #[test]
    fn a_step_up_that_does_not_hold_waits_longer_each_time() {
        fn until_step(m: &mut Machine, figures: Option<Figures>) -> f32 {
            let running = m.at;
            let rounds = (1..1000).find(|_| m.round(HALF, Some(running), figures, |_| true).is_some());
            rounds.unwrap() as f32 * HALF
        }
        let mut m = Machine::new(0.75);
        run(&mut m, 20.0, heavy());
        let waits: Vec<f32> = (0..6)
            .map(|_| {
                let waited = until_step(&mut m, light());
                until_step(&mut m, heavy());
                waited
            })
            .collect();
        assert_eq!(waits, [8.0, 18.0, 34.0, 66.0, 122.0, 122.0]);

        until_step(&mut m, light());
        run(&mut m, UNDONE_WITHIN + 1.0, light());
        assert_eq!((m.at, m.wait), (0.75, UP_AFTER), "a step up that held forgets the ones that did not");
    }

    #[test]
    fn nothing_moves_while_a_size_is_being_made_or_cannot_be() {
        let mut m = Machine::new(1.0);
        run(&mut m, 4.0, heavy());
        assert_eq!(m.at, 0.75);
        for _ in 0..40 {
            assert_eq!(m.round(HALF, Some(1.0), heavy(), |_| true), None);
            assert_eq!(m.round(HALF, None, heavy(), |_| true), None);
        }

        let mut m = Machine::new(1.0);
        for _ in 0..40 {
            assert_eq!(m.round(HALF, Some(1.0), heavy(), |_| false), None);
        }
        assert_eq!(m.round(HALF, Some(1.0), heavy(), |_| true), Some(0.75), "as soon as there is room beside it");
    }

    #[test]
    fn a_full_card_never_keeps_it_from_going_down_and_never_lets_it_go_up() {
        fn run_full(m: &mut Machine, seconds: f32, figures: Option<Figures>, mut kept: Vec<f32>) -> Vec<(f32, f32)> {
            let mut steps = Vec::new();
            for round in 1..=(seconds / HALF) as u32 {
                let running = Some(m.at);
                let mut crowded = false;
                let step = m.round(HALF, running, figures, |to| {
                    let way = way(to, running, &kept, || false);
                    crowded = way == Way::KeptSizeFirst;
                    way == Way::Open
                });
                if crowded {
                    kept.clear();
                }
                steps.extend(step.map(|to| (round as f32 * HALF, to)));
            }
            steps
        }
        let mut m = Machine::new(1.0);
        assert_eq!(run_full(&mut m, 60.0, heavy(), vec![]), [(4.0, 0.75), (8.0, 0.5)]);
        assert_eq!(run_full(&mut m, 60.0, light(), vec![]), []);

        let mut m = Machine::new(1.0);
        run(&mut m, 4.0, heavy());
        assert_eq!(run_full(&mut m, 60.0, heavy(), vec![1.0]), [(4.5, 0.5)], "the size kept for later goes first");
        assert_eq!(run_full(&mut m, 60.0, light(), vec![0.75]), [(8.0, 0.75)], "a size still there needs no room");

        let mut m = Machine::new(1.0);
        assert_eq!(run_full(&mut m, 60.0, heavy(), vec![0.75, 0.5]), [(4.0, 0.75), (8.0, 0.5)], "nor do two");
    }

    #[test]
    fn the_sizes_kept_are_those_it_may_go_to_the_nearest_first() {
        let mut m = Machine::new(1.0);
        assert_eq!(m.others(), [0.75, 0.5]);
        run(&mut m, 4.0, heavy());
        assert_eq!((m.at, m.others()), (0.75, vec![0.5, 1.0]), "the lower one of two as near");
        run(&mut m, 4.0, heavy());
        assert_eq!((m.at, m.others()), (0.5, vec![0.75, 1.0]));
        assert_eq!(m.scale(0.75), 0.75);
        assert_eq!(m.others(), [0.5]);
        assert!(m.serves(0.75) && m.serves(0.5) && !m.serves(1.0) && !m.serves(0.25));
        for own in [0.5, 0.25] {
            assert_eq!(m.scale(own), own);
            assert!(m.others().is_empty() && m.serves(own), "nothing under half, nor over the player's own");
        }
    }

    #[test]
    fn a_refused_size_leaves_the_running_one_and_is_tried_again_later_each_time() {
        let mut m = Machine::new(1.0);
        assert_eq!(run(&mut m, 4.0, heavy()), [(4.0, 0.75)]);
        for wait in [16.0, 32.0, 64.0, LONGEST_WAIT, LONGEST_WAIT] {
            m.refused(1.0);
            assert_eq!((m.at, m.wait), (1.0, wait));
            assert_eq!(run(&mut m, wait + DOWN_AFTER, heavy()), [(wait + DOWN_AFTER, 0.75)]);
        }
        assert_eq!(run(&mut m, 4.0, heavy()), [(4.0, 0.5)], "the size that was made is followed as before");

        let mut m = Machine::new(1.0);
        run(&mut m, 4.0, heavy());
        assert_eq!(run(&mut m, 10.0, light()), [(10.0, 1.0)]);
        m.refused(0.75);
        assert_eq!((m.at, m.since_up), (0.75, None));
        assert_eq!(run(&mut m, 40.0, light()), [(32.0, 1.0)], "a refused step up as well");
        assert_eq!(m.scale(0.75), 0.75);
        assert_eq!(m.wait, UP_AFTER, "another choice of the player waits no more than the first");

        let mut m = Machine::new(0.5);
        m.refused(1.0);
        assert_eq!(run(&mut m, 60.0, light()), [(16.5, 0.5)], "the player's own size comes back by itself");
    }

    fn plays(own_ms: f32, game_ms: f32, wanted_ms: f32) -> (Machine, Vec<(f32, f32)>) {
        let mut m = Machine::new(1.0);
        let mut steps = Vec::new();
        for round in 1..=1200 {
            let wobble = 1.0 + 0.03 * (round as f32 * 0.7).sin();
            let own = cost(own_ms, m.at);
            let load = (game_ms + own) * wobble;
            let figures = Figures { frame_ms: load.max(wanted_ms), load_ms: load, own_ms: own * wobble, wanted_ms };
            let running = Some(m.at);
            steps.extend(m.round(HALF, running, Some(figures), |_| true).map(|to| (round as f32 * HALF, to)));
        }
        (m, steps)
    }

    fn cost(at_full_size: f32, scale: f32) -> f32 {
        at_full_size * (0.315 + 0.685 * scale * scale)
    }

    #[test]
    fn a_smaller_size_costs_what_an_rtx_5080_took() {
        for (scale, took) in [(1.0, 3.5), (0.75, 2.45), (0.5, 1.7)] {
            assert!((cost(3.5, scale) - took).abs() < 0.05, "{took} ms for a picture of 1440 lines at {scale}");
        }
    }

    #[test]
    fn from_an_rtx_4060_to_a_4090_it_settles_on_the_largest_size_that_holds() {
        let cards = [
            ("4090", [3.3, 6.0]),
            ("4080", [4.8, 10.2]),
            ("4070 Ti", [6.3, 12.4]),
            ("4070", [7.7, 17.0]),
            ("4060 Ti", [11.5, 22.5]),
            ("4060", [14.5, 33.0]),
        ];
        for (name, in_1440p) in cards.into_iter().flat_map(|(name, both)| both.map(|ms| (name, ms))) {
            for (lines, pixels) in [(1080, 0.5625), (1440, 1.0), (2160, 2.25)] {
                for wanted in [1000.0 / 60.0, 1000.0 / 40.0, 1000.0 / 30.0] {
                    for share in 6..=24 {
                        let (own, game) = (in_1440p * pixels, wanted * share as f32 * 0.05);
                        let (m, steps) = plays(own, game, wanted);
                        let told = format!("RTX {name}, {lines} lines, {game:.1} of {wanted:.1} ms: {steps:?}");
                        let mut before = 1.0;
                        for &(at, to) in &steps {
                            assert!(to < before && game + cost(own, before) > wanted, "{told}, at {at} s");
                            before = to;
                        }
                        let late = |scale: f32| (game + cost(own, scale)) * 1.03 > wanted * LATE;
                        assert!(m.at == 1.0 || late(SCALES.into_iter().rfind(|&s| s > m.at).unwrap()), "{told}");
                        assert!(m.at == SMALLEST || game + cost(own, m.at) <= wanted * (LATE + 0.03), "{told}");
                    }
                }
            }
        }
    }

    #[test]
    fn another_choice_of_the_player_starts_at_that_size() {
        let mut m = Machine::new(1.0);
        run(&mut m, 20.0, heavy());
        assert_eq!(m.scale(0.75), 0.75);
        assert_eq!(m, Machine::new(0.75));
        assert_eq!(m.scale(1.0), 1.0);
    }
}
