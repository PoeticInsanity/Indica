// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

const MARGIN: f64 = 1.01;
const CALM: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(100);
const MOST_OWED: f64 = 1.0;

#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    pub(super) on: bool,
    pub(super) unsettled: bool,
    pub(super) wanted: bool,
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
}

pub(super) struct Rule {
    before: Option<Instant>,
    calm_until: Option<Instant>,
    owed: f64,
}

impl Rule {
    pub(super) const fn new() -> Rule {
        Rule { before: None, calm_until: None, owed: 0.0 }
    }

    pub(super) fn step(&mut self, now: Instant, seen: Seen, a_second: f64) -> Step {
        let took =
            self.before.replace(now).map(|before| now.saturating_duration_since(before)).filter(|&took| took < PAUSE);
        if seen.unsettled || took.is_none() {
            self.calm_until = Some(now + CALM);
        }
        self.owed += took.map_or(0.0, |took| took.as_secs_f64() * a_second * MARGIN);
        let why = if !seen.on {
            Why::Off
        } else if self.calm_until.is_some_and(|until| now < until) {
            Why::Calm
        } else if seen.wanted {
            Why::Wanted
        } else if self.owed >= 1.0 {
            Why::Due
        } else {
            return Step::Rest;
        };
        self.owed = if why == Why::Due { (self.owed - 1.0).min(MOST_OWED) } else { 0.0 };
        Step::Run(why)
    }
}

#[cfg(test)]
pub(super) const ON: Seen = Seen { on: true, unsettled: false, wanted: false };

#[cfg(test)]
fn play(rule: &mut Rule, at: &mut Instant, pictures_s: impl IntoIterator<Item = f64>, seen: Seen) -> Vec<Step> {
    let mut picture = |took: f64| {
        *at += Duration::from_secs_f64(took);
        rule.step(*at, seen, 30.0)
    };
    pictures_s.into_iter().map(&mut picture).collect()
}

#[cfg(test)]
pub(super) fn settled(now: Instant) -> Rule {
    let (mut rule, mut at) = (Rule::new(), now - Duration::from_secs(3));
    play(&mut rule, &mut at, std::iter::repeat_n(0.01, 300), ON);
    rule
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(steps: &[Step]) -> usize {
        steps.iter().filter(|step| **step != Step::Rest).count()
    }

    fn longest_rest(steps: &[Step]) -> usize {
        steps.split(|step| *step != Step::Rest).map(<[Step]>::len).max().unwrap_or(0)
    }

    #[test]
    fn it_keeps_thirty_runs_a_second_whatever_the_length_of_the_pictures() {
        for (fps, rests) in [(20.0, 0), (28.0, 0), (30.0, 0), (45.0, 1), (60.0, 1), (67.0, 2), (100.0, 3), (144.0, 4)] {
            let now = Instant::now();
            let (mut rule, mut at) = (settled(now), now);
            let steps = play(&mut rule, &mut at, std::iter::repeat_n(1.0 / fps, 20 * fps as usize), ON);
            let a_second = runs(&steps) as f64 / 20.0;
            let least = fps.min(30.0);
            assert!((least..least + 0.5).contains(&a_second), "{a_second} runs a second at {fps}");
            assert_eq!(longest_rest(&steps), rests, "at {fps}");
        }
    }

    #[test]
    fn at_thirty_pictures_a_second_uneven_ones_never_rest() {
        let now = Instant::now();
        let (mut rule, mut at) = (settled(now), now);
        let uneven = (0..900).map(|k| (1.0 + 0.2 * f64::from([1, 0, -1, 1, -1, 0][k % 6])) / 30.0);
        assert_eq!(runs(&play(&mut rule, &mut at, uneven, ON)), 900);
    }

    #[test]
    fn a_long_picture_gives_back_the_runs_it_lost() {
        let now = Instant::now();
        let (mut rule, mut at) = (settled(now), now);
        while play(&mut rule, &mut at, [0.01], ON)[0] == Step::Rest {}
        let due = Step::Run(Why::Due);
        assert_eq!(play(&mut rule, &mut at, [0.07, 0.01], ON), [due, due]);
        assert_eq!(play(&mut rule, &mut at, [0.01; 2], ON), [Step::Rest; 2]);
    }

    #[test]
    fn two_calm_seconds_follow_the_start_a_load_and_a_jump() {
        let first_rest = |rule: &mut Rule, at: &mut Instant| {
            let steps = play(rule, at, std::iter::repeat_n(0.01, 400), ON);
            steps.iter().position(|step| *step == Step::Rest).expect("a picture that rests")
        };
        let (mut rule, mut at) = (Rule::new(), Instant::now());
        assert!((199..203).contains(&first_rest(&mut rule, &mut at)), "the start");
        assert_eq!(play(&mut rule, &mut at, [0.4], ON), [Step::Run(Why::Calm)]);
        assert!((199..203).contains(&first_rest(&mut rule, &mut at)), "a load");
        assert_eq!(play(&mut rule, &mut at, [0.01], Seen { unsettled: true, ..ON }), [Step::Run(Why::Calm)]);
        assert!((199..203).contains(&first_rest(&mut rule, &mut at)), "a jump");
    }

    #[test]
    fn what_the_title_asks_runs_at_once_and_the_switch_off_runs_every_picture() {
        let now = Instant::now();
        let (mut rule, mut at) = (settled(now), now);
        for (seen, why) in [(Seen { wanted: true, ..ON }, Why::Wanted), (Seen { on: false, ..ON }, Why::Off)] {
            assert_eq!(play(&mut rule, &mut at, [0.01; 9], seen), [Step::Run(why); 9]);
            assert_eq!(
                play(&mut rule, &mut at, [0.01; 4], ON),
                [Step::Rest, Step::Rest, Step::Rest, Step::Run(Why::Due)]
            );
        }
    }
}
