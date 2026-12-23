// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Barrier};
use std::time::Instant;

use super::super::super::indirect::execute;
use super::super::super::memo::{Asker, COUNTED_BY_EACH_DRAW, ReadCopy};
use super::super::super::{Execution, find_signature};
use super::*;
use crate::device::object::This;
use crate::memory::shadow::Shadow;
use crate::submission::descriptor::heap;
use crate::submission::draw::title_for_test::ledger::Written;
use crate::textures::resource::buffer_bytes;

const BYTES: u64 = 64 << 10;
const DRAW_BYTES: u32 = 16;
const MESH_BYTES: u32 = 12;

#[derive(Clone, Copy, Debug)]
enum Read {
    Root { at: Option<u64>, size: u64, param: u32, compute: bool, biased: bool },
    Store { at: Option<u64>, param: u32, compute: bool, writes: bool },
    Records { at: u64, count: Option<u64>, most: u32, mesh: bool, own: bool },
}

struct Reader {
    state: State,
    list: HostList,
    by_each: bool,
    lent: usize,
}

#[derive(Debug, PartialEq)]
enum Told {
    Table(bool, u32, Written),
    Ran([u64; 6]),
}

struct Buffers {
    all: Vec<(This, u64)>,
    taken: u32,
}

impl Buffers {
    fn new(count: u32, taken: u32) -> Self {
        Buffers { all: (0..count).map(|k| Self::one(k < taken)).collect(), taken }
    }

    fn one(taken: bool) -> (This, u64) {
        let made = object(&buffer(BYTES));
        let (start, len) = buffer_bytes(made).expect("a buffer's bytes");
        assert!(!taken || crate::memory::regions::take(start as usize, len as usize));
        (made, start as u64)
    }

    fn replace(&mut self, dice: &mut Dice) {
        let k = dice.below(self.all.len() as u32);
        assert_eq!(crate::memory::regions::untake(self.all[k as usize].1 as usize), k < self.taken);
        release(self.all[k as usize].0);
        self.all[k as usize] = Self::one(k < self.taken);
    }

    fn at(&self, dice: &mut Dice, fed: u64) -> u64 {
        let start = if dice.one_in(6) { fed } else { dice.of(&self.all).1 };
        let far = if dice.one_in(3) { 1024 } else { 4 };
        start + u64::from(dice.below(far)) * 16
    }

    fn read(&self, dice: &mut Dice, fed: u64) -> Read {
        let at = |dice: &mut Dice| match dice.below(24) {
            0 => None,
            1 => Some(0x7000_0000_0000),
            2 => Some(self.at(dice, fed) + 4),
            _ => Some(self.at(dice, fed)),
        };
        let (param, compute) = (dice.below(12), dice.one_in(3));
        match dice.below(10) {
            0..=3 => Read::Root {
                at: at(dice),
                size: u64::from(dice.below(3)) * 256,
                param,
                compute,
                biased: dice.one_in(2),
            },
            4..=5 => Read::Store { at: at(dice), param, compute, writes: dice.one_in(2) },
            _ => Read::Records {
                at: self.at(dice, fed),
                count: dice.one_in(4).then(|| self.at(dice, fed)),
                most: 1 + dice.below(4),
                mesh: dice.one_in(2),
                own: dice.one_in(6),
            },
        }
    }
}

impl Reader {
    fn new(by_each: bool) -> Self {
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        Reader { state: State::default(), list, by_each, lent: 0 }
    }

    fn begin(&mut self, title: &Title) {
        self.state = State::default();
        self.state.set_heaps(&[title.heap as This]);
        self.list.list.begin_direct(false);
    }

    fn copy<'l>(state: &mut State, list: &'l HostList, at: u64, len: u64) -> ReadCopy<'l> {
        state.memo.find(at, len, Asker::Indirect).map(|copy| ReadCopy::held(list, copy)).expect("a copy")
    }

    fn reads(&mut self, read: Read) {
        COUNTED_BY_EACH_DRAW.set(self.by_each);
        let Reader { state, list, by_each, lent } = self;
        match read {
            Read::Root { at, size, param, compute, biased } => {
                assert!(state.root_srv_table(list, at, size, param, compute, biased));
            }
            Read::Store { at, param, compute, writes } => assert!(state.root_uav(list, at, param, compute, writes)),
            Read::Records { at, count, most, mesh, own } => {
                let mesh = mesh && crate::host::made().is_some_and(crate::host::Host::mesh_shaders);
                state.sent.record_held(list, false);
                state.sent.record_held(list, true);
                let signature = find_signature(if mesh { 10 } else { 0 }, if mesh { MESH_BYTES } else { DRAW_BYTES });
                let records = Self::copy(state, list, at, u64::from(DRAW_BYTES * most));
                let counted = count.map(|at| (Self::copy(state, list, at, 4), at));
                let held = |copy: &Arc<Shadow>| copy.fed() || copy.owned() && list.holds_copy(copy);
                for copy in [Some(&records), counted.as_ref().map(|(copy, _)| copy)].into_iter().flatten() {
                    assert_eq!(copy.kept().is_some(), !*by_each && held(copy), "a buffer lent that its list does not hold");
                    *lent += usize::from(copy.kept().is_some());
                }
                let run = Execution::of(records.offset(at), counted.as_ref().map_or(0, |(copy, at)| copy.offset(*at)), most);
                let kept = (!own).then_some(&records);
                let of = (mesh, signature.expect("a signature"), run);
                execute(list, of, (kept, &records.buffer), counted.as_ref().map(|(copy, _)| copy));
            }
        }
    }

    fn end(&mut self) -> usize {
        self.state.sent.record_held(&self.list, false);
        self.state.sent.record_held(&self.list, true);
        self.list.close();
        self.list.list.lists_for_test()[0].expect("a list")
    }

    fn told(&self, title: &Title, calls: &[Call]) -> Vec<Told> {
        let host = heap(title.heap as This).host().expect("a view heap");
        let [first, next] = [0, 1].map(|k| host.gpu_handle(k).ptr);
        let told = |call: &Call| match *call {
            Call::View(compute, "table", param, at) => {
                let slot = (at - first) / (next - first);
                let written = ledger::written(host.slot_for_test(slot as u32).0).expect("a view written");
                assert!(written.stands(), "a root view of a buffer that is gone");
                Some(Told::Table(compute, param, written))
            }
            Call::Ran("indirect", run) => {
                assert!([run[2], run[4]].into_iter().all(ledger::is_there), "an indirect draw reads a buffer that is gone");
                Some(Told::Ran(run))
            }
            _ => None,
        };
        calls.iter().filter_map(told).collect()
    }
}

#[test]
fn draws_read_the_same_when_what_lists_share_is_counted_once_a_list() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "draws_read_the_same_when_what_lists_share_is_counted_once_a_list", true);
    }
    unsafe { std::env::remove_var("COROQ_CARD_TIMES") };
    on_warp();
    calls::keep();
    let (title, _objects) = Title::fed(0xBB67_AE85_84CA_A73B, 64, 4);
    let mut dice = Dice(0x3C6E_F372_FE94_F82B);
    let mut buffers = Buffers::new(24, 18);
    let mut sides = [true, false].map(Reader::new);
    let (mut told, mut ran) = (0, 0);
    for round in 0..400 {
        sides.iter_mut().for_each(|side| side.begin(&title));
        for step in 0..1 + dice.below(250) as usize {
            if dice.one_in(60) {
                buffers.replace(&mut dice);
            }
            let read = buffers.read(&mut dice, title.memory);
            let first = step % 2;
            sides[first].reads(read);
            sides[1 - first].reads(read);
        }
        let lists = sides.each_mut().map(Reader::end);
        let made = calls::taken();
        let [old, new] = [0, 1].map(|k| sides[k].told(&title, &made[&lists[k]]));
        for (k, (old, new)) in old.iter().zip(&new).enumerate() {
            assert_eq!(old, new, "round {round}: call {k} of the list reads something else");
        }
        assert_eq!(old.len(), new.len(), "round {round}");
        told += old.len();
        ran += old.iter().filter(|told| matches!(told, Told::Ran(_))).count();
        sides.iter_mut().for_each(|side| side.list.reset());
    }
    println!("{told} root views and indirect draws read the same, {ran} of them draws; buffers lent {:?}", sides.map(|side| side.lent));
    assert!(ran > 10_000 && told > 2 * ran - ran / 2);
}

#[test]
#[ignore = "a measure"]
fn what_eight_threads_share_costs_each_way() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_eight_threads_share_costs_each_way", true);
    }
    const THREADS: usize = 8;
    const LISTS: usize = 1_200;
    const DRAWS: usize = 300;
    unsafe { std::env::remove_var("COROQ_CARD_TIMES") };
    on_warp();
    calls::keep();
    calls::note_nothing();
    let (title, _objects) = Title::fed(0xBB67_AE85_84CA_A73B, 64, 4);
    let starts: Vec<u64> = Buffers::new(12, 12).all.into_iter().map(|(_, start)| start).collect();
    let doors = Barrier::new(THREADS);
    let times: Vec<[Vec<f64>; 2]> = std::thread::scope(|scope| {
        let works = |thread: usize| {
            let (title, starts, doors) = (&title, &starts, &doors);
            move || {
                let mut times = [const { Vec::new() }; 2];
                let mut sides = [true, false].map(Reader::new);
                for list in 0..LISTS {
                    let way = list % 2;
                    let side = &mut sides[way];
                    side.begin(title);
                    doors.wait();
                    let from = Instant::now();
                    for draw in 0..DRAWS {
                        let start = starts[(thread + draw / 16) % starts.len()];
                        let at = Some(start + (draw % 64) as u64 * 256);
                        side.reads(Read::Root { at, size: 256, param: 2, compute: false, biased: false });
                        side.reads(Read::Records { at: start + draw as u64 * 16, count: None, most: 1, mesh: false, own: false });
                    }
                    times[way].push(from.elapsed().as_nanos() as f64 / DRAWS as f64);
                    side.list.close();
                    side.list.reset();
                }
                times
            }
        };
        let all: Vec<_> = (0..THREADS).map(|thread| scope.spawn(works(thread))).collect();
        all.into_iter().map(|thread| thread.join().expect("a thread")).collect()
    });
    let [by_each, once] = [0, 1].map(|way| {
        let mut all: Vec<f64> = times.iter().flat_map(|times| times[way].iter().copied()).collect();
        all.sort_unstable_by(f64::total_cmp);
        all[all.len() / 2]
    });
    println!("a root view and an indirect draw on each of {THREADS} threads: {by_each:.0} ns counted by each draw, {once:.0} ns once a list");
}
