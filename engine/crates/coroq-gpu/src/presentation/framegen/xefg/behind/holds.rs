// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::presentation::framegen::xefg_mfg::MOST_GENERATED;

const PICTURES: usize = MOST_GENERATED as usize + 1;
const MOST_REFRESHES: i64 = 4;
const KNOWN: usize = 64;
const ODD_ONES: u32 = 32;
const LATE: i64 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Holds([u8; PICTURES]);

impl Holds {
    pub(super) fn of(self, nth: u32) -> u32 {
        self.0.get(nth as usize).copied().unwrap_or(1).into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Screen {
    pub(super) refresh: Duration,
    pub(super) took: Instant,
    pub(super) shows: Option<(u32, Instant)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Planned {
    pub(super) holds: Holds,
    pub(super) own: Instant,
    pub(super) late: bool,
}

#[derive(Default)]
pub(super) struct Rate {
    last: Option<(u32, Instant)>,
    odd: u32,
    varies: bool,
    refreshes: u32,
    over: Duration,
}

impl Rate {
    pub(super) fn seen(&mut self, count: u32, at: Instant, refresh: Duration) {
        let Some((before, since)) = self.last.replace((count, at)) else { return };
        let (refreshes, over) = (count.wrapping_sub(before), at.saturating_duration_since(since));
        if refreshes == 0 || over > Duration::from_secs(1) {
            return;
        }
        (self.refreshes, self.over) = (self.refreshes + refreshes, self.over + over);
        let odd = (over / refreshes).abs_diff(refresh) > refresh / 20;
        self.odd = if odd { (self.odd + 2).min(ODD_ONES * 2) } else { self.odd.saturating_sub(1) };
        self.varies = if self.varies { self.odd > 0 } else { self.odd >= ODD_ONES };
    }

    pub(super) fn varies(&self) -> bool {
        self.varies
    }

    pub(super) fn words(&mut self, refresh: Option<Duration>) -> String {
        let hz = |of: Duration| 1.0 / of.as_secs_f64().max(1e-6);
        let (refreshes, over) = (std::mem::take(&mut self.refreshes), std::mem::take(&mut self.over));
        let known = refresh.map_or_else(|| "a screen nobody knows".to_owned(), |refresh| format!("a screen of {:.2} Hz", hz(refresh)));
        if refreshes == 0 {
            return known;
        }
        format!("{known}, {:.2} seen{}", hz(over / refreshes), if self.varies { ", which varies" } else { "" })
    }
}

#[derive(Default)]
pub(super) struct Planner {
    queued: VecDeque<(u32, u8)>,
    free: Option<Instant>,
}

fn since(at: Instant, zero: Instant) -> f64 {
    match at.checked_duration_since(zero) {
        Some(after) => after.as_secs_f64(),
        None => -(zero - at).as_secs_f64(),
    }
}

impl Planner {
    pub(super) fn given(&mut self, count: u32, refreshes: u32) {
        if self.queued.len() >= KNOWN {
            self.queued.pop_front();
        }
        self.queued.push_back((count, refreshes.min(MOST_REFRESHES as u32) as u8));
    }

    pub(super) fn plans(&mut self, screen: &Screen, ready: Instant, interval: Duration, last: u32) -> Planned {
        let refresh = screen.refresh.as_secs_f64();
        let refreshes = |at: Instant| since(at, screen.took) / refresh;
        let after = |refreshes: i64| {
            let time = screen.refresh.mul_f64(refreshes.unsigned_abs() as f64);
            if refreshes < 0 { screen.took.checked_sub(time).unwrap_or(screen.took) } else { screen.took + time }
        };
        if let Some((count, at)) = screen.shows {
            self.queued.retain(|(of, _)| of.wrapping_sub(count) as i32 >= 0);
            let waits: i64 = self.queued.iter().map(|&(_, holds)| i64::from(holds)).sum();
            self.free = Some(after(refreshes(at).round() as i64 + waits));
        }
        let step = interval / (last + 1);
        let least = i64::from(screen.refresh.mul_f64(1.01) <= step);
        let own_least = i64::from(screen.refresh <= interval);
        let first = refreshes(ready).ceil() as i64;
        let mut at = self.free.map_or(first, |free| first.max(refreshes(free).round() as i64));
        let late = at > first;
        let tight = (interval.as_secs_f64() / refresh) < (i64::from(last + 1) * least + 1) as f64;
        let least = if tight && at - first >= LATE { 0 } else { least };
        let mut holds = [0; PICTURES];
        for nth in 0..last {
            let next = refreshes(ready + step * (nth + 1)).ceil() as i64;
            let held = (next - at).clamp(least, MOST_REFRESHES);
            holds[nth as usize] = held as u8;
            at += held;
        }
        holds[last as usize] = own_least as u8;
        self.free = Some(after(at + own_least));
        Planned { holds: Holds(holds), own: after(at), late }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ_144: Duration = Duration::from_nanos(6_944_444);

    struct Shown {
        at: Vec<Vec<Option<i64>>>,
        ready: Vec<f64>,
    }

    fn noise(state: &mut u64) -> f64 {
        *state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((*state >> 33) as f64 / f64::from(u32::MAX >> 1) - 0.5) * 2.0
    }

    fn plays(refresh: Duration, interval: Duration, last: u32, jitter: Duration, seen: bool, stall: Option<(usize, Duration)>) -> Shown {
        let (start, lag) = (Instant::now(), Duration::from_millis(27));
        let (mut planner, mut random) = (Planner::default(), 7u64);
        let mut queue: VecDeque<(u32, u8, f64)> = VecDeque::new();
        let mut at: Vec<Vec<Option<i64>>> = Vec::new();
        let (mut on, mut held, mut blank, mut count) = ((0u32, start), 0i64, 0i64, 0u32);
        let (mut ready_at, mut made) = (Vec::new(), 0.0f64);
        let refreshes = |at: Instant| since(at, start) / refresh.as_secs_f64();
        for series in 0..600usize {
            let late = stall.filter(|(of, _)| series == *of).map_or(Duration::ZERO, |(_, late)| late);
            let asked = start + interval * series as u32 + jitter.mul_f64(noise(&mut random).abs());
            let shows = |queue: &mut VecDeque<(u32, u8, f64)>, until: f64, at: &mut Vec<Vec<Option<i64>>>, on: &mut (u32, Instant), held: &mut i64, blank: &mut i64| {
                while (*blank as f64) < until {
                    let mut next = None;
                    while let Some(&(_, holds, ready)) = queue.front() {
                        let there = ready <= *blank as f64;
                        let may = next.is_none() && (*held <= 0 || holds == 0);
                        let instead = next.is_some_and(|(_, holds): (u32, u8)| holds == 0);
                        if !there || !(may || instead) {
                            break;
                        }
                        next = queue.pop_front().map(|(count, holds, _)| (count, holds));
                    }
                    if let Some((count, holds)) = next {
                        (*on, *held) = ((count, start + refresh.mul_f64(*blank as f64)), i64::from(holds));
                        at[count as usize / (last as usize + 1)][count as usize % (last as usize + 1)] = Some(*blank);
                    }
                    (*held, *blank) = (*held - 1, *blank + 1);
                }
            };
            shows(&mut queue, refreshes(asked), &mut at, &mut on, &mut held, &mut blank);
            let took = start + refresh.mul_f64((blank - 1).max(0) as f64);
            let screen = Screen { refresh, took, shows: (seen && blank > 0 && series > 0).then_some(on) };
            let planned = planner.plans(&screen, asked + lag, interval, last);
            made = made.max(refreshes(asked + lag + late + jitter.mul_f64(noise(&mut random).abs())));
            ready_at.push(refreshes(asked + lag));
            at.push(vec![None; last as usize + 1]);
            for nth in 0..=last {
                planner.given(count, planned.holds.of(nth));
                queue.push_back((count, planned.holds.of(nth) as u8, made + 0.05 * f64::from(nth)));
                count += 1;
            }
        }
        Shown { at, ready: ready_at }
    }

    fn mean(of: impl Iterator<Item = f64>) -> f64 {
        let all: Vec<f64> = of.collect();
        all.iter().sum::<f64>() / all.len() as f64
    }

    fn worst_gap(shown: &Shown, over: std::ops::Range<usize>) -> f64 {
        let flat = |series: usize| shown.at[series].iter().map(|at| at.expect("shown") as f64).collect::<Vec<_>>();
        let many = shown.at[0].len();
        let gaps: Vec<f64> = (0..many)
            .map(|nth| {
                mean(over.clone().map(|series| {
                    let (own, next) = (flat(series), flat(series + 1));
                    own.get(nth + 1).copied().unwrap_or(next[0]) - own[nth]
                }))
            })
            .collect();
        let even = gaps.iter().sum::<f64>() / many as f64;
        gaps.iter().map(|gap| (gap / even - 1.0).abs()).fold(0.0, f64::max)
    }

    #[test]
    fn every_picture_is_shown_and_they_stand_evenly() {
        for (interval, last) in [(28.3, 2), (24.9, 2), (22.0, 2), (31.0, 3), (35.0, 3), (40.0, 2)] {
            for seen in [true, false] {
                let shown = plays(HZ_144, Duration::from_secs_f64(interval / 1e3), last, Duration::from_micros(1_500), seen, None);
                let there = shown.at.iter().take(590).flatten().filter(|at| at.is_some()).count();
                assert_eq!(there, 590 * (last as usize + 1), "{interval} ms, {last}, {seen}");
                let off = worst_gap(&shown, 20..580);
                assert!(off < 0.08, "{interval} ms, {last}, {seen}: gaps off by {off:.3}");
                let own = mean((20..580).map(|series| shown.at[series][last as usize].expect("shown") as f64 - shown.ready[series]));
                let ideal = f64::from(last) / f64::from(last + 1) * interval / 6.944 + 0.5;
                assert!((own - ideal).abs() < if seen { 0.6 } else { 0.8 }, "{interval} ms, {last}, {seen}: its own picture {own:.2} refreshes later, {ideal:.2} wanted");
            }
        }
    }

    #[test]
    fn a_late_series_is_soon_back_in_time() {
        for last in [2, 3] {
            let shown = plays(HZ_144, Duration::from_micros(28_300), last, Duration::ZERO, true, Some((100, Duration::from_millis(60))));
            let lag = |series: usize| shown.at[series][last as usize].expect("the title's own are all shown") as f64 - shown.ready[series];
            assert!(lag(100) > 9.0 && (112..590).all(|series| lag(series) < 5.0), "{last}: {:?}", (98..114).map(lag).collect::<Vec<_>>());
            let lost = shown.at.iter().take(590).flatten().filter(|at| at.is_none()).count();
            assert!(lost <= 16, "{last}: {lost} pictures left out to be back in time");
        }
    }

    #[test]
    fn a_screen_too_slow_for_all_of_them_shows_the_title_s_own() {
        let refresh = Duration::from_nanos(16_666_667);
        let shown = plays(refresh, Duration::from_millis(25), 2, Duration::from_micros(800), true, None);
        let of = |nth: usize| shown.at.iter().take(590).filter(|series| series[nth].is_some()).count();
        assert_eq!(of(2), 590, "the title's own pictures are all shown");
        assert!(of(0) + of(1) < 590, "the screen cannot show the others all");
        let lag = mean((20..580).map(|series| shown.at[series][2].expect("shown") as f64 - shown.ready[series]));
        assert!(lag < 2.2, "nothing piles up behind the screen: {lag:.2} refreshes");
    }

    #[test]
    fn a_screen_whose_rate_varies_is_told_from_one_that_keeps_it() {
        let (mut rate, mut at, mut count) = (Rate::default(), Instant::now(), 0);
        let mut goes = |rate: &mut Rate, refreshes: u32, each: f64, times: usize| {
            for time in 0..times {
                (count, at) = (count + refreshes, at + Duration::from_secs_f64(each * f64::from(refreshes) / 1e3));
                rate.seen(count, at + Duration::from_micros(time as u64 % 2 * 40), HZ_144);
            }
            rate.varies()
        };
        assert!(!goes(&mut rate, 4, 6.944, 400), "a screen of 144 Hz");
        assert!(!goes(&mut rate, 3, 9.4, 10) && !goes(&mut rate, 4, 6.944, 40), "a hitch of the statistics");
        assert!(goes(&mut rate, 3, 9.4, 30), "pictures 9.4 ms apart");
        assert!(rate.words(Some(HZ_144)).contains("a screen of 144.00 Hz") && !goes(&mut rate, 4, 6.944, 80), "it keeps its rate again");
        assert_eq!(rate.words(None).split(',').next(), Some("a screen nobody knows"));
    }

    #[test]
    fn a_very_fast_screen_holds_a_picture_for_four_refreshes_at_most() {
        let (mut planner, now) = (Planner::default(), Instant::now());
        let screen = Screen { refresh: Duration::from_millis(2), took: now, shows: None };
        let planned = planner.plans(&screen, now + Duration::from_millis(5), Duration::from_millis(33), 2);
        assert_eq!([0, 1, 2].map(|nth| planned.holds.of(nth)), [4, 4, 1]);
        assert!(!planned.late);
    }
}
