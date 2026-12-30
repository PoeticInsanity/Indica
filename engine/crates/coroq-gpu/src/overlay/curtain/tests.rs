// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const FRAME: Duration = Duration::from_millis(16);
const TILES: f32 = 1.15;
const NO_TILES: f32 = 1.02;
const BULK: u64 = 2_000;
const LIVING_CITY: u64 = 40;
const DARK: std::ops::Range<u64> = 20..100;

struct Loading {
    clean_is_enough: bool,
    a_second_in_play: u64,
    pending: u64,
    makes_features: bool,
    unseen: bool,
}

impl Loading {
    fn of(clean_is_enough: bool, a_second_in_play: u64) -> Self {
        Loading { clean_is_enough, a_second_in_play, pending: 0, makes_features: false, unseen: false }
    }

    fn leaves_after(&self, score: impl Fn(f32) -> f32) -> f32 {
        let began = Instant::now();
        let mut s = initial(began, 0, self.clean_is_enough);
        s.makes_features = self.makes_features;
        s.unseen = self.unseen;
        let (mut now, mut game, mut percent) = (began, None, 0);
        let mut came = 0.0;
        for frame in 0u64.. {
            now += FRAME;
            let plays = frame >= DARK.end;
            came += FRAME.as_secs_f64() * if plays { self.a_second_in_play } else { BULK } as f64;
            let draws = if DARK.contains(&frame) { 0 } else { WORLD_DRAWS };
            advance(&mut s, now, draws, self.pending, came as u64, false);
            if !plays {
                continue;
            }
            let since = (now - *game.get_or_insert(now)).as_secs_f32();
            let shown = s.progress_for_test().expect("the world is there");
            assert!(shown >= percent, "{shown} % after {percent} %");
            percent = shown;
            if s.phase == Phase::Down {
                return since;
            }
            assert!(s.phase == Phase::Up && since < 60.0, "{since} s");
            if !self.unseen && frame.is_multiple_of(EVERY) {
                s.looked(now, score(since), None);
            }
        }
        unreachable!()
    }
}

fn about(time: f32, expected: f32) {
    assert!((time - expected).abs() < 0.3, "{time} s where {expected} s were expected");
}

#[test]
fn a_picture_that_stays_without_tiles_lifts_the_curtain_in_a_city_that_never_calms() {
    let settles = |since: f32| if since < 1.8 { TILES } else { NO_TILES };
    about(Loading::of(true, LIVING_CITY).leaves_after(settles), 3.8);
    about(Loading::of(true, LIVING_CITY).leaves_after(|_| NO_TILES), LEAST.as_secs_f32());
    about(Loading::of(false, LIVING_CITY).leaves_after(settles), MOST.as_secs_f32());
}

#[test]
fn a_picture_with_tiles_keeps_the_curtain_as_long_as_before() {
    let by_moments = |since: f32| if (since % 1.6) < 0.2 { TILES } else { NO_TILES };
    for clean_is_enough in [true, false] {
        let loading = Loading::of(clean_is_enough, LIVING_CITY);
        about(loading.leaves_after(|_| TILES), MOST.as_secs_f32());
        about(loading.leaves_after(by_moments), MOST.as_secs_f32());
    }
}

#[test]
fn a_world_whose_structures_still_come_in_bulk_keeps_the_curtain_as_long_as_before() {
    for a_second in [BULK, BULK / 2] {
        let [new, old] = [true, false].map(|clean_is_enough| Loading::of(clean_is_enough, a_second).leaves_after(|_| NO_TILES));
        assert_eq!(new, old);
        about(new, MOST.as_secs_f32());
    }
}

#[test]
fn a_calm_world_lifts_the_curtain_when_it_did() {
    let settles = |since: f32| if since < 3.0 { TILES } else { NO_TILES };
    let [new, old] = [true, false].map(|clean_is_enough| Loading::of(clean_is_enough, 0).leaves_after(settles));
    assert_eq!(new, old);
    assert!(new > 3.0 && new < 5.0, "{new} s");
}

#[test]
fn a_clean_picture_still_waits_for_the_pipelines_and_the_upscalers_features() {
    let mut loading = Loading::of(true, LIVING_CITY);
    loading.pending = PIPELINES_LEFT + 1;
    about(loading.leaves_after(|_| NO_TILES), MOST.as_secs_f32());
    let mut loading = Loading::of(true, LIVING_CITY);
    loading.makes_features = true;
    about(loading.leaves_after(|_| NO_TILES), MOST.as_secs_f32());
}

#[test]
fn a_picture_nobody_looks_at_lifts_the_curtain_once_most_of_the_world_has_come() {
    let nobody = |_: f32| unreachable!("nobody looks");
    let of = |a_second| Loading { unseen: true, ..Loading::of(true, a_second) };
    for a_second in [0, LIVING_CITY] {
        about(of(a_second).leaves_after(nobody), LEAST.as_secs_f32());
    }
    let waits = Loading { pending: PIPELINES_LEFT + 1, ..of(0) };
    let makes = Loading { makes_features: true, ..of(0) };
    for loading in [of(BULK), waits, makes] {
        about(loading.leaves_after(nobody), MOST.as_secs_f32());
    }
}

#[test]
fn few_looks_or_a_long_frame_are_not_a_picture_that_stays_clean() {
    let began = Instant::now();
    let mut s = initial(began, 0, true);
    s.looked(began, NO_TILES, None);
    assert!(!s.calm(began + 10 * CLEAN_FOR), "one look before a long frame");
    for _ in 1..CLEAN_LOOKS {
        s.looked(began + FRAME, NO_TILES, None);
    }
    assert!(!s.calm(began + FRAME) && s.calm(began + CLEAN_FOR));
    s.looked(began + CLEAN_FOR, TILES, None);
    assert!(!s.calm(began + 10 * CLEAN_FOR), "tiles came back");
}

#[test]
fn it_hides_the_world_only_while_it_covers_all_of_it() {
    for fullscreen in [false, true] {
        let mut now = Instant::now();
        let mut s = initial(now, 0, true);
        let mut goes_on = |frames: u32, draws: u64| {
            for _ in 0..frames {
                now += FRAME;
                advance(&mut s, now, draws, 0, 0, false);
            }
            (s.phase, hides(s.phase.is_drawn(), s.view(now, fullscreen)))
        };
        assert_eq!(goes_on(5_000, WORLD_DRAWS), (Phase::Watching, false), "a whole game without a dark picture");
        assert_eq!(goes_on(60, 0), (Phase::Up, true));
        assert_eq!(goes_on(60, WORLD_DRAWS), (Phase::Up, fullscreen), "the badge leaves the world in sight");
        assert_eq!(goes_on(5_000, WORLD_DRAWS), (Phase::Done, false));
    }
}
