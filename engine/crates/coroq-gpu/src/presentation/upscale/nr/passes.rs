// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;

use super::choices::PASSES_MOST;
use crate::memory::card_budget::{Figures, vram_model};

const MARGIN: u64 = 256 << 20;
const LOADING_TAKES: u64 = 230 << 20;
const SPARE_MOST_MB: u64 = 4096;
const ONE_PASS_UP_TO: u64 = 8 << 30;
const SETTLES_FOR: u64 = 300;

pub(super) fn pixels([w, h]: [u32; 2]) -> u64 {
    u64::from(w) * u64::from(h)
}

pub(super) fn surface_bytes(size: [u32; 2]) -> u64 {
    pixels(size).saturating_mul(4)
}

fn spare_of(value: Option<&str>) -> u64 {
    value.and_then(|mb| mb.trim().parse::<u64>().ok()).unwrap_or(0).min(SPARE_MOST_MB) << 20
}

fn spare() -> u64 {
    static SPARE: LazyLock<u64> = LazyLock::new(|| spare_of(std::env::var("COROQ_DLSS_NR_SPARE_MB").ok().as_deref()));
    *SPARE
}

pub(super) fn feature_bytes(work: [u32; 2]) -> u64 {
    ((vram_model::model().neural_pass_mib(pixels(work) as f64) as u64) << 20) + spare()
}

pub(super) fn plausible(work: [u32; 2], measured: u64) -> u64 {
    let planned = feature_bytes(work);
    measured.clamp(planned / 4, planned + planned / 2 + LOADING_TAKES)
}

pub(super) fn surfaces_bytes(work: [u32; 2], passes: u32) -> u64 {
    surface_bytes(work) * if passes > 1 { 3 } else { 2 }
}

pub(super) fn set_bytes(work: [u32; 2], passes: u32) -> u64 {
    feature_bytes(work) * u64::from(passes) + surfaces_bytes(work, passes)
}

pub(super) fn fits_beside(memory: Option<Figures>, work: [u32; 2], passes: u32) -> bool {
    memory.is_some_and(|f| f.budget.saturating_sub(f.used) >= set_bytes(work, passes) + MARGIN)
}

pub(super) fn running_goes_first(takes: u64, running: u64, may_commit: bool, fits_beside: impl FnOnce() -> bool) -> bool {
    if may_commit { !fits_beside() } else { takes < running }
}

pub(super) fn most_on_card(dedicated: u64, asked: u32) -> u32 {
    if dedicated > ONE_PASS_UP_TO { asked.clamp(1, PASSES_MOST) } else { 1 }
}

pub(super) fn affordable(memory: Option<Figures>, work: [u32; 2], made: u32, asked: u32, needs_ping: bool) -> u32 {
    let Some(f) = memory else { return made };
    let room = f.target().min(f.budget.saturating_sub(MARGIN)).saturating_sub(f.used);
    let ping = if needs_ping { surface_bytes(work) } else { 0 };
    let feature = feature_bytes(work);
    (made + 1..=asked).rev().find(|&n| feature * u64::from(n - made) + ping <= room).unwrap_or(made)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shed {
    Retiring(u64),
    Settling(u64),
}

#[derive(Debug, Default)]
pub(super) struct Budget {
    limit: Option<(u32, u32)>,
    shed: Option<Shed>,
}

impl Budget {
    pub(super) fn allowed(&mut self, asked: u32) -> u32 {
        match self.limit {
            Some((of, limit)) if of == asked => limit,
            _ => {
                self.limit = None;
                asked
            }
        }
    }

    pub(super) fn limit(&mut self, asked: u32, to: u32) {
        self.limit = Some((asked, to));
    }

    pub(super) fn shed(&mut self, asked: u32, sent: u64) {
        self.limit(asked, 1);
        self.shed = Some(Shed::Retiring(sent));
    }

    pub(super) fn settling(&mut self, frame: u64, finished: u64) -> bool {
        match self.shed {
            Some(Shed::Retiring(sent)) if finished >= sent => self.shed = Some(Shed::Settling(frame)),
            Some(Shed::Settling(since)) if frame.saturating_sub(since) > SETTLES_FOR => self.shed = None,
            _ => {}
        }
        self.shed.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: [u32; 2] = [2560, 1440];

    fn figures(budget: u64, used: u64) -> Option<Figures> {
        Some(Figures { budget, system: budget, used, shared: 0 })
    }

    #[test]
    fn a_card_of_8_gb_or_an_unknown_one_runs_a_single_pass() {
        assert_eq!(most_on_card(0, 3), 1);
        assert_eq!(most_on_card(8 << 30, 2), 1);
        assert_eq!(most_on_card(12 << 30, 3), 3);
        assert_eq!(most_on_card(16 << 30, 0), 1);
        assert_eq!(most_on_card(16 << 30, 9), PASSES_MOST);
    }

    #[test]
    fn only_the_passes_the_card_has_room_for_are_added() {
        let feature = feature_bytes(WORK);
        let ping = surface_bytes(WORK);
        let budget = 16 << 30;
        let ceiling = figures(budget, 0).map(|f| f.target().min(budget - MARGIN)).unwrap();
        assert_eq!(affordable(figures(budget, 0), WORK, 1, 3, true), 3);
        assert_eq!(affordable(figures(budget, ceiling - feature - ping), WORK, 1, 3, true), 2);
        assert_eq!(affordable(figures(budget, ceiling - feature - ping + 1), WORK, 1, 3, true), 1);
        assert_eq!(affordable(figures(budget, ceiling - feature), WORK, 2, 3, false), 3);
        assert_eq!(affordable(figures(budget, budget), WORK, 1, 3, false), 1);
        assert_eq!(affordable(None, WORK, 1, 3, false), 1);
    }

    #[test]
    fn another_size_is_made_beside_the_running_one_only_with_room_for_both() {
        let need = feature_bytes(WORK) + 2 * surface_bytes(WORK) + MARGIN;
        assert!(fits_beside(figures(need, 0), WORK, 1));
        assert!(!fits_beside(figures(need - 1, 0), WORK, 1));
        assert!(!fits_beside(figures(need, 0), WORK, 2));
        assert!(fits_beside(figures(need, feature_bytes(WORK) - feature_bytes([1280, 720])), [1280, 720], 1));
        assert!(!fits_beside(None, WORK, 1));
    }

    #[test]
    fn a_lighter_set_is_made_in_the_place_of_the_running_one_where_both_do_not_fit() {
        let (full, lighter) = (set_bytes(WORK, 1), set_bytes([1920, 1080], 1));
        assert!(lighter < full && full < set_bytes(WORK, 2));
        for (takes, running) in [(lighter, full), (full, lighter), (full, full)] {
            assert!(!running_goes_first(takes, running, true, || true), "room for both");
            assert!(running_goes_first(takes, running, true, || false), "the card is full");
            assert_eq!(running_goes_first(takes, running, false, || true), takes < running, "the PC can commit little");
        }
    }

    #[test]
    fn what_the_game_took_beside_a_loading_is_not_taken_for_the_model() {
        const MB: u64 = 1 << 20;
        let measured = [(WORK, 378), (WORK, 429), (WORK, 615), ([1280, 720], 169), ([1280, 720], 414)];
        for (work, took) in measured {
            assert_eq!(plausible(work, took * MB), took * MB, "what an RTX 5080 gave, on the card and in commit");
        }
        assert_eq!(plausible(WORK, 5 << 30), feature_bytes(WORK) * 3 / 2 + LOADING_TAKES);
        assert_eq!(plausible(WORK, 0), feature_bytes(WORK) / 4, "the game gave more back than the model took");
    }

    #[test]
    fn the_plan_follows_what_the_model_took_at_each_size() {
        let measured = [([1280, 720], 187), ([1920, 1080], 269), (WORK, 384), ([3840, 2160], 705)];
        for (work, took) in measured {
            let planned = vram_model::model().neural_pass_mib(pixels(work) as f64) as u64;
            assert!((took..=took + 16).contains(&planned), "{work:?}: {planned} MB for {took} MB on an RTX 5080");
        }
    }

    #[test]
    fn more_can_be_planned_for_a_card_that_takes_more() {
        for (value, mb) in [(None, 0), (Some(""), 0), (Some("no"), 0), (Some(" 150 "), 150), (Some("99999"), SPARE_MOST_MB)] {
            assert_eq!(spare_of(value), mb << 20, "{value:?}");
        }
    }

    #[test]
    fn passes_let_go_stay_so_until_another_number_is_asked() {
        let mut budget = Budget::default();
        assert_eq!(budget.allowed(3), 3);
        budget.shed(3, 40);
        assert_eq!(budget.allowed(3), 1);
        assert!(budget.settling(100, 39), "the card still runs the list that names them");
        assert!(budget.settling(101, 40));
        assert!(budget.settling(101 + SETTLES_FOR, 41));
        assert!(!budget.settling(102 + SETTLES_FOR, 41));
        assert_eq!(budget.allowed(3), 1);
        assert_eq!(budget.allowed(2), 2);
        assert_eq!(budget.allowed(3), 3);
    }
}
