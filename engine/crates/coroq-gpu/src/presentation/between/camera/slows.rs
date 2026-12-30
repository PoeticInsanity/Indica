// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::turn::{Turn, angle};

const LEAST: f64 = 0.2;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Slows {
    last: Option<(Turn, f64)>,
    longer: f64,
}

impl Slows {
    pub(crate) const NONE: Slows = Slows { last: None, longer: 1.0 };

    pub(crate) fn after_a_step(&mut self, longer: f32) -> &mut Slows {
        self.longer = longer.into();
        self
    }

    pub(super) fn part(&mut self, former: &Turn, now: &Turn) -> f32 {
        let turned = angle(former, now).to_degrees();
        let last = self.last.replace((*now, turned)).filter(|(at, _)| at == former);
        let as_before = last.map_or(turned, |(_, turned)| turned * self.longer);
        if turned < LEAST { 1.0 } else { (2.0 - as_before / turned).clamp(0.0, 1.0) as f32 }
    }
}

#[cfg(test)]
mod tests {
    use super::super::turn::carried;
    use super::*;

    const SIZES: [f64; 7] = [5.0, 10.0, 20.0, 35.0, 60.0, 90.0, 120.0];
    const LASTS: [f64; 4] = [0.12, 0.2, 0.3, 0.45];
    const BEGINS: [f64; 4] = [0.0, 0.25, 0.5, 0.75];
    const UNEVEN: [f64; 7] = [0.94, 1.06, 1.0, 1.08, 0.92, 1.02, 0.97];
    const IMAGE: f64 = 1.0 / 60.0;

    struct Seen {
        turns: [Turn; 3],
        steps: [f64; 3],
    }

    struct Shown {
        back: f64,
        off: f64,
        left_out: f64,
    }

    fn looks(degrees: f64) -> Turn {
        let (sine, cosine) = degrees.to_radians().sin_cos();
        [[sine, 0.0, -cosine], [-cosine, 0.0, -sine], [0.0, 1.0, 0.0]].map(|row| row.map(|n| n as f32))
    }

    fn flick(size: f64, lasts: f64, at: f64) -> f64 {
        let part = (at / lasts).clamp(0.0, 1.0);
        size * part.powi(3) * (10.0 - 15.0 * part + 6.0 * part * part)
    }

    fn flicks(drawn: impl Fn(&mut Slows, &Seen, f32) -> Option<Turn>) -> Shown {
        let (mut images, mut back, mut off, mut left_out) = (0.0, 0.0, 0.0, 0.0);
        let all = SIZES.into_iter().flat_map(|size| LASTS.map(|lasts| (size, lasts)));
        for ((size, lasts), first) in all.flat_map(|of| (0..BEGINS.len()).map(move |first| (of, first))) {
            let mut times = vec![-(BEGINS[first] + 3.0) * IMAGE];
            for uneven in UNEVEN.into_iter().cycle().skip(first) {
                let at = times[times.len() - 1];
                if at >= lasts + 3.0 * IMAGE {
                    break;
                }
                times.push(at + IMAGE * uneven);
            }
            let mut slows = Slows::NONE;
            for at in times.windows(4) {
                let to = |time: f64| flick(size, lasts, time);
                let steps = [at[1] - at[0], at[2] - at[1], at[3] - at[2]];
                let seen = Seen { turns: [at[1], at[2], at[3]].map(|time| looks(to(time))), steps };
                let by = (0.5 * steps[2] / steps[1]).clamp(0.25, 1.0) as f32;
                let drawn = drawn(&mut slows, &seen, by);
                let (last, next) = (to(at[2]) - to(at[1]), to(at[3]) - to(at[2]));
                if last.max(next) < LEAST {
                    continue;
                }
                let by = drawn.map_or(0.0, |drawn| angle(&seen.turns[1], &drawn).to_degrees());
                images += 1.0;
                left_out += f64::from(u8::from(drawn.is_none()));
                back += f64::from(u8::from(by > next + 0.1));
                off += (by - (to(0.5 * (at[2] + at[3])) - to(at[2]))).abs();
            }
        }
        Shown { back: 100.0 * back / images, off: off / images, left_out: 100.0 * left_out / images }
    }

    fn as_it_went(_: &mut Slows, Seen { turns: [former, now, _], .. }: &Seen, by: f32) -> Option<Turn> {
        Some(carried(former, now, by))
    }

    fn by_the_rule(slows: &mut Slows, Seen { turns: [former, now, _], steps }: &Seen, by: f32) -> Option<Turn> {
        let part = slows.after_a_step((steps[1] / steps[0]) as f32).part(former, now);
        (part > 0.0).then(|| carried(former, now, by * part))
    }

    #[test]
    fn a_camera_taken_on_as_it_went_goes_back_when_a_flick_ends() {
        let Shown { back, off, left_out } = flicks(as_it_went);
        assert!(back > 8.0 && off > 0.35 && left_out == 0.0, "{back} {off} {left_out}");
    }

    #[test]
    fn a_limit_in_degrees_leaves_out_the_start_of_a_flick_too() {
        let last = std::cell::Cell::new(None::<(Turn, f64)>);
        let shown = flicks(|slows, seen, by| {
            let ([former, now, _], turned) = (&seen.turns, angle(&seen.turns[0], &seen.turns[1]).to_degrees());
            let before = last.replace(Some((*now, turned / seen.steps[1]))).filter(|(at, _)| at == former);
            let changed = before.map_or(0.0, |(_, speed)| (turned / seen.steps[1] - speed).abs() * seen.steps[2]);
            as_it_went(slows, seen, by).filter(|_| changed <= 1.0)
        });
        assert!(shown.back > 2.0 && shown.left_out > 20.0, "{} {}", shown.back, shown.left_out);
        assert!(shown.off > 2.0 * flicks(as_it_went).off, "{}", shown.off);
    }

    #[test]
    fn a_camera_that_slows_down_is_never_overtaken() {
        let Shown { back, off, left_out } = flicks(by_the_rule);
        assert!(back == 0.0 && left_out < 6.0, "{back} {left_out}");
        assert!(off < 0.7 * flicks(as_it_went).off, "{off}");
    }

    #[test]
    fn half_way_to_the_camera_of_the_next_image_is_nearer_still() {
        let Shown { back, off, left_out } = flicks(|_, seen, _| Some(carried(&seen.turns[1], &seen.turns[2], -0.5)));
        assert!(back == 0.0 && left_out == 0.0, "{back} {left_out}");
        assert!(off < 0.6 * flicks(by_the_rule).off, "{off}");
    }

    #[test]
    fn a_stop_that_nothing_announces_is_not_foreseen() {
        let mut slows = Slows::NONE;
        let parts = [0.0, 1.0, 2.0, 3.0, 3.0, 3.0].map(looks).windows(2).map(|two| slows.part(&two[0], &two[1])).collect::<Vec<_>>();
        assert!(parts.iter().all(|part| (part - 1.0).abs() < 1e-5), "{parts:?}");
        let overtaken = angle(&looks(3.0), &carried(&looks(2.0), &looks(3.0), 0.5)).to_degrees();
        assert!((overtaken - 0.5).abs() < 1e-4, "{overtaken}");
    }

    #[test]
    fn what_a_camera_loses_it_loses_again() {
        let part = |angles: [f64; 3], longer: f32| {
            let ([a, b, c], mut slows) = (angles.map(looks), Slows::NONE);
            slows.part(&a, &b);
            slows.after_a_step(longer).part(&b, &c)
        };
        let near = |one: f32, other: f32| (one - other).abs() < 1e-3;
        assert!(near(part([0.0, 4.0, 7.0], 1.0), 2.0 / 3.0));
        assert!(near(part([0.0, 4.0, 6.0], 1.0), 0.0) && part([0.0, 4.0, 5.0], 1.0) == 0.0);
        assert!(near(part([0.0, 4.0, 10.0], 1.5), 1.0) && part([0.0, 4.0, 9.0], 1.0) == 1.0);
        assert!(near(part([0.0, 4.0, 7.0], 0.75), 1.0));
        assert_eq!(part([0.0, 1.0, 1.1], 1.0), 1.0);
    }

    #[test]
    fn an_image_that_does_not_follow_the_last_one_tells_nothing() {
        let mut slows = Slows::NONE;
        slows.part(&looks(0.0), &looks(4.0));
        assert_eq!(slows.part(&looks(10.0), &looks(11.0)), 1.0);
    }
}
