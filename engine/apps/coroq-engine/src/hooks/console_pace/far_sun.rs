// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Acquire, Ordering::Release};

use coroq_hle::clear_part::{self, Part};

use super::super::title_has;
use super::title::Title;

const PUSHES: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];
const SLICES: usize = 0x97_DB60;
const DRAW: usize = 0x111_C550;
const ENTER: usize = 0x36_9A80;
const RASTER: usize = 0x36_9E10;
const BIAS: usize = 0x505_9A00;
const LEAVE: usize = 0x500_4160;
const KNOWN: [(usize, &[u8]); 8] = [
    (SLICES, &PUSHES),
    (SLICES + 12, &[0xB8, 0x78, 0x2C, 0x00, 0x00]),
    (DRAW, &PUSHES),
    (DRAW + 12, &[0x48, 0x81, 0xEC, 0x18, 0x01, 0x00, 0x00]),
    (ENTER, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0x01, 0x44, 0x89, 0xC3, 0x89, 0xD6]),
    (RASTER, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x83, 0xF9, 0x15]),
    (BIAS, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x05]),
    (LEAVE, &[0x48, 0x83, 0xEC, 0x28, 0xE8]),
];

const LAST: usize = 3;
const FIRST_PHASE: u32 = 0x17;
const RASTER_OF_A_SLICE: i32 = 0xB;
const EVERY_SLICE: u8 = 0xF;

const WHICH: usize = 0x852_7A90;
const BLOCKS: usize = 0x84D_F910;
const BLOCK: usize = 0x3360;
const DRAWN_SLICES: usize = 0x84D_DBD4;
const MADE_SLICES: usize = 0x84D_DBE0;
const MASK: usize = 0x84D_E7DA;
const MODE: usize = 0x84D_DC34;
const FIXED: usize = 0x84D_DC3A + LAST;
const PLACED_BY_HAND: usize = 0x84D_DA40 + LAST * 0x40;

const VIEW: usize = 0x1000 + LAST * VIEW_SIZE;
const VIEW_SIZE: usize = 0x760;
const PLACE_IN_VIEW: usize = 0xF0;
const RECT_IN_VIEW: usize = 0x750;
const INVERSE: usize = 0x120 + LAST * 16;
const CENTRE: usize = 0x2D80 + LAST * 16;
const LEAST: usize = 0x2DC0 + LAST * 16;
const MOST: usize = 0x2E00 + LAST * 16;
const HALF: usize = 0x2E40 + LAST * 16;
const MIDDLE: usize = 0x2E80 + LAST * 4;
const HALF_DEPTH: usize = 0x2E90 + LAST * 4;
const TEXEL: usize = 0x2EA0 + LAST * 4;
const AXES: usize = 0x2EC0;
const MAP: usize = 0x3268;

const OBJECT_VIEWS: usize = 0xEE0;
const OBJECT_SLICES: usize = 0x49E8;
const OBJECT_BIAS: usize = 0x49F4;
const OBJECT_MASK: usize = 0x4A04;

const TURNED: f64 = 2e-4;
const MOVED: f64 = 0.02;

static SLICES_BODY: AtomicUsize = AtomicUsize::new(0);
static DRAW_BODY: AtomicUsize = AtomicUsize::new(0);
static PLACED: OnceLock<FarSun> = OnceLock::new();
static RESTS: AtomicBool = AtomicBool::new(false);
static DRAWN: AtomicBool = AtomicBool::new(false);
static CLEARED: AtomicBool = AtomicBool::new(false);

type Vector = [f32; 4];

fn dot(a: Vector, b: [f64; 3]) -> f64 {
    (0..3).map(|k| f64::from(a[k]) * b[k]).sum()
}

#[derive(Clone, Copy)]
struct Axes([Vector; 3]);

impl Axes {
    fn seen(self, place: [f64; 3]) -> [f64; 3] {
        self.0.map(|axis| dot(axis, place))
    }

    fn place(self, seen: Vector) -> [f64; 3] {
        std::array::from_fn(|k| (0..3).map(|axis| f64::from(self.0[axis][k]) * f64::from(seen[axis])).sum())
    }

    fn turned_from(self, other: Axes) -> f64 {
        let apart = |k: usize| (0..3).map(|n| f64::from(self.0[k][n] - other.0[k][n]).powi(2)).sum::<f64>().sqrt();
        (0..3).map(apart).fold(0.0, f64::max)
    }
}

fn moved(vector: Vector, by: [f64; 3]) -> Vector {
    std::array::from_fn(|k| by.get(k).map_or(vector[k], |by| (f64::from(vector[k]) + by) as f32))
}

#[derive(Clone, Copy)]
pub(super) struct FarSun(Title);

#[derive(Clone, Copy)]
struct Blocks {
    now: usize,
    before: usize,
}

impl FarSun {
    unsafe fn read<T: Copy>(self, rva: usize) -> T {
        unsafe { self.0.read(rva) }
    }

    unsafe fn blocks(self) -> Blocks {
        let which = unsafe { self.read::<u32>(WHICH) } as usize & 1;
        Blocks { now: BLOCKS + which * BLOCK, before: BLOCKS + (1 - which) * BLOCK }
    }

    unsafe fn seen_again(self, blocks: Blocks) -> [f64; 3] {
        let [now, before] = [blocks.now, blocks.before].map(|block| Axes(unsafe { self.read(block + AXES) }));
        now.seen(before.place(unsafe { self.read(blocks.before + CENTRE) }))
    }

    pub(super) unsafe fn can_be_kept(self) -> bool {
        unsafe {
            let whole = self.read::<i32>(MADE_SLICES) > LAST as i32
                && self.read::<i32>(DRAWN_SLICES) == LAST as i32 + 1
                && self.read::<u8>(MASK) & EVERY_SLICE == EVERY_SLICE;
            let by_hand = self.read::<[Vector; 4]>(PLACED_BY_HAND);
            let ordinary = self.read::<i32>(MODE) == 0
                && self.read::<u8>(FIXED) == 0
                && !by_hand.iter().all(|row| row[..3].iter().all(|value| value.is_finite()));
            whole && ordinary && self.is_near(self.blocks())
        }
    }

    unsafe fn is_near(self, blocks: Blocks) -> bool {
        unsafe {
            let both = |field: usize| [self.read::<u64>(blocks.now + field), self.read(blocks.before + field)];
            let [map, map_before] = both(MAP);
            let [corner, corner_before] = both(VIEW + RECT_IN_VIEW);
            let [size, size_before] = both(VIEW + RECT_IN_VIEW + 8);
            let [now, before] = [blocks.now, blocks.before].map(|block| Axes(self.read(block + AXES)));
            let [centre, held]: [Vector; 2] = [blocks.now, blocks.before].map(|block| self.read(block + CENTRE));
            let seen = self.seen_again(blocks);
            let away = (0..3).map(|k| (f64::from(centre[k]) - seen[k]).powi(2)).sum::<f64>().sqrt();
            let radius = f64::from(centre[3]);
            map != 0
                && (map, corner, size) == (map_before, corner_before, size_before)
                && now.turned_from(before) <= TURNED
                && radius > 0.0
                && away <= MOVED * radius
                && (f64::from(held[3]) - radius).abs() <= MOVED * radius
        }
    }

    pub(super) unsafe fn keep(self) {
        unsafe {
            let blocks = self.blocks();
            let [now, before] = [blocks.now, blocks.before].map(|block| Axes(self.read(block + AXES)));
            let held: Vector = self.read(blocks.before + CENTRE);
            let seen = self.seen_again(blocks);
            let by: [f64; 3] = std::array::from_fn(|k| seen[k] - f64::from(held[k]));
            let place: Vector = self.read(blocks.before + VIEW + PLACE_IN_VIEW);
            let depth = |axes: Axes| dot(axes.0[2], std::array::from_fn(|k| f64::from(place[k])));
            let middle = f64::from(self.read::<f32>(blocks.before + MIDDLE)) + depth(now) - depth(before);
            self.copy::<[u8; VIEW_SIZE]>(blocks, VIEW);
            [INVERSE, HALF].into_iter().for_each(|field| self.copy::<Vector>(blocks, field));
            [HALF_DEPTH, TEXEL].into_iter().for_each(|field| self.copy::<f32>(blocks, field));
            for field in [CENTRE, LEAST, MOST] {
                self.0.write(blocks.now + field, moved(self.read(blocks.before + field), by));
            }
            self.0.write(blocks.now + MIDDLE, middle as f32);
        }
    }

    unsafe fn copy<T: Copy>(self, blocks: Blocks, field: usize) {
        unsafe { self.0.write(blocks.now + field, self.read::<T>(blocks.before + field)) };
    }

    pub(super) fn holds(self) -> bool {
        [&DRAWN, &CLEARED].map(|done| done.swap(false, Acquire)) == [true; 2]
    }

    pub(super) fn rests(self, rests: bool) {
        RESTS.store(rests, Release);
    }

    unsafe fn pass_by(self, object: usize) {
        let at = |rva: usize| self.0.0 + rva;
        let bias = |k: usize| unsafe { ((object + OBJECT_BIAS + 4 * k) as *const u32).read() };
        unsafe {
            std::mem::transmute::<usize, extern "system" fn(usize, u32, u8)>(at(ENTER))(object, FIRST_PHASE + LAST as u32, 0);
            std::mem::transmute::<usize, extern "system" fn(i32)>(at(RASTER))(RASTER_OF_A_SLICE);
            std::mem::transmute::<usize, extern "system" fn(u32, u32, u32)>(at(BIAS))(bias(0), bias(1), bias(2));
            std::mem::transmute::<usize, extern "system" fn()>(at(LEAVE))();
        }
    }
}

fn above([x, y, width, height]: Vector) -> Option<Part> {
    let sizes = [y, width, height].map(|size| size as u32);
    let whole = x == 0.0 && [y, width, height] == sizes.map(|size| size as f32) && sizes.iter().all(|&size| size != 0);
    let [y, width, height] = sizes;
    (whole && y == height * LAST as u32)
        .then(|| Part { of: [width, y + height], rect: Some([0, 0, width as i32, y as i32]) })
}

unsafe fn others(object: usize) -> Option<Part> {
    let slices = unsafe { ((object + OBJECT_SLICES) as *const i32).read() };
    let mask = unsafe { ((object + OBJECT_MASK) as *const u8).read() };
    let rect = unsafe { ((object + OBJECT_VIEWS + LAST * VIEW_SIZE + RECT_IN_VIEW) as *const Vector).read_unaligned() };
    let every = slices == LAST as i32 + 1 && mask & EVERY_SLICE == EVERY_SLICE;
    every.then(|| above(rect)).flatten()
}

extern "system" fn slices(view: usize, scene: usize) {
    let original: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(SLICES_BODY.load(Acquire)) };
    original(view, scene);
    if let Some(&sun) = PLACED.get() {
        super::far_sun_made(sun);
    }
}

extern "system" fn draw(object: usize, slice: u32) {
    let original: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(DRAW_BODY.load(Acquire)) };
    let (Some(&sun), Some(others)) = (PLACED.get(), unsafe { others(object) }) else { return original(object, slice) };
    let rests = RESTS.load(Acquire);
    match slice as usize {
        0 => {
            let part = Part { rect: others.rect.filter(|_| rests), ..others };
            CLEARED.store(clear_part::only(part, || original(object, slice)).1, Release);
        }
        LAST => {
            if rests { unsafe { sun.pass_by(object) } } else { original(object, slice) }
            DRAWN.store(true, Release);
        }
        _ => original(object, slice),
    }
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    let hooks = [(SLICES, slices as *const () as usize, &SLICES_BODY), (DRAW, draw as *const () as usize, &DRAW_BODY)];
    for (rva, hook, body) in hooks {
        unsafe { coroq_loader::detour(base + rva, &PUSHES, &[], hook, body) }.map_err(|e| format!("title+{rva:#x}: {e}"))?;
    }
    let _ = PLACED.set(FarSun(Title(base)));
    Ok(())
}

pub(super) fn placed() -> Option<FarSun> {
    PLACED.get().copied()
}

#[cfg(test)]
pub(super) mod for_test {
    use std::sync::Mutex;

    use super::super::super::title_image::write;
    use super::*;

    pub(in super::super) const PAGES: [std::ops::Range<usize>; 7] = [
        0x36_9000..0x36_A000,
        0x97_D000..0x97_E000,
        0x111_C000..0x111_D000,
        0x500_4000..0x500_5000,
        0x505_9000..0x505_A000,
        0x84D_D000..0x84E_7000,
        0x852_7000..0x852_8000,
    ];
    pub(in super::super) const RECT: Vector = [0.0, 6144.0, 2048.0, 2048.0];
    pub(in super::super) const ABOVE: Option<[i32; 4]> = Some([0, 0, 2048, 6144]);
    const POPS: [u8; 13] = [0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0xC3];

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(in super::super) enum Done {
        Made,
        Drawn(u32),
        Cleared(Option<[i32; 4]>),
        Entered(u32, u8),
        Raster(i32),
        Bias([u32; 3]),
        Left,
    }

    static DONE: Mutex<Vec<Done>> = Mutex::new(Vec::new());

    fn done(what: Done) {
        DONE.lock().unwrap_or_else(|e| e.into_inner()).push(what);
    }

    pub(in super::super) fn taken() -> Vec<Done> {
        std::mem::take(&mut DONE.lock().unwrap_or_else(|e| e.into_inner()))
    }

    extern "system" fn made(_: usize, _: usize) {
        done(Done::Made);
    }

    extern "system" fn drawn(_: usize, slice: u32) {
        done(Done::Drawn(slice));
        if slice == 0 {
            done(Done::Cleared(clear_part::of_a_whole_clear(|| Some([2048, 8192]))));
        }
    }

    extern "system" fn entered(_: usize, phase: u32, first: u8) {
        done(Done::Entered(phase, first));
    }

    extern "system" fn raster(state: i32) {
        done(Done::Raster(state));
    }

    extern "system" fn bias(a: u32, b: u32, c: u32) {
        done(Done::Bias([a, b, c]));
    }

    extern "system" fn left() {
        done(Done::Left);
    }

    pub(in super::super) fn calls(function: usize) -> Vec<u8> {
        [&[0xFF, 0x15, 2, 0, 0, 0, 0xEB, 8][..], &(function as u64).to_le_bytes()].concat()
    }

    pub(in super::super) fn at_work(base: usize) {
        let put = |rva: usize, parts: &[&[u8]]| write(base + rva, &parts.concat());
        KNOWN.into_iter().for_each(|(rva, bytes)| put(rva, &[bytes]));
        let [bytes_of_slices, bytes_of_draw] = [KNOWN[1].1.len(), KNOWN[3].1.len()].map(|len| 12 + len);
        let room = |bytes: u8| [0x48, 0x83, 0xEC, bytes];
        let made = calls(made as *const () as usize);
        put(SLICES + bytes_of_slices, &[&room(8), &made, &[0x48, 0x83, 0xC4, 8], &POPS]);
        let drawn = calls(drawn as *const () as usize);
        put(DRAW + bytes_of_draw, &[&drawn, &[0x48, 0x81, 0xC4, 0x18, 1, 0, 0], &POPS]);
        let back = [0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3];
        put(ENTER + KNOWN[4].1.len(), &[&calls(entered as *const () as usize), &back]);
        let long_back = [0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0x41, 0x5F, 0xC3];
        put(RASTER + KNOWN[5].1.len(), &[&calls(raster as *const () as usize), &long_back]);
        put(BIAS + KNOWN[6].1.len(), &[&[0; 4], &calls(bias as *const () as usize), &back]);
        let leaves = [0x48, 0xB8].into_iter().chain((left as *const () as u64).to_le_bytes()).chain([0xFF, 0xE0]);
        put(LEAVE + 5, &[&11i32.to_le_bytes(), &[0x48, 0x83, 0xC4, 0x28, 0xC3], &[0xCC; 6], &leaves.collect::<Vec<_>>()]);
        let sun = FarSun(Title(base));
        unsafe {
            for (which, value) in [(MADE_SLICES, 4), (DRAWN_SLICES, 4), (WHICH, 0)] {
                sun.0.write::<i32>(which, value);
            }
            sun.0.write::<u8>(MASK, 0xFF);
            sun.0.write::<[Vector; 4]>(PLACED_BY_HAND, [[f32::NAN; 4]; 4]);
        }
    }

    pub(in super::super) fn object() -> Vec<u32> {
        let mut object = vec![0u32; OBJECT_MASK / 4 + 1];
        object[OBJECT_SLICES / 4] = 4;
        object[OBJECT_MASK / 4] = 0xFF;
        (0..3).for_each(|k| object[OBJECT_BIAS / 4 + k] = 70 + k as u32);
        let rect = (OBJECT_VIEWS + LAST * VIEW_SIZE + RECT_IN_VIEW) / 4;
        (0..4).for_each(|k| object[rect + k] = RECT[k].to_bits());
        object
    }

    pub(in super::super) fn turned(angle: f64) -> [[f32; 4]; 3] {
        let (sin, cos) = angle.sin_cos();
        let axes = [[0.8 * cos, 0.8 * sin, 0.6], [-sin, cos, 0.0], [-0.6 * cos, -0.6 * sin, 0.8]];
        axes.map(|axis| [axis[0] as f32, axis[1] as f32, axis[2] as f32, 0.0])
    }

    pub(in super::super) struct Slice {
        pub(in super::super) mark: u8,
        pub(in super::super) camera: [f64; 3],
        pub(in super::super) angle: f64,
        pub(in super::super) radius: f64,
    }

    impl Slice {
        fn centre(&self) -> [f64; 3] {
            [self.camera[0] + 250.0, self.camera[1], self.camera[2] - 20.0]
        }

        pub(in super::super) unsafe fn made(&self, base: usize) {
            let sun = FarSun(Title(base));
            let axes = Axes(turned(self.angle));
            let seen = axes.seen(self.centre());
            let all = |by: f64| -> Vector { std::array::from_fn(|k| seen.get(k).map_or(self.radius, |s| s + by) as f32) };
            let place: Vector = std::array::from_fn(|k| self.camera.get(k).copied().unwrap_or(1.0) as f32);
            let depth = axes.seen(self.camera)[2] + 1500.0;
            unsafe {
                let now = sun.blocks().now;
                sun.0.write(now + VIEW, [self.mark; VIEW_SIZE]);
                sun.0.write(now + VIEW + PLACE_IN_VIEW, place);
                sun.0.write(now + VIEW + RECT_IN_VIEW, RECT);
                sun.0.write(now + AXES, axes);
                sun.0.write(now + CENTRE, all(0.0));
                sun.0.write(now + LEAST, all(-self.radius));
                sun.0.write(now + MOST, all(self.radius));
                [INVERSE, HALF].into_iter().for_each(|field| sun.0.write(now + field, [f32::from(self.mark); 4]));
                [HALF_DEPTH, TEXEL].into_iter().for_each(|field| sun.0.write(now + field, f32::from(self.mark)));
                sun.0.write(now + MIDDLE, depth as f32);
                sun.0.write(now + MAP, 0x1234_5678u64);
            }
        }

        pub(in super::super) unsafe fn is_what_is_read(&self, base: usize, angle: f64) -> bool {
            let sun = FarSun(Title(base));
            let axes = Axes(turned(angle));
            let near = |a: f64, b: f64| (a - b).abs() < 2e-3;
            let seen = axes.seen(self.centre());
            unsafe {
                let now = sun.blocks().now;
                let marked = |field: usize| sun.read::<f32>(now + field) == f32::from(self.mark);
                let moved = |field: usize, by: f64| {
                    let vector: Vector = sun.read(now + field);
                    (0..3).all(|k| near(f64::from(vector[k]), seen[k] + by)) && f64::from(vector[3]) == self.radius
                };
                sun.read::<u8>(now + VIEW) == self.mark
                    && sun.read::<Vector>(now + VIEW + RECT_IN_VIEW) == RECT
                    && [INVERSE, HALF, HALF_DEPTH, TEXEL].into_iter().all(marked)
                    && moved(CENTRE, 0.0)
                    && moved(LEAST, -self.radius)
                    && moved(MOST, self.radius)
                    && near(f64::from(sun.read::<f32>(now + MIDDLE)), axes.seen(self.camera)[2] + 1500.0)
            }
        }
    }

    pub(in super::super) fn slices(base: usize) {
        let code: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(base + SLICES) };
        code(1, 2);
    }

    pub(in super::super) fn flips(base: usize) {
        let sun = FarSun(Title(base));
        unsafe { sun.0.write::<u32>(WHICH, sun.read::<u32>(WHICH) ^ 1) };
    }

    pub(in super::super) fn draws(base: usize, object: &[u32]) {
        let code: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(base + DRAW) };
        (0..4).for_each(|slice| code(object.as_ptr() as usize, slice));
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::{assert_aims, assert_holds, with_pages, write};
    use super::for_test::{PAGES, RECT, Slice, at_work, flips, object, turned};
    use super::*;

    #[test]
    fn the_title_is_as_it_was_read() {
        KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
        assert_aims(&[
            (SLICES, 0x97_DB4E, 0),
            (WHICH, 0x97_DBD6, 0),
            (BLOCKS - 0x2F50, 0x97_DBDD, 0),
            (MODE, 0x97_DC11, 1),
            (MADE_SLICES, 0x97_DC4C, 0),
            (DRAWN_SLICES, 0x97_DC68, 0),
            (PLACED_BY_HAND - LAST * 0x40, 0x97_E10F, 0),
            (MASK, 0x7B_5173, 0),
            (DRAW, 0x111_C541, 0),
            (ENTER, 0x111_C57B, 0),
            (RASTER, 0x111_C585, 0),
            (BIAS, 0x111_C59F, 0),
            (LEAVE, 0x111_C6D0, 0),
        ]);
        let field = |offset: usize| (offset as u32).to_le_bytes();
        let block = |offset: usize, slice: usize| field(0x2F50 + offset - LAST * slice);
        let places: [(usize, &[u8], [u8; 4]); 17] = [
            (0x97_DBEC, &[0x4C, 0x69, 0xE0], field(BLOCK)),
            (0x97_DBF3, &[0x4B, 0x8D, 0xB4, 0x3C], field(0x2F50)),
            (0x97_DC1D, &[0x48, 0x89, 0x86], field(MAP)),
            (0x97_E753, &[0xC4, 0xA1, 0x7A, 0x11, 0x94, 0x2F], block(TEXEL, 4)),
            (0x97_E75D, &[0xC4, 0xA1, 0x78, 0x29, 0xA4, 0xAF], block(CENTRE, 16)),
            (0x97_E767, &[0xC4, 0xA1, 0x78, 0x29, 0x9C, 0xAF], block(LEAST, 16)),
            (0x97_E783, &[0xC4, 0xA1, 0x78, 0x29, 0xA4, 0xAF], block(MOST, 16)),
            (0x97_E78D, &[0xC4, 0xA1, 0x78, 0x29, 0x9C, 0xAF], block(HALF, 16)),
            (0x97_E797, &[0xC4, 0xA1, 0x7A, 0x11, 0x8C, 0x2F], block(HALF_DEPTH, 4)),
            (0x97_E7A1, &[0xC4, 0xA1, 0x7A, 0x11, 0x84, 0x2F], block(MIDDLE, 4)),
            (0x97_EC02, &[0xC5, 0xF8, 0x29, 0x86], field(INVERSE)),
            (0x97_F740, &[0xC5, 0xFC, 0x11, 0x86], field(AXES)),
            (0x98_0FE4, &[0x41, 0x80, 0xBC, 0x2D], field(FIXED - LAST - (BLOCKS - 0x2F50))),
            (0x7B_520C, &[0x4C, 0x8D, 0xB6], field(OBJECT_VIEWS)),
            (0x111_C5AD, &[0x41, 0x0F, 0xB6, 0x84, 0x06], field(OBJECT_MASK)),
            (0x111_C614, &[0x41, 0x8B, 0xAE], field(OBJECT_SLICES)),
            (0x111_C589, &[0x41, 0x8B, 0x8E], field(OBJECT_BIAS)),
        ];
        for (at, code, offset) in places {
            assert_holds(at, &[code, &offset].concat());
        }
        let first_view = 4 * 0xFD4u32;
        assert_holds(0x97_E107, &[&[0xBB][..], &(first_view / 4).to_le_bytes()].concat());
        assert_holds(0x97_E800, &[&[0x48, 0x81, 0xC3][..], &(VIEW_SIZE as u32 / 4).to_le_bytes()].concat());
        assert_eq!(first_view as usize + LAST * VIEW_SIZE, 0x2F50 + VIEW);
        assert_holds(0x97_E6C8, &[&[0xC4, 0xE2, 0x79, 0x18, 0x94, 0x9F][..], &field(PLACE_IN_VIEW)].concat());
        assert_holds(0x7B_528F, &[&[0xC5, 0xF8, 0x29, 0x84, 0x24][..], &field(0x50 + RECT_IN_VIEW)].concat());
        assert_holds(0x111_C577, &[0x8D, 0x57, FIRST_PHASE as u8]);
        assert_holds(0x111_C57F, &[&[0xB9][..], &RASTER_OF_A_SLICE.to_le_bytes()].concat());
    }

    fn two_pictures(before: Slice, now: Slice) -> (FarSun, usize) {
        let base = with_pages(PAGES[6].end, &PAGES);
        at_work(base);
        unsafe { before.made(base) };
        flips(base);
        unsafe { now.made(base) };
        (FarSun(Title(base)), base)
    }

    const BEFORE: Slice = Slice { mark: 1, camera: [3210.0, -2875.5, 31.0], angle: 0.4, radius: 221.0 };

    fn next(mark: u8, by: f64, turn: f64) -> Slice {
        let [x, y, z] = BEFORE.camera;
        Slice { mark, camera: [x + by, y - by, z], angle: BEFORE.angle + turn, radius: BEFORE.radius }
    }

    #[test]
    fn the_slice_before_is_kept_and_told_in_the_axes_of_this_picture() {
        for (by, turn) in [(0.0, 0.0), (0.6, 0.0), (0.6, 3e-5), (2.5, -1.2e-4)] {
            let (sun, base) = two_pictures(BEFORE, next(2, by, turn));
            unsafe {
                assert!(sun.can_be_kept(), "{by} {turn}");
                let blocks = sun.blocks();
                let axes: Axes = sun.read(blocks.now + AXES);
                sun.keep();
                assert!(BEFORE.is_what_is_read(base, BEFORE.angle + turn), "{by} {turn}");
                assert_eq!(sun.read::<Axes>(blocks.now + AXES).0, axes.0, "the day's own axes stay");
                assert!(BEFORE.is_what_is_read(base, BEFORE.angle + turn), "keeping twice is keeping once");
            }
        }
    }

    #[test]
    fn a_point_of_the_ground_falls_on_the_same_dot_of_the_map() {
        let (sun, _) = two_pictures(BEFORE, next(2, 0.6, 6e-5));
        let (old, new) = (Axes(turned(BEFORE.angle)), Axes(turned(BEFORE.angle + 6e-5)));
        unsafe {
            sun.keep();
            let blocks = sun.blocks();
            let centre = |block: usize| sun.read::<Vector>(block + CENTRE);
            for point in [[3460.0, -2875.0, 11.0], [3640.0, -2760.0, 40.0], [3300.0, -3050.0, 5.0]] {
                let on_the_map = |axes: Axes, block: usize| {
                    let (seen, centre) = (axes.seen(point), centre(block));
                    [0, 1].map(|k| (seen[k] - f64::from(centre[k])) / 442.0 * 2048.0)
                };
                let [then, now] = [on_the_map(old, blocks.before), on_the_map(new, blocks.now)];
                assert!((0..2).all(|k| (then[k] - now[k]).abs() < 0.1), "{then:?} {now:?}");
            }
        }
    }

    #[test]
    fn a_slice_that_went_away_or_changed_is_made_again() {
        let kept = |now: Slice, change: &dyn Fn(FarSun)| {
            let (sun, _) = two_pictures(BEFORE, now);
            change(sun);
            unsafe { sun.can_be_kept() }
        };
        let same = |_: FarSun| ();
        assert!(kept(next(2, 0.6, 3e-5), &same));
        assert!(!kept(next(2, 3.5, 0.0), &same), "a camera that jumped");
        assert!(!kept(next(2, 0.0, 3e-4), &same), "an hour that jumped");
        assert!(!kept(Slice { radius: 230.0, ..next(2, 0.0, 0.0) }, &same), "a lens that zooms");
        let set = |rva: usize, value: u8| kept(next(2, 0.6, 3e-5), &move |sun| unsafe { sun.0.write(rva, value) });
        assert!(!set(MADE_SLICES, 3) && !set(DRAWN_SLICES, 3) && !set(DRAWN_SLICES, 2), "fewer slices");
        assert!(!set(MASK, 0x7) && !set(MASK, 0xE), "slices the title leaves out itself");
        assert!(!set(MODE, 1) && !set(MODE, 2) && !set(FIXED, 1), "slices the title places for a scene");
        let block = |field: usize| move |sun: FarSun| unsafe { sun.0.write(sun.blocks().now + field, 0u32) };
        assert!(!kept(next(2, 0.6, 3e-5), &block(MAP)), "another map");
        assert!(!kept(next(2, 0.6, 3e-5), &block(VIEW + RECT_IN_VIEW + 8)), "another size");
        let by_hand = |sun: FarSun| unsafe { sun.0.write(PLACED_BY_HAND, [[1.0f32, 0.0, 0.0, f32::NAN]; 4]) };
        assert!(!kept(next(2, 0.6, 3e-5), &by_hand), "a slice placed by hand");
    }

    #[test]
    fn the_part_above_the_last_slice_is_cleared_and_nothing_else() {
        let part = |width: i32, height: i32| {
            let of = [width as u32, 4 * height as u32];
            Some(Part { of, rect: Some([0, 0, width, 3 * height]) })
        };
        assert_eq!(above(RECT), part(2048, 2048));
        assert_eq!(above([0.0, 3072.0, 1024.0, 1024.0]), part(1024, 1024));
        for other in [[1.0, 6144.0, 2048.0, 2048.0], [0.0, 4096.0, 2048.0, 2048.0], [0.0, 0.0, 0.0, 0.0], [0.0, 6144.0, f32::NAN, 2048.0]] {
            assert_eq!(above(other), None, "{other:?}");
        }
        let with = |field: usize, value: u32| {
            let mut object = object();
            object[field / 4] = value;
            unsafe { others(object.as_ptr() as usize) }
        };
        assert_eq!(with(0, 0), part(2048, 2048));
        assert_eq!([with(OBJECT_SLICES, 3), with(OBJECT_MASK, 0x7), with(OBJECT_MASK, 0)], [None; 3]);
        write(&raw const *Box::leak(Box::new(0u8)) as usize, &[1]);
    }
}
