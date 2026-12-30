// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::Doing;

const SWITCH: &str = "COROQ_CARD_STANDS_S";

const LONG_S: u64 = 5;

fn long_ms(asked: Option<&str>) -> Option<u64> {
    let seconds = asked.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(LONG_S);
    (seconds != 0).then_some(seconds.saturating_mul(1_000))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    Stands(u64),
    GoesOn(u64),
}

pub(super) struct Card {
    long_ms: Option<u64>,
    awake_ms: u64,
    seen: Option<u64>,
    stands: Option<u64>,
}

impl Card {
    pub(super) fn from_env(now_ms: u64) -> Card {
        Card::new(long_ms(std::env::var(SWITCH).ok().as_deref()), now_ms)
    }

    const fn new(long_ms: Option<u64>, now_ms: u64) -> Card {
        Card { long_ms, awake_ms: now_ms, seen: None, stands: None }
    }

    pub(super) fn awake(&mut self, now_ms: u64) {
        self.awake_ms = now_ms;
    }

    pub(super) fn not_yet(&mut self, now_ms: u64) {
        self.stands = None;
        self.awake(now_ms);
    }

    pub(super) fn look(&mut self, now_ms: u64, notes: impl Iterator<Item = (Doing, u64)>) -> Option<Turn> {
        let long_ms = self.long_ms?;
        let waits = notes.filter(|&(doing, _)| doing == Doing::CardWait);
        let since = waits.map(|(_, since)| since.max(self.awake_ms)).min();
        let again = std::mem::replace(&mut self.seen, since) == since;
        if let Some(began) = self.stands {
            if since == Some(began) {
                return None;
            }
            self.stands = None;
            return Some(Turn::GoesOn(now_ms.saturating_sub(began)));
        }
        let began = since.filter(|&since| again && now_ms.saturating_sub(since) >= long_ms)?;
        self.stands = Some(began);
        Some(Turn::Stands(now_ms.saturating_sub(began)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Note = (Doing, u64);

    fn told(card: &mut Card, looks: &[(u64, &[Note])]) -> Vec<Option<Turn>> {
        looks.iter().map(|&(now, notes)| card.look(now, notes.iter().copied())).collect()
    }

    const STUCK: &[Note] = &[(Doing::Idle, 0), (Doing::CardWait, 1_000), (Doing::LineWait, 200), (Doing::CardWait, 3_000)];

    #[test]
    fn a_work_the_card_does_not_end_is_told_once_then_that_it_has() {
        let mut card = Card::new(Some(5_000), 0);
        let next: &[Note] = &[(Doing::CardWait, 9_000)];
        let looks = [(5_900, STUCK), (6_000, STUCK), (6_100, STUCK), (9_100, next), (13_900, next), (14_000, next), (14_100, &[])];
        let turns = [
            None,
            Some(Turn::Stands(5_000)),
            None,
            Some(Turn::GoesOn(8_100)),
            None,
            Some(Turn::Stands(5_000)),
            Some(Turn::GoesOn(5_100)),
        ];
        assert_eq!(told(&mut card, &looks), turns);
    }

    #[test]
    fn a_wait_seen_in_one_look_alone_says_nothing_yet() {
        let mut card = Card::new(Some(5_000), 0);
        assert_eq!(told(&mut card, &[(60_000, STUCK), (60_100, &[]), (60_200, STUCK)]), [None; 3]);
        assert_eq!(card.look(60_300, STUCK.iter().copied()), Some(Turn::Stands(59_300)));
    }

    #[test]
    fn the_time_a_pc_sleeps_is_no_wait_for_the_card() {
        let mut card = Card::new(Some(5_000), 0);
        assert_eq!(told(&mut card, &[(1_100, STUCK), (1_200, STUCK)]), [None; 2]);
        card.awake(900_000);
        assert_eq!(told(&mut card, &[(900_000, STUCK), (904_900, STUCK), (905_000, STUCK)]), [None, None, Some(Turn::Stands(5_000))]);
    }

    #[test]
    fn a_work_the_card_did_not_have_yet_is_looked_at_again_as_long_after() {
        let mut card = Card::new(Some(5_000), 0);
        assert_eq!(told(&mut card, &[(5_900, STUCK), (6_000, STUCK)]), [None, Some(Turn::Stands(5_000))]);
        card.not_yet(6_000);
        assert_eq!(told(&mut card, &[(6_100, STUCK), (10_900, STUCK), (11_000, STUCK)]), [None, None, Some(Turn::Stands(5_000))]);
        card.not_yet(11_000);
        assert_eq!(told(&mut card, &[(11_100, &[]), (11_200, &[])]), [None; 2], "it never stood, so it does not go on");
    }

    #[test]
    fn it_waits_five_seconds_unless_told_otherwise() {
        assert_eq!([None, Some(""), Some("many"), Some(" 2 "), Some("0")].map(long_ms), [
            Some(5_000),
            Some(5_000),
            Some(5_000),
            Some(2_000),
            None
        ]);
        assert_eq!(told(&mut Card::new(None, 0), &[(60_000, STUCK), (60_100, STUCK)]), [None; 2]);
    }
}
