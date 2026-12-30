// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use super::live_table::copy_spans;
use super::top_visibility::{self, Pending};
use super::{NO_POSITION_COPY, StructureRecord, fingerprint_blas};
use crate::host::HostList;
use crate::submission::frame;

const GUARD: &str = "COROQ_RT_BOTTOMS_SUBMITTED";
const COUNT: &str = "COROQ_RT_BOTTOMS_COUNTED";
const AFTER_A_RESET: u64 = 60;

#[derive(Clone, Copy)]
struct Switches {
    guarded: bool,
    counted: bool,
}

fn guarded_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

fn switches() -> Switches {
    static SWITCHES: OnceLock<Switches> = OnceLock::new();
    *SWITCHES.get_or_init(|| {
        let guarded = guarded_by(std::env::var(GUARD).ok().as_deref());
        let counted = std::env::var(COUNT).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            guarded,
            counted,
            "host ray tracing: a top level the card runs before the list that builds one of its bottom levels {} ({GUARD}: off \
             unless 1){}",
            if guarded { "takes the bottom level sent before it under that name, or none" } else { "reads that memory as it is" },
            if counted {
                "; how many do is said after each reset of the title's renderer (COROQ_RT_BOTTOMS_COUNTED=1)"
            } else {
                ""
            }
        );
        Switches { guarded, counted }
    })
}

pub(super) struct Kept(StructureRecord);

unsafe impl Send for Kept {}
unsafe impl Sync for Kept {}

impl Kept {
    pub(super) fn spans(&self, pool: u64, into: &mut Vec<(u64, u64)>) {
        copy_spans(pool, &self.0, into);
    }
}

#[derive(Default)]
struct Place {
    built: AtomicBool,
    before: Mutex<Option<Arc<Kept>>>,
}

impl Place {
    fn built(&self) {
        self.built.store(true, Release);
        drop(lock(&self.before).take());
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) struct Lot {
    list: Pending,
    met: AtomicU64,
    places: Mutex<Vec<Arc<Place>>>,
}

impl Lot {
    pub(super) fn on(l: &HostList) -> Option<Arc<Lot>> {
        let Switches { guarded, counted } = switches();
        (guarded || counted).then(|| {
            let lot = Arc::new(Lot {
                list: Pending::on_list(top_visibility::list_of(l)),
                met: AtomicU64::new(0),
                places: Mutex::default(),
            });
            let own = lot.clone();
            l.defer_host(move || own.sent());
            lot
        })
    }

    fn sent(&self) {
        self.list.sent();
        for place in lock(&self.places).drain(..) {
            place.built();
        }
        let met = self.met.swap(0, Relaxed);
        if met != 0 {
            tally().came(frame::current().saturating_sub(met));
        }
    }
}

#[derive(Clone)]
pub(super) struct First {
    lot: Arc<Lot>,
    prebuilt: bool,
    place: Arc<Place>,
}

impl First {
    pub(super) fn of(lot: &Option<Arc<Lot>>, prebuilt: bool) -> Option<First> {
        lot.clone().map(|lot| First { lot, prebuilt, place: Arc::default() })
    }

    fn sent(&self) -> bool {
        self.place.built.load(Acquire) || top_visibility::submitted(Some(&self.lot.list))
    }

    fn follows(&mut self, old: StructureRecord) {
        let before = match old.first.as_ref().filter(|first| !first.sent()) {
            Some(first) => lock(&first.place.before).clone(),
            None => Some(Arc::new(Kept(StructureRecord { first: None, ..old }))),
        };
        if before.is_some() {
            *lock(&self.place.before) = before;
            lock(&self.lot.places).push(self.place.clone());
        }
    }
}

pub(super) fn inserted(l: &HostList, new: &mut StructureRecord, old: Option<StructureRecord>) {
    let Some(old) = old.filter(|old| !old.top) else { return };
    if fingerprint_blas(new) != fingerprint_blas(&old) {
        if let Some(first) = &mut new.first {
            first.follows(old);
        }
        return;
    }
    if new.first.is_some() {
        new.first = old.first.filter(|first| !first.sent());
        if let Some(first) = &new.first {
            let place = first.place.clone();
            l.defer_host(move || place.built());
        }
    }
}

#[derive(Default)]
pub(super) struct Unsent {
    shapes: Vec<(u32, First)>,
    all_sent: AtomicBool,
}

impl Unsent {
    pub(super) fn note(&mut self, at: usize, first: &Option<First>) {
        if let Some(first) = first.as_ref().filter(|first| !first.sent()) {
            self.shapes.push((at as u32, first.clone()));
        }
    }

    pub(super) fn kept(self) -> Option<Arc<Unsent>> {
        (!self.shapes.is_empty()).then(|| Arc::new(self))
    }

    fn waited_for(&self, base: u32, list: u64, into: &mut Vec<Waited>) {
        if self.all_sent.load(Relaxed) {
            return;
        }
        let mut left = false;
        for (at, first) in self.shapes.iter().filter(|(_, first)| !first.sent()) {
            left = true;
            if !first.lot.list.seen_by(list) {
                let before = lock(&first.place.before).clone();
                into.push(Waited { at: base + at, first: first.clone(), before });
            }
        }
        if !left {
            self.all_sent.store(true, Relaxed);
        }
    }
}

struct Waited {
    at: u32,
    first: First,
    before: Option<Arc<Kept>>,
}

impl Waited {
    fn stands_in(&self) -> (u64, u32) {
        let Some(Kept(before)) = self.before.as_deref() else { return (0, NO_POSITION_COPY) };
        (before.gpu, before.range.as_ref().map_or(NO_POSITION_COPY, |r| r.at as u32))
    }
}

pub(super) struct Check {
    waited: Vec<Waited>,
    own: Option<[usize; 2]>,
    looked: AtomicBool,
}

impl Check {
    pub(super) fn of(l: &HostList, unsent: &[(u32, Arc<Unsent>)]) -> Option<Check> {
        let list = top_visibility::list_of(l);
        let mut waited = Vec::new();
        for (base, unsent) in unsent {
            unsent.waited_for(*base, list, &mut waited);
        }
        (!waited.is_empty() || switches().counted).then(|| Check { waited, own: None, looked: AtomicBool::new(false) })
    }

    pub(super) fn wants_its_own(&self) -> bool {
        switches().guarded && !self.waited.is_empty()
    }

    pub(super) fn keeps(&self) -> Vec<Arc<Kept>> {
        self.waited.iter().filter_map(|shape| shape.before.clone()).collect()
    }

    pub(super) fn reads(&mut self, [table, offsets]: [*mut u8; 2], took: Duration) {
        self.own = Some([table as usize, offsets as usize]);
        tally().made(took);
    }

    pub(super) fn runs_with(self: &Arc<Self>, l: &HostList) {
        let own = self.clone();
        l.defer_host(move || own.runs());
    }

    fn runs(&self) {
        let own = self.own.filter(|_| !self.looked.swap(true, Relaxed));
        let now = frame::current().max(1);
        let mut ahead = Ahead::default();
        for shape in self.waited.iter().filter(|shape| !shape.first.sent()) {
            if let Some([table, offsets]) = own {
                let (place, copy) = shape.stands_in();
                unsafe {
                    (table as *mut u64).add(2 * shape.at as usize + 1).write_volatile(place);
                    (offsets as *mut u32).add(shape.at as usize).write_volatile(copy);
                }
            }
            let _ = shape.first.lot.met.compare_exchange(0, now, Relaxed, Relaxed);
            ahead.shapes += 1;
            ahead.prebuilt += u64::from(shape.first.prebuilt);
            ahead.stood += u64::from(shape.before.is_some());
        }
        tally().ran(now, ahead);
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Ahead {
    shapes: u64,
    prebuilt: u64,
    stood: u64,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Counts {
    tops: u64,
    ahead: u64,
    shapes: Ahead,
    came: u64,
    late: u64,
}

impl Counts {
    const NONE: Counts = Counts { tops: 0, ahead: 0, shapes: Ahead { shapes: 0, prebuilt: 0, stood: 0 }, came: 0, late: 0 };
}

struct Tally {
    since: Option<u64>,
    of_a_reset: bool,
    now: Counts,
    all: Counts,
    tables: u64,
    took: Duration,
}

static TALLY: Mutex<Tally> =
    Mutex::new(Tally { since: None, of_a_reset: false, now: Counts::NONE, all: Counts::NONE, tables: 0, took: Duration::ZERO });

fn tally() -> MutexGuard<'static, Tally> {
    lock(&TALLY)
}

impl Tally {
    fn made(&mut self, took: Duration) {
        self.tables += 1;
        self.took += took;
    }

    fn came(&mut self, late: u64) {
        for counts in [&mut self.now, &mut self.all] {
            counts.came += 1;
            counts.late = counts.late.max(late);
        }
    }

    fn ran(&mut self, now: u64, shapes: Ahead) {
        if self.all.tops == 0 {
            self.since = Some(now);
        }
        for counts in [&mut self.now, &mut self.all] {
            counts.tops += 1;
            counts.ahead += u64::from(shapes.shapes != 0);
            counts.shapes.shapes += shapes.shapes;
            counts.shapes.prebuilt += shapes.prebuilt;
            counts.shapes.stood += shapes.stood;
        }
        if shapes.shapes != 0 && (self.now.ahead == 1 || self.all.ahead.is_power_of_two()) {
            let Ahead { shapes, prebuilt, stood } = shapes;
            tracing::warn!(
                frame = now,
                shapes,
                prebuilt,
                stood,
                so_far = self.all.ahead,
                "host ray tracing: a top level ran before the list that builds some of its bottom levels ({GUARD}: {})",
                if switches().guarded { "it took those sent before, or none" } else { "it read that memory as it was" }
            );
        }
        if self.since.is_some_and(|since| now >= since + AFTER_A_RESET) {
            self.said(now);
        }
    }

    fn said(&mut self, now: u64) {
        let Some(since) = self.since.take() else { return };
        let counts = std::mem::replace(&mut self.now, Counts::NONE);
        if !switches().counted {
            return;
        }
        let Counts { tops, ahead, shapes: Ahead { shapes, prebuilt, stood }, came, late } = counts;
        tracing::info!(
            tops,
            ahead,
            shapes,
            prebuilt,
            stood,
            lists_came_after = came,
            frames_late_at_most = late,
            so_far = format_args!("{} of {}", self.all.ahead, self.all.tops),
            tables = self.tables,
            tables_ms = format_args!("{:.2}", self.took.as_secs_f64() * 1e3),
            "host ray tracing: top levels run before the list that builds some of their bottom levels, in the {} frames after \
             {} at frame {since} ({COUNT}=1)",
            now - since,
            if self.of_a_reset { "the reset of the title's renderer" } else { "the first top level" }
        );
    }
}

pub(crate) fn renderer_made_again() {
    if !switches().counted {
        return;
    }
    let now = frame::current().max(1);
    let mut tally = tally();
    tally.said(now);
    tally.now = Counts::NONE;
    (tally.since, tally.of_a_reset) = (Some(now), true);
}

#[cfg(test)]
pub(crate) fn counted_for_test() -> [u64; 7] {
    let Tally { all: Counts { tops, ahead, shapes, came, late }, tables, .. } = *tally();
    [tops, ahead, shapes.shapes, shapes.stood, came, late, tables]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guard_is_off_unless_turned_on() {
        assert!([Some("1"), Some(" on "), Some("true"), Some("yes")].into_iter().all(guarded_by));
        assert!(![None, Some(""), Some("0"), Some("off")].into_iter().any(guarded_by));
    }

    #[test]
    fn a_shape_sent_for_the_first_time_too_late_stands_nowhere() {
        let lot = Lot { list: Pending::on_list(7), met: AtomicU64::new(0), places: Mutex::default() };
        let first = First::of(&Some(Arc::new(lot)), false).expect("a list");
        assert_eq!(Waited { at: 0, first, before: None }.stands_in(), (0, NO_POSITION_COPY));
    }
}
