// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::Activity;

const MOST: usize = 1024;
const BEFORE_US: u64 = 40_000;

static KEPT: AtomicBool = AtomicBool::new(false);
static EVENTS: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());

#[derive(Clone, Copy, Debug)]
struct Event {
    what: &'static str,
    ended: u64,
    micros: u64,
}

pub(crate) fn keep() {
    KEPT.store(true, Relaxed);
}

fn of_memory(kind: Activity) -> bool {
    matches!(
        kind,
        Activity::TitleKernelCreations
            | Activity::LayerKernelCreations
            | Activity::MipEvacuations
            | Activity::VramTrimPasses
            | Activity::VramTrimLetGo
            | Activity::ResidencyPriorities
            | Activity::BudgetChanges
            | Activity::DlssFeatures
            | Activity::FrameGenerationFeatures
            | Activity::HostCompiles
            | Activity::BlobLoads
            | Activity::RetiresInPlace
            | Activity::RetiresApart
            | Activity::DropsInPlace
            | Activity::DropsApart
    )
}

#[inline]
pub(super) fn note(kind: Activity, micros: u64) {
    if KEPT.load(Relaxed) && of_memory(kind) {
        add(kind.label(), micros);
    }
}

#[inline]
pub(crate) fn tiles_mapped() {
    if KEPT.load(Relaxed) {
        add("tile mappings", 0);
    }
}

fn add(what: &'static str, micros: u64) {
    let mut events = EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    if events.len() == MOST {
        events.pop_front();
    }
    events.push_back(Event { what, ended: crate::host::now_us(), micros });
}

pub(crate) fn around(stop: u64) -> String {
    let events: Vec<Event> = EVENTS.lock().unwrap_or_else(|e| e.into_inner()).iter().copied().collect();
    said(&events, stop)
}

fn said(events: &[Event], stop: u64) -> String {
    let mut by_kind: BTreeMap<&str, (u32, u64, i64)> = BTreeMap::new();
    for event in events.iter().filter(|event| event.ended + BEFORE_US >= stop) {
        let apart = event.ended as i64 - stop as i64;
        let (times, micros, nearest) = by_kind.entry(event.what).or_insert((0, 0, apart));
        *times += 1;
        *micros += event.micros;
        if apart.abs() < nearest.abs() {
            *nearest = apart;
        }
    }
    let ms = |us: u64| us as f64 / 1000.0;
    if by_kind.is_empty() {
        return format!("nothing of the card's memory moved from {:.0} ms before the stop to now", ms(BEFORE_US));
    }
    let mut text = format!("from {:.0} ms before the stop to now", ms(BEFORE_US));
    for (i, (what, (times, micros, nearest))) in by_kind.into_iter().enumerate() {
        let _ = write!(
            text,
            "{} {what} {times} in {:.1} ms, the nearest ended {:.1} ms {} it",
            if i == 0 { ":" } else { "," },
            ms(micros),
            ms(nearest.unsigned_abs()),
            if nearest < 0 { "before" } else { "after" }
        );
    }
    text
}

#[test]
fn what_moved_around_a_stop_is_told_with_the_nearest_to_it() {
    let event = |what, ended, micros| Event { what, ended, micros };
    assert_eq!(said(&[], 100_000), "nothing of the card's memory moved from 40 ms before the stop to now");
    let events = [
        event("objects let go", 59_999, 9_000),
        event("objects let go", 60_000, 200),
        event("objects let go", 98_500, 300),
        event("tile mappings", 101_200, 0),
        event("objects let go", 107_000, 100),
    ];
    assert_eq!(
        said(&events, 100_000),
        "from 40 ms before the stop to now: objects let go 3 in 0.6 ms, the nearest ended 1.5 ms before it, tile mappings 1 in \
         0.0 ms, the nearest ended 1.2 ms after it"
    );
    assert!(of_memory(Activity::DropsApart) && !of_memory(Activity::TitleExecutes));
}
