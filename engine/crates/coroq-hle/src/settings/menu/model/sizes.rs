// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{launch, wanted};
use crate::settings::graphics_live::Flat;
use crate::settings::{Pick, State, editor, graphics, output_unchosen};
use coroq_game::settings::{PLAYER_OPTIONS, PlayerOption, Target, unpack_size};
use coroq_gpu::device::console::{self, Console};
use coroq_gpu::presentation::display::{self, Planned};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::settings::menu) enum Way {
    Listed(usize),
    Lines(u32),
    Screen,
    Kept,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::settings::menu) struct Size {
    pub pixels: [u32; 2],
    pub way: Way,
}

pub(in crate::settings::menu) struct Sizes {
    pub all: Vec<Size>,
    pub now: Size,
}

pub(in crate::settings::menu) struct Screen {
    pub size: Option<[u32; 2]>,
    pub modes: Vec<[u32; 2]>,
    pub series_s: bool,
}

pub(in crate::settings::menu) fn series_s(s: &State) -> bool {
    let next = launch(s).console;
    if next == editor::startup().console {
        console::current() == Console::SeriesS
    } else {
        editor::CONSOLES.get(next) == Some(&Some("series-s"))
    }
}

pub(in crate::settings::menu) fn planned() -> Planned {
    display::planned(&display::next(), display::next_monitor())
}

fn listed(def: &PlayerOption) -> impl Iterator<Item = [u32; 2]> {
    def.choices.iter().map(|choice| {
        let (width, height) = unpack_size(choice.value);
        [width, height]
    })
}

pub(in crate::settings::menu) fn sizes_on(def: &PlayerOption, wanted: Pick, planned: Planned, screen: &Screen) -> Sizes {
    let mut all: Vec<Size> = match planned.stage.filter(|_| display::wide_lines()) {
        Some(stage) => {
            let by_lines = display::stage_sizes(stage, screen.size).into_iter();
            by_lines.map(|(lines, pixels)| Size { pixels, way: Way::Lines(lines) }).collect()
        }
        None => listed(def).enumerate().map(|(k, pixels)| Size { pixels, way: Way::Listed(k) }).collect(),
    };
    let known = |all: &[Size], pixels: [u32; 2]| all.iter().any(|size| size.pixels == pixels);
    if display::size_chosen() {
        for &pixels in screen.size.iter().chain(&screen.modes) {
            if display::supported(pixels) && !known(&all, pixels) {
                all.push(Size { pixels, way: Way::Screen });
            }
        }
    }
    let of_the_game = wanted.and_then(|k| listed(def).nth(k));
    let pixels = planned.size.or(of_the_game).unwrap_or_else(|| output_unchosen(screen.series_s, screen.size));
    if !known(&all, pixels) {
        all.push(Size { pixels, way: Way::Kept });
    }
    all.sort_by_key(|size| u64::from(size.pixels[0]) * u64::from(size.pixels[1]));
    let now = all.iter().copied().find(|size| size.pixels == pixels).unwrap_or(Size { pixels, way: Way::Kept });
    Sizes { all, now }
}

pub(in crate::settings::menu) fn sizes(s: &State, i: usize) -> Sizes {
    let screen = Screen { size: display::next_monitor(), modes: display::screen_sizes(), series_s: series_s(s) };
    sizes_on(s.opts[i].def, wanted(s, i), planned(), &screen)
}

pub(super) fn waits() -> bool {
    let (next, start) = (display::next(), display::at_start());
    (next.size, next.lines) != (start.size, start.lines)
}

pub(in crate::settings::menu) struct Output {
    pub pixels: [u32; 2],
    #[cfg(test)]
    pub chosen: bool,
}

pub(in crate::settings::menu) fn output_of(fields: &Flat<Value>, monitor: Option<[u32; 2]>, series_s: bool) -> Output {
    let shown = fields.iter().filter_map(|(path, value)| Some((path.strip_prefix("display.")?.to_owned(), value.clone())));
    let config = graphics::display_quietly(shown.collect());
    let of_the_game = fields.get("title_settings.resolution").and_then(Value::as_str).and_then(|word| {
        let def = PLAYER_OPTIONS.iter().find(|def| matches!(def.target, Target::OutputSize { .. }))?;
        listed(def).nth(def.choices.iter().position(|choice| choice.text == word)?)
    });
    let planned = display::planned(&config, monitor);
    Output {
        pixels: planned.size.or(of_the_game).unwrap_or_else(|| output_unchosen(series_s, monitor)),
        #[cfg(test)]
        chosen: of_the_game.is_some() || config.size.is_some() || config.lines.is_some(),
    }
}
