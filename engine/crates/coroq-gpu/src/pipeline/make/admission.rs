// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::headroom::Sample;
use super::workers::{CRITICAL_MB, FLOOR_LOW_MB, FLOOR_RESUME_MB};

const FREE_MB_PER_WORKER: u64 = 1536;

#[derive(Clone, Copy, Debug)]
pub(super) struct Rule {
    pub(super) free_mb: u64,
    pub(super) kept_mb: u64,
    pub(super) least: usize,
    pub(super) most: usize,
    pub(super) bound: Option<usize>,
}

impl Rule {
    pub(super) fn by_memory(&self, allowed: usize) -> usize {
        super::next_workers(allowed, self.free_mb, self.kept_mb, super::MB_PER_WORKER, self.least, self.most)
    }

    fn step(&self, allowed: usize) -> usize {
        super::within_commit(self.by_memory(allowed), self.bound)
    }

    fn fit(&self, seen: Sample) -> usize {
        let beside_kept = self.free_mb.saturating_sub(self.kept_mb) / super::MB_PER_WORKER;
        let shares = beside_kept.min(seen.available_mb.min(seen.margin_mb) / FREE_MB_PER_WORKER);
        let fit = usize::try_from(shares).unwrap_or(usize::MAX).min(self.most);
        super::within_commit(fit.max(1), self.bound)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Budget,
    Freed,
}

pub(super) struct Admission {
    at: Instant,
    plain: usize,
    allowed: usize,
    generation: u64,
    critical: bool,
}

impl Admission {
    pub(super) fn new(start: usize, at: Instant) -> Self {
        Self { at, plain: start, allowed: start, generation: 0, critical: false }
    }

    pub(super) fn allowed(&self) -> usize {
        self.allowed
    }

    pub(super) fn turns_critical(&mut self, seen: Option<Sample>) -> bool {
        let bar = if self.critical { FLOOR_LOW_MB } else { CRITICAL_MB };
        let critical = seen.is_some_and(|s| s.tighter_mb() < bar);
        !std::mem::replace(&mut self.critical, critical) && critical
    }

    pub(super) fn forced(&self, asked: usize, floor: bool) -> usize {
        if self.critical {
            1
        } else if floor {
            super::workers::under_floor(asked, asked)
        } else {
            asked
        }
    }

    pub(super) fn measure(
        &mut self,
        now: Instant,
        seen: Option<Sample>,
        floor: bool,
        held: impl FnOnce(usize) -> usize,
        rule: impl FnOnce() -> Rule,
    ) -> Option<Change> {
        if floor || self.critical {
            let held = if self.critical { 1 } else { held(self.plain) };
            (self.at, self.plain, self.allowed) = (now, held, held);
            return None;
        }
        let before = self.allowed;
        if seen.is_none() {
            self.allowed = self.plain;
        }
        let short = seen.is_some_and(|s| s.tighter_mb() < FLOOR_RESUME_MB);
        let due = now.saturating_duration_since(self.at) >= super::MEMORY_EVERY;
        let freed = seen.filter(|s| !short && s.generation != self.generation);
        let mut change = Change::Budget;
        if due || freed.is_some() {
            let rule = rule();
            if due {
                self.at = now;
                self.plain = rule.step(self.plain);
                self.allowed = rule.step(self.allowed);
            }
            if let Some(seen) = freed {
                self.generation = seen.generation;
                let fit = rule.fit(seen);
                if fit > self.allowed {
                    self.allowed = fit;
                    change = Change::Freed;
                }
            }
        }
        if short {
            self.allowed = self.allowed.min(self.plain);
        }
        (self.allowed != before).then_some(change)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::workers::{
        LEAST_WORKERS, SMALL_PC_WORKERS, commit_bound, floor_holds, held_at_work, least_at_work, least_budget_mb,
        ram_weight,
    };
    use super::super::{MB_KEPT_FREE, MB_KEPT_FREE_SMALL, MB_PER_WORKER, MEMORY_EVERY, next_workers, within_commit};
    use super::*;
    use crate::memory::commit::pcs::{CASES, Case};
    use crate::memory::commit::{self, Caps, Room};

    const COMMIT_MB: u64 = 58_161;
    const POLL: Duration = Duration::from_millis(100);

    struct Pc {
        kept_mb: u64,
        most: usize,
        physical: bool,
        small: bool,
        now: Instant,
        floor: bool,
        bound: usize,
        admission: Admission,
        before: (Instant, usize),
    }

    impl Pc {
        fn new(kept_mb: u64, most: usize, free_mb: u64, small: bool) -> Self {
            let now = Instant::now();
            let mut pc = Self {
                kept_mb,
                most,
                physical: true,
                small,
                now,
                floor: false,
                bound: 0,
                admission: Admission::new(1, now),
                before: (now, 1),
            };
            let start = pc.start(free_mb);
            pc.bound = pc.worker_bound(free_mb, COMMIT_MB).0;
            pc.admission = Admission::new(start, now);
            pc.before = (now, start);
            pc
        }

        fn worker_bound(&self, available_mb: u64, margin_mb: u64) -> (usize, u64) {
            Caps::of(Room { available_mb, margin_mb, ..Room::UNKNOWN }, self.physical)
                .worker_bound_over(self.kept_mb, least_budget_mb(self.small, true, available_mb))
        }

        fn start(&self, free_mb: u64) -> usize {
            let by_memory = (free_mb.saturating_sub(self.kept_mb) / MB_PER_WORKER) as usize;
            within_commit(by_memory.clamp(2, 32), Some(self.worker_bound(free_mb, COMMIT_MB).0)).min(self.most)
        }

        fn measure(
            &mut self,
            after: Duration,
            free_mb: u64,
            margin_mb: u64,
            generation: Option<u64>,
        ) -> Option<Change> {
            self.now += after;
            let ram_weight = ram_weight(self.small);
            self.floor = floor_holds(self.floor, free_mb * ram_weight, margin_mb);
            let (plain, budget_mb) = self.worker_bound(free_mb, margin_mb);
            let (physical, small, most) = (self.physical, self.small, self.most);
            let held = |allowed| {
                let held = held_at_work(small, allowed, most);
                if physical { held.min(plain) } else { held }
            };
            let bound = commit_bound(self.bound, plain, budget_mb, commit::MB_PER_WORKER);
            let least = least_at_work(small, true);
            let rule = Rule { free_mb, kept_mb: self.kept_mb, least, most, bound: Some(bound) };
            let due = self.now - self.before.0 >= MEMORY_EVERY;
            if self.floor {
                self.before = (self.now, held(self.before.1));
            } else if due {
                let next = next_workers(self.before.1, free_mb, self.kept_mb, MB_PER_WORKER, least, most);
                self.before = (self.now, within_commit(next, Some(bound)));
                self.bound = bound;
            }
            let seen =
                generation.map(|generation| Sample { available_mb: free_mb, margin_mb, generation, ram_weight });
            self.admission.turns_critical(seen);
            self.admission.measure(self.now, seen, self.floor, held, || rule)
        }

        fn see(&mut self, after: Duration, free_mb: u64, generation: u64) -> usize {
            self.measure(after, free_mb, COMMIT_MB, Some(generation));
            self.admission.allowed()
        }
    }

    fn pc_32_gb(free_mb: u64) -> Pc {
        Pc::new(MB_KEPT_FREE, 8, free_mb, false)
    }

    fn pc_16_gb(free_mb: u64) -> Pc {
        Pc::new(MB_KEPT_FREE_SMALL, 8, free_mb, true)
    }

    fn pc_16_gb_switched_off(free_mb: u64) -> Pc {
        Pc::new(MB_KEPT_FREE_SMALL, 8, free_mb, false)
    }

    const OLD_RULE: [fn(u64) -> Pc; 2] = [pc_16_gb_switched_off, pc_32_gb];

    fn walk(from: u64) -> impl Iterator<Item = (Duration, u64, u64)> {
        let mut seed = from;
        let mut free = 9000u64;
        std::iter::repeat_with(move || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let draw = seed >> 33;
            free = match draw % 16 {
                0 => draw % 2000,
                1 => 3000 + draw % 14_000,
                _ => (free + draw % 1200).saturating_sub(600),
            };
            (Duration::from_millis(50 + draw % 900), free, 1500 + draw % 30_000)
        })
    }

    #[test]
    fn a_trim_that_gives_memory_back_lets_the_workers_in_at_once() {
        let mut pc = pc_32_gb(382);
        assert_eq!(pc.admission.allowed(), 1);
        assert_eq!(pc.see(POLL, 382, 0), 1);
        assert_eq!(pc.see(Duration::from_secs(3), 400, 0), 1);
        assert_eq!(pc.measure(POLL, 11_348, COMMIT_MB, Some(1)), Some(Change::Freed));
        assert_eq!(pc.admission.allowed(), 7);
        assert_eq!(pc.before.1, 1, "one more every two seconds without it");
        assert_eq!(pc.see(MEMORY_EVERY, 11_348, 1), 8);
        assert_eq!(pc.see(MEMORY_EVERY, 60_000, 2), 8, "never past the workers started");
    }

    #[test]
    fn workers_stay_held_while_memory_is_short_whatever_was_trimmed() {
        let mut pc = pc_32_gb(382);
        for (generation, free) in [(1, 1023), (2, 2048), (3, 3071)] {
            assert_eq!(pc.see(POLL, free, generation), 1);
        }
        pc.measure(POLL, 12_000, 3071, Some(4));
        assert_eq!(pc.admission.allowed(), 1, "commit counts as much as RAM");
        assert_eq!(pc.see(POLL, 6656, 4), 4, "the trim counts once memory is really back");
        assert_eq!(pc.see(POLL, 6656, 4), 4);
    }

    #[test]
    fn a_healthy_pc_of_16_gb_keeps_four_at_work_while_the_title_waits() {
        for Case { name, room, pressed, short, .. } in CASES.into_iter().filter(|c| c.room.total_mb < 17_000) {
            let mut pc = pc_16_gb(6000);
            let mut off = pc_16_gb_switched_off(6000);
            for _ in 0..20 {
                pc.measure(MEMORY_EVERY, room.available_mb, room.margin_mb, Some(0));
                off.measure(MEMORY_EVERY, room.available_mb, room.margin_mb, Some(0));
            }
            let (now, before) = (pc.admission.allowed(), off.admission.allowed());
            if pressed || short {
                assert!(now <= LEAST_WORKERS, "{name}: {now}");
            } else if room.available_mb >= 1024 {
                assert!(now >= SMALL_PC_WORKERS, "{name}: {now}");
            }
            assert!(now >= before, "{name}: {now} for {before}");
            assert!(room.available_mb > 3000 || before == 1, "{name}: {before} with the old lines");
        }
    }

    #[test]
    fn the_lines_of_free_ram_are_halved_on_16_gb_and_those_of_commit_are_not() {
        let steps = |free_and_margin: &[(u64, u64)]| {
            let mut pc = pc_16_gb(6000);
            free_and_margin
                .iter()
                .map(|&(free, margin)| {
                    pc.measure(MEMORY_EVERY, free, margin, Some(0));
                    pc.admission.allowed()
                })
                .collect::<Vec<_>>()
        };
        let free = [1024, 1023, 512, 511, 1023, 1024, 1535, 1536].map(|mb| (mb, COMMIT_MB));
        assert_eq!(steps(&free), [4, 2, 2, 1, 1, 2, 2, 4]);
        let margin = [2048, 2047, 1024, 1023, 2047, 2048, 3071, 3072].map(|mb| (12_000, mb));
        assert_eq!(steps(&margin), [4, 2, 2, 1, 1, 2, 2, 4]);
    }

    #[test]
    fn a_trim_lets_in_no_more_than_a_start_or_the_free_memory_would() {
        for new in [pc_16_gb as fn(u64) -> Pc, pc_16_gb_switched_off, pc_32_gb] {
            for free in (3072..40_000).step_by(64) {
                let mut pc = new(382);
                pc.see(POLL, 382, 0);
                let let_in = pc.see(POLL, free, 1);
                assert!(let_in <= pc.start(free).max(1), "{free} MB: {let_in}");
                assert!(let_in as u64 <= free / FREE_MB_PER_WORKER, "{free} MB: {let_in}");
            }
        }
        assert_eq!(pc_16_gb_switched_off(382).see(POLL, 4608, 1), 2);
        assert_eq!(pc_16_gb_switched_off(382).see(POLL, 9216, 1), 6);
        assert_eq!(pc_16_gb(382).see(POLL, 9216, 1), 6);
        let mut busy = pc_32_gb(30_000);
        assert_eq!(busy.see(POLL, 6000, 1), 8, "those at work already are not fitted to the rest");
    }

    #[test]
    fn critical_memory_leaves_one_worker_at_once_and_is_told_once() {
        let seen = |available_mb, margin_mb| Some(Sample { available_mb, margin_mb, generation: 0, ram_weight: 1 });
        for physical in [true, false] {
            let mut pc = pc_32_gb(30_000);
            pc.physical = physical;
            assert_eq!(pc.see(POLL, 30_000, 0), 8);
            assert_eq!(pc.see(POLL, CRITICAL_MB, 0), if physical { 1 } else { 2 });
            assert_eq!(pc.see(POLL, CRITICAL_MB - 1, 0), 1);
            assert_eq!(pc.admission.forced(12, true), 1);
        }
        let mut admission = Admission::new(8, Instant::now());
        let told = [(1024, false), (1023, true), (600, false), (2047, false), (2048, false), (900, true)];
        for (available, told) in told {
            assert_eq!(admission.turns_critical(seen(available, COMMIT_MB)), told, "{available} MB");
        }
        assert!(!admission.turns_critical(None), "the world keeps its own rule");
        assert!(admission.turns_critical(seen(12_000, 1000)));
        assert!(!admission.turns_critical(None));
        assert_eq!((admission.forced(12, true), admission.forced(12, false)), (2, 12));
    }

    #[test]
    fn short_memory_takes_back_what_a_trim_let_in() {
        for (new, short) in [(pc_16_gb as fn(u64) -> Pc, 1023), (pc_16_gb_switched_off, 3071)] {
            let mut pc = new(382);
            pc.see(POLL, 382, 0);
            assert_eq!(pc.see(POLL, 9216, 1), 6);
            assert_eq!(pc.see(MEMORY_EVERY, 9216, 1), 7);
            assert_eq!(pc.see(POLL, short, 1), 2);
            assert_eq!(pc.admission.allowed(), pc.before.1);
            assert_eq!(pc.see(POLL, 9216, 1), 2, "back at once only after another trim");
            assert_eq!(pc.see(POLL, 9216, 2), 6);
        }
    }

    #[test]
    fn switched_off_the_old_rule_is_unchanged() {
        for (at, new) in OLD_RULE.into_iter().enumerate() {
            let mut pc = new(9000);
            for (after, free, margin) in walk(at as u64 + 1).take(20_000) {
                pc.measure(after, free, margin, None);
                assert_eq!(pc.admission.allowed(), pc.before.1);
            }
        }
    }

    #[test]
    fn without_a_trim_the_recovery_only_answers_critical_memory() {
        for (at, new) in OLD_RULE.into_iter().enumerate() {
            let mut pc = new(9000);
            for (after, free, margin) in walk(at as u64 + 3).take(20_000) {
                pc.measure(after, free, margin, Some(0));
                assert_eq!(pc.admission.allowed(), pc.before.1);
            }
        }
    }

    #[test]
    fn trims_only_ever_add_workers_and_never_while_memory_is_short() {
        let mut let_in = 0;
        for (at, new) in OLD_RULE.into_iter().enumerate() {
            let mut pc = new(9000);
            for (turn, (after, free, margin)) in walk(at as u64 + 5).take(20_000).enumerate() {
                pc.measure(after, free, margin, Some(turn as u64 / 7));
                let (allowed, old) = (pc.admission.allowed(), pc.before.1);
                assert!((old..=8).contains(&allowed));
                assert!(free.min(margin) >= FLOOR_RESUME_MB || allowed == old);
                let_in += usize::from(allowed > old);
            }
            pc.measure(POLL, 12_000, COMMIT_MB, None);
            assert_eq!(pc.admission.allowed(), pc.before.1, "the world starts on the old rule");
        }
        assert!(let_in > 1000);
    }
}
