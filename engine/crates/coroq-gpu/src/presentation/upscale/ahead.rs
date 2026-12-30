// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::rr;
use crate::diag::capture::world_drawn_for;

pub(super) const PATIENCE: Duration = Duration::from_millis(500);
pub(super) const IN_PLAY: Duration = Duration::from_millis(10);
pub(super) const LOOKS_EVERY: Duration = Duration::from_millis(1);

pub(in crate::presentation) fn goes_on_in_play() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked_by(std::env::var("COROQ_UPSCALER_GOES_ON").ok().as_deref());
        tracing::info!(
            on,
            "upscaler: in play, while a runtime makes a new part, the pictures {} (COROQ_UPSCALER_GOES_ON: on unless 0)",
            if on {
                "go on without it at once, and only those lit by Ray Reconstruction wait for it, half a second at most"
            } else {
                "wait for it, half a second at most, and then go on without it"
            }
        );
        on
    })
}

fn asked_by(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(super) fn patience() -> Duration {
    patience_of(goes_on_in_play() && world_drawn_for().is_some(), rr::relied_on)
}

fn patience_of(goes_on: bool, noisy_without: impl FnOnce() -> bool) -> Duration {
    if goes_on && !noisy_without() { IN_PLAY } else { PATIENCE }
}

struct Maker<T> {
    began: Instant,
    thread: JoinHandle<Vec<T>>,
}

pub(super) struct Ahead<T> {
    upscaler: &'static str,
    maker: Mutex<Option<Maker<T>>>,
    without: Arc<AtomicU64>,
}

impl<T: Send + 'static> Ahead<T> {
    pub(super) fn of(upscaler: &'static str) -> Self {
        Self { upscaler, maker: Mutex::new(None), without: Arc::default() }
    }

    fn maker(&self) -> MutexGuard<'_, Option<Maker<T>>> {
        self.maker.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn begin(&self, make: impl FnOnce(&Weak<AtomicU64>) -> Vec<T> + Send + 'static) {
        let context = Arc::downgrade(&self.without);
        let name = format!("coroq-{}-make", self.upscaler.to_ascii_lowercase());
        match std::thread::Builder::new().name(name).spawn(move || make(&context)) {
            Ok(thread) => *self.maker() = Some(Maker { began: Instant::now(), thread }),
            Err(e) => tracing::warn!(
                "{}: its features are made at the first picture that needs them, for want of a thread ({e})",
                self.upscaler
            ),
        }
    }

    pub(super) fn ends_within(&self, patience: Duration) -> bool {
        self.ends_within_from(None, patience)
    }

    pub(super) fn ends_within_from(&self, from: Option<Instant>, patience: Duration) -> bool {
        loop {
            match &*self.maker() {
                Some(maker) if !maker.thread.is_finished() => {
                    if from.map_or(maker.began, |from| from.max(maker.began)).elapsed() >= patience {
                        return false;
                    }
                }
                _ => return true,
            }
            std::thread::sleep(LOOKS_EVERY);
        }
    }

    pub(super) fn age(&self) -> Duration {
        self.maker().as_ref().map_or(Duration::ZERO, |maker| maker.began.elapsed())
    }

    pub(super) fn went_on_without(&self) {
        self.without.fetch_add(1, Relaxed);
    }

    pub(super) fn take(&self) -> Vec<T> {
        let Some(maker) = self.maker().take() else { return Vec::new() };
        let made = maker.thread.join().unwrap_or_default();
        tracing::info!(
            features = made.len(),
            pictures_without = self.without.load(Relaxed),
            "{}: the features made ahead are there for the title's pictures",
            self.upscaler
        );
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::sync::mpsc::channel;

    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn only_a_picture_in_play_that_is_right_without_the_new_part_goes_on_at_once() {
        assert_eq!(patience_of(true, || false), IN_PLAY);
        assert_eq!(patience_of(true, || true), PATIENCE, "the title leaves its light noisy for Ray Reconstruction");
        assert_eq!(patience_of(false, || panic!("not asked")), PATIENCE, "a loading, a menu, or the switch off");
        assert!([None, Some("1"), Some("")].into_iter().all(asked_by) && !asked_by(Some(" 0 ")));
    }

    #[test]
    fn a_picture_waits_a_moment_for_what_is_made_ahead_and_then_goes_on_without() {
        let ahead = Ahead::of("DLSS");
        assert!(ahead.ends_within(Duration::ZERO), "nothing is being made");
        let (end, ended) = channel::<()>();
        ahead.begin(move |_| ended.recv().map(|()| vec![1, 2]).unwrap());
        assert!(!ahead.ends_within(Duration::from_millis(5)));
        assert!(!ahead.ends_within(Duration::from_millis(5)), "the patience counts from the start of the making");
        let from = Instant::now();
        assert!(!ahead.ends_within_from(Some(from), Duration::from_millis(30)));
        assert!(from.elapsed() >= Duration::from_millis(30), "or from the end of what the making waited for");
        end.send(()).unwrap();
        assert!(ahead.ends_within(LONG));
        assert_eq!(ahead.take(), [1, 2]);
        assert_eq!(ahead.take(), [], "taken once");
    }

    #[test]
    fn a_picture_that_cannot_go_on_without_gets_what_is_made_at_its_end() {
        let ahead = Ahead::of("DLSS");
        ahead.begin(|_| {
            std::thread::sleep(Duration::from_millis(20));
            vec![7]
        });
        assert_eq!(ahead.take(), [7]);
        ahead.begin(|_| -> Vec<i32> { std::panic::resume_unwind(Box::new("the maker")) });
        assert_eq!(ahead.take(), [], "one that ended in an error of ours leaves the picture to make its own");
    }

    struct Counted(Arc<AtomicU32>);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Relaxed);
        }
    }

    #[test]
    fn the_end_of_the_context_waits_for_nothing_and_what_is_made_after_it_is_let_go() {
        let (go, gone) = channel::<()>();
        let (tell, told) = channel();
        let released = Arc::new(AtomicU32::new(0));
        let (ahead, made) = (Ahead::of("DLSS"), Counted(released.clone()));
        ahead.begin(move |context| {
            tell.send(context.strong_count()).unwrap();
            gone.recv().unwrap();
            tell.send(context.strong_count()).unwrap();
            vec![made]
        });
        assert_eq!(told.recv(), Ok(1));
        drop(ahead);
        assert_eq!(released.load(Relaxed), 0);
        go.send(()).unwrap();
        assert_eq!(told.recv(), Ok(0), "the maker makes no more for it");
        let began = Instant::now();
        while released.load(Relaxed) == 0 {
            assert!(began.elapsed() < LONG);
            std::thread::yield_now();
        }
        assert_eq!(released.load(Relaxed), 1);
    }
}
