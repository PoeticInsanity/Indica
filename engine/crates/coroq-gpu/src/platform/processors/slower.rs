// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::CpuSet;
use crate::platform::thread_policy::{CpuVendor, cpu_vendor};

pub(crate) const AT_LEAST: usize = 4;

pub(crate) struct Slower {
    pub(crate) processors: Vec<u8>,
    pub(crate) sets: Vec<u32>,
}

pub(crate) fn here() -> Option<&'static Slower> {
    static HERE: OnceLock<Option<Slower>> = OnceLock::new();
    HERE.get_or_init(|| {
        let intel = cpu_vendor() == CpuVendor::Intel || super::cpu_as::processors().is_some();
        let mask = super::affinity().map_or(0, |(process, _)| process);
        let defaults = super::default_cpu_set_ids().unwrap_or_default();
        slower_of(intel, &super::system_cpu_sets(), mask, &defaults)
    })
    .as_ref()
}

fn slower_of(intel: bool, sets: &[CpuSet], mask: usize, defaults: &[u32]) -> Option<Slower> {
    if !intel || sets.iter().any(|set| set.group != 0) {
        return None;
    }
    let ours = || sets.iter().filter(|set| set.allowed(mask, defaults));
    let fastest = ours().map(|set| set.class).max()?;
    let (processors, sets): (Vec<u8>, Vec<u32>) =
        ours().filter(|set| set.class < fastest).map(|set| (set.index, set.id)).unzip();
    (sets.len() >= AT_LEAST).then_some(Slower { processors, sets })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(kinds: &[(u8, u8)]) -> Vec<CpuSet> {
        let classes = kinds.iter().flat_map(|&(count, class)| (0..count).map(move |_| class));
        classes
            .enumerate()
            .map(|(index, class)| CpuSet {
                id: 0x100 + index as u32,
                group: 0,
                index: index as u8,
                core: index as u8,
                class,
                cache: 0,
                parked: false,
                rank: 0,
            })
            .collect()
    }

    fn mask_of(intel: bool, sets: &[CpuSet], mask: usize, defaults: &[u32]) -> Option<u64> {
        let slower = slower_of(intel, sets, mask, defaults)?;
        let ids: Vec<u32> = slower.processors.iter().map(|&index| 0x100 + u32::from(index)).collect();
        assert_eq!(slower.sets, ids);
        Some(slower.processors.iter().fold(0u64, |all, &index| all | 1u64 << index))
    }

    #[test]
    fn every_slower_processor_of_an_intel_hybrid_is_taken_from_four_on() {
        let on = |kinds: &[(u8, u8)]| mask_of(true, &pc(kinds), 0, &[]);
        assert_eq!(on(&[(12, 1), (8, 0)]), Some(0xF_F000));
        assert_eq!(on(&[(16, 1), (16, 0)]), Some(0xFFFF_0000));
        assert_eq!(on(&[(12, 2), (8, 1), (2, 0)]), Some(0x3F_F000));
        assert_eq!(on(&[(4, 1), (4, 0)]), Some(0xF0));
        assert_eq!(on(&[(12, 1), (3, 0)]), None);
        assert_eq!(on(&[(16, 0)]), None);
        assert_eq!(on(&[]), None);
        assert_eq!(mask_of(false, &pc(&[(12, 1), (8, 0)]), 0, &[]), None);
    }

    #[test]
    fn only_the_processors_this_process_may_run_on_count() {
        let sets = pc(&[(12, 1), (8, 0)]);
        assert_eq!(mask_of(true, &sets, 0xF_0FFF, &[]), Some(0xF_0000));
        assert_eq!(mask_of(true, &sets, 0x7_0FFF, &[]), None);
        assert_eq!(mask_of(true, &sets, 0xF_F000, &[]), None);
        let defaults: Vec<u32> = (0x100..0x110).collect();
        assert_eq!(mask_of(true, &sets, 0, &defaults), Some(0xF000));
        let mut two_groups = sets;
        two_groups[0].group = 1;
        assert_eq!(mask_of(true, &two_groups, 0, &[]), None);
    }
}
