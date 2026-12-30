// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{
    ALLOCATOR, Allocator, coroq_d3d12ma_drop_ahead, coroq_d3d12ma_empty_wait, coroq_d3d12ma_make_ahead,
    coroq_d3d12ma_pool, coroq_d3d12ma_settle_empty,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    On,
    Report,
}

pub(crate) fn mode_of(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("0") => Mode::Off,
        Some(v) if v.eq_ignore_ascii_case("report") => Mode::Report,
        _ => Mode::On,
    }
}

pub(crate) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = mode_of(std::env::var("COROQ_TEXTURE_HEAP_AHEAD").ok().as_deref());
        tracing::info!(
            ?mode,
            "texture heaps made ahead: {} (COROQ_TEXTURE_HEAP_AHEAD: unset or 1 on, 0 off, report counts only): every \
             {} ms a thread of the layer's holds one heap ahead for each pool of the \
             streamed textures whose free space is under {} MB or what its pieces grew by in the last {} s, while the \
             card's budget, its physical room and the commit margin let the heaps grow; a placement with no room takes \
             it, and it goes back past the card's target or in the commit margin's emergency",
            match mode {
                Mode::Off => "off, every heap made on the placing thread",
                Mode::On => "on",
                Mode::Report => "counted only",
            },
            EVERY.as_millis(),
            LEAST_FREE >> 20,
            WINDOW.as_secs()
        );
        mode
    })
}

fn keeps_emptied() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = kept_of(std::env::var("COROQ_TEXTURE_HEAP_KEPT").ok().as_deref());
        tracing::info!(
            on,
            "texture heaps emptied: {} (COROQ_TEXTURE_HEAP_KEPT)",
            if on {
                "one for each pool of the streamed textures is held for 10 s as its heap ahead, for the next placement \
                 with no room; it goes back at once past the card's target, once a heap was held at the card's cap or \
                 in the commit margin's emergency, the others at once, and none on a thread that places or releases \
                 textures"
            } else {
                "each goes back at the next release in its pool, on the releasing thread"
            }
        );
        on
    })
}

fn kept_of(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) const EVERY: Duration = Duration::from_millis(50);
pub(crate) const LEAST_FREE: u64 = 48 << 20;
pub(crate) const WINDOW: Duration = Duration::from_secs(2);
pub(crate) const POOLS: [usize; 4] = [0, 2, 3, 4];
const KEPT_FOR: Duration = Duration::from_secs(10);

fn needed(free: u64, grew: u64, placed: bool) -> bool {
    placed || free < LEAST_FREE.max(grew)
}

#[derive(Default)]
pub(crate) struct Window {
    samples: VecDeque<(Duration, u64, u64)>,
}

impl Window {
    pub(crate) fn push(&mut self, at: Duration, taken: u64, placed: u64) -> (u64, bool) {
        while self
            .samples
            .front()
            .is_some_and(|s| at.saturating_sub(s.0) > WINDOW)
        {
            self.samples.pop_front();
        }
        self.samples.push_back((at, taken, placed));
        let first = self.samples.front().copied().unwrap_or((at, taken, placed));
        (taken.saturating_sub(first.1), placed > first.2)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pool {
    pub(crate) block: u64,
    pub(crate) held: u64,
    pub(crate) taken: u64,
    pub(crate) ahead: bool,
}

impl Pool {
    pub(crate) fn free(&self) -> u64 {
        self.held
            .saturating_sub(self.taken)
            .saturating_sub(if self.ahead { self.block } else { 0 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Did {
    Nothing,
    Counted,
    Refused,
    Made(bool),
    NotMade,
    Dropped,
    Unused,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub(crate) mode: Mode,
    pub(crate) pool: Pool,
    pub(crate) grew: u64,
    pub(crate) placed: bool,
    pub(crate) pressed: bool,
    pub(crate) unused: bool,
}

pub(crate) fn look<H>(
    seen: Seen,
    room: impl FnOnce(u64) -> Option<H>,
    make: impl FnOnce() -> Option<bool>,
    give_back: impl FnOnce() -> bool,
) -> Did {
    let Seen {
        mode,
        pool,
        grew,
        placed,
        pressed,
        unused,
    } = seen;
    if mode == Mode::Off || pool.block == 0 {
        return Did::Nothing;
    }
    if pressed {
        return if pool.ahead && give_back() {
            Did::Dropped
        } else {
            Did::Nothing
        };
    }
    if pool.ahead {
        return if unused && give_back() {
            Did::Unused
        } else {
            Did::Nothing
        };
    }
    if !needed(pool.free(), grew, placed) {
        return Did::Nothing;
    }
    if mode == Mode::Report {
        return Did::Counted;
    }
    let Some(hold) = room(pool.block) else {
        return Did::Refused;
    };
    let made = make();
    std::mem::drop(hold);
    made.map_or(Did::NotMade, Did::Made)
}

const MADE: usize = 0;
const MADE_SPARE: usize = 1;
const REFUSED: usize = 2;
const COUNTED: usize = 3;
const TAKEN: usize = 4;
const DROPPED: usize = 5;
const PLACED: usize = 6;
const PLACED_SLOW: usize = 7;
const OWN: usize = 8;
const KEPT: usize = 9;
const UNUSED: usize = 10;
const GONE: usize = 11;
const COUNTS: usize = 12;
static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
static TOTAL: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
static LONGEST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static PLACED_BY_POOL: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn add(what: usize, n: u64) {
    COUNT[what].fetch_add(n, Relaxed);
    TOTAL[what].fetch_add(n, Relaxed);
}

pub(super) fn made_placing(pool: usize, took: Duration, own: bool) {
    let us = took.as_micros() as u64;
    if own {
        add(OWN, 1);
    } else {
        add(PLACED, 1);
        if let Some(c) = PLACED_BY_POOL.get(pool) {
            c.fetch_add(1, Relaxed);
        }
    }
    if took > SLOW {
        add(PLACED_SLOW, 1);
    }
    LONGEST[1].fetch_max(us, Relaxed);
}

pub(super) fn taken(_pool: usize) {
    add(TAKEN, 1);
}

const SLOW: Duration = Duration::from_millis(20);

fn figures(allocator: &Allocator, at: usize) -> Pool {
    let (mut block, mut held, mut taken, mut ahead) = (0u64, 0u64, 0u64, 0i32);
    unsafe {
        coroq_d3d12ma_pool(
            allocator.0,
            at as i32,
            &mut block,
            &mut held,
            &mut taken,
            &mut ahead,
        )
    };
    Pool {
        block,
        held,
        taken,
        ahead: ahead != 0,
    }
}

fn make(allocator: &Allocator, at: usize) -> Option<bool> {
    let mut made = 0i32;
    let start = Instant::now();
    let hr = unsafe { coroq_d3d12ma_make_ahead(allocator.0, at as i32, &mut made) };
    LONGEST[0].fetch_max(start.elapsed().as_micros() as u64, Relaxed);
    (hr.is_ok() && hr.0 == 0).then_some(made != 0)
}

fn given_back<R>(give: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let r = give();
    LONGEST[2].fetch_max(start.elapsed().as_micros() as u64, Relaxed);
    r
}

fn drop_ahead(allocator: &Allocator, at: usize) -> bool {
    given_back(|| unsafe { coroq_d3d12ma_drop_ahead(allocator.0, at as i32) != 0 })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Card {
    Roomy,
    Asked,
    Pressed,
}

struct Keeper<'a> {
    allocator: &'a Allocator,
    mode: Mode,
    keeps: bool,
    history: [Window; 5],
    emptied: [Option<Duration>; 5],
}

impl<'a> Keeper<'a> {
    fn new(allocator: &'a Allocator, mode: Mode, keeps: bool) -> Self {
        for at in POOLS {
            unsafe { coroq_d3d12ma_empty_wait(allocator.0, at as i32, i32::from(keeps)) };
        }
        Self {
            allocator,
            mode,
            keeps,
            history: Default::default(),
            emptied: [None; 5],
        }
    }

    fn settle<H>(&mut self, at: usize, now: Duration, card: Card, room: impl Fn(u64) -> Option<H>) -> Pool {
        let pool = figures(self.allocator, at);
        if !self.keeps || pool.block == 0 || pool.free() < pool.block {
            return pool;
        }
        let keep = card != Card::Pressed && !pool.ahead;
        let most = if card == Card::Roomy && room(pool.block).is_some() { 1 } else { u32::MAX };
        let mut kept = 0i32;
        let gone = given_back(|| unsafe {
            coroq_d3d12ma_settle_empty(self.allocator.0, at as i32, i32::from(keep), most, &mut kept)
        });
        add(GONE, u64::from(gone));
        if kept != 0 {
            add(KEPT, 1);
            self.emptied[at] = Some(now);
        }
        figures(self.allocator, at)
    }

    fn pass<H>(&mut self, now: Duration, card: Card, room: impl Fn(u64) -> Option<H>) {
        for at in POOLS {
            let pool = self.settle(at, now, card, &room);
            let (grew, placed) = self.history[at].push(
                now,
                pool.taken,
                PLACED_BY_POOL[at].load(Relaxed),
            );
            if !pool.ahead || needed(pool.free(), grew, placed) {
                self.emptied[at] = None;
            }
            match look(
                Seen {
                    mode: self.mode,
                    pool,
                    grew,
                    placed,
                    pressed: card == Card::Pressed,
                    unused: self.emptied[at]
                        .is_some_and(|since| card == Card::Asked || now.saturating_sub(since) >= KEPT_FOR),
                },
                &room,
                || make(self.allocator, at),
                || drop_ahead(self.allocator, at),
            ) {
                Did::Nothing | Did::NotMade => {}
                Did::Counted => add(COUNTED, 1),
                Did::Refused => add(REFUSED, 1),
                Did::Made(true) => add(MADE, 1),
                Did::Made(false) => add(MADE_SPARE, 1),
                Did::Dropped => add(DROPPED, 1),
                Did::Unused => add(UNUSED, 1),
            }
        }
    }
}

pub(super) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    let mode = mode();
    if mode == Mode::Off {
        return;
    }
    STARTED.get_or_init(|| {
        let made = std::thread::Builder::new().name("coroq-heap-ahead".to_owned()).spawn(move || {
            crate::platform::ahead_pace::keep("texture heaps", "COROQ_HEAP_AHEAD_PACE");
            run(mode);
        });
        if let Err(e) = made {
            tracing::warn!(error = %e, "texture heaps made ahead: no thread, every heap made on the placing thread");
        }
    });
}

fn run(mode: Mode) {
    let start = Instant::now();
    let mut said = Instant::now();
    let mut keeper = None;
    let mut holds = 0;
    loop {
        std::thread::sleep(EVERY);
        let Some(allocator) = ALLOCATOR.get() else { continue };
        let held = std::mem::replace(&mut holds, crate::memory::card_budget::holds_at_gate());
        let card = if crate::memory::card_budget::ahead_pressed() {
            Card::Pressed
        } else if holds != held {
            Card::Asked
        } else {
            Card::Roomy
        };
        keeper
            .get_or_insert_with(|| Keeper::new(allocator, mode, mode == Mode::On && keeps_emptied()))
            .pass(start.elapsed(), card, crate::memory::card_budget::ahead_hold);
        if said.elapsed() >= LINE_EVERY {
            said = Instant::now();
            say(mode);
        }
    }
}

const LINE_EVERY: Duration = Duration::from_secs(10);

fn say(mode: Mode) {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let longest = [0, 1, 2].map(|i| LONGEST[i].swap(0, Relaxed));
    if c.iter().all(|&n| n == 0) {
        return;
    }
    tracing::info!("{}", line_of(mode, &c, longest));
}

fn line_of(mode: Mode, c: &[u64; COUNTS], [ahead_us, placed_us, back_us]: [u64; 3]) -> String {
    let ms = |us: u64| format!("{}.{}", us / 1000, us % 1000 / 100);
    format!(
        "texture heaps made ahead (COROQ_TEXTURE_HEAP_AHEAD {}), the last {} s: {} new heaps made ahead on the layer's \
         thread and {} spares held (the longest {} ms), {} refused by the card's budget or the commit margin, {} \
         wanted and counted only, {} taken by a placement, {} given back under pressure; made by a placement on its \
         own thread: {} heaps of the pools and {} heaps of a texture's own, {} of them over {} ms, the longest {} ms; \
         emptied heaps: {} held for the next placement, {} given back after {} s without one, {} given back at once; \
         the longest give-back on the layer's thread {} ms",
        match mode {
            Mode::Off => "off",
            Mode::On => "on",
            Mode::Report => "report",
        },
        LINE_EVERY.as_secs(),
        c[MADE],
        c[MADE_SPARE],
        ms(ahead_us),
        c[REFUSED],
        c[COUNTED],
        c[TAKEN],
        c[DROPPED],
        c[PLACED],
        c[OWN],
        c[PLACED_SLOW],
        SLOW.as_millis(),
        ms(placed_us),
        c[KEPT],
        c[UNUSED],
        KEPT_FOR.as_secs(),
        c[GONE],
        ms(back_us),
    )
}

pub(crate) fn line() -> String {
    let [made, kept, taken, placed, slow] =
        [MADE, KEPT, TAKEN, PLACED, PLACED_SLOW].map(|what| TOTAL[what].load(Relaxed));
    format!(
        "; texture heaps made ahead {}: since the start {made} made ahead and {kept} emptied ones held, {taken} taken by \
         a placement, {placed} made by a placement on its own thread ({slow} over {} ms)",
        match mode() {
            Mode::Off => "off",
            Mode::On => "on",
            Mode::Report => "counted only",
        },
        SLOW.as_millis()
    )
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::core::{HRESULT, Interface};

    use super::super::refused::{Free, free_in};
    use super::super::{
        BLOCK, HOW_AHEAD, HOW_MADE, coroq_d3d12ma_create, coroq_d3d12ma_heap_maker, coroq_d3d12ma_on_create,
        coroq_d3d12ma_texture,
    };
    use super::*;

    struct Rig {
        allocator: Allocator,
        device: crate::host::SoftwareDevice,
    }

    impl Rig {
        fn new() -> Self {
            unsafe {
                let device = crate::host::software_device();
                let mut heaps = std::ptr::null_mut();
                let blocks = [BLOCK, BLOCK, BLOCK, 0, 0];
                coroq_d3d12ma_create(device.as_raw(), device.adapter.as_raw(), blocks.as_ptr(), 0, None, &mut heaps)
                    .ok()
                    .expect("allocator");
                Self { allocator: Allocator(heaps), device }
            }
        }

        fn quarter(&self) -> (ID3D12Resource, u32) {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: 2048,
                Height: 2048,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            let (mut bytes, mut how, mut saved) = (0u64, 0u32, 0u64);
            let (mut texture, mut heap) = (std::ptr::null_mut(), std::ptr::null_mut());
            unsafe {
                coroq_d3d12ma_texture(
                    self.allocator.0,
                    self.device.as_raw(),
                    &desc,
                    D3D12_RESOURCE_STATE_COMMON.0,
                    1,
                    &mut texture,
                    &mut bytes,
                    &mut how,
                    &mut saved,
                    &mut heap,
                )
                .ok()
                .expect("placed texture");
                assert_eq!(bytes, BLOCK / 4);
                (ID3D12Resource::from_raw(texture), how & (HOW_MADE | HOW_AHEAD))
            }
        }

        fn quarters(&self, n: usize) -> (Vec<ID3D12Resource>, Vec<u32>) {
            (0..n).map(|_| self.quarter()).unzip()
        }

        fn heaps(&self) -> (u64, bool) {
            let pool = figures(&self.allocator, 0);
            (pool.held / pool.block, pool.ahead)
        }
    }

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn room(_: u64) -> Option<()> {
        Some(())
    }

    fn full(_: u64) -> Option<()> {
        None
    }

    #[test]
    fn the_free_room_of_a_pool_is_what_its_pieces_and_its_spare_heap_leave() {
        let rig = Rig::new();
        assert_eq!([0, 3, 4, 9].map(|at| free_in(&rig.allocator, at)), [Free::Bytes(0), Free::NoPool, Free::NoPool, Free::NoPool]);
        let (all, _) = rig.quarters(5);
        assert_eq!(free_in(&rig.allocator, 0), Free::Bytes(3 * (BLOCK / 4)));
        assert_eq!(make(&rig.allocator, 0), Some(true));
        assert_eq!(free_in(&rig.allocator, 0), Free::Bytes(3 * (BLOCK / 4) + BLOCK), "a spare heap is room");
        drop(all);
    }

    #[test]
    fn a_pool_whose_heap_is_being_made_is_busy_and_never_waited_for() {
        static HEAPS: std::sync::atomic::AtomicPtr<std::ffi::c_void> =
            std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
        static BUSY: AtomicU64 = AtomicU64::new(0);
        extern "C" fn made(_: u32, _: u64) {
            let heaps = HEAPS.load(Relaxed);
            if !heaps.is_null() && free_in(&Allocator(heaps), 0) == Free::Busy {
                BUSY.fetch_add(1, Relaxed);
            }
        }
        let rig = Rig::new();
        HEAPS.store(rig.allocator.0, Relaxed);
        unsafe { coroq_d3d12ma_on_create(Some(made)) };
        let (all, _) = rig.quarters(1);
        unsafe { coroq_d3d12ma_on_create(None) };
        HEAPS.store(std::ptr::null_mut(), Relaxed);
        assert!(BUSY.load(Relaxed) >= 1);
        assert_eq!(free_in(&rig.allocator, 0), Free::Bytes(3 * (BLOCK / 4)));
        drop(all);
    }

    #[test]
    fn the_allocator_places_in_the_heaps_it_is_given_and_makes_those_it_is_not() {
        use std::ffi::c_void;
        use windows::Win32::Foundation::{E_NOTIMPL, S_OK};
        static GIVEN: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
        static FOR: AtomicU64 = AtomicU64::new(0);
        extern "C" fn give(device: *mut c_void, desc: *const D3D12_HEAP_DESC, heap: *mut *mut c_void) -> HRESULT {
            if FOR.load(Relaxed) != device as u64 {
                return E_NOTIMPL;
            }
            unsafe {
                let mut made: Option<ID3D12Heap> = None;
                let device = ID3D12Device::from_raw_borrowed(&device).expect("a device");
                device.CreateHeap(desc, &mut made).expect("a heap");
                let made = made.expect("a heap").into_raw();
                GIVEN.lock().unwrap().push(made as usize);
                heap.write(made);
            }
            S_OK
        }
        let rig = Rig::new();
        unsafe { coroq_d3d12ma_heap_maker(Some(give)) };
        let (first, made) = rig.quarters(1);
        assert_eq!((made, rig.heaps(), GIVEN.lock().unwrap().len()), (vec![HOW_MADE], (1, false), 0), "refused: its own");
        FOR.store(rig.device.as_raw() as u64, Relaxed);
        assert_eq!(make(&rig.allocator, 0), Some(true));
        assert_eq!((rig.heaps(), GIVEN.lock().unwrap().len()), ((2, true), 1));
        let (rest, made) = rig.quarters(4);
        assert_eq!((made, rig.heaps()), (vec![0, 0, 0, HOW_AHEAD], (2, false)));
        unsafe { coroq_d3d12ma_heap_maker(None) };
        drop((first, rest));
    }

    #[test]
    fn an_emptied_heap_serves_the_next_placement_and_goes_after_ten_seconds_without_one() {
        let rig = Rig::new();
        let mut keeper = Keeper::new(&rig.allocator, Mode::On, true);
        let (mut first, made) = rig.quarters(4);
        assert_eq!(made, [HOW_MADE, 0, 0, 0]);
        let (second, made) = rig.quarters(1);
        assert_eq!((made, rig.heaps()), (vec![HOW_MADE], (2, false)));
        drop(second);
        first.truncate(1);
        assert_eq!(rig.heaps(), (2, false));
        keeper.pass(at(0), Card::Roomy, full);
        assert_eq!(rig.heaps(), (2, true));

        let (again, made) = rig.quarters(4);
        assert_eq!((made, rig.heaps()), (vec![0, 0, 0, HOW_AHEAD], (2, false)));
        drop(again);
        for ms in [9_000, 9_050, 12_000, 18_950] {
            keeper.pass(at(ms), Card::Roomy, full);
            assert_eq!(rig.heaps(), (2, true));
        }
        keeper.pass(at(19_000), Card::Roomy, full);
        assert_eq!(rig.heaps(), (1, false));
        assert_eq!(rig.quarters(4).1, [0, 0, 0, HOW_MADE]);
    }

    #[test]
    fn emptied_heaps_go_one_at_a_time_with_room_and_all_at_once_without() {
        let rig = Rig::new();
        let mut keeper = Keeper::new(&rig.allocator, Mode::On, true);
        let (mut all, _) = rig.quarters(25);
        all.truncate(1);
        assert_eq!(rig.heaps(), (7, false));
        for (ms, left) in [(0, 6), (50, 5)] {
            keeper.pass(at(ms), Card::Roomy, room);
            assert_eq!(rig.heaps(), (left, true));
        }
        keeper.pass(at(100), Card::Roomy, full);
        assert_eq!(rig.heaps(), (2, true));
        keeper.pass(at(150), Card::Asked, full);
        assert_eq!(rig.heaps(), (1, false));
        drop(rig.quarters(8));
        keeper.pass(at(200), Card::Pressed, full);
        assert_eq!(rig.heaps(), (1, false));
    }

    #[test]
    fn a_heap_the_pool_has_come_to_need_goes_back_only_on_a_short_card() {
        let rig = Rig::new();
        let mut keeper = Keeper::new(&rig.allocator, Mode::On, true);
        let (mut all, _) = rig.quarters(5);
        all.truncate(1);
        keeper.pass(at(0), Card::Roomy, full);
        assert_eq!(rig.heaps(), (2, true));
        let (more, _) = rig.quarters(1);
        for (ms, card) in [(5_000, Card::Roomy), (10_000, Card::Roomy), (60_000, Card::Asked)] {
            keeper.pass(at(ms), card, full);
            assert_eq!(rig.heaps(), (2, true));
        }
        drop(more);
        keeper.pass(at(61_000), Card::Pressed, full);
        assert_eq!(rig.heaps(), (1, false));
    }

    #[test]
    fn turned_off_an_emptied_heap_goes_at_the_next_release_as_before() {
        let rig = Rig::new();
        let mut keeper = Keeper::new(&rig.allocator, Mode::On, false);
        let (mut all, _) = rig.quarters(5);
        all.truncate(4);
        keeper.pass(at(0), Card::Roomy, full);
        assert_eq!(rig.heaps(), (2, false));
        all.truncate(3);
        assert_eq!(rig.heaps(), (1, false));
        assert!(kept_of(None) && kept_of(Some("1")) && !kept_of(Some(" 0 ")));
    }
}
