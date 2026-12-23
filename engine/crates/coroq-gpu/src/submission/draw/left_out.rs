// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::device::object::This;
use crate::memory::alias_pool::unwritten;
use crate::raytracing::absent::INDIRECT_WALKS;

use super::{Root, State};

const VIEW_BYTES: u64 = 32;

const PROBES_BINNED: &[(usize, u64)] = &[(0, 118), (1, 8), (1, 9), (1, 10), (1, 11), (1, 12)];
const PROBES: &[(usize, u64)] = &[(0, 118), (1, 6), (1, 7), (1, 8), (1, 9), (1, 10)];
const CACHE: &[(usize, u64)] = &[(1, 7), (1, 8), (1, 9), (1, 10), (1, 11), (1, 12), (1, 13), (1, 14)];
const CACHE_SHADOWS: &[(usize, u64)] = &[(1, 6)];

const OUTPUTS: [(&str, &[(usize, u64)]); INDIRECT_WALKS.len()] = [
    ("f22a76fcb967ee59", PROBES_BINNED),
    ("9ac4b1d124bf5473", PROBES_BINNED),
    ("306e8053bb5c7b83", PROBES_BINNED),
    ("3adb6fc86da11a5b", PROBES_BINNED),
    ("d5f6125b52723fc9", PROBES),
    ("f76abe011ea678b3", PROBES),
    ("ca91c1392fd098a4", PROBES),
    ("0f9382de73901605", PROBES),
    ("b58eb3ca6ee46427", CACHE),
    ("a74a0746279f960d", CACHE),
    ("f607780aa8e502d0", CACHE_SHADOWS),
    ("5f13c9550dc4ab39", CACHE_SHADOWS),
];

fn outputs(hash: &str) -> &'static [(usize, u64)] {
    OUTPUTS.iter().find(|(walk, _)| hash.eq_ignore_ascii_case(walk)).map_or(&[], |&(_, of)| of)
}

impl State {
    pub(super) fn left_out(&self) {
        if !crate::memory::card_budget::share_pool() || !unwritten::on() {
            return;
        }
        let roots = self.roots_ref(true);
        for &(slot, entry) in crate::pipeline::program_hashes(self.pipeline as This).flat_map(outputs) {
            let Some(&Root::Table(table)) = roots.get(slot) else { continue };
            let Some(at) = table.checked_add(entry * VIEW_BYTES) else { continue };
            let Some(view) = crate::submission::descriptor::view(at) else { continue };
            if let Some((from, len)) = crate::submission::descriptor::host::buffer_range(&view)
                && let Some((start, bytes)) = crate::memory::shadow::registered_around(from, len)
            {
                unwritten::keep_apart(start, bytes);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn the_buffers_of_each_program_left_out_are_known() {
    assert_eq!(OUTPUTS.map(|(walk, _)| walk), INDIRECT_WALKS);
    for walk in INDIRECT_WALKS {
        assert!(!outputs(walk).is_empty() && !outputs(&walk.to_ascii_uppercase()).is_empty(), "{walk}");
        assert!(outputs(walk).is_sorted() && outputs(walk).iter().all(|&(slot, _)| slot < 2), "{walk}");
    }
    assert!(outputs("0123456789abcdef").is_empty());
}
