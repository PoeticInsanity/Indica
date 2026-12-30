// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_base::logging::PRECOMPILE;
use coroq_hle::modules::graphics::d3d12x::offline;

use super::workers::Split;

const SWITCH: &str = "COROQ_PRECOMPILE_BY_FREE_MEMORY";
const ALONE_SWITCH: &str = "COROQ_PRECOMPILE_ALONE";
const FIRST_PROCESS_MB: u64 = 1_536;
const WORKER_MB: u64 = 900;
const COMPILE_MB: u64 = 350;
const COMPILES: usize = 4;
const FEWEST_WORKERS: usize = 2;
const MOST_KEPT_MB: u64 = 4_096;

fn alone_switch(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn worker_mb(compiles: usize) -> u64 {
    WORKER_MB + compiles as u64 * COMPILE_MB
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Room {
    free_mb: u64,
    left_to_reserve_mb: u64,
    pub(super) kept_mb: u64,
}

fn switch(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

impl Room {
    pub(super) fn now() -> Option<Self> {
        switch(std::env::var(SWITCH).ok().as_deref()).then(|| {
            Self::of(offline::total_memory_mb(), offline::free_memory_mb(), offline::memory_left_to_reserve_mb())
        })
    }

    fn of(total_mb: u64, free_mb: u64, left_to_reserve_mb: u64) -> Self {
        let kept_mb = (total_mb / 8).min(free_mb / 4).clamp(offline::KEPT_FREE_MB, MOST_KEPT_MB);
        Self { free_mb, left_to_reserve_mb, kept_mb }
    }

    fn workers(self, compiles: usize) -> usize {
        let room_mb = self.free_mb.min(self.left_to_reserve_mb).saturating_sub(self.kept_mb + FIRST_PROCESS_MB);
        usize::try_from(room_mb / worker_mb(compiles)).unwrap_or(usize::MAX)
    }

    fn fits(self, split: Split, most_threads: usize) -> (Split, usize) {
        let compiles = most_threads.div_ceil(split.procs).clamp(1, COMPILES);
        let procs = self.workers(compiles).max(FEWEST_WORKERS).min(split.procs);
        (Split { procs, ..split }, compiles)
    }

    fn alone(self) -> bool {
        self.workers(1) < FEWEST_WORKERS
    }

    pub(super) fn held(self, split: Split, most_threads: usize) -> Split {
        if split.procs > 1 && alone_switch(std::env::var(ALONE_SWITCH).ok().as_deref()) && self.alone() {
            tracing::info!(
                target: PRECOMPILE,
                free_mb = self.free_mb,
                left_to_reserve_mb = self.left_to_reserve_mb,
                kept_mb = self.kept_mb,
                "precompile: this process alone in place of {} workers: with {} MB free and {} MB to reserve, {} MB of \
                 the least kept for the PC, {FEWEST_WORKERS} workers beside it could not make a pipeline each \
                 ({FIRST_PROCESS_MB} MB for this process, {} MB for each of them) ({ALONE_SWITCH}=1; off by default)",
                split.procs,
                self.free_mb,
                self.left_to_reserve_mb,
                self.kept_mb,
                worker_mb(1)
            );
            return Split { procs: 1, ..split };
        }
        let (held, compiles) = self.fits(split, most_threads);
        tracing::info!(
            target: PRECOMPILE,
            procs = held.procs,
            without_it = split.procs,
            free_mb = self.free_mb,
            left_to_reserve_mb = self.left_to_reserve_mb,
            kept_mb = self.kept_mb,
            "precompile: {} worker processes of the {} this processor would take, for the memory at the start: {} MB \
             free, {} MB to reserve, {} MB of the least kept for the PC, {FIRST_PROCESS_MB} MB for this process, {} MB \
             for each worker with {compiles} compiles at once; the {} threads together stay, and the memory free holds \
             them back while they work ({SWITCH}=0: the processor's count whatever is free, and as little kept as \
             before)",
            held.procs,
            split.procs,
            self.free_mb,
            self.left_to_reserve_mb,
            self.kept_mb,
            worker_mb(compiles),
            held.threads
        );
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::precompile::workers::default_split;

    const ENOUGH_TO_RESERVE_MB: u64 = 200_000;

    fn at_first(gb: u64, cores: usize, free_mb: u64) -> (usize, u64) {
        let logical = cores * 2;
        let usable_mb = gb * 1_024 - 400;
        let split = default_split(logical, Some(usable_mb >> 10));
        let every = split.threads.max(if gb <= 24 { logical } else { 0 });
        let room = Room::of(usable_mb, free_mb, ENOUGH_TO_RESERVE_MB);
        let (held, _) = room.fits(Split { threads: every, ..split }, every);
        assert_eq!(held.threads, every, "the threads together never change");
        (held.procs, room.kept_mb)
    }

    #[test]
    fn as_many_workers_as_the_memory_free_holds_beside_what_the_pc_keeps() {
        for (gb, cores, before, by_free) in [
            (16, 6, 2, [(4_000, 2, 2_048), (7_000, 2, 2_048), (11_000, 2, 2_048)]),
            (16, 8, 2, [(4_000, 2, 2_048), (7_000, 2, 2_048), (11_000, 2, 2_048)]),
            (16, 16, 2, [(4_000, 2, 2_048), (7_000, 2, 2_048), (11_000, 2, 2_048)]),
            (24, 6, 3, [(6_000, 2, 2_048), (12_000, 3, 3_000), (18_000, 3, 3_022)]),
            (24, 8, 3, [(6_000, 2, 2_048), (12_000, 3, 3_000), (18_000, 3, 3_022)]),
            (24, 16, 3, [(6_000, 2, 2_048), (12_000, 3, 3_000), (18_000, 3, 3_022)]),
            (32, 6, 3, [(8_000, 2, 2_048), (18_300, 3, 4_046), (27_000, 3, 4_046)]),
            (32, 8, 4, [(8_000, 2, 2_048), (18_300, 4, 4_046), (27_000, 4, 4_046)]),
            (32, 16, 8, [(8_000, 2, 2_048), (18_300, 5, 4_046), (27_000, 8, 4_046)]),
            (64, 6, 3, [(8_000, 2, 2_048), (24_000, 3, 4_096), (50_000, 3, 4_096)]),
            (64, 8, 4, [(8_000, 2, 2_048), (24_000, 4, 4_096), (50_000, 4, 4_096)]),
            (64, 16, 8, [(8_000, 2, 2_048), (24_000, 7, 4_096), (50_000, 8, 4_096)]),
        ] {
            for (free_mb, procs, kept_mb) in by_free {
                let logical = cores * 2;
                assert_eq!(default_split(logical, Some(gb - 1)).procs, before, "{gb} GB, {cores} cores, before");
                let now = at_first(gb, cores, free_mb);
                assert_eq!(now, (procs, kept_mb), "{gb} GB, {cores} cores, {free_mb} MB free");
            }
        }
    }

    #[test]
    fn a_pc_with_room_for_every_worker_keeps_them_all() {
        for gb in [16, 24, 32, 64, 128] {
            for cores in [4, 6, 8, 12, 16, 32] {
                let split = default_split(cores * 2, Some(gb - 1));
                let room_mb = MOST_KEPT_MB + FIRST_PROCESS_MB + split.procs as u64 * worker_mb(COMPILES);
                for free_mb in [room_mb, room_mb + 5_000, 120_000] {
                    assert_eq!(at_first(gb, cores, free_mb).0, split.procs, "{gb} GB, {cores} cores, {free_mb} MB free");
                }
            }
        }
    }

    #[test]
    fn this_process_alone_only_where_two_workers_beside_it_could_not_make_a_pipeline_each() {
        let alone = |gb: u64, free_mb, left_mb| Room::of(gb * 1_024 - 400, free_mb, left_mb).alone();
        for gb in [16, 24, 32, 64] {
            let two_mb = offline::KEPT_FREE_MB + FIRST_PROCESS_MB + 2 * worker_mb(1);
            assert_eq!(two_mb, 6_084);
            for (free_mb, expected) in [(2_000, true), (5_000, true), (6_083, true), (6_084, false), (8_000, false)] {
                assert_eq!(alone(gb, free_mb, ENOUGH_TO_RESERVE_MB), expected, "{gb} GB, {free_mb} MB free");
                assert_eq!(alone(gb, free_mb.max(6_084), free_mb), expected, "{gb} GB, {free_mb} MB to reserve");
            }
        }
        assert!(!alone_switch(None) && !alone_switch(Some("0")) && alone_switch(Some(" 1 ")));
    }

    #[test]
    fn what_can_still_be_reserved_bounds_the_workers_as_the_memory_free_does() {
        let split = Split { procs: 8, threads: 32 };
        let workers = |left_mb| Room::of(32_368, 28_000, left_mb).fits(split, 32).0.procs;
        assert_eq!([60_000, 28_000, 18_300, 9_000].map(workers), [8, 8, 5, 2]);
    }

    #[test]
    fn a_split_smaller_than_two_and_a_few_threads_each_are_left_as_they_are() {
        let room = Room::of(32_368, 18_300, ENOUGH_TO_RESERVE_MB);
        assert_eq!(room.fits(Split { procs: 2, threads: 2 }, 2), (Split { procs: 2, threads: 2 }, 1));
        assert_eq!(room.fits(Split { procs: 8, threads: 16 }, 16), (Split { procs: 7, threads: 16 }, 2));
        assert_eq!(room.fits(Split { procs: 8, threads: 16 }, 32), (Split { procs: 5, threads: 16 }, 4));
        assert!(switch(None) && switch(Some("1")) && !switch(Some(" 0 ")));
    }
}
