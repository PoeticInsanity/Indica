// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::pipeline::Shader;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child, on_warp};
use crate::submission::list::missing_tests::program;

#[repr(align(64))]
struct Room([u8; 64]);

fn places<const N: usize>() -> [u64; N] {
    let rooms: &'static [Room; N] = Box::leak(Box::new([const { Room([0; 64]) }; N]));
    std::array::from_fn(|k| rooms[k].0.as_ptr() as u64)
}

fn runs_kept(known: Known) -> Vec<u64> {
    known.recipe().runs.iter().map(|run| run.load(Relaxed)).take_while(|&run| run != 0).collect()
}

fn afresh() {
    OF_THIS_TEST.set(Some(true));
    ORDER.set(Order { before: 0, now: Known::NOTHING, next: Known::NOTHING, owed: false });
}

#[test]
fn what_is_known_of_a_program_fits_in_a_word() {
    for (pipeline, place) in [(0x10, 0), (0x7FFF_FFFF_FFF0, (WAYS * SETS - 1) as u32), (0x1A2_3456_7890, 77)] {
        let known = Known { pipeline, place };
        assert_eq!(Known::of(known.packed()), known);
    }
    assert_eq!(Known::of(0), Known::NOTHING);
}

#[test]
fn a_program_is_awaited_where_it_followed_the_same_two_last_time() {
    afresh();
    let programs = places::<5>();
    programs.iter().for_each(|&of| assert_eq!(keep(of, 1, &[of | 1]).pipeline, of));
    let pass = |order: &[usize]| -> Vec<bool> {
        let each = |&k: &usize| {
            let awaited = ORDER.get().next.pipeline == programs[k];
            set(programs[k] as usize);
            assert_eq!(ORDER.get().now.pipeline, programs[k]);
            awaited
        };
        order.iter().map(each).collect()
    };
    let order = [0, 1, 2, 0, 3, 1, 4];
    assert_eq!(pass(&order), [false; 7]);
    assert_eq!(pass(&order), [false, false, true, true, true, true, true]);
    assert_eq!(pass(&order), [true; 7]);
    let awaited = ORDER.get().next;
    assert!(ORDER.get().owed && awaited.pipeline == programs[0]);
    set(programs[4] as usize);
    assert!(ORDER.get().next == awaited, "the same program set again");
    assert_eq!(pass(&[0, 1, 3]), [true, true, false]);
    OF_THIS_TEST.set(Some(false));
    let stood = ORDER.get().now;
    set(programs[2] as usize);
    assert!(ORDER.get().now == stood, "switched off");
}

#[test]
fn a_program_that_leaves_its_place_to_another_is_not_asked_for() {
    afresh();
    let [first] = places::<1>();
    let known = keep(first, 1, &[first | 1, 0x40 | 2]);
    assert_eq!(find(first), Some(known));
    assert_eq!(runs_kept(known), [first | 1, 0x40 | 2]);
    known.recipe().of.store(first + 64, Relaxed);
    ask(known);
    assert_eq!(find(first), Some(known));
    assert_eq!(keep(first, 2, &[first | 3]), known, "the same place is taken again");
    assert_eq!(runs_kept(known), [first | 3]);
}

#[test]
fn a_full_set_gives_one_of_its_places() {
    afresh();
    let of = |k: u64| 0x10_0000_0000 + (k << 4);
    let set = spread(of(0) >> 4, SETS);
    let same: Vec<u64> = (0..).map(of).filter(|&p| spread(p >> 4, SETS) == set).take(WAYS + 1).collect();
    let kept: Vec<Known> = same.iter().map(|&p| keep(p, 1, &[p | 1])).collect();
    let mut places: Vec<u32> = kept[..WAYS].iter().map(|known| known.place).collect();
    places.sort_unstable();
    assert_eq!(places, (0..WAYS).map(|way| (set * WAYS + way) as u32).collect::<Vec<_>>());
    assert!(places.contains(&kept[WAYS].place));
    assert_eq!(find(same[WAYS]), Some(kept[WAYS]));
    assert_eq!(same.iter().filter(|&&p| find(p).is_none()).count(), 1);
}

#[test]
fn lines_are_named_once_and_joined() {
    let mut runs = Runs::default();
    runs.bytes(0x1000, 0);
    runs.bytes(0x1010, 0x80);
    runs.bytes(0x1040, 0x10);
    runs.bytes(0x10C0, 1);
    runs.bytes(0x5000, 70 * 64);
    runs.bytes(0x2000, 64);
    assert_eq!(runs.0, [0x1000 | 4, 0x5000 | 63, 0x5000 + 63 * 64 | 7, 0x2000 | 1]);
}

#[test]
fn a_recipe_holds_what_a_bind_reads_of_the_program() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_recipe_holds_what_a_bind_reads_of_the_program", true);
    }
    on_warp();
    afresh();
    let shader = program(0x5E7_0A1D).that_reads_for_test(vec![(0, 3), (0, 70), (1, 2)]);
    let this = Shader::pipeline_for_test(vec![shader], None).expect("a pipeline");
    let lease = crate::pipeline::host_pipeline(this).expect("the host's side");
    let p: &HostPipeline = &lease;
    set(this as usize);
    assert_eq!(find(this as u64), None);
    bound(this as usize, p, None);
    let known = find(this as u64).expect("its place");
    assert_eq!(ORDER.get().now, known);
    assert_eq!(known.recipe().host.load(Relaxed), std::ptr::from_ref(p) as u64);
    let runs = runs_kept(known);
    let holds =
        |at: u64| runs.iter().any(|run| (run & !(LINE - 1)..(run & !(LINE - 1)) + run % LINE * LINE).contains(&at));
    let stage = &p.stages[0];
    let entries = stage.translated().lists_read().expect("the entries it reads").words();
    let read = [
        this as u64,
        std::ptr::from_ref(p) as u64,
        std::ptr::from_ref(stage) as u64,
        std::ptr::from_ref(&stage.plan) as u64,
        std::ptr::from_ref(stage.translated()) as u64,
        stage.shader.hash.as_ptr() as u64,
        entries.as_ptr() as u64,
    ];
    assert!(entries.len() == 5 && read.into_iter().all(holds), "{read:x?} in {runs:x?}");
    assert!(runs.len() < RUNS, "{} runs", runs.len());
    let sheet = lease.sheet().expect("its sheet");
    let (at, len) = sheet.bytes();
    bound(this as usize, p, Some(sheet));
    let of_the_sheet = runs_kept(ORDER.get().now);
    let holds = |at: u64| {
        of_the_sheet.iter().any(|run| (run & !(LINE - 1)..(run & !(LINE - 1)) + run % LINE * LINE).contains(&at))
    };
    assert!((at..at + len as u64).step_by(LINE as usize).all(holds), "{of_the_sheet:x?}");
    assert!(holds(std::ptr::from_ref(p) as u64) && !holds(entries.as_ptr() as u64), "{of_the_sheet:x?}");
}
