// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::CpuSet;

pub fn holding(threads: usize) -> usize {
    let mask = super::affinity().map_or(0, |(process, _)| process);
    let defaults = super::default_cpu_set_ids().unwrap_or_default();
    pairs_of(&super::system_cpu_sets(), mask, &defaults, super::offload(), threads)
}

fn pairs_of(sets: &[CpuSet], mask: usize, defaults: &[u32], elsewhere: u64, threads: usize) -> usize {
    if threads == 0 || sets.iter().any(|set| set.group != 0) {
        return 0;
    }
    let title = |set: &&CpuSet| set.allowed(mask, defaults) && set.index < 64 && elsewhere >> set.index & 1 == 0;
    let fastest = sets.iter().filter(title).map(|set| set.class).max();
    let mut cores: Vec<(u8, usize)> = Vec::new();
    for set in sets.iter().filter(title).filter(|set| Some(set.class) == fastest) {
        let processor = 1 << set.index;
        match cores.iter_mut().find(|(core, _)| *core == set.core) {
            Some((_, both)) => *both |= processor,
            None => cores.push((set.core, processor)),
        }
    }
    let whole = cores.len();
    cores.retain(|(_, both)| both.count_ones() == 2);
    cores.sort_unstable();
    let taken = threads.div_ceil(2);
    if cores.len() < whole || 2 * taken > whole {
        return 0;
    }
    cores.iter().rev().take(taken).fold(0, |all, (_, both)| all | both)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn processors(cores: u8, threads: u8, class: u8, from: u8) -> impl Iterator<Item = CpuSet> {
        (0..cores * threads).map(move |at| CpuSet {
            id: 0x100 + u32::from(from + at),
            group: 0,
            index: from + at,
            core: from + at / threads * threads,
            class,
            cache: 0,
            parked: false,
            rank: 0,
        })
    }

    fn pairs(sets: &[CpuSet], threads: usize) -> usize {
        pairs_of(sets, 0, &[], 0, threads)
    }

    #[test]
    fn the_threads_go_two_by_two_on_the_last_cores_and_leave_at_least_as_many() {
        let eight: Vec<CpuSet> = processors(8, 2, 0, 0).collect();
        assert_eq!([8, 7, 6, 1, 0].map(|threads| pairs(&eight, threads)), [0xFF00, 0xFF00, 0xFC00, 0xC000, 0]);
        let six: Vec<CpuSet> = processors(6, 2, 0, 0).collect();
        assert_eq!([6, 5, 7, 8].map(|threads| pairs(&six, threads)), [0xFC0, 0xFC0, 0, 0], "half of the cores at most");
        assert_eq!(pairs(&[], 8), 0);
    }

    #[test]
    fn they_stay_on_the_fast_cores_of_the_title() {
        let two_halves: Vec<CpuSet> = processors(16, 2, 0, 0).collect();
        assert_eq!(pairs_of(&two_halves, 0, &[], 0xFFFF_0000, 8), 0xFF00);
        assert_eq!(pairs_of(&two_halves, 0xFFFF, &[], 0, 8), 0xFF00);
        let hybrid: Vec<CpuSet> = processors(8, 2, 1, 0).chain(processors(8, 1, 0, 16)).collect();
        assert_eq!(pairs(&hybrid, 8), 0xFF00);
        assert_eq!(pairs(&hybrid, 10), 0);
        let named: Vec<u32> = (0..12).map(|at| 0x100 + at).collect();
        assert_eq!(pairs_of(&two_halves, 0, &named, 0, 6), 0xFC0);
    }

    #[test]
    fn cores_of_one_thread_and_groups_of_processors_are_left_alone() {
        let single: Vec<CpuSet> = processors(8, 1, 0, 0).collect();
        assert_eq!(pairs(&single, 4), 0);
        let eight: Vec<CpuSet> = processors(8, 2, 0, 0).collect();
        assert_eq!(pairs_of(&eight, 0x7FFF, &[], 0, 6), 0, "one core has a processor missing");
        let groups: Vec<CpuSet> = eight.iter().map(|set| CpuSet { group: u16::from(set.index > 7), ..*set }).collect();
        assert_eq!(pairs(&groups, 4), 0);
    }
}
