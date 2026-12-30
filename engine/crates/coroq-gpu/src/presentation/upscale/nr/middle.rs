// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::Guides;
use crate::presentation::framegen::dlssfg;
use crate::presentation::middle_image;

const IN_VAIN: u32 = 3;
const RESTS_FOR: Duration = Duration::from_secs(10);
const SAID_EVERY: Duration = Duration::from_secs(30);

static TITLE_WAS_ENHANCED: AtomicBool = AtomicBool::new(false);
static RESTS: Mutex<Rests> = Mutex::new(Rests { in_vain: 0, until: None });

struct Rests {
    in_vain: u32,
    until: Option<Instant>,
}

impl Rests {
    fn after(&mut self, enhanced: bool, now: Instant) {
        self.in_vain = if enhanced { 0 } else { self.in_vain + 1 };
        if self.in_vain >= IN_VAIN {
            (self.in_vain, self.until) = (0, Some(now + RESTS_FOR));
        }
    }

    fn now(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }
}

struct GoesOn {
    inputs: NrInputs,
    size: [u32; 2],
    format: DXGI_FORMAT,
    passes: u32,
}

#[derive(Default)]
pub(super) struct Middle {
    goes_on: Option<GoesOn>,
    taken: bool,
    of_this_round: u32,
}

impl Middle {
    pub(super) fn title_comes(&mut self, around: Around) -> bool {
        self.goes_on = None;
        around.one_before != std::mem::take(&mut self.taken)
    }

    pub(super) fn goes_on_from(&mut self, inputs: NrInputs, (size, format): ([u32; 2], DXGI_FORMAT), passes: u32) {
        self.goes_on = Some(GoesOn { inputs, size, format, passes });
    }

    fn took(&mut self) {
        self.taken = true;
        self.of_this_round += 1;
    }

    pub(super) fn taken_since(&mut self) -> u32 {
        std::mem::take(&mut self.of_this_round)
    }
}

pub(super) fn title_was(enhanced: bool) {
    TITLE_WAS_ENHANCED.store(enhanced, Relaxed);
}

pub(crate) fn follows_the_middle() -> bool {
    middle_image::neural_asked() && !held(&RESTS).now(Instant::now())
}

#[derive(Clone, Copy)]
enum Went {
    Enhanced,
    NotShown,
    AsTheTitle,
}

fn said(went: Went, now: Instant) {
    static COUNTS: Mutex<Option<(Instant, [u32; 3])>> = Mutex::new(None);
    let mut counts = held(&COUNTS);
    let (since, each) = counts.get_or_insert((now, [0; 3]));
    each[went as usize] += 1;
    if now.saturating_duration_since(*since) >= SAID_EVERY {
        let [enhanced, left, plain] = *each;
        tracing::info!(
            "DLSS 5 neural rendering, the image in the middle: {enhanced} enhanced since the last line, {left} not shown, {plain} \
             shown as they were after an image of the title that was not enhanced either"
        );
        *counts = None;
    }
}

pub(crate) fn present_middle(host: &Host, shown: &Arc<HostTexture>, guides: &Guides) -> Option<Arc<HostTexture>> {
    if !TITLE_WAS_ENHANCED.load(Relaxed) {
        if asked() {
            said(Went::AsTheTitle, Instant::now());
        }
        return Some(shown.clone());
    }
    if !asked() || GIVEN_UP.get().is_some() || CLOSED.load(Relaxed) {
        return None;
    }
    let _zone = coroq_telemetry::zone!("neural rendering: the image in the middle");
    let enhanced = held(&STATE).as_mut().and_then(|state| state.middle_comes(host, shown, guides));
    let now = Instant::now();
    held(&RESTS).after(enhanced.is_some(), now);
    said(if enhanced.is_some() { Went::Enhanced } else { Went::NotShown }, now);
    enhanced
}

fn of_the_middle(title: NrInputs, guides: &Guides) -> NrInputs {
    let vectors_scale = dlssfg::scaled_to_the_middle(title.vectors_scale, guides);
    let vectors = guides.vectors.clone().unwrap_or_else(|| title.vectors.clone());
    let depth = guides.depth.clone().unwrap_or_else(|| title.depth.clone());
    NrInputs { depth, vectors, vectors_scale, reset: false, ..title }
}

impl State {
    fn middle_comes(&mut self, host: &Host, shown: &HostTexture, guides: &Guides) -> Option<Arc<HostTexture>> {
        let GoesOn { inputs, size, format, passes } = self.middle.goes_on.take()?;
        if self.epoch != epoch() {
            return None;
        }
        let kind = self.read(host, shown, size, format)?;
        let of = (shown, size, format, kind);
        let enhanced = self.enhances(host, of, of_the_middle(inputs, guides), &choices(), passes, Origin::Again)?;
        self.middle.took();
        Some(enhanced)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALONE: Around = Around { one_before: false, one_after: false };
    const FIRST: Around = Around { one_before: false, one_after: true };
    const EACH: Around = Around { one_before: true, one_after: true };
    const LAST: Around = Around { one_before: true, one_after: false };

    #[test]
    fn the_model_begins_anew_only_when_the_image_before_is_not_the_one_it_enhanced() {
        let mut middle = Middle::default();
        let mut title = |around: Around, enhanced: bool| {
            let anew = middle.title_comes(around);
            if enhanced {
                middle.took();
            }
            anew
        };
        assert!(!title(ALONE, false), "the title's images alone");
        assert!(!title(FIRST, true), "the first one comes after this image");
        assert!(!title(EACH, true), "each was enhanced");
        assert!(!title(EACH, false), "the one before was, the next one is left");
        assert!(title(EACH, true), "what leads to an image it never saw does not lead to the one it kept");
        assert!(!title(LAST, false), "the last one was enhanced");
        assert!(!title(ALONE, true), "again the title's images alone");
        assert!(title(ALONE, false), "it kept one this image does not lead to");
        assert_eq!((middle.taken_since(), middle.taken_since()), (4, 0));
    }

    #[test]
    fn three_left_in_a_row_let_the_mode_rest_for_ten_seconds() {
        let (mut rests, now) = (Rests { in_vain: 0, until: None }, Instant::now());
        for enhanced in [false, false, true, false, false] {
            rests.after(enhanced, now);
            assert!(!rests.now(now), "never three in a row");
        }
        rests.after(false, now);
        assert!(rests.now(now) && rests.now(now + RESTS_FOR - Duration::from_millis(1)));
        assert!(!rests.now(now + RESTS_FOR));
        rests.after(false, now + RESTS_FOR);
        assert!(!rests.now(now + RESTS_FOR), "it counts anew after its rest");
    }
}
