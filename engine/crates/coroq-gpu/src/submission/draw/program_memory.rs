// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::diag::turns::Turns;
use crate::pipeline::host::HostPipeline;
use crate::submission::tablefill::{self, N};

use super::sheet::Sheet;

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_PROGRAM_MEMORY_AHEAD";
const LINE: u64 = 64;
const RUNS: usize = 62;
const FIRST_LINES: u64 = 5;
const WAYS: usize = 4;
const SETS: usize = 1 << 12;
const NEXTS: usize = 1 << 14;
const PLACE_BITS: u32 = (WAYS * SETS).trailing_zeros();

#[cfg(test)]
thread_local! {
    pub(super) static OF_THIS_TEST: Cell<Option<bool>> = const { Cell::new(None) };
}

fn enabled() -> bool {
    #[cfg(test)]
    if let Some(on) = OF_THIS_TEST.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let on = *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "program memory: what a bind reads of a program is asked of the memory {} ({SWITCH}{})",
            if on {
                "while the one before it is recorded, by the order they came in last time"
            } else {
                "as it is read"
            },
            if on { "" } else { "=1: while the one before it is recorded" }
        );
        on
    });
    on && TURNS.on()
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "2" | "on" | "true"))
}

#[repr(align(512))]
struct Recipe {
    of: AtomicU64,
    host: AtomicU64,
    runs: [AtomicU64; RUNS],
}

const _: () = assert!(size_of::<Recipe>() == 512);

impl Recipe {
    const NONE: Recipe =
        Recipe { of: AtomicU64::new(0), host: AtomicU64::new(0), runs: [const { AtomicU64::new(0) }; RUNS] };
}

#[repr(align(64))]
struct Set([AtomicU64; WAYS]);

static SET: [Set; SETS] = [const { Set([const { AtomicU64::new(0) }; WAYS]) }; SETS];
static RECIPE: [Recipe; WAYS * SETS] = [const { Recipe::NONE }; WAYS * SETS];
static NEXT: [AtomicU64; NEXTS] = [const { AtomicU64::new(0) }; NEXTS];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Known {
    pipeline: u64,
    place: u32,
}

impl Known {
    const NOTHING: Known = Known { pipeline: 0, place: 0 };

    fn packed(self) -> u64 {
        self.pipeline >> 4 << PLACE_BITS | u64::from(self.place)
    }

    fn of(packed: u64) -> Known {
        Known { pipeline: packed >> PLACE_BITS << 4, place: (packed & ((1 << PLACE_BITS) - 1)) as u32 }
    }

    fn recipe(self) -> &'static Recipe {
        &RECIPE[self.place as usize]
    }
}

#[derive(Clone, Copy)]
struct Order {
    before: u64,
    now: Known,
    next: Known,
    owed: bool,
}

thread_local! {
    static ORDER: Cell<Order> =
        const { Cell::new(Order { before: 0, now: Known::NOTHING, next: Known::NOTHING, owed: false }) };
}

#[inline]
fn spread(of: u64, among: usize) -> usize {
    (of.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - among.trailing_zeros())) as usize
}

#[inline]
fn after(before: u64, now: u64) -> &'static AtomicU64 {
    &NEXT[spread((before >> 4).rotate_left(23) ^ (now >> 4), NEXTS)]
}

fn find(pipeline: u64) -> Option<Known> {
    let set = spread(pipeline >> 4, SETS);
    let way = SET[set].0.iter().position(|of| of.load(Relaxed) == pipeline)?;
    Some(Known { pipeline, place: (set * WAYS + way) as u32 })
}

#[inline]
pub(crate) fn prefetch(at: u64) {
    unsafe { _mm_prefetch::<_MM_HINT_T0>(at as *const i8) };
}

pub(crate) fn prefetch_all<T>(it: &T) {
    let at = std::ptr::from_ref(it) as u64;
    (at & !63..at + size_of::<T>() as u64).step_by(64).for_each(prefetch);
}

#[inline]
fn ask(known: Known) {
    let recipe = known.recipe();
    if recipe.of.load(Relaxed) != known.pipeline {
        return;
    }
    for run in &recipe.runs {
        let run = run.load(Relaxed);
        if run == 0 {
            break;
        }
        let at = run & !(LINE - 1);
        (0..run & (LINE - 1)).for_each(|k| prefetch(at + k * LINE));
    }
}

#[inline]
pub(super) fn set(pipeline: usize) {
    let pipeline = pipeline as u64;
    if pipeline == 0 || !enabled() {
        return;
    }
    let Order { before, now, next, .. } = ORDER.get();
    if now.pipeline == pipeline {
        return;
    }
    let came = if next.pipeline == pipeline {
        tablefill::add(N::ProgramsAwaited, 1);
        next
    } else {
        tablefill::add(N::ProgramsNotAwaited, 1);
        let known = find(pipeline);
        if let Some(known) = known {
            ask(known);
            after(before, now.pipeline).store(known.packed(), Relaxed);
        }
        known.unwrap_or(Known { pipeline, place: 0 })
    };
    let next = Known::of(after(now.pipeline, pipeline).load(Relaxed));
    let owed = next.pipeline != 0;
    if owed {
        let recipe = std::ptr::from_ref(next.recipe()) as u64;
        (0..FIRST_LINES).for_each(|k| prefetch(recipe + k * LINE));
    }
    ORDER.set(Order { before: now.pipeline, now: came, next, owed });
}

#[inline]
pub(super) fn bound(pipeline: usize, p: &HostPipeline, sheet: Option<&Sheet>) {
    if !enabled() {
        return;
    }
    let mut order = ORDER.get();
    let recipe = order.now.recipe();
    let host = host_of(p, sheet);
    if order.now.pipeline == pipeline as u64
        && (recipe.of.load(Relaxed), recipe.host.load(Relaxed)) != (pipeline as u64, host)
    {
        order.now = write(pipeline as u64, p, sheet);
        ORDER.set(order);
    }
    if order.owed {
        ORDER.set(Order { owed: false, ..order });
        ask(order.next);
    }
}

fn host_of(p: &HostPipeline, sheet: Option<&Sheet>) -> u64 {
    const { assert!(align_of::<HostPipeline>() > 1) }
    std::ptr::from_ref(p) as u64 | u64::from(sheet.is_some())
}

#[cold]
fn write(pipeline: u64, p: &HostPipeline, sheet: Option<&Sheet>) -> Known {
    keep(pipeline, host_of(p, sheet), &runs_of(pipeline, p, sheet))
}

fn keep(pipeline: u64, host: u64, runs: &[u64]) -> Known {
    let set = spread(pipeline >> 4, SETS);
    let ways = &SET[set].0;
    let way = (ways.iter().position(|of| of.load(Relaxed) == pipeline))
        .or_else(|| ways.iter().position(|of| of.load(Relaxed) == 0))
        .unwrap_or_else(|| spread(pipeline >> 4, WAYS * SETS) % WAYS);
    let known = Known { pipeline, place: (set * WAYS + way) as u32 };
    let recipe = known.recipe();
    recipe.of.store(0, Relaxed);
    let every = runs.iter().copied().chain(std::iter::repeat(0));
    recipe.runs.iter().zip(every).for_each(|(at, run)| at.store(run, Relaxed));
    recipe.host.store(host, Relaxed);
    recipe.of.store(pipeline, Relaxed);
    ways[way].store(pipeline, Relaxed);
    known
}

#[derive(Default)]
struct Runs(Vec<u64>);

impl Runs {
    fn bytes(&mut self, at: u64, len: usize) {
        if len == 0 {
            return;
        }
        let (first, last) = (at / LINE, (at + len as u64 - 1) / LINE);
        for line in first..=last {
            if self.0.iter().any(|run| line * LINE >= run & !(LINE - 1) && line - run / LINE < run % LINE) {
                continue;
            }
            match self.0.last_mut() {
                Some(run) if *run / LINE + *run % LINE == line && *run % LINE < LINE - 1 => *run += 1,
                _ => self.0.push(line * LINE | 1),
            }
        }
    }

    fn value<T>(&mut self, of: &T) {
        self.bytes(std::ptr::from_ref(of) as u64, size_of::<T>());
    }

    fn slice<T>(&mut self, of: &[T]) {
        self.bytes(of.as_ptr() as u64, size_of_val(of));
    }
}

const TITLE_BYTES: usize = 192;
const BEFORE_HOST: usize = 192;

fn runs_of(pipeline: u64, p: &HostPipeline, sheet: Option<&Sheet>) -> Vec<u64> {
    let mut runs = Runs::default();
    runs.bytes(pipeline, TITLE_BYTES);
    runs.bytes(std::ptr::from_ref(p) as u64 - BEFORE_HOST as u64, BEFORE_HOST + size_of::<HostPipeline>());
    if let Some(sheet) = sheet {
        let (at, len) = sheet.bytes();
        runs.bytes(at, len);
        return runs.0;
    }
    for stage in &p.stages {
        let t = stage.translated();
        runs.value(stage);
        runs.value(&*stage.shader);
        runs.slice(stage.shader.hash.as_bytes());
        runs.value(t);
        runs.slice(&stage.plan.tables);
        if let Some(reads) = t.lists_read() {
            runs.value(reads);
            runs.slice(reads.words());
        }
        for table in &stage.plan.tables {
            runs.slice(&table.named_bits);
            runs.slice(&table.named);
            runs.slice(&table.slot_bits);
            runs.slice(&table.halves);
            runs.slice(&table.half_dwords);
            runs.slice(&table.indexed);
            runs.slice(&table.direct);
        }
        for bundle in [&stage.promoted_bundle, &stage.promoted_uav_bundle].into_iter().flatten() {
            runs.slice(&bundle.entries);
        }
        runs.slice(&stage.promoted_table_srvs);
        runs.slice(&stage.promoted_table_uavs);
        runs.slice(&stage.promoted_srvs);
        runs.slice(&stage.promoted_cbvs);
        runs.slice(&stage.promoted_cbv_ends);
        runs.slice(&stage.promoted_samplers);
        runs.slice(&stage.direct_cbvs);
        runs.slice(&t.host.user_data);
        runs.slice(&stage.root_cbvs);
        runs.slice(&stage.root_srvs);
        runs.slice(&stage.root_uavs);
    }
    runs.0
}
