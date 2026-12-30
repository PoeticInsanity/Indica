// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::dlssfg;
use crate::diag::capture::world_drawn_for;
use crate::diag::long_present::{self, Mark};

const SWITCH: &str = "COROQ_GENERATOR_WORLD_S";
const LONGEST_S: f64 = 600.0;
const LOADS: u32 = 30;
const FIRST: u32 = 3;
const TIMES_TOLD: u32 = 8;

fn long_of(value: Option<&str>) -> Option<Duration> {
    let seconds: f64 = value?.trim().parse().ok().filter(|seconds| *seconds > 0.0)?;
    Some(Duration::from_secs_f64(seconds.min(LONGEST_S)))
}

fn long() -> Option<Duration> {
    static LONG: LazyLock<Option<Duration>> = LazyLock::new(|| long_of(std::env::var(SWITCH).ok().as_deref()));
    *LONG
}

static LET_GO: AtomicBool = AtomicBool::new(false);
static AFTER_LOADING: AtomicBool = AtomicBool::new(false);
static WAIT: Mutex<Wait> = Mutex::new(Wait::new());
static PAUSED: OnceLock<fn() -> bool> = OnceLock::new();

pub fn set_pause_source(source: fn() -> bool) {
    _ = PAUSED.set(source);
}

struct Wait {
    said: bool,
    over: bool,
    images: u32,
    without: u32,
    after_loading: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Told {
    Held,
    LetGo { images: u32 },
    Loading,
    Loaded { images: u32 },
}

impl Wait {
    const fn new() -> Wait {
        Wait { said: false, over: false, images: 0, without: 0, after_loading: false }
    }

    fn goes_on(&mut self, long: Duration, world: Option<Duration>, paused: bool) -> Option<Told> {
        let Some(world) = world else {
            self.without = self.without.saturating_add(u32::from(!paused));
            if self.without < LOADS || self.after_loading {
                return None;
            }
            (self.after_loading, self.images) = (true, 0);
            return Some(Told::Loading);
        };
        self.without = 0;
        if !self.after_loading {
            return None;
        }
        if world < long {
            self.images += 1;
            return None;
        }
        self.after_loading = false;
        Some(Told::Loaded { images: self.images })
    }

    fn image(&mut self, long: Duration, asked: bool, world: Option<Duration>, paused: bool) -> Option<Told> {
        if self.over {
            return self.goes_on(long, world, paused).filter(|_| asked);
        }
        if world.is_some_and(|world| world >= long) {
            self.over = true;
            return self.said.then_some(Told::LetGo { images: self.images });
        }
        if !asked {
            return None;
        }
        self.images += u32::from(world.is_some());
        let said = std::mem::replace(&mut self.said, true);
        (!said).then_some(Told::Held)
    }
}

pub fn holding() -> bool {
    long().is_some() && !LET_GO.load(Relaxed)
}

pub(crate) fn after_loading() -> bool {
    AFTER_LOADING.load(Relaxed)
}

#[cfg(test)]
pub(crate) fn after_loading_for_test(waits: bool) {
    AFTER_LOADING.store(waits, Relaxed);
}

pub(crate) fn image() {
    let Some(long) = long() else { return };
    let world = world_drawn_for();
    let paused = world.is_none() && PAUSED.get().is_some_and(|paused| paused());
    let mut wait = held(&WAIT);
    let told = wait.image(long, dlssfg::requested(), world, paused);
    LET_GO.store(wait.over, Relaxed);
    AFTER_LOADING.store(wait.after_loading, Relaxed);
    drop(wait);
    let seconds = long.as_secs_f64();
    match told {
        Some(Told::Held) => tracing::info!(
            "frame generation: held until the world has been drawn for {seconds} s in a row; until then its feature is not \
             made, no generated image is shown and the images go as with frame generation off ({SWITCH})"
        ),
        Some(Told::LetGo { images }) => tracing::info!(
            images,
            "frame generation: let go, the world has been drawn for {seconds} s in a row; {images} images of the world shown \
             without it ({SWITCH})"
        ),
        Some(Told::Loading) => tracing::info!(
            "frame generation: {LOADS} images in a row without the world and without a pause, a loading screen; no generated \
             image is shown until the world has been drawn for {seconds} s in a row, what makes them is kept ({SWITCH})"
        ),
        Some(Told::Loaded { images }) => tracing::info!(
            images,
            "frame generation: goes on after the loading screen, the world has been drawn for {seconds} s in a row; {images} \
             images of the world shown without it ({SWITCH})"
        ),
        None => {}
    }
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

static TIMES: AtomicU32 = AtomicU32::new(0);
static TO_TELL: AtomicU32 = AtomicU32::new(0);
static MADE: Mutex<Option<Instant>> = Mutex::new(None);

pub(super) fn made(by: &str) {
    crate::host::queue_trail::sends::a_generator_starts();
    if TIMES.fetch_add(1, Relaxed) >= TIMES_TOLD {
        return;
    }
    *held(&MADE) = Some(Instant::now());
    TO_TELL.store(FIRST, Relaxed);
    tracing::info!("frame generation: {by} is made or turned on, {}; its first {FIRST} images are told", in_the_world());
}

pub(super) fn begins() -> Option<Mark> {
    (TO_TELL.load(Relaxed) != 0).then(long_present::marked).flatten()
}

pub(super) fn given(by: &str, each: u32, reset: bool) {
    given_since(None, by, each, reset);
}

pub(super) fn given_since(began: Option<Mark>, by: &str, each: u32, reset: bool) {
    let Ok(left) = TO_TELL.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(1)) else { return };
    let since = held(&MADE).map_or(0.0, |made| made.elapsed().as_secs_f64() * 1e3);
    tracing::info!(
        reset,
        "frame generation: image {} of the first {FIRST} handed to {by}, {each} generated, {since:.1} ms after it was made, {}{}",
        FIRST + 1 - left,
        in_the_world(),
        began.and_then(|began| began.parts()).map_or_else(String::new, |parts| format!("; handed over in {parts}"))
    );
}

fn in_the_world() -> String {
    world_drawn_for().map_or_else(|| "no world drawn".to_owned(), |world| format!("{:.2} s into the world", world.as_secs_f64()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_waits_only_when_it_is_told_for_how_long() {
        for word in [None, Some(""), Some("0"), Some("-3"), Some("later"), Some("NaN")] {
            assert_eq!(long_of(word), None, "{word:?}");
        }
        assert_eq!(long_of(Some(" 5 ")), Some(Duration::from_secs(5)));
        assert_eq!(long_of(Some("2.5")), Some(Duration::from_millis(2500)));
        assert_eq!(long_of(Some("inf")), Some(Duration::from_secs(600)));
    }

    #[test]
    fn it_is_let_go_once_the_world_is_drawn_long_enough_in_a_row() {
        let long = Duration::from_secs(5);
        let mut wait = Wait::new();
        let mut image = |asked, world: Option<u64>| wait.image(long, asked, world.map(Duration::from_secs), false);
        assert_eq!(image(false, None), None, "not asked for");
        assert_eq!(image(true, None), Some(Told::Held));
        assert_eq!([image(true, None), image(true, Some(0)), image(true, Some(4))], [None, None, None], "said once");
        assert_eq!([image(true, None), image(true, Some(0))], [None, None], "a loading screen starts the count again");
        assert_eq!(image(true, Some(5)), Some(Told::LetGo { images: 3 }));
        assert_eq!([image(true, None), image(true, Some(0))], [None, None], "one image without the world is no loading screen");
    }

    #[test]
    fn a_loading_screen_makes_it_wait_again_and_a_pause_does_not() {
        let long = Duration::from_secs(2);
        let mut wait = Wait::new();
        assert_eq!(wait.image(long, true, Some(long), false), None);
        assert!(wait.over && !wait.after_loading);
        let images = |wait: &mut Wait, count: u32, world: Option<u64>, paused| {
            (0..count).filter_map(|_| wait.image(long, true, world.map(Duration::from_secs), paused)).collect::<Vec<_>>()
        };
        assert_eq!(images(&mut wait, 10 * LOADS, None, true), [], "the map or the pause menu, however long");
        assert_eq!(images(&mut wait, LOADS - 1, None, false), []);
        assert_eq!(images(&mut wait, 1, Some(0), false), [], "the world is back too soon for a loading screen");
        assert_eq!(images(&mut wait, LOADS - 1, None, false), [], "counted from the start again");
        assert!(!wait.after_loading);
        assert_eq!(images(&mut wait, 200, None, false), [Told::Loading], "said once");
        assert!(wait.after_loading && wait.over, "what makes the images is not let go of");
        assert_eq!(images(&mut wait, 7, Some(0), false), []);
        assert_eq!(images(&mut wait, 3, Some(1), false), []);
        assert_eq!(images(&mut wait, 5, Some(2), false), [Told::Loaded { images: 10 }]);
        assert!(!wait.after_loading);
        assert_eq!(images(&mut wait, LOADS, None, false), [Told::Loading], "each loading screen");
    }

    #[test]
    fn a_loading_screen_without_generation_is_waited_for_and_not_said() {
        let long = Duration::from_secs(2);
        let mut wait = Wait::new();
        wait.image(long, false, Some(long), false);
        assert!((0..LOADS).all(|_| wait.image(long, false, None, false).is_none()));
        assert!(wait.after_loading);
    }

    #[test]
    fn unasked_for_nothing_is_said() {
        let mut wait = Wait::new();
        assert_eq!(wait.image(Duration::from_secs(1), false, Some(Duration::from_secs(2)), false), None);
        assert!(wait.over);
    }
}
