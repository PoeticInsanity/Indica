// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12Fence};
use windows::core::Interface;

use super::Host;
use super::submit::STARTED;

mod lately;
pub(crate) mod sends;

pub(super) use lately::{Awaited, awaits, said};
use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};

pub(crate) const TILE_NOTES: usize = 32;

fn wanted(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(
            std::env::var("COROQ_REMOVAL_QUEUE_TRAIL")
                .ok()
                .as_deref(),
        );
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "removal queue trail: a lost card's report gives the last tile mapping updates and, \
             per queue, the last signal, the last wait and the fence values last read, and what the \
             graphics queue was last given (COROQ_REMOVAL_QUEUE_TRAIL=0: off)"
        );
        on
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Queue {
    Graphics = 0,
    Compute = 1,
    Copy = 2,
    Scatter = 3,
    Present = 4,
    Other = 5,
}

pub(super) const QUEUES: usize = 6;

impl Queue {
    pub(super) const ALL: [Queue; QUEUES] = [
        Queue::Graphics,
        Queue::Compute,
        Queue::Copy,
        Queue::Scatter,
        Queue::Present,
        Queue::Other,
    ];

    pub(super) fn own_fence(self) -> Option<Fence> {
        match self {
            Queue::Graphics => Some(Fence::Graphics),
            Queue::Compute => Some(Fence::Compute),
            Queue::Copy => Some(Fence::Copy),
            Queue::Scatter => Some(Fence::Scatter),
            Queue::Present => Some(Fence::Present),
            Queue::Other => None,
        }
    }

    pub(super) fn done(self, host: &Host) -> Option<u64> {
        let at = |fence: &ID3D12Fence| unsafe { fence.GetCompletedValue() };
        match self {
            Queue::Graphics => Some(at(&host.fences[GRAPHICS])),
            Queue::Compute => Some(at(&host.fences[COMPUTE])),
            Queue::Copy => Some(at(&host.copy_fence)),
            Queue::Scatter => super::copy_queue::scatter_progress().map(|(done, _)| done),
            Queue::Present => super::swap_chain_queue().map(super::PresentQueue::completed),
            Queue::Other => None,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Queue::Graphics => "the graphics queue",
            Queue::Compute => "the host compute queue",
            Queue::Copy => "the copy queue",
            Queue::Scatter => "the scatter queue",
            Queue::Present => "the present queue",
            Queue::Other => "another queue",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fence {
    Graphics = 0,
    Compute = 1,
    Copy = 2,
    Scatter = 3,
    Tiles = 4,
    Present = 5,
    Pool = 6,
    Other = 7,
}

const FENCES: usize = 8;

impl Fence {
    const ALL: [Fence; FENCES] = [
        Fence::Graphics,
        Fence::Compute,
        Fence::Copy,
        Fence::Scatter,
        Fence::Tiles,
        Fence::Present,
        Fence::Pool,
        Fence::Other,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Fence::Graphics => "the graphics queue's fence",
            Fence::Compute => "the host compute queue's fence",
            Fence::Copy => "the copy queue's fence",
            Fence::Scatter => "the scatter queue's fence",
            Fence::Tiles => "the tile mappings' fence",
            Fence::Present => "the present queue's fence",
            Fence::Pool => "the shared pool's fence",
            Fence::Other => "another fence",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mapping {
    Map,
    Unmap,
    Pool,
}

impl Mapping {
    fn name(self) -> &'static str {
        match self {
            Mapping::Map => "map",
            Mapping::Unmap => "unmap",
            Mapping::Pool => "map the shared pool's textures",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct TileNote {
    pub(crate) at: u64,
    pub(crate) started: u64,
    pub(crate) mapping: Mapping,
    pub(crate) calls: u32,
    pub(crate) regions: u32,
    pub(crate) tiles: u32,
    pub(crate) queue: Queue,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct FenceNote {
    at: u64,
    started: u64,
    fence: Fence,
    value: u64,
}

#[derive(Clone)]
struct Ring {
    notes: [Option<TileNote>; TILE_NOTES],
    next: usize,
    len: usize,
}

impl Ring {
    const fn new() -> Ring {
        Ring {
            notes: [None; TILE_NOTES],
            next: 0,
            len: 0,
        }
    }

    fn push(&mut self, note: TileNote) {
        self.notes[self.next] = Some(note);
        self.next = (self.next + 1) % TILE_NOTES;
        self.len = (self.len + 1).min(TILE_NOTES);
    }

    fn newest_last(&self) -> impl Iterator<Item = TileNote> + '_ {
        let first = (self.next + TILE_NOTES - self.len) % TILE_NOTES;
        (0..self.len).filter_map(move |i| self.notes[(first + i) % TILE_NOTES])
    }
}

#[derive(Clone)]
struct Trail {
    tiles: Ring,
    signals: [Option<FenceNote>; QUEUES],
    waits: [Option<FenceNote>; QUEUES],
    sent: [u64; QUEUES],
    sends: sends::Sends,
}

impl Trail {
    const fn new() -> Trail {
        Trail {
            tiles: Ring::new(),
            signals: [None; QUEUES],
            waits: [None; QUEUES],
            sent: [0; QUEUES],
            sends: sends::Sends::new(),
        }
    }

    fn signalled(&mut self, queue: Queue, note: FenceNote) {
        if queue.own_fence() == Some(note.fence) {
            self.sent[queue as usize] = note.value;
            if queue == Queue::Graphics {
                self.sends.numbered(note.value);
            }
        }
        self.signals[queue as usize] = Some(note);
    }
}

static TRAIL: Mutex<Trail> = Mutex::new(Trail::new());

fn trail() -> MutexGuard<'static, Trail> {
    TRAIL.lock().unwrap_or_else(|e| e.into_inner())
}

static READS: [[AtomicU64; 3]; FENCES] = [const { [const { AtomicU64::new(0) }; 3] }; FENCES];

pub(super) fn queue_of(host: &Host, queue: &ID3D12CommandQueue) -> Queue {
    let raw = queue.as_raw() as usize;
    if raw == host.queues[GRAPHICS].as_raw() as usize {
        Queue::Graphics
    } else if raw == host.queues[COMPUTE].as_raw() as usize {
        Queue::Compute
    } else if raw == host.copy_queue.as_raw() as usize {
        Queue::Copy
    } else if super::copy_queue::scatter_raw().is_some_and(|(q, _)| q == raw) {
        Queue::Scatter
    } else if super::swap_chain_queue().is_some_and(|q| q.queue.as_raw() as usize == raw) {
        Queue::Present
    } else {
        Queue::Other
    }
}

fn fence_of(host: &Host, fence: &ID3D12Fence) -> Fence {
    let raw = fence.as_raw() as usize;
    if raw == host.fences[GRAPHICS].as_raw() as usize {
        Fence::Graphics
    } else if raw == host.fences[COMPUTE].as_raw() as usize {
        Fence::Compute
    } else if raw == host.copy_fence.as_raw() as usize {
        Fence::Copy
    } else if raw == host.tiles_fence.as_raw() as usize {
        Fence::Tiles
    } else if super::copy_queue::scatter_raw().is_some_and(|(_, f)| f == raw) {
        Fence::Scatter
    } else if super::swap_chain_queue().is_some_and(|q| q.fence.as_raw() as usize == raw) {
        Fence::Present
    } else if crate::memory::alias_pool::tiles::is_its_fence(fence) {
        Fence::Pool
    } else {
        Fence::Other
    }
}

pub(crate) fn tiles(queue: &ID3D12CommandQueue, mapping: Mapping, [calls, regions, tiles]: [u32; 3]) {
    crate::diag::hitch::lately::tiles_mapped();
    if !on() {
        return;
    }
    let Some(host) = super::made() else { return };
    let note = TileNote {
        at: super::now_us(),
        started: STARTED.load(Ordering::Relaxed),
        mapping,
        calls,
        regions,
        tiles,
        queue: queue_of(host, queue),
    };
    trail().tiles.push(note);
}

pub(super) fn signal(queue: &ID3D12CommandQueue, fence: &ID3D12Fence, value: u64) {
    if !on() {
        return;
    }
    let Some(host) = super::made() else { return };
    if super::card_held::on() {
        super::card_held::signalled(queue_of(host, queue), fence_of(host, fence), value);
    }
    let note = note(host, fence, value);
    lately::note(lately::Call::Signal, queue_of(host, queue), fence, &note);
    trail().signalled(queue_of(host, queue), note);
}

pub(super) fn sent(queue: Queue, value: u64) -> bool {
    on() && trail().sent[queue as usize] >= value
}

pub(super) fn wait(queue: &ID3D12CommandQueue, fence: &ID3D12Fence, value: u64) {
    if !on() {
        return;
    }
    let Some(host) = super::made() else { return };
    if super::card_held::on() {
        super::card_held::told_to_wait(queue_of(host, queue), fence_of(host, fence), fence, value);
    }
    let note = note(host, fence, value);
    lately::note(lately::Call::Wait, queue_of(host, queue), fence, &note);
    trail().waits[queue_of(host, queue) as usize] = Some(note);
}

fn note(host: &Host, fence: &ID3D12Fence, value: u64) -> FenceNote {
    FenceNote {
        at: super::now_us(),
        started: STARTED.load(Ordering::Relaxed),
        fence: fence_of(host, fence),
        value,
    }
}

pub(super) fn seen(host: &Host, fence: &ID3D12Fence, done: u64) {
    if !on() || done == u64::MAX {
        return;
    }
    let read = &READS[fence_of(host, fence) as usize];
    read[0].store(done, Ordering::Relaxed);
    read[1].store(super::now_us().max(1), Ordering::Relaxed);
    read[2].store(STARTED.load(Ordering::Relaxed), Ordering::Relaxed);
}

pub(super) fn reached(queue: Queue) -> Option<String> {
    let done = queue.done(super::made()?)?;
    let sent = on().then(|| super::try_snapshot(&TRAIL, |trail| trail.sent[queue as usize])).flatten()?;
    Some(format!("; {}: last number set {sent}, finished {done}", queue.name()))
}

pub(super) fn waited(fence: &ID3D12Fence, value: u64) -> String {
    let name = super::made().map_or(Fence::Other, |host| fence_of(host, fence)).name();
    format!("{name}, {value} waited for, {} reached", unsafe { fence.GetCompletedValue() })
}

pub(super) fn last_seen(fence: Fence) -> Option<u64> {
    let [done, at, _] = &READS[fence as usize];
    (at.load(Ordering::Relaxed) != 0).then(|| done.load(Ordering::Relaxed))
}

pub(crate) fn report() -> Option<String> {
    if !on() {
        return None;
    }
    let reads = READS.each_ref().map(|r| {
        let at = r[1].load(Ordering::Relaxed);
        (at != 0).then(|| {
            (
                r[0].load(Ordering::Relaxed),
                at,
                r[2].load(Ordering::Relaxed),
            )
        })
    });
    let now_read = super::made().map(|host| {
        let copy = unsafe { host.copy_fence.GetCompletedValue() };
        (
            copy,
            super::copy_queue::scatter_progress().map(|(done, _)| done),
        )
    });
    let trail = super::try_snapshot(&TRAIL, Clone::clone)?;
    Some(say(&trail, &reads, now_read, super::now_us()))
}

fn ago(now: u64, at: u64) -> f64 {
    now.saturating_sub(at) as f64 / 1000.0
}

fn read_now(value: u64) -> String {
    if value == u64::MAX {
        "lost".to_owned()
    } else {
        value.to_string()
    }
}

fn say(
    trail: &Trail,
    reads: &[Option<(u64, u64, u64)>; FENCES],
    now_read: Option<(u64, Option<u64>)>,
    now: u64,
) -> String {
    let mut text = String::new();
    if trail.tiles.len == 0 {
        text.push_str("tile mapping updates: none since the start");
    } else {
        let _ = write!(
            text,
            "tile mapping updates, newest last ({} kept of the last {TILE_NOTES}):",
            trail.tiles.len
        );
        for (i, n) in trail.tiles.newest_last().enumerate() {
            let _ = write!(
                text,
                "{} {:.1} ms before, submissions started {}: {} on {}, {} call(s), {} region(s), \
                 {} tile(s)",
                if i == 0 { "" } else { ";" },
                ago(now, n.at),
                n.started,
                n.mapping.name(),
                n.queue.name(),
                n.calls,
                n.regions,
                n.tiles
            );
        }
    }
    text.push_str(&trail.sends.say(reads[Fence::Graphics as usize].map(|(done, ..)| done), now));
    text.push_str("; per queue, the last signal and the last wait given:");
    let mut any = false;
    for q in Queue::ALL {
        let (signal, wait) = (trail.signals[q as usize], trail.waits[q as usize]);
        if signal.is_none() && wait.is_none() {
            continue;
        }
        let _ = write!(text, "{} {}:", if any { ";" } else { "" }, q.name());
        any = true;
        for (what, n) in [("signal", signal), ("wait", wait)] {
            match n {
                Some(n) => {
                    let _ = write!(
                        text,
                        " {what} {} at {} ({:.1} ms before, submissions started {})",
                        n.fence.name(),
                        n.value,
                        ago(now, n.at),
                        n.started
                    );
                }
                None => {
                    let _ = write!(text, " {what} none");
                }
            }
        }
    }
    if !any {
        text.push_str(" none since the start");
    }
    text.push_str("; the fences last read before the loss:");
    let mut any = false;
    for f in Fence::ALL {
        if let Some((value, at, started)) = reads[f as usize] {
            let _ = write!(
                text,
                "{} {} at {value} ({:.1} ms before, submissions started {started})",
                if any { ";" } else { "" },
                f.name(),
                ago(now, at)
            );
            any = true;
        }
    }
    if !any {
        text.push_str(" none");
    }
    if let Some((copy, scatter)) = now_read {
        let _ = write!(
            text,
            "; read now: the copy queue's fence {}",
            read_now(copy)
        );
        match scatter {
            Some(s) => {
                let _ = write!(text, ", the scatter queue's fence {}", read_now(s));
            }
            None => text.push_str(", no scatter queue"),
        }
    }
    text
}

#[test]
fn the_card_has_a_work_once_its_queue_was_told_to_signal_the_works_own_fence() {
    let note = |fence, value| FenceNote { at: 1, started: 1, fence, value };
    let mut trail = Trail::new();
    trail.signalled(Queue::Graphics, note(Fence::Graphics, 7));
    trail.signalled(Queue::Graphics, note(Fence::Present, 900));
    trail.signalled(Queue::Compute, note(Fence::Compute, 3));
    assert_eq!(trail.sent[..3], [7, 3, 0]);
    assert_eq!(trail.signals[0], Some(note(Fence::Present, 900)));
}
