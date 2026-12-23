// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub const PAGE: usize = 4096;
const CAP_LEAST: usize = 64 << 20;
const CAP_MOST: usize = 1 << 30;
const QUOTA_STEP: usize = 64 << 20;
const SAMPLES_MOST: usize = 16_384;
const SLEEP_LOST_MS: f64 = 4.0;
const LOOK_EVERY: Duration = Duration::from_millis(500);
const LOOK_LEAST_OFTEN: Duration = Duration::from_secs(8);
const LOOK_PAGES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Heap,
    Opus,
    Dsp,
}

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_AUDIO_RESIDENT").ok().as_deref());
        tracing::info!(
            on,
            cap_mb = cap() >> 20,
            "audio memory: the title's sound kept in the working set, the APU heap, the Opus blocks and the DSP base \
             (COROQ_AUDIO_RESIDENT)"
        );
        on
    })
}

pub fn used_only() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_AUDIO_RESIDENT_USED").ok().as_deref());
        tracing::info!(
            on,
            "audio memory: a page is kept once the title has used it, by a thread of ours, not a whole block while the \
             title waits for it (COROQ_AUDIO_RESIDENT_USED)"
        );
        on
    })
}

pub fn switch_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn cap_for(physical: u64) -> usize {
    usize::try_from(physical / 32)
        .unwrap_or(usize::MAX)
        .clamp(CAP_LEAST, CAP_MOST)
}

pub fn whole_pages(at: usize, len: usize) -> Option<(usize, usize)> {
    let start = at.checked_next_multiple_of(PAGE)?;
    let end = at.checked_add(len)? & !(PAGE - 1);
    (end > start).then(|| (start, end - start))
}

pub fn sample_pages(ranges: &[(usize, usize)], most: usize) -> Vec<usize> {
    let pages: usize = ranges.iter().map(|&(_, len)| len / PAGE).sum();
    let stride = pages.div_ceil(most.max(1)).max(1);
    let mut out = Vec::with_capacity(pages / stride + ranges.len());
    for &(start, len) in ranges {
        out.extend((0..len / PAGE).step_by(stride).map(|i| start + i * PAGE));
    }
    out
}

struct Pages {
    start: usize,
    count: usize,
    held: Vec<u64>,
}

impl Pages {
    fn new(start: usize, bytes: usize) -> Self {
        let count = bytes / PAGE;
        Self {
            start,
            count,
            held: vec![0; count.div_ceil(64)],
        }
    }

    fn at(&self, page: usize) -> usize {
        self.start + page * PAGE
    }

    fn holds(&self, page: usize) -> bool {
        self.held[page / 64] >> (page % 64) & 1 == 1
    }

    fn hold(&mut self, run: Range<usize>) {
        for page in run {
            self.held[page / 64] |= 1 << (page % 64);
        }
    }
}

fn runs(pages: impl Iterator<Item = usize>) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for page in pages {
        match out.last_mut() {
            Some(run) if run.end == page => run.end += 1,
            _ => out.push(page..page + 1),
        }
    }
    out
}

enum Locked {
    No,
    Whole(usize, usize),
    Used(Pages),
}

struct Entry {
    len: usize,
    kind: Kind,
    locked: Locked,
}

struct Registry {
    blocks: BTreeMap<usize, Entry>,
    locked: usize,
    quota_added: usize,
}

impl Registry {
    fn promise(&mut self, bytes: usize) -> Option<usize> {
        if self.locked + bytes > cap() {
            if REFUSED.fetch_add(1, Relaxed) == 0 {
                tracing::info!(
                    cap_mb = cap() >> 20,
                    "audio memory: the cap is reached; what comes later is not locked"
                );
            }
            return None;
        }
        self.locked += bytes;
        let need = self.locked + QUOTA_STEP / 4;
        let raise = match need.saturating_sub(self.quota_added) {
            0 => 0,
            more => more.max(QUOTA_STEP),
        };
        self.quota_added += raise;
        Some(raise)
    }
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    blocks: BTreeMap::new(),
    locked: 0,
    quota_added: 0,
});

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

static REFUSED: AtomicU64 = AtomicU64::new(0);
static LOCK_NANOS: AtomicU64 = AtomicU64::new(0);
static LOCK_WORST_NANOS: AtomicU64 = AtomicU64::new(0);
static TIMER_ASKED: AtomicU64 = AtomicU64::new(0);
static FAULTS_BEFORE: AtomicU64 = AtomicU64::new(u64::MAX);
static PHYSICAL: AtomicUsize = AtomicUsize::new(0);

fn physical() -> usize {
    let mut physical = PHYSICAL.load(Relaxed);
    if physical == 0 {
        physical = host::physical_bytes().unwrap_or(16 << 30);
        PHYSICAL.store(physical, Relaxed);
    }
    physical
}

fn cap() -> usize {
    cap_for(physical() as u64)
}

fn maximum_for(min: usize, max: usize, held_to_it: bool, physical: usize) -> usize {
    let least = max.max(min.saturating_add(16 * PAGE));
    if held_to_it { least } else { least.max(physical) }
}

pub fn track(at: *const u8, len: usize, kind: Kind) {
    let at = at as usize;
    if at == 0 || len == 0 {
        return;
    }
    let pages = if on() && kind != Kind::Dsp {
        whole_pages(at, len)
    } else {
        None
    };
    let used = pages.is_some() && used_only();
    let promised = {
        let mut r = registry();
        let locked = match pages {
            Some((start, bytes)) if used => Locked::Used(Pages::new(start, bytes)),
            _ => Locked::No,
        };
        r.blocks.insert(at, Entry { len, kind, locked });
        pages
            .filter(|_| !used)
            .and_then(|(start, bytes)| Some((start, bytes, r.promise(bytes)?)))
    };
    if used {
        watch();
    }
    let Some((start, bytes, raise)) = promised else {
        return;
    };
    let locked = lock_timed(start, bytes, raise);
    let mut r = registry();
    match r.blocks.get_mut(&at) {
        Some(e) if locked => e.locked = Locked::Whole(start, bytes),
        _ => {
            r.locked -= bytes;
            if locked {
                drop(r);
                host::unlock(start, bytes);
            }
        }
    }
}

fn lock_timed(start: usize, bytes: usize, raise: usize) -> bool {
    let begun = Instant::now();
    if raise > 0 {
        host::raise_minimum(raise, physical());
    }
    let locked = host::lock(start, bytes);
    let nanos = begun.elapsed().as_nanos() as u64;
    LOCK_NANOS.fetch_add(nanos, Relaxed);
    LOCK_WORST_NANOS.fetch_max(nanos, Relaxed);
    if !locked && REFUSED.fetch_add(1, Relaxed) == 0 {
        tracing::warn!(
            bytes,
            "audio memory: Windows refused to keep a block in the working set"
        );
    }
    locked
}

pub fn untrack(at: *const u8) {
    let Some(entry) = registry().blocks.remove(&(at as usize)) else {
        return;
    };
    let ranges = match entry.locked {
        Locked::No => return,
        Locked::Whole(start, bytes) => vec![(start, bytes)],
        Locked::Used(pages) => runs((0..pages.count).filter(|&i| pages.holds(i)))
            .into_iter()
            .map(|run| (pages.at(run.start), run.len() * PAGE))
            .collect(),
    };
    for &(start, bytes) in &ranges {
        host::unlock(start, bytes);
    }
    registry().locked -= ranges.iter().map(|&(_, bytes)| bytes).sum::<usize>();
}

struct Pause {
    over: Mutex<bool>,
    ended: Condvar,
}

impl Pause {
    const fn new() -> Self {
        Self {
            over: Mutex::new(false),
            ended: Condvar::new(),
        }
    }

    fn end(&self) {
        *self.over.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.ended.notify_one();
    }

    fn lasts(&self, most: Duration) {
        let over = self.over.lock().unwrap_or_else(|e| e.into_inner());
        let (mut over, _) = self
            .ended
            .wait_timeout_while(over, most, |over| !*over)
            .unwrap_or_else(|e| e.into_inner());
        *over = false;
    }
}

static BETWEEN_LOOKS: Pause = Pause::new();

fn watch() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        coroq_gpu::memory::commit::low_ram::on_low_ram(|| BETWEEN_LOOKS.end());
        let spawned = std::thread::Builder::new()
            .name("coroq audio memory".into())
            .spawn(|| {
                let mut pause = LOOK_EVERY;
                loop {
                    BETWEEN_LOOKS.lasts(pause);
                    pause = next_pause(pause, look());
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("audio memory: nothing is kept in the working set in this run ({e})");
        }
    });
}

fn next_pause(pause: Duration, found: usize) -> Duration {
    if found > 0 {
        LOOK_EVERY
    } else {
        (pause * 2).min(LOOK_LEAST_OFTEN)
    }
}

fn look() -> usize {
    let (mut next, mut found) = (Some((0, 0)), 0);
    while let Some(from) = next {
        next = look_from(from, &mut found);
    }
    found
}

fn look_from(from: (usize, usize), found: &mut usize) -> Option<(usize, usize)> {
    let mut r = registry();
    let (at, last, count, used) = r.blocks.range(from.0..).find_map(|(&at, e)| {
        let Locked::Used(pages) = &e.locked else {
            return None;
        };
        let first = if at == from.0 { from.1 } else { 0 };
        let last = (first + LOOK_PAGES).min(pages.count);
        let open: Vec<usize> = (first..last).filter(|&i| !pages.holds(i)).collect();
        let there = host::present(&open.iter().map(|&i| pages.at(i)).collect::<Vec<_>>());
        let used = runs(
            open.into_iter()
                .zip(there)
                .filter_map(|(i, there)| there.then_some(i)),
        );
        Some((at, last, pages.count, used))
    })?;
    for run in used {
        let bytes = run.len() * PAGE;
        let raise = r.promise(bytes)?;
        let Some(Entry {
            locked: Locked::Used(pages),
            ..
        }) = r.blocks.get_mut(&at)
        else {
            break;
        };
        if !lock_timed(pages.at(run.start), bytes, raise) {
            r.locked -= bytes;
            return None;
        }
        *found += run.len();
        pages.hold(run);
    }
    Some(if last < count {
        (at, last)
    } else {
        (at + 1, 0)
    })
}

fn snapshot() -> ([usize; 3], usize, [Vec<(usize, usize)>; 3]) {
    let r = registry();
    let mut by_kind = [0usize; 3];
    let mut ranges: [Vec<(usize, usize)>; 3] = Default::default();
    for (&at, e) in &r.blocks {
        by_kind[e.kind as usize] += e.len;
        ranges[e.kind as usize].extend(whole_pages(at, e.len));
    }
    (by_kind, r.locked, ranges)
}

fn resident_words(ranges: &[Vec<(usize, usize)>; 3]) -> String {
    let mut looked = 0u64;
    let mut parts = Vec::with_capacity(3);
    for (name, kind) in [
        ("APU heap", Kind::Heap),
        ("Opus", Kind::Opus),
        ("DSP", Kind::Dsp),
    ] {
        let pages = sample_pages(&ranges[kind as usize], SAMPLES_MOST / 3);
        let share = match host::resident(&pages) {
            Some((n, of)) if of > 0 => {
                looked += of;
                format!("{:.1}%", n as f64 * 100.0 / of as f64)
            }
            _ if pages.is_empty() => "none".into(),
            _ => "unknown".into(),
        };
        let written = coroq_gpu::memory::census::on()
            .then(|| coroq_gpu::memory::census::used(&pages, true))
            .filter(|used| used.looked > 0)
            .map(|used| format!(" ({:.1}% not all zeros)", used.percent(used.written)));
        parts.push(format!("{name} {share}{}", written.unwrap_or_default()));
    }
    format!("{} ({looked} pages looked at)", parts.join(", "))
}

pub fn timer_check() -> f64 {
    let ms = (0..3).map(|_| host::sleep_1ms()).fold(f64::MAX, f64::min);
    if ms >= SLEEP_LOST_MS && timer_guard_on() {
        if TIMER_ASKED.fetch_add(1, Relaxed) == 0 {
            tracing::warn!(
                ms,
                "audio: a 1 ms sleep takes {ms:.1} ms, the 1 ms timer is gone; asked again"
            );
        }
        crate::runtime::use_console_timers();
    }
    ms
}

fn timer_guard_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch_on(std::env::var("COROQ_TIMER_GUARD").ok().as_deref()))
}

pub fn words() -> String {
    let (by_kind, locked, ranges) = snapshot();
    let registered: usize = by_kind.iter().sum();
    let resident = resident_words(&ranges);
    let (working_set, faults) = host::process_memory().unwrap_or((0, 0));
    let before = FAULTS_BEFORE.swap(faults, Relaxed);
    let faults_since = if before == u64::MAX {
        None
    } else {
        Some(faults.saturating_sub(before))
    };
    let sleep_ms = timer_check();
    let mb = |b: usize| b >> 20;
    format!(
        "{} MB registered (APU heap {}, Opus {}, DSP {}), {} MB held in the working set (cap {} MB, {}, refused {}, \
         locking {:.1} ms, the longest {:.1}), resident now {}; the process: working set {} MB, page faults {}; a 1 ms \
         sleep takes {:.1} ms (the timer asked again {})",
        mb(registered),
        mb(by_kind[Kind::Heap as usize]),
        mb(by_kind[Kind::Opus as usize]),
        mb(by_kind[Kind::Dsp as usize]),
        mb(locked),
        mb(cap()),
        if !on() {
            "off"
        } else if used_only() {
            "COROQ_AUDIO_RESIDENT on, the pages used"
        } else {
            "COROQ_AUDIO_RESIDENT on, whole blocks"
        },
        REFUSED.load(Relaxed),
        LOCK_NANOS.swap(0, Relaxed) as f64 / 1e6,
        LOCK_WORST_NANOS.swap(0, Relaxed) as f64 / 1e6,
        resident,
        working_set >> 20,
        faults_since.map_or_else(
            || "(first line)".into(),
            |n| format!("{n} since the last line")
        ),
        sleep_ms,
        TIMER_ASKED.load(Relaxed),
    )
}

mod host {
    use windows_sys::Win32::System::Memory::{
        GetProcessWorkingSetSizeEx, QUOTA_LIMITS_HARDWS_MAX_ENABLE, SetProcessWorkingSetSizeEx, VirtualLock,
        VirtualUnlock,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetPerformanceInfo, K32GetProcessMemoryInfo, K32QueryWorkingSetEx,
        PERFORMANCE_INFORMATION, PROCESS_MEMORY_COUNTERS, PSAPI_WORKING_SET_EX_INFORMATION,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, Sleep};

    pub fn physical_bytes() -> Option<usize> {
        let mut p = PERFORMANCE_INFORMATION {
            cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
            ..Default::default()
        };
        (unsafe { K32GetPerformanceInfo(&mut p, p.cb) } != 0)
            .then(|| p.PhysicalTotal.saturating_mul(p.PageSize))
    }

    pub fn raise_minimum(bytes: usize, physical: usize) {
        let (mut min, mut max, mut flags) = (0usize, 0usize, 0u32);
        if unsafe {
            GetProcessWorkingSetSizeEx(GetCurrentProcess(), &mut min, &mut max, &mut flags)
        } == 0
        {
            return;
        }
        let min = min.saturating_add(bytes);
        let held_to_it = flags & QUOTA_LIMITS_HARDWS_MAX_ENABLE != 0;
        let max = super::maximum_for(min, max, held_to_it, physical);
        if unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), min, max, flags) } == 0 {
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::warn!(
                    min_mb = min >> 20,
                    error = ?std::io::Error::last_os_error(),
                    "audio memory: the minimum working set could not be raised"
                );
            }
        }
    }

    pub fn lock(at: usize, len: usize) -> bool {
        unsafe { VirtualLock(at as *const _, len) != 0 }
    }

    pub fn unlock(at: usize, len: usize) {
        unsafe { VirtualUnlock(at as *const _, len) };
    }

    pub fn flags(pages: &[usize]) -> Option<Vec<usize>> {
        if pages.is_empty() {
            return None;
        }
        let mut info: Vec<PSAPI_WORKING_SET_EX_INFORMATION> = pages
            .iter()
            .map(|&p| PSAPI_WORKING_SET_EX_INFORMATION {
                VirtualAddress: p as *mut _,
                ..Default::default()
            })
            .collect();
        let bytes = u32::try_from(size_of_val(info.as_slice())).ok()?;
        if unsafe { K32QueryWorkingSetEx(GetCurrentProcess(), info.as_mut_ptr().cast(), bytes) }
            == 0
        {
            return None;
        }
        Some(
            info.iter()
                .map(|i| unsafe { i.VirtualAttributes.Flags })
                .collect(),
        )
    }

    pub fn present(pages: &[usize]) -> Vec<bool> {
        flags(pages)
            .unwrap_or_default()
            .iter()
            .map(|flags| flags & 1 == 1)
            .collect()
    }

    pub fn resident(pages: &[usize]) -> Option<(u64, u64)> {
        let flags = flags(pages)?;
        let valid = flags.iter().filter(|&flags| flags & 1 == 1).count();
        Some((valid as u64, flags.len() as u64))
    }

    pub fn process_memory() -> Option<(usize, u64)> {
        let mut c = PROCESS_MEMORY_COUNTERS {
            cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        (unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } != 0)
            .then(|| (c.WorkingSetSize, u64::from(c.PageFaultCount)))
    }

    pub fn sleep_1ms() -> f64 {
        let at = std::time::Instant::now();
        unsafe { Sleep(1) };
        at.elapsed().as_secs_f64() * 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCKED: usize = 1 << 22;

    #[test]
    fn pages_side_by_side_are_kept_in_one_go() {
        assert!(runs([].into_iter()).is_empty());
        assert_eq!(
            runs([3, 4, 5, 9, 11, 12].into_iter()),
            [3..6, 9..10, 11..13]
        );
    }

    #[test]
    fn the_maximum_is_the_whole_pc_unless_the_game_is_held_to_less() {
        const MB: usize = 1 << 20;
        let (own, pc) = (1_413_120, 16_384 * MB);
        assert_eq!(maximum_for(64 * MB, own, false, pc), pc);
        assert_eq!(maximum_for(64 * MB, 2 * pc, false, pc), 2 * pc);
        assert_eq!(maximum_for(64 * MB, 8_192 * MB, true, pc), 8_192 * MB);
        assert_eq!(maximum_for(64 * MB, own, true, pc), 64 * MB + 16 * PAGE);
    }

    #[test]
    fn a_larger_minimum_takes_nothing_out_of_the_pc_s_memory() {
        const PAGES: usize = 16_384;
        let mut held = vec![0u8; PAGES * PAGE];
        held.chunks_mut(PAGE).for_each(|page| page.fill(1));
        let (start, bytes) = whole_pages(held.as_ptr() as usize, held.len()).unwrap();
        let pages: Vec<usize> = (0..bytes / PAGE).map(|i| start + i * PAGE).collect();
        let there = || host::present(&pages).into_iter().filter(|&there| there).count();
        let before = there();
        assert!(before > pages.len() / 2, "{before} of {}", pages.len());
        host::raise_minimum(1 << 20, physical());
        let after = there();
        assert!(after + pages.len() / 16 >= before, "{before} pages before, {after} after");
        assert!(held.iter().all(|&byte| byte == 1));
    }

    #[test]
    fn a_look_that_finds_nothing_makes_the_next_one_later_up_to_eight_seconds() {
        let mut pause = LOOK_EVERY;
        for expected in [1, 2, 4, 8, 8] {
            pause = next_pause(pause, 0);
            assert_eq!(pause, Duration::from_secs(expected));
        }
        assert_eq!(next_pause(pause, 1), LOOK_EVERY);
    }

    #[test]
    fn a_pc_short_of_memory_has_the_next_look_come_at_once() {
        let (pause, began) = (Pause::new(), Instant::now());
        std::thread::scope(|threads| {
            threads.spawn(|| {
                std::thread::sleep(Duration::from_millis(20));
                pause.end();
            });
            pause.lasts(Duration::from_secs(600));
        });
        pause.end();
        pause.lasts(Duration::from_secs(600));
        assert!(began.elapsed() < Duration::from_secs(300));
        let again = Instant::now();
        pause.lasts(Duration::from_millis(20));
        assert!(
            again.elapsed() >= Duration::from_millis(20),
            "each end counts once"
        );
    }

    #[test]
    fn only_what_the_title_used_of_its_sound_is_kept_in_memory() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
        };
        assert!(on() && used_only());
        let bytes = 3 * LOOK_PAGES * PAGE / 2;
        let block = unsafe {
            VirtualAlloc(
                std::ptr::null(),
                bytes,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        }
        .cast::<u8>();
        assert!(!block.is_null());
        let page = |i: usize| unsafe { block.add(i * PAGE) };
        let flags = || {
            host::flags(
                &(0..bytes / PAGE)
                    .map(|i| page(i) as usize)
                    .collect::<Vec<_>>(),
            )
            .unwrap()
        };
        let locked = |flags: &[usize]| runs((0..flags.len()).filter(|&i| flags[i] & LOCKED != 0));
        track(block, bytes, Kind::Heap);
        look();
        assert!(
            flags().iter().all(|flags| flags & 1 == 0),
            "a page nobody used was brought in"
        );
        for i in [3, 4, 5, LOOK_PAGES - 1, LOOK_PAGES, LOOK_PAGES + 400] {
            unsafe { page(i).write_volatile(1) };
        }
        look();
        let expected = [
            3..6,
            LOOK_PAGES - 1..LOOK_PAGES + 1,
            LOOK_PAGES + 400..LOOK_PAGES + 401,
        ];
        let now = flags();
        assert_eq!(locked(&now), expected);
        assert_eq!(
            now.iter().filter(|&flags| flags & 1 == 1).count(),
            6,
            "and nothing else is there"
        );
        unsafe { page(7).write_volatile(1) };
        look();
        assert_eq!(locked(&flags())[1], 7..8, "used later, kept later");
        untrack(block);
        assert!(locked(&flags()).is_empty());
        unsafe { VirtualFree(block.cast(), 0, MEM_RELEASE) };
    }
}
