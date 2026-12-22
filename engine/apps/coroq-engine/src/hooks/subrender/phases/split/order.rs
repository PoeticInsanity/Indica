// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::{ROLE_A, ROLE_A2, switches, sync};

const A1_BEGAN: u8 = 1 << 0;
const A2_BEGAN: u8 = 1 << 1;
const WRITTEN: u8 = 1 << 2;

pub(super) const UNSTARTED_MOST: Duration = Duration::from_secs(2);

struct Marks {
    state: Mutex<(u64, u8)>,
    seen: AtomicU8,
    moved: Condvar,
}

impl Marks {
    const fn new() -> Self {
        Self { state: Mutex::new((0, u8::MAX)), seen: AtomicU8::new(u8::MAX), moved: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, (u64, u8)> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn start(&self, epoch: u64) {
        let mut g = self.lock();
        *g = (epoch, 0);
        self.seen.store(0, Ordering::Release);
        drop(g);
        self.moved.notify_all();
    }

    fn mark(&self, marks: u8) {
        if self.seen.load(Ordering::Acquire) & marks == marks {
            return;
        }
        let mut g = self.lock();
        g.1 |= marks;
        self.seen.store(g.1, Ordering::Release);
        drop(g);
        self.moved.notify_all();
    }

    fn has(&self, any_of: u8) -> bool {
        self.seen.load(Ordering::Acquire) & any_of != 0
    }

    fn wait(&self, epoch: u64, any_of: u8, maker: u8, unstarted: Duration) -> bool {
        let mut until = None;
        let mut g = self.lock();
        while g.0 == epoch && g.1 & any_of == 0 {
            if g.1 & maker != 0 {
                g = self.moved.wait(g).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let now = Instant::now();
            let until = *until.get_or_insert(now + unstarted);
            if now >= until {
                return false;
            }
            g = self.moved.wait_timeout(g, until - now).unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }
}

static MARKS: Marks = Marks::new();

pub(super) struct Whole {
    left: AtomicU32,
    times: AtomicU32,
}

impl Whole {
    const FIRST: u32 = 600;

    const fn new() -> Self {
        Self { left: AtomicU32::new(0), times: AtomicU32::new(0) }
    }

    fn ask(&self) -> u32 {
        let times = self.times.fetch_add(1, Ordering::Relaxed);
        let frames = if times < 8 { Self::FIRST << times } else { u32::MAX };
        self.left.store(frames, Ordering::Release);
        frames
    }

    pub(super) fn holds(&self) -> bool {
        let left = self.left.load(Ordering::Acquire);
        if left != 0 && left != u32::MAX {
            self.left.store(left - 1, Ordering::Release);
        }
        left != 0
    }
}

pub(super) static LIGHTING_WHOLE: Whole = Whole::new();
pub(super) static P11_WHOLE: Whole = Whole::new();

pub(super) fn went_on(whole: &Whole, late: &AtomicU64, what: &str, most: Duration) {
    let n = late.fetch_add(1, Ordering::Relaxed) + 1;
    let frames = if switches().fallback { whole.ask() } else { 0 };
    if n == 1 || n.is_power_of_two() {
        let next = match frames {
            0 => "the next frames keep their parts (COROQ_SPLIT_FALLBACK=0)".to_owned(),
            u32::MAX => "the phase stays whole for this session".to_owned(),
            n => format!("the phase stays whole for {n} frames"),
        };
        tracing::warn!("render phases: {what} after {} ms ({n} so far); {next}", most.as_millis());
    }
}

pub(super) fn start(epoch: u64) {
    MARKS.start(epoch);
}

pub(super) fn began(role: u8) {
    match role {
        ROLE_A => MARKS.mark(A1_BEGAN),
        ROLE_A2 => MARKS.mark(A2_BEGAN),
        _ => {}
    }
}

fn left_marks(role: u8, tier: u8) -> u8 {
    match (role, tier) {
        (ROLE_A, 4) => A1_BEGAN,
        (ROLE_A, _) => A1_BEGAN | WRITTEN,
        (ROLE_A2, _) => A2_BEGAN | WRITTEN,
        _ => 0,
    }
}

pub(super) fn left(role: u8, tier: u8) {
    let marks = left_marks(role, tier);
    if marks != 0 {
        MARKS.mark(marks);
    }
}

pub(super) fn written() {
    MARKS.mark(WRITTEN);
}

fn wait_for(any_of: u8, maker: u8, profile: &AtomicU64, late: &AtomicU64, what: &str) {
    if MARKS.has(any_of) {
        return;
    }
    let start = sync::now_us();
    let in_time = MARKS.wait(sync::MY_EPOCH.with(Cell::get), any_of, maker, UNSTARTED_MOST);
    sync::blocked(start, profile);
    if !in_time {
        went_on(&LIGHTING_WHOLE, late, what, UNSTARTED_MOST);
    }
}

pub(super) fn a1_leaves() {
    static LATE: AtomicU64 = AtomicU64::new(0);
    if switches().a1_after_writes {
        wait_for(
            WRITTEN,
            A2_BEGAN,
            &sync::PROFILE_A_WAIT_US,
            &LATE,
            "lighting part A1 ended ahead of the buffers part A2 writes, A2 not started,",
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use super::super::{ROLE_B, ROLE_C, sites};
    use super::*;
    use crate::hooks::title_image;

    fn waiting(marks: &Arc<Marks>, epoch: u64, any_of: u8, maker: u8, most: Duration) -> thread::JoinHandle<bool> {
        let marks = marks.clone();
        thread::spawn(move || marks.wait(epoch, any_of, maker, most))
    }

    #[test]
    fn a_part_leaves_only_once_the_writes_of_the_next_one_are_done() {
        let marks = Arc::new(Marks::new());
        marks.start(7);
        assert!(!marks.has(WRITTEN));
        marks.mark(A2_BEGAN);
        let a1 = waiting(&marks, 7, WRITTEN, A2_BEGAN, Duration::ZERO);
        thread::sleep(Duration::from_millis(20));
        assert!(!a1.is_finished(), "a started part is waited for past any limit");
        marks.mark(A1_BEGAN);
        thread::sleep(Duration::from_millis(20));
        assert!(!a1.is_finished(), "another mark does not let it go");
        marks.mark(WRITTEN);
        assert!(a1.join().unwrap());
        assert!(marks.has(WRITTEN));
    }

    #[test]
    fn only_a_part_no_thread_has_started_ends_the_wait_at_its_limit() {
        let marks = Arc::new(Marks::new());
        marks.start(1);
        assert!(!marks.wait(1, WRITTEN, A2_BEGAN, Duration::from_millis(5)));
        let late = waiting(&marks, 1, WRITTEN, A2_BEGAN, Duration::from_secs(20));
        thread::sleep(Duration::from_millis(10));
        marks.mark(A2_BEGAN);
        thread::sleep(Duration::from_millis(10));
        assert!(!late.is_finished());
        marks.mark(WRITTEN);
        assert!(late.join().unwrap());
        assert!(marks.wait(2, WRITTEN, A2_BEGAN, Duration::ZERO), "the wait of another set ends at once");
    }

    #[test]
    fn a_new_set_forgets_the_marks_and_frees_the_last_one() {
        let marks = Arc::new(Marks::new());
        assert!(marks.has(WRITTEN), "nothing waits before the first set");
        marks.start(1);
        marks.mark(A2_BEGAN);
        let old = waiting(&marks, 1, WRITTEN, A2_BEGAN, Duration::ZERO);
        thread::sleep(Duration::from_millis(10));
        marks.start(2);
        assert!(old.join().unwrap());
        assert!(!marks.has(A2_BEGAN | WRITTEN));
    }

    #[test]
    fn a_part_that_ends_leaves_no_other_waiting() {
        assert_eq!(left_marks(ROLE_A, 4) & WRITTEN, 0, "A1's end does not stand for A2's writes");
        let all = left_marks(ROLE_A, 4) | left_marks(ROLE_A2, 4);
        assert_eq!(all, A1_BEGAN | A2_BEGAN | WRITTEN);
        assert_eq!(left_marks(ROLE_A, 3) | A2_BEGAN, all);
        assert_eq!([0, ROLE_B, ROLE_C].map(|r| left_marks(r, 4)), [0; 3]);
    }

    #[test]
    fn a_wait_that_met_its_limit_keeps_the_phase_whole_longer_each_time() {
        let whole = Whole::new();
        assert!(!whole.holds());
        assert_eq!(whole.ask(), 600);
        assert_eq!((0..700).filter(|_| whole.holds()).count(), 600);
        assert_eq!(whole.ask(), 1200);
        assert_eq!((0..1300).filter(|_| whole.holds()).count(), 1200);
        for _ in 0..6 {
            whole.ask();
        }
        assert_eq!(whole.ask(), u32::MAX);
        assert!((0..10_000).all(|_| whole.holds()));
        assert_eq!(whole.left.load(Ordering::Relaxed), u32::MAX);
    }

    #[test]
    fn the_buffers_a1_reads_are_written_by_a2_before_its_mark() {
        let writes = [
            (0x015B_5532, [0xE8, 0x99, 0x2E, 0x03, 0x01], 0x025E_83D0),
            (0x015B_57DE, [0xE8, 0x1D, 0xF2, 0xCC, 0x01], 0x0328_4A00),
            (0x015B_57E3, [0xE8, 0x68, 0x2A, 0x11, 0x00], 0x016C_8250),
        ];
        for (rva, call, target) in writes {
            assert_eq!(title_image::aims_at(rva, &call, 1, 0), target, "title+{rva:#x}");
            title_image::assert_holds(rva, &call);
            assert!((sites::LIGHTING_A2_START..sites::LIGHT_47.rva).contains(&rva));
        }
    }
}
