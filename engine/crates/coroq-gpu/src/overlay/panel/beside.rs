// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::menu::Stand;
use super::draw::Rect;

const APART: f32 = 12.0;
const LEAST: f32 = 0.25;
const SMALLER: f32 = 0.8;
const LEGIBLE: f32 = 0.9 / 1080.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Standing {
    Place(Rect),
    Sample(Rect),
    Away,
}

pub(super) fn standing(panel: &Rect, screen: [u32; 2], scale: f32, menu: &Stand) -> Standing {
    match free(panel, screen, APART * scale, menu) {
        Some(area) => Standing::Place(area),
        None => menu.sample.map_or(Standing::Away, Standing::Sample),
    }
}

fn free(panel: &Rect, screen: [u32; 2], apart: f32, menu: &Stand) -> Option<Rect> {
    let [mut left, mut top, mut right, mut bottom] = [0.0, 0.0, screen[0] as f32, screen[1] as f32];
    for own in menu.sheet.iter().chain(&menu.strip) {
        if panel.right() + apart <= own.x {
            right = right.min(own.x);
        } else if own.right() + apart <= panel.x {
            left = left.max(own.right());
        } else if panel.bottom() + apart <= own.y {
            bottom = bottom.min(own.y);
        } else if own.bottom() + apart <= panel.y {
            top = top.max(own.bottom());
        } else {
            return None;
        }
    }
    Some(Rect::new(left, top, right - left, bottom - top))
}

pub(super) fn smaller(panel: impl Fn(f32) -> Rect, screen: [u32; 2], wanted: f32, menu: &Stand) -> Option<(f32, Rect)> {
    let least = (wanted * SMALLER).min(screen[1] as f32 * LEGIBLE);
    std::iter::successors(Some(wanted), |scale| Some(scale - 0.25))
        .take_while(|&scale| scale >= least)
        .find_map(|scale| free(&panel(scale), screen, APART * scale, menu).map(|area| (scale, area)))
}

pub(super) fn sample_scale(room: &Rect, width: f32, height: f32, wanted: f32) -> Option<f32> {
    let scale = wanted.min(room.w / width);
    (scale >= LEAST && height * scale <= room.h).then_some(scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: Rect = Rect::new(300.0, 140.0, 1320.0, 800.0);
    const SCREEN: [u32; 2] = [1920, 1080];

    fn stands(panel: Rect, menu: Stand) -> Standing {
        standing(&panel, SCREEN, 1.0, &menu)
    }

    #[test]
    fn a_panel_with_room_beside_the_menu_stays_at_its_place() {
        let menu = Stand { sheet: Some(SHEET), ..Stand::default() };
        let left = Rect::new(18.0, 18.0, 252.0, 249.0);
        let right = Rect::new(1650.0, 813.0, 252.0, 249.0);
        let above = Rect::new(510.0, 18.0, 900.0, 54.0);
        assert_eq!(stands(left, menu), Standing::Place(Rect::new(0.0, 0.0, 300.0, 1080.0)));
        assert_eq!(stands(right, menu), Standing::Place(Rect::new(1620.0, 0.0, 300.0, 1080.0)));
        assert_eq!(stands(above, menu), Standing::Place(Rect::new(0.0, 0.0, 1920.0, 140.0)));
    }

    #[test]
    fn a_panel_the_menu_would_cut_gives_way_to_it() {
        let menu = Stand { sheet: Some(SHEET), ..Stand::default() };
        for [x, y] in [[18.0, 18.0], [1238.0, 18.0], [18.0, 682.0], [1238.0, 682.0]] {
            assert_eq!(stands(Rect::new(x, y, 664.0, 380.0), menu), Standing::Away);
        }
        let room = Rect::new(1318.0, 400.0, 272.0, 484.0);
        let page = Stand { sample: Some(room), share: 1.0, ..menu };
        assert_eq!(stands(Rect::new(18.0, 18.0, 664.0, 380.0), page), Standing::Sample(room));
        assert!(matches!(stands(Rect::new(18.0, 18.0, 252.0, 249.0), page), Standing::Place(_)));
    }

    #[test]
    fn the_simple_view_stands_in_its_corner_beside_the_menu() {
        use super::super::ui::{FIRST_UNITS, Place, View};
        let small = |screen: [u32; 2], wanted: f32, corner: usize| {
            let [width, height] = screen.map(|side| side as f32);
            let [w, h] = [1320.0, 800.0].map(|side| side * height / 1080.0);
            let sheet = Rect::new((width - w) / 2.0, (height - h) / 2.0, w, h);
            let menu = Stand { sheet: Some(sheet), ..Stand::default() };
            let at = |scale: f32| Place::Corner(corner).rect(FIRST_UNITS[View::Simple as usize].map(|side| side * scale), screen, scale, 0.0);
            let (scale, area) = smaller(at, screen, wanted, &menu)?;
            let panel = at(scale);
            assert!(panel.right() + APART * scale <= sheet.x || sheet.right() + APART * scale <= panel.x, "{screen:?} {panel:?}");
            assert!(area.x <= panel.x && panel.right() <= area.right() && area.y <= panel.y && panel.bottom() <= area.bottom());
            Some(scale)
        };
        for corner in 0..4 {
            for (screen, wanted, scale) in [
                ([1920, 1080], 1.0, Some(1.0)),
                ([1920, 1080], 1.25, Some(1.0)),
                ([1920, 1080], 1.5, Some(1.0)),
                ([2560, 1440], 1.0, Some(1.0)),
                ([2560, 1440], 1.25, Some(1.25)),
                ([2560, 1440], 1.5, Some(1.25)),
                ([3840, 2160], 1.5, Some(1.5)),
                ([3840, 2160], 2.0, Some(2.0)),
                ([1280, 1024], 1.0, None),
            ] {
                assert_eq!(small(screen, wanted, corner), scale, "{screen:?} at {wanted}, corner {corner}");
            }
        }
    }

    #[test]
    fn a_menu_put_aside_leaves_the_panel_its_place_over_the_bar() {
        let menu = Stand { strip: Some(Rect::new(610.0, 960.0, 700.0, 64.0)), ..Stand::default() };
        let high = Rect::new(18.0, 18.0, 664.0, 380.0);
        assert_eq!(stands(high, menu), Standing::Place(Rect::new(0.0, 0.0, 1920.0, 960.0)));
        assert_eq!(stands(Rect { y: 682.0, ..high }, menu), Standing::Away);
        assert_eq!(stands(high, Stand::default()), Standing::Place(Rect::new(0.0, 0.0, 1920.0, 1080.0)));
    }

    #[test]
    fn a_sample_is_as_wide_as_its_room_and_never_larger_than_the_panel() {
        let room = Rect::new(1318.0, 400.0, 272.0, 484.0);
        assert_eq!(sample_scale(&room, 664.0, 380.0, 1.0), Some(272.0 / 664.0));
        assert_eq!(sample_scale(&room, 252.0, 249.0, 1.0), Some(1.0));
        assert_eq!(sample_scale(&Rect { h: 140.0, ..room }, 664.0, 380.0, 1.0), None);
        assert_eq!(sample_scale(&Rect { w: 90.0, ..room }, 664.0, 380.0, 1.0), None);
    }
}
