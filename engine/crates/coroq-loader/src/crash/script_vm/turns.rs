// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const PLACES: usize = 64;
const PAUSE_US: u64 = 2_000;
const LONGEST_US: u64 = 250_000;
const LONGEST_ENDS_US: u64 = 2_000_000;
const MOST: u64 = 4_096;
const ROOM_FOR_ALL: u64 = 8;
const BEAT_US: u64 = 100_000;
const BEATS: u32 = 10;
const QUIET_US: u64 = 60_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Where {
    pub(super) thread: usize,
    pub(super) instruction: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Turn {
    Skip { times: u64 },
    Loop { reads: u64, us: u64 },
    End,
}

#[derive(Clone, Copy)]
struct Series {
    last: u64,
    busy: u64,
    count: u64,
}

impl Series {
    const NONE: Series = Series { last: 0, busy: 0, count: 0 };

    fn step(&mut self, now: u64) {
        let gap = if self.count == 0 { 0 } else { now.saturating_sub(self.last) };
        if gap < PAUSE_US {
            self.busy += gap;
        } else {
            self.busy = self.busy.saturating_sub(gap);
            self.count = if self.busy == 0 { 0 } else { self.count };
        }
        self.last = now;
        self.count += 1;
    }

    fn goes_round(&self, room: u64) -> bool {
        self.count > MOST * room || self.busy >= LONGEST_US * room
    }
}

struct Still {
    pictures: u64,
    last: u64,
    beats: u32,
}

impl Still {
    fn step(&mut self, pictures: Option<u64>, now: u64) -> bool {
        let Some(pictures) = pictures else { return false };
        if pictures != self.pictures {
            *self = Still { pictures, last: now, beats: 0 };
        } else if now.saturating_sub(self.last) >= BEAT_US {
            (self.last, self.beats) = (now, self.beats + 1);
        }
        self.beats >= BEATS
    }
}

#[derive(Clone, Copy)]
struct Place {
    at: Option<Where>,
    series: Series,
    times: u64,
    ends: u64,
    loops: bool,
}

impl Place {
    const FREE: Place = Place { at: None, series: Series::NONE, times: 0, ends: 0, loops: false };
}

pub(super) struct Turns {
    all: Series,
    ends: Series,
    still: Still,
    places: [Place; PLACES],
}

impl Turns {
    pub(super) const fn new() -> Turns {
        let still = Still { pictures: 0, last: 0, beats: 0 };
        Turns { all: Series::NONE, ends: Series::NONE, still, places: [Place::FREE; PLACES] }
    }

    fn place(&mut self, at: Where) -> usize {
        let known = self.places.iter().position(|place| place.at == Some(at));
        known.unwrap_or_else(|| {
            let longest_quiet = |&i: &usize| (self.places[i].at.is_some(), self.places[i].series.last);
            let i = (0..PLACES).min_by_key(longest_quiet).unwrap_or_default();
            self.places[i] = Place { at: Some(at), ..Place::FREE };
            i
        })
    }

    pub(super) fn take(&mut self, at: Where, pictures: Option<u64>, now: u64) -> Turn {
        let i = self.place(at);
        let place = &mut self.places[i];
        if place.loops && now.saturating_sub(place.series.last) < QUIET_US {
            place.series.last = now;
            return Turn::End;
        }
        place.series.step(now);
        self.all.step(now);
        let still = self.still.step(pictures, now);
        place.loops = place.series.goes_round(1) || self.all.goes_round(ROOM_FOR_ALL) || still;
        if place.loops {
            let Series { count: reads, busy: us, .. } = place.series;
            (place.series, self.all, self.still.beats) = (Series { last: now, ..Series::NONE }, Series::NONE, 0);
            return Turn::Loop { reads, us };
        }
        place.times += 1;
        Turn::Skip { times: place.times }
    }

    pub(super) fn ends_without_a_pause(&mut self, now: u64) -> bool {
        self.ends.step(now);
        self.ends.busy >= LONGEST_ENDS_US
    }

    pub(super) fn ended(&mut self, at: Where, now: u64) -> u64 {
        let i = self.place(at);
        let place = &mut self.places[i];
        place.series.last = now;
        place.ends += 1;
        place.ends
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Where = Where { thread: 0x1000, instruction: 0x2000 };

    fn after(turns: &mut Turns, picture: impl Fn(u64) -> Option<u64>, every_us: u64, most: u64) -> Option<(u64, u64)> {
        (0..most).find_map(|i| match turns.take(A, picture(i * every_us), i * every_us) {
            Turn::Skip { times } => {
                assert_eq!(times, i + 1);
                None
            }
            Turn::Loop { .. } => Some((i + 1, i * every_us)),
            Turn::End => panic!("ended before a loop was told"),
        })
    }

    #[test]
    fn a_script_that_meets_the_same_empty_pointer_at_every_picture_goes_on() {
        let mut turns = Turns::new();
        for picture in 0..10_000u64 {
            for read in 0..40 {
                let now = picture * 8_333 + read * 20;
                assert_eq!(turns.take(A, Some(picture), now), Turn::Skip { times: picture * 40 + read + 1 });
            }
        }
    }

    #[test]
    fn reads_without_a_pause_are_a_loop_by_their_number_or_by_their_time() {
        assert_eq!(after(&mut Turns::new(), |_| None, 10, 10_000), Some((4_097, 40_960)));
        assert_eq!(after(&mut Turns::new(), |_| None, 1_000, 10_000), Some((251, 250_000)));
        assert_eq!(after(&mut Turns::new(), |_| None, 1_999, 10_000).map(|(reads, _)| reads), Some(127));
        assert_eq!(after(&mut Turns::new(), |_| None, 2_000, 100_000), None);
    }

    fn found_when_held_up(every_us: u64, held_us: u64, mut at: impl FnMut(u64) -> bool) -> Option<u64> {
        (0..1_000_000).map(|i| i * 10 + i * 10 / every_us * held_us).find(|&now| at(now))
    }

    #[test]
    fn a_loop_that_other_programs_hold_up_is_still_a_loop() {
        let found = |every_us: u64, held_us: u64| {
            let mut turns = Turns::new();
            let mut reads = |now: u64| turns.take(A, Some(now / 9_000), now);
            found_when_held_up(every_us, held_us, |now| matches!(reads(now), Turn::Loop { .. }))
        };
        assert_eq!(found(20_000, 2_500), Some(40_960 + 2 * 2_500));
        assert_eq!(found(20_000, 15_000), Some(40_960 + 2 * 15_000));
        assert_eq!(found(4_000, 12_500), None);
    }

    #[test]
    fn slower_reads_are_a_loop_when_the_game_shows_no_picture_for_a_second() {
        let frozen = |_| Some(7);
        assert_eq!(after(&mut Turns::new(), frozen, 5_000, 10_000).map(|(_, us)| us), Some(1_000_000));
        assert_eq!(after(&mut Turns::new(), frozen, 700_000, 10_000).map(|(_, us)| us), Some(7_000_000));
        let shown = |us: u64| Some(us / 900_000);
        assert_eq!(after(&mut Turns::new(), shown, 5_000, 10_000), None);
    }

    #[test]
    fn one_long_picture_between_two_reads_is_no_loop() {
        let mut turns = Turns::new();
        for i in 0..100 {
            assert!(matches!(turns.take(A, Some(7), i * 20), Turn::Skip { .. }));
        }
        assert!(matches!(turns.take(A, Some(7), 9_000_000), Turn::Skip { .. }));
        assert!(matches!(turns.take(A, Some(8), 9_020_000), Turn::Skip { .. }));
    }

    #[test]
    fn a_loop_through_many_places_is_a_loop_too() {
        let mut turns = Turns::new();
        let at = |i: u64| Where { thread: 0x1000, instruction: 0x2000 + (i % 200) as usize };
        let found = (0..100_000).find(|&i| matches!(turns.take(at(i), None, i * 10), Turn::Loop { .. }));
        assert_eq!(found, Some(MOST * ROOM_FOR_ALL));
    }

    #[test]
    fn a_place_that_loops_ends_its_script_until_a_minute_passes_without_it() {
        let mut turns = Turns::new();
        let (_, from) = after(&mut turns, |_| None, 10, 10_000).unwrap();
        let other = Where { thread: 0x3000, ..A };
        for i in 1..1_000 {
            assert_eq!(turns.take(A, None, from + i * 16_667), Turn::End);
            assert_eq!(turns.take(other, None, from + i * 16_667 + 8_000), Turn::Skip { times: i });
        }
        let last = from + 999 * 16_667;
        assert_eq!(turns.take(A, None, last + QUIET_US - 1), Turn::End);
        let later = last + QUIET_US - 1 + QUIET_US;
        assert!(matches!(turns.take(A, None, later), Turn::Skip { .. }));
    }

    #[test]
    fn the_ends_of_each_place_are_counted_apart() {
        let mut turns = Turns::new();
        let other = Where { thread: 0x3000, ..A };
        assert_eq!([A, other, A, A].map(|at| turns.ended(at, 50)), [1, 1, 2, 3]);
        assert_eq!(turns.take(A, None, 100), Turn::Skip { times: 1 });
        assert_eq!(turns.ended(A, 200), 4);
    }

    #[test]
    fn calls_that_end_without_a_pause_are_endless_after_two_seconds() {
        let after = |every_us: u64| {
            let mut turns = Turns::new();
            (0..200_000).map(|i| i * every_us).find(|&now| turns.ends_without_a_pause(now))
        };
        assert_eq!(after(20), Some(LONGEST_ENDS_US));
        assert_eq!(after(1_000), Some(LONGEST_ENDS_US));
        assert_eq!(after(PAUSE_US), None);
        let mut turns = Turns::new();
        let found = found_when_held_up(20_000, 5_000, |now| turns.ends_without_a_pause(now));
        assert!(found.is_some_and(|us| (3_300_000..3_400_000).contains(&us)), "{found:?}");
    }

    #[test]
    fn a_full_table_gives_the_place_of_the_one_quiet_for_the_longest() {
        let mut turns = Turns::new();
        let at = |i: usize| Where { thread: 0x1000, instruction: i };
        for i in 0..PLACES {
            assert_eq!(turns.take(at(i), None, 10_000 * (i as u64 + 1)), Turn::Skip { times: 1 });
        }
        let now = 10_000 * (PLACES as u64 + 1);
        assert_eq!(turns.take(at(0), None, now), Turn::Skip { times: 2 });
        assert_eq!(turns.take(at(PLACES), None, now + 10_000), Turn::Skip { times: 1 });
        assert_eq!(turns.take(at(0), None, now + 20_000), Turn::Skip { times: 3 });
        assert_eq!(turns.take(at(2), None, now + 30_000), Turn::Skip { times: 2 });
        assert_eq!(turns.take(at(1), None, now + 40_000), Turn::Skip { times: 1 });
    }
}
