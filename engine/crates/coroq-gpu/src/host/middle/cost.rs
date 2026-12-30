// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};

use super::lock;
use crate::diag::turns::Turns;
use crate::host::frame_time::{Again, Pace};
use crate::presentation::middle_image;

const WAIT: &str = "COROQ_MIDDLE_IMAGE_WAIT";
const LEAD: &str = "COROQ_MIDDLE_IMAGE_LEAD";

#[derive(Clone, Copy)]
struct Sum {
    images: u32,
    of: Again<f64>,
}

const NONE: Sum = Sum { images: 0, of: Again { whole: 0.0, busy: 0.0, first_busy: 0.0, first_span: 0.0, first_end: 0.0 } };

static SUM: Mutex<Sum> = Mutex::new(NONE);

impl Sum {
    fn add(&mut self, again: Again<f64>) {
        self.images += 1;
        self.of.whole += again.whole;
        self.of.busy += again.busy;
        self.of.first_busy += again.first_busy;
        self.of.first_span += again.first_span;
    }

    fn said(&self) -> String {
        if self.images == 0 {
            return "the card's time for them is not known yet".to_owned();
        }
        let Again { whole, busy, first_busy, first_span, .. } = self.of.map(|ms| ms / f64::from(self.images));
        format!(
            "the card took {whole:.2} ms for the second image, waits included ({busy:.2} ms busy), against {first_busy:.2} ms \
             busy for the first one ({first_span:.2} ms from its first list to its last): {:.1} %, over {} images",
            100.0 * whole / first_busy.max(f64::MIN_POSITIVE),
            self.images
        )
    }
}

pub(in crate::host) fn cost(again: Again<f64>) {
    if super::shown() {
        middle_image::drawn(again.whole as f32);
    }
    lock(&SUM).add(again);
}

fn counted_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn counts_in_the_step() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(WAIT);
    let asked = *ASKED.get_or_init(|| {
        let on = counted_by(std::env::var(WAIT).ok().as_deref());
        if super::asked() {
            tracing::info!(
                target: "coroq_gpu::host",
                on,
                "the image in the middle: the engine's own wait before a game tick counts the card's time for both images of a \
                 step ({WAIT}=0: for the title's alone, and two steps wait before the card)"
            );
        }
        on
    });
    asked && TURNS.on()
}

pub(crate) fn led_by_the_title() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(LEAD);
    let asked = *ASKED.get_or_init(|| {
        let on = middle_image::brings(LEAD);
        if super::asked() {
            tracing::info!(
                target: "coroq_gpu::host",
                on,
                "the image in the middle: how early the lists of a step reach the card is told by the title's own, not by \
                 those of the image in the middle, which leave once the title's image has ended, and a lead that was lost is \
                 taken back by the wait itself ({LEAD}=0: told by both)"
            );
        }
        on
    });
    asked && TURNS.on()
}

pub(in crate::host) fn paces_a_tick(step: Option<Pace>, title: Option<Pace>) -> Option<Pace> {
    match counts_in_the_step() {
        true if led_by_the_title() => Some(step?.led_by(title?)),
        true => step,
        false => title,
    }
}

pub(super) fn taken() -> String {
    std::mem::replace(&mut *lock(&SUM), NONE).said()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_images_count_in_a_step_unless_told_not_to() {
        assert_eq!([None, Some("1"), Some(""), Some(" 0 ")].map(counted_by), [true, true, true, false]);
    }

    #[test]
    fn the_cost_is_said_against_the_first_image() {
        let mut sum = NONE;
        assert_eq!(sum.said(), "the card's time for them is not known yet");
        sum.add(Again { whole: 12.0, busy: 11.0, first_busy: 14.0, first_span: 15.0, first_end: 0.0 });
        sum.add(Again { whole: 13.0, busy: 12.0, first_busy: 16.0, first_span: 17.0, first_end: 0.0 });
        assert!(sum.said().ends_with("(16.00 ms from its first list to its last): 83.3 %, over 2 images"), "{}", sum.said());
        assert!(sum.said().starts_with("the card took 12.50 ms for the second image, waits included (11.50 ms busy)"));
    }
}
