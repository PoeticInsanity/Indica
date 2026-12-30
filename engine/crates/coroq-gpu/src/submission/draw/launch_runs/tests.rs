// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_UINT};
use windows::core::s;

use super::super::title_for_test::calls::{self, Call};
use super::super::title_for_test::*;
use super::*;
use crate::device::object::This;
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::fed_heap::title_memory::tests::read_back;
use crate::memory::host_pools::Pool;
use crate::memory::shadow;
use crate::submission::descriptor;
use crate::submission::list::compute_tests::{host_that_says_what_is_wrong, landed, list_of, sent};
use crate::submission::list::missing_tests::program;
use crate::submission::queue::host_queues::GRAPHICS;
use crate::textures::resource::PAGEABLE_IIDS;

const ON: [(&str, &str); 3] = [("COROQ_LAUNCH_RUNS", "1"), ("COROQ_TURNS", "COROQ_LAUNCH_RUNS:1f"), ("COROQ_CARD_TIMES", "0")];
const TOLD_IN: u32 = 2;
const SUMS_AT: u32 = 4;
const OTHER_SUMS_AT: u32 = 40;
const FIRST: u64 = 512;
const OWNERS: u32 = 1024;
const SUMS: u64 = OWNERS as u64 * 4;
const OURS: usize = 4;
const TABLE: u32 = 128;
const VIEWED: u32 = 4096;

macro_rules! counted {
    () => {
        "cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
        RWByteAddressBuffer sums : register(u0, space4);
        ByteAddressBuffer runBuf : register(t245, space1);
        [numthreads(64, 1, 1)]
        void main(uint3 group : SV_GroupID, uint thread : SV_GroupIndex)
        {
        #ifdef OF_A_RUN
            uint2 launch = runBuf.Load2((ud[1].z + group.x) << 3);
        #else
            uint2 launch = uint2(ud[1].z | ud[1].w << 16, group.x);
        #endif
            uint told;
            sums.InterlockedAdd((launch.x & 0xffff) << 2, (launch.x >> 16) * 7919 + (launch.y << 6) + thread + 1, told);
        }"
    };
}

const THREE: [Fired; 3] = [(3, 0, 2), (3, 1, 5), (9, 4, 1)];

type Fired = (u32, u32, u32);

struct Fire {
    heap: This,
    samplers: This,
    sums: This,
    program: This,
}

fn sums_of(buffer: This, at: u64) {
    let desc = words(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R32_TYPELESS,
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_UAV {
                FirstElement: FIRST / 4,
                NumElements: OWNERS,
                Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                ..Default::default()
            },
        },
    });
    descriptor::create_uav(std::ptr::null(), buffer, std::ptr::null(), &desc, at);
}

fn sampler_heap() -> This {
    let words = [D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER.0 as u32, 16, 1, 0, 0, 0, 0, 0];
    made(|out| descriptor::create_heap(std::ptr::null(), words.as_ptr().cast(), &PAGEABLE_IIDS[0], out))
}

fn open_list() -> HostList {
    let list = crate::host::made().expect("WARP").new_list().expect("a list");
    list.list.begin_direct(false);
    list
}

fn read_of(buffer: This, typed: bool, at: u64) {
    let (format, flags) = match typed {
        true => (DXGI_FORMAT_R32_UINT, D3D12_BUFFER_SRV_FLAG_NONE),
        false => (DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_SRV_FLAG_RAW),
    };
    let desc = words(&D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV { FirstElement: 0, NumElements: VIEWED / 4, StructureByteStride: 0, Flags: flags },
        },
    });
    descriptor::create_srv(std::ptr::null(), buffer, &desc, at);
}

fn expected(fires: &[Fired]) -> Vec<u32> {
    let mut sums = vec![0u32; OWNERS as usize];
    for &(owner, part, groups) in fires {
        let threads = groups * 64;
        let of_all = (part * 7919).wrapping_mul(threads).wrapping_add(threads * (threads + 1) / 2);
        sums[owner as usize] = sums[owner as usize].wrapping_add(of_all);
    }
    sums
}

impl Fire {
    fn lit() -> Fire {
        let made = |source: &str| crate::host::compile(source, s!("main"), s!("cs_5_1")).expect("a program");
        let codes = [made(counted!()), made(concat!("#define OF_A_RUN\n", counted!()))];
        let program = HostPipeline::of_a_run_for_test(codes, "0 1 4 raw");
        let (heap, sums) = (view_heap(64, true), object(&buffer(BUFFER_BYTES)));
        let place = |at| descriptor::heap(heap).handle(at).expect("a place of the heap");
        [SUMS_AT, OTHER_SUMS_AT].into_iter().for_each(|at| sums_of(sums, place(at)));
        Fire { heap, samplers: sampler_heap(), sums, program }
    }

    fn of_ours(at: usize) -> Fire {
        let (program, [constants, roots, views, stores]) = HostPipeline::of_a_run_of_ours_for_test(at);
        let (heap, sums, read) = (view_heap(2 * TABLE, true), object(&buffer(BUFFER_BYTES)), object(&buffer(BUFFER_BYTES)));
        let rows = |text: &'static str| {
            text.lines().filter_map(|line| match line.split_whitespace().collect::<Vec<_>>()[..] {
                [_, table, entry, ref kind @ ..] => {
                    let at = table.parse::<u32>().expect("a table") * TABLE + entry.parse::<u32>().expect("an entry");
                    let at = descriptor::heap(heap).handle(at).expect("a place of the heap");
                    Some((at, kind.first() == Some(&"buf")))
                }
                _ => None,
            })
        };
        let first = crate::textures::resource::buffer_bytes(read).expect("bytes").0 as u64;
        let words = [first as u32, (first >> 32) as u32, VIEWED, 0];
        rows(constants).for_each(|(at, _)| descriptor::create_cbv(std::ptr::null(), &words, at));
        rows(roots).chain(rows(views)).for_each(|(at, typed)| read_of(read, typed, at));
        rows(stores).for_each(|(at, _)| sums_of(sums, at));
        Fire { heap, samplers: sampler_heap(), sums, program }
    }

    fn state(&self) -> State {
        let mut state = State::default();
        state.set_heaps(&[self.heap, self.samplers]);
        self.looks_at(&mut state, 0);
        state.set_table(true, 0, descriptor::heap(self.heap).handle(0).expect("a place"));
        state.set_pipeline(self.program);
        state
    }

    fn looks_at(&self, state: &mut State, first: u32) {
        state.set_table(true, 1, descriptor::heap(self.heap).handle(first).expect("a place"));
    }

    fn fires(&self, state: &mut State, list: &HostList, (owner, part, groups): Fired) {
        state.set_constants(true, TOLD_IN, &[owner, part], 0);
        state.dispatch(list, groups, 1, 1, false);
    }

    fn calls(&self, play: impl FnOnce(&mut State, &HostList)) -> Vec<Call> {
        let list = open_list();
        play(&mut self.state(), &list);
        drop(list.list.native_section());
        calls::taken_of(list.list.lists_for_test()[0].expect("a list"))
    }

    fn ran(&self, play: impl FnOnce(&mut State, &HostList)) -> Vec<[u32; 3]> {
        let of = |call: Call| match call {
            Call::Ran("dispatch", [x, y, z, ..]) => Some([x as u32, y as u32, z as u32]),
            _ => None,
        };
        self.calls(play).into_iter().filter_map(of).collect()
    }

    fn burns(&self, host: &crate::host::Host, card: &Card, fires: &[Fired], what: &str) -> Vec<u32> {
        let title_s = list_of(0);
        let list = crate::submission::list::host_list(title_s).expect("a list");
        let mut state = self.state();
        fires.iter().for_each(|&fired| self.fires(&mut state, list, fired));
        landed(sent(title_s, GRAPHICS, what), what);
        let at = crate::textures::resource::buffer_bytes(self.sums).expect("bytes").0 as u64 + FIRST;
        let copy = shadow::find(at, SUMS).expect("a copy on the card");
        read_back(host, card, &copy.buffer, copy.offset(at), OWNERS as usize)
    }
}

fn together(on: bool) {
    crate::diag::turns::of_a_replay(u32::from(!on));
}

fn each_alone(fires: &[Fired]) -> Vec<[u32; 3]> {
    fires.iter().map(|&(_, _, groups)| [groups, 1, 1]).collect()
}

#[test]
fn launches_that_differ_by_what_burns_alone_run_as_one_until_something_comes_between_them() {
    if !is_the_child() {
        return in_a_process_with(
            module_path!(),
            "launches_that_differ_by_what_burns_alone_run_as_one_until_something_comes_between_them",
            true,
            &ON,
        );
    }
    on_warp();
    calls::keep();
    let fire = Fire::lit();
    let other = crate::pipeline::Shader::pipeline_for_test(vec![program(7)], None).expect("a pipeline");
    let all = |state: &mut State, list: &HostList| THREE.into_iter().for_each(|fired| fire.fires(state, list, fired));
    let between = |comes: &dyn Fn(&mut State, &HostList)| {
        fire.ran(|state, list| {
            fire.fires(state, list, THREE[0]);
            comes(state, list);
            fire.fires(state, list, THREE[1]);
            fire.fires(state, list, THREE[2]);
        })
    };
    let apart = vec![[2, 1, 1], [6, 1, 1]];

    together(false);
    assert_eq!(fire.ran(all), each_alone(&THREE), "in the title's turn");
    together(true);
    assert_eq!(fire.ran(all), [[8, 1, 1]], "in ours");
    assert_eq!(between(&|_, _| {}), [[8, 1, 1]], "nothing between");
    let same_again = |state: &mut State, _: &HostList| {
        state.set_heaps(&[fire.heap, fire.samplers]);
        fire.looks_at(state, 0);
        state.set_pipeline(fire.program);
    };
    assert_eq!(between(&same_again), [[8, 1, 1]], "the same views and program set again");
    let bound_no_more = |comes: &dyn Fn(&mut State, &HostList)| {
        let before = UNBOUND.load(Relaxed);
        assert_eq!(between(comes).iter().map(|groups| groups[0]).sum::<u32>(), 8);
        UNBOUND.load(Relaxed) - before
    };
    assert_eq!(bound_no_more(&|_, _| {}), 2, "nothing between");
    assert_eq!(bound_no_more(&|_, list| list.defer(|| {})), 1, "a write to what it reads, made when the list is sent");
    let moved = |_: &mut State, _: &HostList| crate::submission::descriptor::stage::changed(1 << 40, 2 << 40);
    assert_eq!(bound_no_more(&moved), 1, "a buffer that has another copy now");
    let another_word = between(&|state, _| state.set_constants(true, TOLD_IN, &[1], 2));
    assert_eq!(another_word, [[8, 1, 1]], "a word its program does not read");

    assert_eq!(between(&|state, _| fire.looks_at(state, OTHER_SUMS_AT - SUMS_AT)), apart, "other views");
    assert_eq!(between(&|_, list| crate::submission::barriers::sync_wait(list)), apart, "a wait");
    let with_another = between(&|state, list| {
        state.set_pipeline(other);
        state.dispatch(list, 1, 1, 1, false);
        state.set_pipeline(fire.program);
    });
    assert_eq!(with_another, [[2, 1, 1], [1, 1, 1], [6, 1, 1]], "another program");
    let in_the_titles_turn = between(&|state, list| {
        together(false);
        fire.fires(state, list, (5, 5, 5));
        together(true);
    });
    assert_eq!(in_the_titles_turn, [[2, 1, 1], [5, 1, 1], [6, 1, 1]], "one of the title's own");

    for odd in [(70_000, 0, 1), (0, 70_000, 1), (0, 0, ENTRIES + 1)] {
        let ran = between(&|state, list| fire.fires(state, list, odd));
        assert_eq!(ran, [[2, 1, 1], [odd.2, 1, 1], [6, 1, 1]], "{odd:?}");
    }
    let layers = between(&|state, list| {
        state.set_constants(true, TOLD_IN, &[1, 1], 0);
        state.dispatch(list, 2, 1, 3, false);
    });
    assert_eq!(layers, [[2, 1, 1], [2, 1, 3], [6, 1, 1]], "several layers");
}

fn of_ours_with_its_tables(at: usize) -> impl Fn(&mut State, &HostList) {
    let fire = Fire::of_ours(at);
    move |state, list| {
        state.set_heaps(&[fire.heap, fire.samplers]);
        state.set_table(true, 1, descriptor::heap(fire.heap).handle(TABLE).expect("a place"));
        state.set_table(true, 0, descriptor::heap(fire.heap).handle(0).expect("a place"));
        state.set_pipeline(fire.program);
        for n in 0..500 {
            fire.fires(state, list, (n % 40, n % 7, 1 + n % 5));
        }
    }
}

#[test]
fn each_of_our_programs_of_a_run_runs_as_the_layer_that_checks_wants() {
    if !is_the_child() {
        return in_a_process_with(
            module_path!(),
            "each_of_our_programs_of_a_run_runs_as_the_layer_that_checks_wants",
            true,
            &ON,
        );
    }
    host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    for at in 0..OURS {
        let burns = of_ours_with_its_tables(at);
        for on in [false, true] {
            together(on);
            let before = [&LAUNCHES, &RUNS].map(|count| count.load(Relaxed));
            let title_s = list_of(0);
            let list = crate::submission::list::host_list(title_s).expect("a list");
            burns(&mut State::default(), list);
            let what = format!("program {at}, {}", if on { "as runs" } else { "one by one" });
            landed(sent(title_s, GRAPHICS, &what), &what);
            let [launches, runs] = [&LAUNCHES, &RUNS].map(|count| count.load(Relaxed));
            assert_eq!([launches - before[0], runs - before[1]], if on { [500, 1] } else { [0, 0] }, "{what}");
        }
    }
}

#[test]
#[ignore = "times the recording, by hand"]
fn the_time_to_record_the_launches_of_a_fire() {
    let name = "the_time_to_record_the_launches_of_a_fire";
    if !is_the_child() {
        return in_a_process_with(module_path!(), name, true, &ON);
    }
    on_warp();
    calls::keep();
    calls::note_nothing();
    let mut kept = Vec::new();
    for at in 0..OURS {
        let burns = of_ours_with_its_tables(at);
        let mut best = [f64::MAX; 2];
        for _ in 0..40 {
            for on in [false, true] {
                together(on);
                let list = open_list();
                let mut state = State::default();
                let since = Instant::now();
                burns(&mut state, &list);
                let took = since.elapsed().as_secs_f64() * 1e6 / 500.0;
                drop(list.list.native_section());
                best[usize::from(on)] = best[usize::from(on)].min(took);
                kept.push(list);
            }
        }
        println!("program {at}: {:.2} us a launch one by one, {:.2} us as runs", best[0], best[1]);
    }
}

#[test]
fn launches_left_to_the_title_are_recorded_as_before() {
    let name = "launches_left_to_the_title_are_recorded_as_before";
    if !is_the_child() {
        return in_a_process_with(module_path!(), name, true, &[("COROQ_LAUNCH_RUNS", "0")]);
    }
    on_warp();
    calls::keep();
    let fire = Fire::lit();
    let ran = fire.ran(|state, list| THREE.into_iter().for_each(|fired| fire.fires(state, list, fired)));
    assert_eq!(ran, each_alone(&THREE));
}

#[test]
fn a_run_gives_what_its_launches_give_one_by_one() {
    if !is_the_child() {
        return in_a_process_with(module_path!(), "a_run_gives_what_its_launches_give_one_by_one", true, &ON);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    let fire = Fire::lit();
    let card = Card::new(host);
    let many: Vec<Fired> = (0..1500).map(|n: u32| (n * 37 % OWNERS, n % 61, 1 + n * n % 23)).collect();
    let same_owner: Vec<Fired> = (0..300).map(|n| (5, n, 1 + n % 3)).collect();
    let mut sums = vec![0u32; OWNERS as usize];
    for (what, fires) in [("three", &THREE[..]), ("many", &many), ("one owner", &same_owner)] {
        for on in [false, true] {
            together(on);
            let what = format!("{what}, {}", if on { "as runs" } else { "one by one" });
            let now = fire.burns(host, &card, fires, &what);
            sums.iter_mut().zip(expected(fires)).for_each(|(sum, more)| *sum = sum.wrapping_add(more));
            assert!(now == sums, "{what}: {:?}", now.iter().zip(&sums).position(|(is, was)| is != was));
        }
    }
    let [launches, unbound, runs] = [&LAUNCHES, &UNBOUND, &RUNS].map(|count| count.load(Relaxed));
    assert_eq!(launches, (THREE.len() + many.len() + same_owner.len()) as u64);
    assert!(runs * 100 < launches, "{runs} runs for {launches} launches");
    assert_eq!(launches, unbound + runs, "each that goes on with a run is bound no more");
}

#[test]
fn launches_the_image_in_the_middle_leaves_out_do_not_take_the_others_with_them() {
    let name = "launches_the_image_in_the_middle_leaves_out_do_not_take_the_others_with_them";
    if !is_the_child() {
        return in_a_process_with(module_path!(), name, true, &ON);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    let (fire, card) = (Fire::lit(), Card::new(host));
    let (words, at) = host.upload_buffer(Pool::Bind, 16).expect("two words");
    unsafe { at.cast::<[u64; 2]>().write([0, 1]) };
    let [stays, goes] = crate::host::middle::Word::two_for_test(words);
    together(true);
    let mut sums = vec![0u32; OWNERS as usize];
    for (word, left_out) in [(stays, false), (goes, true)] {
        let title_s = list_of(0);
        let list = crate::submission::list::host_list(title_s).expect("a list");
        let mut state = fire.state();
        let before = [&LAUNCHES, &RUNS].map(|count| count.load(Relaxed));
        list.list.leaves_out(word, 1);
        fire.fires(&mut state, list, (1, 1, 2));
        list.list.leaves_out_to_here();
        fire.fires(&mut state, list, (2, 1, 3));
        state.launch_runs.disturbed();
        fire.fires(&mut state, list, (3, 1, 4));
        fire.fires(&mut state, list, (4, 1, 5));
        let after = [&LAUNCHES, &RUNS].map(|count| count.load(Relaxed));
        assert_eq!([after[0] - before[0], after[1] - before[1]], [4, 2], "left out: {left_out}");
        landed(sent(title_s, GRAPHICS, name), name);
        let ran: &[Fired] = if left_out { &[(3, 1, 4), (4, 1, 5)] } else { &[(1, 1, 2), (2, 1, 3), (3, 1, 4), (4, 1, 5)] };
        sums.iter_mut().zip(expected(ran)).for_each(|(sum, more)| *sum = sum.wrapping_add(more));
        let from = crate::textures::resource::buffer_bytes(fire.sums).expect("bytes").0 as u64 + FIRST;
        let copy = shadow::find(from, SUMS).expect("a copy on the card");
        let now = read_back(host, &card, &copy.buffer, copy.offset(from), OWNERS as usize);
        assert!(now == sums, "left out: {left_out}, {:?} for {:?}", &now[..6], &sums[..6]);
    }
}
