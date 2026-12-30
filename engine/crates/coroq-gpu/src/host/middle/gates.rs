// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opens {
    Unsent,
    Taken,
    At(u64),
}

#[derive(Clone, Copy, Debug)]
struct Gate {
    first: u64,
    opens: Opens,
}

pub(super) struct Gates(VecDeque<Gate>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::host) enum Look {
    Land(usize),
    Until(u64),
    Unsent(u64),
}

impl Gates {
    pub(super) const fn new() -> Gates {
        Gates(VecDeque::new())
    }

    fn of(&mut self, first: u64) -> Option<&mut Gate> {
        self.0.iter_mut().find(|gate| gate.first == first)
    }

    pub(super) fn close(&mut self, first: u64) {
        self.0.push_back(Gate { first, opens: Opens::Unsent });
    }

    pub(super) fn open(&mut self, first: u64) {
        self.0.retain(|gate| gate.first != first);
    }

    pub(super) fn take(&mut self, first: u64) -> bool {
        match self.of(first) {
            Some(gate) if gate.opens == Opens::Unsent => {
                gate.opens = Opens::Taken;
                true
            }
            _ => false,
        }
    }

    pub(super) fn opens_at(&mut self, first: u64, value: u64) {
        if let Some(gate) = self.of(first) {
            gate.opens = Opens::At(value);
        }
    }

    pub(super) fn let_go(&mut self, first: u64) -> bool {
        let unsent = self.of(first).is_some_and(|gate| gate.opens == Opens::Unsent);
        if unsent {
            self.open(first);
        }
        unsent
    }

    pub(super) fn let_go_at(&mut self, oldest: u64) -> Option<u64> {
        let first = self.0.front().filter(|gate| gate.first <= oldest)?.first;
        self.let_go(first).then_some(first)
    }

    #[cfg(test)]
    pub(super) fn lets_go_all_but_the_sent(&mut self) {
        self.0.retain(|gate| matches!(gate.opens, Opens::At(_)));
    }

    pub(super) fn look(&mut self, numbers: impl Iterator<Item = Option<u64>>, landable: usize, done: u64) -> Look {
        while self.0.front().is_some_and(|gate| matches!(gate.opens, Opens::At(at) if at <= done)) {
            self.0.pop_front();
        }
        let Some(gate) = self.0.front() else {
            return Look::Land(landable);
        };
        let mut numbers = numbers;
        match numbers.position(|number| number.is_some_and(|number| number >= gate.first)) {
            None => Look::Land(landable),
            Some(0) => match gate.opens {
                Opens::At(at) => Look::Until(at),
                Opens::Unsent | Opens::Taken => Look::Unsent(gate.first),
            },
            Some(at) => Look::Land(at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_card_still_draws_is_not_let_go_with_the_rest() {
        let mut gates = Gates::new();
        for (first, taken) in [(4, true), (5, true), (6, false)] {
            gates.close(first);
            assert!(!taken || gates.take(first));
        }
        gates.opens_at(4, 30);
        gates.lets_go_all_but_the_sent();
        assert_eq!(seen(&mut gates, 6, 29), Look::Until(30));
        assert_eq!(seen(&mut gates, 6, 30), Look::Land(6));
    }

    const LINE: [Option<u64>; 6] = [Some(4), None, Some(5), Some(6), None, Some(7)];

    fn seen(gates: &mut Gates, landable: usize, done: u64) -> Look {
        gates.look(LINE[..landable].iter().copied(), landable, done)
    }

    #[test]
    fn an_image_lands_once_it_has_been_drawn_again() {
        let mut gates = Gates::new();
        assert_eq!(seen(&mut gates, 6, 0), Look::Land(6));
        gates.close(5);
        assert_eq!(seen(&mut gates, 6, 40), Look::Land(2), "the image before it, and what it wrote");
        let from_there = |gates: &mut Gates, done| gates.look(LINE[2..].iter().copied(), 4, done);
        assert_eq!(from_there(&mut gates, 40), Look::Unsent(5));
        assert!(gates.take(5) && !gates.take(5));
        assert_eq!(from_there(&mut gates, 40), Look::Unsent(5));
        gates.opens_at(5, 50);
        assert_eq!(from_there(&mut gates, 49), Look::Until(50));
        assert_eq!(from_there(&mut gates, 50), Look::Land(4));
        assert_eq!(from_there(&mut gates, 0), Look::Land(4), "open for good");
    }

    #[test]
    fn the_next_image_stands_behind_its_own_gate() {
        let mut gates = Gates::new();
        gates.close(4);
        assert!(gates.take(4));
        gates.opens_at(4, 30);
        gates.close(6);
        assert_eq!(seen(&mut gates, 6, 29), Look::Until(30));
        assert_eq!(seen(&mut gates, 6, 30), Look::Land(3));
        assert_eq!(gates.look(LINE[3..].iter().copied(), 3, 30), Look::Unsent(6));
    }

    #[test]
    fn only_an_image_that_is_not_sent_yet_is_let_go() {
        let mut gates = Gates::new();
        gates.close(4);
        gates.close(6);
        assert_eq!(gates.let_go_at(3), None, "older lists are still to land");
        assert!(gates.take(4));
        assert_eq!(gates.let_go_at(4), None, "it is on its way to the card");
        gates.opens_at(4, 30);
        assert_eq!(gates.let_go_at(7), None, "the card will open it");
        assert_eq!(seen(&mut gates, 0, 30), Look::Land(0));
        assert_eq!(gates.let_go_at(6), Some(6));
        assert!(!gates.take(6) && !gates.let_go(6));
        assert_eq!(seen(&mut gates, 6, 30), Look::Land(6));
    }
}
