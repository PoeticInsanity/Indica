// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::diag::lock_waits::{self, Lock};
use crate::memory::shadow::Shadow;

pub(crate) mod apart;
pub(crate) mod in_place;
mod objects;
pub(crate) mod recorded;

pub(crate) const LARGE: u64 = 256 << 20;
const TAIL: u64 = 1 << 20;
const UNIT: u64 = 256;
const UNITS: u32 = ((LARGE - TAIL) / UNIT) as u32;
const OWN: u64 = LARGE / 2;
pub(crate) const CHUNK_NORMAL: u64 = 4 << 20;
pub(crate) const CHUNK_TIGHT: u64 = 2 << 20;
const RECENT_EMPTY_MS: u64 = 450;
const UPLOAD: u64 = 32 << 20;
const OWN_UPLOAD: u64 = 8 << 20;
const MOST: u64 = 256 << 20;

fn most_waiting() -> u64 {
    let caps = crate::memory::commit::caps();
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        crate::memory::commit::say_cap(
            "the buffer pieces' uploads waiting for a submission",
            &match caps {
                Some(c) => format!("{} MB (96 MB on a small machine, else 256 MB)", c.pieces_waiting >> 20),
                None => "256 MB, the fixed bound".to_owned(),
            },
        );
    });
    caps.map_or(MOST, |c| c.pieces_waiting)
}
const REACH: usize = 1 << 16;

fn parse_chunk_override(raw: &str) -> Option<u64> {
    match raw.trim() {
        "1" => Some(1 << 20),
        "2" => Some(2 << 20),
        "4" => Some(4 << 20),
        _ => None,
    }
}

fn chunk_size_for(tight: bool, override_bytes: Option<u64>) -> u64 {
    override_bytes.unwrap_or(if tight { CHUNK_TIGHT } else { CHUNK_NORMAL })
}

pub(crate) fn geometry_sizing() -> (u64, bool) {
    static SIZING: std::sync::OnceLock<(u64, bool)> = std::sync::OnceLock::new();
    if let Some(&sizing) = SIZING.get() {
        return sizing;
    }
    let override_bytes = std::env::var("COROQ_GEOMETRY_CHUNK_MB").ok().and_then(|raw| {
        let parsed = parse_chunk_override(&raw);
        if parsed.is_none() {
            tracing::warn!("pieces: COROQ_GEOMETRY_CHUNK_MB takes 1, 2 or 4; the chunk size is chosen by the card");
        }
        parsed
    });
    if crate::host::host().is_none() {
        return (chunk_size_for(false, override_bytes), false);
    }
    *SIZING.get_or_init(|| {
        let tight = crate::memory::heaps::geometry_tight();
        let size = chunk_size_for(tight, override_bytes);
        tracing::info!(
            chunk_mb = size >> 20,
            tight,
            overridden = override_bytes.is_some(),
            "pieces: streamed geometry is mapped in chunks of this size, a card heap holding {} of them \
             (COROQ_GEOMETRY_CHUNK_MB)",
            if tight { 4 } else { 8 }
        );
        (size, tight)
    })
}

pub(crate) fn chunk_size() -> u64 {
    geometry_sizing().0
}

fn fullest_first() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_GEOMETRY_FULLEST_FIRST")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"));
        tracing::info!(
            on,
            "pieces: a piece goes {} (COROQ_GEOMETRY_FULLEST_FIRST)",
            if on { "into the fullest mapped chunk it fits" } else { "into the first free run that holds it" }
        );
        on
    })
}

static RANGE: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

pub fn open(base: usize, len: usize) {
    let slots = len as u64 / LARGE;
    RANGE[0].store(base as u64, Relaxed);
    RANGE[1].store(slots * LARGE, Relaxed);
    apart::opened(base as u64, slots * LARGE);
    *lock_waits::write(Lock::PieceCopies, &SHADOWS) = (0..slots).map(|_| None).collect();
    tracing::debug!(
        base = format_args!("{base:#x}"),
        len = format_args!("{:#x}", slots * LARGE),
        slots,
        "pieces: buffers of streamed memory are named by addresses in this range"
    );
    super::aside::start();
}

pub fn not_reserved(len: usize) {
    tracing::warn!(
        len = format_args!("{len:#x}"),
        "pieces: their address range could not be reserved; streamed buffers are served from title memory"
    );
}

#[inline]
pub fn holds(at: u64, len: u64) -> bool {
    let _ = len;
    let (base, size) = (RANGE[0].load(Relaxed), RANGE[1].load(Relaxed));
    at.wrapping_sub(base) < size
}

pub(crate) fn each_block(at: u64, len: u64, mut each: impl FnMut(u64, u64)) {
    let (base, block) = (RANGE[0].load(Relaxed), chunk_size());
    let (mut from, end) = (at - base, at - base + len);
    while from < end {
        let start = from / block * block;
        let next = end.min(start + block);
        each(base + start, next - from);
        from = next;
    }
}

static NAMED: OnceLock<Box<[AtomicU32]>> = OnceLock::new();
static NAMED_COUNTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn count_named(counted: bool) {
    if counted {
        NAMED.get_or_init(|| (0..RANGE[1].load(Relaxed) / chunk_size()).map(|_| AtomicU32::new(0)).collect());
    }
    NAMED_COUNTED.store(counted, Relaxed);
}

fn named_in(block: u64) -> Option<&'static AtomicU32> {
    NAMED.get()?.get(((block - RANGE[0].load(Relaxed)) / chunk_size()) as usize)
}

#[inline]
pub(crate) fn named(at: u64, len: u64) {
    if NAMED_COUNTED.load(Relaxed) && holds(at, len) {
        each_block(at, len.clamp(1, LARGE), |block, bytes| {
            if let Some(units) = named_in(block) {
                units.store(units.load(Relaxed).wrapping_add(bytes.div_ceil(UNIT) as u32), Relaxed);
            }
        });
    }
}

pub(crate) fn named_since(block: u64) -> u64 {
    named_in(block).map_or(0, |units| u64::from(units.swap(0, Relaxed)) * UNIT)
}

static CLASSES: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

pub fn classes(placed: usize, vertex: usize) {
    CLASSES[0].store(placed, Relaxed);
    CLASSES[1].store(vertex, Relaxed);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Placed = 0,
    VertexCopy = 1,
    Other = 2,
}

#[cfg(feature = "diagnostics")]
const KINDS: [&str; 3] = ["placed", "vertex copy", "other"];

fn kind_of(vtable: usize) -> Kind {
    if vtable != 0 && vtable == CLASSES[0].load(Relaxed) {
        Kind::Placed
    } else if vtable != 0 && vtable == CLASSES[1].load(Relaxed) {
        Kind::VertexCopy
    } else {
        Kind::Other
    }
}

struct Piece {
    id: u64,
    slot: u32,
    offset: u64,
    len: u64,
    system: usize,
    used: usize,
    object: usize,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    bind: u16,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    kind: Kind,
    sent: bool,
    marks: Arc<apart::Marks>,
    aside: std::cell::Cell<bool>,
    span: Option<crate::memory::sparse::Span>,
    in_place: Option<in_place::Window>,
    #[cfg(feature = "diagnostics")]
    bound: bool,
}

impl Piece {
    fn can_be_read(&self) -> bool {
        self.sent || self.in_place.is_some()
    }

    fn meets(&self, a: usize, b: usize) -> bool {
        self.system < b && a < self.system + self.used.max(1)
    }
}

fn units(offset: u64, len: u64) -> (u32, u32) {
    let first = offset / UNIT;
    (first as u32, ((offset + len).div_ceil(UNIT) - first) as u32)
}

struct Buffer {
    resource: ID3D12Resource,
    slots: u32,
    space: Option<Space>,
    sparse: Option<Arc<crate::memory::sparse::Sparse>>,
}

struct Space {
    free: BTreeMap<u32, u32>,
    longest: Vec<u32>,
    chunk_units: u32,
    chunk_used: Vec<u32>,
    chunk_emptied_ms: Vec<u64>,
}

impl Space {
    fn new(chunk: u64) -> Self {
        let count = (LARGE / chunk) as usize;
        let mut longest = vec![0; count];
        longest[0] = UNITS;
        Self {
            free: BTreeMap::from([(0, UNITS)]),
            longest,
            chunk_units: (chunk / UNIT) as u32,
            chunk_used: vec![0; count],
            chunk_emptied_ms: vec![0; count],
        }
    }

    fn chunk_range(&self, c: usize) -> (u32, u32) {
        let start = c as u32 * self.chunk_units;
        (start, (start + self.chunk_units).min(UNITS))
    }

    fn chunk_cap(&self, c: usize) -> u32 {
        let (start, end) = self.chunk_range(c);
        end.saturating_sub(start)
    }

    fn first_fit(&self, n: u32) -> Option<u32> {
        let c = self.longest.iter().position(|&longest| longest >= n)?;
        let (start, end) = self.chunk_range(c);
        self.free.range(start..end).find_map(|(&first, &len)| (len >= n).then_some(first))
    }

    fn run_at(&self, at: u32) -> (u32, u32) {
        self.free.range(..=at).next_back().map_or((at, 0), |(&first, &len)| (first, len))
    }

    fn take(&mut self, first: u32, n: u32) {
        let (from, len) = self.run_at(first);
        take_range(&mut self.free, first, n);
        self.shorter(from, len);
        self.longer(first + n, (from + len).saturating_sub(first + n));
        self.adjust_chunks(first, n, true, 0);
    }

    fn release(&mut self, first: u32, n: u32, now_ms: u64) {
        let after = self.free.get(&(first + n)).copied();
        give(&mut self.free, first, n);
        let (from, len) = self.run_at(first);
        self.longer(from, len);
        if let Some(after) = after {
            self.shorter(first + n, after);
        }
        self.adjust_chunks(first, n, false, now_ms);
    }

    fn longer(&mut self, from: u32, len: u32) {
        let longest = &mut self.longest[(from / self.chunk_units) as usize];
        *longest = len.max(*longest);
    }

    fn shorter(&mut self, from: u32, was: u32) {
        let c = (from / self.chunk_units) as usize;
        if self.longest[c] == was {
            self.longest[c] = self.longest_in(c);
        }
    }

    fn longest_in(&self, c: usize) -> u32 {
        let (start, end) = self.chunk_range(c);
        self.free.range(start..end).map(|(_, &len)| len).max().unwrap_or(0)
    }

    fn adjust_chunks(&mut self, first: u32, n: u32, add: bool, now_ms: u64) {
        let end = first + n;
        let mut at = first;
        while at < end {
            let c = (at / self.chunk_units) as usize;
            let next = ((c as u32 + 1) * self.chunk_units).min(end);
            let delta = next - at;
            if add {
                self.chunk_used[c] += delta;
                self.chunk_emptied_ms[c] = 0;
            } else {
                self.chunk_used[c] -= delta;
                if self.chunk_used[c] == 0 {
                    self.chunk_emptied_ms[c] = now_ms;
                }
            }
            at = next;
        }
    }
}

enum Rest {
    Units(u32, u32, u32, Option<crate::memory::sparse::Span>),
    Own(u32),
    InPlace(in_place::Window, usize),
}

struct Upload {
    buffer: ID3D12Resource,
    data: *mut u8,
    used: u64,
}

#[derive(Default)]
struct State {
    buffers: BTreeMap<u32, Buffer>,
    names: in_place::Names,
    closing: Vec<Arc<Shadow>>,
    taken: Vec<bool>,
    pieces: BTreeMap<u64, Piece>,
    by_system: HashMap<usize, Vec<u64>>,
    objects: objects::Objects,
    resting: VecDeque<(u64, Rest)>,
    upload: Option<Upload>,
    next_id: u64,
    large_made: u64,
    own_made: u64,
}
unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);

struct PendingUploads {
    copies: Vec<crate::host::CopyUp>,
    preparing: u64,
    queued: u64,
}

impl PendingUploads {
    const fn new() -> PendingUploads {
        PendingUploads { copies: Vec::new(), preparing: 0, queued: 0 }
    }

    fn outstanding(&self) -> u64 {
        self.preparing.saturating_add(self.queued)
    }

    fn busy(&self, len: u64, most: u64) -> bool {
        let pending = self.outstanding();
        pending != 0 && pending.saturating_add(len) > most
    }

    fn drain_uploads(&mut self) -> (Vec<crate::host::CopyUp>, u64) {
        (std::mem::take(&mut self.copies), std::mem::take(&mut self.queued))
    }
}

static PENDING: Mutex<PendingUploads> = Mutex::new(PendingUploads::new());
static DRAINED: Condvar = Condvar::new();

struct PreparingGuard<'a> {
    pending: &'a Mutex<PendingUploads>,
    drained: &'a Condvar,
    len: u64,
}

impl PreparingGuard<'_> {
    fn commit(&mut self, q: &mut PendingUploads) {
        q.preparing -= self.len;
        q.queued += self.len;
        self.len = 0;
    }
}

impl Drop for PreparingGuard<'_> {
    fn drop(&mut self) {
        if self.len == 0 {
            return;
        }
        let mut q = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        q.preparing -= self.len;
        drop(q);
        self.drained.notify_all();
    }
}

fn pending() -> std::sync::MutexGuard<'static, PendingUploads> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn session_counts() -> Option<(usize, usize, usize)> {
    let state = STATE.try_lock().ok()?;
    let copies = PENDING.try_lock().map_or(0, |p| p.copies.len());
    Some(state.as_ref().map_or((0, 0, 0), |s| (s.pieces.len(), s.resting.len(), copies)))
}

#[track_caller]
fn state() -> lock_waits::Held<'static, Option<State>> {
    lock_waits::hold(Lock::GeometryPieces, &STATE)
}

#[track_caller]
fn with_the_piece_of<T>(object: usize, then: impl FnOnce(&mut State, u64) -> T) -> Option<T> {
    if apart::on() && !objects::may_have_one(object) {
        apart::has_none();
        return None;
    }
    let mut g = state();
    let s = g.as_mut()?;
    let piece = s.objects.piece_of(object);
    apart::compared_object(object, piece.is_some());
    Some(then(s, piece?))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Held {
    pub(crate) id: u64,
    pub(crate) at: usize,
    pub(crate) len: usize,
    pub(crate) bind: u16,
    pub(crate) read: bool,
}

pub(crate) fn held() -> Vec<Held> {
    let g = state();
    let pieces = g.iter().flat_map(|s| s.pieces.values()).filter(|p| p.sent && p.used != 0);
    pieces.map(|p| Held { id: p.id, at: p.system, len: p.used, bind: p.bind, read: p.marks.read() }).collect()
}

pub(super) fn newest() -> u64 {
    state().as_ref().map_or(0, |s| s.next_id)
}

pub(super) fn at_rest(from: u64, old: u64, most: usize, mut each: impl FnMut(usize, usize, bool) -> bool) -> u64 {
    let g = state();
    let Some(s) = g.as_ref() else { return 0 };
    let mut room = true;
    for (n, (&address, p)) in s.pieces.range(from..).enumerate() {
        if n == most || !room {
            return address;
        }
        let aside = p.aside.get();
        if !aside && (p.id > old || !p.sent || p.used == 0 || p.marks.lately_since()) {
            continue;
        }
        p.aside.set(true);
        room = each(p.system, p.used, aside);
    }
    0
}

enum Copies {
    Buffer(Arc<Shadow>),
    InPlace(Box<[Option<Arc<Shadow>>]>),
}

impl Copies {
    fn of(&self, address: u64) -> Option<&Arc<Shadow>> {
        match self {
            Copies::Buffer(copy) => Some(copy),
            Copies::InPlace(named) => {
                let at = (address - RANGE[0].load(Relaxed)) % LARGE;
                named.get((at / in_place::GRAIN) as usize)?.as_ref()
            }
        }
    }
}

static SHADOWS: RwLock<Vec<Option<Copies>>> = RwLock::new(Vec::new());

fn slot_of(address: u64) -> u32 {
    ((address - RANGE[0].load(Relaxed)) / LARGE) as u32
}

fn slot_address(slot: u32) -> u64 {
    RANGE[0].load(Relaxed) + u64::from(slot) * LARGE
}

impl State {
    fn at(&self, address: u64) -> Option<(&u64, &Piece)> {
        self.pieces.range(..=address).next_back().filter(|(a, p)| address < **a + p.len.max(UNIT))
    }

    fn keep(&mut self, address: u64, piece: Piece) {
        apart::stands(address, piece.len, piece.system, &piece.marks);
        for part in piece.system / REACH..=(piece.system + piece.used.max(1) - 1) / REACH {
            self.by_system.entry(part).or_default().push(address);
        }
        self.objects.has(piece.object, address);
        self.pieces.insert(address, piece);
    }

    fn meeting(&self, a: usize, b: usize) -> Vec<u64> {
        let mut found = Vec::new();
        for part in a / REACH..=(b.max(a + 1) - 1) / REACH {
            let Some(there) = self.by_system.get(&part) else { continue };
            found.extend(there.iter().copied().filter(|address| self.pieces.get(address).is_some_and(|p| p.meets(a, b))));
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    fn take_for_release(&mut self, a: usize, b: usize) -> Vec<u64> {
        if !a.is_multiple_of(REACH) || !b.is_multiple_of(REACH) {
            return self.meeting(a, b);
        }
        let mut pages = (a / REACH..b / REACH).filter_map(|part| self.by_system.remove(&part));
        let mut found = pages.next().unwrap_or_default();
        for page in pages {
            found.extend(page);
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    fn settle(&mut self) {
        let finished = crate::host::submissions().1;
        while self.resting.front().is_some_and(|r| r.0 <= finished) {
            let Some((_, rest)) = self.resting.pop_front() else { break };
            add(SETTLED, 1);
            match rest {
                Rest::Units(slot, first, n, span) => {
                    if let Some(space) = self.buffers.get_mut(&slot).and_then(|b| b.space.as_mut()) {
                        space.release(first, n, crate::host::now_ms().max(1));
                    }
                    drop(span);
                }
                Rest::Own(slot) => {
                    if let Some(b) = self.buffers.remove(&slot) {
                        let mut shadows = lock_waits::write(Lock::PieceCopies, &SHADOWS);
                        for s in slot..slot + b.slots {
                            self.taken[s as usize] = false;
                            if let Some(e) = shadows.get_mut(s as usize) {
                                *e = None;
                            }
                        }
                        let start = slot_address(slot);
                        crate::submission::descriptor::stage::changed(start, start + u64::from(b.slots) * LARGE);
                        drop(b);
                    }
                }
                Rest::InPlace(window, used) => self.leave(window, used),
            }
        }
    }

    fn free_slots(&self, n: u32) -> Option<u32> {
        let mut run = 0;
        for (i, &t) in self.taken.iter().enumerate() {
            run = if t { 0 } else { run + 1 };
            if run == n {
                return Some(i as u32 + 1 - n);
            }
        }
        None
    }

    fn know_slots(&mut self) {
        if self.taken.is_empty() {
            self.taken = vec![false; (RANGE[1].load(Relaxed) / LARGE) as usize];
        }
    }

    fn new_buffer(&mut self, at: Option<u32>, slots: u32, size: u64, large: bool) -> Option<u32> {
        self.know_slots();
        let Some(slot) = at.or_else(|| self.free_slots(slots)) else {
            add(NO_SLOT, 1);
            said_once(&SAID_SLOTS, "pieces: their address range is full; buffers made from now on are served from title memory (said once; counted)");
            return None;
        };
        let host = crate::host::host()?;
        let chunk = chunk_size();
        let sparse = if large {
            let sparse = crate::memory::sparse::Sparse::new(
                size,
                chunk,
                windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATE_COMMON,
                crate::memory::sparse::Class::Geometry,
            );
            if sparse.is_none() {
                crate::memory::sparse::whole(crate::memory::sparse::Class::Geometry);
            }
            sparse
        } else {
            None
        };
        let resource = match &sparse {
            Some(s) => {
                crate::host::note_buffer("streamed geometry's pieces, reserved", s.resource(), size);
                Some(s.resource().clone())
            }
            None => host.uav_buffer(crate::memory::host_pools::Pool::Geometry, size),
        };
        let Some(resource) = resource else {
            add(NO_BUFFER, 1);
            said_once(&SAID_BUFFER, "pieces: no buffer on the card for more pieces; buffers made from now on are served from title memory (said once; counted)");
            return None;
        };
        let start = slot_address(slot);
        crate::host::name(&resource, || {
            format!("pieces {start:#x}+{size:#x}, {}", if large { "large" } else { "a piece's own" })
        });
        let shadow = Arc::new(Shadow::pieces(resource.clone(), start, size));
        {
            let mut shadows = lock_waits::write(Lock::PieceCopies, &SHADOWS);
            for s in slot..slot + slots {
                self.taken[s as usize] = true;
                if let Some(e) = shadows.get_mut(s as usize) {
                    *e = Some(Copies::Buffer(shadow.clone()));
                }
            }
            crate::submission::descriptor::stage::changed(start, start + u64::from(slots) * LARGE);
        }
        if let Some(sparse) = &sparse {
            sparse.named_from(start);
        }
        let space = large.then(|| Space::new(chunk));
        self.buffers.insert(slot, Buffer { resource, slots, space, sparse });
        if large {
            self.large_made += 1;
            add(LARGE_MADE, 1);
        } else {
            self.own_made += 1;
            add(OWN_MADE, 1);
        }
        Some(slot)
    }

    fn room(&mut self, len: u64) -> Option<(u32, u64, Option<crate::memory::sparse::Span>)> {
        if len > OWN {
            let size = (len + TAIL).next_multiple_of(1 << 16);
            let slot = self.new_buffer(None, size.div_ceil(LARGE) as u32, size, false)?;
            return Some((slot, 0, None));
        }
        let n = (len / UNIT) as u32;
        let spaces = self.buffers.iter().filter_map(|(&slot, b)| Some((slot, b.space.as_ref()?)));
        let found = if fullest_first() {
            pick_place(spaces, n, crate::host::now_ms())
        } else {
            first_place(spaces, n)
        };
        let (slot, first) = match found {
            Some(found) => found,
            None => (self.new_buffer(None, 1, LARGE, true)?, 0),
        };
        let offset = u64::from(first) * UNIT;
        let b = self.buffers.get_mut(&slot)?;
        let space = b.space.as_mut()?;
        space.take(first, n);
        let span = match &b.sparse {
            Some(sparse) => match sparse.span(offset, len) {
                Some(span) => Some(span),
                None => {
                    space.release(first, n, 0);
                    add(NO_BUFFER, 1);
                    return None;
                }
            },
            None => None,
        };
        Some((slot, offset, span))
    }

    fn still_holds(&self, address: u64, id: u64) -> bool {
        self.pieces.get(&address).is_some_and(|p| p.id == id)
    }

    fn release(&mut self, address: u64) {
        let Some(p) = self.pieces.remove(&address) else { return };
        apart::leaves(address, p.len);
        crate::tape::note(crate::tape::Hook::PieceGone, &[address, p.id], &[]);
        crate::submission::descriptor::stage::left(address, address + p.len.max(1));
        for part in p.system / REACH..=(p.system + p.used.max(1) - 1) / REACH {
            if let Some(there) = self.by_system.get_mut(&part) {
                there.retain(|&a| a != address);
                if there.is_empty() {
                    self.by_system.remove(&part);
                }
            }
        }
        self.objects.loses(p.object, address);
        let started = crate::host::submissions().0;
        let own = self.buffers.get(&p.slot).is_some_and(|b| b.space.is_none());
        let (first, n) = units(p.offset, p.len);
        let rest = match p.in_place {
            Some(window) => Rest::InPlace(window, p.used),
            None if own => Rest::Own(p.slot),
            None => Rest::Units(p.slot, first, n, p.span),
        };
        self.resting.push_back((started, rest));
    }

    fn cut(&mut self, len: u64, made: Option<Made>) -> Result<(Cut, Option<Made>), Want> {
        if len > OWN_UPLOAD {
            return match made {
                Some(Made::Own(buffer, data)) => Ok(((buffer, 0, data), None)),
                _ => Err(Want::Own(len)),
            };
        }
        let len16 = len.next_multiple_of(16);
        let spare = if self.upload.as_ref().is_none_or(|a| a.used + len16 > UPLOAD) {
            match made {
                Some(Made::Upload(a)) => self.upload.replace(a).map(Made::Upload),
                _ => return Err(Want::Upload),
            }
        } else {
            made
        };
        let a = self.upload.as_mut().ok_or(Want::Upload)?;
        let at = a.used;
        a.used += len16;
        Ok(((a.buffer.clone(), at, unsafe { a.data.add(at as usize) }), spare))
    }
}

enum Want {
    Own(u64),
    Upload,
}

enum Made {
    Own(ID3D12Resource, *mut u8),
    Upload(Upload),
}

type Cut = (ID3D12Resource, u64, *mut u8);

fn make_upload(want: Want) -> Option<Made> {
    let host = crate::host::host()?;
    Some(match want {
        Want::Own(len) => {
            let (buffer, data) = host.upload_unlocked(crate::memory::host_pools::Pool::Upload, len)?;
            Made::Own(buffer, data)
        }
        Want::Upload => {
            let (buffer, data) = host.upload_unlocked(crate::memory::host_pools::Pool::Upload, UPLOAD)?;
            crate::host::name(&buffer, || "the pieces' upload memory".into());
            Made::Upload(Upload { buffer, data, used: 0 })
        }
    })
}

fn upload(len: u64) -> Option<Cut> {
    #[cfg(test)]
    if !upload_tests::memory_left() {
        return None;
    }
    let want = {
        let mut g = state();
        match g.get_or_insert_with(State::default).cut(len, None) {
            Ok((cut, _)) => return Some(cut),
            Err(want) => want,
        }
    };
    let made = make_upload(want)?;
    let mut g = state();
    let (cut, spare) = g.get_or_insert_with(State::default).cut(len, Some(made)).ok()?;
    drop(g);
    drop(spare);
    Some(cut)
}

pub(crate) fn take_range(free: &mut BTreeMap<u32, u32>, at: u32, n: u32) {
    let Some((&start, &len)) = free.range(..=at).next_back() else { return };
    let end = start + len;
    debug_assert!(at + n <= end);
    free.remove(&start);
    if at > start {
        free.insert(start, at - start);
    }
    if at + n < end {
        free.insert(at + n, end - (at + n));
    }
}

fn first_place<'a>(mut spaces: impl Iterator<Item = (u32, &'a Space)>, n: u32) -> Option<(u32, u32)> {
    spaces.find_map(|(slot, s)| Some((slot, s.first_fit(n)?)))
}

fn first_fit_in_chunk(free: &BTreeMap<u32, u32>, (start, end): (u32, u32), n: u32) -> Option<u32> {
    if end.saturating_sub(start) < n {
        return None;
    }
    if let Some((&a, &len)) = free.range(..start).next_back()
        && a + len >= start + n
    {
        return Some(start);
    }
    free.range(start..=end - n).find_map(|(&a, &len)| (len >= n).then_some(a))
}

fn pick_place<'a>(spaces: impl Iterator<Item = (u32, &'a Space)> + Clone, n: u32, now_ms: u64) -> Option<(u32, u32)> {
    let mut best: Option<(u32, u32, u32)> = None;
    for (slot, s) in spaces.clone() {
        if n > s.chunk_units {
            continue;
        }
        for (c, &used) in s.chunk_used.iter().enumerate() {
            if used == 0 || best.is_some_and(|(score, ..)| used <= score) || s.chunk_cap(c) - used < n {
                continue;
            }
            if let Some(first) = first_fit_in_chunk(&s.free, s.chunk_range(c), n) {
                best = Some((used, slot, first));
            }
        }
    }
    if let Some((_, slot, first)) = best {
        return Some((slot, first));
    }
    for (slot, s) in spaces.clone() {
        if n > s.chunk_units {
            continue;
        }
        for (&first, &len) in &s.free {
            if len < n {
                continue;
            }
            let c = (first / s.chunk_units) as usize;
            if (first + len - 1) / s.chunk_units != c as u32 + 1 {
                continue;
            }
            let score = s.chunk_used[c].min(s.chunk_used[c + 1]);
            if score > 0 && best.is_none_or(|(prev, ..)| score > prev) {
                best = Some((score, slot, first));
            }
        }
    }
    if let Some((_, slot, first)) = best {
        return Some((slot, first));
    }
    let mut empty: Option<(u64, u32, u32)> = None;
    for (slot, s) in spaces.clone() {
        if n > s.chunk_units {
            continue;
        }
        for (c, &used) in s.chunk_used.iter().enumerate() {
            if used != 0 || s.chunk_cap(c) < n {
                continue;
            }
            let at = s.chunk_emptied_ms[c];
            let score = if now_ms.saturating_sub(at) <= RECENT_EMPTY_MS { at } else { 0 };
            if empty.is_none_or(|(prev, ..)| score > prev) {
                empty = Some((score, slot, s.chunk_range(c).0));
            }
        }
    }
    if let Some((_, slot, first)) = empty {
        return Some((slot, first));
    }
    let mut multi: Option<((usize, usize), u32, u32)> = None;
    for (slot, s) in spaces {
        for (&start, &len) in &s.free {
            if len < n {
                continue;
            }
            let aligned = start.next_multiple_of(s.chunk_units);
            let extra = (aligned > start && aligned + n <= start + len).then_some(aligned);
            for first in std::iter::once(start).chain(extra) {
                let a = (first / s.chunk_units) as usize;
                let b = ((first + n - 1) / s.chunk_units) as usize;
                let new = s.chunk_used[a..=b].iter().filter(|&&used| used == 0).count();
                let score = (new, b - a + 1);
                if multi.is_none_or(|(prev, ..)| score < prev) {
                    multi = Some((score, slot, first));
                }
            }
        }
    }
    multi.map(|(_, slot, first)| (slot, first))
}

pub(crate) fn give(free: &mut BTreeMap<u32, u32>, first: u32, mut n: u32) {
    if let Some(right) = free.remove(&(first + n)) {
        n += right;
    }
    if let Some((&left, width)) = free.range_mut(..first).next_back()
        && left + *width == first
    {
        *width += n;
    } else {
        free.insert(first, n);
    }
}

static SAID_SLOTS: std::sync::Once = std::sync::Once::new();
static SAID_BUFFER: std::sync::Once = std::sync::Once::new();
static NOT_UP: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn said_once(once: &'static std::sync::Once, text: &'static str) {
    once.call_once(|| tracing::warn!("{text}"));
}

#[cold]
fn not_up(new: bool, len: usize) {
    let times = NOT_UP[usize::from(!new)].fetch_add(1, Relaxed) + 1;
    if times.is_power_of_two() {
        tracing::warn!(
            times,
            len,
            "pieces: no upload memory; {}",
            if new {
                "a new piece's bytes did not go up, and its buffer is served from title memory"
            } else {
                "bytes written again into a piece did not go up, and the card keeps the old ones"
            }
        );
    }
}

enum Stands {
    At { address: u64, id: u64, in_place: bool },
    NotOpen(in_place::Window),
    Nowhere,
}

struct Asked {
    object: usize,
    vtable: usize,
    kind: Kind,
    system: usize,
    len: usize,
    bind: u16,
}

pub fn make(object: usize, vtable: usize, system: usize, len: usize, bind: u16) -> Option<u64> {
    if RANGE[1].load(Relaxed) == 0 {
        return None;
    }
    if !crate::memory::pager::in_arena(system, len.max(1)) {
        with_the_piece_of(object, |s, old| {
            s.release(old);
            add(REMADE, 1);
        });
        return None;
    }
    let _zone = coroq_telemetry::zone!("pieces: made");
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    let kind = kind_of(vtable);
    let asked = Asked { object, vtable, kind, system, len, bind };
    let mut stands = asked.stand(in_place::window(system, len), true, None);
    if let Stands::NotOpen(window) = stands {
        stands = asked.stand(Some(window), false, in_place::Place::open(window));
    }
    let Stands::At { address, id, in_place } = stands else {
        add(REFUSED, 1);
        return None;
    };
    let words = [address, object as u64, vtable as u64, system as u64, len as u64, bind.into(), id];
    crate::tape::note(crate::tape::Hook::PieceMade, &words, &[]);
    if !in_place && !go_up(address, id, system, len, 0) {
        if state().as_mut().filter(|s| s.still_holds(address, id)).map(|s| s.release(address)).is_some() {
            not_up(true, len);
        }
        add(REFUSED, 1);
        return None;
    }
    add(MADE + kind as usize, 1);
    #[cfg(feature = "diagnostics")]
    made_bind(bind, kind, vtable);
    add(MADE_BYTES, len as u64);
    #[cfg(feature = "diagnostics")]
    add(MADE_US, began.elapsed().as_micros() as u64);
    Some(address)
}

impl Asked {
    fn stand(&self, window: Option<in_place::Window>, may_open: bool, place: Option<in_place::Place>) -> Stands {
        let Asked { object, vtable, kind, system, len, bind } = *self;
        #[cfg(not(feature = "diagnostics"))]
        let _ = vtable;
        let plen = (len as u64).max(1).next_multiple_of(UNIT);
        let mut g = state();
        let s = g.get_or_insert_with(State::default);
        s.settle();
        if let Some(old) = s.objects.piece_of(object) {
            s.release(old);
            add(REMADE, 1);
        }
        #[cfg(feature = "diagnostics")]
        let meeting = if may_open { s.meeting(system, system + len.max(1)) } else { Vec::new() };
        #[cfg(feature = "diagnostics")]
        if !meeting.is_empty() {
            add(OVER_LIVE, 1);
            let twice: usize = meeting
                .iter()
                .filter_map(|a| s.pieces.get(a))
                .map(|p| (system + len).min(p.system + p.used).saturating_sub(system.max(p.system)))
                .max()
                .unwrap_or(0);
            add(OVER_BYTES, twice as u64);
            for old in &meeting {
                if let Some(p) = s.pieces.get(old) {
                    made_over(*old, p, s.next_id, object, vtable, system, len, bind);
                }
            }
        }
        let in_place = window.and_then(|window| Some((window, s.join(window, place, system, len)?)));
        let (slot, offset, span, plen) = match (in_place, window) {
            (Some((_, (slot, offset))), _) => (slot, offset, None, len as u64),
            (None, Some(window)) if may_open && !s.names.knows(&window) => return Stands::NotOpen(window),
            _ => match s.room(plen) {
                Some((slot, offset, span)) => (slot, offset, span, plen),
                None => return Stands::Nowhere,
            },
        };
        let in_place = in_place.map(|(window, _)| window);
        let address = slot_address(slot) + offset;
        s.next_id += 1;
        let id = s.next_id;
        s.keep(
            address,
            Piece {
                id,
                slot,
                offset,
                len: plen,
                system,
                used: len,
                object,
                bind,
                kind,
                sent: len == 0,
                marks: apart::Marks::new(false),
                aside: Default::default(),
                span,
                in_place,
                #[cfg(feature = "diagnostics")]
                bound: false,
            },
        );
        Stands::At { address, id, in_place: in_place.is_some() }
    }
}

pub fn unmade(address: u64) {
    let mut g = state();
    if let Some(s) = g.as_mut() {
        s.release(address);
    }
}

pub fn ended(object: usize, system: usize) {
    if RANGE[1].load(Relaxed) == 0 {
        return;
    }
    let ended = with_the_piece_of(object, |s, address| {
        s.release(address);
        add(ENDED, 1);
    });
    if ended.is_none() && crate::memory::pager::in_arena(system, 1) {
        add(ENDED_NO_PIECE, 1);
    }
}

fn note_filled(address: u64, id: u64, system: usize, len: usize, at: u64) {
    crate::tape::note_memory(crate::tape::Hook::PieceFilled, &[address + at, id, system as u64, len as u64], system, len);
}

fn go_up(address: u64, id: u64, system: usize, len: usize, at: u64) -> bool {
    if len == 0 {
        return true;
    }
    bytes_up(address, id, len, at, |into| {
        note_filled(address, id, system, len, at);
        let (read, how) = read_system(system, into);
        match how {
            SystemRead::InPlace => add(IN_PLACE, 1),
            SystemRead::Faulted => add(IN_PLACE_FAULTED, 1),
            SystemRead::Guarded => {}
        }
        if !read {
            add(UNREADABLE, 1);
        }
    })
}

fn bytes_up(address: u64, id: u64, len: usize, at: u64, read: impl FnOnce(&mut [u8])) -> bool {
    let mut reservation = wait_for_room(len as u64);
    let upload = upload(len as u64);
    let Some((buffer, offset, data)) = upload else {
        add(NO_UPLOAD, 1);
        return false;
    };
    read(unsafe { std::slice::from_raw_parts_mut(data, len) });
    let mut g = state();
    let Some(s) = g.as_mut() else { return false };
    let Some(p) = s.pieces.get_mut(&address).filter(|p| p.id == id) else { return false };
    let Some(b) = s.buffers.get(&p.slot) else { return false };
    p.sent |= at == 0 && len == p.used;
    let copy = crate::host::CopyUp {
        class: crate::host::CopyClass::Pieces,
        to: b.resource.clone(),
        from: buffer,
        offset,
        at: p.offset + at,
        len: len as u64,
    };
    let mut q = pending();
    q.copies.push(copy);
    reservation.commit(&mut q);
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SystemRead {
    InPlace,
    Faulted,
    Guarded,
}

fn in_place_of(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn read_in_place() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = in_place_of(std::env::var("COROQ_PIECES_READ_IN_PLACE").ok().as_deref());
        tracing::info!(
            on,
            "pieces: {} (COROQ_PIECES_READ_IN_PLACE: on unless 0)",
            if on {
                "a system copy in the streaming allocator's memory is copied where it is, and through the kernel only \
                 where that faults"
            } else {
                "every system copy is read through the kernel"
            }
        );
        on
    })
}

fn read_system(system: usize, into: &mut [u8]) -> (bool, SystemRead) {
    let in_arena = crate::memory::pager::in_arena(system, into.len()) && read_in_place();
    read_system_by(
        system as *const u8,
        into,
        in_arena,
        |from, to, len| {
            #[cfg(feature = "diagnostics")]
            crate::memory::regions::read_any(from as usize, len);
            crate::memory::safe_copy::copy_known(from, to, len)
        },
        crate::host::read_title,
    )
}

fn read_system_by(
    from: *const u8,
    into: &mut [u8],
    in_arena: bool,
    in_place: impl FnOnce(*const u8, *mut u8, usize) -> bool,
    guarded: impl FnOnce(*const u8, &mut [u8]) -> bool,
) -> (bool, SystemRead) {
    if in_arena && in_place(from, into.as_mut_ptr(), into.len()) {
        return (true, SystemRead::InPlace);
    }
    let read = guarded(from, into);
    if !read {
        into.fill(0);
    }
    (read, if in_arena { SystemRead::Faulted } else { SystemRead::Guarded })
}

fn wait_for_room(len: u64) -> PreparingGuard<'static> {
    reserve(&PENDING, &DRAINED, len, most_waiting(), || add(WAITS, 1))
}

fn reserve<'a>(
    pending: &'a Mutex<PendingUploads>,
    drained: &'a Condvar,
    len: u64,
    most: u64,
    on_wait: impl FnOnce(),
) -> PreparingGuard<'a> {
    let mut g = pending.lock().unwrap_or_else(|e| e.into_inner());
    if g.busy(len, most) {
        on_wait();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while g.busy(len, most) {
            let left = until.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                add(WAIT_TIMEOUTS, 1);
                break;
            }
            g = drained.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
    g.preparing += len;
    PreparingGuard { pending, drained, len }
}

pub(crate) fn take() -> Vec<crate::host::CopyUp> {
    let closing = match STATE.try_lock().as_deref_mut() {
        Ok(Some(s)) => {
            s.settle();
            std::mem::take(&mut s.closing)
        }
        _ => Vec::new(),
    };
    in_place::close(closing);
    let (copies, drained) = pending().drain_uploads();
    if drained != 0 {
        DRAINED.notify_all();
    }
    copies
}

#[cfg(test)]
mod upload_tests;

#[cfg(test)]
mod place_tests;

#[cfg(test)]
pub(crate) fn goes_up(copy: crate::host::CopyUp) {
    let mut q = pending();
    q.queued += copy.len;
    q.copies.push(copy);
}

pub(crate) fn filled(system: usize, len: usize) {
    if RANGE[1].load(Relaxed) == 0 || len == 0 {
        return;
    }
    let found: Vec<(u64, u64, usize, usize, u64, bool)> = {
        let mut g = state();
        let Some(s) = g.as_mut() else { return };
        let (a, b) = (system, system + len);
        let meeting = s.meeting(a, b);
        meeting
            .into_iter()
            .filter_map(|address| {
                let p = s.pieces.get_mut(&address)?;
                p.marks.filled();
                #[cfg(feature = "diagnostics")]
                if p.bound {
                    add(FILLED_BOUND, 1);
                    p.bound = false;
                }
                let from = a.max(p.system);
                let to = b.min(p.system + p.used);
                (to > from).then(|| (address, p.id, from, to - from, (from - p.system) as u64, p.in_place.is_some()))
            })
            .collect()
    };
    if found.is_empty() {
        add(FILLS_NO_PIECE, 1);
    }
    for (address, id, from, n, at, in_place) in found {
        if in_place {
            note_filled(address, id, from, n, at);
        } else if !go_up(address, id, from, n, at) && state().as_ref().is_some_and(|s| s.still_holds(address, id)) {
            not_up(false, n);
        }
        add(FILLS, 1);
        add(FILL_BYTES, n as u64);
    }
}

pub(crate) fn released(system: usize, len: usize) {
    if RANGE[1].load(Relaxed) == 0 {
        return;
    }
    {
        let mut g = state();
        let Some(s) = g.as_mut() else { return };
        for address in s.take_for_release(system, system + len.max(1)) {
            s.release(address);
            add(RELEASED, 1);
        }
    }
    super::aside::released(system, len);
}

#[track_caller]
pub(crate) fn answer(address: u64) -> Option<Arc<Shadow>> {
    if !holds(address, 1) {
        return None;
    }
    let shadow = lock_waits::read(Lock::PieceCopies, &SHADOWS).get(slot_of(address) as usize)?.as_ref()?.of(address).cloned();
    #[cfg(feature = "diagnostics")]
    {
        ANSWERED.note(std::panic::Location::caller(), 1);
        if let Some(s) = state().as_mut()
            && let Some(address) = s.at(address).map(|(a, _)| *a)
            && let Some(p) = s.pieces.get_mut(&address)
        {
            p.bound = true;
        }
    }
    shadow
}

#[cfg(feature = "diagnostics")]
pub(crate) fn arena_asked(address: u64, at: &'static std::panic::Location<'static>) {
    ARENA_ASKERS.note(at, 1);
    let mut first = FIRST_ARENA.lock().unwrap_or_else(|e| e.into_inner());
    if first.len() < 8 && !first.contains(&(address >> 16)) {
        first.push(address >> 16);
    }
}

pub fn system(address: u64) -> Option<u64> {
    if !holds(address, 1) {
        return None;
    }
    found(address, |system, _| system)
}

#[derive(Clone, Copy)]
pub(crate) enum Reader {
    Fill = 0,
    Constants = 1,
    Rects = 2,
    Header = 3,
    PackedIndices = 4,
    Map = 5,
}

#[cfg(feature = "diagnostics")]
const READERS: [&str; 6] = ["fills", "constant views", "rectangles", "vertex headers", "packed indices", "maps"];

fn found<T>(at: u64, of: impl FnOnce(u64, &apart::Marks) -> T) -> Option<T> {
    if apart::on() {
        return apart::at(at, of);
    }
    let g = state();
    let found = g.as_ref().and_then(|s| s.at(at)).map(|(a, p)| (p.system as u64 + (at - a), &*p.marks));
    apart::compared(at, found);
    found.map(|(system, marks)| of(system, marks))
}

pub(crate) fn readable(at: u64, len: u64, reader: Reader) -> u64 {
    if !holds(at, len) {
        return at;
    }
    let read = |system, marks: &apart::Marks| {
        add(READS + reader as usize, 1);
        marks.read_by_the_layer();
        if marks.written() {
            add(READS_WRITTEN + reader as usize, 1);
        }
        system
    };
    found(at, read).unwrap_or_else(|| {
        add(READ_NO_PIECE, 1);
        at
    })
}

pub(crate) fn readable_unwritten(at: u64, len: u64, reader: Reader) -> Option<u64> {
    if !holds(at, len) {
        return Some(at);
    }
    let read = |system, marks: &apart::Marks| {
        if marks.written() {
            return None;
        }
        marks.read_by_the_layer();
        add(READS + reader as usize, 1);
        Some(system)
    };
    found(at, read).unwrap_or_else(|| {
        add(READ_NO_PIECE, 1);
        Some(at)
    })
}

#[track_caller]
pub(crate) fn gpu_written(address: u64, len: u64) {
    #[cfg(not(feature = "diagnostics"))]
    if apart::on() {
        apart::at(address, |_, marks| marks.write());
        return;
    }
    let mut g = state();
    let Some(s) = g.as_mut() else { return };
    let Some(a) = s.at(address).map(|(a, _)| *a) else {
        add(WRITES_NO_PIECE, 1);
        return;
    };
    let Some(p) = s.pieces.get_mut(&a) else { return };
    p.marks.write();
    #[cfg(feature = "diagnostics")]
    {
        WRITERS.note(std::panic::Location::caller(), 1);
        add(WRITES + p.kind as usize, 1);
        add(WRITE_BYTES, len);
        let bind = p.bind;
        drop(g);
        let mut binds = WRITE_BINDS.lock().unwrap_or_else(|e| e.into_inner());
        *binds.entry(bind).or_default() += 1;
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = len;
}

#[derive(Clone, Copy)]
pub(crate) enum Refused {
    PostBuild = 0,
    ListWrite = 1,
    TitleCopy = 2,
}

const REFUSALS: [&str; 3] = ["post-build sizes", "list writes", "title copies in memory"];

pub(crate) fn refused(what: Refused, at: u64, len: u64) {
    add(REFUSED_WRITES + what as usize, 1);
    static SAID: [std::sync::Once; 3] = [const { std::sync::Once::new() }; 3];
    SAID[what as usize].call_once(|| {
        tracing::warn!(
            at = format_args!("{at:#x}"),
            len,
            "pieces: a write of the layer's own at a piece's address is refused ({}; said once per kind, counted)",
            REFUSALS[what as usize]
        )
    });
}

#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy)]
pub(crate) enum Ours {
    BottomOfPipe = 0,
    TitleCopy = 1,
}

#[cfg(feature = "diagnostics")]
pub(crate) fn ours(at: usize, len: usize, kind: Ours) {
    if RANGE[1].load(Relaxed) == 0 || !crate::memory::pager::in_arena(at, len.max(1)) {
        return;
    }
    let meets = state().as_ref().is_some_and(|s| !s.meeting(at, at + len.max(1)).is_empty());
    if meets {
        add(OURS + kind as usize, 1);
    }
}

pub fn alias_source(object: usize, size: u64) -> Option<u64> {
    if RANGE[1].load(Relaxed) == 0 {
        return None;
    }
    let found = with_the_piece_of(object, |s, address| {
        let piece = s.pieces.get(&address).filter(|piece| piece.can_be_read())?;
        if size > piece.len {
            add(ALIAS_PAST_END, 1);
        }
        Some(address)
    });
    let found = found.flatten();
    if found.is_none() {
        add(ALIAS_NO_PIECE, 1);
    }
    found
}

#[cfg(not(feature = "diagnostics"))]
pub(crate) fn header(_: u64, _: u64) {}

#[cfg(feature = "diagnostics")]
pub(crate) fn header(header: u64, vb: u64) {
    if !holds(vb, 1) {
        return;
    }
    let g = state();
    let Some(s) = g.as_ref() else { return };
    let same = match (s.at(header), s.at(vb)) {
        (Some((a, _)), Some((b, _))) => a == b,
        _ => false,
    };
    if !same {
        add(HEADER_OUTSIDE, 1);
    }
}

mod at {
    pub(super) const MADE: usize = 0;
    pub(super) const MADE_BYTES: usize = 3;
    #[cfg(feature = "diagnostics")]
    pub(super) const MADE_US: usize = 4;
    #[cfg(feature = "diagnostics")]
    pub(super) const OVER_LIVE: usize = 5;
    pub(super) const REFUSED: usize = 6;
    pub(super) const NO_SLOT: usize = 7;
    pub(super) const NO_BUFFER: usize = 8;
    pub(super) const LARGE_MADE: usize = 9;
    pub(super) const OWN_MADE: usize = 10;
    pub(super) const RELEASED: usize = 11;
    pub(super) const SETTLED: usize = 12;
    pub(super) const FILLS: usize = 13;
    pub(super) const FILL_BYTES: usize = 14;
    pub(super) const FILLS_NO_PIECE: usize = 15;
    #[cfg(feature = "diagnostics")]
    pub(super) const FILLED_BOUND: usize = 16;
    pub(super) const NO_UPLOAD: usize = 17;
    pub(super) const UNREADABLE: usize = 18;
    pub(super) const WAITS: usize = 19;
    pub(super) const WAIT_TIMEOUTS: usize = 20;
    pub(super) const READS: usize = 21;
    pub(super) const READS_WRITTEN: usize = 27;
    pub(super) const READ_NO_PIECE: usize = 33;
    #[cfg(feature = "diagnostics")]
    pub(super) const WRITES: usize = 34;
    #[cfg(feature = "diagnostics")]
    pub(super) const WRITE_BYTES: usize = 37;
    pub(super) const WRITES_NO_PIECE: usize = 38;
    pub(super) const REFUSED_WRITES: usize = 39;
    #[cfg(feature = "diagnostics")]
    pub(super) const OURS: usize = 42;
    pub(super) const ALIAS_NO_PIECE: usize = 44;
    pub(super) const ALIAS_PAST_END: usize = 45;
    #[cfg(feature = "diagnostics")]
    pub(super) const HEADER_OUTSIDE: usize = 46;
    #[cfg(feature = "diagnostics")]
    pub(super) const VERTEX_CONSTANT: usize = 47;
    pub(super) const UPLOADED: usize = 48;
    pub(super) const UPLOADED_BYTES: usize = 49;
    pub(super) const REMADE: usize = 50;
    #[cfg(feature = "diagnostics")]
    pub(super) const OVER_BYTES: usize = 51;
    pub(super) const ENDED: usize = 52;
    pub(super) const ENDED_NO_PIECE: usize = 53;
    pub(super) const COPY_WAITS: usize = 54;
    pub(super) const RECTS_GONE: usize = 55;
    pub(super) const IN_PLACE: usize = 56;
    pub(super) const IN_PLACE_FAULTED: usize = 57;
    pub(super) const COUNTS: usize = 58;
}
use at::*;

static FRAME: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

#[inline]
fn add(i: usize, n: u64) {
    #[cfg(feature = "diagnostics")]
    FRAME[i].fetch_add(n, Relaxed);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (i, n, &FRAME);
}

pub(crate) fn copies_waited() {
    add(COPY_WAITS, 1);
}

pub(crate) fn rects_gone() {
    add(RECTS_GONE, 1);
}

pub(crate) fn sent(copies: &[crate::host::CopyUp]) {
    add(UPLOADED, copies.len() as u64);
    add(UPLOADED_BYTES, copies.iter().map(|c| c.len).sum());
}

#[cfg(feature = "diagnostics")]
struct Askers([(AtomicUsize, AtomicU64); 32]);

#[cfg(feature = "diagnostics")]
impl Askers {
    const fn new() -> Askers {
        Askers([const { (AtomicUsize::new(0), AtomicU64::new(0)) }; 32])
    }

    fn note(&self, at: &'static std::panic::Location<'static>, n: u64) {
        let key = std::ptr::from_ref(at) as usize;
        for slot in &self.0 {
            let held = slot.0.load(Relaxed);
            let ours = held == key
                || (held == 0 && slot.0.compare_exchange(0, key, Relaxed, Relaxed).map_or_else(|now| now == key, |_| true));
            if ours {
                slot.1.fetch_add(n, Relaxed);
                return;
            }
        }
    }

    fn take(&self, frames: f64) -> (f64, String) {
        let mut v: Vec<(String, u64)> = self
            .0
            .iter()
            .filter_map(|slot| {
                let (key, n) = (slot.0.load(Relaxed), slot.1.swap(0, Relaxed));
                (key != 0 && n > 0).then(|| (unsafe { &*(key as *const std::panic::Location<'static>) }.to_string(), n))
            })
            .collect();
        v.sort_by(|x, y| y.1.cmp(&x.1));
        let all = v.iter().map(|a| a.1).sum::<u64>() as f64 / frames;
        let named = v.iter().take(8).map(|(at, n)| format!("{at} {:.1}", *n as f64 / frames)).collect::<Vec<_>>().join(", ");
        (all, named)
    }
}

#[cfg(feature = "diagnostics")]
static ANSWERED: Askers = Askers::new();
#[cfg(feature = "diagnostics")]
static ARENA_ASKERS: Askers = Askers::new();
#[cfg(feature = "diagnostics")]
static WRITERS: Askers = Askers::new();
#[cfg(feature = "diagnostics")]
static FIRST_ARENA: Mutex<Vec<u64>> = Mutex::new(Vec::new());
#[cfg(feature = "diagnostics")]
static BIND_BITS: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
#[cfg(feature = "diagnostics")]
static WRITE_BINDS: Mutex<BTreeMap<u16, u64>> = Mutex::new(BTreeMap::new());
#[cfg(feature = "diagnostics")]
static OTHER_CLASSES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

#[cfg(feature = "diagnostics")]
static OVER: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
#[cfg(feature = "diagnostics")]
static OVER_NAMED: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[cfg(feature = "diagnostics")]
#[allow(clippy::too_many_arguments)]
fn made_over(address: u64, old: &Piece, made: u64, object: usize, vtable: usize, system: usize, len: usize, bind: u16) {
    let word = |at: usize| {
        let mut held = [0u8; 8];
        crate::host::read_title((old.object + at) as *const u8, &mut held).then(|| u64::from_le_bytes(held))
    };
    let as_made = word(0x18) == Some(old.system as u64) && (old.bind & 4 != 0 || word(0x38) == Some(address));
    let same_bytes = old.system == system && old.used == len;
    let case = usize::from(!same_bytes) * 2 + usize::from(!as_made);
    OVER[case].fetch_add(1, Relaxed);
    static NAMED: AtomicU64 = AtomicU64::new(0);
    if NAMED.fetch_add(1, Relaxed) < 24 {
        OVER_NAMED.lock().unwrap_or_else(|e| e.into_inner()).push(format!(
            "first: object {:#x} {:?} bind {:#x} memory {:#x}+{:#x} made {} makings ago, its header {}; second: \
             object {object:#x} {:?} bind {bind:#x} memory {system:#x}+{len:#x}; by {}",
            old.object,
            old.kind,
            old.bind,
            old.system,
            old.used,
            made.saturating_sub(old.id),
            if as_made { "as it was made" } else { "changed" },
            kind_of(vtable),
            crate::diag::title_writers::chain_text(&crate::diag::title_writers::title_chain()),
        ));
    }
}

#[cfg(feature = "diagnostics")]
fn made_bind(bind: u16, kind: Kind, vtable: usize) {
    for (bit, n) in BIND_BITS.iter().enumerate() {
        if bind >> bit & 1 != 0 {
            n.fetch_add(1, Relaxed);
        }
    }
    if bind & 3 != 0 && bind & 4 != 0 {
        add(VERTEX_CONSTANT, 1);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                bind = format_args!("{bind:#x}"),
                vtable = format_args!("{vtable:#x}"),
                "pieces: a buffer with a vertex or index bind and the constant-buffer bit has a piece; its +0x38 is a \
                 view record, which the root view loads take for an address (said once; counted)"
            )
        });
    }
    if kind == Kind::Other {
        let mut seen = OTHER_CLASSES.lock().unwrap_or_else(|e| e.into_inner());
        if !seen.contains(&vtable) {
            seen.push(vtable);
            tracing::debug!(
                vtable = format_args!("{vtable:#x}"),
                bind = format_args!("{bind:#x}"),
                "pieces: a piece of a buffer object of another class than placed buffers and vertex buffers (said once \
                 per class)"
            );
        }
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    if RANGE[1].load(Relaxed) == 0 {
        return;
    }
    let c: [u64; COUNTS] = std::array::from_fn(|i| FRAME[i].swap(0, Relaxed));
    let per = |i: usize| c[i] as f64 / frames;
    let mb = |i: usize| c[i] as f64 / 1e6 / frames;
    let (live, live_bytes, large, own, resting, waiting) = state().as_ref().map_or((0, 0, 0, 0, 0, 0), |s| {
        (
            s.pieces.len(),
            s.pieces.values().map(|p| p.len).sum::<u64>(),
            s.buffers.values().filter(|b| b.space.is_some()).count(),
            s.buffers.values().filter(|b| b.space.is_none()).count(),
            s.resting.len(),
            pending().outstanding(),
        )
    });
    tracing::debug!(
        "  pieces per frame: made {:.2} placed, {:.2} vertex copies, {:.2} other ({:.2} MB, {:.2} ms on the making \
         threads); vertex copies' fills {:.2} ({:.3} MB), fills with no piece {:.2}; copies sent up {:.2} ({:.2} MB); \
         released by the allocator {:.2}, at their object's end {:.2} (ends of objects in the arena with no piece \
         {:.2}), at their object's making again {:.2}; spaces free again once the submissions started at their \
         release finished {:.2}; buffer objects made over bytes a live piece has {:.2} ({:.3} MB of such bytes); large \
         buffers made {:.3}, own buffers made {:.3}; now \
         {live} pieces ({} MB), {large} large buffers, {own} own buffers, {resting} spaces waiting, {:.1} MB up \
         waiting; refused (served from title memory) {}: no slot {}, no buffer {}; upload memory refused {}, reads \
         not all there {}, system copies read in place {:.2} (of them faulted and read through the kernel {}), waits \
         for upload memory {:.2} ({:.2} gave up after 1 s)",
        per(MADE),
        per(MADE + 1),
        per(MADE + 2),
        mb(MADE_BYTES),
        c[MADE_US] as f64 / 1e3 / frames,
        per(FILLS),
        mb(FILL_BYTES),
        per(FILLS_NO_PIECE),
        per(UPLOADED),
        mb(UPLOADED_BYTES),
        per(RELEASED),
        per(ENDED),
        per(ENDED_NO_PIECE),
        per(REMADE),
        per(SETTLED),
        per(OVER_LIVE),
        mb(OVER_BYTES),
        per(LARGE_MADE),
        per(OWN_MADE),
        live_bytes >> 20,
        waiting as f64 / 1e6,
        c[REFUSED],
        c[NO_SLOT],
        c[NO_BUFFER],
        c[NO_UPLOAD],
        c[UNREADABLE],
        per(IN_PLACE) + per(IN_PLACE_FAULTED),
        c[IN_PLACE_FAULTED],
        per(WAITS),
        per(WAIT_TIMEOUTS),
    );
    let n = crate::memory::sparse::counts(crate::memory::sparse::Class::Geometry);
    let mib = |b: u64| b as f64 / (1 << 20) as f64;
    const STEPS: [u64; 4] = [64 << 10, 256 << 10, 1 << 20, 4 << 20];
    let on_steps: [u64; 4] = state().as_ref().map_or([0; 4], |s| {
        let mut held = [0u64; 4];
        let mut next = [0u64; 4];
        for (&address, p) in &s.pieces {
            for (i, step) in STEPS.iter().enumerate() {
                let first = (address / step).max(next[i]);
                let end = (address + p.len).div_ceil(*step);
                if end > first {
                    held[i] += (end - first) * step;
                    next[i] = end;
                }
            }
        }
        held
    });
    tracing::debug!(
        "  pieces, the large buffers as reserved buffers with memory where pieces lie (tiled resources tier {}; from \
         tier 2): {} alive ({:.0} MB reserved, {:.1} MB with memory in {} chunks mapped); per frame: chunks mapped \
         {:.2}, unmapped {:.2}, the copy queue told to wait for mappings {:.2}; since the start: pieces refused for \
         want of a chunk's memory {} (expected 0), large buffers made whole instead {}; the live pieces lie on {:.0} \
         MB in steps of 64 KiB, {:.0} of 256 KiB, {:.0} of 1 MiB, {:.0} of 4 MiB (own buffers with them)",
        n.tier,
        n.buffers,
        mib(n.reserved),
        mib(n.held),
        n.mapped,
        n.maps as f64 / frames,
        n.unmaps as f64 / frames,
        per(COPY_WAITS),
        n.refused,
        n.whole,
        mib(on_steps[0]),
        mib(on_steps[1]),
        mib(on_steps[2]),
        mib(on_steps[3]),
    );
    let (answered, answerers) = ANSWERED.take(frames);
    let (arena, arena_askers) = ARENA_ASKERS.take(frames);
    let first: Vec<u64> = std::mem::take(&mut *FIRST_ARENA.lock().unwrap_or_else(|e| e.into_inner()));
    tracing::debug!(
        "  pieces per frame, lookups answered from pieces {answered:.0} ({answerers}; a bind kept by a draw's memo or \
         a staged view asks once); arena addresses with no piece \
         answered as title memory {arena:.1} ({arena_askers}; the first blocks: {})",
        first.iter().map(|b| format!("{:#x}", b << 16)).collect::<Vec<_>>().join(", "),
    );
    let (writes, writers) = WRITERS.take(frames);
    let binds: BTreeMap<u16, u64> = std::mem::take(&mut *WRITE_BINDS.lock().unwrap_or_else(|e| e.into_inner()));
    tracing::debug!(
        "  pieces per frame, shader writes declared into pieces {writes:.2} ({writers}; {:.2} MB), by kind {}, by bind \
         {}; into the range with no piece {:.2}",
        mb(WRITE_BYTES),
        KINDS.iter().enumerate().map(|(i, k)| format!("{k} {:.2}", per(WRITES + i))).collect::<Vec<_>>().join(", "),
        binds.iter().map(|(b, n)| format!("{b:#x} {:.2}", *n as f64 / frames)).collect::<Vec<_>>().join(", "),
        per(WRITES_NO_PIECE),
    );
    tracing::debug!(
        "  pieces per frame, the layer's reads at a piece's address, from its system copy: {}; of pieces a program was \
         declared to write (the card's bytes differ): {}; at an address of the range with no piece {:.2}; rectangles \
         whose system copy was gone at submission (not drawn) {:.2}; writes of ours refused (expected 0): {}; \
         writes of ours into a live piece's system copy (expected 0): bottom-of-pipe \
         {:.2}, title copies {:.2}",
        READERS.iter().enumerate().map(|(i, r)| format!("{r} {:.2}", per(READS + i))).collect::<Vec<_>>().join(", "),
        READERS
            .iter()
            .enumerate()
            .map(|(i, r)| format!("{r} {:.2}", per(READS_WRITTEN + i)))
            .collect::<Vec<_>>()
            .join(", "),
        per(READ_NO_PIECE),
        per(RECTS_GONE),
        REFUSALS.iter().enumerate().map(|(i, r)| format!("{r} {:.2}", per(REFUSED_WRITES + i))).collect::<Vec<_>>().join(", "),
        per(OURS),
        per(OURS + 1),
    );
    let bits: Vec<String> = BIND_BITS
        .iter()
        .enumerate()
        .filter_map(|(bit, n)| {
            let n = n.swap(0, Relaxed);
            (n > 0).then(|| format!("{:#x} {:.2}", 1u32 << bit, n as f64 / frames))
        })
        .collect();
    tracing::debug!(
        "  pieces per frame, the title's premises: pieces made by bind bit {}; with a vertex or index bit and the \
         constant-buffer bit {:.2} (expected 0); vertex copies filled again after a lookup answered from them {:.2} (expected 0); \
         ray-tracing vertex headers outside the vertex buffer's piece {:.2}; compute graph sources with no piece \
         {:.2}, asking past their piece's end {:.2}",
        if bits.is_empty() { "none".to_owned() } else { bits.join(", ") },
        per(VERTEX_CONSTANT),
        per(FILLED_BOUND),
        per(HEADER_OUTSIDE),
        per(ALIAS_NO_PIECE),
        per(ALIAS_PAST_END),
    );
    let over: Vec<u64> = OVER.iter().map(|n| n.load(Relaxed)).collect();
    if over.iter().any(|&n| n > 0) {
        tracing::debug!(
            "  pieces, buffer objects made over bytes of a live piece since the start: over the same bytes, the first \
             object's header as it was made {}, changed {}; over other bytes that meet them, as it was made {}, \
             changed {}",
            over[0],
            over[1],
            over[2],
            over[3],
        );
        for line in std::mem::take(&mut *OVER_NAMED.lock().unwrap_or_else(|e| e.into_inner())).iter() {
            tracing::debug!("  pieces, a buffer object made over bytes of a live piece: {line}");
        }
    }
}
