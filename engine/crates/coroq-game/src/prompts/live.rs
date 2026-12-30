// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_formats::ui_movie::{Selector, Skin, Still, UiMovie};

use super::keys::{Glyphs, Keycaps, Place, PlacedKeys};
use super::{NotDrawn, Redrawn, icon_sheet, keyboard_copy, playstation_copy};

const CLASS: &str = "coroq.ui.PromptLayers";
const SCRIPT: &[u8] = include_bytes!("live/PromptLayers.abc");
const LEVELS: usize = 3;

pub(super) const PLACE_PROBE: &[u8] = b"coroq.ui.PromptPlace";
const LETTERS: [u8; LEVELS] = *b"BCD";

pub(super) fn level_of(letter: u8) -> Option<usize> {
    LETTERS.iter().position(|&known| known == letter)
}

fn renamed(bytes: &[u8], from: &[u8; 12], to: [u8; 12]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for at in 0..out.len().saturating_sub(from.len() - 1) {
        if out[at..at + from.len()] == *from {
            out[at..at + from.len()].copy_from_slice(&to);
        }
    }
    out
}

fn lettered(name: &[u8; 11], letter: u8) -> [u8; 12] {
    let mut out = [letter; 12];
    out[..11].copy_from_slice(name);
    out
}

fn level_script(level: usize) -> (String, Vec<u8>) {
    let letter = LETTERS[level];
    let class = lettered(b"PromptLayer", letter);
    let script = renamed(SCRIPT, b"PromptLayers", class);
    let script = renamed(&script, b"PromptFamily", lettered(b"PromptPlace", letter));
    (format!("coroq.ui.{}", String::from_utf8_lossy(&class)), script)
}

pub(super) fn movie(
    bytes: &[u8],
    keys: &PlacedKeys,
    glyphs: fn() -> Option<Box<dyn Glyphs>>,
    rule: Still,
) -> Result<Redrawn, NotDrawn> {
    let source = icon_sheet(bytes)?;
    let ids: Vec<_> = source.icons.iter().map(|icon| icon.clip).collect();
    let mut drawn: Vec<(&Keycaps, Redrawn)> = Vec::new();
    for place in Place::ALL {
        let caps = keys.at(place);
        if !drawn.iter().any(|(known, _)| *known == caps) {
            drawn.push((caps, keyboard_copy(bytes, caps, glyphs)?));
        }
    }
    let mut movies = Vec::with_capacity(drawn.len());
    for (caps, copy) in &drawn {
        movies.push((*caps, UiMovie::open(&copy.bytes).map_err(|_| NotDrawn::Untraceable)?));
    }
    let leaf = |place: Place| {
        let caps = keys.at(place);
        movies.iter().find(|(known, _)| *known == caps).map(|(_, movie)| Skin::Movie(movie)).ok_or(NotDrawn::Untraceable)
    };
    let [foot, vehicle, menu, aircraft, boat, passenger] = Place::ALL.map(leaf);
    let (foot, vehicle, menu, aircraft, boat, passenger) = (foot?, vehicle?, menu?, aircraft?, boat?, passenger?);
    let scripts: [_; LEVELS] = std::array::from_fn(level_script);
    let selector = |level: usize| Selector { class: &scripts[level].0, abc: &scripts[level].1 };
    let last = Skin::Choice(selector(2), [&boat, &passenger, &passenger]);
    let rest = Skin::Choice(selector(1), [&menu, &aircraft, &last]);
    let keyboard = Skin::Choice(selector(0), [&foot, &vehicle, &rest]);
    let pad = playstation_copy(bytes)?;
    let pad = UiMovie::open(&pad.bytes).map_err(|_| NotDrawn::Untraceable)?;
    let (bytes, icons) = source
        .movie
        .with_layers(&ids, &keyboard, &pad, Selector { class: CLASS, abc: SCRIPT }, rule)
        .map_err(NotDrawn::Unlayered)?;
    let font = drawn.first().and_then(|(_, copy)| copy.font.clone());
    Ok(Redrawn { bytes, icons, font })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_level_asks_for_a_class_of_its_own_and_the_script_keeps_its_length() {
        let count = |bytes: &[u8], name: &[u8]| bytes.windows(name.len()).filter(|w| *w == name).count();
        let (layers, family) = (count(SCRIPT, b"PromptLayers"), count(SCRIPT, b"PromptFamily"));
        assert!(layers >= 2 && family >= 2);
        for level in 0..LEVELS {
            let (class, script) = level_script(level);
            let letter = LETTERS[level];
            assert_eq!(level_of(letter), Some(level));
            assert_eq!((class.len(), script.len()), (CLASS.len(), SCRIPT.len()));
            assert_eq!(count(&script, b"PromptLayers") + count(&script, b"PromptFamily"), 0);
            assert_eq!(count(&script, &lettered(b"PromptLayer", letter)), layers);
            assert_eq!(count(&script, &lettered(b"PromptPlace", letter)), family);
        }
        assert_eq!(level_of(b'E'), None);
    }

    #[test]
    fn the_answers_of_the_levels_lead_to_each_place() {
        let led_to = |place: Place| match [0, 1, 2].map(|level| place.branch(level)) {
            [0, ..] => Place::OnFoot,
            [1, ..] => Place::Vehicle,
            [_, 0, _] => Place::Menu,
            [_, 1, _] => Place::Aircraft,
            [_, _, 0] => Place::Boat,
            _ => Place::Passenger,
        };
        assert_eq!(Place::ALL.map(led_to), Place::ALL);
    }
}
