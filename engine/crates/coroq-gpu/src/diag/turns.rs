// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static FRAME: AtomicU32 = AtomicU32::new(0);
static IN_A_REPLAY: AtomicBool = AtomicBool::new(false);
static TAKEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
static BY_FRAMES: AtomicBool = AtomicBool::new(false);
const FRAMES_A_LINE: u32 = 128;

pub struct Turns {
    switch: &'static str,
    length: OnceLock<Length>,
    said: AtomicU8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Length {
    Whole,
    Seconds(i64),
    Anywhere(i64),
    Frames(u32),
}

pub fn frame() -> u32 {
    FRAME.load(Relaxed)
}

pub fn next_frame() {
    super::card_time::count_written_frame(other_form());
    let frame = FRAME.fetch_add(1, Relaxed).wrapping_add(1);
    if BY_FRAMES.load(Relaxed) && frame.is_multiple_of(FRAMES_A_LINE) {
        tracing::info!("turns: frame {frame} begins at qpc {} (COROQ_TURNS)", super::frame_chain::counter());
    }
}

pub(crate) fn of_a_replay(turn: u32) {
    FRAME.store(turn, Relaxed);
    IN_A_REPLAY.store(true, Relaxed);
}

pub(crate) fn taken(switch: &str) -> bool {
    TAKEN.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|taken| *taken == switch)
}

pub fn zone_in_flight() -> Option<usize> {
    crate::overlay::bench::zone_in_flight()
}

fn second(length: Length) -> Option<i64> {
    static FIRST_ASKED: OnceLock<Instant> = OnceLock::new();
    match length {
        _ if IN_A_REPLAY.load(Relaxed) => Some(0),
        Length::Anywhere(_) => Some(FIRST_ASKED.get_or_init(Instant::now).elapsed().as_secs() as i64),
        _ => crate::overlay::bench::flight_second(),
    }
}

impl Turns {
    pub const fn of(switch: &'static str) -> Turns {
        Turns { switch, length: OnceLock::new(), said: AtomicU8::new(0) }
    }

    pub fn switch(&self) -> &'static str {
        self.switch
    }

    pub fn on(&self) -> bool {
        self.on_at(frame())
    }

    pub fn on_in_flight(&self) -> bool {
        self.on() && self.length.get().is_some_and(|&length| length.in_use(second(length)))
    }

    pub fn takes_turns(&self) -> bool {
        self.length() != Length::Whole
    }

    pub fn turn(&self) -> Option<u32> {
        let length = self.length();
        (length != Length::Whole).then(|| length.turn_at(second(length), frame())).flatten()
    }

    fn length(&self) -> Length {
        *self.length.get_or_init(|| {
            let length = length_for(self.switch, &std::env::var("COROQ_TURNS").unwrap_or_default());
            if length != Length::Whole {
                TAKEN.lock().unwrap_or_else(|e| e.into_inner()).push(self.switch);
            }
            if let Length::Frames(_) = length {
                BY_FRAMES.store(true, Relaxed);
            }
            length
        })
    }

    pub fn on_at(&self, frame: u32) -> bool {
        let length = self.length();
        if length == Length::Whole {
            return true;
        }
        let on = length.on_at(second(length), frame);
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
                Length::Anywhere(seconds) => tracing::info!(
                    "turns: {} is {} ({seconds} s on, {seconds} s off, in a measured flight or not: COROQ_TURNS)",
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
    fn in_use(self, second: Option<i64>) -> bool {
        self == Length::Whole || second.is_some()
    }

    fn turn_at(self, second: Option<i64>, frame: u32) -> Option<u32> {
        let second = second?;
        match self {
            Length::Whole => None,
            Length::Seconds(seconds) | Length::Anywhere(seconds) => Some((second / seconds) as u32),
            Length::Frames(frames) => Some(frame / frames),
        }
    }

    fn on_at(self, second: Option<i64>, frame: u32) -> bool {
        self.turn_at(second, frame).is_none_or(|turn| turn % 2 == 0)
    }
}

pub(crate) fn other_form() -> bool {
    static FIRST: OnceLock<Length> = OnceLock::new();
    let length = *FIRST.get_or_init(|| first_length(&std::env::var("COROQ_TURNS").unwrap_or_default()));
    length != Length::Whole && other_form_at(length, second(length), frame())
}

fn first_length(asked: &str) -> Length {
    let first = asked.split(',').find_map(|one| one.trim().split_once(':'));
    first.map_or(Length::Whole, |(switch, _)| length_for(switch, asked))
}

fn other_form_at(length: Length, second: Option<i64>, frame: u32) -> bool {
    length.turn_at(second, frame).is_some_and(|turn| turn % 2 == 0)
}

fn length_for(switch: &str, asked: &str) -> Length {
    let of = asked.split(',').filter_map(|one| one.trim().split_once(':')).find(|(of, _)| *of == switch);
    let Some((_, length)) = of else {
        return Length::Whole;
    };
    let length = length.trim();
    let seconds = |text: &str| text.parse().ok().filter(|&seconds| seconds > 0).map(|seconds: i64| seconds.min(600));
    let read = match (length.strip_suffix('f'), length.strip_suffix('w')) {
        (Some(frames), _) => frames.parse().ok().filter(|&frames| frames > 0).map(Length::Frames),
        (_, Some(anywhere)) => seconds(anywhere).map(Length::Anywhere),
        _ => seconds(length).map(Length::Seconds),
    };
    read.unwrap_or(Length::Whole)
}

#[cfg(test)]
mod tests {
    use super::{Length, Turns, first_length, length_for, other_form_at, second};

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
        let anywhere = ["4w", " 700w", "0w", "w"].map(|length| length_for("COROQ_ONE", &format!("COROQ_ONE:{length}")));
        assert_eq!(anywhere, [Length::Anywhere(4), Length::Anywhere(600), whole, whole]);
    }

    #[test]
    fn the_passes_are_told_by_the_turns_of_the_first_switch_named_and_only_in_a_flight() {
        let asked = ["COROQ_ONE:16f,COROQ_TWO:8f", " COROQ_TWO:7", "COROQ_ONE,COROQ_TWO:4f", "COROQ_ONE", ""];
        let lengths = [Length::Frames(16), Length::Seconds(7), Length::Frames(4), Length::Whole, Length::Whole];
        assert_eq!(asked.map(first_length), lengths);
        let other = |second, frame| other_form_at(Length::Frames(16), second, frame);
        assert_eq!([0, 15, 16, 31, 32].map(|frame| other(Some(3), frame)), [true, true, false, false, true]);
        assert!(!other(None, 0) && !other_form_at(Length::Whole, Some(3), 0));
    }

    #[test]
    fn turns_of_the_world_need_no_flight() {
        let length = Length::Anywhere(4);
        assert_eq!([0, 3, 4, 7, 8].map(|second| length.on_at(Some(second), 1)), [true, true, false, false, true]);
        assert!(second(length).is_some(), "it counts before any flight");
    }

    #[test]
    fn turns_are_counted_from_the_start_of_the_flight() {
        let turns = |length: Length| [None, Some(0), Some(19), Some(20), Some(61)].map(|second| length.turn_at(second, 7));
        assert_eq!(turns(Length::Seconds(20)), [None, Some(0), Some(0), Some(1), Some(3)]);
        assert_eq!(turns(Length::Frames(2)), [None, Some(3), Some(3), Some(3), Some(3)]);
        assert_eq!(turns(Length::Whole), [None; 5]);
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
    fn a_switch_that_waits_for_the_flight_is_off_before_it_only_where_it_takes_turns() {
        let in_use = |second| [Length::Whole, Length::Seconds(7), Length::Frames(2)].map(|length| length.in_use(second));
        assert_eq!([None, Some(0), Some(9)].map(in_use), [[true, false, false], [true; 3], [true; 3]]);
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

    #[test]
    fn a_replay_says_which_switches_are_on() {
        let of = |frames| Turns { length: Length::Frames(frames).into(), ..Turns::of("COROQ_ONE") };
        let (one, other) = (of(1), of(2));
        assert!(one.on() && other.on());
        assert!(one.takes_turns() && !Turns::of("COROQ_ONE").takes_turns());
        let on = [0, 1, 2, 3].map(|turn| {
            super::of_a_replay(turn);
            [one.on(), other.on()]
        });
        assert_eq!(on, [[true, true], [false, true], [true, false], [false, false]]);
        assert!(!super::taken("COROQ_ONE"), "no COROQ_TURNS names it");
    }
}
