// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::{LAYOUT_COMMON, LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS, WHOLE, unordered_layout};
use crate::diag::turns::Turns;

const DISCARD: u32 = 0x1;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = scoped_of(std::env::var("COROQ_TWIN_SCOPED").ok().as_deref());
        if on {
            tracing::info!(
                "depth twins: a title barrier orders a depth texture's colour twin with a global \
                 barrier only where one of its layouts allows unordered access; no copy between \
                 the two at a discard, none where the list made them equal already \
                 (COROQ_TWIN_SCOPED=0: as before)"
            );
        } else {
            tracing::info!(
                "depth twins: every title barrier on a depth texture with a colour twin orders \
                 the twin with a global barrier, and every copy between the two is made \
                 (COROQ_TWIN_SCOPED=0)"
            );
        }
        on
    })
}

fn scoped_of(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn viewed_only() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = scoped_of(std::env::var("COROQ_TWIN_VIEWED_ONLY").ok().as_deref());
        tracing::info!(
            "depth twins: a twin no shader has a view of {} (COROQ_TWIN_VIEWED_ONLY={})",
            if on { "is no longer copied after its first copies" } else { "is copied like the others" },
            u8::from(on)
        );
        on
    })
}

pub(crate) fn copy_is_read(twin: &crate::textures::resource::Twin, resource: usize) -> bool {
    use crate::textures::resource::TwinCopy;
    if !viewed_only() {
        return true;
    }
    match twin.views().next_copy() {
        TwinCopy::Wanted => true,
        TwinCopy::LastForNoView => {
            UNVIEWED[0].fetch_add(1, Relaxed);
            UNVIEWED[1].fetch_add(twin.bytes(), Relaxed);
            let described = crate::submission::descriptor::registered_uav(resource, |_| true);
            UNVIEWED[2].fetch_add(u64::from(described), Relaxed);
            true
        }
        TwinCopy::ForNoView => {
            seen(Seen::LeftUnviewed);
            false
        }
    }
}

pub(crate) fn viewed_late() {
    UNVIEWED[3].fetch_add(1, Relaxed);
}

const HELD: &str = "COROQ_TWIN_HELD";

#[cfg(test)]
thread_local! {
    pub(crate) static HELD_FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn held_of(asked: Option<&str>) -> bool {
    !matches!(asked.map(str::trim), Some("0" | "off" | "false"))
}

pub(crate) fn trusts_a_twin_that_holds_it_all() -> bool {
    #[cfg(test)]
    if let Some(on) = HELD_FORCED.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(HELD);
    let on = *ON.get_or_init(|| {
        let on = held_of(std::env::var(HELD).ok().as_deref());
        let then = match on {
            true => "is not copied to the twin again, unless it was drawn to, cleared or copied into",
            false => "is copied to it again",
        };
        tracing::info!(
            on,
            "depth twins: a depth texture with a stencil plane that goes back to unordered access in the list that gave it its \
             twin's contents {then} ({HELD}: on by default, 0 off)"
        );
        on
    });
    on && TURNS.on()
}

#[derive(Default)]
pub(crate) struct Held {
    bound: AtomicUsize,
    any: AtomicBool,
    textures: Mutex<Vec<usize>>,
}

impl Held {
    fn textures(&self) -> MutexGuard<'_, Vec<usize>> {
        self.textures.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn drops(&self, depth: usize) -> bool {
        if !self.any.load(Relaxed) {
            return false;
        }
        let mut textures = self.textures();
        let before = textures.len();
        textures.retain(|&held| held != depth);
        self.any.store(!textures.is_empty(), Relaxed);
        textures.len() != before
    }

    pub(crate) fn clear(&self) {
        self.bound.store(0, Relaxed);
        if self.any.swap(false, Relaxed) {
            self.textures().clear();
        }
    }

    pub(crate) fn binds(&self, depth: usize) {
        self.bound.store(depth, Relaxed);
        self.changes(depth);
    }

    pub(crate) fn changes(&self, depth: usize) {
        self.drops(depth);
    }

    pub(crate) fn given(&self, depth: usize) {
        if self.bound.load(Relaxed) != depth {
            let mut textures = self.textures();
            if !textures.contains(&depth) {
                textures.push(depth);
            }
            self.any.store(true, Relaxed);
        }
    }

    pub(crate) fn takes(&self, depth: usize) -> bool {
        self.drops(depth)
    }
}

pub(crate) fn may_be_written_otherwise(layout: [u32; 2], flags: u32) -> bool {
    const READ_OR_DRAWN_TO: [u32; 12] = [1, 4, 5, 6, 7, 9, 19, 21, 22, 25, 27, 28];
    discards(layout, flags) || !(unordered_layout(layout[1]) || READ_OR_DRAWN_TO.contains(&layout[1]))
}

pub(crate) fn touches_twin(layout: u32) -> bool {
    matches!(
        layout,
        LAYOUT_COMMON | LAYOUT_UNORDERED_ACCESS | 18 | 20 | 24 | 26
    )
}

pub(crate) fn discards(layout: [u32; 2], flags: u32) -> bool {
    flags & DISCARD != 0 || layout.contains(&LAYOUT_UNDEFINED)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Actions {
    pub(crate) global: bool,
    pub(crate) copy: Option<bool>,
}

pub(crate) fn actions(from: u32, to: u32, flags: u32, scoped: bool) -> Actions {
    let carried = !scoped || flags & DISCARD == 0;
    let elsewhere = |layout: u32| !unordered_layout(layout) && layout != LAYOUT_UNDEFINED;
    let copy = if unordered_layout(to) && elsewhere(from) {
        carried.then_some(true)
    } else if unordered_layout(from) && elsewhere(to) {
        carried.then_some(false)
    } else {
        None
    };
    let global = !scoped || touches_twin(from) || touches_twin(to);
    Actions { global, copy }
}

pub(crate) fn decide(layout: [u32; 2], flags: u32) -> Actions {
    let scoped = on();
    let [from, to] = layout;
    let chosen = actions(from, to, flags, scoped);
    seen(if chosen.global {
        Seen::Global
    } else {
        Seen::GlobalLeft
    });
    if chosen.copy.is_none() && scoped && actions(from, to, flags, false).copy.is_some() {
        seen(Seen::LeftDiscard);
    }
    chosen
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    start: u32,
    end: u32,
}

impl Run {
    fn upto(count: u32) -> Self {
        Self {
            start: 0,
            end: count,
        }
    }

    fn single(at: u32) -> Self {
        Self {
            start: at,
            end: at + 1,
        }
    }

    fn within(start: u32, count: u32, limit: u32) -> Option<Self> {
        let end = start.checked_add(count)?;
        (count > 0 && end <= limit).then_some(Self { start, end })
    }

    fn count(self) -> u32 {
        self.end - self.start
    }

    fn holds(self, inner: Self) -> bool {
        self.start <= inner.start && inner.end <= self.end
    }

    fn grown_by(self, more: Self) -> Option<(Self, Self)> {
        let touches = more.start <= self.end && self.start <= more.end;
        match (more.start < self.start, self.end < more.end) {
            (false, true) if touches => {
                let past = Self {
                    start: self.end,
                    end: more.end,
                };
                Some((
                    Self {
                        end: more.end,
                        ..self
                    },
                    past,
                ))
            }
            (true, false) if touches => {
                let past = Self {
                    start: more.start,
                    end: self.start,
                };
                Some((
                    Self {
                        start: more.start,
                        ..self
                    },
                    past,
                ))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Proof {
    pair: (usize, usize),
    mips: Run,
    slices: Run,
}

impl Proof {
    pub(crate) fn of_copy(
        pair: (usize, usize),
        sub: [u32; 6],
        shape: [u32; 3],
        plane_pass: bool,
    ) -> Option<Self> {
        let [mip_total, slice_total, planes] = shape;
        if plane_pass || mip_total == 0 || slice_total == 0 {
            return None;
        }
        let (mips, slices) = match sub {
            WHOLE => (Run::upto(mip_total), Run::upto(slice_total)),
            _ if planes != 1 => return None,
            [index, 0, ..] => {
                let slice = index / mip_total;
                if slice >= slice_total {
                    return None;
                }
                (Run::single(index % mip_total), Run::single(slice))
            }
            [mip, mip_count, slice, slice_count, 0, 1] => (
                Run::within(mip, mip_count, mip_total)?,
                Run::within(slice, slice_count, slice_total)?,
            ),
            _ => return None,
        };
        Some(Self { pair, mips, slices })
    }

    fn covers(self, other: Self) -> bool {
        self.pair == other.pair && self.mips.holds(other.mips) && self.slices.holds(other.slices)
    }

    fn extend(self, next: Self) -> Option<(Self, [u32; 6])> {
        if self.pair != next.pair {
            return None;
        }
        let (both, past) = if self.mips == next.mips {
            let (slices, part) = self.slices.grown_by(next.slices)?;
            (
                Self { slices, ..self },
                Self {
                    slices: part,
                    ..next
                },
            )
        } else if self.slices == next.slices {
            let (mips, part) = self.mips.grown_by(next.mips)?;
            (Self { mips, ..self }, Self { mips: part, ..next })
        } else {
            return None;
        };
        let (mips, slices) = (past.mips, past.slices);
        let range = [mips.start, mips.count(), slices.start, slices.count(), 0, 1];
        Some((both, range))
    }

    pub(crate) fn is_whole(self, [mips, slices, planes]: [u32; 3]) -> bool {
        planes == 1 && self.mips == Run::upto(mips) && self.slices == Run::upto(slices)
    }
}

#[derive(Default, Debug)]
pub(crate) struct Proofs {
    held: Vec<Proof>,
}

impl Proofs {
    pub(crate) const MOST: usize = 8;

    pub(crate) fn clear(&mut self) {
        self.held.clear();
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub(crate) fn covers(&self, next: Proof) -> bool {
        self.held.iter().any(|p| p.covers(next))
    }

    pub(crate) fn extend(&self, next: Proof) -> Option<(Proof, [u32; 6])> {
        self.held.iter().find_map(|p| p.extend(next))
    }

    pub(crate) fn record(&mut self, proof: Proof) {
        match self.held.iter().position(|p| p.pair == proof.pair) {
            Some(at) => self.held[at] = proof,
            None => {
                if self.held.len() == Self::MOST {
                    self.held.remove(0);
                }
                self.held.push(proof);
            }
        }
    }

    pub(crate) fn forget(&mut self, texture: usize) {
        self.held
            .retain(|p| p.pair.0 != texture && p.pair.1 != texture);
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Seen {
    Global = 0,
    GlobalLeft = 1,
    Copy = 2,
    LeftDiscard = 3,
    LeftEqual = 4,
    Strip = 5,
    LeftUnviewed = 6,
    LeftHeld = 7,
}

const COUNTED: usize = 8;

static COUNT: [AtomicU64; COUNTED] = [const { AtomicU64::new(0) }; COUNTED];
static UNVIEWED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn seen(what: Seen) {
    COUNT[what as usize].fetch_add(1, Relaxed);
}

pub(crate) fn second() {
    static SECONDS: AtomicU64 = AtomicU64::new(0);
    crate::textures::resource::twin_pages::second();
    if SECONDS.fetch_add(1, Relaxed) % 60 != 59 {
        return;
    }
    let c: [u64; COUNTED] = std::array::from_fn(|i| COUNT[i].load(Relaxed));
    let [unviewed, unviewed_bytes, described, late] = UNVIEWED.each_ref().map(|n| n.load(Relaxed));
    tracing::info!(
        "depth twins (COROQ_TWIN_SCOPED={}), since the start: global barriers for title \
         entries on depth textures with a twin {} recorded, {} left out (no layout with unordered \
         access); copies between a depth texture and its twin {} made, {} left out for a \
         discard, {} left out as the list made the pair equal already, {} trimmed to a strip, {} left out as no \
         shader has a view of the twin ({unviewed} such twins, {} MB; the title describes {described} of them, {late} got \
         a view later), {} left out as the twin of a stencil plane still held it all{}",
        u8::from(on()),
        c[Seen::Global as usize],
        c[Seen::GlobalLeft as usize],
        c[Seen::Copy as usize],
        c[Seen::LeftDiscard as usize],
        c[Seen::LeftEqual as usize],
        c[Seen::Strip as usize],
        c[Seen::LeftUnviewed as usize],
        unviewed_bytes >> 20,
        c[Seen::LeftHeld as usize],
        crate::textures::resource::twin_pages::text(),
    );
    super::twin_kinds::line();
}

#[cfg(test)]
#[test]
fn a_twin_that_holds_it_all_is_trusted_unless_the_switch_is_put_out() {
    let asked = [None, Some(""), Some("1"), Some(" 1 "), Some("0"), Some(" off "), Some("false")].map(held_of);
    assert_eq!(asked, [true, true, true, true, false, false, false]);
}

#[cfg(test)]
#[test]
fn a_twin_holds_it_all_until_something_else_may_write_its_depth_texture() {
    let held = Held::default();
    assert!(!held.takes(7));
    held.given(7);
    held.given(9);
    held.binds(5);
    assert!(held.takes(7));
    assert!(!held.takes(7), "written through it from then on");
    held.given(7);
    held.binds(7);
    assert!(!held.takes(7), "it may be drawn to");
    held.given(7);
    assert!(!held.takes(7), "it is still bound");
    held.binds(0);
    held.given(7);
    held.changes(7);
    assert!(!held.takes(7), "cleared or copied into");
    assert!(held.takes(9), "each texture on its own");
    held.given(9);
    held.clear();
    assert!(!held.takes(9), "another recording");
}

#[cfg(test)]
#[test]
fn only_layouts_that_read_or_draw_leave_a_depth_texture_as_its_twin_left_it() {
    for same in [[3, 4], [4, 6], [6, 19], [6, 4], [19, 4], [4, 4], [3, 6], [6, 3], [6, 20], [6, 5], [6, 7]] {
        assert!(!may_be_written_otherwise(same, 0), "{same:?}");
        assert!(may_be_written_otherwise(same, DISCARD), "{same:?}");
    }
    let undefined = [[LAYOUT_UNDEFINED, 3], [6, LAYOUT_UNDEFINED]];
    for other in [[6, 0], [6, 2], [6, 8], [6, 10], [6, 18], [6, 23], [6, 24], [6, 29]].into_iter().chain(undefined) {
        assert!(may_be_written_otherwise(other, 0), "{other:?}");
    }
}

#[cfg(test)]
#[test]
fn queue_specific_unordered_access_layouts_copy_like_the_generic_one() {
    const DEPTH_WRITE: u32 = 4;
    const SHADER_RESOURCE: u32 = 6;
    for scoped in [false, true] {
        for uav in [20, 26] {
            assert_eq!(actions(DEPTH_WRITE, uav, 0, scoped).copy, Some(true));
            assert_eq!(actions(LAYOUT_UNDEFINED, uav, 0, scoped).copy, None);
            assert_eq!(actions(uav, SHADER_RESOURCE, 0, scoped).copy, Some(false));
            assert_eq!(actions(uav, DEPTH_WRITE, 0, scoped).copy, Some(false));
            assert_eq!(actions(uav, LAYOUT_UNDEFINED, 0, scoped).copy, None);
            assert_eq!(actions(uav, LAYOUT_UNORDERED_ACCESS, 0, scoped).copy, None);
            assert_eq!(actions(LAYOUT_UNORDERED_ACCESS, uav, 0, scoped).copy, None);
            assert!(actions(DEPTH_WRITE, uav, 0, scoped).global);
        }
        assert_eq!(actions(20, 26, 0, scoped).copy, None);
        assert_eq!(actions(DEPTH_WRITE, 20, DISCARD, scoped).copy, (!scoped).then_some(true));
    }
}
