// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use coroq_shader::emit::emulated::shared::{BOUNDED, COPIES_AT, Entry, NAMED, Reads};

use super::emulated::Drawn;
use super::indirect::{Execution, find_signature};
use super::quad::Quad;
use super::depth_first::number;
use super::{State, depth_first};
use crate::device::object::This;
use crate::diag::turns::Turns;
use crate::host::vendor_profile::{self, Lever, Setting};
use crate::host::{HostList, adapter, mesh_order};
use crate::pipeline::host::HostPipeline;
use crate::pipeline::prepare::lists::{told, twin};
use crate::submission::barriers::stages;
use crate::submission::indirect::lists::{self, Asked, Groups, INDEXED, INDEXED_STRIDE, how};
use crate::submission::indirect::unwritten;

const SWITCH: &str = "COROQ_TRIANGLE_LISTS";
const PACKED: &str = "COROQ_TRIANGLE_LISTS_PACKED";
const DIRECT: &str = "COROQ_TRIANGLE_LISTS_DIRECT";
const FAR: &str = "COROQ_TRIANGLE_LISTS_FAR_TREES";
const LEAST_TARGETS: usize = 3;
const LEAST_MEMORY: u64 = 9 << 30;
const FEW_PROCESSORS: usize = 12;
const GAIN: [u32; 4] = [67, 68, 70, 77];
const LONG: [u32; 2] = [67, 70];
const OURS: u64 = u64::MAX;
const TREES: u32 = 76;
const FAR_TREES: [&str; 2] = ["45f081396c2c59ba", "c89489afd89ee7f0"];

static TURNS: Turns = Turns::of(SWITCH);
static PACKED_TURNS: Turns = Turns::of(PACKED);
static DIRECT_TURNS: Turns = Turns::of(DIRECT);
static FAR_TURNS: Turns = Turns::of(FAR);
static DRAWS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static LEFT: [AtomicU64; Why::ALL.len()] = [const { AtomicU64::new(0) }; Why::ALL.len()];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Pipeline,
    Tables,
    Names,
    Copies,
    Room,
    Records,
}

impl Why {
    const ALL: [Why; 6] = [Why::Pipeline, Why::Tables, Why::Names, Why::Copies, Why::Room, Why::Records];
}

#[derive(Debug, PartialEq, Eq)]
enum Which {
    None,
    Phases(Vec<u32>),
    All,
}

#[derive(Debug, PartialEq, Eq)]
struct Taken {
    which: Which,
    at_once: bool,
}

impl Taken {
    fn asked(value: Option<&str>, by_itself: bool) -> Taken {
        let words: Vec<_> = value.into_iter().flat_map(|value| value.split(',')).map(str::trim).collect();
        let says = |all: &[&str]| words.iter().any(|word| all.contains(word));
        let phases: Vec<u32> = words.iter().filter_map(|word| word.parse().ok().filter(|&phase| phase > 1)).collect();
        let which = match () {
            _ if says(&["0", "off"]) => Which::None,
            _ if says(&["all"]) => Which::All,
            _ if !phases.is_empty() => Which::Phases(phases),
            _ if says(&["1", "on"]) || by_itself => Which::Phases(GAIN.into()),
            _ => Which::None,
        };
        Taken { which, at_once: says(&["now"]) }
    }

    fn has(&self, phase: Option<&str>) -> bool {
        match &self.which {
            Which::None => false,
            Which::Phases(phases) => phase.and_then(number).is_some_and(|number| phases.contains(&number)),
            Which::All => true,
        }
    }
}

fn comes_by_itself(card: (u32, u32), memory: u64, processors: usize) -> bool {
    let room = memory >= LEAST_MEMORY && processors > FEW_PROCESSORS;
    room && vendor_profile::default_on(Lever::TriangleLists, card) == Setting::Auto
}

fn taken() -> &'static Taken {
    static TAKEN: OnceLock<Taken> = OnceLock::new();
    TAKEN.get_or_init(|| {
        let many = crate::platform::processors::usable();
        let by_itself = TURNS.takes_turns() || comes_by_itself(vendor_profile::card(), adapter::device_memory(), many);
        let taken = Taken::asked(std::env::var(SWITCH).ok().as_deref(), by_itself);
        if !matches!(taken.which, Which::None) {
            tracing::info!(
                ?taken,
                "triangle lists: the draws of these phases are made from lists of triangles that the card writes, each corner \
                 worked out once, instead of its mesh programs ({SWITCH}: 1 the phases that gain by it, the scenery near and \
                 far and the grass, the default on a GeForce of 10 GB or more in a PC of more than {FEW_PROCESSORS} \
                 logical processors; 0 none, the default elsewhere; 67,77 these phases; all the trees and the water \
                 too; with now, for a replay, a pipeline's first draw waits for its twin)"
            );
        }
        taken
    })
}

fn in_long_series(phase: Option<&str>) -> bool {
    phase.and_then(number).is_some_and(|number| LONG.contains(&number))
}

#[derive(Default)]
pub(super) struct Here {
    phase: usize,
    takes: bool,
    long: bool,
    trees: bool,
}

impl Here {
    fn takes(&mut self, p: &HostPipeline) -> bool {
        let phase = crate::diag::card_time::guest_phase();
        let now = phase.map_or(1, |name| name.as_ptr() as usize);
        if self.phase != now {
            *self = Here {
                phase: now,
                takes: taken().has(phase),
                long: in_long_series(phase),
                trees: phase.and_then(number) == Some(TREES),
            };
        }
        self.takes || self.trees && far() && is_far(p.stages.first().map(|stage| stage.shader.hash.as_str()))
    }
}

#[inline]
pub(crate) fn on() -> bool {
    !matches!(taken().which, Which::None)
}

pub fn by_phase() -> bool {
    matches!(taken().which, Which::Phases(_))
}

fn packed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os(PACKED).is_none_or(|v| v != "0")) && PACKED_TURNS.on()
}

fn asked_for(turns: &Turns) -> bool {
    turns.takes_turns() || std::env::var(turns.switch()).is_ok_and(|v| v.trim() == "1")
}

fn direct() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked_for(&DIRECT_TURNS)) && DIRECT_TURNS.on()
}

fn far() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked_for(&FAR_TURNS)) && FAR_TURNS.on()
}

fn is_far(mesh: Option<&str>) -> bool {
    mesh.is_some_and(|mesh| FAR_TREES.contains(&mesh))
}

fn asked(reads: &Reads, values: (u32, &[u32])) -> Result<Asked, Why> {
    let asked = entries(reads, values).ok_or(Why::Tables)?;
    match () {
        _ if reads.takes(asked.word) => Ok(asked),
        _ if reads.takes(asked.word & !(NAMED | BOUNDED)) => Err(Why::Names),
        _ => Err(Why::Copies),
    }
}

fn entries(reads: &Reads, (lists, values): (u32, &[u32])) -> Option<Asked> {
    let value = |user: u32| values.get(user as usize).copied();
    let at = |entry: Entry| Some(value(entry.user)?.wrapping_add(entry.entry << 5) >> 5);
    let word = match reads.word {
        Some(user) => reads.heard(value(user)?),
        None => 0,
    };
    let mut asked = Asked { word, lists, mesh: at(reads.mesh)?, ..Asked::default() };
    asked.how |= if reads.wraps { how::WRAPS } else { 0 };
    if let Some(names) = reads.names {
        asked.how |= if names.below_zero { how::BELOW_ZERO_TOO } else { 0 };
        asked.how |= match names.kind {
            None => 0,
            Some(how::NUMBERS) => how::NAMES_AS_NUMBERS,
            Some(how::FLOATS) => how::NAMES_AS_FLOATS,
            Some(_) => return None,
        };
        match names.user {
            Some(user) => asked.names = value(user)? >> 5,
            None => asked.how |= how::NAMES_IN_THE_HEAP,
        }
    }
    if let Some(counted) = reads.counted {
        asked.words = at(counted.words)?;
        if let Some((list, constants)) = counted.list {
            asked.list = at(list)?;
            asked.how |= if constants { how::LIST_IN_CONSTANTS } else { 0 };
        }
    }
    Some(asked)
}

impl State {
    fn takes_lists(&mut self, p: &HostPipeline) -> bool {
        on()
            && self.targets.len() >= LEAST_TARGETS
            && self.lists_here.takes(p)
            && self.depth != 0
            && p.emulated.is_none()
            && !depth_first::on()
            && !unwritten::doubted()
            && matches!(self.quad_class(p), Quad::Whole)
    }

    pub(super) fn drawn_from_lists(
        &mut self,
        list: &HostList,
        p: &HostPipeline,
        groups: Groups,
    ) -> Option<Drawn> {
        if !self.takes_lists(p) {
            return None;
        }
        DRAWS[0].fetch_add(1, Relaxed);
        let twin = twin(self.pipeline as This, p, taken().at_once)?;
        if !TURNS.on() || !lists::runs() {
            return None;
        }
        self.quad_unhide(list);
        let left = |why: Why| _ = LEFT[why as usize].fetch_add(1, Relaxed);
        let drawn = self.listed(list, (&twin.pipeline, &twin.reads), groups).map_err(left).ok()?;
        self.targets_ready(list);
        #[cfg(feature = "diagnostics")]
        self.targets_drawn(list);
        DRAWS[1].fetch_add(1, Relaxed);
        DRAWS[3].fetch_add(u64::from(self.lists_here.trees), Relaxed);
        Some(drawn)
    }

    pub(super) fn told_from_lists(&mut self, list: &HostList, groups: u32) -> Option<Drawn> {
        let this = self.pipeline as This;
        if !on() || !direct() || crate::pipeline::is_skipped(this) {
            return None;
        }
        let p = crate::pipeline::host_pipeline(this).filter(|p| p.mesh && !p.compute && !mesh_order::waits(p))?;
        let drawn = self.drawn_from_lists(list, &p, Groups::Told(groups))?;
        DRAWS[2].fetch_add(1, Relaxed);
        self.pose_triangles(list);
        Some(drawn)
    }

    pub(super) fn draws_a_list(&self, list: &HostList, (signature, draws, at): Drawn) {
        list.list.notes().next_call(stages::DRAWN | stages::INDIRECT);
        list.list.execute_indirect(false, signature, &draws, None, Execution::once(at));
    }

    fn listed(
        &mut self,
        list: &HostList,
        (twin, reads): (&HostPipeline, &Reads),
        groups: Groups,
    ) -> Result<Drawn, Why> {
        let signature = find_signature(INDEXED, INDEXED_STRIDE).ok_or(Why::Room)?;
        if !self.bind_twin(list, twin) {
            return Err(Why::Pipeline);
        }
        let heap = self.heaps.iter().filter(|&&h| h != 0).map(|&h| crate::submission::descriptor::heap(h as This));
        let heap = heap.into_iter().find(|h| !h.samplers()).and_then(|h| h.host()).ok_or(Why::Tables)?;
        let key = std::ptr::from_ref(heap) as usize;
        let first = |of: &State| Some((heap.index_of(of.scratch.first.0)?, of.scratch.first.1.clone()));
        let (lists_at, values) = first(self).ok_or(Why::Tables)?;
        let mut told = asked(reads, (lists_at, &values))?;
        if told.word >> COPIES_AT != 0 && !packed() {
            return Err(Why::Copies);
        }
        if !lists::takes(list, groups, key) {
            let shifts = self.view_shifts(list).ok_or(Why::Tables)?;
            if !groups.can_open() {
                return Err(Why::Records);
            }
            lists::opens(list, groups, (key, shifts), self.lists_here.long).ok_or(Why::Room)?;
            self.host_pipeline = 0;
            self.host_roots[1] = 0;
            if !self.bind_twin(list, twin) {
                return Err(Why::Pipeline);
            }
            let (lists_at, values) = first(self).ok_or(Why::Tables)?;
            told = asked(reads, (lists_at, &values))?;
        }
        let (draws, at) = lists::asks(list, groups, key, told).ok_or(Why::Room)?;
        let ours = Some(((OURS, list.recording()), 0, 0, 0));
        if self.input_index != ours {
            list.list.index_buffer(&lists::index_view().ok_or(Why::Room)?);
            self.input_index = ours;
        }
        Ok((signature, draws, at))
    }
}

pub(crate) fn report() {
    if !on() || !lists::opened() {
        return;
    }
    static SINCE: AtomicU64 = AtomicU64::new(0);
    let now = crate::submission::frame::current();
    let frames = now.saturating_sub(SINCE.swap(now, Relaxed)).max(1) as f64;
    let a_frame = |n: &AtomicU64| n.swap(0, Relaxed) as f64 / frames;
    let [asked, listed, told_by_the_title, trees] = DRAWS.each_ref().map(a_frame);
    let left = LEFT.each_ref().map(a_frame);
    let why = Why::ALL.into_iter().zip(left).filter(|(_, n)| *n > 0.0);
    let why: Vec<_> = why.map(|(why, n)| format!("{why:?} {n:.1}")).collect();
    let [series, long] = [&lists::TAKEN[1], &lists::TAKEN[2]].map(a_frame);
    let [most, unlisted, wrong, groups_unlisted] = lists::told().unwrap_or_default();
    let [most_lately, most_series] = lists::most_since_the_last_line();
    let made = told();
    tracing::info!(
        ready = made.made,
        made_ahead = made.ahead,
        from_the_disk = made.from_the_disk,
        waiting = made.waiting,
        made_in_play = made.in_play,
        left_to_the_next_start = made.left,
        noted_for_the_next_start = made.noted,
        left_as_they_are = ?made.refused,
        most_groups_at_once = most,
        most_groups_since_the_last_line = most_lately,
        most_series_in_an_image = most_series,
        series_of_1024 = %format!("{long:.1}"),
        direct_draws = %format!("{told_by_the_title:.1}"),
        trees = %format!("{trees:.1}"),
        rooms = lists::rooms(),
        draws_without_a_list = unlisted,
        groups_without_a_list = groups_unlisted,
        wrong,
        given_up_for = %why.join(", "),
        "triangle lists ({SWITCH}), per frame: {listed:.1} of {asked:.1} draws in {series:.1} series, {:.1} given up",
        left.iter().sum::<f64>()
    );
}

#[cfg(test)]
mod tests;
