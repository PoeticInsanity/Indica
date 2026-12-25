// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use super::clock::{READ_AFTER, Took};

const FRAMES: u64 = 4;
const TURNS: usize = 7;
const OVER: u64 = TURNS as u64 * FRAMES + READ_AFTER + FRAMES;
const REST: Duration = Duration::from_secs(10);
const SHARE: f64 = 0.95;
const LEAST_MS: f64 = 0.03;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Way {
    pub(crate) twice: bool,
    pub(super) turn: Option<usize>,
}

impl Way {
    pub(crate) fn always(twice: bool) -> Way {
        Way { twice, turn: None }
    }

    pub(crate) fn on_trial(&self) -> bool {
        self.turn.is_some()
    }
}

struct Trial {
    from: u64,
    twins: usize,
    turns: [Took; TURNS],
}

impl Trial {
    fn better(&self, twice: bool) -> bool {
        if self.turns[1..].iter().any(|took| took.frames == 0) {
            return false;
        }
        let pairs = [1, 3, 5].map(|n| [self.turns[n].each(), self.turns[n + 1].each()]);
        let pairs = pairs.map(|[title, both]| if twice { [title, both] } else { [both, title] });
        let [now, other] = pairs.iter().fold([0.0; 2], |sum, pair| [sum[0] + pair[0] / 3.0, sum[1] + pair[1] / 3.0]);
        pairs.iter().filter(|[now, other]| other < now).count() >= 2 && other < now * SHARE - LEAST_MS
    }
}

#[derive(Default)]
pub(super) struct Choice {
    pub(super) twice: bool,
    trial: Option<Trial>,
    rests_until: Duration,
}

impl Choice {
    pub(super) fn way(&mut self, frame: u64, now: Duration, twins: impl Fn() -> usize) -> Option<Way> {
        if self.trial.as_ref().is_some_and(|trial| frame >= trial.from + OVER)
            && let Some(trial) = self.trial.take()
        {
            self.twice ^= trial.twins == twins() && trial.better(!self.twice);
            self.rests_until = now + REST;
        }
        if self.trial.is_none() && now >= self.rests_until {
            let begun = Some(twins()).filter(|&twins| twins > 0);
            self.trial = begun.map(|twins| Trial { from: frame, twins, turns: Default::default() });
        }
        let turn = self.trial.as_ref().map(|trial| (frame.saturating_sub(trial.from) / FRAMES) as usize);
        match turn.filter(|&turn| turn < TURNS) {
            Some(turn) => Some(Way { twice: turn % 2 == 0, turn: Some(turn) }),
            None => self.twice.then_some(Way::always(true)),
        }
    }

    pub(super) fn took(&mut self, turn: usize, frame: u64, ms: f64) {
        if let Some(trial) = self.trial.as_mut().filter(|trial| frame >= trial.from) {
            trial.turns[turn].add(frame, ms);
        }
    }
}

#[cfg(test)]
impl Choice {
    pub(super) fn seen(&self, turn: usize) -> Took {
        self.trial.as_ref().expect("a trial").turns[turn]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Card {
        choice: Choice,
        frame: u64,
        twins: usize,
        title: f64,
        twice: f64,
    }

    impl Card {
        fn new(title: f64, twice: f64) -> Card {
            Card { choice: Choice::default(), frame: 100, twins: 40, title, twice }
        }

        fn frames(&mut self, frames: u64, read: bool) -> Vec<Option<bool>> {
            (0..frames)
                .map(|_| {
                    self.frame += 1;
                    let way = self.choice.way(self.frame, Duration::from_millis(self.frame * 16), || self.twins);
                    if let Some(Way { twice, turn: Some(turn) }) = way
                        && read
                    {
                        self.choice.took(turn, self.frame, if twice { self.twice } else { self.title });
                    }
                    way.map(|way| way.twice)
                })
                .collect()
        }
    }

    const TRIAL: u64 = OVER + 1;

    #[test]
    fn a_trial_takes_turns_and_the_better_way_stays() {
        let mut card = Card::new(2.0, 1.2);
        let ways = card.frames(TURNS as u64 * FRAMES, true);
        assert_eq!(ways.iter().filter(|way| **way == Some(true)).count(), 16);
        assert_eq!(ways.iter().filter(|way| **way == Some(false)).count(), 12);
        assert_eq!(card.frames(OVER - TURNS as u64 * FRAMES, true), vec![None; (OVER - TURNS as u64 * FRAMES) as usize]);
        assert_eq!(card.frames(1, true), [Some(true)]);
        assert!(card.choice.twice && card.choice.trial.is_none());
        (card.title, card.twice) = (0.5, 0.8);
        assert!(card.frames(700, true).contains(&Some(false)), "another trial");
        assert!(!card.choice.twice, "and it goes back");
    }

    #[test]
    fn no_trial_begins_before_a_pipeline_may_go_twice() {
        let mut card = Card::new(2.0, 1.2);
        card.twins = 0;
        assert_eq!(card.frames(50, true), [None; 50]);
        card.twins = 1;
        assert_eq!(card.frames(1, true), [Some(true)]);
    }

    #[test]
    fn it_changes_at_most_once_in_ten_seconds() {
        let mut card = Card::new(2.0, 1.2);
        card.frames(TRIAL, true);
        assert!(card.choice.twice);
        (card.title, card.twice) = (0.5, 0.8);
        assert!(card.frames(600, true).iter().all(|way| *way == Some(true)));
        assert!(card.choice.twice && card.choice.trial.is_none());
    }

    #[test]
    fn a_small_gain_a_late_time_or_new_pipelines_change_nothing() {
        for (title, twice) in [(2.0, 1.95), (0.1, 0.08), (1.0, 1.0), (1.0, 3.0)] {
            let mut card = Card::new(title, twice);
            card.frames(TRIAL, true);
            assert!(!card.choice.twice, "{title} and {twice}");
        }
        let mut late = Card::new(2.0, 1.2);
        late.frames(TRIAL, false);
        assert!(!late.choice.twice);
        let mut new = Card::new(2.0, 1.2);
        new.frames(20, true);
        new.twins += 1;
        new.frames(TRIAL - 20, true);
        assert!(!new.choice.twice);
    }

    #[test]
    fn one_turn_out_of_three_may_say_otherwise() {
        let turn = |ms| Took { ms, frames: 1, ..Took::default() };
        let better = |times: [f64; TURNS]| Trial { from: 0, twins: 0, turns: times.map(turn) }.better(true);
        assert!(better([9.0, 2.0, 1.0, 2.0, 1.0, 1.5, 1.6]));
        assert!(!better([9.0, 4.0, 1.0, 1.0, 1.1, 1.0, 1.1]));
    }

    #[test]
    fn a_time_from_before_a_trial_is_not_its_own() {
        let mut card = Card::new(2.0, 1.2);
        card.frames(1, true);
        card.choice.took(3, 100, 50.0);
        assert_eq!(card.choice.seen(3), Took::default());
    }
}
