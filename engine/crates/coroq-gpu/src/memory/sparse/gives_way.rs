// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::Interface;

use super::to_card::{Held, moved};
use super::{Class, Registry, by_use, registry};
use crate::host::Host;
use crate::memory::card_budget::{self, six_gb};
use crate::memory::heaps::geometry_off_card;
use crate::memory::host_pools::{geometry_in_pc, geometry_on_card};
use crate::textures::mips::to_card::shown_from_the_pc;

const LOOK_MS: u64 = 250;
pub(crate) const PASS_MS: u64 = 50;
const PICTURES: u64 = 2;
pub(crate) const AT_ONCE: u64 = 8 << 20;
const AFTER_LOADING: Duration = Duration::from_secs(5);
const AFTER_RESET: Duration = Duration::from_secs(20);
const WAIT: u64 = 64 << 20;
const SERVED: u64 = 16 << 20;
const BLOCK: u64 = 32 << 20;
const KEPT_FREE: u64 = 256 << 20;
const LEFT_FREE: u64 = 128 << 20;
const WAIT_LOOKS: u32 = 8;
const CALM_LOOKS: u32 = 40;
const OVER: Duration = Duration::from_secs(1);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = six_gb::asked(std::env::var("COROQ_TEXTURES_FIRST").ok().as_deref()) == Some(true);
        tracing::info!(
            on,
            "reserved buffers: on a card with no room left {} (COROQ_TEXTURES_FIRST: 1 on every card, 0 or unset on \
             none): once {} MB of the textures shown have stood in the PC's memory for {} s, new geometry goes there and \
             what the card holds of it leaves until they have room; it comes back once everything fits for {} s; {} MB \
             at most are copied at once, {PICTURES} pictures and {PASS_MS} ms apart, none before {} s in the world nor \
             within {} s of a renderer reset",
            if on { "streamed geometry gives way to the textures" } else { "streamed geometry keeps its place" },
            WAIT >> 20,
            u64::from(WAIT_LOOKS) * LOOK_MS / 1000,
            u64::from(CALM_LOOKS) * LOOK_MS / 1000,
            AT_ONCE >> 20,
            AFTER_LOADING.as_secs(),
            AFTER_RESET.as_secs()
        );
        on
    })
}

static RESET_MS: AtomicU64 = AtomicU64::new(0);
static NEXT_PICTURE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn renderer_reset() {
    RESET_MS.store(crate::host::now_ms().max(1), Relaxed);
}

pub(super) fn still() -> bool {
    #[cfg(test)]
    if let Some([_, still]) = tests::told() {
        return still != 0;
    }
    let reset = RESET_MS.load(Relaxed);
    let since = (reset != 0).then(|| Duration::from_millis(crate::host::now_ms().saturating_sub(reset)));
    still_for(crate::diag::capture::world_drawn_for(), since)
}

fn still_for(in_the_world: Option<Duration>, since_a_reset: Option<Duration>) -> bool {
    in_the_world.is_none_or(|time| time < AFTER_LOADING) || since_a_reset.is_some_and(|time| time < AFTER_RESET)
}

pub(crate) fn may_copy() -> bool {
    crate::submission::frame::current() >= NEXT_PICTURE.load(Relaxed) && !still()
}

pub(crate) fn copies_begin() -> bool {
    !still() && picture_taken(&NEXT_PICTURE, crate::submission::frame::current())
}

pub(crate) fn copies_go() {
    NEXT_PICTURE.fetch_max(crate::submission::frame::current() + PICTURES, Relaxed);
}

fn picture_taken(next: &AtomicU64, now: u64) -> bool {
    next.fetch_update(Relaxed, Relaxed, |next| (now >= next).then_some(now + PICTURES)).is_ok()
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    pub(crate) used: u64,
    pub(crate) target: u64,
    pub(crate) textures: u64,
    pub(crate) geometry: u64,
}

impl Look {
    fn now() -> Option<Look> {
        #[cfg(test)]
        if let Some([textures, _]) = tests::told() {
            return Some(tests::full_or_empty(textures));
        }
        let f = card_budget::pressure_figures(card_budget::figures()).filter(|_| card_budget::gate_on())?;
        Some(Look { used: f.used, target: f.target(), textures: shown_from_the_pc(), geometry: geometry_in_pc() })
    }

    fn has_room_for(&self, bytes: u64) -> bool {
        self.used.saturating_add(bytes) <= self.target
    }

    pub(crate) fn textures_need_room(&self) -> bool {
        self.textures >= SERVED && !self.has_room_for(self.textures + BLOCK)
    }

    fn textures_wait(&self) -> bool {
        self.textures >= WAIT && self.textures_need_room()
    }

    fn everything_fits(&self) -> bool {
        self.textures < SERVED && self.has_room_for(self.geometry + LEFT_FREE)
    }

    pub(crate) fn geometry_may_grow(&self) -> bool {
        self.has_room_for(self.textures + KEPT_FREE)
    }
}

pub(crate) struct Watch {
    pub(crate) gives_way: bool,
    looks: u32,
    pub(crate) turns: u64,
}

impl Watch {
    pub(crate) const fn new() -> Self {
        Watch { gives_way: false, looks: 0, turns: 0 }
    }

    pub(crate) fn turns(&mut self, look: &Look, still: bool) -> bool {
        let (wants, looks) = match self.gives_way {
            true => (look.everything_fits(), CALM_LOOKS),
            false => (look.textures_wait(), WAIT_LOOKS),
        };
        self.looks = if wants && !still { self.looks + 1 } else { 0 };
        if self.looks < looks {
            return false;
        }
        *self = Watch { gives_way: !self.gives_way, looks: 0, turns: self.turns + 1 };
        true
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());
static NOW: AtomicBool = AtomicBool::new(false);
static ENDED: AtomicBool = AtomicBool::new(false);
static KEEPS_OFF: AtomicBool = AtomicBool::new(false);
static NEXT_LOOK_MS: AtomicU64 = AtomicU64::new(0);
static NEXT_PASS_MS: AtomicU64 = AtomicU64::new(0);
static GONE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static LEAVING: Mutex<Option<Leaving>> = Mutex::new(None);
static PLACES: Mutex<by_use::Places> = Mutex::new(by_use::Places::NONE);

struct Leaving {
    began: Instant,
    last: Instant,
    passes: u32,
    bytes: u64,
}

pub(crate) fn now() -> bool {
    NOW.load(Relaxed)
}

pub(crate) fn ended() -> bool {
    ENDED.load(Relaxed)
}

pub(crate) fn keeps_off() -> bool {
    KEEPS_OFF.load(Relaxed)
}

fn textures_leave_no_place() -> bool {
    now() && Look::now().is_some_and(|look| look.textures_need_room())
}

pub(super) fn places_are_back() -> bool {
    PLACES.lock().unwrap_or_else(|e| e.into_inner()).more_may_leave(0, crate::host::now_ms())
}

pub(super) fn worth_more_than_textures(named: u64, bytes: u64) -> bool {
    named >= bytes / 8 * 3
}

pub(super) fn textures_ask() -> bool {
    Look::now().is_some_and(|look| look.textures >= WAIT)
}

pub(crate) fn send(host: &Host, number: u64) {
    if !on() {
        return;
    }
    let at = crate::host::now_ms();
    if at >= NEXT_LOOK_MS.load(Relaxed) {
        NEXT_LOOK_MS.store(at + LOOK_MS, Relaxed);
        look();
        report();
    }
    if !now() || at < NEXT_PASS_MS.load(Relaxed) || !may_copy() {
        return;
    }
    NEXT_PASS_MS.store(at + PASS_MS, Relaxed);
    if geometry_on_card() > 0 && textures_leave_no_place() {
        leave(host, number);
    }
}

fn look() {
    let Some(look) = Look::now() else { return };
    let (gives_way, turned) = {
        let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        let turned = watch.turns(&look, still());
        (watch.gives_way, turned)
    };
    KEEPS_OFF.store(gives_way && !look.geometry_may_grow(), Relaxed);
    left(&look);
    if !turned {
        return;
    }
    NOW.store(gives_way, Relaxed);
    ENDED.store(!gives_way, Relaxed);
    let mb = |bytes: u64| bytes >> 20;
    if gives_way {
        tracing::info!(
            "textures first on the card: {} MB of those shown stand in the PC's memory, {} MB in use of a target of {}: \
             the {} MB of streamed geometry on the card give way to them",
            mb(look.textures),
            mb(look.used),
            mb(look.target),
            mb(geometry_on_card())
        );
    } else {
        tracing::info!(
            "textures first on the card: everything fits again, {} MB in use of a target of {}: the {} MB of streamed \
             geometry in the PC's memory come back",
            mb(look.used),
            mb(look.target),
            mb(look.geometry)
        );
    }
}

fn leave(host: &Host, number: u64) {
    let began = Instant::now();
    let usual = by_use::usual();
    let heap = at_once(next_heap(&registry(), &usual));
    if heap.is_empty() || !copies_begin() {
        return;
    }
    let [chunks, bytes] = moved(host, number, &heap, geometry_off_card);
    if chunks == 0 {
        return;
    }
    *PLACES.lock().unwrap_or_else(|e| e.into_inner()) = by_use::Places::made(chunks);
    GONE[0].fetch_add(chunks, Relaxed);
    GONE[1].fetch_add(bytes, Relaxed);
    GONE[2].fetch_max(began.elapsed().as_micros() as u64, Relaxed);
    GONE[3].fetch_max(bytes, Relaxed);
    let mut leaving = LEAVING.lock().unwrap_or_else(|e| e.into_inner());
    let leaving = leaving.get_or_insert(Leaving { began, last: began, passes: 0, bytes: 0 });
    *leaving = Leaving { began: leaving.began, last: began, passes: leaving.passes + 1, bytes: leaving.bytes + bytes };
}

fn left(look: &Look) {
    let mut leaving = LEAVING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(gone) = leaving.take_if(|l| l.last.elapsed() >= OVER) else { return };
    tracing::info!(
        "textures first on the card: {} MB of streamed geometry left it in {} passes over {:.2} s; {} MB of it still \
         there, {} MB of the textures shown in the PC's memory, {} MB in use of a target of {}",
        gone.bytes >> 20,
        gone.passes,
        (gone.last - gone.began).as_secs_f32(),
        geometry_on_card() >> 20,
        look.textures >> 20,
        look.used >> 20,
        look.target >> 20
    );
}

fn at_once(heap: Vec<Held>) -> Vec<Held> {
    let mut bytes = 0;
    let within = |c: &Held| {
        bytes += c.bytes;
        bytes <= AT_ONCE
    };
    heap.into_iter().take_while(within).collect()
}

#[derive(Default)]
struct Heap {
    chunks: Vec<Held>,
    named: u64,
    unmapped: bool,
}

impl Heap {
    fn bytes(&self) -> u64 {
        self.chunks.iter().map(|c| c.bytes).sum()
    }

    fn in_use(&self) -> [u64; 3] {
        [self.named, self.bytes(), self.chunks.iter().map(|c| u64::from(c.users)).sum()]
    }
}

fn next_heap(r: &Registry, usual: &BTreeMap<(u64, u32), u64>) -> Vec<Held> {
    let mut heaps: BTreeMap<usize, Heap> = BTreeMap::new();
    let mut worth_a_place = 0;
    for (&id, e) in r.buffers.iter().filter(|(_, e)| e.class == Class::Geometry && !e.dead) {
        for (&chunk, k) in e.chunks.iter().filter(|(_, k)| k.users > 0) {
            let named = usual.get(&(id, chunk)).copied().unwrap_or(0);
            worth_a_place += if worth_more_than_textures(named, e.chunk) { e.chunk } else { 0 };
            if k.tiles.in_pc() {
                continue;
            }
            let heap = heaps.entry(k.tiles.heap().as_raw() as usize).or_default();
            heap.unmapped |= !k.mapped;
            heap.named += named;
            heap.chunks.push(Held { id, chunk, bytes: e.chunk, users: k.users });
        }
    }
    least_used(heaps.into_values().collect(), worth_a_place)
}

fn least_used(heaps: Vec<Heap>, worth_a_place: u64) -> Vec<Held> {
    let held: u64 = heaps.iter().map(Heap::bytes).sum();
    let least = heaps.into_iter().filter(|heap| !heap.unmapped).min_by_key(Heap::in_use);
    least.filter(|heap| held - heap.bytes() >= worth_a_place).map_or_else(Vec::new, |heap| heap.chunks)
}

fn report() {
    static SAID: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let [chunks, bytes, longest, largest] = GONE.each_ref().map(|n| n.load(Relaxed));
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let quiet = |&(at, last): &(Instant, u64)| last == chunks || at.elapsed() < Duration::from_secs(30);
        if said.as_ref().map_or(chunks == 0, quiet) {
            return;
        }
        *said = Some((Instant::now(), chunks));
    }
    tracing::info!(
        "streamed geometry gives way to the textures (COROQ_TEXTURES_FIRST): {chunks} chunks ({} MB) left the card since \
         the start, {} turns, the longest pass {:.1} ms, the largest {} MB; {} MB of geometry on the card now, {} MB in the \
         PC's memory, {} MB of the textures shown there",
        bytes >> 20,
        WATCH.lock().unwrap_or_else(|e| e.into_inner()).turns,
        longest as f64 / 1e3,
        largest >> 20,
        geometry_on_card() >> 20,
        geometry_in_pc() >> 20,
        shown_from_the_pc() >> 20
    );
}

#[cfg(test)]
pub(crate) mod tests;
