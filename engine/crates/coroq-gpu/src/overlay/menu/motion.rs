// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

pub(super) const FOCUS: f32 = 0.12;
pub(super) const KNOB: f32 = 0.16;
pub(super) const SCROLL: f32 = 0.16;
pub(super) const VIEW: f32 = 0.16;
pub(super) const OPEN: f32 = 0.16;
pub(super) const RISE: f32 = 0.20;
pub(super) const LIST: f32 = 0.12;
pub(super) const SEE: f32 = 0.14;

#[derive(Clone, Copy, Debug)]
struct Ease<const N: usize> {
    from: [f32; N],
    to: [f32; N],
    start: Option<Instant>,
    span: f32,
}

impl<const N: usize> Ease<N> {
    const fn still(to: [f32; N]) -> Ease<N> {
        Ease { from: to, to, start: None, span: 0. }
    }

    fn value(&self, now: Instant) -> [f32; N] {
        let Some(start) = self.start else { return self.to };
        let t = (now.saturating_duration_since(start).as_secs_f32() / self.span.max(1e-3)).min(1.);
        let k = 1. - (1. - t).powi(3);
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * k)
    }

    fn over(&self, now: Instant) -> bool {
        self.start.is_none_or(|start| now.saturating_duration_since(start).as_secs_f32() >= self.span)
    }

    fn aim(&mut self, to: [f32; N], now: Instant, span: f32) {
        if self.to != to {
            *self = Ease { from: self.value(now), to, start: Some(now), span };
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Sheet,
    View,
    Scroll,
    Focus,
    Bar,
    List,
    Behind,
    See,
    Rate,
    Knob(u64),
    Well(u64),
    Turn(u64),
}

struct Moved {
    part: Part,
    ease: Ease<4>,
    seen: bool,
}

pub(super) struct Motion {
    pub calm: bool,
    now: Instant,
    parts: Vec<Moved>,
    moving: bool,
}

impl Motion {
    pub fn new(calm: bool) -> Motion {
        Motion { calm, now: Instant::now(), parts: Vec::new(), moving: false }
    }

    pub fn begin(&mut self, now: Instant) {
        self.now = now;
        self.moving = false;
        for p in &mut self.parts {
            p.seen = false;
        }
    }

    pub fn end(&mut self) {
        self.parts.retain(|p| p.seen);
    }

    pub fn moving(&self) -> bool {
        self.moving
    }

    pub fn known(&self, part: Part) -> bool {
        self.parts.iter().any(|p| p.part == part)
    }

    pub fn glide<const N: usize>(&mut self, part: Part, to: [f32; N], span: f32) -> [f32; N] {
        self.glide_from(part, to, to, span)
    }

    pub fn glide_from<const N: usize>(&mut self, part: Part, from: [f32; N], to: [f32; N], span: f32) -> [f32; N] {
        let wide = |v: [f32; N]| std::array::from_fn(|i| v.get(i).copied().unwrap_or(0.));
        let (from, to, now) = (wide(from), wide(to), self.now);
        let at = match self.parts.iter().position(|p| p.part == part) {
            Some(at) => at,
            None => {
                self.parts.push(Moved { part, ease: Ease::still(from), seen: true });
                self.parts.len() - 1
            }
        };
        let p = &mut self.parts[at];
        p.seen = true;
        if self.calm {
            p.ease = Ease::still(to);
        } else {
            p.ease.aim(to, now, span);
        }
        self.moving |= !p.ease.over(now);
        let value = p.ease.value(now);
        std::array::from_fn(|i| value[i])
    }

    pub fn jump<const N: usize>(&mut self, part: Part, to: [f32; N]) {
        self.parts.retain(|p| p.part != part);
        self.glide(part, to, 0.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_part_starts_where_it_is_first_seen_and_ends_where_it_is_sent() {
        let t = Instant::now();
        let mut m = Motion::new(false);
        m.begin(t);
        assert_eq!(m.glide(Part::Scroll, [10.], SCROLL), [10.]);
        assert!(!m.moving());
        m.begin(t);
        assert_eq!(m.glide(Part::Scroll, [50.], SCROLL), [10.]);
        assert!(m.moving());
        m.begin(t + Duration::from_millis(60));
        let [half] = m.glide(Part::Scroll, [50.], SCROLL);
        assert!(half > 30. && half < 50., "{half}");
        m.begin(t + Duration::from_millis(400));
        assert_eq!(m.glide(Part::Scroll, [50.], SCROLL), [50.]);
        assert!(!m.moving());
    }

    #[test]
    fn a_new_goal_leaves_from_the_place_reached() {
        let t = Instant::now();
        let mut m = Motion::new(false);
        m.begin(t);
        m.glide(Part::Focus, [0.], FOCUS);
        m.glide(Part::Focus, [100.], FOCUS);
        m.begin(t + Duration::from_millis(60));
        let [reached] = m.glide(Part::Focus, [0.], FOCUS);
        assert!(reached > 50., "{reached}");
        assert!(m.moving());
    }

    #[test]
    fn nothing_moves_when_windows_shows_no_animations() {
        let mut m = Motion::new(true);
        m.begin(Instant::now());
        m.glide(Part::Bar, [0.], RISE);
        assert_eq!(m.glide(Part::Bar, [1.], RISE), [1.]);
        assert_eq!(m.glide_from(Part::List, [0.], [1.], LIST), [1.]);
        assert!(!m.moving());
    }

    #[test]
    fn what_is_no_longer_shown_is_forgotten() {
        let mut m = Motion::new(false);
        m.begin(Instant::now());
        m.glide(Part::Knob(1), [0.], KNOB);
        m.glide(Part::Knob(2), [0.], KNOB);
        m.end();
        m.begin(Instant::now());
        m.glide(Part::Knob(2), [1.], KNOB);
        m.end();
        assert!(!m.known(Part::Knob(1)));
        assert!(m.known(Part::Knob(2)));
    }
}
