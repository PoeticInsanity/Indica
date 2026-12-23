// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::any::Any;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

const QUICK: Duration = Duration::from_millis(10);
const QUICK_FOR: Duration = Duration::from_secs(1);
const USUAL: Duration = Duration::from_millis(250);
const LOOKS_MS: [u64; 10] = [100, 250, 500, 1000, 2000, 3000, 5000, 8000, 10_000, 15_000];
const RESET_LOOKS_MS: [u64; 12] = [20, 50, 100, 250, 500, 1000, 2000, 3000, 5000, 8000, 10_000, 15_000];
const RESET_SAID_AFTER: Duration = Duration::from_secs(2);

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

struct Left {
    copy: ID3D12Resource,
    bytes: u64,
    place: Option<Place>,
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
    buffers: [u64; 2],
    slots: usize,
    gone: [u64; 2],
    gone_after: Duration,
}

impl AtReset {
    const fn none() -> Self {
        Self {
            since: None,
            title_lists_open: 0,
            textures: [0; 2],
            buffers: [0; 2],
            slots: 0,
            gone: [0; 2],
            gone_after: Duration::ZERO,
        }
    }

    fn begun(&mut self) {
        if self.since.is_none() {
            self.since = Some(Instant::now());
            self.title_lists_open = crate::host::list_fence::title_lists_open();
        }
    }

    fn texture_gone(&mut self, bytes: u64, now: Instant) {
        if let Some(since) = self.since {
            self.gone[0] += 1;
            self.gone[1] += bytes;
            self.gone_after = now.duration_since(since);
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
            gone_after_ms = self.gone_after.as_millis() as u64,
            slots = self.slots,
            title_lists_open = self.title_lists_open,
            "upscaler: what the title let go at its reset goes once the card is done with it, off the title's threads \
             (gone: the textures nothing holds any more, the last of them this long after the first was let go; slots: \
             descriptor slots cleared of them; COROQ_RESET_HOLD_FRAMES=120 holds them all for as many frames)"
        );
    }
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
    let mut w = watched();
    for (copy, bytes) in copies {
        if place.is_none() {
            w.reset.begun();
            w.reset.textures[0] += 1;
            w.reset.textures[1] += bytes;
        }
        w.copies.push(Left { copy, bytes, place, looks: Looks::default() });
    }
    watch(w);
}

pub(crate) fn let_go(thing: Thing) {
    let mut w = watched();
    if let Thing::Buffer(_, bytes) = &thing {
        w.reset.begun();
        w.reset.buffers[0] += 1;
        w.reset.buffers[1] += bytes;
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
        let (mut free, mut due, mut due_at_reset) =
            (Vec::new(), crate::host::FastMap::default(), crate::host::FastMap::default());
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
                    due.insert(left.copy.as_raw() as usize, left.bytes);
                }
                Step::Wait => {}
            }
            w.copies.push(left);
        }
        drop(w);
        drop(free);
        if !due.is_empty() {
            look(&due);
        }
        let slots = if due_at_reset.is_empty() { 0 } else { crate::submission::descriptor::let_go_now(&due_at_reset) };
        w = watched();
        if w.reset.since.is_some() {
            w.reset.slots += slots;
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

fn look(due: &crate::host::FastMap<usize, u64>) {
    let mut shown = crate::submission::descriptor::let_go_of(due);
    if shown.is_empty() {
        return;
    }
    let slots = shown.len();
    shown.sort_unstable();
    shown.dedup();
    let bytes: u64 = shown.iter().filter_map(|copy| due.get(copy)).sum();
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
        assert_eq!(seen, [20, 50, 100]);
        assert_eq!(RESET_LOOKS_MS[2..], LOOKS_MS);
    }

    #[test]
    fn a_reset_is_told_once_all_is_gone_or_after_two_seconds() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut reset = AtReset::none();
        assert!(!reset.over(0, at(60_000)));
        reset.since = Some(start);
        reset.texture_gone(3 << 20, at(40));
        assert!(!reset.over(0, at(999)) && reset.over(0, at(1_000)));
        assert!(!reset.over(1, at(1_999)) && reset.over(1, at(2_000)));
        assert_eq!((reset.gone, reset.gone_after), ([1, 3 << 20], Duration::from_millis(40)));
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
