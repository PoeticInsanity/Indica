// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::pressure::on_unless_off;
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_DLSS_NR_HDR_BLACKS";
pub(super) const HALF_KEPT_AT: f32 = 0.002;

static TURNS: Turns = Turns::of(SWITCH);

pub(super) fn held(hdr: bool, presented: u64) -> f32 {
    static ON: OnceLock<bool> = OnceLock::new();
    let on = hdr
        && *ON.get_or_init(|| {
            let on = on_unless_off(std::env::var(SWITCH).ok().as_deref());
            tracing::info!(
                on,
                "DLSS 5 neural rendering, HDR: {} ({SWITCH}: on unless 0)",
                if on {
                    "the darker the game's picture, the less of its model's change is kept, so that one step of its eight bits neither \
                     lifts a black nor puts it out"
                } else {
                    "its model's change is kept whole in the blacks, one step of its eight bits with it"
                }
            );
            on
        });
    if on && TURNS.on_at(presented as u32) { HALF_KEPT_AT } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_sdr_picture_keeps_its_model_s_answer_whole() {
        assert_eq!(held(false, 7), 0.0);
    }
}
