// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use coroq_shader::emit::{RrRtBlend, rr_rt_blend};

use super::Reason;

const STOCK_AFTER_STALE: u32 = 2;
const STOCK_AFTER_FALLBACKS: u32 = 4;
const STRIPPED_AFTER_RECONSTRUCTIONS: u32 = 16;
const WINDOW: u64 = 4;

fn early() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = early_by(std::env::var("COROQ_RR_DENOISERS_EARLY").ok().as_deref());
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: the title's stripped reflection denoisers come back while the last guides stand in \
             and at Super Resolution's first answer (COROQ_RR_DENOISERS_EARLY=0: after its first {STOCK_AFTER_FALLBACKS})"
        );
        on
    })
}

fn early_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Fresh,
    Stale,
    Super,
}

impl Answer {
    fn of(reconstructed: bool, stale: bool) -> Self {
        match (reconstructed, stale) {
            (true, false) => Self::Fresh,
            (true, true) => Self::Stale,
            (false, _) => Self::Super,
        }
    }

    fn tolerated(self, early: bool) -> Option<u32> {
        match (self, early) {
            (Self::Fresh, _) | (Self::Stale, false) => None,
            (Self::Stale, true) => Some(STOCK_AFTER_STALE),
            (Self::Super, true) => Some(0),
            (Self::Super, false) => Some(STOCK_AFTER_FALLBACKS),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Runs {
    denoising: bool,
    fallbacks: u32,
    reconstructions: u32,
}

impl Runs {
    const fn new() -> Self {
        Self { denoising: true, fallbacks: 0, reconstructions: 0 }
    }

    fn evaluated(&mut self, tolerated: Option<u32>) -> bool {
        if let Some(tolerated) = tolerated {
            self.reconstructions = 0;
            self.fallbacks = self.fallbacks.saturating_add(1);
            if self.denoising && self.fallbacks > tolerated {
                self.denoising = false;
            }
        } else {
            self.fallbacks = 0;
            self.reconstructions = self.reconstructions.saturating_add(1);
            if !self.denoising && self.reconstructions >= STRIPPED_AFTER_RECONSTRUCTIONS {
                self.denoising = true;
            }
        }
        self.denoising
    }
}

static RUNS: Mutex<Runs> = Mutex::new(Runs::new());
static DENOISING: AtomicBool = AtomicBool::new(true);
static LAST: AtomicU64 = AtomicU64::new(0);

pub(crate) fn wanted<T>(guides: &Result<T, Reason>) -> bool {
    let passing = match guides {
        Ok(_) => true,
        Err(reason) => matches!(
            reason,
            Reason::Waiting | Reason::NoCamera | Reason::GuidesMissing | Reason::GuidesFailed | Reason::CardMemory
        ),
    };
    passing && !super::ended_for_the_run()
}

pub(crate) fn evaluated(wanted: bool, reconstructed: Option<bool>, stale: bool) {
    match reconstructed {
        Some(by_rr) => crate::presentation::upscale::raw_shadows::took(wanted && by_rr),
        None => crate::presentation::upscale::raw_shadows::stopped(),
    }
    if !wanted {
        forget();
        return;
    }
    let Some(reconstructed) = reconstructed else { return };
    LAST.store(crate::submission::frame::current().max(1), Relaxed);
    let mut runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    let was = runs.denoising;
    let answer = Answer::of(reconstructed, stale);
    let stripped = || super::beer::armed() || rr_rt_blend() != RrRtBlend::Off;
    let now = runs.evaluated(answer.tolerated(answer != Answer::Fresh && stripped() && early()));
    DENOISING.store(now, Relaxed);
    if was != now && !super::beer::armed() {
        if now {
            tracing::info!(
                frames = runs.reconstructions,
                "DLSS Ray Reconstruction: denoising again, the title's reflection denoisers stripped"
            );
        } else {
            tracing::info!(
                frames = runs.fallbacks,
                ?answer,
                "DLSS Ray Reconstruction: the last guides stand in or Super Resolution answers, the title's reflection \
                 denoisers restored"
            );
        }
    }
}

pub(crate) fn forget() {
    LAST.store(0, Relaxed);
    *RUNS.lock().unwrap_or_else(|e| e.into_inner()) = Runs::new();
    DENOISING.store(true, Relaxed);
}

pub(crate) fn denoising() -> bool {
    let last = LAST.load(Relaxed);
    last != 0 && crate::submission::frame::current().saturating_sub(last) <= WINDOW && DENOISING.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::super::{STALE_MOST, Step};
    use super::{Answer, Runs, STOCK_AFTER_FALLBACKS, STOCK_AFTER_STALE, STRIPPED_AFTER_RECONSTRUCTIONS, early_by};

    #[test]
    fn without_the_early_return_the_title_denoisers_come_back_after_super_resolution_answers_for_a_while() {
        let (by_super, by_rr, stale) = (Answer::Super.tolerated(false), Answer::Fresh.tolerated(false), Answer::Stale.tolerated(false));
        let mut runs = Runs::new();
        for _ in 0..STOCK_AFTER_FALLBACKS {
            assert!(runs.evaluated(by_super));
        }
        assert!(!runs.evaluated(by_super), "the fifth answer of Super Resolution in a row restores them");
        for _ in 1..STRIPPED_AFTER_RECONSTRUCTIONS {
            assert!(!runs.evaluated(by_rr));
        }
        assert!(runs.evaluated(by_rr), "sixteen reconstructions in a row strip them again");

        let mut flicker = Runs::new();
        for _ in 0..40 {
            for _ in 0..STOCK_AFTER_FALLBACKS {
                assert!(flicker.evaluated(by_super));
            }
            assert!(flicker.evaluated(stale), "one reconstruction starts the count again");
        }
    }

    #[test]
    fn super_resolution_never_answers_after_stale_guides_with_the_title_denoisers_away() {
        let mut runs = Runs::new();
        for frame in 1..=STALE_MOST {
            assert_eq!(runs.evaluated(Answer::of(true, true).tolerated(true)), frame <= STOCK_AFTER_STALE, "stale frame {frame}");
        }
        assert!(STALE_MOST - STOCK_AFTER_STALE >= 5, "the title's denoisers have frames to settle in");
        for _ in 0..240 {
            assert!(!runs.evaluated(Answer::of(false, false).tolerated(true)));
        }
        for _ in 1..STRIPPED_AFTER_RECONSTRUCTIONS {
            assert!(!runs.evaluated(Answer::of(true, false).tolerated(true)));
        }
        assert!(runs.evaluated(Answer::of(true, false).tolerated(true)));
    }

    #[test]
    fn a_short_loss_of_guides_strips_nothing_back_and_a_refused_frame_does_at_once() {
        let mut runs = Runs::new();
        for step in [Step::Stale, Step::Stale, Step::Fresh, Step::Stale, Step::Stale, Step::Fresh] {
            assert!(runs.evaluated(Answer::of(true, step == Step::Stale).tolerated(true)), "{step:?}");
        }
        assert!(!runs.evaluated(Answer::of(false, false).tolerated(true)), "the title filters the frames after a refusal");
        assert!(early_by(None) && early_by(Some("1")) && !early_by(Some("0")) && !early_by(Some(" OFF ")));
    }

    #[test]
    fn beer_rests_from_the_first_answer_of_super_resolution_until_reconstruction_has_settled_again() {
        let mut runs = Runs::new();
        let goes_on = |runs: &mut Runs, answer: Answer| runs.evaluated(answer.tolerated(answer != Answer::Fresh));
        assert!(goes_on(&mut runs, Answer::Fresh), "with the first image Ray Reconstruction gives");
        assert!(!goes_on(&mut runs, Answer::Super));
        for _ in 1..STRIPPED_AFTER_RECONSTRUCTIONS {
            assert!(!goes_on(&mut runs, Answer::Fresh));
        }
        assert!(goes_on(&mut runs, Answer::Fresh));
        let stale: Vec<bool> = (0..STALE_MOST).map(|_| goes_on(&mut runs, Answer::Stale)).collect();
        assert_eq!(stale, [true, true, false, false, false, false, false, false], "before it hands over");
    }
}
