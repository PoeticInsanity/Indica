// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::overlay::signs;
use crate::presentation::splash::lockup::CARD;
use crate::presentation::splash::{self, lockup};

const OFF_CENTRE: f32 = 0.1;
const SAME_SHAPE: f32 = 0.01;
const MOST_OF_SCREEN: f32 = 0.9;

type Client = ([i32; 2], [u32; 2]);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stand {
    pub at: [f32; 2],
    pub scale: f32,
}

impl Stand {
    pub(super) fn now(size: [u32; 2]) -> Stand {
        let system = signs::system_scale(size[1]);
        let size = size.map(|side| side as f32);
        splash::stand()
            .zip(crate::host::shown_client())
            .and_then(|(card, client)| Stand::over(size, card, client))
            .unwrap_or_else(|| Stand::centred(size, system))
    }

    fn over(size: [f32; 2], card: splash::Stand, (corner, client): Client) -> Option<Stand> {
        let stretch = [0, 1].map(|i| size[i] / client[i] as f32);
        let at = [0, 1].map(|i| (card.at[i] - corner[i]) as f32 * stretch[i]);
        let scale = card.scale * stretch[1];
        let near_the_middle = |i: usize| {
            let side = CARD[i] * scale;
            at[i] >= 0.0 && at[i] + side <= size[i] && ((at[i] + side / 2.0) / size[i] - 0.5).abs() <= OFF_CENTRE
        };
        let same_shape = (stretch[0] / stretch[1] - 1.0).abs() <= SAME_SHAPE;
        (same_shape && near_the_middle(0) && near_the_middle(1)).then_some(Stand { at, scale })
    }

    fn centred(size: [f32; 2], scale: f32) -> Stand {
        let scale = (0..2).fold(scale, |scale, i| scale.min(MOST_OF_SCREEN * size[i] / CARD[i]));
        Stand { at: [0, 1].map(|i| ((size[i] - CARD[i] * scale) / 2.0).round()), scale }
    }

    pub(super) fn point(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [self.at[0] + x * self.scale, self.at[1] + y * self.scale]
    }

    pub(super) fn width(&self) -> f32 {
        (CARD[0] - 2.0 * lockup::MARGIN) * self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Client = ([0, 0], [1920, 1080]);

    #[test]
    fn the_curtain_takes_the_place_the_start_window_has_on_the_screen() {
        let card = splash::Stand { at: [600, 300], scale: 1.0 };
        assert_eq!(Stand::over([1920.0, 1080.0], card, SCREEN), Some(Stand { at: [600.0, 300.0], scale: 1.0 }));
        assert_eq!(Stand::over([3840.0, 2160.0], card, SCREEN), Some(Stand { at: [1200.0, 600.0], scale: 2.0 }));
        let second = splash::Stand { at: [2520, 300], scale: 1.0 };
        assert_eq!(Stand::over([1920.0, 1080.0], second, ([1920, 0], [1920, 1080])), Some(Stand { at: [600.0, 300.0], scale: 1.0 }));
        let large = splash::Stand { at: [1200, 596], scale: 2.0 };
        assert_eq!(Stand::over([1920.0, 1080.0], large, ([0, 0], [3840, 2160])), Some(Stand { at: [600.0, 298.0], scale: 1.0 }));
    }

    #[test]
    fn a_window_that_stands_elsewhere_keeps_the_mark_in_its_own_middle() {
        let card = splash::Stand { at: [600, 300], scale: 1.0 };
        for client in [([900, 0], [1280, 720]), ([0, 0], [700, 400]), ([1920, 0], [1920, 1080]), ([0, 0], [1920, 800])] {
            assert_eq!(Stand::over([1920.0, 1080.0], card, client), None, "{client:?}");
        }
        assert_eq!(Stand::centred([1920.0, 1080.0], 1.25), Stand { at: [510.0, 265.0], scale: 1.25 });
        let small = Stand::centred([1280.0, 720.0], 2.0);
        assert!(small.at.iter().all(|&at| at > 0.0) && CARD[1] * small.scale <= 648.1, "{small:?}");
    }
}
