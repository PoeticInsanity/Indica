// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use coroq_base::logging::title_log_dir;

use super::notes::{self, Word};
use super::{SWITCH, UNANSWERED, on};
use crate::host::adapter::{self, ShownOn};
use crate::host::present::other_screen::{Answer, Place, tried};
use crate::host::present_queue::{Asked, asked};
use crate::presentation::display::{self, Config};
use crate::presentation::middle_image::turned_off_at_the_start;

const SEEN: &str = "COROQ_OTHER_SCREEN_SEEN";

fn wanted() -> bool {
    asked() == Asked::Auto && (on() && !turned_off_at_the_start() || adapter::virtual_screens_are_told_apart())
}

fn needs_it(screen: ShownOn) -> bool {
    match (screen.on_another_card, screen.is_virtual) {
        (true, false) => on() && !turned_off_at_the_start(),
        (false, true) => adapter::virtual_screens_are_told_apart(),
        (false, false) | (true, true) => false,
    }
}

fn seen_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn seen() -> bool {
    cfg!(not(test)) && seen_by(std::env::var(SEEN).ok().as_deref())
}

pub fn try_other_screen(config: impl FnOnce() -> Config) {
    if !wanted() {
        return;
    }
    let Some(card) = adapter::device_luid() else { return };
    let Some((screen, area)) = display::asked_screen(&config()) else { return };
    let place = adapter::shown_by(screen, card);
    if !needs_it(place) {
        return;
    }
    let (Some(dir), Some(pair)) = (title_log_dir(), adapter::pair(screen, card)) else { return };
    if let Some(word) = notes::read(dir, &pair) {
        tracing::info!(
            target: "coroq_gpu::host",
            ?word,
            pair,
            "present queue: {}; tried before for this card and this screen, not again", super::whose(place)
        );
        return;
    }
    let began = Instant::now();
    let answer = tried(&Place { card, area, seen: seen() });
    let ms = began.elapsed().as_millis();
    let (word, said) = match &answer {
        Answer::Took(said) => (Some(Word::Took), said),
        Answer::Refused(said) => (Some(Word::Refused), said),
        Answer::NotTried(said) => (None, said),
    };
    let kept = word.map(|word| notes::write(dir, &pair, word));
    match word {
        Some(Word::Took) => tracing::info!(
            target: "coroq_gpu::host",
            ms,
            ?kept,
            pair,
            "present queue: {}; a process of its own showed images there from a queue of its own before the game: {said}",
            super::whose(place)
        ),
        Some(_) => tracing::warn!(
            target: "coroq_gpu::host",
            ms,
            ?kept,
            pair,
            "present queue: {}; a process of its own tried images there from a queue of its own before the game, and Windows \
             did not take them: {said}. The game's swap chain stays on the graphics queue, without Indica Flow, until the version, \
             a driver, the card or the screen changes ({SWITCH})",
            super::whose(place)
        ),
        None => {
            UNANSWERED.store(true, Relaxed);
            tracing::warn!(
                target: "coroq_gpu::host",
                ms,
                "present queue: {}; images could not be tried there before the game: {said}. The game's swap chain stays on the \
                 graphics queue, without Indica Flow, this time ({SWITCH})",
                super::whose(place)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_black_window_stays_hidden_when_told_so() {
        assert_eq!([None, Some("1"), Some(" 0 ")].map(seen_by), [true, true, false]);
        assert!(!seen(), "no window is shown in a test");
    }
}
