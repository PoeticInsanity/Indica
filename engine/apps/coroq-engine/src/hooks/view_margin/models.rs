// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::_rdtsc;
use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{
    AtomicU32, AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed},
};

use super::card::{picture_seen, wider};
use super::eye::Point;
use super::turning::axes;

pub(super) const IN_SIGHT: usize = 0x4F3_7260;
pub(super) const IN_SIGHT_ENTRY: [u8; 8] = [0x56, 0x48, 0x81, 0xEC, 0x80, 0x00, 0x00, 0x00];
const DRAWN_THROUGH: usize = 0x12B8;
const EDGES: usize = 0x5C0;
const OUT_OF_SIGHT: u32 = 0;
const ACROSS_AN_EDGE: u32 = 1;
const TIMED: u32 = 64;

type Four = [Point; 4];
type InSight = unsafe extern "system" fn(*const [Point; 2]) -> u32;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static PICTURE: AtomicU32 = AtomicU32::new(0);
static BY_SIDE: [Counted; 2] = [const { Counted::NOTHING }; 2];

struct Counted {
    pictures: AtomicU64,
    left_out: AtomicU64,
    in_the_margin: AtomicU64,
    cycles: AtomicU64,
}

impl Counted {
    const NOTHING: Counted =
        Counted { pictures: AtomicU64::new(0), left_out: AtomicU64::new(0), in_the_margin: AtomicU64::new(0), cycles: AtomicU64::new(0) };
}

#[derive(Clone, Copy)]
struct Looked {
    picture: u32,
    through: Four,
    wider: Option<Four>,
    drawn: bool,
    left_out: u32,
    in_the_margin: u32,
    cycles: u64,
}

impl Looked {
    const NOTHING: Looked =
        Looked { picture: u32::MAX, through: [[0.0; 4]; 4], wider: None, drawn: false, left_out: 0, in_the_margin: 0, cycles: 0 };

    fn is_counted(&self) {
        let side = &BY_SIDE[usize::from(self.drawn)];
        side.left_out.fetch_add(u64::from(self.left_out), Relaxed);
        side.in_the_margin.fetch_add(u64::from(self.in_the_margin), Relaxed);
        side.cycles.fetch_add(self.cycles, Relaxed);
    }
}

thread_local! {
    static LOOKED: Cell<Looked> = const { Cell::new(Looked::NOTHING) };
}

#[derive(Clone, Copy)]
pub(super) struct Parts {
    pictures: u64,
    left_out: u64,
    in_the_margin: u64,
    cycles: u64,
}

impl fmt::Display for Parts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Parts { pictures, left_out, in_the_margin, cycles } = *self;
        let [left_out, inside, cycles] = [left_out, in_the_margin, cycles].map(|all| all as f64 / pictures.max(1) as f64);
        write!(
            f,
            "{pictures} pictures, {left_out:.1} beyond each and {inside:.2} of them in its margin, in {:.4} million cycles",
            cycles / 1e6
        )
    }
}

pub(super) fn since_the_last_line() -> [Parts; 2] {
    [0, 1].map(|side| {
        let Counted { pictures, left_out, in_the_margin, cycles } = &BY_SIDE[side];
        let [pictures, left_out, in_the_margin, cycles] = [pictures, left_out, in_the_margin, cycles].map(|all| all.swap(0, Relaxed));
        Parts { pictures, left_out, in_the_margin, cycles }
    })
}

pub(super) fn another_picture(drawn: bool) {
    BY_SIDE[usize::from(drawn)].pictures.fetch_add(1, Relaxed);
    PICTURE.fetch_add(1, Relaxed);
}

unsafe fn edges(view: usize) -> Four {
    unsafe { ((view + EDGES) as *const Four).read_unaligned() }
}

unsafe fn looks_through(view: usize, picture: u32, through: Four) -> Looked {
    let looked = Looked { picture, through, ..Looked::NOTHING };
    let (seen, its_own) = picture_seen(&unsafe { axes(view) });
    let wider = if its_own { unsafe { wider(view, &seen) } } else { None };
    let wider = wider.map(|wider| unsafe { edges(&raw const wider as usize) });
    Looked { wider, drawn: seen.models, ..looked }
}

fn is_within(edges: &Four, stands: &Four, [low, high]: [Point; 2]) -> bool {
    let [x, y, z, at] = stands;
    let [across, along, above, off] = edges;
    let half: [f32; 3] = std::array::from_fn(|k| 0.5 * (high[k] - low[k]).abs());
    let middle: [f32; 3] = std::array::from_fn(|k| 0.5 * (low[k] + high[k]));
    let middle: [f32; 3] = std::array::from_fn(|k| middle[0] * x[k] + middle[1] * y[k] + middle[2] * z[k] + at[k]);
    (0..4).all(|side| {
        let way = |axis: &Point| axis[0] * across[side] + axis[1] * along[side] + axis[2] * above[side];
        let from = middle[0] * across[side] + middle[1] * along[side] + middle[2] * above[side] + off[side];
        let reach = half[0] * way(x).abs() + half[1] * way(y).abs() + half[2] * way(z).abs();
        from + reach >= 0.0
    })
}

pub(super) unsafe fn is_drawn_all_the_same(view: usize, corners: [Point; 2]) -> bool {
    let picture = PICTURE.load(Relaxed);
    let through = unsafe { edges(view) };
    LOOKED.with(|cell| {
        let mut looked = cell.get();
        if looked.picture != picture || looked.through != through {
            looked.is_counted();
            looked = unsafe { looks_through(view, picture, through) };
        }
        let mut within = false;
        if let Some(wider) = &looked.wider {
            let since = looked.left_out.is_multiple_of(TIMED).then(|| unsafe { _rdtsc() });
            within = is_within(wider, &unsafe { (view as *const Four).read_unaligned() }, corners);
            looked.cycles += since.map_or(0, |since| u64::from(TIMED) * unsafe { _rdtsc() }.wrapping_sub(since));
            looked.left_out += 1;
            looked.in_the_margin += u32::from(within);
        }
        cell.set(looked);
        within && looked.drawn
    })
}

unsafe fn drawn_through() -> usize {
    unsafe { ((crate::hooks::title_tls_block() + DRAWN_THROUGH) as *const usize).read() }
}

pub(super) unsafe fn sorted(corners: *const [Point; 2], kept: unsafe fn(usize, [Point; 2]) -> bool) -> u32 {
    let original: InSight = unsafe { std::mem::transmute(ORIGINAL.load(Acquire)) };
    let given = unsafe { original(corners) };
    if given != OUT_OF_SIGHT {
        return given;
    }
    if unsafe { kept(drawn_through(), corners.read_unaligned()) } { ACROSS_AN_EDGE } else { OUT_OF_SIGHT }
}

unsafe extern "system" fn in_sight(corners: *const [Point; 2]) -> u32 {
    unsafe { sorted(corners, is_drawn_all_the_same) }
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { place_as(base, in_sight as *const () as usize) }
}

pub(super) unsafe fn place_as(base: usize, ours: usize) -> Result<(), String> {
    unsafe { coroq_loader::detour(base + IN_SIGHT, &IN_SIGHT_ENTRY, &[], ours, &ORIGINAL) }.map_err(|e| format!("title+{IN_SIGHT:#x}: {e}"))
}
