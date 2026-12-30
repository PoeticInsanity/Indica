// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod answers;
mod card_register;
mod census;
use census::{Cause, Path as Request};
mod during_changes;
mod helped;
pub(crate) use helped::wide_helped;
mod listed;
pub(crate) use listed::{Copied, Listed};
#[cfg(test)]
pub(crate) use listed::ONE_BY_ONE;
mod radix;
pub(crate) mod recorded;
mod relay;
mod runs;
mod taken_direct;
mod taken_upload;
mod object_direct;
mod object_pages;
pub(crate) use taken_direct::ring_made as taken_ring_made;
pub(crate) use object_pages::{line as object_pages_line, object_bytes_changed, object_bytes_come_late};

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::{HostList, host};
use crate::diag::lock_waits::{self, Lock};
use crate::memory::heaps::census::{Life, Source};
use crate::memory::watch::PAGE;
use relay::{keep_unstored, land_stretch};
use runs::changed_runs;

pub(crate) struct Shadow {
    pub(crate) buffer: ID3D12Resource,
    _life: Option<Life>,
    host_shape: std::sync::OnceLock<(u64, windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAGS)>,
    data: *mut u8,
    gpu: u64,
    buffer_gpu: u64,
    start: u64,
    len: u64,
    copied: Mutex<Vec<u64>>,
    watched: AtomicU8,
    pending: Mutex<Pending>,
    flights: Mutex<Flights>,
    before: Mutex<Option<Vec<u8>>>,
    used: AtomicU64,
    asked: [AtomicU64; 2],
    unsized_asks: AtomicU64,
    id: u64,
    card: Option<Card>,
    seen: AtomicU64,
    window: bool,
    skip_taken: bool,
    by_address: std::sync::atomic::AtomicBool,
    mapped: bool,
    owned: bool,
    in_a_shared_heap: bool,
    filled_once: std::sync::atomic::AtomicBool,
    taken: bool,
    pieces: bool,
    fed: bool,
    lines: Option<Lines>,
    uploaded: Option<Arc<crate::memory::buffer_objects::Object>>,
    object_direct: Option<Box<object_direct::Direct>>,
    object_pages: Option<Box<object_pages::Pages>>,
    readback: Option<Arc<crate::memory::copy_back::readbacks::Readback>>,
    held: crate::memory::finals::Held,
    direct: Option<crate::memory::hybrid::direct_reads::Opened>,
    asked_mask: AtomicU64,
    asked_frame: AtomicU64,
    lowered: std::sync::atomic::AtomicBool,
    newest_upload: AtomicU64,
    width: Option<u64>,
    direct_slab: Option<(u64, Arc<crate::memory::direct_slab::DirectLease>)>,
    _in_place: Option<Box<crate::memory::streamed::card_pieces::in_place::Place>>,
}

struct Lines {
    heap: windows::Win32::Graphics::Direct3D12::ID3D12Heap,
    below: u64,
    bytes: u64,
    made: Mutex<Vec<(u64, ID3D12Resource)>>,
    held: Held,
    _early: Option<Arc<crate::memory::unified::early::Early>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    OnTheCard,
    Mapped(usize),
    ByTheTitle,
}

pub(crate) const BELOW: u64 = 2 << 16;

fn grids_shared() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FED_GRIDS_SHARED").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "fed graphics heap: typed buffer views on an element of 12 bytes {} (COROQ_FED_GRIDS_SHARED)",
            if on { "share the same two buffers over the whole heap" } else { "have a buffer for each 64 KB they start in" }
        );
        on
    })
}

fn grid_line(offset: u64, element: u64, below: u64, shared: bool) -> Option<u64> {
    const LINE: u64 = 1 << 16;
    if element == 0 {
        return None;
    }
    let at = below.checked_add(offset)?;
    let top = at / LINE;
    (0..element.min(top + 1))
        .map(|j| if shared { j } else { top - j } * LINE)
        .find(|&from| from != below && (at - from).is_multiple_of(element))
}

struct Card {
    _life: Option<Life>,
    hash_life: std::sync::OnceLock<Option<Life>>,
    staging: ID3D12Resource,
    before: Mutex<Option<ID3D12Resource>>,
    dirty: Mutex<Vec<(usize, usize)>>,
    sent: Mutex<Vec<(usize, usize, u64)>>,
    size: u64,
}

pub(crate) static SMALL: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(crate) static MERGE_SETTLES: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(super) const CARD_LEAST: u64 = 1 << 20;
const CARD_MOST: u64 = 1024 << 20;

fn card_copy_limit() -> u64 {
    static BYTES: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *BYTES.get_or_init(|| {
        std::env::var("COROQ_CARD_BUFFERS_MB").ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .and_then(|mb| mb.checked_mul(1 << 20))
            .unwrap_or(CARD_MOST)
    })
}

static CARD_BYTES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

static CARDED: card_register::Register<Shadow> = card_register::Register::new();

pub(crate) static CARD_STATS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

pub(crate) fn card_stats() -> [u64; 10] {
    let mut out = [0u64; 10];
    for (i, stat) in CARD_STATS.iter().enumerate() {
        out[i] = stat.swap(0, Ordering::Relaxed);
    }
    out[7] = CARDED
        .lock()
        .iter()
        .filter(|w| w.strong_count() > 0)
        .count() as u64;
    out[8] = CARD_BYTES[0].load(Ordering::Relaxed);
    out[9] = CARD_BYTES[1].load(Ordering::Relaxed);
    out
}

pub(crate) fn card_hash_bytes(size: u64) -> u64 {
    (size / PIECE as u64 + 2) * 16
}

fn card_for(size: u64) -> Option<ID3D12Resource> {
    if size < CARD_LEAST || size >= 1 << 30 {
        return None;
    }
    let host = host()?;
    if !host.card_ready() {
        return None;
    }
    if CARD_BYTES[0].fetch_add(size, Ordering::Relaxed) + size > card_copy_limit()
        || !crate::memory::card_budget::may_place(size)
    {
        CARD_BYTES[0].fetch_sub(size, Ordering::Relaxed);
        return None;
    }
    let buffer = host.uav_buffer(crate::memory::host_pools::Pool::Copies, size);
    if buffer.is_none() {
        CARD_BYTES[0].fetch_sub(size, Ordering::Relaxed);
    }
    buffer
}

pub(crate) static RACE: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

pub(crate) fn race(kind: usize, what: impl FnOnce() -> String) {
    let n = RACE[kind].fetch_add(1, Ordering::Relaxed);
    static SAID: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
    if kind != 6 && SAID[kind].fetch_add(1, Ordering::Relaxed) < 8 {
        tracing::warn!(kind, count = n + 1, "shader-written bytes at risk: {}", what());
    }
}

static CARD_DIRTY_HINT: AtomicBool = AtomicBool::new(true);
static CARD_SENT_HINT: AtomicBool = AtomicBool::new(true);

fn card_hints() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_CARD_DIRTY_HINT").map_or(true, |v| v.trim() != "0"))
}

pub(crate) fn card_dirty(sent_as: u64) -> Vec<(Arc<Shadow>, Vec<(usize, usize)>)> {
    let mut out = Vec::new();
    let hinted = card_hints();
    if hinted && !CARD_DIRTY_HINT.swap(false, Ordering::AcqRel) && !CARD_SENT_HINT.load(Ordering::Acquire) {
        return out;
    }
    let mut carded = CARDED.lock();
    let fetched = RELAY_FETCHED.load(Ordering::Acquire);
    let mut sent_left = false;
    carded.retain(|weak| {
        let Some(shadow) = weak.upgrade() else {
            return false;
        };
        let ranges = shadow
            .card
            .as_ref()
            .map(|c| {
                let mut dirty = c.dirty.lock().unwrap_or_else(|e| e.into_inner());
                let ranges = std::mem::take(&mut *dirty);
                let mut sent = c.sent.lock().unwrap_or_else(|e| e.into_inner());
                sent.retain(|s| s.2 > fetched);
                sent.extend(ranges.iter().map(|&(a, b)| (a, b, sent_as)));
                sent_left |= !sent.is_empty();
                ranges
            })
            .unwrap_or_default();
        if !ranges.is_empty() {
            out.push((shadow, joined(ranges)));
        }
        true
    });
    if hinted {
        CARD_SENT_HINT.store(sent_left, Ordering::Release);
    }
    out
}

pub(crate) fn joined(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.sort_unstable();
    ranges.dedup_by(|next, prev| {
        if next.0 > prev.1 {
            return false;
        }
        prev.1 = prev.1.max(next.1);
        true
    });
    ranges
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CardSpan {
    pub(crate) from: u32,
    pub(crate) to: u32,
    pub(crate) first: u32,
    pub(crate) pieces: u32,
    pub(crate) skew: u32,
}

fn card_span_of(start: usize, from: usize, to: usize) -> CardSpan {
    let pieces = pieces_of(start, from, to);
    CardSpan {
        from: from as u32,
        to: to as u32,
        first: pieces.start as u32,
        pieces: pieces.len() as u32,
        skew: (start % PIECE) as u32,
    }
}

fn card_piece_of(start: usize, len: usize, span: &CardSpan, i: u32) -> (usize, usize) {
    let (lo, hi) = piece_at(start, len, (span.first + i) as usize);
    (lo.max(span.from as usize), hi.min(span.to as usize))
}

static PREPARED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn preparing(number: u64) {
    PREPARED.store(number, Ordering::Relaxed);
}

static RELAY_FETCHED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn relay_fetched(number: u64) {
    RELAY_FETCHED.fetch_max(number, Ordering::AcqRel);
}

type Noted = Vec<(usize, u64)>;

thread_local! {
    static WATCH_SCRATCH: std::cell::Cell<Noted> = const { std::cell::Cell::new(Vec::new()) };
}

struct Scratch {
    list: Noted,
    home: &'static std::thread::LocalKey<std::cell::Cell<Noted>>,
}

impl Scratch {
    fn take(home: &'static std::thread::LocalKey<std::cell::Cell<Noted>>) -> Self {
        let list = home.try_with(std::cell::Cell::take).unwrap_or_default();
        Self { list, home }
    }
}

impl std::ops::Deref for Scratch {
    type Target = Noted;
    fn deref(&self) -> &Noted {
        &self.list
    }
}

impl std::ops::DerefMut for Scratch {
    fn deref_mut(&mut self) -> &mut Noted {
        &mut self.list
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        use crate::host::Reuse;
        let mut list = std::mem::take(&mut self.list);
        list.reuse();
        let _ = self.home.try_with(|home| home.set(list));
    }
}

#[derive(Default)]
struct Pending {
    list: Vec<(usize, usize)>,
    set: crate::host::FastSet<(usize, usize)>,
    closed: crate::host::FastSet<(usize, usize)>,
}

impl Pending {
    fn contains(&self, range: &(usize, usize)) -> bool {
        self.set.contains(range)
    }

    fn push(&mut self, range: (usize, usize)) {
        if self.set.insert(range) {
            self.list.push(range);
        }
    }

    fn retain(&mut self, mut keep: impl FnMut(&(usize, usize)) -> bool) {
        let (set, closed) = (&mut self.set, &mut self.closed);
        self.list.retain(|r| {
            let kept = keep(r);
            if !kept {
                set.remove(r);
                closed.remove(r);
            }
            kept
        });
    }

    fn closed(&self, range: &(usize, usize)) -> bool {
        !self.closed.is_empty() && self.closed.contains(range)
    }
}

impl std::ops::Deref for Pending {
    type Target = [(usize, usize)];
    fn deref(&self) -> &[(usize, usize)] {
        &self.list
    }
}

#[derive(Default)]
struct Flights(crate::host::FastMap<(usize, usize), (u32, u64)>);

impl Flights {
    fn declare(&mut self, range: (usize, usize), number: u64) {
        let f = self.0.entry(range).or_insert((0, 0));
        if f.0 == 0 || f.1 != number {
            f.0 += 1;
            f.1 = number;
        }
    }

    fn done(&mut self, ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
        let mut free = Vec::new();
        for range in ranges {
            match self.0.get_mut(range) {
                Some(f) => {
                    f.0 = f.0.saturating_sub(1);
                    if f.0 == 0 {
                        self.0.remove(range);
                        free.push(*range);
                    }
                }
                None => free.push(*range),
            }
        }
        free
    }
}

fn merge_piece(now: &[u8], was: &[u8], title: &mut [u8], at: usize, runs: &mut Vec<(usize, usize)>) {
    for (a, n) in changed_runs(now, was) {
        let (card, title) = (&now[a..a + n], &mut title[a..a + n]);
        if title != card {
            title.copy_from_slice(card);
            runs.push((at + a, n));
        }
    }
}

fn store_runs(
    start: usize,
    bytes: &[u8],
    runs: &[(usize, usize)],
    mut missed: Option<&mut Vec<(usize, usize)>>,
) -> usize {
    let (Some(&(first, _)), Some(&(last, n))) = (runs.first(), runs.last()) else {
        return 0;
    };
    let mut stored = 0;
    crate::tape::landing_runs(start, bytes.as_ptr(), runs.iter().copied());
    let written = runs.iter().map(|&(a, n)| (a, a + n));
    crate::memory::watch::our_write_in(start, (first, last + n), written, || {
        for &(a, n) in runs {
            if crate::host::write_mapped((start + a) as *mut u8, bytes[a..a + n].as_ptr(), n) {
                stored += n;
            } else if let Some(missed) = missed.as_deref_mut() {
                missed.push((a, n));
            }
        }
    });
    #[cfg(feature = "diagnostics")]
    for (count, v) in STORED.iter().zip([1, runs.len(), last + n - first, stored]) {
        count.fetch_add(v as u64, Ordering::Relaxed);
    }
    stored
}

#[cfg(feature = "diagnostics")]
static STORED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn outside(from: usize, to: usize, mut skip: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    skip.sort_unstable();
    let mut out = Vec::new();
    let mut at = from;
    for (a, b) in skip {
        if b <= at {
            continue;
        }
        if a >= to {
            break;
        }
        if a > at {
            out.push((at, a));
        }
        at = at.max(b);
    }
    if at < to {
        out.push((at, to));
    }
    out
}

fn outside_ranges(ranges: &[(usize, usize)], mut skip: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    skip.sort_unstable();
    let mut pending = skip.as_slice();
    let mut out = Vec::with_capacity(ranges.len());
    for &(from, to) in ranges {
        let mut at = from;
        while let Some(&(a, b)) = pending.first() {
            if a >= to {
                break;
            }
            if a > at {
                out.push((at, a));
            }
            at = at.max(b);
            if b > to {
                break;
            }
            pending = &pending[1..];
        }
        if at < to {
            out.push((at, to));
        }
    }
    out
}

type CopyRuns = smallvec::SmallVec<[(usize, usize); 4]>;

static POOL: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

fn pooled(n: usize) -> Vec<u8> {
    let fit = {
        let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
        let most = n.saturating_mul(4).max(1 << 20);
        pool.iter()
            .enumerate()
            .filter(|(_, v)| v.capacity() >= n && v.capacity() <= most)
            .min_by_key(|(_, v)| v.capacity())
            .map(|(i, _)| i)
            .map(|i| pool.swap_remove(i))
    };
    let mut v = match fit {
        Some(v) => {
            POOL_COUNTS[0].fetch_add(1, Ordering::Relaxed);
            v
        }
        None => {
            POOL_COUNTS[1].fetch_add(1, Ordering::Relaxed);
            POOL_COUNTS[2].fetch_add(n as u64, Ordering::Relaxed);
            Vec::with_capacity(n)
        }
    };
    v.clear();
    v
}

static POOL_COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn pool_most() -> Option<usize> {
    let caps = crate::memory::commit::caps();
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        crate::memory::commit::say_cap(
            "snapshot pool",
            &match caps {
                Some(c) => format!(
                    "{} MB beside its largest buffer (an eighth of the least of the available memory and the commit margin, \
                     32 to 256 MB)",
                    c.snapshot_pool >> 20
                ),
                None => "512 MB in all with the largest, the fixed bound".to_owned(),
            },
        );
    });
    caps.map(|c| c.snapshot_pool as usize)
}

fn give_back(v: Vec<u8>) {
    let most = pool_most();
    let gone = {
        let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
        pool.push(v);
        pool_keep(&mut pool, most)
    };
    if !gone.is_empty() {
        POOL_COUNTS[3].fetch_add(gone.len() as u64, Ordering::Relaxed);
        POOL_COUNTS[4].fetch_add(gone.iter().map(|v| v.capacity() as u64).sum(), Ordering::Relaxed);
    }
    drop(gone);
}

fn pool_keep(pool: &mut Vec<Vec<u8>>, most: Option<usize>) -> Vec<Vec<u8>> {
    const BEFORE: usize = 512 << 20;
    pool.sort_by_key(|v| std::cmp::Reverse(v.capacity()));
    let mut gone = if pool.len() > 8 { pool.split_off(8) } else { Vec::new() };
    let mut total = 0usize;
    let kept: Vec<Vec<u8>> = std::mem::take(pool)
        .into_iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let first = i == 0;
            let fits = match most {
                Some(most) => {
                    if !first {
                        total = total.saturating_add(v.capacity());
                    }
                    first || total <= most
                }
                None => {
                    total = total.saturating_add(v.capacity());
                    first || total <= BEFORE
                }
            };
            if fits {
                Some(v)
            } else {
                gone.push(v);
                None
            }
        })
        .collect();
    *pool = kept;
    gone
}

pub(crate) fn pool_line() {
    let (kept, bytes, largest) = {
        let pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
        (pool.len(), pool.iter().map(|v| v.capacity() as u64).sum::<u64>(), pool.iter().map(|v| v.capacity()).max().unwrap_or(0))
    };
    let [found, made, made_bytes, let_go, let_go_bytes] = POOL_COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    tracing::info!(
        "snapshot pool: {kept} buffers kept, {} MB, the largest {} MB; since the last line {found} snapshots found a buffer \
         there, {made} made one ({} MB), {let_go} buffers let go by the bound ({} MB); the bound {} \
         (the caps on the commit margin)",
        bytes >> 20,
        largest >> 20,
        made_bytes >> 20,
        let_go_bytes >> 20,
        match pool_most() {
            Some(most) => format!("{} MB beside the largest", most >> 20),
            None => "512 MB in all with the largest, the fixed bound".to_owned(),
        },
    );
}

pub(crate) fn trim_pool() -> u64 {
    let gone = std::mem::take(&mut *POOL.lock().unwrap_or_else(|e| e.into_inner()));
    gone.iter().map(|v| v.capacity() as u64).sum()
}

const NOT_WATCHED: u8 = 2;

const DIFF_CHUNK: usize = 32;

fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    let len = a.len().min(b.len());
    let (a_chunks, a_tail) = a[..len].as_chunks::<DIFF_CHUNK>();
    let (b_chunks, b_tail) = b[..len].as_chunks::<DIFF_CHUNK>();
    let (offset, a, b) = match a_chunks.iter().zip(b_chunks).position(|(x, y)| x != y) {
        Some(i) => (i * DIFF_CHUNK, &a_chunks[i][..], &b_chunks[i][..]),
        None => (len - a_tail.len(), a_tail, b_tail),
    };
    a.iter().zip(b).position(|(x, y)| x != y).map(|i| offset + i)
}

fn last_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    let len = a.len().min(b.len());
    let (a_chunks, a_tail) = a[..len].as_chunks::<DIFF_CHUNK>();
    let (b_chunks, b_tail) = b[..len].as_chunks::<DIFF_CHUNK>();
    if let Some(i) = a_tail.iter().zip(b_tail).rposition(|(x, y)| x != y) {
        return Some(len - a_tail.len() + i);
    }
    let chunk = a_chunks.iter().zip(b_chunks).rposition(|(x, y)| x != y)?;
    a_chunks[chunk]
        .iter()
        .zip(&b_chunks[chunk])
        .rposition(|(x, y)| x != y)
        .map(|i| chunk * DIFF_CHUNK + i)
}

const PIECE: usize = 64 << 10;

type Job = Box<dyn FnOnce() + Send>;

struct Workers {
    jobs: Mutex<Vec<WideBatch>>,
    more: std::sync::Condvar,
}

struct WideBatch {
    id: u64,
    help: bool,
    jobs: std::collections::VecDeque<Job>,
}

thread_local! {
    static WIDE_BEHIND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn wide_behind() {
    WIDE_BEHIND.with(|b| b.set(true));
}

static WIDE_POOL: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

#[cfg(feature = "diagnostics")]
pub(crate) fn wide_stats() -> [u64; 7] {
    std::array::from_fn(|i| WIDE_POOL[i].swap(0, Ordering::Relaxed))
}

fn next_job(batches: &mut Vec<WideBatch>, of: Option<u64>, may_help: bool) -> Option<(u64, Job)> {
    let first = |help: bool| {
        batches.iter().position(|b| b.help == help && !b.jobs.is_empty() && of.is_none_or(|id| b.id == id))
    };
    let pick = first(false).or_else(|| may_help.then(|| first(true)).flatten())?;
    let batch = &mut batches[pick];
    let job = batch.jobs.pop_front().map(|job| (batch.id, job));
    batches.retain(|b| !b.jobs.is_empty());
    job
}

fn wide_threads(asked: Option<usize>, usable: usize, hybrid: Option<(usize, usize)>) -> (usize, usize) {
    let share = |processors: usize| (processors / 4).clamp(2, 6);
    match (asked, hybrid) {
        (Some(n), _) => (n, n),
        (None, Some((frame, slower))) => (share(frame), share((frame + slower).min(usable))),
        (None, None) => (share(usable), share(usable)),
    }
}

fn workers() -> &'static Workers {
    static WORKERS: std::sync::OnceLock<Workers> = std::sync::OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let workers = WORKERS.get_or_init(|| Workers {
        jobs: Mutex::new(Vec::new()),
        more: std::sync::Condvar::new(),
    });
    STARTED.call_once(|| {
        use crate::platform::processors;
        let asked = std::env::var("COROQ_WIDE_THREADS").ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .map(|n| n.clamp(1, 64));
        let (placed, n) = wide_threads(asked, processors::usable(), processors::hybrid());
        tracing::info!(
            threads = n,
            placed = placed.min(n),
            "wide refreshes: threads made, and those placed as frame threads; the others, on a hybrid processor only, \
             run on any of its cores (COROQ_WIDE_THREADS; COROQ_ECORE_BACKGROUND=0 places them all)"
        );
        for i in 0..n {
            let _ = std::thread::Builder::new().name(format!("coroq-wide-{i}")).spawn(move || {
                if i < placed {
                    crate::host::frame_thread();
                } else {
                    crate::host::unbound_frame_thread();
                }
                let workers = WORKERS.get().expect("made above");
                loop {
                    let job = {
                        let mut jobs = workers.jobs.lock().unwrap_or_else(|e| e.into_inner());
                        let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::Idle, 0);
                        loop {
                            if let Some((_, job)) = next_job(&mut jobs, None, true) {
                                break job;
                            }
                            jobs = workers.more.wait(jobs).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let _zone = coroq_telemetry::zone!("refresh job");
                    job();
                }
            });
        }
    });
    workers
}

static WIDE_CALLS: AtomicU64 = AtomicU64::new(0);

fn wide(jobs: Vec<Job>) {
    wide_by(jobs, Helps::Whoever);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Helps {
    Whoever,
    Itself,
}

fn wide_by(jobs: Vec<Job>, helps: Helps) {
    let _zone = coroq_telemetry::zone!("refreshes spread over threads");
    if jobs.len() < 2 {
        for job in jobs {
            job();
        }
        return;
    }
    let id = WIDE_CALLS.fetch_add(1, Ordering::Relaxed);
    let behind = WIDE_BEHIND.with(|b| b.get());
    let started = std::time::Instant::now();
    let workers = workers();
    let left = Arc::new((Mutex::new(jobs.len()), std::sync::Condvar::new()));
    {
        let mut queue = workers.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let jobs = jobs
            .into_iter()
            .map(|job| {
                let left = left.clone();
                Box::new(move || {
                    job();
                    let mut n = left.0.lock().unwrap_or_else(|e| e.into_inner());
                    *n -= 1;
                    if *n == 0 {
                        left.1.notify_all();
                    }
                }) as Job
            })
            .collect();
        queue.push(WideBatch { id, help: false, jobs });
    }
    workers.more.notify_all();
    loop {
        let job = {
            let mut queue = workers.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let job = next_job(&mut queue, (helps == Helps::Itself).then_some(id), false);
            if job.as_ref().is_some_and(|(of, _)| *of != id) {
                WIDE_POOL[6].fetch_add(1, Ordering::Relaxed);
            }
            job
        };
        match job {
            Some((_, job)) => {
                let _zone = coroq_telemetry::zone!("refresh job");
                job()
            }
            None => break,
        }
    }
    let ran = started.elapsed();
    let mut n = left.0.lock().unwrap_or_else(|e| e.into_inner());
    let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::WideWait, *n as u64);
    while *n > 0 {
        n = left.1.wait(n).unwrap_or_else(|e| e.into_inner());
    }
    drop(n);
    let at = if behind { 3 } else { 0 };
    WIDE_POOL[at].fetch_add(1, Ordering::Relaxed);
    WIDE_POOL[at + 1].fetch_add(started.elapsed().as_micros() as u64, Ordering::Relaxed);
    WIDE_POOL[at + 2].fetch_add(started.elapsed().saturating_sub(ran).as_micros() as u64, Ordering::Relaxed);
}

pub(crate) fn wide_run(jobs: Vec<Box<dyn FnOnce() + Send>>) {
    wide(jobs);
}

pub(crate) fn wide_scoped(jobs: Vec<Box<dyn FnOnce() + Send + '_>>) {
    scoped_by(jobs, Helps::Whoever);
}

pub(crate) fn wide_scoped_for_itself(jobs: Vec<Box<dyn FnOnce() + Send + '_>>) {
    scoped_by(jobs, Helps::Itself);
}

fn scoped_by(jobs: Vec<Box<dyn FnOnce() + Send + '_>>, helps: Helps) {
    let panicked: Mutex<Option<Box<dyn std::any::Any + Send>>> = Mutex::new(None);
    let caught: Vec<Box<dyn FnOnce() + Send + '_>> = jobs
        .into_iter()
        .map(|job| {
            let panicked = &panicked;
            Box::new(move || {
                if let Err(p) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)) {
                    panicked.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(p);
                }
            }) as Box<dyn FnOnce() + Send + '_>
        })
        .collect();
    let lent: Vec<Job> = caught.into_iter().map(|job| unsafe { lend(job) }).collect();
    wide_by(lent, helps);
    if let Some(p) = panicked.into_inner().unwrap_or_else(|e| e.into_inner()) {
        std::panic::resume_unwind(p);
    }
}

unsafe fn lend<'a>(job: Box<dyn FnOnce() + Send + 'a>) -> Job {
    unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + 'a>, Job>(job) }
}

const WIDE_JOB: usize = 1 << 20;

static SNAPS: Mutex<Vec<(usize, usize, usize)>> = Mutex::new(Vec::new());

pub(crate) fn take_snapshots() {
    let _zone = coroq_telemetry::zone!("snapshots of ranges shaders may write");
    let snaps = std::mem::take(&mut *SNAPS.lock().unwrap_or_else(|e| e.into_inner()));
    if snaps.is_empty() {
        return;
    }
    RACE[6].fetch_add(snaps.len() as u64, Ordering::Relaxed);
    #[cfg(feature = "diagnostics")]
    let _timed = Timed(std::time::Instant::now(), 9);
    #[cfg(feature = "diagnostics")]
    SNAP_STATS[8].fetch_add(1, Ordering::Relaxed);
    wide(copy_jobs(snaps));
}

#[cfg(feature = "diagnostics")]
static GAPS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[cfg(feature = "diagnostics")]
pub(crate) fn gaps_stats() -> [u64; 2] {
    std::array::from_fn(|i| GAPS[i].swap(0, Ordering::Relaxed))
}

#[cfg(feature = "diagnostics")]
static SNAP_STATS: [AtomicU64; 13] = [const { AtomicU64::new(0) }; 13];

#[cfg(feature = "diagnostics")]
pub(crate) fn snap_stats() -> [u64; 13] {
    std::array::from_fn(|i| SNAP_STATS[i].swap(0, Ordering::Relaxed))
}

#[cfg(feature = "diagnostics")]
struct Timed(std::time::Instant, usize);

#[cfg(feature = "diagnostics")]
impl Drop for Timed {
    fn drop(&mut self) {
        SNAP_STATS[self.1].fetch_add(self.0.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

fn locked<T>(m: &Mutex<T>, slot: usize) -> std::sync::MutexGuard<'_, T> {
    match m.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            #[cfg(feature = "diagnostics")]
            let waiting = std::time::Instant::now();
            let g = m.lock().unwrap_or_else(|e| e.into_inner());
            #[cfg(feature = "diagnostics")]
            SNAP_STATS[slot].fetch_add(waiting.elapsed().as_micros() as u64, Ordering::Relaxed);
            #[cfg(not(feature = "diagnostics"))]
            let _ = slot;
            g
        }
    }
}

fn copy_jobs(copies: Vec<(usize, usize, usize)>) -> Vec<Job> {
    let mut jobs: Vec<Job> = Vec::new();
    let mut group: Vec<(usize, usize, usize)> = Vec::new();
    let mut bytes = 0;
    let flush = |group: &mut Vec<(usize, usize, usize)>, jobs: &mut Vec<Job>| {
        let group = std::mem::take(group);
        if !group.is_empty() {
            jobs.push(Box::new(move || {
                for (src, dst, len) in group {
                    unsafe { std::ptr::copy_nonoverlapping(src as *const u8, dst as *mut u8, len) };
                }
            }));
        }
    };
    for (src, dst, len) in copies {
        let mut at = 0;
        while at < len {
            let n = (WIDE_JOB - bytes).min(len - at);
            group.push((src + at, dst + at, n));
            at += n;
            bytes += n;
            if bytes >= WIDE_JOB {
                flush(&mut group, &mut jobs);
                bytes = 0;
            }
        }
    }
    flush(&mut group, &mut jobs);
    jobs
}

pub(crate) fn find_all(work: &[(Arc<Shadow>, usize, usize)]) -> Vec<Vec<(usize, usize)>> {
    let _zone = coroq_telemetry::zone!("what shaders wrote: find changed pieces");
    let scans = work
        .iter()
        .map(|(shadow, address, end)| {
            let (from, to) = shadow.inside(*address, end.saturating_sub(*address));
            if shadow.direct.is_some() {
                return (0, 0, 0, 0, 0);
            }
            match shadow.before.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                Some(before) => (shadow.data as usize, before.as_ptr() as usize, shadow.start as usize, from, to),
                None => {
                    if from < to {
                        let id = shadow.id;
                        race(4, || format!("copy {id}: compare of {address:#x}..{end:#x} found no snapshot"));
                    }
                    (0, 0, 0, 0, 0)
                }
            }
        })
        .collect();
    find_pieces(scans)
}

fn find_pieces(scans: Vec<(usize, usize, usize, usize, usize)>) -> Vec<Vec<(usize, usize)>> {
    type Found = Vec<(usize, usize, Vec<(usize, usize)>)>;
    type Part = (usize, usize, usize, usize, usize, usize, usize);
    let found: Arc<Mutex<Found>> = Arc::default();
    let mut jobs: Vec<Job> = Vec::new();
    let mut group: Vec<Part> = Vec::new();
    let mut bytes = 0;
    let flush = |group: &mut Vec<Part>, jobs: &mut Vec<Job>| {
        let group = std::mem::take(group);
        if group.is_empty() {
            return;
        }
        let found = found.clone();
        jobs.push(Box::new(move || {
            let mut mine: Found = Vec::with_capacity(group.len());
            for (data, before, start, from, to, which, place) in group {
                let mut pieces = Vec::new();
                let mut at = from;
                while at < to {
                    let n = (PIECE - (start + at) % PIECE).min(to - at);
                    let (now, old) = unsafe {
                        (
                            std::slice::from_raw_parts((data + at) as *const u8, n),
                            std::slice::from_raw_parts((before + at) as *const u8, n),
                        )
                    };
                    if now != old {
                        pieces.push((at, n));
                    }
                    at += n;
                }
                mine.push((which, place, pieces));
            }
            found.lock().unwrap_or_else(|e| e.into_inner()).extend(mine);
        }));
    };
    let count = scans.len();
    for (which, (data, before, start, from, to)) in scans.into_iter().enumerate() {
        let (mut at, mut place) = (from, 0);
        while at < to {
            let room = (WIDE_JOB - bytes).max(PIECE);
            let mut next = (at + room).min(to);
            if next < to {
                next -= (start + next) % PIECE;
                if next <= at {
                    next = (at + PIECE - (start + at) % PIECE).min(to);
                }
            }
            group.push((data, before, start, at, next, which, place));
            bytes += next - at;
            place += 1;
            at = next;
            if bytes >= WIDE_JOB {
                flush(&mut group, &mut jobs);
                bytes = 0;
            }
        }
    }
    flush(&mut group, &mut jobs);
    wide(jobs);
    let mut found = std::mem::take(&mut *found.lock().unwrap_or_else(|e| e.into_inner()));
    found.sort_unstable_by_key(|f| (f.0, f.1));
    let mut out = vec![Vec::new(); count];
    for (which, _, pieces) in found {
        out[which].extend(pieces);
    }
    out
}

static BACK_CLASS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

pub(crate) fn back_line(frames: f64) {
    #[cfg(feature = "diagnostics")]
    {
        let s = STORED.each_ref().map(|c| c.swap(0, Ordering::Relaxed) as f64 / frames);
        if s[0] > 0.0 {
            tracing::debug!(
                "what the card changed, stored into title memory per frame: {:.1} stores of {:.1} runs, {:.1} KB stored \
                 of {:.1} KB from each store's first run to its last",
                s[0],
                s[1],
                s[3] / 1024.0,
                s[2] / 1024.0,
            );
        }
    }
    let c: Vec<f64> = BACK_CLASS.iter().map(|c| c.swap(0, Ordering::Relaxed) as f64 / frames).collect();
    if c.iter().all(|&v| v == 0.0) {
        return;
    }
    let mb = |v: f64| v / (1 << 20) as f64;
    tracing::debug!(
        "shader writes looked for on the CPU per frame: {:.1} MB compared in {:.0} ranges of windows outside buffers ({:.1} MB \
         snapshotted), {:.1} MB in {:.0} ranges of title buffers' copies ({:.1} MB snapshotted), of them {:.1} MB in copies \
         of 1 MiB or more (the card would look there)",
        mb(c[2]),
        c[5],
        mb(c[0]),
        mb(c[3]),
        c[6],
        mb(c[1]),
        mb(c[4]),
    );
}

fn back_piece(
    host: &mut [u8],
    old: &[u8],
    title: &mut Vec<u8>,
    runs: &mut Vec<(usize, usize)>,
    read: impl FnOnce(usize, &mut [u8]) -> bool,
) -> Option<usize> {
    let first = first_difference(host, old)?;
    let last = last_difference(host, old).unwrap_or(first);
    let n = last + 1 - first;
    let (host, old) = (&mut host[first..=last], &old[first..=last]);
    title.clear();
    title.resize(n, 0);
    if !read(first, title) {
        return None;
    }
    runs.clear();
    merge_piece(host, old, title, 0, runs);
    host.copy_from_slice(title);
    (!runs.is_empty()).then_some(first)
}

static MERGED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(crate) fn merged_stats() -> [u64; 3] {
    [0, 1, 2].map(|i| MERGED[i].swap(0, Ordering::Relaxed))
}

pub(crate) static LIVE: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

static OWNED_LIVE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(crate) fn owned_copies() -> [u64; 3] {
    std::array::from_fn(|i| OWNED_LIVE[i].load(Ordering::Relaxed))
}

#[cfg(feature = "diagnostics")]
pub(crate) fn owned_in(from: u64, to: u64) -> Vec<(u64, u64, bool)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut add = |s: &Arc<Shadow>| {
        if s.owned && !s.taken && !s.fed && !s.pieces && s.uploaded.is_none() && s.direct.is_none() && seen.insert(Arc::as_ptr(s) as usize) {
            out.push((s.start, s.len, s.window));
        }
    };
    for entry in buffers().map().range((from, 0)..(to, 0)) {
        if let Some(s) = &entry.1.shadow {
            add(s);
        }
    }
    for s in LOOSE.lock().unwrap_or_else(|e| e.into_inner()).range((from, 0)..(to, 0)) {
        add(s.1);
    }
    out
}

static TAKEN_LIVE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(crate) fn taken_copies() -> [u64; 2] {
    std::array::from_fn(|i| TAKEN_LIVE[i].load(Ordering::Relaxed))
}

static UPLOADED_LIVE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(crate) fn uploaded_copies() -> [u64; 2] {
    std::array::from_fn(|i| UPLOADED_LIVE[i].load(Ordering::Relaxed))
}

impl Drop for Shadow {
    fn drop(&mut self) {
        super::census_paths::dropped(self);
        if self.pieces {
            return;
        }
        LIVE[0].fetch_sub(1, Ordering::Relaxed);
        LIVE[1].fetch_sub(self.len, Ordering::Relaxed);
        let window = self.window;
        if self.direct.is_some() {
            crate::memory::hybrid::direct_reads::closed(self.len);
        } else if self.uploaded.is_some() {
            UPLOADED_LIVE[0].fetch_sub(1, Ordering::Relaxed);
            UPLOADED_LIVE[1].fetch_sub(self.copy_width(), Ordering::Relaxed);
        } else if self.fed {
        } else if self.owned {
            OWNED_LIVE[0].fetch_sub(1, Ordering::Relaxed);
            OWNED_LIVE[1].fetch_sub(self.copy_width(), Ordering::Relaxed);
            if window {
                OWNED_LIVE[2].fetch_sub(1, Ordering::Relaxed);
            }
            if self.taken {
                TAKEN_LIVE[0].fetch_sub(1, Ordering::Relaxed);
                TAKEN_LIVE[1].fetch_sub(self.copy_width(), Ordering::Relaxed);
            }
        } else if self.card.is_none() && !window && self.len.next_multiple_of(1 << 16) < CARD_LEAST {
            SMALL[0].fetch_sub(1, Ordering::Relaxed);
        }
        if let Some(card) = &mut self.card {
            CARD_BYTES[0].fetch_sub(card.size, Ordering::Relaxed);
            if card.before.get_mut().unwrap_or_else(|e| e.into_inner()).is_some() {
                CARD_BYTES[1].fetch_sub(card_hash_bytes(card.size), Ordering::Relaxed);
            }
        }
    }
}

fn pieces_of(start: usize, from: usize, to: usize) -> std::ops::Range<usize> {
    let first = start / PIECE;
    (start + from) / PIECE - first..(start + to - 1) / PIECE - first + 1
}

fn piece_at(start: usize, len: usize, piece: usize) -> (usize, usize) {
    let first = start / PIECE;
    let lo = ((first + piece) * PIECE).saturating_sub(start);
    let hi = ((first + piece + 1) * PIECE - start).min(len);
    (lo, hi)
}

static LET_GO: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[cfg(feature = "diagnostics")]
pub(crate) fn windows() -> [u64; 3] {
    let asked: u64 = {
        let loose = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
        loose
            .values()
            .map(|s| {
                let low = s.asked[0].load(Ordering::Relaxed);
                let high = s.asked[1].load(Ordering::Relaxed);
                high.saturating_sub(low)
            })
            .sum()
    };
    [LET_GO[0].load(Ordering::Relaxed), LET_GO[1].load(Ordering::Relaxed), asked]
}

#[cfg(feature = "diagnostics")]
pub(crate) fn window_use() -> [u64; 7] {
    let mut out = [0u64; 7];
    let loose = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
    for s in loose.values() {
        let copied = s.copied.lock().unwrap_or_else(|e| e.into_inner());
        let pages = copied.iter().filter(|&&at| at != 0).count() as u64;
        out[0] += (pages * PAGE as u64).min(s.len);
        if crate::host::references(&s.buffer) > 1 {
            out[1] += 1;
            out[2] += s.len;
        }
        if Arc::strong_count(s) > 1 {
            out[3] += 1;
            out[4] += s.len;
        }
        if s.unsized_asks.load(Ordering::Relaxed) > 0 {
            out[5] += 1;
            out[6] += s.len;
        }
    }
    out
}

const RELIEF_IDLE_MS: u64 = 2_000;

pub(crate) fn let_go_idle() {
    census::report();
    const IDLE_FRAMES: u64 = 4;
    let card_limit = card_window_limit(crate::memory::card_budget::figures());
    let gone: Vec<Arc<Shadow>> = {
        let mut map = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
        if map.is_empty() {
            return;
        }
        let idle_ms = if crate::submission::allocators::oom::relieving() {
            RELIEF_IDLE_MS
        } else {
            crate::host::ram_idle_ms(crate::host::available_physical_ram())
        };
        let idle: Vec<(u64, u64)> = map
            .iter()
            .filter(|(_, s)| {
                let limit = if s.mapped || s.card.is_some() { idle_ms.min(card_limit) } else { idle_ms };
                !s.owned
                    && Arc::strong_count(s) == 1
                    && crate::host::long_ago(s.used.load(Ordering::Relaxed), limit, IDLE_FRAMES)
                    && crate::host::references(&s.buffer) == 1
            })
            .map(|(key, _)| *key)
            .collect();
        idle.into_iter().filter_map(|key| map.remove(&key)).collect()
    };
    if !gone.is_empty() {
        let (went, bytes) = (gone.len(), gone.iter().map(|s| s.len).sum::<u64>());
        crate::host::trail(|| {
            format!("sweep: {went} host copies of windows of title memory let go ({} KiB), held by no list and no slot", bytes >> 10)
        });
    }
    for shadow in gone {
        LET_GO[0].fetch_add(1, Ordering::Relaxed);
        LET_GO[1].fetch_add(shadow.len, Ordering::Relaxed);
        crate::host::retire(shadow);
    }
}

const CARD_WINDOW_IDLE_MS: u64 = 2_000;

fn card_window_let_go() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_CARD_WINDOW_LET_GO").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            idle_ms = CARD_WINDOW_IDLE_MS,
            "host copies: windows of title memory in card memory {} (COROQ_CARD_WINDOW_LET_GO)",
            if on {
                "are let go after 2 s unused while the card's use and its reserve reach its target, as the other \
                 windows after their memory-dependent wait otherwise"
            } else {
                "wait as long as the other windows"
            }
        );
        on
    })
}

fn card_window_limit(figures: Option<crate::memory::card_budget::Figures>) -> u64 {
    let near = figures
        .filter(|f| f.budget != 0)
        .is_some_and(|f| f.used.saturating_add(f.reserve()) >= f.optional_target());
    if near && card_window_let_go() { CARD_WINDOW_IDLE_MS } else { u64::MAX }
}

pub(crate) fn census() -> [u64; 16] {
    let mut out = [0u64; 16];
    out[0] = LIVE[0].load(Ordering::Relaxed);
    out[1] = LIVE[1].load(Ordering::Relaxed);
    {
        let loose = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
        let mut seen = std::collections::HashSet::new();
        for s in loose.values().filter(|s| seen.insert(Arc::as_ptr(s) as usize)) {
            out[2] += 1;
            out[3] += s.len;
            out[4] += s.asked[1].load(Ordering::Relaxed).saturating_sub(s.asked[0].load(Ordering::Relaxed)).min(s.len);
            let pages = s.copied.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|&&at| at != 0).count() as u64;
            out[5] += (pages * PAGE as u64).min(s.len);
            if s.unsized_asks.load(Ordering::Relaxed) > 0 {
                out[6] += s.len;
            }
            if crate::host::references(&s.buffer) > 1 {
                out[7] += s.len;
            }
        }
    }
    out[8] = LET_GO[0].load(Ordering::Relaxed);
    out[9] = LET_GO[1].load(Ordering::Relaxed);
    {
        let pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
        out[14] = pool.len() as u64;
        out[15] = pool.iter().map(|v| v.capacity() as u64).sum();
    }
    let carded: Vec<Arc<Shadow>> = CARDED
        .lock()
        .iter()
        .filter_map(std::sync::Weak::upgrade)
        .collect();
    for s in carded {
        if let Some(card) = &s.card {
            out[10] += 1;
            out[11] += card.size;
            if card.before.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                out[12] += 1;
                out[13] += card.size;
            }
        }
        if Arc::strong_count(&s) == 1 {
            crate::host::retire(s);
        }
    }
    out
}

pub(crate) fn windows_fill() -> Vec<(u64, u64, u64)> {
    let loose = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
    let mut seen = std::collections::HashSet::new();
    loose
        .values()
        .filter(|s| seen.insert(Arc::as_ptr(s) as usize))
        .map(|s| {
            let (copied, pages) = s.pages_copied(0, s.len);
            (s.len, copied, pages)
        })
        .collect()
}

unsafe impl Send for Shadow {}
unsafe impl Sync for Shadow {}

impl Shadow {
    pub(crate) fn pages_copied(&self, at: u64, len: u64) -> (u64, u64) {
        let page = PAGE as u64;
        let base = self.start / page;
        let copied = self.copied.lock().unwrap_or_else(|e| e.into_inner());
        let end = ((self.start + at + len).div_ceil(page) - base).min(copied.len() as u64) as usize;
        let first = (((self.start + at) / page).saturating_sub(base) as usize).min(end);
        (copied[first..end].iter().filter(|&&c| c != 0).count() as u64, (end - first) as u64)
    }

    pub(crate) fn gpu(&self, address: u64) -> u64 {
        if let Some((_, lease)) = &self.direct_slab {
            crate::memory::direct_slab::note_view_lease(lease);
        }
        self.gpu + (crate::memory::fed_heap::frame_pages::title_side(address as usize) as u64 - self.start)
    }

    pub(crate) fn direct_lease(&self) -> Option<&Arc<crate::memory::direct_slab::DirectLease>> {
        self.direct_slab.as_ref().map(|(_, lease)| lease)
    }

    pub(crate) fn buffer_gpu(&self) -> u64 {
        self.buffer_gpu
    }

    pub(crate) fn span(&self) -> (u64, u64) {
        (self.start, self.len)
    }

    fn base_offset(&self) -> u64 {
        self.gpu - self.buffer_gpu
    }

    pub(crate) fn offset_in(&self, address: u64) -> Option<u64> {
        address.checked_sub(self.start).filter(|&at| at < self.len).map(|at| self.base_offset() + at)
    }

    pub(crate) fn left(&self, address: u64) -> u64 {
        (self.start + self.len).saturating_sub(address)
    }

    pub(crate) fn room(&self, address: u64) -> u64 {
        let width = if self.owned { self.copy_width() } else { self.len };
        (self.start + width).saturating_sub(address)
    }

    pub(crate) fn copy_width(&self) -> u64 {
        let own = || self.width.unwrap_or(self.len.next_multiple_of(1 << 16));
        self.direct_slab.as_ref().map_or_else(own, |s| s.0)
    }

    pub(crate) fn unwatched(&self) -> bool {
        self.watched.load(Ordering::Relaxed) == NOT_WATCHED
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn used_again(&self) {
        if self.window {
            crate::host::note_used(&self.used);
        }
        self.note_card_use();
    }

    fn note_card_use(&self) {
        if self.card.is_none() {
            return;
        }
        crate::host::note_used(&self.used);
        if self.lowered.load(Ordering::Relaxed) && self.lowered.swap(false, Ordering::Relaxed) {
            crate::memory::host_pools::cold_priority(&self.buffer, true);
        }
    }

    pub(crate) fn used_by(self: &Arc<Self>, list: &HostList, address: u64, len: u64, ask: crate::diag::refresh_asks::Ask) {
        self.used_again();
        self.note_asked();
        if let Some(object) = &self.uploaded
            && object.lock_open()
            && list.note_open_use(object)
        {
            #[cfg(feature = "diagnostics")]
            crate::memory::buffer_objects::rings::used(object, address, len, len.min(self.start + self.len - address), ask.who_words());
        }
        #[cfg(not(feature = "diagnostics"))]
        let _ = (address, len, ask);
    }

    pub(crate) fn window(&self) -> bool {
        self.window
    }

    pub(crate) fn offset(&self, address: u64) -> u64 {
        self.gpu(address) - self.buffer_gpu
    }

    pub(crate) fn refresh(self: &Arc<Self>, list: &HostList, address: u64, len: u64, ask: crate::diag::refresh_asks::Ask) {
        let _zone = coroq_telemetry::zone_fine!("mirror: refresh asked");
        if self.owned {
            self.owned_use(list, address, len, ask);
            return;
        }
        self.note_card_use();
        let len = len.min(self.start + self.len - address);
        list.defer_refresh(self, address as usize, len as usize, ask);
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn refresh_asked(self: &Arc<Self>, list: &HostList, address: u64, len: u64) -> bool {
        if self.owned {
            return list.holds_copy(self);
        }
        let len = len.min(self.start + self.len - address);
        list.refresh_asked(self, address as usize, len as usize)
    }

    pub(crate) fn only_held(&self) -> bool {
        self.owned
    }

    pub(crate) fn in_a_shared_heap(&self) -> bool {
        self.in_a_shared_heap
    }

    pub(crate) fn is_filled_once(&self) -> bool {
        self.filled_once.load(Ordering::Relaxed)
    }

    pub(crate) fn is_filled_once_from_now_on(&self) -> bool {
        !self.is_filled_once() && !self.filled_once.swap(true, Ordering::Relaxed)
    }

    pub(crate) fn range(&self) -> (u64, u64) {
        (self.start, self.len)
    }

    fn note_asked(&self) {
        if self.uploaded.is_none() || !crate::memory::hybrid::direct_reads::by_warmth() {
            return;
        }
        let frame = crate::submission::frame::current();
        if self.asked_frame.load(Ordering::Relaxed) == frame && self.asked_mask.load(Ordering::Relaxed) & 1 != 0 {
            return;
        }
        let last = self.asked_frame.swap(frame, Ordering::Relaxed);
        let age = frame.saturating_sub(last);
        let mask = self.asked_mask.load(Ordering::Relaxed);
        let mask = if age >= 64 { 0 } else { mask << age };
        self.asked_mask.store(mask | 1, Ordering::Relaxed);
    }

    fn asked_lately(&self, frame: u64) -> (u32, u64) {
        let age = frame.saturating_sub(self.asked_frame.load(Ordering::Relaxed));
        let mask = self.asked_mask.load(Ordering::Relaxed);
        (if age >= 64 { 0 } else { (mask << age).count_ones() }, age)
    }

    pub(crate) fn owned_use(self: &Arc<Self>, list: &HostList, address: u64, asked: u64, ask: crate::diag::refresh_asks::Ask) -> bool {
        let first = list.hold_copy(self);
        self.asked_while_held(list, address, asked, ask);
        first
    }

    pub(crate) fn asks_more_than_a_hold(&self) -> bool {
        !self.owned || self.uploaded.is_some() || cfg!(feature = "diagnostics") && !self.fed
    }

    pub(crate) fn asked_while_held(self: &Arc<Self>, list: &HostList, address: u64, asked: u64, ask: crate::diag::refresh_asks::Ask) {
        let len = asked.min(self.start + self.len - address);
        if let Some(object) = &self.uploaded {
            self.note_asked();
            if object.lock_open() && list.note_open_use(object) {
                #[cfg(feature = "diagnostics")]
                crate::memory::buffer_objects::rings::used(object, address, asked, len, ask.who_words());
            }
            #[cfg(not(feature = "diagnostics"))]
            let _ = (address, len, asked, ask);
            return;
        }
        if self.fed {
            return;
        }
        #[cfg(feature = "diagnostics")]
        crate::memory::regions::kept(address as usize, len as usize);
        #[cfg(not(feature = "diagnostics"))]
        let _ = (address, len);
    }

    pub(crate) fn refresh_exact(self: &Arc<Self>, list: &HostList, address: u64, len: u64, ask: crate::diag::refresh_asks::Ask) {
        let _zone = coroq_telemetry::zone_fine!("mirror: exact refresh asked");
        if self.owned {
            self.owned_use(list, address, len, ask);
            return;
        }
        self.note_card_use();
        let len = len.min(self.start + self.len - address);
        list.defer_exact(self, address as usize, len as usize, ask);
    }

    pub(crate) fn host_shape(&self) -> (u64, windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAGS) {
        *self.host_shape.get_or_init(|| {
            let d = unsafe { self.buffer.GetDesc() };
            let end = self.direct_slab.as_ref().map_or(d.Width, |(width, _)| self.base_offset() + *width);
            (end, d.Flags)
        })
    }

    fn new(buffer: ID3D12Resource, data: *mut u8, gpu: u64, start: u64, len: u64) -> Shadow {
        let pages = (start + len).div_ceil(PAGE as u64) - start / PAGE as u64;
        LIVE[0].fetch_add(1, Ordering::Relaxed);
        LIVE[1].fetch_add(len, Ordering::Relaxed);
        Shadow {
            buffer,
            _life: None,
            host_shape: std::sync::OnceLock::new(),
            data,
            gpu,
            buffer_gpu: gpu,
            start,
            len,
            copied: Mutex::new(vec![0; pages as usize]),
            watched: AtomicU8::new(0),
            pending: Mutex::default(),
            flights: Mutex::default(),
            before: Mutex::default(),
            used: AtomicU64::new(crate::host::moment()),
            asked: [AtomicU64::new(u64::MAX), AtomicU64::new(0)],
            unsized_asks: AtomicU64::new(0),
            id: {
                static NEXT: AtomicU64 = AtomicU64::new(1);
                NEXT.fetch_add(1, Ordering::Relaxed)
            },
            card: None,
            seen: AtomicU64::new(u64::MAX),
            window: false,
            skip_taken: false,
            by_address: std::sync::atomic::AtomicBool::new(false),
            mapped: false,
            owned: false,
            in_a_shared_heap: false,
            filled_once: std::sync::atomic::AtomicBool::new(false),
            taken: false,
            pieces: false,
            fed: false,
            lines: None,
            uploaded: None,
            object_direct: None,
            object_pages: None,
            readback: None,
            held: Default::default(),
            direct: None,
            asked_mask: AtomicU64::new(0),
            asked_frame: AtomicU64::new(crate::submission::frame::current()),
            lowered: std::sync::atomic::AtomicBool::new(false),
            newest_upload: AtomicU64::new(0),
            width: None,
            direct_slab: None,
            _in_place: None,
        }
    }

    fn direct_copy(start: u64, len: u64, slice: crate::memory::direct_slab::DirectAlloc) -> Shadow {
        let mut shadow = Shadow::new(slice.buffer, std::ptr::null_mut(), slice.gpu, start, len);
        shadow.buffer_gpu = slice.gpu - slice.base_offset;
        shadow.direct_slab = Some((slice.alloc_len, slice.lease));
        shadow
    }

    pub(crate) fn pieces(buffer: ID3D12Resource, start: u64, len: u64) -> Shadow {
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        let mut shadow = Shadow::new(buffer, std::ptr::null_mut(), gpu, start, 0);
        LIVE[0].fetch_sub(1, Ordering::Relaxed);
        shadow.len = len;
        *shadow.watched.get_mut() = NOT_WATCHED;
        shadow.owned = true;
        shadow.pieces = true;
        shadow
    }

    pub(crate) fn piece_in_place(place: crate::memory::streamed::card_pieces::in_place::Place, start: u64) -> Shadow {
        let mut shadow = Shadow::pieces(place.buffer().clone(), start, place.len());
        shadow._in_place = Some(Box::new(place));
        shadow
    }

    pub(crate) fn pieces_buffer(&self) -> bool {
        self.pieces
    }

    fn owned_copy(start: u64, len: u64, window: bool) -> Option<Shadow> {
        let size = len.next_multiple_of(1 << 16);
        let pooled = if window { None } else { crate::memory::alias_pool::buffer(start as usize, size) }.and_then(|(heap, offset)| {
            let buffer = host()?.uav_buffer_from(&heap, offset, size).filter(|buffer| crate::memory::alias_pool::hold(buffer, &heap));
            if buffer.is_none() {
                crate::memory::alias_pool::refused();
            }
            buffer
        });
        let in_a_shared_heap = pooled.is_some();
        let taken = !window && crate::memory::regions::in_taken(start as usize, len as usize);
        let readback = taken.then(|| crate::memory::copy_back::readbacks::of(start as usize, len as usize)).flatten();
        let rewritten = pooled.is_none() && taken && readback.is_none() && taken_direct::rewritten(start as usize);
        let mapped = rewritten.then(|| {
            let width = crate::memory::heaps::copy_width(len);
            host()?.card_mapped_uav_buffer(crate::memory::host_pools::Pool::Copies, width)
        });
        let mapped = mapped.flatten();
        let mut shadow = if pooled.is_none()
            && mapped.is_none()
            && taken
            && len <= crate::memory::direct_slab::MAX_PAYLOAD
            && crate::memory::regions::pool_range_of(start as usize).is_none()
            && let Some(slice) = crate::memory::direct_slab::alloc(crate::memory::direct_slab::PoolKind::Taken, len, readback.is_some())
        {
            Shadow::direct_copy(start, len, slice)
        } else {
            let width = pooled.is_none().then(|| crate::memory::heaps::copy_width(len));
            let (buffer, map) = match (pooled, mapped) {
                (Some(buffer), _) => (buffer, None),
                (None, Some((buffer, map))) => (buffer, Some(map)),
                (None, None) => (host()?.owned_copy_buffer(width.unwrap_or(size))?, None),
            };
            crate::host::name(&buffer, || format!("title memory {start:#x}+{len:#x}, the GPU's"));
            let gpu = unsafe { buffer.GetGPUVirtualAddress() };
            let mut shadow = Shadow::new(buffer, std::ptr::null_mut(), gpu, start, len);
            shadow.object_direct = map.map(|map| Box::new(object_direct::Direct::new(map)));
            shadow.width = width;
            shadow._life = width.and_then(|width| Life::of_copy(Source::Owned, len, width));
            shadow
        };
        *shadow.watched.get_mut() = NOT_WATCHED;
        shadow.window = window;
        shadow.owned = true;
        shadow.in_a_shared_heap = in_a_shared_heap;
        shadow.taken = taken;
        shadow.readback = readback;
        shadow.object_pages = if taken && shadow.readback.is_none() { object_pages::Pages::of_taken(len as usize) } else { None };
        let width = shadow.copy_width();
        OWNED_LIVE[0].fetch_add(1, Ordering::Relaxed);
        OWNED_LIVE[1].fetch_add(width, Ordering::Relaxed);
        if window {
            OWNED_LIVE[2].fetch_add(1, Ordering::Relaxed);
        }
        if taken {
            TAKEN_LIVE[0].fetch_add(1, Ordering::Relaxed);
            TAKEN_LIVE[1].fetch_add(width, Ordering::Relaxed);
        }
        tracing::trace!(
            start = format_args!("{start:#x}"),
            len,
            window,
            "host copy: of memory the GPU owns, made in the card's memory"
        );
        Some(shadow)
    }

    pub(crate) fn owned(&self) -> bool {
        self.owned && self.uploaded.is_none() && !self.fed && self.direct.is_none()
    }

    pub(crate) fn stands_apart(&self) -> bool {
        !self.window && self.direct.is_none() && self.direct_slab.is_none() && !self.is_the_titles()
    }

    fn fed_copy(start: u64, len: u64) -> Option<Shadow> {
        let size = len.next_multiple_of(1 << 16);
        let host = host()?;
        let pool = crate::memory::host_pools::Pool::FedHeap;
        let the_titles = crate::memory::fed_heap::title_memory::opened(start, size);
        let mapped = (the_titles.is_none() && crate::memory::fed_heap::in_place_asked())
            .then(|| host.uav_buffer_in_mapped_heap(pool, size, BELOW))
            .flatten();
        let (buffer, heap, below, held, early) = match (the_titles, mapped) {
            (Some(opened), _) => (opened.buffer, opened.heap, opened.offset, Held::ByTheTitle, Some(opened.early)),
            (None, Some((buffer, heap, data))) => (buffer, heap, BELOW, Held::Mapped(data as usize), None),
            (None, None) => {
                let (buffer, heap) = host.uav_buffer_in_heap(pool, size, BELOW)?;
                (buffer, heap, BELOW, Held::OnTheCard, None)
            }
        };
        let place = if held == Held::ByTheTitle { "where the title writes it" } else { "fed in the card's memory" };
        crate::host::name(&buffer, || format!("the title's graphics heap {start:#x}+{len:#x}, {place}"));
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        let mut shadow = Shadow::new(buffer, std::ptr::null_mut(), gpu, start, len);
        *shadow.watched.get_mut() = NOT_WATCHED;
        shadow.owned = true;
        shadow.fed = true;
        shadow.lines = Some(Lines { heap, below, bytes: size, made: Mutex::new(Vec::new()), held, _early: early });
        Some(shadow)
    }

    pub(crate) fn fed_mapping(&self) -> Option<*mut u8> {
        match self.lines.as_ref()?.held {
            Held::Mapped(at) => Some(at as *mut u8),
            Held::OnTheCard | Held::ByTheTitle => None,
        }
    }

    pub(crate) fn is_the_titles(&self) -> bool {
        self.lines.as_ref().is_some_and(|lines| lines.held == Held::ByTheTitle)
    }

    pub(crate) fn has_grids(&self) -> bool {
        self.lines.is_some()
    }

    pub(crate) fn on_element(&self, address: u64, element: u64) -> Option<(ID3D12Resource, u64, u64)> {
        let lines = self.lines.as_ref()?;
        let offset = address.checked_sub(self.start)?;
        let from = grid_line(offset, element, lines.below, grids_shared())?;
        let end = lines.below + lines.bytes;
        if from >= end {
            return None;
        }
        let bytes = end - from;
        let at = lines.below + offset - from;
        let mut made = lines.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(buffer) = made.iter().find(|m| m.0 == from) {
            return Some((buffer.1.clone(), at, bytes));
        }
        let buffer = match lines.held {
            Held::ByTheTitle => crate::memory::hybrid::direct_reads::buffer_in(&lines.heap, from, bytes as usize).ok()?,
            Held::OnTheCard | Held::Mapped(_) => host()?.uav_buffer_from(&lines.heap, from, bytes)?,
        };
        crate::host::name(&buffer, || {
            format!("the title's graphics heap fed in the card's memory from {from:#x}, for typed views on an element")
        });
        tracing::debug!(
            "fed graphics heap: a buffer of {} MB placed at {from:#x} of its host heap of {} MB for typed buffer views of \
             {element}-byte elements on its element grid",
            bytes >> 20,
            end >> 20
        );
        made.push((from, buffer.clone()));
        Some((buffer, at, bytes))
    }

    pub(crate) fn fed(&self) -> bool {
        self.fed
    }

    pub(crate) fn writes_stay(&self) -> bool {
        self.fed
    }

    pub(crate) fn readback(&self) -> Option<&Arc<crate::memory::copy_back::readbacks::Readback>> {
        self.readback.as_ref()
    }

    pub(crate) fn uploaded(&self) -> bool {
        self.uploaded.is_some()
    }

    pub(crate) fn opened_in_place(&self) -> bool {
        self.direct.is_some()
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn object(&self) -> Option<&Arc<crate::memory::buffer_objects::Object>> {
        self.uploaded.as_ref()
    }

    fn uploaded_copy(object: Arc<crate::memory::buffer_objects::Object>) -> Option<Shadow> {
        if let Some(shadow) = Shadow::direct_object(&object) {
            return Some(shadow);
        }
        let (start, len) = (object.start as u64, object.len as u64);
        let in_place = crate::host::gpu_upload::object_direct();
        let mut shadow = if !in_place
            && len <= crate::memory::direct_slab::MAX_PAYLOAD
            && crate::memory::regions::pool_range_of(object.start).is_none()
            && let Some(slice) = crate::memory::direct_slab::alloc(
                crate::memory::direct_slab::PoolKind::Uploaded,
                len,
                crate::memory::copy_back::readbacks::of(object.start, object.len).is_some(),
            )
        {
            Shadow::direct_copy(start, len, slice)
        } else {
            let width = crate::memory::heaps::copy_width(len);
            let host = host()?;
            let mapped = if in_place {
                host.card_mapped_uav_buffer(crate::memory::host_pools::Pool::Copies, width)
            } else {
                None
            };
            let (buffer, object_direct) = match mapped {
                Some((buffer, map)) => (buffer, Some(Box::new(object_direct::Direct::new(map)))),
                None => (host.uav_buffer(crate::memory::host_pools::Pool::Copies, width)?, None),
            };
            crate::host::name(&buffer, || format!("buffer object {start:#x}+{len:#x}, uploaded"));
            let gpu = unsafe { buffer.GetGPUVirtualAddress() };
            let mut shadow = Shadow::new(buffer, std::ptr::null_mut(), gpu, start, len);
            shadow.width = Some(width);
            shadow._life = Life::of_copy(Source::Uploaded, len, width);
            shadow.object_direct = object_direct;
            shadow
        };
        *shadow.watched.get_mut() = NOT_WATCHED;
        shadow.owned = true;
        shadow.object_pages = object_pages::Pages::of(object.len);
        shadow.uploaded = Some(object);
        UPLOADED_LIVE[0].fetch_add(1, Ordering::Relaxed);
        UPLOADED_LIVE[1].fetch_add(shadow.copy_width(), Ordering::Relaxed);
        Some(shadow)
    }

    fn direct_object(object: &Arc<crate::memory::buffer_objects::Object>) -> Option<Shadow> {
        if !crate::memory::hybrid::direct_reads::on() {
            return None;
        }
        let (start, len) = (object.start as u64, object.len as u64);
        let base = start & !((64 << 10) - 1);
        let bytes = (start + len).next_multiple_of(64 << 10) - base;
        let demoted = || DEMOTED.lock().unwrap_or_else(|e| e.into_inner()).contains(&start);
        if !crate::memory::hybrid::direct_reads::wanted(len, bytes, demoted) {
            return None;
        }
        let opened = crate::memory::hybrid::direct_reads::open(base, bytes, (start, len))?;
        let buffer = opened.buffer.clone();
        crate::host::name(&buffer, || format!("buffer object {start:#x}+{len:#x}, in place"));
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        let mut shadow = Shadow::new(buffer, std::ptr::null_mut(), gpu, base, bytes);
        *shadow.watched.get_mut() = NOT_WATCHED;
        shadow.owned = true;
        shadow.uploaded = Some(object.clone());
        shadow.direct = Some(opened);
        Some(shadow)
    }

    fn inside(&self, address: usize, len: usize) -> (usize, usize) {
        let (start, end) = (self.start as usize, (self.start + self.len) as usize);
        let from = address.clamp(start, end);
        (from - start, (address + len).clamp(from, end) - start)
    }

    #[track_caller]
    pub(crate) fn gpu_writes(self: &Arc<Self>, list: &HostList, address: u64, len: u64) {
        list.note_store(self, address, len);
        self.gpu_may_write(list, address, len);
    }

    #[track_caller]
    pub(crate) fn gpu_may_write(self: &Arc<Self>, list: &HostList, address: u64, len: u64) {
        let _zone = coroq_telemetry::zone_fine!("mirror: shader writes declared");
        list.bump_indirect_epoch();
        list.list.notes().together.wrote(address, len);
        list.list.notes().constants.wrote(address, len);
        if self.fed {
            list.hold_copy(self);
            return;
        }
        let len = len.min(self.left(address));
        if let Some(object) = &self.uploaded {
            object.leave(crate::memory::buffer_objects::Leave::ShaderWrites);
            if self.direct.is_some() {
                list.defer_gpu_write(self, address as usize, len as usize);
                return;
            }
            list.hold_copy(self);
            return;
        }
        if self.owned {
            if self.pieces {
                crate::memory::streamed::card_pieces::gpu_written(address, len);
            }
            list.hold_copy(self);
            if self.readback.is_some() {
                list.note_readback(self, address as usize, len as usize);
            }
            #[cfg(feature = "diagnostics")]
            crate::memory::regions::unbacked(address as usize, len as usize);
            return;
        }
        if crate::memory::wc_heap::no_copy_back::leaves(self.card.is_some() && !self.window, self.start, self.len) {
            list.hold_copy(self);
            crate::memory::wc_heap::no_copy_back::left(len);
            return;
        }
        list.defer_gpu_write(self, address as usize, len as usize);
    }

    pub(crate) fn closing(&self, address: usize, len: usize) {
        if self.owned {
            return;
        }
        let range = (address, address + len);
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        self.flights.lock().unwrap_or_else(|e| e.into_inner()).declare(range, PREPARED.load(Ordering::Relaxed));
        if pending.contains(&range) {
            return;
        }
        pending.push(range);
        pending.closed.insert(range);
    }

    pub(crate) fn writing(&self, address: usize, len: usize) {
        if self.owned {
            return;
        }
        let range = (address, address + len);
        let mut pending = locked(&self.pending, 2);
        #[cfg(feature = "diagnostics")]
        {
            SNAP_STATS[0].fetch_add(1, Ordering::Relaxed);
            SNAP_STATS[1].fetch_add(pending.len() as u64, Ordering::Relaxed);
        }
        {
            let mut flights = locked(&self.flights, 3);
            #[cfg(feature = "diagnostics")]
            SNAP_STATS[11].fetch_add(flights.0.len() as u64, Ordering::Relaxed);
            flights.declare(range, PREPARED.load(Ordering::Relaxed));
        }
        if pending.contains(&range) {
            if !pending.closed(&range) || self.card.is_some() {
                return;
            }
            pending.closed.remove(&range);
        }
        if self.card.is_some() {
            pending.push(range);
            return;
        }
        let mut parts = vec![self.inside(address, len)];
        for &(a, e) in pending.iter() {
            if e <= address || a >= address + len || (a, e) == range || pending.closed(&(a, e)) {
                continue;
            }
            let (a, e) = self.inside(a, e - a);
            let mut rest = Vec::with_capacity(parts.len() + 1);
            for (from, to) in parts {
                if e <= from || a >= to {
                    rest.push((from, to));
                    continue;
                }
                if from < a {
                    rest.push((from, a));
                }
                if e < to {
                    rest.push((e, to));
                }
            }
            parts = rest;
        }
        pending.push(range);
        let taken: usize = parts.iter().map(|&(from, to)| to.saturating_sub(from)).sum();
        BACK_CLASS[usize::from(!self.window)].fetch_add(taken as u64, Ordering::Relaxed);
        let total = self.len as usize;
        let mut before = locked(&self.before, 4);
        #[cfg(feature = "diagnostics")]
        let made = std::time::Instant::now();
        let snapshot = before.get_or_insert_with(|| {
            #[cfg(feature = "diagnostics")]
            SNAP_STATS[6].fetch_add(1, Ordering::Relaxed);
            pooled(total)
        });
        #[cfg(feature = "diagnostics")]
        SNAP_STATS[7].fetch_add(made.elapsed().as_micros() as u64, Ordering::Relaxed);
        let at = snapshot.as_mut_ptr() as usize;
        #[cfg(feature = "diagnostics")]
        SNAP_STATS[10].fetch_add(taken as u64, Ordering::Relaxed);
        let mut snaps = SNAPS.lock().unwrap_or_else(|e| e.into_inner());
        let data = self.data as usize;
        snaps.extend(parts.into_iter().filter(|&(from, to)| from < to).map(|(from, to)| (data + from, at + from, to - from)));
    }

    pub(crate) fn copy_back_with(&self, address: usize, len: usize, found: Vec<(usize, usize)>) -> usize {
        let _zone = coroq_telemetry::zone!("what shaders wrote: copy back");
        let _landing = crate::tape::lands();
        if self.direct.is_some() {
            let (from, to) = self.inside(address, len);
            crate::memory::hybrid::direct_reads::written(self.start as usize + from, to.saturating_sub(from));
            return 0;
        }
        if self.owned {
            return 0;
        }
        let snapshot = self.before.lock().unwrap_or_else(|e| e.into_inner());
        let mut written = 0;
        let (from, to) = self.inside(address, len);
        let start = self.start as usize;
        self.compared(from, to);
        if let Some(before) = &*snapshot
            && from < to
        {
            let before = unsafe { std::slice::from_raw_parts(before.as_ptr().add(from), to - from) };
            let differing = found;
            #[cfg(feature = "diagnostics")]
            let syncing = {
                use crate::diag::copy_counts::{C, add};
                add(C::BackDiffer, differing.len() as u64);
                std::time::Instant::now()
            };
            self.opening(differing.iter().copied());
            let (mut title, mut runs) = (Vec::new(), Vec::new());
            for (at, n) in differing {
                let host = unsafe { std::slice::from_raw_parts_mut(self.data.add(at), n) };
                let old = &before[at - from..at - from + n];
                let read = |first: usize, title: &mut [u8]| crate::host::read_into((start + at + first) as *const u8, title);
                let Some(first) = back_piece(host, old, &mut title, &mut runs, read) else {
                    continue;
                };
                written += store_runs(start + at + first, &title, &runs, None);
            }
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::add(crate::diag::copy_counts::C::BackSyncUs, syncing.elapsed().as_micros() as u64);
        }
        written
    }

    fn compared(&self, from: usize, to: usize) {
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::add(crate::diag::copy_counts::C::BackCompared, (to - from) as u64);
        let (bytes, ranges) = if self.window { (2, 5) } else { (3, 6) };
        BACK_CLASS[bytes].fetch_add((to - from) as u64, Ordering::Relaxed);
        BACK_CLASS[ranges].fetch_add(1, Ordering::Relaxed);
        if !self.window && self.len >= 1 << 20 {
            BACK_CLASS[4].fetch_add((to - from) as u64, Ordering::Relaxed);
        }
    }

    pub(crate) fn relay_compared(&self, address: usize, len: usize) {
        let (from, to) = self.inside(address, len);
        if self.direct.is_some() {
            crate::memory::hybrid::direct_reads::written(self.start as usize + from, to.saturating_sub(from));
            return;
        }
        self.compared(from, to);
    }

    pub(crate) fn relay_merge(&self, at: usize, n: usize, now: &mut Vec<u8>, title: &mut Vec<u8>) -> usize {
        let start = self.start as usize;
        if self.card.is_some() || self.owned || n == 0 || at + n > self.len as usize {
            return 0;
        }
        let mut snapshot = self.before.lock().unwrap_or_else(|e| e.into_inner());
        let Some(before) = snapshot.as_mut() else {
            let (id, start) = (self.id, self.start as usize);
            race(4, || format!("copy {id}: merge of {:#x}+{n:#x} found no snapshot", start + at));
            return 0;
        };
        now.clear();
        now.reserve(n);
        unsafe {
            std::ptr::copy_nonoverlapping(self.data.add(at), now.as_mut_ptr(), n);
            now.set_len(n);
        }
        let held = unsafe { std::slice::from_raw_parts_mut(before.as_mut_ptr().add(at), n) };
        let Some(first) = first_difference(now, held) else {
            return 0;
        };
        let last = last_difference(now, held).unwrap_or(first);
        let (at, n) = (at + first, last + 1 - first);
        let (now, held) = (&now[first..=last], &mut held[first..=last]);
        title.clear();
        title.resize(n, 0);
        if !crate::host::read_into((start + at) as *const u8, title) {
            let id = self.id;
            race(5, || format!("copy {id}: merge of {:#x}+{n:#x} left, title memory not there", start + at));
            return 0;
        }
        land_stretch(start + at, now, held, title, &[(0, n)], keep_unstored())
    }

    pub(crate) fn copy_back_done(&self, ranges: &[(usize, usize)]) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let free = self.flights.lock().unwrap_or_else(|e| e.into_inner()).done(ranges);
        let free: crate::host::FastSet<(usize, usize)> = free.into_iter().collect();
        pending.retain(|r| !free.contains(r));
        if !pending.is_empty() || self.card.is_some() {
            return;
        }
        let mut before = self.before.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bytes) = before.take() {
            drop(before);
            {
                let (lo, hi) = (bytes.as_ptr() as usize, bytes.as_ptr() as usize + bytes.capacity());
                let snaps = SNAPS.lock().unwrap_or_else(|e| e.into_inner());
                let noted = snaps.iter().filter(|&&(_, to, _)| to >= lo && to < hi).count();
                if noted > 0 {
                    let (id, start) = (self.id, self.start);
                    race(2, || format!("copy {id} at {start:#x}: snapshot given back with {noted} parts noted, {} ranges released now", ranges.len()));
                }
            }
            give_back(bytes);
        }
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn holds(&self, range: (usize, usize)) -> bool {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).contains(&range)
    }

    pub(crate) fn writes_pending(&self) -> bool {
        !self.pending.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    pub(crate) fn stale_why(&self, address: usize, len: usize) -> Option<usize> {
        let (start, end) = (self.start as usize, (self.start + self.len) as usize);
        let (from, to) = (address.max(start), (address + len).min(end));
        if from >= to {
            return None;
        }
        let busy: Vec<(usize, usize)> = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|&&(a, e)| a < to && e > from)
            .map(|&(a, e)| (a.max(from), e.min(to)))
            .collect();
        if busy.is_empty() {
            return None;
        }
        if self.watched.load(Ordering::Relaxed) == NOT_WATCHED {
            return Some(0);
        }
        let base = start / PAGE;
        let copied = self.copied.lock().unwrap_or_else(|e| e.into_inner());
        busy.into_iter().find_map(|(a, e)| match crate::memory::watch::asked(a, e) {
            Some((_, written)) => written
                .into_iter()
                .any(|(page, write)| page >= base && copied.get(page - base).is_none_or(|&at| at == 0 || write > at))
                .then_some(2),
            None => Some(1),
        })
    }

    pub(crate) fn merge_under_writes(&self, address: usize, len: usize, runs_left: &mut usize) -> bool {
        let (start, end) = (self.start as usize, (self.start + self.len) as usize);
        let (from, to) = (address.max(start), (address + len).min(end));
        if from >= to || self.owned {
            return false;
        }
        let busy: Vec<(usize, usize)> = {
            let pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            pending
                .iter()
                .filter(|&&(a, e)| a < to && e > from && !pending.closed(&(a, e)))
                .map(|&(a, e)| (a.max(from), e.min(to)))
                .collect()
        };
        if busy.is_empty() {
            return false;
        }
        if self.watched.load(Ordering::Relaxed) == NOT_WATCHED {
            MERGE_SETTLES[0].fetch_add(1, Ordering::Relaxed);
            return true;
        }
        let base = start / PAGE;
        let mut title = vec![0u8; PAGE];
        for (a, e) in busy {
            let mut written = Scratch::take(&WATCH_SCRATCH);
            let Some(now) = crate::memory::watch::writes_into(a, e, &mut written) else {
                MERGE_SETTLES[1].fetch_add(1, Ordering::Relaxed);
                return true;
            };
            let stale: Vec<usize> = {
                let copied = self.copied.lock().unwrap_or_else(|e| e.into_inner());
                written
                    .iter()
                    .filter(|&&(page, write)| page >= base && copied.get(page - base).is_none_or(|&at| at == 0 || write > at))
                    .map(|&(page, _)| page)
                    .collect()
            };
            drop(written);
            for page in stale {
                let (lo, hi) = ((page * PAGE).max(a), ((page + 1) * PAGE).min(e));
                if lo >= hi {
                    continue;
                }
                let n = hi - lo;
                let title = &mut title[..n];
                let mut before = self.before.lock().unwrap_or_else(|e| e.into_inner());
                let _census = super::census_paths::scope(super::census_paths::Caller::Refresh);
                if !crate::host::read_into(lo as *const u8, title) {
                    continue;
                }
                MERGED[0].fetch_add(1, Ordering::Relaxed);
                let at = lo - start;
                if self.card.is_some() {
                    let held = unsafe { std::slice::from_raw_parts_mut(self.data.add(at), n) };
                    let runs = changed_runs(title, held);
                    if runs.len() > *runs_left {
                        MERGE_SETTLES[3].fetch_add(1, Ordering::Relaxed);
                        return true;
                    }
                    *runs_left -= runs.len();
                    for (r, m) in runs {
                        held[r..r + m].copy_from_slice(&title[r..r + m]);
                        self.card_changed(at + r, at + r + m);
                        MERGED[1].fetch_add(1, Ordering::Relaxed);
                        MERGED[2].fetch_add(m as u64, Ordering::Relaxed);
                    }
                } else {
                    let Some(snapshot) = before.as_mut() else {
                        MERGE_SETTLES[2].fetch_add(1, Ordering::Relaxed);
                        return true;
                    };
                    let held = unsafe { std::slice::from_raw_parts_mut(snapshot.as_mut_ptr().add(at), n) };
                    for (r, m) in changed_runs(title, held) {
                        unsafe { std::ptr::copy_nonoverlapping(title.as_ptr().add(r), self.data.add(at + r), m) };
                        held[r..r + m].copy_from_slice(&title[r..r + m]);
                        MERGED[1].fetch_add(1, Ordering::Relaxed);
                        MERGED[2].fetch_add(m as u64, Ordering::Relaxed);
                    }
                }
                drop(before);
                if (page * PAGE).max(start) >= a && ((page + 1) * PAGE).min(end) <= e {
                    let mut copied = self.copied.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(at) = copied.get_mut(page - base) {
                        *at = now;
                    }
                }
            }
        }
        false
    }

    pub(crate) fn update(&self, address: usize, len: usize) -> usize {
        let _zone = coroq_telemetry::zone_fine!("mirror: bring a range up to date");
        if self.owned {
            return 0;
        }
        let (start, end) = (self.start as usize, (self.start + self.len) as usize);
        let (from, to) = (address.max(start), (address + len).min(end));
        if from >= to {
            return 0;
        }
        let busy = self.busy(from, to);
        let has_busy = !busy.is_empty();
        let whole = [(from, to)];
        let gaps;
        let free = if has_busy {
            gaps = outside(from, to, busy);
            gaps.as_slice()
        } else {
            &whole[..]
        };
        #[cfg(feature = "diagnostics")]
        if has_busy && crate::diag::refresh_asks::on() {
            let left: usize = free.iter().map(|r| r.1 - r.0).sum();
            crate::diag::refresh_asks::busy(to - from - left);
        }
        #[cfg(feature = "diagnostics")]
        if crate::memory::regions::meets_wc_heap(from, to - from) {
            crate::memory::wc_heap::final_ranges::refresh(&self.held, free);
        }
        if crate::memory::finals::touches(from, to)
            && let Some(bytes) = self.update_final(free)
        {
            return bytes;
        }
        if !has_busy {
            return self.update_free(from, to);
        }
        #[cfg(feature = "diagnostics")]
        {
            GAPS[0].fetch_add(1, Ordering::Relaxed);
            GAPS[1].fetch_add(free.len() as u64, Ordering::Relaxed);
        }
        free.iter().map(|&(a, e)| self.update_free(a, e)).sum()
    }

    fn update_final(&self, gaps: &[(usize, usize)]) -> Option<usize> {
        let mut any = false;
        let mut bytes = 0;
        let mut pieces = smallvec::SmallVec::<[(usize, usize, (usize, usize)); 4]>::new();
        for &(from, to) in gaps {
            let once = |a: usize, b: usize| {
                #[cfg(feature = "diagnostics")]
                crate::memory::regions::why(a, b, crate::memory::regions::Why::Final);
                self.copy(a, b)
            };
            match crate::memory::finals::refresh(&self.held, from, to, crate::memory::finals::Path::Refresh, once) {
                Some((plain, copied)) => {
                    any = true;
                    bytes += copied;
                    pieces.extend(plain.into_iter().map(|(a, b)| (a, b, (from, to))));
                }
                None => pieces.push((from, to, (from, to))),
            }
        }
        if !any {
            return None;
        }
        #[cfg(feature = "diagnostics")]
        if crate::diag::refresh_asks::on() {
            let all: usize = gaps.iter().map(|g| g.1 - g.0).sum();
            let plain: usize = pieces.iter().map(|p| p.1 - p.0).sum();
            crate::diag::refresh_asks::finals(all - plain);
        }
        Some(bytes + self.update_pieces(&pieces))
    }

    fn update_pieces(&self, pieces: &[(usize, usize, (usize, usize))]) -> usize {
        let mut bytes = 0;
        let mut i = 0;
        while i < pieces.len() {
            let span = pieces[i].2;
            let mut k = i + 1;
            while k < pieces.len() && pieces[k].2 == span && pieces[k].0 / PAGE <= (pieces[k - 1].1 - 1) / PAGE + 1 {
                k += 1;
            }
            let group: CopyRuns = pieces[i..k].iter().map(|&(a, b, _)| (a, b)).collect();
            i = k;
            let (first, last) = (group[0].0, group[group.len() - 1].1);
            if self.watched.load(Ordering::Relaxed) != NOT_WATCHED {
                #[cfg(feature = "diagnostics")]
                let asking = std::time::Instant::now();
                let mut written = Scratch::take(&WATCH_SCRATCH);
                if let Some(now) = crate::memory::watch::writes_into(first, last, &mut written) {
                    self.watched.store(1, Ordering::Relaxed);
                    #[cfg(feature = "diagnostics")]
                    {
                        crate::memory::watch::observe(first, last);
                        let us = asking.elapsed().as_micros() as u64;
                        crate::memory::regions::asked(first, us);
                        crate::diag::refresh_asks::asked(first, last, us);
                    }
                    let copied = self.copy_stale_pieces(&group, span, now, &written);
                    #[cfg(feature = "diagnostics")]
                    {
                        use crate::diag::copy_counts::{C, add};
                        let asked: usize = group.iter().map(|r| r.1 - r.0).sum();
                        add(C::Checked, asked as u64);
                        add(C::Unchanged, asked.saturating_sub(copied) as u64);
                    }
                    bytes += copied;
                    continue;
                }
                self.watched.store(NOT_WATCHED, Ordering::Relaxed);
            }
            bytes += group.iter().map(|&(a, b)| self.update_free(a, b)).sum::<usize>();
        }
        bytes
    }

    fn copy_stale_pieces(&self, pieces: &[(usize, usize)], span: (usize, usize), now: u64, written: &[(usize, u64)]) -> usize {
        let base = self.start as usize / PAGE;
        let (start, end) = (self.start as usize, (self.start + self.len) as usize);
        let first = pieces[0].0 / PAGE;
        let last = (pieces[pieces.len() - 1].1 - 1) / PAGE;
        let mut copied = self.copied.lock().unwrap_or_else(|e| e.into_inner());
        let mut writes = written.iter().skip_while(|&&(p, _)| p < first).peekable();
        let mut stale: Vec<Option<bool>> = Vec::with_capacity(last + 1 - first);
        for page in first..=last {
            let write = match writes.peek() {
                Some(&&(p, w)) if p == page => {
                    writes.next();
                    w
                }
                _ => 0,
            };
            let at = &mut copied[page - base];
            if *at == 0 || write > *at {
                stale.push(Some(*at == 0));
                if (page * PAGE).max(start) >= span.0 && ((page + 1) * PAGE).min(end) <= span.1 {
                    *at = now;
                }
            } else {
                stale.push(None);
            }
        }
        let mut bytes = 0;
        for &(a, b) in pieces {
            let mut run: Option<usize> = None;
            let (lo, hi) = (a / PAGE, (b - 1) / PAGE);
            for page in lo..=hi + 1 {
                let is_stale = page <= hi && stale[page - first].is_some();
                #[cfg(feature = "diagnostics")]
                if let Some(Some(never)) = (page <= hi).then(|| stale[page - first]) {
                    let (x, y) = ((page * PAGE).max(a), ((page + 1) * PAGE).min(b));
                    crate::memory::regions::why(x, y, if never { crate::memory::regions::Why::First } else { crate::memory::regions::Why::Written });
                    crate::diag::refresh_asks::said(y - x);
                }
                if is_stale {
                    run.get_or_insert(page);
                } else if let Some(r) = run.take() {
                    bytes += self.copy((r * PAGE).max(a), (page * PAGE).min(b));
                }
            }
        }
        bytes
    }

    fn update_free(&self, from: usize, to: usize) -> usize {
        if self.watched.load(Ordering::Relaxed) != NOT_WATCHED {
            #[cfg(feature = "diagnostics")]
            let asking = std::time::Instant::now();
            let mut written = Scratch::take(&WATCH_SCRATCH);
            if let Some(now) = crate::memory::watch::writes_into(from, to, &mut written) {
                self.watched.store(1, Ordering::Relaxed);
                #[cfg(feature = "diagnostics")]
                {
                    crate::memory::watch::observe(from, to);
                    let us = asking.elapsed().as_micros() as u64;
                    crate::memory::regions::asked(from, us);
                    crate::diag::refresh_asks::asked(from, to, us);
                }
                let copied = self.copy_stale(from, to, now, &written);
                #[cfg(feature = "diagnostics")]
                {
                    use crate::diag::copy_counts::{C, add};
                    add(C::Checked, (to - from) as u64);
                    add(C::Unchanged, (to - from).saturating_sub(copied) as u64);
                }
                return copied;
            }
            self.watched.store(NOT_WATCHED, Ordering::Relaxed);
        }
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::add(crate::diag::copy_counts::C::WholeBytes, (to - from) as u64);
        #[cfg(feature = "diagnostics")]
        crate::diag::refresh_asks::whole(to - from);
        #[cfg(feature = "diagnostics")]
        let started = std::time::Instant::now();
        #[cfg(feature = "diagnostics")]
        crate::memory::regions::why(from, to, crate::memory::regions::Why::Unwatched);
        self.copy(from, to);
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::whole(from, to - from, started.elapsed().as_micros() as u64);
        to - from
    }

    fn copy_stale(&self, from: usize, to: usize, now: u64, written: &[(usize, u64)]) -> usize {
        let base = self.start as usize / PAGE;
        let mut copied = self.copied.lock().unwrap_or_else(|e| e.into_inner());
        let mut writes = written.iter().peekable();
        let (mut bytes, mut run) = (0, None);
        let last = (to - 1) / PAGE;
        for page in from / PAGE..=last {
            let write = match writes.peek() {
                Some(&&(p, w)) if p == page => {
                    writes.next();
                    w
                }
                _ => 0,
            };
            let at = &mut copied[page - base];
            if *at == 0 || write > *at {
                #[cfg(feature = "diagnostics")]
                {
                    let (x, y) = ((page * PAGE).max(from), ((page + 1) * PAGE).min(to));
                    crate::memory::regions::why(x, y, if *at == 0 { crate::memory::regions::Why::First } else { crate::memory::regions::Why::Written });
                    crate::diag::refresh_asks::said(y - x);
                }
                let (start, end) = (self.start as usize, (self.start + self.len) as usize);
                if (page * PAGE).max(start) >= from && ((page + 1) * PAGE).min(end) <= to {
                    *at = now;
                }
                run.get_or_insert(page);
            } else if let Some(first) = run.take() {
                bytes += self.copy((first * PAGE).max(from), (page * PAGE).min(to));
            }
        }
        if let Some(first) = run {
            bytes += self.copy((first * PAGE).max(from), ((last + 1) * PAGE).min(to));
        }
        bytes
    }

    fn leaves_taken_out(&self) -> bool {
        self.window && !self.owned && self.skip_taken
    }

    fn copy(&self, from: usize, to: usize) -> usize {
        let (start, end) = (self.start as usize, (self.start + self.len) as usize);
        let (from, to) = (from.max(start), to.min(end));
        if from >= to {
            return 0;
        }
        let _census = super::census_paths::scope(super::census_paths::Caller::Refresh);
        let taken = if self.leaves_taken_out() {
            crate::memory::regions::taken_in(from, to)
        } else {
            Vec::new()
        };
        if !taken.is_empty() {
            let mut copied = 0;
            for (lo, hi) in outside(from, to, taken) {
                #[cfg(feature = "diagnostics")]
                crate::memory::regions::read(lo, hi);
                let at = unsafe { self.data.add(lo - start) };
                crate::host::copy_mapped(at, lo as *const u8, hi - lo, false);
                self.card_changed(lo - start, hi - start);
                copied += hi - lo;
            }
            return copied;
        }
        #[cfg(feature = "diagnostics")]
        crate::memory::regions::read(from, to);
        let at = unsafe { self.data.add(from - start) };
        if self.window && self.by_address.load(Ordering::Relaxed) {
            crate::host::copy_title(at, from as *const u8, to - from);
        } else {
            crate::host::copy_mapped(at, from as *const u8, to - from, false);
        }
        self.card_changed(from - start, to - start);
        to - from
    }

    pub(crate) fn shown_by_address(&self) {
        self.by_address.store(true, Ordering::Relaxed);
    }

    pub(crate) fn take_exact(&self, ranges: &[(usize, usize)]) -> (usize, usize, usize) {
        if self.owned {
            return (0, 0, 0);
        }
        let cut;
        let ranges = match ranges {
            &[(a, b)] if a < b && a >= self.start as usize && b <= (self.start + self.len) as usize => ranges,
            _ => {
                cut = self.cut(ranges);
                cut.as_slice()
            }
        };
        let (Some(&(from, _)), Some(&(_, to))) = (ranges.first(), ranges.last()) else {
            return (0, 0, 0);
        };
        let busy = self.busy(from, to);
        let gaps;
        let (free, skipped) = if busy.is_empty() {
            (ranges, 0)
        } else {
            gaps = outside_ranges(ranges, busy);
            let asked: usize = ranges.iter().map(|r| r.1 - r.0).sum();
            let free: usize = gaps.iter().map(|r| r.1 - r.0).sum();
            (gaps.as_slice(), asked - free)
        };
        let mut copied = 0;
        for &(lo, hi) in free {
            let once = |a: usize, b: usize| {
                crate::memory::regions::why(a, b, crate::memory::regions::Why::Final);
                self.copy(a, b)
            };
            let plain = |(a, b)| {
                crate::memory::regions::why(a, b, crate::memory::regions::Why::BySize);
                self.copy(a, b)
            };
            copied += match crate::memory::finals::refresh(&self.held, lo, hi, crate::memory::finals::Path::BySize, once) {
                Some((ranges, bytes)) => bytes + ranges.into_iter().map(plain).sum::<usize>(),
                None => plain((lo, hi)),
            };
        }
        (ranges.len(), copied, skipped)
    }

    fn cut(&self, ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
        let (start, end) = (self.start as usize, (self.start + self.len) as usize);
        joined(ranges.iter().map(|&(a, b)| (a.max(start), b.min(end))).filter(|r| r.0 < r.1).collect())
    }

    fn busy(&self, from: usize, to: usize) -> Vec<(usize, usize)> {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|&&(a, e)| a < to && e > from)
            .map(|&(a, e)| (a.max(from), e.min(to)))
            .collect()
    }

    pub(crate) fn carded(&self) -> bool {
        self.card.is_some()
    }

    fn card_changed(&self, from: usize, to: usize) {
        let Some(card) = &self.card else {
            return;
        };
        if from >= to {
            return;
        }
        let mut dirty = card.dirty.lock().unwrap_or_else(|e| e.into_inner());
        match dirty.last_mut() {
            Some(last) if from <= last.1 && to >= last.0 => *last = (last.0.min(from), last.1.max(to)),
            _ => dirty.push((from, to)),
        }
        drop(dirty);
        CARD_DIRTY_HINT.store(true, Ordering::Release);
    }

    pub(crate) fn card_sides(&self) -> Option<(&ID3D12Resource, Option<ID3D12Resource>, u64)> {
        let card = self.card.as_ref()?;
        let before = card.before.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Some((&card.staging, before, card.size))
    }

    pub(crate) fn card_make_before(&self, make: impl FnOnce(u64) -> Option<ID3D12Resource>) -> bool {
        let Some(card) = &self.card else {
            return false;
        };
        let mut before = card.before.lock().unwrap_or_else(|e| e.into_inner());
        if before.is_some() {
            return false;
        }
        *before = make(card.size);
        if before.is_some() {
            card.hash_life.get_or_init(|| Life::begin(Source::Hash, card_hash_bytes(card.size)));
            CARD_BYTES[1].fetch_add(card_hash_bytes(card.size), Ordering::Relaxed);
        }
        before.is_some()
    }

    pub(crate) fn card_span(&self, address: usize, end: usize) -> Option<CardSpan> {
        let (from, to) = self.inside(address, end.saturating_sub(address));
        (from < to).then(|| card_span_of(self.start as usize, from, to))
    }

    pub(crate) fn card_run(&self, from: usize, to: usize) -> CardSpan {
        let to = to.min(self.len as usize);
        card_span_of(self.start as usize, from.min(to.saturating_sub(1)), to)
    }

    pub(crate) fn card_piece(&self, span: &CardSpan, i: u32) -> (usize, usize) {
        card_piece_of(self.start as usize, self.len as usize, span, i)
    }

    pub(crate) fn opening(&self, pieces: impl Iterator<Item = (usize, usize)>) {
        let start = self.start as usize;
        crate::memory::watch::opening(pieces.map(|(at, n)| (start + at, n)));
    }

    pub(crate) fn card_merge(&self, at: usize, gpu: &[u8], title: &mut Vec<u8>) -> usize {
        let start = self.start as usize;
        if self.card.is_none() || at + gpu.len() > self.len as usize {
            return 0;
        }
        let _landing = crate::tape::lands();
        let old = unsafe { std::slice::from_raw_parts_mut(self.data.add(at), gpu.len()) };
        let Some(first) = first_difference(gpu, old) else {
            return 0;
        };
        let last = last_difference(gpu, old).unwrap_or(first);
        let (at, n) = (at + first, last + 1 - first);
        let (gpu, old) = (&gpu[first..=last], &mut old[first..=last]);
        title.clear();
        title.resize(n, 0);
        let mut written = 0;
        if crate::host::read_into((start + at) as *const u8, title) {
            let mut runs = Vec::new();
            merge_piece(gpu, old, title, 0, &mut runs);
            old.copy_from_slice(title);
            written = store_runs(start + at, title, &runs, None);
        } else {
            old.copy_from_slice(gpu);
        }
        self.card_changed(at, at + n);
        written
    }

    pub(crate) fn card_merge_relay(&self, at: usize, gpu: &[u8], fetched_after: u64, title: &mut Vec<u8>) -> usize {
        let start = self.start as usize;
        let Some(card) = &self.card else {
            return 0;
        };
        if at + gpu.len() > self.len as usize {
            return 0;
        }
        let _landing = crate::tape::lands();
        let _side = self.before.lock().unwrap_or_else(|e| e.into_inner());
        let held = unsafe { std::slice::from_raw_parts_mut(self.data.add(at), gpu.len()) };
        let Some(first) = first_difference(gpu, held) else {
            return 0;
        };
        let last = last_difference(gpu, held).unwrap_or(first);
        let (at, n) = (at + first, last + 1 - first);
        let (gpu, held) = (&gpu[first..=last], &mut held[first..=last]);
        let skip: Vec<(usize, usize)> = {
            let dirty = card.dirty.lock().unwrap_or_else(|e| e.into_inner());
            let sent = card.sent.lock().unwrap_or_else(|e| e.into_inner());
            dirty
                .iter()
                .copied()
                .chain(sent.iter().filter(|s| s.2 > fetched_after).map(|s| (s.0, s.1)))
                .filter(|&(a, b)| a < at + n && b > at)
                .collect()
        };
        title.clear();
        title.resize(n, 0);
        let mapped = crate::host::read_into((start + at) as *const u8, title);
        let parts: Vec<(usize, usize)> =
            outside(at, at + n, skip).into_iter().map(|(a, b)| (a - at, b - at)).collect();
        if mapped {
            return land_stretch(start + at, gpu, held, title, &parts, keep_unstored());
        }
        let mut runs = Vec::new();
        for &(a, b) in &parts {
            merge_piece(&gpu[a..b], &held[a..b], &mut title[a..b], a, &mut runs);
            held[a..b].copy_from_slice(&gpu[a..b]);
        }
        if !runs.is_empty() {
            let id = self.id;
            race(5, || format!("copy {id} (card): merge of {:#x}+{n:#x} into its CPU side only, title memory not there", start + at));
        }
        0
    }
}

#[cfg(feature = "diagnostics")]
impl Shadow {
    pub(crate) fn placement(&self) -> &'static str {
        if self.pieces {
            "pieces"
        } else if self.uploaded.is_some() {
            "uploaded"
        } else if self.fed {
            "fed"
        } else if self.direct.is_some() {
            "in place"
        } else if self.owned {
            "owned"
        } else if self.card.is_some() {
            "card"
        } else if self.window {
            "pcw"
        } else {
            "pcb"
        }
    }
}

struct Entry<C = Arc<Shadow>> {
    end: u64,
    shadow: Option<C>,
    taken: bool,
    upload: bool,
    object: Option<Arc<crate::memory::buffer_objects::Object>>,
    radix: radix::RadixHandle,
    trimmed: u64,
    back: bool,
}

type Buffers = BTreeMap<(u64, usize), Entry>;

struct BufferTable {
    map: Buffers,
    writer: radix::RadixWriter,
}

impl BufferTable {
    const fn new() -> Self {
        Self { map: BTreeMap::new(), writer: radix::RadixWriter::new() }
    }

    #[inline]
    fn map(&self) -> &Buffers {
        &self.map
    }

    fn insert(&mut self, key: (u64, usize), mut entry: Entry) -> (Option<Entry>, Option<Arc<Shadow>>) {
        let old = self.map.remove(&key);
        let old_radix = old.as_ref().and_then(|prev| self.writer.remove(&RADIX, prev.radix));
        entry.radix = if radix_on() {
            let fed_kept = entry.object.is_none() && entry.shadow.as_ref().is_some_and(|s| s.fed);
            self.writer.insert(
                &RADIX,
                key.0,
                entry.end,
                key.1,
                entry.object.is_some(),
                entry.shadow.clone(),
                fed_kept,
            )
        } else {
            radix::RadixHandle::Unindexed
        };
        self.map.insert(key, entry);
        (old, old_radix)
    }

    fn remove(&mut self, key: (u64, usize)) -> (Option<Entry>, Option<Arc<Shadow>>) {
        let _edit = answers::changing(&self.map, key, key.0, Cause::Remove);
        let Some(entry) = self.map.remove(&key) else {
            return (None, None);
        };
        let old_radix = self.writer.remove(&RADIX, entry.radix);
        (Some(entry), old_radix)
    }

    fn set_shadow(&mut self, key: (u64, usize), copy: Arc<Shadow>) -> (Option<Arc<Shadow>>, Option<Arc<Shadow>>, u64) {
        let Some(entry) = self.map.get_mut(&key) else {
            return (None, None, 0);
        };
        let trimmed = std::mem::take(&mut entry.trimmed);
        if trimmed != 0 {
            entry.back = true;
        }
        let fed_kept = entry.object.is_none() && copy.fed;
        let old_radix = self.writer.set_shadow(&RADIX, &mut entry.radix, copy.clone(), fed_kept);
        let old_entry = entry.shadow.replace(copy);
        (old_entry, old_radix, trimmed)
    }

    fn clear_shadow(&mut self, key: (u64, usize), trimmed_at: Option<u64>) -> (Option<Arc<Shadow>>, Option<Arc<Shadow>>) {
        let Some(entry) = self.map.get_mut(&key) else {
            return (None, None);
        };
        let old_radix = self.writer.clear_shadow(&RADIX, &mut entry.radix);
        let old_entry = entry.shadow.take();
        if old_entry.is_some()
            && let Some(at) = trimmed_at
        {
            entry.trimmed = at;
        }
        (old_entry, old_radix)
    }

    fn clear_upload(&mut self, key: &(u64, usize)) {
        if let Some(entry) = self.map.get_mut(key) {
            entry.upload = false;
        }
    }

    fn mark_taken_upload(&mut self, start: u64, require_readback: bool) -> Option<Option<Arc<Shadow>>> {
        let entry = self.map.range_mut((start, 0)..=(start, usize::MAX)).map(|(_, e)| e).find(|e| e.taken)?;
        let ready = match &entry.shadow {
            Some(shadow) if require_readback && shadow.readback.is_some() => Some(shadow.clone()),
            Some(shadow) if !require_readback && shadow.taken => Some(shadow.clone()),
            _ => None,
        };
        if let Some(shadow) = ready {
            Some(Some(shadow))
        } else {
            entry.upload = true;
            Some(None)
        }
    }
}

static RADIX: radix::BufferRadix<Shadow> = radix::BufferRadix::new();

thread_local! {
    static RADIX_TLS: std::cell::RefCell<radix::TlsCache<Shadow>> =
        const { std::cell::RefCell::new(radix::TlsCache::new()) };
}

static BUFFERS: RwLock<BufferTable> = RwLock::new(BufferTable::new());

fn radix_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SHADOW_RADIX")
            .ok()
            .is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"));
        if on {
            tracing::info!(
                "copy table: title buffers found without its lock, from a radix table of 64 KiB granules \
                 (COROQ_SHADOW_RADIX)"
            );
        } else {
            tracing::info!("copy table: radix table off, every lookup takes the table's lock (COROQ_SHADOW_RADIX=0)");
        }
        on
    })
}

fn scan_most() -> usize {
    if radix_on() { usize::MAX } else { 64 }
}

struct BuffersReadGuard {
    _since: Option<lock_waits::Since>,
    guard: std::sync::RwLockReadGuard<'static, BufferTable>,
}

impl std::ops::Deref for BuffersReadGuard {
    type Target = BufferTable;

    #[inline]
    fn deref(&self) -> &BufferTable {
        &self.guard
    }
}

#[track_caller]
fn buffers() -> BuffersReadGuard {
    buffers_read(false)
}

#[track_caller]
fn buffers_read(lookup: bool) -> BuffersReadGuard {
    let site = std::panic::Location::caller();
    let guard = census::read(&BUFFERS, lookup, site);
    BuffersReadGuard { _since: lock_waits::since(Lock::Copies, false, site), guard }
}

struct BuffersWriteGuard {
    _since: Option<lock_waits::Since>,
    guard: std::sync::RwLockWriteGuard<'static, BufferTable>,
}

impl std::ops::Deref for BuffersWriteGuard {
    type Target = BufferTable;

    #[inline]
    fn deref(&self) -> &BufferTable {
        &self.guard
    }
}

impl std::ops::DerefMut for BuffersWriteGuard {
    #[inline]
    fn deref_mut(&mut self) -> &mut BufferTable {
        &mut self.guard
    }
}

impl Drop for BuffersWriteGuard {
    #[inline]
    fn drop(&mut self) {
        if std::thread::panicking() {
            RADIX.mark_poisoned();
        }
        RADIX.end_write();
    }
}

#[track_caller]
fn buffers_mut(cause: Cause) -> BuffersWriteGuard {
    let site = std::panic::Location::caller();
    let guard = census::write(&BUFFERS, site);
    RADIX.begin_write();
    census::opened(cause);
    BuffersWriteGuard { _since: lock_waits::since(Lock::Copies, true, site), guard }
}

struct Kept {
    opened: u64,
    from: u64,
    until: u64,
    end: u64,
    copy: std::rc::Rc<Arc<Shadow>>,
}

pub(crate) enum Found {
    Kept(std::rc::Rc<Arc<Shadow>>),
    Shared(Arc<Shadow>),
}

impl std::ops::Deref for Found {
    type Target = Arc<Shadow>;

    fn deref(&self) -> &Arc<Shadow> {
        match self {
            Found::Kept(copy) => copy,
            Found::Shared(copy) => copy,
        }
    }
}

impl Found {
    pub(crate) fn shared(self) -> Arc<Shadow> {
        match self {
            Found::Kept(copy) => Arc::clone(&copy),
            Found::Shared(copy) => copy,
        }
    }
}

const KEPT: usize = 4;

thread_local! {
    static KEPT_ANSWERS: std::cell::RefCell<(Vec<Kept>, usize)> = const { std::cell::RefCell::new((Vec::new(), 0)) };
}

#[cfg(feature = "diagnostics")]
static KEPT_ASKS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

#[cfg(feature = "diagnostics")]
static OPENED_SEEN: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "diagnostics")]
pub(crate) fn kept_report(frames: f64) {
    let n = |k: usize| KEPT_ASKS[k].swap(0, Ordering::Relaxed) as f64 / frames;
    let opened = RADIX.epoch_relaxed() / 2;
    tracing::debug!(
        "the fed heap's copy found by address per frame: {:.0} by an answer the thread kept, {:.0} by the table \
         of title buffers; the table opened for a change {:.1} times a frame; copies made and let go, another \
         thread's stored first or the buffer changed, {:.2} a frame",
        n(0),
        n(1),
        opened.abs_diff(OPENED_SEEN.swap(opened, Ordering::Relaxed)) as f64 / frames,
        LOST.swap(0, Ordering::Relaxed) as f64 / frames
    );
}

#[inline]
fn kept_at<R>(opened: u64, address: u64, end: u64, f: impl FnOnce(&std::rc::Rc<Arc<Shadow>>) -> R) -> Option<R> {
    if answers::enabled() {
        return answers::cached(address, end).as_ref().map(f);
    }
    KEPT_ANSWERS.with_borrow(|(kept, _)| {
        kept.iter()
            .find(|k| k.opened == opened && k.from <= address && address < k.until && end <= k.end)
            .map(|k| f(&k.copy))
    })
}

fn keep(answer: Kept) {
    KEPT_ANSWERS.with_borrow_mut(|(kept, next)| {
        kept.retain(|k| k.opened == answer.opened);
        if kept.len() < KEPT {
            kept.push(answer);
        } else {
            *next %= KEPT;
            kept[*next] = answer;
            *next = (*next + 1) % KEPT;
        }
    });
}

pub(crate) enum Registered {
    Mirrored,
    Taken(bool),
    Uploaded(Arc<crate::memory::buffer_objects::Object>),
}

pub(crate) fn register(resource: usize, start: u64, len: u64) {
    if crate::tape::replaying() {
        if !recorded::held_back() {
            insert(resource, start, len, recorded::given(start, len).unwrap_or(Registered::Mirrored));
        }
        return;
    }
    let class = crate::memory::wc_heap::final_ranges::registering(start as usize, len as usize);
    insert(resource, start, len, class);
}

pub(crate) fn register_object(object: Arc<crate::memory::buffer_objects::Object>) {
    let (start, len) = (object.start as u64, object.len as u64);
    insert(0, start, len, Registered::Uploaded(object));
}

pub(crate) fn meets_registered(start: usize, len: usize) -> bool {
    let (start, end) = (start as u64, (start + len.max(1)) as u64);
    buffers().map().range(..(end, 0)).rev().take(256).any(|(_, e)| e.end > start)
}

fn insert(resource: usize, start: u64, len: u64, class: Registered) {
    let end = start + len;
    if crate::tape::taking() {
        let [flags, a, b, c] = recorded::class_words(&class);
        crate::tape::note(crate::tape::Hook::Registered, &[resource as u64, start, end, flags, a, b, c], &[]);
    }
    let take = match class {
        Registered::Taken(data) => Some(data),
        _ => None,
    };
    let uploaded = matches!(class, Registered::Uploaded(_));
    let mut stale: Vec<Arc<Shadow>> = Vec::new();
    let mut dropped: Vec<Arc<Shadow>> = Vec::new();
    let mut told = end;
    {
        let mut table = buffers_mut(Cause::Register);
        if !uploaded
            && crate::memory::buffer_objects::any()
            && table
                .map()
                .range(..(end, 0))
                .rev()
                .take(256)
                .any(|(_, e)| e.end > start && e.object.as_ref().is_some_and(|o| o.in_class()))
        {
            crate::memory::buffer_objects::registered_over(start as usize, len as usize);
        }
        if take.is_some() || uploaded {
            let over: Vec<(u64, usize)> = table
                .map()
                .range(..(end, 0))
                .rev()
                .take(256)
                .filter(|(k, e)| e.end > start && (k.1 != resource || uploaded))
                .map(|(k, _)| *k)
                .collect();
            for key in over {
                let (gone, old_radix) = table.remove(key);
                dropped.extend(old_radix);
                if let Some(entry) = &gone {
                    crate::submission::descriptor::stage::changed(key.0, entry.end);
                }
                let gone = gone.and_then(|e| e.shadow);
                if take.is_some() {
                    crate::memory::wc_heap::final_ranges::stale_entry(gone.is_some());
                }
                stale.extend(gone);
            }
        }
        let (taken, upload, object) = match class {
            Registered::Mirrored => (false, false, None),
            Registered::Taken(data) => (true, data, None),
            Registered::Uploaded(object) => (false, false, Some(object)),
        };
        let entry = Entry {
            end,
            shadow: None,
            taken,
            upload,
            object,
            radix: radix::RadixHandle::Unindexed,
            trimmed: 0,
            back: false,
        };
        let _edit = answers::changing(table.map(), (start, resource), end, Cause::Register);
        if let Some(old_end) = put_entry(&mut table, (start, resource), entry, &mut stale, &mut dropped) {
            told = told.max(old_end);
        }
        crate::submission::descriptor::stage::changed(start, told);
    }
    drop(dropped);
    for shadow in stale {
        retire_buffer(shadow);
    }
    if take.is_some() {
        let windows = {
            let loose = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
            let over = loose.range((start.saturating_sub(WINDOW), 0)..(end, 0)).filter(|(k, _)| k.0 + k.1 > start);
            over.filter(|(_, window)| !window.leaves_taken_out()).count()
        };
        for _ in 0..windows {
            crate::memory::regions::refused(crate::memory::regions::Refused::WindowBefore, start as usize, len as usize);
        }
    }
}

pub(crate) fn let_go_object(object: &Arc<crate::memory::buffer_objects::Object>) {
    let start = object.start as u64;
    crate::tape::note(crate::tape::Hook::ObjectLetGo, &[start], &[]);
    let mut dropped: Vec<Arc<Shadow>> = Vec::new();
    let gone: Vec<Arc<Shadow>> = {
        let mut table = buffers_mut(Cause::Remove);
        let keys: Vec<(u64, usize)> = table
            .map()
            .range((start, 0)..=(start, usize::MAX))
            .filter(|(_, e)| e.object.as_ref().is_some_and(|o| Arc::ptr_eq(o, object)))
            .map(|(k, _)| *k)
            .collect();
        keys.into_iter()
            .filter_map(|k| {
                let (entry, old_radix) = table.remove(k);
                dropped.extend(old_radix);
                entry
            })
            .filter_map(|e| {
                crate::submission::descriptor::stage::changed(start, e.end);
                e.shadow
            })
            .collect()
    };
    drop(dropped);
    for shadow in gone {
        retire_buffer(shadow);
    }
}

const COLD_FRAMES: u64 = 64;
const HOT_FRAMES: u32 = 4;
const COLD_LEAST: u64 = 64 << 10;
const PASS_MOST: usize = 64;

static DEMOTED: Mutex<std::collections::BTreeSet<u64>> = Mutex::new(std::collections::BTreeSet::new());

static MOVES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn direct_moves() -> [u64; 2] {
    std::array::from_fn(|i| MOVES[i].load(Ordering::Relaxed))
}

pub(crate) fn direct_pass() {
    if !crate::memory::hybrid::direct_reads::by_warmth() {
        return;
    }
    let frame = crate::submission::frame::current();
    let short = crate::memory::card_budget::room_short(0);
    let (mut cold, mut hot): (Vec<((u64, usize), u64)>, Vec<(u64, usize)>) = (Vec::new(), Vec::new());
    {
        let table = buffers();
        for (key, entry) in table.map().iter() {
            let Some(shadow) = &entry.shadow else { continue };
            if shadow.uploaded.is_none() || !entry.object.as_ref().is_some_and(|o| o.in_class()) {
                continue;
            }
            let (frames, age) = shadow.asked_lately(frame);
            if shadow.direct.is_some() {
                if frames >= HOT_FRAMES || !short {
                    hot.push(*key);
                }
            } else if short && shadow.len >= COLD_LEAST && age >= COLD_FRAMES {
                cold.push((*key, shadow.len));
            }
        }
    }
    if cold.is_empty() && hot.is_empty() {
        return;
    }
    cold.sort_unstable_by_key(|&(_, len)| std::cmp::Reverse(len));
    cold.truncate(PASS_MOST);
    hot.truncate(PASS_MOST);
    let mut dropped: Vec<Arc<Shadow>> = Vec::new();
    let gone: Vec<Arc<Shadow>> = {
        let mut table = buffers_mut(Cause::Reclass);
        let mut demoted = DEMOTED.lock().unwrap_or_else(|e| e.into_inner());
        let mut gone = Vec::new();
        for (key, moved_in) in cold.iter().map(|&(k, _)| (k, true)).chain(hot.iter().map(|&k| (k, false))) {
            let _edit = answers::changing(table.map(), key, key.0, Cause::Reclass);
            let Some(entry_end) = table.map().get(&key).filter(|e| e.shadow.is_some()).map(|e| e.end) else { continue };
            let (shadow, old_radix) = table.clear_shadow(key, None);
            dropped.extend(old_radix);
            let Some(shadow) = shadow else { continue };
            if moved_in {
                demoted.insert(key.0);
            } else {
                demoted.remove(&key.0);
            }
            MOVES[usize::from(!moved_in)].fetch_add(1, Ordering::Relaxed);
            crate::submission::descriptor::stage::changed(key.0, entry_end);
            gone.push(shadow);
        }
        gone
    };
    drop(dropped);
    for shadow in gone {
        crate::host::retire(shadow);
    }
}

fn no_writes(card: &Card) -> bool {
    card.before.try_lock().is_ok_and(|before| before.is_none())
}

const GIVE_BACK_IDLE_MS: u64 = 5_000;
const GIVE_BACK_IDLE_FRAMES: u64 = 60;

static GIVEN_BACK: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn given_back() -> [u64; 2] {
    std::array::from_fn(|i| GIVEN_BACK[i].load(Ordering::Relaxed))
}

pub(crate) fn give_back_pass(goal: u64) -> [u64; 4] {
    let mut cold: Vec<((u64, usize), u64)> = Vec::new();
    {
        let table = buffers();
        for (key, entry) in table.map().iter() {
            let Some(shadow) = &entry.shadow else { continue };
            if !made_again_whole(shadow) {
                continue;
            }
            let used = shadow.used.load(Ordering::Relaxed);
            if crate::host::long_ago(used, GIVE_BACK_IDLE_MS, GIVE_BACK_IDLE_FRAMES) {
                cold.push((*key, used));
            }
        }
    }
    if cold.is_empty() {
        return [0; 4];
    }
    let candidates = cold.len() as u64;
    cold.sort_unstable_by_key(|&(_, used)| used);
    let (mut gone, mut bytes, mut lowered) = (Vec::new(), 0u64, 0u64);
    let mut dropped: Vec<Arc<Shadow>> = Vec::new();
    {
        let mut table = buffers_mut(Cause::Release);
        for (key, _) in cold {
            if bytes >= goal || gone.len() >= PASS_MOST {
                break;
            }
            let _edit = answers::changing(table.map(), key, key.0, Cause::Release);
            let Some(entry) = table.map().get(&key) else { continue };
            let Some(shadow) = &entry.shadow else { continue };
            if !shadow.card.as_ref().is_some_and(no_writes) {
                continue;
            }
            if copy_held(shadow, entry) {
                if !shadow.lowered.swap(true, Ordering::Relaxed) && crate::memory::host_pools::cold_priority(&shadow.buffer, false) {
                    lowered += 1;
                }
                continue;
            }
            let entry_end = entry.end;
            let (shadow, old_radix) = table.clear_shadow(key, None);
            dropped.extend(old_radix);
            let Some(shadow) = shadow else { continue };
            bytes += shadow.len;
            crate::submission::descriptor::stage::changed(key.0, entry_end);
            gone.push(shadow);
        }
    }
    drop(dropped);
    let moved = gone.len() as u64;
    GIVEN_BACK[0].fetch_add(moved, Ordering::Relaxed);
    GIVEN_BACK[1].fetch_add(bytes, Ordering::Relaxed);
    for shadow in gone {
        crate::host::retire(shadow);
    }
    [moved, bytes, lowered, candidates]
}

pub(crate) fn living(all: &mut crate::memory::host_pools::Living) {
    let table = buffers();
    for shadow in table.map().values().filter_map(|entry| entry.shadow.as_ref()) {
        if let Some(lines) = &shadow.lines {
            all.add(&lines.heap, lines.bytes);
        } else if shadow.card.is_some() || shadow.owned() {
            all.add(&shadow.buffer, shadow.copy_width());
        }
    }
}

fn made_again_whole(shadow: &Shadow) -> bool {
    let Some(card) = &shadow.card else { return false };
    !(shadow.owned
        || shadow.window
        || shadow.taken
        || shadow.pieces
        || shadow.fed
        || shadow.uploaded.is_some()
        || shadow.readback.is_some()
        || shadow.direct.is_some()
        || !no_writes(card))
}

fn copy_held(shadow: &Arc<Shadow>, entry: &Entry) -> bool {
    let expected = 1 + usize::from(entry.radix.has_shadow());
    Arc::strong_count(shadow) > expected || crate::host::references(&shadow.buffer) > 1
}

pub(crate) fn trim_offer(ms: u64, frames: u64, out: &mut Vec<crate::memory::card_budget::trim::Candidate>) {
    let table = buffers();
    for (key, entry) in table.map().iter() {
        let Some(shadow) = &entry.shadow else { continue };
        if !made_again_whole(shadow) {
            continue;
        }
        let used = shadow.used.load(Ordering::Relaxed);
        if !crate::host::long_ago(used, ms, frames) {
            continue;
        }
        out.push(crate::memory::card_budget::trim::Candidate {
            kind: crate::memory::card_budget::trim::Kind::Buffer,
            key: [key.0, key.1 as u64],
            used,
            bytes: shadow.len,
            held: copy_held(shadow, entry),
            back: entry.back,
        });
    }
}

pub(crate) fn trim_let_go(chosen: &[crate::memory::card_budget::trim::Candidate]) -> crate::memory::card_budget::trim::Gone {
    let now = crate::host::moment().max(1);
    let mut gone = crate::memory::card_budget::trim::Gone::none();
    let mut dropped: Vec<Arc<Shadow>> = Vec::new();
    {
        let mut table = buffers_mut(Cause::Release);
        for c in chosen {
            let key = (c.key[0], c.key[1] as usize);
            let _edit = answers::changing(table.map(), key, key.0, Cause::Release);
            let Some(entry) = table.map().get(&key) else { continue };
            let free = entry.shadow.as_ref().is_some_and(|s| {
                made_again_whole(s) && s.used.load(Ordering::Relaxed) == c.used && !copy_held(s, entry)
            });
            if !free {
                continue;
            }
            let entry_end = entry.end;
            let (shadow, old_radix) = table.clear_shadow(key, Some(now));
            dropped.extend(old_radix);
            let Some(shadow) = shadow else { continue };
            crate::submission::descriptor::stage::changed(key.0, entry_end);
            gone.push(shadow.len, shadow);
        }
    }
    drop(dropped);
    gone
}

pub(crate) fn object_written(object: &Arc<crate::memory::buffer_objects::Object>) -> crate::memory::buffer_objects::Closed {
    let start = object.start as u64;
    let shadow = {
        let table = buffers();
        table
            .map()
            .range((start, 0)..=(start, usize::MAX))
            .find(|(_, e)| e.object.as_ref().is_some_and(|o| Arc::ptr_eq(o, object)))
            .and_then(|(_, e)| e.shadow.clone())
            .filter(|s| s.uploaded.is_some())
    };
    let Some(shadow) = shadow else {
        return crate::memory::buffer_objects::Closed::BeforeUse;
    };
    if shadow.direct.is_some() {
        return crate::memory::buffer_objects::Closed::Sent(object.len as u64);
    }
    let _census = super::census_paths::scope(super::census_paths::Caller::Object);
    let whole = || owned_upload(&shadow, Upload::Written);
    let Some(pages) = &shadow.object_pages else {
        whole();
        return crate::memory::buffer_objects::Closed::Sent(shadow.len);
    };
    let written = |pieces: &[(usize, usize)], bytes| taken_upload::send_pieces(&shadow, pieces, bytes);
    let asks = if object.in_class() { object_pages::Asks::Now } else { object_pages::Asks::NoMore };
    match pages.close(object.start, object.start + object.len, asks, whole, written).bytes() {
        0 => {
            #[cfg(feature = "diagnostics")]
            crate::memory::buffer_objects::check::now(object);
            crate::memory::buffer_objects::Closed::Unchanged
        }
        sent => crate::memory::buffer_objects::Closed::Sent(sent as u64),
    }
}

fn taken_copy(start: u64) -> Option<Arc<Shadow>> {
    buffers()
        .map()
        .range((start, 0)..=(start, usize::MAX))
        .map(|(_, e)| e)
        .find(|e| e.taken)
        .and_then(|e| e.shadow.clone().filter(|s| s.taken))
}

pub(crate) fn taken_written(start: u64) -> Option<bool> {
    if let Some(shadow) = taken_copy(start) {
        taken_closed(&shadow);
        return Some(true);
    }
    let shadow = {
        let mut table = buffers_mut(Cause::Store);
        let _edit = answers::uploading(table.map(), start);
        match table.mark_taken_upload(start, false)? {
            Some(shadow) => shadow,
            None => return Some(false),
        }
    };
    taken_closed(&shadow);
    Some(true)
}

fn taken_closed(shadow: &Arc<Shadow>) {
    let whole = || owned_upload(shadow, Upload::Written);
    let Some(pages) = &shadow.object_pages else {
        whole();
        return;
    };
    let (start, end) = (shadow.start as usize, (shadow.start + shadow.len) as usize);
    let written = |pieces: &[(usize, usize)], bytes| taken_upload::send_pieces(shadow, pieces, bytes);
    pages.close(start, end, object_pages::taken_asks(), whole, written);
}

pub(crate) fn readback_written(start: u64) -> bool {
    let shadow = {
        let mut table = buffers_mut(Cause::Store);
        let _edit = answers::uploading(table.map(), start);
        match table.mark_taken_upload(start, true) {
            Some(Some(shadow)) => shadow,
            _ => return false,
        }
    };
    owned_upload(&shadow, Upload::Readback);
    true
}

pub(crate) fn let_go_taken(start: u64) -> bool {
    crate::tape::note(crate::tape::Hook::TakenLetGo, &[start], &[]);
    taken_direct::let_go(start as usize);
    let mut dropped: Vec<Arc<Shadow>> = Vec::new();
    let gone: Vec<Option<Arc<Shadow>>> = {
        let mut table = buffers_mut(Cause::Remove);
        let keys: Vec<(u64, usize)> =
            table.map().range((start, 0)..=(start, usize::MAX)).filter(|(_, e)| e.taken).map(|(k, _)| *k).collect();
        keys.into_iter()
            .filter_map(|k| {
                let (entry, old_radix) = table.remove(k);
                dropped.extend(old_radix);
                entry
            })
            .map(|e| {
                crate::submission::descriptor::stage::changed(start, e.end);
                e.shadow
            })
            .collect()
    };
    drop(dropped);
    let any = !gone.is_empty();
    for shadow in gone.into_iter().flatten() {
        retire_buffer(shadow);
    }
    any
}

pub(crate) fn let_go_owned(start: u64) -> bool {
    let (mut gone, mut dropped) = (Vec::new(), Vec::new());
    {
        let mut table = buffers_mut(Cause::Release);
        let keys: Vec<(u64, usize)> = table
            .map()
            .range((start, 0)..=(start, usize::MAX))
            .filter(|(_, e)| e.shadow.as_ref().is_some_and(|s| s.owned() && !s.taken && !s.pieces))
            .map(|(k, _)| *k)
            .collect();
        for key in keys {
            let _edit = answers::changing(table.map(), key, key.0, Cause::Release);
            let Some(entry_end) = table.map().get(&key).map(|e| e.end) else { continue };
            let (shadow, old_radix) = table.clear_shadow(key, None);
            dropped.extend(old_radix);
            crate::submission::descriptor::stage::changed(key.0, entry_end);
            gone.extend(shadow);
        }
    }
    drop(dropped);
    let any = !gone.is_empty();
    gone.into_iter().for_each(retire_buffer);
    any
}

#[derive(Clone, Copy)]
pub(crate) enum Upload {
    First,
    Written,
    Readback,
}

pub(crate) struct OwnedSend {
    pub(crate) copy: Arc<Shadow>,
    pub(crate) upload: ID3D12Resource,
    pub(crate) dst_at: u64,
    pub(crate) offset: u64,
    pub(crate) len: u64,
    parts: Vec<(u64, u64)>,
    arena: Option<usize>,
}

impl OwnedSend {
    pub(crate) fn own_buffer(&self) -> bool {
        self.arena.is_none()
    }

    pub(crate) fn runs(&self) -> impl Iterator<Item = object_pages::Run> + '_ {
        object_pages::runs(self.dst_at, self.offset, self.len, &self.parts)
    }
}

struct Sends {
    sends: Vec<OwnedSend>,
    staging: crate::memory::staging::Staging,
    seq: u64,
}

static OWNED_SENDS: Mutex<Sends> = Mutex::new(Sends {
    sends: Vec::new(),
    seq: 0,
    staging: crate::memory::staging::Staging::new("upload memory of buffer objects and taken buffers", crate::memory::buffer_objects::upload_memory),
});
static OWNED_WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn sweep_uploads(now: u64) {
    if let Ok(mut sends) = OWNED_SENDS.try_lock() {
        sends.staging.sweep_idle(now);
    }
}

pub(crate) static OWNED_UPLOADS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn first_sends(
    len: u64,
    made: &mut Option<crate::memory::staging::Made>,
) -> Result<(std::sync::MutexGuard<'static, Sends>, crate::memory::staging::Piece), crate::memory::staging::Want> {
    let mut sends = crate::diag::lock_waits::lock(crate::diag::lock_waits::Lock::OwnedUploads, &OWNED_SENDS);
    let piece = sends.staging.cut_from(len, made)?;
    OWNED_WAITING.store(true, Ordering::Release);
    Ok((sends, piece))
}

fn owned_upload(shadow: &Arc<Shadow>, why: Upload) -> bool {
    if shadow.direct.is_some() {
        return true;
    }
    if matches!(why, Upload::Written)
        && let Some(read) = object_direct::written(shadow)
    {
        return read;
    }
    if taken_upload::reads_unlocked(shadow, why) {
        return taken_upload::send(shadow);
    }
    owned_upload_locked(shadow, why)
}

fn owned_upload_locked(shadow: &Arc<Shadow>, why: Upload) -> bool {
    let mut made: Option<crate::memory::staging::Made> = None;
    loop {
        let mut sends = crate::diag::lock_waits::lock(
            crate::diag::lock_waits::Lock::OwnedUploads,
            &OWNED_SENDS,
        );
        match sends.staging.cut_from(shadow.len, &mut made) {
            Ok(piece) => {
                let read = owned_upload_held(sends, piece, shadow, why);
                drop(made);
                return read;
            }
            Err(want) => {
                drop(sends);
                drop(made.take());
                match want.make() {
                    Some(m) => made = Some(m),
                    None => {
                        no_upload(shadow);
                        return false;
                    }
                }
            }
        }
    }
}

fn no_upload(shadow: &Shadow) {
    if shadow.uploaded.is_some() {
        crate::memory::buffer_objects::no_upload();
    } else if OWNED_UPLOADS[4].fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::warn!(
            start = format_args!("{:#x}", shadow.start),
            len = shadow.len,
            "taken buffer: its bytes could not go up to its copy, no upload buffer"
        );
    }
}

fn owned_upload_held(
    mut sends: std::sync::MutexGuard<'static, Sends>,
    piece: crate::memory::staging::Piece,
    shadow: &Arc<Shadow>,
    why: Upload,
) -> bool {
    let len = shadow.len;
    let mut read = true;
    let crate::memory::staging::Piece { buffer: upload, offset, data, arena } = piece;
    let into = unsafe { std::slice::from_raw_parts_mut(data, len as usize) };
    match &shadow.uploaded {
        Some(object) => {
            let why = match why {
                Upload::First => crate::memory::buffer_objects::Sent::First,
                Upload::Written | Upload::Readback => crate::memory::buffer_objects::Sent::Close,
            };
            #[cfg(feature = "diagnostics")]
            {
                let mut beside = vec![0u8; len as usize];
                if !crate::host::read_title(shadow.start as *const u8, &mut beside) {
                    beside.fill(0);
                    read = false;
                }
                into.copy_from_slice(&beside);
                crate::memory::buffer_objects::sent(object, why, &beside);
            }
            #[cfg(not(feature = "diagnostics"))]
            {
                if !crate::host::read_title(shadow.start as *const u8, into) {
                    into.fill(0);
                    read = false;
                }
                crate::memory::buffer_objects::sent(object, why, into);
            }
        }
        None => {
            if let Some(rb) = &shadow.readback {
                let mut beside = vec![0u8; len as usize];
                crate::memory::copy_back::readbacks::upload_snapshot(rb, &mut beside);
                into.copy_from_slice(&beside);
            } else if !crate::host::read_title(shadow.start as *const u8, into) {
                into.fill(0);
                read = false;
            }
            if !matches!(why, Upload::Readback) {
                let i = why as usize * 2;
                OWNED_UPLOADS[i].fetch_add(1, Ordering::Relaxed);
                OWNED_UPLOADS[i + 1].fetch_add(len, Ordering::Relaxed);
            }
        }
    }
    #[cfg(test)]
    taken_upload::pause_after_read();
    sends.seq += 1;
    shadow.newest_upload.store(sends.seq, Ordering::Relaxed);
    let dst_at = shadow.base_offset();
    sends.sends.push(OwnedSend { copy: shadow.clone(), upload, dst_at, offset, len, parts: Vec::new(), arena });
    object_direct::queued(shadow);
    OWNED_WAITING.store(true, Ordering::Release);
    read
}

pub(crate) fn object_direct_line(frames: f64) {
    object_direct::line(frames, || {
        let members = taken_direct::members();
        let in_card = members.iter().filter_map(|&start| taken_copy(start as u64));
        [in_card.filter(|copy| copy.object_direct.is_some()).count(), members.len()]
    });
}

pub(crate) fn owned_sends_waiting() -> bool {
    OWNED_WAITING.load(Ordering::Acquire)
}

pub(crate) fn owned_sends(number: u64) -> Vec<OwnedSend> {
    let mut s = crate::diag::lock_waits::lock(
        crate::diag::lock_waits::Lock::OwnedUploads,
        &OWNED_SENDS,
    );
    OWNED_WAITING.store(false, Ordering::Release);
    let sends = std::mem::take(&mut s.sends);
    for send in &sends {
        s.staging.taken(send.arena, number);
        object_direct::taken(&send.copy, number);
    }
    sends
}

fn retire_buffer(shadow: Arc<Shadow>) {
    use crate::memory::alias_pool::left;
    use crate::presentation::upscale::reset;
    if !shadow.owned() || shadow.pieces {
        crate::host::retire(shadow);
    } else if reset::letting_go(0) {
        let bytes = shadow.copy_width();
        left::let_go(left::Thing::Buffer(Box::new(shadow), bytes));
    } else if reset::guarding_buffers() {
        let bytes = shadow.copy_width();
        if let Err(shadow) = reset::hold(shadow, bytes) {
            crate::host::retire(shadow);
        }
    } else {
        crate::host::retire(shadow);
    }
}

pub(crate) fn unregister(resource: usize, start: u64) {
    take_entry((start, resource), crate::submission::descriptor::stage::changed, retire_buffer);
}

fn retire_unlocked() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("COROQ_COPY_RETIRE_UNLOCKED")
            .ok()
            .is_none_or(|v| v.trim() != "0")
    }) || crate::presentation::upscale::reset::guarding_buffers()
}

fn put_entry(
    table: &mut BufferTable,
    key: (u64, usize),
    entry: Entry,
    stale: &mut Vec<Arc<Shadow>>,
    dropped: &mut Vec<Arc<Shadow>>,
) -> Option<u64> {
    let (old, old_radix) = table.insert(key, entry);
    let old = old?;
    if retire_unlocked() {
        stale.extend(old.shadow);
        dropped.extend(old_radix);
    }
    Some(old.end)
}

fn take_entry(key: (u64, usize), changed: impl FnOnce(u64, u64), retire: impl FnOnce(Arc<Shadow>)) {
    let (copy, old_radix) = {
        let mut table = buffers_mut(Cause::Remove);
        let (entry, old_radix) = table.remove(key);
        let Some(entry) = entry else { return };
        changed(key.0, entry.end);
        if !retire_unlocked() {
            return;
        }
        (entry.shadow, old_radix)
    };
    drop(old_radix);
    if let Some(copy) = copy {
        retire(copy);
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn extent(address: u64) -> Option<(u64, u64)> {
    let end = address.checked_add(1)?;
    let table = buffers();
    let map = table.map();
    let key = holding_radix(map, address, end)?;
    let entry = map.get(&key)?;
    Some((key.0, entry.end - key.0))
}

pub(crate) fn registered_around(address: u64, len: u64) -> Option<(u64, u64)> {
    let end = address.checked_add(len.max(1))?;
    let table = buffers();
    let key = holding_radix(table.map(), address, end)?;
    table.map().get(&key).map(|entry| (key.0, entry.end - key.0))
}

#[track_caller]
pub(crate) fn find(address: u64, len: u64) -> Option<Arc<Shadow>> {
    found(address, len).map(Found::shared)
}

#[track_caller]
pub(crate) fn found(address: u64, len: u64) -> Option<Found> {
    let end = address.checked_add(len.max(1))?;
    if crate::memory::streamed::card_pieces::holds(address, len) {
        census::request(Request::Piece);
        return crate::memory::streamed::card_pieces::answer(address).map(Found::Shared);
    }
    #[cfg(feature = "diagnostics")]
    if crate::memory::pager::in_arena(address as usize, 1) {
        crate::memory::streamed::card_pieces::arena_asked(address, std::panic::Location::caller());
    }
    if radix_on() && during_changes::this_turn() {
        return found_during_changes(address, len, end);
    }
    let opened = RADIX.epoch();
    if let Some(copy) = kept_at(opened, address, end, std::rc::Rc::clone) {
        #[cfg(feature = "diagnostics")]
        if copy.fed {
            KEPT_ASKS[0].fetch_add(1, Ordering::Relaxed);
        }
        census::request(Request::Kept);
        return Some(Found::Kept(copy));
    }
    if answers::enabled() {
        answers::discard_stale();
    } else {
        KEPT_ANSWERS.with_borrow_mut(|(kept, _)| {
            if kept.iter().any(|k| k.opened != opened) {
                kept.retain(|k| k.opened == opened);
            }
        });
    }
    let mut path = Request::Read;
    let copy = if radix_on() {
        lookup_fast(address, len, end, opened, &mut path)
    } else {
        lookup(address, len, end, &mut path)
    };
    census::request(path);
    copy.map(Found::Shared)
}

#[track_caller]
fn found_during_changes(address: u64, len: u64, end: u64) -> Option<Found> {
    let mut path = Request::Read;
    let copy = match RADIX_TLS.with_borrow_mut(|tls| RADIX.find(tls, address, end)) {
        radix::FastLookup::Kept(copy) => {
            #[cfg(feature = "diagnostics")]
            KEPT_ASKS[0].fetch_add(1, Ordering::Relaxed);
            census::request(Request::Kept);
            return Some(Found::Kept(copy));
        }
        fast => answered(fast, address, len, end, &mut path),
    };
    census::request(path);
    copy.map(Found::Shared)
}

#[track_caller]
fn lookup_fast(address: u64, len: u64, end: u64, opened: u64, path: &mut Request) -> Option<Arc<Shadow>> {
    let fast = RADIX_TLS.with_borrow_mut(|tls| RADIX.lookup_with_tls(tls, opened, address, end));
    answered(fast, address, len, end, path)
}

#[track_caller]
fn answered(
    fast: radix::FastLookup<Shadow>,
    address: u64,
    len: u64,
    end: u64,
    path: &mut Request,
) -> Option<Arc<Shadow>> {
    match fast {
        radix::FastLookup::Hit { copy, has_object } => {
            if has_object
                && let Some(object) = &copy.uploaded
            {
                if !object.in_class() {
                    return lookup(address, len, end, path);
                }
                *path = Request::Fast;
                return Some(copy);
            }
            *path = Request::Fast;
            note_small(&copy);
            Some(copy)
        }
        radix::FastLookup::Kept(copy) => {
            *path = Request::Kept;
            Some(Arc::clone(&copy))
        }
        radix::FastLookup::Miss { empty_granule } => {
            *path = Request::Fast;
            missed_fast(address, end, len, empty_granule, path)
        }
        radix::FastLookup::SlowPath => lookup(address, len, end, path),
    }
}

fn fast_extent(base: u64, end: u64) -> radix::FastViewExtent {
    if radix_on() && during_changes::this_turn() {
        return RADIX_TLS.with_borrow_mut(|tls| RADIX.holds(tls, base, end));
    }
    let opened = RADIX.epoch();
    if kept_at(opened, base, end, |_| ()).is_some() {
        return radix::FastViewExtent::Held;
    }
    if radix_on() {
        RADIX_TLS.with_borrow_mut(|tls| RADIX.check_held_with_tls(tls, opened, base, end))
    } else {
        radix::FastViewExtent::SlowPath
    }
}

pub(crate) fn held(address: u64, len: u64) -> bool {
    let Some(end) = address.checked_add(len.max(1)) else {
        return false;
    };
    if crate::memory::streamed::card_pieces::holds(address, len) {
        return true;
    }
    match fast_extent(address, end) {
        radix::FastViewExtent::Held => return true,
        radix::FastViewExtent::EmptyGranule | radix::FastViewExtent::Past(_) => {
            return crate::memory::fed_heap::frame_pages::asked_for(address).is_some();
        }
        radix::FastViewExtent::SlowPath => {}
    }
    let known = holding_radix(buffers().map(), address, end).is_some();
    known || crate::memory::fed_heap::frame_pages::asked_for(address).is_some()
}

const NULL_PAGE: u64 = 0x1_0000;

pub(crate) static NULL_ASKS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn in_null_page(address: u64) -> bool {
    address < NULL_PAGE
}

pub(crate) fn zeros() -> Option<u64> {
    zeros_made().map(|z| z.1)
}

pub(crate) fn zeros_buffer() -> Option<&'static ID3D12Resource> {
    zeros_made().map(|z| &z.0)
}

pub(crate) const ZEROS_LEN: u64 = NULL_PAGE;

static ZEROS: std::sync::OnceLock<(ID3D12Resource, u64)> = std::sync::OnceLock::new();

fn zeros_made() -> Option<&'static (ID3D12Resource, u64)> {
    ZEROS.get().or_else(make_zeros)
}

#[cold]
fn make_zeros() -> Option<&'static (ID3D12Resource, u64)> {
    static FAILED_IN: AtomicU64 = AtomicU64::new(u64::MAX);
    static FAILURES: AtomicU64 = AtomicU64::new(0);
    static MAKING: Mutex<()> = Mutex::new(());
    if FAILED_IN.load(Ordering::Acquire) == crate::submission::frame::current() {
        return None;
    }
    let _making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(made) = ZEROS.get() {
        return Some(made);
    }
    let frame = crate::submission::frame::current();
    if FAILED_IN.load(Ordering::Acquire) == frame {
        return None;
    }
    let made = host().and_then(|host| {
        host.shared_zeros(crate::memory::host_pools::Pool::Copies, NULL_PAGE, "zeros for views at a null address")
    });
    let Some(made) = made else {
        FAILED_IN.store(frame, Ordering::Release);
        if FAILURES.fetch_add(1, Ordering::Relaxed) == 0 {
            tracing::warn!(frame, "zero buffer: not made, tried again in a later frame (said once; counted)");
        }
        return None;
    };
    let failures = FAILURES.load(Ordering::Relaxed);
    if failures > 0 {
        tracing::info!(frame, failures, "zero buffer: made after failed attempts");
    }
    Some(ZEROS.get_or_init(|| made))
}

#[cfg(feature = "diagnostics")]
fn say_null_ask(address: u64, len: u64, at: &'static std::panic::Location<'static>) {
    static SAID: Mutex<Vec<(&'static std::panic::Location<'static>, u64)>> = Mutex::new(Vec::new());
    let times = {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        match said.iter_mut().find(|s| s.0 == at) {
            Some(s) => {
                s.1 += 1;
                s.1
            }
            None => {
                said.push((at, 1));
                1
            }
        }
    };
    if !times.is_power_of_two() {
        return;
    }
    tracing::warn!(
        address = format_args!("{address:#x}"),
        len,
        times,
        asked_at = %at,
        "host copy: of title memory asked for in the first 64 KiB, or outside buffers where its window would begin there, \
         none is made"
    );
}

fn holding<C>(map: &BTreeMap<(u64, usize), Entry<C>>, address: u64, end: u64) -> Option<(u64, usize)> {
    map.range(..=(address, usize::MAX)).rev().take(scan_most()).find(|(_, e)| e.end >= end).map(|(k, _)| *k)
}

fn holding_radix(map: &Buffers, address: u64, end: u64) -> Option<(u64, usize)> {
    if !radix_on() {
        return holding(map, address, end);
    }
    match RADIX.holding_locked(address, end) {
        Ok(holder) => holder.map(|h| h.key),
        Err(()) => holding(map, address, end),
    }
}

fn heap_buffer(map: &Buffers, key: (u64, usize)) -> Option<(u64, u64)> {
    let end = map.get(&key)?.end;
    if !crate::memory::regions::in_graphics_heap(key.0 as usize, end as usize) {
        return None;
    }
    map.range(..=(key.0, usize::MAX))
        .filter(|(k, e)| e.end >= end && crate::memory::regions::in_graphics_heap(k.0 as usize, e.end as usize))
        .map(|(k, e)| (k.0, e.end))
        .min_by_key(|&(start, end)| (start, std::cmp::Reverse(end)))
}

fn holding_entry<C>(
    map: &BTreeMap<(u64, usize), Entry<C>>,
    address: u64,
    end: u64,
) -> Option<((u64, usize), &Entry<C>, u64)> {
    let mut from = None;
    let mut passed = 0;
    for (k, e) in map.range(..=(address, usize::MAX)).rev().take(scan_most()) {
        let from = *from.get_or_insert(k.0);
        if e.end >= end {
            return Some((*k, e, from.max(passed)));
        }
        passed = passed.max(e.end);
    }
    None
}

fn holding_entry_radix(map: &Buffers, address: u64, end: u64) -> Option<((u64, usize), &Entry, u64)> {
    if !radix_on() {
        return holding_entry(map, address, end);
    }
    match RADIX.holding_locked(address, end) {
        Ok(Some(holder)) => {
            let entry = map.get(&holder.key)?;
            let prev_start = map.range(..=(address, usize::MAX)).next_back().map_or(holder.key.0, |(k, _)| k.0);
            Some((holder.key, entry, holder.min_from.max(prev_start)))
        }
        Ok(None) => None,
        Err(()) => holding_entry(map, address, end),
    }
}

fn next_start_above<C>(map: &BTreeMap<(u64, usize), Entry<C>>, address: u64) -> u64 {
    map.range((std::ops::Bound::Excluded((address, usize::MAX)), std::ops::Bound::Unbounded))
        .next()
        .map_or(u64::MAX, |(k, _)| k.0)
}

pub(crate) fn view_extent(base: u64, width: u64, read_end: u64) -> u64 {
    if width == 0 || !width.is_multiple_of(16) {
        return width;
    }
    let Some(end) = base.checked_add(width) else { return width };
    match fast_extent(base, end) {
        radix::FastViewExtent::Held => return width,
        #[cfg(not(feature = "diagnostics"))]
        radix::FastViewExtent::EmptyGranule => return width,
        #[cfg(not(feature = "diagnostics"))]
        radix::FastViewExtent::Past(till) => {
            return till.map_or(width, |till| width_inside(base, width, read_end, till));
        }
        #[cfg(feature = "diagnostics")]
        radix::FastViewExtent::EmptyGranule | radix::FastViewExtent::Past(_) => {}
        radix::FastViewExtent::SlowPath => {}
    }
    let table = buffers();
    let map = table.map();
    if holding_radix(map, base, end).is_some() {
        return width;
    }
    let Some((_, entry)) = map.range((base, 0)..=(base, usize::MAX)).max_by_key(|(_, e)| e.end) else {
        return width;
    };
    let till = entry.end;
    #[cfg(feature = "diagnostics")]
    {
        let tail_held = map.range((till, 0)..(end, 0)).next().is_some();
        let chain = entry.object.as_ref().map(|o| o.chain());
        drop(table);
        let len = till - base;
        padded::seen(base, len, width, len.next_multiple_of(16) == width, read_end <= till, tail_held, chain);
    }
    width_inside(base, width, read_end, till)
}

fn width_inside(base: u64, width: u64, read_end: u64, till: u64) -> u64 {
    let len = till - base;
    if len.next_multiple_of(16) == width && read_end <= till { len } else { width }
}

#[cfg(feature = "diagnostics")]
mod padded {
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use crate::diag::title_writers::DEPTH;

    const CUT: usize = 0;
    const NOT_PADDED: usize = 16;
    const READ_PAST: usize = 17;
    const TAIL_HELD: usize = 18;
    const WINDOWS: usize = 19;
    const N: usize = 20;
    static COUNTS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
    static LAST: Mutex<[u64; N]> = Mutex::new([0; N]);

    #[derive(Default)]
    struct Site {
        views: u64,
        buffers: u64,
        most: u64,
    }
    type Sites = HashMap<[u64; DEPTH], Site>;
    static SITES: Mutex<Option<Sites>> = Mutex::new(None);
    static CUT_TO: Mutex<Option<HashSet<(u64, u64)>>> = Mutex::new(None);
    const BUFFERS_MOST: usize = 1 << 16;

    pub(super) fn seen(
        base: u64,
        len: u64,
        width: u64,
        padded: bool,
        inside: bool,
        tail_held: bool,
        chain: Option<[u64; DEPTH]>,
    ) {
        let add = |i: usize| COUNTS[i].fetch_add(1, Relaxed);
        if !padded {
            add(NOT_PADDED);
            return;
        }
        if !inside {
            add(READ_PAST);
            return;
        }
        let cut = width - len;
        add(CUT + cut as usize);
        if tail_held {
            add(TAIL_HELD);
        }
        let new = {
            let mut set = CUT_TO.lock().unwrap_or_else(|e| e.into_inner());
            let set = set.get_or_insert_with(HashSet::new);
            set.len() < BUFFERS_MOST && set.insert((base, len))
        };
        let mut sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
        let site = sites.get_or_insert_with(HashMap::new).entry(chain.unwrap_or([0; DEPTH])).or_default();
        site.views += 1;
        site.buffers += u64::from(new);
        site.most = site.most.max(cut);
    }

    pub(super) fn window_made() {
        COUNTS[WINDOWS].fetch_add(1, Relaxed);
    }

    pub(super) fn report(frames: f64) {
        let now: [u64; N] = std::array::from_fn(|i| COUNTS[i].load(Relaxed));
        let last = std::mem::replace(&mut *LAST.lock().unwrap_or_else(|e| e.into_inner()), now);
        let per = |i: usize| (now[i] - last[i]) as f64 / frames.max(1.0);
        let cut_now: u64 = now[CUT..CUT + 16].iter().sum();
        let cut_last: u64 = last[CUT..CUT + 16].iter().sum();
        let by_bytes: Vec<String> =
            (1..16).filter(|&b| now[CUT + b] > 0).map(|b| format!("{b} B {}", now[CUT + b])).collect();
        let sites: Vec<String> = {
            let sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
            let mut rows: Vec<(&[u64; DEPTH], &Site)> = sites.iter().flatten().collect();
            rows.sort_by_key(|r| std::cmp::Reverse(r.1.views));
            rows.iter()
                .take(12)
                .map(|(chain, s)| {
                    let by = if chain.iter().all(|&f| f == 0) {
                        "a buffer of the API's".to_owned()
                    } else {
                        crate::diag::title_writers::chain_text(chain)
                    };
                    format!("{} views, {} buffers, up to {} B cut: {by}", s.views, s.buffers, s.most)
                })
                .collect()
        };
        let (alive, alive_bytes) = super::windows_in_heaps();
        tracing::debug!(
            "  buffer views whose description pads their buffer (the width rounded up to 16 B past it), per frame: \
             found by the buffer cut to its size {:.1} ({cut_now} since the start; by the bytes cut: {}); left to the \
             padded width: not the buffer's size rounded up to 16 B {:.1} ({} since the start), elements past the \
             buffer's end {:.1} ({} since the start); cut with another buffer registered in the bytes left out (must \
             be 0) {} since the start; by the creation of the buffer cut to, since the start: {}. Windows outside \
             buffers for asks in the two heaps: made {:.2} a frame ({} since the start), alive {alive} ({:.1} MB)",
            (cut_now - cut_last) as f64 / frames.max(1.0),
            if by_bytes.is_empty() { "none".to_owned() } else { by_bytes.join(", ") },
            per(NOT_PADDED),
            now[NOT_PADDED],
            per(READ_PAST),
            now[READ_PAST],
            now[TAIL_HELD],
            if sites.is_empty() { "none".to_owned() } else { sites.join("; ") },
            per(WINDOWS),
            now[WINDOWS],
            alive_bytes as f64 / 1e6,
        );
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn padded_report(frames: f64) {
    padded::report(frames);
}

#[cfg(feature = "diagnostics")]
fn windows_in_heaps() -> (u64, u64) {
    let loose = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
    loose
        .values()
        .filter(|s| crate::memory::buffer_objects::counts_miss(s.asked[0].load(Ordering::Relaxed) as usize))
        .fold((0, 0), |(n, bytes), s| (n + 1, bytes + s.len))
}

fn counts_small(shadow: &Shadow) -> bool {
    !shadow.owned && shadow.len.next_multiple_of(1 << 16) < CARD_LEAST
}

fn note_small(shadow: &Shadow) {
    if counts_small(shadow) {
        let frame = crate::submission::frame::current();
        if shadow.seen.load(Ordering::Relaxed) != frame && shadow.seen.swap(frame, Ordering::Relaxed) != frame {
            SMALL[if shadow.card.is_some() { 1 } else { 2 }].fetch_add(1, Ordering::Relaxed);
        }
    }
}

enum Plan {
    Uploaded(Arc<crate::memory::buffer_objects::Object>),
    Owned,
    Fed(u64, u64),
    Mirrored,
}

struct Seen {
    end: u64,
    taken: bool,
    object: Option<Arc<crate::memory::buffer_objects::Object>>,
    in_class: bool,
}

impl Seen {
    fn of(entry: &Entry) -> Seen {
        Seen {
            end: entry.end,
            taken: entry.taken,
            object: entry.object.clone(),
            in_class: entry.object.as_ref().is_some_and(|o| o.in_class()),
        }
    }

    fn holds(&self, entry: &Entry) -> bool {
        entry.end == self.end
            && entry.taken == self.taken
            && match (&entry.object, &self.object) {
                (None, None) => true,
                (Some(now), Some(then)) => Arc::ptr_eq(now, then) && now.in_class() == self.in_class,
                _ => false,
            }
    }
}

#[cfg(feature = "diagnostics")]
static LOST: AtomicU64 = AtomicU64::new(0);

#[track_caller]
fn lookup(address: u64, len: u64, end: u64, path: &mut Request) -> Option<Arc<Shadow>> {
    let mut upload: Option<crate::memory::staging::Made> = None;
    'ask: loop {
        let (key, seen, plan, cause) = {
            let table = buffers_read(true);
            let map = table.map();
            let Some((key, entry, from)) = holding_entry_radix(map, address, end) else {
                return missed(table, address, end, len, path);
            };
            if let Some(shadow) = &entry.shadow {
                #[cfg(feature = "diagnostics")]
                if entry.object.is_none() && shadow.fed {
                    KEPT_ASKS[1].fetch_add(1, Ordering::Relaxed);
                }
                if answers::enabled() {
                    answers::remember(address, key.0, from, next_start_above(map, address), entry, shadow);
                } else if entry.object.is_none() && shadow.fed && !during_changes::this_turn() {
                    keep(Kept {
                        opened: RADIX.epoch(),
                        from,
                        until: next_start_above(map, address),
                        end: entry.end,
                        copy: std::rc::Rc::new(shadow.clone()),
                    });
                }
                match &entry.object {
                    Some(object) if object.in_class() => return Some(shadow.clone()),
                    Some(_) if shadow.uploaded.is_some() => {}
                    _ => {
                        note_small(shadow);
                        return Some(shadow.clone());
                    }
                }
            }
            let bytes = entry.end - key.0;
            let plan = match &entry.object {
                Some(object) if object.in_class() => Plan::Uploaded(object.clone()),
                _ if crate::memory::regions::owned(key.0 as usize, bytes as usize) => Plan::Owned,
                _ if crate::memory::regions::in_graphics_heap(key.0 as usize, (key.0 + bytes) as usize)
                    && crate::memory::fed_heap::feeding(key.0, bytes) =>
                {
                    let heap = if crate::memory::fed_heap::on() && !crate::memory::fed_heap::made() { heap_buffer(map, key) } else { None };
                    let (from, to) = heap.unwrap_or((key.0, key.0 + bytes));
                    Plan::Fed(from, to)
                }
                _ => Plan::Mirrored,
            };
            let cause = if entry.shadow.is_some() { Cause::Reclass } else { Cause::Store };
            (key, Seen::of(entry), plan, cause)
        };
        *path = Request::Create;
        crate::memory::buffer_ahead::creating();
        let bytes = seen.end - key.0;
        let copy = match plan {
            Plan::Uploaded(object) => Arc::new(Shadow::uploaded_copy(object)?),
            Plan::Owned => Arc::new(Shadow::owned_copy(key.0, bytes, false)?),
            Plan::Fed(from, to) => match fed_for(key.0, bytes, from, to) {
                Some(fed) => fed,
                None => Arc::new(mirrored(key.0, bytes)?),
            },
            Plan::Mirrored => Arc::new(mirrored(key.0, bytes)?),
        };
        let enlisted = copy.carded().then(|| CARDED.enlist(&copy));
        let mut no_memory = false;
        loop {
            let mut table = buffers_mut(cause);
            let edit = answers::changing(table.map(), key, seen.end, cause);
            let check = match holding_radix(table.map(), address, end) {
                Some(k) if k == key => table.map().get(&key).filter(|e| seen.holds(e)).map(|e| {
                    let stale = !seen.in_class && e.shadow.as_ref().is_some_and(|s| s.uploaded.is_some());
                    (e.end, e.taken, e.upload, stale, if stale { None } else { e.shadow.clone() })
                }),
                _ => None,
            };
            let Some((entry_end, entry_taken, entry_upload, stale, stored)) = check else {
                drop(edit);
                drop(table);
                lost(copy);
                continue 'ask;
            };
            if let Some(shadow) = stored {
                drop(edit);
                drop(table);
                lost(copy);
                note_small(&shadow);
                return Some(shadow);
            }
            let first = (copy.uploaded.is_some() && copy.direct.is_none()) || (entry_taken && entry_upload && copy.taken);
            let sends = if first && !no_memory {
                match first_sends(copy.len, &mut upload) {
                    Ok(sends) => Some(sends),
                    Err(want) => {
                        drop(edit);
                        drop(table);
                        drop(upload.take());
                        match want.make() {
                            Some(made) => upload = Some(made),
                            None => no_memory = true,
                        }
                        continue;
                    }
                }
            } else {
                None
            };
            if let Some(object) = &copy.uploaded {
                object.first_use();
            }
            if let Some(rb) = &copy.readback {
                rb.copy_made(&copy);
            }
            if first && copy.uploaded.is_none() {
                table.clear_upload(&key);
            }
            let (old, old_radix, trimmed) = table.set_shadow(key, copy.clone());
            let old = if stale { old } else { None };
            if old.is_some() {
                crate::submission::descriptor::stage::changed(key.0, entry_end);
            }
            if trimmed != 0 {
                crate::memory::card_budget::trim::made_again(crate::memory::card_budget::trim::Kind::Buffer, trimmed);
            }
            drop(edit);
            drop(table);
            drop(old_radix);
            super::census_paths::created(&copy);
            match sends {
                Some((sends, piece)) => {
                    owned_upload_held(sends, piece, &copy, Upload::First);
                }
                None if first => no_upload(&copy),
                None => {}
            }
            if let Some(old) = old {
                retire_buffer(old);
            }
            if let Some(enlisted) = enlisted {
                enlisted.keep();
            }
            note_small(&copy);
            return Some(copy);
        }
    }
}

fn lost(copy: Arc<Shadow>) {
    #[cfg(feature = "diagnostics")]
    if !copy.fed {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
    drop(copy);
}

fn fed_for(start: u64, len: u64, from: u64, to: u64) -> Option<Arc<Shadow>> {
    static MAKING: Mutex<()> = Mutex::new(());
    let making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if !crate::memory::fed_heap::feeding(start, len) {
        return None;
    }
    if let Some(fed) = crate::memory::fed_heap::holding(start, len) {
        return Some(fed);
    }
    if crate::memory::fed_heap::made() {
        crate::memory::fed_heap::beside(start, len);
        return None;
    }
    let fed = Shadow::fed_copy(from, to - from).map(Arc::new);
    if let Some(fed) = &fed
        && crate::memory::fed_heap::fill(fed)
    {
        return Some(fed.clone());
    }
    let filled = crate::memory::fed_heap::holding(start, len);
    if filled.is_none() {
        crate::memory::fed_heap::refused(start, len, "its card buffer, or upload memory for its first fill, could not be made");
    }
    drop(making);
    drop(fed);
    filled
}

fn mirrored(start: u64, len: u64) -> Option<Shadow> {
    let size = len.next_multiple_of(1 << 16);
    let (buffer, data) = host()?.shared_buffer(crate::memory::host_pools::Pool::Copies, size)?;
    crate::host::name(&buffer, || format!("title buffer {start:#x}+{len:#x}"));
    let (buffer, card) = match card_for(size) {
        Some(on_card) => {
            crate::host::name(&on_card, || format!("title buffer {start:#x}+{len:#x} on the card"));
            tracing::debug!(start = format_args!("{start:#x}"), len, "host copy: a buffer's is in the card's memory");
            let card = Card {
                _life: Life::of_copy(Source::Card, len, size),
                hash_life: std::sync::OnceLock::new(),
                staging: buffer,
                before: Mutex::default(),
                dirty: Mutex::default(),
                sent: Mutex::default(),
                size,
            };
            (on_card, Some(card))
        }
        None => (buffer, None),
    };
    let gpu = unsafe { buffer.GetGPUVirtualAddress() };
    if len >= 16 << 20 {
        tracing::debug!(start = format_args!("{start:#x}"), len, "host copy: a large buffer's made");
    } else {
        tracing::trace!(start = format_args!("{start:#x}"), len, "host copy: a buffer's made");
    }
    let mut shadow = Shadow::new(buffer, data, gpu, start, len);
    shadow._life = Life::begin(Source::Shared, size);
    if card.is_none() && size < CARD_LEAST {
        SMALL[0].fetch_add(1, Ordering::Relaxed);
    }
    shadow.card = card;
    Some(shadow)
}

#[track_caller]
fn missed<M: std::ops::Deref<Target = BufferTable>>(
    table: M,
    address: u64,
    end: u64,
    len: u64,
    path: &mut Request,
) -> Option<Arc<Shadow>> {
    #[cfg(feature = "diagnostics")]
    let crossing = crate::memory::buffer_objects::counts_miss(address as usize)
        .then(|| address.checked_add(1).is_some_and(|one| holding_radix(table.map(), address, one).is_some()));
    drop(table);
    #[cfg(feature = "diagnostics")]
    return missed_finish(address, end, len, path, crossing);
    #[cfg(not(feature = "diagnostics"))]
    missed_finish(address, end, len, path)
}

#[track_caller]
fn missed_fast(address: u64, end: u64, len: u64, empty_granule: bool, path: &mut Request) -> Option<Arc<Shadow>> {
    #[cfg(feature = "diagnostics")]
    let crossing = crate::memory::buffer_objects::counts_miss(address as usize).then(|| {
        !empty_granule
            && address.checked_add(1).is_some_and(|one| holding_radix(buffers().map(), address, one).is_some())
    });
    #[cfg(not(feature = "diagnostics"))]
    let _ = empty_granule;
    #[cfg(feature = "diagnostics")]
    return missed_finish(address, end, len, path, crossing);
    #[cfg(not(feature = "diagnostics"))]
    missed_finish(address, end, len, path)
}

#[track_caller]
fn missed_finish(
    address: u64,
    end: u64,
    len: u64,
    path: &mut Request,
    #[cfg(feature = "diagnostics")] crossing: Option<bool>,
) -> Option<Arc<Shadow>> {
    if address < NULL_PAGE {
        #[cfg(feature = "diagnostics")]
        say_null_ask(address, len, std::panic::Location::caller());
        NULL_ASKS.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    if let Some(title) = crate::memory::fed_heap::frame_pages::asked_for(address) {
        return lookup(title, len, title + (end - address), path);
    }
    #[cfg(feature = "diagnostics")]
    if let Some(crossing) = crossing {
        use crate::memory::buffer_objects::Miss;
        let what = if crossing { Miss::Crossing } else { Miss::Unknown };
        crate::memory::buffer_objects::missed(address as usize, (end - address) as usize, std::panic::Location::caller(), what);
    }
    loose(address, end, len <= 1, path)
}

const WINDOW: u64 = 4 << 20;

fn window_of(address: u64, end: u64, grid: u64) -> (u64, u64) {
    let start = address & !(grid - 1);
    (start, end.next_multiple_of(grid) - start)
}

#[cfg(feature = "diagnostics")]
pub(crate) fn window_cover() -> u64 {
    let loose = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
    cover(loose.keys().copied())
}

#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
fn cover(windows: impl Iterator<Item = (u64, u64)>) -> u64 {
    let (mut covered, mut reached) = (0, 0);
    for (start, bytes) in windows {
        let end = start + bytes;
        if end > reached {
            covered += end - start.max(reached);
            reached = end;
        }
    }
    covered
}

static LOOSE: Mutex<BTreeMap<(u64, u64), Arc<Shadow>>> = Mutex::new(BTreeMap::new());

#[track_caller]
fn loose(address: u64, end: u64, unsized_ask: bool, path: &mut Request) -> Option<Arc<Shadow>> {
    let mut map = LOOSE.lock().unwrap_or_else(|e| e.into_inner());
    let (start, len) = window_of(address, end, WINDOW);
    let clamp = crate::memory::regions::loose_clamp_on();
    let (start, len, over_taken) = if clamp {
        let (start, len, over) =
            crate::memory::regions::window_clear_of_taken(address as usize, end as usize, start as usize, len as usize);
        (start as u64, len as u64, Some(over))
    } else {
        (start, len, None)
    };
    if start < NULL_PAGE {
        drop(map);
        #[cfg(feature = "diagnostics")]
        say_null_ask(address, end - address, std::panic::Location::caller());
        NULL_ASKS.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let note = |shadow: &Shadow| {
        crate::host::note_used(&shadow.used);
        shadow.asked[0].fetch_min(address, Ordering::Relaxed);
        shadow.asked[1].fetch_max(end, Ordering::Relaxed);
        if unsized_ask {
            shadow.unsized_asks.fetch_add(1, Ordering::Relaxed);
        }
    };
    if let Some(shadow) = map.get(&(start, len)) {
        note(shadow);
        return Some(shadow.clone());
    }
    *path = Request::Create;
    crate::memory::buffer_ahead::creating();
    if crate::memory::regions::owned(start as usize, len as usize) {
        crate::memory::regions::refused(crate::memory::regions::Refused::Window, address as usize, (end - address) as usize);
        let shadow = Arc::new(Shadow::owned_copy(start, len, true)?);
        super::census_paths::created(&shadow);
        note(&shadow);
        map.insert((start, len), shadow.clone());
        crate::submission::descriptor::stage::changed(start, start + len);
        return Some(shadow);
    }
    let over_taken = over_taken.unwrap_or_else(|| crate::memory::regions::touches_taken(start as usize, len as usize));
    if over_taken {
        crate::memory::regions::window_over_taken(
            address as usize,
            (end - address) as usize,
            start as usize,
            len as usize,
            std::panic::Location::caller(),
        );
    }
    let host = host()?;
    let _ = crate::memory::card_budget::may_place(len);
    let (buffer, data) = host.shared_buffer(crate::memory::host_pools::Pool::Copies, len)?;
    crate::host::name(&buffer, || format!("title memory {start:#x}+{len:#x}"));
    let gpu = unsafe { buffer.GetGPUVirtualAddress() };
    tracing::trace!(
        start = format_args!("{start:#x}"),
        len,
        "host copy: of loose memory, made"
    );
    #[cfg(feature = "diagnostics")]
    if crate::memory::buffer_objects::counts_miss(address as usize) {
        padded::window_made();
    }
    let mapped = {
        let mut properties = windows::Win32::Graphics::Direct3D12::D3D12_HEAP_PROPERTIES::default();
        unsafe { buffer.GetHeapProperties(Some(&mut properties), None) }.is_ok()
            && properties.Type == windows::Win32::Graphics::Direct3D12::D3D12_HEAP_TYPE_GPU_UPLOAD
    };
    let mut shadow = Shadow::new(buffer, data, gpu, start, len);
    shadow._life = Life::begin(Source::Shared, len);
    shadow.window = true;
    shadow.skip_taken = clamp && !over_taken;
    shadow.mapped = mapped;
    let shadow = Arc::new(shadow);
    super::census_paths::created(&shadow);
    note(&shadow);
    map.insert((start, len), shadow.clone());
    crate::submission::descriptor::stage::changed(start, start + len);
    Some(shadow)
}

pub(crate) fn near(va: u64) -> String {
    let Ok(buffers) = BUFFERS.try_read() else {
        return "; title memory copies unavailable".into();
    };
    let mut all: Vec<_> = buffers.map().values()
        .filter_map(|e| e.shadow.as_deref().map(|s| (s.gpu, s.start, s.len)))
        .collect();
    drop(buffers);
    let Ok(loose) = LOOSE.try_lock() else {
        return "; title memory copies unavailable".into();
    };
    all.extend(loose.values().map(|s| (s.gpu, s.start, s.len)));
    drop(loose);
    let below = all.iter().filter(|c| c.0 <= va).max();
    let above = all.iter().filter(|c| c.0 > va).min();
    let mut text = match below {
        Some(&(gpu, start, len)) => format!(
            "; the nearest title memory copy below it: {start:#x}+{len:#x} at host {gpu:#x}, offset {:#x}",
            va - gpu
        ),
        None => "; no title memory copy below it".into(),
    };
    if let Some(&(gpu, start, len)) = above {
        text.push_str(&format!(
            "; the nearest above: {start:#x}+{len:#x} at host {gpu:#x} ({} copies in all)",
            all.len()
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{Shadow, wide_scoped, wide_scoped_for_itself, wide_threads};

    #[test]
    fn a_hybrid_processor_keeps_a_quarter_of_its_frame_processors_and_frees_the_other_threads() {
        for (usable, frame, slower, placed, threads) in [
            (24, 8, 16, 2, 6),
            (12, 8, 16, 2, 3),
            (20, 12, 8, 3, 5),
            (24, 16, 8, 4, 6),
            (32, 16, 16, 4, 6),
            (20, 16, 4, 4, 5),
        ] {
            assert_eq!(wide_threads(None, usable, Some((frame, slower))), (placed, threads), "{frame}+{slower}");
        }
    }

    #[test]
    fn processors_of_one_kind_place_every_thread() {
        for (usable, threads) in [(4, 2), (8, 2), (12, 3), (16, 4), (24, 6), (32, 6)] {
            assert_eq!(wide_threads(None, usable, None), (threads, threads), "{usable}");
        }
    }

    #[test]
    fn who_helps_only_itself_is_not_held_by_the_jobs_of_another() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        use std::time::{Duration, Instant};
        type Jobs<'a> = Vec<Box<dyn FnOnce() + Send + 'a>>;
        let (over, begun, held, own) = (AtomicBool::new(false), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
        let stands = || {
            begun.fetch_add(1, SeqCst);
            let since = Instant::now();
            while !over.load(SeqCst) && since.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(1));
            }
            held.fetch_add(usize::from(!over.load(SeqCst)), SeqCst);
        };
        let works = || {
            own.fetch_add(1, SeqCst);
        };
        std::thread::scope(|threads| {
            threads.spawn(|| wide_scoped((0..200).map(|_| Box::new(stands) as Box<dyn FnOnce() + Send + '_>).collect::<Jobs>()));
            while begun.load(SeqCst) == 0 {
                std::thread::yield_now();
            }
            wide_scoped_for_itself((0..8).map(|_| Box::new(works) as Box<dyn FnOnce() + Send + '_>).collect::<Jobs>());
            over.store(true, SeqCst);
        });
        assert_eq!((own.load(SeqCst), held.load(SeqCst)), (8, 0));
    }

    #[test]
    fn a_number_asked_for_is_placed_whole() {
        for hybrid in [None, Some((16, 16))] {
            assert_eq!(wide_threads(Some(3), 32, hybrid), (3, 3));
        }
    }

    pub(super) const LEN: usize = 64 << 10;

    pub(super) fn a_buffer() -> windows::Win32::Graphics::Direct3D12::ID3D12Resource {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
        use windows::Win32::Graphics::Dxgi::*;

        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: LEN as u64,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let mut buffer: Option<ID3D12Resource> = None;
            device
                .expect("WARP device")
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut buffer)
                .expect("a buffer");
            buffer.expect("a buffer")
        }
    }

    #[test]
    fn a_window_leaves_out_a_buffer_taken_after_it_was_made() {
        let _alone = crate::host::software_device_alone();
        let title: Vec<u8> = (0..LEN).map(|i| (i % 251) as u8).collect();
        let start = title.as_ptr() as usize;
        let mut shown = vec![0u8; LEN];
        let mut window = Shadow::new(a_buffer(), shown.as_mut_ptr(), 0, start as u64, LEN as u64);
        (window.window, window.skip_taken) = (true, true);
        assert_eq!((window.copy(start, start + LEN), shown == title), (LEN, true));
        assert!(crate::memory::regions::take(start + 4096, 4096));
        shown.fill(0);
        assert_eq!((window.copy(start, start + LEN), window.leaves_taken_out()), (LEN - 4096, true));
        assert!(shown[..4096] == title[..4096] && shown[8192..] == title[8192..] && shown[4096..8192] == [0; 4096]);
        window.skip_taken = false;
        assert!(!window.leaves_taken_out());
        assert!(crate::memory::regions::untake(start + 4096));
    }

    #[test]
    fn a_window_shown_by_address_copies_over_a_taken_buffer_without_a_stale_read() {
        let _alone = crate::host::software_device_alone();
        let title: Vec<u8> = (0..LEN).map(|i| (i % 251) as u8).collect();
        let start = title.as_ptr() as usize;
        assert!(crate::memory::regions::take(start + 4096, 4096));
        let said = || {
            let readers = crate::memory::regions::stale_readers();
            readers.iter().filter(|r| r.0.contains("shadow.rs")).map(|r| r.1).sum::<u64>()
        };
        let mut shown = vec![0u8; LEN];
        let mut window = Shadow::new(a_buffer(), shown.as_mut_ptr(), 0, start as u64, LEN as u64);
        window.window = true;
        assert_eq!(window.copy(start, start + LEN), LEN);
        assert_eq!((shown == title, said()), (true, 1));
        shown.fill(0);
        window.shown_by_address();
        assert_eq!(window.copy(start, start + LEN), LEN);
        assert_eq!((shown == title, said()), (true, 1));
        assert!(crate::memory::regions::untake(start + 4096));
    }
}

#[cfg(test)]
mod grid_tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn the_views_of_a_whole_heap_on_an_element_share_two_buffers() {
        let heap = 192 << 20;
        let made = |shared: bool, element: u64| -> BTreeSet<u64> {
            (0..heap)
                .step_by(4 * 1021)
                .filter(|offset| offset % element != 0)
                .filter_map(|offset| {
                    let from = grid_line(offset, element, BELOW, shared)?;
                    assert!(from <= BELOW + offset && from != BELOW && from % (1 << 16) == 0);
                    assert_eq!((BELOW + offset - from) % element, 0, "{offset:#x}");
                    Some(from)
                })
                .collect()
        };
        assert_eq!(made(true, 12), BTreeSet::from([0, 1 << 16]));
        assert!(made(false, 12).len() > 2000, "one for nearly each 64 KB of the heap: {}", made(false, 12).len());
        assert_eq!((made(true, 16), made(false, 16)), (BTreeSet::new(), BTreeSet::new()));
        assert_eq!(grid_line(4, 0, BELOW, true), None);
    }
}
