// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use coroq_gpu::presentation::window;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::System::Diagnostics::Debug::IMAGE_SCN_MEM_WRITE;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::super::mouse;

const WORD: usize = size_of::<usize>();
const PINNED: i32 = 4;

struct Words(Vec<Range<usize>>);

struct Its {
    words: Words,
    asks: usize,
}

static ITS: OnceLock<Its> = OnceLock::new();
static ANSWERED: AtomicBool = AtomicBool::new(false);
static QUIET: AtomicBool = AtomicBool::new(false);

impl Words {
    fn of(dll: &coroq_loader::LoadedImage) -> Words {
        let written = dll.info().sections.iter().filter(|part| part.characteristics & IMAGE_SCN_MEM_WRITE != 0);
        let words = |part: &coroq_image::Section| {
            let from = dll.base() + part.rva as usize;
            from..from + part.virtual_size as usize / WORD * WORD
        };
        Words(written.map(words).collect())
    }

    fn replace(&self, was: usize, now: usize) -> usize {
        let replaced = |at: &usize| {
            let word = unsafe { AtomicUsize::from_ptr(*at as *mut usize) };
            word.load(Ordering::Relaxed) == was
                && word.compare_exchange(was, now, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        };
        self.0.iter().flat_map(|part| part.clone().step_by(WORD)).filter(replaced).count()
    }
}

pub(super) fn mapped(dll: &coroq_loader::LoadedImage) {
    if let Some(asks) = asked_of_windows() {
        let _ = ITS.set(Its { words: Words::of(dll), asks });
    }
}

fn asked_of_windows() -> Option<usize> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::core::{s, w};
    let function = unsafe { GetProcAddress(GetModuleHandleW(w!("user32.dll")), s!("GetForegroundWindow")) };
    function.map(|function| function as usize)
}

extern "system" fn game_in_front() -> HWND {
    let front = unsafe { wm::GetForegroundWindow() };
    if quiet() || window::game_window() != Some(front) { std::ptr::null_mut() } else { front }
}

pub(super) fn quiet() -> bool {
    QUIET.load(Ordering::Acquire)
}

#[cfg(test)]
pub(crate) fn set_quiet(on: bool) {
    QUIET.store(on, Ordering::Release);
}

fn stays_quiet(was: bool, up: bool, held: impl FnOnce() -> bool) -> bool {
    up || was && held()
}

pub(super) fn answered() -> bool {
    ANSWERED.load(Ordering::Relaxed)
}

pub(super) fn never_asked() {
    static SAID: AtomicBool = AtomicBool::new(false);
    if ITS.get().is_some() && !answered() && !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "truekeys: this version does not ask for the window in front where the others do: it may keep the pointer \
             while one of our screens is up"
        );
    }
}

pub(super) fn poll(up: bool, look: bool) {
    let quiet = stays_quiet(quiet(), up, || mouse::held_buttons().next().is_some());
    let began = !QUIET.swap(quiet, Ordering::AcqRel) && quiet;
    let Some(its) = ITS.get() else { return };
    if !answered() {
        if !look || its.words.replace(its.asks, game_in_front as *const () as usize) == 0 {
            return;
        }
        ANSWERED.store(true, Ordering::Relaxed);
        tracing::info!(
            "truekeys: it learns from us whether the game's window is in front: never while one of our screens is \
             up, where the pointer is free and the mouse is ours"
        );
    }
    let given_back = window::launch_window().is_some_and(|launch| its.words.replace(launch, 0) != 0);
    if given_back {
        tracing::info!("truekeys: it had taken the launch window for the game's: it waits for the game's");
    }
    if quiet && (began || given_back || pinned()) && ours_in_front() {
        unsafe { wm::ClipCursor(std::ptr::null()) };
    }
}

fn pinned() -> bool {
    let mut clip = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let read = unsafe { wm::GetClipCursor(&mut clip) } != 0;
    read && (clip.right - clip.left <= PINNED || clip.bottom - clip.top <= PINNED)
}

fn ours_in_front() -> bool {
    let mut process = 0;
    unsafe { wm::GetWindowThreadProcessId(wm::GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_words_are_changed() {
        let memory = [5, 7, 5, 9, 5, 5].map(AtomicUsize::new);
        let at = memory.as_ptr() as usize;
        let words = Words(vec![at + WORD..at + 3 * WORD, at + 4 * WORD..at + 5 * WORD]);
        assert_eq!((words.replace(5, 1), words.replace(5, 1), words.replace(7, 0)), (2, 0, 1));
        assert_eq!(memory.map(AtomicUsize::into_inner), [5, 0, 1, 9, 1, 5]);
    }

    #[test]
    fn the_button_that_closes_our_screen_is_not_the_games() {
        assert!(stays_quiet(false, true, || false) && stays_quiet(true, true, || false));
        assert!(stays_quiet(true, false, || true));
        assert!(!stays_quiet(true, false, || false) && !stays_quiet(false, false, || true));
    }

    #[test]
    fn windows_own_answer_is_the_one_it_keeps() {
        assert!(asked_of_windows().is_some_and(|asks| asks != game_in_front as *const () as usize));
        assert!(game_in_front().is_null(), "no window of the game here");
    }
}
