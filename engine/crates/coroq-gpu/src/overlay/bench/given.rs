// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::run::{Phase, Results, Stats};
use super::{Ask, Look, Said, zone_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Loading,
    WarmUp,
    Asked,
    Measure,
    Ended,
    Generated,
    Incomplete,
}

impl Stage {
    pub const ALL: [Stage; 7] =
        [Stage::Loading, Stage::WarmUp, Stage::Asked, Stage::Measure, Stage::Ended, Stage::Generated, Stage::Incomplete];

    #[cfg(feature = "overlay-shot")]
    pub const fn word(self) -> &'static str {
        match self {
            Stage::Loading => "loading",
            Stage::WarmUp => "warm-up",
            Stage::Asked => "asked",
            Stage::Measure => "measure",
            Stage::Ended => "ended",
            Stage::Generated => "generated",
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
        };
        matches!(self, Stage::Ended | Stage::Generated | Stage::Incomplete).then(|| Results {
            complete: self != Stage::Incomplete,
            overall: Some(overall),
            zones: Vec::new(),
            fps_of_zones: None,
            series: None,
        })
    }
}

pub(in crate::overlay) fn look(stage: Stage, said: Said) -> Look {
    let (phase, zone) = match stage {
        Stage::Loading | Stage::Asked => (Phase::Loading, 0),
        Stage::WarmUp => (Phase::Warmup, 2),
        Stage::Measure => (Phase::Flight, 2),
        _ => (Phase::Done, 6),
    };
    let left = match stage {
        Stage::Loading | Stage::Asked => 764.0,
        Stage::WarmUp => 612.0,
        Stage::Measure => 583.0,
        _ => 0.0,
    };
    Look {
        zone_name: zone_name(zone),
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
