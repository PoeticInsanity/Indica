// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;

use crate::diag::turns::{self, Turns};

const SWITCH: &str = "COROQ_COPIES_DURING_CHANGES";
static TURNS: Turns = Turns::of(SWITCH);

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim() == "1")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        if on {
            tracing::info!(
                "copy table: a title buffer is found while another one is added or removed, and the graphics heap's copy \
                 without the table's lock ({SWITCH}=1; COROQ_TURNS={SWITCH}:16f compares both)"
            );
        }
        on
    })
}

thread_local! {
    static TURN: Cell<(u32, bool)> = const { Cell::new((u32::MAX, false)) };
}

#[inline]
pub(super) fn this_turn() -> bool {
    #[cfg(test)]
    if let Some(asked) = ASKED.get() {
        return asked;
    }
    if !on() {
        return false;
    }
    let frame = turns::frame();
    let (of, on) = TURN.get();
    if of == frame {
        return on;
    }
    let on = TURNS.on_at(frame);
    TURN.set((frame, on));
    on
}

#[cfg(test)]
thread_local! {
    static ASKED: Cell<Option<bool>> = const { Cell::new(None) };
}

#[cfg(test)]
pub(super) fn asked_by_this_thread(on: bool) {
    ASKED.set(Some(on));
}

#[cfg(test)]
mod tests;
