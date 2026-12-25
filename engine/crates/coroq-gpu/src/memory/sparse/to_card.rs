// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Class, Op, Registry, TILE, by_use, gives_way, registry, update};
use crate::host::{ChunkCopy, Host};
use crate::memory::card_budget::six_gb;
use crate::memory::heaps::{Tiles, geometry_on_card};
use crate::memory::host_pools::geometry_in_pc;

const EVERY_MS: u64 = 50;
const FULL_MS: u64 = 250;
const MOST: u64 = 4 << 20;
pub(crate) const ASKS: u64 = 64 << 20;
#[cfg(test)]
pub(crate) const A_SECOND: u64 = MOST * (1000 / EVERY_MS);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = six_gb::asked(std::env::var("COROQ_PC_GEOMETRY_BACK").ok().as_deref()) == Some(true);
        tracing::info!(
            on,
            "reserved buffers: streamed geometry the card had no room for {} (COROQ_PC_GEOMETRY_BACK: 1 on every card, 0 \
             or unset on none): {} MB at most every {EVERY_MS} ms, the most used first, up to the budget less its margin; \
             while some waits, up to {} MB of the kept mip textures give way to it",
            if on { "comes back from the PC's memory" } else { "stays in the PC's memory until the title lets it go" },
            MOST >> 20,
            ASKS >> 20
        );
        on
    })
}

pub(crate) fn asks() -> u64 {
    let waiting = geometry_in_pc();
    if waiting > 0 && on() && !gives_way::now() { waiting.min(ASKS) } else { 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Held {
    pub(super) id: u64,
    pub(super) chunk: u32,
    pub(super) bytes: u64,
    pub(super) users: u32,
}

fn waiting(r: &Registry) -> Vec<Held> {
    let entries = r.buffers.iter().filter(|(_, e)| e.class == Class::Geometry && !e.dead);
    entries
        .flat_map(|(&id, e)| {
            let in_pc = e.chunks.iter().filter(|(_, k)| k.mapped && k.users > 0 && k.tiles.in_pc());
            in_pc.map(move |(&chunk, k)| Held { id, chunk, bytes: e.chunk, users: k.users })
        })
        .collect()
}

fn first(mut waiting: Vec<Held>) -> Vec<Held> {
    waiting.sort_unstable_by_key(|w| (std::cmp::Reverse(w.users), w.id, w.chunk));
    let mut taken = 0;
    let within = |w: &Held| {
        let alone = taken == 0;
        taken += w.bytes;
        alone || taken <= MOST
    };
    waiting.into_iter().take_while(within).collect()
}

static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static BACK: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn send(host: &Host, number: u64) {
    if geometry_in_pc() == 0 || gives_way::now() || by_use::sorts() || !(gives_way::ended() || on()) {
        return;
    }
    let now = crate::host::now_ms();
    if now < NEXT_MS.load(Relaxed) || gives_way::on() && !gives_way::copies_begin() {
        return;
    }
    let bytes = bring_back(host, number);
    NEXT_MS.store(now + if bytes > 0 { EVERY_MS } else { FULL_MS }, Relaxed);
    report();
}

fn bring_back(host: &Host, number: u64) -> u64 {
    let waiting = first(waiting(&registry()));
    let [chunks, bytes] = moved(host, number, &waiting, |len| geometry_on_card(&host.device, len));
    BACK[0].fetch_add(chunks, Relaxed);
    BACK[1].fetch_add(bytes, Relaxed);
    bytes
}

pub(super) fn moved(host: &Host, number: u64, chosen: &[Held], place: impl Fn(u64) -> Option<Tiles>) -> [u64; 2] {
    let mut found: Vec<(Held, Tiles)> = Vec::new();
    let mut copies = Vec::new();
    for &held in chosen {
        let Some(tiles) = place(held.bytes) else { break };
        let from = registry().buffers.get(&held.id).map(|e| e.resource.clone());
        let (Some(from), Some(into)) = (from, tiles.buffer(&host.device)) else { break };
        copies.push(ChunkCopy { from, at: u64::from(held.chunk) * held.bytes, into, len: held.bytes });
        found.push((held, tiles));
    }
    if found.is_empty() {
        return [0; 2];
    }
    let mut left = Vec::new();
    let mut moved = [0; 2];
    let sent = host.geometry_moves(number, &copies, || {
        let mut ops = Vec::new();
        let mut r = registry();
        for (held, tiles) in found.drain(..) {
            let entry = r.buffers.get_mut(&held.id).filter(|e| !e.dead);
            let Some((resource, k)) = entry.and_then(|e| Some((e.resource.clone(), e.chunks.get_mut(&held.chunk)?))) else {
                left.push(tiles);
                continue;
            };
            let count = (held.bytes / TILE) as u32;
            let heap = Some((tiles.heap().clone(), (tiles.at() / TILE) as u32));
            ops.push(Op { resource, tile: held.chunk * count, tiles: count, heap });
            left.push(std::mem::replace(&mut k.tiles, tiles));
            moved = [moved[0] + 1, moved[1] + held.bytes];
        }
        Box::new(move |queue| update(queue, &mut ops))
    });
    if sent {
        crate::host::retire((copies, left));
    }
    moved
}

fn report() {
    static SAID: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let [chunks, bytes] = BACK.each_ref().map(|n| n.load(Relaxed));
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let quiet = |&(at, last): &(Instant, u64)| last == chunks || at.elapsed() < Duration::from_secs(30);
        if said.as_ref().map_or(chunks == 0, quiet) {
            return;
        }
        *said = Some((Instant::now(), chunks));
    }
    tracing::info!(
        "streamed geometry brought back to the card from the PC's memory since the start (COROQ_PC_GEOMETRY_BACK): \
         {chunks} chunks ({} MB); {} MB in it now",
        bytes >> 20,
        geometry_in_pc() >> 20
    );
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use super::super::{Span, Sparse, span_chunks, span_in};
    use super::*;
    use crate::memory::heaps::{Kind, tiles};

    pub(crate) fn in_the_pc(sparse: &Arc<Sparse>, at: u64, len: u64) -> Span {
        let (first, last) = span_chunks(sparse.width, sparse.chunk, at, len).expect("inside the buffer");
        let device = &crate::host::host().expect("the host").device;
        let there = || tiles(device, Kind::PcTiles, Class::Geometry.pool(), sparse.chunk);
        let fresh = span_in(sparse.id, first, last, sparse.chunk, sparse.class, there).expect("memory in the PC");
        Span { sparse: sparse.clone(), first, last, fresh }
    }

    pub(crate) fn chunks_waiting() -> Vec<(u32, u32)> {
        first(waiting(&registry())).iter().map(|w| (w.chunk, w.users)).collect()
    }

    pub(crate) fn brought_back() -> [u64; 2] {
        BACK.each_ref().map(|n| n.load(Relaxed))
    }

    #[test]
    fn the_most_used_comes_back_first_and_a_pass_stays_small() {
        const MB: u64 = 1 << 20;
        let w = |id, chunk, users, mb| Held { id, chunk, bytes: mb * MB, users };
        let names = |waiting: Vec<Held>| first(waiting).iter().map(|w| (w.id, w.chunk)).collect::<Vec<_>>();
        assert_eq!(names(vec![w(1, 0, 3, 2), w(1, 4, 90, 2), w(2, 1, 7, 2), w(2, 0, 7, 2)]), [(1, 4), (2, 0)]);
        assert_eq!(names(vec![w(1, 0, 3, 4), w(1, 4, 90, 4)]), [(1, 4)]);
        assert_eq!(names(vec![w(1, 0, 3, 32), w(1, 1, 2, 32)]), [(1, 0)], "a chunk larger than a pass goes alone");
        assert_eq!(names(Vec::new()), []);
    }
}
