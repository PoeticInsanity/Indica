// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;

use super::super::design::tokens::icon as design;
use super::super::panel::draw::{DrawList, Rect, Rgba};
use super::lucide::{self, Point};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::overlay) enum Icon {
    Quick,
    Picture,
    Screen,
    Controls,
    Sound,
    Panel,
    System,
    Close,
    Quit,
    Previous,
    Next,
    Down,
    Check,
    Left,
    Right,
    Up,
    Below,
    Cross,
    Circle,
    Triangle,
    Square,
    Restart,
    Loader,
    Download,
    Flag,
    Timer,
    Activity,
    Warning,
    Search,
    Erase,
    Space,
}

impl Icon {
    pub(in crate::overlay) fn page(i: usize) -> Option<Icon> {
        use Icon::*;
        [Quick, Picture, Screen, Controls, Sound, Panel, System].get(i).copied()
    }

    pub(in crate::overlay) fn symbol(c: char) -> Option<Icon> {
        Some(match c {
            '\u{2190}' => Icon::Left,
            '\u{2191}' => Icon::Up,
            '\u{2192}' => Icon::Right,
            '\u{2193}' => Icon::Below,
            '\u{D7}' => Icon::Cross,
            '\u{25CB}' => Icon::Circle,
            '\u{25B3}' => Icon::Triangle,
            '\u{25A1}' => Icon::Square,
            _ => return None,
        })
    }

    fn lucide(self) -> Option<&'static str> {
        Some(match self {
            Icon::Quick => "sparkles",
            Icon::Picture => "image",
            Icon::Screen => "monitor",
            Icon::Controls => "gamepad-2",
            Icon::Sound => "volume-2",
            Icon::Panel => "gauge",
            Icon::System => "settings",
            Icon::Close => "x",
            Icon::Quit => "log-out",
            Icon::Previous => "chevron-left",
            Icon::Next => "chevron-right",
            Icon::Down => "chevron-down",
            Icon::Check => "check",
            Icon::Left => "arrow-left",
            Icon::Right => "arrow-right",
            Icon::Up => "arrow-up",
            Icon::Below => "arrow-down",
            Icon::Restart => "rotate-ccw",
            Icon::Loader => "loader-circle",
            Icon::Download => "download",
            Icon::Flag => "flag",
            Icon::Timer => "timer",
            Icon::Activity => "activity",
            Icon::Warning => "triangle-exclamation-point",
            Icon::Search => "search",
            Icon::Erase => "delete",
            Icon::Space => "space",
            Icon::Cross | Icon::Circle | Icon::Triangle | Icon::Square => return None,
        })
    }
}

static SHAPES: LazyLock<Vec<(Icon, Vec<Vec<Point>>)>> = LazyLock::new(|| {
    use Icon::*;
    let all = [
        Quick, Picture, Screen, Controls, Sound, Panel, System, Close, Quit, Previous, Next, Down, Check, Left, Right, Up, Below,
        Restart, Loader, Download, Flag, Timer, Activity, Warning, Search, Erase, Space,
    ];
    all.into_iter()
        .map(|icon| {
            let lines = icon.lucide().and_then(lucide::path).and_then(lucide::flatten).unwrap_or_default();
            (icon, lines)
        })
        .collect()
});

const GRID: f32 = design::GRID;

pub(in crate::overlay) fn draw(out: &mut DrawList, icon: Icon, x: f32, y: f32, size: f32, ink: Rgba) {
    turned(out, icon, x, y, size, ink, 0.0);
}

pub(in crate::overlay) fn turned(out: &mut DrawList, icon: Icon, x: f32, y: f32, size: f32, ink: Rgba, turn: f32) {
    let k = size / GRID;
    let width = (design::STROKE * k).max(design::MIN_STROKE_PIXELS);
    let mut p = Pen { out, x, y, k, width, ink, turn: turn.sin_cos() };
    match icon {
        Icon::Cross => {
            p.path(&[[6.5, 6.5], [17.5, 17.5]]);
            p.path(&[[17.5, 6.5], [6.5, 17.5]]);
        }
        Icon::Circle => p.ring([12.0, 12.0], 6.5),
        Icon::Triangle => p.path(&[[12.0, 5.0], [19.0, 17.5], [5.0, 17.5], [12.0, 5.0]]),
        Icon::Square => p.path(&[[6.0, 6.0], [18.0, 6.0], [18.0, 18.0], [6.0, 18.0], [6.0, 6.0]]),
        _ => {
            if let Some((_, lines)) = SHAPES.iter().find(|(i, _)| *i == icon) {
                for line in lines {
                    p.path(line);
                }
            }
        }
    }
}

struct Pen<'a> {
    out: &'a mut DrawList,
    x: f32,
    y: f32,
    k: f32,
    width: f32,
    ink: Rgba,
    turn: (f32, f32),
}

impl Pen<'_> {
    fn at(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.turn;
        let (du, dv) = (u - GRID / 2.0, v - GRID / 2.0);
        [self.x + (GRID / 2.0 + du * cos - dv * sin) * self.k, self.y + (GRID / 2.0 + du * sin + dv * cos) * self.k]
    }

    fn path(&mut self, points: &[[f32; 2]]) {
        for pair in points.windows(2) {
            let (a, b) = (self.at(pair[0]), self.at(pair[1]));
            self.out.stroke(a, b, self.width, self.ink);
        }
    }

    fn ring(&mut self, c: [f32; 2], r: f32) {
        let c = self.at(c);
        let outer = r * self.k + self.width / 2.0;
        let square = Rect::new(c[0] - outer, c[1] - outer, 2.0 * outer, 2.0 * outer);
        self.out.outline(square, outer, self.width, self.ink);
    }
}
