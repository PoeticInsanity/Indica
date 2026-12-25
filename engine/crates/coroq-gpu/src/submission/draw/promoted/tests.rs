// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::State;
use super::super::roots::Arg;
use super::roots::fixed_read_padding;
use super::sources::{PromotedNull, PromotedSource, promoted_source};
use super::stage_cache::{
    PROMOTED_STAGE_MAX_TABLES, PROMOTED_STAGE_SETS, PendingStage, PromotedStageArg, PromotedStageCache,
    PromotedStageEpoch, PromotedTableSnapshot, promoted_stage_set,
};
use super::views::array_view;
use super::{Promoted, is_promoted_root, reads_fixed_data, shift_bits};
use crate::submission::descriptor::View;

#[test]
fn a_missed_null_only_clears_steadiness() {
    for (why, before, after) in [
        (PromotedNull::Described, true, true),
        (PromotedNull::Described, false, false),
        (PromotedNull::Missed, true, false),
        (PromotedNull::Missed, false, false),
    ] {
        let mut steady = before;
        why.mark(&mut steady);
        assert_eq!(steady, after);
    }
}

#[test]
fn same_list_writes_force_card_reads_and_flights_their_copies() {
    let none = |_: usize, _: usize| false;
    assert_eq!(promoted_source(0x1000, 16, false, none), PromotedSource::Cpu);
    assert_eq!(promoted_source(0x1000, 16, true, none), PromotedSource::Card);
    let writes = |from: usize, to: usize| from < 0x1020 && 0x1010 < to;
    assert_eq!(promoted_source(0x1000, 20, false, writes), PromotedSource::Flight);
    assert_eq!(promoted_source(0x1000, 16, false, writes), PromotedSource::Cpu);
    assert_eq!(promoted_source(0x1000, 20, true, writes), PromotedSource::Card);
}

#[test]
fn a_shadow_is_optional_only_for_ordered_fills() {
    assert_eq!(PromotedSource::Cpu.shadow::<u32>(|| panic!("no look-up for a fill")), Ok(None));
    assert_eq!(PromotedSource::Flight.shadow::<u32>(|| None), Ok(None));
    assert_eq!(PromotedSource::Card.shadow::<u32>(|| None), Err(()));
    assert_eq!(PromotedSource::Card.shadow(|| Some(7u32)), Ok(Some(7)));
}

#[test]
fn shifts_take_two_bits_a_view_and_skip_unshifted_views() {
    assert_eq!(shift_bits(0, 4), 1);
    assert_eq!(shift_bits(1, 8), 2 << 2);
    assert_eq!(shift_bits(15, 12), 3 << 30);
    assert_eq!(shift_bits(0xFF, 12), 0);
}

#[test]
fn an_argument_lapses_with_the_epoch_unless_its_data_is_declared_volatile() {
    for (kind, reads_volatile, fixed) in [
        (Arg::Cbv, false, true),
        (Arg::Cbv, true, true),
        (Arg::Srv, false, true),
        (Arg::Srv, true, false),
        (Arg::Table, false, true),
        (Arg::Table, true, false),
    ] {
        assert_eq!(reads_fixed_data(kind, reads_volatile), fixed);
    }
    let mut promoted = Promoted::default();
    let mut numbers = vec![promoted.static_number];
    let moved = [(1, 0, 0, 0), (1, 1, 0, 0), (1, 1, 1, 0), (1, 1, 1, 1), (2, 1, 1, 1)];
    for epoch in moved {
        promoted.data_is_fixed_since(epoch);
        assert!(!numbers.contains(&promoted.static_number), "{epoch:?}");
        numbers.push(promoted.static_number);
        promoted.data_is_fixed_since(epoch);
        assert_eq!(numbers.last(), Some(&promoted.static_number), "nothing moved since");
    }
    promoted.clear();
    promoted.data_is_fixed_since(moved[4]);
    assert!(!numbers.contains(&promoted.static_number), "a list starts over");
    promoted.static_number = u32::MAX;
    promoted.data_is_fixed_since(moved[0]);
    assert_ne!(promoted.static_number, 0, "the number of an argument never set");
}

#[test]
fn stage_sets_spread_over_every_set() {
    let mut seen = [false; PROMOTED_STAGE_SETS];
    for k in 0..4096usize {
        seen[promoted_stage_set(0x1000 + k * 0x140)] = true;
    }
    assert!(seen.iter().all(|&s| s));
}

#[test]
fn every_epoch_field_changes_the_scope() {
    let scope = PromotedStageEpoch { list_id: 1, refresh_epoch: 2, indirect_epoch: 3, stage_seq: 4, ..Default::default() };
    for other in [
        PromotedStageEpoch { list_id: 9, ..scope },
        PromotedStageEpoch { refresh_epoch: 9, ..scope },
        PromotedStageEpoch { indirect_epoch: 9, ..scope },
        PromotedStageEpoch { stage_seq: 9, ..scope },
        PromotedStageEpoch { stage_moved: 9, ..scope },
        PromotedStageEpoch { published: 9, ..scope },
        PromotedStageEpoch { texture_writes: 9, ..scope },
        PromotedStageEpoch { objects_emptied: 9, ..scope },
        PromotedStageEpoch { live_serial: 9, ..scope },
        PromotedStageEpoch { heap_key: 9, ..scope },
    ] {
        assert_ne!(other, scope);
    }
}

#[test]
fn clearing_keeps_record_shapes_only() {
    let mut p = Promoted { shifts: 5, raw_list: 3, ..Promoted::default() };
    p.shapes.insert((1, 2), 7);
    p.null_shape_slots.insert((1, 2), 3);
    p.clear();
    assert_eq!((p.shifts, p.raw_list), (0, 0));
    assert!(p.null_shape_slots.is_empty());
    assert_eq!(p.shapes.get(&(1, 2)), Some(&7));
    assert!(!p.stage_cache.has_sets());
}

#[test]
fn a_2d_view_becomes_an_array_of_one_slice() {
    let view = View::Shader(0, Some([41, 4, 0, 0, 2, 5, 1, 99, 0, 0]));
    let Some(View::Shader(_, Some(words))) = array_view(&view, 7) else { panic!("a 2D view adapts") };
    assert_eq!(&words[4..], &[2, 5, 0, 1, 1, 99]);
    assert!(array_view(&view, 10).is_none());
}

#[test]
fn promoted_root_registers_are_not_title_roots() {
    use coroq_shader::emit::{SLOT_MEMORY, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES, SLOT_VIEW_ADDRESSES};
    assert!(is_promoted_root(true, 128) && is_promoted_root(true, 143) && !is_promoted_root(true, 144));
    assert!(is_promoted_root(false, 128) && !is_promoted_root(false, 127));
    for slot in [0, 63, SLOT_MEMORY, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES, SLOT_VIEW_ADDRESSES] {
        assert!(!is_promoted_root(true, slot) && !is_promoted_root(false, slot));
    }
}

#[test]
fn a_stage_resolved_across_any_epoch_change_is_not_kept() {
    let epoch = PromotedStageEpoch {
        list_id: 1,
        refresh_epoch: 2,
        indirect_epoch: 3,
        stage_seq: 4,
        stage_moved: 5,
        published: 6,
        texture_writes: 7,
        objects_emptied: 8,
        live_serial: 9,
        heap_key: 10,
    };
    let mut pending = PendingStage::new(epoch, [PromotedTableSnapshot::default(); PROMOTED_STAGE_MAX_TABLES], 0);
    pending.push(PromotedStageArg { value: 0x3000, param: 2, kind: Arg::Cbv }, true);
    let mut cache = PromotedStageCache::default();
    for changed in [
        PromotedStageEpoch { list_id: 11, ..epoch },
        PromotedStageEpoch { refresh_epoch: 12, ..epoch },
        PromotedStageEpoch { indirect_epoch: 13, ..epoch },
        PromotedStageEpoch { stage_seq: 14, ..epoch },
        PromotedStageEpoch { stage_moved: 15, ..epoch },
        PromotedStageEpoch { published: 16, ..epoch },
        PromotedStageEpoch { texture_writes: 17, ..epoch },
        PromotedStageEpoch { objects_emptied: 18, ..epoch },
        PromotedStageEpoch { live_serial: 19, ..epoch },
        PromotedStageEpoch { heap_key: 20, ..epoch },
    ] {
        assert!(!cache.finish(&pending, 0, (0x5000, 0x9000, false), changed), "{changed:?}");
    }
    assert!(cache.finish(&pending, 0, (0x5000, 0x9000, false), epoch));
}

#[test]
fn a_fixed_read_past_the_bound_view_is_padded_to_its_end() {
    assert_eq!(fixed_read_padding(260, 256), Some(512));
    assert_eq!(fixed_read_padding(260, 260), None);
    assert_eq!(fixed_read_padding(256, 16), Some(256));
    assert_eq!(fixed_read_padding(16, 16), None);
    assert_eq!(fixed_read_padding(0x1_0000, 32), Some(0x1_0000));
    assert_eq!(fixed_read_padding(0x1_0001, 32), None);
    assert_eq!(fixed_read_padding(0, 16), None);
}

#[test]
fn constants_padded_past_their_view_are_kept_until_the_epoch_moves() {
    let key = (0x1000, 260, 512, false);
    let mut state = State::default();
    for (refresh, indirect_epoch, seq) in [((9, 2), 3, 4), ((1, 9), 3, 4), ((1, 2), 9, 4), ((1, 2), 3, 9)] {
        state.prepare_cbv_cache((1, 2), 3, 4);
        state.promoted.cbv_pad_gpu_cache.insert(key, 0x7000);
        state.prepare_cbv_cache((1, 2), 3, 4);
        assert_eq!(state.promoted.cbv_pad_gpu_cache.get(&key), Some(&0x7000));
        for other in [(0x1100, 260, 512, false), (0x1000, 256, 512, false), (0x1000, 260, 768, false), (0x1000, 260, 512, true)] {
            assert_eq!(state.promoted.cbv_pad_gpu_cache.get(&other), None);
        }
        state.prepare_cbv_cache(refresh, indirect_epoch, seq);
        assert!(state.promoted.cbv_pad_gpu_cache.is_empty());
    }
    state.promoted.cbv_pad_gpu_cache.insert(key, 0x7000);
    state.promoted.clear();
    assert!(state.promoted.cbv_pad_gpu_cache.is_empty());
}
