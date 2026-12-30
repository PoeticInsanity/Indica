// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use coroq_shader::RootType;
use coroq_shader::emit::HostShader;

use super::{Root, State};
use crate::diag::turns;
use crate::host::HostList;
use crate::host::compute_queue::Begun;
use crate::pipeline::host::HostPipeline;
use crate::pipeline::zones::Lease;

#[cfg(test)]
mod tests;

pub(crate) const SLOT: u8 = 245;
const OWNER: u32 = 6;
const PART: u32 = 7;
const ENTRIES: u32 = 8 << 10;
const LINE_EVERY: Duration = Duration::from_secs(5);

type Entry = [u32; 2];

type Word = (u8, u32);

type Reads = ((u64, u64), u64);

fn reads_now(list: &HostList) -> Reads {
    (list.refresh_key(), crate::submission::descriptor::stage::buffer_seq())
}

static LAUNCHES: AtomicU64 = AtomicU64::new(0);
static UNBOUND: AtomicU64 = AtomicU64::new(0);
static RUNS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn reads_its_launch(host: &mut HostShader) -> Result<(), String> {
    let given = |index| host.user_data.iter().any(|word| word.index == index && word.root == RootType::Constants);
    if ![OWNER, PART].into_iter().all(given) {
        return Err("the title does not tell its launches apart by root constants".to_owned());
    }
    host.root_srvs.push(SLOT);
    Ok(())
}

struct Table {
    under: (u64, u64),
    gpu: u64,
    to: usize,
    used: u32,
}

struct Open {
    run: Begun,
    pipeline: usize,
    told_in: [Word; 2],
    still: bool,
    reads: Reads,
    program: usize,
    gpu: u64,
    start: u32,
    end: u32,
}

struct Launch {
    pipeline: usize,
    told_in: [Word; 2],
    program: usize,
    told: u32,
    groups: u32,
    start: u32,
}

#[derive(Default)]
pub(super) struct Launches {
    table: Option<Table>,
    open: Option<Open>,
    launch: Option<Launch>,
    start: Option<u32>,
}

impl Table {
    fn takes(&mut self, told: u32, groups: u32) -> u32 {
        let first = self.used;
        let to = (self.to as *mut Entry).wrapping_add(first as usize);
        (0..groups).for_each(|group| unsafe { to.add(group as usize).write([told, group]) });
        self.used += groups;
        first
    }
}

fn told_by(roots: &[Root], [owner, part]: [Word; 2]) -> Option<u32> {
    let of = |(slot, dword): Word| match roots.get(usize::from(slot)) {
        Some(Root::Constants(words)) => u16::try_from(words.get(dword as usize).copied().unwrap_or(0)).ok().map(u32::from),
        _ => None,
    };
    Some(of(owner)? | of(part)? << 16)
}

impl Launches {
    #[inline]
    pub(super) fn word(&self, index: u32) -> Option<u32> {
        let start = self.start?;
        match index {
            OWNER => Some(start),
            PART => Some(0),
            _ => None,
        }
    }

    pub(super) fn table(&self) -> Option<u64> {
        self.start.and(self.table.as_ref()).map(|table| table.gpu)
    }

    #[inline]
    pub(super) fn bound(&mut self, taken: bool) {
        self.start = None;
        if !taken {
            self.launch = None;
        }
    }

    fn room(&mut self, list: &HostList, part: u64, groups: u32) -> Option<&Table> {
        let under = (part, list.id());
        if !self.table.as_ref().is_some_and(|table| table.under == under && table.used + groups <= ENTRIES) {
            let (gpu, to) = list.scratch(u64::from(ENTRIES) * size_of::<Entry>() as u64)?;
            self.table = Some(Table { under, gpu, to: to as usize, used: 0 });
        }
        self.table.as_ref()
    }

    fn follows(&self, program: usize, gpu: u64, first: u32) -> Option<&Open> {
        self.open.as_ref().filter(|open| (open.program, open.gpu, open.end) == (program, gpu, first))
    }

    #[inline]
    pub(super) fn disturbed(&mut self) {
        if let Some(open) = &mut self.open {
            open.still = false;
        }
    }

    #[inline]
    pub(super) fn words_given(&mut self, roots: &[Root], slot: u32, values: &[u32], offset: u32) {
        let Some(open) = self.open.as_mut().filter(|open| open.still) else { return };
        let Some(Root::Constants(now)) = roots.get(slot as usize) else {
            open.still = false;
            return;
        };
        open.still = (offset..).zip(values).all(|(dword, &value)| {
            now.get(dword as usize) == Some(&value) || open.told_in.iter().any(|&(of, at)| (u32::from(of), at) == (slot, dword))
        });
    }

    pub(super) fn begins(&mut self, list: &HostList) {
        RUNS.fetch_add(1, Relaxed);
        let (Some(launch), Some(table)) = (self.launch.take(), &self.table) else { return };
        self.open = list.list.launches_begin().map(|run| Open {
            run,
            pipeline: launch.pipeline,
            told_in: launch.told_in,
            still: true,
            reads: reads_now(list),
            program: launch.program,
            gpu: table.gpu,
            start: launch.start,
            end: table.used,
        });
    }
}

impl State {
    pub(super) fn launched_in_a_run(&mut self, list: &HostList, p: &HostPipeline, groups: [u32; 3]) -> Option<Lease<'static>> {
        let ours = p.of_a_run()?;
        let [groups @ 1..=ENTRIES, 1, 1] = groups else { return None };
        let [stage] = ours.stages.as_slice() else { return None };
        let words = &stage.translated().host.user_data;
        let told_in = |index| words.iter().find(|word| word.index == index).map(|word| (word.slot, word.dword));
        let told_in = [told_in(OWNER)?, told_in(PART)?];
        let told = told_by(&self.compute, told_in)?;
        let program = std::ptr::from_ref(ours) as usize;
        let (gpu, first) = self.launch_runs.room(list, self.part, groups).map(|table| (table.gpu, table.used))?;
        let start = self.launch_runs.follows(program, gpu, first).map_or(first, |open| open.start);
        self.launch_runs.launch = Some(Launch { pipeline: self.pipeline, told_in, program, told, groups, start });
        self.launch_runs.start = Some(start);
        Some(Lease::Own(ours))
    }

    pub(super) fn joins_the_run_unbound(&mut self, list: &HostList, groups: [u32; 3]) -> bool {
        let [groups @ 1..=ENTRIES, 1, 1] = groups else { return false };
        let runs = &mut self.launch_runs;
        let (Some(open), Some(table)) = (&mut runs.open, &mut runs.table) else { return false };
        let follows = open.still
            && (open.pipeline, open.end, table.under) == (self.pipeline, table.used, (self.part, list.id()))
            && open.gpu == table.gpu
            && table.used + groups <= ENTRIES;
        if !follows || open.reads != reads_now(list) || !HostPipeline::launches_run_together() {
            return false;
        }
        let Some(words) = told_by(&self.compute, open.told_in) else { return false };
        if !list.list.launch_goes_on(open.run, groups) {
            return false;
        }
        table.takes(words, groups);
        open.end = table.used;
        UNBOUND.fetch_add(1, Relaxed);
        told();
        true
    }

    pub(super) fn goes_on_with_the_run(&mut self, list: &HostList, p: &HostPipeline) -> bool {
        let runs = &mut self.launch_runs;
        let (Some(launch), Some(table)) = (&mut runs.launch, &mut runs.table) else { return false };
        told();
        let first = table.takes(launch.told, launch.groups);
        if let Some(open) = runs.open.as_mut().filter(|open| launch.start == open.start && open.end == first)
            && list.list.launch_joins(open.run, launch.groups)
        {
            open.end = table.used;
            (open.pipeline, open.told_in, open.still, open.reads) = (launch.pipeline, launch.told_in, true, reads_now(list));
            runs.launch = None;
            return true;
        }
        runs.open = None;
        if launch.start != first
            && let Some((param, _)) = p.stages.first().and_then(|stage| stage.user_data)
        {
            launch.start = first;
            list.list.set_compute_word(param, first, OWNER);
            self.sent.word_changed(true, param, OWNER, first);
        }
        false
    }
}

fn told() {
    static TOLD: Mutex<Option<(Instant, u32, [u64; 3])>> = Mutex::new(None);
    static SEEN: AtomicU32 = AtomicU32::new(u32::MAX);
    LAUNCHES.fetch_add(1, Relaxed);
    let frame = turns::frame();
    if SEEN.swap(frame, Relaxed) == frame {
        return;
    }
    let Ok(mut told) = TOLD.try_lock() else { return };
    let counts = [&LAUNCHES, &UNBOUND, &RUNS].map(|count| count.load(Relaxed));
    let (since, first, before) = *told.get_or_insert_with(|| (Instant::now(), frame, counts));
    let images = frame.wrapping_sub(first);
    if images == 0 || since.elapsed() < LINE_EVERY {
        return;
    }
    *told = Some((Instant::now(), frame, counts));
    let [launches, unbound, runs] =
        std::array::from_fn(|n| counts[n].wrapping_sub(before[n]) as f64 / f64::from(images));
    tracing::info!(
        images,
        "launches: {launches:.0} an image of what burning objects give off run as {runs:.0}, {unbound:.0} of them without setting \
         their views again (COROQ_LAUNCH_RUNS)"
    );
}
