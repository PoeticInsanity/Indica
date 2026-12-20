// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub(super) type Retired = Box<dyn std::any::Any + Send>;

pub(super) type Retire = Box<dyn Fn(Retired) + Send + Sync>;

pub(super) struct SlotPool {
    capacity: u32,
    free: Mutex<VecDeque<u32>>,
    retire: Retire,
}

impl SlotPool {
    pub(super) fn new(capacity: u32, retire: Retire) -> Self {
        Self {
            capacity,
            free: Mutex::new((0..capacity).collect()),
            retire,
        }
    }

    fn take_up_to(&self, count: usize) -> Vec<u32> {
        if count == 0 {
            return Vec::new();
        }
        let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
        let take = count.min(free.len());
        free.drain(..take).collect()
    }

    fn return_slots(&self, slots: impl IntoIterator<Item = u32>) {
        let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
        for slot in slots {
            debug_assert!(slot < self.capacity);
            free.push_back(slot);
        }
    }

    pub(super) fn acquire<H, E>(
        self: &Arc<Self>,
        total: u32,
        make_overflow: impl FnOnce(u32) -> Result<H, E>,
    ) -> (SlotLease<H>, u32, Option<E>)
    where
        H: Send + 'static,
    {
        let primary = self.take_up_to(total as usize);
        let missing = total.saturating_sub(primary.len() as u32);
        let mut lease = SlotLease {
            pool: Arc::clone(self),
            slots: primary,
            overflow: None,
        };
        if missing == 0 {
            return (lease, 0, None);
        }
        match make_overflow(missing) {
            Ok(heap) => {
                lease.overflow = Some(heap);
                (lease, missing, None)
            }
            Err(e) => (lease, 0, Some(e)),
        }
    }

    #[cfg(test)]
    fn available(&self) -> usize {
        self.free.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

struct RetiredSlots {
    pool: Arc<SlotPool>,
    slots: Vec<u32>,
}

impl Drop for RetiredSlots {
    fn drop(&mut self) {
        if !self.slots.is_empty() {
            self.pool.return_slots(self.slots.drain(..));
        }
    }
}

pub(super) struct SlotLease<H: Send + 'static> {
    pool: Arc<SlotPool>,
    pub(super) slots: Vec<u32>,
    pub(super) overflow: Option<H>,
}

impl<H: Send + 'static> Drop for SlotLease<H> {
    fn drop(&mut self) {
        let slots = std::mem::take(&mut self.slots);
        let overflow = self.overflow.take();
        if slots.is_empty() && overflow.is_none() {
            return;
        }
        let slots = (!slots.is_empty()).then(|| RetiredSlots {
            pool: Arc::clone(&self.pool),
            slots,
        });
        (self.pool.retire)(Box::new((slots, overflow)));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FirstHeap {
    Primary,
    Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DrawSlot {
    Primary(u32),
    Overflow { slot: u32, rebind: bool },
}

pub(super) fn plan_draws(
    slices: u32,
    mips: u32,
    primary: &[u32],
    overflow: u32,
    mut bind_first: impl FnMut(FirstHeap),
    mut draw: impl FnMut(u32, u32, DrawSlot),
) {
    let primary_count = primary.len();
    let drawable = primary_count.saturating_add(overflow as usize);
    if drawable == 0 || slices == 0 || mips == 0 {
        return;
    }
    bind_first(if primary_count > 0 {
        FirstHeap::Primary
    } else {
        FirstHeap::Overflow
    });
    let mut index = 0usize;
    'draws: for slice in 0..slices {
        for mip in 0..mips {
            if index >= drawable {
                break 'draws;
            }
            let placement = if index < primary_count {
                DrawSlot::Primary(primary[index])
            } else {
                let slot = (index - primary_count) as u32;
                DrawSlot::Overflow {
                    slot,
                    rebind: slot == 0 && primary_count > 0,
                }
            };
            index += 1;
            draw(slice, mip, placement);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use crate::host::deferred::Deferred;
    use super::*;

    const SLOTS: u32 = 256;

    #[derive(Default)]
    struct Fences {
        started: u64,
        finished: u64,
        waiting: Vec<(u64, Retired)>,
    }

    fn pool(fences: &Arc<Mutex<Fences>>) -> Arc<SlotPool> {
        let fences = Arc::clone(fences);
        Arc::new(SlotPool::new(
            SLOTS,
            Box::new(move |retired| {
                let mut f = fences.lock().unwrap();
                if f.started <= f.finished {
                    drop(f);
                    drop(retired);
                } else {
                    let at = f.started;
                    f.waiting.push((at, retired));
                }
            }),
        ))
    }

    fn start(fences: &Mutex<Fences>) -> u64 {
        let mut f = fences.lock().unwrap();
        f.started += 1;
        f.started
    }

    fn finish(fences: &Mutex<Fences>, finished: u64) {
        let done: Vec<(u64, Retired)> = {
            let mut f = fences.lock().unwrap();
            f.finished = finished;
            let (done, keep) = std::mem::take(&mut f.waiting).into_iter().partition(|(at, _)| *at <= finished);
            f.waiting = keep;
            done
        };
        drop(done);
    }

    struct MockOverflow {
        slots: u32,
        dropped: Arc<AtomicBool>,
    }

    impl Drop for MockOverflow {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    fn overflow(n: u32, dropped: &Arc<AtomicBool>) -> Result<MockOverflow, &'static str> {
        Ok(MockOverflow {
            slots: n,
            dropped: Arc::clone(dropped),
        })
    }

    fn primary_only(_: u32) -> Result<MockOverflow, ()> {
        unreachable!("the primary heap has room")
    }

    fn held(lease: SlotLease<MockOverflow>) -> Deferred {
        let mut list = Deferred::default();
        list.held.push(Box::new(lease));
        list
    }

    #[test]
    fn exhausts_the_primary_slots_across_lists_in_flight_then_overflows_with_nothing_skipped() {
        let fences = Arc::new(Mutex::new(Fences::default()));
        let pool = pool(&fences);
        assert_eq!(pool.available(), SLOTS as usize);

        let mut lists: Vec<Deferred> = Vec::new();
        let mut live = BTreeSet::new();
        for count in [100u32, 100, 50] {
            let calls = AtomicUsize::new(0);
            let (lease, overflow_count, err) = pool.acquire(count, |n| {
                calls.fetch_add(1, Ordering::SeqCst);
                overflow(n, &Arc::new(AtomicBool::new(false)))
            });
            assert!(err.is_none());
            assert_eq!(overflow_count, 0);
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            assert_eq!(lease.slots.len(), count as usize);
            for &slot in &lease.slots {
                assert!(slot < SLOTS, "slot {slot} out of range");
                assert!(live.insert(slot), "slot {slot} leased twice");
            }
            lists.push(held(lease));
        }
        assert_eq!(live.len(), 250);
        assert_eq!(pool.available(), 6);

        let boundary_dropped = Arc::new(AtomicBool::new(false));
        let unlocked = AtomicBool::new(false);
        let (boundary, boundary_overflow, err) = pool.acquire(16, |n| {
            assert_eq!(n, 10, "the overflow heap holds exactly the missing views");
            unlocked.store(pool.free.try_lock().is_ok(), Ordering::SeqCst);
            overflow(n, &boundary_dropped)
        });
        assert!(err.is_none());
        assert!(unlocked.load(Ordering::SeqCst), "the pool is not locked while the overflow heap is made");
        assert_eq!(boundary.slots.len(), 6);
        assert_eq!(boundary_overflow, 10);
        assert_eq!(pool.available(), 0);
        for &slot in &boundary.slots {
            assert!(live.insert(slot), "slot {slot} collided with a live lease");
        }
        assert_eq!(live.len(), SLOTS as usize);

        let mut firsts = Vec::new();
        let mut drawn = Vec::new();
        plan_draws(4, 4, &boundary.slots, boundary_overflow, |h| firsts.push(h), |slice, mip, p| {
            drawn.push((slice, mip, p))
        });
        assert_eq!(firsts, [FirstHeap::Primary]);
        assert_eq!(drawn.len(), 16, "no subresource may be skipped");
        assert_eq!(drawn.iter().filter(|(_, _, p)| matches!(p, DrawSlot::Primary(_))).count(), 6);
        assert_eq!(drawn.iter().filter(|(_, _, p)| matches!(p, DrawSlot::Overflow { rebind: true, .. })).count(), 1);
        assert_eq!(drawn.iter().filter(|(_, _, p)| matches!(p, DrawSlot::Overflow { .. })).count(), 10);
        assert_eq!(drawn[6].2, DrawSlot::Overflow { slot: 0, rebind: true }, "the overflow heap is bound at the switch");
        for (i, (_, _, p)) in drawn[7..].iter().enumerate() {
            assert_eq!(*p, DrawSlot::Overflow { slot: i as u32 + 1, rebind: false });
        }

        let full_dropped = Arc::new(AtomicBool::new(false));
        let (full, full_overflow, err) = pool.acquire(12, |n| {
            assert_eq!(n, 12);
            overflow(n, &full_dropped)
        });
        assert!(err.is_none());
        assert!(full.slots.is_empty());
        assert_eq!(full_overflow, 12);
        assert_eq!(full.overflow.as_ref().map(|h| h.slots), Some(12));
        let mut firsts = Vec::new();
        let mut drawn = Vec::new();
        plan_draws(3, 4, &full.slots, full_overflow, |h| firsts.push(h), |slice, mip, p| drawn.push((slice, mip, p)));
        assert_eq!(firsts, [FirstHeap::Overflow]);
        assert_eq!(drawn.len(), 12);
        for (i, (slice, mip, p)) in drawn.iter().enumerate() {
            assert_eq!((*slice, *mip), ((i / 4) as u32, (i % 4) as u32));
            assert_eq!(*p, DrawSlot::Overflow { slot: i as u32, rebind: false });
        }

        drop(full);
        assert!(full_dropped.load(Ordering::SeqCst));
        drop(boundary);
        assert!(boundary_dropped.load(Ordering::SeqCst));
        for mut list in lists {
            list.clear();
        }
        assert_eq!(pool.available(), SLOTS as usize);
    }

    #[test]
    fn reclaims_primary_and_overflow_only_after_the_submissions_finish() {
        let fences = Arc::new(Mutex::new(Fences::default()));
        let pool = pool(&fences);
        let dropped = Arc::new(AtomicBool::new(false));
        let (lease, overflow_count, err) = pool.acquire(264, |n| overflow(n, &dropped));
        assert!(err.is_none());
        assert_eq!(lease.slots.len(), 256);
        assert_eq!(overflow_count, 8);
        assert_eq!(pool.available(), 0);
        let mut list = held(lease);

        assert_eq!(start(&fences), 1);
        finish(&fences, 0);
        assert_eq!(pool.available(), 0);
        assert!(!dropped.load(Ordering::SeqCst));

        assert_eq!(start(&fences), 2);
        list.clear();
        assert_eq!(pool.available(), 0, "the slots stay fenced while submission 2 is in flight");
        assert!(!dropped.load(Ordering::SeqCst), "the overflow heap lives while submission 2 is in flight");

        finish(&fences, 1);
        assert_eq!(pool.available(), 0);
        assert!(!dropped.load(Ordering::SeqCst));

        finish(&fences, 2);
        assert_eq!(pool.available(), SLOTS as usize);
        assert!(dropped.load(Ordering::SeqCst));
    }

    #[test]
    fn reclaims_on_a_clear_without_submission_and_on_a_dropped_list() {
        let fences = Arc::new(Mutex::new(Fences::default()));
        let pool = pool(&fences);

        let (lease, overflow_count, err) = pool.acquire(64, primary_only);
        assert!(err.is_none());
        assert_eq!(overflow_count, 0);
        let mut list = held(lease);
        assert_eq!(pool.available(), 192);
        list.clear();
        assert_eq!(pool.available(), SLOTS as usize);

        let (lease, _, _) = pool.acquire(80, primary_only);
        {
            let _dropped = held(lease);
            assert_eq!(pool.available(), 176);
        }
        assert_eq!(pool.available(), SLOTS as usize);

        assert_eq!(start(&fences), 1);
        let (lease, _, _) = pool.acquire(40, primary_only);
        let mut unsubmitted = held(lease);
        assert_eq!(pool.available(), 216);
        unsubmitted.clear();
        assert_eq!(pool.available(), 216, "the slots stay fenced while submission 1 runs");
        finish(&fences, 1);
        assert_eq!(pool.available(), SLOTS as usize);
    }

    #[test]
    fn lists_finishing_out_of_order_give_back_their_own_slots_only() {
        let fences = Arc::new(Mutex::new(Fences::default()));
        let pool = pool(&fences);
        let (a, _, _) = pool.acquire(100, primary_only);
        let (b, _, _) = pool.acquire(100, primary_only);
        let (c, _, _) = pool.acquire(56, primary_only);
        let slots_a: BTreeSet<u32> = a.slots.iter().copied().collect();
        let slots_b: BTreeSet<u32> = b.slots.iter().copied().collect();
        let slots_c: BTreeSet<u32> = c.slots.iter().copied().collect();
        assert_eq!((slots_a.len(), slots_b.len(), slots_c.len()), (100, 100, 56));
        assert!(slots_a.is_disjoint(&slots_b) && slots_a.is_disjoint(&slots_c) && slots_b.is_disjoint(&slots_c));
        assert_eq!(pool.available(), 0);
        let (mut list_a, mut list_b, mut list_c) = (held(a), held(b), held(c));

        list_b.clear();
        assert_eq!(pool.available(), 100);

        let d_dropped = Arc::new(AtomicBool::new(false));
        let (d, d_overflow, err) = pool.acquire(120, |n| {
            assert_eq!(n, 20);
            overflow(n, &d_dropped)
        });
        assert!(err.is_none());
        assert_eq!((d.slots.len(), d_overflow), (100, 20));
        let slots_d: BTreeSet<u32> = d.slots.iter().copied().collect();
        assert_eq!(slots_d, slots_b, "only the finished list's slots come back");
        assert_eq!(pool.available(), 0);

        assert_eq!(start(&fences), 1);
        list_c.clear();
        assert_eq!(start(&fences), 2);
        list_a.clear();
        assert_eq!(pool.available(), 0);

        finish(&fences, 1);
        assert_eq!(pool.available(), 56, "the slots retired behind submission 1 come back at its end");
        let (e, e_overflow, _) = pool.acquire(56, primary_only);
        assert_eq!(e_overflow, 0);
        let slots_e: BTreeSet<u32> = e.slots.iter().copied().collect();
        assert_eq!(slots_e, slots_c);

        finish(&fences, 2);
        assert_eq!(pool.available(), 100);
        drop(d);
        drop(e);
        assert!(d_dropped.load(Ordering::SeqCst));
        assert_eq!(pool.available(), SLOTS as usize);

        let (all, all_overflow, _) = pool.acquire(SLOTS, primary_only);
        assert_eq!(all_overflow, 0);
        let unique: BTreeSet<u32> = all.slots.iter().copied().collect();
        assert_eq!(unique.len(), SLOTS as usize);
        assert_eq!((unique.first().copied(), unique.last().copied()), (Some(0), Some(SLOTS - 1)));
    }

    #[test]
    fn the_common_case_binds_the_primary_heap_once() {
        let fences = Arc::new(Mutex::new(Fences::default()));
        let pool = pool(&fences);
        let (lease, overflow_count, err) = pool.acquire(6, primary_only);
        assert!(err.is_none());
        assert_eq!((lease.slots.len(), overflow_count), (6, 0));
        let mut firsts = Vec::new();
        let mut drawn = Vec::new();
        plan_draws(2, 3, &lease.slots, overflow_count, |h| firsts.push(h), |slice, mip, p| drawn.push((slice, mip, p)));
        assert_eq!(firsts, [FirstHeap::Primary]);
        assert_eq!(drawn.len(), 6);
        assert!(drawn.iter().all(|(_, _, p)| matches!(p, DrawSlot::Primary(_))));
    }

    #[test]
    fn a_refused_overflow_heap_leaks_no_primary_slot() {
        let fences = Arc::new(Mutex::new(Fences::default()));
        let pool = pool(&fences);
        let (kept, _, _) = pool.acquire(252, primary_only);
        assert_eq!(pool.available(), 4);

        let (partial, overflow_count, err) = pool.acquire(10, |n| {
            assert_eq!(n, 6);
            Err::<MockOverflow, _>("refused")
        });
        assert_eq!(err, Some("refused"));
        assert_eq!((partial.slots.len(), overflow_count), (4, 0));
        assert!(partial.overflow.is_none());
        assert_eq!(pool.available(), 0);

        let (empty, overflow_count, err) = pool.acquire(4, |n| {
            assert_eq!(n, 4);
            Err::<MockOverflow, _>("refused")
        });
        assert_eq!(err, Some("refused"));
        assert!(empty.slots.is_empty());
        assert_eq!(overflow_count, 0);
        let (mut binds, mut draws) = (0usize, 0usize);
        plan_draws(2, 2, &empty.slots, overflow_count, |_| binds += 1, |_, _, _| draws += 1);
        assert_eq!((binds, draws), (0, 0));

        drop(empty);
        drop(partial);
        assert_eq!(pool.available(), 4);
        drop(kept);
        assert_eq!(pool.available(), SLOTS as usize);
    }
}
