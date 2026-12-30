// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::ID3D12Device;

use super::elsewhere;
use crate::host::adapter::{display_lines, pair, shown_by, under};

const SWITCH: &str = "COROQ_PRESENT_QUEUE_FOLLOWS";
const STAYS_FOR: Duration = Duration::from_secs(1);
const TO_BE_LOOKED_AT: isize = 0;

struct Window {
    chain_on: Option<isize>,
    by_the_engine: bool,
    seen: Option<(isize, Instant)>,
    goes: bool,
}

static WINDOW: Mutex<Window> = Mutex::new(Window::NONE);

impl Window {
    const NONE: Window = Window { chain_on: None, by_the_engine: false, seen: None, goes: false };

    fn stays_on_another(&mut self, screen: isize, now: Instant) -> bool {
        if self.chain_on.is_none_or(|on| on == screen) {
            (self.seen, self.goes) = (None, false);
            return false;
        }
        match self.seen {
            Some((seen, since)) if seen == screen => now.saturating_duration_since(since) >= STAYS_FOR,
            _ => {
                (self.seen, self.goes) = (Some((screen, now)), false);
                false
            }
        }
    }
}

fn window() -> MutexGuard<'static, Window> {
    WINDOW.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(SWITCH).ok().is_none_or(|v| v.trim() != "0"))
}

fn screen_of(shown: HWND) -> isize {
    #[cfg(test)]
    if let Some(screen) = elsewhere::tests::screen_for_test() {
        return screen;
    }
    under(shown).0 as isize
}

pub(super) fn is_on_its_way() -> bool {
    on() && window().seen.is_some()
}

pub(in crate::host) fn chain_made(shown: HWND, by_the_engine: bool) {
    let screen = if elsewhere::left() { TO_BE_LOOKED_AT } else { screen_of(shown) };
    *window() = Window { chain_on: Some(screen), by_the_engine, ..Window::NONE };
}

pub(in crate::host) fn asks_for_another_chain(shown: HWND, device: &ID3D12Device) -> bool {
    if !on() {
        return false;
    }
    let screen = screen_of(shown);
    let mut window = window();
    if !window.stays_on_another(screen, Instant::now()) {
        return false;
    }
    if window.goes {
        return true;
    }
    let device = unsafe { device.GetAdapterLuid() };
    let (monitor, own_queue) = (under(shown), super::swap_chain_queue().is_some());
    let place = shown_by(monitor, device);
    if window.by_the_engine {
        elsewhere::is_about(place, || pair(monitor, device));
        window.goes = super::screen_elsewhere() && !elsewhere::keeps_away(place);
    }
    if window.goes {
        tracing::info!(
            target: "coroq_gpu::host",
            "present queue: the window has been on another screen for a second, which lets the swap chain present from a queue of its \
             own: it is made again there ({SWITCH}=0: as at the start of the game)"
        );
        return true;
    }
    if window.chain_on.replace(screen) == Some(TO_BE_LOOKED_AT) {
        return false;
    }
    if window.by_the_engine && own_queue {
        elsewhere::comes_to(place);
    }
    for line in display_lines(shown, device, own_queue) {
        tracing::info!(target: "coroq_gpu::host", "window, on another screen: {line}");
    }
    false
}

pub(in crate::host) fn chain_let_go() {
    if window().goes {
        super::goes_back_to_its_own();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_only_goes_by_a_screen_changes_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut window = Window::NONE;
        assert!(![0, 5_000].iter().any(|&ms| window.stays_on_another(1, at(ms))), "no swap chain yet");
        window.chain_on = Some(1);
        let on: Vec<bool> = [(1, 0), (2, 10), (2, 900), (1, 950), (2, 1_000), (3, 1_500), (3, 2_499), (3, 2_500), (3, 9_000), (1, 9_010)]
            .into_iter()
            .map(|(screen, ms)| window.stays_on_another(screen, at(ms)))
            .collect();
        assert_eq!(on, [false, false, false, false, false, false, false, true, true, false]);
    }
}
