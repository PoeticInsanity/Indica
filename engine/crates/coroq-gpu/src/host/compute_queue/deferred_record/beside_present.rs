// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicU8, AtomicU64};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::S_OK;
use windows::Win32::Graphics::Direct3D12::ID3D12PipelineState;
use windows::core::{HRESULT, Interface};

use crate::diag::turns::{self, Turns};
use crate::host::vendor_profile;
use crate::presentation::framegen;

const SWITCH: &str = "COROQ_PSO_BIND_BESIDE_PRESENT";
const OLD: u64 = 10;
const OLD_AT_MOST: u64 = 14;
const GONE: u64 = 21;
const NEVER_GONE: u64 = u64::MAX;
const FRAMES_A_PACE: u32 = 32;
const PRESENT_WAITS: Duration = Duration::from_millis(1);
const BIND_WAITS: Duration = Duration::from_millis(2);
const SAID_EVERY: Duration = Duration::from_secs(60);

const SLOT_BITS: u32 = 18;
const NAME_BITS: u32 = 26;
const WHEN_BITS: u32 = u64::BITS - NAME_BITS;
const NAME: u64 = !((1 << WHEN_BITS) - 1);
const EARLIER: u64 = 1 << (WHEN_BITS - 1);
const WHEN: u64 = EARLIER - 1;

const PRESENT: u64 = 1;
const PRESENTS_IN: u64 = 0xffff;
const BIND: u64 = 1 << 16;
const BINDS_IN: u64 = 0xffff << 16;
const SERIES_AT: u32 = 32;

static TURNS: Turns = Turns::of(SWITCH);
static ASKED: OnceLock<Way> = OnceLock::new();
static STAMPS: Stamps = Stamps::new();
static HOLD: Hold = Hold::new();
static WAY: AtomicU8 = AtomicU8::new(Way::Nothing as u8);
static PRESENTED: AtomicU64 = AtomicU64::new(0);
static UNSEEN: AtomicU64 = AtomicU64::new(0);
static EDGE: AtomicU64 = AtomicU64::new(OLD);
static ANOTHERS: AtomicU64 = AtomicU64::new(0);
static BINDS: Side = Side::new();
static PRESENTS: Side = Side::new();
static COUNTED: Counted = Counted::new();
static PROGRAMS: LazyLock<RwLock<Programs>> = LazyLock::new(RwLock::default);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Way {
    Nothing,
    Counts,
    Keeps,
    Wide,
}

impl Way {
    fn keeps(self) -> bool {
        matches!(self, Way::Keeps | Way::Wide)
    }
}

fn parse(value: Option<&str>, nvidia: bool) -> Way {
    match value.map(str::trim) {
        Some("1") if nvidia => Way::Keeps,
        Some("wide") if nvidia => Way::Wide,
        Some("count") if nvidia => Way::Counts,
        _ => Way::Nothing,
    }
}

fn asked() -> Way {
    *ASKED.get_or_init(|| {
        let asked = parse(std::env::var(SWITCH).ok().as_deref(), vendor_profile::vendor() == vendor_profile::NVIDIA);
        let apart = |which: String| {
            format!(
                "a bind {which} keeps apart from our swap chain's Present ({OLD} becomes {OLD_AT_MOST} at most where the title's \
                 images take as many presents); a Present holds binds for {} ms at most and waits {} ms at most for them, then \
                 each goes on beside the other; nothing is kept apart while XeSS, Streamline or AMD's own swap chain presents",
                BIND_WAITS.as_millis(),
                PRESENT_WAITS.as_millis(),
            )
        };
        tracing::info!(
            on = asked.keeps(),
            "pipelines: {} ({SWITCH}: 1 keeps them apart up to {} presents after the last bind, wide later too, count only \
             counts, all on an NVIDIA card alone; off unless asked)",
            match asked {
                Way::Nothing => "a pipeline may be bound while Present runs, whenever its last bind was".to_owned(),
                Way::Counts => "binds are counted by the presents since the pipeline's last one, nothing is kept apart".to_owned(),
                Way::Keeps => apart(format!(
                    "{OLD} to {} presents after the pipeline's last one, or less than {GONE} after it was made,",
                    GONE - 1
                )),
                Way::Wide => apart(format!("{OLD} presents or more after the pipeline's last one, or its first one,")),
            },
            GONE - 1,
        );
        asked
    })
}

#[inline]
pub(super) fn bind<R>(key: usize, set: impl FnOnce() -> R) -> R {
    let way = WAY.load(Relaxed);
    if way == Way::Nothing as u8 {
        return set();
    }
    let before = PRESENTED.load(Relaxed);
    let age = STAMPS.age(key, before, UNSEEN.load(Relaxed));
    let held = if way == Way::Counts as u8 {
        count(key, age, before);
        None
    } else {
        let gone = if way == Way::Wide as u8 { NEVER_GONE } else { GONE };
        age.in_reach(EDGE.load(Relaxed), gone).then(|| HOLD.binds(BIND_WAITS, &BINDS))
    };
    let result = set();
    let after = PRESENTED.load(Relaxed);
    STAMPS.mark(key, after, after > before + 1);
    drop(held);
    result
}

#[cold]
#[inline(never)]
fn count(key: usize, age: Age, presented: u64) {
    let shares = PROGRAMS.read().unwrap_or_else(|e| e.into_inner()).bound(key, presented, UNSEEN.load(Relaxed));
    COUNTED.note(age, EDGE.load(Relaxed), shares);
}

pub(super) fn born(key: usize) {
    STAMPS.mark(key, PRESENTED.load(Relaxed), true);
    if ASKED.get() == Some(&Way::Counts) {
        PROGRAMS.write().unwrap_or_else(|e| e.into_inner()).of.remove(&key);
    }
}

pub(crate) fn made_of(pso: &ID3D12PipelineState, programs: impl FnOnce() -> Vec<[u8; 32]>) {
    if asked() == Way::Counts {
        let programs = programs();
        PROGRAMS.write().unwrap_or_else(|e| e.into_inner()).made_of(pso.as_raw() as usize, programs);
    }
}

pub(crate) fn present(call: impl FnOnce() -> HRESULT) -> HRESULT {
    let asked = asked();
    if asked == Way::Nothing {
        return call();
    }
    let ours = !framegen::another_presents();
    let way = if ours && (asked == Way::Counts || TURNS.on()) { asked } else { Way::Nothing };
    WAY.store(way as u8, Relaxed);
    let held = way.keeps().then(|| HOLD.presents(PRESENT_WAITS, &PRESENTS));
    let result = call();
    let presented = PRESENTED.fetch_add(1, Relaxed) + 1;
    drop(held);
    if way == Way::Nothing || result != S_OK {
        UNSEEN.store(presented, Relaxed);
    }
    ANOTHERS.fetch_add(u64::from(!ours), Relaxed);
    after(asked, presented);
    result
}

struct Since {
    line: Option<(Instant, u32)>,
    pace: (u32, u64),
}

fn after(asked: Way, presented: u64) {
    static SINCE: Mutex<Since> = Mutex::new(Since { line: None, pace: (0, 0) });
    let frame = turns::frame();
    let mut since = SINCE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(edge) = edge_for(&mut since.pace, frame, presented) {
        EDGE.store(edge, Relaxed);
    }
    let (from, first) = *since.line.get_or_insert_with(|| (Instant::now(), frame));
    if from.elapsed() < SAID_EVERY {
        return;
    }
    since.line = Some((Instant::now(), frame));
    drop(since);
    let (edge, anothers) = (EDGE.load(Relaxed), ANOTHERS.swap(0, Relaxed));
    if asked == Way::Counts {
        tracing::info!("{}", COUNTED.said(frame.wrapping_sub(first), edge, anothers));
    } else {
        tracing::info!("{}", said(asked, BINDS.take(), PRESENTS.take(), edge, anothers));
    }
}

fn edge_for(pace: &mut (u32, u64), frame: u32, presented: u64) -> Option<u64> {
    let frames = frame.wrapping_sub(pace.0);
    if frames < FRAMES_A_PACE {
        return None;
    }
    let frames = u64::from(frames);
    let each = (presented.saturating_sub(pace.1) + frames / 2) / frames;
    *pace = (frame, presented);
    Some((each + 2).clamp(OLD, OLD_AT_MOST))
}

fn said(way: Way, binds: Told, presents: Told, edge: u64, anothers: u64) -> String {
    let until = if way == Way::Wide { "any number".to_owned() } else { (GONE - 1).to_string() };
    format!(
        "pipelines: binds and Present kept apart since the last line, now from {edge} presents without a bind to {until}: {} \
         binds asked for the hold, {} waited for a Present, {}, and {} went on beside one; {} presents, {} waited for a bind, \
         {}, and left {} binds running beside them; {anothers} presents through the swap chain of XeSS, Streamline or AMD, \
         nothing kept apart ({SWITCH})",
        binds.asked,
        binds.waits,
        binds.times(),
        binds.beside,
        presents.asked,
        presents.waits,
        presents.times(),
        presents.beside,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Age {
    Unknown,
    AtLeast(u64),
    Of(u64),
}

impl Age {
    fn in_reach(self, edge: u64, gone: u64) -> bool {
        match self {
            Age::Unknown => true,
            Age::AtLeast(presents) => presents < gone,
            Age::Of(presents) => (edge..gone).contains(&presents),
        }
    }
}

#[derive(Default)]
struct Programs {
    dates: HashMap<[u8; 32], Arc<AtomicU64>>,
    of: HashMap<usize, Vec<Arc<AtomicU64>>>,
}

impl Programs {
    fn made_of(&mut self, key: usize, programs: Vec<[u8; 32]>) {
        let dates = programs.into_iter().map(|program| self.dates.entry(program).or_default().clone()).collect();
        self.of.insert(key, dates);
    }

    fn bound(&self, key: usize, presented: u64, unseen: u64) -> Option<bool> {
        let now = presented + 1;
        let lately = |date: &Arc<AtomicU64>| {
            let at = date.swap(now, Relaxed);
            at > unseen && (OLD..GONE).contains(&now.saturating_sub(at))
        };
        self.of.get(&key).map(|dates| dates.iter().fold(false, |any, date| lately(date) | any))
    }
}

struct Counted([AtomicU64; 11]);

impl Counted {
    const fn new() -> Counted {
        Counted([const { AtomicU64::new(0) }; 11])
    }

    fn note(&self, age: Age, edge: u64, shares: Option<bool>) {
        let of = match age {
            Age::Of(0..=1) => 0,
            Age::Of(2..=9) => 1,
            Age::Of(10..GONE) => 2,
            Age::Of(_) => 3,
            Age::AtLeast(0..GONE) => 4,
            Age::AtLeast(_) => 5,
            Age::Unknown => 6,
        };
        let beyond = of == 3 || of == 5;
        let too = [
            age.in_reach(edge, GONE),
            age.in_reach(edge, NEVER_GONE),
            beyond && shares == Some(true),
            beyond && shares.is_none(),
        ];
        self.0[of].fetch_add(1, Relaxed);
        self.0[7..].iter().zip(too).filter(|&(_, too)| too).for_each(|(count, _)| {
            count.fetch_add(1, Relaxed);
        });
    }

    fn said(&self, frames: u32, edge: u64, anothers: u64) -> String {
        let counts = self.0.each_ref().map(|count| count.swap(0, Relaxed));
        let last = GONE - 1;
        let [_, _, late, gone, first, first_gone, unknown, _, _, shares, untold] = counts;
        let whole = format!(
            "{late} after {OLD} to {last}, {gone} beyond {last}, {first} first ones up to {last}, {first_gone} first ones beyond \
             {last}, {unknown} not known, {shares} beyond {last} with a shader lately bound by another pipeline, {untold} beyond \
             {last} with shaders not told"
        );
        let [at_once, soon, late, gone, first, first_gone, unknown, held, held_wide, shares, untold] =
            counts.map(|count| count as f64 / f64::from(frames.max(1)));
        format!(
            "pipelines: binds for each of the title's {frames} images since the last line, by the presents since the pipeline's \
             last one: {at_once:.1} after 0 or 1, {soon:.1} after 2 to 9, {late:.2} after 10 to {last}, {gone:.2} beyond \
             {last}; the first since it was made, or the next after one that lasted: {first:.2} up to {last}, {first_gone:.2} \
             beyond {last}; {unknown:.2} not known, as another pipeline took its place in the table or none was counted before; \
             beyond {last} in all {:.2}, of which {shares:.2} with a shader last bound {OLD} to {last} presents before by another \
             pipeline and {untold:.2} of a pipeline whose shaders are not told; {held:.2} of them all would take the hold with 1 \
             and {held_wide:.2} with wide, now from {edge} presents; in whole numbers for all these images: {whole}; {anothers} \
             presents through the swap chain of XeSS, Streamline or AMD, no bind counted; binds that our own passes make directly \
             are not in it ({SWITCH}=count: nothing kept apart)",
            gone + first_gone,
        )
    }
}

struct Stamps([AtomicU64; 1 << SLOT_BITS]);

impl Stamps {
    const fn new() -> Stamps {
        Stamps([const { AtomicU64::new(0) }; 1 << SLOT_BITS])
    }

    fn of(&self, key: usize) -> (&AtomicU64, u64) {
        let mixed = (key as u64 >> 3).wrapping_mul(0x9E37_79B9_7F4A_7C15) & ((1 << (SLOT_BITS + NAME_BITS)) - 1);
        (&self.0[(mixed >> NAME_BITS) as usize], mixed << WHEN_BITS)
    }

    fn age(&self, key: usize, presented: u64, unseen: u64) -> Age {
        let (stamp, name) = self.of(key);
        let seen = stamp.load(Acquire);
        let at = seen & WHEN;
        if (seen & NAME) != name || at <= unseen {
            return Age::Unknown;
        }
        let presents = (presented + 1).saturating_sub(at);
        if (seen & EARLIER) != 0 { Age::AtLeast(presents) } else { Age::Of(presents) }
    }

    fn mark(&self, key: usize, presented: u64, earlier: bool) {
        let (stamp, name) = self.of(key);
        let now = name | (u64::from(earlier) * EARLIER) | ((presented + 1) & WHEN);
        if stamp.load(Relaxed) != now {
            stamp.store(now, Release);
        }
    }
}

struct Hold {
    state: AtomicU64,
    since: AtomicU64,
}

#[must_use]
struct Inside<'a> {
    hold: &'a Hold,
    series: u64,
}

#[must_use]
struct Presenting<'a>(&'a Hold);

impl Hold {
    const fn new() -> Hold {
        Hold { state: AtomicU64::new(0), since: AtomicU64::new(0) }
    }

    fn binds(&self, within: Duration, told: &Side) -> Option<Inside<'_>> {
        let mut wait = Wait::of(within);
        loop {
            let now = self.state.load(Acquire);
            if now & PRESENTS_IN == 0 {
                if self.state.compare_exchange_weak(now, now + BIND, Acquire, Relaxed).is_ok() {
                    told.note(&wait, 0);
                    return Some(Inside { hold: self, series: now >> SERIES_AT });
                }
            } else if clock().saturating_sub(self.since.load(Relaxed)) >= nanos(within) || !wait.goes_on(true) {
                told.note(&wait, 1);
                return None;
            }
        }
    }

    fn presents(&self, within: Duration, told: &Side) -> Presenting<'_> {
        self.since.store(clock(), Relaxed);
        self.state.fetch_add(PRESENT, AcqRel);
        let mut wait = Wait::of(within);
        let mut beside = 0;
        loop {
            let now = self.state.load(Acquire);
            let inside = (now & BINDS_IN) / BIND;
            if inside == 0 {
                break;
            }
            if !wait.goes_on(false) {
                let next = (now & !BINDS_IN).wrapping_add(1 << SERIES_AT);
                if self.state.compare_exchange(now, next, AcqRel, Relaxed).is_ok() {
                    beside = inside;
                    break;
                }
            }
        }
        told.note(&wait, beside);
        Presenting(self)
    }
}

impl Drop for Inside<'_> {
    fn drop(&mut self) {
        let leaves = |now: u64| (now >> SERIES_AT == self.series).then(|| now - BIND);
        let _ = self.hold.state.fetch_update(Release, Relaxed, leaves);
    }
}

impl Drop for Presenting<'_> {
    fn drop(&mut self) {
        self.0.state.fetch_sub(PRESENT, Release);
    }
}

fn clock() -> u64 {
    static FIRST: OnceLock<Instant> = OnceLock::new();
    nanos(FIRST.get_or_init(Instant::now).elapsed())
}

fn nanos(of: Duration) -> u64 {
    of.as_nanos() as u64
}

struct Wait {
    within: Duration,
    from: Option<Instant>,
    looks: u32,
}

impl Wait {
    const LOOKS_BEFORE_OTHERS_RUN: u32 = 64;

    fn of(within: Duration) -> Wait {
        Wait { within, from: None, looks: 0 }
    }

    fn goes_on(&mut self, lets_others_run: bool) -> bool {
        let from = *self.from.get_or_insert_with(Instant::now);
        self.looks += 1;
        if lets_others_run && self.looks > Self::LOOKS_BEFORE_OTHERS_RUN {
            std::thread::yield_now();
        } else {
            (0..16).for_each(|_| std::hint::spin_loop());
        }
        from.elapsed() < self.within
    }
}

struct Side {
    asked: AtomicU64,
    waits: AtomicU64,
    waited: AtomicU64,
    longest: AtomicU64,
    beside: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Told {
    asked: u64,
    waits: u64,
    waited: u64,
    longest: u64,
    beside: u64,
}

impl Side {
    const fn new() -> Side {
        Side {
            asked: AtomicU64::new(0),
            waits: AtomicU64::new(0),
            waited: AtomicU64::new(0),
            longest: AtomicU64::new(0),
            beside: AtomicU64::new(0),
        }
    }

    fn note(&self, wait: &Wait, beside: u64) {
        self.asked.fetch_add(1, Relaxed);
        if let Some(from) = wait.from {
            let took = nanos(from.elapsed());
            self.waits.fetch_add(1, Relaxed);
            self.waited.fetch_add(took, Relaxed);
            self.longest.fetch_max(took, Relaxed);
        }
        if beside > 0 {
            self.beside.fetch_add(beside, Relaxed);
        }
    }

    fn take(&self) -> Told {
        let [asked, waits, waited, longest, beside] =
            [&self.asked, &self.waits, &self.waited, &self.longest, &self.beside].map(|count| count.swap(0, Relaxed));
        Told { asked, waits, waited, longest, beside }
    }
}

impl Told {
    fn times(self) -> String {
        let ms = |nanos: u64| nanos as f64 / 1e6;
        format!("{:.2} ms in all and {:.2} ms at most", ms(self.waited), ms(self.longest))
    }
}

#[cfg(test)]
mod tests;
