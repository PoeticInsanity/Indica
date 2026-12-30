// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::Ordering::Acquire;

use super::eye::{Point, SIDES};
use super::lens::{Lens, Margins};
use super::turning::{Axes, axes, cross, dot};
use super::{Call, IN_USE, MAIN_VIEW, Picture, TITLE, View, held, models, of_the_title, through};

const GIVEN: usize = 0xC4_B900;
const COPIED: usize = 0x25D_7E60;
pub(super) const GIVEN_TO_THE_CARD: Call = Call { at: 0xC4_B8E6, bytes: [0xE8, 0x15, 0x00, 0x00, 0x00], to: GIVEN };
pub(super) const ITS_PLANES: Call = Call { at: 0xC4_BC5D, bytes: [0xE8, 0xFE, 0xC1, 0x98, 0x01], to: COPIED };
pub(super) const PLANES_GIVEN: usize = 0x08;
const KEPT: usize = 4;
const THE_SAME: f64 = 1e-4;

type Give = unsafe extern "system" fn(usize, usize, u32) -> usize;
type Copy = unsafe extern "system" fn(usize, usize, usize, usize, usize, usize, usize) -> usize;

static LOOKED: Mutex<[Option<(Axes, Picture)>; KEPT]> = Mutex::new([None; KEPT]);
static SORTED: Mutex<[Sorted; 2]> = Mutex::new([Sorted::NONE; 2]);

thread_local! {
    static OF_THE_MAIN_VIEW: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy)]
pub(super) struct Sorted {
    times: u64,
    of_another: u64,
    asked: f64,
    given: f64,
    short: f64,
}

impl Sorted {
    const NONE: Sorted = Sorted { times: 0, of_another: 0, asked: 0.0, given: 0.0, short: 0.0 };

    fn one(&mut self, asked: Margins, given: [f64; 4], its_own: bool) {
        self.times += 1;
        self.of_another += u64::from(!its_own);
        for (asked, given) in asked.sides().map(f64::from).into_iter().zip(given) {
            self.asked += 0.25 * asked;
            self.given += 0.25 * given;
            self.short = self.short.max(asked - given);
        }
    }
}

impl fmt::Display for Sorted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Sorted { times, of_another, asked, given, short } = *self;
        let [asked, given] = [asked, given].map(|all| all / times.max(1) as f64);
        write!(
            f,
            "{times} times, {given:.2} degrees beyond each side on average for {asked:.2} looked for, {short:.2} short at the most, \
             {of_another} with the margin of another picture"
        )
    }
}

pub(super) fn since_the_last_line() -> [Sorted; 2] {
    std::mem::replace(&mut *held(&SORTED), [Sorted::NONE; 2])
}

pub(super) fn looks(along: Axes, picture: Picture) {
    let mut looked = held(&LOOKED);
    looked.rotate_right(1);
    looked[0] = Some((along, picture));
    drop(looked);
    models::another_picture(picture.models);
}

pub(super) fn picture_seen(along: &Axes) -> (Picture, bool) {
    let same = |seen: &Axes| seen.iter().flatten().zip(along.iter().flatten()).all(|(a, b)| (a - b).abs() < THE_SAME);
    let found = held(&LOOKED).iter().flatten().find(|(seen, _)| same(seen)).map(|(_, picture)| *picture);
    found.map_or_else(|| (*held(&IN_USE), false), |picture| (picture, true))
}

pub(super) unsafe extern "system" fn give(view: usize, phase: usize, kind: u32) -> usize {
    let original: Give = unsafe { std::mem::transmute(TITLE.load(Acquire) + GIVEN) };
    OF_THE_MAIN_VIEW.set(phase == unsafe { of_the_title::<usize>(MAIN_VIEW) });
    let given = unsafe { original(view, phase, kind) };
    OF_THE_MAIN_VIEW.set(false);
    given
}

pub(super) unsafe fn wider(view: usize, picture: &Picture) -> Option<View> {
    let mut copy = unsafe { through(view, Lens::of(view)?.wider(picture.margins)?) };
    if let Some(eye) = picture.eye {
        unsafe { eye.moves_the_sides_of(&raw mut copy as usize) };
    }
    Some(copy)
}

unsafe fn apart(own: usize, given: usize) -> [f64; 4] {
    let way = |planes: usize, side: usize| {
        let [x, y, z, _] = unsafe { ((planes + size_of::<Point>() * side) as *const Point).read_unaligned() };
        [x, y, z].map(f64::from)
    };
    std::array::from_fn(|side| {
        let [own, given] = [own, given].map(|planes| way(planes, side));
        let aside = cross(own, given);
        dot(aside, aside).sqrt().atan2(dot(own, given)).to_degrees()
    })
}

pub(super) unsafe extern "system" fn copy_the_planes(
    to: usize, planes: usize, camera: usize, screen: usize, place: usize, cut: usize, shown: usize,
) -> usize {
    let original: Copy = unsafe { std::mem::transmute(TITLE.load(Acquire) + COPIED) };
    if !OF_THE_MAIN_VIEW.get() {
        return unsafe { original(to, planes, camera, screen, place, cut, shown) };
    }
    let view = planes - SIDES;
    let (picture, its_own) = picture_seen(&unsafe { axes(view) });
    let wider = if picture.card { unsafe { wider(view, &picture) } } else { None };
    let looks_through = wider.as_ref().map_or(planes, |wider| &raw const *wider as usize + SIDES);
    let copied = unsafe { original(to, looks_through, camera, screen, place, cut, shown) };
    let given = unsafe { apart(planes, to + PLANES_GIVEN) };
    held(&SORTED)[usize::from(picture.card)].one(picture.margins, given, its_own);
    copied
}
