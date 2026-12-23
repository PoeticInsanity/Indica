// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const FRAMES: u32 = 8;
const TIMES: f32 = 5.0;
const MORE_MS: f32 = 20.0;

pub(super) type At = ([u32; 2], u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Away {
    pub(super) took_ms: f32,
    pub(super) usual_ms: f32,
}

pub(super) struct Pace {
    usual: Vec<(At, f32)>,
    at: Option<At>,
    read: u32,
    frames: u32,
    least: f32,
    most: f32,
}

impl Pace {
    pub(super) const NEW: Self = Self { usual: Vec::new(), at: None, read: 0, frames: 0, least: 0.0, most: 0.0 };

    pub(super) fn observe(&mut self, at: Option<At>, (count, ms): (u32, f32)) -> Option<Away> {
        let news = std::mem::replace(&mut self.read, count) != count;
        if std::mem::replace(&mut self.at, at) != at {
            self.frames = 0;
            return None;
        }
        let at = at.filter(|_| news)?;
        (self.least, self.most) =
            if self.frames == 0 { (ms, ms) } else { (self.least.min(ms), self.most.max(ms)) };
        self.frames += 1;
        if self.frames < FRAMES {
            return None;
        }
        self.frames = 0;
        let Some((_, usual)) = self.usual.iter_mut().find(|(known, _)| *known == at) else {
            self.usual.push((at, self.most));
            return None;
        };
        let away = self.least > (*usual * TIMES).max(*usual + MORE_MS);
        *usual = usual.min(self.most);
        away.then_some(Away { took_ms: self.least, usual_ms: *usual })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Option<At> = Some(([2560, 1440], 1));

    struct Card {
        pace: Pace,
        count: u32,
    }

    impl Card {
        fn new() -> Self {
            Self { pace: Pace::NEW, count: 0 }
        }

        fn draws(&mut self, at: Option<At>, times: &[f32]) -> Vec<Away> {
            let mut said = Vec::new();
            for &ms in times {
                self.count = self.count.wrapping_add(1);
                said.extend(self.pace.observe(at, (self.count, ms)));
                assert_eq!(self.pace.observe(at, (self.count, ms)), None, "one frame is read once");
            }
            said
        }
    }

    #[test]
    fn a_model_whose_memory_left_the_card_is_seen_within_a_second() {
        let mut card = Card::new();
        assert_eq!(card.draws(ONE, &[4.1; 100]), []);
        assert_eq!(card.draws(None, &[0.0; 3]), []);
        let said = card.draws(ONE, &[74.4; 9]);
        assert_eq!(said, [Away { took_ms: 74.4, usual_ms: 4.1 }]);
        assert_eq!(card.draws(ONE, &[82.0; 16]).len(), 2, "still away");
    }

    #[test]
    fn a_slow_frame_a_slower_clock_and_the_first_pictures_of_a_model_are_not_that() {
        let mut card = Card::new();
        assert_eq!(card.draws(ONE, &[95.0, 40.0, 4.2, 4.1, 4.0, 4.1, 4.2, 4.1, 4.0]), []);
        assert_eq!(card.draws(ONE, &[4.1; 80]), []);
        for _ in 0..20 {
            assert_eq!(card.draws(ONE, &[4.1, 90.0, 90.0, 90.0, 90.0]), []);
        }
        assert_eq!(card.draws(ONE, &[17.0; 80]), [], "four times the time: the card runs at a lower clock");
        let mut slow = Card::new();
        assert_eq!(slow.draws(ONE, &[30.0; 80]), []);
        assert_eq!(slow.draws(ONE, &[120.0; 80]), []);
        assert_eq!(slow.draws(ONE, &[400.0; 80]).len(), 9);
    }

    #[test]
    fn it_is_told_from_a_slower_card_down_to_an_rtx_4060() {
        const LEFT_AN_RTX_5080: f32 = 74.4 - 4.1;
        let (half_its_bus, a_quarter) = (2.0, 4.0);
        let cards = [
            ("4090", [3.3, 6.0], half_its_bus),
            ("4080", [4.8, 10.2], half_its_bus),
            ("4070 Ti", [6.3, 12.4], half_its_bus),
            ("4070", [7.7, 17.0], half_its_bus),
            ("4060 Ti", [11.5, 22.5], a_quarter),
            ("4060", [14.5, 33.0], a_quarter),
        ];
        for (name, usual, slower_bus) in cards.into_iter().flat_map(|(name, both, bus)| both.map(|ms| (name, ms, bus))) {
            for (size, pixels) in [([1920, 1080], 0.5625), ([2560, 1440], 1.0), ([3840, 2160], 2.25)] {
                let mut card = Card::new();
                let usual = usual * pixels;
                assert_eq!(card.draws(Some((size, 1)), &[usual, usual * 1.3, usual * 0.9].repeat(20)), [], "{name}");
                assert_eq!(card.draws(Some((size, 1)), &[usual * 3.0; 40]), [], "{name}: the card's clock went down");
                let away = usual + LEFT_AN_RTX_5080 * pixels * slower_bus;
                assert!(!card.draws(Some((size, 1)), &[away; 16]).is_empty(), "{name} {size:?}: {usual} then {away} ms");
            }
        }
    }

    #[test]
    fn each_size_and_number_of_passes_has_its_own_usual_time() {
        let mut card = Card::new();
        assert_eq!(card.draws(Some(([1280, 720], 1)), &[1.1; 40]), []);
        assert_eq!(card.draws(Some(([3840, 2160], 3)), &[28.0; 40]), []);
        assert_eq!(card.draws(ONE, &[4.1; 40]), []);
        assert_eq!(card.draws(Some(([1280, 720], 1)), &[22.0; 9]).len(), 1);
        assert_eq!(card.pace.usual.len(), 3);
    }

    #[test]
    fn a_model_only_seen_away_has_nothing_to_be_measured_against() {
        let mut card = Card::new();
        assert_eq!(card.draws(ONE, &[80.0; 80]), []);
        assert_eq!(card.draws(ONE, &[4.0; 17]), [], "back on the card");
        assert_eq!(card.draws(ONE, &[80.0; 8]), [Away { took_ms: 80.0, usual_ms: 4.0 }]);
    }
}
