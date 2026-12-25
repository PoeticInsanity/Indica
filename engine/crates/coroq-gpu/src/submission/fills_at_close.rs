// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(feature = "diagnostics")]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[cfg(feature = "diagnostics")]
static CLOSE_COUNTERS: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];

#[cfg(feature = "diagnostics")]
mod at {
    pub(super) const RUN_AT_CLOSE: usize = 0;
    pub(super) const RUN_BYTES: usize = 1;
    pub(super) const RUN_US: usize = 2;
    pub(super) const CLOSES_WITH_FILLS: usize = 3;
    pub(super) const DEFERRED_OUTSIDE_POOL: usize = 4;
    pub(super) const DEFERRED: usize = 5;
    pub(super) const DEFERRED_BYTES: usize = 6;
    pub(super) const NEVER_CLOSED: usize = 7;
    pub(super) const CHECKED: usize = 8;
    pub(super) const MISMATCHED: usize = 9;
    pub(super) const MISMATCHED_BYTES: usize = 10;
}

#[cfg(feature = "diagnostics")]
fn add(i: usize, n: u64) {
    CLOSE_COUNTERS[i].fetch_add(n, Relaxed);
}

#[derive(Default)]
pub(crate) struct AtClose {
    fills: Vec<(usize, usize, usize)>,
    #[cfg(feature = "diagnostics")]
    kept: Vec<u8>,
    #[cfg(feature = "diagnostics")]
    copied: Vec<(usize, usize, usize)>,
}

impl AtClose {
    pub(crate) fn hold(&mut self, dst: usize, src: usize, len: usize, from: crate::host::StepFrom) -> bool {
        if from != crate::host::StepFrom::FillTable {
            return false;
        }
        if !crate::memory::regions::in_execute_read(src, len) {
            #[cfg(feature = "diagnostics")]
            {
                add(at::DEFERRED_OUTSIDE_POOL, 1);
                add(at::DEFERRED, 1);
                add(at::DEFERRED_BYTES, len as u64);
            }
            return false;
        }
        self.fills.push((dst, src, len));
        true
    }

    pub(crate) fn run(&mut self, closed: bool) {
        if self.fills.is_empty() {
            return;
        }
        let _zone = coroq_telemetry::zone!("list: fills of table constant views at the close");
        let _census = crate::memory::census_paths::closing(closed);
        let mut card = crate::memory::fed_heap::frame_pages::read_together();
        #[cfg(feature = "diagnostics")]
        {
            let started = std::time::Instant::now();
            for &(dst, src, len) in &self.fills {
                let read = crate::memory::safe_copy::step();
                let offset = self.kept.len();
                self.kept.resize(offset + len, 0);
                let kept = self.kept[offset..].as_mut_ptr();
                if !card.as_mut().is_some_and(|card| card.read(src, kept, len)) {
                    crate::host::copy_mapped(kept, src as *const u8, len, false);
                }
                unsafe { std::ptr::copy_nonoverlapping(self.kept[offset..].as_ptr(), dst as *mut u8, len) };
                self.copied.push((src, len, offset));
                crate::memory::safe_copy::count_step(crate::host::StepFrom::FillTable, read.how(), len);
                drop(read);
                add(if closed { at::RUN_BYTES } else { at::DEFERRED_BYTES }, len as u64);
            }
            let n = self.fills.len() as u64;
            if closed {
                add(at::RUN_AT_CLOSE, n);
                add(at::CLOSES_WITH_FILLS, 1);
                add(at::RUN_US, started.elapsed().as_micros() as u64);
            } else {
                add(at::NEVER_CLOSED, n);
                add(at::DEFERRED, n);
            }
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            let _ = closed;
            if let Some(card) = &mut card {
                card.read_all(&mut self.fills);
            }
            self.copy_batched();
        }
        self.fills.clear();
    }

    #[cfg(not(feature = "diagnostics"))]
    fn copy_batched(&self) {
        let in_place = |failed: &mut Vec<usize>| {
            for (i, &(dst, src, len)) in self.fills.iter().enumerate() {
                if len > 0 && !crate::memory::safe_copy::copy_known(src as *const u8, dst as *mut u8, len) {
                    failed.push(i);
                }
            }
        };
        let mut failed = Vec::new();
        let batched = match source_bounds(&self.fills) {
            None => true,
            Some((from, span)) if crate::memory::regions::touches_taken(from, span) => false,
            Some((from, span)) if crate::memory::regions::in_committed_heap(from, span) => {
                in_place(&mut failed);
                true
            }
            Some((from, span)) => match crate::memory::watch::title_memory_reading_now(from, span) {
                Some(_held) if crate::textures::views::title_pages::shown(from, span) => {
                    in_place(&mut failed);
                    true
                }
                _ => false,
            },
        };
        if !batched {
            for &(dst, src, len) in &self.fills {
                let _read = crate::memory::safe_copy::step();
                crate::host::copy_mapped(dst as *mut u8, src as *const u8, len, false);
            }
        } else {
            for i in failed {
                let (dst, src, len) = self.fills[i];
                let _read = crate::memory::safe_copy::step();
                crate::host::copy_mapped(dst as *mut u8, src as *const u8, len, false);
            }
        }
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn check(&mut self) {
        if self.copied.is_empty() {
            return;
        }
        static WARNED: AtomicU64 = AtomicU64::new(0);
        let mut now: Vec<u8> = Vec::new();
        for &(src, len, offset) in &self.copied {
            now.clear();
            now.resize(len, 0);
            let read = crate::memory::safe_copy::step();
            crate::host::copy_mapped(now.as_mut_ptr(), src as *const u8, len, false);
            drop(read);
            add(at::CHECKED, 1);
            let then = &self.kept[offset..offset + len];
            if then != now.as_slice() {
                let differ = then.iter().zip(&now).filter(|(a, b)| a != b).count();
                let first = then.iter().zip(&now).position(|(a, b)| a != b).unwrap_or(0);
                add(at::MISMATCHED, 1);
                add(at::MISMATCHED_BYTES, differ as u64);
                if WARNED.fetch_add(1, Relaxed) < 16 {
                    tracing::warn!(
                        "fills of table constant views: one filled at its list's close differs from its source at \
                         submission: {src:#x}+{len:#x}, {differ} bytes, the first at +{first:#x} ({}) (the first 16)",
                        crate::memory::regions::describe(crate::memory::regions::base_of(src))
                    );
                }
            }
        }
        self.kept.clear();
        self.copied.clear();
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.fills.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn held_for_test(&self) -> &[(usize, usize, usize)] {
        &self.fills
    }

    pub(crate) fn reuse(&mut self) {
        use crate::host::Reuse;
        self.fills.reuse();
        #[cfg(feature = "diagnostics")]
        {
            self.kept.reuse();
            self.copied.reuse();
        }
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn line(frames: f64) {
    let c: Vec<f64> = CLOSE_COUNTERS.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    let f = |i: usize| c[i] / frames;
    if f(at::RUN_AT_CLOSE) + f(at::DEFERRED) == 0.0 {
        return;
    }
    let check = format!(
        "; check: {:.0} compared with their source at submission, {:.1} different ({:.0} bytes)",
        f(at::CHECKED),
        f(at::MISMATCHED),
        f(at::MISMATCHED_BYTES)
    );
    tracing::debug!(
        "  fills of table constant views per frame: {:.0} done at their list's close ({:.2} MB, {:.2} ms summed over the \
         recording threads, at {:.0} closes); {:.0} left to the submission ({:.2} MB): {:.0} with the source \
         outside the transient pool, {:.0} held for a close that did not come{check}",
        f(at::RUN_AT_CLOSE),
        f(at::RUN_BYTES) / 1e6,
        f(at::RUN_US) / 1e3,
        f(at::CLOSES_WITH_FILLS),
        f(at::DEFERRED),
        f(at::DEFERRED_BYTES) / 1e6,
        f(at::DEFERRED_OUTSIDE_POOL),
        f(at::NEVER_CLOSED),
    );
}

#[cfg_attr(feature = "diagnostics", allow(dead_code))]
fn source_bounds(fills: &[(usize, usize, usize)]) -> Option<(usize, usize)> {
    let mut from = usize::MAX;
    let mut to = 0usize;
    for &(_, src, len) in fills {
        if len > 0 {
            from = from.min(src);
            to = to.max(src.saturating_add(len));
        }
    }
    (to > from).then(|| (from, to - from))
}

#[cfg(test)]
#[test]
fn the_span_runs_from_the_lowest_source_to_the_highest_end() {
    assert_eq!(source_bounds(&[]), None);
    assert_eq!(source_bounds(&[(1, 0x5000, 0), (2, 0x9000, 0)]), None);
    assert_eq!(source_bounds(&[(1, 0x5000, 0x100)]), Some((0x5000, 0x100)));
    assert_eq!(
        source_bounds(&[(1, 0x8000, 0x40), (2, 0x5000, 0x100), (3, 0x1000, 0), (4, 0x6000, 0x1000)]),
        Some((0x5000, 0x3040))
    );
    assert_eq!(source_bounds(&[(1, usize::MAX - 4, 16)]), Some((usize::MAX - 4, 4)));
}
