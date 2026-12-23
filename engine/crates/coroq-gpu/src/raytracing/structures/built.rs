// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use windows::Win32::Graphics::Direct3D12::*;

use super::build_overlap::Build;
use super::update_inputs::PERFORM_UPDATE;
use crate::diag::card_time;
use crate::host::HostList;

const CALLS: usize = 0;
const BOTTOMS: usize = 1;
const BOTTOM_TRIANGLES: usize = 2;
const REFITS: usize = 3;
const REFIT_TRIANGLES: usize = 4;
const TOPS: usize = 5;
const INSTANCES: usize = 6;
const PREBUILT: usize = 7;
const PREBUILT_TRIANGLES: usize = 8;
const BEHIND: usize = 9;
const FRAMES_BEHIND: usize = 10;

type Counts = [u64; 11];

static COUNTS: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];
static LAST_BEHIND: AtomicU64 = AtomicU64::new(u64::MAX);

#[derive(Clone, Copy)]
pub(super) struct Call {
    pub(super) prebuilt: bool,
    pub(super) waits: bool,
}

#[derive(Clone, Copy, Default)]
struct Top {
    builds: u64,
    instances: u64,
    read: u64,
    shown: u64,
}

static TOPS_BY_PLACE: Mutex<BTreeMap<u64, Top>> = Mutex::new(BTreeMap::new());

fn lock_tops() -> MutexGuard<'static, BTreeMap<u64, Top>> {
    TOPS_BY_PLACE.lock().unwrap_or_else(|e| e.into_inner())
}

fn note_tops(tops: &mut BTreeMap<u64, Top>, builds: &[Build]) {
    for build in builds {
        let inputs = &build.desc.Inputs;
        if inputs.Type == D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL {
            let top = tops.entry(build.desc.DestAccelerationStructureData).or_default();
            top.builds += 1;
            top.instances += u64::from(inputs.NumDescs);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Through {
    View,
    Heap,
}

#[inline]
pub(super) fn read(place: u64, through: Through) {
    if card_time::on() {
        let mut tops = lock_tops();
        let top = tops.entry(place).or_default();
        *(if through == Through::View { &mut top.read } else { &mut top.shown }) += 1;
    }
}

fn counts_of(builds: &[Build], call: Call, triangles: impl Fn(&Build) -> u64) -> Counts {
    let mut counts = Counts::default();
    counts[CALLS] = 1;
    for build in builds {
        let inputs = &build.desc.Inputs;
        if inputs.Type == D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL {
            counts[TOPS] += 1;
            counts[INSTANCES] += u64::from(inputs.NumDescs);
        } else {
            let refitted = inputs.Flags.0 as u32 & PERFORM_UPDATE != 0;
            let (one, from) = if refitted { (REFITS, REFIT_TRIANGLES) } else { (BOTTOMS, BOTTOM_TRIANGLES) };
            let triangles = triangles(build);
            counts[one] += 1;
            counts[from] += triangles;
            if !refitted && call.prebuilt {
                counts[PREBUILT] += 1;
                counts[PREBUILT_TRIANGLES] += triangles;
            }
        }
    }
    counts[BEHIND] = u64::from(call.waits && counts[BOTTOMS] != 0);
    counts
}

fn name(counts: &Counts) -> &'static str {
    match (counts[TOPS] != 0, counts[BOTTOMS] + counts[REFITS] != 0) {
        (true, false) => "layer: ray-tracing top levels built",
        (false, true) => "layer: ray-tracing bottom levels built",
        _ => "layer: ray-tracing levels of both kinds built",
    }
}

#[inline]
pub(super) fn inputs(l: &HostList) {
    card_time::own(l, "layer: ray-tracing inputs made ready");
}

#[inline]
pub(super) fn mark(l: &HostList, builds: &[Build], call: Call, triangles: impl Fn(&Build) -> u64) {
    if card_time::on() {
        let mut counts = counts_of(builds, call, triangles);
        card_time::own(l, name(&counts));
        let frame = crate::submission::frame::current();
        counts[FRAMES_BEHIND] = u64::from(counts[BEHIND] != 0 && LAST_BEHIND.swap(frame, Relaxed) != frame);
        COUNTS.iter().zip(counts).for_each(|(total, n)| _ = total.fetch_add(n, Relaxed));
        if counts[TOPS] != 0 {
            note_tops(&mut lock_tops(), builds);
        }
    }
}

pub(crate) fn line(frames: f64) -> String {
    let counts = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
    let tops = std::mem::take(&mut *lock_tops());
    text(counts, frames) + &tops_text(&tops, frames)
}

fn tops_text(tops: &BTreeMap<u64, Top>, frames: f64) -> String {
    let per = |n: u64| n as f64 / frames;
    let each = tops.iter().map(|(place, t)| {
        format!(
            "{place:#x} {:.0} instances, {:.1}, {:.1}, {:.1}",
            t.instances as f64 / t.builds.max(1) as f64,
            per(t.builds),
            per(t.read),
            per(t.shown),
        )
    });
    let each: Vec<_> = each.collect();
    if each.is_empty() {
        return String::new();
    }
    format!(
        "; each top level, with the instances of a build, then its builds, the views bound to it for a dispatch and the \
         dispatches that could pick it from the view heap: {}",
        each.join(" | ")
    )
}

fn text(counts: Counts, frames: f64) -> String {
    let c = counts.map(|n| n as f64 / frames);
    format!(
        "{:.1} calls: {:.1} bottom levels built from {:.0} triangles, {:.1} refitted over {:.0} triangles, {:.1} top levels \
         built of {:.0} instances; of the bottom levels, {:.1} of {:.0} triangles come prebuilt in the title's files; {:.2} \
         of the calls build bottom levels behind a wait of their own, in {:.2} of the frames",
        c[CALLS],
        c[BOTTOMS],
        c[BOTTOM_TRIANGLES],
        c[REFITS],
        c[REFIT_TRIANGLES],
        c[TOPS],
        c[INSTANCES],
        c[PREBUILT],
        c[PREBUILT_TRIANGLES],
        c[BEHIND],
        c[FRAMES_BEHIND],
    )
}

#[cfg(test)]
mod tests {
    use super::super::build_overlap::Scratch;
    use super::*;

    fn build(top: bool, flags: u32, items: u32) -> Build {
        let mut desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC::default();
        desc.Inputs.Type = if top {
            D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL
        } else {
            D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL
        };
        desc.Inputs.Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAGS(flags as i32);
        desc.Inputs.NumDescs = items;
        Build { desc, job: 0, slot: None, scratch: Scratch::Engine { offset: 0 }, scratch_bytes: 0, dest_bytes: 0 }
    }

    #[test]
    fn a_top_level_no_program_reads_is_told_from_the_others() {
        let placed = |place, items| {
            let mut b = build(true, 0x4, items);
            b.desc.DestAccelerationStructureData = place;
            b
        };
        let mut tops = BTreeMap::new();
        note_tops(&mut tops, &[placed(0x1000, 5000), build(false, 0x6, 1), placed(0x2000, 40)]);
        note_tops(&mut tops, &[placed(0x1000, 7000)]);
        tops.entry(0x1000).or_default().read += 6;
        tops.entry(0x2000).or_default().shown += 1;
        assert_eq!(
            tops_text(&tops, 2.0),
            "; each top level, with the instances of a build, then its builds, the views bound to it for a dispatch and the \
             dispatches that could pick it from the view heap: 0x1000 6000 instances, 1.0, 3.0, 0.0 | 0x2000 40 instances, \
             0.5, 0.0, 0.5"
        );
        assert!(tops_text(&BTreeMap::new(), 2.0).is_empty());
    }

    #[test]
    fn a_call_is_named_by_the_levels_it_builds_and_counted_by_kind() {
        let triangles = |b: &Build| u64::from(b.desc.Inputs.NumDescs) * 100;
        let first = Call { prebuilt: false, waits: true };
        let joined = Call { prebuilt: true, waits: false };
        let bottoms = [build(false, 0x6, 2), build(false, 0x6, 1), build(false, 0x7 | PERFORM_UPDATE, 3)];
        let bottoms = counts_of(&bottoms, first, triangles);
        assert_eq!(bottoms, [1, 2, 300, 1, 300, 0, 0, 0, 0, 1, 0]);
        assert_eq!(name(&bottoms), "layer: ray-tracing bottom levels built");
        let top = counts_of(&[build(true, 0x4, 5000)], first, triangles);
        assert_eq!(top, [1, 0, 0, 0, 0, 1, 5000, 0, 0, 0, 0]);
        assert_eq!(name(&top), "layer: ray-tracing top levels built");
        let both = counts_of(&[build(false, 0x6, 1), build(true, 0x4, 10)], joined, triangles);
        assert_eq!(both, [1, 1, 100, 0, 0, 1, 10, 1, 100, 0, 0]);
        assert_eq!(name(&both), "layer: ray-tracing levels of both kinds built");
        let sum = std::array::from_fn(|i| bottoms[i] + top[i] + both[i]);
        assert_eq!(
            text(sum, 2.0),
            "1.5 calls: 1.5 bottom levels built from 200 triangles, 0.5 refitted over 150 triangles, 1.0 top levels built of \
             2505 instances; of the bottom levels, 0.5 of 50 triangles come prebuilt in the title's files; 0.50 of the calls \
             build bottom levels behind a wait of their own, in 0.00 of the frames"
        );
    }
}
