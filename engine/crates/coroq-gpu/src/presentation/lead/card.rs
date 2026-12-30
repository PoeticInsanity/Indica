// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::camera::{self, Camera};
use super::lately::Lately;
use crate::diag::turns::Turns;
use crate::host::frame_time::Drawn;

const SWITCH: &str = "COROQ_TICK_PACE_CARD";
const KEPT: usize = 16;
const ALIKE_US: i64 = 1_000;
const MOST_ON_THE_WAY: usize = 5;
const SEEN_OF_8: u32 = 6;
const MISSES: usize = 24;
const ENOUGH: usize = 8;
const LATE_ONE_IN: usize = 8;
const FIRST_MARGIN_US: i64 = 2_000;
const MARGINS_US: [i64; 2] = [500, 12_000];
const AGAIN_IS_OVER: i64 = 4;
const COMES_AND_GOES: u32 = 2;
const LEFT_LATELY: usize = 8;
const HELD_UNTIL_US: i64 = 3_000;

static TOLD: Mutex<Told> =
    Mutex::new(Told { sum: Sum::NONE, margin: FIRST_MARGIN_US, held: false, camera: camera::Sum::NONE, cameras: [0; 2] });

struct Told {
    sum: Sum,
    margin: i64,
    held: bool,
    camera: camera::Sum,
    cameras: [i64; 2],
}

#[derive(Clone, Copy, Debug)]
struct Tick {
    began: i64,
    taken: Option<i64>,
    said: Option<i64>,
    chosen: Option<i64>,
    camera: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sum {
    images: i64,
    late: i64,
    late_us: i64,
    off_us: i64,
}

impl Sum {
    const NONE: Sum = Sum { images: 0, late: 0, late_us: 0, off_us: 0 };

    fn add(&mut self, spare: i64, said: i64) {
        self.images += 1;
        self.off_us += (spare - said).abs();
        self.late += i64::from(spare < 0);
        self.late_us += (-spare).max(0);
    }

    fn and(&mut self, other: Sum) {
        self.images += other.images;
        self.off_us += other.off_us;
        self.late += other.late;
        self.late_us += other.late_us;
    }

    fn said(&self, margin: i64) -> Option<String> {
        let ms = |us: i64, of: i64| us as f64 / 1e3 / of.max(1) as f64;
        (self.images > 0).then(|| {
            format!(
                "over {} images the list that came last was {:.2} ms from where it was said, {} came late by {:.2} ms; it is \
                 now said {:.1} ms before the card asks for it",
                self.images,
                ms(self.off_us, self.images),
                self.late,
                ms(self.late_us, self.late),
                ms(margin, 1),
            )
        })
    }
}

#[derive(Debug)]
pub(super) struct Card {
    ticks: VecDeque<Tick>,
    drawn: Option<Drawn>,
    works: Lately,
    leads: Lately,
    updates: Lately,
    betweens: [Lately; 2],
    any_between: Lately,
    agains: u8,
    misses: VecDeque<i64>,
    margin: i64,
    seen: u8,
    fresh: u32,
    held: bool,
    alone_since: Option<i64>,
    left_before: Option<i64>,
    sum: Sum,
    camera: Camera,
}

impl Card {
    pub(super) const fn new() -> Self {
        Self {
            ticks: VecDeque::new(),
            drawn: None,
            works: Lately::new(),
            leads: Lately::new(),
            updates: Lately::new(),
            betweens: [const { Lately::new() }; 2],
            any_between: Lately::new(),
            agains: 0,
            misses: VecDeque::new(),
            margin: FIRST_MARGIN_US,
            seen: 0,
            fresh: 0,
            held: false,
            alone_since: None,
            left_before: None,
            sum: Sum::NONE,
            camera: Camera::new(),
        }
    }

    pub(super) fn takes_over(&mut self, on: bool) -> bool {
        let takes_over = on && self.knows();
        self.held |= takes_over;
        takes_over
    }

    fn knows(&self) -> bool {
        self.drawn.is_some_and(|image| self.place(image.began).is_some())
    }

    pub(super) fn margin(&self) -> i64 {
        self.margin
    }

    pub(super) fn tells(&mut self) {
        let sum = std::mem::replace(&mut self.sum, Sum::NONE);
        let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
        told.sum.and(sum);
        told.margin = self.margin;
        told.camera.and(self.camera.takes_its_sum());
        told.cameras = self.camera.margins();
        told.held |= std::mem::take(&mut self.held);
    }

    fn place(&self, began: i64) -> Option<usize> {
        self.ticks.iter().rposition(|tick| (tick.began - began).abs() <= ALIKE_US)
    }

    pub(super) fn drawn(&mut self, image: Drawn) {
        let Some(at) = self.place(image.began) else { return };
        let tick = self.ticks[at];
        let Some(taken) = tick.taken else { return };
        let (lead, held) = (image.free() - image.spare - taken, held(&image));
        self.works.add(image.work);
        self.leads.add(self.leads.mean().filter(|_| held).map_or(lead, |known| lead.min(known)));
        self.betweens[again(&image)].add(image.between);
        self.any_between.add(image.between);
        self.agains = self.agains << 1 | again(&image) as u8;
        self.drawn = Some(image);
        self.fresh += 1;
        if let Some(said) = tick.said {
            self.missed(image.spare, said, held);
        }
        let next = self.ticks.get(at + 1);
        if let Some((chosen, said)) = next.and_then(|next| next.chosen.zip(next.camera)) {
            self.camera.was(image.ended - chosen, said);
        }
    }

    pub(super) fn follows_the_camera(&mut self, most: i64, again: i64) {
        self.camera.follows(most, again);
    }

    pub(super) fn has_the_next_camera_in_time(&self) -> bool {
        self.camera.is_followed() && self.ticks.back().is_some_and(|tick| tick.camera.is_some_and(|ahead| ahead >= 0))
    }

    pub(super) fn sooner_for_the_camera(&self) -> i64 {
        self.camera.sooner()
    }

    pub(super) fn chose(&mut self, at: i64) {
        let tick = self.ticks.iter_mut().rfind(|tick| tick.began <= at);
        if let Some(tick) = tick.filter(|tick| tick.chosen.is_none()) {
            tick.chosen = Some(at);
            self.camera.chosen(at - tick.began);
        }
    }

    fn missed(&mut self, spare: i64, said: i64, held: bool) {
        self.sum.add(spare, said);
        if self.misses.len() == MISSES {
            self.misses.pop_front();
        }
        self.misses.push_back(if held { (spare - said).max(0) } else { spare - said });
        if self.misses.len() >= ENOUGH {
            let mut misses: Vec<i64> = self.misses.iter().copied().collect();
            misses.sort_unstable();
            self.margin = (-misses[misses.len() / LATE_ONE_IN]).clamp(MARGINS_US[0], MARGINS_US[1]);
        }
    }

    pub(super) fn taken(&mut self, at: i64, stood: i64) {
        if let Some(tick) = self.ticks.back_mut().filter(|tick| tick.taken.is_none()) {
            tick.taken = Some(at);
            self.updates.add(at - stood - tick.began);
        }
    }

    fn between(&self) -> Option<i64> {
        let changes = (self.agains ^ self.agains >> 1) & (u8::MAX >> 1);
        if changes.count_ones() >= COMES_AND_GOES {
            return self.any_between.mean();
        }
        self.betweens[again(self.drawn.as_ref()?)].mean()
    }

    pub(super) fn is_alone_since(&mut self, at: Option<i64>) {
        if at.is_none() {
            self.left_before = self.alone_since.or(self.left_before);
        }
        self.alone_since = at;
    }

    fn is_followed(&self, tick: usize) -> bool {
        let next_taken = self.ticks.get(tick + 1).and_then(|next| next.taken);
        self.alone_since.is_none_or(|since| next_taken.is_some_and(|taken| taken <= since))
    }

    fn left_lately(&self) -> bool {
        self.left_before.is_some_and(|before| self.ticks.iter().rev().take(LEFT_LATELY).any(|tick| tick.began <= before))
    }

    fn after(&self, tick: usize) -> Option<i64> {
        if self.is_followed(tick) || self.left_lately() { self.between() } else { Some(self.betweens[0].mean().unwrap_or(0)) }
    }

    fn after_the_last(&self) -> Option<i64> {
        self.after(self.ticks.len().checked_sub(1)?)
    }

    fn free(&self) -> Option<i64> {
        let drawn = self.drawn?;
        let (work, lead) = (self.works.mean()?, self.leads.mean()?);
        let last_drawn = self.place(drawn.began)?;
        let on_the_way = self.ticks.range(last_drawn + 1..);
        if on_the_way.len() > MOST_ON_THE_WAY {
            return None;
        }
        let mut free = drawn.ended + self.after(last_drawn)?;
        for (tick, at) in on_the_way.zip(last_drawn + 1..) {
            free = free.max(tick.taken? + lead) + work + self.after(at)?;
        }
        Some(free)
    }

    fn there_at_the_soonest(&self) -> Option<i64> {
        Some(self.free()? - self.leads.mean()? - self.updates.mean()?)
    }

    fn ended(&self) -> Option<i64> {
        Some(self.free()? - self.after_the_last()?)
    }

    fn in_time_for_its_lists(&self) -> Option<i64> {
        Some(self.there_at_the_soonest()? - self.margin)
    }

    pub(super) fn starts(&self) -> Option<i64> {
        if self.seen.count_ones() < SEEN_OF_8 {
            return None;
        }
        let step = self.works.mean()? + self.after_the_last()?;
        let longest = self.ticks.back()?.began + step * 3 / 2;
        Some((self.in_time_for_its_lists()? - self.camera.sooner()).min(longest))
    }

    pub(super) fn begins(&mut self, at: i64) {
        let told = std::mem::take(&mut self.fresh);
        self.seen = self.seen << 1 | u8::from(told > 0);
        (1..told).for_each(|_| self.seen |= self.seen.wrapping_add(1));
        let said = self.there_at_the_soonest().map(|soonest| soonest - at);
        let camera = self.camera.begins(at, self.in_time_for_its_lists(), self.ended());
        if self.ticks.len() == KEPT {
            self.ticks.pop_front();
        }
        self.ticks.push_back(Tick { began: at, taken: None, said, chosen: None, camera });
    }
}

fn again(image: &Drawn) -> usize {
    usize::from(AGAIN_IS_OVER * image.between > image.work)
}

fn held(image: &Drawn) -> bool {
    again(image) == 1 && image.between - image.spare < HELD_UNTIL_US
}

fn asked_by(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("1") => Some(true),
        Some("0") => Some(false),
        _ => None,
    }
}

fn asked() -> Option<bool> {
    static ASKED: OnceLock<Option<bool>> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            "low latency: a game tick {} ({SWITCH}: 1 wherever the engine's own wait works, 0 never, else where the title's own \
             lists lead an image in the middle, whether one is drawn or not, and the layer generates none or from that one too)",
            match asked {
                Some(false) => "never starts by when the card will have done what is on its way to it",
                Some(true) => "starts by when the card will have done what is on its way to it",
                None => "starts by when the card will have done what is on its way to it, with an image in the middle",
            }
        );
        asked
    })
}

pub(super) fn watched() -> bool {
    asked() != Some(false)
}

pub(super) fn on(led_by_the_title: bool) -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked().unwrap_or(led_by_the_title) && TURNS.on()
}

pub(super) fn line() {
    let (sum, margin, held, camera, cameras) = {
        let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
        let (sum, camera) = (std::mem::replace(&mut told.sum, Sum::NONE), std::mem::replace(&mut told.camera, camera::Sum::NONE));
        (sum, told.margin, std::mem::take(&mut told.held), camera, told.cameras)
    };
    if let Some(said) = sum.said(margin).filter(|_| held) {
        tracing::info!("low latency, by when the card has done what is on its way ({SWITCH}): {said}");
    }
    if let Some(said) = camera.said(cameras).filter(|_| held) {
        tracing::info!("low latency, for the image in the middle to go to the next camera ({}): {said}", camera::SWITCH);
    }
}

#[cfg(test)]
mod tests;
