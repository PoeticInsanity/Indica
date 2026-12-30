// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use windows::core::Interface;

use super::State;
use crate::device::object::This;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::host::compute_queue::depth_first::choice::Way;
use crate::host::compute_queue::depth_first::clock::{self, Took};
use crate::host::compute_queue::depth_first::proof;
use crate::host::compute_queue::depth_first::{self, CUTS, Counts, Mark, Twins};
use crate::pipeline::host::HostPipeline;
use crate::pipeline::prepare::depth_first::{told, twins};
use crate::submission::indirect::unwritten;

const SWITCH: &str = "COROQ_DEPTH_FIRST";
const PLANTS: [&str; 2] = [": g-buffer, trees", ": g-buffer, grass"];
const RUNS: u8 = 8;
const LOOKED_FOR: u64 = 8;

static DRAWS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq, Eq)]
enum Which {
    None,
    Measured,
    Plants,
    Phases(Vec<u32>),
}

impl Which {
    fn asked(value: &str) -> Which {
        match value.trim() {
            "" | "0" | "off" => Which::None,
            "auto" => Which::Measured,
            "1" | "on" => Which::Plants,
            phases => {
                let phases: Result<_, _> = phases.split(',').map(|phase| phase.trim().parse()).collect();
                phases.map_or(Which::None, Which::Phases)
            }
        }
    }

    fn has(&self, phase: &str) -> bool {
        match self {
            Which::None => false,
            Which::Measured | Which::Plants => PLANTS.iter().any(|plants| phase.ends_with(plants)),
            Which::Phases(phases) => number(phase).is_some_and(|number| phases.contains(&number)),
        }
    }

    fn way(&self, phase: &'static str) -> Option<Way> {
        static TURNS: Turns = Turns::of(SWITCH);
        match self {
            Which::Measured => clock::way(phase, || told().proven),
            _ => Some(Way::always(TURNS.on())),
        }
    }
}

pub(super) fn number(phase: &str) -> Option<u32> {
    phase.strip_prefix("phase ")?.split(':').next()?.parse().ok()
}

fn which() -> &'static Which {
    static WHICH: OnceLock<Which> = OnceLock::new();
    WHICH.get_or_init(|| {
        let which = Which::asked(&std::env::var(SWITCH).unwrap_or_default());
        if !matches!(which, Which::None) {
            tracing::info!(
                ?which,
                "depth first: the draws of these phases go twice, without their colours and then where the depth is theirs, \
                 once the card has shown for each pipeline that it draws the same pixels both ways ({SWITCH}: auto the \
                 trees and the grass where the card takes less time for it, tried again every ten seconds; 1 always; \
                 76,77 those of these phases, always; 0 none, the default)"
            );
        }
        which
    })
}

#[inline]
pub fn on() -> bool {
    !matches!(which(), Which::None)
}

#[derive(Clone, Copy)]
struct Here {
    phase: &'static str,
    way: Option<Way>,
    proves: bool,
}

impl Here {
    fn of(phase: &'static str) -> Option<Here> {
        let way = which().way(phase);
        if !way.is_some_and(|way| way.on_trial()) && proof::begins() {
            return Some(Here { phase, way: Some(Way::always(false)), proves: true });
        }
        let followed = way.is_some() || crate::submission::frame::current().is_multiple_of(LOOKED_FOR);
        followed.then_some(Here { phase, way, proves: false })
    }
}

#[derive(Default)]
pub(super) struct Marks {
    phase: usize,
    recording: u64,
    here: Option<Here>,
    left: u8,
}

impl Marks {
    fn here(&mut self, list: &HostList) -> bool {
        let phase = crate::diag::card_time::guest_phase();
        let now = (phase.map_or(0, |name| name.as_ptr() as usize), list.recording());
        if (self.phase, self.recording) != now {
            let here = phase.filter(|name| which().has(name)).and_then(Here::of);
            *self = Marks { phase: now.0, recording: now.1, here, left: RUNS };
        }
        self.here.is_some()
    }
}

impl State {
    fn stands_whole(&self, list: &HostList, mesh: bool) -> bool {
        (mesh || self.topology_set)
            && self.viewports_set
            && self.scissors_set
            && self.targets_set
            && self.stencil.is_some()
            && self.depth_view.is_some()
            && !self.target_views.is_empty()
            && !list.queries().open()
    }

    fn marked(&mut self, list: &HostList, mesh: bool) -> bool {
        let here = self.marks.here.filter(|_| self.marks.left > 0 && self.stands_whole(list, mesh));
        let Some(Here { phase, way: Some(way), proves }) = here else { return false };
        list.list.shading_rate(0);
        if !list.list.depth_first_from_here(|| Mark { twice: way.twice, proves, tick: clock::tick(phase, way) }) {
            return false;
        }
        self.set_again(list);
        self.marks.left -= 1;
        true
    }

    pub(super) fn depth_first(&mut self, list: &HostList, p: &HostPipeline) -> Option<Arc<Twins>> {
        if !self.marks.here(list) {
            return None;
        }
        DRAWS.fetch_add(1, Relaxed);
        let twins = twins(self.pipeline as This, p).filter(|_| !unwritten::doubted())?;
        proof::wants(&twins);
        if !self.marks.here.is_some_and(|here| here.proves || (here.way.is_some() && twins.proven())) {
            return None;
        }
        if list.list.depth_first_takes(&twins) {
            let bound = self.host_pipeline == p.bound_pso().as_raw() as usize;
            return (!bound).then_some(twins);
        }
        self.marked(list, p.mesh).then_some(twins)
    }
}

pub(crate) fn report() {
    if !on() {
        return;
    }
    static SINCE: AtomicU64 = AtomicU64::new(0);
    let now = crate::submission::frame::current();
    let frames = now.saturating_sub(SINCE.swap(now, Relaxed)).max(1) as f64;
    let Counts { runs, empty, draws, cut } = depth_first::taken();
    let told = told();
    let ends = CUTS.iter().zip(cut).filter(|(_, n)| *n > 0).map(|(by, n)| format!("{by} {:.1}", n as f64 / frames));
    let [runs, empty, draws, all] = [runs, empty, draws, DRAWS.swap(0, Relaxed)].map(|n| n as f64 / frames);
    tracing::info!(
        ready = told.ready,
        proven = told.proven,
        not_the_same_twice = told.differ,
        waiting = told.waiting,
        left_as_they_are = ?told.refused,
        ended_by = ?ends.collect::<Vec<_>>(),
        "depth first ({SWITCH}), per frame: {draws:.1} of {all:.1} draws twice in {runs:.1} runs, {empty:.1} of them without a draw"
    );
    for clock::Times { phase, as_the_title, twice } in clock::times() {
        let [title, both] = [as_the_title, twice].map(|took: Took| format!("{:.3} ms in {} frames", took.each(), took.frames));
        tracing::info!("depth first ({SWITCH}), the card at {phase}: {title} as the title draws, {both} twice");
    }
    if *which() == Which::Measured {
        tracing::info!(chosen = ?clock::chosen(), "depth first ({SWITCH}=auto), which phases go twice now");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_the_trees_and_the_grass_or_the_phases_named() {
        let [trees, grass, other] = ["phase 76: g-buffer, trees", "phase 77: g-buffer, grass", "phase 73: g-buffer, cutout"];
        let has = |value: &str| [trees, grass, other, "phase 7", "sums"].map(|phase| Which::asked(value).has(phase));
        assert_eq!([has("1"), has("auto")], [[true, true, false, false, false]; 2]);
        assert_eq!([Which::asked("1"), Which::asked("auto")], [Which::Plants, Which::Measured]);
        assert_eq!(has("76, 73"), [true, false, true, false, false]);
        assert_eq!(has("7"), [false, false, false, true, false]);
        for off in ["", "0", "off", "trees", "76;77"] {
            assert_eq!((Which::asked(off), has(off)), (Which::None, [false; 5]), "{off}");
        }
    }
}
