// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering, fence};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};

use coroq_game::hooks::{FrameHeapLayout, GuestFunction, HeapWriteEvents};
use coroq_hle::memory::fed_heap::image_heaps::in_card;
use coroq_hle::memory::fed_heap::{self, Event, JobStage, LateJob, frame_pages};
use coroq_hle::textures::mips::by_use;

static BUILD_TABLE: OnceLock<(HeapWriteEvents, usize)> = OnceLock::new();

static TRAMPOLINES: [AtomicUsize; 18] = [const { AtomicUsize::new(0) }; 18];
const ROW_WRITE_BACK: usize = 0;
const ROW_FLIP: usize = 1;
const ROW_LISTS_ENQUEUE: usize = 2;
const ROW_BATCH_ENQUEUE: usize = 3;
const ROW_KICK: usize = 4;
const ROW_ASYNC_KICK: usize = 5;
const ROW_PHASE_END: usize = 6;
const ROW_MATERIAL_CREATE: usize = 7;
const ROW_PARAM_SET: usize = 8;
const ROW_TEXTURE_SET: usize = 9;
const ROW_TEXTURES_REBUILD: usize = 10;
const ROW_MATERIAL_BIND: usize = 11;
const ROW_RECORD_REBUILD: usize = 12;
const ROW_DRAW_RECORD: usize = 13;
const ROW_BATCH_DISCARD: usize = 14;
const ROW_VIEW_FINISH: usize = 15;
const ROW_PARAM_COPY: usize = 16;
#[cfg(feature = "diagnostics")]
const ROW_HIT_RECORD: usize = 17;

unsafe fn fetch_trampoline<F: Copy>(row: usize) -> F {
    let at = TRAMPOLINES[row].load(Ordering::Acquire);
    unsafe { std::mem::transmute_copy(&at) }
}

unsafe fn read_guest<T: Copy>(address: usize) -> T {
    unsafe { (address as *const T).read_unaligned() }
}

unsafe fn read_guest_global<T: Copy>(address: usize) -> T {
    unsafe { (address as *const T).read_volatile() }
}

static ANOMALY_COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
const COUNT_CUT_WALKS: usize = 0;
const COUNT_STRAY_PAGES: usize = 1;
const COUNT_OLD_MARKS: usize = 2;
const COUNT_KICK_DROP: usize = 3;
const COUNT_PHASE_END_DROP: usize = 4;
const COUNT_ASYNC_KICK_BYTES: usize = 5;
const COUNT_CONTENDED_BINDS: usize = 6;
const COUNT_BLOCKED_BINDS: usize = 7;

fn count_anomaly(what: usize, n: u64) {
    ANOMALY_COUNTS[what].fetch_add(n, Ordering::Relaxed);
}

const FLIPS_BETWEEN_REPORTS: u64 = 300;
static FLIP_COUNT: AtomicU64 = AtomicU64::new(0);

const WALK_STEP_LIMIT: usize = 1 << 16;

struct TransientPool {
    base: usize,
    page: usize,
    marks: Box<[AtomicUsize]>,
}

impl TransientPool {
    fn mark_slot(&self, memory: usize) -> Option<&AtomicUsize> {
        let offset = memory.wrapping_sub(self.base);
        if offset % self.page != 0 {
            return None;
        }
        self.marks.get(offset / self.page)
    }
}

struct PageMarks {
    heaps: Mutex<[(usize, usize); 3]>,
    pool: OnceLock<TransientPool>,
}

static PAGE_MARKS: PageMarks = PageMarks { heaps: Mutex::new([(0, 0); 3]), pool: OnceLock::new() };

impl PageMarks {
    fn note_job_flush(&self, i: usize, base: usize, end: usize) {
        self.heaps.lock().unwrap_or_else(PoisonError::into_inner)[i] = (base, end);
    }

    fn take_job_end(&self, i: usize, base: usize) -> Option<usize> {
        let (of, end) = std::mem::take(&mut self.heaps.lock().unwrap_or_else(PoisonError::into_inner)[i]);
        (of == base && base != 0).then_some(end)
    }

    fn transient_pool(&self, t: &HeapWriteEvents, image: usize) -> Option<&TransientPool> {
        if let Some(pool) = self.pool.get() {
            return Some(pool);
        }
        let tp = &t.transient;
        let (base, page, count) = unsafe {
            (
                read_guest_global::<usize>(image + tp.pool_base),
                read_guest_global::<u32>(image + tp.page_size) as usize,
                read_guest_global::<u32>(image + tp.page_count) as usize,
            )
        };
        if base == 0 || page == 0 || count == 0 {
            return None;
        }
        let marks = (0..count).map(|_| AtomicUsize::new(0)).collect();
        let _ = self.pool.set(TransientPool { base, page, marks });
        self.pool.get()
    }
}

fn line_write_back_skipped(value: Option<&str>) -> bool {
    !value.is_some_and(|v| ["0", "off", "false", "no"].iter().any(|off| v.trim().eq_ignore_ascii_case(off)))
}

fn skips_line_write_back() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = line_write_back_skipped(std::env::var("COROQ_SKIP_TITLE_CLWB").ok().as_deref());
        tracing::info!(
            on,
            "heap events: the title's loop that writes the cache lines of a finished range back {} \
             (COROQ_SKIP_TITLE_CLWB)",
            if on { "is left out while its graphics heap is fed" } else { "runs after every range" }
        );
        on
    })
}

const fn write_back_answer(address: usize, len: usize) -> u64 {
    address.wrapping_add(len).wrapping_sub(1) as u64
}

extern "system" fn seal_write_back(address: usize, len: usize) -> u64 {
    let original: extern "system" fn(usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_WRITE_BACK) };
    if fed_heap::title_memory::stands() && skips_line_write_back() {
        return write_back_answer(address, len);
    }
    if !fed_heap::on() {
        return original(address, len);
    }
    let Some((t, image)) = BUILD_TABLE.get() else {
        return original(address, len);
    };
    let f = &t.frame_heaps;
    let of_job = unsafe { heap_of_job(f, *image, address) };
    if of_job {
        JOB_HEAPS.begun.fetch_add(1, Ordering::Relaxed);
    }
    unsafe { write_back(f, *image, &PAGE_MARKS, (address, len), fed_heap_written_back) };
    if of_job {
        JOB_HEAPS.done.fetch_add(1, Ordering::Relaxed);
    }
    if fed_heap::on() && (skips_line_write_back() || frame_pages::on_either_side(address)) {
        return write_back_answer(address, len);
    }
    original(address, len)
}

fn fed_heap_written_back(address: usize, len: usize) {
    fed_heap::written(address, len, Event::WriteBack);
}

unsafe fn write_back(
    f: &FrameHeapLayout,
    image: usize,
    marks: &PageMarks,
    (address, len): (usize, usize),
    send: impl FnOnce(usize, usize),
) {
    let closed = unsafe { heaps_closed(f, image) };
    fence(Ordering::Acquire);
    if len > 0 {
        send(address, len);
    }
    if !closed {
        return;
    }
    for (i, &heap) in f.written_back.iter().enumerate() {
        let base: usize = unsafe { read_guest_global(image + f.base + size_of::<u64>() * heap) };
        if base != 0 && base == address {
            marks.note_job_flush(i, base, address + len);
        }
    }
}

struct JobHeaps {
    begun: AtomicU64,
    done: AtomicU64,
    before_flip: [AtomicU64; 2],
}

static JOB_HEAPS: JobHeaps = JobHeaps::new();

impl JobHeaps {
    const fn new() -> JobHeaps {
        JobHeaps { begun: AtomicU64::new(0), done: AtomicU64::new(0), before_flip: [const { AtomicU64::new(0) }; 2] }
    }

    fn flipped(&self) {
        for (now, before) in [&self.begun, &self.done].into_iter().zip(&self.before_flip) {
            before.store(now.swap(0, Ordering::Relaxed), Ordering::Relaxed);
        }
    }

    fn stage(&self, next_frame_open: bool, heaps: u64) -> JobStage {
        let [begun, done] = if next_frame_open { self.before_flip.each_ref() } else { [&self.begun, &self.done] };
        match (begun.load(Ordering::Relaxed), done.load(Ordering::Relaxed)) {
            (0, _) => JobStage::NotBegun,
            (_, done) if done >= heaps => JobStage::HeapsDone,
            _ => JobStage::Midway,
        }
    }
}

unsafe fn heap_of_job(f: &FrameHeapLayout, image: usize, address: usize) -> bool {
    let base = |heap: usize| unsafe { read_guest_global::<usize>(image + f.base + size_of::<u64>() * heap) };
    address != 0 && unsafe { heaps_closed(f, image) } && f.written_back.iter().any(|&heap| base(heap) == address)
}

unsafe fn heaps_closed(f: &FrameHeapLayout, image: usize) -> bool {
    unsafe { read_guest_global::<u8>(image + f.open) == 0 }
}

unsafe fn job_ranges(f: &FrameHeapLayout, image: usize) -> [(usize, usize); 4] {
    unsafe {
        let [a, b, c] = f.written_back.map(|heap| {
            let at = image + size_of::<u64>() * heap;
            (read_guest_global(at + f.base), read_guest_global::<u64>(at + f.state) as u32 as usize)
        });
        [a, b, c, (read_guest_global(image + f.gpupool), read_guest_global(image + f.gpupool_size))]
    }
}

fn seal_for_late_job() -> Option<LateJob> {
    let (t, image) = BUILD_TABLE.get()?;
    let f = &t.frame_heaps;
    let next_frame_open = !unsafe { heaps_closed(f, *image) };
    let stage = JOB_HEAPS.stage(next_frame_open, f.written_back.len() as u64);
    for (address, len) in unsafe { job_ranges(f, *image) } {
        if address != 0 {
            fed_heap::written(address, len, Event::WriteBack);
        }
    }
    Some(LateJob { stage, next_frame_open })
}

extern "system" fn seal_on_flip() -> u64 {
    let original: extern "system" fn() -> u64 = unsafe { fetch_trampoline(ROW_FLIP) };
    coroq_hle::reflex::frame_built();
    coroq_hle::diag::frame_chain::built();
    super::update_lead::handed_over();
    if !fed_heap::on() && !fed_heap::title_memory::stands() {
        return original();
    }
    if let Some((t, image)) = BUILD_TABLE.get() {
        unsafe { seal_flip_gaps(t, *image) };
        JOB_HEAPS.flipped();
        let flips = FLIP_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
        if flips % FLIPS_BETWEEN_REPORTS == 0 {
            log_anomalies();
        }
    }
    let flipped = original();
    if let Some((t, image)) = BUILD_TABLE.get() {
        unsafe { pieces_given_next(&t.frame_heaps, *image) };
        fed_heap::image_heaps::taken(unsafe { pieces_filled_next(&t.frame_heaps, *image) });
    }
    flipped
}

static COUNTED_APART: AtomicBool = AtomicBool::new(false);

unsafe fn pieces_given_next(f: &FrameHeapLayout, image: usize) {
    if !COUNTED_APART.load(Ordering::Relaxed) {
        return;
    }
    unsafe { moved_to(f, image, |all, taken| in_card::next(image, all, taken)) };
}

unsafe fn moved_to(
    f: &FrameHeapLayout,
    image: usize,
    next: impl FnOnce((usize, usize), [(usize, usize); 2]) -> [usize; 2],
) {
    unsafe {
        let taken_at = |heap: usize| image + f.base + size_of::<u64>() * heap;
        let size = |heap: usize| read_guest_global::<u32>(image + f.sizes + size_of::<u32>() * heap) as usize;
        let row = |heap: usize| {
            let count = read_guest_global::<u32>(image + f.counts + size_of::<u32>() * heap) as usize;
            let first = image + f.buffers + f.buffer_stride * heap;
            (0..count.min(f.buffer_slots)).map(move |slot| first + size_of::<u64>() * slot)
        };
        let taken = f.in_card.map(|heap| (read_guest_global::<usize>(taken_at(heap)), size(heap)));
        let pieces = f.in_card.iter().flat_map(|&heap| {
            row(heap).map(move |at| (frame_pages::title_side(read_guest_global(at)), size(heap)))
        });
        let all = pieces.fold((usize::MAX, 0), |(from, to), (at, len)| (from.min(at), to.max(at + len)));
        if all.0 == 0 || taken.iter().any(|&(at, len)| at == 0 || len == 0) {
            return;
        }
        for ((heap, (was, _)), now) in f.in_card.into_iter().zip(taken).zip(next(all, taken)) {
            let shift = now.wrapping_sub(was);
            if shift != 0 {
                row(heap).chain([taken_at(heap)]).for_each(|at| {
                    let address: usize = read_guest_global(at);
                    (at as *mut usize).write_volatile(address.wrapping_add(shift));
                });
            }
        }
    }
}

unsafe fn pieces_filled_next(f: &FrameHeapLayout, image: usize) -> [(usize, usize); fed_heap::image_heaps::HEAPS] {
    f.written_back.map(|heap| unsafe {
        let base = read_guest_global(image + f.base + size_of::<u64>() * heap);
        (base, read_guest_global::<u32>(image + f.sizes + size_of::<u32>() * heap) as usize)
    })
}

unsafe fn seal_flip_gaps(t: &HeapWriteEvents, image: usize) {
    let f = &t.frame_heaps;
    for (i, &heap) in f.written_back.iter().enumerate() {
        let (base, state) = unsafe {
            (
                read_guest_global::<usize>(image + f.base + size_of::<u64>() * heap),
                read_guest_global::<u64>(image + f.state + size_of::<u64>() * heap),
            )
        };
        let start = PAGE_MARKS.take_job_end(i, base).unwrap_or(base);
        let end = base + (state as u32) as usize;
        if base != 0 && end > start {
            fed_heap::written(start, end - start, Event::Flip);
        }
    }
    let mut cards = Vec::with_capacity(f.cards.len() * f.buffer_slots);
    for &heap in &f.cards {
        unsafe {
            let count = (read_guest_global::<u32>(image + f.counts + size_of::<u32>() * heap) as usize).min(f.buffer_slots);
            let size = read_guest_global::<u32>(image + f.sizes + size_of::<u32>() * heap) as usize;
            for slot in 0..count {
                let buffer: usize = read_guest_global(image + f.buffers + f.buffer_stride * heap + size_of::<u64>() * slot);
                if buffer != 0 && size != 0 {
                    cards.push((buffer, buffer + size));
                }
            }
        }
    }
    fed_heap::cards_own(&cards);
    fed_heap::flipped();
}

fn log_anomalies() {
    let n = |i: usize| ANOMALY_COUNTS[i].load(Ordering::Relaxed);
    tracing::debug!(
        "heap events: since the start: page walks stopped at the pool's length {}, pages or cursors outside the \
         pool {}, marks of a page's earlier lifetime {}; bytes below the trimmed cursor at the nested enqueue: \
         kicks {}, ends of phase {}; transient bytes allocated inside an async kick {}; material binds ended while a \
         material setter ran {}, waiting for a setter of the bound material {}",
        n(COUNT_CUT_WALKS),
        n(COUNT_STRAY_PAGES),
        n(COUNT_OLD_MARKS),
        n(COUNT_KICK_DROP),
        n(COUNT_PHASE_END_DROP),
        n(COUNT_ASYNC_KICK_BYTES),
        n(COUNT_CONTENDED_BINDS),
        n(COUNT_BLOCKED_BINDS),
    );
}

unsafe fn visit_freed_pages(t: &HeapWriteEvents, image: usize, batch: usize, each: impl FnMut(Option<&TransientPool>, usize, usize)) {
    let tp = &t.transient;
    unsafe { visit_page_chains(t, image, batch, tp.entry_freed_at, tp.page_next_at, each) };
}

unsafe fn visit_page_chains(
    t: &HeapWriteEvents,
    image: usize,
    batch: usize,
    head_at: usize,
    next_at: usize,
    mut each: impl FnMut(Option<&TransientPool>, usize, usize),
) {
    let tp = &t.transient;
    let pool = PAGE_MARKS.transient_pool(t, image);
    let page = pool.map_or_else(|| unsafe { read_guest_global::<u32>(image + tp.page_size) } as usize, |p| p.page);
    if batch == 0 || page == 0 {
        return;
    }
    let most = pool.map_or(WALK_STEP_LIMIT, |p| p.marks.len());
    let (mut entries, mut pages) = (0, 0);
    unsafe {
        let mut entry: usize = read_guest(batch + tp.batch_entries_at);
        while entry != 0 {
            entries += 1;
            if entries > WALK_STEP_LIMIT {
                count_anomaly(COUNT_CUT_WALKS, 1);
                return;
            }
            let mut record: usize = read_guest(entry + head_at);
            while record != 0 {
                pages += 1;
                if pages > most {
                    count_anomaly(COUNT_CUT_WALKS, 1);
                    return;
                }
                each(pool, read_guest(record + tp.page_memory_at), page);
                record = read_guest(record + next_at);
            }
            entry = read_guest(entry + tp.entry_next_at);
        }
    }
}

unsafe fn seal_freed_pages(t: &HeapWriteEvents, image: usize, batch: usize) {
    unsafe { visit_freed_pages(t, image, batch, seal_released_page) };
}

#[derive(Clone, Copy, Default)]
struct HeldPages {
    kept: usize,
    left: Option<(usize, usize)>,
}

static KEPT_BY_CONTEXT: Mutex<BTreeMap<usize, (usize, usize)>> = Mutex::new(BTreeMap::new());

unsafe fn seal_enqueued_pages(t: &HeapWriteEvents, image: usize, batch: usize, held: HeldPages) {
    let tp = &t.transient;
    let mut freed = Vec::new();
    unsafe {
        visit_freed_pages(t, image, batch, |pool, memory, page| {
            freed.push(memory);
            seal_released_page(pool, memory, page);
        });
        visit_page_chains(t, image, batch, tp.entry_taken_at, tp.page_next_taken_at, |_, memory, page| {
            if memory != 0 && memory != held.kept && !freed.contains(&memory) {
                fed_heap::written(memory, page, Event::TransientRetired);
            }
        });
    }
    if let Some((memory, cursor)) = held.left
        && cursor > memory
        && let Some(mark) = PAGE_MARKS.transient_pool(t, image).and_then(|p| p.mark_slot(memory))
        && mark.load(Ordering::Acquire) == cursor
    {
        fed_heap::written(memory, cursor - memory, Event::TransientRetired);
    }
}

fn seal_released_page(pool: Option<&TransientPool>, memory: usize, page: usize) {
    if memory == 0 {
        count_anomaly(COUNT_STRAY_PAGES, 1);
        return;
    }
    let end = memory + page;
    let mark = match pool.and_then(|p| p.mark_slot(memory)) {
        Some(mark) => mark.swap(0, Ordering::AcqRel),
        None => {
            count_anomaly(COUNT_STRAY_PAGES, 1);
            0
        }
    };
    let top = match mark {
        0 => end,
        m if (memory..=end).contains(&m) => m,
        _ => {
            count_anomaly(COUNT_OLD_MARKS, 1);
            end
        }
    };
    if top > memory {
        fed_heap::written(memory, top - memory, Event::TransientRelease);
    }
}

#[derive(Clone, Copy)]
struct PageSnapshot {
    record: usize,
    memory: usize,
    cursor: usize,
    left: usize,
}

unsafe fn read_page_snapshot(t: &HeapWriteEvents, cmdbuf: usize) -> PageSnapshot {
    let tp = &t.transient;
    unsafe {
        let record: usize = read_guest(cmdbuf + tp.page_at);
        PageSnapshot {
            record,
            memory: if record == 0 { 0 } else { read_guest(record + tp.page_memory_at) },
            cursor: read_guest(cmdbuf + tp.cursor_at),
            left: read_guest::<u32>(cmdbuf + tp.left_at) as usize,
        }
    }
}

fn trim_cursor(t: &HeapWriteEvents, state: PageSnapshot) -> usize {
    state.cursor - (state.cursor % t.transient.trim).min(state.left)
}

unsafe fn seal_kept_page(t: &HeapWriteEvents, image: usize, cmdbuf: usize) -> Option<PageSnapshot> {
    let state = unsafe { read_page_snapshot(t, cmdbuf) };
    if state.record == 0 {
        return None;
    }
    let pool = PAGE_MARKS.transient_pool(t, image)?;
    let end = state.memory + pool.page;
    if state.memory == 0 || !(state.memory..=end).contains(&state.cursor) {
        count_anomaly(COUNT_STRAY_PAGES, 1);
        return None;
    }
    let previous = match pool.mark_slot(state.memory) {
        Some(mark) => mark.swap(state.cursor, Ordering::AcqRel),
        None => {
            count_anomaly(COUNT_STRAY_PAGES, 1);
            0
        }
    };
    let top = match previous {
        0 => end,
        m if (state.cursor..=end).contains(&m) => m,
        _ => {
            count_anomaly(COUNT_OLD_MARKS, 1);
            end
        }
    };
    if top > state.cursor {
        fed_heap::written(state.cursor, top - state.cursor, Event::TransientKick);
    }
    Some(state)
}

#[derive(Clone, Copy)]
struct PendingKick {
    cmdbuf: usize,
    entry: PageSnapshot,
    below_trim: usize,
}

thread_local! {
    static PENDING_KICK: Cell<Option<PendingKick>> = const { Cell::new(None) };
}

struct PendingKickGuard(Option<PendingKick>);

impl PendingKickGuard {
    fn new(keeping: PendingKick) -> Self {
        PendingKickGuard(PENDING_KICK.replace(Some(keeping)))
    }
}

impl Drop for PendingKickGuard {
    fn drop(&mut self) {
        PENDING_KICK.set(self.0);
    }
}

unsafe fn note_pending_kick(t: &HeapWriteEvents, cmdbuf: usize, below_trim: usize) -> PendingKickGuard {
    PendingKickGuard::new(PendingKick { cmdbuf, entry: unsafe { read_page_snapshot(t, cmdbuf) }, below_trim })
}

unsafe fn seal_kept_at_enqueue(t: &HeapWriteEvents, image: usize, keeping: PendingKick) -> HeldPages {
    let now = unsafe { seal_kept_page(t, image, keeping.cmdbuf) };
    let mut last = KEPT_BY_CONTEXT.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(now) = now else {
        last.remove(&keeping.cmdbuf);
        return HeldPages::default();
    };
    let before = last.insert(keeping.cmdbuf, (now.memory, now.cursor));
    drop(last);
    if now.record == keeping.entry.record {
        let expected = trim_cursor(t, keeping.entry);
        if now.cursor < expected {
            count_anomaly(keeping.below_trim, (expected - now.cursor) as u64);
        }
    }
    HeldPages { kept: now.memory, left: before.filter(|b| b.0 != now.memory) }
}

fn pages_in_card_let_go(batch: usize) -> bool {
    if !frame_pages::handed_over() {
        return false;
    }
    if let Some((t, image)) = BUILD_TABLE.get() {
        if frame_pages::repaired()
            && let Some(keeping) = PENDING_KICK.get()
        {
            let state = unsafe { read_page_snapshot(t, keeping.cmdbuf) };
            if state.memory != 0 {
                frame_pages::kept(state.memory, unsafe { read_guest_global::<u32>(image + t.transient.page_size) } as usize);
            }
        }
        if frame_pages::looks_at_this_batch() {
            unsafe { visit_freed_pages(t, *image, batch, |_, memory, page| frame_pages::released(memory, page)) };
        }
    }
    true
}

fn kicks_are_not_noted() -> bool {
    !fed_heap::on() || frame_pages::handed_over() && !frame_pages::repaired()
}

extern "system" fn seal_lists_enqueue(batch: usize, b: usize, c: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_LISTS_ENQUEUE) };
    if !fed_heap::on() || pages_in_card_let_go(batch) {
        return original(batch, b, c);
    }
    if let Some((t, image)) = BUILD_TABLE.get() {
        let held = PENDING_KICK.take().map_or_else(HeldPages::default, |keeping| unsafe { seal_kept_at_enqueue(t, *image, keeping) });
        unsafe { seal_enqueued_pages(t, *image, batch, held) };
    }
    original(batch, b, c)
}

extern "system" fn seal_batch_enqueue(queue: usize, batch: usize, c: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_BATCH_ENQUEUE) };
    if !fed_heap::on() || pages_in_card_let_go(batch) {
        return original(queue, batch, c);
    }
    if let Some((t, image)) = BUILD_TABLE.get() {
        unsafe { seal_freed_pages(t, *image, batch) };
    }
    original(queue, batch, c)
}

extern "system" fn unmark_discarded_batch(queue: usize, batch: usize) -> u64 {
    let original: extern "system" fn(usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_BATCH_DISCARD) };
    if !fed_heap::on() || frame_pages::handed_over() {
        return original(queue, batch);
    }
    if let Some((t, image)) = BUILD_TABLE.get() {
        unsafe {
            visit_freed_pages(t, *image, batch, |pool, memory, _| {
                if let Some(mark) = pool.and_then(|p| p.mark_slot(memory)) {
                    mark.store(0, Ordering::Release);
                }
            })
        };
    }
    original(queue, batch)
}

extern "system" fn note_kick(cmdbuf: usize, token: usize, ctx: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_KICK) };
    if kicks_are_not_noted() {
        return original(cmdbuf, token, ctx);
    }
    let _note = BUILD_TABLE.get().map(|(t, _)| unsafe { note_pending_kick(t, cmdbuf, COUNT_KICK_DROP) });
    original(cmdbuf, token, ctx)
}

extern "system" fn note_phase_end(ctx: usize) -> u64 {
    let original: extern "system" fn(usize) -> u64 = unsafe { fetch_trampoline(ROW_PHASE_END) };
    if kicks_are_not_noted() {
        return original(ctx);
    }
    let _note = BUILD_TABLE.get().and_then(|(t, _)| {
        let tp = &t.transient;
        unsafe {
            (read_guest::<u8>(ctx + tp.submit_flag_at) == tp.submit_flag)
                .then(|| note_pending_kick(t, ctx + tp.context_cmdbuf_at, COUNT_PHASE_END_DROP))
        }
    });
    original(ctx)
}

extern "system" fn seal_async_kick(cmdbuf: usize, token: usize, cctx: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_ASYNC_KICK) };
    if !fed_heap::on() || frame_pages::handed_over() {
        return original(cmdbuf, token, cctx);
    }
    let Some((t, image)) = BUILD_TABLE.get() else {
        return original(cmdbuf, token, cctx);
    };
    let entry = unsafe { seal_kept_page(t, *image, cmdbuf) };
    let result = original(cmdbuf, token, cctx);
    if let Some(entry) = entry {
        let now = unsafe { read_page_snapshot(t, cmdbuf) };
        let expected = trim_cursor(t, entry);
        if now.record == entry.record && now.cursor < expected {
            fed_heap::written(now.cursor, entry.cursor - now.cursor, Event::TransientKick);
            if let Some(mark) = PAGE_MARKS.transient_pool(t, *image).and_then(|p| p.mark_slot(entry.memory)) {
                mark.store(now.cursor, Ordering::Release);
            }
            count_anomaly(COUNT_ASYNC_KICK_BYTES, (expected - now.cursor) as u64);
        }
    }
    result
}

struct MaterialInstances {
    shader: usize,
    handles: usize,
    blocks: usize,
    slots: usize,
}

unsafe fn read_material_instances(t: &HeapWriteEvents, material: usize) -> Option<MaterialInstances> {
    let m = &t.materials;
    if material == 0 {
        return None;
    }
    unsafe {
        let p: usize = read_guest(material);
        if p == 0 {
            return None;
        }
        let shader: usize = read_guest(p);
        if shader == 0 {
            return None;
        }
        Some(MaterialInstances {
            shader,
            handles: read_guest(material + m.handles_at),
            blocks: usize::from(read_guest::<u8>(shader + m.block_count_at)),
            slots: usize::from(read_guest::<u8>(p + m.table_slots_at)),
        })
    }
}

fn locate_handle(t: &HeapWriteEvents, of: &MaterialInstances, i: usize) -> usize {
    of.handles + t.materials.handle * i
}

unsafe fn read_stamp(t: &HeapWriteEvents, of: &MaterialInstances, i: usize) -> u64 {
    unsafe { read_guest(locate_handle(t, of, i) + t.materials.stamp_at) }
}

unsafe fn seal_block(t: &HeapWriteEvents, of: &MaterialInstances, k: usize) {
    if k >= of.blocks {
        return;
    }
    unsafe {
        let sizes: usize = read_guest(of.shader + t.materials.block_sizes_at);
        if sizes == 0 {
            return;
        }
        let size = usize::from(read_guest::<u16>(sizes + size_of::<u16>() * k));
        let ptr: usize = read_guest(locate_handle(t, of, k));
        if ptr != 0 && size != 0 {
            fed_heap::written(ptr, size, Event::Material);
        }
    }
}

unsafe fn seal_index_table(t: &HeapWriteEvents, of: &MaterialInstances) {
    if of.slots == 0 {
        return;
    }
    let ptr: usize = unsafe { read_guest(locate_handle(t, of, of.blocks)) };
    if ptr != 0 {
        fed_heap::written(ptr, t.materials.table_slot * of.slots, Event::Material);
    }
}

unsafe fn read_texture_list(t: &HeapWriteEvents, image: usize, of: &MaterialInstances) -> Option<by_use::List> {
    if of.slots == 0 {
        return None;
    }
    let at: usize = unsafe { read_guest(locate_handle(t, of, of.blocks)) };
    let views = unsafe { read_guest_global(image + t.materials.view_index_base) };
    (at != 0).then_some(by_use::List { at, slots: of.slots, views })
}

struct RunningSetters {
    materials: Mutex<Vec<usize>>,
    done: Condvar,
}

static RUNNING_SETTERS: RunningSetters = RunningSetters { materials: Mutex::new(Vec::new()), done: Condvar::new() };

static SETTER_COUNT: AtomicUsize = AtomicUsize::new(0);

struct SetterGuard(usize);

impl SetterGuard {
    fn new(material: usize) -> Self {
        let mut materials = RUNNING_SETTERS.materials.lock().unwrap_or_else(PoisonError::into_inner);
        materials.push(material);
        SETTER_COUNT.fetch_add(1, Ordering::SeqCst);
        SetterGuard(material)
    }
}

impl Drop for SetterGuard {
    fn drop(&mut self) {
        let mut materials = RUNNING_SETTERS.materials.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = materials.iter().position(|&m| m == self.0) {
            materials.swap_remove(i);
        }
        SETTER_COUNT.fetch_sub(1, Ordering::SeqCst);
        drop(materials);
        RUNNING_SETTERS.done.notify_all();
    }
}

fn wait_for_setters(material: usize) {
    count_anomaly(COUNT_CONTENDED_BINDS, 1);
    let mut materials = RUNNING_SETTERS.materials.lock().unwrap_or_else(PoisonError::into_inner);
    if !materials.contains(&material) {
        return;
    }
    count_anomaly(COUNT_BLOCKED_BINDS, 1);
    while materials.contains(&material) {
        materials = RUNNING_SETTERS.done.wait(materials).unwrap_or_else(PoisonError::into_inner);
    }
}

fn seal_material(material: usize, blocks: bool, table: bool) {
    let Some((t, image)) = BUILD_TABLE.get() else {
        return;
    };
    unsafe {
        let Some(of) = read_material_instances(t, material).filter(|of| of.handles != 0) else {
            return;
        };
        if blocks {
            for k in 0..of.blocks {
                seal_block(t, &of, k);
            }
        }
        if table {
            seal_index_table(t, &of);
            if by_use::on()
                && let Some(list) = read_texture_list(t, *image, &of)
            {
                by_use::list_made(list);
            }
        }
    }
}

extern "system" fn seal_created_material(material: usize) -> u64 {
    let original: extern "system" fn(usize) -> u64 = unsafe { fetch_trampoline(ROW_MATERIAL_CREATE) };
    if !fed_heap::on() {
        return original(material);
    }
    let result = original(material);
    seal_material(material, true, true);
    result
}

extern "system" fn seal_set_param(material: usize, param: usize, source: usize, size: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_PARAM_SET) };
    if !fed_heap::on() {
        return original(material, param, source, size);
    }
    let _setting = SetterGuard::new(material);
    let result = original(material, param, source, size);
    let param = param & 0xff;
    if param != 0
        && let Some((t, _)) = BUILD_TABLE.get()
    {
        let m = &t.materials;
        unsafe {
            if let Some(of) = read_material_instances(t, material).filter(|of| of.handles != 0) {
                let params: usize = read_guest(of.shader + m.params_at);
                if params != 0 {
                    let k = read_guest::<u16>(params + m.param_stride * (param - 1) + m.param_block_at);
                    seal_block(t, &of, usize::from(k));
                }
            }
        }
    }
    result
}

extern "system" fn seal_copied_param(material: usize, param: usize, source: usize, source_param: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_PARAM_COPY) };
    if !fed_heap::on() {
        return original(material, param, source, source_param);
    }
    let result = original(material, param, source, source_param);
    let param = param & 0xff;
    if param != 0
        && let Some((t, _)) = BUILD_TABLE.get()
    {
        let m = &t.materials;
        unsafe {
            if let Some(of) = read_material_instances(t, material).filter(|of| of.handles != 0) {
                let params: usize = read_guest(of.shader + m.params_at);
                if params != 0 {
                    let record = params + m.param_stride * (param - 1);
                    if read_guest::<u8>(record + m.param_kind_at) == m.param_constant {
                        seal_block(t, &of, usize::from(read_guest::<u16>(record + m.param_block_at)));
                    }
                }
            }
        }
    }
    result
}

extern "system" fn seal_set_texture_index(material: usize, slot: usize) -> u64 {
    let original: extern "system" fn(usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_TEXTURE_SET) };
    if !fed_heap::on() {
        return original(material, slot);
    }
    let setting = SetterGuard::new(material);
    let result = original(material, slot);
    seal_material(material, false, true);
    drop(setting);
    result
}

extern "system" fn seal_rebuilt_texture_indices(material: usize) -> u64 {
    let original: extern "system" fn(usize) -> u64 = unsafe { fetch_trampoline(ROW_TEXTURES_REBUILD) };
    if !fed_heap::on() {
        return original(material);
    }
    let setting = SetterGuard::new(material);
    let result = original(material);
    seal_material(material, false, true);
    drop(setting);
    result
}

extern "system" fn seal_before_bind(material: usize, ctx: usize, descriptor: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_MATERIAL_BIND) };
    if !fed_heap::on() || descriptor == 0 {
        return original(material, ctx, descriptor);
    }
    if let Some((t, image)) = BUILD_TABLE.get() {
        let m = &t.materials;
        unsafe {
            if let Some(of) = read_material_instances(t, material).filter(|of| of.handles != 0) {
                let root: u8 = read_guest(descriptor + m.bind_root_at);
                let view: u8 = read_guest(descriptor + m.bind_view_at);
                if (root != m.no_root_constant || view != 0) && of.slots != 0 {
                    #[cfg(feature = "diagnostics")]
                    count_table_slots(coroq_hle::diag::table_slots::TABLE_AT_DRAW_BIND, material, &of);
                    if read_stamp(t, &of, of.blocks) == 0 {
                        seal_index_table(t, &of);
                    }
                    if by_use::on()
                        && let Some(list) = read_texture_list(t, *image, &of)
                    {
                        by_use::list_drawn(list);
                    }
                }
                let textures = usize::from(read_guest::<u8>(descriptor + m.bind_textures_at));
                let blocks_at = descriptor + m.bind_textures_at + 1 + textures;
                let named = usize::from(read_guest::<u8>(blocks_at));
                for j in 0..named {
                    let k = usize::from(read_guest::<u8>(blocks_at + 1 + j));
                    if k < of.blocks && read_stamp(t, &of, k) == 0 {
                        seal_block(t, &of, k);
                    }
                }
            }
        }
    }
    let result = original(material, ctx, descriptor);
    fence(Ordering::SeqCst);
    if SETTER_COUNT.load(Ordering::Relaxed) != 0 {
        wait_for_setters(material);
    }
    result
}

#[cfg(feature = "diagnostics")]
unsafe fn count_table_slots(place: usize, material: usize, of: &MaterialInstances) {
    let Some((t, image)) = BUILD_TABLE.get() else {
        return;
    };
    if of.slots == 0 {
        return;
    }
    unsafe {
        let ptr: usize = read_guest(locate_handle(t, of, of.blocks));
        if ptr == 0 {
            return;
        }
        let base: u64 = read_guest_global(image + t.materials.view_index_base);
        let mut slots = [0u32; 256];
        for (i, slot) in slots[..of.slots].iter_mut().enumerate() {
            *slot = read_guest(ptr + t.materials.table_slot * i);
        }
        coroq_hle::diag::table_slots::table(place, material, ptr, base, &slots[..of.slots]);
    }
}

#[cfg(feature = "diagnostics")]
extern "system" fn count_hit_record_slots(geometry: usize, record: usize, a3: usize, a4: usize, a5: usize, a6: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize, usize, usize, usize) -> u64 = unsafe { fetch_trampoline(ROW_HIT_RECORD) };
    let result = original(geometry, record, a3, a4, a5, a6);
    if let Some((t, _)) = BUILD_TABLE.get()
        && geometry != 0
        && record != 0
    {
        unsafe {
            if read_guest::<u32>(record + t.hit_table_at) != 0 {
                let material: usize = read_guest(geometry);
                if let Some(of) = read_material_instances(t, material).filter(|of| of.handles != 0) {
                    count_table_slots(coroq_hle::diag::table_slots::TABLE_AT_HIT_RECORD, material, &of);
                }
            }
        }
    }
    result
}

extern "system" fn seal_rebuilt_record(set: usize) -> u64 {
    let original: extern "system" fn(usize) -> u64 = unsafe { fetch_trampoline(ROW_RECORD_REBUILD) };
    if !fed_heap::on() {
        return original(set);
    }
    let Some((t, image)) = BUILD_TABLE.get() else {
        return original(set);
    };
    let r = &t.record_pool;
    let writes = set != 0 && unsafe { read_guest::<i64>(set + r.rebuild_at) } < 0;
    let result = original(set);
    if writes {
        unsafe {
            let pool: usize = read_guest_global(image + r.pool);
            if pool != 0 {
                let records: usize = read_guest(pool + r.records_at);
                let stride = read_guest::<u32>(pool + r.stride_at) as usize;
                let index = (result & r.index_mask) as usize;
                if records != 0 {
                    fed_heap::written(records + index * stride, r.record, Event::RecordPool);
                }
            }
        }
    }
    result
}

extern "system" fn seal_draw_record(item: usize, model: usize, a: u64, b: u64, e: u64) -> u64 {
    let original: extern "system" fn(usize, usize, u64, u64, u64) -> u64 = unsafe { fetch_trampoline(ROW_DRAW_RECORD) };
    if !fed_heap::on() {
        return original(item, model, a, b, e);
    }
    let result = original(item, model, a, b, e);
    if item != 0
        && let Some((t, _)) = BUILD_TABLE.get()
    {
        let record: usize = unsafe { read_guest(item + t.draw_record_at) };
        if record != 0 {
            fed_heap::written(record, t.draw_record, Event::WriteBack);
        }
    }
    result
}

unsafe fn find_view_item(t: &HeapWriteEvents, entity: usize, view: u32) -> usize {
    let v = &t.view_items;
    unsafe {
        let count = (read_guest::<u32>(entity + v.item_count_at) as usize).min(v.items_most);
        for i in 0..count {
            let item: usize = read_guest(entity + v.items_at + size_of::<u64>() * i);
            if item == 0 {
                continue;
            }
            let key: u32 = read_guest(item + v.item_key_at);
            if key >> v.view_shift == view && (key >> v.sub_shift) & v.sub_mask == 0 {
                return item;
            }
        }
    }
    0
}

extern "system" fn seal_instance_lists(vis: usize) -> u64 {
    let original: extern "system" fn(usize) -> u64 = unsafe { fetch_trampoline(ROW_VIEW_FINISH) };
    if !fed_heap::on() {
        return original(vis);
    }
    let result = original(vis);
    let Some((t, image)) = BUILD_TABLE.get() else {
        return result;
    };
    if vis == 0 {
        return result;
    }
    let v = &t.view_items;
    unsafe {
        let view = read_guest::<i32>(vis + v.view_at);
        if view < 0 {
            return result;
        }
        let list = image + v.lists + v.list_stride * view as usize;
        let count = read_guest_global::<u32>(list + v.count_at) as usize;
        let entries: usize = read_guest_global(list + v.entries_at);
        if entries == 0 {
            return result;
        }
        let (mut last, mut told) = (0, 0);
        for i in 0..count.min(WALK_STEP_LIMIT) {
            let entity: usize = read_guest(entries + v.entry * i + v.entry_entity_at);
            if entity == 0 || entity == last || read_guest::<u8>(entity + v.skip_at) & v.skip_bit != 0 {
                continue;
            }
            last = entity;
            let item = find_view_item(t, entity, view as u32);
            if item == 0 || item == told {
                continue;
            }
            told = item;
            let record: usize = read_guest(item + t.draw_record_at);
            if record == 0 {
                continue;
            }
            let bytes = read_guest::<u32>(record + v.record_count_at) as usize * v.list_entry;
            for lod in 0..v.lods {
                let lod_list: usize = read_guest(item + v.lod_lists_at + size_of::<u64>() * lod);
                if lod_list != 0 && bytes != 0 {
                    fed_heap::written(lod_list, bytes, Event::InstanceLists);
                }
            }
        }
        if count > WALK_STEP_LIMIT {
            count_anomaly(COUNT_CUT_WALKS, 1);
        }
    }
    result
}

fn image_heaps_in_card(e: &HeapWriteEvents, base: usize) {
    if !in_card::wanted() {
        return;
    }
    match unsafe { super::counted_draws::install(base + e.args_heap, base + e.frame_heaps.state) } {
        Ok(()) => {
            super::instance_masks::install(base);
            COUNTED_APART.store(true, Ordering::Relaxed);
        }
        Err(e) => tracing::warn!("the heaps the title fills for each image stay in its own memory: {e}"),
    }
}

pub fn heap_events(blake3_hex: &str, base: usize) {
    let Some(events) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.heap_events) else {
        tracing::warn!("hook: none for this build (heap events); the graphics heap is not fed");
        return;
    };
    match unsafe { super::view_probe::install(base + events.view_probe) } {
        Ok(()) => tracing::info!("view finish: bounded instance lookup installed"),
        Err(e) => tracing::warn!("view finish: instance lookup remains unbounded: {e}"),
    }
    let _ = BUILD_TABLE.set((events, base));
    let e = &events;
    let detours: [(&str, &GuestFunction, usize, usize); 17] = [
        ("frame_gpuqueue_enqueue_lists", &e.enqueue_lists, seal_lists_enqueue as *const () as usize, ROW_LISTS_ENQUEUE),
        ("frame_gpuqueue_enqueue_batch", &e.enqueue_batch, seal_batch_enqueue as *const () as usize, ROW_BATCH_ENQUEUE),
        (
            "frame_gpuqueue_discard_batch_items_q",
            &e.discard_batch,
            unmark_discarded_batch as *const () as usize,
            ROW_BATCH_DISCARD,
        ),
        ("gctx_kick_q", &e.kick, note_kick as *const () as usize, ROW_KICK),
        ("gctx_end_phase_submit", &e.end_phase_submit, note_phase_end as *const () as usize, ROW_PHASE_END),
        ("cctx_kick_async_q", &e.kick_async, seal_async_kick as *const () as usize, ROW_ASYNC_KICK),
        ("frameheap_flip", &e.flip, seal_on_flip as *const () as usize, ROW_FLIP),
        ("xmem_cache_writeback_range", &e.writeback, seal_write_back as *const () as usize, ROW_WRITE_BACK),
        ("gbuf_material_cb_instances_create_q", &e.material_create, seal_created_material as *const () as usize, ROW_MATERIAL_CREATE),
        ("gbuf_material_set_cb_param_q", &e.material_set_param, seal_set_param as *const () as usize, ROW_PARAM_SET),
        (
            "gbuf_material_copy_param_q",
            &e.material_copy_param,
            seal_copied_param as *const () as usize,
            ROW_PARAM_COPY,
        ),
        (
            "gbuf_material_set_texture_index_q",
            &e.material_set_texture,
            seal_set_texture_index as *const () as usize,
            ROW_TEXTURE_SET,
        ),
        (
            "gbuf_material_rebuild_texture_indices_q",
            &e.material_rebuild_textures,
            seal_rebuilt_texture_indices as *const () as usize,
            ROW_TEXTURES_REBUILD,
        ),
        ("gbuf_material_bind_instances_q", &e.material_bind, seal_before_bind as *const () as usize, ROW_MATERIAL_BIND),
        ("gpupool_record48_rebuild_q", &e.record_rebuild, seal_rebuilt_record as *const () as usize, ROW_RECORD_REBUILD),
        ("drawpacket_build", &e.drawpacket_build, seal_draw_record as *const () as usize, ROW_DRAW_RECORD),
        ("frameheap_view_finish_fill_items", &e.view_finish, seal_instance_lists as *const () as usize, ROW_VIEW_FINISH),
    ];
    for (name, f, hook, row) in detours {
        match unsafe { coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, hook, &TRAMPOLINES[row]) } {
            Ok(()) => tracing::debug!("hook: {name} at title+{:#x} (heap events)", f.rva),
            Err(e) => {
                tracing::warn!(
                    "hook: {name} at title+{:#x} not placed: {e}; the hooks after it are not placed and the \
                     graphics heap is not fed (heap events)",
                    f.rva
                );
                return;
            }
        }
    }
    #[cfg(feature = "diagnostics")]
    {
        let f = &e.hit_record;
        match unsafe {
            coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, count_hit_record_slots as *const () as usize, &TRAMPOLINES[ROW_HIT_RECORD])
        } {
            Ok(()) => tracing::debug!("hook: the hit records' builder at title+{:#x} (material tables' slots)", f.rva),
            Err(e) => tracing::debug!("hook: the hit records' builder at title+{:#x} not placed: {e}", f.rva),
        }
    }
    let records = &e.hit_records;
    by_use::hit_records_are_at(by_use::HitRecords {
        first: base + records.first,
        count: base + records.count,
        lists: base + records.lists,
        record: records.record,
        list_at: e.hit_table_at,
        textures_at: records.textures_at,
    });
    if super::frame_pages::install(&e.transient, base) {
        super::lasting_pools::install(&e.lasting, &e.frame_heaps, base);
        image_heaps_in_card(e, base);
    } else if in_card::wanted() {
        tracing::warn!(
            "the heaps the title fills for each image stay in its own memory: it would not know its places in them from their \
             addresses in the card"
        );
    }
    fed_heap::set_late_seal(seal_for_late_job);
    skips_line_write_back();
    fed_heap::hooked();
    tracing::debug!("hook: heap events: all 17 hooks in; the title's statements that a range of the graphics heap is written are heard");
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    const LAYOUT: FrameHeapLayout = FrameHeapLayout {
        base: 0,
        state: 48,
        buffers: 0,
        buffer_stride: 0,
        buffer_slots: 0,
        sizes: 0,
        counts: 0,
        written_back: [1, 2, 3],
        in_card: [1, 2],
        cards: [4],
        gpupool: 96,
        gpupool_size: 104,
        open: 114,
    };

    fn events() -> HeapWriteEvents {
        coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.heap_events).expect("the build's hooks")
    }

    #[test]
    fn a_materials_texture_list_stands_after_its_blocks() {
        let mut t = events();
        t.materials.view_index_base = 8;
        let m = &t.materials;
        let image = [0u64, 0x3198_0000];
        let list = [0x141u32, 0x27, 0x9000];
        let handles = [[0x1000u64, 1], [0x2000, 1], [list.as_ptr() as u64, 0]];
        let shader = [2u8; 16];
        let mut of_shader = vec![0u8; m.table_slots_at + 1];
        of_shader[..8].copy_from_slice(&(shader.as_ptr() as u64).to_le_bytes());
        of_shader[m.table_slots_at] = list.len() as u8;
        let mut material = vec![0u8; m.handles_at + 8];
        material[..8].copy_from_slice(&(of_shader.as_ptr() as u64).to_le_bytes());
        material[m.handles_at..].copy_from_slice(&(handles.as_ptr() as u64).to_le_bytes());
        let read = |of_shader: &[u8]| unsafe {
            assert_eq!(read_guest::<usize>(material.as_ptr() as usize), of_shader.as_ptr() as usize);
            let of = read_material_instances(&t, material.as_ptr() as usize).expect("a material");
            read_texture_list(&t, image.as_ptr() as usize, &of).map(|list| (list.at, list.slots, list.views))
        };
        assert_eq!(read(&of_shader), Some((list.as_ptr() as usize, 3, 0x3198_0000)));
        of_shader[m.table_slots_at] = 0;
        assert_eq!(read(&of_shader), None, "a material without a texture");
    }

    #[test]
    fn the_rays_records_stand_where_the_title_writes_them() {
        let records = events().hit_records;
        title_image::assert_aims(&[
            (records.first, 0x16E_F936, 0),
            (records.count, 0x16E_F93D, 0),
            (records.lists, 0x4DA_8E16, 0),
        ]);
        title_image::assert_holds(0x16E_F92F, &[0x48, 0x6B, 0xC0, records.record as u8]);
    }

    #[test]
    fn a_late_jobs_ranges_are_its_heaps_up_to_their_bottom_cursor_and_the_whole_pool() {
        let mut image = [0u64; 15];
        for heap in 0..6 {
            image[heap] = 0x10_0000 * (heap as u64 + 1);
            image[6 + heap] = 0x7_0000_0000 | 0x100 * heap as u64;
        }
        (image[12], image[13]) = (0x900_0000, 0x40_0000);
        let ranges = unsafe { job_ranges(&LAYOUT, image.as_ptr() as usize) };
        assert_eq!(ranges, [(0x20_0000, 0x100), (0x30_0000, 0x200), (0x40_0000, 0x300), (0x900_0000, 0x40_0000)]);
    }

    #[test]
    fn the_pieces_filled_next_are_those_the_titles_table_gives_whole() {
        let mut image = [0u64; 17];
        (image[1], image[2], image[3]) = (0x20_0000, 0x30_0000, 0x40_0000);
        (image[15], image[16]) = (0x200 << 32 | 0x100, 0x400 << 32 | 0x300);
        let layout = FrameHeapLayout { sizes: 120, ..LAYOUT };
        let pieces = unsafe { pieces_filled_next(&layout, image.as_ptr() as usize) };
        assert_eq!(pieces, [(0x20_0000, 0x200), (0x30_0000, 0x300), (0x40_0000, 0x400)]);
    }

    #[test]
    fn the_pieces_of_two_heaps_move_together_and_nothing_else_does() {
        const CARD: usize = 0x1F4_5678_0000;
        const ROWS: usize = 8;
        let layout = FrameHeapLayout { buffers: 64, buffer_stride: 24, buffer_slots: 3, sizes: 240, counts: 264, ..LAYOUT };
        let mut image = [0u64; 40];
        (image[0], image[1], image[2], image[3], image[4]) = (0x10_0000, 0x22_0000, 0x40_0000, 0x50_0000, 0x60_0000);
        let rows = [[0; 3], [0x20_0000, 0x22_0000, 0], [0x40_0000, 0x41_0000, 0x42_0000], [0x50_0000, 0x51_0000, 0x52_0000]];
        rows.as_flattened().iter().zip(&mut image[ROWS..]).for_each(|(&at, word)| *word = at);
        (image[30], image[31]) = (0x2_0000 << 32, 0x1_0000 << 32 | 0x1_0000);
        (image[33], image[34]) = (2 << 32, 3 << 32 | 3);
        let before = image;
        let at = |image: &mut [u64; 40]| image.as_mut_ptr() as usize;
        let taken = [(0x22_0000, 0x2_0000), (0x40_0000, 0x1_0000)];
        let seen = |all, taken_now, to: [usize; 2]| {
            assert_eq!((all, taken_now), ((0x20_0000, 0x43_0000), taken));
            to
        };
        unsafe { moved_to(&layout, at(&mut image), |all, now| seen(all, now, now.map(|(at, _)| at))) };
        assert_eq!(image, before, "each stays where it is");
        unsafe { moved_to(&layout, at(&mut image), |all, now| seen(all, now, [now[0].0 + CARD, now[1].0])) };
        let mut expected = before;
        for word in [1, ROWS + 3, ROWS + 4] {
            expected[word] += CARD as u64;
        }
        assert_eq!(image, expected, "the first heap alone");
        let back = |_: (usize, usize), now: [(usize, usize); 2]| [now[0].0 - CARD, now[1].0 + CARD];
        unsafe { moved_to(&layout, at(&mut image), back) };
        let mut expected = before;
        for word in [2, ROWS + 6, ROWS + 7, ROWS + 8] {
            expected[word] += CARD as u64;
        }
        assert_eq!(image, expected, "the first as it was, the second alone");
        image[2] = 0;
        unsafe { moved_to(&layout, at(&mut image), |_, _| panic!("a heap that is not made yet")) };
    }

    #[test]
    fn the_title_gets_addresses_in_the_card_only_once_it_can_place_them() {
        const CASE: &str = "COROQ_TEST_HEAPS_IN_CARD";
        let way = events().transient.sites.block_views[1];
        if let Ok(case) = std::env::var(CASE) {
            let Some((base, _turn)) = title_image::mapped_without_running() else { return };
            let placed = || unsafe { read_guest::<u8>(base + way.rva) } == 0xE9;
            if case == "refused" {
                let first = way.entry[0];
                unsafe { coroq_loader::patch(base + way.rva, &[first], &[first ^ 1]) }.expect("memory of this process alone");
            }
            assert!(!placed() && !COUNTED_APART.load(Ordering::Relaxed));
            heap_events(title_image::BUILD, base);
            assert_eq!([placed(), COUNTED_APART.load(Ordering::Relaxed)], [case == "placed"; 2], "{case}");
            return;
        }
        let name = "the_title_gets_addresses_in_the_card_only_once_it_can_place_them";
        let name = format!("{}::{name}", module_path!().split_once("::").expect("a module").1);
        for (case, pages) in [("placed", "0"), ("placed", "1"), ("refused", "0"), ("refused", "1")] {
            let mut alone = std::process::Command::new(std::env::current_exe().expect("this program"));
            alone.args(["--exact", &name]).env(CASE, case).env_remove("COROQ_LASTING_IN_CARD");
            let out = alone.env("COROQ_IMAGE_HEAPS_IN_CARD", "1").env("COROQ_FRAME_PAGES_IN_CARD", pages).output().expect("a process");
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && said.contains("1 passed"), "{case}, the pages of constants {pages}: {out:?}");
        }
    }

    #[test]
    fn a_heap_of_the_job_is_known_by_its_first_byte_while_the_heaps_are_closed() {
        let mut image = [0u64; 15];
        (image[1], image[2], image[3]) = (0x20_0000, 0x30_0000, 0);
        let of_job = |image: &[u64; 15], address| unsafe { heap_of_job(&LAYOUT, image.as_ptr() as usize, address) };
        assert!(of_job(&image, 0x20_0000));
        assert!(of_job(&image, 0x30_0000));
        assert!(!of_job(&image, 0x30_0040));
        assert!(!of_job(&image, 0));
        image[14] = 1 << 16;
        assert!(!of_job(&image, 0x20_0000));
    }

    #[test]
    fn a_late_jobs_stage_is_the_present_one_or_that_of_the_last_flip() {
        let job = JobHeaps::new();
        let at = |begun, done| {
            job.begun.store(begun, Ordering::Relaxed);
            job.done.store(done, Ordering::Relaxed);
            job.stage(false, 3)
        };
        assert_eq!(at(0, 0), JobStage::NotBegun);
        assert_eq!(at(1, 0), JobStage::Midway);
        assert_eq!(at(3, 2), JobStage::Midway);
        assert_eq!(at(3, 3), JobStage::HeapsDone);
        job.flipped();
        assert_eq!(job.stage(false, 3), JobStage::NotBegun);
        assert_eq!(job.stage(true, 3), JobStage::HeapsDone);
    }

    #[test]
    fn the_heaps_are_closed_while_their_byte_is_zero() {
        let mut image = [0u64; 15];
        image[14] = !0 ^ (0xFF << 16);
        assert!(unsafe { heaps_closed(&LAYOUT, image.as_ptr() as usize) });
        image[14] = 1 << 16;
        assert!(!unsafe { heaps_closed(&LAYOUT, image.as_ptr() as usize) });
    }

    #[test]
    fn a_heap_is_written_back_only_when_it_was_closed_before_its_bytes_were_taken() {
        let image = [const { AtomicU64::new(0) }; 15];
        let at = image.as_ptr() as usize;
        image[2].store(0x30_0000, Ordering::Relaxed);
        let open = |open: bool| image[14].store(u64::from(open) << 16, Ordering::Relaxed);
        let marks = PageMarks { heaps: Mutex::new([(0, 0); 3]), pool: OnceLock::new() };
        let sent = Cell::new(0);
        let job = |closes: bool| unsafe {
            write_back(&LAYOUT, at, &marks, (0x30_0000, 0x200), |address, len| {
                sent.set(sent.get() + 1);
                assert_eq!((address, len), (0x30_0000, 0x200));
                if closes {
                    open(false);
                }
            });
        };
        open(false);
        job(false);
        assert_eq!(marks.take_job_end(1, 0x30_0000), Some(0x30_0200));
        open(true);
        job(false);
        assert_eq!(marks.take_job_end(1, 0x30_0000), None);
        job(true);
        assert_eq!(marks.take_job_end(1, 0x30_0000), None, "closed while its bytes were being taken");
        assert_eq!(sent.get(), 3);
    }

    #[test]
    fn a_skipped_write_back_answers_the_last_byte_of_its_range() {
        assert_eq!(write_back_answer(0x2_4000_0000, 0x1000), 0x2_4000_0FFF);
        assert_eq!(write_back_answer(0x2_4000_003F, 2), 0x2_4000_0040);
        assert_eq!(write_back_answer(0x2_4000_0040, 0), 0x2_4000_003F);
        assert_eq!(write_back_answer(0, 0), u64::MAX);
        assert_eq!(write_back_answer(usize::MAX, 2), 0);
    }

    #[test]
    fn the_line_write_back_is_left_out_unless_asked() {
        for on in [None, Some(""), Some("1"), Some("on"), Some("yes")] {
            assert!(line_write_back_skipped(on), "{on:?}");
        }
        for off in ["0", " 0 ", "off", "OFF", "false", "no"] {
            assert!(!line_write_back_skipped(Some(off)), "{off:?}");
        }
    }
}
