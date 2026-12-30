// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod ahead;
mod notes;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use coroq_base::logging::title_log_dir;
use windows::Win32::Foundation::DXGI_STATUS_OCCLUDED;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::HRESULT;

use crate::host::adapter::{ShownOn, virtual_screens_are_told_apart};
use notes::Word;

pub use ahead::try_other_screen;

const SWITCH: &str = "COROQ_PRESENT_QUEUE_ELSEWHERE";
const ENOUGH: u32 = 60;

static PAIR: OnceLock<Option<String>> = OnceLock::new();
static ANOTHER_PAIR: AtomicBool = AtomicBool::new(false);
static UNANSWERED: AtomicBool = AtomicBool::new(false);
static GOES: AtomicBool = AtomicBool::new(false);
static TRIES: AtomicBool = AtomicBool::new(false);
static TAKEN: AtomicU32 = AtomicU32::new(0);
static REFUSED: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicBool = AtomicBool::new(false);
static NO_ROOM: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Answer {
    Taken,
    NotNow,
    Refused,
    CardLost,
}

fn answer(result: HRESULT) -> Answer {
    match result {
        DXGI_ERROR_WAS_STILL_DRAWING | DXGI_STATUS_OCCLUDED => Answer::NotNow,
        DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_RESET | DXGI_ERROR_DEVICE_HUNG | DXGI_ERROR_DRIVER_INTERNAL_ERROR => Answer::CardLost,
        _ if result.is_err() => Answer::Refused,
        _ => Answer::Taken,
    }
}

fn on_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on_by(std::env::var(SWITCH).ok().as_deref()))
}

pub(in crate::host) fn is_about(screen: ShownOn, pair: impl FnOnce() -> Option<String>) {
    if screen.is_virtual || (screen.on_another_card && on()) {
        let there = pair();
        let another = PAIR.get_or_init(|| there.clone()) != &there;
        if another && !ANOTHER_PAIR.load(Relaxed) {
            ends_well();
        }
        ANOTHER_PAIR.store(another, Relaxed);
    }
}

fn noted_pair() -> Option<&'static str> {
    PAIR.get()?.as_deref().filter(|_| !ANOTHER_PAIR.load(Relaxed))
}

fn before() -> Option<Word> {
    static BEFORE: OnceLock<Option<Word>> = OnceLock::new();
    let pair = noted_pair()?;
    *BEFORE.get_or_init(|| notes::read(title_log_dir()?, pair))
}

fn note(word: Word) -> Option<std::io::Result<()>> {
    Some(notes::write(title_log_dir()?, noted_pair()?, word))
}

fn refused() -> bool {
    REFUSED.load(Relaxed) || matches!(before(), Some(Word::Refused | Word::Playing))
}

fn passed() -> bool {
    #[cfg(test)]
    if tests::untried_for_test() {
        return true;
    }
    matches!(before(), Some(Word::Took | Word::PlayingOnce))
}

pub(super) fn keeps_away(screen: ShownOn) -> bool {
    match (screen.on_another_card, screen.is_virtual) {
        (false, false) => false,
        (false, true) => refused() || (virtual_screens_are_told_apart() && !passed()),
        (true, false) => !on() || refused() || !passed() || !crate::host::present::middle::chosen(),
        (true, true) => true,
    }
}

pub(super) fn kept_shut() -> bool {
    !on() || refused() || UNANSWERED.load(Relaxed)
}

pub(super) fn whose(screen: ShownOn) -> &'static str {
    if screen.is_virtual {
        "the window's screen is a virtual one"
    } else {
        "the window's display is on another card, where Windows copies the pictures"
    }
}

pub(super) fn why_not(screen: ShownOn) -> &'static str {
    if screen.on_another_card && screen.is_virtual {
        return "it counts for one of a card of its own (COROQ_VIRTUAL_SCREENS)";
    }
    if refused() {
        return if !REFUSED.load(Relaxed) && before() == Some(Word::Playing) {
            "the game ended before Windows had taken the first images that way, with this version, this card, this screen and these \
             drivers"
        } else {
            "Windows did not take the images that way before, with this version, this card, this screen and these drivers"
        };
    }
    if !screen.is_virtual && !on() {
        return "a queue of its own is not tried there (COROQ_PRESENT_QUEUE_ELSEWHERE=1 tries it)";
    }
    if screen.is_virtual || crate::host::present::middle::chosen() {
        return "no image was tried that way on this screen before the game";
    }
    "Indica Flow is off, nothing here needs it"
}

pub(super) fn comes_to(screen: ShownOn) {
    match (screen != ShownOn::default(), GOES.load(Relaxed)) {
        (true, false) => tries(screen),
        (false, true) => {
            ends_well();
            GOES.store(false, Relaxed);
        }
        _ => {}
    }
}

pub(super) fn is_forgiven() {
    for of_that_screen in [&GOES, &TRIES, &REFUSED, &LEFT] {
        of_that_screen.store(false, Relaxed);
    }
}

fn while_it_tries(screen: ShownOn) -> Word {
    let took_since = || title_log_dir().zip(noted_pair()).and_then(|(dir, pair)| notes::read(dir, pair)) == Some(Word::Took);
    let again = before() == Some(Word::PlayingOnce) && !took_since();
    if screen.is_virtual && !again { Word::PlayingOnce } else { Word::Playing }
}

pub(super) fn tries(screen: ShownOn) {
    TAKEN.store(0, Relaxed);
    TRIES.store(true, Relaxed);
    GOES.store(true, Relaxed);
    let left = note(while_it_tries(screen));
    tracing::info!(
        target: "coroq_gpu::host",
        noted = ?left,
        "present queue: {}: the swap chain presents from a queue of its own all the same, as Indica Flow needs, and from the \
         graphics queue again if Windows refuses one of the first {ENOUGH} images",
        whose(screen)
    );
}

pub(in crate::host) fn answers(present: impl FnOnce() -> HRESULT) -> HRESULT {
    #[cfg(test)]
    if let Some(refused) = tests::refuses_for_test() {
        answered(refused);
        return refused;
    }
    let result = present();
    answered(result);
    result
}

pub(crate) fn ends_well() {
    if TRIES.swap(false, Relaxed) && TAKEN.load(Relaxed) > 0 {
        note(Word::Took);
    }
}

pub(super) fn has_no_stand_ins() {
    if GOES.swap(false, Relaxed) {
        if TRIES.swap(false, Relaxed) {
            note(Word::Took);
        }
        REFUSED.store(true, Relaxed);
        tracing::warn!(
            target: "coroq_gpu::host",
            "present queue: no stand-ins for the buffers of a swap chain Windows copies elsewhere: it is made again on the graphics \
             queue, without Indica Flow ({SWITCH})"
        );
    }
}

pub(super) fn has_no_room(images: u32) {
    if REFUSED.swap(true, Relaxed) {
        return;
    }
    NO_ROOM.store(true, Relaxed);
    tracing::warn!(
        target: "coroq_gpu::host",
        images,
        "present queue: neither the card nor the PC's memory has had room for one stand-in for so many images in a row, and none \
         of them was shown: the swap chain is made again on the graphics queue, without Indica Flow until the next start"
    );
}

pub(super) fn had_no_room() -> bool {
    NO_ROOM.load(Relaxed)
}

fn answered(result: HRESULT) {
    if !GOES.load(Relaxed) && (result != DXGI_ERROR_ACCESS_DENIED || !super::moves::is_on_its_way()) {
        return;
    }
    let tries = TRIES.load(Relaxed);
    match answer(result) {
        Answer::NotNow | Answer::CardLost => {}
        _ if !tries && result != DXGI_ERROR_ACCESS_DENIED => {}
        Answer::Taken if TAKEN.fetch_add(1, Relaxed) + 1 < ENOUGH => {}
        Answer::Taken => {
            TRIES.store(false, Relaxed);
            note(Word::Took);
            tracing::info!(target: "coroq_gpu::host", "present queue: Windows took the first {ENOUGH} images for that screen");
        }
        Answer::Refused => {
            GOES.store(false, Relaxed);
            TRIES.store(false, Relaxed);
            REFUSED.store(true, Relaxed);
            if tries {
                note(Word::Refused);
            }
            tracing::warn!(
                target: "coroq_gpu::host",
                result = format_args!("{:#010x}", result.0 as u32),
                message = %result.message(),
                kept = tries,
                "present queue: Windows refused an image for the display of another card, or for a virtual one; the \
                 swap chain is made again on the graphics queue, without Indica Flow. Refused among the first {ENOUGH}, the next \
                 starts keep it there until the version, a driver, the card or the screen changes ({SWITCH})"
            );
        }
    }
}

pub(in crate::host) fn gives_up() -> bool {
    REFUSED.load(Relaxed) && !LEFT.load(Relaxed)
}

pub(super) fn leaves() -> bool {
    let refused = REFUSED.load(Relaxed);
    LEFT.store(refused, Relaxed);
    refused
}

pub(super) fn left() -> bool {
    LEFT.load(Relaxed)
}

#[cfg(test)]
pub(in crate::host) mod tests;
