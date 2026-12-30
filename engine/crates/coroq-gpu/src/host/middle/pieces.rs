// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use super::ahead::{back, laid_over, within};
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::presentation::between::Patch;

const SWITCH: &str = "COROQ_VIEW_MARGIN_PIECES";
const OF_OBJECTS: &str = "104640cfaf62c06c";
const OF_PIECES: &str = "4fb416369fc50b6e";

const LENS: usize = 0x40;
const ALONG: usize = 11;
const AWAY: usize = 15;
pub(crate) const LEAST: u32 = 0x1A0;

const KEPT: usize = 8;
const THE_SAME: f32 = 1e-4;
const SAME_SCALE: f64 = 2e-3;
const WIDEST: f64 = 85.0;
const FLATTEST: f64 = 0.1;

static LOOKED: Mutex<VecDeque<Look>> = Mutex::new(VecDeque::new());
static BEYOND: AtomicBool = AtomicBool::new(false);
static SORTED: Mutex<Sorted> = Mutex::new(Sorted::NONE);

type Turn = [[f32; 3]; 3];

#[derive(Clone, Copy, Debug)]
struct Look {
    turn: Turn,
    scale: Option<[f64; 2]>,
    sides: [f32; 4],
    eye: f32,
}

impl Look {
    fn is_from(&self, turn: &Turn) -> bool {
        self.turn.iter().flatten().zip(turn.iter().flatten()).all(|(a, b)| (a - b).abs() < THE_SAME)
    }

    fn goes_beyond(&self) -> bool {
        self.sides.iter().chain([&self.eye]).any(|by| *by > 0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Given {
    Wider { degrees: f32, its_own: bool },
    WithoutAMargin,
    OfAnotherView,
    Refused(&'static str),
}

#[derive(Clone, Copy)]
struct Sorted {
    wider: u64,
    of_another: u64,
    widest: f32,
    without: u64,
    others: u64,
    refused: u64,
    why: Option<&'static str>,
    turned: u64,
    by: f64,
}

impl Sorted {
    const NONE: Sorted = Sorted { wider: 0, of_another: 0, widest: 0.0, without: 0, others: 0, refused: 0, why: None, turned: 0, by: 0.0 };
}

impl fmt::Display for Sorted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Sorted { wider, of_another, widest, without, others, refused, why, turned, by } = *self;
        write!(
            f,
            "the pieces of objects sorted {wider} times as far as the title looked, {widest:.1} degrees beyond the picture on the widest \
             side, {of_another} of them with the margin of another picture; {without} times without a margin; {others} times for another \
             view; {refused} refused"
        )?;
        why.map_or(Ok(()), |why| write!(f, " (the last one: {why})"))?;
        write!(f, "; {turned} of them turned by the hand once copied, {by:.1} degrees at most")
    }
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn sorts(program: &str) -> bool {
    #[cfg(test)]
    if for_test::is_one(program) {
        return true;
    }
    [OF_OBJECTS, OF_PIECES].contains(&program)
}

pub(crate) fn takes_the_eye(program: &str) -> bool {
    program == OF_PIECES
}

fn is_asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let said = std::env::var(SWITCH).unwrap_or_default();
        let asked = matches!(said.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes");
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: the card sorts the pieces of an object as far as the title looked for it ({SWITCH}=0: by the \
                 edges of the title's own image)"
            );
        }
        asked
    })
}

pub(crate) fn go_as_far() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    is_asked() && (BEYOND.load(Relaxed) || super::for_test("pieces are always copied")) && TURNS.on()
}

pub fn title_looks_from(turn: [[f32; 3]; 3], scale: Option<[f64; 2]>, sides: [f32; 4], eye: f32) {
    if is_asked() {
        let mut looked = held(&LOOKED);
        looks(&mut looked, Look { turn, scale, sides, eye });
        BEYOND.store(looked.iter().any(Look::goes_beyond), Relaxed);
    }
}

fn looks(looked: &mut VecDeque<Look>, look: Look) {
    looked.truncate(KEPT - 1);
    looked.push_front(look);
}

pub fn pieces_sorted_since_the_last_line() -> Option<String> {
    is_asked().then(|| std::mem::replace(&mut *held(&SORTED), Sorted::NONE).to_string())
}

pub(crate) fn counts(given: Given) {
    let mut sorted = held(&SORTED);
    match given {
        Given::Wider { degrees, its_own } => {
            sorted.wider += 1;
            sorted.of_another += u64::from(!its_own);
            sorted.widest = sorted.widest.max(degrees);
        }
        Given::WithoutAMargin => sorted.without += 1,
        Given::OfAnotherView => sorted.others += 1,
        Given::Refused(why) => {
            sorted.refused += 1;
            sorted.why = Some(why);
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Own {
    pub(crate) from: u64,
    pub(crate) to: usize,
    pub(crate) len: usize,
    pub(crate) takes_the_eye: bool,
}

impl Own {
    pub(crate) unsafe fn copies(self) {
        let mut block = vec![0; self.len];
        if !crate::host::read_title(self.from as *const u8, &mut block) {
            crate::host::copy_mapped(self.to as *mut u8, self.from as *const u8, self.len, false);
            return counts(Given::Refused("what it sees through could not be read"));
        }
        let title = turned_by(&block);
        let given = widens(&held(&LOOKED), &title, &mut block, self.takes_the_eye);
        unsafe { self.is_given(&block) };
        counts(given);
    }

    unsafe fn follows(self, laid: &[Patch]) {
        let laid = within(laid, self.from, self.from + self.len as u64);
        let mut title = vec![0; self.len];
        if laid.is_empty() || !crate::host::read_title(self.from as *const u8, &mut title) {
            return;
        }
        let mut block = title.clone();
        laid_over(&laid.iter().map(back).collect::<Vec<_>>(), self.from, &mut title);
        laid_over(laid, self.from, &mut block);
        let [was, now] = [&title, &block].map(|block| turned_by(block));
        if was == now {
            return;
        }
        widens(&held(&LOOKED), &was, &mut block, self.takes_the_eye);
        unsafe { self.is_given(&block) };
        let mut sorted = held(&SORTED);
        sorted.turned += 1;
        sorted.by = sorted.by.max(apart(&was, &now));
    }

    unsafe fn is_given(self, block: &[u8]) {
        unsafe { std::ptr::copy_nonoverlapping(block.as_ptr(), self.to as *mut u8, self.len) };
    }
}

pub(super) fn follow_the_hand(runs: &[&HostList], laid: &[Patch]) {
    if !laid.is_empty() && !super::for_test("pieces stay") {
        for run in runs {
            run.deferred().views_of_their_own.iter().for_each(|own| unsafe { own.follows(laid) });
        }
    }
}

pub(crate) fn holds_a_view_looked_from(at: u64) -> bool {
    let mut turn = [0; LENS];
    crate::host::read_title(at as *const u8, &mut turn) && held(&LOOKED).iter().any(|look| look.is_from(&turned_by(&turn)))
}

fn turned_by(block: &[u8]) -> Turn {
    from_fn(|row| from_fn(|k| number(block, 16 * row + 4 * k)))
}

fn number(block: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(from_fn(|k| block[at + k]))
}

fn put(block: &mut [u8], cell: usize, number: f64) {
    block[LENS + 4 * cell..][..4].copy_from_slice(&(number as f32).to_le_bytes());
}

fn apart(one: &Turn, other: &Turn) -> f64 {
    let along = (0..3).map(|row| f64::from(one[row][2]) * f64::from(other[row][2])).sum::<f64>();
    along.clamp(-1.0, 1.0).acos().to_degrees()
}

fn once_turned([title, now]: [&Turn; 2], along: f64, [left, right, up, down]: [f64; 4]) -> [f64; 4] {
    let most = WIDEST.to_radians().tan();
    [[-left, up], [right, up], [-left, -down], [right, -down]].into_iter().fold([0.0; 4], |reach, [x, y]| {
        let way: [f64; 3] = from_fn(|row| [x, y, along].iter().zip(title[row]).map(|(seen, axis)| seen * f64::from(axis)).sum());
        let [x, y, z]: [f64; 3] = from_fn(|k| way.iter().zip(now).map(|(way, row)| way * f64::from(row[k])).sum());
        let ahead = (along * z).max(FLATTEST);
        from_fn(|side| reach[side].max(([-x, x, y, -y][side] / ahead).min(most)))
    })
}

fn margin(looked: &VecDeque<Look>, turn: &Turn, scale: [f64; 2]) -> Option<(Look, bool)> {
    if let Some(look) = looked.iter().find(|look| look.is_from(turn)) {
        return Some((*look, true));
    }
    let through = |look: &&Look| {
        look.scale.is_some_and(|known| known.iter().zip(scale).all(|(known, scale)| (known - scale).abs() <= SAME_SCALE * known.abs()))
    };
    let widest = |all: Look, look: &Look| Look { sides: from_fn(|side| all.sides[side].max(look.sides[side])), eye: all.eye.max(look.eye), ..all };
    let first = *looked.iter().find(through)?;
    Some((looked.iter().filter(through).fold(first, widest), false))
}

fn widens(looked: &VecDeque<Look>, title: &Turn, block: &mut [u8], takes_the_eye: bool) -> Given {
    if block.len() < LEAST as usize {
        return Given::Refused("what it sees through is shorter than the one known");
    }
    let lens: [f64; 16] = from_fn(|cell| f64::from(number(block, LENS + 4 * cell)));
    let along = lens[ALONG];
    if lens[AWAY] != 0.0 || (along.abs() - 1.0).abs() > 1e-3 {
        return Given::OfAnotherView;
    }
    let scale = [lens[0], lens[5]];
    let Some((look, its_own)) = margin(looked, title, scale) else {
        return Given::OfAnotherView;
    };
    if look.sides.iter().all(|side| *side <= 0.0) {
        return Given::WithoutAMargin;
    }
    let is_known = scale.iter().all(|scale| *scale > 0.0) && [1, 2, 3, 4, 6, 7, 12, 13].iter().all(|&cell| lens[cell] == 0.0);
    if !is_known || !lens.iter().all(|cell| cell.is_finite()) {
        return Given::Refused("its lens is not of the kind known");
    }
    let off = [8, 9].map(|cell| -lens[cell] / along);
    let edges = [(1.0 - off[0]) / scale[0], (1.0 + off[0]) / scale[0], (1.0 + off[1]) / scale[1], (1.0 - off[1]) / scale[1]];
    let turned = |edge: f64, by: f32| (edge.atan() + f64::from(by.max(0.0)).to_radians()).min(WIDEST.to_radians()).tan().max(edge);
    let looked_for = once_turned([title, &turned_by(block)], along, from_fn(|side| turned(edges[side], look.sides[side])));
    let [left, right, up, down] = from_fn(|side| looked_for[side].max(edges[side]));
    let across = [(left, right), (down, up)].map(|(low, high)| (2.0 / (low + high), (high - low) / (high + low)));
    for (axis, (scale, off)) in across.into_iter().enumerate() {
        put(block, [0, 5][axis], scale);
        put(block, 8 + axis, -off * along);
    }
    if takes_the_eye && look.eye.is_finite() && look.eye > 0.0 {
        let long = across.map(|(scale, off)| scale.hypot(along.abs() + off.abs())).into_iter().fold(0.0, f64::max);
        put(block, AWAY, f64::from(look.eye) * long);
    }
    Given::Wider { degrees: look.sides.into_iter().fold(0.0, f32::max), its_own }
}

#[cfg(test)]
pub(crate) mod for_test {
    use std::sync::Mutex;

    static SORTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

    pub(crate) fn sorts(program: &str) {
        super::held(&SORTS).push(program.to_owned());
    }

    pub(super) fn is_one(program: &str) -> bool {
        super::held(&SORTS).iter().any(|known| known == program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widens(looked: &VecDeque<Look>, block: &mut [u8], takes_the_eye: bool) -> Given {
        super::widens(looked, &turned_by(block), block, takes_the_eye)
    }

    const SIGHT: usize = 0x160;
    const EVERY_SIDE: [[f32; 4]; 4] = [[21.0, 2.0, 2.0, 2.0], [2.0, 34.0, 6.0, 2.0], [2.0, 2.0, 2.0, 12.0], [4.0; 4]];

    fn turned(across: f64, above: f64) -> Turn {
        let ((a, b), (c, d)) = (across.to_radians().sin_cos(), above.to_radians().sin_cos());
        let [right, up, back] = [[b, a, 0.0], [a * c, -b * c, d], [a * d, -b * d, -c]];
        from_fn(|k| [right[k], up[k], back[k]].map(|number| number as f32))
    }

    fn seen(turn: Turn, [x, y]: [f64; 2], off: [f64; 2], along: f64) -> Vec<u8> {
        let mut block: Vec<u8> = (0..0x300).map(|k| k as u8).collect();
        for (row, numbers) in turn.iter().enumerate() {
            for (k, number) in numbers.iter().chain([&0.0]).enumerate() {
                block[16 * row + 4 * k..][..4].copy_from_slice(&number.to_le_bytes());
            }
        }
        for (k, number) in [3.0f32, -2.0, 7.0, 1.0].iter().enumerate() {
            block[0x30 + 4 * k..][..4].copy_from_slice(&number.to_le_bytes());
        }
        for cell in 0..16 {
            put(&mut block, cell, 0.0);
        }
        for (cell, number) in [(0, x), (5, y), (8, off[0]), (9, off[1]), (ALONG, along), (14, 0.1)] {
            put(&mut block, cell, number);
        }
        block
    }

    fn is_kept(block: &[u8], at: [f64; 3], reach: f64) -> bool {
        let lens = |cell: usize| f64::from(number(block, LENS + 4 * cell));
        let past = |axis: usize, sign: f64| {
            let plane: [f64; 4] = from_fn(|row| lens(4 * row + 3) + sign * lens(4 * row + axis));
            let long = plane.iter().map(|one| one * one).sum::<f64>().sqrt();
            (plane[0] * at[0] + plane[1] * at[1] + plane[2] * at[2] + plane[3]) / long
        };
        [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)].into_iter().all(|(axis, sign)| past(axis, sign) >= -reach)
    }

    fn at(across: f64, above: f64, along: f64) -> [f64; 3] {
        [40.0 * across.to_radians().tan(), 40.0 * above.to_radians().tan(), 40.0 * along]
    }

    fn look(turn: Turn, sides: [f32; 4]) -> VecDeque<Look> {
        VecDeque::from([Look { turn, scale: Some([1.2, 2.1]), sides, eye: 0.0 }])
    }

    #[test]
    fn each_side_goes_as_far_as_the_title_looked_and_nothing_else_moves() {
        let turn = turned(31.0, -7.0);
        for along in [-1.0, 1.0] {
            for sides in EVERY_SIDE {
                for off in [[0.0; 2], [0.0011, -0.0007]] {
                    let own = seen(turn, [1.2, 2.1], off, along);
                    let mut wider = own.clone();
                    let given = widens(&look(turn, sides), &mut wider, false);
                    let most = sides.into_iter().fold(0.0, f32::max);
                    assert_eq!(given, Given::Wider { degrees: most, its_own: true });
                    let moved: Vec<usize> = (0..own.len()).step_by(4).filter(|&at| own[at..at + 4] != wider[at..at + 4]).collect();
                    assert!(moved.iter().all(|at| [0x40, 0x54, 0x60, 0x64].contains(at)), "{moved:x?}");
                    assert!(own[SIGHT..] == wider[SIGHT..], "what is hidden is still looked for where the picture has it");
                    let ends = [(1.0 / 1.2f64).atan(), (1.0 / 2.1f64).atan()].map(f64::to_degrees);
                    let ways = [(-1.0, 0.0, ends[0]), (1.0, 0.0, ends[0]), (0.0, 1.0, ends[1]), (0.0, -1.0, ends[1])];
                    for ((x, y, end), by) in ways.into_iter().zip(sides) {
                        let kept = |block: &[u8], degrees: f64| is_kept(block, at(x * degrees, y * degrees, along), 0.0);
                        let edge = end + f64::from(by);
                        assert!(kept(&own, end - 0.1) && !kept(&own, end + 0.1), "{x} {y}");
                        assert!(kept(&wider, edge - 0.1) && !kept(&wider, edge + 0.1), "{x} {y} {by}");
                    }
                }
            }
        }
    }

    #[test]
    fn what_the_eye_sees_from_where_it_may_stand_is_kept_too() {
        let (turn, sides) = (turned(31.0, -7.0), [2.0, 20.0, 3.0, 2.0]);
        let mut looked = look(turn, sides);
        looked[0].eye = 1.2;
        let own = seen(turn, [1.2, 2.1], [0.0; 2], -1.0);
        let [mut pieces, mut objects] = [own.clone(), own];
        assert!(matches!(widens(&looked, &mut pieces, true), Given::Wider { .. }));
        assert!(matches!(widens(&looked, &mut objects, false), Given::Wider { .. }));
        let edge = (1.0 / 1.2f64).atan().to_degrees() + 20.0;
        for reach in [0.0, 0.4, 3.0] {
            for step in [[1.19, 0.0, 0.0], [0.8, 0.5, 0.7], [0.6, -0.6, -0.8]] {
                let seen: [f64; 3] = from_fn(|k| at(edge - 0.01, 0.0, -1.0)[k] + step[k]);
                assert!(is_kept(&pieces, seen, reach), "{step:?} {reach}");
            }
        }
        assert!(!is_kept(&objects, from_fn(|k| at(edge, 0.0, -1.0)[k] + [1.19, 0.0, 0.0][k]), 0.0));
        assert!(!is_kept(&pieces, at(edge + 8.0, 0.0, -1.0), 0.0), "no farther than it may stand");
    }

    fn multiplied(block: &mut [u8]) {
        let [view, lens] = [0, LENS].map(|at| from_fn::<_, 4, _>(|row| from_fn::<_, 4, _>(|k| f64::from(number(block, at + 16 * row + 4 * k)))));
        for (row, k) in (0..4).flat_map(|row| (0..4).map(move |k| (row, k))) {
            let of = (0..4).map(|n| view[row][n] * lens[n][k]).sum::<f64>();
            block[SIGHT + 16 * row + 4 * k..][..4].copy_from_slice(&(of as f32).to_le_bytes());
        }
    }

    #[test]
    fn a_block_the_hand_turned_since_hides_from_there_and_goes_as_far_as_before() {
        let (title, sides, along) = ([31.0, -7.0], [21.0f32, 9.0, 6.0, 12.0], -1.0);
        for by in [[-19.0, 3.0], [7.0, -5.0], [0.0, 11.0]] {
            let [mut was, mut now] = [[0.0; 2], by].map(|by| seen(turned(title[0] + by[0], title[1] + by[1]), [1.2, 2.1], [0.0; 2], along));
            [&mut was, &mut now].into_iter().for_each(|block| multiplied(block));
            looks(&mut held(&LOOKED), Look { turn: turned_by(&was), scale: None, sides, eye: 0.0 });
            for read in [&was, &now] {
                let (from, mut given) = (read.as_ptr() as u64, vec![0u8; read.len()]);
                let own = Own { from, to: given.as_mut_ptr() as usize, len: read.len(), takes_the_eye: false };
                let laid = [Patch { at: from, was: was[..SIGHT + 0x40].to_vec().into(), now: now[..SIGHT + 0x40].to_vec().into() }];
                unsafe { own.copies() };
                unsafe { own.follows(&laid) };
                let given = std::hint::black_box(given);
                assert!(given[SIGHT..][..0x40] == now[SIGHT..][..0x40], "{by:?}: it hides from where the image is not drawn");
                assert!(given[..LENS] == now[..LENS], "{by:?}");
                let [from, to] = [&was, &now].map(|block| turned_by(block));
                let onto = |at: [f64; 3]| -> [f64; 3] {
                    let way: [f64; 3] = from_fn(|row| (0..3).map(|k| at[k] * f64::from(from[row][k])).sum());
                    from_fn(|k| (0..3).map(|row| way[row] * f64::from(to[row][k])).sum())
                };
                let ends = [(1.0 / 1.2f64).atan(), (1.0 / 2.1f64).atan()].map(f64::to_degrees);
                let [left, right, up, down] = from_fn(|side| ends[side / 2] + f64::from(sides[side]) - 0.1);
                for (across, above) in [(-left, 0.0), (right, 0.0), (0.0, up), (0.0, -down), (-left, up), (right, -down)] {
                    assert!(is_kept(&given, onto(at(across, above, along)), 0.0), "{by:?}: {across} {above} was looked for");
                }
                assert!(!is_kept(&given, onto(at(right + 40.0, 0.0, along)), 0.0), "{by:?}: no farther than that");
            }
        }
    }

    #[test]
    fn a_picture_already_followed_by_others_finds_its_own_margin() {
        let mut looked = VecDeque::new();
        for picture in 0..20 {
            let sides = [picture as f32, 2.0, 2.0, 2.0];
            looks(&mut looked, Look { turn: turned(9.0 * f64::from(picture), 0.0), scale: Some([1.2, 2.1]), sides, eye: 0.0 });
        }
        assert_eq!(looked.len(), KEPT);
        for picture in 12..20 {
            let mut block = seen(turned(9.0 * f64::from(picture), 0.0), [1.2, 2.1], [0.0; 2], -1.0);
            assert_eq!(widens(&looked, &mut block, false), Given::Wider { degrees: picture as f32, its_own: true });
        }
        let mut block = seen(turned(9.0 * 3.0, 0.0), [1.2, 2.1], [0.0; 2], -1.0);
        assert_eq!(widens(&looked, &mut block, false), Given::Wider { degrees: 19.0, its_own: false }, "never less than any of them");
    }

    #[test]
    fn a_margin_is_gone_once_as_many_pictures_without_one_followed_as_are_kept() {
        let mut looked = VecDeque::new();
        let mut after = |sides, eye| {
            looks(&mut looked, Look { turn: turned(31.0, -7.0), scale: None, sides, eye });
            looked.iter().any(Look::goes_beyond)
        };
        assert!((0..2 * KEPT).all(|_| !after([0.0; 4], 0.0)), "no picture has one");
        let a_side = (0..4).map(|side| (from_fn(|k| if k == side { 0.5 } else { 0.0 }), 0.0));
        for (sides, eye) in a_side.chain([([0.0; 4], 0.5), ([2.0; 4], 1.2)]) {
            assert!(after(sides, eye), "{sides:?} {eye}");
            assert!((1..KEPT).all(|_| after([0.0; 4], 0.0)), "{sides:?} {eye}: a list of that picture may still be recorded");
            assert!((0..KEPT).all(|_| !after([0.0; 4], 0.0)), "{sides:?} {eye}: none of those kept has one");
        }
    }

    #[test]
    fn the_views_of_the_sun_and_of_the_lamps_keep_their_own_edges() {
        let turn = turned(31.0, -7.0);
        let looked = look(turn, [20.0; 4]);
        let lamp = seen(turned(80.0, 10.0), [1.0, 1.0], [0.0; 2], -1.0);
        let mut sun = seen(turned(10.0, 60.0), [0.02, 0.02], [0.0; 2], 0.0);
        put(&mut sun, AWAY, 1.0);
        for own in [lamp, sun] {
            let mut given = own.clone();
            assert_eq!(widens(&looked, &mut given, true), Given::OfAnotherView);
            assert!(given == own);
        }
    }

    #[test]
    fn without_a_margin_or_through_an_unknown_lens_it_is_the_titles_own() {
        let turn = turned(31.0, -7.0);
        let own = seen(turn, [1.2, 2.1], [0.0; 2], -1.0);
        let mut given = own.clone();
        assert_eq!(widens(&look(turn, [0.0; 4]), &mut given, true), Given::WithoutAMargin);
        assert_eq!(widens(&VecDeque::new(), &mut given, true), Given::OfAnotherView);
        assert!(given == own);
        let mut leans = own.clone();
        put(&mut leans, 1, 0.3);
        let was = leans.clone();
        assert!(matches!(widens(&look(turn, [4.0; 4]), &mut leans, true), Given::Refused(_)));
        assert!(leans == was);
        assert!(matches!(widens(&look(turn, [4.0; 4]), &mut given[..0x100], true), Given::Refused(_)));
    }

    #[test]
    fn only_the_two_sorts_of_objects_and_of_their_pieces_are_known() {
        assert!(sorts(OF_OBJECTS) && sorts(OF_PIECES) && !sorts("764ca63daec9c616"));
        assert!(takes_the_eye(OF_PIECES) && !takes_the_eye(OF_OBJECTS));
    }
}
