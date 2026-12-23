// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Class, Op, Registry, TILE, registry, update};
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
    static ASKED: OnceLock<Option<bool>> = OnceLock::new();
    ASKED
        .get_or_init(|| {
            let asked = six_gb::asked(std::env::var("COROQ_PC_GEOMETRY_BACK").ok().as_deref());
            tracing::info!(
                "reserved buffers: streamed geometry the card had no room for {} (COROQ_PC_GEOMETRY_BACK: 1 on every \
                 card, 0 on none, unset on a card under 7 GB): {} MB at most every {EVERY_MS} ms, the most used first, \
                 up to the budget less its margin; while some waits, up to {} MB of the kept mip textures give way to it",
                match asked {
                    Some(true) => "comes back from the PC's memory",
                    Some(false) => "stays in the PC's memory until the title lets it go",
                    None => "comes back from the PC's memory on a card under 7 GB, and stays there on the others",
                },
                MOST >> 20,
                ASKS >> 20
            );
            asked
        })
        .unwrap_or_else(six_gb::on)
}

pub(crate) fn asks() -> u64 {
    let waiting = geometry_in_pc();
    if waiting > 0 && on() { waiting.min(ASKS) } else { 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Waiting {
    id: u64,
    chunk: u32,
    bytes: u64,
    users: u32,
}

fn waiting(r: &Registry) -> Vec<Waiting> {
    let entries = r.buffers.iter().filter(|(_, e)| e.class == Class::Geometry && !e.dead);
    entries
        .flat_map(|(&id, e)| {
            let in_pc = e.chunks.iter().filter(|(_, k)| k.mapped && k.users > 0 && k.tiles.in_pc());
            in_pc.map(move |(&chunk, k)| Waiting { id, chunk, bytes: e.chunk, users: k.users })
        })
        .collect()
}

fn first(mut waiting: Vec<Waiting>) -> Vec<Waiting> {
    waiting.sort_unstable_by_key(|w| (std::cmp::Reverse(w.users), w.id, w.chunk));
    let mut taken = 0;
    let within = |w: &Waiting| {
        let alone = taken == 0;
        taken += w.bytes;
        alone || taken <= MOST
    };
    waiting.into_iter().take_while(within).collect()
}

static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static BACK: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn send(host: &Host, number: u64) {
    if geometry_in_pc() == 0 || !on() {
        return;
    }
    let now = crate::host::now_ms();
    if now < NEXT_MS.load(Relaxed) {
        return;
    }
    let bytes = bring_back(host, number);
    NEXT_MS.store(now + if bytes > 0 { EVERY_MS } else { FULL_MS }, Relaxed);
    report();
}

fn bring_back(host: &Host, number: u64) -> u64 {
    let waiting = first(waiting(&registry()));
    let mut found: Vec<(Waiting, Tiles)> = Vec::new();
    let mut copies = Vec::new();
    for w in waiting {
        let Some(tiles) = geometry_on_card(&host.device, w.bytes) else { break };
        let from = registry().buffers.get(&w.id).map(|e| e.resource.clone());
        let (Some(from), Some(into)) = (from, tiles.buffer(&host.device)) else { break };
        copies.push(ChunkCopy { from, at: u64::from(w.chunk) * w.bytes, into, len: w.bytes });
        found.push((w, tiles));
    }
    if found.is_empty() {
        return 0;
    }
    let mut left = Vec::new();
    let mut bytes = 0;
    let sent = host.geometry_back(number, &copies, || {
        let mut ops = Vec::new();
        let mut r = registry();
        for (w, tiles) in found.drain(..) {
            let entry = r.buffers.get_mut(&w.id).filter(|e| !e.dead);
            let Some((resource, k)) = entry.and_then(|e| Some((e.resource.clone(), e.chunks.get_mut(&w.chunk)?))) else {
                left.push(tiles);
                continue;
            };
            let count = (w.bytes / TILE) as u32;
            let heap = Some((tiles.heap().clone(), (tiles.at() / TILE) as u32));
            ops.push(Op { resource, tile: w.chunk * count, tiles: count, heap });
            left.push(std::mem::replace(&mut k.tiles, tiles));
            bytes += w.bytes;
            BACK[0].fetch_add(1, Relaxed);
        }
        Box::new(move |queue| update(queue, &mut ops))
    });
    if sent {
        BACK[1].fetch_add(bytes, Relaxed);
        crate::host::retire((copies, left));
    }
    bytes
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
        let w = |id, chunk, users, mb| Waiting { id, chunk, bytes: mb * MB, users };
        let names = |waiting: Vec<Waiting>| first(waiting).iter().map(|w| (w.id, w.chunk)).collect::<Vec<_>>();
        assert_eq!(names(vec![w(1, 0, 3, 2), w(1, 4, 90, 2), w(2, 1, 7, 2), w(2, 0, 7, 2)]), [(1, 4), (2, 0)]);
        assert_eq!(names(vec![w(1, 0, 3, 4), w(1, 4, 90, 4)]), [(1, 4)]);
        assert_eq!(names(vec![w(1, 0, 3, 32), w(1, 1, 2, 32)]), [(1, 0)], "a chunk larger than a pass goes alone");
        assert_eq!(names(Vec::new()), []);
    }
}
