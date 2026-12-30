use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use windows::core::Interface;

use super::{EVACUATED, Hosted, Mips, Op, Slot, Store, exchange, handle_of, say_evacuated, subresource};
use crate::host::FastMap;
use crate::memory::card_budget;
use crate::textures::{
    events::{Maker, Shape},
    heap,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::textures) enum Mode {
    Off,
    Report,
    Bounded,
}

impl Mode {
    fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("0") => Self::Off,
            Some("report") => Self::Report,
            _ => Self::Bounded,
        }
    }

    fn current() -> Self {
        static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
        *MODE.get_or_init(|| {
            let mode = Self::parse(
                std::env::var("COROQ_MIP_EVACUATION_BUDGET")
                    .ok()
                    .as_deref(),
            );
            tracing::info!(
                ?mode,
                "mip evacuation: budget on by default (COROQ_MIP_EVACUATION_BUDGET=0 turns it off)"
            );
            mode
        })
    }
}

pub(in crate::textures) struct Pass {
    mode: Mode,
    attempts: usize,
    requested: u64,
    moves: usize,
    copied: u64,
    resume: Option<usize>,
    held: Option<Duration>,
}

impl Pass {
    pub(in crate::textures) fn new(mode: Mode) -> Self {
        Self {
            mode,
            attempts: 0,
            requested: 0,
            moves: 0,
            copied: 0,
            resume: None,
            held: None,
        }
    }

    fn first(&self, start: usize, len: usize) -> usize {
        if self.mode == Mode::Bounded && start < len {
            start
        } else {
            0
        }
    }

    fn indices(&self, start: usize, len: usize) -> impl Iterator<Item = usize> + use<> {
        let first = self.first(start, len);
        (first..len).chain(0..first)
    }

    pub(in crate::textures) fn admit(&mut self, index: usize, bytes: u64) -> bool {
        let bounded = self.mode == Mode::Bounded;
        let (used, count) = if bounded {
            (self.requested, self.attempts)
        } else {
            (self.copied, self.moves)
        };
        if !card_budget::evacuate_fits(used, count, bytes) {
            if bounded {
                self.resume = Some(index + usize::from(bytes > card_budget::EVACUATE_BYTES));
            }
            return false;
        }
        if self.mode != Mode::Off {
            self.attempts += 1;
            self.requested = self.requested.saturating_add(bytes);
        }
        true
    }

    fn moved(&mut self, bytes: u64) {
        self.moves += 1;
        self.copied += bytes;
    }

    fn finish(self, m: &mut Mips, start: Option<Instant>, scan_skipped: bool, lean: bool) {
        if let Some(next) = self.resume {
            m.evacuation_start = next;
        }
        EVACUATED[1].fetch_add(self.moves as u64, Relaxed);
        EVACUATED[2].fetch_add(self.copied, Relaxed);
        #[cfg(test)]
        MOVED.fetch_add(self.moves as u64, Relaxed);
        crate::diag::hitch::note_timed(
            crate::diag::hitch::Activity::MipEvacuations,
            self.held.or(start.map(|s| s.elapsed())).map_or(0, |held| held.as_micros() as u64),
            self.copied,
        );
        if let Some(start) = start {
            tracing::info!(
                frame = crate::submission::frame::current(),
                generated = crate::presentation::framegen::dlssfg::generated_each(),
                pending_buffers = m.buffers.len(),
                mode = ?self.mode,
                lean,
                scan_skipped,
                attempts = self.attempts,
                attempted_bytes = self.requested,
                moved = self.moves,
                copied_bytes = self.copied,
                deferred = self.resume.is_some(),
                elapsed_us = start.elapsed().as_micros() as u64,
                held_us = self.held.map(|held| held.as_micros() as u64),
                "mip evacuation"
            );
        }
        say_evacuated();
    }
}

fn cached_only(mode: Mode, taken: u64, kept: u64) -> bool {
    mode == Mode::Bounded && taken != 0 && taken == kept
}

struct Picked {
    target: usize,
    cached: bool,
    compact: bool,
    live: u64,
    dropped: u64,
}

fn pick(store: &mut Store, mode: Mode) -> Option<Picked> {
    let frame = crate::submission::frame::current();
    let pieces = store.kept_pieces();
    let mut kept: FastMap<usize, u64> = FastMap::default();
    for (heap, bytes) in pieces.iter().filter_map(|k| k.piece) {
        *kept.entry(heap).or_default() += bytes;
    }
    let heaps: Vec<_> = heap::heaps_filled()
        .into_iter()
        .map(|(heap, taken, size)| {
            let bytes = kept.get(&heap).copied().unwrap_or(0);
            (
                (heap, cached_only(mode, taken, bytes)),
                taken.saturating_sub(bytes),
                size,
            )
        })
        .collect();
    let compact = compact_on();
    let picked = if compact {
        first_aside(&heaps)
    } else {
        card_budget::evacuate_first(&heaps)
    };
    let (target, cached) = picked?;
    let live = heaps.iter().find(|h| h.0.0 == target).map_or(0, |h| h.1);
    EVACUATED[0].fetch_add(1, Relaxed);
    let all = heap::bytes().map_or(0, |[all, _]| all);
    EVACUATED[5].fetch_max(all, Relaxed);
    let mut dropped = 0u64;
    for k in pieces.iter().filter(|k| k.piece.is_some_and(|(heap, _)| heap == target)) {
        if store.drop_kept(k.since, frame).is_some() {
            EVACUATED[3].fetch_add(1, Relaxed);
            dropped += 1;
        }
    }
    Some(Picked { target, cached, compact, live, dropped })
}

pub(super) fn movable<'a>(slot: &'a Slot, shown: &HashMap<*const Hosted, u32>, target: usize) -> Option<(&'a Arc<Hosted>, u64)> {
    let old = settled(slot)?;
    if shown.get(&Arc::as_ptr(old)) != Some(&1) {
        return None;
    }
    let (texture, bytes) = (old.made()?, old.bytes()?);
    (heap::piece_of(texture).map(|p| p.0) == Some(target)).then_some((old, bytes))
}

fn placed_elsewhere(new: &Hosted, target: usize) -> bool {
    heap::drain(&[target]);
    let placed = heap::moving(|| new.texture(Maker::Thread).and_then(heap::piece_of));
    heap::drain(&[]);
    let elsewhere = placed.is_some_and(|p| p.0 != target);
    if !elsewhere {
        EVACUATED[4].fetch_add(1, Relaxed);
    }
    elsewhere
}

pub(super) fn run(m: &mut Mips) {
    let mode = Mode::current();
    let lean = super::kept_scan::on();
    let frame = crate::submission::frame::current();
    CUT_AT.store(0, Relaxed);
    let start = (mode != Mode::Off).then(Instant::now);
    let mut pass = Pass::new(mode);
    let Some(Picked { target, cached, compact, live, dropped }) = pick(&mut m.store, mode) else {
        return;
    };
    if cached {
        set_aside_if_left(compact, target, live, 0, dropped);
        pass.finish(m, start, true, lean);
        return;
    }
    let Mips { slots, store, evacuation_start, .. } = m;
    let (shown, order): (_, Box<dyn Iterator<Item = usize>>) = if lean {
        let (shown, order) = candidates(slots, pass.first(*evacuation_start, slots.len()), target);
        (shown, Box::new(order.into_iter()))
    } else {
        let mut shown: HashMap<*const Hosted, u32> = HashMap::new();
        for r in slots.iter().filter_map(|s| s.record.as_ref()) {
            if let Some((_, _, h)) = &r.shown {
                *shown.entry(Arc::as_ptr(h)).or_default() += 1;
            }
        }
        (shown, Box::new(pass.indices(*evacuation_start, slots.len())))
    };
    let budget = if lean && mode == Mode::Bounded { slice() } else { None };
    let began = Instant::now();
    let mut cut = false;
    for index in order {
        if budget.is_some_and(|s| pass.attempts > 0 && began.elapsed() >= s) {
            pass.resume = Some(index);
            cut = true;
            break;
        }
        let Some((_, bytes)) = movable(&slots[index], &shown, target) else {
            continue;
        };
        if !pass.admit(index, bytes) {
            break;
        }
        if replace(store, &mut slots[index], index, |new| placed_elsewhere(new, target)) {
            pass.moved(bytes);
        }
    }
    if cut {
        CUT_AT.store(frame + 1, Relaxed);
    }
    set_aside_if_left(compact, target, live, pass.moves, dropped);
    pass.finish(m, start, false, lean);
}

pub(super) fn unlocked() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let asked = unlocked_of(std::env::var("COROQ_EVACUATION_UNLOCKED").ok().as_deref());
        let on = asked && super::kept_scan::on() && Mode::current() == Mode::Bounded;
        tracing::info!(
            on,
            "mip evacuation: a pass on its own thread makes the new textures {} the lock of the handles' map \
             (COROQ_EVACUATION_UNLOCKED: off unless 1)",
            if on { "without" } else { "under" }
        );
        on
    })
}

fn unlocked_of(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(super) struct Move {
    index: usize,
    handle: u64,
    bytes: u64,
    shape: Arc<Shape>,
    old: Arc<Hosted>,
    new: Option<Arc<Hosted>>,
}

pub(super) struct Chosen {
    pass: Pass,
    picked: Picked,
    start: Instant,
    held: Duration,
    moves: Vec<Move>,
    cut: bool,
}

pub(super) fn choose(m: &mut Mips) -> Option<Chosen> {
    let start = Instant::now();
    CUT_AT.store(0, Relaxed);
    let mut pass = Pass::new(Mode::Bounded);
    let picked = pick(&mut m.store, Mode::Bounded)?;
    if picked.cached {
        set_aside_if_left(picked.compact, picked.target, picked.live, 0, picked.dropped);
        pass.finish(m, Some(start), true, true);
        return None;
    }
    let (shown, order) = candidates(&m.slots, pass.first(m.evacuation_start, m.slots.len()), picked.target);
    let mut moves = Vec::new();
    for index in order {
        let slot = &m.slots[index];
        let Some((_, bytes)) = movable(slot, &shown, picked.target) else {
            continue;
        };
        if !pass.admit(index, bytes) {
            break;
        }
        moves.extend(Move::of(slot, index, bytes));
    }
    Some(Chosen { pass, picked, start, held: start.elapsed(), moves, cut: false })
}

impl Chosen {
    pub(super) fn place(mut self) -> Self {
        let budget = slice();
        let began = Instant::now();
        (self.pass.attempts, self.pass.requested) = (0, 0);
        for one in &mut self.moves {
            if budget.is_some_and(|s| self.pass.attempts > 0 && began.elapsed() >= s) {
                self.pass.resume = Some(one.index);
                self.cut = true;
                break;
            }
            self.pass.attempts += 1;
            self.pass.requested += one.bytes;
            one.make(|new| placed_elsewhere(new, self.picked.target));
        }
        self
    }

    pub(super) fn show(mut self, m: &mut Mips) {
        let began = Instant::now();
        let Mips { slots, store, .. } = m;
        for one in std::mem::take(&mut self.moves).into_iter().filter(|one| one.new.is_some()) {
            let bytes = one.bytes;
            if one.show(store, slots) {
                self.pass.moved(bytes);
            } else {
                EVACUATED[4].fetch_add(1, Relaxed);
            }
        }
        if self.cut {
            CUT_AT.store(crate::submission::frame::current() + 1, Relaxed);
        }
        let Picked { target, compact, live, dropped, .. } = self.picked;
        set_aside_if_left(compact, target, live, self.pass.moves, dropped);
        self.pass.held = Some(self.held + began.elapsed());
        self.pass.finish(m, Some(self.start), false, true);
    }
}

impl Move {
    pub(super) fn of(slot: &Slot, index: usize, bytes: u64) -> Option<Move> {
        let (_, shape, old) = slot.record.as_ref()?.shown.as_ref()?;
        let handle = handle_of(index as u32, slot.generation);
        Some(Move { index, handle, bytes, shape: shape.clone(), old: old.clone(), new: None })
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(super) fn make(&mut self, place: impl FnOnce(&Hosted) -> bool) -> bool {
        self.new = Hosted::for_handle(&self.shape).filter(|new| place(new));
        self.new.is_some()
    }

    pub(super) fn show(self, store: &mut Store, slots: &mut [Slot]) -> bool {
        let Some(slot) = slots.get_mut(self.index).filter(|slot| self.stands(store, slot)) else {
            return false;
        };
        self.new.is_some_and(|new| put(store, slot, self.index, new))
    }

    fn stands(&self, store: &Store, slot: &Slot) -> bool {
        let Some(r) = slot.record.as_ref() else {
            return false;
        };
        handle_of(self.index as u32, slot.generation) == self.handle
            && settled(slot).is_some_and(|now| Arc::ptr_eq(now, &self.old))
            && r.shown.as_ref().is_some_and(|(_, shape, _)| Arc::ptr_eq(shape, &self.shape))
            && r.shown_name.is_none_or(|name| store.shown_once(name))
    }
}

pub(super) fn settled(slot: &Slot) -> Option<&Arc<Hosted>> {
    let r = slot.record.as_ref()?;
    let (_, _, shown) = r.shown.as_ref()?;
    (r.loaded.is_none() && r.changes.is_empty() && shown.ready() && shown.sent()).then_some(shown)
}

pub(super) fn replace(store: &mut Store, slot: &mut Slot, index: usize, place: impl FnOnce(&Hosted) -> bool) -> bool {
    let Some((_, shape, _)) = slot.record.as_ref().and_then(|r| r.shown.as_ref()) else {
        return false;
    };
    let Some(new) = Hosted::for_handle(shape) else {
        return false;
    };
    place(&new) && put(store, slot, index, new)
}

fn put(store: &mut Store, slot: &mut Slot, index: usize, new: Arc<Hosted>) -> bool {
    let handle = handle_of(index as u32, slot.generation);
    let Some(r) = slot.record.as_mut() else {
        return false;
    };
    let Some((first, shape, old)) = r.shown.clone() else {
        return false;
    };
    let layout = shape.layout();
    let slices = if layout.desc.dimension == coroq_formats::texture::Dimension::Tex3d {
        1
    } else {
        layout.slices
    };
    let subresources: Vec<(u32, u32)> = (first..layout.desc.mips)
        .flat_map(|level| (0..slices).map(move |slice| (level, slice)))
        .filter_map(|(level, slice)| {
            Some((
                subresource(&shape, &old, level, slice)?,
                subresource(&shape, &new, level, slice)?,
            ))
        })
        .collect();
    if subresources.is_empty() {
        return false;
    }
    exchange(
        handle,
        r,
        first,
        shape.clone(),
        new.clone(),
        vec![Op::Copy {
            from: old.clone(),
            into: new.clone(),
            subresources,
        }],
        None,
    );
    if let Some(name) = r.shown_name {
        store.release(name, &old);
        r.shown_name = store.enter(name, r.key, &new).then_some(name);
    }
    r.shown = Some((first, shape, new));
    true
}

fn compact_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = aside::on_of(std::env::var("COROQ_VRAM_COMPACT").ok().as_deref());
        tracing::info!(
            on,
            "mip evacuation: a streamed heap a pass could not empty is set aside for the next sparse ones, {} s at \
             most or until its live bytes change, and from the VRAM trim's critical tier a heap is sparse at {} % of \
             its size rather than {} % (COROQ_VRAM_COMPACT: on unless 0; 0 as before)",
            aside::ASIDE_SECS,
            aside::WIDE_PCT,
            card_budget::SPARSE_PCT
        );
        on
    })
}

static ASIDE: LazyLock<Mutex<aside::Aside>> = LazyLock::new(Mutex::default);

fn seconds() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs()
}

fn first_aside(heaps: &[((usize, bool), u64, u64)]) -> Option<(usize, bool)> {
    use crate::memory::card_budget::trim::{Tier, tier};
    let pct = if tier() >= Tier::Critical || crate::memory::sparse::to_card::asks() > 0 {
        aside::WIDE_PCT
    } else {
        card_budget::SPARSE_PCT
    };
    let named: Vec<(usize, u64, u64)> = heaps
        .iter()
        .map(|&((heap, _), live, size)| (heap, live, size))
        .collect();
    let heap = ASIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .first(&named, pct, seconds())?;
    heaps.iter().find(|h| h.0.0 == heap).map(|h| h.0)
}

fn set_aside_if_left(compact: bool, heap: usize, live: u64, moves: usize, dropped: u64) {
    if compact && moves == 0 && dropped == 0 {
        ASIDE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_aside(heap, live, seconds());
    }
}

pub(super) fn say_aside() {
    if !compact_on() {
        return;
    }
    let (now, since) = ASIDE.lock().unwrap_or_else(|e| e.into_inner()).said();
    tracing::info!(
        "mip evacuation: streamed heaps a pass could not empty, set aside for the next sparse ones \
         (COROQ_VRAM_COMPACT): {since} since the last line, {now} set aside now"
    );
}

pub(super) fn candidates(slots: &[super::Slot], first: usize, target: usize) -> (HashMap<*const Hosted, u32>, Vec<usize>) {
    let inside = heap::textures_in(target);
    let mut shown: HashMap<*const Hosted, u32> = HashMap::new();
    let mut found = Vec::new();
    if inside.is_empty() {
        return (shown, found);
    }
    for (index, slot) in slots.iter().enumerate() {
        let Some((_, _, h)) = slot.record.as_ref().and_then(|r| r.shown.as_ref()) else {
            continue;
        };
        let Some(texture) = h.made() else {
            continue;
        };
        if !inside.contains(&(texture.as_raw() as usize)) {
            continue;
        }
        let n = shown.entry(Arc::as_ptr(h)).or_default();
        if *n == 0 {
            found.push(index);
        }
        *n += 1;
    }
    (shown, in_pass_order(found, first))
}

fn in_pass_order(mut found: Vec<usize>, first: usize) -> Vec<usize> {
    let split = found.partition_point(|&i| i < first);
    found.rotate_left(split);
    found
}

static CUT_AT: AtomicU64 = AtomicU64::new(0);

pub(super) fn resume_due(frame: u64) -> bool {
    let at = CUT_AT.load(Relaxed);
    at != 0 && frame >= at
}

const EVERY_MS: u64 = 1_000;

pub(crate) fn every_ms(asked: Option<u64>, waits: bool) -> u64 {
    asked.filter(|_| waits).unwrap_or(EVERY_MS)
}

pub(super) fn every() -> Duration {
    static ASKED: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var("COROQ_EVACUATION_EVERY_MS").ok().and_then(|v| v.trim().parse().ok());
        tracing::info!(
            asked,
            "mip evacuation: a pass every {EVERY_MS} ms at most (COROQ_EVACUATION_EVERY_MS: another time while streamed \
             textures or geometry wait in the PC's memory for room on the card)"
        );
        asked
    });
    let waits = crate::memory::host_pools::geometry_in_pc() + crate::memory::host_pools::streamed_in_pc() > 0;
    Duration::from_millis(every_ms(asked, waits))
}

fn slice() -> Option<Duration> {
    static SLICE: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    *SLICE.get_or_init(|| {
        let slice = slice_of(std::env::var("COROQ_EVACUATION_SLICE_US").ok().as_deref());
        tracing::info!(
            slice_us = slice.map_or(0, |s| s.as_micros() as u64),
            "mip evacuation: a pass's moves stop past their slice and resume at the next frame \
             (COROQ_EVACUATION_SLICE_US, 0: no bound)"
        );
        slice
    })
}

fn slice_of(value: Option<&str>) -> Option<Duration> {
    const DEFAULT_US: u64 = 3_000;
    let us = match value.map(str::trim) {
        None | Some("") => DEFAULT_US,
        Some(v) => v.parse().unwrap_or(DEFAULT_US),
    };
    (us != 0).then(|| Duration::from_micros(us))
}

mod aside;
#[cfg(test)]
pub(crate) use aside::{Aside, WIDE_PCT};

#[cfg(test)]
pub(super) static MOVED: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
mod every_tests {
    use super::*;

    #[test]
    fn heaps_are_emptied_once_a_second_unless_asked_and_only_while_something_waits_for_the_card() {
        for (asked, waits, ms) in
            [(None, false, 1_000), (None, true, 1_000), (Some(250), true, 250), (Some(250), false, 1_000), (Some(2_000), true, 2_000)]
        {
            assert_eq!(every_ms(asked, waits), ms, "{asked:?} {waits}");
        }
    }
}

#[cfg(test)]
mod pass_tests {
    use super::super::to_card::tests::{shown, texture_of};
    use super::super::{Name, OPS};
    use super::*;

    const PLAYED: &str = "COROQ_TEST_EVACUATION_PLAYED";

    const QUARTER_OF_A_HEAP: u32 = 2_048;
    const MORE_THAN_A_QUARTER: u32 = 2_304;
    const SMALL: u32 = 1_152;
    const SMALLEST: u32 = 960;
    const APART: &str = "without the lock";

    fn play(scan: &str) {
        play_as(scan, "0", "under the lock");
    }

    fn play_as(scan: &str, slice_us: &str, way: &str) {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("COROQ_MIP_SCAN_LEAN", scan)
            .env("COROQ_EVACUATION_SLICE_US", slice_us)
            .env("COROQ_CARD_SMALL_GRAIN", "0")
            .env("COROQ_D3D12_WARP", "1")
            .env(PLAYED, way)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && said.contains("1 passed;"),
            "{scan:?} {slice_us:?} {way:?}: {said}{}",
            String::from_utf8_lossy(&child.stderr)
        );
    }

    fn heap_of(slot: &Slot) -> usize {
        let texture = texture_of(slot).texture(Maker::Thread).expect("a texture").clone();
        heap::piece_of(&texture).expect("a texture in a heap that is followed").0
    }

    fn landed(slots: &[Slot]) {
        for slot in slots {
            texture_of(slot).drained();
            texture_of(slot).set_sent(1);
        }
    }

    fn copies() -> Vec<(Arc<Hosted>, Arc<Hosted>)> {
        std::mem::take(&mut OPS.lock().unwrap().ops)
            .into_iter()
            .filter_map(|op| match op {
                Op::Copy { from, into, .. } => Some((from, into)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_sparse_heap_gives_its_live_texture_to_another_and_drops_its_kept_ones() {
        let Some(way) = std::env::var_os(PLAYED) else {
            ["", "1", "0"].into_iter().for_each(play);
            return play_as("", "0", APART);
        };
        crate::host::install_warp_or_say_why();
        crate::host::host().expect("a device");
        let mut m = Mips { slots: [QUARTER_OF_A_HEAP; 3].map(shown).into(), ..Default::default() };
        let full = heap_of(&m.slots[0]);
        assert!(m.slots.iter().all(|slot| heap_of(slot) == full));
        let first = shown(MORE_THAN_A_QUARTER);
        let sparse = heap_of(&first);
        assert_ne!(sparse, full);
        heap::drain(&[full]);
        m.slots.extend([SMALL; 2].map(shown));
        let kept = [first, shown(SMALL)];
        assert!(m.slots[3..].iter().chain(&kept).all(|slot| heap_of(slot) == sparse));
        heap::drain(&[]);
        landed(&m.slots);
        for (path, slot) in (0..).zip(&kept) {
            let (name, hosted) = (Name { path, index: 0, first: 0 }, texture_of(slot));
            assert!(m.store.enter(name, [0; 14], hosted));
            m.store.release_with(name, hosted, || hosted.bytes(), |_| {}, false);
        }
        let before: Vec<Arc<Hosted>> = m.slots.iter().map(|slot| texture_of(slot).clone()).collect();
        OPS.lock().unwrap().ops.clear();

        if way == APART {
            choose(&mut m).expect("a heap to empty").place().show(&mut m);
        } else {
            run(&mut m);
        }
        let same: Vec<bool> = m.slots.iter().zip(&before).map(|(slot, old)| Arc::ptr_eq(texture_of(slot), old)).collect();
        assert_eq!(same, [true, true, true, false, false]);
        assert!(m.slots.iter().all(|slot| heap_of(slot) == full));
        assert_eq!((m.store.kept.len(), m.store.kept_bytes), (0, 0));
        let copied: Vec<bool> = copies()
            .iter()
            .zip([3, 4])
            .map(|((from, into), slot)| Arc::ptr_eq(from, &before[slot]) && Arc::ptr_eq(into, texture_of(&m.slots[slot])))
            .collect();
        assert_eq!(copied, [true; 2]);
    }

    fn a_heap_to_empty() -> (Mips, usize, usize) {
        crate::host::install_warp_or_say_why();
        crate::host::host().expect("a device");
        let mut m = Mips { slots: [QUARTER_OF_A_HEAP; 3].map(shown).into(), ..Default::default() };
        let full = heap_of(&m.slots[0]);
        assert!(m.slots.iter().all(|slot| heap_of(slot) == full));
        let first = shown(MORE_THAN_A_QUARTER);
        let sparse = heap_of(&first);
        heap::drain(&[full]);
        m.slots.extend([SMALLEST; 4].map(shown));
        assert!(m.slots[3..].iter().all(|slot| heap_of(slot) == sparse) && sparse != full);
        heap::drain(&[]);
        landed(&m.slots);
        let (name, hosted) = (Name { path: 1, index: 0, first: 0 }, texture_of(&first));
        assert!(m.store.enter(name, [0; 14], hosted));
        m.store.release_with(name, hosted, || hosted.bytes(), |_| {}, false);
        OPS.lock().unwrap().ops.clear();
        (m, full, sparse)
    }

    #[test]
    fn a_texture_that_changed_while_its_new_place_was_made_stays_where_it_is() {
        if std::env::var_os(PLAYED).is_none() {
            return play_as("", "0", APART);
        }
        let (mut m, full, sparse) = a_heap_to_empty();
        let twice = Name { path: 7, index: 0, first: 0 };
        let hosted = texture_of(&m.slots[5]).clone();
        assert!(m.store.enter(twice, [0; 14], &hosted));
        m.slots[5].record.as_mut().unwrap().shown_name = Some(twice);
        let before: Vec<Arc<Hosted>> = m.slots.iter().map(|slot| texture_of(slot).clone()).collect();
        let placed = choose(&mut m).expect("a heap to empty").place();
        assert_eq!(placed.moves.iter().filter(|one| one.new.is_some()).count(), 4);
        assert!(m.slots.iter().zip(&before).all(|(slot, old)| Arc::ptr_eq(texture_of(slot), old)));
        assert!(copies().is_empty());

        m.slots[3].generation += 1;
        let other = shown(SMALLEST);
        landed(std::slice::from_ref(&other));
        m.slots[4].record.as_mut().unwrap().shown = other.record.unwrap().shown;
        assert!(m.store.find(twice, &[0; 14], 0).is_some());
        placed.show(&mut m);

        let same: Vec<bool> = m.slots.iter().zip(&before).map(|(slot, old)| Arc::ptr_eq(texture_of(slot), old)).collect();
        assert_eq!(same, [true, true, true, true, false, true, false]);
        assert_eq!([3, 5, 6].map(|slot| heap_of(&m.slots[slot])), [sparse, sparse, full]);
        let copied = copies();
        assert_eq!(copied.len(), 1);
        assert!(Arc::ptr_eq(&copied[0].0, &before[6]) && Arc::ptr_eq(&copied[0].1, texture_of(&m.slots[6])));
    }

    #[test]
    fn a_pass_past_its_slice_goes_on_at_the_next_image() {
        if std::env::var_os(PLAYED).is_none() {
            return play_as("", "1", APART);
        }
        let (mut m, full, _) = a_heap_to_empty();
        let mut left = 4;
        while left > 0 {
            choose(&mut m).expect("a heap to empty").place().show(&mut m);
            assert_eq!(copies().len(), 1, "one texture a pass, its slice being gone at the second");
            left -= 1;
            let frame = crate::submission::frame::current();
            assert_eq!(resume_due(frame + 1), left > 0);
            landed(&m.slots);
        }
        assert!(m.slots.iter().all(|slot| heap_of(slot) == full));
    }

    #[test]
    fn the_pass_keeps_the_lock_unless_asked() {
        assert_eq!([None, Some(""), Some("0"), Some(" 1 "), Some("on")].map(unlocked_of), [false, false, false, true, false]);
    }
}
