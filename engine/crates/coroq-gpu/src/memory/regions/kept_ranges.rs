// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

const PAGE: usize = 16;

struct Page {
    slots: [(AtomicUsize, AtomicUsize); PAGE],
    next: OnceLock<Box<Page>>,
}

impl Page {
    const fn new() -> Self {
        Self {
            slots: [const { (AtomicUsize::new(0), AtomicUsize::new(0)) }; PAGE],
            next: OnceLock::new(),
        }
    }

    fn published_next(&self) -> &Page {
        self.next.get().expect("a published page of title heap ranges is missing")
    }
}

pub(super) struct KeptRanges {
    writer: Mutex<()>,
    published: AtomicUsize,
    first: Page,
}

impl KeptRanges {
    pub(super) const fn new() -> Self {
        Self {
            writer: Mutex::new(()),
            published: AtomicUsize::new(0),
            first: Page::new(),
        }
    }

    #[inline]
    fn ranges(&self) -> impl ExactSizeIterator<Item = (usize, usize)> + '_ {
        let count = self.published.load(Ordering::Acquire);
        let mut page = &self.first;
        (0..count).map(move |i| {
            let index = i % PAGE;
            if index == 0 && i != 0 {
                page = page.published_next();
            }
            let (base, len) = &page.slots[index];
            (base.load(Ordering::Relaxed), len.load(Ordering::Relaxed))
        })
    }

    pub(super) fn add(&self, base: usize, len: usize) -> bool {
        if len == 0 || base.checked_add(len).is_none() {
            return false;
        }
        let _writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let mut ranges = self.ranges();
        let count = ranges.len();
        if ranges.any(|(b, n)| b <= base && base + len <= b + n) {
            return false;
        }
        let mut page = &self.first;
        for _ in 0..count.saturating_sub(1) / PAGE {
            page = page.published_next();
        }
        let index = count % PAGE;
        if index == 0 && count != 0 {
            page = page.next.get_or_init(|| Box::new(Page::new()));
        }
        let (b, n) = &page.slots[index];
        b.store(base, Ordering::Relaxed);
        n.store(len, Ordering::Relaxed);
        self.published.store(count + 1, Ordering::Release);
        true
    }

    pub(super) fn any(&self) -> bool {
        self.published.load(Ordering::Relaxed) != 0
    }

    #[inline]
    pub(super) fn any_where(&self, hit: impl Fn(usize, usize) -> bool) -> bool {
        self.any_where_as(free(), hit)
    }

    #[inline]
    fn any_where_as(&self, lock_free: bool, hit: impl Fn(usize, usize) -> bool) -> bool {
        if !self.any() {
            return false;
        }
        if lock_free {
            self.ranges().any(|(b, n)| hit(b, n))
        } else {
            self.locked_any_where(hit)
        }
    }

    #[cold]
    fn locked_any_where(&self, hit: impl Fn(usize, usize) -> bool) -> bool {
        let _writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        self.ranges().any(|(b, n)| hit(b, n))
    }

    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    pub(super) fn read(&self) -> Vec<(usize, usize)> {
        self.ranges().collect()
    }
}

fn free() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_KEPT_RANGES_FREE").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "title heaps: asks about their ranges {} (COROQ_KEPT_RANGES_FREE)",
            if on { "read the published ranges with no lock, past the first 16 too" } else { "take the writers' lock" }
        );
        on
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_past_one_page_are_found_without_the_lock() {
        let kept = KeptRanges::new();
        for i in 0..(3 * PAGE + 5) {
            assert!(kept.add(0x1000_0000 + i * 0x10_0000, 0x1000));
        }
        assert!(!kept.add(0x1000_0000, 0x800), "a range inside a kept one is not added again");
        assert!(!kept.add(0x9000_0000, 0), "an empty range is not kept");
        assert_eq!(kept.read().len(), 3 * PAGE + 5);
        for i in [0, PAGE - 1, PAGE, 2 * PAGE, 3 * PAGE + 4] {
            let at = 0x1000_0000 + i * 0x10_0000 + 0x10;
            assert!(kept.any_where_as(true, |b, n| b <= at && at < b + n));
            assert!(kept.any_where_as(false, |b, n| b <= at && at < b + n));
        }
        assert!(!kept.any_where_as(true, |b, n| b <= 0x10 && 0x10 < b + n));
    }

    #[test]
    fn concurrent_readers_see_whole_ranges() {
        let kept = KeptRanges::new();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for i in 0..(4 * PAGE) {
                    kept.add(0x4000_0000 + i * 0x1_0000, 0x1_0000);
                }
            });
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..2000 {
                        for (b, n) in kept.ranges() {
                            assert_ne!(b, 0);
                            assert_eq!(n, 0x1_0000);
                        }
                    }
                });
            }
        });
        assert_eq!(kept.read().len(), 4 * PAGE);
    }
}
