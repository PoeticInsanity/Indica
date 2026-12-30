// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::sleep_cost::{REST_FIRST, REST_MOST};
use crate::diag::turns::Turns;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_REFLEX_SCREEN_AGAIN").map_or(true, |value| value.trim() != "0");
        tracing::info!(
            on,
            first = REST_FIRST,
            most = REST_MOST,
            "Reflex: the driver's sleep, back because the screen kept finished images waiting, is left again after a first \
             number of images, then after twice as many each time, and at once when a loading screen gives way to the \
             world (COROQ_REFLEX_SCREEN_AGAIN; 0: after the most images, whatever the title draws)"
        );
        on
    })
}

const MIDDLE: &str = "COROQ_REFLEX_SCREEN_MIDDLE";

pub(super) fn knows_the_middle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(MIDDLE);
    let on = *ON.get_or_init(|| {
        let on = std::env::var(MIDDLE).map_or(true, |value| value.trim() != "0");
        tracing::info!(
            on,
            "Reflex: with an image between two of the title's, that image counts among those the card still draws, one \
             more may wait for the screen and one long present alone says nothing, before the driver's sleep takes the \
             place of the engine's own wait ({MIDDLE}=0: as without it)"
        );
        on
    });
    on && TURNS.on()
}

pub(super) fn rest(before: u32, again: bool) -> u32 {
    if again { REST_FIRST.saturating_mul(1 << before.min(8)).min(REST_MOST) } else { REST_MOST }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sleep_is_left_again_after_600_images_then_twice_as_many_each_time() {
        assert_eq!([0, 1, 2, 3, 4, u32::MAX].map(|before| rest(before, true)), [600, 1_200, 2_400, 4_800, 4_800, 4_800]);
        assert_eq!([0, 1, 2].map(|before| rest(before, false)), [REST_MOST; 3]);
    }
}
