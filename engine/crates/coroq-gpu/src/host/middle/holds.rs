// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use super::on_the_software_card;
use crate::overlay::panel::system::CardLoad;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_HOLDS_S";
const UNLESS_TOLD: u64 = 30;
const MOST: u64 = 100;
const LAST_LOOKS: u32 = 2;
const WORKS_FROM: u32 = 20;
const LITTLE_RAM: u64 = 1536 << 20;
const LOOKED_AT_EVERY: Duration = Duration::from_millis(500);
const NOT_KNOWN: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Seen {
    busy: Option<u32>,
    free_ram: Option<u64>,
}

impl Seen {
    fn may_come_back(self) -> bool {
        self.busy.is_none_or(|busy| busy >= WORKS_FROM) || self.free_ram.is_some_and(|free| free < LITTLE_RAM)
    }
}

impl fmt::Display for Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.busy {
            Some(busy) => write!(f, "the card at {busy} %")?,
            None => f.write_str("the card's load not known")?,
        }
        match self.free_ram {
            Some(free) => write!(f, ", {} MB of RAM free", free >> 20),
            None => f.write_str(", the free RAM not known"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Stood {
    pub(super) after: Duration,
    pub(super) seen: Seen,
}

pub(super) fn longer() -> Duration {
    static LONGER: OnceLock<Duration> = OnceLock::new();
    *LONGER.get_or_init(|| longer_by(std::env::var(SWITCH).ok().as_deref()))
}

fn longer_by(value: Option<&str>) -> Duration {
    let asked = value.and_then(|value| value.trim().parse().ok());
    Duration::from_secs(asked.unwrap_or(UNLESS_TOLD).min(MOST))
}

pub(super) fn stood<W: FnMut() -> Seen>(
    looks: u32, longer: Duration, watches: impl FnOnce() -> W, mut there: impl FnMut() -> bool,
) -> Option<Stood> {
    let began = Instant::now();
    if (LAST_LOOKS..looks).any(|_| there()) {
        return None;
    }
    let mut watch = watches();
    if (0..LAST_LOOKS).any(|_| there()) {
        return None;
    }
    let (over, mut said, mut in_vain) = (Instant::now(), false, 0);
    loop {
        let seen = watch();
        in_vain = if seen.may_come_back() { 0 } else { in_vain + 1 };
        if in_vain > u32::from(said) || over.elapsed() >= longer {
            return Some(Stood { after: began.elapsed(), seen });
        }
        if !std::mem::replace(&mut said, true) {
            tracing::warn!(
                target: "coroq_gpu::host",
                "the image in the middle: the card has not finished a part of the title's image for {} ms, with {seen}: it may \
                 still come, and is waited for up to {} s more before the game is ended ({SWITCH}: so many seconds, 0 none)",
                began.elapsed().as_millis(),
                longer.as_secs()
            );
            coroq_base::logging::flush();
        }
        if there() {
            tracing::warn!(
                target: "coroq_gpu::host",
                "the image in the middle: {} after {} ms, with {}",
                if crate::host::fence_state::lost() { "the card was lost while it was waited for," } else { "the card went on" },
                began.elapsed().as_millis(),
                watch()
            );
            return None;
        }
    }
}

pub(super) fn watches() -> impl FnMut() -> Seen {
    let software = on_the_software_card();
    let load = Arc::new(AtomicU32::new(if software { 0 } else { NOT_KNOWN }));
    if !software {
        let told = Arc::downgrade(&load);
        let looks = move || {
            let Some(mut card) = CardLoad::open() else { return };
            while let Some(load) = told.upgrade() {
                load.store(card.busy().unwrap_or(NOT_KNOWN), Relaxed);
                drop(load);
                std::thread::sleep(LOOKED_AT_EVERY);
            }
        };
        if let Err(e) = std::thread::Builder::new().name("coroq-card-load".into()).spawn(looks) {
            tracing::warn!(target: "coroq_gpu::host", error = %e, "the image in the middle: no thread to read the card's load");
        }
    }
    move || Seen {
        busy: Some(load.load(Relaxed)).filter(|&busy| busy != NOT_KNOWN),
        free_ram: crate::platform::ram::free_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOKS: u32 = 5;
    const LONGER: Duration = Duration::from_millis(500);
    const WORKS: Seen = Seen { busy: Some(100), free_ram: Some(12 << 30) };
    const SHORT: Seen = Seen { busy: Some(0), free_ram: Some(900 << 20) };
    const IDLE: Seen = Seen { busy: Some(1), free_ram: Some(12 << 30) };
    const NOT_READ: Seen = Seen { busy: None, free_ram: Some(12 << 30) };

    fn played(longer: Duration, seen: impl Fn(u32) -> Seen, comes_at: Option<u32>) -> (u32, Option<Seen>) {
        let (mut looks, mut watched) = (0, 0);
        let watch = || {
            watched += 1;
            seen(watched)
        };
        let there = || {
            std::thread::sleep(Duration::from_millis(1));
            looks += 1;
            comes_at == Some(looks)
        };
        let ended = stood(LOOKS, longer, || watch, there);
        (looks, ended.map(|stood| stood.seen))
    }

    #[test]
    fn a_card_that_still_works_is_waited_for_and_the_game_goes_on() {
        assert_eq!(played(LONGER, |_| WORKS, Some(LOOKS + 3)), (LOOKS + 3, None));
        let (looks, ended) = played(LONGER, |_| WORKS, None);
        assert!(looks > LOOKS + 1 && ended == Some(WORKS), "not for ever: {looks} looks, {ended:?}");
    }

    #[test]
    fn a_card_that_waits_for_the_pc_s_ram_is_waited_for_too() {
        assert_eq!(played(LONGER, |_| SHORT, Some(LOOKS + 3)), (LOOKS + 3, None));
        assert_eq!(played(LONGER, |_| Seen { busy: None, ..SHORT }, Some(LOOKS + 1)), (LOOKS + 1, None), "its load not known");
    }

    #[test]
    fn a_card_that_does_nothing_with_ram_to_spare_ends_the_game_as_soon_as_before() {
        assert_eq!(played(LONGER, |_| IDLE, None), (LOOKS, Some(IDLE)));
        assert_eq!(played(LONGER, |_| IDLE, Some(LOOKS)), (LOOKS, None), "it came at the last look");
        let stops = |watched| if watched < 3 { WORKS } else { IDLE };
        assert_eq!(played(LONGER, stops, None), (LOOKS + 3, Some(IDLE)), "it worked, then was seen idle twice in a row");
        let rests = |watched| if watched % 2 == 1 { WORKS } else { IDLE };
        assert_eq!(played(LONGER, rests, Some(LOOKS + 5)), (LOOKS + 5, None), "it worked, and rested once at a time");
    }

    #[test]
    fn a_card_whose_load_cannot_be_read_is_waited_for_until_it_can() {
        assert_eq!(played(LONGER, |_| NOT_READ, Some(LOOKS + 3)), (LOOKS + 3, None));
        assert_eq!(played(LONGER, |_| Seen::default(), Some(LOOKS + 3)), (LOOKS + 3, None), "nothing known");
        let (looks, ended) = played(LONGER, |_| NOT_READ, None);
        assert!(looks > LOOKS + 1 && ended == Some(NOT_READ), "not for ever: {looks} looks, {ended:?}");
        let read_late = |watched| if watched < 3 { NOT_READ } else { IDLE };
        assert_eq!(played(LONGER, read_late, None), (LOOKS + 3, Some(IDLE)), "seen idle twice in a row once it is read");
        assert_eq!(played(longer_by(Some("0")), |_| NOT_READ, None), (LOOKS, Some(NOT_READ)), "none: as before");
    }

    #[test]
    fn the_seconds_are_the_players_to_choose() {
        assert_eq!(played(longer_by(Some("0")), |_| WORKS, None), (LOOKS, Some(WORKS)), "none: as before");
        assert_eq!([None, Some(" 5 "), Some("900"), Some("long")].map(|asked| longer_by(asked).as_secs()), [30, 5, 100, 30]);
    }

    #[test]
    fn the_log_says_what_was_seen() {
        assert_eq!(SHORT.to_string(), "the card at 0 %, 900 MB of RAM free");
        assert_eq!(Seen::default().to_string(), "the card's load not known, the free RAM not known");
    }
}
