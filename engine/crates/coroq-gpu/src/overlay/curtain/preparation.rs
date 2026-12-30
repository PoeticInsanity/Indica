// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    CLEAN_FOR, CLEAN_IN_A_ROW, CLEAN_LOOKS, FADE_IN, FADE_OUT, LEAST, PIPELINES_LEFT, PIPELINES_UP, Phase, QUIET_SECONDS,
    State, WORLD_DRAWS,
};
use crate::overlay::signs;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

static FULLSCREEN: AtomicBool = AtomicBool::new(false);

pub fn set_prep_fullscreen(fullscreen: bool) {
    FULLSCREEN.store(fullscreen, Ordering::Relaxed);
}

fn parse(value: &str) -> Option<bool> {
    match value.trim() {
        "fullscreen" => Some(true),
        "badge" => Some(false),
        _ => None,
    }
}

pub fn prep_override() -> Option<bool> {
    static MODE: OnceLock<Option<bool>> = OnceLock::new();
    *MODE.get_or_init(|| {
        std::env::var("COROQ_PREP_OVERLAY")
            .ok()
            .as_deref()
            .and_then(parse)
    })
}

pub(super) fn fullscreen() -> bool {
    prep_override().unwrap_or_else(|| FULLSCREEN.load(Ordering::Relaxed))
}

#[derive(Default)]
pub(super) struct Progress {
    peak: u64,
    percent: Option<u8>,
    world_at: Option<Instant>,
    making: Option<Making>,
}

#[derive(Clone, Copy)]
struct Making {
    most: u64,
    done: u8,
}

impl Progress {
    fn follow_shaders(&mut self, waits: bool, pending: u64) {
        let left = pending.saturating_sub(PIPELINES_LEFT);
        self.making = match self.making {
            _ if !waits || left == 0 => None,
            None if pending > PIPELINES_UP => Some(Making { most: left, done: 0 }),
            None => None,
            Some(Making { most, done }) => {
                let most = most.max(left);
                Some(Making { most, done: done.max((100 - left * 100 / most) as u8) })
            }
        };
    }
}

impl State {
    pub(super) fn calm(&self, now: Instant) -> bool {
        self.quiet >= QUIET_SECONDS || (self.stays_clean(now) >= 1.0 && self.arrivals.are_few())
    }

    fn stays_clean(&self, now: Instant) -> f32 {
        let from = if self.unseen { self.game_at } else { self.clean_from };
        let Some(from) = from.filter(|_| self.clean_is_enough) else {
            return 0.0;
        };
        let time = now.saturating_duration_since(from).as_secs_f32() / CLEAN_FOR.as_secs_f32();
        let looks = if self.unseen { 1.0 } else { self.clean as f32 / CLEAN_LOOKS as f32 };
        time.min(looks).min(1.0)
    }

    pub(super) fn ready(&self, now: Instant, elapsed: Duration, pending: u64, without_tiles: bool) -> bool {
        elapsed >= LEAST
            && self.calm(now)
            && without_tiles
            && pending <= PIPELINES_LEFT
            && !self.makes_features
    }

    #[cfg(test)]
    pub(super) fn progress_for_test(&self) -> Option<u8> {
        self.progress.percent
    }

    pub(super) fn update_progress(&mut self, now: Instant, draws: u64, pending: u64) {
        let left = pending.saturating_sub(PIPELINES_LEFT);
        self.progress.peak = self.progress.peak.max(left);
        self.progress.follow_shaders(self.early && self.game_at.is_none(), pending);
        if draws >= WORLD_DRAWS && self.progress.percent.is_none() {
            self.progress.percent = Some(0);
            self.progress.world_at = Some(now);
        }
        let (Some(percent), Some(start)) = (self.progress.percent, self.game_at) else {
            return;
        };
        let elapsed = now.duration_since(start);
        let clean = self.without_tiles();
        if self.ready(now, elapsed, pending, clean) {
            self.progress.percent = Some(100);
        } else {
            let time = (elapsed.as_secs_f32() / LEAST.as_secs_f32()).min(1.0);
            let quiet = (self.quiet.min(QUIET_SECONDS) as f32 / QUIET_SECONDS as f32).max(self.stays_clean(now));
            let picture = if clean {
                1.0
            } else {
                self.clean as f32 / CLEAN_IN_A_ROW as f32
            };
            let pipelines = 1.0 - left as f32 / self.progress.peak.max(1) as f32;
            let estimate = (25.0 * (time + quiet + picture + pipelines)) as u8;
            self.progress.percent = Some(percent.max(estimate.min(99)));
        }
    }

    pub(super) fn view(&self, now: Instant, fullscreen: bool) -> View {
        let share = |since: Option<Instant>, until: Instant, over: Duration| {
            since.map_or(1.0, |at| (until.saturating_duration_since(at).as_secs_f32() / over.as_secs_f32()).min(1.0))
        };
        let up = matches!(self.phase, Phase::Up | Phase::Down);
        let leaves_at = [(!fullscreen).then_some(self.progress.world_at).flatten(), self.down_at].into_iter().flatten().min();
        let out = if self.phase == Phase::Down && leaves_at == self.down_at { FADE_OUT } else { signs::motion::OUT };
        let cover = match leaves_at {
            _ if !up => 0.0,
            Some(at) => share(self.up_at, at, FADE_IN) * (1.0 - share(Some(at), now, out)),
            None => share(self.up_at, now, FADE_IN),
        };
        let percent = self.progress.percent;
        View {
            cover: (cover * 255.0).round() as u8,
            percent: percent.filter(|_| !fullscreen && self.phase == Phase::Up),
            bar: self.progress.making.map(|making| making.done).or(percent),
            shaders: self.progress.making.is_some(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::overlay) struct View {
    pub(super) cover: u8,
    pub(super) percent: Option<u8>,
    pub(super) bar: Option<u8>,
    pub(super) shaders: bool,
}

impl View {
    const NOTHING: View = View { cover: 0, percent: None, bar: None, shaders: false };

    #[cfg(feature = "overlay-shot")]
    pub(super) fn given(shaders: bool) -> View {
        View { cover: u8::MAX, percent: None, bar: Some(46), shaders }
    }

    pub(super) fn opaque(self) -> bool {
        self.cover == u8::MAX
    }

    const fn pack(self) -> u32 {
        const fn or_none(value: Option<u8>) -> u8 {
            match value {
                Some(value) => value,
                None => u8::MAX,
            }
        }
        u32::from_le_bytes([self.cover, or_none(self.percent), or_none(self.bar), self.shaders as u8])
    }

    fn unpack(bits: u32) -> Self {
        let [cover, percent, bar, shaders] = bits.to_le_bytes();
        let some = |value: u8| (value != u8::MAX).then_some(value);
        Self { cover, percent: some(percent), bar: some(bar), shaders: shaders != 0 }
    }
}

static VIEW: AtomicU32 = AtomicU32::new(View::NOTHING.pack());

pub(super) fn publish(view: View) {
    VIEW.store(view.pack(), Ordering::Release);
}

pub(super) fn current() -> View {
    View::unpack(VIEW.load(Ordering::Acquire))
}
