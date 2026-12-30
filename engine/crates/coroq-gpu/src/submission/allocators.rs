// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use windows::Win32::Graphics::Direct3D12::*;

use crate::diag::long_send;

mod due;
pub(crate) mod oom;

pub(crate) use due::{MOST as DUE_MOST, reset_due};

pub(crate) const DIRECT: usize = 0;
pub(crate) const COPY: usize = 1;
pub(crate) const COMPUTE: usize = 2;
const KINDS: usize = 3;
const LIST_TYPES: [D3D12_COMMAND_LIST_TYPE; KINDS] =
    [D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COPY, D3D12_COMMAND_LIST_TYPE_COMPUTE];

pub(crate) fn kind_for(compute: bool) -> usize {
    if compute { COMPUTE } else { DIRECT }
}

pub(crate) fn kind_of(list: &ID3D12GraphicsCommandList) -> usize {
    kind_for(unsafe { list.GetType() } == D3D12_COMMAND_LIST_TYPE_COMPUTE)
}

struct PooledAllocator {
    allocator: ID3D12CommandAllocator,
    kind: usize,
    state: Mutex<State>,
    resets: AtomicU32,
    taken_back: AtomicU32,
}

unsafe impl Send for PooledAllocator {}
unsafe impl Sync for PooledAllocator {}

#[derive(Default)]
struct State {
    lists: u32,
    leases: u32,
    recording: Option<u64>,
    taken: bool,
    frame: u64,
    thread: u64,
    home: Option<Weak<Home>>,
    due: bool,
}

impl Drop for PooledAllocator {
    fn drop(&mut self) {
        BY_KIND[self.kind][LIVE].fetch_sub(1, Relaxed);
    }
}

pub(crate) struct Lease {
    pooled: Arc<PooledAllocator>,
    id: u64,
    recording: AtomicBool,
}

static NEXT_LEASE: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Memory {
    of: Arc<PooledAllocator>,
    taken_back: u32,
}

impl Memory {
    pub(crate) fn is_as_recorded(&self) -> bool {
        self.of.taken_back.load(Relaxed) == self.taken_back
    }
}

fn end_recording(state: &mut State, id: u64) {
    if state.recording == Some(id) {
        state.recording = None;
    }
}

impl Lease {
    fn new(pooled: Arc<PooledAllocator>, id: u64) -> Self {
        Self { pooled, id, recording: AtomicBool::new(true) }
    }

    pub(crate) fn closed(&self) {
        if self.recording.swap(false, Relaxed) {
            end_recording(&mut lock_state(&self.pooled), self.id);
        }
    }

    pub(crate) fn memory(&self) -> Memory {
        Memory { of: Arc::clone(&self.pooled), taken_back: self.pooled.taken_back.load(Relaxed) }
    }

    pub(crate) fn closer(&self) -> impl FnOnce() + Send + 'static {
        let (pooled, id) = (Arc::clone(&self.pooled), self.id);
        move || end_recording(&mut lock_state(&pooled), id)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = lock_state(&self.pooled);
        if *self.recording.get_mut() {
            end_recording(&mut state, self.id);
        }
        state.leases -= 1;
        if state.leases == 0 && !state.taken {
            drop(state);
            recycle(self.pooled.clone());
        }
    }
}

fn lock_state(pooled: &PooledAllocator) -> std::sync::MutexGuard<'_, State> {
    pooled.state.lock().unwrap_or_else(|e| e.into_inner())
}

static IDLE: Mutex<[Vec<Arc<PooledAllocator>>; KINDS]> = Mutex::new([const { Vec::new() }; KINDS]);

fn by_thread() -> bool {
    *BY_THREAD.get_or_init(|| {
        let on = by_thread_for(std::env::var("COROQ_ALLOCATORS_BY_THREAD").ok().as_deref());
        tracing::info!(
            on,
            keep = stock_limit(DIRECT),
            "command allocators: each thread takes again the ones it bound, kept in a stock of its own \
             (COROQ_ALLOCATORS_BY_THREAD)"
        );
        on
    })
}

fn by_thread_for(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}
static BY_THREAD: OnceLock<bool> = OnceLock::new();

const KEEP: usize = 8;

fn stock_limit(kind: usize) -> usize {
    if kind != COPY && super::recycling::enabled() { KEEP + 2 } else { KEEP }
}

#[derive(Default)]
struct Home {
    stock: Mutex<[Vec<Arc<PooledAllocator>>; KINDS]>,
}

impl Drop for Home {
    fn drop(&mut self) {
        let stock = self.stock.get_mut().unwrap_or_else(|e| e.into_inner());
        if crate::host::arc::commands::keep() {
            let mut idle = IDLE.lock().unwrap_or_else(|e| e.into_inner());
            for (kind, kept) in stock.iter_mut().enumerate() {
                idle[kind].append(kept);
            }
            return;
        }
        for (counters, kept) in BY_KIND.iter().zip(stock.iter()) {
            counters[GONE].fetch_add(kept.len() as u64, Relaxed);
        }
    }
}

static HOMES: Mutex<Vec<Weak<Home>>> = Mutex::new(Vec::new());

const RETIRE_AFTER_WINE: u32 = 600;

fn retirement_limit(asked: Option<&str>, wine: bool) -> u32 {
    asked.and_then(|s| s.trim().parse().ok()).unwrap_or(if wine { RETIRE_AFTER_WINE } else { 0 })
}

fn retire_after() -> u32 {
    static AFTER: OnceLock<u32> = OnceLock::new();
    *AFTER.get_or_init(|| {
        let asked = std::env::var("COROQ_ALLOCATOR_RESETS").ok();
        let after = retirement_limit(asked.as_deref(), crate::platform::compat::active());
        if after != 0 {
            tracing::info!(
                "command allocators: each is let go after {after} resets, one a frame at most, so the host driver \
                 gives back the command buffers it keeps for it (COROQ_ALLOCATOR_RESETS; 0 keeps them for good)"
            );
        }
        after
    })
}

static RETIRED_AT: AtomicU64 = AtomicU64::new(u64::MAX);

fn claim_retirement(last: &AtomicU64, frame: u64) -> bool {
    last.fetch_update(Relaxed, Relaxed, |prev| (prev == u64::MAX || prev < frame).then_some(frame)).is_ok()
}

fn retires(pooled: &PooledAllocator) -> bool {
    let after = retire_after();
    if after == 0 {
        return false;
    }
    let resets = pooled.resets.load(Relaxed);
    if resets < after {
        pooled.resets.store(resets + 1, Relaxed);
        return false;
    }
    claim_retirement(&RETIRED_AT, crate::submission::queue::presented())
}

static NEXT_THREAD: AtomicU64 = AtomicU64::new(1);

fn recycle(pooled: Arc<PooledAllocator>) {
    let kind = pooled.kind;
    let (home, recording) = {
        let state = lock_state(&pooled);
        (state.home.clone(), state.recording)
    };
    if let Some(id) = recording {
        crate::host::fail(format_args!("a command allocator is reset while lease {id} records into it"));
    }
    if retires(&pooled) {
        BY_KIND[kind][RETIRED].fetch_add(1, Relaxed);
        return;
    }
    let home = match home.as_ref().map(Weak::upgrade) {
        None => None,
        Some(Some(home)) => Some(home),
        Some(None) if crate::host::arc::commands::keep() => None,
        Some(None) => {
            BY_KIND[kind][GONE].fetch_add(1, Relaxed);
            return;
        }
    };
    let pooled = if crate::submission::retire::hands_over() {
        match due::hand_over(pooled) {
            Ok(()) => return,
            Err(full) => {
                crate::submission::retire::fell_back();
                full
            }
        }
    } else {
        pooled
    };
    crate::submission::retire::timed(|| {
        reset(&pooled);
        park(pooled, home);
    });
}

fn reset(pooled: &PooledAllocator) {
    {
        let state = lock_state(pooled);
        if let Some(id) = state.recording {
            crate::host::fail(format_args!("a command allocator is reset while lease {id} records into it"));
        }
        if state.due {
            crate::host::fail(format_args!("a command allocator is reset while it waits for its reset elsewhere"));
        }
    }
    pooled.taken_back.fetch_add(1, Relaxed);
    let call = long_send::inside(long_send::Call::Reset, "", "", 0);
    let done = oom::again_on_oom(|| unsafe { pooled.allocator.Reset() });
    drop(call);
    if let Err(e) = done {
        crate::host::fail_hr(e.code(), format_args!("a command allocator did not reset ({e})"));
    }
    let kind = pooled.kind;
    POOL_COUNTERS[RESETS].fetch_add(1, Relaxed);
    let lists = u64::from(std::mem::take(&mut lock_state(pooled).lists));
    BY_KIND[kind][RESET_EVER].fetch_add(1, Relaxed);
    BY_KIND[kind][WINDOW_RESETS].fetch_add(1, Relaxed);
    BY_KIND[kind][WINDOW_LISTS].fetch_add(lists, Relaxed);
    BY_KIND[kind][MOST_LISTS].fetch_max(lists, Relaxed);
}

fn park(pooled: Arc<PooledAllocator>, home: Option<Arc<Home>>) {
    let kind = pooled.kind;
    if let Some(home) = home {
        let mut stock = home.stock.lock().unwrap_or_else(|e| e.into_inner());
        if stock[kind].len() < stock_limit(kind) {
            return stock[kind].push(pooled);
        }
        drop(stock);
        if !crate::host::arc::commands::keep() && !crate::host::compute_queue::behind::asked() {
            BY_KIND[kind][OVER].fetch_add(1, Relaxed);
            return;
        }
    }
    IDLE.lock().unwrap_or_else(|e| e.into_inner())[kind].push(pooled);
}

struct Bound {
    frame: u64,
    by_kind: [Vec<Arc<PooledAllocator>>; KINDS],
    thread: u64,
    home: Option<Arc<Home>>,
}

impl Bound {
    fn unbind_all(&mut self) {
        for pooled in self.by_kind.iter_mut().flat_map(|bound| bound.drain(..)) {
            BY_KIND[pooled.kind][TIED].fetch_sub(1, Relaxed);
            let mut state = lock_state(&pooled);
            state.taken = false;
            if state.leases == 0 {
                drop(state);
                recycle(pooled);
            }
        }
        for bound in &mut self.by_kind {
            if !super::recycling::enabled() || bound.capacity() > 32 {
                *bound = Vec::new();
            }
        }
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        self.unbind_all();
    }
}

thread_local! {
    static BOUND: RefCell<Bound> = const {
        RefCell::new(Bound { frame: 0, by_kind: [const { Vec::new() }; KINDS], thread: 0, home: None })
    };
}

fn lease_with<T>(
    kind: usize,
    with: impl FnMut(&ID3D12CommandAllocator) -> windows::core::Result<T>,
) -> windows::core::Result<(Lease, T)> {
    lease_with_at(kind, crate::submission::queue::presented(), with)
}

fn lease_with_at<T>(
    kind: usize,
    frame: u64,
    mut with: impl FnMut(&ID3D12CommandAllocator) -> windows::core::Result<T>,
) -> windows::core::Result<(Lease, T)> {
    let id = NEXT_LEASE.fetch_add(1, Relaxed);
    let for_this_list = || -> windows::core::Result<Arc<PooledAllocator>> {
        let p = take(kind, Taker::OneList)?;
        begin_recording(&p, frame, id);
        Ok(p)
    };
    let for_this_thread = |taken: &RefCell<Bound>| -> windows::core::Result<Arc<PooledAllocator>> {
        let mut taken = taken.borrow_mut();
        if taken.frame != frame {
            taken.unbind_all();
            taken.frame = frame;
        }
        let bound = if crate::host::arc::commands::per_list() { &[][..] } else { &taken.by_kind[kind][..] };
        let found = bound.iter().find(|p| begin_recording(p, frame, id)).cloned();
        if let Some(p) = found {
            return Ok(p);
        }
        if taken.thread == 0 {
            taken.thread = NEXT_THREAD.fetch_add(1, Relaxed);
        }
        if by_thread() && taken.home.is_none() {
            let home = Arc::new(Home::default());
            HOMES.lock().unwrap_or_else(|e| e.into_inner()).push(Arc::downgrade(&home));
            taken.home = Some(home);
        }
        let p = take(kind, Taker::Thread(taken.thread, taken.home.as_ref()))?;
        begin_recording(&p, frame, id);
        taken.by_kind[kind].push(p.clone());
        BY_KIND[kind][TIED].fetch_add(1, Relaxed);
        Ok(p)
    };
    let pooled = if crate::host::arc::commands::one_stock() {
        for_this_list()
    } else {
        BOUND.try_with(for_this_thread).unwrap_or_else(|_| for_this_list())
    }?;
    let lease = Lease::new(pooled, id);
    POOL_COUNTERS[OPENED].fetch_add(1, Relaxed);
    let made = oom::again_on_oom(|| with(&lease.pooled.allocator))?;
    Ok((lease, made))
}

fn begin_recording(pooled: &PooledAllocator, frame: u64, id: u64) -> bool {
    let mut state = lock_state(pooled);
    if state.recording.is_some() {
        return false;
    }
    state.recording = Some(id);
    state.leases += 1;
    state.lists += 1;
    if state.frame != frame {
        state.frame = frame;
        POOL_COUNTERS[IN_USE].fetch_add(1, Relaxed);
    }
    true
}

#[derive(Clone, Copy)]
enum Taker<'a> {
    Thread(u64, Option<&'a Arc<Home>>),
    OneList,
}

fn take(kind: usize, taker: Taker<'_>) -> windows::core::Result<Arc<PooledAllocator>> {
    let own = match taker {
        Taker::Thread(_, Some(home)) => home.stock.lock().unwrap_or_else(|e| e.into_inner())[kind].pop(),
        _ => None,
    };
    let kept = own.or_else(|| IDLE.lock().unwrap_or_else(|e| e.into_inner())[kind].pop());
    let kept = kept.or_else(|| {
        let home = match taker {
            Taker::Thread(_, home) => home,
            Taker::OneList => None,
        };
        let back = due::take_back(kind, home)?;
        crate::submission::retire::timed(|| reset(&back));
        Some(back)
    });
    let from_stock = kept.is_some();
    let pooled = match kept {
        Some(p) => p,
        None => {
            let Some(device) = device() else {
                return Err(windows::core::Error::empty());
            };
            crate::diag::objects_made::at(if kind == COPY { "copy command allocator" } else { "command allocator" }, 0);
            let allocator: ID3D12CommandAllocator =
                oom::again_on_oom(|| unsafe { device.CreateCommandAllocator(LIST_TYPES[kind]) })?;
            BY_KIND[kind][LIVE].fetch_add(1, Relaxed);
            BY_KIND[kind][MADE_EVER].fetch_add(1, Relaxed);
            let [resets, taken_back] = [AtomicU32::new(0), AtomicU32::new(0)];
            Arc::new(PooledAllocator { allocator, kind, state: Mutex::default(), resets, taken_back })
        }
    };
    let mut state = lock_state(&pooled);
    match taker {
        Taker::Thread(thread, home) => {
            state.taken = true;
            if from_stock {
                let by = if state.thread == thread { SAME_THREAD } else { OTHER_THREAD };
                BY_KIND[kind][by].fetch_add(1, Relaxed);
            }
            state.thread = thread;
            if let Some(home) = home {
                state.home = Some(Arc::downgrade(home));
            }
        }
        Taker::OneList => state.taken = false,
    }
    drop(state);
    Ok(pooled)
}

fn device() -> Option<ID3D12Device> {
    crate::host::host().map(|h| h.device.clone())
}

pub(crate) fn open(kind: usize, list: &ID3D12GraphicsCommandList) -> windows::core::Result<Lease> {
    lease_with(kind, |allocator| unsafe { list.Reset(allocator, None) }).map(|(lease, ())| lease)
}

pub(crate) fn create(kind: usize, device: &ID3D12Device) -> windows::core::Result<(Lease, ID3D12GraphicsCommandList)> {
    lease_with(kind, |allocator| unsafe { device.CreateCommandList(0, LIST_TYPES[kind], allocator, None) })
}

pub(crate) fn closed_list(kind: usize, device: &ID3D12Device) -> windows::core::Result<ID3D12GraphicsCommandList> {
    use windows::core::Interface;
    let device = device.cast::<ID3D12Device4>()?;
    oom::again_on_oom(|| unsafe { device.CreateCommandList1(0, LIST_TYPES[kind], D3D12_COMMAND_LIST_FLAG_NONE) })
}

fn relieve() -> usize {
    let idle = std::mem::take(&mut *IDLE.lock().unwrap_or_else(|e| e.into_inner()));
    let homes: Vec<Arc<Home>> = HOMES.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(Weak::upgrade).collect();
    let mut stocks = Vec::with_capacity(homes.len());
    for home in &homes {
        stocks.push(std::mem::take(&mut *home.stock.lock().unwrap_or_else(|e| e.into_inner())));
    }
    let mut gone = 0;
    for kept in std::iter::once(&idle).chain(stocks.iter()) {
        for (kind, pooled) in kept.iter().enumerate() {
            BY_KIND[kind][GONE].fetch_add(pooled.len() as u64, Relaxed);
            gone += pooled.len();
        }
    }
    drop(stocks);
    drop(idle);
    gone
}

const IN_USE: usize = 0;
const RESETS: usize = 1;
const OPENED: usize = 2;
const LEFT_OUT: usize = 3;
static POOL_COUNTERS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

const LIVE: usize = 0;
const TIED: usize = 1;
const MADE_EVER: usize = 2;
const RESET_EVER: usize = 3;
const WINDOW_RESETS: usize = 4;
const WINDOW_LISTS: usize = 5;
const MOST_LISTS: usize = 6;
const GONE: usize = 7;
const OVER: usize = 8;
const SAME_THREAD: usize = 9;
const OTHER_THREAD: usize = 10;
const RETIRED: usize = 11;
static BY_KIND: [[AtomicU64; 12]; KINDS] = [const { [const { AtomicU64::new(0) }; 12] }; KINDS];

static SAID_MS: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(crate) fn alive_for_test() -> u64 {
    BY_KIND[DIRECT][LIVE].load(Relaxed)
}

pub(crate) fn skipped() {
    POOL_COUNTERS[LEFT_OUT].fetch_add(1, Relaxed);
}

#[cfg(feature = "diagnostics")]
static SENT_WITHOUT_WORK: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "diagnostics")]
pub(crate) fn sent_untouched() {
    SENT_WITHOUT_WORK.fetch_add(1, Relaxed);
}

fn homes() -> ([usize; KINDS], [usize; KINDS], usize) {
    let mut homes = HOMES.lock().unwrap_or_else(|e| e.into_inner());
    homes.retain(|h| h.strong_count() > 0);
    let (mut free, mut most) = ([0; KINDS], [0; KINDS]);
    for home in homes.iter().filter_map(Weak::upgrade) {
        let stock = home.stock.lock().unwrap_or_else(|e| e.into_inner());
        for k in 0..KINDS {
            free[k] += stock[k].len();
            most[k] = most[k].max(stock[k].len());
        }
    }
    (free, most, homes.len())
}

pub(crate) fn log(frames: f64) {
    let [used, reset, lists, skipped] = [IN_USE, RESETS, OPENED, LEFT_OUT].map(|i| POOL_COUNTERS[i].swap(0, Relaxed));
    let idle = IDLE.lock().unwrap_or_else(|e| e.into_inner()).each_ref().map(Vec::len);
    let stocks = homes();
    let free_by_kind = std::array::from_fn(|k| idle[k] + stocks.0[k]);
    let free = free_by_kind.iter().sum::<usize>();
    let live = BY_KIND.each_ref().map(|k| k[LIVE].load(Relaxed));
    say_by_kind(live, free_by_kind, stocks);
    crate::submission::retire::log();
    #[cfg(feature = "diagnostics")]
    let untouched = format!(
        "; host lists sent that hold no work (no draw, dispatch, copy, clear, texture state or bottom-of-pipe write) {:.1}",
        SENT_WITHOUT_WORK.swap(0, Relaxed) as f64 / frames
    );
    #[cfg(not(feature = "diagnostics"))]
    let untouched = "";
    tracing::debug!(
        "command allocators a frame: {:.1} recorded into, {:.1} lists opened on them ({:.1} an allocator), {:.1} reset; \
         {} alive, {free} of them reset and free; host lists not sent as they held nothing {:.1}{untouched}",
        used as f64 / frames,
        lists as f64 / frames,
        lists as f64 / used.max(1) as f64,
        reset as f64 / frames,
        live.iter().sum::<u64>(),
        skipped as f64 / frames,
    );
}

fn say_by_kind(
    live: [u64; KINDS],
    free_by_kind: [usize; KINDS],
    (in_homes, most, threads): ([usize; KINDS], [usize; KINDS], usize),
) {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64;
    let said = SAID_MS.load(Relaxed);
    if (said != 0 && now.saturating_sub(said) < 10_000)
        || SAID_MS.compare_exchange(said, now.max(1), Relaxed, Relaxed).is_err()
    {
        return;
    }
    let kind = |k: usize, name: &str| {
        let c = BY_KIND[k].each_ref().map(|c| c.load(Relaxed));
        let [resets, lists] = [WINDOW_RESETS, WINDOW_LISTS].map(|i| BY_KIND[k][i].swap(0, Relaxed));
        let free = free_by_kind[k] as u64;
        let own = if by_thread() {
            format!(
                "; in {threads} threads' own stocks {} (at most {} in one), let go as their thread was gone {}, \
                 past the {} a thread keeps {}",
                in_homes[k], most[k], c[GONE], stock_limit(k), c[OVER]
            )
        } else {
            String::new()
        };
        let retired = if c[RETIRED] != 0 { format!("; let go for their resets {}", c[RETIRED]) } else { String::new() };
        format!(
            "{name} {} alive, {free} free, {} bound, {} held; {} made and {} reset since the start; lists between two \
             resets {} at most, {:.1} on average; taken again from a free stock by the thread that last bound them \
             {}, by another thread {}{own}{retired}",
            live[k],
            c[TIED],
            live[k].saturating_sub(free).saturating_sub(c[TIED]),
            c[MADE_EVER],
            c[RESET_EVER],
            c[MOST_LISTS],
            lists as f64 / resets.max(1) as f64,
            c[SAME_THREAD],
            c[OTHER_THREAD],
        )
    };
    let compute = if BY_KIND[COMPUTE][MADE_EVER].load(Relaxed) == 0 {
        String::new()
    } else {
        format!("; {}", kind(COMPUTE, "compute"))
    };
    tracing::info!("command allocators: {}; {}{compute}", kind(DIRECT, "direct"), kind(COPY, "copy"));
}

#[cfg(test)]
mod retirement_tests {
    use super::*;

    #[test]
    fn retirement_defaults_to_wine_and_takes_explicit_limits() {
        assert_eq!(retirement_limit(None, false), 0);
        assert_eq!(retirement_limit(None, true), RETIRE_AFTER_WINE);
        assert_eq!(retirement_limit(Some(" 0 "), true), 0);
        assert_eq!(retirement_limit(Some("12"), false), 12);
        assert_eq!(retirement_limit(Some("invalid"), true), RETIRE_AFTER_WINE);
    }

    #[test]
    fn one_allocator_is_let_go_a_frame_even_with_late_callers() {
        let last = AtomicU64::new(u64::MAX);
        assert!(claim_retirement(&last, 0));
        assert!(!claim_retirement(&last, 0));
        assert!(claim_retirement(&last, 2));
        assert!(!claim_retirement(&last, 1));
        assert!(!claim_retirement(&last, 2));
        assert!(claim_retirement(&last, 3));
    }
}

#[cfg(test)]
mod arc_tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    const LISTS: usize = 40;
    const THREADS: usize = 6;

    fn alive_after_a_turn_of_each_thread(per_list: bool, one_stock: bool) -> usize {
        for (name, on) in [("COROQ_ARC_ALLOCATOR_PER_LIST", per_list), ("COROQ_ARC_ONE_STOCK", one_stock)] {
            unsafe { std::env::set_var(name, if on { "1" } else { "0" }) };
        }
        crate::host::install_warp();
        assert!(crate::host::host().is_some());
        let turns = std::sync::Barrier::new(THREADS);
        std::thread::scope(|scope| {
            for own in 0..THREADS {
                let turns = &turns;
                scope.spawn(move || {
                    crate::host::arc::commands::TEST_ON.set(Some(true));
                    let lease = |frame: usize| lease_with_at(DIRECT, frame as u64, |_| Ok(())).expect("a lease").0;
                    for turn in 0..THREADS {
                        if turn == own {
                            drop((0..LISTS).map(|_| lease(1)).collect::<Vec<_>>());
                            drop(lease(2));
                            reset_due();
                        }
                        turns.wait();
                    }
                });
            }
        });
        let alive = alive_for_test() as usize;
        println!(
            "{THREADS} threads, {LISTS} lists each, one after the other, an allocator a list {per_list}, one stock \
             {one_stock}: {alive} allocators"
        );
        alive
    }

    #[test]
    fn a_list_is_as_recorded_until_its_memory_is_taken_back() {
        const NAME: &str = "a_list_is_as_recorded_until_its_memory_is_taken_back";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let lease = |frame: u64| lease_with_at(DIRECT, frame, |_| Ok(())).expect("a lease").0;
        let first = lease(1);
        let memory = first.memory();
        drop(first);
        assert!(memory.is_as_recorded(), "still this thread's until the image ends");
        drop(lease(2));
        reset_due();
        assert!(!memory.is_as_recorded());
    }

    #[test]
    fn what_a_thread_no_longer_needs_serves_the_others_on_arc() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "what_a_thread_no_longer_needs_serves_the_others_on_arc", true);
        }
        let alive = alive_after_a_turn_of_each_thread(false, false);
        assert!((LISTS..=LISTS + THREADS * stock_limit(DIRECT)).contains(&alive), "{alive} allocators");
    }

    #[test]
    fn each_thread_keeps_a_stock_of_its_own_where_each_list_has_its_allocator() {
        const NAME: &str = "each_thread_keeps_a_stock_of_its_own_where_each_list_has_its_allocator";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        let alive = alive_after_a_turn_of_each_thread(true, false);
        assert!((LISTS + 1..=LISTS + THREADS * stock_limit(DIRECT)).contains(&alive), "{alive} allocators");
    }

    #[test]
    fn every_thread_takes_from_one_stock_where_each_list_has_its_allocator_when_asked() {
        const NAME: &str = "every_thread_takes_from_one_stock_where_each_list_has_its_allocator_when_asked";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        assert_eq!(alive_after_a_turn_of_each_thread(true, true), LISTS, "as many as the lists written at once");
    }
}
