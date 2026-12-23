// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::any::Any;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use crate::host::FastMap;
use crate::submission::descriptor::LetGo;

const QUICK: Duration = Duration::from_millis(10);
const QUICK_FOR: Duration = Duration::from_secs(1);
const USUAL: Duration = Duration::from_millis(250);
const LOOKS_MS: [u64; 10] = [100, 250, 500, 1000, 2000, 3000, 5000, 8000, 10_000, 15_000];
const RESET_LOOKS_MS: [u64; 13] = [0, 20, 50, 100, 250, 500, 1000, 2000, 3000, 5000, 8000, 10_000, 15_000];
const RESET_SAID_AFTER: Duration = Duration::from_secs(2);
const BEFORE_THE_NEW_ONES: Duration = Duration::from_millis(200);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_POOL_SLOTS_LET_GO").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "alias pool: descriptor slots that still show a target of a pool the title replaced {} \
             (COROQ_POOL_SLOTS_LET_GO: on unless 0)",
            if on {
                "are cleared once the frames in flight are done, so its memory goes back to the card"
            } else {
                "keep it, and its memory, until they are written again"
            }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(super) address: usize,
    pub(super) placement: u64,
    pub(super) displaced: bool,
}

impl Place {
    fn replaced(&self, placement: u64, reserved: impl FnOnce(usize) -> bool) -> bool {
        self.displaced || self.placement != placement || !reserved(self.address)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Wait,
    Look,
    Over,
}

#[derive(Default)]
struct Looks {
    since: Option<Instant>,
    done: usize,
}

impl Looks {
    fn step(&mut self, replaced: bool, now: Instant, waits: &[u64]) -> Step {
        #[cfg(test)]
        if LOOKS_ARE_OVER.load(std::sync::atomic::Ordering::Acquire) {
            return Step::Wait;
        }
        if !replaced {
            return Step::Wait;
        }
        let since = *self.since.get_or_insert(now);
        match waits.get(self.done) {
            None => Step::Over,
            Some(&ms) if now.duration_since(since) >= Duration::from_millis(ms) => {
                self.done += 1;
                Step::Look
            }
            Some(_) => Step::Wait,
        }
    }
}

#[cfg(test)]
pub(crate) static LOOKS_ARE_OVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct Left {
    copy: ID3D12Resource,
    bytes: u64,
    place: Option<Place>,
    frame: u64,
    behind_lists: bool,
    lists: Weak<()>,
    looks: Looks,
}
unsafe impl Send for Left {}

pub(crate) enum Thing {
    Texture(Box<dyn Any + Send>),
    Buffer(Box<dyn Any + Send>, u64),
}

impl Thing {
    fn retire(self) {
        match self {
            Thing::Texture(texture) => crate::host::retire_sent(texture),
            Thing::Buffer(buffer, _) => crate::host::retire(buffer),
        }
    }
}

struct AtReset {
    since: Option<Instant>,
    title_lists_open: u64,
    textures: [u64; 2],
    behind_lists: [u64; 2],
    buffers: [u64; 2],
    slots: usize,
    gone: [u64; 2],
    gone_early: u64,
    gone_after: Duration,
    ready_after: Duration,
}

impl AtReset {
    const fn none() -> Self {
        Self {
            since: None,
            title_lists_open: 0,
            textures: [0; 2],
            behind_lists: [0; 2],
            buffers: [0; 2],
            slots: 0,
            gone: [0; 2],
            gone_early: 0,
            gone_after: Duration::ZERO,
            ready_after: Duration::ZERO,
        }
    }

    fn begun(&mut self) {
        if self.since.is_none() {
            self.since = Some(Instant::now());
            self.title_lists_open = crate::host::list_fence::title_lists_open();
        }
    }

    fn texture_let_go(&mut self, bytes: u64, behind_lists: bool) {
        self.begun();
        count(&mut self.textures, bytes);
        if behind_lists {
            count(&mut self.behind_lists, bytes);
        }
    }

    fn texture_gone(&mut self, bytes: u64, now: Instant) {
        if let Some(since) = self.since {
            count(&mut self.gone, bytes);
            self.gone_after = now.duration_since(since);
            if self.gone_after <= BEFORE_THE_NEW_ONES {
                self.gone_early += bytes;
            }
        }
    }

    fn still_asked(&mut self, now: Instant) {
        if let Some(since) = self.since {
            self.ready_after = now.duration_since(since);
        }
    }

    fn over(&self, still: usize, now: Instant) -> bool {
        self.since.is_some_and(|since| {
            let past = now.duration_since(since);
            past >= RESET_SAID_AFTER || (still == 0 && past >= QUICK_FOR)
        })
    }

    fn say(self) {
        tracing::info!(
            textures = self.textures[0],
            textures_mb = self.textures[1] >> 20,
            buffers = self.buffers[0],
            buffers_mb = self.buffers[1] >> 20,
            gone = self.gone[0],
            gone_mb = self.gone[1] >> 20,
            gone_early_mb = self.gone_early >> 20,
            gone_after_ms = self.gone_after.as_millis() as u64,
            slots = self.slots,
            title_lists_open = self.title_lists_open,
            behind_lists = self.behind_lists[0],
            behind_lists_mb = self.behind_lists[1] >> 20,
            ready_later = crate::memory::heaps::later::targets_since(),
            ready_after_ms = self.ready_after.as_millis() as u64,
            "upscaler: what the title let go at its reset goes once the card is done with it, off the title's threads \
             (gone: the textures nothing holds any more, the last of them this long after the first was let go; early: \
             in the first {} ms, before the title makes the new ones; behind_lists: let go while a list of the title was \
             open, which they wait for; slots: descriptor slots cleared of them; ready_later: the new targets whose memory \
             the card's queues wait for, all of it there this long after; COROQ_RESET_HOLD_FRAMES=120 holds the old ones \
             for as many frames)",
            BEFORE_THE_NEW_ONES.as_millis()
        );
    }
}

fn count(figures: &mut [u64; 2], bytes: u64) {
    figures[0] += 1;
    figures[1] += bytes;
}

struct Watched {
    copies: Vec<Left>,
    things: Vec<Thing>,
    reset: AtReset,
    added: Option<Instant>,
    running: bool,
}

static WATCHED: Mutex<Watched> = Mutex::new(Watched {
    copies: Vec::new(),
    things: Vec::new(),
    reset: AtReset::none(),
    added: None,
    running: false,
});
static ADDED: Condvar = Condvar::new();

fn watched() -> MutexGuard<'static, Watched> {
    WATCHED.lock().unwrap_or_else(|e| e.into_inner())
}

fn pace(since_added: Duration) -> Duration {
    if since_added < QUICK_FOR { QUICK } else { USUAL }
}

pub(crate) fn add(place: Option<Place>, copies: impl IntoIterator<Item = (ID3D12Resource, u64)>) {
    if !on() {
        return;
    }
    let frame = crate::submission::frame::current();
    let behind_lists = crate::host::list_fence::title_lists_open() != 0;
    let lists = crate::host::lists_open_now();
    let mut w = watched();
    for (copy, bytes) in copies {
        if place.is_none() {
            w.reset.texture_let_go(bytes, behind_lists);
        }
        w.copies.push(Left { copy, bytes, place, frame, behind_lists, lists: lists.clone(), looks: Looks::default() });
    }
    watch(w);
}

fn with_its_frame(let_go: u64, reset: u64) -> bool {
    let_go + 1 >= reset
}

pub(crate) fn pool_goes_with_reset(reset: u64) {
    let mut w = watched();
    let Watched { copies, reset: at, .. } = &mut *w;
    let mut any = false;
    for left in copies.iter_mut().filter(|left| left.place.is_some() && with_its_frame(left.frame, reset)) {
        (left.place, left.looks, any) = (None, Looks::default(), true);
        at.texture_let_go(left.bytes, left.behind_lists);
    }
    if any {
        watch(w);
    }
}

pub(crate) fn let_go(thing: Thing) {
    let mut w = watched();
    if let Thing::Buffer(_, bytes) = &thing {
        w.reset.begun();
        count(&mut w.reset.buffers, *bytes);
    }
    w.things.push(thing);
    watch(w);
}

fn watch(mut w: MutexGuard<'static, Watched>) {
    let quick = w.added.replace(Instant::now()).is_some_and(|at| at.elapsed() < QUICK_FOR);
    if std::mem::replace(&mut w.running, true) {
        if !quick {
            ADDED.notify_one();
        }
        return;
    }
    if let Err(why) = std::thread::Builder::new().name("coroq-pool-slots".to_owned()).spawn(run) {
        w.running = false;
        let (copies, things) = (std::mem::take(&mut w.copies), std::mem::take(&mut w.things));
        drop(w);
        things.into_iter().for_each(Thing::retire);
        drop(copies);
        tracing::warn!(%why, "alias pool: the thread that looks for slots of a replaced pool could not start");
    }
}

fn run() {
    let mut w = watched();
    while !(w.copies.is_empty() && w.things.is_empty() && w.reset.since.is_none()) {
        let pace = pace(w.added.map_or(QUICK_FOR, |at| at.elapsed()));
        w = ADDED.wait_timeout(w, pace).unwrap_or_else(|e| e.into_inner()).0;
        let things = std::mem::take(&mut w.things);
        if !things.is_empty() {
            drop(w);
            things.into_iter().for_each(Thing::retire);
            w = watched();
        }
        let now = Instant::now();
        let held = crate::presentation::upscale::reset::holding();
        let placement = crate::memory::regions::pool_placements();
        let reserved = |address| crate::memory::regions::pool_range_of(address).is_some();
        let (mut free, mut due, mut due_at_reset) = (Vec::new(), FastMap::default(), FastMap::default());
        for mut left in std::mem::take(&mut w.copies) {
            if crate::host::references(&left.copy) == 1 {
                if left.place.is_none() {
                    w.reset.texture_gone(left.bytes, now);
                }
                free.push(left);
                continue;
            }
            let (replaced, waits, due) = match &left.place {
                Some(place) => (!held && place.replaced(placement, reserved), &LOOKS_MS[..], &mut due),
                None => (true, &RESET_LOOKS_MS[..], &mut due_at_reset),
            };
            match left.looks.step(replaced, now, waits) {
                Step::Over => {
                    free.push(left);
                    continue;
                }
                Step::Look => {
                    due.insert(left.copy.as_raw() as usize, LetGo { bytes: left.bytes, lists: left.lists.clone() });
                }
                Step::Wait => {}
            }
            w.copies.push(left);
        }
        let any_at_reset = w.copies.iter().any(|left| left.place.is_none());
        drop(w);
        drop(free);
        if !due.is_empty() {
            look(&due);
        }
        let mut slots = 0;
        if !due_at_reset.is_empty() {
            slots = crate::submission::descriptor::let_go_now(&due_at_reset);
        } else if any_at_reset {
            crate::submission::descriptor::clear_ended();
        }
        let still_asked = crate::memory::heaps::later::still_asked();
        w = watched();
        if w.reset.since.is_some() {
            w.reset.slots += slots;
        }
        if still_asked {
            w.reset.still_asked(now);
        }
        let still = w.copies.iter().filter(|left| left.place.is_none()).count();
        if w.reset.over(still, now) {
            let reset = std::mem::replace(&mut w.reset, AtReset::none());
            drop(w);
            reset.say();
            w = watched();
        }
    }
    w.running = false;
}

fn look(due: &FastMap<usize, LetGo>) {
    let mut shown = crate::submission::descriptor::let_go_of(due);
    if shown.is_empty() {
        return;
    }
    let slots = shown.len();
    shown.sort_unstable();
    shown.dedup();
    let bytes: u64 = shown.iter().filter_map(|copy| due.get(copy)).map(|let_go| let_go.bytes).sum();
    tracing::info!(
        slots,
        textures = shown.len(),
        mb = bytes >> 20,
        "alias pool: descriptor slots still show targets of a pool the title replaced; they are cleared once the \
         frames in flight are done (COROQ_POOL_SLOTS_LET_GO)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_looked_for_only_once_its_pool_is_replaced_and_then_less_and_less() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut looks = Looks::default();
        assert_eq!(looks.step(false, at(0), &LOOKS_MS), Step::Wait);
        assert_eq!(looks.step(false, at(60_000), &LOOKS_MS), Step::Wait);
        let since = 70_000;
        assert_eq!(looks.step(true, at(since), &LOOKS_MS), Step::Wait);
        let mut seen = Vec::new();
        for ms in (0..=20_000).step_by(50) {
            match looks.step(true, at(since + ms), &LOOKS_MS) {
                Step::Wait => {}
                Step::Look => seen.push(ms),
                Step::Over => break,
            }
        }
        assert_eq!(seen, LOOKS_MS);
    }

    #[test]
    fn a_target_let_go_at_the_titles_reset_is_looked_for_while_the_reset_lasts() {
        let start = Instant::now();
        let mut looks = Looks::default();
        let seen: Vec<_> = (0..=100)
            .step_by(10)
            .filter(|&ms| looks.step(true, start + Duration::from_millis(ms), &RESET_LOOKS_MS) == Step::Look)
            .collect();
        assert_eq!(seen, [0, 20, 50, 100]);
        assert_eq!(RESET_LOOKS_MS[3..], LOOKS_MS);
    }

    #[test]
    fn the_pool_the_title_let_go_just_before_its_reset_goes_with_it() {
        assert_eq!([13_710, 13_711, 13_712].map(|let_go| with_its_frame(let_go, 13_711)), [true; 3]);
        assert_eq!([0, 13_000, 13_709].map(|let_go| with_its_frame(let_go, 13_711)), [false; 3]);
    }

    #[test]
    fn a_reset_is_told_once_all_is_gone_or_after_two_seconds() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut reset = AtReset::none();
        assert!(!reset.over(0, at(60_000)));
        reset.still_asked(at(50));
        reset.since = Some(start);
        reset.texture_let_go(3 << 20, false);
        reset.texture_let_go(5 << 20, true);
        reset.texture_gone(3 << 20, at(40));
        reset.texture_gone(5 << 20, at(201));
        assert!(reset.ready_after.is_zero(), "no new target was asked for since");
        reset.still_asked(at(90));
        assert!(!reset.over(0, at(999)) && reset.over(0, at(1_000)));
        assert!(!reset.over(1, at(1_999)) && reset.over(1, at(2_000)));
        assert_eq!((reset.textures, reset.behind_lists), ([2, 8 << 20], [1, 5 << 20]));
        assert_eq!((reset.gone, reset.gone_early), ([2, 8 << 20], 3 << 20));
        assert_eq!([reset.gone_after, reset.ready_after], [201, 90].map(Duration::from_millis));
    }

    #[test]
    fn copies_nothing_shows_any_more_are_let_go_at_once_after_their_objects() {
        assert_eq!(pace(Duration::ZERO), QUICK);
        assert_eq!(pace(QUICK_FOR), USUAL);
        assert!(LOOKS_MS.iter().all(|&ms| ms <= 1000 || ms % USUAL.as_millis() as u64 == 0));
    }

    #[test]
    fn a_pool_is_replaced_by_a_new_placement_a_new_object_or_the_end_of_its_reservation() {
        let place = Place { address: 0x4000, placement: 7, displaced: false };
        assert!(!place.replaced(7, |_| true));
        assert!(place.replaced(8, |_| true));
        assert!(place.replaced(7, |address| address != 0x4000));
        assert!(Place { displaced: true, ..place }.replaced(7, |_| true));
    }
}
