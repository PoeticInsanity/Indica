// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12PipelineState, ID3D12RootSignature};

use super::*;

mod shared;

use crate::submission::barriers::ORDER_ALL;
use crate::submission::draw::title_for_test::calls::{self, Call};
use crate::submission::draw::title_for_test::*;

impl Sent {
    pub(in crate::submission::draw) fn one_by_one_for_test(&mut self) {
        self.together = false;
    }
}

struct Things {
    roots: Vec<ID3D12RootSignature>,
    pipelines: Vec<ID3D12PipelineState>,
}

struct Side {
    list: HostList,
    sent: Sent,
    root: [usize; 2],
    pipeline: usize,
}

enum Set {
    View(Arg, u32, u64),
    Words(u32, Vec<u32>),
    Again(u32),
    Order,
    Native,
    Outside,
}

struct Bind {
    compute: bool,
    root: usize,
    pipeline: usize,
    sets: Vec<Set>,
}

impl Bind {
    fn some(dice: &mut Dice, compute: bool, for_two_queues: bool) -> Self {
        let root = dice.below(3) as usize;
        let params = 1 + dice.below(24);
        let sets = (0..dice.below(24))
            .map(|_| {
                let param = if dice.one_in(40) { 64 + dice.below(4) } else { dice.below(params) };
                match dice.below(40) {
                    0 => Set::Again(param),
                    1 if !for_two_queues => Set::Order,
                    2 if !for_two_queues && dice.one_in(8) => Set::Native,
                    2 if !for_two_queues && dice.one_in(16) => Set::Outside,
                    3..=8 => Set::Words(param, (0..1 + dice.below(17)).map(|_| dice.below(3)).collect()),
                    _ => {
                        let kind = dice.of(&[Arg::Srv, Arg::Cbv, Arg::Uav, Arg::Table, Arg::Table]);
                        let kind = if for_two_queues && kind == Arg::Table { Arg::Srv } else { kind };
                        Set::View(kind, param, 1 << 40 | u64::from(dice.below(4)) << 33 | u64::from(dice.below(3)) * 256)
                    }
                }
            })
            .collect();
        Bind { compute, root, pipeline: dice.below(4) as usize, sets }
    }
}

impl Side {
    fn new(together: bool) -> Self {
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        Side { list, sent: Sent { together, ..Sent::default() }, root: [usize::MAX; 2], pipeline: usize::MAX }
    }

    fn begin(&mut self, compute: bool) {
        if compute {
            self.list.list.begin(false);
        } else {
            self.list.list.begin_direct(false);
        }
        (self.root, self.pipeline) = ([usize::MAX; 2], usize::MAX);
    }

    fn bind(&mut self, things: &Things, bind: &Bind) {
        let Side { list, sent, root, pipeline } = self;
        let compute = bind.compute;
        let l = &list.list;
        let kept = list.keep_pipeline(&things.pipelines[bind.pipeline], &things.roots[bind.root], "a pipeline");
        if std::mem::replace(&mut root[usize::from(compute)], bind.root) != bind.root {
            if compute {
                l.set_compute_root(kept.1);
            } else {
                l.set_graphics_root(kept.1);
            }
            sent.begin(compute);
        }
        if std::mem::replace(pipeline, bind.pipeline) != bind.pipeline {
            if compute {
                l.compute_pipeline(kept.0);
            } else {
                l.graphics_pipeline(kept.0);
            }
        }
        for set in &bind.sets {
            match set {
                Set::View(kind, param, value) => unsafe { sent.set(list, compute, *param, *kind, *value) },
                Set::Words(param, words) => unsafe { sent.constants(list, compute, *param, words) },
                Set::Again(param) => sent.forget(compute, *param),
                Set::Order => list.list7.global_barrier(ORDER_ALL),
                Set::Native => drop(l.native_section()),
                Set::Outside => {
                    l.lifecycle();
                }
            }
        }
        sent.record_held(list, compute);
        if compute {
            l.dispatch_groups(1, 2, 3);
        } else {
            l.draw(3, 1, 0, 0);
        }
    }

    fn end(&mut self) -> [Option<usize>; 2] {
        self.list.close();
        let lists = self.list.list.lists_for_test();
        self.list.reset();
        self.sent.begin(false);
        self.sent.begin(true);
        lists
    }
}

fn arguments(call: &Call) -> bool {
    matches!(call, Call::Root(..) | Call::View(..) | Call::Words(..) | Call::Pipeline(_))
}

fn orders(calls: &[Call]) -> Vec<&Call> {
    let mut all: Vec<&Call> = Vec::new();
    for call in calls.iter().filter(|call| !arguments(call)) {
        if !(matches!(call, Call::Order(_)) && all.last().is_some_and(|last| matches!(last, Call::Order(_)))) {
            all.push(call);
        }
    }
    all
}

#[test]
fn an_argument_of_fixed_data_is_forgotten_once_when_its_epoch_moves() {
    let mut sent = Sent::default();
    let known = |sent: &Sent, compute: bool, param: u32| sent.known(compute, param).map(|slot| (slot.kind, slot.value));
    for (compute, param) in [(false, 0), (false, 7), (true, 7), (true, 63)] {
        let there = Some((Arg::Srv as u8, 0x1000));
        for number in 1..4 {
            sent.note(compute, param, Arg::Srv, 0x1000);
            sent.note(compute, 20, Arg::Cbv, 0x2000);
            assert_eq!(known(&sent, compute, param), there);
            sent.fixed_under(compute, param, number);
            assert_eq!(known(&sent, compute, param), None, "set under the epoch before");
            sent.note(compute, param, Arg::Srv, 0x1000);
            sent.fixed_under(compute, param, number);
            assert_eq!(known(&sent, compute, param), there, "nothing moved since");
            assert_eq!(known(&sent, compute, 20), Some((Arg::Cbv as u8, 0x2000)), "another argument");
        }
    }
    sent.fixed_under(true, SENT_PARAMS as u32, 9);
    assert_eq!(known(&sent, true, SENT_PARAMS as u32), None);
}

#[test]
fn arguments_recorded_in_one_go_reach_the_list_as_they_did_one_by_one() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "arguments_recorded_in_one_go_reach_the_list_as_they_did_one_by_one",
            true,
        );
    }
    unsafe {
        std::env::set_var("COROQ_COMPUTE_QUEUE", "1");
        std::env::set_var("COROQ_GPU_MARKERS", "0");
        std::env::remove_var("COROQ_CARD_TIMES");
    }
    crate::host::install_warp();
    calls::keep();
    let things = Things { roots: (0..3).map(|_| calls::a_thing()).collect(), pipelines: (0..4).map(|_| calls::a_thing()).collect() };
    let mut dice = Dice(0x6A09_E667_F3BC_C908);
    let mut sides = [false, true].map(Side::new);
    let (mut binds, mut set, mut ran, mut beside) = (0, [0usize; 2], 0, 0);
    for round in 0..600 {
        let compute = dice.one_in(3);
        let for_two_queues = compute && dice.one_in(2);
        sides.iter_mut().for_each(|side| side.begin(compute));
        for _ in 0..1 + dice.below(120) {
            let compute = compute || dice.one_in(3);
            let bind = Bind::some(&mut dice, compute, for_two_queues);
            sides.iter_mut().for_each(|side| side.bind(&things, &bind));
            binds += 1;
        }
        let [old, new] = sides.each_mut().map(Side::end);
        let mut made = calls::taken();
        assert_eq!(old[1].is_some(), new[1].is_some(), "round {round}: one way keeps a list for the compute queue");
        beside += usize::from(old[1].is_some());
        for (old, new) in old.into_iter().flatten().zip(new.into_iter().flatten()) {
            let [old, new] = &[old, new].map(|list| made.remove(&list).expect("the calls of a list"));
            assert_eq!(old.last(), Some(&Call::Closed), "round {round}");
            let (a, b) = (calls::shown(old), calls::shown(new));
            for (k, (a, b)) in a.iter().zip(&b).enumerate() {
                assert_eq!(a, b, "round {round}, compute {compute}: call {k} runs with other arguments");
            }
            assert_eq!(a.len(), b.len(), "round {round}");
            let sent = [old, new].map(|calls| calls.iter().filter(|call| arguments(call)).collect::<Vec<_>>());
            assert_eq!(sent[0], sent[1], "round {round}: other arguments are recorded, or in another order");
            assert_eq!(orders(old), orders(new), "round {round}: the rest of the list differs");
            (0..2).for_each(|k| set[k] += sent[k].len());
            ran += a.len();
        }
    }
    println!("{binds} binds, {ran} draws and dispatches compared, {set:?} arguments recorded, {beside} lists of the compute queue");
    assert!(set[0] > 100_000 && beside > 20);
}

#[test]
#[ignore = "a measure"]
fn what_the_arguments_of_a_draw_cost_each_way() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_the_arguments_of_a_draw_cost_each_way", true);
    }
    const DRAWS: usize = 400;
    crate::host::install_warp();
    calls::keep();
    calls::note_nothing();
    let mut times = [const { Vec::new() }; 2];
    let list = crate::host::made().expect("a device").new_list().expect("a list");
    let mut sents = [false, true].map(|together| Sent { together, ..Sent::default() });
    for round in 0..3_000 {
        for way in [round % 2, 1 - round % 2] {
            let sent = &mut sents[way];
            sent.begin(false);
            list.list.begin_direct(false);
            let started = Instant::now();
            for draw in 0..DRAWS as u64 {
                for param in 0..15u32 {
                    let kind = if param < 9 { Arg::Table } else { Arg::Srv };
                    unsafe { sent.set(&list, false, param, kind, draw << 16 | u64::from(param)) };
                }
                for param in 15..17u32 {
                    unsafe { sent.constants(&list, false, param, &[draw as u32, param, 3, 4, 5, 6, 7, 8]) };
                }
                sent.record_held(&list, false);
            }
            times[way].push(started.elapsed().as_nanos() as f64 / DRAWS as f64);
            list.close();
            list.reset();
        }
    }
    let [one_by_one, together] = times.map(|mut times| {
        times.sort_unstable_by(f64::total_cmp);
        times[times.len() / 2]
    });
    println!("the 17 arguments of a draw: {one_by_one:.0} ns recorded one by one, {together:.0} ns in one go");
}
