// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{AHEAD, AVAILABLE, MAKING, Pending, QUEUE, WAITING, recent, skip};
use crate::diag::turns::Turns;
use crate::pipeline::manifest::format::key_bytes;
use crate::pipeline::manifest::{DISPATCHED_FILE, DRAWN_FILE, play};
use crate::pipeline::offline;

const SWITCH: &str = "COROQ_NEEDED_FIRST";
const THREADS: &str = "COROQ_NEEDED_BEHIND";
const LATEST_HERE: usize = 2_500;
const MOST_MET: usize = 2_500;
const NOT_LATER: u64 = u64::MAX;
const UNKNOWN: u32 = u32::MAX - 1;

fn most_met(value: Option<&str>) -> Option<usize> {
    match value?.trim().parse::<usize>().ok()? {
        0 => None,
        1 => Some(MOST_MET),
        n => Some(n),
    }
}

fn asked() -> Option<usize> {
    static ASKED: OnceLock<Option<usize>> = OnceLock::new();
    *ASKED.get_or_init(|| most_met(std::env::var(SWITCH).ok().as_deref()))
}

pub(in crate::pipeline) fn on() -> bool {
    asked().is_some()
}

fn keys(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|key| key_bytes(key).is_some())
}

#[derive(Debug, Default)]
pub(in crate::pipeline) struct Needed {
    places: HashMap<String, u32>,
    here: u32,
    first: u32,
}

impl Needed {
    pub(in crate::pipeline) fn of(dir: &Path, known: &play::Known) -> Needed {
        let mut others: Vec<_> = dir
            .parent()
            .and_then(|parent| parent.read_dir().ok())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path != dir)
            .collect();
        others.sort();
        let read = |file: std::path::PathBuf| crate::pipeline::read_key_file(file).unwrap_or_default();
        let of_each = |name: &str| {
            let folders = std::iter::once(dir).chain(others.iter().map(|other| other.as_path()));
            folders.map(|folder| read(folder.join(name)) + "\n").collect::<String>()
        };
        Self::ordered(
            &(read(dir.join(recent::FILE)) + "\n" + &of_each(DRAWN_FILE)),
            &of_each(DISPATCHED_FILE),
            known,
            asked().unwrap_or(MOST_MET),
        )
    }

    fn ordered(drawn: &str, dispatched: &str, known: &play::Known, most: usize) -> Needed {
        let mut needed = Needed::default();
        let often = |key: &&str| !known.seldom_hit.contains(*key);
        let mut own = keys(drawn);
        while needed.places.len() < LATEST_HERE
            && let Some(key) = own.next()
        {
            needed.add(key);
        }
        keys(dispatched).filter(often).for_each(|key| needed.add(key));
        needed.here = needed.len();
        known.most_met().filter(often).take(most).for_each(|key| needed.add(key));
        known.dispatched().for_each(|key| needed.add(key));
        needed.first = needed.len();
        keys(dispatched).chain(own).for_each(|key| needed.add(key));
        known.most_met().for_each(|key| needed.add(key));
        needed
    }

    fn len(&self) -> u32 {
        u32::try_from(self.places.len()).unwrap_or(UNKNOWN)
    }

    fn add(&mut self, key: &str) {
        let next = self.len();
        self.places.entry(key.to_owned()).or_insert(next);
    }

    fn place(&self, key: &str) -> u32 {
        self.places.get(key).copied().unwrap_or(UNKNOWN)
    }

    pub(in crate::pipeline) fn block(&self, key: &str) -> Option<u8> {
        let place = self.place(key);
        (place < self.first).then(|| u8::from(place >= self.here))
    }

    pub(in crate::pipeline) fn counts(&self) -> [u32; 2] {
        [self.here, self.first - self.here]
    }

    pub(in crate::pipeline) fn sort<T>(&self, items: &mut [T], key: impl Fn(&T) -> &str) {
        items.sort_by_cached_key(|item| self.place(key(item)));
    }
}

pub(super) fn in_play() -> Option<&'static Needed> {
    static IN_PLAY: OnceLock<Option<Needed>> = OnceLock::new();
    IN_PLAY
        .get_or_init(|| {
            asked()?;
            let (dir, known) = (crate::pipeline::blobs::dir()?, play::in_play()?);
            let began = Instant::now();
            let needed = Needed::of(dir, known);
            let [here, met] = needed.counts();
            tracing::info!(
                here,
                met,
                known = needed.len(),
                behind = threads(),
                ms = began.elapsed().as_millis() as u64,
                "pipelines: the start waits for those this PC met last and the others most often met; the rest that this \
                 version never made is made behind the game, a draw's own always first ({SWITCH}=1, or the number of the \
                 most often met; {THREADS}: how many are made behind at once)"
            );
            Some(needed)
        })
        .as_ref()
}

fn passed() -> bool {
    on() && skip::asked()
}

fn lead(p: &Pending) -> &str {
    p.base.as_deref().map_or(&p.key, |base| &base.key)
}

fn made_before(p: &Pending) -> bool {
    p.live || p.warmed.load(Ordering::Relaxed) || offline::made_before(&p.key)
}

fn waited_for(first: bool, passed: impl FnOnce() -> bool, world_shown: impl FnOnce() -> bool) -> bool {
    first && !passed() && !world_shown()
}

const MISSED: u64 = 0;

fn at(created_in_play: bool, place: u32) -> u64 {
    (if created_in_play { 1 } else { 2 }) << 32 | u64::from(place)
}

fn not_made_before(p: &Pending) -> Option<u32> {
    let needed = in_play()?;
    let to_make = !p.shaders.is_empty()
        && !made_before(p)
        && crate::pipeline::skipped_shader(&p.shaders).is_none()
        && super::workers();
    to_make.then(|| needed.place(lead(p)))
}

fn goes_later(p: &Pending) -> Option<u32> {
    let needed = in_play()?;
    let first = needed.place(lead(p)) < needed.first;
    if waited_for(first, passed, crate::diag::capture::world_shown) { None } else { not_made_before(p) }
}

pub(super) fn later(p: &Arc<Pending>) -> bool {
    goes_later(p).map(|place| put(p, place)).is_some()
}

pub(super) fn slow_one_later(p: &Arc<Pending>) -> bool {
    let Some(place) = goes_later(p) else { return false };
    if p.computes() {
        put(p, place);
    } else if p.base.is_some() || !super::drawn::knows(&p.key) {
        if p.asked.compare_exchange(u64::MAX, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            p.kept_drawn.store(true, Ordering::Relaxed);
        }
        put(p, place);
    }
    true
}

pub(super) fn made_and_let_go(p: &Arc<Pending>) {
    if let Some(place) = not_made_before(p) {
        put(p, place);
    }
}

fn put(p: &Arc<Pending>, place: u32) {
    let at = at(super::background::phases_were_built(), place);
    if QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push_later(p, at) {
        PUT.fetch_add(1, Ordering::Relaxed);
        AVAILABLE.notify_one();
    }
}

pub(super) fn created(p: &Arc<Pending>) {
    let was = p.later.load(Ordering::Relaxed);
    if was == NOT_LATER || was < at(false, 0) || !super::background::phases_were_built() {
        return;
    }
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).bring_forward(p, was - at(false, 0) + at(true, 0));
}

pub(super) fn does_without(p: &Arc<Pending>) -> bool {
    if !is_later(p) || !p.shades_hits() {
        return false;
    }
    match p.queue_state.load(Ordering::Relaxed) {
        MAKING => {}
        AHEAD if p.later.load(Ordering::Relaxed) == MISSED => {}
        AHEAD => {
            QUEUE.lock().unwrap_or_else(|e| e.into_inner()).bring_forward(p, MISSED);
            AVAILABLE.notify_one();
        }
        _ => return false,
    }
    WITHOUT.fetch_add(1, Ordering::Relaxed);
    true
}

pub(super) fn is_later(p: &Pending) -> bool {
    p.later.load(Ordering::Relaxed) != NOT_LATER
}

pub(super) const fn not_later() -> AtomicU64 {
    AtomicU64::new(NOT_LATER)
}

pub(super) fn leave_the_rest() -> bool {
    let Some(needed) = in_play().filter(|_| passed()) else { return false };
    let line = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).waited_for();
    let (ready, rest): (Vec<_>, Vec<_>) = line.into_iter().partition(|p| made_before(p));
    let mut left = 0u64;
    if !rest.is_empty() {
        let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        left = rest.iter().map(|p| u64::from(queue.leave(p, at(false, needed.place(lead(p)))))).sum();
        WAITING.fetch_sub(left, Ordering::Relaxed);
    }
    if left > 0 {
        PUT.fetch_add(left, Ordering::Relaxed);
        tracing::info!(
            left,
            still_loaded = ready.len(),
            "pipelines: the player goes on without waiting for the rest: those this version never made are made behind the game"
        );
    }
    ready.is_empty()
}

const FEW_PROCESSORS: usize = 12;

static TURNS: Turns = Turns::of(THREADS);

fn by_processors(logical: usize) -> usize {
    (logical / 8).clamp(1, 4)
}

fn threads() -> usize {
    static THREADS_BEHIND: OnceLock<usize> = OnceLock::new();
    *THREADS_BEHIND.get_or_init(|| {
        let asked = std::env::var(THREADS).ok().and_then(|v| v.trim().parse::<usize>().ok());
        asked.map_or_else(|| by_processors(super::logical()), |n| n.min(super::logical()))
    })
}

pub(super) fn at_once(first: u64) -> usize {
    let (missed, world_shown) = (first == MISSED, crate::diag::capture::world_shown());
    if world_shown && !missed && !TURNS.on() {
        return 0;
    }
    limit(
        threads(),
        missed,
        [super::render_phases_ready(), world_shown],
        super::logical() <= FEW_PROCESSORS,
        crate::platform::compat::active(),
        super::ahead::at_once,
    )
}

fn limit(
    threads: usize,
    missed: bool,
    phases_built_and_world_shown: [bool; 2],
    few_processors: bool,
    compat: bool,
    quarter: impl FnOnce() -> usize,
) -> usize {
    let at_once = match phases_built_and_world_shown.into() {
        _ if missed => quarter().max(threads),
        (false, _) => 0,
        (true, false) if few_processors || threads == 0 => 0,
        (true, false) => quarter().max(threads),
        (true, true) => threads,
    };
    if compat { at_once.min(2) } else { at_once }
}

static PUT: AtomicU64 = AtomicU64::new(0);
static WITHOUT: AtomicU64 = AtomicU64::new(0);
static MADE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn made(p: &Pending, took: Duration) {
    if is_later(p) {
        MADE[0].fetch_add(1, Ordering::Relaxed);
        MADE[1].fetch_add(u64::try_from(took.as_millis()).unwrap_or(u64::MAX), Ordering::Relaxed);
    }
}

pub(super) fn line() {
    static SAID: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let [made, made_ms] = MADE.each_ref().map(|n| n.load(Ordering::Relaxed));
    let put = PUT.load(Ordering::Relaxed);
    if put == 0 {
        return;
    }
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.is_some_and(|(at, last)| last == made || at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        *said = Some((Instant::now(), made));
    }
    let left = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).left_later();
    tracing::info!(
        "pipelines behind the game: {put} put there, {made} made by the workers in {:.1} s of their time, {left} left, {} \
         at once; {} dispatches that shade what the rays hit went on without theirs (every 30 s at most when it changes)",
        made_ms as f64 / 1e3,
        at_once(at(true, 0)),
        WITHOUT.load(Ordering::Relaxed)
    );
}

#[cfg(test)]
mod tests;
