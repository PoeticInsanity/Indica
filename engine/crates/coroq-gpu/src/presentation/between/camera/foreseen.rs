// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::collections::VecDeque;

use super::super::Stance;
use super::{LURCH, UNEVEN};
use super::turn::{Turn, Wide, angle, dot, into_world, length, swing, turned_by, turned_by_hand};

const FORGETS: f64 = 0.9;
const HOLDS: f64 = 1e-4;
const LONGEST: f64 = 15.0;
const LOOKED_AT: f64 = 4.0;
const WIDEST: f64 = 0.35;
const FARTHEST: f64 = 2.0;
const KEPT: usize = 4;
const TELLS: f64 = 5e-4;
const TRUSTS: f64 = 0.1;
const ASIDE: f64 = 2.0;
const LEAPS: f64 = 0.1;
const OF_ITS_STEP: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Went {
    pub(crate) stance: Stance,
    pub(crate) by_hand: [f64; 2],
    pub(crate) seconds: f64,
}

#[derive(Clone, Copy, Debug)]
struct Arm {
    seen: [Wide; 3],
    pulled: Wide,
    long: Wide,
    off: [f64; 2],
    known: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Carries {
    AsItWent,
    Less(Wide),
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Foreseen {
    pub(crate) stance: Stance,
    pub(crate) stays: bool,
}

#[derive(Debug)]
pub(crate) struct Foresight {
    arm: Arm,
    carries: (u32, Carries),
    off: [f64; 2],
    tried: VecDeque<(u32, [Stance; 2])>,
}

impl Went {
    pub(crate) fn turned_to(&self, next: &Went) -> [f64; 2] {
        let turn = std::f64::consts::TAU;
        let ([heading, pitch], [to, up]) = (self.stance.looks(), next.stance.looks());
        [(to - heading + 0.5 * turn).rem_euclid(turn) - 0.5 * turn, up - pitch]
    }
}

impl Stance {
    pub(crate) fn apart(&self, other: &Stance) -> f64 {
        angle(&self.turn, &other.turn) + length(step(self, other)) / LOOKED_AT
    }

    pub(crate) fn degrees_from(&self, other: &Stance) -> f64 {
        angle(&self.turn, &other.turn).to_degrees()
    }

    pub(crate) fn metres_from(&self, other: &Stance) -> f64 {
        length(step(self, other))
    }

    pub(crate) fn half_way_to(&self, next: &Stance) -> Stance {
        let turn = turned_by(&self.turn, &next.turn, 0.5, &self.turn);
        Stance { turn, place: from_fn(|n| 0.5 * (self.place[n] + next.place[n])) }
    }

    pub(crate) fn turned(&self, by_hand: [f64; 2], arm: [f64; 3]) -> Stance {
        let turn = turned_by_hand(&self.turn, by_hand);
        let swung = swing(arm, &self.turn, &turn);
        Stance { turn, place: from_fn(|n| (f64::from(self.place[n]) + swung[n]) as f32) }
    }

    pub(crate) fn looks(&self) -> [f64; 2] {
        let [east, north, up] = self.turn.map(|row| -f64::from(row[2]));
        [north.atan2(east), up.clamp(-1.0, 1.0).asin()]
    }
}

fn step(from: &Stance, to: &Stance) -> Wide {
    from_fn(|n| f64::from(to.place[n]) - f64::from(from.place[n]))
}

fn solved(rows: &[Wide; 3], of: Wide) -> Option<Wide> {
    let whole = |rows: &[Wide; 3]| {
        let minor = |a: usize, b: usize| rows[1][a] * rows[2][b] - rows[1][b] * rows[2][a];
        rows[0][0] * minor(1, 2) - rows[0][1] * minor(0, 2) + rows[0][2] * minor(0, 1)
    };
    let all = whole(rows);
    let with = |column: usize| {
        let swapped: [Wide; 3] = from_fn(|i| from_fn(|j| if j == column { of[i] } else { rows[i][j] }));
        whole(&swapped) / all
    };
    let solved = from_fn(with);
    solved.iter().all(|x| x.is_finite()).then_some(solved)
}

impl Arm {
    const NONE: Arm = Arm { seen: [[0.0; 3]; 3], pulled: [0.0; 3], long: [0.0; 3], off: [0.0; 2], known: 0.0 };

    fn learns(&mut self, [first, second, third]: [&Went; 3]) {
        let longer = third.seconds / second.seconds;
        let steps = [(first, second), (second, third)]
            .map(|(from, to)| (step(&from.stance, &to.stance), angle(&from.stance.turn, &to.stance.turn)));
        if !longer.is_finite() || steps.iter().any(|&(moved, turned)| length(moved) > FARTHEST || turned > WIDEST) {
            return;
        }
        let turned = |from: &Went, to: &Went, i: usize, j: usize| f64::from(to.stance.turn[i][j]) - f64::from(from.stance.turn[i][j]);
        let more: [Wide; 3] = from_fn(|i| from_fn(|j| turned(second, third, i, j) - longer * turned(first, second, i, j)));
        let moved: Wide = from_fn(|n| steps[1].0[n] - longer * steps[0].0[n]);
        self.is_tried(from_fn(|i| dot(more[i], self.long)), moved);
        let column = |j: usize| -> Wide { from_fn(|i| more[i][j]) };
        for j in 0..3 {
            self.seen[j] = from_fn(|k| FORGETS * self.seen[j][k] + dot(column(j), column(k)));
            self.pulled[j] = FORGETS * self.pulled[j] + dot(column(j), moved);
        }
        let held = from_fn(|j| from_fn(|k| self.seen[j][k] + if j == k { HOLDS } else { 0.0 }));
        match solved(&held, from_fn(|n| self.pulled[n] + HOLDS * self.long[n])).filter(|&long| length(long) <= LONGEST) {
            Some(long) => self.long = long,
            None => *self = Arm::NONE,
        }
        if self.long[0].abs() > ASIDE {
            self.known = 0.0;
        }
    }

    fn is_tried(&mut self, told: Wide, moved: Wide) {
        if length(told) < TELLS {
            return;
        }
        let left = from_fn(|n| moved[n] - told[n]);
        self.off = [(self.off[0], left), (self.off[1], moved)].map(|(off, by)| FORGETS * off + dot(by, by));
        self.known = (self.known + if self.off[0] < 0.5 * self.off[1] { TRUSTS } else { -TRUSTS }).clamp(0.0, 1.0);
    }

    fn own(&self, from: &Went, to: &Went) -> Wide {
        let (moved, swung) = (step(&from.stance, &to.stance), swing(self.long, &from.stance.turn, &to.stance.turn));
        from_fn(|n| (moved[n] - swung[n]) / to.seconds)
    }

    fn carries(&self, [first, second, third]: [&Went; 3]) -> Carries {
        let steps = [(first, second), (second, third)];
        let [before, now] = steps.map(|(from, to)| self.own(from, to));
        let [short, long] = steps.map(|(from, to)| to.stance.metres_from(&from.stance));
        let leapt = third.seconds * length(from_fn(|n| now[n] - before[n]));
        match leapt > LEAPS {
            true if leapt > OF_ITS_STEP * short.max(long) => Carries::Nothing,
            true => Carries::Less(if length(before) < length(now) { before } else { now }),
            false => Carries::AsItWent,
        }
    }

    fn next(&self, [before, now]: [&Went; 2], by_hand: [f64; 2], longer: f64, carries: Carries) -> Stance {
        let by_hand_alone = turned_by_hand(&before.stance.turn, now.by_hand);
        let goes_on = turned_by(&by_hand_alone, &now.stance.turn, longer as f32, &now.stance.turn);
        let turn = turned_by_hand(&goes_on, by_hand);
        let own = match carries {
            Carries::AsItWent => self.own(before, now),
            Carries::Less(own) => own,
            Carries::Nothing => return Stance { turn, ..now.stance },
        };
        let swung = swing(self.long, &now.stance.turn, &turn);
        let place = from_fn(|n| (f64::from(now.stance.place[n]) + longer * now.seconds * own[n] + swung[n]) as f32);
        Stance { turn, place }
    }
}

pub(crate) fn as_it_went([before, now]: [&Went; 2], longer: f64) -> Stance {
    let (from, to) = (&before.stance, &now.stance);
    let moved = step(from, to);
    Stance {
        turn: turned_by(&from.turn, &to.turn, longer as f32, &to.turn),
        place: from_fn(|n| (f64::from(to.place[n]) + longer * moved[n]) as f32),
    }
}

impl Foresight {
    pub(crate) const NEW: Foresight =
        Foresight { arm: Arm::NONE, carries: (0, Carries::AsItWent), off: [0.0; 2], tried: VecDeque::new() };

    fn carries(&self, image: u32) -> Carries {
        Some(self.carries).filter(|(of, _)| *of == image).map_or(Carries::AsItWent, |(_, carries)| carries)
    }

    pub(crate) fn leapt(&self, image: u32) -> bool {
        self.carries(image) == Carries::Nothing
    }

    pub(crate) fn tries(
        &mut self, image: u32, went: [&Went; 2], by_hand: Option<[f64; 2]>, seconds: f64, anyway: bool, may_stay: bool,
    ) -> Option<Foreseen> {
        let longer = Some(seconds / went[1].seconds).filter(|longer| longer.is_finite() && *longer > 0.0)?.clamp(0.5, 2.0);
        let its_own = by_hand.unwrap_or_default();
        let both = [self.arm.next(went, its_own, longer, Carries::AsItWent), as_it_went(went, longer)];
        if by_hand.is_some() {
            self.tried.retain(|(of, _)| *of != image);
            if self.tried.len() == KEPT {
                self.tried.pop_front();
            }
            self.tried.push_back((image, both));
        }
        let by_the_hand = anyway || by_hand.is_some() && self.off[0] <= self.off[1];
        let carries = Some(self.carries(image.wrapping_sub(1))).filter(|_| may_stay).unwrap_or(Carries::AsItWent);
        match carries {
            Carries::Nothing if !by_the_hand => Some(Foreseen { stance: Stance { place: went[1].stance.place, ..both[1] }, stays: true }),
            _ if !by_the_hand => None,
            Carries::AsItWent => Some(Foreseen { stance: both[0], stays: false }),
            _ => Some(Foreseen { stance: self.arm.next(went, its_own, longer, carries), stays: carries == Carries::Nothing }),
        }
    }

    pub(crate) fn arm(&self) -> [f64; 3] {
        self.arm.long.map(|along| self.arm.known * along)
    }

    pub(crate) fn known(&self) -> f64 {
        self.arm.known
    }

    pub(crate) fn goes_on_its_way(&self, [first, second, third]: [&Went; 3]) -> bool {
        let arm = self.whole_arm().unwrap_or_default();
        let [before, now] = [(first, second), (second, third)].map(|(from, to)| {
            let (moved, swung) = (step(&from.stance, &to.stance), swing(arm, &from.stance.turn, &to.stance.turn));
            from_fn(|n| moved[n] - swung[n])
        });
        length(from_fn(|n| now[n] - before[n])) <= LURCH + UNEVEN * length(before)
    }

    pub(crate) fn whole_arm(&self) -> Option<[f64; 3]> {
        (self.arm.known > 0.0).then_some(self.arm.long)
    }

    pub(crate) fn sees(&mut self, image: u32, went: [&Went; 3]) {
        if let Some((_, both)) = self.tried.iter().find(|(of, _)| *of == image) {
            self.off = from_fn(|n| FORGETS * self.off[n] + both[n].apart(&went[2].stance));
        }
        self.carries = (image, self.arm.carries(went));
        self.arm.learns(went);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARM: Wide = [0.45, 0.2, 3.2];
    const UPRIGHT: Turn = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];

    struct Played {
        went: Vec<Went>,
        hand: Vec<[f64; 2]>,
    }

    fn played(images: usize, hand: impl Fn(f64) -> [f64; 2], own: impl Fn(f64) -> f64, walks: f64) -> Played {
        let (mut at, mut went, mut turns, mut was) = (0.0, Vec::new(), Vec::new(), hand(0.0));
        for image in 0..images {
            let seconds = 0.028 + 0.003 * ((image * 7 % 5) as f64 - 2.0) / 2.0;
            at += seconds;
            let now = hand(at);
            let by_hand = [0, 1].map(|n| now[n] - was[n]);
            was = now;
            let turn = turned_by_hand(&UPRIGHT, [now[0] + own(at), now[1]]);
            let arm = into_world(ARM, &turn);
            let pivot = [100.0 + walks * at, 200.0, 30.0];
            went.push(Went { stance: Stance { turn, place: from_fn(|n| (pivot[n] + arm[n]) as f32) }, by_hand, seconds });
            turns.push(by_hand);
        }
        Played { went, hand: turns }
    }

    fn told(played: &Played, knows: impl Fn(usize) -> [f64; 2]) -> ([f64; 2], usize, Foresight) {
        let (mut foresight, mut off, mut times) = (Foresight::NEW, [0.0f64; 2], 0);
        for next in 3..played.went.len() {
            let [first, second, third] = [next - 3, next - 2, next - 1].map(|n| &played.went[n]);
            foresight.sees(next as u32 - 1, [first, second, third]);
            let (real, longer) = (&played.went[next].stance, played.went[next].seconds / third.seconds);
            let foreseen = foresight.tries(next as u32, [second, third], Some(knows(next)), played.went[next].seconds, false, true);
            let by_hand = foreseen.map(|foreseen| foreseen.stance);
            if next < 40 {
                continue;
            }
            let half = third.stance.half_way_to(real);
            times += usize::from(by_hand.is_some());
            let as_it_went = as_it_went([second, third], longer);
            for (off, foreseen) in off.iter_mut().zip([by_hand.unwrap_or(as_it_went), as_it_went]) {
                *off += third.stance.half_way_to(&foreseen).apart(&half) / (played.went.len() - 40) as f64;
            }
        }
        (off, times, foresight)
    }

    fn a_hand(at: f64) -> [f64; 2] {
        let flick = |from: f64, by: f64| by * (0.5 - 0.5 * ((at - from) / 0.12).clamp(0.0, 1.0).mul_add(std::f64::consts::PI, 0.0).cos());
        let flicks: f64 = (0..20).map(|n| flick(0.9 + 0.37 * f64::from(n), if n % 3 == 0 { -0.35 } else { 0.22 })).sum();
        [flicks + 0.3 * (1.9 * at).sin(), 0.1 * (2.3 * at).sin()]
    }

    #[test]
    fn a_camera_the_hand_turns_is_foreseen_where_it_goes() {
        let played = played(260, a_hand, |_| 0.0, 1.6);
        let ([by_hand, as_it_went], times, foresight) = told(&played, |next| played.hand[next]);
        assert!(as_it_went > 0.01, "the hand must be hard to follow: {as_it_went}");
        assert!(by_hand < 0.02 * as_it_went, "{by_hand} and {as_it_went}, an arm of {:?}", foresight.arm.long);
        assert_eq!(times, 220, "it is better each time");
        assert!((0..3).all(|n| (foresight.arm.long[n] - ARM[n]).abs() < 0.05), "{:?}", foresight.arm.long);
    }

    #[test]
    fn what_the_eye_goes_round_is_known_from_its_own_cameras_alone() {
        let goes_round = |played: &Played| told(played, |next| played.hand[next]).2.arm();
        let is_of = |found: Wide, arm: Wide| length(from_fn(|n| found[n] - arm[n])) < 0.05;
        for walks in [0.0, 1.6, 12.0] {
            let found = goes_round(&played(260, a_hand, |_| 0.0, walks));
            assert!(is_of(found, ARM), "{walks} m/s: {found:?}");
        }
        let whole = |played: &Played| told(played, |next| played.hand[next]).2.whole_arm();
        assert!(whole(&played(260, a_hand, |_| 0.0, 1.6)).is_some_and(|found| is_of(found, ARM)));
        let still = played(260, |_| [0.0; 2], |_| 0.0, 1.6);
        assert_eq!((goes_round(&still), whole(&still)), ([0.0; 3], None), "a camera that never turned tells nothing");
        let mut eyes = played(260, a_hand, |_| 0.0, 1.6);
        eyes.went.iter_mut().for_each(|went| went.stance.place = from_fn(|n| went.stance.place[n] - into_world(ARM, &went.stance.turn)[n] as f32));
        let found = goes_round(&eyes);
        assert!(is_of(found, [0.0; 3]), "seen by his own eyes: {found:?}");
        let mut pulled = played(260, a_hand, |_| 0.0, 1.6);
        pulled.went.iter_mut().enumerate().for_each(|(n, went)| went.stance.place[2] += 0.3 * (2.4 * n as f32).sin());
        let found = goes_round(&pulled);
        assert!(length(found) < 0.5, "one that goes about by itself does not say: {found:?}");
        let mut beside = played(260, a_hand, |_| 0.0, 1.6);
        beside.went.iter_mut().for_each(|went| went.stance.place = from_fn(|n| went.stance.place[n] + into_world([9.0, 0.0, 0.0], &went.stance.turn)[n] as f32));
        assert_eq!(goes_round(&beside), [0.0; 3], "nothing the eye goes round stands that far aside");
    }

    type Seen = (f64, [f64; 2], [f64; 3]);

    const LEAPT: [(Wide, [Seen; 5]); 5] = [
        ([0.28, -0.46, 2.15], [
            (0.02721, [-2.768, -10.0], [-1.2478, 0.6997, 0.0586]),
            (0.03377, [8.577, -10.0], [-1.1845, 0.2749, 0.0603]),
            (0.0339, [20.437, -10.0], [-1.0029, -0.1435, 0.0602]),
            (0.03459, [31.867, -10.0], [0.0, 0.0, 0.0]),
            (0.03928, [43.728, -10.0], [0.2793, 0.1997, -0.0273]),
        ]),
        ([0.47, -2.41, 1.21], [
            (0.02653, [-3.874, -0.74], [-1.3105, 0.3901, 0.0121]),
            (0.02968, [6.526, -0.74], [-1.2195, 0.1513, 0.0121]),
            (0.03033, [16.409, -0.74], [-1.1018, -0.0586, 0.0123]),
            (0.03074, [25.777, -0.74], [0.0, 0.0, 0.0]),
            (0.03015, [36.606, -0.74], [0.1006, 0.1972, -0.0017]),
        ]),
        ([0.3, 0.39, 4.98], [
            (0.0363, [-17.728, 4.53], [-1.3396, -1.1221, -0.0501]),
            (0.03633, [-25.205, 4.53], [-1.1587, -0.4576, -0.0552]),
            (0.03443, [-32.425, 4.53], [-0.8938, 0.1689, -0.0601]),
            (0.03691, [-38.183, 4.53], [0.0, 0.0, 0.0]),
            (0.03542, [-45.746, 4.53], [0.4035, 0.4858, -0.0004]),
        ]),
        ([1.63, 0.37, 4.25], [
            (0.04486, [-166.325, 4.53], [0.3918, 1.836, -0.0401]),
            (0.04269, [-175.005, 4.53], [0.6096, 1.1968, -0.0455]),
            (0.04303, [-183.084, 4.53], [0.7324, 0.5274, -0.0512]),
            (0.04378, [-192.366, 4.53], [0.0, 0.0, 0.0]),
            (0.03968, [-200.702, 4.53], [-0.1419, -0.6177, -0.0003]),
        ]),
        ([-1.69, 0.52, 6.19], [
            (0.04372, [-98.343, 4.53], [2.4668, 2.9786, -0.1911]),
            (0.04042, [-83.475, 4.53], [1.041, 3.1377, -0.1963]),
            (0.04003, [-69.638, 4.53], [-0.3716, 1.8682, -0.1362]),
            (0.04075, [-61.216, 4.53], [0.0, 0.0, 0.0]),
            (0.04729, [-47.379, 4.53], [-0.5178, -0.4472, 0.0004]),
        ]),
    ];

    fn goes_and_comes_back(there: Wide, back: Wide) -> bool {
        let far = |by: Wide| length(by) > 0.15;
        far(there) && far(back) && dot(there, back) < -0.5 * length(there) * length(back)
    }

    #[test]
    fn an_eye_that_leapt_never_goes_further_than_the_title_showed() {
        let mut went_too_far = 0;
        for (arm, images) in LEAPT {
            let mut before = images[0].1[0];
            let went = images.map(|(seconds, [heading, pitch], place)| {
                let by_hand = [(heading - std::mem::replace(&mut before, heading)).to_radians(), 0.0];
                let turn = turned_by_hand(&UPRIGHT, [(heading - 90.0).to_radians(), pitch.to_radians()]);
                Went { stance: Stance { turn, place: place.map(|n| n as f32) }, by_hand, seconds }
            });
            let mut foresight = Foresight { arm: Arm { long: arm, ..Arm::NONE }, ..Foresight::NEW };
            foresight.sees(6, [&went[0], &went[1], &went[2]]);
            assert!(!foresight.leapt(7), "it is not known yet");
            foresight.sees(7, [&went[1], &went[2], &went[3]]);
            assert!(foresight.leapt(7), "{:?}", foresight.carries);
            let mut half_way = |may_stay: bool| {
                let foreseen = foresight.tries(8, [&went[2], &went[3]], Some(went[4].by_hand), went[4].seconds, true, may_stay).unwrap();
                let middle = went[3].stance.half_way_to(&foreseen.stance);
                (foreseen.stays, [step(&went[3].stance, &middle), step(&middle, &went[4].stance)])
            };
            let (stays, [there, back]) = half_way(false);
            went_too_far += usize::from(goes_and_comes_back(there, back));
            assert!(!stays);
            let (stays, [there, _]) = half_way(true);
            assert!(stays && there == [0.0; 3], "{there:?}");
        }
        assert!(went_too_far >= 3, "it carried on: {went_too_far} times");
    }

    #[test]
    fn an_eye_that_stays_without_a_hand_that_is_known_turns_as_it_went() {
        let images = [(0.0, 0.0), (0.1, 0.02), (0.2, 0.04), (0.3, 1.2)].map(|(by, along)| {
            let turn = turned_by_hand(&UPRIGHT, [by, 0.0]);
            Went { stance: Stance { turn, place: [along, 0.0, 0.0] }, by_hand: [0.1, 0.0], seconds: 0.03 }
        });
        let mut foresight = Foresight::NEW;
        foresight.sees(6, [&images[0], &images[1], &images[2]]);
        foresight.sees(7, [&images[1], &images[2], &images[3]]);
        assert!(foresight.leapt(7));
        let turns = |foreseen: Option<Foreseen>| {
            let Foreseen { stance, stays } = foreseen.expect("it stays");
            assert!(stays && stance.place == images[3].stance.place);
            angle(&images[3].stance.turn, &stance.turn)
        };
        let went = [&images[2], &images[3]];
        let as_it_went = turns(foresight.tries(8, went, None, 0.03, false, true));
        assert!((as_it_went - 0.1).abs() < 1e-3, "nothing else turns it: {as_it_went}");
        let left_to_the_hand = turns(foresight.tries(8, went, None, 0.03, true, true));
        assert!(left_to_the_hand.abs() < 1e-3, "the mouse read again turns it: {left_to_the_hand}");
        assert!(foresight.tried.is_empty(), "nothing is learnt of a hand that was not known");
    }

    #[test]
    fn a_leap_is_told_from_a_run_that_starts_and_a_car_that_brakes() {
        let went = |own: [f64; 3], turns: f64| {
            let mut at = Went { stance: Stance { turn: UPRIGHT, place: [0.0; 3] }, by_hand: [0.0; 2], seconds: 0.03 };
            let all = own.map(|own| {
                let turned = at.stance.turned([turns, 0.0], ARM);
                at.stance = Stance { place: from_fn(|n| turned.place[n] + if n == 1 { 0.03 * own as f32 } else { 0.0 }), ..turned };
                at
            });
            Arm { long: ARM, ..Arm::NONE }.carries([&all[0], &all[1], &all[2]])
        };
        for turns in [0.0, 0.2, -0.25] {
            assert_eq!(went([1.6, 1.6, 4.0], turns), Carries::AsItWent, "he starts to run");
            assert_eq!(went([30.0, 30.0, 27.5], turns), Carries::AsItWent, "the car brakes");
            assert!(matches!(went([30.0, 30.0, 25.0], turns), Carries::Less(own) if (length(own) - 25.0).abs() < 1e-2), "it hits something soft");
            assert_eq!(went([1.6, 1.6, 40.0], turns), Carries::Nothing);
            assert_eq!(went([30.0, 30.0, 0.0], turns), Carries::Nothing);
        }
    }

    #[test]
    fn a_part_of_what_the_hand_does_is_enough_to_come_far_closer() {
        let played = played(260, a_hand, |_| 0.0, 1.6);
        let ([by_hand, as_it_went], ..) = told(&played, |next| played.hand[next].map(|turned| 0.9 * turned));
        assert!(by_hand < 0.25 * as_it_went, "{by_hand} and {as_it_went}");
    }

    #[test]
    fn what_the_title_turns_by_itself_goes_on() {
        let played = played(260, a_hand, |at| 0.8 * at, 12.0);
        let ([by_hand, as_it_went], ..) = told(&played, |next| played.hand[next]);
        assert!(by_hand < 0.05 * as_it_went, "{by_hand} and {as_it_went}");
    }

    #[test]
    fn a_hand_that_does_not_turn_the_camera_is_left_aside() {
        let mut played = played(260, |_| [0.0; 2], |at| 0.4 * (3.0 * at).sin(), 1.6);
        for (n, went) in played.went.iter_mut().enumerate() {
            went.by_hand = [0.1 * (n as f64).sin(), 0.05];
        }
        let hand: Vec<_> = played.went.iter().map(|went| went.by_hand).collect();
        let ([by_hand, as_it_went], times, _) = told(&played, |next| hand[next]);
        assert_eq!((times, by_hand), (0, as_it_went));
    }

    #[test]
    fn half_way_is_between_the_two() {
        let from = Stance { turn: UPRIGHT, place: [1.0, 2.0, 3.0] };
        let to = Stance { turn: turned_by_hand(&UPRIGHT, [0.2, 0.0]), place: [2.0, 2.0, 5.0] };
        let half = from.half_way_to(&to);
        assert_eq!(half.place, [1.5, 2.0, 4.0]);
        assert!((angle(&from.turn, &half.turn) - 0.1).abs() < 1e-6 && (angle(&half.turn, &to.turn) - 0.1).abs() < 1e-6);
        assert!((from.degrees_from(&to) - 0.2f64.to_degrees()).abs() < 1e-4 && (from.metres_from(&to) - 5.0f64.sqrt()).abs() < 1e-6);
        assert!((from.apart(&to) - 0.2 - 5.0f64.sqrt() / LOOKED_AT).abs() < 1e-6);
        let round = from.turned([0.2, 0.0], ARM);
        let pivot = |of: &Stance| -> Wide { from_fn(|n| f64::from(of.place[n]) - into_world(ARM, &of.turn)[n]) };
        assert!((0..3).all(|n| (pivot(&from)[n] - pivot(&round)[n]).abs() < 1e-6) && round.metres_from(&from) > 0.5);
        assert_eq!(from.turned([0.2, 0.0], [0.0; 3]), Stance { place: from.place, ..to });
    }

    #[test]
    fn a_jump_teaches_nothing() {
        let played = played(80, a_hand, |_| 0.0, 1.6);
        let (_, _, mut foresight) = told(&played, |next| played.hand[next]);
        let known = foresight.arm.long;
        let mut far = played.went[79];
        far.stance.place[0] += 30.0;
        foresight.sees(80, [&played.went[78], &played.went[79], &far]);
        assert_eq!(foresight.arm.long, known);
    }
}
