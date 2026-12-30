// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::core::Interface;

use super::allocation::{heap_size, make_heap, upload_heap_size};
use super::pool::{Keep, Pool};
use super::demand::{small_in_play, uploads_small};
use super::{
    HEAP, KINDS, Kind, MOST, activity, full_card, join_uploads, let_go, pools, retire, spare_let_go, spare_pressed,
    stock,
};
use crate::memory::card_budget::Hold;
use crate::memory::commit::Instead;
use crate::memory::host_pools::Place;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_PLACED_HEAP_AHEAD").ok().as_deref());
        tracing::info!(
            on,
            line_low_mb = AHEAD_LOW >> 20,
            upload_bound_mb = UPLOAD_BOUND >> 20,
            "placed buffer heaps: {} (COROQ_PLACED_HEAP_AHEAD=0 makes every heap where a take runs short)",
            if on {
                "the next heap of a kind made ahead on a thread of its own when a take leaves the kind short of room, \
                 under the card's target for card memory, upload heaps stocked at its start"
            } else {
                "every heap made where a take runs short"
            }
        );
        on
    })
}

pub(super) fn give_back() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_HEAPS_GIVE_BACK").ok().as_deref());
        tracing::info!(
            on,
            near_pct = NEAR_PCT,
            grace_s = GRACE_MS / 1000,
            "placed buffer heaps: {} (COROQ_HEAPS_GIVE_BACK=0 keeps empty card heaps and cuts the first piece that \
             fits)",
            if on {
                "near the card's budget the card heaps keep no empty heap and the empty ones are released off the \
                 frame; pieces cut from the shortest free piece that fits"
            } else {
                "empty card heaps kept near the card's budget, pieces cut from the first free piece that fits"
            }
        );
        on
    })
}

fn tiles_ahead() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on() && switch_on(std::env::var("COROQ_PC_TILES_AHEAD").ok().as_deref());
        tracing::info!(
            on,
            ahead_mb = TILES_AHEAD >> 20,
            "PC heaps: those of the geometry's tiles that find no room on the card are {} (COROQ_PC_TILES_AHEAD=0: made \
             while the game waits)",
            if on {
                "made ahead on a thread of their own from the first one on, and until ten seconds pass without one"
            } else {
                "made while the game waits for each"
            }
        );
        on
    })
}

fn tiles_short(empty: usize, heap: u64) -> bool {
    (empty as u64).saturating_mul(heap) < TILES_AHEAD
}

fn switch_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) const AHEAD_LOW: u64 = 48 << 20;
const LEAD_MS: u64 = 1_000;
const GREW_TWICE_MS: u64 = 60_000;
pub(super) const UPLOAD_BOUND: u64 = 1 << 30;
const TURN_WAIT: Duration = Duration::from_secs(1);
const LOOK_EVERY: Duration = Duration::from_millis(100);
const LINE_EVERY: Duration = Duration::from_secs(5);
const GRACE_MS: u64 = 10_000;
const TILES_AHEAD: u64 = 32 << 20;
const PAST_SAY_MS: u64 = 60_000;
const NEAR_PCT: u64 = 90;

const AHEAD_KINDS: [Kind; 4] = [Kind::Card, Kind::Upload, Kind::ReadBack, Kind::Shared];
const CARD_KINDS: [Kind; 5] =
    [Kind::Card, Kind::CardTilesFixed, Kind::CardGeometryTiles, Kind::CardTextureTiles, Kind::Upload];

fn is_ahead(kind: Kind) -> bool {
    matches!(kind, Kind::Card | Kind::Upload | Kind::ReadBack | Kind::Shared)
}

fn in_card(kind: Kind) -> bool {
    kind.place() == Place::Card
}

pub(super) fn turns(kind: Kind) -> bool {
    on() && is_ahead(kind)
}

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

static NEAR: AtomicBool = AtomicBool::new(false);
static NEAR_USED: AtomicU64 = AtomicU64::new(0);
static NEAR_BUDGET: AtomicU64 = AtomicU64::new(0);

fn near_of(used: u64, budget: u64, target: u64) -> bool {
    budget != 0 && (used >= budget / 100 * NEAR_PCT || used > target)
}

fn note_pressure(figures: Option<crate::memory::card_budget::Figures>) {
    NEAR.store(figures.as_ref().is_some_and(|f| near_of(f.used, f.budget, f.target())), Relaxed);
    if let Some(f) = figures {
        NEAR_USED.store(f.used, Relaxed);
        NEAR_BUDGET.store(f.budget, Relaxed);
    }
}

fn near() -> bool {
    NEAR.load(Relaxed)
}

static CUT: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
static RATE: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
static SIZE: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
static GREW: Mutex<[[u64; 2]; KINDS]> = Mutex::new([[0; 2]; KINDS]);

fn now_ms() -> u64 {
    crate::host::now_ms()
}

pub(super) fn made(kind: Kind, size: u64) {
    let size = if uploads_small(kind) { heap_size(kind) } else { size };
    SIZE[kind as usize].store(size, Relaxed);
}

fn size_of(kind: Kind) -> u64 {
    match SIZE[kind as usize].load(Relaxed) {
        0 => HEAP,
        size => size,
    }
}

fn line(kind: Kind) -> u64 {
    line_of(RATE[kind as usize].load(Relaxed), size_of(kind), super::seldom::low(kind, AHEAD_LOW))
}

pub(super) fn line_of(rate: u64, heap: u64, low: u64) -> u64 {
    (rate.saturating_mul(LEAD_MS) / 1000).clamp(low, heap.saturating_mul(2).max(low))
}

fn spares(kind: Kind) -> usize {
    let [a, b] = lock(&GREW)[kind as usize];
    spares_of(a, b, now_ms(), RATE[kind as usize].load(Relaxed), size_of(kind))
}

fn spares_of(a: u64, b: u64, now: u64, rate: u64, heap: u64) -> usize {
    let twice = a != 0 && b != 0 && now.saturating_sub(a.min(b)) < GREW_TWICE_MS;
    if twice || rate.saturating_mul(LEAD_MS) / 1000 > heap { 2 } else { 1 }
}

fn note_grown(kind: Kind) {
    let mut g = lock(&GREW);
    let k = &mut g[kind as usize];
    *k = [k[1], now_ms().max(1)];
}

pub(super) fn last_grown(kind: Kind) -> Option<u64> {
    Some(lock(&GREW)[kind as usize][1]).filter(|&last| last != 0)
}

fn grew_within(kind: Kind, ms: u64) -> bool {
    last_grown(kind).is_some_and(|last| now_ms().saturating_sub(last) < ms)
}

pub(super) fn keep_on_put(pool: &Pool, kind: usize) -> usize {
    let Some(&kind) = AHEAD_KINDS.iter().find(|k| **k as usize == kind) else { return super::demand::spares(kind) };
    if !on() {
        return 1;
    }
    if kind == Kind::Upload && pool.held().1 <= UPLOAD_BOUND { usize::MAX } else { as_much(spares(kind), kind) }
}

fn keep_spares(old: usize, near: bool, grew: bool) -> usize {
    if near { usize::from(grew).min(old) } else { old }
}

fn keep_now(kind: Kind) -> usize {
    let old = if turns(kind) { spares(kind) } else { 1 };
    if !(give_back() && in_card(kind)) {
        return old;
    }
    keep_spares(old, near(), grew_within(kind, GRACE_MS))
}

pub(super) fn wanted(kind: Kind) -> Keep {
    if !turns(kind) {
        return Keep::NONE;
    }
    let heaps = keep_now(kind);
    if small_now(kind) {
        Keep { heaps: as_much(heaps, kind), bytes: size_of(kind).saturating_mul(heaps as u64) }
    } else {
        Keep::heaps(heaps)
    }
}

fn small_now(kind: Kind) -> bool {
    uploads_small(kind) && in_play()
}

fn as_much(heaps: usize, kind: Kind) -> usize {
    as_much_of(heaps, size_of(kind), small_now(kind))
}

fn as_much_of(heaps: usize, heap: u64, small: bool) -> usize {
    if small { heaps * (heap / MOST).max(1) as usize } else { heaps }
}

fn short_of_room(pool: &Pool, kind: Kind) -> bool {
    let (_, _, empty, free) = pool.held();
    free < line(kind) && empty < as_much(keep_now(kind), kind)
}

pub(super) fn cut(pool: &Pool, kind: Kind, len: u64) -> bool {
    if kind == Kind::PcTiles {
        return tiles_ahead() && tiles_short(pool.held().2, super::demand::tiles(0)[0]);
    }
    if !turns(kind) {
        return false;
    }
    CUT[kind as usize].fetch_add(len, Relaxed);
    short_of_room(pool, kind)
}

static MAKING: Mutex<[bool; KINDS]> = Mutex::new([false; KINDS]);
static MADE: Condvar = Condvar::new();

thread_local! {
    static HOLDING: Cell<u32> = const { Cell::new(0) };
}

pub(super) struct Turn(Option<usize>);

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(k) = self.0 {
            lock(&MAKING)[k] = false;
            HOLDING.with(|h| h.set(h.get() & !(1 << k)));
            MADE.notify_all();
        }
    }
}

fn claim(making: &mut [bool; KINDS], k: usize) -> Turn {
    making[k] = true;
    HOLDING.with(|h| h.set(h.get() | 1 << k));
    Turn(Some(k))
}

fn making_try(kind: Kind) -> Option<Turn> {
    let k = kind as usize;
    let mut m = lock(&MAKING);
    (!m[k]).then(|| claim(&mut m, k))
}

pub(super) fn making_turn(kind: Kind) -> Option<Turn> {
    let k = kind as usize;
    if HOLDING.with(|h| h.get() & (1 << k) != 0) {
        return Some(Turn(None));
    }
    let mut m = lock(&MAKING);
    if !m[k] {
        return Some(claim(&mut m, k));
    }
    let began = Instant::now();
    while m[k] && began.elapsed() < TURN_WAIT {
        m = MADE.wait_timeout(m, Duration::from_millis(50)).unwrap_or_else(std::sync::PoisonError::into_inner).0;
    }
    add(WAITED, 1);
    add(WAITED_NS, began.elapsed().as_nanos() as u64);
    if m[k] {
        add(GAVE_UP, 1);
        return Some(Turn(None));
    }
    None
}

pub(super) fn demand_begins(kind: Kind) -> Option<Instant> {
    if !(on() || give_back()) {
        return None;
    }
    note_grown(kind);
    timed(kind, on()).then(Instant::now)
}

fn timed(kind: Kind, ahead: bool) -> bool {
    kind == Kind::PcTiles || (ahead && is_ahead(kind))
}

static PC_AHEAD: AtomicU64 = AtomicU64::new(0);
static PC_WAITED: AtomicU64 = AtomicU64::new(0);
static PC_WAITED_NS: AtomicU64 = AtomicU64::new(0);
static PC_LONGEST_NS: AtomicU64 = AtomicU64::new(0);
static PC_REFUSED: AtomicU64 = AtomicU64::new(0);

pub(super) struct PcMade {
    pub(super) ahead: u64,
    pub(super) waited: u64,
    pub(super) waited_ms: f64,
    pub(super) longest_ms: f64,
    pub(super) refused: u64,
}

pub(super) fn pc_made() -> PcMade {
    let ms = |ns: &AtomicU64| ns.swap(0, Relaxed) as f64 / 1e6;
    PcMade {
        ahead: PC_AHEAD.swap(0, Relaxed),
        waited: PC_WAITED.swap(0, Relaxed),
        waited_ms: ms(&PC_WAITED_NS),
        longest_ms: ms(&PC_LONGEST_NS),
        refused: PC_REFUSED.swap(0, Relaxed),
    }
}

pub(super) fn demand_ends(kind: Kind, began: Option<Instant>, made: bool) {
    if let Some(began) = began {
        let ns = began.elapsed().as_nanos() as u64;
        add(DEMAND, 1);
        add(DEMAND_NS, ns);
        LONGEST.fetch_max(ns, Relaxed);
        if !in_card(kind) {
            PC_WAITED.fetch_add(1, Relaxed);
            PC_WAITED_NS.fetch_add(ns, Relaxed);
            PC_LONGEST_NS.fetch_max(ns, Relaxed);
        }
    }
    if made && kind == Kind::PcTiles && tiles_ahead() {
        want(kind);
    }
    if made && give_back() && in_card(kind) && near() {
        made_past_budget(kind);
    }
}

static PAST_SAID: AtomicU64 = AtomicU64::new(u64::MAX);

fn due(last: &AtomicU64, now: u64, every: u64) -> bool {
    let was = last.load(Relaxed);
    (was == u64::MAX || now >= was.saturating_add(every)) && last.compare_exchange(was, now, Relaxed, Relaxed).is_ok()
}

fn made_past_budget(kind: Kind) {
    add(PAST, 1);
    if !due(&PAST_SAID, now_ms(), PAST_SAY_MS) {
        return;
    }
    let (held, _, _, free) = pools()[kind as usize].held();
    tracing::info!(
        kind = kind as usize,
        "card memory near its budget: the card's use {} of a budget of {} MB, and a {} MiB card heap of placed buffers \
         was made on demand: no free piece long enough in the {held} held ({} MB free in them); a take needs it, so it \
         is made (said at most once a minute)",
        NEAR_USED.load(Relaxed) >> 20,
        NEAR_BUDGET.load(Relaxed) >> 20,
        size_of(kind) >> 20,
        free >> 20,
    );
}

pub(super) fn found_at_second_look(kind: Kind) {
    if give_back() && in_card(kind) && near() {
        add(RETRIED, 1);
    }
}

static WANT: [AtomicBool; KINDS] = [const { AtomicBool::new(false) }; KINDS];
static WAKE_LOCK: Mutex<bool> = Mutex::new(false);
static WAKE: Condvar = Condvar::new();

pub(super) fn start() {
    static START: Once = Once::new();
    if START.is_completed() || !(on() || give_back()) {
        return;
    }
    START.call_once(|| {
        if let Err(error) = std::thread::Builder::new().name("coroq-placed-heap-ahead".to_owned()).spawn(run) {
            tracing::warn!(
                %error,
                "placed buffer heaps: no thread to make them ahead and give them back; heaps are made where a take \
                 runs short"
            );
        }
    });
}

pub(super) fn want(kind: Kind) {
    if WANT[kind as usize].swap(true, Relaxed) {
        return;
    }
    look_now();
}

pub(super) fn look_now() {
    start();
    *lock(&WAKE_LOCK) = true;
    WAKE.notify_one();
}

fn run() {
    crate::platform::ahead_pace::keep("placed buffer heaps", "COROQ_HEAP_AHEAD_PACE");
    if give_back() {
        note_pressure(crate::memory::card_budget::figures());
    }
    if on() {
        stock_uploads();
    }
    let mut last = Instant::now();
    let mut said = Instant::now();
    let mut last_cut = [0u64; KINDS];
    loop {
        {
            let mut woken = lock(&WAKE_LOCK);
            if !*woken {
                woken = WAKE.wait_timeout(woken, LOOK_EVERY).unwrap_or_else(std::sync::PoisonError::into_inner).0;
            }
            *woken = false;
        }
        let dt = last.elapsed().as_secs_f64().max(0.01);
        last = Instant::now();
        for kind in AHEAD_KINDS {
            let k = kind as usize;
            let cut = CUT[k].load(Relaxed);
            let now_rate = (cut.saturating_sub(last_cut[k]) as f64 / dt) as u64;
            last_cut[k] = cut;
            let r = RATE[k].load(Relaxed);
            RATE[k].store(now_rate.max(r - r / 10), Relaxed);
        }
        if give_back() {
            note_pressure(crate::memory::card_budget::figures());
            if near() {
                sweep();
            }
        }
        if said.elapsed() >= LINE_EVERY {
            said = Instant::now();
            say();
        }
        if !on() {
            continue;
        }
        super::mapped::make_ahead();
        if WANT[Kind::PcTiles as usize].swap(false, Relaxed) || grew_within(Kind::PcTiles, GRACE_MS) {
            for _ in 0..4 {
                if !make_tiles_ahead() {
                    break;
                }
            }
        }
        for kind in AHEAD_KINDS {
            let asked = WANT[kind as usize].swap(false, Relaxed);
            if asked || CUT[kind as usize].load(Relaxed) != 0 {
                for _ in 0..2 {
                    if !make_ahead(kind) {
                        break;
                    }
                }
            }
        }
    }
}

fn sweep() {
    for kind in CARD_KINDS {
        if !in_card(kind) {
            continue;
        }
        let keep = keep_now(kind);
        let gone = pools()[kind as usize].empties_past(keep);
        add(GIVEN, gone.len() as u64);
        for h in gone {
            retire(kind as usize, h);
        }
    }
}

fn card_refuses_ahead(size: u64) -> bool {
    if give_back() {
        if near() {
            return true;
        }
        let (used, budget) = (NEAR_USED.load(Relaxed), NEAR_BUDGET.load(Relaxed));
        if budget > 0 && used.saturating_add(size) >= budget / 100 * NEAR_PCT {
            return true;
        }
    }
    if spare_let_go() && spare_pressed(crate::memory::card_budget::figures()) {
        return true;
    }
    crate::memory::card_budget::ahead_pressed()
}

pub(super) fn room_for(kind: Kind, size: u64) -> Option<Option<Hold>> {
    if !in_card(kind) {
        if crate::memory::commit::room().pressed() {
            add(REFUSED_PC, 1);
            PC_REFUSED.fetch_add(1, Relaxed);
            return None;
        }
        return Some(None);
    }
    let hold = (!card_refuses_ahead(size)).then(|| crate::memory::card_budget::ahead_hold(size)).flatten();
    if hold.is_none() {
        add(REFUSED, 1);
    }
    hold.map(Some)
}

fn key_of(kind: Kind, device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> usize {
    if kind == Kind::Upload && join_uploads() { device.as_raw() as usize } else { 0 }
}

fn install(kind: Kind, key: usize, heap: windows::Win32::Graphics::Direct3D12::ID3D12Heap, size: u64) {
    let side = full_card::side(kind, &heap);
    let mut pools = pools();
    let pool = &mut pools[kind as usize];
    let number = pool.install_empty(key, heap, size, now_ms());
    pool.belongs(number, side);
    let late = pool.empties_behind();
    if pool.resumed(key) {
        tracing::info!(kind = kind as usize, "heaps for placed buffers: made again after a refusal for lack of memory");
    }
    drop(pools);
    for h in late {
        let_go(kind as usize, h);
    }
}

fn uploads_ahead(held: u64, size: u64, small: bool, in_play: bool) -> Option<u64> {
    let whole = held.saturating_add(size) <= UPLOAD_BOUND && !(small && in_play);
    if whole { Some(size) } else { small.then(|| size.min(MOST)) }
}

fn in_play() -> bool {
    small_in_play() && crate::diag::capture::world_drawn_for().is_some()
}

fn make_ahead(kind: Kind) -> bool {
    let Some(host) = crate::host::made() else { return false };
    let device = &host.device;
    if kind == Kind::Upload {
        crate::host::gpu_upload::on(device);
    }
    let key = key_of(kind, device);
    let mut size = heap_size(kind);
    {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        if pool.creation(key).refused(Instant::now) || !short_of_room(pool, kind) {
            return false;
        }
        if kind == Kind::Upload {
            let Some(fits) = uploads_ahead(pool.held().1, size, uploads_small(kind), in_play()) else { return false };
            size = fits;
        }
    }
    let Some(_hold) = room_for(kind, size) else { return false };
    let Some(_turn) = making_try(kind) else { return false };
    note_grown(kind);
    made_ahead(device, kind, key, size)
}

fn make_tiles_ahead() -> bool {
    const KIND: Kind = Kind::PcTiles;
    let Some(host) = crate::host::made().filter(|_| tiles_ahead()) else { return false };
    let [wanted, least] = super::demand::tiles(0);
    {
        let mut pools = pools();
        let pool = &mut pools[KIND as usize];
        if pool.creation(0).refused(Instant::now) || !tiles_short(pool.held().2, wanted) {
            return false;
        }
    }
    let Some(_hold) = room_for(KIND, wanted) else { return false };
    let Some(size) = crate::memory::commit::room().pc_block(wanted, least, Instead::Nothing) else { return false };
    let Some(_turn) = making_try(KIND) else { return false };
    made_ahead(&host.device, KIND, 0, size)
}

fn made_ahead(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device, kind: Kind, key: usize, size: u64) -> bool {
    let began = Instant::now();
    let tracked = activity::tracking().then(|| activity::of(kind));
    let Ok(heap) = make_heap(device, kind, size, tracked, "a heap of placed buffers (made ahead)") else {
        add(FAILED, 1);
        return false;
    };
    add(AHEAD, 1);
    add(AHEAD_NS, began.elapsed().as_nanos() as u64);
    if !in_card(kind) {
        PC_AHEAD.fetch_add(1, Relaxed);
    }
    install(kind, key, heap, size);
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stocked {
    All,
    NoRoom,
    Refused,
}

impl Stocked {
    fn told(self) -> &'static str {
        match self {
            Self::All => "",
            Self::NoRoom => "; no room for the others",
            Self::Refused => "; the others refused",
        }
    }
}

fn stock_uploads() -> Option<Stocked> {
    let host = crate::host::made()?;
    let device = &host.device;
    crate::host::gpu_upload::on(device);
    let key = key_of(Kind::Upload, device);
    let size = heap_size(Kind::Upload);
    let stock = stock::uploads(device);
    let (began, mut stocked) = (Instant::now(), 0);
    let ended = loop {
        let Some(_turn) = making_turn(Kind::Upload) else { continue };
        {
            let mut pools = pools();
            let pool = &mut pools[Kind::Upload as usize];
            let (heaps, held, ..) = pool.held();
            if heaps >= stock || held.saturating_add(size) > UPLOAD_BOUND {
                break Stocked::All;
            }
            if pool.creation(key).refused(Instant::now) {
                break Stocked::Refused;
            }
        }
        let Some(_hold) = room_for(Kind::Upload, size) else { break Stocked::NoRoom };
        let tracked = activity::tracking().then(|| activity::of(Kind::Upload));
        let name = "a heap of placed buffers (upload, made at the start)";
        let Ok(heap) = make_heap(device, Kind::Upload, size, tracked, name) else {
            add(FAILED, 1);
            break Stocked::Refused;
        };
        add(STOCKED, 1);
        stocked += 1;
        if !in_card(Kind::Upload) {
            PC_AHEAD.fetch_add(1, Relaxed);
        }
        install(Kind::Upload, key, heap, size);
    };
    tracing::info!(
        "placed buffer heaps: {} upload heaps held at the start, {stocked} of them of {} MB made ahead in {:.1} ms, of \
         {stock} asked for{} ({}: {} as before)",
        pools()[Kind::Upload as usize].held().0,
        size >> 20,
        began.elapsed().as_secs_f64() * 1e3,
        ended.told(),
        stock::SWITCH,
        stock::UPLOADS,
    );
    Some(ended)
}

pub(super) fn uploads_stock(left: bool) -> u64 {
    upload_heap_size(left) * stock::UPLOADS as u64
}

pub(super) fn uploads_ready() -> Vec<(usize, windows::Win32::Graphics::Direct3D12::ID3D12Heap, u64)> {
    let Some(host) = crate::host::made() else { return Vec::new() };
    let (key, size) = (key_of(Kind::Upload, &host.device), heap_size(Kind::Upload));
    let one = |_| {
        let _hold = room_for(Kind::Upload, size)?;
        let tracked = activity::tracking().then(|| activity::of(Kind::Upload));
        let name = "a heap of placed buffers (upload, made for the other side)";
        make_heap(&host.device, Kind::Upload, size, tracked, name).ok().map(|heap| (key, heap, size))
    };
    (0..stock::UPLOADS).map_while(one).collect()
}

const DEMAND: usize = 0;
const DEMAND_NS: usize = 1;
const AHEAD: usize = 2;
const AHEAD_NS: usize = 3;
const REFUSED: usize = 4;
const REFUSED_PC: usize = 5;
const FAILED: usize = 6;
const WAITED: usize = 7;
const WAITED_NS: usize = 8;
const GAVE_UP: usize = 9;
const STOCKED: usize = 10;
const GIVEN: usize = 11;
const PAST: usize = 12;
const RETRIED: usize = 13;
const COUNTS: usize = 14;
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
static LONGEST: AtomicU64 = AtomicU64::new(0);

fn add(at: usize, n: u64) {
    COUNT[at].fetch_add(n, Relaxed);
}

fn say() {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let ms = |ns: u64| ns as f64 / 1e6;
    let (held, free): ([usize; 4], [u64; 4]) = {
        let pools = pools();
        let each = AHEAD_KINDS.map(|k| pools[k as usize].held());
        (each.map(|(n, ..)| n), each.map(|(.., free)| free >> 20))
    };
    tracing::debug!(
        "heaps of placed buffers (COROQ_PLACED_HEAP_AHEAD={}, COROQ_HEAPS_GIVE_BACK={}) since the last line: made \
         on demand {} ({:.1} ms, longest {:.1} ms), made ahead {} ({:.1} ms), not made ahead for the card's memory {} \
         and for the PC's {}, refused by the host {}, takes that waited for another making {} ({:.1} ms; gave up {}), \
         upload heaps stocked {} (in card memory {}); card heaps released empty {}, made on demand near the budget {} \
         (room at the second look {}); the card near its budget now {} (use {} of {} MB); heaps held \
         card/upload/read-back/shared {:?}, free in them {:?} MB",
        u8::from(on()),
        u8::from(give_back()),
        c[DEMAND],
        ms(c[DEMAND_NS]),
        ms(LONGEST.swap(0, Relaxed)),
        c[AHEAD],
        ms(c[AHEAD_NS]),
        c[REFUSED],
        c[REFUSED_PC],
        c[FAILED],
        c[WAITED],
        ms(c[WAITED_NS]),
        c[GAVE_UP],
        c[STOCKED],
        if in_card(Kind::Upload) { "yes" } else { "no" },
        c[GIVEN],
        c[PAST],
        c[RETRIED],
        if near() { "yes" } else { "no" },
        NEAR_USED.load(Relaxed) >> 20,
        NEAR_BUDGET.load(Relaxed) >> 20,
        held,
        free,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_MADE: &str = "the_heaps_of_the_start_are_all_made_while_the_game_makes_the_first";
    const FIRST_SENT: &str = "the_first_thing_sent_leaves_the_heaps_of_the_start_behind_it";
    const PC_SHORT: &str = "a_pc_short_of_memory_gets_no_heap_at_the_start";
    const NO_ROOM: &str = "geometry_that_finds_no_room_on_the_card_finds_its_next_heaps_made";
    const IN_PLAY: &str = "the_upload_heaps_made_ahead_of_the_game_grow_small_when_the_world_is_drawn";

    fn on_the_software_card(name: &str) -> Option<&'static crate::host::Host> {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), name, true);
            return None;
        }
        unsafe { std::env::set_var("COROQ_GPU_UPLOAD_HEAPS", "none") };
        crate::host::install_warp();
        crate::host::host()
    }

    fn uploads_held() -> usize {
        pools()[Kind::Upload as usize].held().0
    }

    #[test]
    fn the_heaps_of_the_start_are_all_made_while_the_game_makes_the_first() {
        let Some(host) = on_the_software_card(ALL_MADE) else { return };
        assert_eq!(uploads_held(), 0, "nothing sent yet");
        let game = making_turn(Kind::Upload).expect("nobody else makes one");
        let maker = std::thread::spawn(stock_uploads);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(uploads_held(), 0, "one at a time");
        let size = heap_size(Kind::Upload);
        let heap = make_heap(&host.device, Kind::Upload, size, None, "the game's first heap").expect("a heap");
        install(Kind::Upload, key_of(Kind::Upload, &host.device), heap, size);
        drop(game);
        assert_eq!(maker.join().expect("the maker of heaps"), Some(Stocked::All));
        assert_eq!(uploads_held(), stock::UPLOADS, "the game's own is one of them");
        assert_eq!(stock_uploads(), Some(Stocked::All));
        assert_eq!(uploads_held(), stock::UPLOADS, "asked again, it makes none");
    }

    #[test]
    fn the_first_thing_sent_leaves_the_heaps_of_the_start_behind_it() {
        let Some(host) = on_the_software_card(FIRST_SENT) else { return };
        let (_sent, at) = host.upload_buffer(crate::memory::host_pools::Pool::Upload, 64 << 10).expect("upload memory");
        assert!(!at.is_null());
        let began = Instant::now();
        while uploads_held() < stock::UPLOADS && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(uploads_held(), stock::UPLOADS);
    }

    #[test]
    fn a_pc_short_of_memory_gets_no_heap_at_the_start() {
        if crate::submission::draw::title_for_test::is_the_child() {
            for (name, mb) in [("", "16384"), ("OTHERS_", "16200"), ("FREE_", "100")] {
                unsafe { std::env::set_var(format!("COROQ_RAM_EMULATE_{name}MB"), mb) };
            }
        }
        if on_the_software_card(PC_SHORT).is_none() {
            return;
        }
        assert!(crate::memory::commit::room().pressed());
        assert_eq!(stock_uploads(), Some(Stocked::NoRoom));
        assert_eq!(uploads_held(), 0);
        assert!(!make_tiles_ahead());
        assert_eq!(pools()[Kind::PcTiles as usize].held().0, 0);
    }

    #[test]
    fn geometry_that_finds_no_room_on_the_card_finds_its_next_heaps_made() {
        let Some(host) = on_the_software_card(NO_ROOM) else { return };
        let len = crate::memory::streamed::card_pieces::chunk_size();
        let geometry = crate::memory::host_pools::Pool::Geometry;
        let chunk = || super::super::tiles(&host.device, Kind::PcTiles, geometry, len).expect("memory in the PC");
        let ready = || !tiles_short(pools()[Kind::PcTiles as usize].held().2, super::super::demand::tiles(0)[0]);
        let mut held = vec![chunk()];
        assert_eq!(pc_made().waited, 1, "the first one");
        for burst in 0..3 {
            let began = Instant::now();
            while !ready() && began.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(ready(), "burst {burst}");
            held.extend((0..TILES_AHEAD / len).map(|_| chunk()));
            assert_eq!(pc_made().waited, 0, "burst {burst}");
        }
        println!("{} chunks of {} MB, {} heaps", held.len(), len >> 20, pools()[Kind::PcTiles as usize].held().0);
    }

    #[test]
    fn thirty_two_megabytes_of_tiles_are_ready_whatever_the_size_of_a_heap() {
        const MB: u64 = 1 << 20;
        for (heap, ready) in [(4 * MB, 8), (8 * MB, 4), (16 * MB, 2), (128 * MB, 1)] {
            assert!(tiles_short(ready - 1, heap) && !tiles_short(ready, heap), "{} MB", heap >> 20);
        }
    }

    #[test]
    fn the_line_is_the_use_over_the_lead_between_its_bounds() {
        assert_eq!(line_of(0, HEAP, AHEAD_LOW), AHEAD_LOW);
        assert_eq!(line_of(100 << 20, HEAP, AHEAD_LOW), 100 << 20);
        assert_eq!(line_of(u64::MAX, HEAP, AHEAD_LOW), 2 * HEAP);
        assert_eq!(line_of(u64::MAX, 16 << 20, AHEAD_LOW), AHEAD_LOW, "two small heaps under the floor");
    }

    #[test]
    fn past_the_bound_the_upload_heaps_made_ahead_are_small() {
        let under = UPLOAD_BOUND - HEAP;
        for small in [true, false] {
            assert_eq!([0, under].map(|held| uploads_ahead(held, HEAP, small, false)), [Some(HEAP); 2]);
        }
        for held in [under + 1, UPLOAD_BOUND, 4 * UPLOAD_BOUND, u64::MAX] {
            assert_eq!(uploads_ahead(held, HEAP, true, false), Some(MOST));
            assert_eq!(uploads_ahead(held, HEAP, false, false), None, "the game waits for each");
        }
        assert_eq!(uploads_ahead(UPLOAD_BOUND, 16 << 20, true, false), Some(16 << 20));
    }

    #[test]
    fn once_the_world_is_drawn_the_upload_heaps_made_ahead_are_small_only_in_the_pc() {
        let under = UPLOAD_BOUND - HEAP;
        for held in [0, under, under + 1, u64::MAX] {
            assert_eq!(uploads_ahead(held, HEAP, true, true), Some(MOST));
            assert_eq!(uploads_ahead(held, HEAP, false, true), uploads_ahead(held, HEAP, false, false), "those of the card");
        }
        assert!(!in_play(), "unless asked, they stay as large as while it loads");
    }

    #[test]
    fn small_heaps_are_kept_ready_for_as_many_bytes_as_large_ones() {
        for heaps in [0, 1, 2] {
            assert_eq!(as_much_of(heaps, HEAP, false), heaps);
            assert_eq!(as_much_of(heaps, HEAP, true) as u64 * MOST, heaps as u64 * HEAP);
            assert_eq!(as_much_of(heaps, 16 << 20, true), heaps, "a heap under the small size counts for one");
        }
    }

    fn uploads_settled() -> (usize, u64) {
        let held = || {
            let (heaps, bytes, ..) = pools()[Kind::Upload as usize].held();
            (heaps, bytes)
        };
        let (mut last, mut since) = (held(), Instant::now());
        while since.elapsed() < 3 * LOOK_EVERY {
            std::thread::sleep(Duration::from_millis(5));
            let now = held();
            if now != last {
                (last, since) = (now, Instant::now());
            }
        }
        last
    }

    #[test]
    fn the_upload_heaps_made_ahead_of_the_game_grow_small_when_the_world_is_drawn() {
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        if is_the_child() {
            unsafe { std::env::set_var(stock::SWITCH, "1") };
        } else {
            in_a_process_with(module_path!(), IN_PLAY, true, &[(super::super::demand::IN_PLAY_SWITCH, "0")]);
        }
        let Some(host) = on_the_software_card(IN_PLAY) else { return };
        let small = std::env::var(super::super::demand::IN_PLAY_SWITCH).is_err();
        assert_eq!(small_in_play(), small, "on unless the switch says no");
        let mut sent = Vec::new();
        let mut next_heap = || {
            let mut before = uploads_settled();
            loop {
                assert!(sent.len() < 64, "{before:?} held, and none made ahead");
                sent.push(host.upload_buffer(crate::memory::host_pools::Pool::Upload, 16 << 20).expect("upload memory"));
                let now = uploads_settled();
                if before.0 > 0 && now.0 > before.0 {
                    return (now.1 - before.1) / (now.0 - before.0) as u64;
                }
                before = now;
            }
        };
        assert_eq!(next_heap(), HEAP, "while it loads");
        crate::diag::capture::world_drawn_for_test();
        for _ in 0..if small { 4 } else { 1 } {
            assert_eq!(next_heap(), if small { MOST } else { HEAP });
            let (_, _, _, free) = pools()[Kind::Upload as usize].held();
            assert!(free >= AHEAD_LOW, "{} MB free", free >> 20);
        }
    }

    #[test]
    fn a_kind_that_grew_twice_in_a_minute_keeps_two_spares() {
        assert_eq!(spares_of(0, 0, 100_000, 0, HEAP), 1);
        assert_eq!(spares_of(0, 90_000, 100_000, 0, HEAP), 1, "grew once");
        assert_eq!(spares_of(50_000, 90_000, 100_000, 0, HEAP), 2);
        assert_eq!(spares_of(10_000, 90_000, 100_000, 0, HEAP), 1, "the first growth over a minute ago");
        assert_eq!(spares_of(0, 0, 100_000, 2 * HEAP, HEAP), 2, "its use is past a heap");
    }

    #[test]
    fn near_the_budget_the_card_keeps_no_spare_but_after_a_growth() {
        assert_eq!(keep_spares(2, true, false), 0);
        assert_eq!(keep_spares(2, true, true), 1);
        assert_eq!(keep_spares(2, false, false), 2, "under the budget");
        assert_eq!(keep_spares(1, false, true), 1);
    }

    #[test]
    fn near_the_budget_from_90_percent_or_past_the_target() {
        const GB: u64 = 1 << 30;
        let target = |budget: u64| budget - (256 << 20);
        let near = |budget: u64, used: u64| near_of(used, budget, target(budget));
        assert!(!near(16 * GB, 16 * GB / 100 * 89));
        assert!(near(16 * GB, 16 * GB / 100 * 90));
        assert!(near(16 * GB, 17 * GB), "over the budget");
        let (budget, used) = (2 * GB, 2 * GB - (230 << 20));
        assert!(used < budget / 100 * 90);
        assert!(near(budget, used));
        assert!(!near_of(5, 0, 0), "no figures");
    }

    #[test]
    fn the_heaps_of_the_pc_s_tiles_count_among_those_the_game_waited_for() {
        for ahead in [true, false] {
            assert!(timed(Kind::PcTiles, ahead));
            for kind in [Kind::Card, Kind::Upload, Kind::ReadBack, Kind::Shared] {
                assert_eq!(timed(kind, ahead), ahead);
            }
            assert!(!timed(Kind::CardTilesFixed, ahead) && !timed(Kind::CardGeometryTiles, ahead));
        }
    }

    #[test]
    fn a_thing_is_said_once_per_period() {
        let last = AtomicU64::new(u64::MAX);
        assert!(due(&last, 10, 100));
        assert!(!due(&last, 50, 100));
        assert!(due(&last, 110, 100));
    }

    #[test]
    fn the_switches_are_on_unless_zero() {
        assert!(switch_on(None) && switch_on(Some("1")) && !switch_on(Some(" 0 ")));
    }
}
