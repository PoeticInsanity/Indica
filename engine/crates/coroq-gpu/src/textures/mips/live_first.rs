// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{GOING_FRAMES, Store};
use crate::memory::card_budget::Figures;
use crate::textures::heap::refused::{self, SIZES, size_class};

const LEAST_AGE: Duration = Duration::from_secs(2);
const READY_MOST: u64 = 64 << 20;
const READY_LEAST: u64 = 1 << 20;
const QUIET_MS: u64 = 5_000;
const EASE_MS: u64 = 2_000;

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_MIP_LIVE_FIRST").ok().as_deref());
        tracing::info!(
            on,
            least_age_s = LEAST_AGE.as_secs(),
            ready_most_mb = READY_MOST >> 20,
            "mip store: a texture in use that finds no room on the card {} (COROQ_MIP_LIVE_FIRST: on unless 0)",
            if on {
                "has the kept ones of its size give way to the next, the oldest first and those asked for again last, and \
                 room held ready in their heaps while that goes on"
            } else {
                "goes to the PC's memory while the kept ones stay for 10 s"
            }
        );
        on
    })
}

fn switch_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

#[derive(Default)]
pub(crate) struct Room {
    ready: [u64; SIZES],
    ease_ms: [u64; SIZES],
    next: u64,
}

impl Room {
    fn idle(&self) -> bool {
        self.ready == [0; SIZES]
    }

    pub(crate) fn asked(&mut self, refused: [u64; SIZES], free: [u64; SIZES], now_ms: u64) -> [u64; SIZES] {
        std::array::from_fn(|i| {
            let refused = refused[i].min(READY_MOST);
            if refused > 0 {
                self.ready[i] = (self.ready[i] + refused).min(READY_MOST);
                self.ease_ms[i] = now_ms + QUIET_MS;
            } else if self.ready[i] > 0 && now_ms >= self.ease_ms[i] {
                self.ready[i] = Some(self.ready[i] / 4 * 3).filter(|&n| n >= READY_LEAST).unwrap_or(0);
                self.ease_ms[i] = now_ms + EASE_MS;
            }
            refused.max(self.ready[i].saturating_sub(free[i]))
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Kept {
    since: u64,
    bytes: u64,
    returned: bool,
}

fn chosen(kept: &[Kept], mut asked: [u64; SIZES]) -> Vec<u64> {
    let mut out = Vec::new();
    for returned in [false, true] {
        for k in kept.iter().filter(|k| k.returned == returned) {
            let left = &mut asked[size_class(k.bytes)];
            if *left > 0 {
                *left = left.saturating_sub(k.bytes);
                out.push(k.since);
            }
        }
    }
    out
}

impl Store {
    pub(super) fn live_first(&mut self, frame: u64, f: &Figures) {
        if !enabled() || frame < self.live.next || (self.live.idle() && !refused::waiting()) {
            return;
        }
        let Some(free) = refused::free_by_size() else { return };
        if !f.pressed(true) {
            self.live.ready = [0; SIZES];
        }
        self.make_way(frame, refused::take(), free, crate::host::now_ms());
    }

    fn make_way(&mut self, frame: u64, refused: [u64; SIZES], free: [u64; SIZES], now_ms: u64) {
        self.live.next = frame + GOING_FRAMES + 1;
        let asked = self.live.asked(refused, free, now_ms);
        for (said, ready) in READY.iter().zip(self.live.ready) {
            said.store(ready, Relaxed);
        }
        if asked == [0; SIZES] {
            return;
        }
        let now = Instant::now();
        let kept: Vec<Kept> = self
            .kept
            .iter()
            .take_while(|(_, k)| now.saturating_duration_since(k.at) >= LEAST_AGE)
            .filter_map(|(&since, k)| Some((since, self.by_name.get(&k.name)?)))
            .map(|(since, s)| Kept { since, bytes: s.bytes, returned: s.returns > 0 })
            .collect();
        for since in chosen(&kept, asked) {
            if let Some(bytes) = self.drop_kept(since, frame) {
                GAVE_WAY[0].fetch_add(1, Relaxed);
                GAVE_WAY[1].fetch_add(bytes, Relaxed);
            }
        }
    }
}

static READY: [AtomicU64; SIZES] = [const { AtomicU64::new(0) }; SIZES];
static GAVE_WAY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

const AGES_S: [u64; 4] = [1, 2, 5, 10];
static RETURNED: [AtomicU64; AGES_S.len() + 1] = [const { AtomicU64::new(0) }; AGES_S.len() + 1];

fn age_class(age: Duration) -> usize {
    AGES_S.iter().position(|&s| age < Duration::from_secs(s)).unwrap_or(AGES_S.len())
}

pub(super) fn returned_after(age: Duration) {
    RETURNED[age_class(age)].fetch_add(1, Relaxed);
}

pub(super) fn report() {
    static SAID: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let ever = refused::ever();
    let all: u64 = ever.iter().map(|e| e[0]).sum();
    if all == 0 {
        return;
    }
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.as_ref().is_some_and(|&(at, last)| last == all || at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        *said = Some((Instant::now(), all));
    }
    let [small, medium, large, larger] = ever.map(|[n, bytes]| format!("{n} ({} MB)", bytes >> 20));
    let mb = |of: [u64; SIZES]| of.map(|bytes| bytes >> 20);
    let free = refused::free_by_size().map_or_else(|| "busy at the look".to_owned(), |free| format!("{:?} MB", mb(free)));
    let returned: [u64; AGES_S.len() + 1] = std::array::from_fn(|i| RETURNED[i].load(Relaxed));
    tracing::info!(
        "streamed textures with no room on the card since the start (COROQ_MIP_LIVE_FIRST {}): up to {} KiB {small}, up \
         to 1 MiB {medium}, up to 4 MiB {large}, larger {larger}; kept ones that gave way {} ({} MB); held ready by size \
         {:?} MB, free in their heaps {free}; textures asked for again after being kept less than {AGES_S:?} s, or \
         longer: {returned:?}",
        if enabled() { "on" } else { "off" },
        refused::small_most() >> 10,
        GAVE_WAY[0].load(Relaxed),
        GAVE_WAY[1].load(Relaxed) >> 20,
        mb(std::array::from_fn(|i| READY[i].load(Relaxed))),
    );
}

#[cfg(test)]
mod tests {
    use super::super::{Hosted, Name};
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn what_was_refused_is_held_ready_then_let_go_by_quarters() {
        let mut room = Room::default();
        assert!(room.idle());
        assert_eq!(room.asked([0; SIZES], [0; SIZES], 1_000), [0; SIZES]);
        assert_eq!(room.asked([0, 3 * MB, 0, 0], [0; SIZES], 1_000), [0, 3 * MB, 0, 0]);
        assert_eq!(room.asked([0, 2 * MB, 0, 0], [0, MB, 0, 0], 1_100), [0, 4 * MB, 0, 0], "3 and 2 less what is free");
        assert_eq!(room.asked([0; SIZES], [0, 5 * MB, 0, 0], 6_099), [0; SIZES], "the room is there");
        assert_eq!(room.ready, [0, 5 * MB, 0, 0]);
        assert_eq!(room.asked([0; SIZES], [0, 2 * MB, 0, 0], 6_100), [0, 5 * MB / 4 * 3 - 2 * MB, 0, 0]);
        let mut now = 6_100;
        while !room.idle() {
            now += EASE_MS;
            room.asked([0; SIZES], [u64::MAX; SIZES], now);
        }
        assert_eq!(now, 6_100 + 5 * EASE_MS);
    }

    #[test]
    fn a_refusal_frees_as_much_again_even_where_the_free_room_is_in_pieces() {
        let mut room = Room::default();
        assert_eq!(room.asked([0, 0, 9 * MB, 0], [0, 0, 200 * MB, 0], 0), [0, 0, 9 * MB, 0]);
        assert_eq!(room.asked([0, 0, 0, 500 * MB], [0; SIZES], 0), [0, 0, 9 * MB, READY_MOST], "never more at once");
        assert_eq!(room.ready, [0, 0, 9 * MB, READY_MOST]);
        assert_eq!(room.asked([0; SIZES], [0; SIZES], 1), [0, 0, 9 * MB, READY_MOST]);
    }

    #[test]
    fn the_oldest_of_the_size_go_first_and_those_asked_for_again_last() {
        let kept = |since, bytes, returned| Kept { since, bytes, returned };
        let all = [
            kept(1, MB, true),
            kept(2, 3 * MB, false),
            kept(3, MB, false),
            kept(4, MB, false),
            kept(5, 5 * MB, false),
            kept(6, MB, true),
        ];
        assert_eq!(chosen(&all, [0, MB, 0, 0]), [3]);
        assert_eq!(chosen(&all, [0, MB + 1, 0, 0]), [3, 4]);
        assert_eq!(chosen(&all, [0, 3 * MB, 0, 0]), [3, 4, 1]);
        assert_eq!(chosen(&all, [0, 90 * MB, 0, 0]), [3, 4, 1, 6]);
        assert_eq!(chosen(&all, [64 << 10, 0, MB, 1]), [2, 5]);
        assert!(chosen(&all, [0; SIZES]).is_empty());
    }

    fn keep(store: &mut Store, path: u32, bytes: u64, age_s: u64) -> Name {
        let name = Name { path, index: 0, first: 0 };
        let hosted = Hosted::unallocated_handle();
        assert!(store.enter(name, [0; 14], &hosted));
        store.release_with(name, &hosted, || Some(bytes), |_| {}, false);
        let mut kept = store.kept.last_entry().unwrap();
        let at = &mut kept.get_mut().at;
        *at = at.checked_sub(Duration::from_secs(age_s)).unwrap();
        name
    }

    #[test]
    fn kept_textures_give_way_to_those_in_use_and_no_other() {
        let mut store = Store::default();
        let in_use = Name { path: 90, index: 0, first: 0 };
        assert!(store.enter(in_use, [0; 14], &Hosted::unallocated_handle()));
        let kept: Vec<Name> = [(1, MB, 9), (2, 6 * MB, 8), (3, MB, 7), (4, MB, 3), (5, MB, 1), (6, MB, 0)]
            .map(|(path, bytes, age_s)| keep(&mut store, path, bytes, age_s))
            .to_vec();
        let left = |store: &Store| kept.iter().filter(|n| store.by_name.contains_key(n)).map(|n| n.path).collect::<Vec<_>>();

        store.make_way(10, [0; SIZES], [0; SIZES], 0);
        assert_eq!(left(&store), [1, 2, 3, 4, 5, 6]);
        store.make_way(14, [0, MB, 0, 0], [0; SIZES], 0);
        assert_eq!((left(&store), store.kept_bytes, store.live.next), (vec![2, 3, 4, 5, 6], 10 * MB, 14 + GOING_FRAMES + 1));
        store.make_way(18, [0; SIZES], [0, MB, 0, 0], 100);
        assert_eq!(left(&store), [2, 3, 4, 5, 6], "the room of the first is back");
        store.make_way(22, [0, 40 * MB, 0, 0], [0; SIZES], 200);
        assert_eq!(left(&store), [2, 5, 6], "one kept less than 2 s stays, and so does another size");
        assert!(store.by_name.contains_key(&in_use));
        assert_eq!((store.kept.len(), store.kept_bytes), (3, 8 * MB));
        assert_eq!(store.going.iter().filter(|g| g.1 == 22).map(|g| g.2).sum::<u64>(), 2 * MB, "the card may still read them");
    }

    #[test]
    fn an_age_falls_between_its_bounds() {
        let ms = Duration::from_millis;
        assert_eq!([0, 999, 1_000, 1_999, 4_999, 9_999, 10_000, 600_000].map(|n| age_class(ms(n))), [0, 0, 1, 1, 2, 3, 4, 4]);
    }

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert!(switch_on(None) && switch_on(Some("1")) && !switch_on(Some(" 0 ")));
    }
}
