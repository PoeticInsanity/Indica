// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::diag::turns::{self, Turns};

const SWITCH: &str = "COROQ_FG_PACER_PRIORITY";
const LATE: Duration = Duration::from_micros(200);
const EVERY: Duration = Duration::from_secs(60);
const EVERY_IN_TURNS: Duration = Duration::from_secs(10);

static CRITICAL: AtomicBool = AtomicBool::new(false);
static LATES: Mutex<Lates> = Mutex::new(Lates { since: None, sides: [Side::NONE; 2] });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Side {
    pictures: u32,
    late: u32,
    by: Duration,
    longest: Duration,
    woken_late: u32,
}

struct Lates {
    since: Option<Instant>,
    sides: [Side; 2],
}

impl Side {
    const NONE: Self = Self { pictures: 0, late: 0, by: Duration::ZERO, longest: Duration::ZERO, woken_late: 0 };

    fn add(&mut self, by: Duration) {
        self.pictures += 1;
        self.longest = self.longest.max(by);
        if by >= LATE {
            self.late += 1;
            self.by += by;
        }
    }

    fn said(&self) -> String {
        let ms = |time: Duration| time.as_secs_f64() * 1e3;
        format!(
            "{} pictures, {} of them shown {} us or more after their time, {:.2} ms on average, the longest {:.2} ms; \
             its thread woke up late for {}",
            self.pictures,
            self.late,
            LATE.as_micros(),
            ms(self.by) / f64::from(self.late.max(1)),
            ms(self.longest),
            self.woken_late,
        )
    }
}

fn lates() -> MutexGuard<'static, Lates> {
    LATES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn critical_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case("critical"))
}

pub(super) fn keep_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    };
    static ASKED: OnceLock<bool> = OnceLock::new();
    static BEFORE: OnceLock<i32> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let asked = *ASKED.get_or_init(|| {
        let asked = critical_by(std::env::var(SWITCH).ok().as_deref());
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "frame generation pacer: when a picture's time comes, its thread goes before every other of the PC \
                 ({SWITCH}=critical)"
            );
        }
        asked
    });
    if !asked {
        return;
    }
    let critical = TURNS.on();
    if CRITICAL.swap(critical, Relaxed) != critical {
        let before = *BEFORE.get_or_init(|| unsafe { GetThreadPriority(GetCurrentThread()) });
        unsafe { SetThreadPriority(GetCurrentThread(), if critical { THREAD_PRIORITY_TIME_CRITICAL } else { before }) };
    }
}

fn note(of: impl FnOnce(&mut Side)) {
    of(&mut lates().sides[usize::from(CRITICAL.load(Relaxed))]);
}

pub(in crate::presentation::framegen) fn shown(by: Duration) {
    note(|side| side.add(by));
}

pub(super) fn woken(by: Duration) {
    if by >= LATE {
        note(|side| side.woken_late += 1);
    }
}

pub(in super::super) fn line() {
    let taken = turns::taken(SWITCH);
    let [before, critical] = {
        let mut lates = lates();
        let every = if taken { EVERY_IN_TURNS } else { EVERY };
        if lates.since.get_or_insert_with(Instant::now).elapsed() < every {
            return;
        }
        lates.since = Some(Instant::now());
        std::mem::replace(&mut lates.sides, [Side::NONE; 2])
    };
    for (side, priority) in [(critical, ", time critical"), (before, "")] {
        if side.pictures > 0 {
            tracing::info!(target: "coroq_gpu::host", "frame generation pacer{priority}: {}", side.said());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_late_from_two_tenths_of_a_millisecond() {
        let us = Duration::from_micros;
        let mut side = Side::NONE;
        for by in [0, 199, 200, 1_800] {
            side.add(us(by));
        }
        assert_eq!(side, Side { pictures: 4, late: 2, by: us(2_000), longest: us(1_800), woken_late: 0 });
        assert_eq!(
            side.said(),
            "4 pictures, 2 of them shown 200 us or more after their time, 1.00 ms on average, the longest 1.80 ms; \
             its thread woke up late for 0"
        );
        assert!(Side::NONE.said().starts_with("0 pictures"));
    }

    #[test]
    fn the_priority_is_asked_for_by_name() {
        let values = [None, Some(""), Some("1"), Some("highest"), Some(" Critical ")];
        assert_eq!(values.map(critical_by), [false, false, false, false, true]);
    }
}
