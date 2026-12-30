// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use super::super::super::Shader;
use super::super::super::host::HostPipeline;
use super::{LIGHT, LIGHT_HOLD, SWITCH as BY_HAND, made_beside, may_rest, title_of};
use crate::diag::turns::Turns;

pub(super) const SWITCH: &str = "COROQ_GI_HOLD";

static TURNS: Turns = Turns::of(SWITCH);

pub(super) static MADE: OnceLock<HostPipeline> = OnceLock::new();

pub(super) fn asked(value: Option<&str>, in_turns: bool) -> bool {
    value.map_or(in_turns, |value| value.trim() == "1")
}

pub(super) fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| asked(std::env::var(SWITCH).ok().as_deref(), TURNS.takes_turns()))
}

pub(super) fn is_of(hash: &str) -> bool {
    hash == LIGHT_HOLD.hash
}

pub(super) fn makes_the_one_that_holds(shader: &Arc<Shader>) {
    if !is_of(&shader.hash) || !wanted() || MADE.get().is_some() {
        return;
    }
    if !LIGHT.wanted() {
        tracing::info!(
            hash = LIGHT_HOLD.hash,
            "pipelines: the title's program runs, which holds no light ({}=0)",
            LIGHT.switch
        );
        return;
    }
    if !may_rest(std::env::var(BY_HAND).ok().as_deref(), crate::host::our_shaders_rest()) {
        tracing::info!(
            hash = LIGHT_HOLD.hash,
            "pipelines: the light the rays bring is not held in the session after a lost card ({BY_HAND}=1: it is)"
        );
        return;
    }
    match made_beside(title_of(shader).unwrap_or(shader), &LIGHT_HOLD) {
        Ok(made) => {
            let _ = MADE.set(made);
            tracing::info!(
                hash = LIGHT_HOLD.hash,
                in_turns = TURNS.takes_turns(),
                "pipelines: the light the rays bring is held from picture to picture, on metal too, until it really changes \
                 ({SWITCH}: 1 to hold it; at the console's pace, it does not rest meanwhile)"
            );
        }
        Err(why) => tracing::warn!(
            hash = LIGHT_HOLD.hash,
            %why,
            "pipelines: the light the rays bring is not held, it runs as without {SWITCH}"
        ),
    }
}

pub(super) fn of_this_turn(made: &HostPipeline) -> Option<&'static HostPipeline> {
    let holds = MADE.get()?;
    let [stage] = made.stages.as_slice() else { return None };
    (made.compute && is_of(&stage.shader.hash) && TURNS.on()).then_some(holds)
}
