// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList;
use windows::core::Interface;

use super::{ENGINE_LISTS, EngineListTiming, ListTiming, QueryHeap, TimingRecord, on, read_profile_mode};
use crate::host::HostList;

pub(super) const THE_TITLES: usize = 0;
pub(super) const IN_THE_MIDDLE: usize = 1;

pub(super) struct Told {
    pub(super) passes: &'static str,
    pub(super) turns: &'static str,
    pub(super) ours: &'static str,
    pub(super) pipelines: &'static str,
    pub(super) phases: &'static str,
    pub(super) families: &'static str,
}

pub(super) const TOLD: [Told; 2] = [
    Told {
        passes: "the card's time by pass",
        turns: "the card's time of the draws by turns",
        ours: "the card's time of the programs of our own",
        pipelines: "the card's time by pipeline",
        phases: "the card's time by the title's phase",
        families: "the card's time by family",
    },
    Told {
        passes: "the image in the middle, the card's time for each pass",
        turns: "the image in the middle, the card's time for the draws by turns",
        ours: "the image in the middle, the card's time for the programs of our own",
        pipelines: "the image in the middle, the card's time for each pipeline",
        phases: "the image in the middle, the card's time for each of the title's phases",
        families: "the image in the middle, the card's time for each family",
    },
];

impl QueryHeap {
    pub(super) fn forget(&self, count: usize) {
        unsafe { self.at.cast_mut().write_bytes(0, count.min(self.count as usize)) };
    }
}

fn ran(stamps: &[u64], closed: usize) -> bool {
    stamps[closed - 1] != 0
}

impl TimingRecord {
    pub(super) fn told_by_the_card(&self) -> Option<&[u64]> {
        let stamps = self.stamps.as_ref().filter(|_| self.closed == self.marks.len() + 1)?;
        let told = unsafe { std::slice::from_raw_parts(stamps.at, self.closed + usize::from(self.probed)) };
        ran(told, self.closed).then_some(told)
    }
}

impl ListTiming {
    fn goes_again(&self) {
        let mut m = self.marks();
        let first = m.told_by_the_card().map(<[u64]>::to_vec);
        m.first = first.unwrap_or_default();
    }
}

pub(crate) fn goes_again(list: &HostList) {
    if read_profile_mode().is_some() {
        list.zones.goes_again();
    }
}

pub(crate) fn a_layer_goes_again(layer: &EngineListTiming) {
    if read_profile_mode().is_some() {
        layer.zones.goes_again();
    }
}

pub(crate) fn is_of_the_middle(list: &ID3D12GraphicsCommandList) {
    if !on() {
        return;
    }
    let at = list.as_raw() as usize;
    ENGINE_LISTS.with(|layers| {
        if let Some(timing) = layers.borrow_mut().iter_mut().rev().find(|timing| timing.list == at) {
            timing.picture = IN_THE_MIDDLE;
        }
    });
}

pub(super) fn both<'a>(first: &'a [u64], card: &'a [u64]) -> [Option<&'a [u64]>; 2] {
    match first {
        [] => [Some(card), None],
        first if first == card => [Some(first), None],
        first => [Some(first), Some(card)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_times_the_card_wrote_last_are_the_second_images_only_where_the_list_went_again() {
        let (first, again) = ([10u64, 20, 40], [70u64, 75, 90]);
        assert_eq!(both(&[], &first), [Some(&first[..]), None], "a list no image in the middle takes");
        assert_eq!(both(&first, &first), [Some(&first[..]), None], "a list left out of it");
        assert_eq!(both(&first, &again), [Some(&first[..]), Some(&again[..])]);
    }
}
