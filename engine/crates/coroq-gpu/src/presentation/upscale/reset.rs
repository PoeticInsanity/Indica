// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::memory::alias_pool::left;
use crate::submission::slotfree::FRAMES_BEFORE_RETURN;

pub fn title_aa_guard() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("COROQ_TITLE_AA_GUARD")
            .ok()
            .is_none_or(|v| v.trim() != "0")
    })
}

pub fn quick() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_QUICK_RESET").ok().is_none_or(|v| v.trim() != "0");
        if !on {
            tracing::warn!("upscaler: a change of mode is made as it was before 1.4.1 (COROQ_QUICK_RESET=0)");
        }
        on
    })
}

const HELD_FRAMES: u64 = 120;

fn held_frames() -> u64 {
    static FRAMES: OnceLock<u64> = OnceLock::new();
    *FRAMES.get_or_init(|| {
        let frames = held_frames_of(std::env::var("COROQ_RESET_HOLD_FRAMES").ok().as_deref(), quick());
        tracing::info!(
            frames,
            "upscaler: the targets the title lets go at its reset {} (COROQ_RESET_HOLD_FRAMES)",
            if frames == 0 {
                "go as soon as the card is done with them, before the title makes the new ones"
            } else {
                "are held this many frames beside the new ones"
            }
        );
        frames
    })
}

fn held_frames_of(value: Option<&str>, quick: bool) -> u64 {
    let usual = if quick { 0 } else { HELD_FRAMES };
    value.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(usual).min(1200)
}

const HOLD_SPARE_MB: u64 = 2048;

fn commit_hold() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RESET_HOLD_COMMIT").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            spare_mb = HOLD_SPARE_MB,
            "upscaler: the targets the title lets go at a change's reset are held only while the commit margin stays \
             past its threshold and this spare (each byte of the card's memory carries its commit); past it they go \
             once the card is done with them (COROQ_RESET_HOLD_COMMIT: on unless 0)"
        );
        on
    })
}

fn commit_room() -> Option<u64> {
    if !commit_hold() {
        return None;
    }
    let r = crate::memory::commit::room();
    commit_room_of(r.limit_mb, r.margin_mb, crate::memory::commit::margin_threshold_mb(r.limit_mb))
}

fn commit_room_of(limit_mb: u64, margin_mb: u64, threshold_mb: u64) -> Option<u64> {
    (limit_mb != 0).then(|| margin_mb.saturating_sub(threshold_mb + HOLD_SPARE_MB) << 20)
}

fn held_cap(budget: Option<u64>, commit: Option<u64>) -> u64 {
    let cap = budget.map_or(1 << 30, |b| b / 4);
    commit.map_or(cap, |room| cap.min(room))
}

fn holds_more(held: u64, bytes: u64, budget: Option<u64>, commit: Option<u64>) -> bool {
    held.saturating_add(bytes) <= held_cap(budget, commit)
}

fn room_hold() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RESET_HOLD_ROOM").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "upscaler: the targets the title lets go at a change's reset are held only while the card's use, with \
             them counted twice for the targets made in their place, stays under its target; the others go once the \
             frames in flight are done (COROQ_RESET_HOLD_ROOM: on unless 0)"
        );
        on
    })
}

fn room_of(figures: Option<(u64, u64)>) -> Option<u64> {
    figures.map(|(target, used)| target.saturating_sub(used))
}

fn fits_room(held: u64, bytes: u64, room: Option<u64>) -> bool {
    room.is_none_or(|room| held.saturating_add(bytes) <= room)
}

fn within_hold(reset: u64, now: u64, frames: u64) -> bool {
    reset != 0 && now >= reset && now - reset < frames
}

fn arm(changed: bool, guarded: bool, render_hook: bool) -> bool {
    changed || (guarded && render_hook)
}

pub(crate) fn old_targets_go_first() -> bool {
    held_frames() == 0 && left::on()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum First {
    ShortOfRoom,
    Always,
    Never,
}

fn first_of(value: Option<&str>) -> First {
    match value.map(str::trim) {
        Some("0") => First::Never,
        Some("1") => First::Always,
        _ => First::ShortOfRoom,
    }
}

fn first_asked() -> First {
    static ASKED: OnceLock<First> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = first_of(std::env::var("COROQ_OLD_TARGETS_FIRST").ok().as_deref());
        tracing::info!(
            "upscaler: the targets the title lets go at its reset leave the card {} (COROQ_OLD_TARGETS_FIRST: 0 or 1)",
            match asked {
                First::ShortOfRoom => "after its next picture, or before the new ones come where the card has no room for both",
                First::Always => "before the new ones come",
                First::Never => "after its next picture",
            }
        );
        asked
    })
}

fn parts_first_asked() -> First {
    static ASKED: OnceLock<First> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = first_of(std::env::var("COROQ_OLD_PARTS_FIRST").ok().as_deref());
        tracing::info!(
            "upscaler: at a change of mode NVIDIA's parts of the former one go {} (COROQ_OLD_PARTS_FIRST: 0 or 1)",
            match asked {
                First::ShortOfRoom => "once it is over, or before the new ones are made where the card has no room for both",
                First::Always => "before the new ones are made",
                First::Never => "once it is over",
            }
        );
        asked
    })
}

fn others_count() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_CHANGE_BESIDE_OTHERS").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "upscaler: the room for a change of mode is {} (COROQ_CHANGE_BESIDE_OTHERS: on unless 0)",
            if on {
                "what every program together leaves of the card, less 512 MB, where that is less than what this one may take"
            } else {
                "what this program may take, whatever the others hold"
            }
        );
        on
    })
}

const LEFT_FREE: u64 = 512 << 20;

fn beside_the_others(ours: Option<u64>, free: Option<u64>) -> Option<u64> {
    let free = free.map_or(u64::MAX, |free| free.saturating_sub(LEFT_FREE));
    ours.map(|ours| ours.min(free))
}

const NEW_TARGETS: u64 = 512 << 20;
const AN_OUTPUT_PIXEL: u64 = 256;
const A_RENDER_PIXEL: u64 = 512;

fn new_targets(render: [u32; 2], output: [u32; 2]) -> u64 {
    let pixels = |[width, height]: [u32; 2]| u64::from(width) * u64::from(height);
    NEW_TARGETS + pixels(output) * AN_OUTPUT_PIXEL + pixels(render) * A_RENDER_PIXEL
}

fn goes_first(asked: First, room: Option<u64>, new: u64) -> bool {
    match asked {
        First::ShortOfRoom => room.is_none_or(|room| room < new),
        First::Always => true,
        First::Never => false,
    }
}

fn beside_the_parts(targets_first: bool, new: u64, former: u64) -> u64 {
    if targets_first { NEW_TARGETS + new.saturating_sub(former) } else { new }
}

static GOES_FIRST: AtomicBool = AtomicBool::new(cfg!(test));
static PARTS_GO_LAST: AtomicBool = AtomicBool::new(false);
static FORMER_TARGETS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn before_the_new_ones() -> bool {
    quick() && GOES_FIRST.load(Ordering::Acquire)
}

pub(super) fn old_parts_go_last() -> bool {
    making_anew() && PARTS_GO_LAST.load(Ordering::Acquire)
}

fn decide_who_goes_first() {
    let new = new_targets(super::dlss::render_size_after_reset(), super::dlss::output_size());
    let former = FORMER_TARGETS.swap(new, Ordering::Relaxed);
    let ours = room_of(crate::memory::card_budget::figures_now().map(|f| (f.target(), f.used)));
    let free = others_count().then(crate::memory::card_budget::physical::free_now).flatten();
    let room = beside_the_others(ours, free);
    let first = goes_first(first_asked(), room, new);
    let parts = held_by_nvidia();
    let parts_last = !goes_first(parts_first_asked(), room, parts + beside_the_parts(first, new, former));
    GOES_FIRST.store(first, Ordering::Release);
    PARTS_GO_LAST.store(parts_last, Ordering::Release);
    tracing::info!(
        old_first = first,
        parts_last,
        room_mb = room.map(|room| room >> 20),
        free_mb = free.map(|free| free >> 20),
        new_mb = new >> 20,
        parts_mb = parts >> 20,
        "upscaler: whether the old targets leave the card before the new ones come (new_mb: what those are taken to need), \
         and NVIDIA's old parts once the change is over (parts_mb: what they hold; free_mb: what every program together \
         leaves of the card)"
    );
}

fn held_by_nvidia() -> u64 {
    use crate::memory::card_budget::features::{Feature, held};
    let generation = (!crate::presentation::framegen::dlssfg::stays_at_a_change()).then_some(Feature::FrameGeneration);
    [Feature::SuperResolution, Feature::Reconstruction].into_iter().chain(generation).map(held).sum()
}

static RESET_FRAME: AtomicU64 = AtomicU64::new(0);
static LETTING_GO: AtomicU64 = AtomicU64::new(0);
const LETTING_GO_FRAMES: u64 = 2;
static BEGUN: AtomicU64 = AtomicU64::new(0);
const MADE_ANEW_FRAMES: u64 = 8;

pub(super) fn begin(changed: bool, render_hook: bool) {
    crate::submission::indirect::whole::renderer_made_again();
    crate::raytracing::structures::unsent_bottoms::renderer_made_again();
    let guarded = title_aa_guard();
    if arm(changed, guarded, render_hook) {
        crate::memory::sparse::gives_way::renderer_reset();
        let frame = crate::submission::frame::current().max(1);
        BEGUN.store(frame, Ordering::Release);
        if held_frames() == 0 {
            decide_who_goes_first();
            LETTING_GO.store(frame, Ordering::Release);
            if before_the_new_ones() {
                left::pool_goes_with_reset(frame);
            }
        } else {
            RESET_FRAME.store(frame, Ordering::Release);
        }
        tracing::info!(frame, changed, guarded, "upscaler: renderer reset");
    }
}

fn goes_with(reset: u64, born: u64, now: u64) -> bool {
    born < reset && now.max(1).saturating_sub(reset) < LETTING_GO_FRAMES
}

pub(crate) fn letting_go(born: u64) -> bool {
    goes_with(LETTING_GO.load(Ordering::Acquire), born, crate::submission::frame::current()) && left::on()
}

pub(super) fn under_way() -> bool {
    quick() && goes_with(LETTING_GO.load(Ordering::Acquire), 0, crate::submission::frame::current())
}

pub(crate) fn making_anew() -> bool {
    within_hold(BEGUN.load(Ordering::Acquire), crate::submission::frame::current(), MADE_ANEW_FRAMES) && quick()
}

pub(crate) fn holding() -> bool {
    within_hold(RESET_FRAME.load(Ordering::Acquire), crate::submission::frame::current(), held_frames())
}

pub(crate) fn guarding_buffers() -> bool {
    RESET_FRAME.load(Ordering::Acquire) != 0 && title_aa_guard()
}

type Resource = Box<dyn std::any::Any + Send>;

struct Held {
    resources: Vec<Resource>,
    bytes: u64,
    until: u64,
    pending: VecDeque<(u64, Resource)>,
    short: [u64; 2],
}

impl Held {
    const fn new() -> Self {
        Self {
            resources: Vec::new(),
            bytes: 0,
            until: 0,
            pending: VecDeque::new(),
            short: [0; 2],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn keep<T: Send + 'static>(
        &mut self,
        object: T,
        bytes: u64,
        budget: Option<u64>,
        commit: Option<u64>,
        room: Option<u64>,
        now: u64,
        guarded: bool,
    ) -> Result<(), T> {
        let submitted = now.saturating_add(FRAMES_BEFORE_RETURN);
        let roomy = fits_room(self.bytes, bytes, room);
        let committed = !holds_more(self.bytes, bytes, budget, commit) && holds_more(self.bytes, bytes, budget, None);
        if holds_more(self.bytes, bytes, budget, commit) && roomy {
            self.resources.push(Box::new(object));
            self.bytes += bytes;
            if guarded {
                self.until = self.until.max(submitted);
            }
        } else if guarded {
            if !roomy || committed {
                self.short[0] += 1;
                self.short[1] += bytes;
            }
            self.pending.push_back((submitted, Box::new(object)));
        } else {
            return Err(object);
        }
        Ok(())
    }

    fn ready(&mut self, now: u64, active: bool) -> Vec<Resource> {
        let mut ready = Vec::new();
        if !active && now >= self.until && !self.resources.is_empty() {
            ready = std::mem::take(&mut self.resources);
            tracing::info!(
                resources = ready.len(),
                mb = self.bytes >> 20,
                let_go_early = self.short[0],
                let_go_early_mb = self.short[1] >> 20,
                "upscaler: retiring reset resources (let_go_early: those past the card's room or the commit margin, \
                 gone once the frames in flight were done)"
            );
            self.bytes = 0;
            self.until = 0;
            self.short = [0; 2];
        }
        while self.pending.front().is_some_and(|(at, _)| *at <= now) {
            if let Some((_, object)) = self.pending.pop_front() {
                ready.push(object);
            }
        }
        ready
    }
}

static HELD: Mutex<Held> = Mutex::new(Held::new());

pub(crate) fn hold<T: Send + 'static>(object: T, bytes: u64) -> Result<(), T> {
    let reset = RESET_FRAME.load(Ordering::Acquire);
    if reset == 0 {
        return Err(object);
    }
    let figures = crate::memory::card_budget::figures();
    let budget = figures.as_ref().map(|f| f.budget);
    let room = if room_hold() { room_of(figures.as_ref().map(|f| (f.target(), f.used))) } else { None };
    let commit = commit_room();
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let now = crate::submission::frame::current().max(1);
    if !within_hold(RESET_FRAME.load(Ordering::Acquire), now, held_frames()) {
        return Err(object);
    }
    let over = !holds_more(held.bytes, bytes, budget, commit) && holds_more(held.bytes, bytes, budget, None);
    if over && !COMMIT_SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            held_mb = held.bytes >> 20,
            bytes,
            commit_room_mb = commit.unwrap_or(0) >> 20,
            "upscaler: the commit margin holds no more of the old targets at this reset: past it they go once the \
             card is done with them (each byte of the card's memory carries its commit)"
        );
    }
    held.keep(object, bytes, budget, commit, room, now, title_aa_guard())
}

static COMMIT_SAID: AtomicBool = AtomicBool::new(false);

pub(crate) fn advance(now: u64) {
    if RESET_FRAME.load(Ordering::Acquire) == 0 {
        return;
    }
    let ready = {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        let reset = RESET_FRAME.load(Ordering::Acquire);
        let active = within_hold(reset, now, held_frames());
        let ready = held.ready(now, active);
        if !active && now >= reset && held.resources.is_empty() && held.pending.is_empty() {
            let _ = RESET_FRAME.compare_exchange(reset, 0, Ordering::AcqRel, Ordering::Acquire);
        }
        ready
    };
    for object in ready {
        crate::host::retire(object);
    }
}

#[test]
fn nothing_is_held_unless_a_number_of_frames_or_the_former_way_is_asked_for() {
    assert_eq!([None, Some("0"), Some("no")].map(|v| held_frames_of(v, true)), [0; 3]);
    assert_eq!([Some("120"), Some(" 1201 ")].map(|v| held_frames_of(v, true)), [120, 1200]);
    assert_eq!([None, Some("0"), Some("no")].map(|v| held_frames_of(v, false)), [120, 0, 120]);
}

#[test]
fn the_old_targets_go_first_only_where_the_card_has_no_room_for_both() {
    let output = [2560, 1440];
    let needs = [[848, 480], [1712, 960], output].map(|render| new_targets(render, output));
    assert_eq!(needs.map(|bytes| bytes >> 20), [1610, 2214, 3212]);
    for new in needs {
        assert!(!goes_first(First::ShortOfRoom, Some(new), new) && goes_first(First::ShortOfRoom, Some(new - 1), new));
        assert!(goes_first(First::ShortOfRoom, None, new), "a card that does not tell its room");
        for room in [None, Some(0), Some(u64::MAX)] {
            assert!(goes_first(First::Always, room, new) && !goes_first(First::Never, room, new));
        }
    }
    let asked = [None, Some("auto"), Some(" 1 "), Some("0")].map(first_of);
    assert_eq!(asked, [First::ShortOfRoom, First::ShortOfRoom, First::Always, First::Never]);
}

#[test]
fn nvidias_old_parts_stay_only_where_the_card_has_room_for_them_beside_the_new_targets() {
    const MB: u64 = 1 << 20;
    let stay = |room: u64, parts: u64, targets_first: bool, new: u64, former: u64| {
        !goes_first(First::ShortOfRoom, Some(room * MB), parts * MB + beside_the_parts(targets_first, new * MB, former * MB))
    };
    assert!(stay(2700, 921, false, 1610, 3212), "Ultra Performance after DLAA on a card of 16 GB");
    assert!(stay(4142, 678, false, 3212, 1610), "DLAA after it");
    assert!(!stay(3300, 678, false, 3212, 1610), "there is room for the targets alone");
    assert!(stay(1438, 921, true, 2214, 3212), "the old targets make room for the new ones");
    assert!(!stay(1438, 921, true, 3212, 2214), "the new ones need more than the old ones leave");
    assert!(!stay(1438, 921, true, 2214, 0), "at the first change nothing tells what the old ones leave");
}

#[test]
fn what_the_other_programs_hold_on_the_card_leaves_less_room_for_a_change() {
    const MB: u64 = 1 << 20;
    let room = |ours: u64, free: Option<u64>| {
        beside_the_others(Some(ours * MB), free.map(|free| free * MB)).map(|room| room / MB)
    };
    assert_eq!([room(4336, None), room(4336, Some(9000)), room(4336, Some(300))], [Some(4336), Some(4336), Some(0)]);
    assert_eq!([beside_the_others(None, None), beside_the_others(None, Some(9000 * MB))], [None; 2]);
    let stay = |free| {
        let room = beside_the_others(Some(4336 * MB), free);
        [0, 873 * MB].map(|parts| !goes_first(First::ShortOfRoom, room, parts + beside_the_parts(false, 3212 * MB, 1610 * MB)))
    };
    assert_eq!(stay(None), [true, true], "a card of 16 GB as its budget alone tells it");
    assert_eq!(stay(Some(4143 * MB)), [true, false], "2 GB of it are the other programs'");
    assert_eq!(stay(Some(3000 * MB)), [false, false]);
}

#[test]
fn what_was_made_before_a_reset_goes_with_it_until_its_first_frame_is_over() {
    assert!(!goes_with(0, 0, 0) && !goes_with(0, 0, 1));
    assert!(goes_with(1, 0, 0) && goes_with(1, 0, 2) && !goes_with(1, 0, 3));
    assert!(goes_with(14_253, 14_252, 14_253) && goes_with(14_253, 9, 14_254) && !goes_with(14_253, 9, 14_255));
    assert!(!goes_with(14_253, 14_253, 14_253) && !goes_with(14_253, 14_254, 14_254));
}

#[test]
fn a_reset_hold_stays_within_the_cards_room() {
    const MB: u64 = 1 << 20;
    assert_eq!(room_of(None), None);
    assert_eq!(room_of(Some((9289 * MB, 8769 * MB))), Some(520 * MB));
    assert_eq!(room_of(Some((9289 * MB, 9939 * MB))), Some(0));
    assert!(fits_room(0, 1036 * MB, None));
    assert!(fits_room(400 * MB, 100 * MB, Some(520 * MB)));
    assert!(!fits_room(500 * MB, 100 * MB, Some(520 * MB)));
    let mut held = Held::new();
    let budget = Some(9908 * MB);
    let room = Some(520 * MB);
    assert!(held.keep(1u8, 400 * MB, budget, None, room, 10, true).is_ok());
    assert!(held.keep(2u8, 400 * MB, budget, None, room, 10, true).is_ok());
    assert_eq!((held.resources.len(), held.pending.len(), held.short[0]), (1, 1, 1));
    assert_eq!(held.keep(3u8, 400 * MB, budget, None, room, 10, false), Err(3u8));
}

#[test]
fn the_commit_margin_caps_what_a_reset_holds() {
    let gb = 1u64 << 30;
    assert_eq!(held_cap(Some(30 * gb), None), 30 * gb / 4);
    assert_eq!(held_cap(None, None), gb);
    assert_eq!(commit_room_of(55_816, 6000, 5581), Some(0));
    assert_eq!(commit_room_of(55_816, 5581 + 2048 + 1024, 5581), Some(1024 << 20));
    assert_eq!(commit_room_of(0, 6000, 0), None);
    assert_eq!(held_cap(Some(30 * gb), Some(gb)), gb);
    assert_eq!(held_cap(Some(30 * gb), Some(40 * gb)), 30 * gb / 4);
    assert!(!holds_more(0, 512 << 20, Some(30 * gb), Some(0)));
    assert!(holds_more(0, 512 << 20, Some(30 * gb), Some(gb)));
    assert!(!holds_more(gb, 1, Some(30 * gb), Some(gb)));
    let mut held = Held::new();
    assert!(held.keep(1u32, 512 << 20, Some(30 << 30), Some(0), None, 10, true).is_ok());
    assert!(held.resources.is_empty());
    assert_eq!((held.pending.len(), held.short[0]), (1, 1));
    assert!(held.keep(2u32, 512 << 20, Some(30 << 30), Some(0), None, 10, false).is_err());
    assert!(held.keep(3u32, 512 << 20, Some(30 << 30), Some(1 << 30), None, 10, false).is_ok());
    assert_eq!(held.resources.len(), 1);
}
