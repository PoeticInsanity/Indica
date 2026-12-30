// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::time::{Duration, Instant};

pub(super) const LATE: Duration = Duration::from_millis(33);
const TOLD_EVERY: Duration = Duration::from_secs(10);
const LEAST_TOLD: Duration = Duration::from_secs(1);
pub(super) const ROOM_FROM: usize = 24;
const NORMAL: i32 = 0;
const MOST: i32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seat {
    AsAsked,
    At(i32),
    WhileLate,
}

impl Seat {
    fn of(asked: &str) -> Option<Seat> {
        match asked.trim() {
            "-1" => Some(Seat::AsAsked),
            "late" => Some(Seat::WhileLate),
            asked => asked.parse().ok().filter(|seat| (NORMAL..=MOST).contains(seat)).map(Seat::At),
        }
    }

    fn usual(fast: usize) -> &'static str {
        if fast < ROOM_FROM { "late" } else { "-1" }
    }

    pub(super) fn all_of(asked: &str, fast: usize) -> Option<Vec<Seat>> {
        let asked = if asked.trim().is_empty() { Seat::usual(fast) } else { asked };
        let mut seats = asked.split('/').map(Seat::of).collect::<Option<Vec<_>>>()?;
        if seats.len() == 1 && seats[0] != Seat::AsAsked {
            seats.push(Seat::AsAsked);
        }
        Some(seats)
    }

    pub(super) fn in_turn(seats: &[Seat], turn: Option<u32>) -> Seat {
        match seats {
            [] => Seat::AsAsked,
            seats => seats[turn.unwrap_or(0) as usize % seats.len()],
        }
    }

    fn wants(self, own: i32, late: bool) -> i32 {
        match self {
            Seat::At(seat) => own.max(seat),
            Seat::WhileLate if late => own.max(NORMAL),
            Seat::AsAsked | Seat::WhileLate => own,
        }
    }
}

pub(super) struct Loader {
    own: i32,
    given: i32,
    late: bool,
    began: Instant,
    rests: Option<Instant>,
    seat: Seat,
    told: Told,
}

struct Told {
    since: Instant,
    rounds: u32,
    late: u32,
    longest: Duration,
    rested: Duration,
    raised: u32,
}

impl Told {
    fn from(since: Instant) -> Told {
        Told { since, rounds: 0, late: 0, longest: Duration::ZERO, rested: Duration::ZERO, raised: 0 }
    }
}

pub(super) struct Line {
    seconds: f64,
    seat: Seat,
    own: i32,
    told: Told,
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Line { seconds, seat, own, told } = self;
        write!(
            f,
            "world loader: the title's thread that brings the world in went round {:.1} times a second over {seconds:.1} s, the \
             longest round {:.0} ms, {} of {} over {} ms, at rest {:.0} % of the time; its priority ",
            f64::from(told.rounds) / seconds,
            told.longest.as_secs_f64() * 1e3,
            told.late,
            told.rounds,
            LATE.as_millis(),
            1e2 * told.rested.as_secs_f64() / seconds,
        )?;
        match seat {
            Seat::AsAsked => write!(f, "{own}, as the title asks"),
            Seat::At(seat) => write!(f, "{}", seat.max(own)),
            Seat::WhileLate => write!(f, "{own}, and {} while it is late, {} times", NORMAL.max(*own), told.raised),
        }
    }
}

impl Loader {
    pub(super) fn new(own: i32, now: Instant, seat: Seat) -> Loader {
        Loader { own, given: own, late: false, began: now, rests: None, seat, told: Told::from(now) }
    }

    fn settles(&mut self, seat: Seat) -> Option<i32> {
        let wanted = seat.wants(self.own, self.late);
        if wanted == self.given {
            return None;
        }
        self.told.raised += u32::from(wanted > self.given);
        self.given = wanted;
        Some(wanted)
    }

    pub(super) fn round(&mut self, now: Instant, seat: Seat) -> (Option<i32>, Option<Line>) {
        let took = now.saturating_duration_since(self.began);
        self.began = now;
        self.late |= took > LATE;
        self.told.rounds += 1;
        self.told.late += u32::from(took > LATE);
        self.told.longest = self.told.longest.max(took);
        let passed = now.saturating_duration_since(self.told.since);
        let line = (passed >= TOLD_EVERY || seat != self.seat).then(|| Line {
            seconds: passed.as_secs_f64(),
            seat: self.seat,
            own: self.own,
            told: std::mem::replace(&mut self.told, Told::from(now)),
        });
        self.seat = seat;
        (self.settles(seat), line.filter(|_| passed >= LEAST_TOLD))
    }

    pub(super) fn rests(&mut self, now: Instant) -> Option<i32> {
        self.rests = Some(now);
        self.late = false;
        self.settles(self.seat)
    }

    pub(super) fn wakes(&mut self, now: Instant) {
        if let Some(since) = self.rests.take() {
            let rested = now.saturating_duration_since(since);
            self.began += rested;
            self.told.rested += rested;
        }
    }

    pub(super) fn picture(&mut self, now: Instant, seat: Seat) -> Option<i32> {
        self.late |= self.rests.is_none() && now.saturating_duration_since(self.began) > LATE;
        self.settles(seat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_list_of_priorities_is_read_and_one_alone_takes_turns_with_the_titles_own() {
        let one = |asked| Seat::all_of(asked, ROOM_FROM);
        assert_eq!(one(" -1 "), Some(vec![Seat::AsAsked]));
        assert_eq!(one("1"), Some(vec![Seat::At(1), Seat::AsAsked]));
        assert_eq!(one("late"), Some(vec![Seat::WhileLate, Seat::AsAsked]));
        assert_eq!(one("-1/0/1/late"), Some(vec![Seat::AsAsked, Seat::At(0), Seat::At(1), Seat::WhileLate]));
        for wrong in ["3", "-2", "15", "on", "0/high"] {
            assert_eq!(one(wrong), None, "{wrong}");
        }
        let seats = one("0/late").unwrap();
        let met = [None, Some(0), Some(1), Some(2), Some(5)].map(|turn| Seat::in_turn(&seats, turn));
        assert_eq!(met, [Seat::At(0), Seat::At(0), Seat::WhileLate, Seat::At(0), Seat::WhileLate]);
        assert_eq!(Seat::in_turn(&[], Some(3)), Seat::AsAsked);
    }

    #[test]
    fn unset_it_is_raised_while_it_is_late_where_the_fast_cores_have_fewer_than_twenty_four_threads() {
        let one = |asked, fast| Seat::all_of(asked, fast).unwrap();
        for fast in [4, 8, 12, 16, 20, 23] {
            assert_eq!(one("", fast), one("late", fast), "{fast}");
            assert_eq!(one("-1", fast), [Seat::AsAsked], "{fast}");
        }
        for fast in [24, 32] {
            assert_eq!(one(" ", fast), [Seat::AsAsked], "{fast}");
            assert_eq!(one("late", fast)[0], Seat::WhileLate, "{fast}");
        }
    }

    #[test]
    fn nothing_is_given_unless_it_is_asked_however_late_it_is() {
        let start = Instant::now();
        let mut loader = Loader::new(-1, start, Seat::AsAsked);
        for k in 1..200 {
            let now = start + 40 * k * MS;
            assert_eq!(loader.picture(now + 39 * MS, Seat::AsAsked), None);
            assert_eq!(loader.round(now, Seat::AsAsked).0, None);
        }
        assert_eq!(loader.rests(start + 9_000 * MS), None);
    }

    #[test]
    fn a_priority_asked_for_is_given_once_and_taken_back_at_its_turn() {
        let start = Instant::now();
        let mut loader = Loader::new(-1, start, Seat::At(1));
        assert_eq!(loader.round(start + MS, Seat::At(1)).0, Some(1));
        assert_eq!(loader.round(start + 2 * MS, Seat::At(1)).0, None);
        assert_eq!(loader.rests(start + 3 * MS), None, "a rest changes nothing");
        loader.wakes(start + 4 * MS);
        assert_eq!(loader.picture(start + 5 * MS, Seat::AsAsked), Some(-1), "in the middle of a round");
        assert_eq!(loader.picture(start + 6 * MS, Seat::AsAsked), None);
        assert_eq!(loader.picture(start + 7 * MS, Seat::At(0)), Some(0));
        let mut above = Loader::new(1, start, Seat::At(0));
        assert_eq!(above.round(start + MS, Seat::At(0)).0, None, "never lowered");
    }

    #[test]
    fn a_late_one_is_raised_in_the_middle_of_its_round_and_goes_back_once_it_has_caught_up() {
        let start = Instant::now();
        let mut loader = Loader::new(-1, start, Seat::WhileLate);
        let at = |ms: u32| start + ms * MS;
        assert_eq!(loader.picture(at(33), Seat::WhileLate), None, "one picture of the console");
        assert_eq!(loader.picture(at(34), Seat::WhileLate), Some(0));
        assert_eq!(loader.picture(at(50), Seat::WhileLate), None, "once");
        assert_eq!(loader.round(at(60), Seat::WhileLate).0, None, "there is more to do");
        assert_eq!(loader.round(at(65), Seat::WhileLate).0, None);
        assert_eq!(loader.rests(at(66)), Some(-1));
        assert_eq!(loader.picture(at(500), Seat::WhileLate), None, "a rest is not lateness");
        loader.wakes(at(500));
        assert_eq!(loader.picture(at(510), Seat::WhileLate), None);
        assert_eq!(loader.picture(at(533), Seat::WhileLate), Some(0), "one before its rest and 33 after it");
    }

    #[test]
    fn a_round_that_lasted_is_enough_where_no_picture_is_made() {
        let start = Instant::now();
        let mut loader = Loader::new(-1, start, Seat::WhileLate);
        assert_eq!(loader.round(start + 33 * MS, Seat::WhileLate).0, None);
        assert_eq!(loader.round(start + 67 * MS, Seat::WhileLate).0, Some(0));
    }

    #[test]
    fn it_tells_every_ten_seconds_and_at_each_turn_how_often_it_went_round() {
        let start = Instant::now();
        let mut loader = Loader::new(-1, start, Seat::AsAsked);
        let (mut now, mut lines) = (start, Vec::new());
        let mut round = |loader: &mut Loader, work: u32, rest: u32, seat| {
            now += work * MS;
            lines.extend(loader.round(now, seat).1.map(|line| line.to_string()));
            loader.rests(now);
            now += rest * MS;
            loader.wakes(now);
        };
        for k in 0..401 {
            round(&mut loader, if k == 7 { 100 } else { 5 }, 20, Seat::AsAsked);
        }
        for _ in 0..120 {
            round(&mut loader, 40, 10, Seat::At(0));
        }
        round(&mut loader, 40, 10, Seat::WhileLate);
        for _ in 0..3 {
            round(&mut loader, 40, 10, Seat::AsAsked);
        }
        let [first, second] = &lines[..] else { panic!("{lines:#?}") };
        assert!(first.contains("went round 39.7 times a second over 10.0 s, the longest round 100 ms, 1 of 397 over"), "{first}");
        assert!(first.contains("33 ms, at rest 79 % of the time; its priority -1, as the title asks"), "{first}");
        assert!(second.contains("the longest round 40 ms, 120 of 120 over"), "{second}");
        assert!(second.ends_with("its priority 0"), "{second}");
    }

    #[test]
    fn how_many_times_it_was_raised_is_told() {
        let start = Instant::now();
        let mut loader = Loader::new(-1, start, Seat::WhileLate);
        let mut line = None;
        for k in 0..101 {
            let from = start + 100 * k * MS;
            loader.picture(from + 40 * MS, Seat::WhileLate);
            line = loader.round(from + 50 * MS, Seat::WhileLate).1.or(line);
            loader.rests(from + 50 * MS);
            loader.wakes(from + 100 * MS);
        }
        let line = line.expect("ten seconds have passed").to_string();
        assert!(line.ends_with("its priority -1, and 0 while it is late, 101 times"), "{line}");
        assert!(line.contains("at rest 50 % of the time"), "{line}");
    }
}
