// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::Instant;

use crate::diag::{frame_chain, long_present, submit_zones};
use crate::host::flights::{WHY_MOST, late, late_most, relay_wait};

pub(in crate::host) struct Turn<'a>(MutexGuard<'a, [u64; 2]>);

struct Waits([AtomicU64; 3]);

static STOOD: Waits = Waits::new();
static TURNS: Waits = Waits::new();
static IN_THE_AIR: AtomicU64 = AtomicU64::new(0);

impl Waits {
    const fn new() -> Waits {
        Waits([const { AtomicU64::new(0) }; 3])
    }

    fn add(&self, us: u64) {
        let [times, total, longest] = &self.0;
        times.fetch_add(1, Ordering::Relaxed);
        total.fetch_add(us, Ordering::Relaxed);
        longest.fetch_max(us, Ordering::Relaxed);
    }

    fn taken(&self) -> [u64; 3] {
        self.0.each_ref().map(|v| v.swap(0, Ordering::Relaxed))
    }
}

pub(in crate::host) fn take(submitted: &Mutex<[u64; 2]>) -> Turn<'_> {
    take_counted(submitted, &TURNS)
}

fn take_counted<'a>(submitted: &'a Mutex<[u64; 2]>, waits: &Waits) -> Turn<'a> {
    Turn(match submitted.try_lock() {
        Ok(held) => held,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let _zone = submit_zones::enter_inner_zone(submit_zones::Kind::Lock);
            let waiting = Instant::now();
            let chained = frame_chain::mark();
            let _part = long_present::inside(long_present::Part::Submissions);
            let held = submitted.lock().unwrap_or_else(|e| e.into_inner());
            frame_chain::waited_by(chained, frame_chain::key::TURN, frame_chain::Kind::Turn);
            waits.add(waiting.elapsed().as_micros() as u64);
            held
        }
    })
}

impl Deref for Turn<'_> {
    type Target = [u64; 2];

    fn deref(&self) -> &[u64; 2] {
        &self.0
    }
}

impl DerefMut for Turn<'_> {
    fn deref_mut(&mut self) -> &mut [u64; 2] {
        &mut self.0
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        frame_chain::wakes(frame_chain::key::TURN);
    }
}

pub(in crate::host) fn in_the_air(lists: usize) {
    IN_THE_AIR.fetch_max(lists as u64, Ordering::Relaxed);
}

fn last_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(in crate::host) fn stands_last() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = last_by(std::env::var("COROQ_SEND_WAIT_LAST").ok().as_deref());
        tracing::info!(
            on,
            "submissions: with {} lists before the card, a call of the title waits {} (COROQ_SEND_WAIT_LAST)",
            late_most(),
            if on { "once, after all its lists and with nothing held" } else { "after each of its sends, the others kept out" }
        );
        on
    })
}

pub(in crate::host) fn stand() {
    let most = late_most();
    let us = relay_wait(WHY_MOST, |line| line.lists < most);
    if us > 0 {
        STOOD.add(us);
    }
}

pub(crate) fn call_over() {
    if late() && stands_last() {
        let _zone = submit_zones::enter_zone(submit_zones::SubmitZone::Most);
        stand();
    }
}

pub(in crate::host) fn line(frames: f64) {
    let most = IN_THE_AIR.swap(0, Ordering::Relaxed);
    tracing::info!(target: "coroq_gpu::host", "{}", said(late_most(), frames, most, STOOD.taken(), TURNS.taken()));
}

fn said(room: usize, frames: f64, most: u64, stood: [u64; 3], turns: [u64; 3]) -> String {
    let each = |[times, total, longest]: [u64; 3]| (times as f64 / frames, total as f64 / 1e3 / frames, longest as f64 / 1e3);
    let ((full, full_ms, full_longest), (behind, behind_ms, behind_longest)) = (each(stood), each(turns));
    format!(
        "sends that stood until the card had less than {room} lists before it, per frame over {frames:.0} frames: \
         {full:.2}, {full_ms:.2} ms (the longest {full_longest:.2} ms), {most} lists in the air at most; \
         sends that waited for another thread's to end: {behind:.2}, {behind_ms:.3} ms (the longest {behind_longest:.2} ms)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_turn_taken_at_once_counts_no_wait() {
        let (submitted, waits) = (Mutex::new([0; 2]), Waits::new());
        take_counted(&submitted, &waits)[0] = 7;
        take_counted(&submitted, &waits)[1] = 9;
        assert_eq!(*take_counted(&submitted, &waits), [7, 9]);
        assert_eq!(waits.taken(), [0; 3]);
    }

    #[test]
    fn a_send_behind_another_thread_s_counts_how_long_it_waited() {
        let (submitted, waits) = (Mutex::new([0; 2]), Waits::new());
        std::thread::scope(|s| {
            let mut first = take_counted(&submitted, &waits);
            let second = s.spawn(|| take_counted(&submitted, &waits)[0]);
            std::thread::sleep(Duration::from_millis(20));
            first[0] = 3;
            drop(first);
            assert_eq!(second.join().unwrap(), 3);
        });
        let [times, total, longest] = waits.taken();
        assert!(times <= 1 && total == longest);
        assert_eq!(times == 0, total == 0);
        assert_eq!(waits.taken(), [0; 3]);
    }

    #[test]
    fn a_turn_is_still_given_after_a_thread_died_with_it() {
        let (submitted, waits) = (Mutex::new([4, 5]), Waits::new());
        std::thread::scope(|s| {
            let died = s.spawn(|| {
                let _held = take_counted(&submitted, &waits);
                std::panic::resume_unwind(Box::new(()));
            });
            assert!(died.join().is_err());
        });
        assert_eq!(*take_counted(&submitted, &waits), [4, 5]);
    }

    #[test]
    fn only_a_nought_gives_the_former_wait_back() {
        assert!([None, Some(""), Some("1"), Some("off")].iter().all(|v| last_by(*v)));
        assert!(!last_by(Some("0")) && !last_by(Some(" 0 ")));
    }

    #[test]
    fn a_call_with_a_full_line_waits_until_there_is_room_and_keeps_nobody_out() {
        use crate::host::flights::{BATCH_RETIRED, line};
        let (submitted, waits) = (Mutex::new([0; 2]), Waits::new());
        let (sent, all_sent) = std::sync::mpsc::channel();
        let most = late_most();
        line().lists += most;
        let waited = std::thread::scope(|s| {
            let call = s.spawn(|| {
                drop(take_counted(&submitted, &waits));
                sent.send(()).unwrap();
                stand();
            });
            all_sent.recv().unwrap();
            std::thread::sleep(Duration::from_millis(20));
            let waited = !call.is_finished();
            take_counted(&submitted, &waits)[0] = 1;
            line().lists -= most;
            BATCH_RETIRED.notify_all();
            call.join().unwrap();
            waited
        });
        assert!(waited);
        assert_eq!(waits.taken(), [0; 3]);
    }

    #[test]
    fn the_line_gives_the_waits_of_a_frame() {
        assert_eq!(
            said(256, 200.0, 283, [180, 1_300_000, 16_200], [2, 1000, 900]),
            "sends that stood until the card had less than 256 lists before it, per frame over 200 frames: 0.90, 6.50 ms \
             (the longest 16.20 ms), 283 lists in the air at most; sends that waited for another thread's to end: 0.01, \
             0.005 ms (the longest 0.90 ms)"
        );
    }
}
