// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::rules;

pub(crate) fn asked(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        None | Some("") => None,
        Some(value) => Some(value != "0"),
    }
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    if let Some(&on) = ON.get() {
        return on;
    }
    let card = crate::memory::ballast::effective_size();
    if card == 0 {
        return false;
    }
    *ON.get_or_init(|| {
        let on = rules::six_gb(std::env::var("COROQ_SIX_GB_CARD").ok().as_deref(), card);
        if card < rules::LEVELS_FROM {
            tracing::info!(
                on,
                card_mb = card >> 20,
                "card memory: a card under {} MB {} (COROQ_SIX_GB_CARD, 0 for the rules of an 8 GB card): past its room \
                 the system moves out the cold copies first, then the streamed textures, then the geometry and the \
                 copies, and only last the targets and the ray tracing structures",
                rules::LEVELS_FROM >> 20,
                if on { "has rules of its own" } else { "has no rules of its own" }
            );
        }
        on
    })
}
