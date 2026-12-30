// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::super::prompts::Hands;

pub static PAD_IN_USE: InUse = InUse::new();

pub struct InUse {
    pad: AtomicU64,
    feels: AtomicU64,
    muted: AtomicBool,
}

impl InUse {
    pub const fn new() -> InUse {
        InUse {
            pad: AtomicU64::new(0),
            feels: AtomicU64::new(0),
            muted: AtomicBool::new(false),
        }
    }

    pub fn used(&self, id: Option<u64>) {
        self.pad.store(id.map_or(0, |id| id + 1), Ordering::Relaxed);
    }

    pub fn feels(&self, id: u64, title: bool) {
        if title {
            self.feels.store(id + 1, Ordering::Relaxed);
        } else {
            let _ = self.feels.compare_exchange(id + 1, 0, Ordering::Relaxed, Ordering::Relaxed);
        }
    }

    pub fn felt(&self) -> bool {
        let pad = self.pad.load(Ordering::Relaxed);
        pad != 0 && self.feels.load(Ordering::Relaxed) == pad
    }

    pub fn title_strength(&self, strength: u32) {
        let muted = strength == 0;
        if self.muted.swap(muted, Ordering::Relaxed) != muted {
            tracing::info!(
                "PS5 haptics: {}",
                if muted {
                    "silent, the title's own vibration setting is at 0"
                } else {
                    "the title's own vibration setting is back above 0"
                }
            );
        }
    }

    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn in_hand(&self, id: u64, hands: Hands) -> bool {
        self.pad.load(Ordering::Relaxed) == id + 1 && hands != Hands::Keyboard
    }

    pub fn plays_title(&self, id: u64, hands: Hands) -> bool {
        self.in_hand(id, hands) && !self.muted()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_titles_mix_goes_to_the_pad_used_last_unless_the_title_mutes_it() {
        let in_use = InUse::new();
        let plays_on = || [0, 1].map(|id| in_use.plays_title(id, Hands::Pad));
        assert_eq!(plays_on(), [false; 2], "no pad was used yet");
        in_use.used(Some(0));
        assert_eq!(plays_on(), [true, false]);
        in_use.used(Some(1));
        assert_eq!(plays_on(), [false, true]);
        for (strength, plays) in [
            (0, false),
            (1, true),
            (0, false),
            (10, true),
            (0, false),
            (u32::MAX, true),
        ] {
            in_use.title_strength(strength);
            assert_eq!(plays_on(), [false, plays], "strength {strength}");
            assert!(in_use.in_hand(1, Hands::Pad), "the title's vibration setting mutes no other sound");
        }
        in_use.used(None);
        assert_eq!(plays_on(), [false; 2], "another kind of pad was used");
    }

    #[test]
    fn the_mix_is_felt_while_the_pad_in_use_is_the_one_that_plays_it() {
        let in_use = InUse::new();
        in_use.feels(0, true);
        assert!(!in_use.felt(), "no pad was used yet");
        in_use.used(Some(0));
        assert!(in_use.felt());
        in_use.used(Some(1));
        assert!(!in_use.felt(), "another pad is in use");
        in_use.feels(1, true);
        in_use.feels(0, false);
        assert!(in_use.felt(), "a pad says so for itself only");
        in_use.feels(1, false);
        assert!(!in_use.felt());
        in_use.used(None);
        assert!(!in_use.felt(), "no pad plays it and none is in use");
    }

    #[test]
    fn a_pad_left_aside_for_the_keyboard_does_not_play_the_titles_mix() {
        let in_use = InUse::new();
        in_use.used(Some(7));
        for (hands, plays) in [
            (Hands::NotYet, true),
            (Hands::Keyboard, false),
            (Hands::Pad, true),
        ] {
            assert_eq!(in_use.plays_title(7, hands), plays, "{hands:?}");
            assert_eq!(in_use.in_hand(7, hands), plays, "{hands:?}");
            assert!(!in_use.plays_title(8, hands), "{hands:?}");
        }
    }
}
