// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::{FLAG_ASKED_LATER, FLAG_IN_PARTS, PART_STRIDE, clamp_for, encode_clamp_dispatches};
use crate::diag::turns::{self, Turns};
use crate::host::HostList;
use crate::submission::barriers::{Wait, wait};

pub(crate) const SWITCH: &str = "COROQ_INDIRECT_CLAMPS_TOGETHER";
pub(crate) const AT_ONCE: u32 = 64;
const REACH: u64 = 256 << 20;
const RECORD: u64 = 12;
const MOST_WRITTEN: usize = 64;
const LINE_EVERY: u64 = 5;

static TURNS: Turns = Turns::of(SWITCH);
static FIRSTS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static SIDES: [Side; 2] = [const { Side::new() }; 2];
static WHOLE: Side = Side::new();

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(std::env::var(SWITCH).ok().as_deref().map(str::trim), Some("0" | "off" | "false"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "indirect launches in parts: {} ({SWITCH}=0: as before)",
            if on {
                "those the title starts together are bounded together, behind one wait"
            } else {
                "each is bounded just before it, behind a wait of its own"
            }
        );
        on
    })
}

struct Side {
    launches: AtomicU64,
    bounds: AtomicU64,
    written: AtomicU64,
    frames: AtomicU64,
    last: AtomicU32,
}

impl Side {
    const fn new() -> Side {
        Side {
            launches: AtomicU64::new(0),
            bounds: AtomicU64::new(0),
            written: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            last: AtomicU32::new(u32::MAX),
        }
    }

    fn launch(&self, bounded: bool, written: bool) {
        self.launches.fetch_add(1, Relaxed);
        self.bounds.fetch_add(u64::from(bounded), Relaxed);
        self.written.fetch_add(u64::from(written), Relaxed);
        let frame = turns::frame();
        if self.last.load(Relaxed) != frame && self.last.swap(frame, Relaxed) != frame {
            self.frames.fetch_add(1, Relaxed);
        }
    }

    fn take(&self) -> Option<[f64; 3]> {
        let [launches, bounds, written, frames] =
            [&self.launches, &self.bounds, &self.written, &self.frames].map(|n| n.swap(0, Relaxed) as f64);
        (frames > 0.0).then(|| [launches, bounds, written].map(|n| n / frames))
    }
}

pub(crate) fn second() {
    super::held::second();
    static CALLS: AtomicU64 = AtomicU64::new(0);
    if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    for (side, on) in SIDES.iter().zip([false, true]) {
        if let Some([launches, bounds, written]) = side.take() {
            tracing::info!(
                target: "coroq_gpu::host",
                "indirect launches bounded a frame, {}: {launches:.1}, behind {bounds:.1} bounds and as many waits of \
                 ours; {written:.1} bounded alone because a launch since the bound may write their counts ({SWITCH})",
                if on { "bounded together" } else { "each bounded alone" }
            );
        }
    }
    if let Some([launches, ..]) = WHOLE.take() {
        tracing::info!(
            target: "coroq_gpu::host",
            "indirect launches a frame sent whole, without a bound or a wait of ours: {launches:.1} ({})",
            super::whole::SWITCH
        );
    }
}

pub(crate) fn sent_whole() {
    WHOLE.launch(false, false);
}

#[cfg(test)]
pub(crate) fn counted_for_test() -> [u64; 3] {
    let side = &SIDES[usize::from(on() && TURNS.on())];
    side.frames.store(0, Relaxed);
    side.last.store(u32::MAX, Relaxed);
    [&side.launches, &side.bounds, &side.written].map(|n| n.swap(0, Relaxed))
}

struct Batch {
    source: u64,
    parts: u32,
    asked: usize,
    bounded: ID3D12Resource,
    at: u64,
    used: u32,
}

impl Batch {
    fn add(&mut self, near: u64, how: u32) -> (ID3D12Resource, u64) {
        let asked = self.asked as *mut u32;
        let entry = 1 + 2 * self.used as usize;
        unsafe {
            asked.add(entry).write((near / 4) as u32);
            asked.add(entry + 1).write(how);
            asked.write(self.used + 1);
        }
        let at = self.at + u64::from(self.used) * u64::from(self.parts) * PART_STRIDE;
        self.used += 1;
        (self.bounded.clone(), at)
    }
}

#[derive(Default)]
struct Run {
    first: u64,
    batches: Vec<Batch>,
    written: Vec<(u64, u64)>,
}

impl Run {
    fn clear(&mut self) {
        self.first = 0;
        self.batches.clear();
        self.written.clear();
    }

    fn may_be_written(&self, address: u64) -> bool {
        self.written.len() >= MOST_WRITTEN
            || self.written.iter().any(|&(from, to)| from < address + RECORD && address < to)
    }
}

#[derive(Default)]
pub(crate) struct Runs {
    open: AtomicBool,
    held: Mutex<Run>,
}

impl Runs {
    #[inline]
    pub(crate) fn close(&self) {
        if self.open.load(Relaxed) {
            self.open.store(false, Relaxed);
        }
    }

    #[inline]
    pub(crate) fn wrote(&self, address: u64, len: u64) {
        if self.open.load(Relaxed) {
            let mut run = self.held();
            if run.written.len() < MOST_WRITTEN {
                run.written.push((address, address.saturating_add(len)));
            }
        }
    }

    pub(crate) fn forget(&self) {
        self.close();
        self.held().clear();
    }

    fn held(&self) -> MutexGuard<'_, Run> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn number(program: &str) -> u64 {
    u64::from_str_radix(program, 16).map_or(1, |number| number.max(1))
}

fn starts_a_run(program: u64) -> bool {
    FIRSTS.iter().map(|first| first.load(Relaxed)).take_while(|&first| first != 0).any(|first| first == program)
}

fn remember(program: u64) {
    for first in &FIRSTS {
        match first.compare_exchange(0, program, Relaxed, Relaxed) {
            Ok(_) => return,
            Err(there) if there == program => return,
            Err(_) => {}
        }
    }
}

fn opened(list: &HostList, source: u64, parts: u32) -> Option<Batch> {
    let (c, budget) = (clamp_for(parts)?, list.budget_nobody_reads()?);
    let (table, asked) = list.scratch(u64::from(1 + 2 * AT_ONCE) * 4)?;
    let (bounded, at) = list.indirect_slot(u64::from(AT_ONCE) * u64::from(parts) * PART_STRIDE)?;
    let target = unsafe { bounded.GetGPUVirtualAddress() } + at;
    if !source.is_multiple_of(4) || !target.is_multiple_of(4) || !budget.is_multiple_of(4) {
        return None;
    }
    unsafe { asked.cast::<u32>().write(0) };
    let constants = [2, RECORD as u32, AT_ONCE, 0, FLAG_IN_PARTS | FLAG_ASKED_LATER, 0];
    encode_clamp_dispatches(c, list, budget, &[(source, table, target, constants, AT_ONCE)]);
    wait(list, Wait::ClampAfter);
    Some(Batch { source, parts, asked: asked as usize, bounded, at, used: 0 })
}

pub(crate) struct Launch<'a> {
    pub(crate) records: (&'a ID3D12Resource, u64),
    pub(crate) address: u64,
    pub(crate) parts: u32,
    pub(crate) how: u32,
    pub(crate) program: &'a str,
}

pub(crate) enum Bounded {
    Alone,
    AloneInARun,
    Together { records: ID3D12Resource, at: u64, first: bool },
}

pub(crate) fn bound(list: &HostList, launch: &Launch) -> Bounded {
    if !on() || !TURNS.on() {
        SIDES[0].launch(true, false);
        return Bounded::Alone;
    }
    let runs = &list.list.notes().together;
    let mut run = runs.held();
    let open = runs.open.load(Relaxed);
    let written = open && run.may_be_written(launch.address);
    if written || !open {
        runs.close();
        run.clear();
    }
    let near = launch.records.1 % REACH;
    let source = unsafe { launch.records.0.GetGPUVirtualAddress() } + (launch.records.1 - near);
    let fits = |batch: &&mut Batch| batch.source == source && batch.parts == launch.parts && batch.used < AT_ONCE;
    if let Some(batch) = run.batches.iter_mut().find(fits) {
        let (records, at) = batch.add(near, launch.how);
        SIDES[1].launch(false, written);
        return Bounded::Together { records, at, first: false };
    }
    SIDES[1].launch(true, written);
    match run.first {
        0 => run.first = number(launch.program),
        first => remember(first),
    }
    let batch = if starts_a_run(run.first) { opened(list, source, launch.parts) } else { None };
    let Some(mut batch) = batch else {
        return Bounded::AloneInARun;
    };
    let (records, at) = batch.add(near, launch.how);
    run.batches.push(batch);
    runs.open.store(true, Relaxed);
    Bounded::Together { records, at, first: true }
}

pub(crate) fn goes_on(list: &HostList) {
    list.list.notes().together.open.store(true, Relaxed);
}
