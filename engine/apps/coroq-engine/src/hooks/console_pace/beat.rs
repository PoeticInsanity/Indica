// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use coroq_hle::diag::rested_frames::Turn;

const WITH_RAYS_S: f64 = 1.0 / 30.0;
const WITHOUT_RAYS_S: f64 = 1.0 / 60.0;
const ALLOWED: f64 = 1.01;
const LATE: f64 = 1.2;
const SLOW: f64 = 0.75;
const CALM: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(100);
const SMOOTHED_OVER_S: f64 = 0.25;
const A_HITCH: f64 = 1.5;

#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    pub(super) on: bool,
    pub(super) unsettled: bool,
    pub(super) wanted_now: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Rest,
    Run(Why),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    Due,
    Off,
    Calm,
    Wanted,
    Slow,
    Late,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Share {
    runs: u32,
    of: u32,
}

impl Share {
    const ALL: Share = Share { runs: 1, of: 1 };
    const TWO_OF_THREE: Share = Share { runs: 2, of: 3 };

    fn of_pictures(in_the_consoles_one: f64) -> Share {
        match in_the_consoles_one {
            pictures if pictures >= 2.0 => Share { runs: 1, of: pictures as u32 },
            pictures if pictures >= 1.5 => Share::TWO_OF_THREE,
            _ => Share::ALL,
        }
    }

    fn rests(self) -> bool {
        self.runs < self.of
    }

    fn rests_less_than(self, other: Share) -> bool {
        self.runs * other.of > other.runs * self.of
    }

    fn place(self, picture: u32) -> u32 {
        picture % self.of
    }

    fn runs_at(self, picture: u32, rank: u32) -> bool {
        (self.place(picture) + self.of - rank.min(self.of - 1)) % self.of < self.runs
    }

    fn longest_pause_s(self, console_s: f64) -> f64 {
        LATE * console_s * if self.runs > 1 { f64::from(2 * self.runs) / f64::from(self.of) } else { 1.0 }
    }
}

pub(super) struct Beat {
    before: Option<Instant>,
    calm_until: Option<Instant>,
    share: Share,
    no_more_until: Option<Instant>,
    picture_s: f64,
    last_s: f64,
    picture: u32,
    rays: bool,
}

fn calm(until: Option<Instant>, now: Instant) -> bool {
    until.is_some_and(|until| now < until)
}

impl Beat {
    pub(super) const fn new() -> Beat {
        Beat {
            before: None,
            calm_until: None,
            share: Share::ALL,
            no_more_until: None,
            picture_s: 0.0,
            last_s: 0.0,
            picture: 0,
            rays: true,
        }
    }

    pub(super) fn begins(&mut self, now: Instant) {
        let took = self.before.replace(now).map(|before| now.saturating_duration_since(before));
        match took.filter(|&took| took < PAUSE) {
            Some(took) => self.pictures_take(now, took.as_secs_f64()),
            None => (self.picture_s, self.calm_until) = (0.0, Some(now + CALM)),
        }
        self.picture = self.picture.wrapping_add(1);
    }

    pub(super) fn settles(&mut self, now: Instant, cut: bool, rays: bool) {
        if cut || rays != self.rays {
            (self.rays, self.calm_until) = (rays, Some(now + CALM));
        }
    }

    pub(super) fn calm(&self, now: Instant) -> bool {
        calm(self.calm_until, now)
    }

    pub(super) fn may_rest(&self, now: Instant) -> bool {
        self.share().rests() && !self.calm(now)
    }

    fn pictures_take(&mut self, now: Instant, took_s: f64) {
        self.last_s = took_s;
        self.picture_s = match self.picture_s {
            0.0 => took_s,
            known => {
                let took_s = took_s.min(A_HITCH * known);
                known + (took_s - known) * (1.0 - (-took_s / SMOOTHED_OVER_S).exp())
            }
        };
        let asked = Share::of_pictures(ALLOWED * self.console_s() / self.picture_s);
        if !self.share.rests_less_than(asked) {
            (self.share, self.no_more_until) = (asked, Some(now + CALM));
        } else if !calm(self.no_more_until, now) {
            self.share = asked;
        }
    }

    fn console_s(&self) -> f64 {
        if self.rays { WITH_RAYS_S } else { WITHOUT_RAYS_S }
    }

    fn share(&self) -> Share {
        let slow = self.picture_s <= 0.0 || self.last_s > SLOW * self.console_s();
        if slow { Share::ALL } else { self.share }
    }

    pub(super) fn turn(&self, steps: &[Option<Step>]) -> Option<Turn> {
        let mut steps = steps.iter().flatten().filter(|step| **step != Step::Run(Why::Off)).peekable();
        let share = self.share();
        let in_turn = steps.peek().is_some() && steps.all(|step| matches!(step, Step::Rest | Step::Run(Why::Due)));
        in_turn.then(|| Turn::new(share.place(self.picture), share.of)).flatten()
    }
}

pub(super) struct Rule {
    rank: u32,
    ran: Option<Instant>,
    rested: u32,
    calm_until: Option<Instant>,
}

impl Rule {
    pub(super) const fn of_rank(rank: u32) -> Rule {
        Rule { rank, ran: None, rested: 0, calm_until: None }
    }

    pub(super) fn choose(&mut self, now: Instant, beat: &Beat, seen: Seen) -> Step {
        if seen.unsettled {
            self.calm_until = Some(now + CALM);
        }
        let share = beat.share();
        let since_s = self.ran.map_or(f64::INFINITY, |ran| now.saturating_duration_since(ran).as_secs_f64());
        if !seen.on {
            Step::Run(Why::Off)
        } else if beat.calm(now) || calm(self.calm_until, now) {
            Step::Run(Why::Calm)
        } else if seen.wanted_now {
            Step::Run(Why::Wanted)
        } else if !share.rests() {
            Step::Run(Why::Slow)
        } else if share.runs_at(beat.picture, self.rank) {
            Step::Run(Why::Due)
        } else if self.rested >= share.of - share.runs || since_s + beat.picture_s > share.longest_pause_s(beat.console_s()) {
            Step::Run(Why::Late)
        } else {
            Step::Rest
        }
    }

    pub(super) fn did(&mut self, now: Instant, step: Step) {
        match step {
            Step::Rest => self.rested += 1,
            Step::Run(_) => (self.ran, self.rested) = (Some(now), 0),
        }
    }
}

#[cfg(test)]
pub(super) mod for_test {
    use super::*;

    pub(in super::super) const ON: Seen = Seen { on: true, unsettled: false, wanted_now: false };

    pub(in super::super) struct Played<const LEVERS: usize> {
        pub(in super::super) beat: Beat,
        pub(in super::super) rules: [Rule; LEVERS],
        pub(in super::super) at: Instant,
    }

    impl<const LEVERS: usize> Played<LEVERS> {
        pub(in super::super) fn new(ranks: [u32; LEVERS]) -> Self {
            Played { beat: Beat::new(), rules: ranks.map(Rule::of_rank), at: Instant::now() - Duration::from_secs(3) }
        }

        pub(in super::super) fn settled(ranks: [u32; LEVERS], fps: f64) -> Self {
            let mut played = Self::new(ranks);
            played.play(std::iter::repeat_n(1.0 / fps, (3.0 * fps) as usize), ON);
            played
        }

        pub(in super::super) fn play(&mut self, pictures_s: impl IntoIterator<Item = f64>, seen: Seen) -> Vec<[Step; LEVERS]> {
            let mut picture = |took: f64| {
                self.at += Duration::from_secs_f64(took);
                self.beat.begins(self.at);
                std::array::from_fn(|lever| {
                    let step = self.rules[lever].choose(self.at, &self.beat, seen);
                    self.rules[lever].did(self.at, step);
                    step
                })
            };
            pictures_s.into_iter().map(&mut picture).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::for_test::{ON, Played};
    use super::*;

    fn runs<const LEVERS: usize>(steps: &[[Step; LEVERS]], lever: usize) -> usize {
        steps.iter().filter(|step| step[lever] != Step::Rest).count()
    }

    fn longest_rest<const LEVERS: usize>(steps: &[[Step; LEVERS]], lever: usize) -> usize {
        steps.split(|step| step[lever] != Step::Rest).map(<[_]>::len).max().unwrap_or_default()
    }

    #[test]
    fn nothing_rests_under_forty_five_pictures_a_second_and_never_under_thirty_runs() {
        let never = [28.0, 40.0, 44.0].map(|fps| (fps, 1, 1));
        let two_of_three = [45.0, 50.0, 55.0, 59.0].map(|fps| (fps, 2, 3));
        let paces = [(59.94, 2), (60.0, 2), (75.0, 2), (89.0, 2), (91.0, 3), (100.0, 3), (144.0, 4)];
        for (fps, ran, of) in never.into_iter().chain(two_of_three).chain(paces.map(|(fps, of)| (fps, 1, of))) {
            let mut played = Played::settled([0, 1, 2], fps);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), ON);
            assert_eq!([0, 1, 2].map(|lever| runs(&steps, lever)), [1200 * ran / of; 3], "at {fps}");
            assert_eq!([0, 1, 2].map(|lever| longest_rest(&steps, lever)), [of - ran; 3], "at {fps}");
            assert!(of == 1 || fps * ran as f64 / of as f64 >= 29.9);
        }
    }

    #[test]
    fn of_three_pictures_each_one_leaves_another_lever_at_rest() {
        let mut played = Played::settled([0, 1, 2], 50.0);
        for step in played.play(std::iter::repeat_n(0.02, 60), ON) {
            assert_eq!(step.iter().filter(|step| **step == Step::Rest).count(), 1, "{step:?}");
        }
    }

    #[test]
    fn a_picture_has_a_place_in_the_turn_while_every_lever_that_is_on_keeps_to_it() {
        for (fps, ran, of) in [(50.0, 2, 3), (66.0, 1, 2), (100.0, 1, 3)] {
            let mut played = Played::settled([0], fps);
            let mut place = || {
                let step = played.play([1.0 / fps], ON)[0][0];
                let turn = played.beat.turn(&[Some(step), None]).expect("a turn");
                assert_eq!((turn.place < ran, turn.of), (step != Step::Rest, of), "at {fps}");
                turn.place
            };
            let places: Vec<_> = (0..2 * of).map(|_| place()).collect();
            assert!(places.windows(2).all(|two| two[1] == (two[0] + 1) % of), "{places:?}");
            let kept = |steps: &[Option<Step>]| played.beat.turn(steps).is_some();
            assert!(kept(&[Some(Step::Rest), Some(Step::Run(Why::Off))]));
            assert!(!kept(&[Some(Step::Run(Why::Off)), None]) && !kept(&[]));
            for why in [Why::Calm, Why::Wanted, Why::Slow, Why::Late] {
                assert!(!kept(&[Some(Step::Rest), Some(Step::Run(why))]), "{why:?}");
            }
        }
        assert_eq!(Played::settled([0], 40.0).beat.turn(&[Some(Step::Run(Why::Due))]), None);
    }

    #[test]
    fn without_rays_the_console_shows_sixty_so_nothing_rests_under_ninety() {
        for (fps, ran, of) in [(60.0, 1, 1), (88.0, 1, 1), (100.0, 2, 3), (117.0, 2, 3), (120.0, 1, 2), (240.0, 1, 4)] {
            let mut played = Played::new([0, 1]);
            played.beat.settles(played.at, false, false);
            played.play(std::iter::repeat_n(1.0 / fps, (3.0 * fps) as usize), ON);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), ON);
            assert_eq!([0, 1].map(|lever| runs(&steps, lever)), [1200 * ran / of; 2], "at {fps}");
        }
    }

    #[test]
    fn what_rests_is_shared_out_so_that_no_picture_does_it_all() {
        for (fps, one_in, together) in [(75.0, 2, [1, 2]), (100.0, 3, [1, 1]), (144.0, 4, [0, 1])] {
            let mut played = Played::settled([0, 1, 2], fps);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 12 * one_in), ON);
            let at_work = steps.iter().map(|step| step.iter().filter(|step| **step != Step::Rest).count());
            let (least, most) = (at_work.clone().min(), at_work.max());
            assert_eq!([least, most], together.map(Some), "at {fps}: {steps:?}");
        }
    }

    #[test]
    fn uneven_pictures_still_take_turns_one_by_one() {
        let mut played = Played::settled([0, 1], 66.0);
        let uneven = (0..600).map(|k| (1.0 + 0.12 * f64::from([0, 1, -1, 1, 0, -1][k % 6])) / 66.0);
        let steps = played.play(uneven, ON);
        assert_eq!([0, 1].map(|lever| runs(&steps, lever)), [300; 2]);
        assert!(steps.iter().all(|step| (step[0] == Step::Rest) != (step[1] == Step::Rest)));
        assert_eq!([0, 1].map(|lever| longest_rest(&steps, lever)), [1; 2]);
    }

    #[test]
    fn a_pace_between_two_shares_never_leaves_more_than_the_consoles_time() {
        for (fps, most) in [(90.0, 2), (59.4, 1), (44.6, 1)] {
            let mut played = Played::settled([0, 1, 2], fps);
            let swaying = (0..4000).map(|k| (1.0 + 0.04 * (f64::from(k) / 17.0).sin()) / fps);
            let steps = played.play(swaying, ON);
            for lever in 0..3 {
                let a_second = runs(&steps, lever) as f64 * fps / 4000.0;
                assert!(a_second > 29.2, "{lever} at {fps}: {a_second}");
                assert!(longest_rest(&steps, lever) <= most, "{lever} at {fps}: {}", longest_rest(&steps, lever));
            }
        }
    }

    #[test]
    fn a_pace_at_the_edge_keeps_to_the_share_that_rests_less() {
        for (fps, edge_of) in [(59.4, 3), (89.1, 2)] {
            let mut played = Played::settled([0], 1.03 * fps);
            let mut of = move |seconds: f64, faster: f64| {
                let picture_s = 1.0 / (fps * faster);
                played.play(std::iter::repeat_n(picture_s, (seconds / picture_s) as usize), ON);
                played.beat.share().of
            };
            let above = of(1.0, 1.03);
            assert_ne!(above, edge_of, "at {fps}");
            for _ in 0..8 {
                assert_eq!([of(0.7, 0.98), of(0.7, 1.02)], [edge_of; 2], "at {fps}");
            }
            assert_eq!([of(1.0, 1.03), of(1.2, 1.03)], [edge_of, above], "at {fps}");
        }
    }

    #[test]
    fn one_long_picture_does_not_change_the_share() {
        for (fps, long_s) in [(66.0, 0.04), (66.0, 0.09), (50.0, 0.09), (100.0, 0.03)] {
            let mut played = Played::settled([0], fps);
            let share = played.beat.share();
            played.play([long_s, 1.0 / fps], ON);
            assert_eq!(played.beat.share(), share, "{long_s} at {fps}");
        }
    }

    #[test]
    fn under_forty_pictures_a_second_nothing_rests_from_the_first_of_them_on() {
        for fps in [39.9, 38.0, 33.0, 30.0, 25.0, 20.0, 12.0] {
            for before in 0..3 {
                let mut played = Played::settled([0, 1, 2], 100.0);
                played.play(std::iter::repeat_n(0.01, before), ON);
                let steps = played.play(std::iter::repeat_n(1.0 / fps, 400), ON);
                assert!(steps.iter().flatten().all(|step| *step != Step::Rest), "at {fps}: {:?}", &steps[..8]);
                assert!(!played.beat.may_rest(played.at));
            }
        }
        let played = Played::settled([0], 100.0);
        assert!(played.beat.may_rest(played.at));
    }

    #[test]
    fn a_long_picture_is_followed_by_a_run() {
        let after_a_run = || {
            let mut played = Played::settled([0], 100.0);
            while played.play([0.01], ON)[0] != [Step::Run(Why::Due)] {}
            played
        };
        assert_eq!(after_a_run().play([0.036], ON), [[Step::Run(Why::Slow)]]);
        assert_eq!(after_a_run().play([0.01, 0.024], ON), [[Step::Rest], [Step::Run(Why::Late)]]);
    }

    #[test]
    fn two_calm_seconds_follow_the_start_a_load_a_cut_and_a_change() {
        let first_rest = |played: &mut Played<1>| {
            let steps = played.play(std::iter::repeat_n(0.01, 400), ON);
            steps.iter().position(|step| step[0] == Step::Rest).expect("a picture that rests")
        };
        let mut played = Played::new([0]);
        assert!((199..204).contains(&first_rest(&mut played)), "the start");
        assert_eq!(played.play([0.4], ON), [[Step::Run(Why::Calm)]]);
        assert!((199..204).contains(&first_rest(&mut played)), "a load");
        assert_eq!(played.play([0.01], Seen { unsettled: true, ..ON }), [[Step::Run(Why::Calm)]]);
        assert!((199..204).contains(&first_rest(&mut played)), "what the lever itself saw");
        played.beat.settles(played.at, true, true);
        assert!((198..204).contains(&first_rest(&mut played)), "a cut");
        played.beat.settles(played.at, false, true);
        assert!(first_rest(&mut played) < 3, "nothing changed");
    }

    #[test]
    fn a_picture_that_needs_them_runs_and_the_next_ones_rest_again() {
        let mut played = Played::settled([0], 100.0);
        while played.play([0.01], ON)[0] != [Step::Run(Why::Due)] {}
        for _ in 0..6 {
            assert_eq!(played.play([0.01], Seen { wanted_now: true, ..ON }), [[Step::Run(Why::Wanted)]]);
        }
        assert_eq!(played.play([0.01; 3], ON), [[Step::Rest], [Step::Rest], [Step::Run(Why::Due)]]);
    }

    #[test]
    fn off_runs_every_picture_and_on_again_needs_no_calm() {
        let mut played = Played::settled([0], 100.0);
        while played.play([0.01], ON)[0] != [Step::Run(Why::Due)] {}
        let off = played.play([0.01; 51], Seen { on: false, ..ON });
        assert!(off.iter().all(|step| *step == [Step::Run(Why::Off)]));
        assert_eq!(played.play([0.01; 3], ON), [[Step::Rest], [Step::Rest], [Step::Run(Why::Due)]]);
    }
}
