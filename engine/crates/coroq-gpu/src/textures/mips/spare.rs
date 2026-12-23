use std::alloc::Layout;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub(super) const SMALLEST: usize = 4 << 10;
pub(super) const LARGEST: usize = 16 << 20;
pub(super) const KEPT_BYTES: usize = 256 << 20;
const BACK_AT_ONCE: usize = 32 << 20;
const LOOKS: u32 = 10;
const CLASSES: usize = (LARGEST / SMALLEST).trailing_zeros() as usize + 1;
const ALIGN: usize = 16;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_MIP_STAGING_REUSE").ok().as_deref());
        tracing::info!(
            on,
            "mip handles: the buffers that mip reads land in {} (COROQ_MIP_STAGING_REUSE=0: a zeroed buffer made for \
             each read and freed after it, as before)",
            if on {
                "come from a store of blocks by powers of two from 4 KiB to 16 MiB, up to 256 MiB kept, reused without \
                 zeroing: each read writes or zeroes every byte it covers"
            } else {
                "are made zeroed for each read and freed after it"
            }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

struct Classes {
    free: [VecDeque<usize>; CLASSES],
    least: [usize; CLASSES],
    looks: u32,
    bytes: usize,
}

struct Store {
    classes: Mutex<Classes>,
    made: AtomicU64,
    taken: AtomicU64,
    kept_n: AtomicU64,
    freed: AtomicU64,
    unused: AtomicU64,
    limit: usize,
}

static STORE: Store = Store::new(KEPT_BYTES);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) made: u64,
    pub(crate) taken: u64,
    pub(crate) kept: u64,
    pub(crate) freed: u64,
    pub(crate) kept_bytes: u64,
}

pub(crate) fn counts() -> Counts {
    STORE.counts()
}

pub(super) fn capacity(len: usize) -> usize {
    if len > LARGEST { len } else { len.max(SMALLEST).next_power_of_two() }
}

fn class(cap: usize) -> Option<usize> {
    (cap.is_power_of_two() && (SMALLEST..=LARGEST).contains(&cap)).then(|| (cap / SMALLEST).trailing_zeros() as usize)
}

fn layout(cap: usize) -> Layout {
    Layout::from_size_align(cap, ALIGN).expect("a block's layout")
}

pub(super) fn take(len: usize, what: &'static str, most: Option<Duration>) -> Option<*mut u8> {
    STORE.take(len, what, most)
}

pub(super) fn take_once(len: usize) -> Option<*mut u8> {
    STORE.take_once(len)
}

pub(super) fn give(at: *mut u8, cap: usize) {
    use crate::memory::commit::{low_ram, margin};
    STORE.give(at, cap, margin::pressed() || low_ram::low_ram())
}

pub(crate) fn drop_kept() -> u64 {
    STORE.drop_kept(usize::MAX) as u64
}

pub(crate) fn drop_some() {
    STORE.drop_kept(BACK_AT_ONCE);
}

pub(crate) fn drop_unused() {
    if on() && crate::memory::commit::compact::read_buffers_back() {
        STORE.drop_unused();
    }
}

pub(crate) fn kept_and_let_go() -> [u64; 2] {
    [STORE.lock().bytes as u64, STORE.unused.load(Relaxed)]
}

pub(super) fn report() {
    static LAST: Mutex<Counts> = Mutex::new(Counts { made: 0, taken: 0, kept: 0, freed: 0, kept_bytes: 0 });
    if !on() {
        return;
    }
    let now = counts();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if now.made == last.made && now.taken == last.taken && now.freed == last.freed {
        return;
    }
    tracing::debug!(
        made = now.made - last.made,
        reused = now.taken - last.taken,
        kept = now.kept - last.kept,
        freed = now.freed - last.freed,
        kept_mb = now.kept_bytes >> 20,
        "mip handles: the read buffers' store since the last line (COROQ_MIP_STAGING_REUSE)"
    );
    *last = now;
}

impl Store {
    const fn new(limit: usize) -> Self {
        Self {
            classes: Mutex::new(Classes {
                free: [const { VecDeque::new() }; CLASSES],
                least: [0; CLASSES],
                looks: 0,
                bytes: 0,
            }),
            made: AtomicU64::new(0),
            taken: AtomicU64::new(0),
            kept_n: AtomicU64::new(0),
            freed: AtomicU64::new(0),
            unused: AtomicU64::new(0),
            limit,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Classes> {
        self.classes.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn counts(&self) -> Counts {
        Counts {
            made: self.made.load(Relaxed),
            taken: self.taken.load(Relaxed),
            kept: self.kept_n.load(Relaxed),
            freed: self.freed.load(Relaxed),
            kept_bytes: self.lock().bytes as u64,
        }
    }

    fn kept(&self, cap: usize) -> Option<*mut u8> {
        let c = class(cap)?;
        let at = {
            let mut k = self.lock();
            let at = k.free[c].pop_front()?;
            k.least[c] = k.least[c].min(k.free[c].len());
            k.bytes -= cap;
            at
        };
        self.taken.fetch_add(1, Relaxed);
        Some(at as *mut u8)
    }

    fn take_once(&self, len: usize) -> Option<*mut u8> {
        let cap = capacity(len);
        self.kept(cap).or_else(|| {
            let at = crate::memory::commit::block_once(layout(cap))?.as_ptr();
            self.made.fetch_add(1, Relaxed);
            Some(at)
        })
    }

    fn take(&self, len: usize, what: &'static str, most: Option<Duration>) -> Option<*mut u8> {
        let cap = capacity(len);
        if let Some(at) = self.kept(cap) {
            return Some(at);
        }
        let at = match most {
            Some(most) => crate::memory::commit::block_within(layout(cap), what, most)?.as_ptr(),
            None => {
                let at = unsafe { std::alloc::alloc(layout(cap)) };
                if at.is_null() {
                    std::alloc::handle_alloc_error(layout(cap));
                }
                at
            }
        };
        self.made.fetch_add(1, Relaxed);
        Some(at)
    }

    fn give(&self, at: *mut u8, cap: usize, pressed: bool) {
        if let Some(c) = class(cap).filter(|_| !pressed) {
            let mut k = self.lock();
            if k.bytes + cap <= self.limit {
                k.free[c].push_back(at as usize);
                k.bytes += cap;
                self.kept_n.fetch_add(1, Relaxed);
                return;
            }
        }
        self.freed.fetch_add(1, Relaxed);
        unsafe { std::alloc::dealloc(at, layout(cap)) };
    }

    fn drop_kept(&self, most: usize) -> usize {
        let blocks = self.lock().remove([usize::MAX; CLASSES], most);
        self.free(blocks)
    }

    fn drop_unused(&self) -> usize {
        let blocks = self.lock().unused();
        let bytes = self.free(blocks);
        self.unused.fetch_add(bytes as u64, Relaxed);
        bytes
    }

    fn free(&self, blocks: Vec<(usize, usize)>) -> usize {
        let mut bytes = 0;
        for (at, cap) in blocks {
            self.freed.fetch_add(1, Relaxed);
            bytes += cap;
            unsafe { std::alloc::dealloc(at as *mut u8, layout(cap)) };
        }
        bytes
    }
}

impl Classes {
    fn remove(&mut self, counts: [usize; CLASSES], most: usize) -> Vec<(usize, usize)> {
        let mut blocks = Vec::new();
        let mut bytes = 0;
        for c in (0..CLASSES).rev() {
            let mut gone = 0;
            while bytes < most
                && gone < counts[c]
                && let Some(at) = self.free[c].pop_front()
            {
                blocks.push((at, SMALLEST << c));
                bytes += SMALLEST << c;
                gone += 1;
            }
            self.least[c] = self.least[c].saturating_sub(gone);
        }
        self.bytes -= bytes;
        blocks
    }

    fn unused(&mut self) -> Vec<(usize, usize)> {
        self.looks += 1;
        if self.looks < LOOKS {
            return Vec::new();
        }
        let blocks = self.remove(self.least, BACK_AT_ONCE);
        if self.least == [0; CLASSES] {
            self.looks = 0;
            self.least = std::array::from_fn(|c| self.free[c].len());
        }
        blocks
    }
}

#[cfg(test)]
mod spare_tests {
    use super::*;

    #[test]
    fn capacities_round_up_to_powers_of_two_within_the_classes() {
        assert_eq!(capacity(1), SMALLEST);
        assert_eq!(capacity(SMALLEST), SMALLEST);
        assert_eq!(capacity(SMALLEST + 1), 2 * SMALLEST);
        assert_eq!(capacity(3 << 20), 4 << 20);
        assert_eq!(capacity(LARGEST), LARGEST);
        assert_eq!(capacity(LARGEST + 1), LARGEST + 1);
        assert_eq!(CLASSES, 13);
        assert_eq!(class(SMALLEST), Some(0));
        assert_eq!(class(LARGEST), Some(CLASSES - 1));
        assert_eq!(class(LARGEST + 1), None);
        assert_eq!(class(3 * SMALLEST), None);
    }

    #[test]
    fn blocks_are_kept_up_to_the_limit_and_reused_first_in_first_out() {
        let store = Store::new(2 * SMALLEST);
        let a = store.take(100, "a test", None).unwrap();
        let b = store.take(SMALLEST, "a test", None).unwrap();
        let c = store.take(SMALLEST - 1, "a test", None).unwrap();
        store.give(a, SMALLEST, false);
        store.give(b, SMALLEST, false);
        store.give(c, SMALLEST, false);
        let counts = store.counts();
        assert_eq!((counts.made, counts.kept, counts.freed, counts.kept_bytes), (3, 2, 1, 2 * SMALLEST as u64));
        assert_eq!(store.take(10, "a test", None), Some(a));
        assert_eq!(store.take(10, "a test", None), Some(b));
        assert_eq!(store.counts().taken, 2);
        store.give(a, SMALLEST, true);
        assert_eq!(store.counts().kept_bytes, 0);
        store.give(b, SMALLEST, false);
        assert_eq!(store.drop_kept(usize::MAX), SMALLEST);
        assert_eq!(store.counts().kept_bytes, 0);
    }

    #[test]
    fn a_drop_takes_the_largest_blocks_first_and_stops_at_its_share() {
        let store = Store::new(KEPT_BYTES);
        let caps = [SMALLEST, LARGEST, 2 * SMALLEST, LARGEST, SMALLEST];
        let blocks: Vec<_> = caps.iter().map(|&cap| (store.take(cap, "a test", None).unwrap(), cap)).collect();
        for (at, cap) in blocks {
            store.give(at, cap, false);
        }
        assert_eq!(store.drop_kept(LARGEST + 1), 2 * LARGEST);
        assert_eq!(store.counts().kept_bytes, 4 * SMALLEST as u64);
        assert_eq!(store.drop_kept(1), 2 * SMALLEST);
        assert_eq!(store.drop_kept(LARGEST), 2 * SMALLEST);
        assert_eq!(store.drop_kept(LARGEST), 0);
        assert_eq!((store.counts().kept_bytes, store.counts().freed), (0, 5));
    }

    #[test]
    fn what_no_read_took_for_ten_seconds_goes_back_and_what_served_stays() {
        const MB: usize = 1 << 20;
        let store = Store::new(KEPT_BYTES);
        let serve = |count: usize| {
            let blocks: Vec<_> = (0..count).map(|_| store.take(MB, "a test", None).unwrap()).collect();
            blocks.into_iter().for_each(|at| store.give(at, MB, false));
        };
        serve(6);
        for _ in 0..2 * LOOKS - 1 {
            assert_eq!(store.drop_unused(), 0);
            serve(2);
        }
        assert_eq!(store.drop_unused(), 4 * MB);
        for _ in 0..LOOKS {
            serve(2);
            assert_eq!(store.drop_unused(), 0);
        }
        assert_eq!((store.counts().kept_bytes, store.counts().made), (2 * MB as u64, 6));
        let gone: usize = (0..2 * LOOKS).map(|_| store.drop_unused()).sum();
        assert_eq!((gone, store.counts().kept_bytes), (2 * MB, 0));
        assert_eq!(store.unused.load(Relaxed), 6 * MB as u64);
    }

    #[test]
    fn a_large_return_is_spread_over_the_seconds_and_a_shortage_in_between_is_counted() {
        let store = Store::new(KEPT_BYTES);
        let blocks: Vec<_> = (0..10).map(|_| store.take(LARGEST, "a test", None).unwrap()).collect();
        blocks.into_iter().for_each(|at| store.give(at, LARGEST, false));
        for _ in 0..2 * LOOKS - 1 {
            assert_eq!(store.drop_unused(), 0);
        }
        assert_eq!(store.drop_unused(), BACK_AT_ONCE);
        assert_eq!(store.drop_kept(BACK_AT_ONCE), BACK_AT_ONCE);
        let at = store.take(LARGEST, "a test", None).unwrap();
        assert_eq!(store.drop_unused(), BACK_AT_ONCE);
        store.give(at, LARGEST, false);
        assert_eq!(store.drop_unused(), BACK_AT_ONCE);
        assert_eq!(store.drop_unused(), LARGEST);
        assert_eq!((store.counts().made, store.counts().freed), (10, 9));
        for _ in 0..LOOKS - 1 {
            assert_eq!(store.drop_unused(), 0);
        }
        assert_eq!((store.drop_unused(), store.counts().kept_bytes), (LARGEST, 0));
    }

    #[test]
    fn blocks_past_the_largest_class_are_never_kept() {
        let store = Store::new(KEPT_BYTES);
        let len = LARGEST + SMALLEST;
        let at = store.take(len, "a test", None).unwrap();
        store.give(at, capacity(len), false);
        assert_eq!(store.counts().freed, 1);
        assert_eq!(store.counts().kept_bytes, 0);
    }

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert!(on_of(None));
        assert!(on_of(Some("1")));
        assert!(!on_of(Some(" 0 ")));
    }
}
