// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};

pub const RAISED: i32 = 1;
pub const UNREAD: i32 = i32::MAX;
pub const RAISE_FROM: usize = 16;
pub const HEAVY_US: u32 = 1_200;
pub const PICK_US: u32 = 3_000;
pub const SHIFT_US: u32 = 100;
pub const MOST_AHEAD: usize = 6;
pub const IN_ORDER: u32 = 2;
pub const MOST_THREADS: u32 = 16;
pub const MOST_SLOTS: usize = 128;
pub const MOST_QUEUED: usize = 120;
pub const DURATION_SLOTS: usize = 499;
pub const SAMPLE_CAP_US: u32 = 50_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Guest,
    Timed,
    Dynamic,
}

impl Order {
    pub fn read(value: Option<&str>) -> Self {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("0" | "fifo") => Self::Guest,
            Some("timed") => Self::Timed,
            _ => Self::Dynamic,
        }
    }
}

pub fn pick_from(value: Option<&str>) -> u32 {
    value.and_then(|v| v.trim().parse().ok()).filter(|us| (1..=SAMPLE_CAP_US).contains(us)).unwrap_or(PICK_US)
}

pub fn raise_on(value: Option<&str>, processors: impl FnOnce() -> usize) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        Some(v) if v.eq_ignore_ascii_case("all") => true,
        _ => processors() >= RAISE_FROM,
    }
}

pub const SEAT: i32 = 2;

pub fn recorder_seat(value: Option<&str>, raise: bool) -> Option<i32> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => None,
        Some("1" | "above") => Some(RAISED),
        Some("2" | "highest") => Some(SEAT),
        _ => raise.then_some(SEAT),
    }
}

pub fn raise_every_part(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case("all"))
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub wait: usize,
    pub function: usize,
    pub id: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phase {
    pub at: usize,
    pub ready: bool,
    pub function: usize,
    pub id: u32,
}

pub unsafe fn phase_of(task: usize, layout: &Layout) -> Option<Phase> {
    unsafe {
        let phase = (task as *const usize).read_unaligned();
        if phase == 0 {
            return None;
        }
        let wait = ((phase + layout.wait) as *const usize).read_unaligned();
        let ready = wait == 0 || AtomicI32::from_ptr(wait as *mut i32).load(Ordering::Acquire) < 0;
        let function = ((phase + layout.function) as *const usize).read_unaligned();
        let id = ((phase + layout.id) as *const u32).read_unaligned();
        Some(Phase {
            at: phase,
            ready,
            function,
            id,
        })
    }
}

pub fn critical(phase: &Phase, base: usize, lighting: usize, rt_bvh: (usize, u32)) -> bool {
    let rva = phase.function.wrapping_sub(base);
    rva == lighting || (rva, phase.id) == rt_bvh
}

pub trait ThreadPriority {
    fn get(&mut self) -> i32;
    fn set(&mut self, priority: i32) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raise {
    Kept,
    Failed,
    From(i32),
}

pub fn raise(thread: &mut impl ThreadPriority, target: i32) -> Raise {
    let before = thread.get();
    if before == UNREAD || before >= target {
        Raise::Kept
    } else if thread.set(target) {
        Raise::From(before)
    } else {
        Raise::Failed
    }
}

pub fn restore(thread: &mut impl ThreadPriority, raised: Raise) -> bool {
    match raised {
        Raise::From(before) => thread.set(before),
        Raise::Kept | Raise::Failed => true,
    }
}

pub fn smoothed(last: u32, sample_us: u64) -> u32 {
    let sample = sample_us.min(u64::from(SAMPLE_CAP_US));
    if last == 0 {
        return sample as u32;
    }
    ((u64::from(last) * 7 + sample) / 8) as u32
}

pub fn shift_matters(old: u32, next: u32, pick_from: u32) -> bool {
    let crosses = |at: u32| (old < at) != (next < at);
    next.abs_diff(old) >= SHIFT_US || crosses(HEAVY_US) || crosses(pick_from)
}

pub fn duration_key(function_rva: usize, id: u32) -> u64 {
    (1 << 63) | ((function_rva as u64 & 0x7FFF_FFFF) << 32) | u64::from(id)
}

pub fn duration_slot(keys: &[AtomicU64], key: u64, claim: bool) -> Option<usize> {
    let len = keys.len();
    let start = (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as usize % len.max(1);
    for probe in 0..len {
        let slot = (start + probe) % len;
        let found = keys[slot].load(Ordering::Acquire);
        if found == key {
            return Some(slot);
        }
        if found != 0 {
            continue;
        }
        if !claim {
            return None;
        }
        match keys[slot].compare_exchange(0, key, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Some(slot),
            Err(other) if other == key => return Some(slot),
            Err(_) => {}
        }
    }
    None
}

pub fn starting_weight(
    function_rva: usize,
    id: u32,
    by_id: &[(usize, u32, u32)],
    by_function: &[(usize, u32)],
) -> u32 {
    if let Some(&(_, _, us)) = by_id
        .iter()
        .find(|&&(f, n, _)| f == function_rva && n == id)
    {
        return us;
    }
    by_function
        .iter()
        .find(|&&(f, _)| f == function_rva)
        .map_or(0, |&(_, us)| us)
}

pub fn weight(measured: u32, starting: impl FnOnce() -> u32) -> u32 {
    if measured > 0 { measured } else { starting() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Queued {
    pub ready: bool,
    pub weight: u32,
}

impl Queued {
    pub const fn new(ready: bool, weight: u32) -> Self {
        Self { ready, weight }
    }

    pub fn ahead_weight(self) -> u32 {
        if self.ready { self.weight } else { 0 }
    }
}

pub struct Ring<'a> {
    pub slots: &'a mut [usize],
    pub read: usize,
    pub write: usize,
    pub count: usize,
}

impl Ring<'_> {
    pub fn slot(&self, k: usize) -> usize {
        (self.read + 1 + k) & (self.slots.len() - 1)
    }

    pub fn task(&self, k: usize) -> usize {
        self.slots[self.slot(k)]
    }

    pub fn orderable(&self) -> bool {
        let len = self.slots.len();
        len.is_power_of_two()
            && len <= MOST_SLOTS
            && (2..=MOST_QUEUED).contains(&self.count)
            && (self.read + self.count) % len == self.write % len
    }

    pub fn wave(&self) -> usize {
        let queued = self.count.min(self.slots.len());
        (0..queued).take_while(|&k| self.task(k) != 0).count()
    }
}

pub fn order_wave(queued: &[Queued], ahead: usize, order: &mut [u8; MOST_SLOTS]) -> usize {
    let n = queued.len().min(MOST_SLOTS);
    let limit = ahead.min(n);
    let mut went = 0;
    for (i, task) in queued[..n].iter().enumerate() {
        let weight = task.ahead_weight();
        if weight < HEAVY_US {
            continue;
        }
        let mut at = went;
        while at > 0 && weight > queued[usize::from(order[at - 1])].ahead_weight() {
            at -= 1;
        }
        if at < limit {
            went = (went + 1).min(limit);
            order.copy_within(at..went - 1, at + 1);
            order[at] = i as u8;
        }
    }
    let mut chosen = 0u128;
    for &i in &order[..went] {
        chosen |= 1 << i;
    }
    let mut next = went;
    for i in 0..n {
        if chosen & (1 << i) == 0 {
            order[next] = i as u8;
            next += 1;
        }
    }
    went
}

pub fn reorder_wave(
    ring: &mut Ring<'_>,
    pinned: usize,
    queued: impl Fn(usize) -> (Queued, usize),
    plan: impl FnOnce(&mut [Queued], &[usize], &mut [u8; MOST_SLOTS]) -> usize,
) -> Option<usize> {
    if !ring.orderable() {
        return None;
    }
    let wave = ring.wave();
    let pinned = pinned.min(wave);
    let n = wave - pinned;
    let mut tasks = [0usize; MOST_SLOTS];
    let mut seen = [Queued::new(false, 0); MOST_SLOTS];
    let mut phases = [0usize; MOST_SLOTS];
    for k in 0..n {
        tasks[k] = ring.task(pinned + k);
        (seen[k], phases[k]) = queued(tasks[k]);
    }
    let mut order = [0u8; MOST_SLOTS];
    let went = plan(&mut seen[..n], &phases[..n], &mut order);
    for k in 0..n {
        let task = tasks[usize::from(order[k])];
        if task != tasks[k] {
            let slot = ring.slot(pinned + k);
            ring.slots[slot] = task;
        }
    }
    Some(went)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub best: Option<(usize, u32, usize)>,
    pub producer: Option<usize>,
    pub a1: Option<usize>,
    pub end: usize,
    pub bound: u32,
}

pub fn scan(
    ring: &Ring<'_>,
    queued: impl Fn(usize) -> (Queued, usize),
    producer: impl Fn(usize) -> bool,
    a1: impl Fn(usize) -> bool,
) -> Scan {
    let len = ring.slots.len();
    let count = ring.count.min(len);
    let mut scan = Scan { end: ring.slot(count), ..Scan::default() };
    for k in 1..count {
        let task = ring.task(k);
        if task == 0 {
            scan.end = ring.slot(k);
            break;
        }
        let (q, phase) = queued(task);
        scan.bound = scan.bound.max(q.weight);
        if !q.ready {
            continue;
        }
        if producer(phase) {
            scan.producer = Some(k);
        }
        if a1(phase) {
            scan.a1 = Some(k);
        }
        if q.weight > scan.best.map_or(0, |(_, w, _)| w) {
            scan.best = Some((k, q.weight, phase));
        }
    }
    scan
}

pub fn picks_over(head: Queued, weight: u32, pick_from: u32) -> bool {
    !head.ready || (weight >= pick_from && weight > head.weight)
}

pub const WRITE_DONE: u64 = 1 << 16;

pub fn segment_stamp(revision: u64, write: usize) -> Option<u64> {
    let completed = (revision / WRITE_DONE) & ((1 << 27) - 1);
    revision.is_multiple_of(WRITE_DONE).then_some(completed << 7 | (write as u64 & 127))
}

pub fn segment_packed(stamp: u64, head: usize, end: usize, bound: u32) -> Option<u64> {
    let bound = u16::try_from(bound).ok()?;
    Some(stamp << 30 | (head as u64 & 127) << 23 | (end as u64 & 127) << 16 | u64::from(bound))
}

pub fn segment_bound(cached: u64, stamp: u64, head: usize) -> Option<u32> {
    if cached == 0 || cached >> 30 != stamp {
        return None;
    }
    let start = (cached >> 23) as usize & 127;
    let end = (cached >> 16) as usize & 127;
    let distance = |slot: usize| slot.wrapping_sub(start) & 127;
    (distance(head) < distance(end)).then_some((cached & 0xFFFF) as u32)
}

pub fn bring_to_head(ring: &mut Ring<'_>, k: usize) {
    let task = ring.task(k);
    for j in (1..=k).rev() {
        let (to, from) = (ring.slot(j), ring.slot(j - 1));
        ring.slots[to] = ring.slots[from];
    }
    let head = ring.slot(0);
    ring.slots[head] = task;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    Ahead,
    InOrder,
    MayPick,
}

#[repr(align(64))]
struct Line<T>(T);

pub struct Ahead {
    takes: AtomicU32,
    granted: AtomicU32,
    running: Line<AtomicU32>,
    threads: AtomicU32,
}

impl Default for Ahead {
    fn default() -> Self {
        Self::new()
    }
}

impl Ahead {
    pub const fn new() -> Self {
        Self {
            takes: AtomicU32::new(0),
            granted: AtomicU32::new(0),
            running: Line(AtomicU32::new(0)),
            threads: AtomicU32::new(0),
        }
    }

    pub fn room(threads: u32, running: u32) -> usize {
        threads.saturating_sub(IN_ORDER).saturating_sub(running) as usize
    }

    pub fn hand_out(&self, woken: usize, threads: u32) -> (usize, usize) {
        let taken = self.takes.swap(0, Ordering::AcqRel);
        let threads = woken.min(threads as usize).min(MOST_THREADS as usize) as u32;
        self.threads.store(threads, Ordering::Relaxed);
        let pinned = self.granted.load(Ordering::Relaxed).saturating_sub(taken);
        self.granted.store(pinned, Ordering::Relaxed);
        let room = Self::room(threads, self.running.0.load(Ordering::Acquire));
        (room.min(MOST_AHEAD), pinned as usize)
    }

    pub fn put_ahead(&self, went: usize) {
        self.granted.fetch_add(went as u32, Ordering::Relaxed);
        self.running.0.fetch_add(went as u32, Ordering::AcqRel);
    }

    pub fn take(&self, count: usize) -> Take {
        let taken = self.takes.fetch_add(1, Ordering::Relaxed);
        let threads = self.threads.load(Ordering::Relaxed);
        let running = self.running.0.load(Ordering::Acquire);
        if taken < self.granted.load(Ordering::Relaxed) {
            Take::Ahead
        } else if count <= 1
            || count > MOST_QUEUED
            || taken < threads
            || Self::room(threads, running) == 0
        {
            Take::InOrder
        } else {
            Take::MayPick
        }
    }

    pub fn picked(&self) {
        self.running.0.fetch_add(1, Ordering::AcqRel);
    }

    pub fn finished(&self) {
        let less = |n: u32| n.checked_sub(1);
        let _ = self
            .running
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, less);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CallSite {
    pub name: &'static str,
    pub rva: usize,
    pub bytes: [u8; 5],
}

impl CallSite {
    pub fn target(&self) -> usize {
        let [_, b1, b2, b3, b4] = self.bytes;
        (self.rva + 5).wrapping_add_signed(i32::from_le_bytes([b1, b2, b3, b4]) as isize)
    }
}

pub fn place_group<H: Copy, E: std::fmt::Display>(
    sites: &[(CallSite, H)],
    read: impl Fn(&CallSite) -> [u8; 5],
    mut place: impl FnMut(&CallSite, H) -> Result<(), E>,
    mut undo: impl FnMut(&CallSite) -> Result<(), E>,
) -> Result<(), String> {
    for (site, _) in sites {
        let found = read(site);
        if site.bytes[0] != 0xE8 || found != site.bytes {
            let (name, rva, build) = (site.name, site.rva, site.bytes);
            return Err(format!(
                "{name} at title+{rva:#x}: {found:02x?}, the build's {build:02x?}"
            ));
        }
    }
    for (n, &(site, hook)) in sites.iter().enumerate() {
        if let Err(e) = place(&site, hook) {
            let mut why = format!("{} at title+{:#x} not redirected: {e}", site.name, site.rva);
            for (done, _) in sites[..n].iter().rev() {
                if let Err(e) = undo(done) {
                    let (name, rva) = (done.name, done.rva);
                    why += &format!(
                        "; {name} at title+{rva:#x} stays redirected and passes through: {e}"
                    );
                }
            }
            return Err(why);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_shift_that_can_change_a_choice_moves_the_revision() {
        assert!(!shift_matters(5_000, 5_099, PICK_US));
        assert!(!shift_matters(5_000, 4_901, PICK_US));
        assert!(shift_matters(5_000, 5_100, PICK_US));
        assert!(!shift_matters(0, 50, PICK_US));
        assert!(shift_matters(HEAVY_US - 10, HEAVY_US + 10, PICK_US));
        assert!(shift_matters(PICK_US, PICK_US - 1, PICK_US));
        assert!(!shift_matters(PICK_US, PICK_US - 1, 2_000));
        assert!(shift_matters(2_000, 1_999, 2_000));
    }

    #[test]
    fn a_thread_back_for_more_picks_from_three_milliseconds_unless_told() {
        assert_eq!(pick_from(None), PICK_US);
        assert_eq!(pick_from(Some(" 1200 ")), 1_200);
        for wrong in ["", "0", "-5", "1.2", "50001", "yes"] {
            assert_eq!(pick_from(Some(wrong)), PICK_US, "{wrong}");
        }
    }

    #[test]
    fn recording_threads_sit_at_highest_where_phases_are_raised() {
        assert_eq!(recorder_seat(None, true), Some(SEAT));
        assert_eq!(recorder_seat(None, false), None);
        assert_eq!(recorder_seat(Some(" 1 "), false), Some(RAISED));
        assert_eq!(recorder_seat(Some("highest"), false), Some(SEAT));
        assert_eq!(recorder_seat(Some("off"), true), None);
    }

    #[test]
    fn the_boost_switch_reads_its_scope() {
        assert!(raise_on(Some(" ALL "), || 4));
        assert!(raise_every_part(Some("all")));
        assert!(!raise_every_part(Some("1")));
        assert!(!raise_every_part(None));
        assert!(!raise_on(Some("0"), || 64));
        assert!(raise_on(None, || RAISE_FROM));
    }

    #[test]
    fn bounded_selection_matches_a_stable_sort_for_every_wave() {
        let weights = [0, 1199, 1200, 1600, 0, 7000, 1200];
        for n in 0..=MOST_SLOTS {
            let queued: Vec<Queued> = (0..n).map(|i| Queued::new(i % 5 != 4, weights[(i * 3 + n) % 7])).collect();
            for ahead in 0..=MOST_AHEAD {
                let mut heavy: Vec<usize> = (0..n).filter(|&i| queued[i].ahead_weight() >= HEAVY_US).collect();
                heavy.sort_by_key(|&i| std::cmp::Reverse(queued[i].ahead_weight()));
                heavy.truncate(ahead);
                let mut expected = heavy.clone();
                expected.extend((0..n).filter(|i| !heavy.contains(i)));
                let mut order = [0u8; MOST_SLOTS];
                assert_eq!(order_wave(&queued, ahead, &mut order), heavy.len());
                assert_eq!(order[..n].iter().map(|&i| usize::from(i)).collect::<Vec<_>>(), expected);
            }
        }
    }

    #[test]
    fn a_wave_plan_moves_only_the_tasks_behind_the_pinned_ones() {
        let mut slots = [0usize; 8];
        slots[1..7].copy_from_slice(&[10, 11, 12, 13, 14, 15]);
        let mut ring = Ring { slots: &mut slots, read: 0, write: 6, count: 6 };
        let queued = |task: usize| (Queued::new(task != 12, 1000 * task as u32), task + 100);
        let went = reorder_wave(&mut ring, 2, queued, |seen, phases, order| {
            assert_eq!(phases, [112, 113, 114, 115]);
            assert_eq!(seen[0], Queued::new(false, 12_000));
            order[..4].copy_from_slice(&[3, 0, 2, 1]);
            1
        });
        assert_eq!(went, Some(1));
        assert_eq!(slots[1..7], [10, 11, 15, 12, 14, 13]);
        let mut slots = [0usize; 8];
        slots[1] = 10;
        let mut ring = Ring { slots: &mut slots, read: 0, write: 1, count: 1 };
        assert_eq!(reorder_wave(&mut ring, 0, queued, |_, _, _| unreachable!("one task is no wave to order")), None);
    }

    #[test]
    fn segment_stamps_wrap_and_bounds_cover_only_their_segment() {
        let wrap = (1 << 27) * WRITE_DONE;
        assert_eq!(segment_stamp(wrap - WRITE_DONE, 127), Some((1 << 34) - 1));
        assert_eq!(segment_stamp(wrap, 127), Some(127));
        assert_eq!(segment_stamp(wrap + 1, 127), None);
        let stamp = segment_stamp(5 * WRITE_DONE, 3).unwrap();
        let packed = segment_packed(stamp, 120, 6, 2500).unwrap();
        assert_eq!(segment_bound(packed, stamp, 123), Some(2500));
        assert_eq!(segment_bound(packed, stamp, 5), Some(2500));
        assert_eq!(segment_bound(packed, stamp, 6), None);
        assert_eq!(segment_bound(packed, stamp + 1, 123), None);
        assert_eq!(segment_bound(0, stamp, 123), None);
        assert_eq!(segment_packed(stamp, 0, 1, 70_000), None);
    }

    #[test]
    fn a_scan_weighs_waiting_tasks_into_the_bound_but_picks_only_ready_ones() {
        let mut slots = [0usize; 8];
        slots[1..6].copy_from_slice(&[10, 11, 12, 13, 14]);
        let ring = Ring { slots: &mut slots, read: 0, write: 5, count: 5 };
        let queued = |task: usize| match task {
            11 => (Queued::new(false, 9000), 111),
            12 => (Queued::new(true, 4000), 112),
            13 => (Queued::new(true, 5000), 113),
            _ => (Queued::new(true, 100), task + 100),
        };
        let scan = scan(&ring, queued, |phase| phase == 112, |phase| phase == 113 || phase == 111);
        assert_eq!(scan.best, Some((3, 5000, 113)));
        assert_eq!(scan.producer, Some(2));
        assert_eq!(scan.a1, Some(3));
        assert_eq!(scan.bound, 9000);
        assert_eq!(scan.end, ring.slot(5));
        assert!(picks_over(Queued::new(true, 100), 5000, PICK_US));
        assert!(!picks_over(Queued::new(true, 6000), 5000, PICK_US));
        assert!(!picks_over(Queued::new(true, 100), 2999, PICK_US));
        assert!(picks_over(Queued::new(true, 100), 2999, HEAVY_US));
        assert!(!picks_over(Queued::new(true, 3000), 2999, HEAVY_US));
        assert!(picks_over(Queued::new(false, 100), 1, PICK_US));
    }

    #[test]
    fn a_wave_counts_each_of_ten_threads() {
        let ahead = Ahead::new();
        assert_eq!(ahead.hand_out(20, 10), (MOST_AHEAD, 0));
        ahead.put_ahead(MOST_AHEAD);
        let takes: Vec<Take> = (0..11).map(|_| ahead.take(20)).collect();
        assert!(takes[..MOST_AHEAD].iter().all(|&take| take == Take::Ahead));
        assert!(takes[MOST_AHEAD..10].iter().all(|&take| take == Take::InOrder));
        assert_eq!(takes[10], Take::MayPick);
    }
}
