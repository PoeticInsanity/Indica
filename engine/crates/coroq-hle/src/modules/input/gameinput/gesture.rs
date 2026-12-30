// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const MENU: u32 = 0x1;
pub const VIEW: u32 = 0x2;
pub const GUIDE: u32 = 0x4000;
const PAIR: u32 = VIEW | MENU;

pub const GUIDE_HOLD: Duration = Duration::from_millis(500);
pub const PAIR_HOLD: Duration = Duration::from_secs(1);
pub const PAIR_WINDOW: Duration = Duration::from_millis(80);
const HELD_FOR_THE_GAME: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ways {
    pub guide: bool,
    pub pair: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fired {
    Guide,
    Pair,
}

impl Fired {
    pub fn name(self) -> &'static str {
        match self {
            Fired::Guide => "the guide button held 0.5 s",
            Fired::Pair => "View and Menu held together 1 s",
        }
    }
}

#[derive(Debug)]
pub struct Gesture {
    guide: Option<(Instant, bool)>,
    down: u32,
    since: [Option<Instant>; 2],
    line: VecDeque<(Instant, u32, bool)>,
    given: u32,
    kept: u32,
    pair: Option<(Instant, bool)>,
    late: Option<(Instant, u32)>,
}

impl Default for Gesture {
    fn default() -> Self {
        Gesture::new()
    }
}

impl Gesture {
    pub const fn new() -> Gesture {
        Gesture { guide: None, down: 0, since: [None; 2], line: VecDeque::new(), given: 0, kept: 0, pair: None, late: None }
    }

    pub fn step(&mut self, now: Instant, buttons: u32, ways: Ways) -> (u32, Option<Fired>) {
        let mut fired = None;
        if ways.guide && buttons & GUIDE != 0 {
            let (at, done) = self.guide.get_or_insert((now, false));
            if !*done && now.saturating_duration_since(*at) >= GUIDE_HOLD {
                *done = true;
                fired = Some(Fired::Guide);
            }
        } else {
            self.guide = None;
        }
        let rest = buttons & !(GUIDE | PAIR);
        if !ways.pair {
            *self = Gesture { guide: self.guide, ..Gesture::new() };
            return (rest | buttons & PAIR, fired);
        }
        let down = buttons & PAIR;
        let (pressed, released) = (down & !self.down, self.down & !down);
        self.down = down;
        for (i, bit) in [VIEW, MENU].into_iter().enumerate() {
            if released & bit != 0 {
                self.since[i] = None;
                if let Some((at, late)) = self.late.take() {
                    self.kept &= !late;
                    self.line.push_back((at, late, true));
                }
                if self.kept & bit != 0 {
                    self.kept &= !bit;
                } else {
                    self.line.push_back((now, bit, false));
                }
            }
        }
        for (i, bit) in [VIEW, MENU].into_iter().enumerate() {
            if pressed & bit == 0 {
                continue;
            }
            self.since[i] = Some(now);
            let other = PAIR & !bit;
            let Some(first) = self.since[1 - i].map(|at| now.saturating_duration_since(at)) else {
                self.line.push_back((now, bit, true));
                continue;
            };
            self.pair = Some((now, false));
            if self.kept & other == 0 && first < PAIR_WINDOW {
                if let Some(at) = self.line.iter().rposition(|&(_, b, is_down)| b == other && is_down) {
                    self.line.remove(at);
                }
                self.kept |= PAIR;
                continue;
            }
            self.late = Some((now, bit));
            self.kept |= bit;
            if self.kept & other == 0 && first < HELD_FOR_THE_GAME {
                self.kept |= other;
                self.line.push_back((now, other, false));
            }
        }
        if down != PAIR {
            self.pair = None;
        }
        if let Some((at, done)) = self.pair.as_mut()
            && !*done
            && now.saturating_duration_since(*at) >= PAIR_HOLD
        {
            *done = true;
            fired = fired.or(Some(Fired::Pair));
            self.late = None;
            self.kept = PAIR;
            self.given = 0;
            self.line.clear();
        }
        while let Some(&(at, bit, is_down)) = self.line.front() {
            if now.saturating_duration_since(at) < PAIR_WINDOW {
                break;
            }
            self.line.pop_front();
            if is_down {
                self.given |= bit;
            } else {
                self.given &= !bit;
            }
        }
        (rest | self.given, fired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIR_ONLY: Ways = Ways { guide: false, pair: true };
    const TICK: u64 = 5;

    struct Seen {
        opened: Vec<(u64, Fired)>,
        changes: Vec<(u64, u32)>,
    }

    impl Seen {
        fn downs(&self, bit: u32) -> Vec<(u64, u64)> {
            let mut all = Vec::new();
            let mut since = None;
            for &(at, given) in &self.changes {
                match (since, given & bit != 0) {
                    (None, true) => since = Some(at),
                    (Some(from), false) => {
                        all.push((from, at));
                        since = None;
                    }
                    _ => {}
                }
            }
            all.extend(since.map(|from| (from, u64::MAX)));
            all
        }
    }

    fn play(held: &[(u64, u64, u32)], until: u64) -> Seen {
        let start = Instant::now();
        let mut gesture = Gesture::new();
        let mut seen = Seen { opened: Vec::new(), changes: vec![(0, 0)] };
        for at in (0..=until).step_by(TICK as usize) {
            let down = held.iter().filter(|(from, to, _)| (*from..*to).contains(&at)).fold(0, |all, held| all | held.2);
            let (given, fired) = gesture.step(start + Duration::from_millis(at), down, PAIR_ONLY);
            seen.opened.extend(fired.map(|fired| (at, fired)));
            if seen.changes.last().is_some_and(|last| last.1 != given) {
                seen.changes.push((at, given));
            }
        }
        seen
    }

    #[test]
    fn both_held_a_second_open_the_menu_whatever_the_gap() {
        for (first, second) in [(VIEW, MENU), (MENU, VIEW)] {
            for gap in [0, 40, 75, 80, 120, 300, 700, 2000, 10_000] {
                let seen = play(&[(100, gap + 3000, first), (100 + gap, gap + 3000, second)], gap + 4000);
                assert_eq!(seen.opened, [(1100 + gap, Fired::Pair)], "{first} then {second} {gap} ms later");
                assert!(seen.downs(second).is_empty(), "{first} then {second} {gap} ms later");
            }
        }
    }

    #[test]
    fn a_first_button_close_to_the_second_stays_a_short_press_for_the_game() {
        for gap in [100, 250, 495] {
            let seen = play(&[(100, 3000, VIEW), (100 + gap, 3000, MENU)], 4000);
            assert_eq!(seen.downs(VIEW), [(180, 180 + gap)], "{gap}");
        }
    }

    #[test]
    fn a_button_the_player_was_holding_stays_held_until_the_menu_opens_and_does_not_come_back() {
        let seen = play(&[(100, 9000, VIEW), (3000, 8000, MENU)], 9500);
        assert_eq!(seen.opened, [(4000, Fired::Pair)]);
        assert_eq!(seen.downs(VIEW), [(180, 4000)]);
        assert!(seen.downs(MENU).is_empty());
    }

    #[test]
    fn a_tap_beside_a_held_button_still_reaches_the_game() {
        let seen = play(&[(100, 5000, VIEW), (2000, 2150, MENU), (3000, 3060, MENU)], 6000);
        assert!(seen.opened.is_empty());
        assert_eq!(seen.downs(VIEW), [(180, 5080)]);
        assert_eq!(seen.downs(MENU), [(2150, 2230), (3080, 3140)]);
    }

    #[test]
    fn a_second_button_left_alone_goes_to_the_game_with_no_menu() {
        let seen = play(&[(100, 2500, VIEW), (2000, 6000, MENU)], 7000);
        assert!(seen.opened.is_empty());
        assert_eq!(seen.downs(VIEW), [(180, 2580)]);
        assert_eq!(seen.downs(MENU), [(2500, 6080)]);
    }

    #[test]
    fn one_button_alone_reaches_the_game_as_it_was_pressed_80_ms_later() {
        for bit in [VIEW, MENU] {
            let seen = play(&[(100, 105, bit), (500, 700, bit), (1000, 4000, bit)], 5000);
            assert!(seen.opened.is_empty());
            assert_eq!(seen.downs(bit), [(180, 185), (580, 780), (1080, 4080)]);
        }
        let seen = play(&[(100, 200, VIEW), (205, 300, MENU)], 1000);
        assert_eq!((seen.downs(VIEW), seen.downs(MENU)), (vec![(180, 280)], vec![(285, 380)]));
    }

    #[test]
    fn both_let_go_before_the_second_open_nothing() {
        let seen = play(&[(100, 900, VIEW), (140, 900, MENU)], 2000);
        assert!(seen.opened.is_empty() && seen.changes.len() == 1);
        let seen = play(&[(100, 1200, VIEW), (300, 1250, MENU)], 2500);
        assert!(seen.opened.is_empty());
        assert_eq!(seen.downs(VIEW), [(180, 380)]);
        assert_eq!(seen.downs(MENU), [(1200, 1330)]);
    }

    #[test]
    fn the_menu_opens_once_and_closes_by_the_same_gesture() {
        let seen = play(&[(100, 5000, VIEW), (300, 2000, MENU), (2500, 5000, MENU)], 6000);
        assert_eq!(seen.opened, [(1300, Fired::Pair), (3500, Fired::Pair)]);
        assert_eq!(seen.downs(VIEW), [(180, 380)]);
        assert!(seen.downs(MENU).is_empty());
    }

    #[test]
    fn the_guide_button_and_the_others_are_as_before() {
        let (start, both) = (Instant::now(), Ways { guide: true, pair: true });
        let at = |ms| start + Duration::from_millis(ms);
        let mut gesture = Gesture::new();
        assert_eq!(gesture.step(at(0), GUIDE | 0x4, both), (0x4, None));
        assert_eq!(gesture.step(at(500), GUIDE, both), (0, Some(Fired::Guide)));
        assert_eq!(gesture.step(at(900), GUIDE, both), (0, None));
        let mut gesture = Gesture::new();
        let off = Ways { guide: false, pair: false };
        assert_eq!(gesture.step(at(0), PAIR, off), (PAIR, None));
        assert_eq!(gesture.step(at(2000), PAIR, off), (PAIR, None));
    }
}
