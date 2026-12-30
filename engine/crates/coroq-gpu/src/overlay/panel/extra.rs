// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::super::perf::translated;
use super::words::{self, Words};
use crate::host::{MiddleImageRefused as Refused, middle_image_refused as refused};
use crate::presentation::middle_image;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraImage {
    Off,
    Open,
    Stopped(&'static str, Option<Named>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Number(u32),
    Row(&'static str),
}

impl Named {
    pub fn said(self, t: impl Fn(&str) -> String) -> String {
        match self {
            Named::Number(number) => number.to_string(),
            Named::Row(key) => {
                let label = t(key);
                let flag = label.find(['(', '\u{ff08}']).filter(|&at| at > 0);
                label[..flag.unwrap_or(label.len())].trim_end().to_owned()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Extra {
    Drawn,
    Kept(String),
}

static ROW: OnceLock<fn() -> ExtraImage> = OnceLock::new();

pub fn set_extra_image(row: fn() -> ExtraImage) {
    let _ = ROW.set(row);
}

pub(super) fn now(drawn: f32, words: &Words) -> Option<Extra> {
    if drawn > 0.0 || middle_image::on_the_screen() {
        return Some(Extra::Drawn);
    }
    away(words).map(Extra::Kept)
}

pub(super) fn away(words: &Words) -> Option<String> {
    let row = ROW.get().map_or(ExtraImage::Off, |row| row());
    let refused = refused().filter(|_| middle_image::ready());
    kept(row, refused, &words.extra, translated)
}

fn kept(row: ExtraImage, refused: Option<Refused>, words: &words::Extra, t: impl Fn(&str) -> String) -> Option<String> {
    Some(match (row, refused) {
        (ExtraImage::Off, _) => return None,
        (_, Some(Refused::Unseen)) => words.unseen.clone(),
        (ExtraImage::Stopped(key, named), _) => first_sentence(&naming(t(key), named.map(|named| named.said(&t)))).to_owned(),
        (ExtraImage::Open, None | Some(Refused::NotKnown | Refused::Announced)) => words.soon.clone(),
        (ExtraImage::Open, Some(_)) => words.none_drawn.clone(),
    })
}

fn naming(said: String, named: Option<String>) -> String {
    named.map_or_else(|| said.clone(), |named| said.replace("{0}", &named))
}

pub(super) fn first_sentence(said: &str) -> &str {
    let end = [". ", "。"].iter().filter_map(|stop| Some(said.find(stop)? + stop.trim_end().len())).min();
    &said[..end.unwrap_or(said.len())]
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOST: &str = "menu.sw.middle_image.why.lost";

    fn said(code: &str, row: ExtraImage, refused: Option<Refused>) -> Option<String> {
        kept(row, refused, &Words::in_language(code).extra, |key| words::text(code, key))
    }

    #[test]
    fn the_reason_is_the_one_of_the_row_in_its_first_sentence() {
        let en = |row, refused| said("en", row, refused);
        assert_eq!(en(ExtraImage::Off, Some(Refused::Unseen)), None, "turned off: nothing is said");
        let generated = ExtraImage::Stopped("menu.sw.middle_image.why.generation", None);
        assert_eq!(en(generated, Some(Refused::Generated)).as_deref(), Some("Not available with frame generation on."));
        let lost = en(ExtraImage::Stopped(LOST, None), None);
        assert_eq!(lost.as_deref(), Some("Paused: with it on, the graphics card stopped responding twice."));
        assert!(said("zh-CN", ExtraImage::Stopped(LOST, None), None).is_some_and(|said| said.ends_with('。') && said.matches('。').count() == 1));
    }

    #[test]
    fn what_the_row_has_no_words_for_is_said_too() {
        let en = |row, refused| said("en", row, refused).unwrap();
        for refused in [None, Some(Refused::NotKnown), Some(Refused::Announced)] {
            assert_eq!(en(ExtraImage::Open, refused), "Starts after a few seconds of play", "{refused:?}");
        }
        assert_eq!(en(ExtraImage::Open, Some(Refused::Timing)), "Paused: the extra frame cannot be drawn here");
        let none = ExtraImage::Stopped("menu.sw.middle_image.state.none_drawn", None);
        for row in [ExtraImage::Open, none] {
            assert_eq!(en(row, Some(Refused::Unseen)), "Paused: the game is in the background", "it is why none is drawn");
        }
    }

    #[test]
    fn a_screen_too_slow_says_how_fast_it_takes() {
        for hz in [58, 115] {
            let slow = ExtraImage::Stopped("menu.sw.middle_image.state.vsync", Some(Named::Number(hz)));
            let said = said("en", slow, Some(Refused::VSync));
            assert_eq!(said, Some(format!("Paused: with V-Sync, it needs a screen of {hz} Hz or more")));
        }
    }

    #[test]
    fn the_setting_that_held_it_at_the_start_is_named_without_its_flag() {
        let held = ExtraImage::Stopped("menu.sw.middle_image.state.held_at_start", Some(Named::Row("menu.frame_warp")));
        let said = |code: &str| said(code, held, None).unwrap();
        assert_eq!(said("en"), "Paused for this session: “Frame Warp” was blocking it when the game started");
        assert_eq!(said("fr"), "En pause pour cette partie : « Frame Warp » l’empêchait au lancement du jeu");
        assert!(said("zh-CN").contains("Frame Warp") && !said("zh-CN").contains(['{', '（']));
    }

    #[test]
    fn frames_that_were_drawn_need_no_reason() {
        let words = Words::in_language("en");
        assert_eq!((now(33.0, &words), away(&words)), (Some(Extra::Drawn), None));
    }
}
