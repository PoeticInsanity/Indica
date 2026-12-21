// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

const QUICK: Duration = Duration::from_millis(10);
const QUICK_FOR: Duration = Duration::from_secs(1);
const USUAL: Duration = Duration::from_millis(250);
const LOOKS_MS: [u64; 10] = [100, 250, 500, 1000, 2000, 3000, 5000, 8000, 10_000, 15_000];

fn on() -> bool {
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
    fn step(&mut self, replaced: bool, now: Instant) -> Step {
        if !replaced {
            return Step::Wait;
        }
        let since = *self.since.get_or_insert(now);
        match LOOKS_MS.get(self.done) {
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
    place: Place,
    looks: Looks,
}
unsafe impl Send for Left {}

struct Watched {
    copies: Vec<Left>,
    added: Option<Instant>,
    running: bool,
}

static WATCHED: Mutex<Watched> = Mutex::new(Watched { copies: Vec::new(), added: None, running: false });
static ADDED: Condvar = Condvar::new();

fn watched() -> MutexGuard<'static, Watched> {
    WATCHED.lock().unwrap_or_else(|e| e.into_inner())
}

fn pace(since_added: Duration) -> Duration {
    if since_added < QUICK_FOR { QUICK } else { USUAL }
}

pub(crate) fn add(place: Place, copies: impl IntoIterator<Item = (ID3D12Resource, u64)>) {
    if !on() {
        return;
    }
    let mut w = watched();
    w.copies.extend(copies.into_iter().map(|(copy, bytes)| Left { copy, bytes, place, looks: Looks::default() }));
    w.added = Some(Instant::now());
    if std::mem::replace(&mut w.running, true) {
        ADDED.notify_one();
        return;
    }
    if let Err(why) = std::thread::Builder::new().name("coroq-pool-slots".to_owned()).spawn(run) {
        w.running = false;
        let copies = std::mem::take(&mut w.copies);
        drop(w);
        drop(copies);
        tracing::warn!(%why, "alias pool: the thread that looks for slots of a replaced pool could not start");
    }
}

fn run() {
    let mut w = watched();
    while !w.copies.is_empty() {
        let pace = pace(w.added.map_or(QUICK_FOR, |at| at.elapsed()));
        w = ADDED.wait_timeout(w, pace).unwrap_or_else(|e| e.into_inner()).0;
        let now = Instant::now();
        let held = crate::presentation::upscale::reset::holding();
        let placement = crate::memory::regions::pool_placements();
        let reserved = |address| crate::memory::regions::pool_range_of(address).is_some();
        let (mut free, mut due) = (Vec::new(), crate::host::FastMap::default());
        for mut left in std::mem::take(&mut w.copies) {
            if crate::host::references(&left.copy) == 1 {
                free.push(left);
                continue;
            }
            match left.looks.step(!held && left.place.replaced(placement, reserved), now) {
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
        w = watched();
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
        assert_eq!(looks.step(false, at(0)), Step::Wait);
        assert_eq!(looks.step(false, at(60_000)), Step::Wait);
        let since = 70_000;
        assert_eq!(looks.step(true, at(since)), Step::Wait);
        let mut seen = Vec::new();
        for ms in (0..=20_000).step_by(50) {
            match looks.step(true, at(since + ms)) {
                Step::Wait => {}
                Step::Look => seen.push(ms),
                Step::Over => break,
            }
        }
        assert_eq!(seen, LOOKS_MS);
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
