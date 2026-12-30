// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use super::{ahead, fresh, lock, on_time, shared};
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_NOTES_REST";
const RESTS_AFTER: u32 = 120;
const AT_LEAST: u32 = 2;
const WHOLE_FIRST: u32 = 8;
const TOO_LONG: u32 = 600;

static TURNS: Turns = Turns::of(SWITCH);
static NOTES: Mutex<Notes> = Mutex::new(Notes::new());
static AT_REST: AtomicBool = AtomicBool::new(false);
static WHOLE: AtomicBool = AtomicBool::new(true);
static UNNOTED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turned {
    Resting { images: u32 },
    Awake,
    WholeAgain { images: u32 },
    NotWhole { images: u32 },
}

#[derive(Debug, PartialEq, Eq)]
struct Notes {
    away: u32,
    whole: u32,
    awake: Option<u32>,
    rests: bool,
}

impl Notes {
    const fn new() -> Notes {
        Notes { away: 0, whole: WHOLE_FIRST, awake: None, rests: false }
    }

    fn begins(&mut self, comes: bool, after: Option<u32>) -> Option<Turned> {
        if comes {
            self.away = 0;
            if self.rests {
                *self = Notes { away: 0, whole: 0, awake: Some(0), rests: false };
                return Some(Turned::Awake);
            }
            return None;
        }
        self.away = self.away.saturating_add(1);
        if self.rests || after.is_none_or(|after| self.away < after) {
            return None;
        }
        self.rests = true;
        Some(Turned::Resting { images: self.away })
    }

    fn ends(&mut self, noted: bool) -> Option<Turned> {
        self.whole = if noted { self.whole.saturating_add(1) } else { 0 };
        let images = self.awake? + 1;
        self.awake = Some(images);
        if self.shows() {
            self.awake = None;
            return Some(Turned::WholeAgain { images });
        }
        (images == TOO_LONG).then_some(Turned::NotWhole { images })
    }

    fn shows(&self) -> bool {
        !self.rests && self.whole >= WHOLE_FIRST
    }
}

fn after_by(value: Option<&str>) -> Option<u32> {
    match value.map(str::trim)? {
        "1" | "on" | "true" => Some(RESTS_AFTER),
        images => images.parse().ok().filter(|&images| images >= AT_LEAST),
    }
}

fn after() -> Option<u32> {
    static AFTER: OnceLock<Option<u32>> = OnceLock::new();
    *AFTER.get_or_init(|| {
        let asked = after_by(std::env::var(SWITCH).ok().as_deref());
        let needed = [
            (shared::asked_for(), "what shares its memory is followed"),
            (fresh::goes_without_the_middle(), "the camera is turned once more without an image in the middle too"),
            (on_time::asked(), "images are kept for a refresh of the screen"),
        ];
        let needed = needed.into_iter().find_map(|(needed, why)| needed.then_some(why));
        if let Some(images) = asked {
            tracing::info!(
                target: "coroq_gpu::host",
                images,
                needed = needed.unwrap_or("nothing"),
                "the image in the middle: what the title's lists do is no longer noted once it has not come for that many images, \
                 unless something else needs it, and is again as soon as it comes back, {WHOLE_FIRST} whole images before one is \
                 shown ({SWITCH}: off by default, 1 for {RESTS_AFTER} images, or how many)"
            );
        }
        asked.filter(|_| needed.is_none())
    })
}

pub(in crate::host) fn are_taken() -> bool {
    super::asked() && !(AT_REST.load(Relaxed) && TURNS.on())
}

pub(super) fn are_whole() -> bool {
    WHOLE.load(Relaxed)
}

pub(super) fn image_begins() -> bool {
    let mut notes = lock(&NOTES);
    let turned = notes.begins(super::comes() || fresh::needs_the_notes(), after());
    let shows = notes.shows();
    AT_REST.store(notes.rests, Relaxed);
    WHOLE.store(shows, Relaxed);
    drop(notes);
    if turned == Some(Turned::Awake) {
        ahead::begins_anew();
    }
    said(turned);
    shows
}

pub(super) fn image_ends(noted: bool) {
    let turned = lock(&NOTES).ends(noted);
    said(turned);
}

pub(super) fn a_list_goes(noted: bool) -> bool {
    UNNOTED.fetch_add(u64::from(!noted), Relaxed);
    noted
}

fn said(turned: Option<Turned>) {
    let Some(turned) = turned else { return };
    let lists = UNNOTED.swap(0, Relaxed);
    match turned {
        Turned::Resting { images } => tracing::info!(
            target: "coroq_gpu::host",
            images,
            "the image in the middle: it has not come for that many images, what the title's lists do is no longer noted ({SWITCH})"
        ),
        Turned::Awake => tracing::info!(
            target: "coroq_gpu::host",
            lists,
            "the image in the middle: it comes back, what the title's lists do is noted again; that many went without ({SWITCH})"
        ),
        Turned::WholeAgain { images } => tracing::info!(
            target: "coroq_gpu::host",
            images,
            lists,
            "the image in the middle: all the title's lists are noted again, it may be shown from the next image on ({SWITCH})"
        ),
        Turned::NotWhole { images } => tracing::warn!(
            target: "coroq_gpu::host",
            images,
            lists,
            "the image in the middle: some of the title's lists still go as they were written while nothing was noted, so it is not \
             shown ({SWITCH}=0: always noted)"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_rest_only_where_asked() {
        let after =
            [None, Some(""), Some("0"), Some("off"), Some("-3"), Some("1"), Some(" on "), Some("2"), Some("40")].map(after_by);
        assert_eq!(after[..5], [None; 5]);
        assert_eq!(after[5..], [Some(RESTS_AFTER), Some(RESTS_AFTER), Some(2), Some(40)]);
        let mut notes = Notes::new();
        for image in 0..1000 {
            assert_eq!(notes.begins(false, None), None, "image {image}");
            assert!(notes.shows() && notes.ends(true).is_none());
        }
    }

    #[test]
    fn they_rest_once_it_has_not_come_for_as_many_images_in_a_row() {
        let mut notes = Notes::new();
        for _ in 0..5 {
            assert_eq!([notes.begins(false, Some(3)), notes.begins(false, Some(3)), notes.begins(true, Some(3))], [None; 3]);
        }
        assert_eq!([notes.begins(false, Some(3)), notes.begins(false, Some(3))], [None; 2]);
        assert!(notes.shows());
        assert_eq!(notes.begins(false, Some(3)), Some(Turned::Resting { images: 3 }));
        assert!(!notes.shows());
        assert_eq!(notes.begins(false, Some(3)), None, "said once");
    }

    #[test]
    fn none_is_shown_before_enough_whole_images() {
        let mut notes = Notes::new();
        notes.begins(false, Some(1));
        assert!(notes.rests && notes.ends(false).is_none());
        assert_eq!(notes.begins(true, Some(1)), Some(Turned::Awake));
        for noted in [false, true, true, false] {
            assert!(!notes.shows());
            assert_eq!(notes.ends(noted), None);
            assert_eq!(notes.begins(true, Some(1)), None);
        }
        for whole in 1..WHOLE_FIRST {
            assert_eq!(notes.ends(true), None, "{whole} whole images");
            assert_eq!((notes.begins(true, Some(1)), notes.shows()), (None, false));
        }
        assert_eq!(notes.ends(true), Some(Turned::WholeAgain { images: 4 + WHOLE_FIRST }));
        assert!(notes.shows() && notes.awake.is_none());
    }

    #[test]
    fn a_list_that_is_never_written_again_is_said_once() {
        let mut notes = Notes::new();
        notes.begins(false, Some(1));
        notes.begins(true, Some(1));
        let said: Vec<_> = (0..2 * TOO_LONG).filter_map(|_| notes.ends(false)).collect();
        assert_eq!(said, [Turned::NotWhole { images: TOO_LONG }]);
        assert!(!notes.shows());
    }
}
