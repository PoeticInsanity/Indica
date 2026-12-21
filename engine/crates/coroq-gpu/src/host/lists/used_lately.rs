// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering::Relaxed};

use super::super::states::{TEXTURE_WRITE_MASK, use_class};

pub(super) const SETS: usize = 64;

#[inline(always)]
pub(super) fn set_of(copy: usize) -> usize {
    ((copy as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) as usize
}

#[derive(Default)]
struct UsedSet {
    copy: [AtomicUsize; 2],
    wanted: [AtomicU32; 2],
    next: AtomicU8,
}

impl UsedSet {
    #[inline(always)]
    fn hit(&self, copy: usize, wanted: u32) -> bool {
        (0..2).any(|i| self.copy[i].load(Relaxed) == copy && self.wanted[i].load(Relaxed) == wanted)
    }

    #[inline]
    fn update(&self, copy: usize, wanted: Option<u32>) {
        let keys = self.copy.each_ref().map(|k| k.load(Relaxed));
        let found = keys.iter().position(|&key| key == copy);
        let Some(wanted) = wanted else {
            if let Some(i) = found {
                self.copy[i].store(0, Relaxed);
            }
            return;
        };
        let i = found
            .or_else(|| keys.iter().position(|&k| k == 0))
            .unwrap_or_else(|| self.next.load(Relaxed) as usize);
        self.wanted[i].store(wanted, Relaxed);
        self.copy[i].store(copy, Relaxed);
        self.next.store((1 - i) as u8, Relaxed);
    }

    fn clear(&self) {
        for key in &self.copy {
            key.store(0, Relaxed);
        }
    }
}

pub(crate) struct UsedLately {
    sets: [UsedSet; SETS],
}

impl Default for UsedLately {
    fn default() -> Self {
        Self { sets: std::array::from_fn(|_| UsedSet::default()) }
    }
}

impl UsedLately {
    #[inline]
    pub(super) fn holds(&self, copy: usize, wanted: u32) -> bool {
        on() && self.sets[set_of(copy)].hit(copy, wanted)
    }

    pub(super) fn note(&self, copy: usize, wanted: u32, cacheable: bool) {
        self.sets[set_of(copy)].update(copy, cacheable.then_some(wanted));
    }

    pub(super) fn forget(&self) {
        self.sets.iter().for_each(UsedSet::clear);
    }
}

#[derive(Default)]
pub(super) struct HeldSet([AtomicUsize; 2]);

impl HeldSet {
    #[inline(always)]
    pub(super) fn contains(&self, copy: usize) -> bool {
        self.0[0].load(Relaxed) == copy || self.0[1].load(Relaxed) == copy
    }

    #[inline]
    pub(super) fn remember(&self, copy: usize) {
        let [first, second] = &self.0;
        let old = first.load(Relaxed);
        if old != 0 {
            if second.load(Relaxed) == 0 {
                second.store(copy, Relaxed);
                return;
            }
            second.store(old, Relaxed);
        }
        first.store(copy, Relaxed);
    }

    pub(super) fn clear(&self) {
        self.0.iter().for_each(|c| c.store(0, Relaxed));
    }
}

pub(super) fn note_use(
    last: &mut u32,
    seen: &mut u32,
    written: &mut bool,
    wanted: u32,
    write: bool,
    class: u32,
) -> (u32, bool) {
    let before = std::mem::replace(last, class);
    if before != class {
        *seen = 0;
    }
    let new = *seen & wanted != wanted || wanted == 0 && before != class;
    *seen |= wanted;
    *written |= write;
    (before, new)
}

pub(super) fn still_reads(last: u32, seen: u32, wanted: u32) -> bool {
    last == use_class(wanted) && wanted & TEXTURE_WRITE_MASK == 0 && seen & wanted == wanted
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_USES_LATELY").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "recording: a texture used again as before {} (COROQ_USES_LATELY)",
            if on { "takes no lock" } else { "takes the list's lock" }
        );
        on
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_lately_keeps_two_colliding_reads_and_invalidates_only_the_writer() {
        let a = 0x1000;
        let mut collisions = (a + 16..).step_by(16).filter(|&p| set_of(p) == set_of(a));
        let (b, c) = (collisions.next().unwrap(), collisions.next().unwrap());
        let set = UsedSet::default();
        set.update(a, Some(1));
        set.update(b, Some(2));
        assert!(set.hit(a, 1) && set.hit(b, 2));
        set.update(c, Some(3));
        assert!(!set.hit(a, 1) && set.hit(b, 2) && set.hit(c, 3));
        set.update(b, Some(4));
        assert!(!set.hit(b, 2) && set.hit(b, 4));
        set.update(b, None);
        assert!(!set.hit(b, 4) && set.hit(c, 3));
        set.clear();
        assert!(!set.hit(c, 3));
    }

    #[test]
    fn a_read_stands_until_its_own_texture_is_written() {
        const READ: u32 = 0x40 | 0x80;
        const COPY_SOURCE: u32 = 0x800;
        const UNORDERED: u32 = 0x8;
        let (mut last, mut seen, mut written) = (0, 0, false);
        let mut note = |wanted: u32| {
            let write = wanted & TEXTURE_WRITE_MASK != 0;
            note_use(&mut last, &mut seen, &mut written, wanted, write, use_class(wanted));
            still_reads(last, seen, READ)
        };
        assert!(note(READ));
        assert!(note(COPY_SOURCE), "another read leaves the first one standing");
        assert!(!note(UNORDERED));
        assert!(!note(COPY_SOURCE), "a read of another kind does not stand for it");
        assert!(note(READ));
        assert!(!still_reads(0, 0, READ));
        assert!(!still_reads(UNORDERED, UNORDERED, UNORDERED), "a write is noted at every use");
    }

    #[test]
    fn held_sets_keep_two_copies_and_age_the_older() {
        let set = HeldSet::default();
        set.remember(1);
        set.remember(2);
        assert!(set.contains(1) && set.contains(2));
        set.remember(3);
        assert!(set.contains(3) && set.contains(1) && !set.contains(2));
        set.clear();
        assert!(!set.contains(3));
    }
}
