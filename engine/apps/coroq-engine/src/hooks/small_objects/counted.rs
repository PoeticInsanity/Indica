// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::time::{Duration, Instant};

use super::sizes::{Met, UNDER};
use super::views::{KINDS, LAMP_SHADOWS, MIRROR, Measure, PICTURE, REFLECTION, SUN_SHADOWS, Views};

const TOLD_EVERY: Duration = Duration::from_secs(5);
const SETTLES_IN: Duration = Duration::from_secs(3);
const FIRST: [usize; 5] = [PICTURE, SUN_SHADOWS, LAMP_SHADOWS, REFLECTION, MIRROR];

pub(super) const WAYS: [&str; 2] = ["with every object the title finds", "without the small ones"];

pub(super) fn name(kind: usize) -> String {
    match kind {
        PICTURE => "picture".to_owned(),
        SUN_SHADOWS => "sun".to_owned(),
        LAMP_SHADOWS => "lamps".to_owned(),
        REFLECTION => "reflections".to_owned(),
        MIRROR => "mirrors".to_owned(),
        _ => format!("view {kind}"),
    }
}

#[derive(Clone, Copy)]
struct Mean {
    pictures: u32,
    objects: u64,
    met: [[u64; 5]; KINDS],
}

impl Mean {
    const NONE: Mean = Mean { pictures: 0, objects: 0, met: [[0; 5]; KINDS] };

    fn add(&mut self, objects: usize, met: &[Met; KINDS]) {
        self.pictures += 1;
        self.objects += objects as u64;
        for (all, &Met { seen, under: [one, two, four], left_out }) in self.met.iter_mut().zip(met) {
            all.iter_mut().zip([seen, one, two, four, left_out]).for_each(|(all, more)| *all += u64::from(more));
        }
    }
}

struct Told<'a>(&'a Mean, &'a Views);

impl fmt::Display for Told<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Told(Mean { pictures, objects, met }, views) = *self;
        let each = |all: u64| all as f64 / f64::from(*pictures);
        write!(f, "{:.0} objects listed", each(*objects))?;
        let others = (0..KINDS).filter(|kind| !FIRST.contains(kind));
        for kind in FIRST.into_iter().chain(others).filter(|&kind| met[kind][0] > 0) {
            let [seen, one, two, four, left_out] = met[kind].map(each);
            write!(f, "; {} {seen:.0}", name(kind))?;
            let sharpest = views.iter().flatten().filter(|view| view.kind == kind).filter_map(|view| match view.measure {
                Measure::From { pixels, .. } | Measure::Flat(pixels) => Some(pixels),
                Measure::Cascades(_) => None,
            });
            if let Some(pixels) = sharpest.reduce(f32::max) {
                write!(f, " (1 m at 1 m: {pixels:.0} pixels)")?;
            }
            let [first, second, third] = UNDER;
            write!(f, ", {one:.0} under {first} pixel, {two:.0} under {second}, {four:.0} under {third}")?;
            if left_out > 0.0 {
                write!(f, ", {left_out:.0} left out")?;
            }
        }
        write!(f, " ({pictures} pictures)")
    }
}

pub(super) struct Counted {
    means: [Mean; WAYS.len()],
    turn: Option<(usize, Instant)>,
    told: Option<Instant>,
}

impl Counted {
    pub(super) const fn new() -> Counted {
        Counted { means: [Mean::NONE; WAYS.len()], turn: None, told: None }
    }

    pub(super) fn picture(
        &mut self,
        now: Instant,
        way: usize,
        objects: usize,
        met: &[Met; KINDS],
        views: &Views,
    ) -> Option<String> {
        let since = match self.turn {
            Some((before, since)) if before == way => since,
            _ => {
                self.turn = Some((way, now));
                self.means[way] = Mean::NONE;
                now
            }
        };
        if now.saturating_duration_since(since) < SETTLES_IN {
            return None;
        }
        self.means[way].add(objects, met);
        let told = *self.told.get_or_insert(now);
        (now.saturating_duration_since(told) >= TOLD_EVERY).then(|| {
            self.told = Some(now);
            let counted = WAYS.iter().zip(&self.means).filter(|(_, mean)| mean.pictures > 0);
            counted.map(|(way, mean)| format!("{way}, {}", Told(mean, views))).collect::<Vec<_>>().join(" | ")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::views::{NO_VIEW, View};
    use super::*;

    #[test]
    fn it_tells_every_five_seconds_what_each_view_holds_and_what_was_left_out() {
        let (mut counted, start) = (Counted::new(), Instant::now());
        let mut views = NO_VIEW;
        let measure = Measure::From { at: [0.0; 3], pixels: 2310.0 };
        views[3] = Some(View { kind: PICTURE, measure, limit: 1.0 });
        views[4] = Some(View { kind: SUN_SHADOWS, measure: Measure::Cascades([0.1; 4]), limit: 2.0 });
        let mut lines = Vec::new();
        for k in 0..3000u32 {
            let without = k / 1000 % 2 == 1;
            let mut met = [Met::NONE; KINDS];
            let settling = k % 1000 < 150;
            let seen = if settling { 90_000 } else { 9000 + k % 3 };
            met[PICTURE] = Met { seen, under: [100, 400, 1300], left_out: if without { 100 } else { 0 } };
            met[SUN_SHADOWS] = Met { seen: 8000, under: [10, 20, 30], left_out: 0 };
            met[19] = Met { seen: 7, under: [0, 1, 2], left_out: 0 };
            let now = start + Duration::from_millis(20) * k;
            let objects = if without { 20_000 } else { 21_000 };
            lines.extend(counted.picture(now, usize::from(without), objects, &met, &views));
        }
        assert_eq!(lines.len(), 11, "{lines:?}");
        let each = "picture 9001 (1 m at 1 m: 2310 pixels), 100 under 1 pixel, 400 under 2, 1300 under 4";
        let others = "; sun 8000, 10 under 1 pixel, 20 under 2, 30 under 4; view 19 7, 0 under 1 pixel, 1 under 2, 2 under 4 (";
        let every = format!("with every object the title finds, 21000 objects listed; {each}{others}");
        let without = format!("without the small ones, 20000 objects listed; {each}, 100 left out{others}");
        assert!(lines[0].starts_with(&every) && !lines[0].contains("without"), "{lines:?}");
        assert!(lines[6].starts_with(&every) && lines[6].contains(&without), "{lines:?}");
    }
}
