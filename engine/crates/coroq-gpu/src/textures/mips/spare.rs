use std::alloc::Layout;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub(super) const SMALLEST: usize = 4 << 10;
pub(super) const LARGEST: usize = 16 << 20;
pub(super) const KEPT_BYTES: usize = 256 << 20;
const BACK_AT_ONCE: usize = 32 << 20;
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
    bytes: usize,
}

struct Store {
    classes: Mutex<Classes>,
    made: AtomicU64,
    taken: AtomicU64,
    kept_n: AtomicU64,
    freed: AtomicU64,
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
            classes: Mutex::new(Classes { free: [const { VecDeque::new() }; CLASSES], bytes: 0 }),
            made: AtomicU64::new(0),
            taken: AtomicU64::new(0),
            kept_n: AtomicU64::new(0),
            freed: AtomicU64::new(0),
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
        let mut blocks = Vec::new();
        let mut bytes = 0;
        {
            let mut k = self.lock();
            for (c, free) in k.free.iter_mut().enumerate().rev() {
                while bytes < most
                    && let Some(at) = free.pop_front()
                {
                    blocks.push((at, SMALLEST << c));
                    bytes += SMALLEST << c;
                }
            }
            k.bytes -= bytes;
        }
        for (at, cap) in blocks {
            self.freed.fetch_add(1, Relaxed);
            unsafe { std::alloc::dealloc(at as *mut u8, layout(cap)) };
        }
        bytes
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
