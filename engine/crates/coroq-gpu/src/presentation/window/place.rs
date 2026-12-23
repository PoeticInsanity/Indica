// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetWindowLongPtrW, GetWindowRect, IsIconic, IsZoomed, WS_CAPTION};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub screen: [i32; 2],
    pub dpi: u32,
    pub picture: Option<[u32; 2]>,
    pub window: [i32; 4],
}

impl Place {
    fn reachable(&self) -> bool {
        let [x, y, w, h] = self.window;
        w >= 320
            && h >= 180
            && y >= 0
            && (0..self.screen[0]).contains(&x.saturating_add(w / 2))
            && (0..self.screen[1]).contains(&y.saturating_add(h / 2))
    }

    fn in_the_same_room(&self, other: &Place) -> bool {
        (self.screen, self.dpi, self.picture) == (other.screen, other.dpi, other.picture)
    }
}

struct Places {
    kept: Option<Place>,
    opened: Option<Place>,
    origin: [i32; 2],
    last: Option<[i32; 4]>,
}

impl Places {
    const fn new() -> Places {
        Places { kept: None, opened: None, origin: [0, 0], last: None }
    }

    fn open(&mut self, work: RECT, dpi: u32, picture: Option<[u32; 2]>, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
        self.origin = [work.left, work.top];
        self.last = None;
        let screen = [work.right - work.left, work.bottom - work.top];
        let centred = Place { screen, dpi, picture, window: [x - work.left, y - work.top, w, h] };
        let place = self.kept.filter(|kept| kept.in_the_same_room(&centred) && kept.reachable()).unwrap_or(centred);
        self.opened = Some(place);
        let [x, y, w, h] = place.window;
        [work.left + x, work.top + y, w, h]
    }

    fn left(&self) -> Option<Place> {
        let (opened, [x, y, w, h]) = (self.opened?, self.last?);
        let place = Place { window: [x - self.origin[0], y - self.origin[1], w, h], ..opened };
        (place != opened && place.reachable()).then_some(place)
    }
}

static PLACES: Mutex<Places> = Mutex::new(Places::new());

fn places() -> MutexGuard<'static, Places> {
    PLACES.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_WINDOW_PLACE").ok().as_deref().map(str::trim) != Some("0"))
}

pub fn keep(place: Place) {
    places().kept = Some(place);
}

pub fn left() -> Option<Place> {
    places().left()
}

pub(super) fn open(work: RECT, dpi: u32, picture: Option<[u32; 2]>, centred: [i32; 4]) -> [i32; 4] {
    let (kept, window) = {
        let mut places = places();
        (places.kept.is_some(), places.open(work, dpi, picture, centred))
    };
    if window != centred {
        let [left, top, width, height] = window;
        tracing::info!(left, top, width, height, "window: opens where it was left");
    } else if kept {
        tracing::info!("window: opens centred: its screen, the scale of that screen or the chosen size changed since it was left");
    }
    window
}

pub(crate) fn moved(hwnd: HWND) {
    let mut r = RECT::default();
    let framed = unsafe {
        GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0
            && !IsIconic(hwnd).as_bool()
            && !IsZoomed(hwnd).as_bool()
            && GetWindowRect(hwnd, &mut r).is_ok()
    };
    if framed {
        places().last = Some([r.left, r.top, r.right - r.left, r.bottom - r.top]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT { left: 2560, top: 40, right: 5120, bottom: 1440 };
    const CENTRED: [i32; 4] = [3192, 361, 1296, 759];

    fn opened(kept: Option<Place>) -> (Places, [i32; 4]) {
        let mut places = Places { kept, ..Places::new() };
        let window = places.open(WORK, 96, None, CENTRED);
        (places, window)
    }

    fn left_at(window: [i32; 4]) -> Option<Place> {
        let (mut places, _) = opened(None);
        places.last = Some(window);
        places.left()
    }

    #[test]
    fn the_window_opens_again_where_it_was_left() {
        assert_eq!(opened(None).1, CENTRED);
        for window in [[2700, 100, 1936, 1119], [2553, 40, 1294, 1407], [2560, 40, 2560, 1400]] {
            let left = left_at(window).expect("a place");
            assert_eq!(left.screen, [2560, 1400]);
            let (places, again) = opened(Some(left));
            assert_eq!(again, window);
            assert_eq!(places.left(), None);
        }
    }

    #[test]
    fn it_follows_its_screen_when_windows_moves_the_screen() {
        let left = left_at([2700, 100, 1936, 1119]).expect("a place");
        let mut places = Places { kept: Some(left), ..Places::new() };
        let work = RECT { left: -2560, top: 0, right: 0, bottom: 1400 };
        assert_eq!(places.open(work, 96, None, [-1928, 321, 1296, 759]), [-2420, 60, 1936, 1119]);
    }

    #[test]
    fn another_screen_size_scale_or_chosen_size_centres_it() {
        let left = left_at([2700, 100, 1936, 1119]).expect("a place");
        for other in [
            Place { screen: [1920, 1040], ..left },
            Place { dpi: 144, ..left },
            Place { picture: Some([1920, 1080]), ..left },
        ] {
            assert_eq!(opened(Some(other)).1, CENTRED, "{other:?}");
        }
    }

    #[test]
    fn a_window_that_did_not_move_leaves_the_file_as_it_is() {
        let (mut places, window) = opened(None);
        assert_eq!(places.left(), None);
        places.last = Some(window);
        assert_eq!(places.left(), None);
        assert_eq!(Places::new().left(), None);
    }

    #[test]
    fn a_window_left_out_of_reach_or_on_another_screen_is_not_kept() {
        for window in [
            [200, 100, 1296, 759],
            [1700, 100, 1296, 759],
            [4700, 100, 1296, 759],
            [3192, 1200, 1296, 759],
            [3192, 20, 1296, 759],
            [3192, 361, 160, 39],
        ] {
            assert_eq!(left_at(window), None, "{window:?}");
        }
    }

    #[test]
    fn a_kept_place_out_of_reach_centres_it() {
        let left = left_at([2700, 100, 1936, 1119]).expect("a place");
        for window in [[0, 0, 0, 0], [-4000, 0, 1296, 759], [0, -300, 1296, 759], [i32::MAX, 0, i32::MAX, 759]] {
            assert_eq!(opened(Some(Place { window, ..left })).1, CENTRED, "{window:?}");
        }
    }
}
