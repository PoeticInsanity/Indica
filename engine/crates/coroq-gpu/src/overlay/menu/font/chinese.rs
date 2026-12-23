// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Font, Script, Style, family, load, slot, system_face, system_fonts};
use std::collections::BTreeSet;
use std::sync::OnceLock;
use windows::Win32::Graphics::DirectWrite::{IDWriteFontCollection, IDWriteFontFace};
use windows::core::{PCWSTR, w};

const CATALOG: &str = include_str!("../../../../../coroq-hle/src/settings/locales/zh-CN.json");
const REGENERATION: &str =
    include_str!("../../../../../coroq-hle/src/settings/regeneration.json");
const OUTPUTS: [&str; 6] = ["扬声器", "头戴式耳机", "耳麦", "数字音频", "线路输出", "虚拟声卡"];
const FAMILIES: &[PCWSTR] = &[
    w!("Microsoft YaHei UI"),
    w!("Microsoft YaHei"),
    w!("DengXian"),
    w!("SimHei"),
    w!("SimSun"),
    w!("Noto Sans CJK SC"),
];

pub(super) fn characters() -> &'static [char] {
    static EXTRA: OnceLock<Vec<char>> = OnceLock::new();
    EXTRA.get_or_init(|| {
        CATALOG
            .chars()
            .chain(REGENERATION.chars())
            .chain("简体中文".chars())
            .chain(OUTPUTS.iter().flat_map(|name| name.chars()))
            .filter(|&c| !c.is_ascii() && slot(c).is_none())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    })
}

fn select() -> Option<usize> {
    static SELECTED: OnceLock<Option<usize>> = OnceLock::new();
    *SELECTED.get_or_init(|| {
        let (_, collection) = system_fonts().ok()?;
        let codes: Vec<u32> = characters().iter().copied().map(u32::from).collect();
        let selected = FAMILIES.iter().position(|name| {
            let Some((family, _)) = family(&collection, &[*name]) else {
                return false;
            };
            system_face(&family, 400)
                .and_then(|face| load(face, &codes))
                .is_ok_and(|loaded| !loaded.indices.contains(&0))
        });
        if selected.is_none() {
            tracing::warn!("overlay: no system face covers simplified Chinese, using English");
        }
        selected
    })
}

pub fn chinese_available() -> bool {
    select().is_some()
}

pub fn chinese_family() -> Option<PCWSTR> {
    select().map(|at| FAMILIES[at])
}

pub(super) const STRONG: i32 = 600;

pub(super) fn faces(collection: &IDWriteFontCollection) -> Option<(IDWriteFontFace, IDWriteFontFace)> {
    let (family, _) = family(collection, &[chinese_family()?])?;
    Some((system_face(&family, 400).ok()?, system_face(&family, 700).ok()?))
}

impl Font {
    pub(crate) fn chinese_lines(
        &self,
        style: Style,
        text: &str,
        width: f32,
    ) -> Option<Vec<String>> {
        if self.script != Script::Chinese {
            return None;
        }
        let mut lines = Vec::new();
        let mut line = String::new();
        let mut start = 0;
        let mut previous = ' ';
        for (i, c) in text
            .char_indices()
            .chain(std::iter::once((text.len(), '\n')))
        {
            if i > start
                && (c == '\n'
                    || (!"。，、：？！）”".contains(c)
                        && !"（“".contains(previous)
                        && (previous.is_ascii_whitespace() || c >= '、' || previous >= '、')))
            {
                let piece = &text[start..i];
                let end = line.len();
                line.push_str(piece);
                if end > 0 && self.measure(style, line.trim_end(), 0.0) > width {
                    lines.push(line[..end].trim_end().to_owned());
                    line.clear();
                    line.push_str(piece.trim_start());
                }
                start = i;
            }
            previous = c;
        }
        if !line.is_empty() {
            lines.push(line.trim_end().to_owned());
        }
        Some(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FIGURES, Set, build};
    use super::*;

    #[test]
    fn the_usual_names_of_sound_outputs_are_drawn_whole() {
        let font = build(1., Script::Chinese, Set::Menu).unwrap();
        for style in [Style::Nav, Style::Text, Style::Note] {
            let face = font.face(style);
            for c in OUTPUTS.iter().flat_map(|name| name.chars()) {
                assert!(face.own(c).is_some_and(|glyph| glyph.width > 0), "{style:?} {c}");
            }
        }
    }

    #[test]
    fn the_name_of_a_key_is_drawn_whole() {
        for set in [Set::Menu, Set::Panel] {
            let font = build(1., Script::Chinese, set).unwrap();
            for style in FIGURES {
                for &c in characters() {
                    assert!(font.face(style).own(c).is_some_and(|glyph| glyph.advance > 0.), "{set:?} {style:?} {c}");
                }
            }
        }
    }

    #[test]
    fn a_heading_is_heavier_than_a_row() {
        let font = build(1., Script::Chinese, Set::Menu).unwrap();
        let ink = |style: Style, c: char| {
            let glyph = font.face(style).own(c).unwrap();
            let across = glyph.x as usize..(glyph.x + glyph.width) as usize;
            (glyph.y..glyph.y + glyph.height)
                .flat_map(|y| &font.pixels[(y * font.width) as usize..][across.clone()])
                .map(|&p| f64::from(p) / 255.)
                .sum::<f64>()
        };
        for c in "图形阴影质量显示操控".chars() {
            let (row, heading) = (ink(Style::Nav, c), ink(Style::Head, c));
            assert!(heading > row * 1.15, "{c}: {row:.1} in a row, {heading:.1} in a heading");
        }
    }
}
