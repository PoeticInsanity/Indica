// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::time::{Duration, Instant};

const TOLD_EVERY: Duration = Duration::from_secs(10);
const SETTLES_IN: Duration = Duration::from_secs(3);

const ENTRY: usize = 0x20;
const MOST_READ: usize = 2048;
const KIND: usize = 0x30;
const PLACE: usize = 0x96;
const SPAN: usize = PLACE + 2 - KIND;
const GRASS_LIST: u8 = 13;
const TERRAIN: u16 = 4;
const ENVIRONMENT: u16 = 5;
const FULL_SHAPES: [u16; 2] = [0, 5];

#[derive(Clone, Copy)]
struct Mean {
    objects: u64,
    pictures: u32,
}

impl fmt::Display for Mean {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.pictures {
            0 => f.write_str("not counted yet"),
            pictures => write!(f, "{:.0} over {pictures} pictures", self.objects as f64 / f64::from(pictures)),
        }
    }
}

pub(super) struct Drawn {
    turn: Option<(bool, Instant)>,
    told: Option<Instant>,
    means: [Mean; 2],
}

impl Drawn {
    pub(super) const fn new() -> Drawn {
        Drawn { turn: None, told: None, means: [Mean { objects: 0, pictures: 0 }; 2] }
    }

    pub(super) fn picture(&mut self, now: Instant, smaller: bool, objects: usize) -> Option<String> {
        let mean = &mut self.means[usize::from(smaller)];
        let since = match self.turn {
            Some((before, since)) if before == smaller => since,
            _ => {
                self.turn = Some((smaller, now));
                *mean = Mean { objects: 0, pictures: 0 };
                now
            }
        };
        if now.saturating_duration_since(since) < SETTLES_IN {
            return None;
        }
        mean.objects += objects as u64;
        mean.pictures += 1;
        let told = *self.told.get_or_insert(now);
        (now.saturating_duration_since(told) >= TOLD_EVERY).then(|| {
            self.told = Some(now);
            let [own, near] = self.means;
            format!("objects drawn in a picture, with the smaller console's distances {near}, with the title's own {own}")
        })
    }
}

pub(super) struct Sample {
    of: usize,
    at: Vec<usize>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Sorts {
    terrain: [usize; 2],
    environment: [usize; 2],
    grass: usize,
    others: usize,
    of: usize,
}

impl Sorts {
    pub(super) unsafe fn sample(list: usize, objects: usize) -> Sample {
        let step = objects.div_ceil(MOST_READ).max(1);
        let at = (0..objects).step_by(step).map(|k| unsafe { ((list + k * ENTRY) as *const usize).read_volatile() });
        Sample { of: objects, at: at.collect() }
    }

    pub(super) fn of(sample: &Sample, read: impl Fn(usize, &mut [u8]) -> bool) -> Sorts {
        let mut sorts = Sorts { of: sample.of, ..Sorts::default() };
        for &at in &sample.at {
            let mut object = [0; SPAN];
            if at == 0 || !read(at + KIND, &mut object) {
                continue;
            }
            let place = u16::from_le_bytes([object[PLACE - KIND], object[PLACE - KIND + 1]]);
            let full = usize::from(FULL_SHAPES.contains(&(place & 15)));
            match (object[0], place >> 4 & 7) {
                (GRASS_LIST, _) => sorts.grass += 1,
                (_, TERRAIN) => sorts.terrain[full] += 1,
                (_, ENVIRONMENT) => sorts.environment[full] += 1,
                _ => sorts.others += 1,
            }
        }
        sorts
    }
}

impl fmt::Display for Sorts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Sorts { terrain, environment, grass, others, of } = self;
        let read = terrain.iter().chain(environment).sum::<usize>() + grass + others;
        if read == 0 {
            return f.write_str("none of the last one could be read");
        }
        let all = |some: usize| (some * of + read / 2) / read;
        write!(
            f,
            "in the last one, {of} objects: about {} of terrain in full and {} in a simpler shape, {} of environment in \
             full and {} in a simpler shape, {} of grass and {} others",
            all(terrain[1]),
            all(terrain[0]),
            all(environment[1]),
            all(environment[0]),
            all(*grass),
            all(*others)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::trees::read_into;
    use super::*;

    #[test]
    fn it_tells_every_ten_seconds_what_each_distance_draws_once_settled() {
        let (mut drawn, start) = (Drawn::new(), Instant::now());
        let mut lines = Vec::new();
        for k in 0..4000u32 {
            let smaller = k / 1000 % 2 == 0;
            let settling = k % 1000 < 150;
            let objects = if settling { 90_000 } else if smaller { 8_000 } else { 10_000 };
            lines.extend(drawn.picture(start + Duration::from_millis(20) * k, smaller, objects));
        }
        assert_eq!(lines.len(), 7, "{lines:?}");
        let (first, last) = (&lines[0], &lines[6]);
        assert!(first.contains("console's distances 8000 over") && first.ends_with("own not counted yet"), "{first}");
        assert!(last.contains("distances 8000 over 850 pictures") && last.contains("own 10000 over"), "{last}");
    }

    #[test]
    fn it_knows_terrain_environment_and_grass_among_what_was_drawn() {
        let object = |kind: u8, place: u16| {
            let mut object = vec![0u8; PLACE + 2];
            object[KIND] = kind;
            object[PLACE..].copy_from_slice(&place.to_le_bytes());
            object
        };
        let terrain = [(1, 0x40), (1, 0x45), (1, 0x42)];
        let environment = [(1, 0x50), (1, 0x51), (1, 0x53), (1, 0x54)];
        let rest = [(13, 0x40), (5, 0x00), (3, 0x20)];
        let sorts = terrain.into_iter().chain(environment).chain(rest);
        let objects: Vec<Vec<u8>> = sorts.map(|(kind, place)| object(kind, place)).collect();
        let list = |count: usize| -> Vec<[usize; ENTRY / 8]> {
            (0..count).map(|k| [objects[k % objects.len()].as_ptr() as usize, 7, 7, 7]).collect()
        };
        let sample = |list: &[[usize; ENTRY / 8]]| unsafe { Sorts::sample(list.as_ptr() as usize, list.len()) };
        let seen = |list: &[[usize; ENTRY / 8]]| Sorts::of(&sample(list), read_into);
        let ten = Sorts { terrain: [1, 2], environment: [3, 1], grass: 1, others: 2, of: 10 };
        assert_eq!(seen(&list(10)), ten);
        assert!(ten.to_string().contains("about 2 of terrain in full and 1 in a simpler shape, 1 of environment"), "{ten}");
        let taken = sample(&list(30_010)).at.len();
        assert!((1024..=MOST_READ).contains(&taken), "{taken}");
        let gone = [[0usize, 7, 7, 7], [8, 7, 7, 7]];
        assert_eq!(seen(&gone).to_string(), "none of the last one could be read");
        assert_eq!(seen(&[]).to_string(), "none of the last one could be read");
    }
}
