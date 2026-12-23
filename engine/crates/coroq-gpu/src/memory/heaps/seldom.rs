// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::Kind;

const LOW: u64 = 8 << 20;

pub(super) fn small(kind: Kind) -> bool {
    matches!(kind, Kind::ReadBack | Kind::Shared) && crate::memory::commit::compact::small_result_heaps()
}

pub(super) fn low(kind: Kind, usual: u64) -> u64 {
    if small(kind) { LOW } else { usual }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::heaps::ahead::{AHEAD_LOW, line_of};
    use crate::memory::heaps::{HEAP, MOST};

    #[test]
    fn a_small_heap_hardly_used_asks_for_no_second_one() {
        let free = MOST - (5 << 20);
        assert!(free >= line_of(0, MOST, LOW), "5 MB of it in use");
        assert!(free >= line_of(20 << 20, MOST, LOW), "20 MB asked for in a second");
        assert!(free < line_of(0, MOST, AHEAD_LOW), "the line of the other heaps would ask for one");
        assert!((LOW - 1) < line_of(0, MOST, LOW), "nearly full, the next one is made ahead");
        assert_eq!(line_of(u64::MAX, MOST, LOW), 2 * MOST);
    }

    #[test]
    fn on_a_pc_of_16_gb_each_result_finds_room_and_a_long_one_has_its_own() {
        use crate::memory::heaps::{LAST_PLACEMENT, pc_occupancy};
        use crate::memory::host_pools::Pool;
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            in_a_process_of_its_own(
                module_path!(),
                "on_a_pc_of_16_gb_each_result_finds_room_and_a_long_one_has_its_own",
                true,
            );
            return;
        }
        for (name, value) in [("COROQ_RAM_EMULATE_MB", "16384"), ("COROQ_READBACK_HEAPS_SMALL", "auto")] {
            unsafe { std::env::set_var(name, value) };
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("the host");
        let ask = |mb: u64| {
            let began = std::time::Instant::now();
            let buffer = host.read_back_buffer(Pool::ReadBack, mb << 20).expect("memory for a result");
            println!("{mb} MB in {:.1} ms", began.elapsed().as_secs_f64() * 1e3);
            (buffer, LAST_PLACEMENT.take())
        };
        let few = ask(4);
        assert!(few.1.is_some());
        let held = pc_occupancy()[1][0];
        assert!(held.is_multiple_of(MOST) && held < HEAP, "{} MB held for 4", held >> 20);
        assert!(ask(40).1.is_none(), "longer than a heap, it has memory of its own");
        let burst: Vec<_> = (0..4).map(|_| ask(20)).collect();
        let mut heaps: Vec<_> = burst.iter().map(|b| b.1.expect("a place in a heap").0).collect();
        heaps.sort_unstable();
        heaps.dedup();
        assert_eq!(heaps.len(), burst.len(), "two of 20 MB do not fit in one of 32");
    }

    #[test]
    fn only_the_heaps_read_back_and_shared_follow_the_rule() {
        for kind in [Kind::Card, Kind::Upload, Kind::PcTiles, Kind::CardTilesFixed] {
            assert!(!small(kind));
            assert_eq!(low(kind, AHEAD_LOW), AHEAD_LOW);
        }
    }
}
