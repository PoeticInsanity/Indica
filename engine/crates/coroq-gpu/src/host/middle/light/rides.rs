// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_LIGHT_RIDES";

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let on = *ON.get_or_init(|| {
        let on = !std::env::var(SWITCH).is_ok_and(|said| matches!(said.trim(), "0" | "off" | "false"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: close by what goes with the camera, as a car, the ground keeps the light it has beside it, and \
             no longer what it had there half a step before ({SWITCH}: on unless 0)"
        );
        on
    });
    on && TURNS.on()
}
