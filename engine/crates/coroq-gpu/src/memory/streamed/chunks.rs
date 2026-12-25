// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering, Ordering::Relaxed, fence};

use crate::memory::finals::{Class, Ended};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Windows {
    pub cpu: usize,
    pub size: usize,
    pub gpu: usize,
}

impl Windows {
    pub(crate) fn bound(&self, at: usize) -> usize {
        if at >= self.cpu && at - self.cpu < self.size { at - self.cpu + self.gpu } else { at }
    }
}

struct Published {
    generation: AtomicU64,
    cpu: AtomicUsize,
    size: AtomicUsize,
    gpu: AtomicUsize,
}

impl Published {
    const fn new() -> Self {
        Self {
            generation: AtomicU64::new(0),
            cpu: AtomicUsize::new(0),
            size: AtomicUsize::new(0),
            gpu: AtomicUsize::new(0),
        }
    }

    fn try_read(&self) -> Option<Windows> {
        let before = self.generation.load(Ordering::Acquire);
        if before & 1 != 0 {
            return None;
        }
        let w = Windows {
            cpu: self.cpu.load(Relaxed),
            size: self.size.load(Relaxed),
            gpu: self.gpu.load(Relaxed),
        };
        fence(Ordering::Acquire);
        (self.generation.load(Relaxed) == before).then_some(w)
    }

    fn read(&self) -> Windows {
        loop {
            if let Some(w) = self.try_read() {
                return w;
            }
            std::hint::spin_loop();
        }
    }

    fn publish(&self, w: Windows) -> bool {
        if self.read() == w {
            return false;
        }
        let mut seen = self.generation.load(Relaxed);
        let held = loop {
            if seen & 1 == 0 {
                match self.generation.compare_exchange_weak(
                    seen,
                    seen + 1,
                    Ordering::Acquire,
                    Relaxed,
                ) {
                    Ok(_) => break seen,
                    Err(now) => seen = now,
                }
            } else {
                std::hint::spin_loop();
                seen = self.generation.load(Relaxed);
            }
        };
        let current = Windows {
            cpu: self.cpu.load(Relaxed),
            size: self.size.load(Relaxed),
            gpu: self.gpu.load(Relaxed),
        };
        let changed = current != w;
        if changed {
            fence(Ordering::Release);
            self.cpu.store(w.cpu, Relaxed);
            self.size.store(w.size, Relaxed);
            self.gpu.store(w.gpu, Relaxed);
        }
        self.generation.store(held + 2, Ordering::Release);
        changed
    }
}

static WINDOWS: Published = Published::new();

fn windows() -> Option<Windows> {
    let w = WINDOWS.read();
    (w.size != 0).then_some(w)
}

fn note_windows(w: Windows) {
    if !WINDOWS.publish(w) {
        return;
    }
    tracing::debug!(
        cpu = format_args!("{:#x}", w.cpu),
        gpu = format_args!("{:#x}", w.gpu),
        size = format_args!("{:#x}", w.size),
        "streamed chunks: the pager's windows (a chunk's range is kept at its window-B address, which the GPU is given)"
    );
}

pub(crate) fn alias(at: usize) -> Option<usize> {
    let w = windows()?;
    let bound = w.bound(at);
    (bound != at).then_some(bound)
}

#[cfg(feature = "diagnostics")]
static TOLD: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

pub fn placed(windows: Windows, chunks: &[(usize, usize)]) {
    let _zone = coroq_telemetry::zone_fine!("streamed: chunks placed");
    note_windows(windows);
    #[cfg(feature = "diagnostics")]
    TOLD[0].fetch_add(1, Relaxed);
    let mut filtered = Vec::new();
    let chunks = valid_chunks(chunks, &mut filtered);
    let given = crate::textures::mips::placed_pages(chunks);
    crate::textures::mips::placed_arena_textures(chunks);
    for &(title, size) in chunks {
        let start = windows.bound(title);
        let Some(end) = start.checked_add(size) else { continue };
        crate::memory::finals::make(Class::Streamed, start, end, title);
    }
    give_up(&given);
}

fn valid_chunks<'a>(chunks: &'a [(usize, usize)], filtered: &'a mut Vec<(usize, usize)>) -> &'a [(usize, usize)] {
    if chunks.iter().all(|&(title, size)| title != 0 && size != 0) {
        return chunks;
    }
    filtered.extend(chunks.iter().copied().filter(|&(title, size)| title != 0 && size != 0));
    filtered
}

const RESET: &str = "COROQ_PAGES_RESET";
static GIVEN: [[AtomicU64; 4]; 2] = [const { [const { AtomicU64::new(0) }; 4] }; 2];

fn given(reset: bool, bytes: u64, spent: u64) {
    let [times, all, whole, longest] = &GIVEN[usize::from(reset)];
    times.fetch_add(1, Relaxed);
    all.fetch_add(bytes, Relaxed);
    whole.fetch_add(spent, Relaxed);
    longest.fetch_max(spent, Relaxed);
}

pub(crate) fn given_said() -> String {
    let [before, now] = GIVEN.each_ref().map(|of| of.each_ref().map(|n| n.swap(0, Relaxed)));
    let said = |[times, bytes, whole, longest]: [u64; 4]| {
        let (whole, longest) = (whole as f64 / 1e6, longest as f64 / 1e3);
        format!("{times} times, {} MB, {whole:.1} ms in all, {longest:.0} us at most", bytes >> 20)
    };
    let before = if before[0] == 0 { String::new() } else { format!("; by the call of before {}", said(before)) };
    format!("; the pages of loaded textures given back to the system {}{before} ({RESET})", said(now))
}

fn reset_first() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static TURNS: crate::diag::turns::Turns = crate::diag::turns::Turns::of(RESET);
    let on = *ON.get_or_init(|| {
        let on = std::env::var(RESET).ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "streamed memory: the pages of a texture the card has loaded {} ({RESET}: on unless 0)",
            if on { "are told no longer needed, then leave the RAM" } else { "are thrown away in one call, a slower one" }
        );
        on
    });
    on && TURNS.on()
}

pub(crate) fn give_up(pages: &[(usize, usize)]) {
    use windows_sys::Win32::System::Memory::{
        DiscardVirtualMemory, MEM_RESET, PAGE_NOACCESS, VirtualAlloc, VirtualUnlock,
    };
    let pages = &*crate::memory::unified::given_up(pages);
    if pages.is_empty() {
        return;
    }
    let _zone = coroq_telemetry::zone!("streamed: loaded textures' pages given up");
    let (began, by_reset) = (std::time::Instant::now(), reset_first());
    let (mut discarded, mut reset, mut refused) = (0u64, 0u64, 0u64);
    let decommit = crate::memory::commit::arena_decommit() || crate::memory::commit::margin::arena_decommits();
    let trim = !decommit
        && crate::memory::commit::compact::trim_textures()
        && pages
            .iter()
            .any(|&(a, b)| b.saturating_sub(a) >= crate::memory::pager::PAGE);
    let (decommitted, left) = if decommit {
        crate::memory::pager::give_up(pages)
    } else if trim {
        crate::memory::pager::give_up_large(pages)
    } else {
        (0, Vec::new())
    };
    discarded += decommitted;
    let pages = if decommit || trim { &left[..] } else { pages };
    if crate::memory::commit::margin::arena_decommit_on() {
        crate::memory::pager::note_kept(pages);
    }
    for &(a, b) in pages {
        let len = b - a;
        let not_needed = || !unsafe { VirtualAlloc(a as *const _, len, MEM_RESET, PAGE_NOACCESS) }.is_null();
        if by_reset && not_needed() {
            unsafe { VirtualUnlock(a as *const _, len) };
            reset += len as u64;
        } else if unsafe { DiscardVirtualMemory(a as *mut _, len) } == 0 {
            discarded += len as u64;
        } else if not_needed() {
            reset += len as u64;
        } else {
            refused += len as u64;
        }
    }
    crate::textures::mips::given_up(discarded, reset, refused);
    given(by_reset, discarded + reset, began.elapsed().as_nanos() as u64);
}

pub fn filled(windows: Windows, memory: usize, len: usize) {
    let _zone = coroq_telemetry::zone_fine!("streamed: filled");
    if memory == 0 || len == 0 {
        return;
    }
    note_windows(windows);
    crate::memory::streamed::card_pieces::filled(memory, len);
}

#[derive(Clone, Copy, Debug)]
pub enum Release {
    Chunk,
    InMap,
}

pub fn released(windows: Windows, title: usize, size: usize, how: Release) {
    let _zone = coroq_telemetry::zone_fine!("streamed: released");
    crate::textures::events::released(windows.bound(title), size.max(1));
    note_windows(windows);
    #[cfg(feature = "diagnostics")]
    TOLD[1].fetch_add(1, Relaxed);
    let start = windows.bound(title);
    crate::memory::finals::end(
        start,
        start.saturating_add(size.max(1)),
        match how {
            Release::Chunk => Ended::Released,
            Release::InMap => Ended::ReleasedInMap,
        },
    );
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    use crate::memory::finals::Reader;
    use crate::memory::finals::counts::*;
    let c = take(Class::Streamed);
    let told: [u64; 2] = std::array::from_fn(|i| TOLD[i].swap(0, Relaxed));
    let per = |i: usize| c[i] as f64 / frames;
    let mb = |i: usize| c[i] as f64 / 1e6 / frames;
    let (now, now_bytes) = now(Class::Streamed);
    tracing::debug!(
        "  streamed chunks: now {} final ranges, {:.1} MB; per frame {:.1} placements of \
         {:.1} chunks ({:.2} MB), {:.1} releases; ranges ended by: a placement over them {:.1}, a release {:.1}, a \
         release in a map (tiny chunks, maps going back whole) {:.1}, a copy-back of shader writes {:.2}, another write \
         of ours {:.2}; {:.2} remaps of the runtime's over final ranges (nothing ended); since the start {} ranges \
         ended by copy-backs (final ranges the GPU wrote)",
        now,
        now_bytes as f64 / 1e6,
        told[0] as f64 / frames,
        per(MADE),
        mb(MADE_BYTES),
        told[1] as f64 / frames,
        per(ENDED + Ended::Replaced as usize),
        per(ENDED + Ended::Released as usize),
        per(ENDED + Ended::ReleasedInMap as usize),
        per(ENDED + Ended::CopiedBack as usize),
        per(ENDED + Ended::Written as usize),
        per(REMAPS),
        ever(Class::Streamed, EVER_COPIED_BACK),
    );
    tracing::debug!(
        "  streamed chunks per frame, not asked and not copied because final: buffer refreshes {:.0} pieces {:.2} MB \
         ({:.0} refreshes with nothing else to do), root views by size {:.0} pieces {:.2} MB ({:.0} whole); \
         copied once: buffer refreshes {:.0} ({:.2} MB), root views by size {:.0} ({:.2} MB); root views bound with a \
         size: {:.0} inside one final range, {:.1} partly in final ranges, {:.0} in none",
        per(SKIPS),
        mb(SKIP_BYTES),
        per(SKIPPED_WHOLE),
        per(SKIPS + 1),
        mb(SKIP_BYTES + 1),
        per(SKIPPED_WHOLE + 1),
        per(UPLOADS),
        mb(UPLOAD_BYTES),
        per(UPLOADS + 1),
        mb(UPLOAD_BYTES + 1),
        per(VIEWS_INSIDE),
        per(VIEWS_PARTLY),
        per(VIEWS_OUTSIDE),
    );
    let readers = ["other readers", "buffer refreshes", "root views by size"];
    tracing::debug!(
        "  streamed chunks per frame, read from title memory inside final ranges: {}; once per generation {:.2} MB; \
         by the check {:.2} MB",
        readers.iter().enumerate().map(|(i, w)| format!("{w} {:.2} MB", mb(READ_INSIDE + i))).collect::<Vec<_>>().join(", "),
        mb(READ_INSIDE + Reader::Once as usize),
        mb(READ_INSIDE + Reader::Check as usize),
    );
}

#[cfg(test)]
mod tests {
    use super::{give_up, valid_chunks};

    #[test]
    fn a_loaded_texture_s_pages_leave_the_ram_and_those_beside_them_stay() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
        const PAGE: usize = 4096;
        let at = unsafe { VirtualAlloc(std::ptr::null(), 8 * PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
        assert_ne!(at, 0);
        let word = |page: usize| (at + page * PAGE) as *mut u64;
        (0..8).for_each(|page| unsafe { word(page).write_volatile(page as u64 + 1) });
        give_up(&[(at + PAGE, at + 4 * PAGE), (at + 6 * PAGE, at + 7 * PAGE)]);
        let pages: Vec<usize> = (0..8).map(|page| at + page * PAGE).collect();
        let there = crate::memory::census::in_ram(&pages).expect("the working set");
        assert_eq!(there, [true, false, false, false, true, true, false, true]);
        assert_eq!([0, 4, 5, 7].map(|page| unsafe { word(page).read_volatile() }), [1, 5, 6, 8]);
        (0..8).for_each(|page| unsafe { word(page).write_volatile(9) });
        assert!((0..8).all(|page| unsafe { word(page).read_volatile() } == 9));
        assert_ne!(unsafe { VirtualFree(at as *mut _, 0, MEM_RELEASE) }, 0);
    }

    #[test]
    fn valid_maps_are_borrowed_and_mixed_maps_keep_their_order() {
        let input: Vec<_> = (1..=33).map(|title| (title, 4096)).collect();
        let mut filtered = Vec::new();
        assert!(std::ptr::eq(valid_chunks(&input, &mut filtered), input.as_slice()));
        assert!(filtered.is_empty());
        let mut mixed = input.clone();
        mixed.insert(16, (0, 4096));
        mixed.push((34, 0));
        let mut filtered = Vec::new();
        assert_eq!(valid_chunks(&mixed, &mut filtered), input.as_slice());
    }
}
