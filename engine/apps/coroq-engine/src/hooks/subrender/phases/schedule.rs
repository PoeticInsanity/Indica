// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};

pub const RAISED: i32 = 1;
pub const UNREAD: i32 = i32::MAX;
pub const RAISE_FROM: usize = 16;
pub const RAISE_FROM_FAST: usize = 12;
pub const BARE_CORES: usize = 6;
pub const HEAVY_US: u32 = 1_200;
pub const PICK_US: u32 = 3_000;
pub const SHIFT_US: u32 = 100;
pub const MOST_AHEAD: usize = 6;
pub const IN_ORDER: u32 = 2;
pub const IN_ORDER_FILLED: u32 = 1;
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

pub fn switched_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| ["1", "on", "true", "yes"].iter().any(|on| v.trim().eq_ignore_ascii_case(on)))
}

pub fn pick_from(value: Option<&str>, unasked: u32) -> u32 {
    value.and_then(|v| v.trim().parse().ok()).filter(|us| (1..=SAMPLE_CAP_US).contains(us)).unwrap_or(unasked)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Never,
    Always,
    TwoInFour,
}

impl Fill {
    pub fn read(value: Option<&str>) -> Self {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("1" | "on" | "true" | "yes") => Self::Always,
            Some("2" | "alternate") => Self::TwoInFour,
            _ => Self::Never,
        }
    }

    pub fn on(self, frame: u32, turn: impl FnOnce() -> bool) -> bool {
        match self {
            Self::Never => false,
            Self::Always => turn(),
            Self::TwoInFour => frame & 2 != 0,
        }
    }

    pub fn says(self) -> &'static str {
        match self {
            Self::Never => "two threads in the title's order",
            Self::Always => {
                "one thread in the title's order, which goes past a phase that still waits (COROQ_PHASE_FILL)"
            }
            Self::TwoInFour => {
                "in two frames of four one thread in the title's order, which goes past a phase that still waits, \
                 and two in the others (COROQ_PHASE_FILL=alternate)"
            }
        }
    }
}

pub fn raise_on(value: Option<&str>, processors: impl FnOnce() -> [usize; 2]) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        Some(v) if v.eq_ignore_ascii_case("all") => true,
        _ => {
            let [usable, fast] = processors();
            usable >= RAISE_FROM || fast >= RAISE_FROM_FAST
        }
    }
}

pub fn bare_cores(usable_fast_and_cores: [usize; 3]) -> bool {
    usable_fast_and_cores == [BARE_CORES; 3]
}

pub const SEAT: i32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    rank: i32,
    below_a_late_update: bool,
    only_without_flow: bool,
}

impl Seat {
    const WHILE_LATE: Seat = Seat { below_a_late_update: true, ..Seat::at(SEAT) };
    const WITHOUT_FLOW: Seat = Seat { only_without_flow: true, ..Seat::at(SEAT) };

    pub const fn at(rank: i32) -> Seat {
        Seat { rank, below_a_late_update: false, only_without_flow: false }
    }

    pub fn now(self, rays_are_off: fn() -> bool, update_is_late: fn() -> bool, flow_shows: fn() -> bool) -> Option<i32> {
        if self.only_without_flow && flow_shows() {
            return None;
        }
        Some(if self.below_a_late_update && rays_are_off() && update_is_late() { RAISED } else { self.rank })
    }

    pub fn told(self) -> String {
        let late = if self.below_a_late_update {
            format!(", {RAISED:+} without ray tracing, while the title's update is done after the render thread")
        } else if self.only_without_flow {
            ", while Indica Flow shows no image,".to_owned()
        } else {
            String::new()
        };
        format!("{:+}{late}", self.rank)
    }
}

fn asked_seat(value: Option<&str>) -> Option<Option<Seat>> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => Some(None),
        "1" | "above" => Some(Some(Seat::at(RAISED))),
        "2" | "highest" => Some(Some(Seat::at(SEAT))),
        "auto" => Some(Some(Seat::WHILE_LATE)),
        _ => None,
    }
}

pub fn recorder_seat(value: Option<&str>, raise: bool, bare: bool) -> Option<Seat> {
    asked_seat(value).unwrap_or(match (raise, bare) {
        (true, _) => Some(Seat::at(SEAT)),
        (false, true) => Some(Seat::WITHOUT_FLOW),
        (false, false) => None,
    })
}

pub fn recorder_seats(value: Option<&str>, raise: bool, bare: bool) -> [Option<Seat>; 2] {
    let [usual, asked] = [None, value].map(|value| recorder_seat(value, raise, bare));
    [usual.filter(|_| asked != usual), asked]
}

pub fn seat_rule(value: Option<&str>, raise: bool, bare: bool) -> &'static str {
    match asked_seat(value) {
        Some(_) => "as the switch asks",
        None if raise => "critical phases are raised here",
        None if bare => "six processors here, each on a core of its own",
        None => "no default speaks for this PC",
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

pub fn reseat(thread: &mut impl ThreadPriority, held: Raise, seat: Option<i32>) -> (Raise, bool) {
    let Raise::From(own) = held else {
        return (seat.map_or(Raise::Kept, |seat| raise(thread, seat)), true);
    };
    let higher = seat.filter(|&seat| seat > own);
    let done = thread.set(higher.unwrap_or(own));
    (if done && higher.is_none() { Raise::Kept } else { held }, done)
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

pub fn weight(measured: u32, starting: impl Fn() -> u32, handed_over: bool) -> u32 {
    if handed_over {
        return measured.max(starting());
    }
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

pub fn first_ready(ring: &Ring<'_>, ready: impl Fn(usize) -> bool) -> Option<usize> {
    let queued = ring.count.min(ring.slots.len());
    (0..queued).map(|k| ring.task(k)).take_while(|&task| task != 0).position(ready)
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
    in_order: AtomicU32,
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
            in_order: AtomicU32::new(IN_ORDER),
        }
    }

    pub fn room(threads: u32, in_order: u32, running: u32) -> usize {
        threads.saturating_sub(in_order).saturating_sub(running) as usize
    }

    pub fn hand_out(&self, woken: usize, threads: u32, in_order: u32) -> (usize, usize) {
        let taken = self.takes.swap(0, Ordering::AcqRel);
        let threads = woken.min(threads as usize).min(MOST_THREADS as usize) as u32;
        self.threads.store(threads, Ordering::Relaxed);
        self.in_order.store(in_order, Ordering::Relaxed);
        let pinned = self.granted.load(Ordering::Relaxed).saturating_sub(taken);
        self.granted.store(pinned, Ordering::Relaxed);
        let room = Self::room(threads, in_order, self.running.0.load(Ordering::Acquire));
        (room.min(MOST_AHEAD), pinned as usize)
    }

    pub fn put_ahead(&self, went: usize) {
        self.granted.fetch_add(went as u32, Ordering::Relaxed);
        self.running.0.fetch_add(went as u32, Ordering::AcqRel);
    }

    pub fn take(&self, count: usize) -> Take {
        let taken = self.takes.fetch_add(1, Ordering::Relaxed);
        let threads = self.threads.load(Ordering::Relaxed);
        let in_order = self.in_order.load(Ordering::Relaxed);
        let running = self.running.0.load(Ordering::Acquire);
        if taken < self.granted.load(Ordering::Relaxed) {
            Take::Ahead
        } else if count <= 1
            || count > MOST_QUEUED
            || taken < threads
            || Self::room(threads, in_order, running) == 0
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
    fn a_phase_whose_lists_others_carry_out_keeps_its_place_in_the_wave() {
        let starting = || 23_000;
        let told = [(3_300, true), (0, true), (30_000, true), (3_300, false), (0, false)];
        let weights = told.map(|(measured, handed_over)| weight(measured, starting, handed_over));
        assert_eq!(weights, [23_000, 23_000, 30_000, 3_300, 23_000]);
        assert_eq!(weight(3_300, || 0, true), 3_300, "a build whose table does not name it");

        let first = |handed_over| {
            let others = [9_200, 7_000, 5_600, 5_300, 3_400, 3_350].map(|us| Queued::new(true, us));
            let mut wave = vec![Queued::new(true, 100), Queued::new(true, weight(3_300, starting, handed_over))];
            wave.extend(others);
            let mut order = [0; MOST_SLOTS];
            assert_eq!(order_wave(&wave, 6, &mut order), 6);
            order[..6].iter().position(|&i| i == 1)
        };
        assert_eq!([true, false].map(first), [Some(0), None]);
    }

    #[test]
    fn a_thread_back_for_more_picks_from_three_milliseconds_unless_told() {
        assert_eq!([PICK_US, HEAVY_US].map(|unasked| pick_from(None, unasked)), [PICK_US, HEAVY_US]);
        assert_eq!(pick_from(Some(" 1500 "), PICK_US), 1_500);
        for wrong in ["", "0", "-5", "1.2", "50001", "yes"] {
            assert_eq!(pick_from(Some(wrong), PICK_US), PICK_US, "{wrong}");
        }
    }

    #[test]
    fn a_switch_that_is_off_by_default_goes_on_only_when_asked() {
        assert_eq!(["1", " On ", "true", "yes"].map(|v| switched_on(Some(v))), [true; 4]);
        assert_eq!([None, Some(""), Some("0"), Some("off"), Some("2")].map(switched_on), [false; 5]);
    }

    #[test]
    fn waves_are_filled_only_when_asked() {
        assert_eq!(["1", " On ", "true", "yes"].map(|v| Fill::read(Some(v))), [Fill::Always; 4]);
        assert_eq!(["2", "Alternate"].map(|v| Fill::read(Some(v))), [Fill::TwoInFour; 2]);
        assert_eq!([None, Some(""), Some("0"), Some("off"), Some("3")].map(Fill::read), [Fill::Never; 5]);
        assert_eq!([true, false].map(|turn| Fill::Always.on(2, || turn)), [true, false]);
        assert!(!Fill::Never.on(2, || true));
    }

    #[test]
    fn each_rule_follows_itself_as_often_as_the_other() {
        let on = |frame: u32| Fill::TwoInFour.on(frame, || panic!("no turn is asked for"));
        let mut pairs = [[0; 2]; 2];
        for frame in 0..400 {
            pairs[usize::from(on(frame))][usize::from(on(frame + 1))] += 1;
        }
        assert_eq!(pairs, [[100; 2]; 2]);
    }

    #[test]
    fn recording_threads_sit_at_highest_where_phases_are_raised() {
        assert_eq!(recorder_seat(None, true, false), Some(Seat::at(SEAT)));
        assert_eq!(recorder_seat(None, false, false), None);
        assert_eq!(recorder_seat(Some(" 1 "), false, false), Some(Seat::at(RAISED)));
        assert_eq!(recorder_seat(Some("highest"), false, false), Some(Seat::at(SEAT)));
        assert_eq!(recorder_seat(Some("off"), true, false), None);
        assert_eq!(recorder_seat(Some(" Auto"), false, false), Some(Seat::WHILE_LATE));
    }

    #[test]
    fn six_processors_without_a_second_thread_record_first_and_no_other_small_pc_does() {
        let seat = |seen: [usize; 3], value: Option<&str>| {
            let raise = raise_on(None, || [seen[0], seen[1]]);
            let bare = !raise && bare_cores(seen);
            (raise, recorder_seats(value, raise, bare), seat_rule(value, raise, bare))
        };
        let [first, alone] = [Seat::at(SEAT), Seat::WITHOUT_FLOW].map(Some);
        let six = "six processors here, each on a core of its own";
        assert_eq!(seat([6, 6, 6], None), (false, [None, alone], six));
        assert_eq!(seat([6, 6, 6], Some("x")), (false, [None, alone], six));
        assert_eq!(seat([6, 6, 6], Some("0")), (false, [alone, None], "as the switch asks"));
        assert_eq!(seat([6, 6, 6], Some("2")), (false, [alone, first], "as the switch asks"));
        for seen in [[4, 4, 4], [8, 8, 8], [6, 6, 3], [6, 2, 6], [6, 6, 0], [8, 8, 4]] {
            assert_eq!(seat(seen, None), (false, [None; 2], "no default speaks for this PC"), "{seen:?}");
        }
        for seen in [[12, 12, 6], [16, 16, 8], [32, 32, 16]] {
            assert!(!bare_cores(seen));
            assert_eq!(seat(seen, None), (true, [None, first], "critical phases are raised here"), "{seen:?}");
        }
    }

    #[test]
    fn six_bare_cores_have_no_seat_while_coroq_flow_shows_images() {
        let [no, yes]: [fn() -> bool; 2] = [|| false, || true];
        let now = |value, raise| [no, yes].map(|flow| recorder_seat(value, raise, true).and_then(|seat| seat.now(no, no, flow)));
        assert_eq!(now(None, false), [Some(SEAT), None]);
        assert_eq!(now(None, true), [Some(SEAT); 2], "where phases are raised it does not matter");
        for (asked, seat) in [("0", None), ("1", Some(RAISED)), ("2", Some(SEAT)), ("auto", Some(SEAT))] {
            assert_eq!(now(Some(asked), false), [seat; 2], "{asked}");
        }
        let told = recorder_seat(None, false, true).map(Seat::told);
        assert_eq!(told.as_deref(), Some("+2, while Indica Flow shows no image,"));
    }

    #[test]
    fn a_seat_follows_the_update_only_where_it_is_asked_to() {
        let [off, on]: [fn() -> bool; 2] = [|| false, || true];
        let now = |seat: Seat| [(off, off), (off, on), (on, off), (on, on)].map(|(rays, late)| seat.now(rays, late, off).unwrap());
        assert_eq!([Seat::at(RAISED), Seat::at(SEAT)].map(now), [[RAISED; 4], [SEAT; 4]]);
        assert_eq!(now(Seat::WHILE_LATE), [SEAT, SEAT, SEAT, RAISED]);
        assert_eq!(Seat::at(RAISED).told(), "+1");
        let told = "+2, +1 without ray tracing, while the title's update is done after the render thread";
        assert_eq!(Seat::WHILE_LATE.told(), told);
    }

    struct Seated {
        at: i32,
        moves: Vec<i32>,
        holds: bool,
    }

    impl ThreadPriority for Seated {
        fn get(&mut self) -> i32 {
            self.at
        }

        fn set(&mut self, priority: i32) -> bool {
            self.moves.push(priority);
            if !self.holds {
                self.at = priority;
            }
            !self.holds
        }
    }

    #[test]
    fn a_thread_goes_from_one_seat_to_the_next_without_its_own_in_between() {
        let mut thread = Seated { at: 0, moves: Vec::new(), holds: false };
        let mut held = Raise::Kept;
        let steps = [Some(2), Some(1), Some(2), Some(0), Some(1), None, None].map(|seat| {
            let done;
            (held, done) = reseat(&mut thread, held, seat);
            (thread.at, held, done, std::mem::take(&mut thread.moves))
        });
        let from = Raise::From(0);
        let expected = [
            (2, from, true, vec![2]),
            (1, from, true, vec![1]),
            (2, from, true, vec![2]),
            (0, Raise::Kept, true, vec![0]),
            (1, from, true, vec![1]),
            (0, Raise::Kept, true, vec![0]),
            (0, Raise::Kept, true, vec![]),
        ];
        assert_eq!(steps, expected);
    }

    #[test]
    fn a_thread_that_could_not_move_still_knows_its_own_seat() {
        let mut thread = Seated { at: 2, moves: Vec::new(), holds: true };
        assert_eq!(reseat(&mut thread, Raise::From(-1), Some(1)), (Raise::From(-1), false));
        thread.holds = false;
        assert_eq!(reseat(&mut thread, Raise::From(-1), None), (Raise::Kept, true));
        assert_eq!((thread.at, thread.moves), (-1, vec![1, -1]));
        let mut higher = Seated { at: 15, moves: Vec::new(), holds: false };
        assert_eq!(reseat(&mut higher, Raise::Kept, Some(2)), (Raise::Kept, true));
        assert!(higher.moves.is_empty(), "a thread the title seats higher is left there");
    }

    #[test]
    fn a_seat_asked_for_takes_turns_with_the_one_they_have_unasked() {
        let turns = |value| recorder_seats(value, true, false);
        let [usual, below] = [SEAT, RAISED].map(|rank| Some(Seat::at(rank)));
        assert_eq!(turns(Some("1")), [usual, below]);
        assert_eq!(turns(Some("auto")), [usual, Some(Seat::WHILE_LATE)]);
        assert_eq!(turns(Some("0")), [usual, None]);
        assert_eq!([None, Some(""), Some("2")].map(turns), [[None, usual]; 3]);
        assert_eq!([None, Some("1")].map(|value| recorder_seats(value, false, false)), [[None; 2], [None, below]]);
    }

    #[test]
    fn the_boost_switch_reads_its_scope() {
        assert!(raise_on(Some(" ALL "), || [4, 4]));
        assert!(raise_every_part(Some("all")));
        assert!(!raise_every_part(Some("1")));
        assert!(!raise_every_part(None));
        assert!(!raise_on(Some("0"), || [64, 64]));
    }

    #[test]
    fn the_image_is_recorded_first_from_six_cores_with_two_threads_each() {
        let raised = |seen: [usize; 2]| raise_on(None, || seen);
        assert!([[12, 12], [16, 8], [16, 12], [16, 16], [20, 12], [32, 32]].into_iter().all(raised));
        assert!(![[4, 4], [6, 6], [8, 8], [12, 4], [14, 6]].into_iter().any(raised));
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

    const NEVER: u32 = u32::MAX;

    struct Played {
        ends: Vec<u32>,
        stood_beside_a_ready_one: usize,
    }

    impl Played {
        fn wave(&self) -> u32 {
            self.ends.iter().copied().max().unwrap()
        }
    }

    fn played(wave: &[(u32, u32)], threads: u32, fills: bool) -> Played {
        let ready = |task: usize, now: u32| wave[task - 1].1 <= now;
        let queued = |task: usize, now: u32| (Queued::new(ready(task, now), wave[task - 1].0), task);
        let mut slots = [0usize; MOST_SLOTS];
        for task in 1..=wave.len() {
            slots[task] = task;
        }
        let last = wave.len() + threads as usize;
        let mut ring = Ring { slots: &mut slots, read: 0, write: last, count: last };
        let ahead = Ahead::new();
        let (room, pinned) = ahead.hand_out(threads as usize, threads, if fills { IN_ORDER_FILLED } else { IN_ORDER });
        let plan = |seen: &mut [Queued], _: &[usize], order: &mut [u8; MOST_SLOTS]| order_wave(seen, room, order);
        ahead.put_ahead(reorder_wave(&mut ring, pinned, |task| queued(task, 0), plan).unwrap());
        let mut back: Vec<(u32, u32)> = (0..threads).map(|thread| (0, thread)).collect();
        let mut heavy = Vec::new();
        let mut out = Played { ends: vec![0; wave.len()], stood_beside_a_ready_one: 0 };
        while let Some(&(now, thread)) = back.iter().min() {
            back.retain(|&(_, other)| other != thread);
            heavy.retain(|&end| end > now || {
                ahead.finished();
                false
            });
            if ring.task(0) == 0 {
                continue;
            }
            let past = |ring: &Ring<'_>| match first_ready(ring, |task| ready(task, now)) {
                Some(place) if fills => place,
                _ => 0,
            };
            let (place, runs_ahead) = match ahead.take(ring.count) {
                Take::Ahead => (0, true),
                Take::InOrder => (past(&ring), false),
                Take::MayPick => match scan(&ring, |task| queued(task, now), |_| false, |_| false).best {
                    Some((k, weight, _))
                        if picks_over(queued(ring.task(0), now).0, weight, if fills { HEAVY_US } else { PICK_US }) =>
                    {
                        ahead.picked();
                        (k, true)
                    }
                    _ => (past(&ring), false),
                },
            };
            bring_to_head(&mut ring, place);
            let task = ring.task(0);
            (ring.read, ring.count) = (ring.slot(0), ring.count - 1);
            let (us, ready_at) = wave[task - 1];
            let waits_beside = !ready(task, now) && first_ready(&ring, |other| ready(other, now)).is_some();
            out.stood_beside_a_ready_one += usize::from(waits_beside);
            assert_eq!(out.ends[task - 1], 0, "phase {task} is taken twice");
            let end = if ready_at == NEVER { NEVER } else { now.max(ready_at) + us };
            out.ends[task - 1] = end;
            if end != NEVER {
                back.push((end, thread));
            }
            if runs_ahead {
                heavy.push(end);
            }
        }
        out
    }

    fn some_wave(seed: usize) -> Vec<(u32, u32)> {
        let mut state = seed as u64 + 1;
        let mut any = |of: usize| {
            state = state.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
            (state >> 33) as usize % of
        };
        let (weights, ready_at) = ([20, 300, 900, 1_500, 4_000, 11_000], [0, 0, 0, 900, 1_100, 3_000]);
        (0..2 + seed % 80).map(|_| (weights[any(6)], ready_at[any(6)])).collect()
    }

    #[test]
    fn a_filled_wave_lets_no_thread_stand_beside_a_ready_phase() {
        let mut stood_before = 0;
        for seed in 0..600 {
            let wave = some_wave(seed);
            for threads in [4, 8, 10] {
                let filled = played(&wave, threads, true);
                assert_eq!(filled.stood_beside_a_ready_one, 0, "seed {seed}, {threads} threads");
                assert!(filled.ends.iter().all(|&end| end != 0 && end != NEVER), "seed {seed}: a phase was not taken");
                stood_before += played(&wave, threads, false).stood_beside_a_ready_one;
            }
        }
        assert!(stood_before > 1_000, "{stood_before}");
    }

    #[test]
    fn a_list_that_never_comes_holds_no_phase_but_its_own() {
        for seed in 0..200 {
            for held in 1..=12 {
                let mut wave = some_wave(seed);
                wave.iter_mut().step_by(1 + seed % 5).take(held).for_each(|phase| phase.1 = NEVER);
                let held = wave.iter().filter(|phase| phase.1 == NEVER).count();
                let ends = played(&wave, 8, true).ends;
                for (&(us, ready_at), &end) in wave.iter().zip(&ends) {
                    let runs = ready_at == 0 || (ready_at != NEVER && held < 8);
                    assert!(!runs || (us..NEVER).contains(&end), "seed {seed}, {held} held: {us} us left behind");
                }
            }
        }
    }

    const CITY: (&[i32], u32, u32) = (
        &[
            10, 60, 3_650, 1_400, -740, -140, -110, -330, 20, 90, 40, 1_210, 150, 70, 40, 20, 240, 1_430, 840, 100,
            280, -160, -4_200, -2_670, -4_220, -30, -610, -7_630, -3_750, -2_050, -760, -1_740, -50, -20, -20,
            -4_840, -150, -2_360, -280, -330, -410, -1_120, -190, -760, -1_800, -6_390, -1_290, -1, -30, 350, 60,
            30, 20, 30, 3_420, 4_230, 6_680, 7_310, -11_720, -2_340, -3_720, 1_640, 20, 20,
        ],
        1_430,
        14_200,
    );

    const FAST_ROAD: (&[i32], u32, u32) = (
        &[
            10, 50, 5_720, 2_370, -1_700, -720, 50, 70, 40, 2_160, 150, 30, 20, 20, 60, 1_340, 240, 110, 360, -200,
            -6_730, -810, -8_820, -50, -800, -13_420, -8_490, -3_280, -810, -1_760, -60, -20, -20, -6_590, -1,
            -1_710, -230, -280, -370, -80, -1_950, 6_180, -2_160, -10, -50, 70, 100, 30, 30, 30, 4_120, 4_320,
            8_750, 9_630, -10_320, -2_320, -3_840, 1_460, 30, 20,
        ],
        2_410,
        17_570,
    );

    #[test]
    fn two_measured_waves_end_as_measured_and_sooner_once_filled() {
        for ((phases, listed_at, ended_at), sooner) in [(CITY, 900), (FAST_ROAD, 350)] {
            let of = |&us: &i32| (us.unsigned_abs(), if us < 0 { listed_at } else { 0 });
            let wave: Vec<(u32, u32)> = phases.iter().map(of).collect();
            let (was, filled) = (played(&wave, 8, false).wave(), played(&wave, 8, true).wave());
            assert!(was.abs_diff(ended_at) < ended_at / 50, "{was} against {ended_at} measured");
            assert!(filled + sooner <= was, "{filled} against {was}");
        }
    }

    #[test]
    fn a_filled_wave_keeps_one_thread_in_the_title_s_order() {
        let ahead = Ahead::new();
        assert_eq!(ahead.hand_out(8, 8, IN_ORDER_FILLED), (MOST_AHEAD, 0));
        ahead.put_ahead(MOST_AHEAD);
        let takes: Vec<Take> = (0..9).map(|_| ahead.take(20)).collect();
        assert_eq!(takes[MOST_AHEAD..], [Take::InOrder, Take::InOrder, Take::MayPick]);
        ahead.picked();
        assert_eq!(ahead.take(20), Take::InOrder, "seven heavy phases run, the last thread takes the head");
        ahead.finished();
        assert_eq!(ahead.take(20), Take::MayPick);
        assert_eq!([IN_ORDER, IN_ORDER_FILLED].map(|kept| Ahead::room(8, kept, 6)), [0, 1]);
    }

    #[test]
    fn the_first_ready_phase_is_found_before_the_wave_s_end() {
        let mut slots = [0usize; 8];
        slots[1..7].copy_from_slice(&[10, 11, 12, 0, 13, 14]);
        let ring = Ring { slots: &mut slots, read: 0, write: 6, count: 6 };
        assert_eq!(first_ready(&ring, |task| task >= 12), Some(2));
        assert_eq!(first_ready(&ring, |task| task == 10), Some(0));
        assert_eq!(first_ready(&ring, |task| task >= 13), None, "the tasks behind a wave's end are not its own");
        let mut slots = [0usize; 8];
        assert_eq!(first_ready(&Ring { slots: &mut slots, read: 0, write: 0, count: 0 }, |_| true), None);
    }

    #[test]
    fn a_wave_counts_each_of_ten_threads() {
        let ahead = Ahead::new();
        assert_eq!(ahead.hand_out(20, 10, IN_ORDER), (MOST_AHEAD, 0));
        ahead.put_ahead(MOST_AHEAD);
        let takes: Vec<Take> = (0..11).map(|_| ahead.take(20)).collect();
        assert!(takes[..MOST_AHEAD].iter().all(|&take| take == Take::Ahead));
        assert!(takes[MOST_AHEAD..10].iter().all(|&take| take == Take::InOrder));
        assert_eq!(takes[10], Take::MayPick);
    }
}
