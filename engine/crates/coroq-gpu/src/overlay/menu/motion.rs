// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;
use std::time::Instant;

pub(super) const FOCUS: f32 = 0.12;
pub(super) const KNOB: f32 = 0.16;
pub(super) const SCROLL: f32 = 0.16;
pub(super) const VIEW: f32 = 0.10;
pub(super) const OPEN: f32 = 0.16;
pub(super) const RISE: f32 = 0.20;
pub(super) const LIST: f32 = 0.12;
pub(super) const SEE: f32 = 0.14;
pub(super) const OVER: [f32; 2] = [0.12, 0.20];
pub(super) const PRESS: [f32; 2] = [0.06, 0.14];
const SHOW: f32 = 0.10;
const LEAD: f32 = 0.12;
const TRAIL: f32 = 0.16;
const STRETCH: f32 = 1.7;
const SOON: f32 = 0.35;

static SLIDES: LazyLock<bool> = LazyLock::new(|| {
    let on = std::env::var("COROQ_F10_SLIDE").ok().is_none_or(|v| v.trim() != "0");
    tracing::info!(on, "settings menu: the mark of the left column slides to the page chosen (COROQ_F10_SLIDE, =0 it jumps)");
    on
});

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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Slide {
    mark: Mark,
    from: [f32; 2],
    to: [f32; 2],
    start: Option<Instant>,
    seen: bool,
}

impl Slide {
    fn at(&self, now: Instant) -> [f32; 2] {
        let Some(start) = self.start.filter(|_| !self.over(now)) else { return self.to };
        let since = now.saturating_duration_since(start).as_secs_f32();
        let left = |span: f32| 1. - (since / span).min(1.);
        let (lead, trail) = (1. - left(LEAD).powi(3), 1. - left(TRAIL).powi(2));
        let down = self.from[0] + self.from[1] < self.to[0] + self.to[1];
        let shares = if down { [trail, lead] } else { [lead, trail] };
        let [top, bottom] = [0, 1].map(|i| self.from[i] + (self.to[i] - self.from[i]) * shares[i]);
        let most = (self.to[1] - self.to[0]) * STRETCH;
        if down { [top.max(bottom - most), bottom] } else { [top, bottom.min(top + most)] }
    }

    fn over(&self, now: Instant) -> bool {
        self.start.is_none_or(|start| now.saturating_duration_since(start).as_secs_f32() >= LEAD.max(TRAIL))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Mark {
    Page,
    Tab,
    Foot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Placed {
    pub top: f32,
    pub bottom: f32,
    pub share: f32,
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
    Shown(Mark),
    Over(usize),
    Press(usize),
    Ink(usize),
}

struct Moved {
    part: Part,
    ease: Ease<4>,
    seen: bool,
}

pub(super) struct Motion {
    pub calm: bool,
    pub slides: bool,
    now: Instant,
    parts: Vec<Moved>,
    marks: Vec<Slide>,
    turned: Option<Instant>,
    moving: bool,
}

impl Motion {
    pub fn new(calm: bool) -> Motion {
        Motion { calm, slides: *SLIDES, now: Instant::now(), parts: Vec::new(), marks: Vec::new(), turned: None, moving: false }
    }

    pub fn begin(&mut self, now: Instant) {
        self.now = now;
        self.moving = false;
        for p in &mut self.parts {
            p.seen = false;
        }
        for mark in &mut self.marks {
            mark.seen = false;
        }
    }

    pub fn end(&mut self) {
        self.parts.retain(|p| p.seen);
        self.marks.retain(|mark| mark.seen);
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

    pub fn lit(&mut self, part: Part, on: bool, [rise, fall]: [f32; 2]) -> f32 {
        if !self.slides {
            return f32::from(on);
        }
        let [share] = self.glide(part, [f32::from(on)], if on { rise } else { fall });
        share
    }

    pub fn turn(&mut self, fresh: bool) -> f32 {
        if fresh {
            let since = self.turned.map_or(SOON, |at| self.now.saturating_duration_since(at).as_secs_f32());
            self.jump(Part::View, [1. - (since / SOON).min(1.)]);
            self.turned = Some(self.now);
        }
        let [view] = self.glide(Part::View, [1.], VIEW);
        view
    }

    pub fn slide(&mut self, mark: Mark, goal: Option<[f32; 2]>, from: Option<Placed>, whole: bool) -> Option<Placed> {
        let still = self.calm || !self.slides;
        let at = match (self.marks.iter().position(|own| own.mark == mark), goal) {
            (Some(at), _) => at,
            (None, Some(goal)) => {
                let to = from.map_or(goal, |from| [from.top, from.bottom]);
                self.marks.push(Slide { mark, from: to, to, start: None, seen: true });
                self.marks.len() - 1
            }
            (None, None) => return None,
        };
        let now = self.now;
        let own = &mut self.marks[at];
        match goal {
            Some(to) if still => *own = Slide { from: to, to, start: None, ..*own },
            Some(to) if own.to != to => *own = Slide { from: own.at(now), to, start: Some(now), ..*own },
            _ => {}
        }
        let ([top, bottom], over) = (own.at(now), own.over(now));
        let to = f32::from(goal.is_some());
        let share = if still {
            to
        } else {
            let [share] = self.glide_from(Part::Shown(mark), [f32::from(whole)], [to], SHOW);
            share
        };
        let shown = goal.is_some() || share > 0.;
        self.marks[at].seen = shown;
        self.moving |= shown && !over;
        shown.then_some(Placed { top, bottom, share })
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

    fn at(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    fn slid(m: &mut Motion, now: Instant, mark: Mark, goal: Option<[f32; 2]>, from: Option<Placed>) -> Option<Placed> {
        m.begin(now);
        let placed = m.slide(mark, goal, from, false);
        m.end();
        placed
    }

    fn sliding() -> Motion {
        Motion { slides: true, ..Motion::new(false) }
    }

    #[test]
    fn a_mark_slides_front_edge_first_and_arrives_in_160_ms() {
        let (t, mut m) = (Instant::now(), sliding());
        let (from, to) = ([84., 128.], [132., 176.]);
        slid(&mut m, t, Mark::Page, Some(from), None);
        slid(&mut m, at(t, 500), Mark::Page, Some(to), None);
        let mut before = from;
        for ms in [20, 40, 60, 80, 100] {
            let now = slid(&mut m, at(t, 500 + ms), Mark::Page, Some(to), None).unwrap();
            assert!(now.top > before[0] && now.bottom > before[1], "{ms}: {now:?}");
            assert!(now.bottom - from[1] > now.top - from[0] && now.bottom - now.top < 1.7 * 44. + 0.01, "{ms}: {now:?}");
            assert!(m.moving());
            before = [now.top, now.bottom];
        }
        let now = slid(&mut m, at(t, 620), Mark::Page, Some(to), None).unwrap();
        assert!(now.bottom == to[1] && now.top < to[0], "{now:?}");
        assert_eq!(slid(&mut m, at(t, 660), Mark::Page, Some(to), None), Some(Placed { top: to[0], bottom: to[1], share: 1. }));
        assert!(!m.moving());
        slid(&mut m, at(t, 700), Mark::Page, Some(from), None);
        let up = slid(&mut m, at(t, 740), Mark::Page, Some(from), None).unwrap();
        assert!(to[0] - up.top > to[1] - up.bottom && up.top > from[0], "{up:?}");
    }

    #[test]
    fn a_mark_sent_elsewhere_leaves_from_the_place_it_shows() {
        let (t, mut m) = (Instant::now(), sliding());
        let place = |tab: f32| [84. + 48. * tab, 128. + 48. * tab];
        slid(&mut m, t, Mark::Page, Some(place(0.)), None);
        slid(&mut m, at(t, 500), Mark::Page, Some(place(6.)), None);
        let long = slid(&mut m, at(t, 550), Mark::Page, Some(place(6.)), None).unwrap();
        assert!((long.bottom - long.top - 1.7 * 44.).abs() < 0.01, "{long:?}");
        let turned = slid(&mut m, at(t, 550), Mark::Page, Some(place(1.)), None).unwrap();
        assert!((turned.top - long.top).abs() < 0.01 && (turned.bottom - long.bottom).abs() < 0.01, "{long:?} then {turned:?}");
        let mut shown = turned;
        for ms in (558..=720).step_by(8) {
            let now = slid(&mut m, at(t, ms), Mark::Page, Some(place(1.)), None).unwrap();
            assert!(now.top <= shown.top && now.bottom <= shown.bottom && shown.top - now.top < 70., "{ms}: {shown:?} then {now:?}");
            shown = now;
        }
        assert_eq!([shown.top, shown.bottom], place(1.));
    }

    #[test]
    fn a_mark_shows_in_place_or_from_another_and_fades_where_it_is() {
        let (t, mut m) = (Instant::now(), sliding());
        let (here, there) = ([84., 128.], [372., 416.]);
        let first = slid(&mut m, t, Mark::Foot, Some(here), None).unwrap();
        assert_eq!((first.top, first.share), (84., 0.));
        let shown = slid(&mut m, at(t, 100), Mark::Foot, Some(here), None).unwrap();
        assert_eq!((shown.top, shown.share), (84., 1.));
        slid(&mut m, at(t, 200), Mark::Foot, None, None);
        let leaving = slid(&mut m, at(t, 230), Mark::Foot, None, None).unwrap();
        assert!(leaving.top == 84. && leaving.share > 0. && leaving.share < 1., "{leaving:?}");
        assert_eq!(slid(&mut m, at(t, 300), Mark::Foot, None, None), None);
        assert!(!m.moving());
        assert_eq!(slid(&mut m, at(t, 310), Mark::Foot, Some(there), None).unwrap().top, 372.);
        let from = Placed { top: 84., bottom: 128., share: 1. };
        assert_eq!(slid(&mut m, at(t, 320), Mark::Tab, Some(there), Some(from)).unwrap().top, 84.);
        assert!(m.moving());
    }

    #[test]
    fn a_mark_jumps_without_animations_and_with_the_switch_at_0() {
        for still in [Motion::new(true), Motion { slides: false, ..Motion::new(false) }] {
            let (t, mut m) = (Instant::now(), still);
            slid(&mut m, t, Mark::Page, Some([84., 128.]), None);
            assert_eq!(slid(&mut m, at(t, 5), Mark::Page, Some([132., 176.]), None), Some(Placed { top: 132., bottom: 176., share: 1. }));
            assert!(!m.moving());
            assert_eq!(slid(&mut m, at(t, 6), Mark::Page, None, None), None);
            m.begin(at(t, 7));
            assert_eq!([m.lit(Part::Over(1), false, OVER), m.lit(Part::Over(1), true, OVER)], [0., 1.]);
        }
    }

    #[test]
    fn pages_turned_quickly_fade_less_than_one_turned_alone() {
        let (t, mut m) = (Instant::now(), sliding());
        let mut turn = |ms: u64, fresh: bool| {
            m.begin(at(t, ms));
            let view = m.turn(fresh);
            m.end();
            view
        };
        assert_eq!(turn(0, false), 1.);
        assert_eq!(turn(1000, true), 0.);
        assert!(turn(1050, false) > 0.8);
        assert_eq!(turn(1100, false), 1.);
        assert_eq!(turn(2000, true), 0.);
        for ms in (2090..2600).step_by(90) {
            assert!(turn(ms, true) > 0.7, "{ms}");
        }
        assert_eq!(turn(4000, true), 0.);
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
