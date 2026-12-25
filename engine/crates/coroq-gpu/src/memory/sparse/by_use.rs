// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use super::gives_way::{self, AT_ONCE, PASS_MS};
use super::to_card::{self, Held};
use super::{Class, Registry, registry};
use crate::host::Host;
use crate::memory::heaps::{Tiles, geometry_off_card, geometry_on_card, geometry_where_some_left};
use crate::memory::host_pools::geometry_in_pc;
use crate::memory::streamed::card_pieces;
use crate::submission::frame;

const COUNTED: u64 = 8;
const IN_A_ROW: u32 = 5;
const WORTH: u64 = 64 << 10;
const LINE_EVERY: Duration = Duration::from_secs(5);
const FULL_MS: u64 = 250;
const PLACES_MS: u64 = 500;
const NAMES_AT_ONCE: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Nothing,
    Count,
    Sort,
    SortKeepingRays,
}

impl Asked {
    fn of(value: Option<&str>) -> Asked {
        match value.map(str::trim) {
            Some("count") => Asked::Count,
            Some("1") => Asked::Sort,
            Some("rays") => Asked::SortKeepingRays,
            _ => Asked::Nothing,
        }
    }

    fn now() -> Asked {
        static ASKED: OnceLock<Asked> = OnceLock::new();
        *ASKED.get_or_init(|| {
            let asked = Asked::of(std::env::var("COROQ_GEOMETRY_BY_USE").ok().as_deref());
            tracing::info!(
                "reserved buffers: on a card with no room for all the streamed geometry {} (COROQ_GEOMETRY_BY_USE: 0 or \
                 unset neither, count counts what the title's draws name, one picture in {COUNTED}, with a line every {} \
                 s, 1 also sorts by it, rays the same but what live ray tracing structures hold does not leave the card); \
                 a sort moves {} MB at most at once, {PASS_MS} ms and two pictures apart",
                match asked {
                    Asked::Nothing => "each block stays where it landed",
                    Asked::Count => "each block stays where it landed, and what the draws name of it is counted",
                    Asked::Sort => "the blocks the draws name the most take the places of those they name the least",
                    Asked::SortKeepingRays => "the blocks the draws name the most take the places of the others, but rays'",
                },
                LINE_EVERY.as_secs(),
                AT_ONCE >> 20
            );
            asked
        })
    }
}

fn counts() -> bool {
    Asked::now() != Asked::Nothing
}

pub(crate) fn sorts() -> bool {
    matches!(Asked::now(), Asked::Sort | Asked::SortKeepingRays)
}

static KEEPS_OFF: AtomicBool = AtomicBool::new(false);

pub(crate) fn keeps_off() -> bool {
    KEEPS_OFF.load(Relaxed)
}

#[derive(Clone, Copy, Default, Debug)]
struct Used {
    usual: u64,
    in_a_row: u32,
    in_pc: bool,
    stays: bool,
}

impl Used {
    fn sees(&mut self, named: u64) {
        self.in_a_row = if named > 0 { self.in_a_row.saturating_add(1) } else { 0 };
        self.usual = if named > self.usual {
            self.usual + (named - self.usual).div_ceil(4)
        } else {
            self.usual - (self.usual - named).div_ceil(16)
        };
    }

    fn may_come(&self) -> bool {
        self.in_pc && self.in_a_row >= IN_A_ROW && self.usual > WORTH
    }

    fn may_leave(&self) -> bool {
        !self.in_pc && !self.stays
    }
}

type Key = (u64, u32);

#[derive(Clone, Copy, Debug)]
struct Block {
    key: Key,
    at: u64,
    bytes: u64,
    in_pc: bool,
    used: Used,
}

fn blocks(r: &Registry) -> Vec<Block> {
    let entries = r.buffers.iter().filter(|(_, e)| e.class == Class::Geometry && !e.dead);
    let named = entries.filter_map(|(&id, e)| Some((id, e, e.named_from?)));
    named
        .flat_map(|(id, e, from)| {
            e.chunks.iter().filter(|(_, k)| k.users > 0).map(move |(&chunk, k)| Block {
                key: (id, chunk),
                at: from + u64::from(chunk) * e.chunk,
                bytes: e.chunk,
                in_pc: k.tiles.in_pc(),
                used: Used::default(),
            })
        })
        .collect()
}

struct Exchange {
    come: Vec<usize>,
    leave: Vec<usize>,
    waits: u64,
}

fn exchange(blocks: &[Block]) -> Exchange {
    let of = |side: fn(&Used) -> bool| (0..blocks.len()).filter(|&n| side(&blocks[n].used)).collect::<Vec<_>>();
    let (mut come, mut leave) = (of(Used::may_come), of(Used::may_leave));
    let usual = |n: usize| blocks[n].used.usual;
    come.sort_unstable_by_key(|&n| (Reverse(usual(n)), blocks[n].at));
    leave.sort_unstable_by_key(|&n| (usual(n), blocks[n].at));
    let pays = come.iter().zip(&leave).take_while(|&(&comes, &leaves)| usual(comes) > 2 * usual(leaves) + WORTH).count();
    leave.truncate(pays);
    let at_once = |side: Vec<usize>| {
        let mut bytes = 0;
        let within = |&n: &usize| {
            bytes += blocks[n].bytes;
            bytes <= AT_ONCE
        };
        side.into_iter().take_while(within).collect()
    };
    Exchange { waits: pays as u64, come: at_once(come), leave: at_once(leave) }
}

fn sort_on_paper(blocks: &mut [Block]) -> [u64; 2] {
    let places = blocks.iter().filter(|b| !b.in_pc).count();
    let held = blocks.iter().filter(|b| !b.used.in_pc).count();
    let Exchange { mut come, mut leave, waits } = exchange(blocks);
    if held < places {
        come.truncate(places - held);
        leave.clear();
    } else {
        come.truncate(leave.len());
    }
    leave.iter().for_each(|&n| blocks[n].used.in_pc = true);
    come.iter().for_each(|&n| blocks[n].used.in_pc = false);
    for _ in places..held {
        let least = blocks.iter_mut().filter(|b| !b.used.in_pc).min_by_key(|b| (b.used.usual, b.at));
        least.into_iter().for_each(|b| b.used.in_pc = true);
    }
    [come.len() as u64, waits]
}

fn to_keep(blocks: &[Block]) -> BTreeSet<Key> {
    let places = blocks.iter().filter(|b| !b.in_pc).count();
    let mut most: Vec<&Block> = blocks.iter().collect();
    most.sort_unstable_by_key(|b| (Reverse(b.used.usual), b.at));
    most.into_iter().take(places).map(|b| b.key).collect()
}

fn changed(before: &BTreeSet<Key>, now: &BTreeSet<Key>) -> usize {
    now.difference(before).count().saturating_sub(now.len().saturating_sub(before.len()))
}

struct OfRays {
    pieces: Arc<[(u64, u64)]>,
    missed: bool,
}

static OF_RAYS: Mutex<BTreeMap<u64, OfRays>> = Mutex::new(BTreeMap::new());

fn of_rays() -> std::sync::MutexGuard<'static, BTreeMap<u64, OfRays>> {
    OF_RAYS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn structure_built(structure: u64, from: impl Iterator<Item = (u64, u64)>) {
    if !counts() {
        return;
    }
    let pieces: Arc<[_]> = from.filter(|&(at, len)| len > 0 && card_pieces::holds(at, len)).collect();
    if pieces.is_empty() {
        of_rays().remove(&structure);
    } else {
        of_rays().insert(structure, OfRays { pieces, missed: false });
    }
}

pub(crate) fn structure_copied(from: u64, to: u64) {
    if !counts() {
        return;
    }
    let mut rays = of_rays();
    let pieces = rays.get(&from).map(|of| of.pieces.clone());
    match pieces {
        Some(pieces) => rays.insert(to, OfRays { pieces, missed: false }),
        None => rays.remove(&to),
    };
}

fn held_by_rays(standing: impl Fn(Vec<u64>) -> BTreeSet<u64>) -> BTreeMap<u64, u64> {
    let names: Vec<u64> = of_rays().keys().copied().collect();
    let standing: BTreeSet<u64> = names.chunks(NAMES_AT_ONCE).flat_map(|names| standing(names.to_vec())).collect();
    let mut kept = Vec::new();
    of_rays().retain(|structure, of| {
        let stands = standing.contains(structure);
        let keeps = stands || !of.missed;
        of.missed = !stands;
        if keeps {
            kept.push(of.pieces.clone());
        }
        keeps
    });
    let pieces: BTreeSet<(u64, u64)> = kept.iter().flat_map(|pieces| pieces.iter().copied()).collect();
    let mut held = BTreeMap::new();
    for (at, len) in pieces {
        card_pieces::each_block(at, len, |block, bytes| *held.entry(block).or_insert(0) += bytes);
    }
    held
}

static RAYS: Mutex<BTreeMap<u64, u64>> = Mutex::new(BTreeMap::new());

fn rays() -> std::sync::MutexGuard<'static, BTreeMap<u64, u64>> {
    RAYS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn look_at_rays() {
    if counts() {
        let held = held_by_rays(crate::raytracing::structures::standing_among);
        *rays() = held;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sums {
    pictures: u64,
    named: [u64; 2],
    left_named: u64,
    came: u64,
    left: u64,
}

impl Sums {
    const NONE: Sums = Sums { pictures: 0, named: [0; 2], left_named: 0, came: 0, left: 0 };

    fn since(&self, before: &Sums) -> Sums {
        Sums {
            pictures: self.pictures - before.pictures,
            named: [0, 1].map(|side| self.named[side] - before.named[side]),
            left_named: self.left_named - before.left_named,
            came: self.came - before.came,
            left: self.left - before.left,
        }
    }
}

struct Count {
    now: Option<u64>,
    next: u64,
    known: BTreeMap<Key, Used>,
    blocks: Vec<Block>,
    kept: BTreeSet<Key>,
    sums: Sums,
    waited: u64,
    said: Option<(Instant, Sums)>,
    next_pass_ms: u64,
    places: Places,
}

pub(super) struct Places {
    made: u64,
    read_by: Weak<()>,
    until_ms: Option<u64>,
}

impl Places {
    pub(super) const NONE: Places = Places { made: 0, read_by: Weak::new(), until_ms: None };

    pub(super) fn made(blocks: u64) -> Places {
        Places { made: blocks, read_by: crate::host::lists_open_now(), until_ms: None }
    }

    pub(super) fn more_may_leave(&mut self, came: u64, now: u64) -> bool {
        if came > 0 || self.read_by.strong_count() > 0 {
            return false;
        }
        let until = *self.until_ms.get_or_insert(now + PLACES_MS);
        self.made == 0 || now >= until
    }
}

static COUNT: Mutex<Count> = Mutex::new(Count::new());

fn count() -> std::sync::MutexGuard<'static, Count> {
    COUNT.lock().unwrap_or_else(|e| e.into_inner())
}

impl Count {
    const fn new() -> Self {
        Count {
            now: None,
            next: 0,
            known: BTreeMap::new(),
            blocks: Vec::new(),
            kept: BTreeSet::new(),
            sums: Sums::NONE,
            waited: 0,
            said: None,
            next_pass_ms: 0,
            places: Places::NONE,
        }
    }

    fn submission(&mut self, picture: u64, sorts: bool) {
        if self.now.is_some_and(|counted| counted != picture) {
            card_pieces::count_named(false);
            self.now = None;
            let blocks = blocks(&registry());
            self.counted(blocks, card_pieces::named_since, if sorts { After::Follows } else { After::on_paper() });
            self.line();
        } else if self.now.is_none() && picture >= self.next {
            card_pieces::count_named(true);
            self.now = Some(picture);
            self.next = picture + COUNTED;
        }
    }

    fn counted(&mut self, mut blocks: Vec<Block>, named_since: impl Fn(u64) -> u64, after: After) {
        let lands_in_pc = !self.known.is_empty() && blocks.iter().any(|b| b.in_pc);
        let rays_stay = (Asked::now() == Asked::SortKeepingRays).then(rays);
        for b in &mut blocks {
            let lands = Used { in_pc: b.in_pc || lands_in_pc, ..Used::default() };
            b.used = self.known.remove(&b.key).unwrap_or(lands);
            if after == After::Follows {
                b.used.in_pc = b.in_pc;
                b.used.stays = rays_stay.as_ref().is_some_and(|rays| rays.contains_key(&b.at));
            }
            let named = named_since(b.at);
            self.sums.named[usize::from(b.in_pc)] += named;
            self.sums.left_named += if b.used.in_pc { named } else { 0 };
            b.used.sees(named);
        }
        self.sums.pictures += 1;
        if after == After::SortsOnPaper {
            let [came, waits] = sort_on_paper(&mut blocks);
            self.sums.came += came;
            self.waited = self.waited.max(waits);
        }
        self.known = blocks.iter().map(|b| (b.key, b.used)).collect();
        self.blocks = blocks;
    }

    fn passes(&mut self, host: &Host, number: u64) {
        let now = crate::host::now_ms();
        if now < self.next_pass_ms {
            return;
        }
        self.next_pass_ms = now + PASS_MS;
        KEEPS_OFF.store(geometry_in_pc() > 0 && !gives_way::still(), Relaxed);
        if !gives_way::may_copy() || !gives_way::places_are_back() {
            return;
        }
        let Exchange { come, leave, waits } = exchange(&self.blocks);
        self.waited = self.waited.max(waits);
        let Some(&most) = come.first() else { return };
        if !gives_way::copies_begin() {
            return;
        }
        let grows = grows(&self.blocks[most], leave.is_empty());
        let came = self.moved(host, number, &come, |len| {
            if grows { geometry_on_card(&host.device, len) } else { geometry_where_some_left(len) }
        });
        self.places.made = self.places.made.saturating_sub(came);
        let left = if self.places.more_may_leave(came, now) {
            self.moved(host, number, &leave, geometry_off_card)
        } else {
            0
        };
        if left > 0 {
            self.places = Places::made(left);
        }
        if came + left + self.places.made == 0 {
            self.next_pass_ms = now + FULL_MS;
        }
        self.sums.came += came;
        self.sums.left += left;
    }

    fn moved(&mut self, host: &Host, number: u64, chosen: &[usize], place: impl Fn(u64) -> Option<Tiles>) -> u64 {
        let held: Vec<Held> = {
            let r = registry();
            chosen.iter().filter_map(|&n| still_there(&r, &self.blocks[n])).collect()
        };
        let [moved, _] = to_card::moved(host, number, &held, place);
        let r = registry();
        for &n in chosen {
            let b = &mut self.blocks[n];
            if let Some(k) = r.buffers.get(&b.key.0).and_then(|e| e.chunks.get(&b.key.1)) {
                (b.in_pc, b.used.in_pc) = (k.tiles.in_pc(), k.tiles.in_pc());
            }
        }
        moved
    }

    fn line(&mut self) {
        let (said, before) = *self.said.get_or_insert((Instant::now(), Sums::NONE));
        let since = said.elapsed();
        if since < LINE_EVERY {
            return;
        }
        self.said = Some((Instant::now(), self.sums));
        let keeps = to_keep(&self.blocks);
        let changed = changed(&self.kept, &keeps);
        self.kept = keeps;
        report(since, &self.sums.since(&before), std::mem::take(&mut self.waited), &self.blocks, changed, &rays());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    Stays,
    SortsOnPaper,
    Follows,
}

impl After {
    fn on_paper() -> After {
        if gives_way::still() { After::Stays } else { After::SortsOnPaper }
    }
}

fn grows(most: &Block, none_leaves: bool) -> bool {
    let textures_wait = gives_way::now() || gives_way::textures_ask();
    !textures_wait || none_leaves && gives_way::worth_more_than_textures(most.used.usual, most.bytes)
}

fn still_there(r: &Registry, b: &Block) -> Option<Held> {
    let k = r.buffers.get(&b.key.0).filter(|e| !e.dead)?.chunks.get(&b.key.1)?;
    let there = k.mapped && k.users > 0 && k.tiles.in_pc() == b.in_pc;
    there.then_some(Held { id: b.key.0, chunk: b.key.1, bytes: b.bytes, users: k.users })
}

fn report(since: Duration, sums: &Sums, waited: u64, blocks: &[Block], keep_changed: usize, rays: &BTreeMap<u64, u64>) {
    let mb = |which: &dyn Fn(&Block) -> bool| blocks.iter().filter(|b| which(b)).map(|b| b.bytes).sum::<u64>() >> 20;
    let a_picture = |bytes: u64| bytes as f64 / (1 << 20) as f64 / sums.pictures.max(1) as f64;
    let of_rays = |b: &Block| rays.contains_key(&b.at);
    let pieces_in_pc = blocks.iter().filter(|b| b.in_pc).filter_map(|b| rays.get(&b.at)).sum::<u64>();
    tracing::info!(
        seconds = format_args!("{:.1}", since.as_secs_f32()),
        pictures = sums.pictures,
        card_mb = mb(&|b| !b.in_pc),
        pc_mb = mb(&|b| b.in_pc),
        card_named = format_args!("{:.1}", a_picture(sums.named[0])),
        pc_named = format_args!("{:.1}", a_picture(sums.named[1])),
        sorted_pc_named = format_args!("{:.1}", a_picture(sums.left_named)),
        sorted_came = sums.came,
        sorted_left = sums.left,
        sorted_waited = waited,
        keep_changed,
        card_unnamed_mb = mb(&|b| !b.in_pc && b.used.usual == 0),
        pc_unnamed_mb = mb(&|b| b.in_pc && b.used.usual == 0),
        rays_card_mb = mb(&|b| !b.in_pc && of_rays(b)),
        rays_pc_mb = mb(&|b| b.in_pc && of_rays(b)),
        rays_pc_pieces_mb = pieces_in_pc >> 20,
        rays_sorted_pc_mb = mb(&|b| b.used.in_pc && of_rays(b)),
        rays_sorted_pc_unnamed_mb = mb(&|b| b.used.in_pc && b.used.usual == 0 && of_rays(b)),
        "streamed geometry by use: MB on the card and in the PC's memory, MB the draws name there in a picture; sorted: the \
         same with the most named on the card, the blocks that came for it and left, the most that waited; the blocks of \
         the list to keep that changed; rays: MB of blocks with pieces of live ray tracing structures"
    );
}

pub(crate) fn send(host: &Host, number: u64) {
    if counts() {
        let mut count = count();
        count.submission(frame::current(), sorts());
        if sorts() {
            count.passes(host, number);
        }
    }
}

pub(crate) fn usual() -> BTreeMap<Key, u64> {
    if !sorts() {
        return BTreeMap::new();
    }
    count().blocks.iter().map(|b| (b.key, b.used.usual)).collect()
}

#[cfg(test)]
pub(crate) mod tests;
