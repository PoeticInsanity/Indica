// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::TryLockError;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{B, HUB, Hub, fresh};
use crate::modules::storage::xgamesave;

const HELD: Duration = Duration::from_millis(100);
const TURN: Duration = Duration::from_millis(200);
const MOST: Duration = Duration::from_millis(500);
const MOST_STILL_OPEN: Duration = Duration::from_millis(900);
const LOOK: Duration = Duration::from_millis(4);

static PAGE: AtomicUsize = AtomicUsize::new(0);

pub fn page_at(address: usize, saved_in: &'static str) {
    xgamesave::count_settings_saves(saved_in);
    PAGE.store(address, Ordering::Release);
}

pub(crate) fn page_open() -> bool {
    let at = PAGE.load(Ordering::Acquire) as *const AtomicUsize;
    unsafe { at.as_ref() }.is_some_and(|page| page.load(Ordering::Acquire) != 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Saved,
    NoSave,
}

fn step(at: Duration, open: bool, saved: bool) -> Result<u32, End> {
    if saved {
        Err(End::Saved)
    } else if at >= if open { MOST_STILL_OPEN } else { MOST } {
        Err(End::NoSave)
    } else {
        let turn = at.as_millis() % TURN.as_millis();
        Ok(if open && turn < HELD.as_millis() { B } else { 0 })
    }
}

fn press(hub: &Hub, buttons: u32) -> bool {
    let mut state = match hub.state.try_lock() {
        Ok(state) => state,
        Err(TryLockError::Poisoned(state)) => state.into_inner(),
        Err(TryLockError::WouldBlock) => return false,
    };
    state.press = Some(buttons);
    true
}

pub(crate) fn before_exit() {
    if !page_open() || !fresh::wanted_by(std::env::var("COROQ_EXIT_LEAVES_MENU").ok().as_deref()) {
        return;
    }
    let began = Instant::now();
    let saves = xgamesave::settings_saves();
    let (mut presses, mut held) = (0, 0);
    let end = loop {
        let saved = xgamesave::settings_saves() != saves;
        match step(began.elapsed(), page_open(), saved) {
            Ok(buttons) => {
                if press(&HUB, buttons) {
                    presses += u32::from(buttons != 0 && buttons != held);
                    held = buttons;
                }
                std::thread::sleep(LOOK);
            }
            Err(end) => break end,
        }
    };
    press(&HUB, 0);
    tracing::info!(
        presses,
        ms = began.elapsed().as_millis() as u64,
        page_gone = !page_open(),
        "quit: the title's Settings page was open, so it is left first, as the player would with B: {} \
         (COROQ_EXIT_LEAVES_MENU=0: the game ends on the page)",
        match end {
            End::Saved => "its changes are saved",
            End::NoSave => "no save yet, and the exit goes on",
        }
    );
}

#[cfg(test)]
mod tests {
    use super::super::{
        A, Bindings, GAMEPAD_KIND, KeyState, PadState, Reading, Rumbler, S_OK, Source, Value, current_reading,
        reading_release,
    };
    use super::*;

    struct Nothing;

    impl Source for Nothing {
        fn pad(&mut self, _: usize) -> Option<PadState> {
            None
        }
        fn keys(&mut self) -> Vec<KeyState> {
            Vec::new()
        }
        fn rumbler(&self) -> Rumbler {
            Box::new(|_, _, _| {})
        }
    }

    fn poll(hub: &'static Hub, pad: Option<PadState>, ms: u64) {
        let pads = [pad, None, None, None];
        hub.state().poll(&hub.devices, pads, Vec::new(), Bindings::default, PadState::default, ms * 1000 + 1);
    }

    fn read(hub: &'static Hub) -> Option<PadState> {
        let mut out = std::ptr::null();
        if current_reading(&hub.object, GAMEPAD_KIND, std::ptr::null(), &mut out) != S_OK {
            return None;
        }
        let reading = out.cast::<Reading>();
        let pad = match unsafe { &(*reading).value } {
            Value::Pad(pad) => Some(*pad),
            Value::Keys(_) => None,
        };
        reading_release(reading);
        pad
    }

    fn only(buttons: u32) -> Option<PadState> {
        Some(PadState { buttons, ..PadState::default() })
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Shown {
        Brightness,
        Page,
        Pause,
    }

    struct Title {
        shown: Shown,
        saves: bool,
        frame: u64,
    }

    #[derive(Debug)]
    struct Exit {
        end: End,
        ms: u64,
        presses: u32,
    }

    fn exit_of(title: &Title, pad: Option<PadState>) -> Exit {
        const TURNING: u64 = 200;
        const SAVED: u64 = 115;
        const GONE: u64 = 600;
        let hub = Hub::new(Box::new(Nothing));
        let (mut shown, mut heard_from) = (title.shown, 0);
        let (mut before, mut pressed_at, mut held, mut presses) = (0, 0, 0, 0);
        let mut left: Option<u64> = None;
        for ms in (0..1000).step_by(4) {
            let since = left.map(|at| ms - at);
            let saved = title.saves && since.is_some_and(|ms| ms >= SAVED);
            match step(Duration::from_millis(ms), since.is_none_or(|ms| ms < GONE), saved) {
                Ok(buttons) => {
                    assert!(press(hub, buttons));
                    presses += u32::from(buttons != 0 && buttons != held);
                    held = buttons;
                }
                Err(end) => return Exit { end, ms, presses },
            }
            if ms % 8 == 0 {
                poll(hub, pad, ms);
            }
            if ms % title.frame != title.frame / 2 {
                continue;
            }
            let now = read(hub).map_or(0, |pad| pad.buttons) & B;
            if now > before {
                pressed_at = ms;
            }
            let heard = before > now && pressed_at >= heard_from;
            before = now;
            if heard && shown != Shown::Pause {
                heard_from = ms + TURNING;
                shown = if shown == Shown::Brightness { Shown::Page } else { Shown::Pause };
                left = (shown == Shown::Pause).then_some(ms);
            }
        }
        panic!("the exit still waits after a second");
    }

    #[test]
    fn the_exit_goes_on_at_the_save_while_the_page_is_still_going_away() {
        for pad in [None, only(0), only(A)] {
            let exit = exit_of(&Title { shown: Shown::Page, saves: true, frame: 16 }, pad);
            assert_eq!(exit.end, End::Saved, "{exit:?}");
            assert!((210..250).contains(&exit.ms) && exit.presses <= 2, "{exit:?}");
        }
    }

    #[test]
    fn the_brightness_screen_then_the_page_are_left_before_the_exit_goes_on() {
        let exit = exit_of(&Title { shown: Shown::Brightness, saves: true, frame: 16 }, None);
        assert_eq!(exit.end, End::Saved, "{exit:?}");
        assert!((610..650).contains(&exit.ms), "{exit:?}");
    }

    #[test]
    fn a_title_at_fifteen_frames_a_second_still_reads_the_press() {
        let exit = exit_of(&Title { shown: Shown::Page, saves: true, frame: 64 }, None);
        assert_eq!(exit.end, End::Saved, "{exit:?}");
    }

    #[test]
    fn the_exit_waits_half_a_second_at_most_or_nine_tenths_with_the_page_still_open() {
        let gone = exit_of(&Title { shown: Shown::Page, saves: false, frame: 16 }, None);
        assert_eq!(gone.end, End::NoSave, "{gone:?}");
        assert!((700..730).contains(&gone.ms), "{gone:?}");
        let stuck = exit_of(&Title { shown: Shown::Page, saves: true, frame: 2000 }, None);
        assert_eq!((stuck.end, stuck.ms), (End::NoSave, 900), "{stuck:?}");
    }

    #[test]
    fn b_is_pressed_only_on_an_open_page() {
        let at = Duration::from_millis;
        assert_eq!(step(at(0), true, false), Ok(B));
        assert_eq!(step(at(100), true, false), Ok(0));
        assert_eq!(step(at(200), true, false), Ok(B));
        assert_eq!(step(at(204), false, false), Ok(0));
        assert_eq!(step(at(208), true, true), Err(End::Saved));
        assert_eq!(step(at(500), false, false), Err(End::NoSave));
        assert_eq!(step(at(500), true, false), Ok(0));
        assert_eq!(step(at(900), true, false), Err(End::NoSave));
    }

    #[test]
    fn the_title_reads_the_press_alone_even_with_no_pad_left() {
        let hub = Hub::new(Box::new(Nothing));
        let played = Some(PadState { buttons: A, left_x: 1.0, ..PadState::default() });
        let sees = |buttons, pad, ms| {
            if let Some(buttons) = buttons {
                assert!(press(hub, buttons));
            } else {
                hub.state().press = None;
            }
            poll(hub, pad, ms);
            read(hub)
        };
        assert_eq!(sees(None, played, 8), played);
        assert_eq!(sees(Some(B), played, 16), only(B));
        assert_eq!(sees(Some(0), played, 24), only(0));
        assert_eq!(sees(None, None, 32), None);
        assert_eq!(sees(Some(B), None, 40), only(B));
    }

    #[test]
    fn a_pad_state_held_elsewhere_never_stops_the_exit() {
        let hub = Hub::new(Box::new(Nothing));
        let elsewhere = hub.state();
        assert!(!press(hub, B));
        drop(elsewhere);
        assert!(press(hub, B));
        assert_eq!(hub.state().press, Some(B));
    }

    #[test]
    fn only_a_page_the_title_shows_counts_as_open() {
        static SHOWN: AtomicUsize = AtomicUsize::new(0);
        assert!(!page_open());
        page_at(&raw const SHOWN as usize, "Settings");
        assert!(!page_open());
        SHOWN.store(0x1000, Ordering::Release);
        assert!(page_open());
        page_at(0, "Settings");
        assert!(!page_open());
        before_exit();
    }
}
