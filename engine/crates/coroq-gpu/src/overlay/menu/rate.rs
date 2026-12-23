// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use super::font::{Font, Style};
use super::paint::c;
use crate::host::Host;
use crate::overlay::design::pal;
use crate::overlay::figures::{self, Guide};
use crate::overlay::panel::draw::{DrawList, Rect};
use crate::overlay::panel::gpu::{Buffer, Painter};
use crate::overlay::panel::rates::rates;
use crate::overlay::perf;
use crate::presentation::framegen::dlssfg;

const LEFT: f32 = 36.;
const WIDE: f32 = 192.;
const FIGURE: f32 = 624.;
const LINE: f32 = 40.;
const GRAPH: f32 = 672.;
const TALL: f32 = 36.;
const THIRTY: Guide = Guide { ms: 1000. / 30., label: "" };

pub(super) struct Place {
    pub origin: [f32; 2],
    pub scale: f32,
    pub share: f32,
    pub up: f32,
    pub word: String,
}

pub(super) struct Rate {
    pub place: Option<Place>,
    out: DrawList,
    top: f32,
}

impl Rate {
    pub fn new() -> Rate {
        Rate { place: None, out: DrawList::new(), top: 0. }
    }

    pub fn draw(&mut self, painter: &mut Painter, host: &Host, font: &Font) -> Option<(Arc<Buffer>, usize)> {
        let place = self.place.as_ref().filter(|_| shown(crate::overlay::panel_beside_menu(), crate::overlay::corner_shown()))?;
        let generated = dlssfg::running().map(|_| dlssfg::generated_each()).filter(|&n| n > 0);
        let by_rendered = crate::overlay::LARGE_RENDERED.load(Relaxed);
        self.out.clear();
        self.out.fade = place.share;
        perf::with_frames(|f| {
            let seen = rates(f.fps, f.displayed, generated);
            let rendered = seen.generation.and_then(|g| g.rendered).filter(|_| by_rendered);
            lay_out(&mut self.out, font, place, rendered.or(seen.headline), &f.times, &mut self.top);
        })?;
        let buffer = painter.upload(host, &self.out.verts)?;
        Some((buffer, self.out.quads()))
    }
}

fn shown(beside: bool, panel: bool) -> bool {
    beside || !panel
}

fn lay_out(out: &mut DrawList, font: &Font, place: &Place, rate: Option<f32>, times: &VecDeque<f32>, top: &mut f32) {
    let (s, pal) = (place.scale, pal());
    let at = |x: f32, y: f32| [(place.origin[0] + x * s).round(), (place.origin[1] + (y - place.up) * s).round()];
    let ([x, line], [_, from]) = (at(LEFT, FIGURE), at(LEFT, GRAPH));
    if let Some(rate) = rate {
        let base = figures::base_in(font, Style::HeroMenu, line, LINE * s);
        let end = figures::hero(out, font, Style::HeroMenu, x, base, &format!("{rate:.0}"), c(pal.ink, 1.));
        figures::caps(out, font, end + 8. * s, base, &place.word, c(pal.muted, 1.));
    }
    let r = Rect::new(x, from, (WIDE * s).round(), (TALL * s).round());
    figures::graph(out, font, times, r, &[THIRTY], top, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::menu::font;
    use crate::presentation::window::Script;

    #[test]
    fn the_block_stays_with_the_panel_on_screen() {
        assert_eq!([shown(true, true), shown(true, false), shown(false, false), shown(false, true)], [true, true, true, false]);
    }

    #[test]
    fn the_block_stays_between_the_pages_and_the_quit_row() {
        for scale in [0.86, 1., 1.5, 2., 3.] {
            let font = font::build(scale, Script::Latin, font::Set::Menu).unwrap();
            let place = Place { origin: [100., 50.], scale, share: 1., up: 0., word: "FPS".into() };
            let (mut out, mut top) = (DrawList::new(), 0.);
            let times = (0..400).map(|k| 8. + (k % 7) as f32).collect();
            lay_out(&mut out, &font, &place, Some(1717.), &times, &mut top);
            let within = |x: f32, y: f32| {
                let (x, y) = ((x - 100.) / scale, (y - 50.) / scale);
                (LEFT - 3. ..=LEFT + WIDE + 3.).contains(&x) && (420. ..=728.).contains(&y)
            };
            assert!(out.verts.iter().all(|v| within(v.pos[0], v.pos[1])), "{scale}");
        }
    }
}
