// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Instant;

use crate::diag::{frame_chain, submit_zones};
use crate::host::flights::LATE_MOST;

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

pub(in crate::host) fn stood(us: u64) {
    if us > 0 {
        STOOD.add(us);
    }
}

pub(in crate::host) fn line(frames: f64) {
    let most = IN_THE_AIR.swap(0, Ordering::Relaxed);
    tracing::info!(target: "coroq_gpu::host", "{}", said(frames, most, STOOD.taken(), TURNS.taken()));
}

fn said(frames: f64, most: u64, stood: [u64; 3], turns: [u64; 3]) -> String {
    let each = |[times, total, longest]: [u64; 3]| (times as f64 / frames, total as f64 / 1e3 / frames, longest as f64 / 1e3);
    let ((full, full_ms, full_longest), (behind, behind_ms, behind_longest)) = (each(stood), each(turns));
    format!(
        "sends that stood until the card had less than {LATE_MOST} lists before it, per frame over {frames:.0} frames: \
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
    fn the_line_gives_the_waits_of_a_frame() {
        assert_eq!(
            said(200.0, 283, [180, 1_300_000, 16_200], [2, 1000, 900]),
            "sends that stood until the card had less than 256 lists before it, per frame over 200 frames: 0.90, 6.50 ms \
             (the longest 16.20 ms), 283 lists in the air at most; sends that waited for another thread's to end: 0.01, \
             0.005 ms (the longest 0.90 ms)"
        );
    }
}
