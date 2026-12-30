// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub(super) mod plan;
pub(crate) mod recorded;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Described {
    #[default]
    None,
    Transient(u64),
    Persistent(u32),
}

pub(crate) const SRV: u32 = 0;
pub(crate) const UAV: u32 = 1;
pub(crate) const CBV: u32 = 2;
pub(crate) const CLASS_SHIFT: u32 = 16;
pub(crate) const INDEX: u32 = 0xFFFF;

thread_local! {
    static LAST_FILL: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

pub fn filled(table: u64, layout: u64) {
    add(N::Fills, 1);
    recorded::noted(table, layout);
    crate::textures::mips::by_use::table_filled(table, layout);
    if layout != 0 {
        let [a, b] = unsafe { [((layout + 10) as *const u8).read(), ((layout + 12) as *const u8).read()] };
        if a | b != 0 {
            add(N::OddLayouts, 1);
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                tracing::warn!(
                    layout = format_args!("{layout:#x}"),
                    "descriptor tables: a transient table's layout has bytes +10 or +12 set, which its fill does not read \
                     (said once; counted)"
                )
            });
        }
    }
    LAST_FILL.set((table, layout));
}

pub(crate) fn noted(table: u64) -> Option<u64> {
    let (at, layout) = LAST_FILL.get();
    (at == table && layout != 0).then(|| {
        LAST_FILL.set((0, 0));
        layout
    })
}

pub(crate) fn last() -> (u64, u64) {
    LAST_FILL.get()
}

pub(crate) fn recall(fill: (u64, u64)) {
    LAST_FILL.set(fill);
}

pub(crate) fn unfilled(table: u64) -> Described {
    load_persistent().and_then(|p| p.at(table)).map_or(Described::None, Described::Persistent)
}

pub(crate) fn size_of(layout: u64) -> u32 {
    u32::from(unsafe { ((layout + 8) as *const u16).read_unaligned() })
}

pub(super) fn layout_of(described: Described) -> Option<u64> {
    let layout = match described {
        Described::None => 0,
        Described::Transient(layout) => layout,
        Described::Persistent(i) => *load_persistent()?.layouts.get(i as usize)?,
    };
    (layout != 0).then_some(layout)
}

#[inline]
pub(super) fn runs_of(described: Described, layout: u64) -> [u32; 3] {
    let byte = |at: u64| -> u32 { u32::from(unsafe { ((layout + at) as *const u8).read() }) };
    if matches!(described, Described::Persistent(_)) {
        [byte(10) + byte(11), byte(12) + byte(13), byte(15)]
    } else {
        [byte(11), byte(13), byte(15)]
    }
}

#[inline]
pub(super) fn entry_at(at: u64) -> u32 {
    let word = unsafe { (at as *const u32).read_unaligned() };
    word >> 16 & 0x3FF
}

pub(crate) fn entries(described: Described, out: &mut Vec<u32>) -> Option<u32> {
    entries_with(described, out, plan::enabled())
}

pub(super) fn entries_with(described: Described, out: &mut Vec<u32>, planned: bool) -> Option<u32> {
    let layout = layout_of(described)?;
    let persistent = matches!(described, Described::Persistent(_));
    let count = size_of(layout);
    let [read, written, constants] = runs_of(described, layout);
    let runs = [(SRV, read), (UAV, written), (CBV, constants)];
    if planned && !persistent && plan::append(layout, count, runs, out) {
        return Some(count);
    }
    let mut at = layout + 24;
    out.reserve(runs.iter().map(|r| r.1 as usize).sum());
    for (class, n) in runs {
        for _ in 0..n {
            let k = entry_at(at);
            at += 4;
            if k >= count {
                static ONCE: std::sync::Once = std::sync::Once::new();
                ONCE.call_once(|| {
                    tracing::warn!(
                        layout = format_args!("{layout:#x}"),
                        k,
                        count,
                        "descriptor tables: a layout names an entry past the table's size; left out (said once)"
                    )
                });
                continue;
            }
            out.push(k | class << CLASS_SHIFT);
        }
    }
    Some(count)
}

pub(crate) fn names(described: Described, mut each: impl FnMut(u32, u32, u32)) {
    const NAME: u32 = 0x7FF;
    let (layout, first_runs) = match described {
        Described::None => return,
        Described::Transient(layout) => (layout, false),
        Described::Persistent(i) => match load_persistent().and_then(|p| p.layouts.get(i as usize)) {
            Some(&layout) => (layout, true),
            None => return,
        },
    };
    if layout == 0 {
        return;
    }
    let byte = |at: u64| -> u32 { u32::from(unsafe { ((layout + at) as *const u8).read() }) };
    let first = |at: u64| if first_runs { byte(at) } else { 0 };
    let mut at = layout + 24;
    for (class, n) in [(SRV, first(10) + byte(11)), (UAV, first(12) + byte(13)), (CBV, byte(15))] {
        for _ in 0..n {
            let word = unsafe { (at as *const u32).read_unaligned() };
            at += 4;
            each(word >> 16 & 0x3FF, class, word & NAME);
        }
    }
}

pub(crate) fn entry_words(described: Described) -> Option<([u32; 3], &'static [u8])> {
    let layout = layout_of(described)?;
    let runs = runs_of(described, layout);
    let len = 4 * runs.iter().sum::<u32>() as usize;
    Some((runs, unsafe { std::slice::from_raw_parts((layout + 24) as *const u8, len) }))
}

static OBJECT_LOCATION: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];

pub fn persistent_tables(array: usize, count: usize, made: usize, layout_at: usize, table_at: usize) {
    for (slot, value) in OBJECT_LOCATION.iter().zip([array, count, made, layout_at, table_at]) {
        slot.store(value, Relaxed);
    }
}

struct Table {
    start: u64,
    end: u64,
    index: u32,
}

struct PersistentTables {
    tables: Vec<Table>,
    layouts: Box<[u64]>,
    writes: Box<[AtomicU64]>,
    low: u64,
    high: u64,
}

impl PersistentTables {
    fn at(&self, table: u64) -> Option<u32> {
        let i = self.tables.partition_point(|t| t.start < table);
        self.tables.get(i).filter(|t| t.start == table).map(|t| t.index)
    }

    #[inline]
    fn near(&self, dst: u64, end: u64) -> bool {
        end > self.low && dst < self.high
    }

    #[inline(never)]
    fn moved(&self, dst: u64, end: u64) {
        let from = self.tables.partition_point(|t| t.start <= dst).saturating_sub(1);
        for t in self.tables[from..].iter().take_while(|t| t.start < end) {
            if t.end > dst {
                self.writes[t.index as usize].fetch_add(1, Relaxed);
            }
        }
    }
}

static PERSISTENT_TABLES: OnceLock<PersistentTables> = OnceLock::new();

fn load_persistent() -> Option<&'static PersistentTables> {
    if let Some(p) = PERSISTENT_TABLES.get() {
        return Some(p);
    }
    let [array, count, made, layout_at, table_at] = OBJECT_LOCATION.each_ref().map(|a| a.load(Relaxed));
    if array == 0 || count == 0 || made == 0 || unsafe { (made as *const u8).read_volatile() } == 0 {
        return None;
    }
    let mut tables = Vec::with_capacity(count);
    let mut layouts = vec![0u64; count].into_boxed_slice();
    for i in 0..count {
        let object = unsafe { ((array + 8 * i) as *const usize).read_volatile() };
        if object == 0 {
            continue;
        }
        let (layout, start) = unsafe {
            (((object + layout_at) as *const u64).read() & !3, ((object + table_at) as *const u64).read())
        };
        if layout == 0 || start == 0 {
            continue;
        }
        let slots = u64::from(unsafe { ((layout + 8) as *const u16).read_unaligned() });
        layouts[i] = layout;
        tables.push(Table { start, end: start + 32 * slots, index: i as u32 });
    }
    tables.sort_by_key(|t| t.start);
    let (low, high) = (tables.first().map_or(0, |t| t.start), tables.iter().map(|t| t.end).max().unwrap_or(0));
    let writes = (0..count).map(|_| AtomicU64::new(0)).collect();
    let p = PERSISTENT_TABLES.get_or_init(|| PersistentTables { tables, layouts, writes, low, high });
    tracing::debug!(
        tables = p.tables.len(),
        "descriptor tables: the persistent ones read from the title's table objects, {:#x} to {:#x}",
        p.low,
        p.high
    );
    Some(p)
}

pub(crate) fn writes(i: u32) -> u64 {
    PERSISTENT_TABLES.get().and_then(|p| p.writes.get(i as usize)).map_or(0, |w| w.load(Relaxed))
}

#[inline]
pub(crate) fn written(dst: u64, len: u64) {
    let Some(p) = PERSISTENT_TABLES.get() else {
        return;
    };
    let end = dst + len;
    if p.near(dst, end) {
        p.moved(dst, end);
    }
}

#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum N {
    Fills,
    BuiltTransient,
    BuiltPersistent,
    Entries,
    Bytes,
    ByteViews,
    ByteViewsEvery,
    Found,
    Skipped,
    Worked,
    WorkedEntries,
    Retaken,
    Emptied,
    Opened,
    Copied,
    Carries,
    Carried,
    CarriesInPlace,
    #[cfg(feature = "diagnostics")]
    CarryCompared,
    #[cfg(feature = "diagnostics")]
    CarryDifferent,
    #[cfg(feature = "diagnostics")]
    CarrySetEnded,
    #[cfg(feature = "diagnostics")]
    OnceCompared,
    #[cfg(feature = "diagnostics")]
    OnceDifferent,
    RootTables,
    RootTablesSame,
    RootViews,
    RootViewsSame,
    RootConstants,
    RootConstantsSame,
    Dropped,
    OddLayouts,
    Reshaped,
    Quick,
    Touched,
    Bundles,
    BundleStaged,
    BundleRaw,
    BundleMade,
    Singles,
    SingleStaged,
    StagedAsked,
    BundlesKept,
    BundlesAsked,
    StagesKept,
    StagesFound,
    ByPlace,
    BundlesAlike,
    ProgramsAwaited,
    ProgramsNotAwaited,
    Shifted,
    ShiftedApart,
    RoomAsked,
    LeftEntries,
    LeftUnread,
    OnceConstants,
    OncePlaces,
    OnceNamed,
    OnceFirst,
    Straight,
    Unlisted,
    ByNeed,
    AddedByNeed,
    Passes,
    PassRead,
    PassUnread,
    PassApart,
    PassFilled,
    PassWords,
    PassRefused,
    StagesAtOnce,
    GivenAtOnce,
    GivenApart,
    LongConstants,
    SheetsRead,
    SheetsLacking,
}

const COUNTER_COUNT: usize = N::SheetsLacking as usize + 1;

static GLOBAL_COUNTS: [AtomicU64; COUNTER_COUNT] = [const { AtomicU64::new(0) }; COUNTER_COUNT];

struct ThreadCounts {
    counts: [Cell<u64>; COUNTER_COUNT],
    adds: Cell<u32>,
}

thread_local! {
    static THREAD_COUNTS: ThreadCounts = const { ThreadCounts { counts: [const { Cell::new(0) }; COUNTER_COUNT], adds: Cell::new(0) } };
}

const FLUSH_EVERY: u32 = 256;

#[inline]
pub(crate) fn counting() -> bool {
    cfg!(feature = "diagnostics") || crate::diag::card_time::times()
}

pub(crate) fn add(n: N, by: u64) {
    if matches!(n, N::Dropped | N::OddLayouts | N::Reshaped) {
        GLOBAL_COUNTS[n as usize].fetch_add(by, Relaxed);
        return;
    }
    if !counting() {
        return;
    }
    THREAD_COUNTS.with(|l| {
        let c = &l.counts[n as usize];
        c.set(c.get() + by);
        l.adds.set(l.adds.get() + 1);
        if l.adds.get() == FLUSH_EVERY {
            l.adds.set(0);
            for (total, mine) in GLOBAL_COUNTS.iter().zip(&l.counts) {
                match mine.replace(0) {
                    0 => {}
                    v => {
                        total.fetch_add(v, Relaxed);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
pub(crate) fn counted_for_test(n: N) -> u64 {
    GLOBAL_COUNTS[n as usize].load(Relaxed) + THREAD_COUNTS.with(|l| l.counts[n as usize].get())
}

fn per_frame_counts(seen: &Mutex<[u64; COUNTER_COUNT]>, frames: f64) -> [f64; COUNTER_COUNT] {
    let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
    std::array::from_fn(|i| {
        let now = GLOBAL_COUNTS[i].load(Relaxed);
        let n = now.wrapping_sub(seen[i]);
        seen[i] = now;
        n as f64 / frames
    })
}

fn format_counts(v: &[f64; COUNTER_COUNT]) -> String {
    let at = |n: N| v[n as usize];
    format!(
        "{:.0} fills noted; lists built {:.0} of transient tables, {:.0} of persistent ones ({:.0} entries, {:.0} of \
         them views named by their bytes' place in the heap view; {:.1} views made of such bytes for a stage whose program \
         takes the entry as a slot alone, {:.1} of them for a program that takes every entry of the table so); binds of a standing list: {:.0} with nothing owed by the entries their stage reads ({:.0} of them with no entry of the \
         list owed: none read), {:.0} that made {:.0} entries readable; {:.0} standing lists taken again (a staged slot \
         may have moved), {:.0} with their entries' work owed again (bits emptied), {:.0} with their buffer objects' \
         entries' work owed again (a write lock on an object opened); {:.1} lists copied forward into a bind's scratch \
         chunk; {:.1} draws or dispatches dropped for a table nothing described; {:.1} fills whose layout has +10 or +12 \
         set; {:.0} transient lists built from the list of the fill before at their root slot, {:.0} entries carried \
         from it, {:.0} of those lists in its place (no word changed); root arguments at a bind, sent and not sent as \
         the host list had them: tables {:.0} and {:.0}, views {:.0} and {:.0}, blocks of constants {:.0} and {:.0}; \
         {:.1} lists built afresh for kept vectors of another length; {:.0} transient lists made in one pass over their \
         records (COROQ_TABLE_LISTS_STRAIGHT); {:.0} binds of a standing list read in place by \
         the quick path (COROQ_TABLES_FAST_PATH); {:.1} standing lists built again, their \
         filled constants written since; {:.0} lists written with a shifted raw view among theirs, {:.0} copied at a \
         bind for it (COROQ_TABLE_SHIFTS_KEPT); scratch memory asked of the host list {:.0} times for them \
         (COROQ_TABLE_LISTS_ROOM); {:.0} entries of lists given up for another, {:.0} of them read by no stage; \
         entries named from their record alone: {:.0} constants and {:.0} raw views in the fed heap, {:.0} shared views \
         the list had named, {:.0} it had not (COROQ_ENTRIES_AT_ONCE); {:.0} tables bound without a list, their programs \
         read none of its entries there, {:.0} lists made of the entries read alone, {:.0} entries added to such lists for \
         another program (COROQ_LISTS_AS_READ); {:.0} programs' lists made in one pass: {:.0} records read, {:.0} of them \
         by the steps of the others, {:.0} of these copied from the title's memory, {:.0} left alone that no program reads \
         there, {:.0} words written, {:.0} programs left to the other way (COROQ_LISTS_ONE_PASS){}{}",
        at(N::Fills),
        at(N::BuiltTransient),
        at(N::BuiltPersistent),
        at(N::Entries),
        at(N::Bytes),
        at(N::ByteViews),
        at(N::ByteViewsEvery),
        at(N::Found),
        at(N::Skipped),
        at(N::Worked),
        at(N::WorkedEntries),
        at(N::Retaken),
        at(N::Emptied),
        at(N::Opened),
        at(N::Copied),
        at(N::Dropped),
        at(N::OddLayouts),
        at(N::Carries),
        at(N::Carried),
        at(N::CarriesInPlace),
        at(N::RootTables),
        at(N::RootTablesSame),
        at(N::RootViews),
        at(N::RootViewsSame),
        at(N::RootConstants),
        at(N::RootConstantsSame),
        at(N::Reshaped),
        at(N::Straight),
        at(N::Quick),
        at(N::Touched),
        at(N::Shifted),
        at(N::ShiftedApart),
        at(N::RoomAsked),
        at(N::LeftEntries),
        at(N::LeftUnread),
        at(N::OnceConstants),
        at(N::OncePlaces),
        at(N::OnceNamed),
        at(N::OnceFirst),
        at(N::Unlisted),
        at(N::ByNeed),
        at(N::AddedByNeed),
        at(N::Passes),
        at(N::PassRead),
        at(N::PassApart),
        at(N::PassFilled),
        at(N::PassUnread),
        at(N::PassWords),
        at(N::PassRefused),
        format_promoted(v),
        format_carry_check(v),
    )
}

fn format_promoted(v: &[f64; COUNTER_COUNT]) -> String {
    let at = |n: N| v[n as usize];
    format!(
        "; {:.0} bundles of promoted views made, {:.0} of their entries copied from the staged view every list shares, \
         {:.0} raw over such a view's copy, {:.0} made by the list; {:.0} promoted views alone, {:.0} of them at their \
         staged slot without the list's maps; {:.0} of these staged views asked to be readable, the others still were \
         (COROQ_BUNDLE_FROM_STAGED); bundles the list had already made: {:.0} with nothing to ask of their views, {:.0} \
         whose views were asked for again; promoted bindings of a stage: {:.0} times bound again as the list had kept \
         them, {:.0} times found afresh (COROQ_STREAMED_READY), {:.0} times with {:.0} of its constants and bytes given \
         from their records in one loop and {:.0} looked for (COROQ_PROMOTED_AT_ONCE); {:.0} views shown again as the list had found them at \
         their place, {:.0} bundles bound where one of the same views stood (COROQ_VIEWS_BY_PLACE); programs set: {:.0} the \
         one awaited after the two before it, {:.0} another (COROQ_PROGRAM_MEMORY_AHEAD); programs bound from one block \
         that holds what a bind reads of them: {:.0}, without such a block: {:.0} (COROQ_PROGRAM_SHEETS); {:.0} times \
         constants of 16 KB or more shown to a program that reads them as a buffer (COROQ_LONG_CONSTANTS)",
        at(N::Bundles),
        at(N::BundleStaged),
        at(N::BundleRaw),
        at(N::BundleMade),
        at(N::Singles),
        at(N::SingleStaged),
        at(N::StagedAsked),
        at(N::BundlesKept),
        at(N::BundlesAsked),
        at(N::StagesKept),
        at(N::StagesFound),
        at(N::StagesAtOnce),
        at(N::GivenAtOnce),
        at(N::GivenApart),
        at(N::ByPlace),
        at(N::BundlesAlike),
        at(N::ProgramsAwaited),
        at(N::ProgramsNotAwaited),
        at(N::SheetsRead),
        at(N::SheetsLacking),
        at(N::LongConstants),
    )
}

fn format_carry_check(_v: &[f64; COUNTER_COUNT]) -> String {
    #[cfg(feature = "diagnostics")]
    return format!(
        "; check: {:.0} carried words compared with the word a build finds, {:.3} different, {:.3} more a slot of \
         an ended set of views of per-frame memory; {:.0} entries named from their record alone compared with what \
         their steps find, {:.3} different",
        _v[N::CarryCompared as usize],
        _v[N::CarryDifferent as usize],
        _v[N::CarrySetEnded as usize],
        _v[N::OnceCompared as usize],
        _v[N::OnceDifferent as usize],
    );
    #[cfg(not(feature = "diagnostics"))]
    String::new()
}

#[cfg(feature = "diagnostics")]
pub(crate) fn line(frames: f64) {
    static SEEN: Mutex<[u64; COUNTER_COUNT]> = Mutex::new([0; COUNTER_COUNT]);
    tracing::debug!("  descriptor tables from the title's fills per frame: {}", format_counts(&per_frame_counts(&SEEN, frames)));
}

#[cfg(test)]
pub(crate) fn text_for_test(frames: f64) -> String {
    static SEEN: Mutex<[u64; COUNTER_COUNT]> = Mutex::new([0; COUNTER_COUNT]);
    format_counts(&per_frame_counts(&SEEN, frames))
}

pub(crate) fn report(frames: f64) {
    static SEEN: Mutex<[u64; COUNTER_COUNT]> = Mutex::new([0; COUNTER_COUNT]);
    tracing::info!(
        "descriptor tables from the title's fills (COROQ_CARD_TIMES), per frame over {frames:.0} frames: {}",
        format_counts(&per_frame_counts(&SEEN, frames))
    );
}
