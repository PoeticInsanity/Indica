// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU32, AtomicU64};
use std::time::{Duration, Instant};

use super::SlotRing;
use crate::diag::{frame_chain, hitch, stall};
use crate::host::landed_slots::{self, Held};

const MOST_AN_IMAGE: Duration = Duration::from_millis(250);
const LOOK_AGAIN: Duration = Duration::from_millis(2);
const EIGHTHS: u32 = 8;

type Run = (u32, u32);

struct Times([AtomicU64; 3]);

impl Times {
    const fn new() -> Times {
        Times([const { AtomicU64::new(0) }; 3])
    }

    fn add(&self, took: Duration) -> u64 {
        let us = took.as_micros() as u64;
        let [times, total, longest] = &self.0;
        times.fetch_add(1, Relaxed);
        total.fetch_add(us, Relaxed);
        longest.fetch_max(us, Relaxed);
        us
    }

    fn taken(&self) -> [u64; 3] {
        self.0.each_ref().map(|n| n.swap(0, Relaxed))
    }
}

static BACK: Times = Times::new();
static SLOTS_BACK: AtomicU64 = AtomicU64::new(0);
static STOOD: Times = Times::new();
static WITHOUT: AtomicU64 = AtomicU64::new(0);
static SAID: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static STOOD_HERE: Cell<(u64, Duration)> = const { Cell::new((0, Duration::ZERO)) };
}

#[cfg(test)]
static MOST_FOR_TEST: AtomicU64 = AtomicU64::new(MOST_AN_IMAGE.as_micros() as u64);

#[cfg(test)]
fn most_an_image() -> Duration {
    Duration::from_micros(MOST_FOR_TEST.load(Relaxed))
}

#[cfg(not(test))]
fn most_an_image() -> Duration {
    MOST_AN_IMAGE
}

pub(crate) fn between(ring: &SlotRing, most: u32, least: u32) -> Option<Run> {
    let take = || {
        let run = |n| ring.take(n).map(|first| (first, n));
        run(most).or_else(|| if least < most { run(least) } else { None })
    };
    let mut found = take();
    if ring.is_low() && landed_slots::on() {
        found = helped(ring, found, &take);
    }
    if found.is_none() {
        WITHOUT.fetch_add(1, Relaxed);
    }
    found
}

#[cold]
fn helped(ring: &SlotRing, found: Option<Run>, take: &dyn Fn() -> Option<Run>) -> Option<Run> {
    say_where(ring, found.is_none());
    given_back(ring, found, take).or_else(|| behind_the_card(ring, take))
}

fn given_back(ring: &SlotRing, mut found: Option<Run>, take: &dyn Fn() -> Option<Run>) -> Option<Run> {
    while found.is_none() || ring.is_low() {
        let began = Instant::now();
        let Some(slots) = landed_slots::one_batch_back() else {
            break;
        };
        BACK.add(began.elapsed());
        SLOTS_BACK.fetch_add(slots.into(), Relaxed);
        found = found.or_else(take);
    }
    found
}

fn behind_the_card(ring: &SlotRing, take: &dyn Fn() -> Option<Run>) -> Option<Run> {
    let image = crate::submission::frame::current();
    let before = Some(STOOD_HERE.get()).filter(|here| here.0 == image).map_or(Duration::ZERO, |here| here.1);
    let (began, chained) = (Instant::now(), frame_chain::mark());
    let _noted = stall::doing(stall::Doing::LineWait, 0);
    let (mut found, mut stood) = (None, false);
    while found.is_none() && before + began.elapsed() < most_an_image() {
        let more = landed_slots::next_landing(LOOK_AGAIN);
        found = given_back(ring, take(), take);
        stood |= more;
        if !more {
            break;
        }
    }
    if stood {
        STOOD_HERE.set((image, before + began.elapsed()));
        frame_chain::waited(chained, frame_chain::key::LANDED);
        hitch::note_us(hitch::Activity::SlotWaits, STOOD.add(began.elapsed()));
    }
    found
}

fn say_where(ring: &SlotRing, without: bool) {
    let used = ring.used();
    let share = u64::from(used) * u64::from(EIGHTHS) / u64::from(ring.count.max(1));
    let eighth = if without { EIGHTHS } else { share as u32 };
    if SAID.load(Relaxed) < eighth && SAID.fetch_max(eighth, Relaxed) < eighth {
        tracing::info!(target: "coroq_gpu::host", "{}", held_by(used, ring.count, &landed_slots::held(ring.serial)));
    }
}

fn held_by(used: u32, count: u32, held: &Held) -> String {
    let Held { sent, landing, run, oldest, on_the_way } = held;
    let others = used.saturating_sub(sent.slots + run.slots + on_the_way);
    format!(
        "dynamic descriptor slots: {used} of {count} in use: {} by {} lists sent to the card ({landing} more are being \
         landed), {} by {} lists it has run that have not given them back (the oldest for {:.1} ms), {on_the_way} being \
         given back, {others} by lists not sent yet or by the layer itself",
        sent.slots,
        sent.lists,
        run.slots,
        run.lists,
        oldest.as_secs_f64() * 1e3,
    )
}

pub(crate) fn line() {
    let (back, stood) = (BACK.taken(), STOOD.taken());
    let [slots, without] = [&SLOTS_BACK, &WITHOUT].map(|n| n.swap(0, Relaxed));
    if back[0] + stood[0] + without > 0 {
        tracing::info!(target: "coroq_gpu::host", "{}", since_the_last_line(back, slots, stood, without));
    }
}

fn since_the_last_line(back: [u64; 3], slots: u64, stood: [u64; 3], without: u64) -> String {
    let each = |[times, total, longest]: [u64; 3]| (times, total as f64 / 1e3, longest as f64 / 1e3);
    let ((batches, back_ms, back_longest), (stands, stood_ms, stood_longest)) = (each(back), each(stood));
    format!(
        "dynamic descriptor slots: since the last line, the threads that asked for some gave back {slots} of {batches} \
         submissions the card had run, {back_ms:.2} ms in all (the longest {back_longest:.2} ms), waited for the card \
         {stands} times, {stood_ms:.2} ms in all (the longest {stood_longest:.2} ms), and went without {without} times"
    )
}

#[cfg(test)]
pub(crate) fn counted_for_test() -> [u64; 4] {
    [&BACK.0[0], &SLOTS_BACK, &STOOD.0[0], &WITHOUT].map(|n| n.load(Relaxed))
}

#[cfg(test)]
pub(crate) fn wait_for_test(most: Duration) {
    MOST_FOR_TEST.store(most.as_micros() as u64, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::landed_slots::Part;

    fn back<const N: usize>(ring: &SlotRing, runs: [Run; N]) {
        for (first, n) in runs {
            ring.give_back::<(), std::sync::Mutex<Option<()>>>(ring.serial(), first, n, &[]);
        }
    }

    #[test]
    fn a_run_is_as_long_as_there_is_room_for() {
        let ring = SlotRing::new(1024, 0);
        assert_eq!(between(&ring, 64, 16), Some((0, 64)));
        let most = between(&ring, 700, 700).expect("a long run");
        assert_eq!(ring.take(200).map(|_| ring.used()), Some(964));
        let short = between(&ring, 64, 16).expect("a short run");
        assert_eq!((short.1, ring.used()), (16, 980), "too little is left for the longest");
        assert_eq!(between(&ring, 64, 64), None, "nothing on the card to wait for");
        back(&ring, [most]);
        assert_eq!(between(&ring, 64, 16).map(|(_, n)| n), Some(64));
    }

    #[test]
    fn the_reserve_is_low_under_a_quarter() {
        let ring = SlotRing::new(1024, 0);
        assert!(ring.take(768).is_some() && !ring.is_low());
        assert!(ring.take(1).is_some() && ring.is_low());
    }

    #[test]
    fn the_lines_say_who_holds_the_slots_and_what_was_done() {
        let held = Held {
            sent: Part { lists: 210, slots: 90_000 },
            landing: 3,
            run: Part { lists: 400, slots: 120_000 },
            oldest: Duration::from_micros(131_200),
            on_the_way: 144,
        };
        assert_eq!(
            held_by(262_144, 262_144, &held),
            "dynamic descriptor slots: 262144 of 262144 in use: 90000 by 210 lists sent to the card (3 more are being \
             landed), 120000 by 400 lists it has run that have not given them back (the oldest for 131.2 ms), 144 being \
             given back, 52000 by lists not sent yet or by the layer itself"
        );
        assert_eq!(
            since_the_last_line([12, 3_400, 900], 5_000, [2, 6_500, 4_000], 1),
            "dynamic descriptor slots: since the last line, the threads that asked for some gave back 5000 of 12 \
             submissions the card had run, 3.40 ms in all (the longest 0.90 ms), waited for the card 2 times, 6.50 ms in \
             all (the longest 4.00 ms), and went without 1 times"
        );
    }
}
