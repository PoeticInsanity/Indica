// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::hash::{DefaultHasher, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Acquire, Ordering::Release};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use super::super::title_has;
use super::beat::{Step, Why};
use super::title::Title;

const VIEW: usize = 0x1F9_1490;
const BLEND: usize = 0x2E6_9A50;
const TRAILS: usize = 0x5_A760;
const WAVES: usize = 0xAA_2D40;
const CALLS: [(usize, [u8; 5]); 4] = [
    (0x262_2217, [0xE8, 0x74, 0xF2, 0x96, 0xFF]),
    (0x2E7_97CE, [0xE8, 0x7D, 0x02, 0xFF, 0xFF]),
    (0xAA_2B56, [0xE8, 0x05, 0x7C, 0x5B, 0xFF]),
    (0xAA_2A9A, [0xE8, 0xA1, 0x02, 0x00, 0x00]),
];
const KNOWN: [(usize, &[u8]); 8] = [
    (VIEW, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE]),
    (BLEND, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x80, 0x08, 0x00, 0x00]),
    (TRAILS, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30]),
    (WAVES, &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28]),
    (CALLS[0].0, &CALLS[0].1),
    (CALLS[1].0, &CALLS[1].1),
    (CALLS[2].0, &CALLS[2].1),
    (CALLS[3].0, &CALLS[3].1),
];

const COARSE: usize = 0;
const GRIDS: [usize; 2] = [0xA4D_C080, 0xA6F_C7E0];
const CLOCK_MS: usize = 0xABB_EF40;
const SECONDS: usize = CLOCK_MS + 0xC;
const STEP_S: f32 = 1.0 / 30.0;

const SIDE: usize = 0x76A_AACC;
const CENTRES: usize = 0x76B_8A10;
const CENTRES_OF_THE_NEXT: usize = 0x1E0;
const CENTRES_CLOCK_MS: usize = 0x20;
const HELD_WITHIN_M: f32 = 3.0;

type Centres = [[f32; 2]; 4];

fn centres([coarse, fine]: [[f32; 2]; 2]) -> Centres {
    [coarse, coarse, coarse, fine]
}

const STATES: usize = 0x70;
const SET_UP: [usize; 2] = [0x34, 0x2_D1C0];
const MOVED: [usize; 2] = [0x2_D2B0, 0x2_D2B8];
const LEFT: usize = 0x2_D2C8;
const TURN: usize = 0x2_D2E4;

const PLANES: usize = 0x9_D318;
const STIRRED: usize = 0x9_D320;
const STIRRED_BY_SCRIPTS: usize = 0x92D_B3B0;
const BODIES: usize = 0x2_D2F4;
const BODIES_OF_THE_NEXT: usize = 0x3_8010;
const BODIES_TURN: usize = 0x9_D310;
const NO_BODIES: usize = 0x7C8_226A;
const HULLS: usize = 0x7EC_81EC;

struct List {
    count: usize,
    first: usize,
    each: usize,
}

const A_PLANE: List = List { count: 4, first: 8, each: 0x18 };
const A_STIRRED: List = List { count: 4, first: 0x10, each: 0x20 };
const A_STIRRED_BY_SCRIPTS: List = List { count: 0x20, first: 0x30, each: 0x20 };
const MOST_OF_A_LIST: usize = 0x100;

impl List {
    unsafe fn adds(&self, list: usize, to: &mut DefaultHasher) {
        let count = if list == 0 { 0 } else { unsafe { ((list + self.count) as *const i32).read_unaligned() } };
        let count = usize::try_from(count).unwrap_or(0).min(MOST_OF_A_LIST);
        to.write_usize(count);
        if count > 0 {
            to.write(unsafe { std::slice::from_raw_parts((list + self.first) as *const u8, count * self.each) });
        }
    }
}

unsafe fn what_feeds_it(title: Title, grid: usize) -> u64 {
    let mut all = DefaultHasher::new();
    unsafe {
        A_PLANE.adds(title.read(grid + PLANES), &mut all);
        let stirred = title.read::<usize>(grid + STIRRED);
        A_STIRRED.adds(stirred, &mut all);
        A_STIRRED_BY_SCRIPTS.adds(if stirred == 0 { 0 } else { title.read(STIRRED_BY_SCRIPTS) }, &mut all);
    }
    all.finish()
}

unsafe fn what_moves_in_it(title: Title, grid: usize) -> [i32; 2] {
    if unsafe { title.read::<u8>(NO_BODIES) } & 1 == 1 {
        return [0; 2];
    }
    let of_this_picture = 1 - (unsafe { title.read::<u32>(grid + BODIES_TURN) } as usize & 1);
    unsafe { [title.read(grid + BODIES + BODIES_OF_THE_NEXT * of_this_picture), title.read(HULLS)] }
}

unsafe fn a_step_begins(title: Title, grid: usize, seconds: f32) -> bool {
    unsafe { title.read::<f32>(grid + LEFT) + seconds.min(STEP_S) >= STEP_S }
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static CALM: AtomicBool = AtomicBool::new(true);
static WATER: Mutex<Water> = Mutex::new(Water::new());

#[derive(Clone, Copy, PartialEq)]
struct Made {
    states: [usize; 2],
    turn: u32,
    moved: [f32; 2],
    edges: u32,
    fed_by: u64,
    moving: [i32; 2],
}

impl Made {
    unsafe fn now(title: Title, grid: usize, edges: u32) -> Made {
        unsafe {
            let (states, turn) = (title.read(grid + STATES), title.read::<u32>(grid + TURN));
            let last_step = 4 * (1 - (turn as usize & 1));
            let moved = MOVED.map(|field| title.read(grid + field + last_step));
            let (fed_by, moving) = (what_feeds_it(title, grid), what_moves_in_it(title, grid));
            Made { states, turn, moved, edges, fed_by, moving }
        }
    }

    unsafe fn is_the_step_of(&self, title: Title, grid: usize) -> bool {
        unsafe { self.states == title.read::<[usize; 2]>(grid + STATES) && self.turn == title.read::<u32>(grid + TURN) }
    }

    fn is_where(&self, now: &Made) -> bool {
        (self.states, self.turn, self.moved) == (now.states, now.turn, now.moved)
    }

    fn holds_all_of(&self, now: &Made) -> bool {
        let nothing_new_moves = self.moving.iter().zip(now.moving).all(|(made, now)| *made >= now);
        nothing_new_moves && Made { moving: self.moving, ..*now } == *self
    }
}

#[derive(Clone, Copy)]
struct Grid {
    made: Option<Made>,
    centre: [f32; 2],
    trails_are_in_place: bool,
    rests: bool,
}

const A_GRID: Grid = Grid { made: None, centre: [0.0; 2], trails_are_in_place: false, rests: false };

struct Water {
    grids: [Grid; GRIDS.len()],
    coarse_runs: u32,
    viewed: Option<Instant>,
    told: Option<Step>,
}

impl Water {
    const fn new() -> Water {
        Water { grids: [A_GRID; GRIDS.len()], coarse_runs: 0, viewed: None, told: None }
    }

    unsafe fn seconds_of_this_picture(&mut self, title: Title, centres: usize, now: Instant) -> f32 {
        let passed = self.viewed.replace(now).map_or(STEP_S, |last| now.saturating_duration_since(last).as_secs_f32());
        let clock_is_late = unsafe { title.read::<u32>(CLOCK_MS) == title.read::<u32>(centres + CENTRES_CLOCK_MS) };
        if clock_is_late { passed } else { unsafe { title.read(SECONDS) } }
    }

    unsafe fn stays_where_the_step_began(&mut self, title: Title, may_rest: bool, now: Instant) {
        let at = CENTRES + CENTRES_OF_THE_NEXT * (1 - (unsafe { title.read::<u32>(SIDE) } as usize & 1));
        let seconds = unsafe { self.seconds_of_this_picture(title, at, now) };
        let [.., coarse, fine] = unsafe { title.read::<Centres>(at) };
        for ((grid, rva), asked) in self.grids.iter_mut().zip(GRIDS).zip([coarse, fine]) {
            let near = grid.centre.iter().zip(asked).all(|(held, asked)| (held - asked).abs() <= HELD_WITHIN_M);
            let same_step = grid.made.is_some_and(|made| unsafe { made.is_the_step_of(title, rva) });
            if !(may_rest && near && same_step) || unsafe { a_step_begins(title, rva, seconds) } {
                grid.centre = asked;
            }
        }
        let held = self.grids.map(|grid| grid.centre);
        if held != [coarse, fine] {
            unsafe { title.write(at, centres(held)) };
        }
    }

    unsafe fn leaves_the_blend(&mut self, title: Title, may_rest: bool) -> bool {
        let made = &mut self.grids[COARSE].made;
        let same_step = made.is_some_and(|made| unsafe { made.is_the_step_of(title, GRIDS[COARSE]) });
        let leaves = may_rest && same_step && !unsafe { a_step_begins(title, GRIDS[COARSE], title.read(SECONDS)) };
        if !leaves {
            *made = None;
        }
        leaves
    }

    unsafe fn chooses(&mut self, title: Title, which: usize, on: bool, calm: bool) -> Step {
        let now = unsafe { Made::now(title, GRIDS[which], if which == COARSE { 0 } else { self.coarse_runs }) };
        let set_up = SET_UP.iter().any(|field| unsafe { title.read::<u8>(GRIDS[which] + field) } != 0);
        let grid = &mut self.grids[which];
        grid.trails_are_in_place = on && !calm && !set_up && grid.made.is_some_and(|made| made.is_where(&now));
        let step = match grid.made {
            _ if !on => Step::Run(Why::Off),
            _ if calm => Step::Run(Why::Calm),
            Some(made) if grid.trails_are_in_place && made.holds_all_of(&now) => Step::Rest,
            Some(made) if made.turn == now.turn => Step::Run(Why::Wanted),
            _ => Step::Run(Why::Due),
        };
        grid.rests = step == Step::Rest;
        if step != Step::Rest {
            grid.made = Some(now);
            self.coarse_runs = self.coarse_runs.wrapping_add(u32::from(which == COARSE));
        }
        if !matches!(self.told, Some(Step::Run(_))) {
            self.told = Some(step);
        }
        step
    }
}

fn water() -> MutexGuard<'static, Water> {
    WATER.lock().unwrap_or_else(|e| e.into_inner())
}

fn on() -> bool {
    super::on() >> super::WATER & 1 == 1
}

fn which(title: Title, grid: usize) -> Option<usize> {
    GRIDS.iter().position(|rva| title.0 + rva == grid)
}

extern "system" fn view(windows: usize) -> usize {
    let title = Title(BASE.load(Acquire));
    let may_rest = on() && !CALM.load(Acquire);
    unsafe { water().stays_where_the_step_began(title, may_rest, Instant::now()) };
    let original: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(title.0 + VIEW) };
    original(windows)
}

extern "system" fn blend() {
    let title = Title(BASE.load(Acquire));
    let may_rest = on() && !CALM.load(Acquire);
    let left = unsafe { water().leaves_the_blend(title, may_rest) };
    if !left {
        let original: extern "system" fn() = unsafe { std::mem::transmute(title.0 + BLEND) };
        original();
    }
}

extern "system" fn trails(grid: usize, context: usize, read: usize, written: usize, width: u32, height: u32) {
    let title = Title(BASE.load(Acquire));
    let (on, calm) = (on(), CALM.load(Acquire));
    let in_place = which(title, grid).is_some_and(|which| {
        let mut water = water();
        unsafe { water.chooses(title, which, on, calm) };
        water.grids[which].trails_are_in_place
    });
    if !in_place {
        let original: extern "system" fn(usize, usize, usize, usize, u32, u32) =
            unsafe { std::mem::transmute(title.0 + TRAILS) };
        original(grid, context, read, written, width, height);
    }
}

extern "system" fn waves(grid: usize, context: usize, emptied: u32, seconds: *mut f32) {
    let title = Title(BASE.load(Acquire));
    let rests = which(title, grid).is_some_and(|which| std::mem::take(&mut water().grids[which].rests));
    if !rests {
        let original: extern "system" fn(usize, usize, u32, *mut f32) = unsafe { std::mem::transmute(title.0 + WAVES) };
        original(grid, context, emptied, seconds);
    }
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    BASE.store(base, Release);
    let hooks = [view as *const (), blend as *const (), trails as *const (), waves as *const ()];
    for ((rva, bytes), hook) in CALLS.iter().zip(hooks) {
        unsafe { coroq_loader::call_site(base + rva, bytes, hook as usize) }.map_err(|e| format!("title+{rva:#x}: {e}"))?;
    }
    Ok(())
}

pub(super) fn told(calm: bool) -> Option<Step> {
    CALM.store(calm, Release);
    water().told.take()
}

#[cfg(test)]
pub(super) mod for_test {
    use super::super::super::title_image::{with_pages, write};
    use super::super::far_sun::for_test::calls;
    use super::*;

    pub(in super::super) const PAGES: [std::ops::Range<usize>; 20] = [
        0x5_A000..0x5_B000,
        0xAA_2000..0xAA_3000,
        0x1F9_1000..0x1F9_2000,
        0x262_2000..0x262_3000,
        0x2E6_9000..0x2E6_A000,
        0x2E7_9000..0x2E7_A000,
        0x76A_A000..0x76A_B000,
        0x76B_8000..0x76B_9000,
        0x7C8_2000..0x7C8_3000,
        0x7EC_8000..0x7EC_9000,
        0x92D_B000..0x92D_C000,
        0xA4D_C000..0xA4D_D000,
        0xA50_9000..0xA50_A000,
        0xA54_1000..0xA54_2000,
        0xA57_9000..0xA57_A000,
        0xA6F_C000..0xA6F_D000,
        0xA72_9000..0xA72_A000,
        0xA76_1000..0xA76_2000,
        0xA79_9000..0xA79_A000,
        0xABB_E000..0xABB_F000,
    ];
    const OF_CODE: usize = 6;
    pub(super) const CELL: usize = 0x8;
    pub(super) const CELLS: [f32; 2] = [1.0, 0.125];
    pub(super) const AT: [usize; 2] = [0x2_D2D0, 0x2_D2D8];
    const WINDOWS: usize = 0x3193;
    const CONTEXT: usize = 0x7A7E;
    const READ: usize = 0x4EAD;
    const WRITTEN: usize = 0x3417;
    const SIZE: [u32; 2] = [512, 511];

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(in super::super) enum Done {
        Viewed(usize),
        Blended,
        Moved([usize; 4], [u32; 2]),
        Made(usize, usize, u32, f32),
    }

    static DONE: Mutex<Vec<Done>> = Mutex::new(Vec::new());

    fn done(what: Done) {
        DONE.lock().unwrap_or_else(|e| e.into_inner()).push(what);
    }

    extern "system" fn viewed(windows: usize) -> usize {
        done(Done::Viewed(windows));
        windows + 1
    }

    extern "system" fn blended() {
        done(Done::Blended);
    }

    extern "system" fn moved(grid: usize, context: usize, read: usize, written: usize, width: u32, height: u32) {
        done(Done::Moved([grid, context, read, written], [width, height]));
    }

    extern "system" fn made(grid: usize, context: usize, emptied: u32, seconds: *const f32) {
        done(Done::Made(grid, context, emptied, unsafe { seconds.read() }));
    }

    fn has_its_cells(title: Title) {
        GRIDS.into_iter().zip(CELLS).for_each(|(grid, cell)| unsafe { title.write(grid + CELL, [cell; 2]) });
    }

    pub(super) fn a_title() -> Title {
        let title = Title(with_pages(PAGES[PAGES.len() - 1].end, &PAGES[OF_CODE..]));
        has_its_cells(title);
        title
    }

    pub(in super::super) fn at_work(base: usize) {
        let put = |rva: usize, parts: &[&[u8]]| write(base + rva, &parts.concat());
        let pops = [0x41, 0x5C, 0x41, 0x5E, 0x41, 0x5F, 0xC3];
        let on_the_stack = [
            0x8B, 0x84, 0x24, 0x90, 0, 0, 0, 0x89, 0x44, 0x24, 0x20, 0x8B, 0x84, 0x24, 0x98, 0, 0, 0, 0x89, 0x44, 0x24, 0x28,
        ];
        let functions: [(usize, &[u8], &[u8]); 4] = [
            (viewed as *const () as usize, &[], &[0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]),
            (blended as *const () as usize, &[], &[0x48, 0x81, 0xC4, 0x80, 8, 0, 0, 0x5B, 0x5D, 0x5F, 0x5E]),
            (moved as *const () as usize, &on_the_stack, &[0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5D, 0x5F, 0x5E]),
            (made as *const () as usize, &[], &[0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5D, 0x5F, 0x5E, 0xC3]),
        ];
        for ((rva, entry), (function, first, back)) in KNOWN.into_iter().zip(functions) {
            put(rva, &[entry, first, &calls(function), back, &pops]);
        }
        let (room, back) = ([0x48, 0x83, 0xEC, 0x28], [0x48, 0x83, 0xC4, 0x28, 0xC3]);
        for (rva, call) in [CALLS[0], CALLS[1], CALLS[3]] {
            put(rva - room.len(), &[&room, &call, &back]);
        }
        let six = [
            0x48, 0x83, 0xEC, 0x38, 0x8B, 0x44, 0x24, 0x60, 0x89, 0x44, 0x24, 0x20, 0x8B, 0x44, 0x24, 0x68, 0x89, 0x44, 0x24,
            0x28,
        ];
        put(CALLS[2].0 - six.len(), &[&six, &CALLS[2].1, &[0x48, 0x83, 0xC4, 0x38, 0xC3]]);
        has_its_cells(Title(base));
    }

    pub(super) unsafe fn moves_on(title: Title, grid: usize, seconds: f32, place: [f32; 2]) {
        unsafe {
            let mut left = title.read::<f32>(grid + LEFT) + seconds.min(STEP_S);
            let mut turn = title.read::<u32>(grid + TURN);
            let of = |field: usize, turn: u32| grid + field + 4 * (turn as usize & 1);
            if left >= STEP_S {
                while left >= STEP_S {
                    left -= STEP_S;
                }
                AT.into_iter().for_each(|at| title.write(of(at, turn + 1), title.read::<f32>(of(at, turn))));
                turn += 1;
            }
            title.write(grid + LEFT, left);
            title.write(grid + TURN, turn);
            for k in 0..2 {
                let cell = title.read::<f32>(grid + CELL + 4 * k);
                title.write(of(AT[k], turn), place[k]);
                let before = title.read::<f32>(of(AT[k], turn + 1));
                title.write(of(MOVED[k], turn + 1), ((place[k] - before) * (1.0 / cell)).floor());
            }
        }
    }

    pub(super) fn rounded(place: [f32; 2]) -> [[f32; 2]; 2] {
        CELLS.map(|cell| place.map(|value| (value / cell).round() * cell))
    }

    pub(super) unsafe fn asks(title: Title, side: usize, place: [f32; 2]) -> [[f32; 2]; 2] {
        unsafe { title.write(CENTRES + CENTRES_OF_THE_NEXT * side, centres(rounded(place))) };
        rounded(place)
    }

    pub(super) unsafe fn given(title: Title, side: usize) -> [[f32; 2]; 2] {
        let given = unsafe { title.read::<Centres>(CENTRES + CENTRES_OF_THE_NEXT * side) };
        assert_eq!(given, centres([given[2], given[3]]), "every copy of the coarse centre");
        [given[2], given[3]]
    }

    pub(in super::super) fn picture(base: usize, number: u32) -> (bool, Vec<Done>) {
        let title = Title(base);
        let views: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(base + CALLS[0].0 - 4) };
        let blends: extern "system" fn() = unsafe { std::mem::transmute(base + CALLS[1].0 - 4) };
        let trails: extern "system" fn(usize, usize, usize, usize, u32, u32) =
            unsafe { std::mem::transmute(base + CALLS[2].0 - 20) };
        let waves: extern "system" fn(usize, usize, u32, *const f32) = unsafe { std::mem::transmute(base + CALLS[3].0 - 4) };
        let turn = || unsafe { title.read::<u32>(GRIDS[COARSE] + TURN) };
        let (before, seconds) = (turn(), 0.01);
        unsafe {
            title.write(SECONDS, seconds);
            title.write(SIDE, number);
            title.write(CLOCK_MS, 10 * number + 10);
            title.write(CENTRES + CENTRES_OF_THE_NEXT * (1 - (number as usize & 1)) + CENTRES_CLOCK_MS, 10 * number);
            asks(title, 1 - (number as usize & 1), [120.0 + 0.2 * number as f32, -40.0 - 0.07 * number as f32]);
        }
        assert_eq!(views(WINDOWS), WINDOWS + 1);
        blends();
        let places = unsafe { given(title, 1 - (number as usize & 1)) };
        for (grid, place) in GRIDS.into_iter().zip(places) {
            unsafe { moves_on(title, grid, seconds, place) };
        }
        for grid in GRIDS {
            trails(base + grid, CONTEXT, READ, WRITTEN, SIZE[0], SIZE[1]);
            waves(base + grid, CONTEXT, 0, &STEP_S);
        }
        let done = std::mem::take(&mut *DONE.lock().unwrap_or_else(|e| e.into_inner()));
        (turn() != before || CALM.load(Acquire), done)
    }

    pub(in super::super) fn a_whole_picture(base: usize) -> Vec<Done> {
        let of_a_grid = |grid: usize| {
            [Done::Moved([base + grid, CONTEXT, READ, WRITTEN], SIZE), Done::Made(base + grid, CONTEXT, 0, STEP_S)]
        };
        [Done::Viewed(WINDOWS), Done::Blended].into_iter().chain(GRIDS.into_iter().flat_map(of_a_grid)).collect()
    }

    pub(in super::super) fn a_picture_at_rest() -> Vec<Done> {
        vec![Done::Viewed(WINDOWS)]
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::super::title_image::{assert_aims, assert_holds, with_code};
    use super::for_test::{AT, CELL, CELLS, a_title, asks, given, moves_on, rounded};
    use super::*;

    #[test]
    fn the_title_is_as_it_was_read() {
        KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
        assert_aims(&[
            (VIEW, 0x262_2218, 0),
            (BLEND, 0x2E7_97CF, 0),
            (TRAILS, 0xAA_2B57, 0),
            (WAVES, 0xAA_2A9B, 0),
            (GRIDS[0], 0x2E7_97CA, 0),
            (GRIDS[1], 0x2E7_97E1, 0),
            (GRIDS[0] + TURN, 0x2E6_9AF7, 0),
            (SECONDS, 0x2E6_94A6, 0),
            (CLOCK_MS, 0x222_6744, 0),
            (CLOCK_MS, 0x84_4320, 0),
            (CENTRES, 0x84_42FF, 0),
            (0x615_B6B4, 0x4FE_FB4A, 0),
            (SIDE, 0x4E6_0057, 0),
            (CENTRES, 0x84_4E18, 0),
            (CENTRES, 0x1F9_14B3, 0),
            (CENTRES, 0x262_2292, 0),
            (STIRRED_BY_SCRIPTS, 0x88_D62A, 0),
            (STIRRED_BY_SCRIPTS, 0x62_ABCA, 0),
            (NO_BODIES, 0x62_B462, 0),
            (HULLS, 0xAA_3C5E, 0),
        ]);
        assert_holds(0x615_B6B4, &STEP_S.to_le_bytes());
        let field = |offset: usize| (offset as u32).to_le_bytes();
        let places: [(usize, &[u8], [u8; 4]); 19] = [
            (0x2E7_874A, &[0x48, 0x8D, 0x9F], field(GRIDS[1] - GRIDS[0])),
            (0x2E6_9B08, &[0x4C, 0x8B, 0xA4, 0xC8], field(GRIDS[1] - GRIDS[0] + STATES)),
            (0xAA_2A28, &[0x8A, 0x9E], field(SET_UP[1])),
            (0xAA_2E7A, &[0x8B, 0x87], field(TURN)),
            (0x5_A76E, &[0x8B, 0x81], field(TURN)),
            (0x5_A779, &[0xC5, 0x7A, 0x2C, 0xB4, 0x81], field(MOVED[0])),
            (0x5_A782, &[0xC5, 0xFA, 0x2C, 0x9C, 0x81], field(MOVED[1])),
            (0x2E6_8260, &[0x8B, 0x81], field(TURN)),
            (0x2E6_82AB, &[0xC4, 0xA1, 0x7A, 0x11, 0x84, 0x01], field(MOVED[0])),
            (0x2E6_82C4, &[0xC4, 0xA1, 0x7A, 0x11, 0x8C, 0x01], field(MOVED[1])),
            (0x2E6_94B1, &[0x48, 0x8D, 0x8E], field(LEFT - 8)),
            (0x13A_8700, &[0xC4, 0xC1, 0x7A, 0x10, 0x84, 0x24], field(LEFT)),
            (0x84_4E1C, &[0x48, 0x69, 0xC0], field(CENTRES_OF_THE_NEXT)),
            (0x1F9_14CB, &[0x48, 0x69, 0xC0], field(CENTRES_OF_THE_NEXT)),
            (0x534_B700, &[0x4C, 0x8B, 0xB1], field(PLANES)),
            (0x62_AAF9, &[0x48, 0x8B, 0x99], field(STIRRED)),
            (0x62_B42E, &[0x8B, 0x8E], field(BODIES_TURN)),
            (0x62_B446, &[0x48, 0x69, 0xC0], field(BODIES_OF_THE_NEXT)),
            (0x62_B44D, &[0x8B, 0x84, 0x06], field(BODIES)),
        ];
        for (at, code, offset) in places {
            assert_holds(at, &[code, &offset].concat());
        }
        assert_holds(0x84_4E23, &[0xC5, 0xFB, 0x10, 0x7C, 0x08, 0x10, 0xC5, 0xFB, 0x10, 0x74, 0x08, 0x18]);
        assert_holds(0x1F9_14DA, &[0xC5, 0xFB, 0x10, 0x54, 0x08, 0x10]);
        assert_holds(0x84_4328, &[0x42, 0x89, 0x44, 0x33, CENTRES_CLOCK_MS as u8]);
        assert_holds(0x222_60E5, &[0xC5, 0xFA, 0x11, 0x41, (SECONDS - CLOCK_MS) as u8]);
        assert_holds(0x222_6121, &[0xC5, 0xF9, 0xD6, 0x01, 0xC3]);
        assert_holds(0x84_44A3, &[0xC5, 0xFB, 0x12, 0x43, 0x10]);
        assert_holds(0x84_44B4, &[0xC5, 0xF8, 0x11, 0x03]);
        assert_holds(0x84_5214, &[0x49, 0x83, 0xC0, 0x08]);
        assert_holds(0x84_52D0, &[0xC5, 0xFA, 0x10, 0x4E, 0x08, 0xC5, 0xFA, 0x10, 0x56, 0x0C]);
        assert_holds(0x84_52E2, &[0xC5, 0xFA, 0x10, 0x4E, 0x10, 0xC5, 0xFA, 0x10, 0x56, 0x14]);
        assert_holds(0x4E6_0050, &[0xB8, 1, 0, 0, 0, 0x2B, 0x05]);
        assert_holds(0x5_A78B, &[0x44, 0x89, 0xF0, 0x09, 0xD8, 0x75]);
        assert_holds(0xAA_3931, &[0x48, 0x8B, 0x54, 0xC7, STATES as u8]);
        assert_holds(0x2E6_9470, &[0x80, 0x79, SET_UP[0] as u8, 0x00]);
        assert_holds(0x4FE_FB58, &[0xC5, 0xF2, 0x58, 0x49, 8]);
        let not_the_next = [0x8D, 0x41, 1, 0x89, 0xC2, 0xC1, 0xEA, 0x1F, 0x8D, 0x4C, 0x11, 1, 0x83, 0xE1, 0xFE, 0x29, 0xC8];
        assert_holds(0x62_B470, &not_the_next);
        assert_holds(0x534_B716, &[0x45, 0x8B, 0x6E, A_PLANE.count as u8]);
        assert_holds(0x534_B735, &[0x49, 0x83, 0xC6, A_PLANE.first as u8]);
        assert_holds(0x534_B774, &[0x49, 0x83, 0xC6, A_PLANE.each as u8]);
        assert_holds(0x62_AB71, &[0x83, 0x7B, A_STIRRED.count as u8, 0]);
        assert_holds(0x62_AB9A, &[0xC4, 0xE2, 0x79, 0x23, 0x44, 0x4B, A_STIRRED.first as u8]);
        assert_holds(0x62_ABCE, &[0x83, 0x79, A_STIRRED_BY_SCRIPTS.count as u8, 0]);
        assert_holds(0x62_ABFC, &[0xC4, 0xE2, 0x79, 0x23, 0x44, 0x51, A_STIRRED_BY_SCRIPTS.first as u8]);
        assert_eq!(A_STIRRED.each, 2 * 0x10);
    }

    const STILL: [f32; 2] = [812.4, -1033.7];
    const FINE: usize = 1;
    const DRAWN: usize = 1;

    #[derive(Clone, Copy, PartialEq)]
    enum By {
        TheTitle,
        AConsole,
        Us,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Shown {
        left: f32,
        places: [[f32; 2]; 2],
        states: [[f64; 2]; 2],
        trails: [[f64; 2]; 2],
    }

    struct Sea {
        title: Title,
        by: By,
        water: Water,
        states: [[f64; 2]; 2],
        trails: [[f64; 2]; 2],
        moving: [[i32; 2]; 2],
        ran: [u32; 2],
        now: Instant,
        clock_comes_late: bool,
    }

    impl Sea {
        fn new(by: By) -> Sea {
            let title = a_title();
            unsafe {
                GRIDS.into_iter().for_each(|grid| title.write(grid + STATES, [grid, grid + 1]));
                for (grid, place) in GRIDS.into_iter().zip(asks(title, DRAWN, STILL)) {
                    AT.into_iter().zip(place).for_each(|(at, place)| title.write(grid + at, [place; 2]));
                }
            }
            let (states, trails, moving) = ([[0.0; 2]; 2], [[0.0; 2]; 2], [[0; 2]; 2]);
            let (water, now) = (Water::new(), Instant::now());
            Sea { title, by, water, states, trails, moving, ran: [0; 2], now, clock_comes_late: false }
        }

        fn clock_ticks(&self, seconds: f32) {
            unsafe {
                self.title.write(SECONDS, seconds);
                self.title.write(CLOCK_MS, self.title.read::<u32>(CLOCK_MS) + 1 + (seconds * 1000.0) as u32);
            }
        }

        fn now(&self, which: usize) -> usize {
            unsafe { self.title.read::<u32>(GRIDS[which] + TURN) as usize & 1 }
        }

        fn list(&self, grid: usize, in_this_picture: bool) -> usize {
            let next = unsafe { self.title.read::<u32>(grid + BODIES_TURN) } as usize;
            grid + BODIES + BODIES_OF_THE_NEXT * if in_this_picture { 1 - next } else { next }
        }

        fn meets(&self, in_this_picture: bool, bodies: &[[f32; 2]], hulls: i32) {
            unsafe { self.title.write(HULLS, hulls) };
            for list in GRIDS.map(|grid| self.list(grid, in_this_picture)) {
                unsafe { self.title.write(list, bodies.len() as i32) };
                let places = (list + 0xC..).step_by(0xE0);
                places.zip(bodies).for_each(|(at, body)| unsafe { self.title.write(at, *body) });
            }
        }

        fn stirred(&self, which: usize) -> f64 {
            let [bodies, hulls] = unsafe { what_moves_in_it(self.title, GRIDS[which]) };
            let places = (self.list(GRIDS[which], true) + 0xC..).step_by(0xE0).take(bodies as usize);
            let places = places.map(|at| unsafe { self.title.read::<[f32; 2]>(at) }.map(f64::from));
            0.1 * f64::from(hulls) + places.map(|[x, z]| 0.4 + 0.03 * x - 0.02 * z).sum::<f64>()
        }

        fn shift(&self, which: usize) -> [f64; 2] {
            let last_step = 4 * (1 - self.now(which));
            MOVED.map(|field| f64::from(unsafe { self.title.read::<f32>(GRIDS[which] + field + last_step) }))
        }

        fn makes(&mut self, which: usize) {
            let (now, [x, z]) = (self.now(which), self.shift(which));
            let edge = if which == FINE { self.states[COARSE][now] + 2.0 * self.states[COARSE][1 - now] } else { 1.0 };
            let stirred = self.stirred(which);
            self.states[which][now] = (0.9 * self.states[which][1 - now] + 0.3 * edge + 0.01 * x - 0.02 * z + stirred).sin();
            self.moving[which] = unsafe { what_moves_in_it(self.title, GRIDS[which]) };
            self.ran[which] += 1;
        }

        fn picture(&mut self, seconds: f32, place: [f32; 2]) -> Shown {
            let title = self.title;
            let begins = self.ran == [0; 2] || unsafe { a_step_begins(title, GRIDS[COARSE], seconds) };
            let kept = unsafe { given(title, DRAWN) };
            unsafe {
                asks(title, DRAWN, place);
                title.write(CENTRES + CENTRES_OF_THE_NEXT * DRAWN + CENTRES_CLOCK_MS, title.read::<u32>(CLOCK_MS));
            }
            self.now += Duration::from_secs_f32(seconds);
            if !self.clock_comes_late {
                self.clock_ticks(seconds);
            }
            match self.by {
                By::AConsole if !begins => unsafe { title.write(CENTRES + CENTRES_OF_THE_NEXT * DRAWN, centres(kept)) },
                By::Us => unsafe { self.water.stays_where_the_step_began(title, true, self.now) },
                _ => {}
            }
            if self.clock_comes_late {
                self.clock_ticks(seconds);
            }
            let blends = match self.by {
                By::TheTitle => true,
                By::AConsole => begins,
                By::Us => !unsafe { self.water.leaves_the_blend(title, true) },
            };
            if blends {
                let now = self.now(COARSE);
                self.states[COARSE][now] = 0.25 * self.states[COARSE][now] + 0.75 * self.states[FINE][now];
            }
            let places = unsafe { given(title, DRAWN) };
            GRIDS.into_iter().zip(places).for_each(|(grid, place)| unsafe { moves_on(title, grid, seconds, place) });
            for which in [COARSE, FINE] {
                let (in_place, rests) = match self.by {
                    By::TheTitle => (false, false),
                    By::AConsole => {
                        let moving = unsafe { what_moves_in_it(title, GRIDS[which]) };
                        let more = moving.iter().zip(self.moving[which]).any(|(now, made)| *now > made);
                        (!begins, !begins && !more)
                    }
                    By::Us => {
                        let step = unsafe { self.water.chooses(title, which, true, false) };
                        (self.water.grids[which].trails_are_in_place, step == Step::Rest)
                    }
                };
                if !in_place {
                    let shift = self.shift(which);
                    self.trails[which].iter_mut().zip(shift).for_each(|(trail, shift)| *trail += shift);
                }
                if !rests {
                    self.makes(which);
                }
            }
            let states = [COARSE, FINE].map(|which| {
                let now = self.now(which);
                [self.states[which][1 - now], self.states[which][now]]
            });
            Shown { left: unsafe { title.read(GRIDS[COARSE] + LEFT) }, places, states, trails: self.trails }
        }

        fn steps(&self) -> u32 {
            unsafe { self.title.read(GRIDS[COARSE] + TURN) }
        }
    }

    fn cells_from_the_start(shown: &Shown) -> [[f64; 2]; 2] {
        let start = rounded(STILL);
        [COARSE, FINE].map(|which| [0, 1].map(|k| f64::from((shown.places[which][k] - start[which][k]) / CELLS[which])))
    }

    fn uneven(k: u32, by: f32) -> f32 {
        1.0 + by * [0.0, 1.0, -1.0, 0.5, -0.5][k as usize % 5]
    }

    #[test]
    fn the_water_shown_is_the_one_a_console_makes_a_step_a_picture() {
        for fps in [20.0f32, 29.0, 30.0, 31.0, 34.0, 45.0, 60.0, 100.0, 144.0, 240.0] {
            for (speed, by) in [0.0f32, 1.4, 20.0, 55.0].into_iter().flat_map(|speed| [(speed, 0.0f32), (speed, 0.3)]) {
                let (mut console, mut ours) = (Sea::new(By::AConsole), Sea::new(By::Us));
                let (mut place, pictures) = (STILL, (10.0 * fps) as u32);
                let mut last = None;
                for k in 0..pictures {
                    let seconds = uneven(k, by) / fps;
                    place = [place[0] + speed * seconds, place[1] - 0.6 * speed * seconds];
                    let shown = console.picture(seconds, place);
                    assert_eq!(ours.picture(seconds, place), shown, "picture {k} at {fps} and {speed} m/s, uneven by {by}");
                    last = Some(shown);
                }
                let last = last.expect("a picture");
                assert_eq!(last.trails, cells_from_the_start(&last), "at {fps} and {speed} m/s, uneven by {by}");
                assert_eq!(ours.ran, console.ran);
                let steps = ours.steps();
                assert!(ours.ran == [steps; 2] || ours.ran == [steps + 1; 2], "{:?} runs for {steps} steps", ours.ran);
                assert!(by > 0.0 || steps.abs_diff(pictures.min(300)) <= 1, "{steps} steps in ten seconds at {fps}");
            }
        }
    }

    #[test]
    fn nothing_changes_for_who_stands_still_or_goes_faster_than_the_water_follows() {
        for (fps, speed) in [31.0f32, 45.0, 60.0, 144.0].map(|fps| (fps, 0.0f32)).into_iter().chain([(60.0, 300.0)]) {
            let (mut alone, mut ours) = (Sea::new(By::TheTitle), Sea::new(By::Us));
            let mut place = STILL;
            for k in 0..(10.0 * fps) as u32 {
                let seconds = 1.0 / fps;
                place = [place[0] + speed * seconds, place[1] - 0.6 * speed * seconds];
                let shown = alone.picture(seconds, place);
                assert_eq!(ours.picture(seconds, place), shown, "picture {k} at {fps} and {speed} m/s");
            }
            let [alone, ours] = [alone.ran, ours.ran].map(|ran| ran[FINE] as f32 / 10.0);
            assert!((alone - fps).abs() < 0.2 && (ours - if speed > 0.0 { fps } else { 30.0 }).abs() < 0.3, "{alone} {ours}");
        }
    }

    #[test]
    fn the_title_alone_moves_the_trails_too_far_above_the_pace_of_the_console() {
        for (fps, too_far) in [(30.0f32, 1.0f64), (60.0, 1.5), (120.0, 2.5)] {
            let (mut alone, mut last) = (Sea::new(By::TheTitle), None);
            for k in 1..=(10.0 * fps) as u32 {
                last = Some(alone.picture(1.0 / fps, [STILL[0] + 20.0 * k as f32 / fps, STILL[1]]));
            }
            let last = last.expect("a picture");
            let part = last.trails[FINE][0] / cells_from_the_start(&last)[FINE][0];
            assert!((part - too_far).abs() < 0.05, "{part} of the way at {fps}");
        }
    }

    #[test]
    fn a_boat_moves_the_water_thirty_times_a_second() {
        for fps in [31.0f32, 45.0, 60.0, 100.0, 144.0] {
            let (mut console, mut ours) = (Sea::new(By::AConsole), Sea::new(By::Us));
            let mut ran_by = [0; 4];
            for k in 0..(8.0 * fps) as u32 {
                let (seconds, at) = (uneven(k, 0.3) / fps, k as f32 / fps);
                let (boat, place) = ([STILL[0] + 6.0 * at, STILL[1]], [STILL[0] + 5.0 * at, STILL[1] + 1.0]);
                let part = (at / 2.0) as usize;
                let sails: [(&[[f32; 2]], i32); 4] = [(&[], 0), (&[boat], 144), (&[boat, STILL], 144), (&[STILL], 0)];
                let (bodies, hulls) = sails[part];
                [&console, &ours].into_iter().for_each(|sea| sea.meets(true, bodies, hulls));
                let (before, shown) = (ours.ran[FINE], console.picture(seconds, place));
                assert_eq!(ours.picture(seconds, place), shown, "picture {k} at {fps}");
                ran_by[part] += ours.ran[FINE] - before;
            }
            for ran in ran_by.map(|ran| ran as f32 / 2.0) {
                assert!((27.0..=32.0).contains(&ran), "{ran} runs a second at {fps}");
            }
        }
    }

    #[test]
    fn a_clock_that_comes_late_is_made_up_for_by_the_time_that_passed() {
        let paces = [31.0f32, 45.3, 57.7, 60.0, 74.6, 101.0, 144.7];
        let speeds = |fps: f32| [1.4f32, 20.0].map(|speed| (fps, speed));
        let uneven_by = |(fps, speed): (f32, f32)| [0.02f32, 0.3].map(|by| (fps, speed, by));
        for (fps, speed, by) in paces.into_iter().flat_map(speeds).flat_map(uneven_by) {
            let mut ours = Sea { clock_comes_late: true, ..Sea::new(By::Us) };
            let (mut place, mut ends, mut misled) = (STILL, ours.now, 0);
            for k in 0..(10.0 * fps) as u32 {
                let seconds = uneven(k, by) / fps;
                let wakes = Duration::from_micros([20, 70, 35, 0, 55, 10, 90][k as usize % 7]);
                let passed = (ends + Duration::from_secs_f32(seconds) + wakes - ours.now).as_secs_f32();
                ours.now = ends + wakes;
                ends += Duration::from_secs_f32(seconds);
                let begins = |seconds: f32| unsafe { a_step_begins(ours.title, GRIDS[FINE], seconds) };
                misled += u32::from(begins(passed) && !begins(seconds));
                place = [place[0] + speed * seconds, place[1] - 0.6 * speed * seconds];
                let shown = ours.picture(seconds, place);
                let behind = shown.places.map(|at| (at[0] - place[0]).abs().max((at[1] - place[1]).abs()));
                assert!(behind[COARSE] <= 0.5 + speed / 10.0 && behind[FINE] <= 0.1 + speed / 10.0, "{behind:?} at {fps}");
            }
            let (ran, steps) = (ours.ran[FINE], ours.steps());
            assert!((steps..=steps + 1 + misled).contains(&ran), "{ran} runs for {steps} steps, {misled} misled, at {fps}");
            assert!(misled <= if fps == 60.0 { steps / 3 } else { steps / 20 }, "{misled} of {steps} misled at {fps}");
        }
    }

    #[test]
    fn it_stays_where_its_step_began_until_the_next_or_three_metres_away() {
        let with = |side: u32, may_rest: bool, by: [f32; 2], change: &dyn Fn(Title)| {
            let mut sea = Sea::new(By::Us);
            (0..5).for_each(|_| _ = sea.picture(0.01, STILL));
            let (title, drawn) = (sea.title, 1 - side as usize);
            let began = unsafe { given(title, DRAWN) };
            unsafe {
                title.write(SIDE, side + 4);
                let of_the_next = asks(title, side as usize, [7.0, 9.0]);
                let asked = asks(title, drawn, [STILL[0] + by[0], STILL[1] + by[1]]);
                change(title);
                sea.water.stays_where_the_step_began(title, may_rest, sea.now);
                assert_eq!(given(title, side as usize), of_the_next, "the record of the next picture is not ours");
                let is = given(title, drawn);
                assert!(sea.water.grids.iter().zip(is).all(|(grid, is)| grid.centre == is));
                [COARSE, FINE].map(|which| (is[which] == began[which], is[which] == asked[which]))
            }
        };
        let (held, asked) = ((true, false), (false, true));
        for side in [0, 1] {
            assert_eq!(with(side, true, [2.0, -2.0], &|_| ()), [held; 2]);
            assert_eq!(with(side, false, [2.0, -2.0], &|_| ()), [asked; 2]);
            assert_eq!(with(side, true, [4.0, 0.0], &|_| ()), [asked; 2]);
            assert_eq!(with(side, true, [0.0, -4.0], &|_| ()), [asked; 2]);
            let sets = |which: usize, change: &dyn Fn(Title, usize)| {
                with(side, true, [2.0, -2.0], &|title| change(title, GRIDS[which]))
            };
            let begins = |title: Title, grid: usize| unsafe { title.write(grid + LEFT, 0.03f32) };
            assert_eq!([COARSE, FINE].map(|which| sets(which, &begins)), [[asked, held], [held, asked]]);
            let another = |title: Title, grid: usize| unsafe { title.write(grid + TURN, 77u32) };
            assert_eq!([COARSE, FINE].map(|which| sets(which, &another)), [[asked, held], [held, asked]]);
            let elsewhere = |title: Title, grid: usize| unsafe { title.write(grid + STATES, 0xABCusize) };
            assert_eq!([COARSE, FINE].map(|which| sets(which, &elsewhere)), [[asked, held], [held, asked]]);
        }
    }

    #[test]
    fn what_feeds_a_grid_is_told_by_what_is_there_and_not_by_where_it_is_kept() {
        let (title, grid) = (a_title(), GRIDS[FINE]);
        let seen = || unsafe { what_feeds_it(title, grid) };
        let nothing = seen();
        let kept = |list: &List, count: i32| -> &'static mut [u8] {
            let bytes = Box::leak(vec![0u8; 0x100].into_boxed_slice());
            bytes[list.count..][..4].copy_from_slice(&count.to_le_bytes());
            bytes[list.first..].iter_mut().enumerate().for_each(|(k, byte)| *byte = k as u8 | 1);
            bytes
        };
        let puts = |field: usize, list: &[u8]| unsafe { title.write(field, list.as_ptr() as usize) };
        for (field, list) in [(PLANES, &A_PLANE), (STIRRED, &A_STIRRED)] {
            let (first, again) = (kept(list, 2), kept(list, 2));
            puts(grid + field, first);
            let two = seen();
            assert_ne!(two, nothing);
            puts(grid + field, again);
            assert_eq!(seen(), two, "the same somewhere else");
            let end = list.first + 2 * list.each;
            again[end] ^= 2;
            assert_eq!(seen(), two, "behind the last one");
            again[end - 1] ^= 2;
            assert_ne!(seen(), two, "the last one is another");
            puts(grid + field, kept(list, -1));
            assert_eq!(seen(), nothing);
            unsafe { title.write(grid + field, 0usize) };
        }
        puts(STIRRED_BY_SCRIPTS, kept(&A_STIRRED_BY_SCRIPTS, 1));
        assert_eq!(seen(), nothing, "the title reads neither list without the first");
        puts(grid + STIRRED, kept(&A_STIRRED, 0));
        assert_ne!(seen(), nothing);
        puts(STIRRED_BY_SCRIPTS, kept(&A_STIRRED_BY_SCRIPTS, 0));
        assert_eq!(seen(), nothing);
    }

    #[test]
    fn what_moves_in_a_grid_is_counted_on_the_side_of_this_picture() {
        let (sea, grid) = (Sea::new(By::Us), GRIDS[FINE]);
        let seen = || unsafe { what_moves_in_it(sea.title, grid) };
        assert_eq!(seen(), [0, 0]);
        sea.meets(false, &[STILL], 144);
        assert_eq!(seen(), [0, 144], "a body of the next picture");
        sea.meets(true, &[STILL; 3], 147);
        assert_eq!(seen(), [3, 147]);
        unsafe { sea.title.write(grid + BODIES_TURN, 1u32) };
        assert_eq!(seen(), [1, 147], "and now it is this picture's");
        unsafe { sea.title.write(NO_BODIES, 1u8) };
        assert_eq!(seen(), [0, 0]);
    }

    #[test]
    fn the_titles_own_clock_begins_a_step_where_it_is_told_to() {
        let code = [
            (0x4FE_FB40, 0x8E),
            (0x13_60E0, 0x36),
            (0x13_60C0, 0x13),
            (0x2E6_8260, 0xA8),
            (0x615_B6B4, 4),
            (0x615_BB30, 4),
            (0x5FC_6ED8, 4),
        ];
        let grid = GRIDS[FINE];
        let others = [SECONDS, NO_BODIES, HULLS, grid + BODIES + BODIES_OF_THE_NEXT];
        let of_a_grid = GRIDS.map(|grid| [grid, grid + TURN, grid + PLANES]).concat();
        let Some(base) = with_code(&code, &[&others[..], &of_a_grid].concat()) else { return };
        let (read, ours) = (Title(base), a_title());
        let table = [0, base + 0x13_60E0, base + 0x13_60C0];
        let clock: extern "system" fn(usize, f32, u64) = unsafe { std::mem::transmute(base + 0x4FE_FB40) };
        let shifts: extern "system" fn(usize, *const [f32; 2]) = unsafe { std::mem::transmute(base + 0x2E6_8260) };
        unsafe {
            for title in [read, ours] {
                title.write(grid + CELL, [0.125f32; 2]);
                AT.into_iter().zip(STILL).for_each(|(at, place)| title.write(grid + at, [place; 2]));
            }
            read.write(grid + LEFT - 8, table.as_ptr() as usize);
        }
        let (mut place, mut steps) = (STILL, 0);
        for k in 0..4000u32 {
            let seconds = [0.0f32, 0.004, 0.0101, STEP_S, 0.0166, 0.2, 0.0069, 0.0333, 1.0e-7][(k * k + k / 7) as usize % 9];
            place = [place[0] + 3.7 * seconds, place[1] - 0.9 * seconds];
            let [x, z] = place.map(|value| u64::from(value.to_bits()));
            unsafe {
                [read, ours].into_iter().for_each(|title| title.write(SECONDS, seconds));
                let turn = read.read::<u32>(grid + TURN);
                let begins = a_step_begins(read, grid, seconds);
                read.write(grid + 0x20, place[0]);
                read.write(grid + 0x28, place[1]);
                clock(base + grid + LEFT - 8, seconds, z << 32 | x);
                shifts(base + grid, &place);
                moves_on(ours, grid, seconds, place);
                assert_eq!(read.read::<u32>(grid + TURN) != turn, begins, "picture {k}");
                assert_eq!(read.read::<u32>(grid + LEFT), ours.read::<u32>(grid + LEFT), "picture {k}");
                assert!(AT.iter().all(|at| read.read::<[u32; 2]>(grid + at) == ours.read::<[u32; 2]>(grid + at)), "picture {k}");
                let [now, of_ours] = [read, ours].map(|title| Made::now(title, grid, 0));
                assert_eq!((now.turn, now.moved), (of_ours.turn, of_ours.moved), "picture {k}");
                steps += u32::from(begins);
            }
        }
        assert!((800..3200).contains(&steps), "{steps}");
    }

    #[test]
    fn a_grid_is_made_again_as_soon_as_it_or_its_picture_changes() {
        let with = |change: &dyn Fn(&Sea), on: bool, calm: bool| {
            let mut sea = Sea::new(By::Us);
            sea.meets(true, &[STILL], 144);
            (0..5).for_each(|_| _ = sea.picture(0.01, STILL));
            change(&sea);
            let Sea { title, mut water, .. } = sea;
            water.told = None;
            let left = unsafe { water.leaves_the_blend(title, on && !calm) };
            let steps = [COARSE, FINE].map(|which| unsafe { water.chooses(title, which, on, calm) });
            assert_eq!(water.grids.map(|grid| grid.rests), steps.map(|step| step == Step::Rest));
            (left, steps, water.told, water.grids.map(|grid| grid.trails_are_in_place))
        };
        let (rest, due, again, off, calm) =
            (Step::Rest, Step::Run(Why::Due), Step::Run(Why::Wanted), Step::Run(Why::Off), Step::Run(Why::Calm));
        assert_eq!(with(&|_| (), true, false), (true, [rest; 2], Some(rest), [true; 2]));
        assert_eq!(with(&|_| (), false, false), (false, [off; 2], Some(off), [false; 2]));
        assert_eq!(with(&|_| (), true, true), (false, [calm; 2], Some(calm), [false; 2]));
        let in_a_grid = |which: usize, change: &dyn Fn(Title, usize)| with(&|sea| change(sea.title, GRIDS[which]), true, false);
        let last_step = |title: Title, grid: usize| unsafe { 4 * (1 - (title.read::<u32>(grid + TURN) as usize & 1)) };
        let sets = |field: usize, value: f32| {
            move |title: Title, grid: usize| unsafe { title.write(grid + field + last_step(title, grid), value) }
        };
        for field in MOVED {
            for value in [1.0, -1.0, f32::NAN] {
                assert_eq!(in_a_grid(COARSE, &sets(field, value)), (true, [again; 2], Some(again), [false, true]));
                assert_eq!(in_a_grid(FINE, &sets(field, value)), (true, [rest, again], Some(again), [true, false]));
            }
            let no_cell = in_a_grid(FINE, &sets(field, -0.0));
            assert_eq!(no_cell, (true, [rest; 2], Some(rest), [true; 2]), "no cell is no cell");
        }
        for field in SET_UP {
            let begins = |title: Title, grid: usize| unsafe { title.write(grid + field, 1u8) };
            assert_eq!(in_a_grid(FINE, &begins), (true, [rest, again], Some(again), [true, false]), "{field:#x}");
            assert_eq!(in_a_grid(COARSE, &begins), (true, [again; 2], Some(again), [false, true]), "{field:#x} and its edges");
        }
        let elsewhere = |title: Title, grid: usize| unsafe { title.write(grid + STATES + 8, 0xABCusize) };
        assert_eq!(in_a_grid(COARSE, &elsewhere), (false, [due, again], Some(due), [false, true]));
        assert_eq!(in_a_grid(FINE, &elsewhere), (true, [rest, again], Some(again), [true, false]));
        let another_step = |title: Title, grid: usize| unsafe { title.write(grid + TURN, title.read::<u32>(grid + TURN) + 2) };
        assert_eq!(in_a_grid(FINE, &another_step), (true, [rest, due], Some(due), [true, false]));
        let a_step_comes = |title: Title, grid: usize| unsafe { title.write(grid + LEFT, 0.03f32) };
        let none_came = in_a_grid(COARSE, &a_step_comes);
        assert_eq!(none_came, (false, [due, again], Some(due), [false, true]), "the fine grid is in what the step starts from");
        let meets = |bodies: usize, hulls: i32| with(&|sea| sea.meets(true, &[STILL; 3][..bodies], hulls), true, false);
        for (bodies, hulls) in [(1, 144), (0, 144), (1, 0), (0, 0)] {
            assert_eq!(meets(bodies, hulls), (true, [rest; 2], Some(rest), [true; 2]), "{bodies} and {hulls}: nothing new");
        }
        for (bodies, hulls) in [(2, 144), (1, 288), (3, 0), (0, 147)] {
            assert_eq!(meets(bodies, hulls), (true, [again; 2], Some(again), [true; 2]), "{bodies} and {hulls}: in place");
        }
        let title = Title(0x10_0000);
        assert_eq!([GRIDS[0], GRIDS[1], GRIDS[1] + 8].map(|grid| which(title, title.0 + grid)), [Some(COARSE), Some(FINE), None]);
    }
}
