// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

mod blocks;
mod spans;

use blocks::{BlockSet, Peers};
use spans::SPANS;

pub(crate) const PAGE: usize = 64 << 10;
const KERNEL_PAGE: usize = 4096;

struct Journal {
    asked: u64,
    written: BTreeMap<usize, u64>,
    found: Vec<usize>,
    ahead: Vec<(usize, usize)>,
    ahead_asked: u64,
    kept: bool,
}

static KEPT: AtomicBool = AtomicBool::new(false);
static JOURNAL: Mutex<Journal> = Mutex::new(Journal {
    asked: 0,
    written: BTreeMap::new(),
    found: Vec::new(),
    ahead: Vec::new(),
    ahead_asked: 0,
    kept: false,
});

const AHEAD_GAP: usize = (8 << 20) / PAGE;
const AHEAD_MAX: usize = (1 << 30) / PAGE;

pub(crate) fn ask_ahead(ranges: &[(usize, usize)]) {
    let _zone = coroq_telemetry::zone!("write watch: ask ahead");
    if KEPT.load(Relaxed) {
        return;
    }
    let pieces = pieces_to_ask(ranges);
    if pieces.len() < 2 {
        return;
    }
    let mut j = journal();
    if j.kept {
        return;
    }
    let j = &mut *j;
    ask_pieces(j, &pieces);
    #[cfg(feature = "diagnostics")]
    calls::covering(&j.ahead, ranges);
}

fn pieces_to_ask(ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut pieces = Vec::with_capacity(ranges.len());
    let g = guards();
    for &(start, end) in ranges.iter().filter(|r| r.0 < r.1) {
        let first = start / PAGE;
        if known_view(&g, first) {
            crate::diag::vm_calls::spared();
        } else {
            pieces.push((first, end.div_ceil(PAGE)));
        }
    }
    drop(g);
    pieces.sort_unstable();
    pieces
}

fn ask_pieces(j: &mut Journal, pieces: &[(usize, usize)]) {
    j.asked += 1;
    j.ahead_asked = j.asked;
    j.ahead.clear();
    let mut i = 0;
    while i < pieces.len() {
        let first = pieces[i].0;
        let mut last = pieces[i].1;
        let mut k = i + 1;
        while k < pieces.len()
            && pieces[k].0 <= last + AHEAD_GAP
            && last.max(pieces[k].1) - first <= AHEAD_MAX
        {
            last = last.max(pieces[k].1);
            k += 1;
        }
        ask_run(j, &pieces[i..k]);
        i = k;
    }
}

#[cfg(feature = "diagnostics")]
static SLOW: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

#[cfg(feature = "diagnostics")]
fn slow(us: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    if us >= 1000 {
        SLOW[0].fetch_add(1, Relaxed);
        SLOW[1].fetch_add(us, Relaxed);
    }
    SLOW[2].fetch_max(us, Relaxed);
}

#[cfg(feature = "diagnostics")]
pub(crate) fn slow_asks() -> [u64; 3] {
    [0, 1, 2].map(|i| SLOW[i].swap(0, std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn ask_ahead_done() {
    if KEPT.load(Relaxed) {
        return;
    }
    let mut j = journal();
    if !j.kept {
        j.ahead.clear();
    }
}

pub(crate) fn ask_once(ranges: &[(usize, usize)]) {
    let _zone = coroq_telemetry::zone!("write watch: one asking");
    let pieces = pieces_to_ask(ranges);
    let mut j = journal();
    let j = &mut *j;
    ask_pieces(j, &pieces);
    for &(first, last) in &pieces {
        if !j.ahead.iter().any(|&(a, b)| a <= first && last <= b) && ask_kernel(j, first, last) {
            j.ahead.push((first, last));
        }
    }
    j.kept = !j.ahead.is_empty();
    KEPT.store(j.kept, Relaxed);
    #[cfg(feature = "diagnostics")]
    calls::covering(&j.ahead, ranges);
}

pub(crate) fn ask_once_end() {
    if !KEPT.load(Relaxed) {
        return;
    }
    let mut j = journal();
    j.kept = false;
    j.ahead.clear();
    KEPT.store(false, Relaxed);
}

pub(crate) fn wrote(at: usize, len: usize) {
    let mut j = journal();
    if !j.kept || len == 0 {
        return;
    }
    j.ahead_asked = note_written(&mut j, at, len);
}

pub(crate) fn changed_unseen(at: usize, len: usize) {
    note_written(&mut journal(), at, len);
}

fn note_written(j: &mut Journal, at: usize, len: usize) -> u64 {
    j.asked += 1;
    let now = j.asked;
    for page in at / PAGE..at.saturating_add(len).div_ceil(PAGE) {
        j.written.insert(page, now);
    }
    now
}

fn ask_run(j: &mut Journal, pieces: &[(usize, usize)]) {
    if pieces.len() < 2 {
        return;
    }
    let first = pieces[0].0;
    let last = pieces.iter().map(|p| p.1).max().unwrap_or(first);
    if ask_kernel(j, first, last) {
        j.ahead.push((first, last));
        return;
    }
    let (a, b) = pieces.split_at(pieces.len() / 2);
    ask_run(j, a);
    ask_run(j, b);
}

fn written_since_asked(found: &mut Vec<usize>, from: usize, len: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::GetWriteWatch;
    const WRITE_WATCH_FLAG_RESET: u32 = 1;
    let mut count = len / KERNEL_PAGE;
    found.resize(count.max(found.len()), 0);
    let mut granularity = 0;
    let refused = crate::diag::vm_calls::timed(
        || unsafe {
            GetWriteWatch(
                WRITE_WATCH_FLAG_RESET,
                from as *const _,
                len,
                found.as_mut_ptr().cast(),
                &mut count,
                &mut granularity,
            )
        },
        |r| if *r == 0 { crate::diag::vm_calls::Vm::Watch } else { crate::diag::vm_calls::Vm::WatchFailed },
    ) != 0;
    (!refused).then_some(count)
}

fn ask_kernel(j: &mut Journal, first: usize, last: usize) -> bool {
    let _zone = coroq_telemetry::zone!("write watch: GetWriteWatch over the asked run");
    #[cfg(feature = "diagnostics")]
    let started = std::time::Instant::now();
    let count = written_since_asked(&mut j.found, first * PAGE, (last - first) * PAGE);
    #[cfg(feature = "diagnostics")]
    calls::note(0, first, last, count.is_none());
    let Some(count) = count else {
        return false;
    };
    #[cfg(feature = "diagnostics")]
    {
        use crate::diag::copy_counts::{C, add};
        add(C::Watches, 1);
        add(C::WatchUs, started.elapsed().as_micros() as u64);
        slow(started.elapsed().as_micros() as u64);
    }
    let now = j.ahead_asked;
    for k in 0..count {
        let page = j.found[k] / PAGE;
        j.written.insert(page, now);
    }
    true
}

pub(crate) fn asked(start: usize, end: usize) -> Option<(u64, Vec<(usize, u64)>)> {
    let (first, last) = (start / PAGE, end.div_ceil(PAGE));
    let j = journal();
    j.ahead
        .iter()
        .any(|&(a, b)| a <= first && last <= b)
        .then(|| (j.ahead_asked, j.written.range(first..last).map(|(&p, &w)| (p, w)).collect()))
}

pub(crate) fn writes_into(start: usize, end: usize, out: &mut Vec<(usize, u64)>) -> Option<u64> {
    let _zone = coroq_telemetry::zone_fine!("write watch: writes in a range");
    out.clear();
    let (first, last) = (start / PAGE, end.div_ceil(PAGE));
    let mut j = journal();
    let j = &mut *j;
    if j.ahead.iter().any(|&(a, b)| a <= first && last <= b) {
        out.extend(j.written.range(first..last).map(|(&p, &w)| (p, w)));
        return Some(j.ahead_asked);
    }
    #[cfg(feature = "diagnostics")]
    let started = std::time::Instant::now();
    let view = known_view(&guards(), first);
    let count = if view {
        crate::diag::vm_calls::spared();
        None
    } else {
        written_since_asked(&mut j.found, first * PAGE, (last - first) * PAGE)
    };
    #[cfg(feature = "diagnostics")]
    if !view {
        calls::note(1, first, last, count.is_none());
        calls::covered(first, last, start, end);
    }
    let guarded = if count.is_none() {
        #[cfg(feature = "diagnostics")]
        let guarding = std::time::Instant::now();
        let written = guard(first * PAGE, last * PAGE);
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::add(crate::diag::copy_counts::C::GuardUs, guarding.elapsed().as_micros() as u64);
        written?
    } else {
        Vec::new()
    };
    #[cfg(feature = "diagnostics")]
    {
        use crate::diag::copy_counts::{C, add};
        add(C::Watches, 1);
        add(C::WatchUs, started.elapsed().as_micros() as u64);
        slow(started.elapsed().as_micros() as u64);
    }
    j.asked += 1;
    let now = j.asked;
    for page in j.found[..count.unwrap_or(0)].iter().map(|&at| at / PAGE).chain(guarded) {
        j.written.insert(page, now);
    }
    out.extend(j.written.range(first..last).map(|(&p, &w)| (p, w)));
    Some(now)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PagesSince {
    Asked(u64),
    Busy,
    Unwatched,
}

pub(crate) fn pages_since(start: usize, end: usize, since: u64, out: &mut Vec<(usize, usize)>) -> PagesSince {
    let _zone = coroq_telemetry::zone_fine!("write watch: pages written since an asking");
    out.clear();
    let Some(mut j) = journal_soon() else {
        return PagesSince::Busy;
    };
    let j = &mut *j;
    let (from, to) = (start & !(KERNEL_PAGE - 1), end.next_multiple_of(KERNEL_PAGE));
    let Some(count) = written_since_asked(&mut j.found, from, to - from) else {
        return PagesSince::Unwatched;
    };
    j.asked += 1;
    let now = j.asked;
    let within = |at: usize, len: usize| (at.max(start), (at + len).min(end));
    for (&page, _) in j.written.range(start / PAGE..end.div_ceil(PAGE)).filter(|&(_, &at)| at > since) {
        out.push(within(page * PAGE, PAGE));
    }
    for &at in &j.found[..count] {
        out.push(within(at, KERNEL_PAGE));
        j.written.insert(at / PAGE, now);
    }
    PagesSince::Asked(now)
}

const BLOCK: usize = PAGE;

fn watch_bits() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = bits_asked(std::env::var("COROQ_WATCH_BITS").ok().as_deref());
        tracing::info!(
            on,
            "guards: the blocks of view memory are kept in {} (COROQ_WATCH_BITS=0: ordered \
             trees, as before; bit tables by default)",
            if on { "bit tables" } else { "ordered trees" }
        );
        on
    })
}

fn bits_asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

struct Guards {
    chosen: bool,
    protected: BlockSet,
    clean: BlockSet,
    absent: BlockSet,
    alias: BTreeMap<usize, Peers>,
    alias_of: BTreeMap<usize, Peers>,
    views: BlockSet,
}

impl Guards {
    fn choose(&mut self) {
        self.chosen = true;
        if watch_bits() {
            self.protected = BlockSet::new(true);
            self.clean = BlockSet::new(true);
            self.absent = BlockSet::new(true);
            self.views = BlockSet::new(true);
        }
    }
}

static GUARDS: Mutex<Guards> = Mutex::new(Guards {
    chosen: false,
    protected: BlockSet::tree(),
    clean: BlockSet::tree(),
    absent: BlockSet::tree(),
    alias: BTreeMap::new(),
    alias_of: BTreeMap::new(),
    views: BlockSet::tree(),
});

pub(crate) const MANY_VIEWS: usize = 64;

pub(crate) static ALIASES: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

fn known_view(g: &Guards, block: usize) -> bool {
    g.views.contains(block) || g.protected.contains(block) || g.absent.contains(block)
}

fn guards() -> std::sync::MutexGuard<'static, Guards> {
    let mut g = locked(&GUARDS, 0);
    if !g.chosen {
        g.choose();
    }
    g
}

fn journal() -> std::sync::MutexGuard<'static, Journal> {
    locked(&JOURNAL, 1)
}

const SOON: std::time::Duration = std::time::Duration::from_micros(20);

fn journal_soon() -> Option<std::sync::MutexGuard<'static, Journal>> {
    let mut since = None;
    loop {
        match JOURNAL.try_lock() {
            Ok(j) => {
                crate::diag::stall::took(1);
                return Some(j);
            }
            Err(std::sync::TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {}
        }
        if since.get_or_insert_with(std::time::Instant::now).elapsed() >= SOON {
            return None;
        }
        std::hint::spin_loop();
    }
}

pub(crate) static LOCK_WAITS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

fn locked<T>(lock: &'static Mutex<T>, which: usize) -> std::sync::MutexGuard<'static, T> {
    let g = match lock.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            let started = std::time::Instant::now();
            let what = if which == 0 { crate::diag::stall::Doing::GuardsLock } else { crate::diag::stall::Doing::JournalLock };
            let _noted = crate::diag::stall::doing(what, 0);
            let g = lock.lock().unwrap_or_else(|e| e.into_inner());
            let us = started.elapsed().as_micros() as u64;
            LOCK_WAITS[which].fetch_add(us, std::sync::atomic::Ordering::Relaxed);
            if us >= 100 {
                LOCK_WAITS[2 + which].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            g
        }
    };
    crate::diag::stall::took(which);
    g
}

pub(crate) fn locks_state() -> (bool, bool, String) {
    let guards_held = matches!(GUARDS.try_lock(), Err(std::sync::TryLockError::WouldBlock));
    let journal_held = matches!(JOURNAL.try_lock(), Err(std::sync::TryLockError::WouldBlock));
    (guards_held, journal_held, SPANS.state())
}

fn guard(start: usize, end: usize) -> Option<Vec<usize>> {
    let _zone = coroq_telemetry::zone_fine!("guards: guard a range");
    crate::tape::seen_by_windows([start as *const u8; 2], end - start);
    let known = {
        let g = guards();
        let first = start / BLOCK;
        g.protected.contains(first) || g.absent.contains(first) || g.views.contains(first)
    };
    if crate::memory::unified::unwatched(start, end) || !known && !is_view(start, end) {
        return None;
    }
    {
        let mut g = guards();
        if !g.views.contains(start / BLOCK) {
            g.views.insert_span(start / BLOCK, end.div_ceil(BLOCK));
        }
    }
    guard_view(start, end)
}

fn guard_view(start: usize, end: usize) -> Option<Vec<usize>> {
    let _zone = coroq_telemetry::zone_fine!("guards: guard a view");
    install();
    let mut g = guards();
    if crate::memory::unified::on() && crate::memory::pager::in_arena(start, 1) && SPANS.changing_over(start, end) {
        return None;
    }
    let mut written = Vec::new();
    let mut run: Option<usize> = None;
    let (first, last) = (start / BLOCK, end.div_ceil(BLOCK));
    let (mut clean, whole) = CleanWalk::of(&g.clean, first, last);
    if whole {
        return Some(written);
    }
    let mut uncommitted_until = first;
    for block in first..=last {
        let mut open = block < last && !clean.has(&g.clean, block);
        if open && g.absent.contains(block) {
            if block >= uncommitted_until {
                uncommitted_until = uncommitted_end(block);
            }
            open = block >= uncommitted_until;
            if open {
                g.absent.remove(block);
            }
        }
        if open {
            written.extend(block * BLOCK / PAGE..(block + 1) * BLOCK / PAGE);
            if g.protected.contains(block) {
                g.clean.insert(block);
                protect_aliases(&mut g, block, block + 1);
            } else {
                run.get_or_insert(block);
                continue;
            }
        }
        if let Some(from) = run.take() {
            protect(&mut g, from, block);
        }
    }
    drop(g);
    Some(written)
}

enum CleanWalk {
    Bits,
    Listed(Vec<usize>, usize),
}

impl CleanWalk {
    fn of(clean: &BlockSet, first: usize, last: usize) -> (Self, bool) {
        match clean {
            BlockSet::Bits(bits) => (Self::Bits, bits.holds_all(first, last)),
            BlockSet::Tree(set) => {
                let listed: Vec<usize> = set.range(first..last).copied().collect();
                let whole = listed.len() == last - first;
                (Self::Listed(listed, 0), whole)
            }
        }
    }

    fn has(&mut self, clean: &BlockSet, block: usize) -> bool {
        match self {
            Self::Bits => clean.contains(block),
            Self::Listed(listed, next) => {
                while *next < listed.len() && listed[*next] < block {
                    *next += 1;
                }
                *next < listed.len() && listed[*next] == block
            }
        }
    }
}

fn is_view(start: usize, end: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_MAPPED, MEMORY_BASIC_INFORMATION, VirtualQuery,
    };
    let mut at = start;
    loop {
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        let n = crate::diag::vm_calls::timed(
            || unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) },
            |_| crate::diag::vm_calls::Vm::Query,
        );
        if n == 0 {
            return false;
        }
        if info.Type == MEM_MAPPED {
            return true;
        }
        if info.State == MEM_COMMIT {
            return false;
        }
        let next = (info.BaseAddress as usize).saturating_add(info.RegionSize);
        if next <= at || next >= end {
            return true;
        }
        at = next;
    }
}

fn protect(g: &mut Guards, from: usize, to: usize) {
    let _zone = coroq_telemetry::zone!("guards: protect blocks");
    use windows_sys::Win32::System::Memory::{PAGE_READONLY, VirtualProtect};
    let set = |from: usize, to: usize| {
        let mut old = 0;
        crate::diag::vm_calls::timed(
            || unsafe {
                VirtualProtect((from * BLOCK) as *const _, (to - from) * BLOCK, PAGE_READONLY, &mut old)
            },
            |_| crate::diag::vm_calls::Vm::Protect,
        ) != 0
    };
    let note = |g: &mut Guards, from: usize, to: usize| {
        g.protected.insert_span(from, to);
        g.clean.insert_span(from, to);
    };
    if set(from, to) {
        note(g, from, to);
    } else {
        for block in from..to {
            if set(block, block + 1) {
                note(g, block, block + 1);
            } else if block < uncommitted_end(block) {
                g.absent.insert(block);
            }
        }
    }
    protect_aliases(g, from, to);
}

pub(crate) fn views_mapped(at: usize, len: usize) {
    if len == 0 {
        return;
    }
    let mut others = Vec::new();
    for block in at / BLOCK..at.saturating_add(len).div_ceil(BLOCK) {
        let aliases = crate::textures::views::title_pages::aliases_of_block(block * BLOCK);
        if aliases.len() < MANY_VIEWS {
            others.extend(aliases.into_iter().map(|a| a / BLOCK));
        }
    }
    if others.is_empty() {
        return;
    }
    let mut g = guards();
    for block in others {
        if g.protected.contains(block) && g.clean.remove(block) {
            ALIASES[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

pub(crate) fn read_only_why(at: usize, len: usize) -> u8 {
    if len == 0 {
        return 3;
    }
    let (first, last) = (at / BLOCK, at.saturating_add(len).div_ceil(BLOCK));
    let g = match GUARDS.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return 1,
    };
    if g.protected.holds_all(first, last) {
        return 0;
    }
    let known = |b: usize| {
        g.protected.contains(b)
            || g.absent.contains(b)
            || g.views.contains(b)
            || g.alias.contains_key(&b)
            || g.alias_of.contains_key(&b)
    };
    if (first..last).all(known) { 2 } else { 3 }
}

fn set_block(block: usize, protection: u32) -> bool {
    use windows_sys::Win32::System::Memory::VirtualProtect;
    let mut old = 0;
    crate::diag::vm_calls::timed(
        || unsafe { VirtualProtect((block * BLOCK) as *const _, BLOCK, protection, &mut old) },
        |_| crate::diag::vm_calls::Vm::Protect,
    ) != 0
}

fn protect_aliases(g: &mut Guards, from: usize, to: usize) {
    use windows_sys::Win32::System::Memory::PAGE_READONLY;
    let bits = g.protected.is_bits();
    let peers = || Peers::new(bits);
    for block in from..to {
        if !g.protected.contains(block) {
            continue;
        }
        let aliases = crate::textures::views::title_pages::aliases_of_block(block * BLOCK);
        if aliases.len() >= MANY_VIEWS {
            ALIASES[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            continue;
        }
        if !aliases.is_empty() && !g.alias_of.contains_key(&block) {
            ALIASES[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        for alias in aliases {
            let a = alias / BLOCK;
            let read_only = g.protected.contains(a) || g.alias.contains_key(&a);
            if !read_only && !set_block(a, PAGE_READONLY) {
                continue;
            }
            g.alias.entry(a).or_insert_with(peers).insert(block);
            g.alias_of.entry(block).or_insert_with(peers).insert(a);
        }
    }
}

fn release_aliases(g: &mut Guards, block: usize) -> usize {
    use windows_sys::Win32::System::Memory::PAGE_READWRITE;
    let Some(aliases) = g.alias_of.remove(&block) else {
        return 0;
    };
    let mut opened = 0;
    for a in aliases.iter() {
        let Some(shown) = g.alias.get_mut(&a) else {
            continue;
        };
        shown.remove(block);
        if shown.is_empty() {
            g.alias.remove(&a);
            if !g.protected.contains(a) {
                opened += usize::from(set_block(a, PAGE_READWRITE));
            }
        }
    }
    opened
}

fn uncommitted_end(block: usize) -> usize {
    use windows_sys::Win32::System::Memory::{
        MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, VirtualQuery,
    };
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let n = crate::diag::vm_calls::timed(
        || unsafe { VirtualQuery((block * BLOCK) as *const _, &mut info, size_of_val(&info)) },
        |_| crate::diag::vm_calls::Vm::Query,
    );
    if n != 0 && matches!(info.State, MEM_RESERVE | MEM_FREE) {
        (info.BaseAddress as usize).saturating_add(info.RegionSize) / BLOCK
    } else {
        block
    }
}

fn open(g: &mut Guards, start: usize, end: usize) -> bool {
    if let Some(opened) = open_one(g, start, end) {
        return opened;
    }
    let mut to_open = Vec::new();
    let opened = open_into(g, start, end, &mut to_open);
    open_blocks(to_open);
    opened
}

fn open_one(g: &mut Guards, start: usize, end: usize) -> Option<bool> {
    use windows_sys::Win32::System::Memory::PAGE_READWRITE;
    if !g.protected.is_bits() {
        return None;
    }
    let block = start / BLOCK;
    if end.div_ceil(BLOCK) != block + 1 || g.alias.contains_key(&block) {
        return None;
    }
    if !g.protected.remove(block) {
        return Some(false);
    }
    g.clean.remove(block);
    release_aliases(g, block);
    set_block(block, PAGE_READWRITE);
    Some(true)
}

pub(crate) fn opening(ranges: impl Iterator<Item = (usize, usize)>) {
    let ranges: Vec<(usize, usize)> = ranges.collect();
    for &(at, len) in &ranges {
        crate::memory::finals::written(at, len, true);
    }
    let ranges = ranges.into_iter();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (at, len) in ranges {
        spans.push((at, at.saturating_add(len)));
    }
    let mut g = guards();
    let mut to_open = Vec::new();
    for (a, b) in spans {
        open_into(&mut g, a, b, &mut to_open);
    }
    open_blocks(to_open);
}

fn open_into(g: &mut Guards, start: usize, end: usize, to_open: &mut Vec<usize>) -> bool {
    let (first, last) = (start / BLOCK, end.div_ceil(BLOCK));
    if g.protected.is_bits() && g.alias.is_empty() && g.alias_of.is_empty() {
        let before = to_open.len();
        g.protected.take_span(first, last, |b| to_open.push(b));
        for &block in &to_open[before..] {
            g.clean.remove(block);
        }
        return to_open.len() > before;
    }
    let blocks = g.protected.listed(first, last);
    let shown: Vec<usize> = g
        .alias
        .range(first..last)
        .flat_map(|(_, s)| s.iter())
        .collect();
    let mut opened = false;
    for block in blocks.into_iter().chain(shown) {
        if g.protected.remove(block) {
            g.clean.remove(block);
            to_open.push(block);
            opened = true;
        }
        opened |= release_aliases(g, block) > 0;
    }
    opened
}

fn open_blocks(mut to_open: Vec<usize>) {
    let _zone = coroq_telemetry::zone!("guards: open blocks");
    use windows_sys::Win32::System::Memory::PAGE_READWRITE;
    if !to_open.is_empty() {
        to_open.sort_unstable();
        to_open.dedup();
        let mut i = 0;
        while i < to_open.len() {
            let mut k = i + 1;
            while k < to_open.len() && to_open[k] == to_open[k - 1] + 1 {
                k += 1;
            }
            if !set_blocks(to_open[i], to_open[k - 1] + 1, PAGE_READWRITE) {
                for &block in &to_open[i..k] {
                    set_block(block, PAGE_READWRITE);
                }
            }
            i = k;
        }
    }
}

fn set_blocks(from: usize, to: usize, protection: u32) -> bool {
    use windows_sys::Win32::System::Memory::VirtualProtect;
    let mut old = 0;
    crate::diag::vm_calls::timed(
        || unsafe { VirtualProtect((from * BLOCK) as *const _, (to - from) * BLOCK, protection, &mut old) },
        |_| crate::diag::vm_calls::Vm::Protect,
    ) != 0
}

#[must_use]
pub(crate) fn writing(at: usize, len: usize) -> Writing {
    write_begins(at, len);
    Writing(at, len)
}

pub(crate) struct Writing(usize, usize);

impl Drop for Writing {
    fn drop(&mut self) {
        write_told(self.0, self.1);
    }
}

fn write_begins(at: usize, len: usize) {
    crate::memory::finals::written(at, len, false);
    let end = at.saturating_add(len);
    let mut g = guards();
    open(&mut g, at, end);
    #[cfg(feature = "diagnostics")]
    unobserve(at, end);
}

fn write_told(at: usize, len: usize) {
    #[cfg(test)]
    tests::TOLD.with(|told| told.borrow_mut().push((at, len)));
    crate::textures::events::ours(at, len);
}

pub(crate) fn our_write<R>(at: usize, len: usize, write: impl FnOnce() -> R) -> R {
    our_write_sent(at, len, write, || crate::memory::fed_heap::layer_wrote(at, len))
}

pub(crate) fn our_write_in<R>(
    at: usize,
    span: (usize, usize),
    runs: impl Iterator<Item = (usize, usize)>,
    write: impl FnOnce() -> R,
) -> R {
    let sent = || crate::memory::fed_heap::frame_pages::layer_wrote_in(at, span, runs);
    our_write_sent(at + span.0, span.1 - span.0, write, sent)
}

fn our_write_sent<R>(at: usize, len: usize, write: impl FnOnce() -> R, sent: impl FnOnce()) -> R {
    crate::memory::finals::written(at, len, true);
    crate::memory::buffer_objects::layer_writes(at, len);
    let end = at.saturating_add(len);
    let told = Writing(at, len);
    let r = {
        let _held = crate::memory::unified::held(at, len);
        let mut g = guards();
        open(&mut g, at, end);
        #[cfg(feature = "diagnostics")]
        unobserve(at, end);
        write()
    };
    drop(told);
    sent();
    r
}

pub fn kernel_write_begins(at: usize, len: usize) {
    crate::memory::wc_heap::commit_on_use::before_kernel_write(at, len);
    write_begins(at, len);
}

pub fn kernel_writes_later(at: usize, len: usize) {
    crate::memory::shadow::object_bytes_come_late(at, len);
}

pub fn kernel_wrote(at: usize, len: usize) {
    crate::memory::shadow::object_bytes_changed(at, len);
    write_told(at, len);
}

pub(crate) static REMAPS: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

pub(crate) static VIEW_CALLS: [std::sync::atomic::AtomicU64; 12] = [const { std::sync::atomic::AtomicU64::new(0) }; 12];
static CHANGED: [std::sync::atomic::AtomicUsize; 2] =
    [std::sync::atomic::AtomicUsize::new(usize::MAX), std::sync::atomic::AtomicUsize::new(0)];

#[derive(Clone, Copy)]
pub enum ViewShort {
    Section,
    Place,
    Placeholders,
    Joined,
}

pub fn title_memory_view_short(why: ViewShort, n: usize) {
    let i = match why {
        ViewShort::Section => 8,
        ViewShort::Place => 9,
        ViewShort::Placeholders => 10,
        ViewShort::Joined => 11,
    };
    VIEW_CALLS[i].fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
}
pub(crate) static VIEWS_ALIVE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn title_memory_view_call(map: bool, pages: usize, alive: usize) {
    use std::sync::atomic::Ordering::Relaxed;
    let i = if map { 0 } else { 2 };
    VIEW_CALLS[i].fetch_add(1, Relaxed);
    VIEW_CALLS[i + 1].fetch_add(pages as u64, Relaxed);
    VIEWS_ALIVE.store(alive as u64, Relaxed);
}

pub fn title_memory_view_cut(again: usize) {
    use std::sync::atomic::Ordering::Relaxed;
    VIEW_CALLS[4].fetch_add(1, Relaxed);
    VIEW_CALLS[5].fetch_add(again as u64, Relaxed);
}

thread_local! {
    static CHANGING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn install_gap() {
    use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn on_gap(info: *mut EXCEPTION_POINTERS) -> i32 {
        let r = unsafe { &*(*info).ExceptionRecord };
        if r.ExceptionCode != EXCEPTION_ACCESS_VIOLATION as NTSTATUS || r.NumberParameters < 2 {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        if CHANGING.get() != 0 {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        use std::sync::atomic::Ordering::Relaxed;
        let (what, at) = (r.ExceptionInformation[0], r.ExceptionInformation[1]);
        const READ: usize = 0;
        const WRITE: usize = 1;
        if (what != READ && what != WRITE) || at < CHANGED[0].load(Relaxed) || at >= CHANGED[1].load(Relaxed) {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let mut list = SPANS.list();
        if list.changing(at) {
            while list.changing(at) {
                list = SPANS.wait(list, crate::diag::stall::Doing::Handler, at);
            }
            drop(list);
            VIEW_CALLS[6].fetch_add(1, Relaxed);
            return EXCEPTION_CONTINUE_EXECUTION;
        }
        let again = accessible(at, what == WRITE);
        drop(list);
        if again {
            VIEW_CALLS[7].fetch_add(1, Relaxed);
            EXCEPTION_CONTINUE_EXECUTION
        } else {
            EXCEPTION_CONTINUE_SEARCH
        }
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        AddVectoredExceptionHandler(1, Some(on_gap));
    });
}

pub struct Remapping {
    _held: spans::Entry,
    since: std::time::Instant,
}

impl Drop for Remapping {
    fn drop(&mut self) {
        REMAPS[2].fetch_add(self.since.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
        CHANGING.set(CHANGING.get().saturating_sub(1));
    }
}

pub fn title_memory_remapping(at: usize, len: usize) -> Remapping {
    use std::sync::atomic::Ordering::Relaxed;
    faults_wait_over(at, len);
    CHANGING.set(CHANGING.get() + 1);
    let started = std::time::Instant::now();
    let held = SPANS.change(at, at.saturating_add(len));
    REMAPS[0].fetch_add(1, Relaxed);
    REMAPS[1].fetch_add(started.elapsed().as_micros() as u64, Relaxed);
    Remapping {
        _held: held,
        since: std::time::Instant::now(),
    }
}

fn faults_wait_over(at: usize, len: usize) {
    use std::sync::atomic::Ordering::Relaxed;
    install_gap();
    CHANGED[0].fetch_min(at, Relaxed);
    CHANGED[1].fetch_max(at.saturating_add(len), Relaxed);
}

pub(crate) struct Moving(#[allow(dead_code)] spans::Entry);

impl Drop for Moving {
    fn drop(&mut self) {
        CHANGING.set(CHANGING.get().saturating_sub(1));
    }
}

pub(crate) fn title_memory_moving(at: usize, len: usize, most: std::time::Duration) -> Option<Moving> {
    faults_wait_over(at, len);
    let moving = SPANS.change_within(at, at.saturating_add(len), most)?;
    CHANGING.set(CHANGING.get() + 1);
    unguarded(at, len);
    Some(Moving(moving))
}

pub(crate) fn moves_end(at: usize, len: usize) -> bool {
    SPANS.ended_over(at, at.saturating_add(len))
}

pub struct Reading(#[allow(dead_code)] spans::Read);

pub fn title_memory_reading(at: usize, len: usize) -> Reading {
    Reading(SPANS.read(spans::own_slot(), at, at.saturating_add(len)))
}

pub fn title_memory_reading_now(at: usize, len: usize) -> Option<Reading> {
    SPANS.read_now(spans::own_slot(), at, at.saturating_add(len)).map(Reading)
}

pub fn title_memory_remapped(at: usize, len: usize) {
    super::census_paths::remapped(at, len);
    crate::memory::finals::remapped(at, len);
    #[cfg(feature = "diagnostics")]
    let _counted = crate::diag::vm_calls::remapped(len);
    unguarded(at, len);
}

pub fn title_memory_view_again(at: usize, len: usize) {
    unguarded(at, len);
}

fn unguarded(at: usize, len: usize) {
    crate::textures::views::title_pages::views_gone(at, len);
    let range = at / BLOCK..at.saturating_add(len).div_ceil(BLOCK);
    #[cfg(feature = "diagnostics")]
    if crate::diag::title_writers::observing() {
        OBSERVED.lock().unwrap_or_else(|e| e.into_inner()).retain(|block, _| !range.contains(block));
    }
    let (first, last) = (range.start, range.end);
    let mut g = guards();
    g.absent.clear_span(first, last);
    g.views.clear_span(first, last);
    if g.protected.is_bits() && g.alias.is_empty() && g.alias_of.is_empty() {
        let _given_up = g.protected.clear_span(first, last);
        g.clean.clear_span(first, last);
        #[cfg(feature = "diagnostics")]
        crate::diag::vm_calls::guards_given_up(_given_up);
    } else {
        for block in g.protected.listed(first, last) {
            g.protected.remove(block);
            g.clean.remove(block);
            let _opened = release_aliases(&mut g, block);
            #[cfg(feature = "diagnostics")]
            crate::diag::vm_calls::aliases_released(_opened);
        }
        if g.protected.is_bits() {
            g.protected.clear_span(first, last);
            g.clean.clear_span(first, last);
        }
    }
    let aliases: Vec<usize> = g.alias.range(range).map(|(&a, _)| a).collect();
    for a in aliases {
        let Some(shown) = g.alias.remove(&a) else {
            continue;
        };
        for block in shown.iter() {
            if let Some(set) = g.alias_of.get_mut(&block) {
                set.remove(a);
                if set.is_empty() {
                    g.alias_of.remove(&block);
                }
            }
        }
    }
}

fn install() {
    use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH,
        EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn on_write(info: *mut EXCEPTION_POINTERS) -> i32 {
        let r = unsafe { &*(*info).ExceptionRecord };
        const WRITE: usize = 1;
        if r.ExceptionCode != EXCEPTION_ACCESS_VIOLATION as NTSTATUS
            || r.NumberParameters < 2
            || r.ExceptionInformation[0] != WRITE
        {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let at = r.ExceptionInformation[1];
        let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::Handler, at as u64);
        let mut g = guards();
        #[cfg(feature = "diagnostics")]
        let observed = unobserve(at, at + 1);
        if open(&mut g, at, at + 1) {
            drop(g);
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::add(crate::diag::copy_counts::C::GuardFaults, 1);
            #[cfg(feature = "diagnostics")]
            {
                *FAULTED.lock().unwrap_or_else(|e| e.into_inner()).entry(at / BLOCK).or_insert(0) += 1;
                crate::diag::title_writers::fault(unsafe { (*info).ContextRecord }, at);
            }
            return EXCEPTION_CONTINUE_EXECUTION;
        }
        #[cfg(feature = "diagnostics")]
        if observed {
            drop(g);
            crate::diag::title_writers::fault(unsafe { (*info).ContextRecord }, at);
            return EXCEPTION_CONTINUE_EXECUTION;
        }
        if writable(at) {
            EXCEPTION_CONTINUE_EXECUTION
        } else {
            EXCEPTION_CONTINUE_SEARCH
        }
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        AddVectoredExceptionHandler(1, Some(on_write));
    });
}

#[cfg(feature = "diagnostics")]
static OBSERVED: Mutex<BTreeMap<usize, u32>> = Mutex::new(BTreeMap::new());

#[cfg(feature = "diagnostics")]
pub(crate) fn observe(start: usize, end: usize) {
    use windows_sys::Win32::System::Memory::{PAGE_READONLY, PAGE_READWRITE, VirtualProtect};
    if !crate::diag::title_writers::observing() || start >= end {
        return;
    }
    let g = guards();
    let mut observed = OBSERVED.lock().unwrap_or_else(|e| e.into_inner());
    for block in start / BLOCK..end.div_ceil(BLOCK) {
        if g.protected.contains(block)
            || g.absent.contains(block)
            || g.views.contains(block)
            || observed.contains_key(&block)
        {
            continue;
        }
        let mut old = 0;
        if unsafe { VirtualProtect((block * BLOCK) as *const _, BLOCK, PAGE_READONLY, &mut old) } == 0 {
            continue;
        }
        if old == PAGE_READWRITE {
            observed.insert(block, old);
        } else {
            unsafe { VirtualProtect((block * BLOCK) as *const _, BLOCK, old, &mut old) };
        }
    }
}

#[cfg(feature = "diagnostics")]
fn unobserve(start: usize, end: usize) -> bool {
    use windows_sys::Win32::System::Memory::VirtualProtect;
    if !crate::diag::title_writers::observing() {
        return false;
    }
    let mut observed = OBSERVED.lock().unwrap_or_else(|e| e.into_inner());
    let blocks: Vec<(usize, u32)> = observed.range(start / BLOCK..end.div_ceil(BLOCK)).map(|(&b, &p)| (b, p)).collect();
    for &(block, protection) in &blocks {
        observed.remove(&block);
        let mut old = 0;
        unsafe { VirtualProtect((block * BLOCK) as *const _, BLOCK, protection, &mut old) };
    }
    !blocks.is_empty()
}

#[cfg(feature = "diagnostics")]
static FAULTED: Mutex<std::collections::BTreeMap<usize, u64>> = Mutex::new(std::collections::BTreeMap::new());

fn accessible(at: usize, write: bool) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READONLY, PAGE_READWRITE,
        VirtualQuery,
    };
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let n = unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) };
    let can = match info.Protect {
        PAGE_READWRITE | PAGE_EXECUTE_READWRITE => true,
        PAGE_READONLY | PAGE_EXECUTE_READ => !write,
        _ => false,
    };
    n != 0 && info.State == MEM_COMMIT && can
}

fn writable(at: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualQuery,
    };
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let n = unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) };
    n != 0 && info.State == MEM_COMMIT && info.Protect == PAGE_READWRITE
}

#[cfg(feature = "diagnostics")]
pub(crate) mod calls {
    use std::collections::{BTreeSet, HashMap};
    use std::sync::Mutex;

    use super::PAGE;

    static CALLS: Mutex<Option<HashMap<(u8, usize, usize, bool), u64>>> = Mutex::new(None);

    type Covered = HashMap<(usize, usize), (BTreeSet<(usize, usize)>, bool)>;
    static COVERED: Mutex<Option<Covered>> = Mutex::new(None);

    const SPANS: usize = 4;

    pub(super) fn note(site: u8, first: usize, last: usize, failed: bool) {
        let mut map = CALLS.lock().unwrap_or_else(|e| e.into_inner());
        *map.get_or_insert_with(HashMap::new).entry((site, first, last, failed)).or_insert(0) += 1;
    }

    pub(super) fn covered(first: usize, last: usize, start: usize, end: usize) {
        let mut map = COVERED.lock().unwrap_or_else(|e| e.into_inner());
        let (spans, more) = map.get_or_insert_with(HashMap::new).entry((first, last)).or_default();
        if spans.len() < SPANS || spans.contains(&(start, end)) {
            spans.insert((start, end));
        } else {
            *more = true;
        }
    }

    pub(super) fn covering(ahead: &[(usize, usize)], ranges: &[(usize, usize)]) {
        for &(start, end) in ranges {
            if start >= end {
                continue;
            }
            let (first, last) = (start / PAGE, end.div_ceil(PAGE));
            if let Some(&(a, b)) = ahead.iter().find(|&&(a, b)| a <= first && last <= b) {
                covered(a, b, start, end);
            }
        }
    }

    fn span_words(start: usize, end: usize) -> String {
        let at = format!("{start:#x}+{:#x}", end - start);
        match crate::memory::buffer_objects::seen::holding(start) {
            Some(d) if d.start == start && d.len == end - start => format!("{at}, the creation of {}", d.words()),
            Some(d) => format!("{at}, in the creation of {}", d.words()),
            None => format!("{at}, in no creation"),
        }
    }

    pub(crate) fn report(frames: f64) {
        let Some(map) = CALLS.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        let covered = COVERED.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
        let total: u64 = map.values().sum();
        let mut rows: Vec<_> = map.into_iter().collect();
        rows.sort_by_key(|&(k, n)| (std::cmp::Reverse(n), k));
        let distinct = rows.len();
        let words: Vec<String> = rows
            .iter()
            .take(16)
            .map(|&((site, first, last, failed), n)| {
                let (start, len) = (first * PAGE, (last - first) * PAGE);
                let copies = match covered.get(&(first, last)) {
                    Some((spans, more)) if !spans.is_empty() => format!(
                        "copies {}{}",
                        spans.iter().map(|&(a, b)| span_words(a, b)).collect::<Vec<_>>().join(" | "),
                        if *more { " | and others" } else { "" },
                    ),
                    _ => "no copy named".to_owned(),
                };
                format!(
                    "{:.2} a frame {start:#x}+{len:#x} {} ({}{}; {copies})",
                    n as f64 / frames,
                    if site == 0 { "in the submission's one asking" } else { "by a refresh alone" },
                    crate::memory::regions::describe(crate::memory::regions::base_of(start)),
                    if failed { ", refused by the kernel" } else { "" },
                )
            })
            .collect();
        tracing::debug!(
            "  write watch calls by the range asked, per frame {:.1} over {distinct} distinct ranges; the most asked: {}",
            total as f64 / frames,
            words.join("; "),
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;

    std::thread_local! {
        pub(super) static TOLD: RefCell<Vec<(usize, usize)>> = const { RefCell::new(Vec::new()) };
    }

    fn told() -> Vec<(usize, usize)> {
        TOLD.with(|told| std::mem::take(&mut *told.borrow_mut()))
    }

    pub(crate) struct Watched {
        pub(crate) at: usize,
        pub(crate) len: usize,
    }

    impl Watched {
        pub(crate) fn new(len: usize) -> Watched {
            use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
            const MEM_WRITE_WATCH: u32 = 0x20_0000;
            let at = unsafe {
                VirtualAlloc(std::ptr::null(), len, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE)
            };
            assert!(!at.is_null(), "no write-watched memory: {}", std::io::Error::last_os_error());
            let memory = Watched { at: at as usize, len };
            (0..len).step_by(KERNEL_PAGE).for_each(|offset| memory.write(offset, 0));
            memory
        }

        pub(crate) fn write(&self, offset: usize, value: u8) {
            assert!(offset < self.len);
            unsafe { ((self.at + offset) as *mut u8).write_volatile(value) };
        }
    }

    impl Drop for Watched {
        fn drop(&mut self) {
            use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
            unsafe { VirtualFree(self.at as *mut _, 0, MEM_RELEASE) };
        }
    }

    #[test]
    fn one_asking_never_dates_a_write_before_the_asking_it_followed() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        const ROUNDS: usize = 4_000;
        let memory = Watched::new((AHEAD_GAP + 8) * PAGE);
        let (alone, near) = (memory.at, memory.at + (AHEAD_GAP + 2) * PAGE);
        let ranges = [(alone, alone + PAGE), (near, near + PAGE), (near + 3 * PAGE, near + 4 * PAGE)];
        let (begun, ended) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let reach = |round: &AtomicUsize, i: usize| {
            while round.load(Ordering::Acquire) < i {
                std::thread::yield_now();
            }
        };
        let missed = std::thread::scope(|s| {
            s.spawn(|| {
                for i in 1..=ROUNDS {
                    reach(&begun, i);
                    ask_once(&ranges);
                    ask_once_end();
                    ended.store(i, Ordering::Release);
                }
            });
            let mut written = Vec::new();
            let mut missed = None;
            for i in 1..=ROUNDS {
                begun.store(i, Ordering::Release);
                for _ in 0..i % 256 {
                    std::hint::spin_loop();
                }
                let asked = writes_into(alone, alone + PAGE, &mut written).expect("write-watched");
                memory.write(0, i as u8);
                reach(&ended, i);
                writes_into(alone, alone + PAGE, &mut written).expect("write-watched");
                if !written.iter().any(|&(_, at)| at > asked) {
                    missed = Some((i, asked, written));
                    break;
                }
            }
            begun.store(ROUNDS, Ordering::Release);
            missed
        });
        assert_eq!(missed, None, "a write made after an asking, dated before it (round, asking, pages)");
    }

    #[test]
    fn known_views_and_empty_ranges_are_never_asked_about() {
        let memory = Watched::new(8 * PAGE);
        let first = memory.at / PAGE;
        let of = |page: usize| (memory.at + page * PAGE, memory.at + (page + 1) * PAGE);
        guards().views.insert_span(first + 2, first + 3);
        let pieces = pieces_to_ask(&[of(5), of(2), (memory.at + PAGE, memory.at + PAGE), of(0)]);
        guards().views.remove(first + 2);
        assert_eq!(pieces, [(first, first + 1), (first + 5, first + 6)]);
    }

    #[test]
    fn our_write_tells_the_texture_events_after_the_bytes_are_in() {
        let mut bytes = vec![0x11u8; 256];
        let (at, len) = (bytes.as_mut_ptr() as usize, bytes.len());
        told();
        let r = our_write(at, len, || {
            assert!(told().is_empty(), "told before the write ended");
            bytes.fill(0xAA);
            7
        });
        assert_eq!(r, 7);
        assert_eq!(told(), [(at, len)]);
    }

    #[test]
    fn our_write_tells_the_texture_events_once_after_an_unwinding_write() {
        let mut bytes = vec![0x11u8; 256];
        let (at, len) = (bytes.as_mut_ptr() as usize, bytes.len());
        told();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            our_write(at, len, || {
                bytes[..len / 2].fill(0xAA);
                assert!(told().is_empty(), "told before the write ended");
                panic!("a write cut short");
            })
        }));
        assert!(outcome.is_err());
        assert_eq!(told(), [(at, len)]);
    }
}
