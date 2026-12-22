// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use super::super::panel::draw::Rect;

const EDGE: f32 = 18.0;
const APART: f32 = 12.0;
const GAUGE_EDGE: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    TopCentre,
    BottomRight,
    BottomCentre,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Berth {
    pub rect: Rect,
    pub moved: bool,
}

static PANEL: Mutex<Option<Rect>> = Mutex::new(None);

pub(in crate::overlay) fn panel_stands(rect: Rect) {
    *PANEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(rect);
}

pub(super) fn panel() -> Option<Rect> {
    PANEL.lock().unwrap_or_else(|e| e.into_inner()).filter(|_| super::super::corner_shown())
}

fn meets(a: &Rect, b: &Rect, apart: f32) -> bool {
    a.x < b.right() + apart && b.x < a.right() + apart && a.y < b.bottom() + apart && b.y < a.bottom() + apart
}

pub(super) fn find(spot: Spot, screen: [u32; 2], [w, h]: [f32; 2], s: f32, panel: Option<Rect>) -> Option<Berth> {
    let [width, height] = screen.map(|v| v as f32);
    let (edge, apart) = ((EDGE * s).round(), (APART * s).round());
    if w + 2.0 * edge > width || h + 2.0 * edge > height {
        return None;
    }
    let (centre, low) = (((width - w) / 2.0).round(), (height - edge - h).round());
    let own = match spot {
        Spot::TopCentre => Rect::new(centre, edge, w, h),
        Spot::BottomRight => Rect::new((width - edge - w).round(), low, w, h),
        Spot::BottomCentre => Rect::new(centre, (height - (GAUGE_EDGE * s).round() - h).round().max(edge), w, h),
    };
    let Some(panel) = panel.filter(|panel| meets(&own, panel, apart)) else {
        return Some(Berth { rect: own, moved: false });
    };
    let beside = match spot {
        Spot::TopCentre => Rect::new(centre, (panel.bottom() + apart).round(), w, h),
        Spot::BottomRight => Rect::new(edge, low, w, h),
        Spot::BottomCentre => Rect::new(centre, (panel.y - apart - h).round(), w, h),
    };
    let free = match spot {
        Spot::TopCentre => beside.bottom() <= height / 2.0,
        Spot::BottomRight => !meets(&beside, &panel, apart),
        Spot::BottomCentre => beside.y >= height / 2.0,
    };
    free.then_some(Berth { rect: beside, moved: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [([u32; 2], f32); 5] =
        [([1280, 720], 1.0), ([1920, 1080], 1.0), ([1920, 1080], 1.5), ([2560, 1440], 1.25), ([3840, 2160], 2.0)];
    const SIGNS: [(Spot, [f32; 2]); 3] =
        [(Spot::TopCentre, [340.0, 60.0]), (Spot::BottomRight, [210.0, 28.0]), (Spot::BottomCentre, [240.0, 28.0])];

    fn panel(place: usize, screen: [u32; 2], [w, h]: [f32; 2], s: f32) -> Rect {
        let [width, height] = screen.map(|v| v as f32);
        let (w, h, edge) = (w * s, h * s, 18.0 * s);
        let x = match place {
            0 | 2 => edge,
            1 | 3 => width - edge - w,
            _ => (width - w) / 2.0,
        };
        let y = if matches!(place, 2 | 3 | 5) { height - edge - h } else { edge };
        Rect::new(x, y, w, h)
    }

    #[test]
    fn nothing_ever_stands_over_the_panel() {
        for (screen, s) in SCREENS {
            for view in [[252.0, 231.0], [806.0, 54.0], [480.0, 520.0]] {
                for at in 0..6 {
                    let panel = panel(at, screen, view, s);
                    for (spot, [w, h]) in SIGNS {
                        let Some(berth) = find(spot, screen, [w * s, h * s], s, Some(panel)) else { continue };
                        assert!(!meets(&berth.rect, &panel, 0.0), "{spot:?} over place {at} on {screen:?}");
                        let r = berth.rect;
                        assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen[0] as f32 && r.bottom() <= screen[1] as f32);
                    }
                }
            }
        }
    }

    #[test]
    fn a_sign_alone_stands_at_its_own_place() {
        let find = |spot, size| find(spot, [1920, 1080], size, 1.0, None).unwrap();
        let notice = find(Spot::TopCentre, [340.0, 60.0]);
        assert_eq!(notice, Berth { rect: Rect::new(790.0, 18.0, 340.0, 60.0), moved: false });
        let state = find(Spot::BottomRight, [210.0, 28.0]);
        assert_eq!(state, Berth { rect: Rect::new(1692.0, 1034.0, 210.0, 28.0), moved: false });
        let gauge = find(Spot::BottomCentre, [240.0, 28.0]);
        assert_eq!(gauge, Berth { rect: Rect::new(840.0, 988.0, 240.0, 28.0), moved: false });
    }

    #[test]
    fn a_sign_moves_when_its_place_is_taken() {
        let (screen, s) = ([1920, 1080], 1.0);
        let band = panel(4, screen, [806.0, 54.0], s);
        let notice = find(Spot::TopCentre, screen, [340.0, 60.0], s, Some(band)).unwrap();
        assert!(notice.moved && notice.rect.y == band.bottom() + 12.0);
        let corner = panel(3, screen, [252.0, 231.0], s);
        let state = find(Spot::BottomRight, screen, [210.0, 28.0], s, Some(corner)).unwrap();
        assert!(state.moved && state.rect.x == 18.0);
        let low = panel(5, screen, [252.0, 130.0], s);
        let gauge = find(Spot::BottomCentre, screen, [240.0, 28.0], s, Some(low)).unwrap();
        assert!(gauge.moved && gauge.rect.bottom() == low.y - 12.0);
    }

    #[test]
    fn without_room_nothing_is_shown() {
        assert_eq!(find(Spot::BottomRight, [240, 700], [210.0, 28.0], 1.0, None), None);
        let wall = Rect::new(0.0, 0.0, 1280.0, 700.0);
        for (spot, size) in SIGNS {
            assert_eq!(find(spot, [1280, 720], size, 1.0, Some(wall)), None, "{spot:?}");
        }
    }
}
