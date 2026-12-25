// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::time::{Duration, Instant};

const TOLD_EVERY: Duration = Duration::from_secs(5);
const SETTLES_IN: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
pub(super) struct Drawn {
    pub(super) objects: u64,
    pub(super) around: [u64; 3],
    pub(super) cycles: u64,
    pub(super) margin: f64,
}

#[derive(Clone, Copy)]
struct Mean {
    pictures: u32,
    all: Drawn,
    most: f64,
}

impl Mean {
    const NONE: Mean = Mean { pictures: 0, all: Drawn { objects: 0, around: [0; 3], cycles: 0, margin: 0.0 }, most: 0.0 };
}

struct Told(Mean, f64);

impl fmt::Display for Told {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Told(Mean { pictures, all: Drawn { objects, around, cycles, margin }, most }, cycles_a_ms) = *self;
        let each = f64::from(pictures.max(1));
        if most > 0.0 {
            write!(f, "{:.2} degrees at its widest side on average and {most:.2} at the most, ", margin / each)?;
        }
        let ([plants, lamps, lights], objects) = (around.map(|all| all as f64 / each), objects as f64 / each);
        let ms = cycles as f64 / cycles_a_ms / each;
        write!(
            f,
            "{objects:.0} objects drawn, found in {ms:.2} ms of the title's threads, {plants:.0} groups of plants, \
             {lamps:.0} of lamps, {lights:.0} lights ({pictures} pictures)"
        )
    }
}

pub(super) struct Counted<const WAYS: usize> {
    ways: [&'static str; WAYS],
    means: [Mean; WAYS],
    began: Option<(Instant, u64)>,
    turn: Option<(usize, Instant)>,
    told: Option<Instant>,
}

impl<const WAYS: usize> Counted<WAYS> {
    pub(super) const fn new(ways: [&'static str; WAYS]) -> Counted<WAYS> {
        Counted { ways, means: [Mean::NONE; WAYS], began: None, turn: None, told: None }
    }

    pub(super) fn picture(&mut self, (now, clock): (Instant, u64), way: usize, drawn: Drawn) -> Option<String> {
        let (began, clock_began) = *self.began.get_or_insert((now, clock));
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
        let Mean { pictures, all, most } = &mut self.means[way];
        *pictures += 1;
        *most = most.max(drawn.margin);
        all.margin += drawn.margin;
        all.objects += drawn.objects;
        all.cycles += drawn.cycles;
        all.around.iter_mut().zip(drawn.around).for_each(|(all, one)| *all += one);
        let told = *self.told.get_or_insert(now);
        (now.saturating_duration_since(told) >= TOLD_EVERY).then(|| {
            self.told = Some(now);
            let ms = now.saturating_duration_since(began).as_secs_f64() * 1e3;
            let cycles_a_ms = clock.wrapping_sub(clock_began) as f64 / ms;
            let counted = self.ways.iter().zip(self.means).filter(|(_, mean)| mean.pictures > 0);
            counted.map(|(way, mean)| format!("{way}, {}", Told(mean, cycles_a_ms))).collect::<Vec<_>>().join("; ")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tells_every_five_seconds_what_the_margin_adds_once_settled() {
        let (mut counted, start) = (Counted::new(["without", "with"]), Instant::now());
        let mut lines = Vec::new();
        for k in 0..4000u32 {
            let wider = k / 1000 % 2 == 0;
            let settling = k % 1000 < 150;
            let objects = if settling { 90_000 } else if wider { 10_300 } else { 10_000 };
            let cycles = if wider { 13_500_000 } else { 13_200_000 };
            let now = (start + Duration::from_millis(20) * k, 77 + 60_000_000 * u64::from(k));
            let margin = f64::from(k % 3) * f64::from(u8::from(wider));
            let drawn = Drawn { objects, around: [800 + objects / 100, 300, 45], cycles, margin };
            lines.extend(counted.picture(now, usize::from(wider), drawn));
        }
        assert_eq!(lines.len(), 15, "{lines:?}");
        let with = "with, 1.00 degrees at its widest side on average and 2.00 at the most, 10300 objects drawn, found in \
                    4.50 ms of the title's threads, 903 groups of plants, 300 of lamps, 45 lights (";
        assert!(lines[0].starts_with(with) && !lines[0].contains("without"), "{lines:?}");
        assert!(lines[6].starts_with("without, 10000 objects drawn, found in 4.40 ms") && lines[6].contains(with), "{lines:?}");
    }
}
