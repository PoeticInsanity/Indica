// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::run::{Phase, Place, Results, Stats};
use super::{Ask, Look, Said};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Loading,
    WarmUp,
    Asked,
    Measure,
    Ended,
    Generated,
    Flow,
    Incomplete,
}

impl Stage {
    pub const ALL: [Stage; 8] =
        [Stage::Loading, Stage::WarmUp, Stage::Asked, Stage::Measure, Stage::Ended, Stage::Generated, Stage::Flow, Stage::Incomplete];

    #[cfg(feature = "overlay-shot")]
    pub const fn word(self) -> &'static str {
        match self {
            Stage::Loading => "loading",
            Stage::WarmUp => "warm-up",
            Stage::Asked => "asked",
            Stage::Measure => "measure",
            Stage::Ended => "ended",
            Stage::Generated => "generated",
            Stage::Flow => "flow",
            Stage::Incomplete => "incomplete",
        }
    }

    #[cfg(feature = "overlay-shot")]
    pub fn of_word(word: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|stage| stage.word() == word)
    }

    fn results(self) -> Option<Results> {
        let generated = self == Stage::Generated;
        let overall = Stats {
            samples: 24_000,
            fps: 43.2,
            p50: 22.8,
            p95: 27.9,
            p99: 33.1,
            displayed: generated.then_some(127.6),
            low1: Some(30.6),
            low01: Some(22.4),
            generated,
            flow: matches!(self, Stage::Generated | Stage::Flow).then_some(21.6),
        };
        matches!(self, Stage::Ended | Stage::Generated | Stage::Flow | Stage::Incomplete).then(|| Results {
            complete: self != Stage::Incomplete,
            overall: Some(overall),
            zones: Vec::new(),
            fps_of_zones: None,
            series: None,
        })
    }
}

pub(in crate::overlay) fn look(stage: Stage, said: Said, place: &str) -> Look {
    let (phase, started) = match stage {
        Stage::Loading | Stage::Asked => (Phase::Loading, false),
        Stage::WarmUp => (Phase::Warmup, true),
        Stage::Measure => (Phase::Flight, true),
        _ => (Phase::Done, true),
    };
    let left = match stage {
        Stage::Loading | Stage::Asked => 764.0,
        Stage::WarmUp => 612.0,
        Stage::Measure => 583.0,
        _ => 0.0,
    };
    Look {
        place: started.then(|| Arc::new(Place { name: place.to_owned(), day_then_night: true })),
        round: 2,
        rounds: 3,
        config: 1,
        configs: 1,
        warmup_pass: false,
        asked: (stage == Stage::Asked).then_some(Ask::Camera),
        phase,
        left: Some(left),
        progress: (1.0 - left / 800.0) as f32,
        results: stage.results(),
        card: 1.0,
        said,
    }
}
