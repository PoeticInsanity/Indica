// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;

const APART: u32 = 1 << 30;
const KEPT: usize = 16;

struct Slept {
    frame: u64,
    id: u32,
    one_after: bool,
}

pub(super) struct Numbers {
    last: u32,
    left: Option<u32>,
    slept: VecDeque<Slept>,
}

impl Numbers {
    pub(super) const fn new() -> Self {
        Self { last: APART, left: None, slept: VecDeque::new() }
    }

    pub(super) fn next(&mut self) -> (Option<u32>, u32) {
        self.last += 1;
        (self.left.take(), self.last)
    }

    pub(super) fn slept(&mut self, frame: u64, id: u32, one_after: bool) {
        if self.slept.len() == KEPT {
            self.slept.pop_front();
        }
        self.slept.push_back(Slept { frame, id, one_after });
        if one_after {
            self.last += 1;
            self.left = Some(self.last);
        }
    }

    pub(super) fn of(&self, frame: u64) -> Option<u32> {
        self.slept.iter().find(|slept| slept.frame == frame).map(|slept| slept.id)
    }

    pub(super) fn after(&self, id: u32) -> Option<u32> {
        self.slept.iter().find(|slept| slept.id == id && slept.one_after).map(|_| id + 1)
    }

    pub(super) fn renumbered(&mut self, frame: u64, to: u64) {
        if let Some(slept) = self.slept.iter_mut().find(|slept| slept.frame == frame) {
            slept.frame = to;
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
        tick_with(numbers, runtime, frame, false)
    }

    fn tick_with(numbers: &mut Numbers, runtime: &mut Runtime, frame: u64, one_after: bool) -> bool {
        let (left, id) = numbers.next();
        let expected = left.is_none_or(|left| runtime.sleep(left));
        let taken = runtime.sleep(id);
        if taken {
            numbers.slept(frame, id, one_after);
        }
        expected && taken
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
    fn an_image_in_the_middle_has_the_number_between_two_of_the_title_s() {
        let (mut numbers, mut runtime) = (Numbers::new(), Runtime { last: None, slept: Vec::new() });
        let with_one = |frame: u64| matches!(frame % 10, 2..=6);
        for frame in 0..60 {
            assert!(tick_with(&mut numbers, &mut runtime, frame, with_one(frame)), "{frame}: each number sleeps once, in its order");
            for told in frame.saturating_sub(3)..=frame {
                let id = numbers.of(told).expect("a title's image keeps its number");
                assert_eq!(numbers.after(id), with_one(told).then_some(id + 1), "{told}, told at {frame}");
                let next = numbers.of(told + 1).filter(|_| told < frame);
                assert!(next.is_none_or(|next| next == id + 1 + u32::from(with_one(told))));
            }
        }
        assert_eq!(numbers.after(APART + 5_000), None);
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
