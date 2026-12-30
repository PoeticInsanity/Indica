// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use coroq_hle::diag::rested_frames::Turn;


const WITH_RAYS_S: f64 = 1.0 / 30.0;
const WITHOUT_RAYS_S: f64 = 1.0 / 60.0;
const ALLOWED: f64 = 1.01;
const LATE: f64 = 1.2;
const SLOW: f64 = 0.75;
const UNEVEN: f64 = 1.125;
const CALM: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(100);
const SMOOTHED_OVER_S: f64 = 0.25;
const A_HITCH: f64 = 1.5;
const LONGEST_TURN: f64 = 8.0;
const HALF_FROM: f64 = 28.0 / 30.0;
const HALF_DOWN_TO: f64 = 27.0 / 30.0;
const HALF_OVER_S: f64 = 1.0;
const LEAST_HALVED_S: f64 = 1.0 / 10.0;
const MOST_RUNS_IN_ONE: f64 = 2.0;

#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    pub(super) on: bool,
    pub(super) unsettled: bool,
    pub(super) wanted_now: bool,
    pub(super) turns: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Rest,
    Run(Why),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    Due,
    Off,
    Calm,
    Wanted,
    Slow,
    Late,
    Turns,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pace {
    Consoles,
    Halved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Share {
    runs: u32,
    of: u32,
}

impl Share {
    const ALL: Share = Share { runs: 1, of: 1 };
    const HALF: Share = Share { runs: 1, of: 2 };
    const THREE_IN_FIVE: Share = Share { runs: 3, of: 5 };
    const FINER: [Share; 8] = [
        Share::HALF,
        Share::THREE_IN_FIVE,
        Share { runs: 2, of: 3 },
        Share { runs: 3, of: 4 },
        Share { runs: 4, of: 5 },
        Share { runs: 5, of: 6 },
        Share { runs: 6, of: 7 },
        Share { runs: 7, of: 8 },
    ];

    fn of_pictures(in_the_consoles_one: f64) -> Share {
        let one_rests_in = (in_the_consoles_one / (in_the_consoles_one - 1.0)).ceil();
        match in_the_consoles_one {
            pictures if pictures >= 2.0 => Share { runs: 1, of: pictures as u32 },
            pictures if pictures > 1.0 && one_rests_in <= LONGEST_TURN => Share { runs: one_rests_in as u32 - 1, of: one_rests_in as u32 },
            _ => Share::ALL,
        }
    }

    fn rests(self) -> bool {
        self.runs < self.of
    }

    fn with_every_quarter(self) -> Share {
        match self {
            Share { runs: 1, of: 2 } => Share { runs: 2, of: 3 },
            Share { runs: 3, of: 4 } => Share { runs: 4, of: 5 },
            Share { runs: 1, of } if of % 2 == 0 => Share { runs: 1, of: of - 1 },
            share => share,
        }
    }

    fn rests_less_than(self, other: Share) -> bool {
        self.runs * other.of > other.runs * self.of
    }

    fn place(self, picture: u32) -> u32 {
        picture % self.of
    }

    fn runs_at(self, picture: u32, ranks: Ranks) -> bool {
        let after = |rank: u32| (self.place(picture) + self.of - rank % self.of) % self.of;
        match self {
            Share::THREE_IN_FIVE => after(ranks.of_five) * self.runs % self.of < self.runs,
            _ => after(ranks.usual) < self.runs,
        }
    }

    fn longest_rest(self) -> u32 {
        (self.of - self.runs).div_ceil(self.runs)
    }

    fn part(self) -> f64 {
        f64::from(self.runs) / f64::from(self.of)
    }

    fn longest_pause_s(self, pace_s: f64) -> f64 {
        LATE * pace_s * if self.runs > 1 { 2.0 * self.part() } else { 1.0 }
    }

    fn longest_picture_s(self, pace_s: f64) -> f64 {
        pace_s * SLOW.max(UNEVEN * self.part())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ranks {
    usual: u32,
    of_five: u32,
}

#[derive(Clone, Copy)]
struct Kept {
    share: Share,
    no_more_until: Option<Instant>,
}

impl Kept {
    fn moves_to(&mut self, now: Instant, asked: Share) {
        if !self.share.rests_less_than(asked) {
            *self = Kept { share: asked, no_more_until: Some(now + CALM) };
        } else if !calm(self.no_more_until, now) {
            self.share = asked;
        }
    }
}

#[derive(Default)]
struct Told {
    since: Option<Instant>,
    pictures: u32,
    halves: u32,
    moves: u32,
}

pub(super) struct Beat {
    before: Option<Instant>,
    calm_until: Option<Instant>,
    kept: [Kept; 3],
    half_sooner: bool,
    finer: bool,
    told: Told,
    picture_s: f64,
    of_a_second_s: f64,
    last_s: f64,
    picture: u32,
    rays: bool,
    pace: Pace,
}

fn calm(until: Option<Instant>, now: Instant) -> bool {
    until.is_some_and(|until| now < until)
}

impl Beat {
    pub(super) const fn new() -> Beat {
        Beat {
            before: None,
            calm_until: None,
            kept: [Kept { share: Share::ALL, no_more_until: None }; 3],
            half_sooner: false,
            finer: false,
            told: Told { since: None, pictures: 0, halves: 0, moves: 0 },
            picture_s: 0.0,
            of_a_second_s: 0.0,
            last_s: 0.0,
            picture: 0,
            rays: true,
            pace: Pace::Consoles,
        }
    }

    pub(super) fn begins(&mut self, now: Instant) {
        let took = self.before.replace(now).map(|before| now.saturating_duration_since(before));
        match took.filter(|&took| took < PAUSE) {
            Some(took) => self.pictures_take(now, took.as_secs_f64()),
            None => (self.picture_s, self.calm_until) = (0.0, Some(now + CALM)),
        }
        self.picture = self.picture.wrapping_add(1);
    }

    pub(super) fn keeps_to(&mut self, pace: Pace) {
        self.pace = pace;
    }

    pub(super) fn halves_sooner(&mut self, sooner: bool) {
        self.half_sooner = sooner;
    }

    pub(super) fn rests_finer(&mut self, finer: bool) {
        self.finer = finer;
    }

    pub(super) fn settles(&mut self, now: Instant, cut: bool, rays: bool) {
        if cut || rays != self.rays {
            (self.rays, self.calm_until) = (rays, Some(now + CALM));
        }
    }

    pub(super) fn calm(&self, now: Instant) -> bool {
        calm(self.calm_until, now)
    }

    pub(super) fn may_rest(&self, now: Instant) -> bool {
        self.share().rests() && !self.calm(now)
    }

    fn pictures_take(&mut self, now: Instant, took_s: f64) {
        self.last_s = took_s;
        let first = self.picture_s <= 0.0;
        let took_s = if first { took_s } else { took_s.min(A_HITCH * self.picture_s) };
        for (known, over_s) in [(&mut self.picture_s, SMOOTHED_OVER_S), (&mut self.of_a_second_s, HALF_OVER_S)] {
            *known = if first { took_s } else { *known + (took_s - *known) * (1.0 - (-took_s / over_s).exp()) };
        }
        let before = self.kept_share();
        let asked = Share::of_pictures(ALLOWED * self.pace_s() / self.picture_s);
        let enough = if self.kept[1].share == Share::HALF { HALF_DOWN_TO } else { HALF_FROM };
        let half = asked.rests_less_than(Share::HALF) && self.consoles_s() / self.of_a_second_s >= 2.0 * enough;
        self.kept[0].moves_to(now, asked);
        self.kept[1].moves_to(now, if half { Share::HALF } else { asked });
        self.kept[2].moves_to(now, self.finer_than(asked).unwrap_or(asked));
        self.told.pictures += 1;
        self.told.halves += u32::from(self.kept_share() == Share::HALF);
        self.told.moves += u32::from(self.kept_share() != before);
    }

    pub(super) fn tells(&mut self, now: Instant, every: Duration) -> Option<String> {
        let since = *self.told.since.get_or_insert(now);
        (now.saturating_duration_since(since) >= every).then(|| {
            let told = std::mem::replace(&mut self.told, Told { since: Some(now), ..Told::default() });
            format!(
                "console pace: one picture in two could rest during {} of {} pictures; the share that rests changed {} times",
                told.halves, told.pictures, told.moves
            )
        })
    }

    fn finer_than(&self, asked: Share) -> Option<Share> {
        let (kept, pictures) = (self.kept[2].share, self.consoles_s() / self.of_a_second_s);
        let enough = |share: &Share| if kept.rests_less_than(*share) { HALF_FROM } else { HALF_DOWN_TO };
        let finer = Share::FINER.into_iter().find(|share| pictures * share.part() >= enough(share))?;
        (asked.rests() && asked.rests_less_than(finer)).then_some(finer)
    }

    fn consoles_s(&self) -> f64 {
        if self.rays { WITH_RAYS_S } else { WITHOUT_RAYS_S }
    }

    fn pace_s(&self) -> f64 {
        match self.pace {
            Pace::Consoles => self.consoles_s(),
            Pace::Halved => self.consoles_s().max((2.0 * self.picture_s).min(LEAST_HALVED_S)),
        }
    }

    fn kept_share(&self) -> Share {
        self.kept[if self.finer { 2 } else { usize::from(self.half_sooner) }].share
    }

    fn slowest_pace_s(&self, share: Share) -> f64 {
        self.pace_s() / if self.finer && share.runs > 1 { HALF_DOWN_TO } else { 1.0 }
    }

    fn share(&self) -> Share {
        let share = self.kept_share();
        let slow = self.picture_s <= 0.0 || self.last_s > share.longest_picture_s(self.slowest_pace_s(share));
        if slow { Share::ALL } else { share }
    }

    pub(super) fn turn(&self, steps: &[Option<Step>]) -> Option<Turn> {
        let mut steps = steps.iter().flatten().filter(|step| **step != Step::Run(Why::Off)).peekable();
        let share = self.share();
        let in_turn = steps.peek().is_some() && steps.all(|step| matches!(step, Step::Rest | Step::Run(Why::Due)));
        in_turn.then(|| Turn::new(share.place(self.picture), share.of)).flatten()
    }
}

pub(super) struct Rule {
    ranks: Ranks,
    in_quarters: bool,
    ran: Option<Instant>,
    rested: u32,
    calm_until: Option<Instant>,
}

impl Rule {
    pub(super) const fn of_rank(rank: u32) -> Rule {
        let ranks = Ranks { usual: rank, of_five: rank };
        Rule { ranks, in_quarters: false, ran: None, rested: 0, calm_until: None }
    }

    pub(super) const fn of_five(self, of_five: u32) -> Rule {
        Rule { ranks: Ranks { of_five, ..self.ranks }, ..self }
    }

    pub(super) const fn in_quarters(self) -> Rule {
        Rule { in_quarters: true, ..self }
    }

    fn share(&self, beat: &Beat) -> Share {
        let share = beat.share();
        if self.in_quarters { share.with_every_quarter() } else { share }
    }

    pub(super) fn takes_the_turn_of(&self, beat: &Beat) -> bool {
        self.share(beat) == beat.share()
    }

    pub(super) fn choose(&mut self, now: Instant, beat: &Beat, seen: Seen) -> Step {
        if seen.unsettled {
            self.calm_until = Some(now + CALM);
        }
        let share = self.share(beat);
        let since_s = self.ran.map_or(f64::INFINITY, |ran| now.saturating_duration_since(ran).as_secs_f64());
        if !seen.on {
            Step::Run(Why::Off)
        } else if beat.calm(now) || calm(self.calm_until, now) {
            Step::Run(Why::Calm)
        } else if seen.wanted_now {
            Step::Run(Why::Wanted)
        } else if seen.turns {
            Step::Run(Why::Turns)
        } else if !share.rests() {
            Step::Run(Why::Slow)
        } else if share.runs_at(beat.picture, self.ranks) {
            Step::Run(Why::Due)
        } else if self.rested >= share.longest_rest() || since_s + beat.picture_s > share.longest_pause_s(beat.slowest_pace_s(share)) {
            Step::Run(Why::Late)
        } else {
            Step::Rest
        }
    }

    pub(super) fn rests_next(&self, now: Instant, beat: &Beat) -> bool {
        let next = beat.picture.wrapping_add(1);
        beat.may_rest(now) && !calm(self.calm_until, now) && !self.share(beat).runs_at(next, self.ranks)
    }

    pub(super) fn stands_for(&self, now: Instant, beat: &Beat, step: Step) -> f64 {
        match (step, self.ran) {
            (Step::Rest, _) => 0.0,
            (Step::Run(why), Some(ran)) if why != Why::Off && self.rested > 0 && beat.pace == Pace::Halved => {
                (now.saturating_duration_since(ran).as_secs_f64() / beat.consoles_s()).clamp(1.0, MOST_RUNS_IN_ONE)
            }
            _ => 1.0,
        }
    }

    pub(super) fn did(&mut self, now: Instant, step: Step) {
        match step {
            Step::Rest => self.rested += 1,
            Step::Run(_) => (self.ran, self.rested) = (Some(now), 0),
        }
    }
}

#[cfg(test)]
pub(super) mod for_test {
    use super::*;

    pub(in super::super) const ON: Seen = Seen { on: true, unsettled: false, wanted_now: false, turns: false };

    pub(in super::super) struct Played<const LEVERS: usize> {
        pub(in super::super) beat: Beat,
        pub(in super::super) rules: [Rule; LEVERS],
        pub(in super::super) at: Instant,
        pub(in super::super) stood_for: f64,
    }

    impl<const LEVERS: usize> Played<LEVERS> {
        pub(in super::super) fn new(ranks: [u32; LEVERS]) -> Self {
            let at = Instant::now() - Duration::from_secs(3);
            Played { beat: Beat::new(), rules: ranks.map(Rule::of_rank), at, stood_for: 0.0 }
        }

        pub(in super::super) fn settled(ranks: [u32; LEVERS], fps: f64) -> Self {
            Self::settled_at(Pace::Consoles, ranks, fps)
        }

        pub(in super::super) fn settled_at(pace: Pace, ranks: [u32; LEVERS], fps: f64) -> Self {
            let mut played = Self::new(ranks);
            played.beat.keeps_to(pace);
            played.play(std::iter::repeat_n(1.0 / fps, (3.0 * fps) as usize), ON);
            played
        }

        pub(in super::super) fn play(&mut self, pictures_s: impl IntoIterator<Item = f64>, seen: Seen) -> Vec<[Step; LEVERS]> {
            let mut picture = |took: f64| {
                self.at += Duration::from_secs_f64(took);
                self.beat.begins(self.at);
                std::array::from_fn(|lever| {
                    let step = self.rules[lever].choose(self.at, &self.beat, seen);
                    self.stood_for += self.rules[lever].stands_for(self.at, &self.beat, step);
                    self.rules[lever].did(self.at, step);
                    step
                })
            };
            pictures_s.into_iter().map(&mut picture).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::for_test::{ON, Played};
    use super::*;

    fn runs<const LEVERS: usize>(steps: &[[Step; LEVERS]], lever: usize) -> usize {
        steps.iter().filter(|step| step[lever] != Step::Rest).count()
    }

    fn longest_rest<const LEVERS: usize>(steps: &[[Step; LEVERS]], lever: usize) -> usize {
        steps.split(|step| step[lever] != Step::Rest).map(<[_]>::len).max().unwrap_or_default()
    }

    #[test]
    fn nothing_rests_under_thirty_four_pictures_a_second_and_never_under_thirty_runs() {
        let never = [28.0, 31.0, 33.5].map(|fps| (fps, 1, 1));
        let one_rests = [(34.0, 7, 8), (36.0, 5, 6), (38.0, 4, 5), (39.0, 4, 5)];
        let three_of_four = [40.0, 42.0, 44.0].map(|fps| (fps, 3, 4));
        let two_of_three = [45.0, 50.0, 55.0, 59.0].map(|fps| (fps, 2, 3));
        let paces = [(59.94, 2), (60.0, 2), (75.0, 2), (89.0, 2), (91.0, 3), (100.0, 3), (144.0, 4)].map(|(fps, of)| (fps, 1, of));
        for (fps, ran, of) in never.into_iter().chain(one_rests).chain(three_of_four).chain(two_of_three).chain(paces) {
            let mut played = Played::settled([0, 1, 2], fps);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), ON);
            assert_eq!([0, 1, 2].map(|lever| runs(&steps, lever)), [1200 * ran / of; 3], "at {fps}");
            assert_eq!([0, 1, 2].map(|lever| longest_rest(&steps, lever)), [of - ran; 3], "at {fps}");
            assert!(of == 1 || fps * ran as f64 / of as f64 >= 30.0 / ALLOWED);
        }
    }

    fn sooner<const LEVERS: usize>(ranks: [u32; LEVERS], fps: f64) -> Played<LEVERS> {
        let mut played = Played::new(ranks);
        played.beat.halves_sooner(true);
        played.play(std::iter::repeat_n(1.0 / fps, (3.0 * fps) as usize), ON);
        played
    }

    #[test]
    fn one_picture_in_two_rests_from_fifty_six_a_second_and_the_other_shares_stay_as_they_were() {
        let as_before = [(33.0, 1, 1), (36.0, 5, 6), (42.0, 3, 4), (45.0, 2, 3), (50.0, 2, 3), (55.8, 2, 3)];
        let halves = [56.2, 57.0, 59.0, 60.0, 75.0, 89.0].map(|fps| (fps, 1, 2));
        let faster = [(91.0, 1, 3), (100.0, 1, 3), (144.0, 1, 4)];
        for (fps, ran, of) in as_before.into_iter().chain(halves).chain(faster) {
            let mut played = sooner([0, 1, 2], fps);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), ON);
            assert_eq!([0, 1, 2].map(|lever| runs(&steps, lever)), [1200 * ran / of; 3], "at {fps}");
            assert_eq!([0, 1, 2].map(|lever| longest_rest(&steps, lever)), [of - ran; 3], "at {fps}");
            assert!(of == 1 || fps * ran as f64 / of as f64 >= 28.0, "at {fps}");
        }
        for (fps, of) in [(100.0, 3), (111.0, 3), (113.0, 2), (240.0, 4)] {
            let mut played = Played::<1>::new([0]);
            (played.beat.rays, played.beat.half_sooner) = (false, true);
            played.play(std::iter::repeat_n(1.0 / fps, (4.0 * fps) as usize), ON);
            assert_eq!(played.beat.share().of, of, "without rays, at {fps}");
        }
    }

    #[test]
    fn one_in_two_is_kept_down_to_fifty_four_a_second_and_taken_again_from_fifty_six() {
        let mut played = sooner([0], 50.0);
        let mut of = |fps: f64, seconds: f64| {
            played.play(std::iter::repeat_n(1.0 / fps, (seconds * fps) as usize), ON);
            played.beat.share().of
        };
        assert_eq!([of(55.8, 20.0), of(57.0, 1.9), of(57.0, 1.0)], [3, 3, 2], "two seconds at 56 or more take it");
        assert_eq!([of(54.2, 60.0), of(53.8, 1.0)], [2, 3], "54 keeps it, and less gives it back within a second");
        assert_eq!([of(55.8, 60.0), of(56.2, 5.0)], [3, 2], "and nothing under 56 takes it again");
        assert_eq!([of(45.0, 0.3), of(57.0, 5.0)], [3, 2], "a real drop gives it back at once");
        assert_eq!(of(35.0, 0.1), 1, "and nothing rests after pictures as long as that");
    }

    fn finer<const LEVERS: usize>(ranks: [u32; LEVERS], fps: f64) -> Played<LEVERS> {
        let mut played = Played::new(ranks);
        (played.beat.half_sooner, played.beat.finer) = (true, true);
        played.play(std::iter::repeat_n(1.0 / fps, (4.0 * fps) as usize), ON);
        played
    }

    #[test]
    fn finer_shares_leave_twenty_eight_runs_a_second_and_never_two_rests_in_a_row() {
        let never = [28.0, 31.0, 33.5].map(|fps| (fps, 1, 1));
        let slow = [(34.0, 5, 6), (35.2, 4, 5), (37.0, 4, 5), (37.6, 3, 4), (41.8, 3, 4), (42.2, 2, 3), (46.4, 2, 3)];
        let new = [47.0, 48.0, 50.0, 53.0, 55.8].map(|fps| (fps, 3, 5));
        let as_before = [(56.3, 1, 2), (59.0, 1, 2), (75.0, 1, 2), (89.0, 1, 2), (91.0, 1, 3), (144.0, 1, 4)];
        for (fps, ran, of) in never.into_iter().chain(slow).chain(new).chain(as_before) {
            let mut played = finer([0, 1, 2], fps);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), ON);
            assert_eq!([0, 1, 2].map(|lever| runs(&steps, lever)), [1200 * ran / of; 3], "at {fps}");
            let most = if of > ran { (of - ran).div_ceil(ran) } else { 0 };
            assert_eq!([0, 1, 2].map(|lever| longest_rest(&steps, lever)), [most; 3], "at {fps}");
            assert!(of == 1 || fps * ran as f64 / of as f64 >= 28.0, "at {fps}");
            assert!(steps.iter().flatten().all(|step| [Step::Rest, Step::Run(Why::Due)].contains(step) || of == 1), "at {fps}");
        }
    }

    #[test]
    fn a_finer_share_is_kept_down_to_twenty_seven_runs_a_second_and_never_rests_less_than_before() {
        let mut played = finer([0], 50.0);
        let mut share = |fps: f64, seconds: f64| {
            played.play(std::iter::repeat_n(1.0 / fps, (seconds * fps) as usize), ON);
            let share = played.beat.share();
            (share.runs, share.of)
        };
        assert_eq!([share(45.3, 30.0), share(44.7, 3.0)], [(3, 5), (2, 3)], "27 runs a second keep it");
        assert_eq!([share(46.4, 30.0), share(46.9, 5.0)], [(2, 3), (3, 5)], "and 28 take it again");
        assert_eq!([share(40.8, 5.0), share(40.2, 3.0), share(41.8, 9.0), share(42.3, 6.0)], [(2, 3), (3, 4), (3, 4), (2, 3)]);
        assert_eq!([share(35.0, 3.0), share(33.0, 1.5)], [(4, 5), (1, 1)], "a real drop gives it back");
        for tenths in 280..=2000 {
            let fps = f64::from(tenths) / 10.0;
            let [before, now] = [sooner([0], fps), finer([0], fps)].map(|played| played.beat.share());
            assert!(!before.rests_less_than(now) || now.part() * fps >= 27.0, "{now:?} for {before:?} at {fps}");
            assert!(!now.rests_less_than(before), "{now:?} for {before:?} at {fps}");
        }
    }

    #[test]
    fn a_finer_share_leaves_no_longer_pause_than_the_one_it_takes_the_place_of() {
        for (fps, took_s, step) in [
            (50.0, 0.0205, Step::Rest),
            (50.0, 0.027, Step::Rest),
            (50.0, 0.0285, Step::Run(Why::Slow)),
            (45.4, 0.0225, Step::Rest),
            (45.4, 0.0275, Step::Rest),
        ] {
            let mut played = finer([0], 50.0);
            played.play(std::iter::repeat_n(1.0 / fps, 240), ON);
            while played.play([1.0 / fps], ON)[0] != [Step::Rest] {}
            assert_eq!(played.play([1.0 / fps], ON), [[Step::Run(Why::Due)]]);
            let next = played.play([took_s], ON)[0][0];
            let next = if next == Step::Run(Why::Due) { played.play([took_s], ON)[0][0] } else { next };
            assert_eq!(next, step, "{took_s} at {fps}");
        }
    }

    #[test]
    fn three_in_five_deals_five_ranks_so_that_two_rest_in_every_picture() {
        for fps in [47.5, 50.0, 55.0] {
            let mut played = finer([0, 1, 2, 3, 4], fps);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 200), ON);
            assert!(steps.iter().all(|step| step.iter().filter(|step| **step == Step::Rest).count() == 2), "at {fps}");
            let twice = |[one, other]: [usize; 2]| steps.iter().filter(|step| step[one] == Step::Rest && step[other] == Step::Rest).count();
            assert_eq!(twice([0, 1]), 0, "the two that cost the most never rest together");
        }
    }

    #[test]
    fn an_uneven_load_moves_a_finer_share_no_more_than_the_one_before() {
        let moves = |finer: bool, fps: f64, gain_s: f64, uneven: f64| {
            let (mut played, mut random) = (sooner([0], fps), 7u32);
            played.beat.finer = finer;
            let (mut moves, mut steps) = (0, played.play(std::iter::repeat_n(1.0 / fps, 300), ON));
            let mut before = played.beat.kept_share();
            for _ in 0..(60.0 * fps) as usize {
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let uneven = uneven * (f64::from(random >> 8) / f64::from(1u32 << 23) - 1.0);
                let rested = steps.last() == Some(&[Step::Rest]);
                steps.extend(played.play([(1.0 + uneven) / fps - if rested { gain_s } else { 0.0 }], ON));
                moves += u32::from(std::mem::replace(&mut before, played.beat.kept_share()) != before);
            }
            assert!(fps - 1e3 * gain_s > 58.0 || longest_rest(&steps, 0) <= 1, "at {fps}, {gain_s} s gained");
            moves
        };
        for (gain_s, uneven) in [0.0, 0.002, 0.006].into_iter().flat_map(|gain_s| [0.0, 0.04, 0.08].map(|uneven| (gain_s, uneven))) {
            for fps in [34.5, 35.5, 37.0, 38.0, 40.0, 42.5, 44.0, 46.5, 47.0, 50.0, 53.5, 55.5] {
                let [before, now] = [false, true].map(|finer| moves(finer, fps, gain_s, uneven));
                assert!(now <= before.max(4), "{now} for {before} at {fps}, {gain_s} s gained, {uneven} uneven");
            }
        }
    }

    #[test]
    fn a_long_picture_now_and_then_does_not_give_one_in_two_back() {
        let mut played = sooner([0], 57.0);
        for _ in 0..20 {
            played.play(std::iter::repeat_n(1.0 / 55.0, 110).chain([0.03]), ON);
            assert_eq!(played.beat.kept_share(), Share::HALF);
        }
    }

    #[test]
    fn a_load_that_rises_and_falls_moves_the_share_once_each_way_and_one_that_stays_leaves_it() {
        let gains_s = [0.0, 0.001, 0.003];
        for (gain_s, uneven) in gains_s.into_iter().flat_map(|gain_s| [0.0, 0.04, 0.08].map(|uneven| (gain_s, uneven))) {
            let mut random = 1u32;
            let mut moves = |fps_at: &dyn Fn(f64) -> f64, seconds: f64| {
                let mut played = sooner([0], 50.0);
                let (mut now_s, mut of, mut moves, mut steps) = (0.0, 3, 0, Vec::new());
                while now_s < seconds {
                    random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let uneven = uneven * (f64::from(random >> 8) / f64::from(1u32 << 23) - 1.0);
                    let rested = steps.last() == Some(&[Step::Rest]);
                    let took_s = (1.0 + uneven) / fps_at(now_s) - if rested { gain_s } else { 0.0 };
                    steps.extend(played.play([took_s], ON));
                    now_s += took_s;
                    moves += u32::from(std::mem::replace(&mut of, played.beat.kept_share().of) != of);
                }
                assert!(longest_rest(&steps, 0) <= 1, "never two rests in a row");
                assert!(runs(&steps, 0) as f64 / seconds >= 26.9, "{} runs in {seconds} s", runs(&steps, 0));
                moves
            };
            let waves = |now_s: f64| 55.0 - 6.0 * (now_s * std::f64::consts::TAU / 40.0).cos();
            let (once, six_times) = (moves(&waves, 40.0), moves(&waves, 240.0));
            assert_eq!([once, six_times], [2, 12], "{gain_s} s gained, {uneven} uneven");
            for quarter in 0..32 {
                let fps = 51.0 + 0.25 * f64::from(quarter);
                assert!(moves(&|_| fps, 90.0) <= 2, "at {fps}, {gain_s} s gained, {uneven} uneven");
            }
        }
    }

    #[test]
    fn both_thresholds_can_take_turns_in_one_run() {
        let mut played = Played::settled([0, 1], 57.5);
        let mut all = Vec::new();
        for turn in 0..20 {
            played.beat.halves_sooner(turn % 2 == 0);
            let steps = played.play(std::iter::repeat_n(1.0 / 57.5, 60), ON);
            let expected = if turn % 2 == 0 { 30..=31 } else { 40..=41 };
            assert!([0, 1].into_iter().all(|lever| expected.contains(&runs(&steps, lever))), "turn {turn}: {steps:?}");
            all.extend(steps);
        }
        assert_eq!([0, 1].map(|lever| longest_rest(&all, lever)), [1; 2]);
    }

    #[test]
    fn it_tells_every_ten_seconds_how_long_one_in_two_could_rest_and_how_often_the_share_changed() {
        let mut played = sooner([0], 50.0);
        let mut told = |picture_s: f64, pictures: usize| -> Vec<String> {
            let mut picture = |_: usize| {
                played.play([picture_s], ON);
                played.beat.tells(played.at, Duration::from_secs(10))
            };
            (0..pictures).filter_map(&mut picture).collect()
        };
        assert!(told(0.02, 500).is_empty());
        let lines = [told(0.016, 625), told(0.016, 625)].concat();
        let [first, second] = &lines[..] else { panic!("{lines:?}") };
        assert!(first.contains("during 0 of 651 pictures") && first.ends_with("changed 1 times"), "{first}");
        assert!(second.contains(" of 625 pictures") && second.ends_with("changed 1 times"), "{second}");
        let third = told(0.016, 625).concat();
        assert!(third.contains("during 625 of 625 pictures") && third.ends_with("changed 0 times"), "{third}");
    }

    #[test]
    fn a_picture_knows_that_the_next_one_rests() {
        for fps in [28.0, 36.0, 42.0, 52.0, 66.0, 100.0, 144.0] {
            for rule in [Rule::of_rank(0), Rule::of_rank(1), Rule::of_rank(4), Rule::of_rank(4).in_quarters()] {
                let mut played = Played::settled([rule.ranks.usual], fps);
                let (rank, mut told) = ((rule.ranks, rule.in_quarters), false);
                played.rules = [rule];
                for picture in 0..200 {
                    let [step] = played.play([1.0 / fps], ON)[0];
                    if picture > 0 {
                        assert_eq!(step == Step::Rest, told, "picture {picture} at {fps}, rank {rank:?}");
                    }
                    told = played.rules[0].rests_next(played.at, &played.beat);
                }
            }
        }
        let mut played = Played::settled([4], 52.0);
        let calm = Seen { unsettled: true, ..ON };
        played.play([1.0 / 52.0; 7], calm);
        assert!(!played.rules[0].rests_next(played.at, &played.beat), "nothing rests in calm seconds");
    }

    #[test]
    fn what_the_title_makes_again_a_quarter_at_a_time_runs_for_each_of_the_four() {
        let mut shares = Vec::new();
        let paces = [Pace::Consoles, Pace::Halved].into_iter();
        for (pace, fps) in paces.flat_map(|pace| (28..=200).map(move |fps| (pace, f64::from(fps)))) {
            let mut played = Played::settled_at(pace, [4], fps);
            let usual = played.beat.share();
            played.rules = [Rule::of_rank(4).in_quarters()];
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), ON);
            let ran = |picture: &usize| steps[*picture][0] != Step::Rest;
            let each = |from: usize| (0..4).all(|quarter| (from..from + 20).filter(ran).any(|picture| picture % 4 == quarter));
            assert!((0..1200 - 20).all(each), "{pace:?} at {fps}");
            let share = played.rules[0].share(&played.beat);
            assert!(share.part() >= usual.part() && share.rests() == usual.rests(), "{share:?} for {usual:?}");
            let far = runs(&steps, 0) as f64 - 1200.0 * share.part();
            assert!(far.abs() < 1.5, "{pace:?} at {fps}: {far} pictures from {share:?}");
            shares.push((usual.runs, usual.of, share.runs, share.of));
        }
        shares.sort_unstable();
        shares.dedup();
        let apart: Vec<_> = shares.into_iter().filter(|&(runs, of, others, turn)| (runs, of) != (others, turn)).collect();
        assert_eq!(apart, [(1, 2, 2, 3), (1, 4, 1, 3), (1, 6, 1, 5), (3, 4, 4, 5)]);
    }

    #[test]
    fn at_half_the_games_pace_one_picture_in_two_rests_down_to_twenty_a_second() {
        let halves = [20.5, 24.0, 30.0, 33.0, 40.0, 50.0, 60.0, 89.0].map(|fps| (fps, 1, 2));
        let as_on_the_console = [(91.0, 1, 3), (100.0, 1, 3), (144.0, 1, 4)];
        let slower = [(15.5, 2, 3), (19.0, 2, 3), (14.0, 3, 4), (13.0, 4, 5), (10.5, 1, 1)];
        for (fps, ran, of) in halves.into_iter().chain(as_on_the_console).chain(slower) {
            for sooner in [false, true] {
                let mut played = Played::settled_at(Pace::Halved, [0, 1], fps);
                played.beat.halves_sooner(sooner);
                let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), ON);
                assert_eq!([0, 1].map(|lever| runs(&steps, lever)), [1200 * ran / of; 2], "at {fps}");
                assert_eq!([0, 1].map(|lever| longest_rest(&steps, lever)), [of - ran; 2], "at {fps}");
                assert!(of != 2 || steps.iter().all(|step| (step[0] == Step::Rest) != (step[1] == Step::Rest)), "at {fps}");
            }
        }
    }

    #[test]
    fn at_half_the_games_pace_the_runs_stand_for_as_many_as_the_console_makes_or_the_game_would() {
        let stood_for = |pace: Pace, fps: f64, seen: Seen| {
            let mut played = Played::settled_at(pace, [0], fps);
            played.stood_for = 0.0;
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), seen);
            (runs(&steps, 0) as f64 * fps / 1200.0, played.stood_for * fps / 1200.0)
        };
        for (fps, a_second) in [(20.5, 20.5), (24.0, 24.0), (29.0, 29.0), (30.0, 30.0), (33.0, 30.0), (45.0, 30.0), (59.0, 30.0)] {
            let (ran, stood_for) = stood_for(Pace::Halved, fps, ON);
            assert!((stood_for - a_second).abs() < 0.05 && ran < 0.51 * fps, "{ran} runs stood for {stood_for} at {fps}");
        }
        for (pace, fps, seen) in [
            (Pace::Halved, 75.0, ON),
            (Pace::Halved, 100.0, ON),
            (Pace::Halved, 30.0, Seen { on: false, ..ON }),
            (Pace::Halved, 30.0, Seen { wanted_now: true, ..ON }),
            (Pace::Consoles, 30.0, ON),
            (Pace::Consoles, 40.0, ON),
            (Pace::Consoles, 100.0, ON),
        ] {
            let (ran, stood_for) = stood_for(pace, fps, seen);
            assert!((stood_for - ran).abs() < 0.05, "{ran} runs stood for {stood_for} at {fps}, {pace:?}");
        }
    }

    #[test]
    fn a_run_stands_for_two_at_most_and_for_one_when_nothing_rested_or_the_switch_goes_off() {
        let after_a_rest = || {
            let mut played = Played::settled_at(Pace::Halved, [0], 30.0);
            while played.play([1.0 / 30.0], ON)[0] != [Step::Rest] {}
            played.stood_for = 0.0;
            played
        };
        let next = |took: f64, seen: Seen| {
            let mut played = after_a_rest();
            let step = played.play([took], seen)[0][0];
            (step, (played.stood_for * 1000.0).round())
        };
        assert_eq!(next(1.0 / 30.0, ON), (Step::Run(Why::Due), 2000.0));
        assert_eq!(next(0.09, ON), (Step::Run(Why::Slow), 2000.0), "never more than two");
        assert_eq!(next(0.4, ON), (Step::Run(Why::Calm), 2000.0), "after a load as well");
        assert_eq!(next(0.4, Seen { on: false, ..ON }), (Step::Run(Why::Off), 1000.0), "the game's own");
        let mut played = after_a_rest();
        played.play([1.0 / 30.0], ON);
        played.stood_for = 0.0;
        assert_eq!(played.play([1.0 / 30.0], Seen { wanted_now: true, ..ON }), [[Step::Run(Why::Wanted)]]);
        assert_eq!(played.stood_for, 1.0, "nothing rested in between");
    }

    #[test]
    fn at_half_the_games_pace_uneven_pictures_take_turns_and_a_long_one_is_followed_by_a_run() {
        for fps in [24.0, 33.0, 40.0] {
            let mut played = Played::settled_at(Pace::Halved, [0], fps);
            let steps = played.play((0..600).map(|k| (1.0 + 0.12 * f64::from([0, 1, -1, 1, 0, -1][k % 6])) / fps), ON);
            assert_eq!((runs(&steps, 0), longest_rest(&steps, 0)), (300, 1), "at {fps}");
            while played.play([1.0 / fps], ON)[0] != [Step::Run(Why::Due)] {}
            assert_eq!(played.play([1.7 / fps], ON), [[Step::Run(Why::Slow)]], "at {fps}");
            assert_eq!(played.beat.turn(&[Some(Step::Run(Why::Slow))]), None);
        }
    }

    #[test]
    fn of_three_pictures_each_one_leaves_another_lever_at_rest() {
        let mut played = Played::settled([0, 1, 2], 50.0);
        for step in played.play(std::iter::repeat_n(0.02, 60), ON) {
            assert_eq!(step.iter().filter(|step| **step == Step::Rest).count(), 1, "{step:?}");
        }
    }

    #[test]
    fn a_picture_has_a_place_in_the_turn_while_every_lever_that_is_on_keeps_to_it() {
        for (fps, ran, of) in [(36.0, 5, 6), (42.0, 3, 4), (50.0, 2, 3), (66.0, 1, 2), (100.0, 1, 3)] {
            let mut played = Played::settled([0], fps);
            let mut place = || {
                let step = played.play([1.0 / fps], ON)[0][0];
                let turn = played.beat.turn(&[Some(step), None]).expect("a turn");
                assert_eq!((turn.place < ran, turn.of), (step != Step::Rest, of), "at {fps}");
                turn.place
            };
            let places: Vec<_> = (0..2 * of).map(|_| place()).collect();
            assert!(places.windows(2).all(|two| two[1] == (two[0] + 1) % of), "{places:?}");
            let kept = |steps: &[Option<Step>]| played.beat.turn(steps).is_some();
            assert!(kept(&[Some(Step::Rest), Some(Step::Run(Why::Off))]));
            assert!(!kept(&[Some(Step::Run(Why::Off)), None]) && !kept(&[]));
            for why in [Why::Calm, Why::Wanted, Why::Slow, Why::Late] {
                assert!(!kept(&[Some(Step::Rest), Some(Step::Run(why))]), "{why:?}");
            }
        }
        assert_eq!(Played::settled([0], 33.0).beat.turn(&[Some(Step::Run(Why::Due))]), None);
    }

    #[test]
    fn without_rays_the_console_shows_sixty_so_nothing_rests_under_sixty_eight() {
        let whole = [60.0, 67.0].map(|fps| (fps, 1, 1));
        let shares = [(68.0, 7, 8), (78.0, 4, 5), (80.0, 3, 4), (88.0, 3, 4), (100.0, 2, 3), (117.0, 2, 3), (120.0, 1, 2), (240.0, 1, 4)];
        for (fps, ran, of) in whole.into_iter().chain(shares) {
            let mut played = Played::new([0, 1]);
            played.beat.settles(played.at, false, false);
            played.play(std::iter::repeat_n(1.0 / fps, (3.0 * fps) as usize), ON);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 1200), ON);
            assert_eq!([0, 1].map(|lever| runs(&steps, lever)), [1200 * ran / of; 2], "at {fps}");
        }
    }

    #[test]
    fn what_rests_is_shared_out_so_that_no_picture_does_it_all() {
        for (fps, one_in, together) in [(75.0, 2, [1, 2]), (100.0, 3, [1, 1]), (144.0, 4, [0, 1])] {
            let mut played = Played::settled([0, 1, 2], fps);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 12 * one_in), ON);
            let at_work = steps.iter().map(|step| step.iter().filter(|step| **step != Step::Rest).count());
            let (least, most) = (at_work.clone().min(), at_work.max());
            assert_eq!([least, most], together.map(Some), "at {fps}: {steps:?}");
        }
    }

    #[test]
    fn eight_ranks_are_dealt_over_the_pictures_one_after_the_other() {
        for (fps, together) in [(75.0, [4, 4]), (100.0, [2, 3]), (144.0, [2, 2])] {
            let mut played = Played::settled([0, 1, 2, 3, 4, 5, 6, 7], fps);
            let steps = played.play(std::iter::repeat_n(1.0 / fps, 120), ON);
            let at_work = steps.iter().map(|step| step.iter().filter(|step| **step != Step::Rest).count());
            assert_eq!([at_work.clone().min(), at_work.max()], together.map(Some), "at {fps}");
        }
    }

    #[test]
    fn uneven_pictures_still_take_turns_one_by_one() {
        for (fps, ran, at_rest) in [(66.0, 300, [1, 1]), (42.0, 450, [0, 1])] {
            let mut played = Played::settled([0, 1], fps);
            let uneven = (0..600).map(|k| (1.0 + 0.12 * f64::from([0, 1, -1, 1, 0, -1][k % 6])) / fps);
            let steps = played.play(uneven, ON);
            assert_eq!([0, 1].map(|lever| runs(&steps, lever)), [ran; 2], "at {fps}");
            assert_eq!([0, 1].map(|lever| longest_rest(&steps, lever)), [1; 2], "at {fps}");
            let resting = steps.iter().map(|step| step.iter().filter(|step| **step == Step::Rest).count());
            assert_eq!([resting.clone().min(), resting.max()], at_rest.map(Some), "at {fps}");
        }
    }

    #[test]
    fn a_pace_between_two_shares_never_leaves_more_than_the_consoles_time() {
        for (fps, most) in [(90.0, 2), (59.4, 1), (44.6, 1), (39.6, 1), (36.5, 1)] {
            let mut played = Played::settled([0, 1, 2], fps);
            let swaying = (0..4000).map(|k| (1.0 + 0.04 * (f64::from(k) / 17.0).sin()) / fps);
            let steps = played.play(swaying, ON);
            for lever in 0..3 {
                let a_second = runs(&steps, lever) as f64 * fps / 4000.0;
                assert!(a_second > 29.2, "{lever} at {fps}: {a_second}");
                assert!(longest_rest(&steps, lever) <= most, "{lever} at {fps}: {}", longest_rest(&steps, lever));
            }
        }
    }

    #[test]
    fn a_pace_at_the_edge_keeps_to_the_share_that_rests_less() {
        for (fps, edge_of) in [(33.95, 1), (35.64, 7), (39.6, 5), (44.55, 4), (59.4, 3), (89.1, 2)] {
            let mut played = Played::settled([0], 1.03 * fps);
            let mut of = move |seconds: f64, faster: f64| {
                let picture_s = 1.0 / (fps * faster);
                played.play(std::iter::repeat_n(picture_s, (seconds / picture_s) as usize), ON);
                played.beat.share().of
            };
            let above = of(1.0, 1.03);
            assert_ne!(above, edge_of, "at {fps}");
            for _ in 0..8 {
                assert_eq!([of(0.7, 0.98), of(0.7, 1.02)], [edge_of; 2], "at {fps}");
            }
            assert_eq!([of(1.0, 1.03), of(1.2, 1.03)], [edge_of, above], "at {fps}");
        }
    }

    #[test]
    fn one_long_picture_does_not_change_the_share() {
        for (fps, long_s) in [(66.0, 0.04), (66.0, 0.09), (50.0, 0.09), (44.0, 0.09), (100.0, 0.03)] {
            let mut played = Played::settled([0], fps);
            let share = played.beat.share();
            played.play([long_s, 1.0 / fps], ON);
            assert_eq!(played.beat.share(), share, "{long_s} at {fps}");
        }
    }

    #[test]
    fn under_thirty_four_pictures_a_second_nothing_rests_soon_after_and_at_once_at_thirty() {
        for (fps, later) in [(33.5, 45), (33.0, 37), (32.0, 30), (30.0, 0), (25.0, 0), (20.0, 0), (12.0, 0)] {
            for (before, sooner) in (0..3).flat_map(|before| [false, true].map(|sooner| (before, sooner))) {
                let mut played = Played::settled([0, 1, 2], 100.0);
                played.beat.halves_sooner(sooner);
                played.play(std::iter::repeat_n(0.01, before), ON);
                let steps = played.play(std::iter::repeat_n(1.0 / fps, 400), ON);
                assert!(steps[later..].iter().flatten().all(|step| *step != Step::Rest), "at {fps}: {:?}", &steps[..later + 8]);
                assert!([0, 1, 2].into_iter().all(|lever| longest_rest(&steps, lever) < 2), "at {fps}: {:?}", &steps[..later]);
                assert!(!played.beat.may_rest(played.at));
            }
        }
        let played = Played::settled([0], 100.0);
        assert!(played.beat.may_rest(played.at));
    }

    #[test]
    fn one_in_two_leaves_no_longer_pause_than_before_between_two_runs() {
        for fps in [54.5, 56.5, 59.0] {
            let after_a_run = |took_s: f64| {
                let mut played = sooner([0], 58.0);
                played.play(std::iter::repeat_n(1.0 / fps, 120), ON);
                while played.play([1.0 / fps], ON)[0] != [Step::Run(Why::Due)] {}
                played.play([took_s], ON)[0][0]
            };
            let expected = [(0.0205, Step::Rest), (0.024, Step::Run(Why::Late)), (0.026, Step::Run(Why::Slow))];
            assert!(expected.into_iter().all(|(took_s, step)| after_a_run(took_s) == step), "at {fps}");
        }
    }

    #[test]
    fn a_long_picture_is_followed_by_a_run() {
        let after_a_run = || {
            let mut played = Played::settled([0], 100.0);
            while played.play([0.01], ON)[0] != [Step::Run(Why::Due)] {}
            played
        };
        assert_eq!(after_a_run().play([0.036], ON), [[Step::Run(Why::Slow)]]);
        assert_eq!(after_a_run().play([0.01, 0.024], ON), [[Step::Rest], [Step::Run(Why::Late)]]);
        let after_three_runs = || {
            let mut played = Played::settled([0], 42.0);
            while played.play([1.0 / 42.0], ON)[0] != [Step::Rest] {}
            played.play([1.0 / 42.0; 3], ON);
            played
        };
        assert_eq!(after_three_runs().play([0.027], ON), [[Step::Rest]]);
        assert_eq!(after_three_runs().play([0.029], ON), [[Step::Run(Why::Slow)]]);
    }

    #[test]
    fn two_calm_seconds_follow_the_start_a_load_a_cut_and_a_change() {
        let first_rest = |played: &mut Played<1>| {
            let steps = played.play(std::iter::repeat_n(0.01, 400), ON);
            steps.iter().position(|step| step[0] == Step::Rest).expect("a picture that rests")
        };
        let mut played = Played::new([0]);
        assert!((199..204).contains(&first_rest(&mut played)), "the start");
        assert_eq!(played.play([0.4], ON), [[Step::Run(Why::Calm)]]);
        assert!((199..204).contains(&first_rest(&mut played)), "a load");
        assert_eq!(played.play([0.01], Seen { unsettled: true, ..ON }), [[Step::Run(Why::Calm)]]);
        assert!((199..204).contains(&first_rest(&mut played)), "what the lever itself saw");
        played.beat.settles(played.at, true, true);
        assert!((198..204).contains(&first_rest(&mut played)), "a cut");
        played.beat.settles(played.at, false, true);
        assert!(first_rest(&mut played) < 3, "nothing changed");
    }

    #[test]
    fn a_picture_that_needs_them_runs_and_the_next_ones_rest_again() {
        let mut played = Played::settled([0], 100.0);
        while played.play([0.01], ON)[0] != [Step::Run(Why::Due)] {}
        for _ in 0..6 {
            assert_eq!(played.play([0.01], Seen { wanted_now: true, ..ON }), [[Step::Run(Why::Wanted)]]);
        }
        assert_eq!(played.play([0.01; 3], ON), [[Step::Rest], [Step::Rest], [Step::Run(Why::Due)]]);
    }

    #[test]
    fn off_runs_every_picture_and_on_again_needs_no_calm() {
        let mut played = Played::settled([0], 100.0);
        while played.play([0.01], ON)[0] != [Step::Run(Why::Due)] {}
        let off = played.play([0.01; 51], Seen { on: false, ..ON });
        assert!(off.iter().all(|step| *step == [Step::Run(Why::Off)]));
        assert_eq!(played.play([0.01; 3], ON), [[Step::Rest], [Step::Rest], [Step::Run(Why::Due)]]);
    }
}
