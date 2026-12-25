// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{D3D12_QUERY_TYPE_TIMESTAMP, ID3D12GraphicsCommandList};

use super::choice::{Choice, Way};
use crate::diag::card_time::{QueryHeap, stamps};

const PAIRS: u32 = 256;
pub(super) const READ_AFTER: u64 = 8;
pub(super) const GONE_AFTER: u64 = 240;

#[derive(Clone, Copy)]
pub(crate) struct Tick(u32);

struct Taken {
    at: u32,
    before: [u64; 2],
    frame: u64,
    phase: &'static str,
    way: Way,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Took {
    pub(crate) ms: f64,
    pub(crate) frames: u32,
    pub(super) last: Option<u64>,
}

impl Took {
    pub(super) fn add(&mut self, frame: u64, ms: f64) {
        self.ms += ms;
        self.frames += u32::from(self.last.replace(frame) != Some(frame));
    }

    pub(crate) fn each(&self) -> f64 {
        self.ms / f64::from(self.frames.max(1))
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Times {
    pub(crate) phase: &'static str,
    pub(crate) as_the_title: Took,
    pub(crate) twice: Took,
}

struct Held {
    free: Vec<u32>,
    taken: Vec<Taken>,
    times: Vec<Times>,
    choices: Vec<(&'static str, Choice)>,
}

impl Held {
    fn new() -> Held {
        Held { free: (0..PAIRS).rev().collect(), taken: Vec::new(), times: Vec::new(), choices: Vec::new() }
    }

    fn take(&mut self, frame: u64, (phase, way): (&'static str, Way), pair: impl Fn(u32) -> [u64; 2]) -> Option<Tick> {
        let at = self.free.pop()?;
        self.taken.push(Taken { at, before: pair(at), frame, phase, way });
        Some(Tick(at))
    }

    fn choice(&mut self, phase: &'static str) -> &mut Choice {
        let known = self.choices.iter().position(|(of, _)| *of == phase).unwrap_or_else(|| {
            self.choices.push((phase, Choice::default()));
            self.choices.len() - 1
        });
        &mut self.choices[known].1
    }

    fn read(&mut self, now: u64, each_ms: f64, pair: impl Fn(u32) -> [u64; 2]) -> usize {
        let Held { free, taken, times, choices } = self;
        let mut read = 0;
        taken.retain(|of| {
            let [from, to] = pair(of.at);
            let written = from != of.before[0] && to != of.before[1] && of.frame + READ_AFTER <= now;
            if written {
                read += 1;
                let known = times.iter().position(|times| times.phase == of.phase).unwrap_or_else(|| {
                    times.push(Times { phase: of.phase, as_the_title: Took::default(), twice: Took::default() });
                    times.len() - 1
                });
                let took = if of.way.twice { &mut times[known].twice } else { &mut times[known].as_the_title };
                let ms = to.saturating_sub(from) as f64 * each_ms;
                took.add(of.frame, ms);
                if let Some(turn) = of.way.turn
                    && let Some((_, choice)) = choices.iter_mut().find(|(phase, _)| *phase == of.phase)
                {
                    choice.took(turn, of.frame, ms);
                }
            }
            let kept = !written && of.frame + GONE_AFTER > now;
            if !kept {
                free.push(of.at);
            }
            kept
        });
        read
    }
}

struct Clock {
    stamps: QueryHeap,
    each_ms: f64,
    held: Mutex<Held>,
}

unsafe impl Send for Clock {}
unsafe impl Sync for Clock {}

impl Clock {
    fn new() -> Option<Clock> {
        let (_, hz) = crate::host::host()?.queue_clock(0)?;
        Some(Clock { stamps: stamps(2 * PAIRS)?, each_ms: 1e3 / hz as f64, held: Mutex::new(Held::new()) })
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.read(crate::submission::frame::current(), self.each_ms, |at| self.pair(at));
        held
    }

    fn pair(&self, at: u32) -> [u64; 2] {
        [0, 1].map(|n| unsafe { self.stamps.at.add(2 * at as usize + n).read_volatile() })
    }
}

fn clock() -> Option<&'static Clock> {
    static CLOCK: OnceLock<Option<Clock>> = OnceLock::new();
    CLOCK.get_or_init(Clock::new).as_ref()
}

pub(crate) fn way(phase: &'static str, twins: impl Fn() -> usize) -> Option<Way> {
    static SINCE: LazyLock<Instant> = LazyLock::new(Instant::now);
    clock()?.held().choice(phase).way(crate::submission::frame::current(), SINCE.elapsed(), twins)
}

pub(crate) fn chosen() -> Vec<(&'static str, bool)> {
    clock().map_or_else(Vec::new, |clock| clock.held().choices.iter().map(|(phase, choice)| (*phase, choice.twice)).collect())
}

pub(crate) fn tick(phase: &'static str, way: Way) -> Option<Tick> {
    let clock = clock()?;
    clock.held().take(crate::submission::frame::current(), (phase, way), |at| clock.pair(at))
}

pub(crate) fn times() -> Vec<Times> {
    clock().map_or_else(Vec::new, |clock| std::mem::take(&mut clock.held().times))
}

impl Tick {
    pub(super) fn begun(self, l: &ID3D12GraphicsCommandList) {
        if let Some(Clock { stamps, .. }) = clock() {
            unsafe { l.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * self.0) };
        }
    }

    pub(super) fn ended(self, l: &ID3D12GraphicsCommandList) {
        let Some(Clock { stamps, .. }) = clock() else { return };
        let (first, at) = (2 * self.0, 16 * u64::from(self.0));
        unsafe {
            l.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, first + 1);
            l.ResolveQueryData(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, first, 2, &stamps.back, at);
        }
    }
}

#[cfg(test)]
pub(super) fn all_read() -> Vec<Times> {
    let clock = clock().expect("a clock");
    let mut held = clock.held.lock().expect("the pairs");
    held.read(u64::MAX, clock.each_ms, |at| clock.pair(at));
    std::mem::take(&mut held.times)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const TREES: &str = "trees";
    const GRASS: &str = "grass";

    #[test]
    fn each_way_of_a_phase_has_the_time_of_its_own_frames() {
        let card: Vec<Cell<[u64; 2]>> = (0..PAIRS).map(|_| Cell::new([7, 7])).collect();
        let pair = |at: u32| card[at as usize].get();
        let mut held = Held::new();
        let taken = |held: &mut Held, frame, (phase, twice), took: Option<u64>| {
            let Tick(at) = held.take(frame, (phase, Way::always(twice)), pair).expect("a pair");
            if let Some(took) = took {
                card[at as usize].set([1000 * frame, 1000 * frame + took]);
            }
        };
        taken(&mut held, 1, (TREES, false), Some(200));
        taken(&mut held, 1, (TREES, false), Some(100));
        taken(&mut held, 2, (TREES, false), Some(500));
        taken(&mut held, 2, (GRASS, true), Some(50));
        taken(&mut held, 3, (TREES, true), Some(150));
        taken(&mut held, 3, (TREES, true), None);
        held.read(READ_AFTER, 0.01, pair);
        assert!(held.times.is_empty() && held.taken.len() == 6, "the card may still be at it");
        held.read(3 + READ_AFTER, 0.01, pair);
        let took = |ms, frames, last| Took { ms, frames, last };
        let trees = Times { phase: TREES, as_the_title: took(8.0, 2, Some(2)), twice: took(1.5, 1, Some(3)) };
        let grass = Times { phase: GRASS, as_the_title: Took::default(), twice: took(0.5, 1, Some(2)) };
        assert_eq!(held.times, [trees, grass]);
        assert_eq!((held.times[0].as_the_title.each(), Took::default().each()), (4.0, 0.0));
        assert_eq!((held.taken.len(), held.free.len()), (1, PAIRS as usize - 1));
        held.read(3 + GONE_AFTER, 0.01, pair);
        assert_eq!((held.taken.len(), held.free.len()), (0, PAIRS as usize), "a list that was never sent");
    }

    #[test]
    fn no_pair_is_given_twice() {
        let mut held = Held::new();
        let mut take = || held.take(1, (TREES, Way::always(true)), |_| [0; 2]).map(|Tick(at)| at);
        let mut given: Vec<u32> = (0..PAIRS).map(|_| take().expect("a pair")).collect();
        assert!(take().is_none());
        given.sort_unstable();
        given.dedup();
        assert_eq!(given.len(), PAIRS as usize);
    }

    #[test]
    fn the_times_of_a_trial_go_to_the_choice_of_their_phase() {
        let mut held = Held::new();
        let trial = held.choice(GRASS).way(20, std::time::Duration::ZERO, || 1).expect("a trial");
        let Tick(at) = held.take(20, (GRASS, trial), |_| [0; 2]).expect("a pair");
        held.read(20 + READ_AFTER, 0.01, |of| if of == at { [100, 300] } else { [0; 2] });
        assert_eq!(held.times[0].twice.each(), 2.0);
        assert_eq!(held.choice(GRASS).seen(0).each(), 2.0);
        assert_eq!(held.choices.len(), 1);
    }
}
