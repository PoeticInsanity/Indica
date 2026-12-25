// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

pub(super) const PHASES: usize = 0x983_C0E0;
pub(super) const KIND: usize = 0x8;
pub(super) const BIT: usize = 0xC;
pub(super) const IN_USE: usize = 0x752;
pub(super) const LAMP: usize = 0x162C;

const VIEW: usize = 0x20;
pub(super) const UPRIGHT: usize = VIEW + 0x94;
pub(super) const AT: usize = VIEW + 0xF0;
pub(super) const OPENING: usize = VIEW + 0x6D8;
pub(super) const PERSPECTIVE: usize = VIEW + 0x714;
pub(super) const HEIGHT: usize = VIEW + 0x724;

pub(super) const LAMPS_OF_THE_VIEWS: usize = 0x84C_E040;
pub(super) const LAMPS: usize = 0x84B_E240;
pub(super) const A_LAMP: usize = 0x2F0;
pub(super) const A_CONE: u32 = 3;
pub(super) const HALF_WIDTH: usize = 0x4;
pub(super) const LAMP_AT: usize = 0x40;
pub(super) const POINTS: usize = 0x118;

pub(super) const REFLECTION: usize = 18;
pub(super) const LAMP_SHADOWS: usize = 21;
pub(super) const SUN_SHADOWS: usize = 22;
pub(super) const PICTURE: usize = 35;
pub(super) const MIRROR: usize = 43;
pub(super) const KINDS: usize = 64;

const STEP: f32 = 1.0;
const STEP_OF_A_LAMP: f32 = 0.05;
const ZOOM: f32 = 0.03;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Measure {
    From { at: [f32; 3], pixels: f32 },
    Flat(f32),
    Cascades([f32; 4]),
}

impl Measure {
    fn is_known(self) -> bool {
        match self {
            Measure::From { at, pixels } => pixels > 0.0 && (at.iter().sum::<f32>() + pixels).is_finite(),
            Measure::Flat(pixels) => pixels > 0.0 && pixels.is_finite(),
            Measure::Cascades(points) => points.iter().all(|point| *point >= 0.0 && point.is_finite()),
        }
    }

    fn still_holds(self, now: Measure, step: f32) -> bool {
        let close = |held: f32, now: f32| (held - now).abs() <= ZOOM * now.abs();
        match (self, now) {
            (Measure::From { at, pixels }, Measure::From { at: to, pixels: now }) => {
                let apart: f32 = at.iter().zip(to).map(|(from, to)| (from - to) * (from - to)).sum();
                apart <= step * step && close(pixels, now)
            }
            (Measure::Flat(held), Measure::Flat(now)) => close(held, now),
            (Measure::Cascades(held), Measure::Cascades(now)) => held.iter().zip(now).all(|(held, now)| close(*held, now)),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    pub(super) kind: usize,
    pub(super) measure: Measure,
    pub(super) limit: f32,
}

pub(super) type Views = [Option<View>; u64::BITS as usize];
pub(super) const NO_VIEW: Views = [None; u64::BITS as usize];

pub(super) struct Asked {
    pub(super) under: f32,
    pub(super) kinds: [bool; KINDS],
    pub(super) shown: u32,
}

impl Asked {
    fn limit(&self, kind: usize, height: f32) -> f32 {
        let one_shown = if self.shown > 0 { height / self.shown as f32 } else { 1.0 };
        match kind {
            _ if !self.kinds[kind] => 0.0,
            PICTURE | MIRROR => self.under.min(one_shown),
            _ => self.under,
        }
    }
}

unsafe fn read<T>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

unsafe fn lamp(base: usize, phase: usize) -> Option<(usize, Measure)> {
    let view = usize::try_from(unsafe { read::<i32>(phase + LAMP) }).ok()?;
    let which = usize::try_from(unsafe { read::<i32>(base + LAMPS_OF_THE_VIEWS + 4 * view) }).ok()?;
    let lamp = (which < (LAMPS_OF_THE_VIEWS - LAMPS) / A_LAMP).then_some(base + LAMPS + A_LAMP * which)?;
    let half_width = if unsafe { read::<u32>(lamp) } == A_CONE { unsafe { read(lamp + HALF_WIDTH) } } else { 1.0 };
    let points = f32::from(unsafe { read::<u16>(lamp + POINTS) });
    Some((which, Measure::From { at: unsafe { read(lamp + LAMP_AT) }, pixels: points / 2.0 / half_width }))
}

unsafe fn of_a_camera(phase: usize) -> Measure {
    let number = |at: usize| unsafe { read::<f32>(phase + at) };
    let half_height = number(HEIGHT) / 2.0;
    if unsafe { read::<u8>(phase + PERSPECTIVE) } == 1 {
        let pixels = half_height / (number(OPENING) / 2.0).to_radians().tan();
        Measure::From { at: unsafe { read(phase + AT) }, pixels }
    } else {
        Measure::Flat(number(UPRIGHT).abs() * half_height)
    }
}

pub(super) struct Held(Option<HashMap<(usize, usize), Measure>>);

impl Held {
    pub(super) const fn new() -> Held {
        Held(None)
    }

    pub(super) unsafe fn views(&mut self, base: usize, asked: &Asked, points: [f32; 4]) -> Views {
        let before = self.0.take().unwrap_or_default();
        let mut held = HashMap::with_capacity(before.len());
        let mut views = NO_VIEW;
        for phase in unsafe { phases(base) } {
            let (kind, bit) = unsafe { (read::<u32>(phase + KIND) as usize, read::<u32>(phase + BIT) as usize) };
            let Some(place) = views.get_mut(bit).filter(|_| kind < KINDS) else { continue };
            let measured = match kind {
                LAMP_SHADOWS => unsafe { lamp(base, phase) },
                SUN_SHADOWS => Some((phase, Measure::Cascades(points))),
                _ => Some((phase, unsafe { of_a_camera(phase) })),
            };
            let Some((which, now)) = measured.filter(|(_, now)| now.is_known()) else { continue };
            let step = if kind == LAMP_SHADOWS { STEP_OF_A_LAMP } else { STEP };
            let measure = before.get(&(kind, which)).copied().filter(|held| held.still_holds(now, step)).unwrap_or(now);
            held.insert((kind, which), measure);
            *place = Some(View { kind, measure, limit: asked.limit(kind, unsafe { read(phase + HEIGHT) }) });
        }
        self.0 = Some(held);
        views
    }
}

unsafe fn phases(base: usize) -> Vec<usize> {
    let list: usize = unsafe { read(base + PHASES) };
    if list == 0 {
        return Vec::new();
    }
    let (first, count): (usize, u16) = unsafe { (read(list), read(list + 8)) };
    let phase = |k: usize| unsafe { read::<usize>(first + 8 * k) };
    let in_use = |phase: &usize| *phase != 0 && unsafe { read::<u8>(phase + IN_USE) } == 1;
    (0..usize::from(count)).map(phase).filter(in_use).collect()
}
