// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::behind_flights::touches;
use super::card_copies::{CardPlan, RELAY_FETCH};
use super::deferred::Step;
use super::fence_state::{self, Reach};
use super::flights::{Late, line};
use super::lists::touched;
use super::structure_access::StructureBytes;

#[derive(Default)]
pub(super) struct PreludeNotes {
    pub(super) moves: Vec<usize>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct TextureAccess {
    write: bool,
    bracket: bool,
}

#[derive(Default)]
pub(super) struct Touch {
    pub(super) textures: FastMap<usize, TextureAccess>,
    pub(super) reads: FastMap<usize, Vec<(usize, usize)>>,
    pub(super) writes: FastMap<usize, Vec<(usize, usize)>>,
    pub(super) steps: FastMap<usize, Vec<(usize, usize)>>,
    pub(super) held: FastSet<usize>,
    pub(super) card: FastSet<usize>,
    pub(super) copied_into: Vec<usize>,
    structures: StructureBytes,
    from: u64,
    whole: bool,
}

impl Touch {
    pub(super) fn of(runs: &[&HostList], card: Option<&CardPlan>, noted: &PreludeNotes, from: u64, whole: bool) -> Touch {
        use std::sync::Arc;
        let mut t = Touch { from, whole, ..Touch::default() };
        for list in runs {
            if list.may_hold(touched::COPIED_INTO) {
                let into = touched::lock(&list.copied_into);
                t.copied_into.extend(into.iter().copied());
            }
        }
        t.copied_into.sort_unstable();
        t.copied_into.dedup();
        if !whole {
            return t;
        }
        let add = |to: &mut FastMap<usize, Vec<(usize, usize)>>, shadow: usize, from: usize, end: usize| {
            to.entry(shadow).or_default().push((from, end));
        };
        for list in runs {
            if list.may_hold(touched::NAMED) {
                for (&key, n) in touched::lock(&list.named).iter() {
                    t.textures.entry(key).or_default().write |= n.write;
                }
            }
            {
                let deferred = list.deferred();
                for step in &deferred.copies {
                    match step {
                        Step::Refresh(shadow, address, len, _) | Step::Exact(shadow, address, len, _) => {
                            add(&mut t.reads, Arc::as_ptr(shadow) as usize, *address, *address + *len)
                        }
                        Step::GpuWrite(shadow, address, len) => {
                            add(&mut t.writes, Arc::as_ptr(shadow) as usize, *address, *address + *len)
                        }
                        _ => {}
                    }
                }
                t.held.extend(deferred.held_copies().map(|copy| Arc::as_ptr(copy) as usize));
            }
            for (shadow, address, len) in list.card_declared.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                add(&mut t.writes, Arc::as_ptr(shadow) as usize, *address, *address + *len);
            }
            for (shadow, address, len, from) in list.card_closed.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                add(&mut t.writes, Arc::as_ptr(shadow) as usize, *address, *address + *len);
                add(&mut t.steps, Arc::as_ptr(from) as usize, *address, *address + *len);
            }
            if list.may_hold(touched::CARD_READS) {
                for &(shadow, from, end) in touched::lock(&list.card_reads).iter() {
                    add(&mut t.steps, shadow, from, end);
                }
            }
        }
        t.structures = StructureBytes::of(runs.iter().map(|list| list.structures()));
        for &key in &noted.moves {
            t.textures.entry(key).or_insert(TextureAccess { write: false, bracket: false }).bracket = true;
        }
        if let Some(plan) = card {
            t.card.extend(plan.ranges.iter().map(|r| Arc::as_ptr(&r.shadow) as usize));
        }
        for ranges in t.reads.values_mut().chain(t.writes.values_mut()).chain(t.steps.values_mut()) {
            *ranges = crate::memory::shadow::joined(std::mem::take(ranges));
        }
        t
    }

    pub(super) fn names(&self, shadow: usize) -> bool {
        self.held.contains(&shadow)
            || self.reads.contains_key(&shadow)
            || self.writes.contains_key(&shadow)
            || self.steps.contains_key(&shadow)
            || self.card.contains(&shadow)
    }
}

#[derive(Default)]
struct Conflict {
    textures: bool,
    moved: bool,
    ranges: bool,
    copies: bool,
    checked: bool,
    held: bool,
    structures: bool,
}

impl Conflict {
    fn why(&self) -> Option<usize> {
        use crate::submission::queue::host_queues::{WHY_CHECKED, WHY_COPIES, WHY_SHARED, WHY_STRUCTURES};
        [
            (self.textures || self.moved, WHY_SHARED),
            (self.ranges || self.copies, WHY_COPIES),
            (self.checked, WHY_CHECKED),
            (self.structures, WHY_STRUCTURES),
        ]
        .into_iter()
        .find_map(|(met, why)| met.then_some(why))
    }
}

fn meet(a: &Touch, b: &Touch, asynchronous: bool) -> Conflict {
    let mut s = Conflict::default();
    for (k, u) in &a.textures {
        let Some(v) = b.textures.get(k) else { continue };
        s.textures |= u.write || v.write;
        s.moved |= u.bracket || v.bracket;
    }
    for (x, y) in [(a, b), (b, a)] {
        for (k, w) in &x.writes {
            s.ranges |= y.reads.get(k).is_some_and(|r| overlaps_mirror_ranges(r, w)) || y.writes.get(k).is_some_and(|r| overlaps_mirror_ranges(r, w));
            s.copies |= y.steps.get(k).is_some_and(|r| overlaps_mirror_ranges(r, w)) || y.card.contains(k);
        }
    }
    s.checked = !a.card.is_empty() && !b.card.is_empty();
    s.held = a.held.iter().any(|k| b.names(*k)) || b.held.iter().any(|k| a.names(*k));
    s.copies |= asynchronous && buffer_conflict(a, b);
    s.structures = a.structures.meet(&b.structures);
    s
}

fn buffer_conflict(a: &Touch, b: &Touch) -> bool {
    a.writes.keys().any(|k| b.names(*k))
        || b.writes.keys().any(|k| a.names(*k))
        || a.copied_into.iter().any(|k| b.copied_into.binary_search(k).is_ok())
}

fn untold(t: &Touch, newest: &Touch) -> u32 {
    t.textures.iter().filter(|(k, u)| u.bracket && !u.write && !newest.textures.contains_key(*k)).count() as u32
}

fn bracketed(t: &Touch, f: &Touch, floor: u64) -> u32 {
    let into = floor > f.from;
    f.textures.iter().filter(|(k, u)| u.bracket && (into || !u.write) && !t.textures.contains_key(*k)).count() as u32
}

fn across(
    queue: usize,
    t: &Touch,
    flights: &[(u64, Option<&Touch>)],
    waited: u64,
    floor: u64,
) -> Across {
    use crate::submission::queue::host_queues::{WHY_SHARED, WHY_SHORT};
    let mut conflict = (0, WHY_SHARED);
    let mut pairs = [0u64; 3];
    let (mut latest, mut found) = (0, [0u32; 2]);
    let asynchronous = super::compute_queue::asynchronous();
    for &(fence, other) in flights {
        let Some(other) = other.filter(|o| t.whole && o.whole) else {
            conflict = (fence, WHY_SHORT);
            continue;
        };
        let s = meet(t, other, asynchronous);
        if let Some(why) = s.why() {
            conflict = (fence, why);
        }
        for (n, on) in pairs.iter_mut().zip([s.textures, s.ranges, s.held]) {
            *n += u64::from(on);
        }
        if fence > waited {
            let n = bracketed(t, other, floor);
            if n > 0 {
                latest = fence;
                found[1] += n;
            }
        }
    }
    crate::submission::queue::host_queues::unordered(queue, pairs);
    if let Some(&(fence, Some(newest))) = flights.last()
        && fence > waited
    {
        let n = untold(t, newest);
        if n > 0 {
            latest = fence;
            found[0] = n;
        }
    }
    Across { conflict, untold: (latest > 0).then_some((latest, found)) }
}

struct Across {
    conflict: (u64, usize),
    untold: Option<(u64, [u32; 2])>,
}

fn overlaps_mirror_ranges(ranges: &[(usize, usize)], other: &[(usize, usize)]) -> bool {
    other.iter().any(|&(from, to)| touches(ranges, from, to))
}

impl Host {
    pub(super) fn order(&self, queue: usize, value: u64, why: usize) -> bool {
        let mut waited = self.waited.lock().unwrap_or_else(|e| e.into_inner());
        if value <= waited[queue] {
            return false;
        }
        match self.reach(&self.fences[crate::submission::queue::host_queues::other(queue)], value) {
            Reach::Reached => return false,
            Reach::Running => {}
            Reach::Lost => {
                drop(waited);
                fence_state::stop("the order between the host queues");
            }
        }
        super::issue::wait(
            self,
            &self.queues[queue],
            &self.fences[crate::submission::queue::host_queues::other(queue)],
            value,
            "a host queue could not be told to wait for the other",
        );
        waited[queue] = value;
        crate::submission::queue::host_queues::waited(queue, why);
        crate::diag::card_time::behind(queue, crate::diag::card_time::WAIT_ON_OTHER_QUEUE);
        super::issue::put(self, super::issue::Call::ClockWait { queue, value });
        true
    }

    pub(super) fn clock_wait(&self, queue: usize, value: u64) {
        if let Some(clock) = self.ensure_gpu_clock() {
            let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
            let before = state.sent[queue].clone();
            state.waits[queue].push_back((before, value));
            drop(state);
            clock.waits[queue].notify_one();
        }
    }

    pub(super) fn flights<R>(&self, of: usize, floor: u64, f: impl FnOnce(&[(u64, Option<&Touch>)], u64) -> R) -> Option<R> {
        let latest = self.signalled[of].load(Ordering::Acquire);
        let waited = self.waited.lock().unwrap_or_else(|e| e.into_inner())[crate::submission::queue::host_queues::other(of)];
        let Some(done) = self.completed(&self.fences[of]) else {
            fence_state::stop("the flights of a host queue");
        };
        let floor = floor.max(done);
        if latest <= floor {
            return None;
        }
        let line = line();
        let flights: Vec<(u64, Option<&Touch>)> = line
            .line
            .iter()
            .filter_map(|item| match item {
                Late::Run(flight) if flight.queue == of && flight.fence > floor => Some((flight.fence, flight.touch.as_deref())),
                _ => None,
            })
            .collect();
        if flights.is_empty() {
            return None;
        }
        Some(f(&flights, waited))
    }

    pub(super) fn graphics_send(&self, kind: usize, touches: impl Fn(&Touch) -> bool) {
        self.sends_made.store(true, Ordering::Relaxed);
        let decided = self.flights(crate::submission::queue::host_queues::COMPUTE, 0, |flights, waited| {
            let live: Vec<_> = flights.iter().filter(|f| f.0 > waited).collect();
            let latest = live.last()?.0;
            Some((latest, live.iter().any(|(_, t)| t.is_none_or(&touches))))
        });
        if let Some(Some((latest, named))) = decided {
            let why = if named { crate::submission::queue::host_queues::WHY_SEND } else { crate::submission::queue::host_queues::WHY_UNTOLD };
            if self.order(crate::submission::queue::host_queues::GRAPHICS, latest, why) && !named {
                crate::submission::queue::host_queues::untold_send(kind);
            }
        }
    }

    pub(super) fn sends_signal(&self, submitted: &mut [u64; 2], late: bool) {
        if !self.sends_made.swap(false, Ordering::Relaxed) || !late {
            return;
        }
        match self.signal(submitted, crate::submission::queue::host_queues::GRAPHICS) {
            Ok(value) => {
                self.card_sent_at(crate::submission::queue::host_queues::GRAPHICS, value);
                self.sends_at.store(value, Ordering::Release);
            }
            Err(e) => fail_hr(e.code(), format_args!("the sends to the graphics queue could not be followed by a signal ({e})")),
        }
    }

    pub(super) fn title_ordered(&self, queue: usize, after: [u64; 2]) -> u64 {
        let other = after[crate::submission::queue::host_queues::other(queue)];
        self.ordered[queue].fetch_max(other, Ordering::AcqRel).max(other)
    }

    pub(super) fn order_graphics_submission(&self, g: &Touch, floor: u64) {
        use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};
        let Some(seen) = self.flights(COMPUTE, floor, |flights, waited| {
            across(GRAPHICS, g, flights, waited, floor)
        }) else {
            return;
        };
        let (value, why) = seen.conflict;
        self.order(GRAPHICS, value, why);
        if let Some((latest, found)) = seen.untold {
            let waited = self.order(GRAPHICS, latest, crate::submission::queue::host_queues::WHY_UNTOLD);
            crate::submission::queue::host_queues::untold_textures(GRAPHICS, found, waited);
        }
    }

    pub(super) fn order_compute_submission(&self, c: &Touch, title: u64, floor: u64, setup: bool) {
        use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};
        let mut need = (title, crate::submission::queue::host_queues::WHY_TITLE);
        let mut raise = |value: u64, why: usize| {
            if value > need.0 {
                need = (value, why);
            }
        };
        if setup {
            raise(self.signalled[GRAPHICS].load(Ordering::Acquire), crate::submission::queue::host_queues::WHY_SETUP);
        }
        raise(self.sends_at.load(Ordering::Acquire), crate::submission::queue::host_queues::WHY_SEND);
        let mut found = [0; 2];
        if let Some(seen) = self.flights(GRAPHICS, floor, |flights, waited| {
            across(COMPUTE, c, flights, waited, floor)
        }) {
            let (value, why) = seen.conflict;
            raise(value, why);
            if let Some((latest, textures)) = seen.untold {
                raise(latest, crate::submission::queue::host_queues::WHY_UNTOLD);
                found = textures;
            }
        }
        let (value, why) = need;
        let waited = self.order(COMPUTE, value, why) && why == crate::submission::queue::host_queues::WHY_UNTOLD;
        if found != [0; 2] {
            crate::submission::queue::host_queues::untold_textures(COMPUTE, found, waited);
        }
    }

    pub(super) fn behind_fetch(&self) {
        let mark = {
            let mut mark = RELAY_FETCH.lock().unwrap_or_else(|e| e.into_inner());
            match mark.as_mut() {
                Some(m) if m.told < m.value => {
                    m.told = m.value;
                    Some((m.fence.clone(), m.value))
                }
                _ => None,
            }
        };
        let Some((fence, value)) = mark else { return };
        match self.reach(&fence, value) {
            Reach::Reached => return,
            Reach::Running => {}
            Reach::Lost => fence_state::stop("the compute queue's order after the relay's fetch"),
        }
        super::issue::wait(
            self,
            &self.queues[crate::submission::queue::host_queues::COMPUTE],
            &fence,
            value,
            "the compute queue could not be told to wait for the relay's fetch",
        );
        crate::submission::queue::host_queues::waited(crate::submission::queue::host_queues::COMPUTE, crate::submission::queue::host_queues::WHY_FETCH);
        crate::diag::card_time::behind(crate::submission::queue::host_queues::COMPUTE, crate::diag::card_time::WAIT_ON_RELAY_FETCH);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS, WHY_CHECKED, WHY_COPIES, WHY_SHARED, WHY_SHORT};

    fn naming(texture: usize, write: bool) -> Touch {
        let mut t = Touch { whole: true, ..Touch::default() };
        t.textures.insert(texture, TextureAccess { write, bracket: false });
        t
    }

    #[test]
    fn a_submission_waits_for_the_flights_that_touch_what_it_does() {
        let (compute, reader, apart) = (naming(0x10, true), naming(0x10, false), naming(0x20, false));
        let seen = across(COMPUTE, &compute, &[(3, Some(&reader)), (4, Some(&apart))], 0, 0);
        assert_eq!(seen.conflict, (3, WHY_SHARED));
        assert_eq!(across(COMPUTE, &compute, &[(3, Some(&apart))], 0, 0).conflict.0, 0);
    }

    #[test]
    fn a_submission_waits_for_every_flight_when_one_of_them_did_not_note_what_it_touches() {
        let (compute, apart, short) = (naming(0x10, true), naming(0x20, false), Touch::default());
        let seen = across(COMPUTE, &compute, &[(3, Some(&apart)), (4, Some(&short)), (5, Some(&apart))], 0, 0);
        assert_eq!(seen.conflict, (4, WHY_SHORT));
        assert_eq!(across(COMPUTE, &compute, &[(3, None)], 0, 0).conflict, (3, WHY_SHORT));
        let seen = across(GRAPHICS, &short, &[(3, Some(&apart)), (5, Some(&compute))], 0, 0);
        assert_eq!(seen.conflict, (5, WHY_SHORT));
    }

    #[test]
    fn a_wait_is_told_by_what_the_two_submissions_share() {
        let empty = || Touch { whole: true, ..Touch::default() };
        let ranges = |shadow: usize| FastMap::from_iter([(shadow, vec![(0x1000, 0x2000)])]);
        let (writer, reader) = (Touch { writes: ranges(1), ..empty() }, Touch { reads: ranges(1), ..empty() });
        assert_eq!(across(COMPUTE, &writer, &[(3, Some(&reader))], 0, 0).conflict, (3, WHY_COPIES));
        assert_eq!(across(COMPUTE, &reader, &[(3, Some(&reader))], 0, 0).conflict.0, 0);
        let checked = |shadow: usize| Touch { card: FastSet::from_iter([shadow]), ..empty() };
        assert_eq!(across(COMPUTE, &checked(1), &[(3, Some(&checked(2)))], 0, 0).conflict, (3, WHY_CHECKED));
        let holding = || Touch { held: FastSet::from_iter([1]), ..empty() };
        assert!(meet(&writer, &holding(), true).copies && meet(&holding(), &writer, true).copies);
        let both = meet(&holding(), &holding(), true);
        assert!(both.held && both.why().is_none(), "a copy both only name is left to the title's fences");
        let mut moved = naming(0x10, false);
        moved.textures.insert(0x10, TextureAccess { write: false, bracket: true });
        assert_eq!(across(COMPUTE, &moved, &[(3, Some(&naming(0x10, false)))], 0, 0).conflict, (3, WHY_SHARED));
    }
}
