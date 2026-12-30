// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::fmt::{self, Write};
use std::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Release},
};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::kept::Fate;
use super::sizes::Objects;
use super::views::{Measure, PICTURE, Views};

pub(super) const SWITCH: &str = "COROQ_SMALL_OBJECTS_NEAR";
const FARTHEST: f32 = 50.0;
const EVERY: Duration = Duration::from_secs(1);
const MOST_TOLD: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Shape {
    pub(super) middle: [i32; 3],
    pub(super) half: [i32; 3],
}

type Found = BTreeMap<Shape, Fate>;

#[derive(Clone, Copy)]
struct Look {
    bit: usize,
    from: [f32; 3],
}

pub(super) struct Near {
    within: f32,
    look: Option<Look>,
    begun: Option<Instant>,
    found: Found,
    told: Found,
}

static NEAR: Mutex<Near> = Mutex::new(Near::new());
static LOOKS: AtomicBool = AtomicBool::new(false);

fn centimetres(metres: f32) -> i32 {
    (metres * 100.0).round() as i32
}

impl fmt::Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [x, y, z] = self.middle.map(|at| f64::from(at) / 100.0);
        let [width, depth, height] = self.half.map(|half| f64::from(half) / 50.0);
        write!(f, "{x:.2} {y:.2} {z:.2} ({width:.2} x {depth:.2} x {height:.2})")
    }
}

fn said(fate: Fate) -> &'static str {
    match fate {
        Fate::Away => " not in view",
        Fate::LeftOutByUs => " left out by us",
        Fate::LeftOut => " left out",
        Fate::Faded => " faded out",
        Fate::Kept => "",
    }
}

fn told(line: &mut String, what: &str, shapes: &[(Shape, Fate)]) {
    if shapes.is_empty() {
        return;
    }
    let _ = write!(line, "; {} {what}: ", shapes.len());
    for (k, (shape, fate)) in shapes.iter().take(MOST_TOLD).enumerate() {
        let _ = write!(line, "{}{shape}{}", if k > 0 { ", " } else { "" }, said(*fate));
    }
    if shapes.len() > MOST_TOLD {
        line.push_str(", and more");
    }
}

impl Near {
    pub(super) const fn new() -> Near {
        Near { within: 0.0, look: None, begun: None, found: Found::new(), told: Found::new() }
    }

    pub(super) fn ends(&mut self) -> Option<String> {
        let Look { from: [x, y, z], .. } = self.look.take()?;
        let now = std::mem::take(&mut self.found);
        let all = |of: &Found| of.iter().map(|(shape, fate)| (*shape, *fate)).collect::<Vec<_>>();
        let (mut new, mut gone) = (all(&now), all(&self.told));
        new.retain(|(shape, fate)| self.told.get(shape) != Some(fate));
        gone.retain(|(shape, _)| !now.contains_key(shape));
        let mut line = String::new();
        if !(new.is_empty() && gone.is_empty()) {
            let kept = now.values().filter(|fate| **fate == Fate::Kept).count();
            let _ = write!(
                line,
                "{} objects within {} m of {x:.2} {y:.2} {z:.2}, {kept} kept for the picture",
                now.len(),
                self.within
            );
            told(&mut line, "new or changed", &new);
            told(&mut line, "gone", &gone);
        }
        for (shape, _) in gone.iter().take(MOST_TOLD) {
            self.told.remove(shape);
        }
        self.told.extend(new.into_iter().take(MOST_TOLD));
        (!line.is_empty()).then_some(line)
    }

    pub(super) fn begins(&mut self, now: Instant, views: &Views) -> bool {
        let due = self.begun.is_none_or(|begun| now.saturating_duration_since(begun) >= EVERY);
        if self.within <= 0.0 || !due {
            return false;
        }
        self.look = views.iter().enumerate().find_map(|(bit, view)| match view.filter(|view| view.kind == PICTURE)?.measure {
            Measure::From { at: from, .. } => Some(Look { bit, from }),
            _ => None,
        });
        if self.look.is_some() {
            self.begun = Some(now);
        }
        self.look.is_some()
    }

    pub(super) fn meets(
        &mut self,
        objects: impl Iterator<Item = ([f32; 3], [f32; 3])>,
        seen_by: u64,
        fate: impl Fn(usize, usize) -> Fate,
    ) {
        let Some(Look { bit, from }) = self.look else { return };
        for (k, (middle, half)) in objects.enumerate() {
            let apart: f32 = middle.iter().zip(from).map(|(at, from)| (at - from) * (at - from)).sum();
            if apart <= self.within * self.within {
                let shape = Shape { middle: middle.map(centimetres), half: half.map(centimetres) };
                let fate = if seen_by >> bit & 1 == 1 { fate(k, bit) } else { Fate::Away };
                self.found.entry(shape).and_modify(|before| *before = fate.max(*before)).or_insert(fate);
            }
        }
    }
}

fn with<T>(what: impl FnOnce(&mut Near) -> T) -> T {
    what(&mut NEAR.lock().unwrap_or_else(PoisonError::into_inner))
}

pub(super) fn within(asked: Option<&str>) -> Result<Option<f32>, String> {
    let Some(asked) = asked.map(str::trim).filter(|asked| !["", "0", "off"].contains(asked)) else { return Ok(None) };
    match asked.parse::<f32>() {
        Ok(metres) if metres > 0.0 && metres <= FARTHEST => Ok(Some(metres)),
        _ => Err(format!("{SWITCH}={asked} is not a number of metres up to {FARTHEST}")),
    }
}

pub(super) fn ask(metres: f32) {
    LOOKS.store(false, Release);
    with(|near| *near = Near { within: metres, ..Near::new() });
}

#[cfg(test)]
pub(super) fn ended() -> Option<String> {
    with(Near::ends)
}

pub(super) fn picture(views: &Views) {
    LOOKS.store(false, Release);
    let (line, looks) = with(|near| (near.ends(), near.begins(Instant::now(), views)));
    LOOKS.store(looks, Release);
    if let Some(line) = line {
        tracing::info!("objects near the camera: {line}");
    }
}

pub(super) fn looks() -> bool {
    LOOKS.load(Acquire)
}

pub(super) fn look(objects: &Objects, seen_by: u64, fate: impl Fn(usize, usize) -> Fate) {
    with(|near| near.meets(unsafe { objects.each() }, seen_by, fate));
}

#[cfg(test)]
mod tests {
    use super::super::views::{NO_VIEW, View};
    use super::*;

    const LAMP: ([f32; 3], [f32; 3]) = ([11.0, 2.0, 1.0], [0.1, 0.1, 0.25]);
    const TABLE: ([f32; 3], [f32; 3]) = ([11.0, 2.0, 0.5], [0.3, 0.25, 0.25]);
    const BED: ([f32; 3], [f32; 3]) = ([12.0, 3.0, 0.5], [1.0, 1.0, 0.25]);
    const FAR: ([f32; 3], [f32; 3]) = ([30.0, 2.0, 0.5], [1.0; 3]);

    fn views() -> Views {
        let mut views = NO_VIEW;
        let measure = Measure::From { at: [10.0, 2.0, 1.5], pixels: 540.0 };
        views[3] = Some(View { kind: PICTURE, measure, limit: 0.0 });
        views
    }

    #[test]
    fn it_tells_what_stands_near_the_camera_then_only_what_changes() {
        let (mut near, start, views) = (Near { within: 8.0, ..Near::new() }, Instant::now(), views());
        let mut told = |after: f32, objects: &[_], seen_by: u64| {
            let line = near.ends();
            let looks = near.begins(start + Duration::from_secs_f32(after), &views);
            near.meets(objects.iter().copied(), seen_by, |k, _| if objects[k] == BED { Fate::Away } else { Fate::Kept });
            (looks, line)
        };
        assert_eq!(told(0.0, &[LAMP, BED, FAR], 1 << 3), (true, None));
        let first = "2 objects within 8 m of 10.00 2.00 1.50, 1 kept for the picture; 2 new or changed: \
                     11.00 2.00 1.00 (0.20 x 0.20 x 0.50), 12.00 3.00 0.50 (2.00 x 2.00 x 0.50) not in view";
        assert_eq!(told(0.5, &[TABLE], 1 << 3), (false, Some(first.to_owned())), "a second has not gone by");
        assert_eq!(told(1.1, &[LAMP, LAMP, BED], 1 << 3), (true, None));
        assert_eq!(told(2.2, &[LAMP, TABLE, BED], 1 << 3), (true, None), "the same as before");
        let table = "3 objects within 8 m of 10.00 2.00 1.50, 2 kept for the picture; 1 new or changed: \
                     11.00 2.00 0.50 (0.60 x 0.50 x 0.50)";
        assert_eq!(told(3.3, &[LAMP], 1 << 4), (true, Some(table.to_owned())));
        let gone = "1 objects within 8 m of 10.00 2.00 1.50, 0 kept for the picture; 1 new or changed: \
                    11.00 2.00 1.00 (0.20 x 0.20 x 0.50) not in view; 2 gone: \
                    11.00 2.00 0.50 (0.60 x 0.50 x 0.50), 12.00 3.00 0.50 (2.00 x 2.00 x 0.50) not in view";
        assert_eq!(told(4.4, &[], 0), (true, Some(gone.to_owned())), "another walk than the picture's");
    }

    #[test]
    fn the_walk_that_goes_furthest_with_an_object_says_its_fate() {
        for (fates, kept, said) in [
            ([Fate::Kept, Fate::LeftOut], 1, "x 0.50)"),
            ([Fate::LeftOut, Fate::Faded], 0, "x 0.50) faded out"),
            ([Fate::LeftOut, Fate::LeftOutByUs], 0, "x 0.50) left out"),
            ([Fate::Away, Fate::LeftOutByUs], 0, "x 0.50) left out by us"),
        ] {
            let mut near = Near { within: 8.0, ..Near::new() };
            assert!(near.begins(Instant::now(), &views()));
            near.meets([BED].into_iter(), 1 << 5, |_, _| unreachable!("a walk without the picture"));
            fates.into_iter().for_each(|fate| near.meets([TABLE].into_iter(), 1 << 3, |_, _| fate));
            near.meets([TABLE].into_iter(), 1 << 5, |_, _| unreachable!("a walk without the picture"));
            let line = near.ends().expect("a table and a bed");
            for said in [format!(", {kept} kept for the picture; "), format!("{said}, 12.00 ")] {
                assert!(line.contains(&said), "{said}: {line}");
            }
        }
    }

    #[test]
    fn what_a_line_has_no_room_for_is_told_by_the_next_one() {
        let (mut near, start) = (Near { within: 8.0, ..Near::new() }, Instant::now());
        let many: Vec<_> = (0..MOST_TOLD + 3).map(|k| ([10.0, 2.0, 1.5 + 0.01 * k as f32], [0.1; 3])).collect();
        let mut told = |after: u64| {
            let line = near.ends();
            assert!(near.begins(start + Duration::from_secs(after), &views()));
            near.meets(many.iter().copied(), 1 << 3, |_, _| Fate::Kept);
            line
        };
        assert_eq!(told(0), None);
        assert!(told(2).is_some_and(|line| line.contains("; 403 new or changed: ") && line.ends_with(", and more")));
        assert!(told(4).is_some_and(|line| line.contains("; 3 new or changed: ") && !line.contains("more")));
        assert_eq!(told(6), None);
    }

    #[test]
    fn nothing_is_looked_at_without_a_picture_or_a_distance() {
        let now = Instant::now();
        assert!(!Near { within: 8.0, ..Near::new() }.begins(now, &NO_VIEW));
        assert!(!Near::new().begins(now, &views()));
        assert_eq!([None, Some("0"), Some("off")].map(within), [Ok(None), Ok(None), Ok(None)]);
        assert_eq!([Some("8"), Some(" 2.5 ")].map(within), [Ok(Some(8.0)), Ok(Some(2.5))]);
        assert!(["-1", "51", "near", "nan"].into_iter().all(|asked| within(Some(asked)).is_err()));
    }
}
