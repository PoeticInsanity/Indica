// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Once, OnceLock};

use coroq_shader::{ResourceType, UsedResource};

const SWITCH: &str = "COROQ_HIT_RECORD_ENDS";
const OF_WHAT_WAS_HIT: [u32; 2] = [68, 116];
const PAINT: u32 = 64;

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| requested(std::env::var(SWITCH).ok().as_deref()))
}

pub(super) fn ended(used: &[UsedResource]) -> Vec<(u8, u32)> {
    static SAID: Once = Once::new();
    let ended = if on() { read_past_their_end(used) } else { Vec::new() };
    if !ended.is_empty() {
        SAID.call_once(|| {
            tracing::info!(
                "table lists: in a program that shades what a ray hit, a list of {PAINT}-byte records ends where the title's \
                 does, and reads as zeros past it ({SWITCH}=0: what follows it in memory is read, as before)"
            );
        });
    }
    ended
}

fn read_past_their_end(used: &[UsedResource]) -> Vec<(u8, u32)> {
    let lists = |stride: u32| used.iter().filter(move |list| list.kind == ResourceType::Srv && list.stride == stride);
    if OF_WHAT_WAS_HIT.into_iter().any(|stride| lists(stride).next().is_none()) {
        return Vec::new();
    }
    lists(PAINT).map(|list| (list.slot, list.table_offset_dwords / 8)).collect()
}

#[cfg(test)]
mod tests {
    use coroq_shader::RootType;

    use super::super::Plan;
    use super::*;
    use crate::submission::list::missing_tests::program_that_uses;

    fn list(kind: ResourceType, (slot, entry): (u8, u32), stride: u32) -> UsedResource {
        UsedResource {
            kind,
            root: RootType::Table,
            table_offset_dwords: entry * 8,
            lower_bound: entry,
            stride,
            dwords: 4,
            user_data: 4 + slot,
            slot,
        }
    }

    fn of_a_program_that_shades_what_a_ray_hit() -> Vec<UsedResource> {
        use ResourceType::{Srv, Uav};
        vec![
            list(Srv, (0, 2), 68),
            list(Srv, (0, 3), 416),
            list(Srv, (0, 36), 116),
            list(Srv, (0, 70), PAINT),
            list(Srv, (1, 2), 340),
            list(Srv, (1, 4), PAINT),
            list(Srv, (1, 8), PAINT),
            list(Uav, (1, 9), PAINT),
            list(Srv, (1, 14), PAINT),
        ]
    }

    fn by_slot(used: Vec<UsedResource>) -> Vec<(u8, u32)> {
        let program = program_that_uses(0x5eed, "[numthreads(1, 1, 1)] void main() {}", Vec::new(), used);
        let plan = Plan::of(program.translated().expect("a translated program"));
        let entries = |slot: u8, bits: &[u64]| -> Vec<(u8, u32)> {
            let holds = |entry: &u32| bits[*entry as usize / 64] >> (entry % 64) & 1 != 0;
            (0..64 * bits.len() as u32).filter(holds).map(|entry| (slot, entry)).collect()
        };
        assert!(plan.tables.iter().all(|table| !table.every_slot));
        plan.tables.iter().flat_map(|table| entries(table.slot, &table.slot_bits)).collect()
    }

    #[test]
    fn a_program_that_shades_what_a_ray_hit_reads_its_paint_through_views_with_an_end() {
        assert_eq!(by_slot(of_a_program_that_shades_what_a_ray_hit()), [(0, 70), (1, 4), (1, 8), (1, 14)]);
    }

    #[test]
    fn a_program_without_both_lists_of_what_was_hit_names_its_lists_by_their_place() {
        for stride in OF_WHAT_WAS_HIT {
            let mut used = of_a_program_that_shades_what_a_ray_hit();
            used.retain(|list| list.stride != stride);
            assert!(by_slot(used).is_empty(), "without the one of {stride} bytes");
        }
        let mut written = of_a_program_that_shades_what_a_ray_hit();
        written[0].kind = ResourceType::Uav;
        assert!(by_slot(written).is_empty(), "one it writes is not one of the scene");
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!([None, Some("1"), Some("")].into_iter().all(requested));
        assert!(!["0", "off", " OFF ", "false", "no"].into_iter().any(|off| requested(Some(off))));
    }
}
