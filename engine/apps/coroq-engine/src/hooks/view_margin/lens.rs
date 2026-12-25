// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

const OPENING: usize = 0x6D8;
const SHAPE: usize = 0x6DC;
const ASIDE: [usize; 2] = [0x6F8, 0x6FC];
const PERSPECTIVE: usize = 0x714;

const MOST: f32 = 8.0;
const WIDEST: f64 = 85.0;
const OPENINGS: std::ops::RangeInclusive<f32> = 1.0..=160.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Margins {
    left: f32,
    right: f32,
    up: f32,
    down: f32,
}

impl Margins {
    pub(super) const NONE: Margins = Margins { left: 0.0, right: 0.0, up: 0.0, down: 0.0 };

    pub(super) fn of(left: f32, right: f32, up: f32, down: f32) -> Margins {
        let [left, right, up, down] =
            [left, right, up, down].map(|degrees| if degrees.is_finite() { degrees.clamp(0.0, MOST) } else { 0.0 });
        Margins { left, right, up, down }
    }

    pub(super) fn sides(self) -> [f32; 4] {
        [self.left, self.right, self.up, self.down]
    }
}

pub(super) fn degrees(asked: &str) -> Option<[f32; 4]> {
    let degrees = asked.split(',').map(|one| one.trim().parse().ok()).collect::<Option<Vec<f32>>>()?;
    match degrees[..] {
        [all] => Some([all; 4]),
        [left, right, up, down] => Some([left, right, up, down]),
        _ => None,
    }
}

impl fmt::Display for Margins {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Margins { left, right, up, down } = self;
        write!(f, "{left:.1} degrees to the left, {right:.1} to the right, {up:.1} up and {down:.1} down")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lens {
    pub(super) opening: f32,
    pub(super) shape: f32,
    pub(super) aside: [f32; 2],
}

impl Lens {
    pub(super) unsafe fn of(view: usize) -> Option<Lens> {
        let number = |at: usize| unsafe { ((view + at) as *const f32).read() };
        let perspective = unsafe { ((view + PERSPECTIVE) as *const u8).read() } == 1;
        perspective.then(|| Lens { opening: number(OPENING), shape: number(SHAPE), aside: ASIDE.map(number) })
    }

    pub(super) unsafe fn put(self, view: usize) {
        let Lens { opening, shape, aside: [x, y] } = self;
        for (at, number) in [(OPENING, opening), (SHAPE, shape), (ASIDE[0], x), (ASIDE[1], y)] {
            unsafe { ((view + at) as *mut f32).write(number) };
        }
    }

    pub(super) fn is_known(self) -> bool {
        let numbers = self.shape + self.aside[0] + self.aside[1];
        OPENINGS.contains(&self.opening) && self.shape > 0.0 && numbers.is_finite()
    }

    pub(super) fn edges(self) -> [f64; 4] {
        let half_height = (f64::from(self.opening) / 2.0).to_radians().tan();
        let half_width = half_height * f64::from(self.shape);
        let [x, y] = self.aside.map(f64::from);
        [(1.0 - x) * half_width, (1.0 + x) * half_width, (1.0 + y) * half_height, (1.0 - y) * half_height]
    }

    pub(super) fn wider(self, by: Margins) -> Option<Lens> {
        if by == Margins::NONE || !self.is_known() {
            return None;
        }
        let turned = |edge: f64, by: f32| {
            let turned = edge.atan() + f64::from(by).to_radians();
            turned.min(WIDEST.to_radians()).tan().max(edge)
        };
        let [left, right, up, down] = self.edges();
        let (left, right) = (turned(left, by.left), turned(right, by.right));
        let (up, down) = (turned(up, by.up), turned(down, by.down));
        let (width, height) = (left + right, down + up);
        Some(Lens {
            opening: (2.0 * (height / 2.0).atan().to_degrees()) as f32,
            shape: (width / height) as f32,
            aside: [(right - left) / width, (up - down) / height].map(|aside| aside as f32),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(lens: Lens) -> [f64; 4] {
        lens.edges().map(|edge| edge.atan().to_degrees())
    }

    #[test]
    fn each_side_turns_by_its_own_margin() {
        let views = [(50.0, 16.0 / 9.0, [0.0; 2]), (34.5, 2.37, [0.1, -0.25]), (90.0, 1.0, [-0.4, 0.3]), (5.0, 0.6, [0.0; 2])];
        for (opening, shape, aside) in views {
            let lens = Lens { opening, shape, aside };
            for by in [[4.0; 4], [8.0; 4], [1.0, 2.0, 3.0, 4.0], [0.0, 7.5, 0.0, 0.0], [0.0, 0.0, 0.25, 8.0]] {
                let [left, right, up, down] = by;
                let wider = lens.wider(Margins::of(left, right, up, down)).expect("a view that is known");
                let turned: Vec<f64> = edges(wider).iter().zip(edges(lens)).map(|(after, before)| after - before).collect();
                let each = turned.iter().zip(by).all(|(turned, by)| (turned - f64::from(by)).abs() < 2e-4);
                assert!(each, "{lens:?} {turned:?} {by:?}");
            }
        }
    }

    #[test]
    fn it_is_left_alone_without_a_margin_or_when_it_is_no_such_view() {
        let lens = Lens { opening: 50.0, shape: 1.78, aside: [0.0; 2] };
        assert_eq!(lens.wider(Margins::NONE), None);
        let four = Margins::of(4.0, 4.0, 4.0, 4.0);
        let unknown = [
            Lens { opening: 0.0, ..lens },
            Lens { opening: 175.0, ..lens },
            Lens { opening: f32::NAN, ..lens },
            Lens { shape: 0.0, ..lens },
            Lens { shape: f32::INFINITY, ..lens },
            Lens { aside: [0.0, f32::NAN], ..lens },
        ];
        assert!(unknown.into_iter().all(|lens| lens.wider(four).is_none()));
        let already = Lens { opening: 160.0, shape: 4.0, ..lens };
        let widest = edges(already.wider(Margins::of(8.0, 8.0, 8.0, 8.0)).expect("a very wide view"));
        assert!(widest.iter().zip(edges(already)).all(|(after, before)| *after >= before - 1e-3 && *after < 89.0), "{widest:?}");
    }

    #[test]
    fn the_margins_asked_stay_between_nothing_and_eight_degrees() {
        assert_eq!(Margins::of(-1.0, f32::NAN, 9.0, f32::INFINITY), Margins { left: 0.0, right: 0.0, up: 8.0, down: 0.0 });
        assert_eq!([degrees("4"), degrees(" 1, 2,3.5 ,0")], [Some([4.0; 4]), Some([1.0, 2.0, 3.5, 0.0])]);
        assert!(["", "on", "1,2", "1,2,3,4,5"].into_iter().all(|asked| degrees(asked).is_none()));
    }
}
