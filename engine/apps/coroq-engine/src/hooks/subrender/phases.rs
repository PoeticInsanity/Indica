// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod compute_use;
pub(super) mod lent;
mod long_first;
mod own_core;
pub(super) mod render_seat;
pub(super) mod room;
mod schedule;
mod spans;
mod split;
mod stand;
mod wake;

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use coroq_game::mips::GuestCall;
use coroq_game::subrender::PhaseQueue;
use coroq_hle::diag::frame_chain;
use coroq_hle::diag::turns::{self, Turns};
use long_first::LongFirst;
use own_core::OwnCore;
use schedule::{
    Ahead, CallSite, DURATION_SLOTS, Fill, HEAVY_US, IN_ORDER, IN_ORDER_FILLED, Layout, MOST_SLOTS,
    Order, PICK_US, Phase, Queued, RAISE_FROM, RAISE_FROM_FAST, Raise, Ring, Take, ThreadPriority, WRITE_DONE,
};
use stand::Stand;
use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_IMAGE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_READWRITE, PAGE_WRITECOPY, VirtualQuery,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority,
};

pub(in crate::hooks) use split::left::before_fill;
pub(in crate::hooks) use split::order::first_bind;
pub(in crate::hooks) use split::waits::table_locked;

struct Bound {
    base: usize,
    queue_lock: extern "system" fn(usize) -> usize,
    queue_unlock: extern "system" fn(usize) -> usize,
    set_event: extern "system" fn(usize) -> usize,
    run_task: extern "system" fn(usize, usize, usize) -> u64,
    ring: usize,
    ring_len: usize,
    ring_write: usize,
    ring_read: usize,
    ring_count: usize,
    layout: Layout,
    lighting: usize,
    rt_bvh: (usize, u32),
    weights: &'static [(usize, u32)],
    weights_by_id: &'static [(usize, u32, u32)],
    threads: u32,
    pick_from: u32,
    fill: Fill,
    fill_from: u32,
    raise: bool,
    raise_every_part: bool,
    lighting_first: bool,
    seats: [Option<schedule::Seat>; 2],
    rays_are_off: fn() -> bool,
    update_is_late: fn() -> bool,
    flow_shows: fn() -> bool,
    long_first: Option<LongFirst>,
    own_core: OwnCore,
    stand: Stand,
    placed: Instant,
}

impl Bound {
    unsafe fn ring(&self) -> Ring<'static> {
        unsafe {
            Ring {
                slots: std::slice::from_raw_parts_mut(self.ring as *mut usize, self.ring_len),
                read: (self.ring_read as *const u32).read_volatile() as usize,
                write: (self.ring_write as *const u32).read_volatile() as usize,
                count: (self.ring_count as *const u32).read_volatile() as usize,
            }
        }
    }

    unsafe fn queued(&self, task: usize) -> (Queued, usize) {
        match unsafe { schedule::phase_of(task, &self.layout) } {
            None => (Queued::new(true, 0), 0),
            Some(p) => {
                let part = split::part_of(p.at);
                (Queued::new(self.may_start(task, &p, part), self.weight(&p, part)), p.at)
            }
        }
    }

    unsafe fn ready(&self, task: usize) -> bool {
        unsafe { schedule::phase_of(task, &self.layout) }.is_none_or(|p| self.may_start(task, &p, split::part_of(p.at)))
    }

    fn may_start(&self, task: usize, p: &Phase, part: Option<split::Part>) -> bool {
        p.ready && part.is_none_or(split::Part::ready) && (lent::free_for(task) || self.critical(p))
    }

    fn critical(&self, p: &Phase) -> bool {
        schedule::critical(p, self.base, self.lighting, self.rt_bvh)
    }

    fn picks_from(&self) -> u32 {
        if FILLS.load(Ordering::Relaxed) { self.fill_from } else { self.pick_from }
    }

    fn weight(&self, p: &Phase, part: Option<split::Part>) -> u32 {
        let rva = p.function.wrapping_sub(self.base);
        let key = schedule::duration_key(part.map_or(rva, split::Part::duration_rva), p.id);
        let slot = schedule::duration_slot(&DURATION_KEYS, key, false);
        let measured = slot.map_or(0, |slot| DURATIONS[slot].load(Ordering::Relaxed));
        let starting = || {
            part.and_then(split::Part::seed).unwrap_or_else(|| {
                schedule::starting_weight(rva, p.id, self.weights_by_id, self.weights)
            })
        };
        let handed_over = self.lighting_first
            && part.is_none()
            && coroq_hle::lists_noted::noted_now(p.id)
            && LIGHTING_FIRST_TURNS.on();
        schedule::weight(measured, starting, handed_over)
    }
}

static BOUND: OnceLock<Bound> = OnceLock::new();

fn bound() -> &'static Bound {
    BOUND
        .get()
        .expect("the build is bound before any call is redirected")
}

static RUNS_THE_TASKS: AtomicBool = AtomicBool::new(false);
static ORDERING: AtomicBool = AtomicBool::new(false);
static WAKE_AFTER_UNLOCK: AtomicBool = AtomicBool::new(false);
static WAKE_AFTER_SENTINELS: AtomicBool = AtomicBool::new(false);
static WAVE_WAIT: OnceLock<extern "system" fn(usize) -> usize> = OnceLock::new();
static FAST_PICK: AtomicBool = AtomicBool::new(false);
static REVISION: AtomicU64 = AtomicU64::new(0);
static SEGMENT: AtomicU64 = AtomicU64::new(0);

static DURATION_KEYS: [AtomicU64; DURATION_SLOTS] = [const { AtomicU64::new(0) }; DURATION_SLOTS];
static DURATIONS: [AtomicU32; DURATION_SLOTS] = [const { AtomicU32::new(0) }; DURATION_SLOTS];

static AHEAD: Ahead = Ahead::new();

const LIGHTING_FIRST: &str = "COROQ_LIGHTING_FIRST";
static LIGHTING_FIRST_TURNS: Turns = Turns::of(LIGHTING_FIRST);

const FILL: &str = "COROQ_PHASE_FILL";
static TURNS: Turns = Turns::of(FILL);
static FILLS: AtomicBool = AtomicBool::new(false);

const RECORDER_SEAT: &str = "COROQ_RECORDER_PRIORITY";
static SEAT_TURNS: Turns = Turns::of(RECORDER_SEAT);

const BOOST: &str = "COROQ_PHASE_BOOST";
static BOOST_TURNS: Turns = Turns::of(BOOST);

thread_local! {
    static RUNS_AHEAD: Cell<bool> = const { Cell::new(false) };
    static SEATED: Cell<Option<(i32, Raise)>> = const { Cell::new(None) };
}

static SEATS: AtomicU64 = AtomicU64::new(0);
static SEAT_CHANGES: AtomicU64 = AtomicU64::new(0);

const MOST_HELD: usize = 16;
static HELD: [AtomicUsize; MOST_HELD] = [const { AtomicUsize::new(0) }; MOST_HELD];
static HELD_LEN: AtomicUsize = AtomicUsize::new(0);
static DEFERRED_LEN: AtomicUsize = AtomicUsize::new(0);

static WAVES: AtomicU64 = AtomicU64::new(0);
static WAVES_HELD: AtomicU64 = AtomicU64::new(0);
static WAVES_NOT_HELD: AtomicU64 = AtomicU64::new(0);
static PUT_AHEAD: AtomicU64 = AtomicU64::new(0);
static PICKED: AtomicU64 = AtomicU64::new(0);
static PICKED_OVER_WAITING: AtomicU64 = AtomicU64::new(0);
static WENT_PAST_WAITING: AtomicU64 = AtomicU64::new(0);
static SCANS_SPARED: AtomicU64 = AtomicU64::new(0);
static RAISES: AtomicU64 = AtomicU64::new(0);
static RAISE_FAILURES: AtomicU64 = AtomicU64::new(0);
static RESTORE_FAILURES: AtomicU64 = AtomicU64::new(0);

const LINE_EVERY: Duration = Duration::from_secs(10);
static NEXT_LINE_US: AtomicU64 = AtomicU64::new(LINE_EVERY.as_micros() as u64);

struct CurrentThread;

impl ThreadPriority for CurrentThread {
    fn get(&mut self) -> i32 {
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    fn set(&mut self, priority: i32) -> bool {
        unsafe { SetThreadPriority(GetCurrentThread(), priority) != 0 }
    }
}

extern "system" fn run_task(task: usize, context: usize, async_context: usize) -> u64 {
    run(bound(), task, context, async_context)
}

fn run(b: &Bound, task: usize, context: usize, async_context: usize) -> u64 {
    let phase = if task == 0 {
        None
    } else {
        unsafe { schedule::phase_of(task, &b.layout) }
    };
    let seat = b.seats[usize::from(SEAT_TURNS.on())]
        .and_then(|seat| seat.now(b.rays_are_off, b.update_is_late, b.flow_shows));
    if SEATED.get().map(|(seat, _)| seat) != seat {
        change_seat(seat);
    }
    let of = phase.filter(|_| frame_chain::on()).map(|p| (p.id, split::part_of(p.at)));
    let chained = of.map(|(id, part)| frame_chain::phase(id, part.map_or(0, split::Part::number)));
    let running = phase.and_then(|p| split::begin(p.at));
    let part = running.as_ref().map(split::Running::part);
    let lighting = phase.is_some_and(|p| p.function.wrapping_sub(b.base) == b.lighting);
    b.stand.settle(lighting || part.is_some_and(split::Part::lights));
    let critical = match running.as_ref() {
        Some(running) => running.raised(b.raise_every_part),
        None => phase.is_some_and(|p| b.critical(&p)),
    };
    let expected = || phase.map_or(0, |p| b.weight(&p, part));
    let first = b.long_first.and_then(|long| long.raise(&mut CurrentThread, expected()));
    let raised = match first {
        Some(raised) => raised,
        None if b.raise && critical && BOOST_TURNS.on() => schedule::raise(&mut CurrentThread, schedule::RAISED),
        None => Raise::Kept,
    };
    match raised {
        Raise::From(_) => RAISES.fetch_add(u64::from(first.is_none()), Ordering::Relaxed),
        Raise::Failed => RAISE_FAILURES.fetch_add(1, Ordering::Relaxed),
        Raise::Kept => 0,
    };
    let lends = lent::on() && task != 0;
    let loan = if lends { lent::lend(task, context, critical) } else { None };
    let async_context = if lends { loan.map_or(0, |loan| loan.context) } else { async_context };
    let whole_lighting = part.is_none() && lighting;
    let core = if whole_lighting { b.own_core.hold() } else { None };
    let slot = phase.filter(|_| async_context != 0).and_then(|p| duration_of(b, &p, part));
    let compute = compute_use::starts(async_context, slot);
    let started = Instant::now();
    let result = (b.run_task)(task, context, async_context);
    let took = started.elapsed();
    compute_use::ends(async_context, slot, compute);
    if let Some(loan) = loan {
        lent::end(loan);
    }
    drop(core);
    let blocked = running.map_or(0, split::end);
    drop(chained);
    if let Raise::From(_) = raised {
        put_back(raised);
    }
    if let Some(phase) = phase {
        split::phase_ended(phase.at);
        record(b, phase, part, took.saturating_sub(Duration::from_micros(blocked)));
    }
    if RUNS_AHEAD.replace(false) {
        AHEAD.finished();
    }
    log_if_due(b);
    result
}

#[cold]
fn change_seat(seat: Option<i32>) {
    SEAT_CHANGES.fetch_add(1, Ordering::Relaxed);
    let higher = |raised| u64::from(matches!(raised, Raise::From(_)));
    let held = SEATED.take().map_or(Raise::Kept, |(_, raised)| raised);
    let error = unsafe { GetLastError() };
    let (raised, done) = schedule::reseat(&mut CurrentThread, held, seat);
    unsafe { SetLastError(error) };
    RESTORE_FAILURES.fetch_add(u64::from(!done), Ordering::Relaxed);
    SEATS.fetch_add(higher(raised), Ordering::Relaxed);
    SEATS.fetch_sub(higher(held), Ordering::Relaxed);
    SEATED.set(seat.map(|seat| (seat, raised)));
}

fn put_back(raised: Raise) {
    let error = unsafe { GetLastError() };
    if !schedule::restore(&mut CurrentThread, raised) {
        RESTORE_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
    unsafe { SetLastError(error) };
}

fn duration_of(b: &Bound, phase: &Phase, part: Option<split::Part>) -> Option<usize> {
    let rva = part.map_or(phase.function.wrapping_sub(b.base), split::Part::duration_rva);
    schedule::duration_slot(&DURATION_KEYS, schedule::duration_key(rva, phase.id), true)
}

fn record(b: &Bound, phase: Phase, part: Option<split::Part>, took: Duration) {
    let Some(slot) = duration_of(b, &phase, part) else {
        return;
    };
    let micros = u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
    let last = DURATIONS[slot].load(Ordering::Relaxed);
    let next = schedule::smoothed(last, micros);
    if next == last {
        return;
    }
    let bump = FAST_PICK.load(Ordering::Relaxed) && schedule::shift_matters(last, next, b.pick_from);
    if bump {
        REVISION.fetch_add(1, Ordering::AcqRel);
    }
    DURATIONS[slot].store(next, Ordering::Relaxed);
    if bump {
        REVISION.fetch_add(WRITE_DONE - 1, Ordering::Release);
    }
}

extern "system" fn hold_wake(event: usize) -> usize {
    let b = bound();
    set_deferred_wakes();
    let held = HELD_LEN.load(Ordering::Relaxed);
    if !ORDERING.load(Ordering::Acquire) || held >= MOST_HELD {
        return (b.set_event)(event);
    }
    HELD[held].store(event, Ordering::Relaxed);
    HELD_LEN.store(held + 1, Ordering::Release);
    1
}

pub(super) fn before_phases(list: usize) {
    lent::run_starts();
    split::before_phases(list);
}

pub(super) fn after_phases() {
    set_deferred_wakes();
    set_held_wakes();
    split::after_phases();
    frame_chain::worked(turns::frame());
    turns::next_frame();
    spans::closes();
}

fn set_wakes(len: &AtomicUsize) -> usize {
    let Some(b) = BOUND.get() else {
        return 0;
    };
    wake::take(len, &HELD, |event| {
        (b.set_event)(event);
    })
}

fn set_held_wakes() {
    if HELD_LEN.load(Ordering::Acquire) != 0 {
        set_wakes(&HELD_LEN);
    }
}

fn set_deferred_wakes() {
    if DEFERRED_LEN.load(Ordering::Acquire) != 0 && set_wakes(&DEFERRED_LEN) != 0 {
        WAVES_HELD.fetch_add(1, Ordering::Relaxed);
    }
}

extern "system" fn wave_locked(mutex: usize) -> usize {
    let b = bound();
    let result = (b.queue_lock)(mutex);
    let woken = HELD_LEN.load(Ordering::Acquire);
    if ORDERING.load(Ordering::Acquire) && woken > 0 {
        unsafe { hand_out(b, woken) };
        unsafe { wake_wave(b, woken) };
    }
    result
}

unsafe fn wake_wave(b: &Bound, pending: usize) {
    if WAKE_AFTER_SENTINELS.load(Ordering::Acquire) {
        let word = |at: usize| unsafe { (at as *const u32).read_volatile() } as usize;
        let workers = word(b.base + wake::WAVE_WORKERS);
        let (count, read, write) = (word(b.ring_count), word(b.ring_read), word(b.ring_write));
        if wake::may_defer(pending, workers, count, read, write, b.ring_len, MOST_HELD) {
            wake::hold(&HELD_LEN, &DEFERRED_LEN);
            return;
        }
        let n = WAVES_NOT_HELD.fetch_add(1, Ordering::Relaxed) + 1;
        if n == 1 || (n >= 64 && n.is_power_of_two()) {
            tracing::warn!(
                "render phases: a wave's threads woken before its sentinels are queued ({pending} wakes for {workers} \
                 threads, {count} tasks queued, read {read}, write {write}; {n} so far)"
            );
        }
    }
    if !WAKE_AFTER_UNLOCK.load(Ordering::Acquire) {
        set_held_wakes();
    }
}

extern "system" fn wave_unlocked(mutex: usize) -> usize {
    let result = (bound().queue_unlock)(mutex);
    set_held_wakes();
    result
}

extern "system" fn wave_waited(event: usize) -> usize {
    set_deferred_wakes();
    let wait = WAVE_WAIT.get().expect("the wave's wait is kept before its call is redirected");
    let result = wait(event);
    frame_chain::wave_waited();
    spans::a_phase_ended();
    result
}

unsafe fn tell_wave(b: &Bound, fills: bool) {
    let ring = unsafe { b.ring() };
    let tasks = (0..ring.count).map(|k| ring.task(k)).filter(|&task| task != 0);
    let phases = tasks.filter_map(|task| {
        let phase = unsafe { schedule::phase_of(task, &b.layout) }?;
        Some((phase.id, split::part_of(phase.at).map_or(0, split::Part::number)))
    });
    frame_chain::wave_opens(fills, phases);
}

unsafe fn hand_out(b: &Bound, woken: usize) {
    let fills = b.fill.on(turns::frame(), || TURNS.on());
    FILLS.store(fills, Ordering::Relaxed);
    if frame_chain::on() {
        unsafe { tell_wave(b, fills) };
    }
    WAVES.fetch_add(1, Ordering::Relaxed);
    spans::opens(fills);
    let (ahead, pinned) = AHEAD.hand_out(woken, b.threads, if fills { IN_ORDER_FILLED } else { IN_ORDER });
    if FAST_PICK.load(Ordering::Relaxed) {
        SEGMENT.store(0, Ordering::Relaxed);
    }
    if ahead == 0 {
        return;
    }
    let order = split::LightingOrder::current();
    let mut ring = unsafe { b.ring() };
    let queued = |task: usize| unsafe { b.queued(task) };
    let plan = |seen: &mut [Queued], phases: &[usize], out: &mut [u8; MOST_SLOTS]| match &order {
        Some(order) => order.plan(seen, phases, ahead, out),
        None => schedule::order_wave(seen, ahead, out),
    };
    let Some(went) = schedule::reorder_wave(&mut ring, pinned, queued, plan) else {
        return;
    };
    AHEAD.put_ahead(went);
    PUT_AHEAD.fetch_add(went as u64, Ordering::Relaxed);
}

extern "system" fn pick_locked(mutex: usize) -> usize {
    let b = bound();
    let result = (b.queue_lock)(mutex);
    if ORDERING.load(Ordering::Acquire) {
        unsafe { take_head(b) };
    }
    result
}

unsafe fn take_head(b: &Bound) {
    let mut ring = unsafe { b.ring() };
    if ring.count == 0 || ring.task(0) == 0 {
        return;
    }
    match AHEAD.take(ring.count) {
        Take::Ahead => RUNS_AHEAD.set(true),
        Take::InOrder => unsafe { go_past_waiting(b, &mut ring) },
        Take::MayPick => unsafe { pick(b, &mut ring) },
    }
}

unsafe fn go_past_waiting(b: &Bound, ring: &mut Ring<'static>) {
    if !FILLS.load(Ordering::Relaxed) {
        return;
    }
    if let Some(place @ 1..) = schedule::first_ready(ring, |task| unsafe { b.ready(task) }) {
        schedule::bring_to_head(ring, place);
        WENT_PAST_WAITING.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe fn pick(b: &Bound, ring: &mut Ring<'static>) {
    let order = split::LightingOrder::current();
    let from = b.picks_from();
    let cache = if order.is_none() && FAST_PICK.load(Ordering::Relaxed) {
        let revision = REVISION.load(Ordering::Acquire);
        schedule::segment_stamp(revision, ring.write).map(|stamp| (revision, stamp))
    } else {
        None
    };
    let (head, head_phase) = unsafe { b.queued(ring.task(0)) };
    let head_slot = ring.slot(0);
    if let Some((revision, stamp)) = cache
        && head.ready
        && let Some(bound) = schedule::segment_bound(SEGMENT.load(Ordering::Relaxed), stamp, head_slot)
        && !schedule::picks_over(head, bound, from)
        && revision == REVISION.load(Ordering::Acquire)
    {
        SCANS_SPARED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let producer = |phase: usize| order.as_ref().is_some_and(|o| o.is_producer(phase));
    let a1 = |phase: usize| order.as_ref().is_some_and(|o| o.is_a1(phase));
    let scan = schedule::scan(ring, |task| unsafe { b.queued(task) }, producer, a1);
    if let Some((revision, stamp)) = cache
        && revision == REVISION.load(Ordering::Acquire)
        && let Some(packed) = schedule::segment_packed(stamp, head_slot, scan.end, scan.bound)
    {
        SEGMENT.store(packed, Ordering::Relaxed);
    }
    let (best, weight, best_phase) = scan.best.unwrap_or((0, 0, 0));
    let mut place = if best > 0 && schedule::picks_over(head, weight, from) { best } else { 0 };
    if let Some(order) = &order {
        place = order.pick(head.ready.then_some(head_phase), best_phase, place, scan.producer, scan.a1);
    }
    if place > 0 {
        schedule::bring_to_head(ring, place);
        AHEAD.picked();
        RUNS_AHEAD.set(true);
        PICKED.fetch_add(1, Ordering::Relaxed);
        PICKED_OVER_WAITING.fetch_add(u64::from(!head.ready), Ordering::Relaxed);
    } else if !head.ready {
        unsafe { go_past_waiting(b, ring) };
    }
}

fn log_if_due(b: &Bound) {
    let now = u64::try_from(b.placed.elapsed().as_micros()).unwrap_or(u64::MAX);
    let due = NEXT_LINE_US.load(Ordering::Relaxed);
    let next = now.saturating_add(LINE_EVERY.as_micros() as u64);
    if now < due
        || NEXT_LINE_US
            .compare_exchange(due, next, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        return;
    }
    let mut longest: Vec<(u32, u64)> = DURATIONS
        .iter()
        .zip(&DURATION_KEYS)
        .map(|(us, key)| (us.load(Ordering::Relaxed), key.load(Ordering::Relaxed)))
        .filter(|&(us, key)| us > 0 && key != 0)
        .collect();
    longest.sort_unstable_by_key(|&(us, _)| std::cmp::Reverse(us));
    let phases: Vec<String> = longest
        .iter()
        .take(10)
        .map(|&(us, key)| {
            let (rva, id) = ((key >> 32) & 0x7FFF_FFFF, key & 0xFFFF_FFFF);
            format!("{id} (title+{rva:#x}) {:.2} ms", f64::from(us) / 1000.0)
        })
        .collect();
    let count = |c: &AtomicU64| c.load(Ordering::Relaxed);
    tracing::info!(
        "render phases: {} waves handed out ({} woken after their last sentinel, {} before it), {} tasks put \
         ahead there, {} picked by a thread back for more ({} over a head that waits, {} queue scans spared by the \
         wave's bound), {} taken in the title's order past a head that waits; {} critical phases raised above normal \
         ({} failed, {} not put back), {} recording threads seated higher, after {} changes; longest smoothed: {}",
        count(&WAVES),
        count(&WAVES_HELD),
        count(&WAVES_NOT_HELD),
        count(&PUT_AHEAD),
        count(&PICKED),
        count(&PICKED_OVER_WAITING),
        count(&SCANS_SPARED),
        count(&WENT_PAST_WAITING),
        count(&RAISES),
        count(&RAISE_FAILURES),
        count(&RESTORE_FAILURES),
        count(&SEATS),
        count(&SEAT_CHANGES),
        phases.join(", ")
    );
    compute_use::log(&DURATION_KEYS);
    lent::log();
    b.stand.log();
    b.own_core.log();
    if let Some(long) = b.long_first {
        long.log();
    }
}

fn ring_in_place(base: usize, q: &PhaseQueue) -> Result<(), String> {
    let spans = [
        (q.ring, q.ring_len * 8),
        (q.ring_write, 4),
        (q.ring_read, 4),
        (q.ring_count, 4),
    ];
    for (rva, len) in spans {
        let at = base + rva;
        let mut info = std::mem::MaybeUninit::<MEMORY_BASIC_INFORMATION>::zeroed();
        let size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>();
        let got = unsafe { VirtualQuery(at as *const _, info.as_mut_ptr(), size) };
        if got < size {
            return Err(format!("title+{rva:#x} cannot be queried"));
        }
        let info = unsafe { info.assume_init() };
        let writable =
            PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
        let fits = at + len <= info.BaseAddress as usize + info.RegionSize;
        let data = info.State == MEM_COMMIT
            && info.Type == MEM_IMAGE
            && info.AllocationBase as usize == base
            && info.Protect & writable != 0
            && info.Protect & PAGE_GUARD == 0;
        if !data || !fits {
            return Err(format!(
                "title+{rva:#x} is not in the image's writable data"
            ));
        }
        let bytes = unsafe { std::slice::from_raw_parts(at as *const u8, len) };
        if bytes.iter().any(|&byte| byte != 0) {
            return Err(format!("title+{rva:#x} is not zero before the title runs"));
        }
    }
    Ok(())
}

fn place(base: usize, group: &[(CallSite, usize)]) -> Result<(), String> {
    let read = |site: &CallSite| unsafe { ((base + site.rva) as *const [u8; 5]).read_unaligned() };
    let redirect = |site: &CallSite, hook: usize| unsafe {
        coroq_loader::call_site(base + site.rva, &site.bytes, hook)
    };
    let undo = |site: &CallSite| unsafe {
        let now = ((base + site.rva) as *const [u8; 5]).read_unaligned();
        coroq_loader::patch(base + site.rva, &now, &site.bytes)
    };
    schedule::place_group(group, read, redirect, undo)
}

fn switched_off(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .is_some_and(|v| ["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)))
}

fn place_wake_after_sentinels(base: usize, build: (&str, usize)) {
    if switched_off("COROQ_SUBRENDER_DEFER_WAKE") {
        tracing::info!("render phases: a wave's threads are not held until its last sentinel (COROQ_SUBRENDER_DEFER_WAKE=0)");
        return;
    }
    if !split::retail(build.0, build.1) {
        tracing::info!("render phases: a wave's threads are not held until its last sentinel, this build's sentinel loop is not the one checked");
        return;
    }
    let wait = unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(base + wake::WAIT) };
    if WAVE_WAIT.set(wait).is_err() {
        return;
    }
    let placed = unsafe { wake::verify(base) }.and_then(|()| place(base, &[(wake::WAVE_WAIT, wave_waited as *const () as usize)]));
    match placed {
        Ok(()) => {
            WAKE_AFTER_SENTINELS.store(true, Ordering::Release);
            tracing::info!(
                "render phases: a wave's threads are woken after its last sentinel, out of the queue's lock \
                 (COROQ_SUBRENDER_DEFER_WAKE, on by default)"
            );
        }
        Err(why) => tracing::warn!("render phases: {why}; a wave's threads are not held until its last sentinel"),
    }
}

fn place_wake_after_unlock(base: usize, unlock: CallSite, unlock_full: CallSite) {
    if switched_off("COROQ_SUBRENDER_UNLOCK_WAKE") {
        tracing::info!("render phases: a wave's threads are woken under the queue's lock (COROQ_SUBRENDER_UNLOCK_WAKE=0)");
        return;
    }
    let hook = wave_unlocked as *const () as usize;
    match place(base, &[(unlock, hook), (unlock_full, hook)]) {
        Ok(()) => {
            WAKE_AFTER_UNLOCK.store(true, Ordering::Release);
            tracing::info!(
                "render phases: a wave's threads are woken once the queue's lock is let go (COROQ_SUBRENDER_UNLOCK_WAKE, on by default)"
            );
        }
        Err(why) => tracing::warn!("render phases: {why}; a wave's threads are woken under the queue's lock"),
    }
}

pub(super) fn install(
    q: &'static PhaseQueue,
    base: usize,
    threads: usize,
    build: (&str, usize),
    detoured: impl FnOnce() -> bool,
) {
    let order = Order::read(std::env::var("COROQ_PHASE_ORDER").ok().as_deref());
    let pick_asked = std::env::var("COROQ_PHASE_PICK_US").ok();
    let [pick_from, fill_from] = [PICK_US, HEAVY_US].map(|unasked| schedule::pick_from(pick_asked.as_deref(), unasked));
    let fill = Fill::read(std::env::var(FILL).ok().as_deref());
    if fill == Fill::TwoInFour || std::env::var_os("COROQ_TURNS").is_some() {
        spans::ask();
    }
    let lighting_first = std::env::var(LIGHTING_FIRST).ok().is_none_or(|v| v.trim() != "0");
    let mut processors = None;
    let boost = std::env::var(BOOST).ok();
    let raise_every_part = schedule::raise_every_part(boost.as_deref());
    let seat_asked = std::env::var(RECORDER_SEAT).ok();
    let raise = schedule::raise_on(
        boost.as_deref(),
        || {
            let seen = [coroq_hle::platform::processors::usable(), coroq_hle::platform::processors::fast()];
            processors = Some(seen);
            seen
        },
    );
    let seen = processors.map_or_else(
        || "set by the switch".to_owned(),
        |[usable, fast]| format!("{usable} usable processors, {fast} of them on the fast cores"),
    );
    let bare_cores = !raise && {
        use coroq_hle::platform::processors::{cores, fast, usable};
        schedule::bare_cores([usable(), fast(), cores()])
    };
    tracing::info!(
        "render phases: order {order:?} (COROQ_PHASE_ORDER), critical phases raised above normal: \
         {raise} ({seen}; COROQ_PHASE_BOOST, on by default from {RAISE_FROM}, or {RAISE_FROM_FAST} on the fast cores), \
         split lighting parts raised: {} (COROQ_PHASE_BOOST=all: every part but C)",
        if raise_every_part { "every part but C" } else { "the producers only" }
    );
    let (hash, run_phases) = build;
    let split_wanted = split::wanted(hash, run_phases);
    if order == Order::Guest && !raise && !split_wanted {
        tracing::info!("render phases: the title's own order and priorities, nothing placed");
        return;
    }
    let site = |name: &'static str, call: GuestCall| CallSite {
        name,
        rva: call.rva,
        bytes: call.bytes,
    };
    let run = site("the task runner's call", q.run);
    let wave_lock = site("the wave's queue lock", q.wave_lock);
    let wake = site("the wake of a recording thread", q.wake);
    let pick_lock = site("a recording thread's queue lock", q.pick_lock);
    let unlock = site("the wave's queue unlock", q.unlock);
    let unlock_full = site("the full wave's queue unlock", q.unlock_full);
    let callees = [
        (run, q.run_task),
        (wave_lock, q.queue_lock),
        (wake, q.set_event),
        (pick_lock, q.queue_lock),
        (unlock, q.queue_unlock),
        (unlock_full, q.queue_unlock),
    ];
    if let Some((s, callee)) = callees.iter().find(|(s, callee)| s.target() != *callee) {
        tracing::warn!(
            "render phases: {} at title+{:#x} lands on title+{:#x}, not +{callee:#x}; nothing placed",
            s.name,
            s.rva,
            s.target()
        );
        return;
    }
    if !q.ring_len.is_power_of_two() || q.ring_len > MOST_SLOTS {
        tracing::warn!(
            "render phases: a ring of {} slots is not one the hooks read; nothing placed",
            q.ring_len
        );
        return;
    }
    let (queue_lock, queue_unlock, set_event, run_task_fn) = unsafe {
        (
            std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(base + q.queue_lock),
            std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(base + q.queue_unlock),
            std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(base + q.set_event),
            std::mem::transmute::<usize, extern "system" fn(usize, usize, usize) -> u64>(
                base + q.run_task,
            ),
        )
    };
    let stand = Stand::asked(threads);
    let bound = Bound {
        base,
        queue_lock,
        queue_unlock,
        set_event,
        run_task: run_task_fn,
        ring: base + q.ring,
        ring_len: q.ring_len,
        ring_write: base + q.ring_write,
        ring_read: base + q.ring_read,
        ring_count: base + q.ring_count,
        layout: Layout {
            wait: q.phase_wait,
            function: q.phase_function,
            id: q.phase_id,
        },
        lighting: q.lighting,
        rt_bvh: q.rt_bvh,
        weights: q.weights,
        weights_by_id: q.weights_by_id,
        threads: threads as u32,
        pick_from,
        fill,
        fill_from,
        raise,
        raise_every_part,
        lighting_first,
        seats: schedule::recorder_seats(seat_asked.as_deref(), raise, bare_cores),
        rays_are_off: coroq_hle::structures::title_shadows_off,
        update_is_late: crate::hooks::update_lead::is_late,
        flow_shows: coroq_hle::middle_image::follows,
        long_first: LongFirst::asked(),
        own_core: OwnCore::asked(),
        stand,
        placed: Instant::now(),
    };
    if BOUND.set(bound).is_err() {
        tracing::warn!("render phases: already placed");
        return;
    }

    if let Err(why) = place(base, &[(run, run_task as *const () as usize)]) {
        tracing::warn!("render phases: {why}; nothing placed (no raise, no order, no durations)");
        return;
    }
    RUNS_THE_TASKS.store(true, Ordering::Release);
    coroq_hle::lists_noted::recorders_go_to(stand.processors());
    let mut detour = Some(detoured);
    let mut started = None;
    let mut start_detoured =
        move || *started.get_or_insert_with(|| detour.take().is_some_and(|detoured| detoured()));
    let ordering = if order == Order::Dynamic {
        let group = [
            (wave_lock, wave_locked as *const () as usize),
            (wake, hold_wake as *const () as usize),
            (pick_lock, pick_locked as *const () as usize),
        ];
        let placed = ring_in_place(base, q)
            .and_then(|()| {
                if start_detoured() {
                    Ok(())
                } else {
                    Err("the phases' start is not detoured".to_owned())
                }
            })
            .and_then(|()| place(base, &group));
        match placed {
            Ok(()) => {
                ORDERING.store(true, Ordering::Release);
                place_wake_after_sentinels(base, build);
                place_wake_after_unlock(base, unlock, unlock_full);
                true
            }
            Err(why) => {
                tracing::warn!("render phases: {why}; the waves keep the title's order");
                false
            }
        }
    } else {
        false
    };
    let fast = ordering
        && std::env::var("COROQ_SUBRENDER_FAST_POP")
            .ok()
            .is_none_or(|v| !["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)));
    FAST_PICK.store(fast, Ordering::Release);
    let seat_told = |on: bool| {
        let seat = BOUND.get().and_then(|b| b.seats[usize::from(on)]);
        seat.map_or_else(|| "as the title sets it".to_owned(), schedule::Seat::told)
    };
    tracing::info!(
        "render phases: the recording threads run at priority {} from their first task, {} while its turns are off \
         ({}; COROQ_RECORDER_PRIORITY: 2 by default where critical phases are raised, and on six processors that share \
         no core, while Indica Flow shows no image, 1, below the threads of the game's \
         update where those have theirs, COROQ_JOB_PRIORITY, auto, below them only without ray tracing, while the \
         update is done after the render thread, or 0 to leave them as the title sets them)",
        seat_told(true),
        seat_told(false),
        schedule::seat_rule(seat_asked.as_deref(), raise, bare_cores)
    );
    if coroq_hle::lists_noted::by_phase() {
        tracing::info!(
            "render phases: the lighting begins {} once other threads carry out its lists ({LIGHTING_FIRST})",
            if lighting_first { "first, as before," } else { "in the place its own time gives it" }
        );
    }
    tracing::info!(
        "render phases: the task runner's call redirected for {threads} recording threads (critical \
         phases raised: {raise}, durations measured); waves ordered: {ordering} (phases of {} ms or \
         more ahead, heaviest first, {} at most, {}; a thread back for more \
         takes the heaviest from {} ms, COROQ_PHASE_PICK_US); a wave's bound spares a thread's queue scan: \
         {fast} (COROQ_SUBRENDER_FAST_POP)",
        f64::from(HEAVY_US) / 1000.0,
        schedule::MOST_AHEAD,
        fill.says(),
        f64::from(if fill == Fill::Never { pick_from } else { fill_from }) / 1000.0
    );
    let phases_detoured = split_wanted && start_detoured();
    split::install(base, hash, run_phases, true, phases_detoured);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicI32;

    use super::*;

    const LIGHT: usize = 0x100;
    const HEAVY: usize = 0x200;
    const HEAVIEST: usize = 0x300;
    const UNKNOWN: usize = 0x400;
    static WEIGHTS: [(usize, u32); 3] = [(LIGHT, 20), (HEAVY, 2_000), (HEAVIEST, 9_000)];

    #[repr(C)]
    struct TitlePhase {
        wait: *const AtomicI32,
        function: usize,
        id: u32,
    }

    struct Title {
        slots: Vec<usize>,
        words: [u32; 3],
        tasks: Vec<Box<(usize, TitlePhase)>>,
    }

    extern "system" fn one(_: usize) -> usize {
        1
    }

    extern "system" fn no_task(_: usize, _: usize, _: usize) -> u64 {
        0
    }

    impl Title {
        fn of(wave: &[(usize, Option<&AtomicI32>)]) -> Self {
            let count = wave.len() as u32;
            let mut title = Self { slots: vec![0; MOST_SLOTS], words: [0, count, count], tasks: Vec::new() };
            for (id, &(function, list)) in wave.iter().enumerate() {
                let wait = list.map_or(std::ptr::null(), std::ptr::from_ref);
                let mut task = Box::new((0, TitlePhase { wait, function, id: id as u32 }));
                task.0 = &raw const task.1 as usize;
                title.slots[id + 1] = &raw const task.0 as usize;
                title.tasks.push(task);
            }
            title
        }

        fn bound(&mut self) -> Bound {
            let words = self.words.as_mut_ptr() as usize;
            Bound {
                base: 0,
                queue_lock: one,
                queue_unlock: one,
                set_event: one,
                run_task: no_task,
                ring: self.slots.as_mut_ptr() as usize,
                ring_len: MOST_SLOTS,
                ring_read: words,
                ring_write: words + 4,
                ring_count: words + 8,
                layout: Layout {
                    wait: std::mem::offset_of!(TitlePhase, wait),
                    function: std::mem::offset_of!(TitlePhase, function),
                    id: std::mem::offset_of!(TitlePhase, id),
                },
                lighting: 0,
                rt_bvh: (0, 0),
                weights: &WEIGHTS,
                weights_by_id: &[],
                threads: 8,
                pick_from: PICK_US,
                fill: Fill::Always,
                fill_from: HEAVY_US,
                raise: false,
                raise_every_part: false,
                lighting_first: true,
                seats: [None; 2],
                rays_are_off: || true,
                update_is_late: || false,
                flow_shows: || false,
                long_first: None,
                own_core: OwnCore::Never,
                stand: Stand::BESIDE,
                placed: Instant::now(),
            }
        }

        fn taken(mut self, threads: usize, fills: bool, mut before: impl FnMut(usize)) -> Vec<u32> {
            let picked = PICKED.load(Ordering::Relaxed);
            FILLS.store(fills, Ordering::Relaxed);
            AHEAD.hand_out(threads, 8, if fills { IN_ORDER_FILLED } else { IN_ORDER });
            let mut taken = Vec::new();
            while self.words[2] != 0 {
                before(taken.len());
                unsafe { take_head(&self.bound()) };
                self.words[0] = (self.words[0] + 1) % MOST_SLOTS as u32;
                self.words[2] -= 1;
                let task = self.slots[self.words[0] as usize];
                taken.push(self.tasks.iter().find(|at| &raw const at.0 as usize == task).unwrap().1.id);
            }
            (picked..PICKED.load(Ordering::Relaxed)).for_each(|_| AHEAD.finished());
            taken
        }
    }

    #[test]
    fn a_recording_thread_takes_each_seat_from_its_own_and_goes_back_to_it() {
        std::thread::spawn(|| {
            let own = CurrentThread.get();
            let at = |seat| (seat, Some((seat, Raise::From(own))));
            let seen = [Some(2), None, Some(1), Some(2), Some(1), None].map(|seat| {
                change_seat(seat);
                (CurrentThread.get(), SEATED.get())
            });
            assert_eq!(seen, [at(2), (own, None), at(1), at(2), at(1), (own, None)]);
        })
        .join()
        .unwrap();
    }

    extern "system" fn does_nothing(_: usize, _: usize, _: usize) -> u64 {
        0
    }

    #[test]
    fn the_seats_change_by_turns_while_the_threads_record() {
        const CHILD: &str = "COROQ_TEST_RECORDER_SEATS_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", std::thread::current().name().unwrap(), "--nocapture"]);
            let told = child.env(CHILD, "1").env("COROQ_TURNS", format!("{RECORDER_SEAT}:1w")).output().unwrap();
            let [out, error] = [&told.stdout, &told.stderr].map(|text| String::from_utf8_lossy(text));
            return assert!(told.status.success() && out.contains("1 passed"), "{out}{error}");
        }
        let mut title = Title::of(&[(0x500, None)]);
        let task = &raw const title.tasks[0].0 as usize;
        let seats = schedule::recorder_seats(Some("1"), true, false);
        let bound = Bound { run_task: does_nothing, seats, ..title.bound() };
        let (mut seen, until) = (Vec::new(), Instant::now() + Duration::from_secs(20));
        while seen.len() < 4 && Instant::now() < until {
            run(&bound, task, 0, 0);
            if seen.last() != Some(&CurrentThread.get()) {
                seen.push(CurrentThread.get());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(seen, [1, 2, 1, 2], "below the update, as before, below it again");
        assert_eq!(SEAT_CHANGES.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn a_task_gives_its_thread_the_seat_of_the_turn() {
        std::thread::spawn(|| {
            let mut title = Title::of(&[(0x500, None)]);
            let task = &raw const title.tasks[0].0 as usize;
            let own = CurrentThread.get();
            let seen = [[None, Some(2)], [Some(2), Some(1)], [Some(2), None], [None; 2], [Some(2); 2]].map(|seats| {
                let seats = seats.map(|seat| seat.map(schedule::Seat::at));
                run(&Bound { run_task: does_nothing, seats, ..title.bound() }, task, 0, 0);
                CurrentThread.get()
            });
            assert_eq!(seen, [2, 1, own, own, 2]);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_recording_thread_goes_below_the_update_only_without_rays_while_that_one_is_done_last() {
        thread_local! {
            static LATE: Cell<bool> = const { Cell::new(false) };
            static RAYS: Cell<bool> = const { Cell::new(false) };
        }
        std::thread::spawn(|| {
            let mut title = Title::of(&[(0x500, None)]);
            let task = &raw const title.tasks[0].0 as usize;
            let own = CurrentThread.get();
            let cases = [
                ("auto", false, false),
                ("auto", true, false),
                ("auto", true, true),
                ("auto", true, false),
                ("auto", false, true),
                ("2", true, false),
                ("0", true, false),
            ];
            let seen = cases.map(|(asked, late, rays)| {
                LATE.set(late);
                RAYS.set(rays);
                let seats = schedule::recorder_seats(Some(asked), true, false);
                let bound = Bound {
                    run_task: does_nothing,
                    seats,
                    rays_are_off: || !RAYS.get(),
                    update_is_late: || LATE.get(),
                    ..title.bound()
                };
                run(&bound, task, 0, 0);
                CurrentThread.get()
            });
            assert_eq!(seen, [2, 1, 2, 1, 2, 2, own]);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_thread_of_six_bare_cores_leaves_its_seat_once_coroq_flow_shows_images_and_takes_it_again() {
        thread_local!(static FLOW: Cell<bool> = const { Cell::new(false) });
        std::thread::spawn(|| {
            let mut title = Title::of(&[(0x500, None)]);
            let task = &raw const title.tasks[0].0 as usize;
            let own = CurrentThread.get();
            let seen = [None, Some("0"), Some("1"), Some("2")].map(|asked| {
                [false, true, true, false].map(|shows| {
                    FLOW.set(shows);
                    let seats = schedule::recorder_seats(asked, false, true);
                    run(&Bound { run_task: does_nothing, seats, flow_shows: || FLOW.get(), ..title.bound() }, task, 0, 0);
                    CurrentThread.get()
                })
            });
            assert_eq!(seen, [[2, own, own, 2], [own; 4], [1; 4], [2; 4]]);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_phase_expected_to_be_long_runs_before_every_other_thread_and_gives_its_place_back() {
        thread_local!(static SEEN: Cell<i32> = const { Cell::new(0) });
        extern "system" fn sees(_: usize, _: usize, _: usize) -> u64 {
            SEEN.set(CurrentThread.get());
            7
        }
        const WEIGHTS: &[(usize, u32)] = &[(0x500, 3_999), (0x600, 4_000)];
        std::thread::spawn(|| {
            let mut title = Title::of(&[(0x500, None), (0x600, None), (0x500, None), (0x600, None)]);
            let mut seen = Vec::new();
            for (at, asked) in ["4000", "4000", "0", "0"].into_iter().enumerate() {
                let task = &raw const title.tasks[at].0 as usize;
                let bound = Bound {
                    run_task: sees,
                    weights: WEIGHTS,
                    seats: [None, Some(schedule::Seat::at(schedule::SEAT))],
                    long_first: LongFirst::read(asked),
                    ..title.bound()
                };
                assert_eq!(run(&bound, task, 0, 0), 7);
                seen.push((SEEN.get(), CurrentThread.get()));
            }
            assert_eq!(seen, [(2, 2), (15, 2), (2, 2), (2, 2)]);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn the_title_s_queue_gives_a_phase_that_waits_only_when_no_other_is_ready() {
        let (never, soon) = (AtomicI32::new(1), AtomicI32::new(0));
        let wave = [
            (LIGHT, Some(&never)),
            (LIGHT, Some(&soon)),
            (LIGHT, None),
            (HEAVY, None),
            (HEAVIEST, Some(&soon)),
            (LIGHT, None),
        ];
        let listed_after_two = |taken: usize| soon.store(if taken < 2 { 0 } else { i32::MIN }, Ordering::Relaxed);
        assert_eq!(Title::of(&wave).taken(8, false, listed_after_two), [0, 1, 2, 3, 4, 5], "the title's order");
        assert_eq!(Title::of(&wave).taken(8, true, listed_after_two), [2, 3, 1, 4, 5, 0]);

        let ready = [LIGHT, LIGHT, LIGHT, LIGHT, LIGHT, HEAVY, HEAVIEST, LIGHT].map(|function| (function, None));
        assert_eq!(Title::of(&ready).taken(4, false, |_| {}), [0, 1, 2, 3, 6, 4, 5, 7], "from 3 ms on");
        assert_eq!(Title::of(&ready).taken(4, true, |_| {}), [0, 1, 2, 3, 6, 5, 4, 7], "from 1.2 ms on");

        let unknown = [(LIGHT, None), (LIGHT, None), (LIGHT, Some(&never)), (UNKNOWN, None)];
        assert_eq!(Title::of(&unknown).taken(2, false, |_| {}), [0, 1, 2, 3]);
        assert_eq!(Title::of(&unknown).taken(2, true, |_| {}), [0, 1, 3, 2], "a phase never timed can be ready");
    }
}
