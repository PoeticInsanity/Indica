// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{late_pose, lock};

const PARTS: usize = 32;
const NEWEST: f64 = 0.25;
const FIRST_AGAIN: Duration = Duration::from_micros(2_500);
const FIRST_MARGIN: Duration = Duration::from_micros(700);
const LEAST_MARGIN: Duration = Duration::from_micros(300);
const MOST_MARGIN: Duration = Duration::from_micros(3_000);
const LATE_ADDS: Duration = Duration::from_micros(250);
const IN_TIME_TAKES: Duration = Duration::from_micros(10);
const SOON: Duration = Duration::from_micros(500);
const FIRST_POSED_AGAIN: Duration = Duration::from_micros(800);
const MARGIN_FOR_A_POSE: Duration = Duration::from_micros(100);
const LEARNS_ONE_IN: u64 = 8;

static KNOWN: Mutex<Known> = Mutex::new(Known::NEW);
#[cfg(test)]
pub(crate) static LAST_LOOK_IS_DUE_FOR_TEST: std::sync::OnceLock<()> = std::sync::OnceLock::new();

static LOOKS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static AGAIN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static POSED_AGAIN: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

#[derive(Clone, Copy, Debug)]
struct Known {
    left: [Option<Duration>; PARTS],
    again: Option<Duration>,
    posed_again: Option<Duration>,
    margin: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum When {
    Now,
    BeforeTheLast,
    TheLast,
    AfterTheLast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Awaits {
    Nothing,
    Camera { or_goes_without: bool },
    Pose,
    Hand,
}

impl Awaits {
    pub(super) fn once_looked(self, before: Awaits, when: When) -> Awaits {
        let last = when == When::TheLast;
        match (self, before) {
            (Awaits::Camera { or_goes_without: true }, Awaits::Camera { .. }) | (Awaits::Pose, Awaits::Pose) if last => {
                Awaits::Nothing
            }
            _ => self,
        }
    }
}

#[derive(Debug)]
pub(super) struct LastLook {
    fences: Vec<u64>,
    leaves_by: u64,
    done: Option<u64>,
    seen: Vec<(u64, Instant)>,
    known: Known,
    looked: [Option<Instant>; 2],
    awaits: Awaits,
    awaited_a_pose: bool,
    placed: Option<Duration>,
    in_time: Option<bool>,
    last_at_work: Option<Instant>,
    idle: Duration,
}

fn closer(before: Option<Duration>, now: Duration) -> Option<Duration> {
    Some(before.map_or(now, |before| before.mul_f64(1.0 - NEWEST) + now.mul_f64(NEWEST)))
}

impl Known {
    const NEW: Known = Known { left: [None; PARTS], again: None, posed_again: None, margin: FIRST_MARGIN };

    fn learns(&mut self, fences: &[u64], leaves_by: u64, seen: &[(u64, Instant)]) {
        let Some(&(_, left)) = seen.iter().find(|(fence, _)| *fence == leaves_by) else { return };
        for &(fence, at) in seen.iter().filter(|(fence, _)| *fence < leaves_by) {
            let parts = parts_between(fences, fence, leaves_by);
            if let Some(known) = self.left.get_mut(parts) {
                *known = closer(*known, left.saturating_duration_since(at));
            }
        }
    }

    fn placed(&mut self, took: Duration, in_time: Option<bool>) {
        self.again = closer(self.again, took);
        let Some(in_time) = in_time else { return };
        let margin = if in_time { self.margin.saturating_sub(IN_TIME_TAKES) } else { self.margin + LATE_ADDS };
        self.margin = margin.clamp(LEAST_MARGIN, MOST_MARGIN);
    }
}

fn parts_between(fences: &[u64], from: u64, to: u64) -> usize {
    fences.iter().filter(|&&fence| from < fence && fence <= to).count()
}

impl LastLook {
    pub(super) fn before(drawn_by: &[u64], leaves_by: u64, awaits: Awaits) -> LastLook {
        late_pose::ends(None, Duration::ZERO);
        let mut fences: Vec<u64> = drawn_by.iter().copied().filter(|&fence| fence < leaves_by).chain([leaves_by]).collect();
        fences.sort_unstable();
        fences.dedup();
        LastLook {
            fences,
            leaves_by,
            done: None,
            seen: Vec::new(),
            known: *lock(&KNOWN),
            looked: [None; 2],
            awaits,
            awaited_a_pose: awaits == Awaits::Pose,
            placed: None,
            in_time: None,
            last_at_work: None,
            idle: Duration::ZERO,
        }
    }

    pub(super) fn sees(&mut self, done: u64, now: Instant) {
        if let Some(before) = self.done.replace(done) {
            let new = self.fences.iter().filter(|&&fence| before < fence && fence <= done);
            self.seen.extend(new.max().map(|&fence| (fence, now)));
        }
    }

    pub(super) fn wakes_for(&self) -> u64 {
        let done = self.done.unwrap_or(0);
        self.fences.iter().copied().find(|&fence| fence > done).unwrap_or(self.leaves_by)
    }

    pub(super) fn awaits(&mut self, awaits: Awaits) {
        self.awaits = awaits;
        self.awaited_a_pose = awaits == Awaits::Pose;
    }

    fn has_looked(&self) -> bool {
        self.looked[usize::from(self.awaits == Awaits::Pose)].is_some()
    }

    fn to_place_it(&self) -> Duration {
        match self.awaits {
            Awaits::Pose => self.known.posed_again.unwrap_or(FIRST_POSED_AGAIN) + MARGIN_FOR_A_POSE,
            _ => self.known.again.unwrap_or(FIRST_AGAIN) + self.known.margin,
        }
    }

    pub(super) fn at(&self) -> Option<Instant> {
        if self.has_looked() {
            return None;
        }
        let ends = self.ends()?;
        let &(_, at) = self.seen.last()?;
        Some(ends.checked_sub(self.to_place_it()).unwrap_or(at))
    }

    fn ends(&self) -> Option<Instant> {
        let &(fence, at) = self.seen.last()?;
        let left = (*self.known.left.get(parts_between(&self.fences, fence, self.leaves_by))?)?;
        Some(at + left)
    }

    fn is_too_late_for_the_hand(&self, now: Instant) -> bool {
        #[cfg(test)]
        if LAST_LOOK_IS_DUE_FOR_TEST.get().is_some() {
            return false;
        }
        let again = self.known.again.unwrap_or(FIRST_AGAIN);
        self.awaits == Awaits::Hand && self.ends().is_some_and(|ends| now + again > ends)
    }

    fn is_due(&mut self, now: Instant) -> bool {
        let due = self.at().is_some_and(|at| now + SOON >= at);
        #[cfg(test)]
        let due = due || !self.has_looked() && LAST_LOOK_IS_DUE_FOR_TEST.get().is_some();
        let looked = &mut self.looked[usize::from(self.awaits == Awaits::Pose)];
        *looked = looked.or(due.then_some(now));
        due
    }

    pub(super) fn looks(&mut self, now: Instant, reached: bool) -> When {
        self.last_at_work = Some(now);
        if self.is_due(now) {
            if self.is_too_late_for_the_hand(now) { When::AfterTheLast } else { When::TheLast }
        } else if self.has_looked() {
            When::AfterTheLast
        } else if !reached && (self.at().is_some() || self.will_know()) {
            When::BeforeTheLast
        } else {
            When::Now
        }
    }

    fn will_know(&self) -> bool {
        let (next, parts) = (self.wakes_for(), |from| parts_between(&self.fences, from, self.leaves_by));
        !self.has_looked()
            && self.done.is_some()
            && next < self.leaves_by
            && self.known.left.get(parts(next)).is_some_and(Option::is_some)
    }

    pub(super) fn wakes_within(&self, until: Instant) -> u32 {
        let left = self.at().map_or(until, |at| at.min(until)).saturating_duration_since(Instant::now());
        ((left.as_micros() + 500) / 1_000).clamp(1, 60_000) as u32
    }

    fn was_free(&self) -> Option<Instant> {
        self.seen.last().filter(|(fence, _)| *fence == self.leaves_by).map(|&(_, at)| at)
    }

    fn waits_to_learn(&self, images: u64) -> Option<u64> {
        (self.was_free().is_none() && images.is_multiple_of(LEARNS_ONE_IN)).then_some(self.leaves_by)
    }

    pub(super) fn has_yet_to_see(&self) -> Option<u64> {
        self.waits_to_learn(if late_pose::has_one_to_end() { 0 } else { LOOKS[0].load(Relaxed) })
    }

    pub(super) fn goes(&mut self, placed: Option<Duration>, done: u64) -> bool {
        let in_time = done < self.leaves_by;
        (self.placed, self.in_time) = (placed, Some(in_time));
        self.idle = self.last_at_work.filter(|_| !in_time).map_or(Duration::ZERO, |at| at.elapsed());
        in_time
    }

    pub(super) fn is_over(&self) {
        late_pose::ends(self.was_free(), self.idle);
        let mut known = lock(&KNOWN);
        known.learns(&self.fences, self.leaves_by, &self.seen);
        LOOKS[0].fetch_add(1, Relaxed);
        if let Some((_, in_time)) = self.looked[0].zip(self.in_time) {
            LOOKS[1].fetch_add(1, Relaxed);
            LOOKS[2].fetch_add(u64::from(self.placed.is_some()), Relaxed);
            LOOKS[3].fetch_add(u64::from(!in_time), Relaxed);
            if let Some(took) = self.placed {
                known.placed(took, (!self.awaited_a_pose).then_some(in_time));
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn looks_once_more_for_test() {
    lock(&KNOWN).left = [Some(Duration::ZERO); PARTS];
}

pub(super) fn placed_again(took: [Duration; 3]) {
    AGAIN[0].fetch_add(1, Relaxed);
    AGAIN[1..].iter().zip(took).for_each(|(sum, took)| _ = sum.fetch_add(took.as_micros() as u64, Relaxed));
}

pub(super) fn posed_again(took: [Duration; 3], in_time: bool) {
    POSED_AGAIN[0].fetch_add(1, Relaxed);
    POSED_AGAIN[4].fetch_add(u64::from(!in_time), Relaxed);
    POSED_AGAIN[1..].iter().zip(took).for_each(|(sum, took)| _ = sum.fetch_add(took.as_micros() as u64, Relaxed));
    let mut known = lock(&KNOWN);
    known.posed_again = closer(known.posed_again, took.iter().sum());
}

fn posed(all: [u64; 5]) -> String {
    let [images, took @ .., late] = all;
    if images == 0 {
        return String::new();
    }
    let [found, written, went] = took.map(|us| us as f64 / images as f64 / 1e3);
    format!(
        "; {images} had only the player's body placed again, in {:.2} ms each: {found:.2} to find it, {written:.2} to write its \
         lists, {went:.2} until they left, {late} of them once the card was free",
        found + written + went
    )
}

fn again(all: [u64; 4]) -> String {
    let [images, took @ ..] = all;
    if images == 0 {
        return String::new();
    }
    let [found, written, went] = took.map(|us| us as f64 / images as f64 / 1e3);
    format!(
        "; {images} placed a second time in {:.1} ms each: {found:.1} to find what moves, {written:.1} to write its lists, {went:.1} \
         until they left",
        found + written + went
    )
}

pub(super) fn taken() -> String {
    let again = again(AGAIN.each_ref().map(|sum| sum.swap(0, Relaxed))) + &posed(POSED_AGAIN.each_ref().map(|sum| sum.swap(0, Relaxed)));
    let [images, looked, placed, late] = LOOKS.each_ref().map(|count| count.swap(0, Relaxed));
    if looked == 0 {
        return again;
    }
    let known = *lock(&KNOWN);
    let ms = |time: Duration| time.as_secs_f64() * 1e3;
    format!(
        "{again}; {looked} of {images} looked at once more, {:.1} ms before the card had room for them: {placed} placed again, \
         {late} too late",
        ms(known.again.unwrap_or_default() + known.margin)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(ms: f64) -> Duration {
        Duration::from_secs_f64(ms / 1e3)
    }

    const FOLLOWS: Awaits = Awaits::Camera { or_goes_without: false };

    fn look(known: Known, fences: &[u64], leaves_by: u64) -> LastLook {
        LastLook { known, ..LastLook::before(fences, leaves_by, FOLLOWS) }
    }

    #[test]
    fn it_wakes_for_each_part_until_the_one_it_leaves_with() {
        let start = Instant::now();
        let mut look = look(Known::NEW, &[10, 20, 20, 30, 40, 50], 40);
        assert_eq!(look.wakes_for(), 10);
        look.sees(20, start);
        assert_eq!((look.wakes_for(), look.seen.len()), (30, 0), "when they were done is not known");
        look.sees(40, start + ms(4.0));
        assert_eq!((look.wakes_for(), &look.seen[..]), (40, &[(40, start + ms(4.0))][..]));
    }

    #[test]
    fn the_last_look_comes_the_time_to_place_the_image_before_it_leaves() {
        let start = Instant::now();
        let mut known = Known::NEW;
        let fences = [10, 20, 30, 40];
        known.learns(&fences, 40, &[(10, start), (20, start + ms(6.0)), (30, start + ms(9.0)), (40, start + ms(14.0))]);
        assert_eq!(known.left[..5], [None, Some(ms(5.0)), Some(ms(8.0)), Some(ms(14.0)), None]);
        known.learns(&fences, 40, &[(30, start), (40, start + ms(9.0))]);
        assert_eq!(known.left[1], Some(ms(6.0)));
        (0..60).for_each(|_| known.placed(ms(2.0), Some(true)));
        assert_eq!(known.margin, LEAST_MARGIN);
        known.margin = ms(1.0);
        let mut last = look(known, &fences, 40);
        assert_eq!(last.at(), None, "no part has been seen to end");
        last.sees(10, start);
        assert_eq!(last.at(), None);
        last.sees(20, start + ms(3.0));
        let at = last.at().expect("it is known");
        assert!((at - start).abs_diff(ms(8.0)) < ms(0.01), "{:?}", at - start);
        assert!(!last.is_due(start + ms(7.4)), "half a ms is too soon");
        last.sees(30, start + ms(4.0));
        let at = last.at().expect("it is known");
        assert!((at - start).abs_diff(ms(7.0)) < ms(0.01), "each part says it better: {:?}", at - start);
        assert!(last.is_due(start + ms(7.0)));
        assert_eq!((last.at(), last.is_due(start + ms(8.0)), last.looked), (None, false, [Some(start + ms(7.0)), None]), "it looks once");
    }

    #[test]
    fn what_may_still_come_is_waited_for_until_the_last_look_and_no_longer() {
        let start = Instant::now();
        let mut known = Known::NEW;
        let fences = [10, 20, 30, 40];
        let mut unknown = look(known, &fences, 40);
        unknown.sees(10, start);
        assert_eq!(unknown.looks(start, false), When::Now, "how long the card takes has not been learnt");
        known.learns(&fences, 40, &[(10, start), (20, start + ms(6.0)), (30, start + ms(9.0)), (40, start + ms(14.0))]);
        let mut last = look(known, &fences, 40);
        assert_eq!(last.looks(start, false), When::Now, "nothing is known of the card");
        last.sees(10, start);
        assert_eq!(last.looks(start, false), When::BeforeTheLast, "the end of the next part will tell");
        last.sees(20, start + ms(3.0));
        assert_eq!(last.looks(start + ms(3.0), false), When::BeforeTheLast);
        assert_eq!(last.looks(start + ms(3.5), true), When::Now, "the card is done sooner than thought");
        let at = last.at().expect("it is known");
        assert_eq!([last.looks(at, false), last.looks(at, false)], [When::TheLast, When::AfterTheLast]);
        let mut late = look(known, &fences, 40);
        late.sees(30, start);
        assert_eq!(late.looks(start, false), When::Now, "no part is left to tell when it ends");
    }

    #[test]
    fn an_image_that_leaves_after_what_a_generator_adds_looks_once_more_before_that_ends() {
        let start = Instant::now();
        let (parts, mut known) = ([10, 20, 30], Known::NEW);
        let first = look(known, &parts, 31);
        assert_eq!(first.fences, [10, 20, 30, 31]);
        known.learns(&first.fences, 31, &[(10, start), (20, start + ms(6.0)), (30, start + ms(8.0)), (31, start + ms(11.0))]);
        let mut last = look(known, &parts, 31);
        last.sees(10, start);
        last.sees(20, start + ms(1.0));
        assert_eq!(last.wakes_for(), 30);
        let at = last.at().expect("it is known");
        assert!((at - start).abs_diff(ms(2.8)) < ms(0.01), "5 ms after the part, less the time to place it: {:?}", at - start);
        assert!(last.is_due(at));
        last.sees(30, start + ms(3.0));
        assert_eq!([last.waits_to_learn(8), last.waits_to_learn(9)], [Some(31), None], "one image in eight says when it ended");
        last.sees(31, start + ms(7.0));
        assert_eq!(last.waits_to_learn(8), None);
        known.learns(&last.fences, 31, &last.seen);
        assert_eq!(known.left[1], Some(ms(3.25)));
    }

    #[test]
    fn a_look_that_came_too_late_makes_the_next_one_come_sooner() {
        let mut known = Known::NEW;
        known.placed(ms(2.0), Some(false));
        assert_eq!((known.again, known.margin), (Some(ms(2.0)), FIRST_MARGIN + LATE_ADDS));
        (0..20).for_each(|_| known.placed(ms(4.0), Some(false)));
        assert_eq!(known.margin, MOST_MARGIN);
        assert!(known.again.is_some_and(|again| again > ms(3.9)));
        known.placed(ms(4.0), Some(true));
        assert_eq!(known.margin, MOST_MARGIN - IN_TIME_TAKES);
        known.placed(ms(4.0), None);
        assert_eq!(known.margin, MOST_MARGIN - IN_TIME_TAKES, "an image that waited for a pose says nothing of it");
    }

    #[test]
    fn the_time_to_place_an_image_a_second_time_is_told_by_what_it_goes_to() {
        assert_eq!(again([0; 4]), "");
        let told = "; 4 placed a second time in 5.0 ms each: 2.5 to find what moves, 1.5 to write its lists, 1.0 until they left";
        assert_eq!(again([4, 10_000, 6_000, 4_000]), told);
    }

    #[test]
    fn a_pose_is_waited_for_until_much_closer_to_the_end_than_a_camera() {
        let (start, fences) = (Instant::now(), [10, 20, 30]);
        let mut known = Known::NEW;
        known.learns(&fences, 30, &[(10, start), (20, start + ms(4.0)), (30, start + ms(14.0))]);
        let mut last = look(known, &fences, 30);
        last.sees(10, start);
        last.sees(20, start + ms(4.0));
        let camera = last.at().expect("it is known");
        assert_eq!(last.looks(camera, false), When::TheLast);
        assert_eq!(last.looks(camera, false), When::AfterTheLast, "a camera may still come until the card is free");
        last.awaits(Awaits::Pose);
        let pose = last.at().expect("the pose has a last look of its own");
        assert_eq!(start + ms(14.0) - pose, FIRST_POSED_AGAIN + MARGIN_FOR_A_POSE);
        assert_eq!(last.looks(camera, false), When::BeforeTheLast);
        assert_eq!([last.looks(pose, false), last.looks(pose, false)], [When::TheLast, When::AfterTheLast]);
    }

    #[test]
    fn the_hand_is_not_looked_at_once_too_little_time_is_left_to_place_the_image_again() {
        let (start, fences) = (Instant::now(), [10, 20, 30]);
        let mut known = Known::NEW;
        known.learns(&fences, 30, &[(10, start), (20, start + ms(4.0)), (30, start + ms(14.0))]);
        let after_a_pose = |came: f64, awaits| {
            let mut last = look(known, &fences, 30);
            last.sees(10, start);
            last.sees(20, start + ms(4.0));
            last.awaits(Awaits::Pose);
            assert_eq!(last.looks(start + ms(came), false), When::BeforeTheLast);
            last.awaits(awaits);
            last.looks(start + ms(came), false)
        };
        assert_eq!(after_a_pose(9.0, Awaits::Hand), When::BeforeTheLast);
        assert_eq!(after_a_pose(11.0, Awaits::Hand), When::TheLast, "3 ms are left, and it takes 2.5");
        assert_eq!(after_a_pose(12.0, Awaits::Hand), When::AfterTheLast, "2 ms are left");
        assert_eq!(after_a_pose(12.0, Awaits::Camera { or_goes_without: true }), When::TheLast);
    }

    #[test]
    fn who_leaves_at_a_last_look_is_who_has_waited_until_it() {
        let [may_go, stays] = [true, false].map(|or_goes_without| Awaits::Camera { or_goes_without });
        for when in [When::Now, When::BeforeTheLast, When::AfterTheLast] {
            assert_eq!([may_go, stays, Awaits::Pose].map(|awaits| awaits.once_looked(awaits, when)), [may_go, stays, Awaits::Pose]);
        }
        let at_the_last = |awaits: Awaits, before| awaits.once_looked(before, When::TheLast);
        assert_eq!([may_go, Awaits::Pose].map(|awaits| at_the_last(awaits, awaits)), [Awaits::Nothing; 2]);
        assert_eq!(at_the_last(stays, stays), stays, "nothing foresees the camera: it is waited for");
        assert_eq!(at_the_last(Awaits::Pose, may_go), Awaits::Pose, "its camera has just come: its pose has time left");
    }

    #[test]
    fn the_time_to_pose_a_body_again_is_told() {
        assert_eq!(posed([0; 5]), "");
        let told = "; 4 had only the player's body placed again, in 0.80 ms each: 0.35 to find it, 0.15 to write its lists, 0.30 until \
                    they left, 1 of them once the card was free";
        assert_eq!(posed([4, 1_400, 600, 1_200, 1]), told);
    }

    #[test]
    fn an_image_whose_end_was_not_seen_teaches_nothing() {
        let start = Instant::now();
        let mut known = Known::NEW;
        known.learns(&[10, 20, 30], 30, &[(10, start), (20, start + ms(3.0))]);
        assert!(known.left.iter().all(Option::is_none));
    }
}
