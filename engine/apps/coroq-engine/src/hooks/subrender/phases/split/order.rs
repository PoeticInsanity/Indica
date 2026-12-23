// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use coroq_hle::diag::frame_chain;

use super::waits::{self, For};
use super::{LIGHT_PART_TIER, LIGHT_ROLE, ROLE_A, ROLE_A2, ROLE_B, Switches, left, switches, sync};

const A1_BEGAN: u8 = 1 << 0;
const A2_BEGAN: u8 = 1 << 1;
const WRITTEN: u8 = 1 << 2;
const FIRST_BOUND: u8 = 1 << 3;
const SECOND_BOUND: u8 = 1 << 4;

pub(super) const FIRST_BLOCK: usize = 0x2E;
pub(super) const SECOND_BLOCK: usize = 0x04;

pub(super) const UNSTARTED_MOST: Duration = Duration::from_secs(2);

pub(super) struct Marks {
    state: Mutex<(u64, u8)>,
    seen: AtomicU8,
    moved: Condvar,
}

impl Marks {
    pub(super) const fn new() -> Self {
        Self { state: Mutex::new((0, u8::MAX)), seen: AtomicU8::new(u8::MAX), moved: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, (u64, u8)> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn key(&self) -> u64 {
        std::ptr::from_ref(self).addr() as u64
    }

    pub(super) fn start(&self, epoch: u64) {
        let mut g = self.lock();
        *g = (epoch, 0);
        self.seen.store(0, Ordering::Release);
        drop(g);
        self.moved.notify_all();
    }

    pub(super) fn mark(&self, marks: u8) {
        if self.seen.load(Ordering::Acquire) & marks == marks {
            return;
        }
        let mut g = self.lock();
        g.1 |= marks;
        self.seen.store(g.1, Ordering::Release);
        drop(g);
        frame_chain::wakes(self.key());
        self.moved.notify_all();
    }

    pub(super) fn has(&self, any_of: u8) -> bool {
        self.seen.load(Ordering::Acquire) & any_of != 0
    }

    pub(super) fn wait(&self, epoch: u64, any_of: u8, maker: u8, unstarted: Duration) -> bool {
        let chained = frame_chain::mark();
        let in_time = self.waited(epoch, any_of, maker, unstarted);
        frame_chain::waited(chained, self.key());
        in_time
    }

    fn waited(&self, epoch: u64, any_of: u8, maker: u8, unstarted: Duration) -> bool {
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
        let asked = self.left.load(Ordering::Acquire);
        if asked != 0 {
            return asked;
        }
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
    unsure(whole, late, &format!("{} after {} ms", what.trim_end_matches(','), most.as_millis()));
}

pub(super) fn unsure(whole: &Whole, times: &AtomicU64, what: &str) {
    let n = times.fetch_add(1, Ordering::Relaxed) + 1;
    coroq_hle::split_proof::fact(|| what.to_owned());
    let frames = if switches().fallback { whole.ask() } else { 0 };
    if n == 1 || n.is_power_of_two() {
        let next = match frames {
            0 => "the next frames keep their parts (COROQ_SPLIT_FALLBACK=0)".to_owned(),
            u32::MAX => "the phase stays whole for this session".to_owned(),
            n => format!("the phase stays whole for {n} frames"),
        };
        tracing::warn!("render phases: {what} ({n} so far); {next}");
    }
}

pub(super) fn told(what: &str) {
    const LINES_MOST: u64 = 40;
    static LINES: AtomicU64 = AtomicU64::new(0);
    coroq_hle::split_proof::fact(|| what.to_owned());
    if LINES.fetch_add(1, Ordering::Relaxed) < LINES_MOST {
        tracing::warn!("render phases: {what}");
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
        (ROLE_A, 4) => A1_BEGAN | FIRST_BOUND,
        (ROLE_A, _) => A1_BEGAN | FIRST_BOUND | SECOND_BOUND | WRITTEN,
        (ROLE_A2, _) => A2_BEGAN | SECOND_BOUND | WRITTEN,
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
    MARKS.mark(WRITTEN | SECOND_BOUND);
}

fn wait_for(any_of: u8, maker: u8, (profile, on): (&AtomicU64, For), late: &AtomicU64, what: &str) {
    if MARKS.has(any_of) {
        return;
    }
    let start = sync::now_us();
    let in_time = MARKS.wait(sync::MY_EPOCH.with(Cell::get), any_of, maker, UNSTARTED_MOST);
    sync::blocked(start, profile, on);
    if !in_time {
        went_on(&LIGHTING_WHOLE, late, what, UNSTARTED_MOST);
    }
}

pub(super) fn a1_leaves() {
    static LATE: AtomicU64 = AtomicU64::new(0);
    MARKS.mark(FIRST_BOUND);
    if switches().a1_after_writes {
        wait_for(
            WRITTEN,
            A2_BEGAN,
            (&sync::PROFILE_A_WAIT_US, For::Writes),
            &LATE,
            "lighting part A1 ended ahead of the buffers part A2 writes, A2 not started,",
        );
    }
}

fn awaited(role: u8, tier: u8, block: usize) -> Option<(u8, u8)> {
    match (block, role) {
        (_, 0 | ROLE_A) => None,
        (FIRST_BLOCK, _) => Some((FIRST_BOUND, A1_BEGAN)),
        (SECOND_BLOCK, r) if r != ROLE_A2 => Some((SECOND_BOUND, if tier == 4 { A2_BEGAN } else { A1_BEGAN })),
        _ => None,
    }
}

fn bound_mark(role: u8, block: usize) -> u8 {
    match (block, role) {
        (FIRST_BLOCK, ROLE_A) => FIRST_BOUND,
        (SECOND_BLOCK, ROLE_A | ROLE_A2) => SECOND_BOUND,
        _ => 0,
    }
}

fn before_first_bind(role: u8, block: usize) {
    static LATE: AtomicU64 = AtomicU64::new(0);
    let Some((any_of, maker)) = awaited(role, LIGHT_PART_TIER.with(Cell::get), block) else {
        return;
    };
    let profile = match role {
        ROLE_A2 => &sync::PROFILE_A2_WAIT_US,
        ROLE_B => &sync::PROFILE_B_WAIT_US,
        _ => &sync::PROFILE_C_WAIT_US,
    };
    let told = (profile, For::Table(block));
    wait_for(any_of, maker, told, &LATE, "a lighting part filled a shared table ahead of the part before it, not started,");
}

pub(in crate::hooks) fn first_bind<R>(block: usize, bind: impl FnOnce() -> R) -> R {
    coroq_hle::split_proof::filling(block);
    let role = LIGHT_ROLE.with(Cell::get);
    if role == 0 {
        return bind();
    }
    if switches().blocks_in_order && !coroq_hle::table_binds::binding() {
        before_first_bind(role, block);
    }
    let bind = || {
        waits::lock_asked();
        bind()
    };
    let bound = if (role, block) == (ROLE_A2, SECOND_BLOCK) { left::table_in_order(bind) } else { bind() };
    let mark = bound_mark(role, block);
    if mark != 0 {
        MARKS.mark(mark);
    }
    bound
}

pub(super) fn says(s: &Switches) -> String {
    format!(
        "A1 leaves once A2 has written the buffers they share: {} (COROQ_LIGHTING_A1_AFTER_WRITES), the two tables only \
         the lighting fills are filled by the part that does it in the whole phase: {} (COROQ_LIGHTING_BLOCKS_IN_ORDER), \
         each part starts with the constants of the whole phase: {} (COROQ_LIGHTING_PART_CONSTANTS), a view an earlier \
         part left bound is read as it left it: {} (COROQ_SPLIT_LEFT_BOUND), whole phases after a wait that met its \
         limit: {} (COROQ_SPLIT_FALLBACK)",
        s.a1_after_writes, s.blocks_in_order, s.part_constants, s.left_bound, s.fallback
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use super::super::{ROLE_C, sites};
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
        marks.mark(SECOND_BOUND);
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
        assert!(marks.wait(2, FIRST_BOUND, A1_BEGAN, Duration::ZERO), "the wait of another set ends at once");
    }

    #[test]
    fn a_new_set_forgets_the_marks_and_frees_the_last_one() {
        let marks = Arc::new(Marks::new());
        assert!(marks.has(WRITTEN), "nothing waits before the first set");
        marks.start(1);
        marks.mark(A1_BEGAN);
        let old = waiting(&marks, 1, FIRST_BOUND, A1_BEGAN, Duration::ZERO);
        thread::sleep(Duration::from_millis(10));
        marks.start(2);
        assert!(old.join().unwrap());
        assert!(!marks.has(A1_BEGAN | FIRST_BOUND));
    }

    #[test]
    fn each_table_waits_for_the_part_that_fills_it_in_the_whole_phase() {
        assert_eq!(awaited(ROLE_A2, 4, FIRST_BLOCK), Some((FIRST_BOUND, A1_BEGAN)));
        assert_eq!(awaited(ROLE_B, 4, FIRST_BLOCK), Some((FIRST_BOUND, A1_BEGAN)));
        assert_eq!(awaited(ROLE_B, 4, SECOND_BLOCK), Some((SECOND_BOUND, A2_BEGAN)));
        assert_eq!(awaited(ROLE_B, 3, SECOND_BLOCK), Some((SECOND_BOUND, A1_BEGAN)), "in fewer parts A does A2's work");
        for role in [0, ROLE_A] {
            for block in [FIRST_BLOCK, SECOND_BLOCK] {
                assert_eq!(awaited(role, 4, block), None, "the first part and the whole phase never wait");
            }
        }
        assert_eq!(awaited(ROLE_A2, 4, SECOND_BLOCK), None);
        assert_eq!(awaited(ROLE_C, 4, 0x22), None);
        assert_eq!(bound_mark(ROLE_A, FIRST_BLOCK), FIRST_BOUND);
        assert_eq!([ROLE_A, ROLE_A2].map(|r| bound_mark(r, SECOND_BLOCK)), [SECOND_BOUND; 2]);
        assert_eq!([0, ROLE_B, ROLE_C].map(|r| bound_mark(r, SECOND_BLOCK) | bound_mark(r, FIRST_BLOCK)), [0; 3]);
    }

    #[test]
    fn a_part_that_ends_leaves_no_other_waiting() {
        assert_eq!(left_marks(ROLE_A, 4) & WRITTEN, 0, "A1's end does not stand for A2's writes");
        let all = left_marks(ROLE_A, 4) | left_marks(ROLE_A2, 4);
        assert_eq!(all, A1_BEGAN | A2_BEGAN | WRITTEN | FIRST_BOUND | SECOND_BOUND);
        assert_eq!(left_marks(ROLE_A, 3) | A2_BEGAN, all);
        assert_eq!([0, ROLE_B, ROLE_C].map(|r| left_marks(r, 4)), [0; 3]);
    }

    #[test]
    fn a1_holds_no_table_back_while_it_waits_for_the_writes() {
        start(11);
        began(ROLE_A);
        began(ROLE_A2);
        let a1 = thread::spawn(|| {
            sync::MY_EPOCH.with(|e| e.set(11));
            a1_leaves();
        });
        assert!(MARKS.wait(11, FIRST_BOUND, A1_BEGAN, Duration::ZERO));
        assert!(!a1.is_finished());
        written();
        a1.join().unwrap();
    }

    #[test]
    fn a_table_bound_while_another_is_filled_waits_for_no_part() {
        assert!(!coroq_hle::table_binds::binding());
        assert!(coroq_hle::table_binds::first_bind(0x30, coroq_hle::table_binds::binding));
        assert!(!coroq_hle::table_binds::binding());
    }

    #[test]
    fn a_wait_that_met_its_limit_keeps_the_phase_whole_longer_each_time() {
        let whole = Whole::new();
        assert!(!whole.holds());
        assert_eq!(whole.ask(), 600);
        assert_eq!(whole.ask(), 600, "asked again in the same frame, it counts once");
        assert_eq!((0..700).filter(|_| whole.holds()).count(), 600);
        assert_eq!(whole.ask(), 1200);
        assert_eq!((0..1300).filter(|_| whole.holds()).count(), 1200);
        for _ in 0..6 {
            whole.ask();
            while whole.holds() {}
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

    #[test]
    fn the_two_tables_are_first_bound_by_the_parts_the_marks_name() {
        const BINDS: usize = 0x052D_22E0;
        let first = (0x015B_4B7B, [0xE8, 0x60, 0x20, 0xFB, 0x01]);
        let binds = [
            (0x0356_77F8, [0xE8, 0xE3, 0xAA, 0xD6, 0x01], (0x0356_77F0, FIRST_BLOCK as u8)),
            (0x015B_5787, [0xE8, 0x54, 0xCB, 0xD1, 0x03], (0x015B_5782, SECOND_BLOCK as u8)),
            (0x015B_5E08, [0xE8, 0xD3, 0xC4, 0xD1, 0x03], (0x015B_5E03, SECOND_BLOCK as u8)),
        ];
        for (rva, call, (names, block)) in binds {
            title_image::assert_holds(rva, &call);
            title_image::assert_holds(names, &[0xBA, block, 0, 0, 0]);
            assert_eq!(title_image::aims_at(rva, &call, 1, 0), BINDS, "title+{rva:#x}");
        }
        title_image::assert_holds(first.0, &first.1);
        assert_eq!(title_image::aims_at(first.0, &first.1, 1, 0), 0x0356_6BE0);
        assert_eq!(first.0, sites::LIGHT_3F.rva + 10, "the first thing part A1 does");
        assert!((sites::LIGHTING_A2_START..sites::LIGHT_47.rva).contains(&binds[1].0));
        assert!((sites::LIGHTING_B_START..sites::LIGHT_49B.rva).contains(&binds[2].0));
        assert_eq!(title_image::BUILD, sites::RETAIL);
    }
}
