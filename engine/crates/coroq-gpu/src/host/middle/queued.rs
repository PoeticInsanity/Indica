// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandList;

use super::last_look::{Awaits, LastLook};
use super::{next_body, next_camera};
use crate::diag::turns::Turns;
use crate::host::flights::{Late, line};
use crate::presentation::framegen::dlssfg;
use crate::presentation::{lead, middle_image};
use crate::submission::queue::host_queues::GRAPHICS;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_QUEUED";

static WENT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

#[cfg(test)]
pub(crate) static BEHIND_FOR_TEST: AtomicU64 = AtomicU64::new(0);

pub(super) struct Part {
    pub(super) of: u64,
    pub(super) lists: Vec<Option<ID3D12CommandList>>,
}

pub(super) struct Behind {
    drawn_by: Vec<u64>,
}

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = middle_image::brings(SWITCH);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: each part of its lists goes to the card once the card has drawn that part of the title's \
             image, and stands there behind the parts still to draw, so that the card has work when that image ends \
             ({SWITCH}=0: all at once, when that image ends)"
        );
        on
    })
}

fn leaves_by(drawn_by: &[u64], has_a_camera_to_wait_for: bool, once_all_has_run: Option<impl FnOnce() -> u64>) -> u64 {
    let last = drawn_by.iter().copied().max().unwrap_or(0);
    let before_the_last = || drawn_by.iter().copied().filter(|&fence| fence < last).max().unwrap_or(0);
    if has_a_camera_to_wait_for { once_all_has_run.map_or(last, |run| run()) } else { before_the_last() }
}

impl Behind {
    pub(super) fn the_titles(parts: &[Part]) -> Option<Behind> {
        static TURNS: Turns = Turns::of(SWITCH);
        if !(asked() && TURNS.on()) || parts.is_empty() {
            return None;
        }
        let line = line();
        let drawn_by = |part: &Part| {
            line.line.iter().find_map(|item| match item {
                Late::Run(flight) if flight.number == part.of && flight.queue == GRAPHICS => Some(flight.fence),
                _ => None,
            })
        };
        parts.iter().map(drawn_by).collect::<Option<_>>().map(|drawn_by| Behind { drawn_by })
    }

    pub(super) fn leaves_by(&self, once_all_has_run: impl FnOnce() -> u64) -> u64 {
        let generated = dlssfg::serves_the_middle().then_some(once_all_has_run);
        let waits = next_camera::foresees_at_the_last() || next_body::comes_after_the_camera() || lead::has_the_next_camera_in_time();
        leaves_by(&self.drawn_by, waits, generated)
    }

    pub(super) fn last_look(&self, leaves_by: u64, awaits: Awaits) -> LastLook {
        LastLook::before(&self.drawn_by, leaves_by, awaits)
    }

    pub(super) fn may_go_once(&self, part: usize) -> u64 {
        self.drawn_by[part]
    }

    pub(super) fn goes(&self, part: usize, done: Option<u64>) {
        let last = self.drawn_by.iter().copied().max().unwrap_or(0);
        let ahead = done.is_some_and(|done| done < last);
        WENT[0].fetch_add(u64::from(part == 0), Ordering::Relaxed);
        WENT[1 + usize::from(!ahead)].fetch_add(1, Ordering::Relaxed);
        #[cfg(test)]
        BEHIND_FOR_TEST.fetch_add(u64::from(ahead), Ordering::Relaxed);
    }
}

pub(super) fn taken() -> String {
    let [images, ahead, after] = WENT.each_ref().map(|count| count.swap(0, Ordering::Relaxed));
    if images == 0 {
        return String::new();
    }
    let each = |parts: u64| parts as f64 / images as f64;
    format!(
        "; {images} sent part by part, {:.1} of {:.1} parts while the card still drew the title's image ({SWITCH})",
        each(ahead),
        each(ahead + after),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING_MORE: Option<fn() -> u64> = None;

    #[test]
    fn an_image_leaves_at_the_latest_when_the_card_begins_the_titles_last_part() {
        let leaves_by = |drawn_by: &[u64]| leaves_by(drawn_by, false, NOTHING_MORE);
        assert_eq!(leaves_by(&[40, 50, 50, 60]), 50);
        assert_eq!(leaves_by(&[40, 60, 60]), 40, "both parts of the last submission end together");
        assert_eq!([leaves_by(&[60]), leaves_by(&[60, 60])], [0; 2], "nothing to wait for");
    }

    #[test]
    fn an_image_whose_next_camera_comes_in_time_waits_for_it_until_the_card_ends_the_titles_image() {
        assert_eq!([&[40, 50, 50, 60][..], &[60], &[]].map(|drawn_by| leaves_by(drawn_by, true, NOTHING_MORE)), [60, 60, 0]);
    }

    #[test]
    fn it_waits_for_that_camera_until_the_card_ends_the_pictures_generated_after_the_titles_image() {
        assert_eq!(leaves_by(&[40, 50, 60], true, Some(|| 61)), 61);
        assert_eq!(leaves_by(&[40, 50, 60], false, Some(|| -> u64 { panic!("nothing is asked of the card") })), 50);
    }

    #[test]
    fn a_part_goes_ahead_while_the_card_still_draws_the_titles_image() {
        let behind = Behind { drawn_by: vec![40, 50, 60] };
        assert_eq!([0, 1, 2].map(|part| behind.may_go_once(part)), [40, 50, 60]);
        let before = BEHIND_FOR_TEST.load(Ordering::Relaxed);
        [Some(40), Some(59), Some(60), None].into_iter().enumerate().for_each(|(part, done)| behind.goes(part, done));
        assert_eq!(BEHIND_FOR_TEST.load(Ordering::Relaxed) - before, 2);
    }
}
