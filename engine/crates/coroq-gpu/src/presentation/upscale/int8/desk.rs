// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU64};
use std::sync::{OnceLock, PoisonError, RwLock};
use std::thread::Thread;

use super::driver::{Driver, Launched, NVAPI_ERROR};
use super::order::{Orders, Place, Turn};
use super::pack::{MOST_GIVEN, TABLES};

const ROOM: usize = MOST_GIVEN / 8 + TABLES;
const NONE: u8 = u8::MAX;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Ours {
    pub(super) function: usize,
    pub(super) given: usize,
    pub(super) weights_at: usize,
    pub(super) weights: u64,
    pub(super) tables: [u64; TABLES],
    pub(super) block: Option<[u32; 3]>,
}

impl Ours {
    unsafe fn told(&self, theirs: *const u64, room: &mut [u64; ROOM]) -> u32 {
        let words = self.given / 8;
        unsafe { std::ptr::copy_nonoverlapping(theirs.cast::<u8>(), room.as_mut_ptr().cast::<u8>(), self.given) };
        room[self.weights_at / 8] = self.weights;
        room[words..words + TABLES].copy_from_slice(&self.tables);
        ((words + TABLES) * 8) as u32
    }
}

pub(super) type Ready = Vec<Vec<Option<Ours>>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub(super) ours: u64,
    pub(super) theirs: u64,
    pub(super) out_of_order: u64,
    pub(super) other_size: u64,
    pub(super) functions: usize,
    pub(super) refused: Option<i32>,
}

#[derive(Clone, Copy)]
struct Evaluation {
    turn: Turn,
    with: u8,
}

thread_local! {
    static EVALUATION: Cell<Evaluation> = const { Cell::new(Evaluation { turn: Turn::NONE, with: NONE }) };
}

const SHUT: u8 = 0;
const KNOCKED: u8 = 1;
const OPEN: u8 = 2;

#[derive(Default)]
struct Side {
    ready: OnceLock<(Ready, Thread)>,
    gate: AtomicU8,
    pictures: AtomicU64,
}

impl Side {
    fn knock(&self) -> bool {
        let Some((_, keeper)) = self.ready.get() else { return false };
        let open = self.gate.load(Acquire) == OPEN;
        if !open && self.gate.compare_exchange(SHUT, KNOCKED, Relaxed, Relaxed).is_ok() {
            keeper.unpark();
        }
        open
    }
}

pub(super) struct Desk {
    driver: Driver,
    orders: Orders,
    functions: RwLock<HashMap<usize, usize>>,
    sides: [Side; 2],
    choice: AtomicU8,
    counts: [AtomicU64; 4],
    stopped: AtomicBool,
    refused: AtomicI32,
}

const OURS: usize = 0;
const THEIRS: usize = 1;
const OUT_OF_ORDER: usize = 2;
const OTHER_SIZE: usize = 3;

impl Desk {
    pub(super) fn new(driver: Driver, orders: Orders) -> Desk {
        Desk {
            driver,
            orders,
            functions: RwLock::new(HashMap::new()),
            sides: Default::default(),
            choice: AtomicU8::new(NONE),
            counts: [const { AtomicU64::new(0) }; 4],
            stopped: AtomicBool::new(false),
            refused: AtomicI32::new(0),
        }
    }

    pub(super) fn driver(&self) -> &Driver {
        &self.driver
    }

    pub(super) fn choose(&self, performance: Option<bool>) {
        self.choice.store(performance.map_or(NONE, u8::from), Relaxed);
    }

    fn side(&self, performance: bool) -> &Side {
        &self.sides[usize::from(performance)]
    }

    pub(super) fn serve(&self, performance: bool, ready: Ready) {
        let _ = self.side(performance).ready.set((ready, std::thread::current()));
    }

    pub(super) fn wait_for_a_picture(&self, performance: bool) {
        while self.side(performance).gate.load(Relaxed) == SHUT {
            std::thread::park();
        }
    }

    pub(super) fn open(&self, performance: bool) {
        self.side(performance).gate.store(OPEN, Release);
    }

    pub(super) fn pictures(&self, performance: bool) -> u64 {
        self.side(performance).pictures.load(Relaxed)
    }

    pub(super) fn lighter(&self, performance: bool) -> Option<Vec<usize>> {
        let (ready, _) = self.side(performance).ready.get()?;
        Some(ready.iter().map(|network| network.iter().flatten().count()).collect())
    }

    pub(super) fn counts(&self) -> Counts {
        let [ours, theirs, out_of_order, other_size] = self.counts.each_ref().map(|count| count.load(Relaxed));
        let functions = self.functions.read().unwrap_or_else(PoisonError::into_inner).len();
        let refused = self.stopped.load(Relaxed).then(|| self.refused.load(Relaxed));
        Counts { ours, theirs, out_of_order, other_size, functions, refused }
    }

    fn count(&self, which: usize) {
        self.counts[which].fetch_add(1, Relaxed);
    }

    fn made(&self, function: usize, name: &CStr) {
        let known = self.orders.known(name);
        let mut functions = self.functions.write().unwrap_or_else(PoisonError::into_inner);
        match known {
            Some(name) => functions.insert(function, name),
            None => functions.remove(&function),
        };
    }

    pub(super) fn a_picture_begins(&self) -> u8 {
        let choice = self.choice.load(Relaxed);
        match self.sides.get(usize::from(choice)) {
            Some(side) if !self.stopped.load(Relaxed) && side.knock() => {
                side.pictures.fetch_add(1, Relaxed);
                choice
            }
            _ => NONE,
        }
    }

    fn passes(&self, with: u8) -> Option<&Ready> {
        if self.stopped.load(Relaxed) {
            return None;
        }
        self.sides.get(usize::from(with))?.ready.get().map(|(ready, _)| ready)
    }

    fn ours(&self, list: usize, asked: &Launched) -> Option<&Ours> {
        let name = *self.functions.read().unwrap_or_else(PoisonError::into_inner).get(&asked.function)?;
        let mut now = EVALUATION.get();
        now.turn = now.turn.after(&self.orders, list, name);
        if matches!(now.turn.at, Some(Place { launch: 0, .. })) {
            now.with = self.a_picture_begins();
        }
        EVALUATION.set(now);
        let Some(Place { network, launch }) = now.turn.at else {
            self.count(OUT_OF_ORDER);
            return None;
        };
        let ours = self.passes(now.with)?.get(network)?.get(launch)?.as_ref()?;
        if ours.given != asked.size as usize || asked.given.is_null() {
            self.count(OTHER_SIZE);
            return None;
        }
        Some(ours)
    }

    unsafe fn launch(&self, list: *mut c_void, kernels: *const Launched, count: u32) -> i32 {
        let theirs = || unsafe { (self.driver.launch)(list, kernels, count) };
        if count != 1 || kernels.is_null() {
            return theirs();
        }
        let asked = unsafe { kernels.read() };
        let Some(ours) = self.ours(list as usize, &asked) else {
            self.count(THEIRS);
            return theirs();
        };
        let mut room = [0u64; ROOM];
        let size = unsafe { ours.told(asked.given, &mut room) };
        let block = ours.block.unwrap_or(asked.block);
        let lighter = Launched { function: ours.function, block, given: room.as_ptr(), size, ..asked };
        let status = unsafe { (self.driver.launch)(list, &lighter, 1) };
        if status == 0 {
            self.count(OURS);
            return 0;
        }
        self.refused.store(status, Relaxed);
        self.stopped.store(true, Relaxed);
        self.count(THEIRS);
        theirs()
    }
}

static DESK: OnceLock<Desk> = OnceLock::new();

pub(super) fn open(desk: Desk) -> &'static Desk {
    DESK.get_or_init(|| desk)
}

pub(super) fn desk() -> Option<&'static Desk> {
    DESK.get()
}

pub(super) unsafe extern "C" fn make_function(
    device: *mut c_void,
    module: *mut c_void,
    name: *const c_char,
    function: *mut *mut c_void,
) -> i32 {
    let Some(desk) = desk() else { return NVAPI_ERROR };
    let status = unsafe { (desk.driver.make_function)(device, module, name, function) };
    if status == 0 && !name.is_null() && !function.is_null() {
        unsafe { desk.made(*function as usize, CStr::from_ptr(name)) };
    }
    status
}

pub(super) unsafe extern "C" fn launch(list: *mut c_void, kernels: *const Launched, count: u32) -> i32 {
    desk().map_or(NVAPI_ERROR, |desk| unsafe { desk.launch(list, kernels, count) })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const IN: usize = 10;
    const TUBE: usize = 11;
    const OUT: usize = 12;
    const APART: usize = 13;
    const IN_TWO: usize = 112;
    const GIVEN: [u64; 4] = [1, 2, 3, 4];

    thread_local! {
        static SEEN: RefCell<Vec<(usize, Vec<u64>)>> = const { RefCell::new(Vec::new()) };
        static REFUSED: Cell<usize> = const { Cell::new(0) };
    }

    unsafe extern "C" fn no_module(_: *mut c_void, _: *const c_void, _: u32, _: *mut *mut c_void) -> i32 {
        NVAPI_ERROR
    }

    unsafe extern "C" fn no_function(_: *mut c_void, _: *mut c_void, _: *const c_char, _: *mut *mut c_void) -> i32 {
        NVAPI_ERROR
    }

    unsafe extern "C" fn launched(_: *mut c_void, kernels: *const Launched, count: u32) -> i32 {
        for one in unsafe { std::slice::from_raw_parts(kernels, count as usize) } {
            let given = unsafe { std::slice::from_raw_parts(one.given, one.size as usize / 8) }.to_vec();
            let block = if one.function == IN_TWO { [32, 1, 2] } else { [64, 1, 1] };
            assert_eq!((one.grid, one.block, one.shared), ([5, 6, 7], block, 8), "the same shape, unless told");
            SEEN.with_borrow_mut(|seen| seen.push((one.function, given)));
        }
        if unsafe { (*kernels).function } == REFUSED.get() { -5 } else { 0 }
    }

    fn ours(function: usize) -> Option<Ours> {
        let block = (function == IN_TWO).then_some([32, 1, 2]);
        Some(Ours { function, given: 32, weights_at: 8, weights: 700 + function as u64, tables: [901, 902, 903], block })
    }

    fn at_rest() -> Desk {
        let driver = Driver { make_module: no_module, make_function: no_function, launch: launched };
        let desk = Desk::new(driver, Orders::of([vec![c"in", c"tube", c"tube", c"out"]]));
        for (function, name) in [(IN, c"in"), (TUBE, c"tube"), (OUT, c"out"), (APART, c"tube")] {
            desk.made(function, name);
        }
        desk.made(APART, c"an aside");
        desk
    }

    fn served(desk: &Desk) {
        desk.serve(false, vec![vec![None, ours(110), ours(111), ours(112)]]);
    }

    fn desk() -> Desk {
        let desk = at_rest();
        served(&desk);
        desk.open(false);
        desk
    }

    fn launch(desk: &Desk, functions: &[usize]) -> Vec<(usize, Vec<u64>)> {
        for &function in functions {
            let one = Launched { function, grid: [5, 6, 7], block: [64, 1, 1], shared: 8, given: GIVEN.as_ptr(), size: 32 };
            assert_eq!(unsafe { desk.launch(std::ptr::without_provenance_mut(1), &one, 1) }, 0);
        }
        SEEN.take()
    }

    fn functions(seen: &[(usize, Vec<u64>)]) -> Vec<usize> {
        seen.iter().map(|(function, _)| *function).collect()
    }

    #[test]
    fn each_pass_gets_its_lighter_kernel_with_its_weights_and_its_tables() {
        let desk = desk();
        let whole = [IN, APART, TUBE, TUBE, OUT];
        assert_eq!(functions(&launch(&desk, &whole)), whole, "nothing is chosen");
        desk.choose(Some(false));
        let seen = launch(&desk, &whole);
        assert_eq!(functions(&seen), [IN, APART, 110, 111, 112]);
        assert_eq!((&seen[0].1[..], &seen[1].1[..]), (&GIVEN[..], &GIVEN[..]), "NVIDIA's own are not touched");
        assert_eq!(seen[2].1, [1, 810, 3, 4, 901, 902, 903]);
        assert_eq!(seen[4].1, [1, 812, 3, 4, 901, 902, 903]);
        let counts = desk.counts();
        assert_eq!((counts.ours, counts.theirs, counts.functions), (3, 7, 3));
        desk.choose(Some(true));
        assert_eq!(functions(&launch(&desk, &whole)), whole, "the other ones are not ready");
    }

    #[test]
    fn the_first_picture_asks_for_the_lighter_ones_and_goes_to_nvidia() {
        let desk = at_rest();
        desk.choose(Some(false));
        let whole = [IN, TUBE, TUBE, OUT];
        std::thread::scope(|threads| {
            let keeper = threads.spawn(|| {
                served(&desk);
                desk.wait_for_a_picture(false);
                desk.pictures(false)
            });
            while desk.lighter(false).is_none() {
                std::thread::yield_now();
            }
            assert_eq!(functions(&launch(&desk, &whole)), whole);
            assert_eq!(keeper.join().expect("the keeper"), 0);
        });
        assert_eq!(functions(&launch(&desk, &[IN, TUBE])), [IN, TUBE]);
        desk.open(false);
        assert_eq!(functions(&launch(&desk, &[TUBE, OUT, IN, TUBE])), [TUBE, OUT, IN, 110], "a picture keeps what it began with");
        assert_eq!((desk.pictures(false), desk.pictures(true)), (1, 0));
    }

    #[test]
    fn a_choice_waits_for_the_next_evaluation_and_a_surprise_goes_to_nvidia() {
        let desk = desk();
        desk.choose(Some(false));
        assert_eq!(functions(&launch(&desk, &[IN, TUBE])), [IN, 110]);
        desk.choose(None);
        assert_eq!(functions(&launch(&desk, &[TUBE, OUT, IN, TUBE])), [111, 112, IN, TUBE]);
        desk.choose(Some(false));
        assert_eq!(functions(&launch(&desk, &[IN, OUT, TUBE, IN, TUBE])), [IN, OUT, TUBE, IN, 110]);
        assert_eq!(desk.counts().out_of_order, 2);
        let other = Launched { function: TUBE, grid: [5, 6, 7], block: [64, 1, 1], shared: 8, given: GIVEN.as_ptr(), size: 24 };
        assert_eq!(unsafe { desk.launch(std::ptr::without_provenance_mut(1), &other, 1) }, 0);
        assert_eq!((functions(&SEEN.take()), desk.counts().other_size), (vec![TUBE], 1));
        let two = [other, other];
        assert_eq!(unsafe { desk.launch(std::ptr::null_mut(), two.as_ptr(), 2) }, 0);
        assert_eq!(functions(&SEEN.take()), [TUBE, TUBE]);
    }

    #[test]
    fn a_refusal_of_the_driver_gives_everything_back_to_nvidia_at_once() {
        let desk = desk();
        desk.choose(Some(false));
        REFUSED.set(111);
        assert_eq!(functions(&launch(&desk, &[IN, TUBE, TUBE, OUT, IN, TUBE])), [IN, 110, 111, TUBE, OUT, IN, TUBE]);
        assert_eq!(desk.counts().refused, Some(-5));
        REFUSED.set(0);
    }

    #[test]
    fn a_function_made_where_another_was_is_known_by_its_new_name() {
        let desk = desk();
        desk.choose(Some(false));
        desk.made(TUBE, c"an aside");
        desk.made(20, c"tube");
        assert_eq!(functions(&launch(&desk, &[IN, TUBE, 20])), [IN, TUBE, 110]);
    }
}
