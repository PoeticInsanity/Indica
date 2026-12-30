// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::super::Layout;
use super::*;
use crate::diag::turns;

pub(in super::super) const SWITCH: &str = "COROQ_FG_COPY_AHEAD";
const EVERY: Duration = Duration::from_secs(60);
const EVERY_IN_TURNS: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Copied {
    NotYet,
    AtItsTime,
    Ahead(Stands),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Stands {
    buffer: u32,
    sent: u64,
    window: (Layout, DXGI_FORMAT),
    since: Instant,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Counts {
    pictures: u32,
    ahead: u32,
    by: Duration,
    done: u32,
    again: u32,
}

impl Counts {
    const NONE: Counts = Counts { pictures: 0, ahead: 0, by: Duration::ZERO, done: 0, again: 0 };

    fn said(&self) -> String {
        format!(
            "{} pictures, {} of them copied ahead of their time, by {:.2} ms on average, the card done with {} of those copies at \
             their time; {} copied a second time",
            self.pictures,
            self.ahead,
            self.by.as_secs_f64() * 1e3 / f64::from(self.ahead.max(1)),
            self.done,
            self.again,
        )
    }
}

static COUNTS: Mutex<(Option<Instant>, Counts)> = Mutex::new((None, Counts::NONE));

fn asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn on() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let asked = *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(SWITCH).ok().as_deref());
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "frame generation pacer: each picture is copied for the screen as soon as it is made and the one before it is \
                 shown; only its Present waits for its time ({SWITCH}=1)"
            );
        }
        asked
    });
    asked && TURNS.on()
}

fn note(of: impl FnOnce(&mut Counts)) {
    of(&mut held(&COUNTS).1);
}

impl Presenting {
    pub(super) fn copies_ahead(&self, next: &Pending) -> bool {
        next.copied == Copied::NotYet
            && on()
            && next.place.is_none()
            && !flip_config::wanted()
            && self.warp_for(&next.pictures).is_none()
    }

    pub(super) fn copy_ahead(&mut self, host: &Host) {
        let Some(mut next) = self.card.as_mut().and_then(|card| card.waiting.pop_front()) else { return };
        next.copied = self.copy(host, &next).map_or(Copied::AtItsTime, Copied::Ahead);
        if let Some(card) = self.card.as_mut() {
            card.waiting.push_front(next);
        }
    }

    fn copy(&mut self, host: &Host, next: &Pending) -> Option<Stands> {
        let buffer = unsafe { self.swap_chain.raw.GetCurrentBackBufferIndex() };
        let (turn, beside) = self.write_back(host, &next.pictures, next.written, next.shown, false)?;
        drop(turn);
        let ran = beside.ran;
        self.sent_beside(host, beside, next.shown, false);
        let sent = self.card.as_ref().filter(|_| ran)?.sent;
        Some(Stands { buffer, sent, window: self.window, since: Instant::now() })
    }

    pub(super) fn stands_ready(&mut self, next: &Pending) -> bool {
        let Copied::Ahead(stands) = next.copied else {
            if on() {
                note(|counts| counts.pictures += 1);
            }
            return false;
        };
        let buffer = unsafe { self.swap_chain.raw.GetCurrentBackBufferIndex() };
        let window = self.window;
        let Some(card) = self.card.as_mut() else { return false };
        let ready = (buffer, card.queue.last(), window) == (stands.buffer, stands.sent, stands.window);
        let done = card.queue.completed() >= stands.sent;
        if ready {
            card.shown_at = stands.sent;
        }
        note(|counts| {
            counts.pictures += 1;
            if ready {
                counts.ahead += 1;
                counts.by += stands.since.elapsed();
                counts.done += u32::from(done);
            } else {
                counts.again += 1;
            }
        });
        ready
    }
}

pub(in super::super) fn line() {
    let every = if turns::taken(SWITCH) { EVERY_IN_TURNS } else { EVERY };
    let counts = {
        let (since, counts) = &mut *held(&COUNTS);
        if since.get_or_insert_with(Instant::now).elapsed() < every {
            return;
        }
        *since = Some(Instant::now());
        std::mem::replace(counts, Counts::NONE)
    };
    if counts.pictures > 0 {
        tracing::info!(target: "coroq_gpu::host", "frame generation pacer, copies ahead ({SWITCH}): {}", counts.said());
    }
}

#[cfg(test)]
pub(in super::super) fn stands(card: &Card<'_>) -> bool {
    card.waiting.front().is_some_and(|next| matches!(next.copied, Copied::Ahead(_)))
}

#[cfg(test)]
pub(in super::super) fn counted() -> [u32; 4] {
    let counts = held(&COUNTS).1;
    [counts.pictures, counts.ahead, counts.done, counts.again]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_unless_one() {
        let values = [None, Some(""), Some("0"), Some("on"), Some(" 1 ")];
        assert_eq!(values.map(asked_by), [false, false, false, false, true]);
    }

    #[test]
    fn the_line_tells_what_was_copied_ahead_and_by_how_much() {
        let counts = Counts { pictures: 10, ahead: 8, by: Duration::from_millis(20), done: 7, again: 1 };
        assert_eq!(
            counts.said(),
            "10 pictures, 8 of them copied ahead of their time, by 2.50 ms on average, the card done with 7 of those copies at \
             their time; 1 copied a second time"
        );
        assert!(Counts::NONE.said().starts_with("0 pictures, 0 of them copied ahead of their time, by 0.00 ms"));
    }
}
