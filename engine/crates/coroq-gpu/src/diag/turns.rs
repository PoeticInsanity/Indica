// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

static FRAME: AtomicU32 = AtomicU32::new(0);

pub struct Turns {
    switch: &'static str,
    length: OnceLock<Length>,
    said: AtomicU8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Length {
    Whole,
    Seconds(i64),
    Frames(u32),
}

pub fn frame() -> u32 {
    FRAME.load(Relaxed)
}

pub fn next_frame() {
    FRAME.fetch_add(1, Relaxed);
}

impl Turns {
    pub const fn of(switch: &'static str) -> Turns {
        Turns { switch, length: OnceLock::new(), said: AtomicU8::new(0) }
    }

    pub fn on(&self) -> bool {
        self.on_at(frame())
    }

    pub fn on_at(&self, frame: u32) -> bool {
        let asked = || length_for(self.switch, &std::env::var("COROQ_TURNS").unwrap_or_default());
        let length = *self.length.get_or_init(asked);
        if length == Length::Whole {
            return true;
        }
        let on = length.on_at(crate::overlay::bench::flight_second(), frame);
        let now = if let Length::Frames(_) = length { 1 } else { 1 + u8::from(on) };
        if self.said.load(Relaxed) != now && self.said.swap(now, Relaxed) != now {
            match length {
                Length::Frames(frames) => tracing::info!(
                    "turns: {} takes turns, on for {frames} frames then off for {frames}, in each measured flight (COROQ_TURNS)",
                    self.switch
                ),
                Length::Seconds(seconds) => tracing::info!(
                    "turns: {} is {} ({seconds} s on, {seconds} s off, from the start of each measured flight: COROQ_TURNS)",
                    self.switch,
                    if on { "on" } else { "off" }
                ),
                Length::Whole => {}
            }
        }
        on
    }
}

impl Length {
    fn on_at(self, second: Option<i64>, frame: u32) -> bool {
        second.is_none_or(|second| match self {
            Length::Whole => true,
            Length::Seconds(seconds) => second / seconds % 2 == 0,
            Length::Frames(frames) => frame / frames % 2 == 0,
        })
    }
}

fn length_for(switch: &str, asked: &str) -> Length {
    let of = asked.split(',').filter_map(|one| one.trim().split_once(':')).find(|(of, _)| *of == switch);
    let Some((_, length)) = of else {
        return Length::Whole;
    };
    let length = length.trim();
    match length.strip_suffix('f') {
        Some(frames) => frames.parse().ok().filter(|&frames| frames > 0).map_or(Length::Whole, Length::Frames),
        None => length.parse().ok().filter(|&seconds| seconds > 0).map_or(Length::Whole, |s: i64| Length::Seconds(s.min(600))),
    }
}

#[cfg(test)]
mod tests {
    use super::{Length, length_for};

    #[test]
    fn a_switch_takes_turns_only_where_it_is_named() {
        let asked = "COROQ_ONE:7, COROQ_TWO:20,COROQ_THREE,COROQ_FOUR:long, COROQ_FIVE:2f,COROQ_SIX:0f,COROQ_SEVEN:-3";
        let switches = ["ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT"];
        let whole = Length::Whole;
        assert_eq!(
            switches.map(|switch| length_for(&format!("COROQ_{switch}"), asked)),
            [Length::Seconds(7), Length::Seconds(20), whole, whole, Length::Frames(2), whole, whole, whole]
        );
        assert_eq!(length_for("COROQ_ONE", ""), whole);
    }

    #[test]
    fn turns_begin_with_the_flight_and_its_pictures_are_taken_with_the_switch_on() {
        let on = |second| Length::Seconds(7).on_at(second, 3);
        assert!(on(None) && on(Some(0)) && on(Some(6)));
        assert!(!on(Some(7)) && !on(Some(13)) && on(Some(14)));
        let pictures = [60, 171].into_iter().flat_map(|flight| [flight / 4, flight * 3 / 4]);
        assert!(pictures.into_iter().all(|second| on(Some(second))));
    }

    #[test]
    fn turns_of_frames_come_in_every_mix_and_only_in_a_flight() {
        let on = |frames, frame| Length::Frames(frames).on_at(Some(0), frame);
        assert_eq!([0, 1, 2, 3, 4, 5].map(|frame| on(2, frame)), [true, true, false, false, true, true]);
        let mut mixes = [0; 4];
        (0..80).for_each(|frame| mixes[usize::from(on(2, frame)) + 2 * usize::from(on(4, frame))] += 1);
        assert_eq!(mixes, [20; 4]);
        assert!((0..9).all(|frame| Length::Frames(2).on_at(None, frame)));
    }
}
