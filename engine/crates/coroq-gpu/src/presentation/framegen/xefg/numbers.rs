// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;

const APART: u32 = 1 << 30;
const KEPT: usize = 16;

pub(super) struct Numbers {
    last: u32,
    slept: VecDeque<(u64, u32)>,
}

impl Numbers {
    pub(super) const fn new() -> Self {
        Self { last: APART, slept: VecDeque::new() }
    }

    pub(super) fn next(&mut self) -> u32 {
        self.last += 1;
        self.last
    }

    pub(super) fn slept(&mut self, frame: u64, id: u32) {
        if self.slept.len() == KEPT {
            self.slept.pop_front();
        }
        self.slept.push_back((frame, id));
    }

    pub(super) fn of(&self, frame: u64) -> Option<u32> {
        self.slept.iter().find(|(known, _)| *known == frame).map(|(_, id)| *id)
    }

    pub(super) fn renumbered(&mut self, frame: u64, to: u64) {
        if let Some((known, _)) = self.slept.iter_mut().find(|(known, _)| *known == frame) {
            *known = to;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Runtime {
        last: Option<u32>,
        slept: Vec<u32>,
    }

    impl Runtime {
        fn sleep(&mut self, id: u32) -> bool {
            let expected = self.last.is_none_or(|last| id == last + 1);
            self.last = Some(id);
            if expected {
                self.slept.push(id);
            }
            expected
        }
    }

    fn tick(numbers: &mut Numbers, runtime: &mut Runtime, frame: u64) -> bool {
        let id = numbers.next();
        let taken = runtime.sleep(id);
        if taken {
            numbers.slept(frame, id);
        }
        taken
    }

    #[test]
    fn every_sleep_is_expected_whatever_the_engine_s_numbers_do() {
        let (mut numbers, mut runtime) = (Numbers::new(), Runtime { last: None, slept: Vec::new() });
        let (mut frame, mut before) = (0, None);
        for step in 0..2_000 {
            let ahead = match step % 7 {
                0 => 1,
                3 => 240,
                5 => 16,
                _ => 2,
            };
            frame += ahead;
            assert!(tick(&mut numbers, &mut runtime, frame));
            assert_eq!(numbers.of(frame), runtime.last);
            assert_eq!(numbers.of(frame - 1), before.filter(|_| ahead == 1));
            before = runtime.last;
        }
        assert_eq!(runtime.slept.len(), 2_000);
        assert_eq!(numbers.slept.len(), KEPT);
    }

    #[test]
    fn a_frame_keeps_its_number_when_its_present_is_renumbered() {
        let (mut numbers, mut runtime) = (Numbers::new(), Runtime { last: None, slept: Vec::new() });
        for frame in [5, 6, 7] {
            assert!(tick(&mut numbers, &mut runtime, frame));
        }
        let id = numbers.of(6);
        numbers.renumbered(6, 40);
        assert_eq!((numbers.of(40), numbers.of(6)), (id, None));
        numbers.renumbered(99, 41);
        assert_eq!(numbers.of(41), None);
        assert_eq!([5, 40, 7].map(|frame| numbers.of(frame)), [1, 2, 3].map(|n| Some(APART + n)));
    }

    #[test]
    fn a_refused_sleep_leaves_its_frame_unknown_and_the_next_one_in_step() {
        let mut numbers = Numbers::new();
        let mut runtime = Runtime { last: Some(3), slept: Vec::new() };
        assert!(!tick(&mut numbers, &mut runtime, 10));
        assert_eq!(numbers.of(10), None);
        assert!(tick(&mut numbers, &mut runtime, 11));
        assert_eq!(numbers.of(11), Some(APART + 2));
    }
}
