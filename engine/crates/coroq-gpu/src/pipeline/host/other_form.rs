// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use coroq_shader::emit::tried::{FEWER_WAITS, FORKS, KEEP, LISTED_SHIFTS, PLAIN_PRODUCTS, SLOT_SHIFTS, Switches, trying};
use coroq_shader::emit::{mesh_fold, products_listed};

use super::super::{Shader, blobs, pressure};
use super::{HostPipeline, Stage};
use crate::diag::turns::Turns;

static MADE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LOST: AtomicU64 = AtomicU64::new(0);
static TRIALS: [Turns; 6] = [
    Turns::of(KEEP),
    Turns::of(FORKS),
    Turns::of(SLOT_SHIFTS),
    Turns::of(LISTED_SHIFTS),
    Turns::of(FEWER_WAITS),
    Turns::of(PLAIN_PRODUCTS),
];

struct Trial {
    switches: Switches,
    turns: &'static Turns,
}

fn trial() -> Option<&'static Trial> {
    static TRIAL: OnceLock<Option<Trial>> = OnceLock::new();
    let trial = || {
        let named: Vec<&'static Turns> = TRIALS.iter().filter(|turns| turns.takes_turns()).collect();
        let turns = *named.first()?;
        let switches: Vec<&str> = named.iter().map(|turns| turns.switch()).collect();
        tracing::info!(?switches, "host pipelines: a second form is asked for, by the turns of the first of these switches (COROQ_TURNS)");
        Some(Trial { switches: switches.leak(), turns })
    };
    TRIAL.get_or_init(trial).as_ref()
}

impl HostPipeline {
    pub(crate) fn in_two_forms() -> bool {
        trial().is_some()
    }

    pub(crate) fn made_in_two_forms() -> [u64; 2] {
        MADE.each_ref().map(|made| made.load(Relaxed))
    }

    pub(crate) fn turn_of_other_form() -> bool {
        trial().is_some_and(|trial| trial.turns.on())
    }

    pub(in crate::pipeline) fn of_this_turn(&self) -> &HostPipeline {
        self.other_form.as_deref().filter(|_| Self::turn_of_other_form()).unwrap_or(self)
    }
}

fn changes(switch: &str, shader: &Shader) -> bool {
    match switch {
        KEEP | FORKS => shader.stage == "mesh" && mesh_fold::folds(&shader.container),
        FEWER_WAITS => shader.stage == "compute",
        PLAIN_PRODUCTS => products_listed(&shader.container),
        _ => true,
    }
}

fn other_of(stage: &Stage, own: &[u8]) -> Option<Arc<Shader>> {
    let other = super::mesh_fold::again(&stage.shader, stage.shader.hash.clone());
    (other.code(false, stage.lean)?[..] != *own).then_some(other)
}

pub(super) fn of(
    made: &HostPipeline,
    build: impl FnOnce(&[Arc<Shader>]) -> Option<HostPipeline>,
) -> Option<Box<HostPipeline>> {
    let trial = trial()?;
    let own_code = |stage: &Stage| {
        let changed = !stage.translated().replaced && trial.switches.iter().any(|switch| changes(switch, &stage.shader));
        changed.then(|| stage.shader.code(stage.quad, stage.lean)).flatten()
    };
    let own: Vec<_> = made.stages.iter().map(own_code).collect();
    if own.iter().all(Option::is_none) {
        return None;
    }
    trying(trial.switches, || {
        let stages = made.stages.iter().zip(own);
        let others: Vec<_> = stages.map(|(stage, own)| own.and_then(|own| other_of(stage, &own))).collect();
        if others.iter().all(Option::is_none) {
            return None;
        }
        let stages = made.stages.iter().zip(others);
        let shaders: Vec<_> = stages.map(|(stage, other)| other.unwrap_or_else(|| stage.shader.clone())).collect();
        let put_off_before = pressure::deferred();
        let other = blobs::beside(|| build(&shaders));
        let refusal = super::take_refusal();
        if !put_off_before && pressure::take_deferred() {
            return None;
        }
        let Some(other) = other else {
            let count = LOST.fetch_add(1, Relaxed) + 1;
            if count.is_power_of_two() && !blobs::passed_over() {
                tracing::warn!(?shaders, count, ?refusal, "host pipelines: no second form of these programs, they take no turn");
            }
            return None;
        };
        let compute = made.stages.iter().any(|stage| stage.shader.stage == "compute");
        MADE[usize::from(compute)].fetch_add(1, Relaxed);
        let [draw, compute] = HostPipeline::made_in_two_forms();
        if (draw + compute).is_power_of_two() {
            tracing::info!(draw, compute, "host pipelines: made in both forms, to take turns");
        }
        Some(Box::new(other))
    })
}
