// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use super::schedule::DURATION_SLOTS;

const SERVED: usize = 0x121A4;

struct Tasks {
    ran: [AtomicU32; DURATION_SLOTS],
    served: [AtomicU32; DURATION_SLOTS],
    now: AtomicU32,
    at_once: AtomicU32,
    without: AtomicU64,
}

static TASKS: Tasks = Tasks::new();

pub(super) struct Started(bool);

impl Tasks {
    const fn new() -> Tasks {
        Tasks {
            ran: [const { AtomicU32::new(0) }; DURATION_SLOTS],
            served: [const { AtomicU32::new(0) }; DURATION_SLOTS],
            now: AtomicU32::new(0),
            at_once: AtomicU32::new(0),
            without: AtomicU64::new(0),
        }
    }

    fn starts(&self, context: usize, slot: Option<usize>) -> Started {
        let known = context != 0 && slot.is_some_and(|slot| self.served[slot].load(Relaxed) != 0);
        if known {
            self.at_once.fetch_max(self.now.fetch_add(1, Relaxed) + 1, Relaxed);
        }
        Started(known)
    }

    fn ends(&self, context: usize, slot: Option<usize>, Started(known): Started) {
        if known {
            self.now.fetch_sub(1, Relaxed);
        }
        if context == 0 {
            return;
        }
        let served = unsafe { ((context + SERVED) as *const u8).read_volatile() } == 1;
        match slot {
            Some(slot) => {
                self.ran[slot].fetch_add(1, Relaxed);
                self.served[slot].fetch_add(u32::from(served), Relaxed);
            }
            None => _ = self.without.fetch_add(u64::from(served), Relaxed),
        }
    }

    fn said(&self, keys: &[AtomicU64]) -> Option<String> {
        let mut phases: Vec<(u32, u32, u64)> = (0..DURATION_SLOTS)
            .map(|slot| (self.served[slot].load(Relaxed), self.ran[slot].load(Relaxed), keys[slot].load(Relaxed)))
            .filter(|&(served, _, _)| served != 0)
            .collect();
        if self.ran.iter().all(|ran| ran.load(Relaxed) == 0) {
            return None;
        }
        phases.sort_unstable_by_key(|&(served, _, key)| (std::cmp::Reverse(served), key));
        let phases: Vec<String> = phases
            .iter()
            .map(|&(served, ran, key)| {
                let (rva, id) = ((key >> 32) & 0x7FFF_FFFF, key & 0xFFFF_FFFF);
                format!("{id} (title+{rva:#x}) {served} of {ran}")
            })
            .collect();
        Some(format!(
            "render phases: {} phases recorded for the compute queue, {} at once at most, {} tasks of no phase did: {}",
            phases.len(),
            self.at_once.load(Relaxed),
            self.without.load(Relaxed),
            phases.join(", ")
        ))
    }
}

pub(super) fn starts(context: usize, slot: Option<usize>) -> Started {
    TASKS.starts(context, slot)
}

pub(super) fn ends(context: usize, slot: Option<usize>, started: Started) {
    TASKS.ends(context, slot, started);
}

pub(super) fn log(keys: &[AtomicU64]) {
    if let Some(said) = TASKS.said(keys) {
        tracing::info!("{said}");
    }
}

#[cfg(test)]
mod tests {
    use super::super::schedule::duration_key;
    use super::*;

    #[test]
    fn only_the_phases_that_recorded_compute_are_told() {
        let tasks = Tasks::new();
        let keys: Vec<AtomicU64> = (0..DURATION_SLOTS).map(|_| AtomicU64::new(0)).collect();
        keys[3].store(duration_key(0x1234, 7), Relaxed);
        keys[5].store(duration_key(0x5678, 9), Relaxed);
        let context = |served: u8| {
            let mut bytes = vec![0u8; SERVED + 1];
            bytes[SERVED] = served;
            bytes
        };
        let (used, idle) = (context(1), context(0));
        let (used, idle) = (used.as_ptr() as usize, idle.as_ptr() as usize);
        assert!(tasks.said(&keys).is_none());
        let first = tasks.starts(0, Some(3));
        tasks.ends(0, Some(3), first);
        assert!(tasks.said(&keys).is_none(), "a task without a context counts for nothing");
        for (slot, at) in [(3, used), (3, idle), (5, idle)] {
            let started = tasks.starts(at, Some(slot));
            tasks.ends(at, Some(slot), started);
        }
        assert_eq!(
            tasks.said(&keys).unwrap(),
            "render phases: 1 phases recorded for the compute queue, 1 at once at most, 0 tasks of no phase did: 7 \
             (title+0x1234) 1 of 2"
        );
        let both = [tasks.starts(used, Some(3)), tasks.starts(used, Some(3)), tasks.starts(idle, Some(5))];
        for (started, slot) in both.into_iter().zip([3, 3, 5]) {
            tasks.ends(used, Some(slot), started);
        }
        let none = tasks.starts(used, None);
        tasks.ends(used, None, none);
        let said = tasks.said(&keys).unwrap();
        assert!(said.starts_with("render phases: 2 phases recorded for the compute queue, 2 at once at most, 1 tasks"), "{said}");
        assert!(said.ends_with("7 (title+0x1234) 3 of 4, 9 (title+0x5678) 1 of 2"), "{said}");
    }
}
