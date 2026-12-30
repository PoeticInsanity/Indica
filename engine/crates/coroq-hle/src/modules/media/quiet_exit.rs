// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};

const SWITCH: &str = "COROQ_QUIT_SILENCE";

static CUT: AtomicBool = AtomicBool::new(false);

fn wanted(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub fn begin() {
    if !wanted(std::env::var(SWITCH).ok().as_deref()) {
        return;
    }
    cut();
    let videos = super::xaudio2::mute_for_exit();
    tracing::info!(videos, "quit: the game's sound is to be cut with its window ({SWITCH})");
}

pub(super) fn say_cut() {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!("quit: the game's sound is cut ({SWITCH})");
    }
}

pub(super) fn cut() {
    CUT.store(true, Ordering::Release);
}

pub(super) fn is_cut() -> bool {
    CUT.load(Ordering::Acquire)
}

pub(super) fn hush(samples: &mut [f32], faded: &AtomicBool) {
    if faded.swap(true, Ordering::Relaxed) {
        samples.fill(0.0);
        return;
    }
    let count = samples.len() as f32;
    for (i, sample) in samples.iter_mut().enumerate() {
        *sample *= 1.0 - (i + 1) as f32 / count;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_cut_only_when_asked() {
        assert!(wanted(Some(" 1 ")));
        assert!(!wanted(None) && !wanted(Some("0")) && !wanted(Some("")));
    }

    #[test]
    fn the_first_period_goes_down_to_nothing_and_the_next_ones_hold_nothing() {
        let faded = AtomicBool::new(false);
        let mut first = [0.8f32; 8];
        hush(&mut first, &faded);
        assert!(first.windows(2).all(|w| w[0] > w[1]) && first[0] < 0.8 && first[7] == 0.0, "{first:?}");
        let mut next = [0.8f32; 8];
        hush(&mut next, &faded);
        assert_eq!(next, [0.0; 8]);
        hush(&mut [], &AtomicBool::new(false));
    }
}
