// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod after;
mod again;
mod alone;
mod compared;
mod hooks;
mod memory;
mod photograph;
mod reads;
mod standing;
mod steps;
pub(crate) mod stood_in;
pub(crate) mod touched;
mod turns;
mod waits;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};

use super::card::{Part, Taker};
use super::Hook;
use super::event::WORDS;
use super::methods::{self, Arg, Method};
use super::pack::{Kind, Reader};
use super::picture::{Difference, Likeness, Picture};
use super::record::{AREAS, COPIES, FILE, PHOTOGRAPHED, PRESENTED};
use super::{room, taps};
use crate::device::object::This;
use crate::host::frame_time::played::{CardTime, since_the_last};
use crate::memory::fed_heap::{frame_pages, image_heaps, lasting};
use crate::memory::shadow::recorded as copies;
use crate::submission::descriptor::recorded;
use crate::submission::list::notes;
use crate::textures::events::Hosted;
use crate::textures::events::recorded::Known;
use crate::textures::resource::HostTexture;
pub use after::OnTheCard;
pub(super) use after::scratched;
pub use again::Again;
pub use compared::Compared;
pub(super) use reads::read;
pub use reads::{Apart, Reads};
use steps::{Do, Program};
use turns::Turns;
use waits::Wait;

static REPLAYING: AtomicBool = AtomicBool::new(false);

#[inline]
pub(crate) fn replaying() -> bool {
    REPLAYING.load(Relaxed)
}

static WATCHDOG: AtomicU64 = AtomicU64::new(0);

static PICTURES: Mutex<BTreeMap<u64, Picture>> = Mutex::new(BTreeMap::new());

fn pictures() -> BTreeMap<u64, Picture> {
    std::mem::take(&mut *PICTURES.lock().unwrap_or_else(|e| e.into_inner()))
}

static WANTED: AtomicBool = AtomicBool::new(true);

pub(super) fn shown<'a>(planes: impl Iterator<Item = &'a Arc<HostTexture>>) {
    let Some(host) = crate::host::host().filter(|_| WANTED.load(Relaxed)) else { return };
    let keep = |_: &Part, plane: u64, bytes: &[u8]| {
        if let Some(picture) = Picture::read(bytes) {
            PICTURES.lock().unwrap_or_else(|e| e.into_inner()).insert(plane, picture);
        }
    };
    let read = Taker::new(host, 0, &keep).map(|taker| taker.pictures(planes));
    if !matches!(read, Some(Ok(_))) {
        tracing::error!("frame replay: the picture shown is not read back");
    }
}

pub struct Plane {
    pub number: u64,
    pub recorded: Picture,
    pub played: Option<Picture>,
}

impl Plane {
    pub fn difference(&self) -> Difference {
        self.recorded.against(self.played.as_ref())
    }

    pub fn likeness(&self) -> Option<Likeness> {
        self.recorded.likeness(self.played.as_ref()?)
    }
}

pub struct Played {
    pub frame: u64,
    pub calls: u64,
    pub cpu: Duration,
    pub card: Option<CardTime>,
    pub whole: Duration,
    pub planes: Vec<Plane>,
    pub slots: [usize; 2],
    pub reads: Option<Reads>,
}

#[derive(Clone, Copy, Debug)]
pub struct Cost {
    pub name: &'static str,
    pub calls: u64,
    pub time: Duration,
}

type OfCall = (Option<&'static str>, &'static str);

#[derive(Clone, Copy, Default)]
struct Doing {
    phase: Option<&'static str>,
    skinning: bool,
    unlocking: u8,
}

pub struct Player {
    costs: Option<HashMap<OfCall, (u64, Duration)>>,
    compares_reads: bool,
    reader: Reader,
    program: Program,
    ranges: Vec<(usize, usize)>,
    beside: Vec<(usize, usize)>,
    orders: Vec<u64>,
    windows: Vec<std::ops::Range<usize>>,
    turns: Turns,
    readers: Vec<Option<usize>>,
    owed: HashMap<u16, Wait>,
    waited: Duration,
    by_the_card: memory::Patches,
    fills: BTreeMap<u16, Vec<(usize, u64)>>,
    doing: BTreeMap<u16, Doing>,
    thread: u16,
    skipped: BTreeMap<String, u64>,
    scratch: Vec<u64>,
    newer: bool,
    streamed: Known,
    filled: BTreeSet<u64>,
    over: BTreeSet<u64>,
    placed: HashMap<u64, u64>,
    heaps: Vec<memory::Heap>,
    waiting: memory::Pages,
    landed: memory::Pages,
    arriving: Vec<Arc<Hosted>>,
    begun: Vec<usize>,
    needed: Vec<usize>,
    open: BTreeSet<u32>,
    never_reset: BTreeSet<u32>,
    touched: BTreeSet<usize>,
    photographed: Option<memory::Pages>,
    textures_to: Option<PathBuf>,
}

fn words(bytes: &[u8]) -> Vec<u64> {
    bytes.chunks_exact(8).map(|w| u64::from_le_bytes(w.try_into().unwrap_or_default())).collect()
}

impl Player {
    pub fn open(folder: &Path, most: Option<usize>) -> Result<Player> {
        Player::opened(folder, most, true)
    }

    pub fn for_the_pipelines(folder: &Path, most: Option<usize>) -> Result<Player> {
        Player::opened(folder, most, false)
    }

    fn opened(folder: &Path, most: Option<usize>, holds: bool) -> Result<Player> {
        let mut reader = Reader::open(&folder.join(FILE))?;
        if let Some(most) = most {
            let last = (Kind::Facts, PRESENTED, most.max(1) as u64);
            reader.until(|chunk| (chunk.kind, chunk.a, chunk.b) == last);
        }
        let areas = reader.of(Kind::Facts).find(|chunk| chunk.a == AREAS).context("the recording does not say where its memory is")?;
        let ranges = if holds { memory::kept(&reader, &words(&reader.bytes(areas)?))? } else { Vec::new() };
        let fact = |a: u64, b: u64| -> Result<Vec<u64>> {
            let chunk = reader.of(Kind::Facts).find(|c| (c.a, c.b) == (a, b));
            Ok(words(&reader.bytes(chunk.ok_or_else(|| anyhow!("the recording has no fact {a} {b}"))?)?))
        };
        let photographed = fact(PHOTOGRAPHED, 0)?;
        let [order, newer, frames] = photographed[..3] else { return Err(anyhow!("a fact is too short")) };
        let chunks: Vec<_> = reader.of(Kind::Events).copied().collect();
        let events = reader.each(&chunks, |_, bytes| {
            super::event::Event::all(&bytes).map(steps::read_by_any_process).context("events cut short")
        })?;
        let program = Program::new(events.into_iter().flatten().collect(), order);
        let beside = if holds { memory::beside(&ranges, program.rooms_held())? } else { Vec::new() };
        let ranges = memory::joined(ranges.into_iter().chain(beside.iter().copied()), true);
        let whole = (1..=frames).map_while(|frame| fact(PRESENTED, frame).ok()?.first().copied());
        let orders: Vec<u64> = std::iter::once(order).chain(whole).collect();
        ensure!(orders.len() > 1, "the recording has no whole frame");
        let windows: Vec<_> = orders.windows(2).map(|ends| program.at(ends[0])..program.at(ends[1])).collect();
        let kept: usize = ranges.iter().map(|range| range.1 - range.0).sum();
        tracing::info!(
            memory_mb = kept >> 20,
            places_without_contents = beside.len(),
            frames = windows.len(),
            recorded = frames,
            steps = program.steps.len(),
            "frame replay: the title's places in memory are held"
        );
        Ok(Player {
            costs: None,
            compares_reads: false,
            reader,
            program,
            ranges,
            beside,
            orders,
            windows,
            turns: Turns::default(),
            readers: Vec::new(),
            owed: HashMap::new(),
            waited: Duration::ZERO,
            by_the_card: memory::Patches::default(),
            fills: BTreeMap::new(),
            doing: BTreeMap::new(),
            thread: u16::MAX,
            skipped: BTreeMap::new(),
            scratch: vec![0; 512],
            newer: newer != 0,
            streamed: Known::new(),
            filled: BTreeSet::new(),
            over: BTreeSet::new(),
            placed: HashMap::new(),
            heaps: Vec::new(),
            waiting: memory::Pages::new(),
            landed: memory::Pages::new(),
            arriving: Vec::new(),
            begun: Vec::new(),
            needed: Vec::new(),
            open: BTreeSet::new(),
            never_reset: BTreeSet::new(),
            touched: BTreeSet::new(),
            photographed: None,
            textures_to: None,
        })
    }

    pub fn frames(&self) -> usize {
        self.windows.len()
    }

    pub fn skipped(&self) -> &BTreeMap<String, u64> {
        &self.skipped
    }

    pub fn read_pictures(on: bool) {
        WANTED.store(on, Relaxed);
    }

    pub fn count_calls(&mut self, on: bool) {
        self.costs = on.then(HashMap::new);
    }

    pub fn compare_reads(&mut self, on: bool) {
        self.compares_reads = on;
    }

    pub fn name_of(&self, step: usize) -> String {
        match self.program.steps.get(step).map(|step| step.what) {
            Some(Do::Call(method)) => method.name.to_owned(),
            Some(Do::Hook(hook)) => format!("{hook:?}"),
            None => String::new(),
        }
    }

    pub fn costs(&self) -> Vec<Cost> {
        self.costs_by(|(_, call)| call)
    }

    pub fn costs_by_phase(&self) -> Vec<Cost> {
        self.costs_by(|(phase, _)| phase.unwrap_or("no phase named"))
    }

    fn costs_by(&self, name: fn(OfCall) -> &'static str) -> Vec<Cost> {
        let mut sums: HashMap<&'static str, (u64, Duration)> = HashMap::new();
        for (&of, &(calls, time)) in self.costs.iter().flatten() {
            let sum = sums.entry(name(of)).or_default();
            *sum = (sum.0 + calls, sum.1 + time);
        }
        let mut costs: Vec<Cost> = sums.into_iter().map(|(name, (calls, time))| Cost { name, calls, time }).collect();
        costs.sort_by_key(|cost| std::cmp::Reverse(cost.time));
        costs
    }

    pub fn prepare(&mut self) -> Result<()> {
        REPLAYING.store(true, Relaxed);
        crate::pipeline::feed_watchdog_at(&raw const WATCHDOG as usize);
        let costs = self.costs.take();
        self.stand()?;
        self.frame_pages_handed_over()?;
        self.begun_again()?;
        self.costs = costs;
        if super::nothing_sent() {
            let [offered_mb, taken_mb] = touched::offered_and_taken_mb();
            let read_alone = touched::read_alone();
            tracing::info!(
                offered_mb,
                taken_mb,
                read_alone,
                "frame replay: the title's memory and the software card's, taken only where they are touched"
            );
        }
        memory::still_enough()
    }

    fn begun_again(&mut self) -> Result<()> {
        self.closed_but(&self.never_reset.clone());
        self.sky_from(self.begun.first().copied().unwrap_or_default());
        for n in self.begun.clone() {
            self.run(n);
        }
        notes::all_done();
        ensure!(crate::host::idle(), "the card did not end its work before the first frame");
        Ok(())
    }

    fn frame_pages_handed_over(&self) -> Result<()> {
        let told = || self.program.steps.iter().filter(|step| matches!(step.what, Do::Hook(Hook::HeapWritten)));
        if lasting::in_card::wanted()
            && let Some((at, len)) = told().find_map(|step| lasting::of_the_data(step.words[0], step.words[1], step.words[2]))
        {
            lasting::in_card::hand_over(at, len, &[], 0);
        }
        if image_heaps::in_card::wanted()
            && let Some((from, to)) = self.image_heaps()
        {
            image_heaps::in_card::replayed(from, to);
        }
        let pages = told().filter_map(|step| frame_pages::of_a_page(step.words[0], step.words[1], step.words[2]));
        if frame_pages::wanted()
            && let Some((from, to)) = pages.reduce(|all, page| (all.0.min(page.0), all.1.max(page.1)))
        {
            frame_pages::hand_over(from, to - from);
        }
        if frame_pages::some_in_card() || image_heaps::in_card::some_there() {
            self.copies_made(&copies::fed(&self.rows(COPIES, 0)?), true)?;
        }
        Ok(())
    }

    fn image_heaps(&self) -> Option<(usize, usize)> {
        const PIECE_GRAIN: usize = 128;
        let steps = &self.program.steps;
        let told = |n: usize| matches!(steps[n].what, Do::Hook(Hook::HeapWritten)).then(|| steps[n].words);
        let is_the_data = |[at, len, event, ..]: [u64; WORDS]| lasting::of_the_data(at, len, event).is_some();
        let data = (0..steps.len()).find(|&n| told(n).is_some_and(is_the_data))?;
        let of_the_job = (0..data).rev().filter(|&n| steps[n].thread == steps[data].thread).filter_map(told);
        let heaps: Vec<usize> = of_the_job.take(3).map(|words| words[0] as usize).collect();
        let [third, _, first] = heaps[..] else { return None };
        let ends = (0..steps.len()).filter_map(told).map(|[at, len, ..]| (at as usize, (at + len) as usize));
        let last = ends.filter(|&(at, end)| first <= at && end <= third).map(|(_, end)| end).max()?;
        Some((first, last.next_multiple_of(PIECE_GRAIN)))
    }

    fn made_device(&self) -> Result<()> {
        use crate::device::title_device::{DEVICE_LEVEL_INTERFACES, create};
        if self.newer {
            let mut out: This = std::ptr::null();
            let hr = create(std::ptr::null(), &0x20004, &DEVICE_LEVEL_INTERFACES[8], &mut out);
            ensure!(hr >= 0 && crate::device::title_device::newer(), "the device is not made: {hr:#x}");
        }
        Ok(())
    }

    fn facts(&self, a: u64) -> Result<Vec<u64>> {
        let chunk = self.reader.of(Kind::Facts).find(|c| c.a == a).with_context(|| format!("no fact {a}"))?;
        Ok(words(&self.reader.bytes(chunk)?))
    }

    fn missed(&mut self, name: impl Into<String>) {
        *self.skipped.entry(name.into()).or_default() += 1;
    }

    fn run(&mut self, n: usize) -> bool {
        let thread = self.program.steps[n].thread;
        if thread != self.thread {
            self.thread = thread;
            let doing = self.doing.get(&thread).copied().unwrap_or_default();
            crate::diag::card_time::name_guest_phase(doing.phase);
            notes::recorded_in(doing.phase);
            crate::host::arc::overlap::in_skinning(doing.skinning);
            crate::textures::events::unlocking(Some(doing.unlocking));
        }
        match self.program.steps[n].what {
            Do::Call(method) => self.called(n, method),
            Do::Hook(hook) => {
                let done = self.hooked(n, hook);
                if !done {
                    self.missed(format!("{hook:?}"));
                }
                done
            }
        }
    }

    fn called(&mut self, n: usize, method: &'static Method) -> bool {
        use crate::device::object::{DEVICE, FENCE, LIST};
        let step = &self.program.steps[n];
        let (thread, answer, [_, kind, _, _, flags, ..]) = (step.thread, step.answer, step.words);
        match (method.table, method.slot) {
            (LIST, slot) if hooks::takes_root_arguments(slot) => self.before_root_argument(thread),
            (FENCE, methods::FENCE_WAIT) => return self.waited_again(n),
            (DEVICE, methods::FRAME_WAIT) => {
                crate::submission::frame::replayed(kind as u32, answer as i32, flags as u32);
                return true;
            }
            _ => {}
        }
        let Some(mut words) = self.program.named_again(n) else {
            self.missed(method.name);
            return false;
        };
        if method.table == DEVICE {
            words[0] = crate::device::title_device::device() as u64;
        }
        for (at, arg) in method.args.iter().enumerate() {
            if *arg == Arg::Answer && words[at + 1] != 0 {
                words[at + 1] = self.scratch.as_mut_ptr() as u64;
            }
        }
        if method.table == LIST && hooks::takes_an_address(method.slot) {
            words[2] = frame_pages::as_given(words[2]);
        }
        let mut out = 0u64;
        if let Some((at, _)) = method.made() {
            words[at] = &raw mut out as u64;
        }
        let Some(slot) = methods::slot_of(method, crate::device::title_device::newer()) else {
            self.missed(method.name);
            return false;
        };
        room::give(self.program.rooms_of(n).map(|[at, _]| at));
        recorded::give(method.view_at().map(|_| answer));
        let function = unsafe { (*(words[0] as This)).table().add(slot).read() };
        let began = self.costs.is_some().then(Instant::now);
        let hr = unsafe { taps::call(function, method, &words) };
        if let (Some(began), Some(costs)) = (began, &mut self.costs) {
            let took = began.elapsed();
            let phase = self.doing.get(&thread).and_then(|doing| doing.phase);
            let cost = costs.entry((phase, method.name)).or_default();
            *cost = (cost.0 + 1, cost.1 + took);
        }
        recorded::give(None);
        if method.made().is_some() {
            if (hr as i32) < 0 || out == 0 {
                self.missed(method.name);
                return false;
            }
            self.program.lives(n, out);
        }
        if let Some(list) = self.program.list(n) {
            match method.slot {
                methods::CLOSE if method.table == LIST => drop(self.open.remove(&list)),
                _ => drop(self.open.insert(list)),
            }
        }
        #[cfg(test)]
        if (method.table, method.slot) == (DEVICE, methods::PLACED_VIEW) {
            crate::textures::events::recorded::read_by_now();
        }
        true
    }

    pub fn frame(&mut self, n: usize) -> Result<Played> {
        let window = self.windows.get(n).cloned().context("no such frame in the recording")?;
        memory::still_enough()?;
        let frame = n as u64 + 1;
        self.window_begun(frame)?;
        self.sky_from(window.start);
        drop(pictures());
        if self.compares_reads {
            let [from, to] = [n, n + 1].map(|n| self.program.seen_at(self.orders[n]));
            let told = reads::Told {
                window: from..to,
                readers: std::mem::take(&mut self.readers),
                by_the_card: self.by_the_card.pages(),
                memory: self.ranges.iter().map(|&(from, to)| from..to).collect(),
            };
            reads::begun(self.program.seen.clone(), told);
        }
        since_the_last();
        self.waited = Duration::ZERO;
        let began = Instant::now();
        let mut calls = 0;
        for step in window {
            self.owed_before(step);
            self.turns.before(step);
            reads::at_step(step);
            calls += u64::from(self.run(step));
        }
        let cpu = began.elapsed().saturating_sub(self.turns.taken() + self.waited);
        notes::all_done();
        ensure!(crate::host::idle(), "the card did not end the frame");
        let (whole, card) = (began.elapsed(), since_the_last().filter(|_| !super::nothing_sent()));
        let reads = self.compares_reads.then(reads::ended).flatten();
        self.turns.at_the_end();
        let (mut played, mut planes) = (pictures(), BTreeMap::new());
        for chunk in self.reader.of(Kind::Shown).filter(|chunk| chunk.b == frame && WANTED.load(Relaxed)) {
            let recorded = Picture::read(&self.reader.bytes(chunk)?).context("a picture is damaged")?;
            planes.insert(chunk.a, Plane { number: chunk.a, recorded, played: played.remove(&chunk.a) });
        }
        let slots = self.window_ended(frame)?;
        if frame_pages::watching() || lasting::in_card::watching() || image_heaps::in_card::watching() {
            crate::memory::fed_heap::line(1.0);
            crate::memory::shadow::object_pages_line();
        }
        Ok(Played { frame, calls, cpu, card, whole, planes: planes.into_values().collect(), slots, reads })
    }
}

fn released(object: This) {
    type Release = extern "system" fn(This) -> u32;
    let release = unsafe { std::mem::transmute::<*const (), Release>((*object).table().add(2).read()) };
    release(object);
}

const _: () = assert!(WORDS > 6);
