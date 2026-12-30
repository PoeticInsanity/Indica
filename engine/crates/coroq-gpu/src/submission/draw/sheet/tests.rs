// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Debug;
use std::sync::Arc;

use coroq_shader::emit::{HostShader, SLOT_TABLES};
use coroq_shader::{HwStage, ResourceType, RootType};

use super::super::title_for_test::{Dice, calls, empty_shader, in_a_process_of_its_own, is_the_child, on_warp};
use super::*;
use crate::pipeline::Shader;

const LISTS_OF_A_STAGE: usize = 14;

pub(super) fn tells_the_same(program: &HostPipeline, sheet: &Sheet) -> [usize; LISTS_OF_A_STAGE] {
    let mut told = [0; LISTS_OF_A_STAGE];
    for k in 0..program.stages.len() {
        let [apart, listed] = [None, Some(sheet)].map(|sheet| StageReads::of(program, sheet, k));
        assert!(std::ptr::eq(apart.stage(), listed.stage()) && listed.listed.is_some());
        let mut lengths = Vec::new();
        macro_rules! flags {
            ($($what:ident)*) => { $(assert_eq!(apart.$what(), listed.$what(), "stage {k}, {}", stringify!($what));)* };
        }
        macro_rules! lists {
            ($($what:ident)*) => { $(lengths.push(alike(stringify!($what), apart.$what(), listed.$what()));)* };
        }
        flags!(lists stores stores_by_address stands_in walks memory reads_volatile promotes promotes_views user_data);
        lists!(direct_cbvs root_cbvs root_srvs root_uavs promoted_srvs promoted_table_srvs promoted_table_uavs promoted_cbvs promoted_cbv_ends promoted_samplers);
        lengths.push(if apart.user_data().is_some() { alike("user words", apart.user_words(), listed.user_words()) } else { 0 });
        lengths.push(if apart.lists() { 0 } else { alike("table entries", apart.table_used(), listed.table_used()) });
        for (apart, listed) in
            [(apart.promoted_bundle(), listed.promoted_bundle()), (apart.promoted_uav_bundle(), listed.promoted_uav_bundle())]
        {
            let head = |bundle: Option<Bundle>| bundle.map(|bundle| (bundle.id, bundle.param, bundle.count));
            assert_eq!(head(apart), head(listed), "stage {k}, a bundle");
            let entries = |bundle: Option<Bundle<'static>>| bundle.map_or(&[][..], |bundle| bundle.entries);
            let [apart, listed] = [apart, listed].map(|bundle| unsafe { std::mem::transmute::<Option<Bundle>, Option<Bundle<'static>>>(bundle) });
            lengths.push(alike("a bundle", entries(apart), entries(listed)));
        }
        assert_eq!(apart.promoted_slots(), listed.promoted_slots(), "stage {k}, the tables its views come from");
        assert!((0..=u8::MAX).all(|slot| apart.biased(slot) == listed.biased(slot)), "stage {k}, the views off a boundary");
        let pass = |pass: Option<OnePass<'_>>| {
            pass.map(|pass| {
                let OnePass { tables, bits, direct, words, before, constants, packed, direct_rows } = pass;
                format!("{tables:?} {bits:x?} {direct:?} {words} {before} {constants} {packed} {direct_rows}")
            })
        };
        assert_eq!(pass(apart.one_pass()), pass(listed.one_pass()), "stage {k}, its lists made in one pass");
        told.iter_mut().zip(lengths).for_each(|(told, length)| *told += length);
    }
    told
}

fn alike<T: Debug>(what: &str, apart: &[T], listed: &[T]) -> usize {
    assert_eq!(format!("{apart:?}"), format!("{listed:?}"), "{what}");
    assert_eq!(listed.as_ptr().align_offset(align_of::<T>()), 0, "{what}");
    listed.len()
}

fn some<T>(dice: &mut Dice, most: u32, mut one: impl FnMut(&mut Dice) -> T) -> Vec<T> {
    (0..if dice.one_in(3) { 0 } else { 1 + dice.below(most) }).map(|_| one(dice)).collect()
}

fn byte(dice: &mut Dice) -> u8 {
    dice.below(256) as u8
}

fn of_any_words(number: u64, dice: &mut Dice) -> Arc<Shader> {
    let kind = |dice: &mut Dice| dice.of(&[ResourceType::Srv, ResourceType::Uav, ResourceType::Cbv]);
    let used = some(dice, 12, |dice| UsedResource {
        kind: kind(dice),
        root: RootType::Table,
        table_offset_dwords: 8 * dice.below(60),
        lower_bound: dice.below(8),
        stride: 0,
        dwords: 8,
        user_data: 0,
        slot: dice.below(5) as u8,
    });
    let words = some(dice, 9, |dice| {
        let other = RootType::Other(byte(dice).into());
        (dice.below(8) as u8, dice.of(&[RootType::Table, RootType::Constants, other]))
    });
    let mut host = HostShader { stage: HwStage::Cs, dxil: b"a program of the test".to_vec(), ..empty_shader(dice.one_in(2)) };
    host.user_data = (0..).zip(words).map(|(index, (slot, root))| UserData { index, slot, root, dword: index }).collect();
    if dice.one_in(2) {
        host.root_srvs.push(SLOT_TABLES);
    }
    let read = some(dice, 20, |dice| (dice.below(5) as u8, dice.below(60)));
    let known = dice.one_in(2);
    let shader = Shader::of_host_for_test("compute", number, host, used, dice.one_in(2));
    if known { shader.that_reads_for_test(read) } else { shader }
}

fn with_any_lists(stage: &mut Stage, dice: &mut Dice) {
    let root = |dice: &mut Dice| (byte(dice), dice.below(64));
    let view = |dice: &mut Dice| (byte(dice), byte(dice), dice.below(1 << 20), byte(dice), dice.below(64));
    stage.user_data = dice.one_in(2).then(|| (dice.below(64), dice.below(64)));
    stage.root_cbvs = some(dice, 5, root);
    stage.root_srvs = some(dice, 5, root);
    stage.root_uavs = some(dice, 5, root);
    stage.direct_cbvs = some(dice, 7, |dice| dice.below(64));
    stage.promoted_cbvs = some(dice, 9, |dice| (byte(dice), dice.below(1 << 20), dice.below(64)));
    stage.promoted_cbv_ends = some(dice, 9, |dice| dice.below(1 << 16));
    stage.promoted_srvs = some(dice, 5, |dice| (byte(dice), byte(dice), dice.below(1 << 20), dice.below(1 << 16), dice.below(64)));
    stage.promoted_table_srvs = some(dice, 5, view);
    stage.promoted_table_uavs = some(dice, 5, view);
    stage.promoted_samplers = some(dice, 5, |dice| (byte(dice), dice.below(1 << 20), byte(dice), dice.below(64)));
    let mut bundle = || {
        let entries = some(dice, 33, |dice| (byte(dice), byte(dice), byte(dice), dice.below(1 << 20), byte(dice)));
        (!dice.one_in(3)).then(|| BundlePlan::new(dice.below(64), byte(dice), entries))
    };
    [stage.promoted_bundle, stage.promoted_uav_bundle] = [bundle(), bundle()];
    stage.reads_volatile = dice.one_in(2);
    [stage.walks_listed, stage.heap_structures] = [dice.one_in(8), dice.one_in(8)];
    stage.plan.memory = dice.one_in(4);
    stage.plan.direct_rows = dice.one_in(2);
    if dice.one_in(2) {
        stage.plan.biased = [(); 4].map(|()| dice.roll() & dice.roll());
    }
}

fn a_program(number: u64, dice: &mut Dice) -> HostPipeline {
    let shader = of_any_words(number, dice);
    HostPipeline::new(&[shader], None, false).expect("a host pipeline")
}

#[test]
fn a_sheet_tells_what_its_program_tells() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_sheet_tells_what_its_program_tells", true);
    }
    on_warp();
    calls::make_any_pipeline();
    let mut dice = Dice(0x1F83_D9AB_FB41_BD6B);
    let (mut told, mut passes, mut lines) = ([0; LISTS_OF_A_STAGE], 0, Vec::new());
    for number in 0..96 {
        let mut program = a_program(0x6000_0000_0000_0000 + number, &mut dice);
        for _ in 0..64 {
            program.stages.iter_mut().for_each(|stage| with_any_lists(stage, &mut dice));
            let sheet = Sheet::of(&program).expect("a sheet");
            assert!(sheet.is_of(&program));
            told.iter_mut().zip(tells_the_same(&program, &sheet)).for_each(|(told, more)| *told += more);
            passes += usize::from(StageReads::of(&program, Some(&sheet), 0).one_pass().is_some());
            lines.push(sheet.bytes().1 / LINE);
        }
    }
    lines.sort_unstable();
    println!("{told:?} told of each list, {passes} programs with lists in one pass, lines: {:?}", [lines[0], lines[lines.len() / 2], lines[lines.len() - 1]]);
    assert!(told.iter().all(|&told| told > 1_000) && (passes > 1_000) == super::super::tables::reads_wanted());
}

#[test]
fn a_program_too_large_for_a_sheet_goes_without() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_program_too_large_for_a_sheet_goes_without", true);
    }
    on_warp();
    calls::make_any_pipeline();
    let mut program = a_program(0x6100_0000_0000_0000, &mut Dice(0x9B05_688C_2B3E_6C1F));
    program.stages[0].direct_cbvs = (0..1 << 16).collect();
    assert!(Sheet::of(&program).is_none(), "more in a list than its head can say");
    program.stages[0].direct_cbvs = (0..(1 << 16) - 1).collect();
    assert!(Sheet::of(&program).is_some());
    program.stages[0].root_cbvs = (0..(1 << 16) - 1).map(|param| (0, param)).collect();
    assert!(Sheet::of(&program).is_none(), "further than its head can say");
}
