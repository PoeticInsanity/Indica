// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{Interface, s};

use super::pass::{AFTER, BEFORE, Launch, encode, made, words};
use super::told::Cut;
use super::*;
use crate::submission::barriers::{
    ACCESS_INDIRECT_ARGUMENT, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, SYNC_COMPUTE_SHADING, SYNC_EXECUTE_INDIRECT,
};

const STRIDE: usize = RECORD as usize / 4;
const TOLD: usize = 16 + PROGRAMS * 4;
const DETAILS_AT: usize = 16;

const POINTS: [u32; 3] = [16, 32, 64];
const WAVES: [u32; 3] = [16, 32, 64];

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u32) -> u32 {
        (self.roll() >> 16) as u32 % n
    }
}

#[derive(Clone, Copy)]
enum Gathered {
    AsCounted,
    Fewer,
    More,
}

#[derive(Clone)]
struct World {
    bins: Bins,
    may_be_cut: [u32; PLACES],
    launches: Vec<u32>,
    firsts: Vec<u32>,
    lists: Vec<u32>,
    counts: Vec<u32>,
    points: Vec<u32>,
}

impl World {
    fn new(seed: u64, (cases, programs, points): (u32, u32, u32), materials: u32, most: u32, gathered: Gathered) -> World {
        let mut dice = Dice(seed | 1);
        let bytes = |words: usize| (0, words as u64 * 4);
        let mut world = World {
            bins: Bins {
                launches: bytes(programs as usize * STRIDE),
                firsts: bytes(cases as usize),
                lists: bytes((cases as usize * programs as usize).div_ceil(2)),
                programs,
                points,
                cases,
            },
            may_be_cut: [0; PLACES],
            launches: (0..programs).flat_map(|_| [0, 0, 1, 7, 7, 7, 7, 7]).collect(),
            firsts: vec![0xdead_beef; cases as usize],
            lists: vec![0xffff_ffff; (cases as usize * programs as usize).div_ceil(2)],
            counts: vec![0; cases as usize],
            points: Vec::new(),
        };
        for place in 0..programs as usize {
            if dice.below(8) != 0 {
                world.may_be_cut[place / 32] |= 1 << (place % 32);
            }
        }
        let mut first = 0;
        for case in 0..cases {
            if dice.below(cases) >= materials {
                continue;
            }
            let program = (dice.below(programs) as u64 * u64::from(dice.below(programs)) / u64::from(programs)) as usize;
            let counted = 1 + if dice.below(5) == 0 { dice.below(most) } else { dice.below(most / 20 + 1) };
            let launch = &mut world.launches[program * STRIDE..][..2];
            launch[0] = launch[0].max(counted.div_ceil(points));
            let row = launch[1];
            launch[1] += 1;
            world.list(program as u32 * cases + row, case);
            world.firsts[case as usize] = first;
            world.counts[case as usize] = match gathered {
                Gathered::AsCounted => counted,
                Gathered::Fewer if dice.below(3) == 0 => dice.below(counted + 1),
                Gathered::More if dice.below(3) == 0 => counted + dice.below(3 * points),
                _ => counted,
            };
            first += counted;
        }
        world.points = (0..first + 8 * points + most).collect();
        world
    }

    fn list(&mut self, at: u32, case: u32) {
        let (word, shift) = (at as usize / 2, at % 2 * 16);
        self.lists[word] = self.lists[word] & !(0xffff << shift) | case << shift;
    }

    fn listed(&self, program: usize) -> Vec<u32> {
        let first = program * self.bins.cases as usize;
        (first..first + self.launches[program * STRIDE + 1] as usize).map(|at| self.lists[at / 2] >> (at % 2 * 16) & 0xffff).collect()
    }

    fn may_be_cut(&self, program: usize) -> bool {
        self.may_be_cut[program / 32] >> (program % 32) & 1 == 1
    }

    fn buffers(&self) -> [&Vec<u32>; 4] {
        [&self.launches, &self.firsts, &self.lists, &self.counts]
    }

    fn useful(&self) -> u32 {
        let of = |program: usize| {
            let across = self.launches[program * STRIDE];
            self.listed(program).iter().map(|&case| self.counts[case as usize].div_ceil(self.bins.points).min(across)).sum::<u32>()
        };
        (0..self.bins.programs as usize).map(of).sum()
    }

    fn asked(&self) -> u32 {
        self.launches.chunks(STRIDE).map(|launch| launch[0] * launch[1]).sum()
    }
}

struct Card {
    device: crate::host::SoftwareDevice,
    queue: ID3D12CommandQueue,
    pass: super::pass::Pass,
    root: ID3D12RootSignature,
    shades: [ID3D12PipelineState; POINTS.len()],
    signature: ID3D12CommandSignature,
}

impl Card {
    fn new() -> Card {
        let device = crate::host::software_device();
        let buffer = |register| crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, register);
        let params = [crate::host::root_param_constants(0, 3), buffer(0), buffer(1), buffer(2), buffer(3), buffer(4)];
        let root = crate::host::root_signature_from_params(&device, &params).expect("a root signature");
        let argument = D3D12_INDIRECT_ARGUMENT_DESC { Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH, ..Default::default() };
        let desc = D3D12_COMMAND_SIGNATURE_DESC { ByteStride: 32, NumArgumentDescs: 1, pArgumentDescs: &argument, NodeMask: 0 };
        let mut signature = None;
        unsafe { device.CreateCommandSignature(&desc, None, &mut signature) }.expect("a command signature");
        let shades = POINTS.map(|points| {
            let source = format!("#define POINTS {points}\n{}", include_str!("tests/shades.hlsl"));
            let code = crate::host::compile(&source, s!("main"), s!("cs_5_1")).expect("compiled");
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            unsafe { device.CreateComputePipelineState(&desc) }.expect("what shades")
        });
        Card {
            shades,
            queue: unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue"),
            pass: made(&device).expect("the pass"),
            root,
            signature: signature.expect("a command signature"),
            device,
        }
    }

    fn buffer(&self, heap: D3D12_HEAP_TYPE, bytes: u64) -> ID3D12Resource {
        let (flags, state) = match heap {
            D3D12_HEAP_TYPE_UPLOAD => (D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ),
            D3D12_HEAP_TYPE_READBACK => (D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST),
            _ => (D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON),
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
        made.expect("a buffer")
    }

    fn run(&self, given: &[&Vec<u32>], work: impl Fn(&ID3D12GraphicsCommandList, &[ID3D12Resource])) -> Vec<Vec<u32>> {
        let bytes = |words: &Vec<u32>| words.len() as u64 * 4;
        let made = |heap| given.iter().map(|words| self.buffer(heap, bytes(words))).collect::<Vec<_>>();
        let [up, on_card, back] = [D3D12_HEAP_TYPE_UPLOAD, D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_READBACK].map(made);
        unsafe {
            let allocator: ID3D12CommandAllocator =
                self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
            let turn = |before, after| {
                let turns: Vec<_> = on_card.iter().map(|buffer| crate::host::transition(buffer, before, after)).collect();
                list.ResourceBarrier(&turns);
            };
            for ((words, up), on_card) in given.iter().zip(&up).zip(&on_card) {
                let mut to = std::ptr::null_mut();
                up.Map(0, None, Some(&mut to)).expect("mapped");
                to.cast::<u32>().copy_from_nonoverlapping(words.as_ptr(), words.len());
                up.Unmap(0, None);
                list.CopyBufferRegion(on_card, 0, up, 0, bytes(words));
            }
            turn(D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            work(&list, &on_card);
            turn(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            for ((words, back), on_card) in given.iter().zip(&back).zip(&on_card) {
                list.CopyBufferRegion(back, 0, on_card, 0, bytes(words));
            }
            list.Close().expect("closed");
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
            self.device.GetDeviceRemovedReason().expect("the device is still there");
            let read = |(words, back): (&&Vec<u32>, &ID3D12Resource)| {
                let mut from = std::ptr::null_mut();
                back.Map(0, None, Some(&mut from)).expect("mapped");
                let read = std::slice::from_raw_parts(from.cast::<u32>(), words.len()).to_vec();
                back.Unmap(0, None);
                read
            };
            given.iter().zip(&back).map(read).collect()
        }
    }

    fn cut(&self, world: &World, packs: bool) -> (World, Cut, Vec<u32>) {
        let told = vec![0; TOLD];
        let [launches, firsts, lists, counts] = world.buffers();
        let all = self.run(&[launches, firsts, lists, counts, &told], |list, buffers| {
            let at = |n: usize| unsafe { buffers[n].GetGPUVirtualAddress() };
            let words = words(&world.bins, world.may_be_cut, packs, [0, DETAILS_AT as u32 * 4]);
            encode(list, &self.pass, &[Launch { words, buffers: [0, 1, 2, 3].map(at), told: at(4) }]);
        });
        let [launches, firsts, lists, counts, told] = all.try_into().expect("five buffers");
        let cut = Cut::read(|n| told[n]);
        (World { launches, firsts, lists, counts, ..world.clone() }, cut, told[DETAILS_AT..].to_vec())
    }

    fn shaded(&self, world: &World, wave: u32) -> Vec<u32> {
        let shades = &self.shades[POINTS.iter().position(|&points| points == world.bins.points).expect("what shades")];
        let shaded = vec![0; 2 + 2 * world.points.len()];
        let [launches, firsts, lists, counts] = world.buffers();
        let mut all = self.run(&[launches, firsts, lists, counts, &world.points, &shaded], |list, buffers| unsafe {
            let [to_read, back] = [
                (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT),
                (D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
            ]
            .map(|(before, after)| crate::host::transition(&buffers[0], before, after));
            list.ResourceBarrier(&[to_read]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(shades);
            for (n, buffer) in buffers[1..].iter().enumerate() {
                list.SetComputeRootUnorderedAccessView(1 + n as u32, buffer.GetGPUVirtualAddress());
            }
            for program in 0..world.bins.programs {
                let words = [program, world.bins.cases, wave];
                list.SetComputeRoot32BitConstants(0, 3, words.as_ptr().cast(), 0);
                list.ExecuteIndirect(&self.signature, 1, &buffers[0], u64::from(program) * RECORD, None, 0);
            }
            list.ResourceBarrier(&[back]);
        });
        all.pop().expect("what was shaded")
    }
}

fn worlds() -> Vec<(&'static str, World)> {
    use Gathered::*;
    let small = |points| (1024, 40, points);
    vec![
        ("as the town asks", World::new(3, (16_386, 363, 32), 1500, 4000, AsCounted)),
        ("fewer points gathered than counted", World::new(5, (4096, 100, 32), 600, 3000, Fewer)),
        ("more points gathered than counted", World::new(7, (4096, 100, 32), 600, 3000, More)),
        ("few points", World::new(11, (4096, 100, 32), 300, 90, AsCounted)),
        ("hardly a place free", World::new(13, small(32), 1010, 3000, AsCounted)),
        ("an odd number of places", World::new(17, (1025, 41, 32), 200, 9000, Fewer)),
        ("in groups of 16", World::new(19, small(16), 200, 2000, Fewer)),
        ("in groups of 64", World::new(23, small(64), 200, 9000, More)),
    ]
}

#[test]
fn every_point_is_lit_as_before_whatever_the_size_of_a_wave() {
    assert!(!include_str!("packed.hlsl").contains("Wave"), "the pass knows nothing of waves");
    let card = Card::new();
    for (name, world) in worlds() {
        let (cut, told, by_program) = card.cut(&world, true);
        println!("{name}: {told:?}");
        assert!(told.done && told.wrong == 0, "{name}: {told:?}");
        assert_eq!((told.before, told.useful), (world.asked(), world.useful()), "{name}");
        assert_eq!(told.after, cut.asked(), "{name}");
        assert!(told.after <= told.before, "{name}: {told:?}");
        for program in 0..world.bins.programs as usize {
            let [was, now] = [&world, &cut].map(|world| (&world.launches[program * STRIDE..][..STRIDE], world.listed(program)));
            assert!(now.1.starts_with(&was.1) && was.0[2..] == now.0[2..], "{name}, program {program}");
            assert!(world.may_be_cut(program) || was == now, "{name}, program {program}");
            let [before, after] = [was.0, now.0].map(|launch| launch[0] * launch[1]);
            assert_eq!(by_program[program * 4..][..2], [before, after], "{name}, program {program}");
        }
        for wave in WAVES {
            let [before, after] = [&world, &cut].map(|world| card.shaded(world, wave));
            assert_eq!([before[0], after[0]], [told.before, told.after], "{name}, waves of {wave}");
            assert!(before[2..].iter().any(|&word| word != 0), "{name}: nothing was lit");
            assert!(before[2..] == after[2..], "{name}, waves of {wave}: a point is not lit as before");
        }
    }
}

#[test]
fn the_town_is_cut_down_to_little_more_than_what_has_a_point() {
    let (name, world) = worlds().swap_remove(0);
    let (_, told, _) = Card::new().cut(&world, true);
    let empty = |launched: u32| launched - told.useful;
    assert!(empty(told.after) * 3 < empty(told.before), "{name}: {told:?}");
}

#[test]
fn a_piece_left_out_or_cut_short_is_seen() {
    let card = Card::new();
    let (_, world) = worlds().swap_remove(1);
    let (cut, told, _) = card.cut(&world, true);
    assert!(told.cut > 0, "{told:?}");
    let as_before = card.shaded(&world, 32);
    let program = (0..world.bins.programs as usize)
        .find(|&program| cut.launches[program * STRIDE + 1] > world.launches[program * STRIDE + 1])
        .expect("a program cut into pieces");
    let last = *cut.listed(program).last().expect("a piece") as usize;
    let mut left_out = cut.clone();
    left_out.launches[program * STRIDE + 1] -= 1;
    let mut narrower = cut.clone();
    narrower.launches[program * STRIDE] -= 1;
    let mut shorter = cut.clone();
    shorter.counts[last] -= 1;
    let mut elsewhere = cut.clone();
    elsewhere.firsts[last] += 1;
    assert!(card.shaded(&cut, 32)[2..] == as_before[2..]);
    for (what, wrong) in [("left out", left_out), ("narrower", narrower), ("shorter", shorter), ("elsewhere", elsewhere)] {
        assert!(card.shaded(&wrong, 32)[2..] != as_before[2..], "a piece {what} is not seen");
    }
}

#[test]
fn a_set_cut_twice_is_still_lit_as_before() {
    let card = Card::new();
    for (name, world) in worlds() {
        let (once, first, _) = card.cut(&world, true);
        let (twice, second, _) = card.cut(&once, true);
        assert_eq!(first.wrong, 0, "{name}: {first:?}");
        match second.wrong {
            0 => assert_eq!(second.useful, first.useful, "{name}: {second:?}"),
            _ => assert!(second.wrong == 2 && second.rows > 8192 && twice.buffers() == once.buffers(), "{name}: {second:?}"),
        }
        assert!(card.shaded(&twice, 32)[2..] == card.shaded(&world, 32)[2..], "{name}: {second:?}");
    }
}

#[test]
fn the_waits_cover_what_the_title_does_on_both_sides() {
    let [title, ours] = [SYNC_COMPUTE_SHADING | SYNC_EXECUTE_INDIRECT, SYNC_COMPUTE_SHADING];
    let reads = ACCESS_SHADER_RESOURCE | ACCESS_INDIRECT_ARGUMENT;
    assert_eq!((BEFORE.sync, AFTER.sync), ([title, ours], [ours, title]));
    assert!([BEFORE.access[0], AFTER.access[1]].iter().all(|access| access & (reads | ACCESS_UNORDERED_ACCESS) == *access));
    assert!(BEFORE.access[0] & reads == reads && AFTER.access[1] & reads == reads);
    assert_eq!([BEFORE.access[1], AFTER.access[0]], [ACCESS_UNORDERED_ACCESS; 2]);
}

#[test]
fn what_is_only_counted_or_not_understood_stays_as_it_was() {
    let card = Card::new();
    let (_, world) = worlds().swap_remove(1);
    let stays = |world: &World, packs: bool, wrong: u32| {
        let (after, told, _) = card.cut(world, packs);
        assert!(after.buffers() == world.buffers(), "{told:?}");
        assert!(told.done && told.wrong == wrong, "{told:?}");
        told
    };
    let counted = stays(&world, false, 0);
    let (_, cut, _) = card.cut(&world, true);
    assert_eq!(counted, cut, "counted as it would be cut");
    let program = (0..world.bins.programs as usize).find(|&program| world.launches[program * STRIDE + 1] > 2).expect("a program");
    let given = |place: usize, value: u32| {
        let mut world = world.clone();
        world.launches[program * STRIDE + place] = value;
        world
    };
    stays(&given(0, 0x1_0000), true, 1);
    stays(&given(1, 8193), true, 1);
    stays(&given(2, 2), true, 1);
    let mut astray = world.clone();
    astray.list(program as u32 * world.bins.cases + 1, world.bins.cases);
    stays(&astray, true, 4);
    let mut crowded = world.clone();
    let full = (0..world.bins.programs as usize).find(|&program| world.launches[program * STRIDE + 1] > 3).expect("a program");
    crowded.launches[full * STRIDE] = 0xffff;
    world.listed(full).iter().for_each(|&case| crowded.counts[case as usize] = 0x7fff_ffff);
    stays(&crowded, true, 8);
    let mut none = world.clone();
    none.may_be_cut = [0; PLACES];
    assert_eq!(stays(&none, true, 0).cut, 0);
    let mut empty = world.clone();
    empty.launches.chunks_mut(STRIDE).for_each(|launch| launch[..2].fill(0));
    let told = stays(&empty, true, 0);
    assert_eq!([told.before, told.after, told.rows, told.cut], [0; 4]);
    let many = World::new(29, (16_386, 363, 32), 16_000, 60, Gathered::AsCounted);
    stays(&many, true, 2);
}

fn bins_at(at: u64) -> Bins {
    Bins { launches: (at, 0x2000), firsts: (at + 0x1_0000, 0x1000), lists: (at + 0x2_0000, 0x10_0000), programs: 256, points: 32, cases: 1024 }
}

const COUNTS: Bytes = (0x99_0000, 0x1000);
const CUT: u64 = 0x2302_56e2_0bfd_61ab;
const LEFT: u64 = 0x130d_3d04_172e_5456;

#[test]
fn a_set_is_cut_once_its_programs_are_known_and_only_where_it_pays() {
    let mut noted = Noted::new();
    let bins = bins_at(0x10_0000);
    let frame = |noted: &mut Noted, now: u64| {
        noted.sorted(bins, now);
        noted.gathered(1, (bins.firsts.0, COUNTS), now, true)
    };
    assert!(frame(&mut noted, 8).is_none(), "nothing is known of the programs");
    noted.launched(bins.launches.0 + 3 * RECORD, CUT);
    noted.launched(bins.launches.0 + 5 * RECORD, LEFT);
    noted.launched(bins.launches.0 + 7 * RECORD + 4, CUT);
    noted.launched(bins.launches.0 + 300 * RECORD, CUT);
    let asked = frame(&mut noted, 9).expect("counted for the first time");
    assert_eq!((asked.kind, asked.time, asked.may_be_cut[0]), (1, 0, 1 << 3));
    assert!(asked.may_be_cut[1..].iter().all(|&word| word == 0));
    assert!(frame(&mut noted, 10).is_none(), "what it saves is not known");
    noted.saved(1, 0, LEAST_SAVED - 1);
    assert!((11..9 + PROBED_EVERY).all(|now| frame(&mut noted, now).is_none()), "it does not pay");
    assert!(frame(&mut noted, 9 + PROBED_EVERY).is_some(), "counted again");
    noted.saved(1, 0, LEAST_SAVED);
    assert!((42..60).all(|now| frame(&mut noted, now).is_some()), "it pays");
    noted.launched(bins.launches.0 + 3 * RECORD, LEFT);
    noted.launched(bins.launches.0 + 3 * RECORD, CUT);
    assert!(frame(&mut noted, 60).is_none(), "another program was launched there once");
}

#[test]
fn a_place_another_program_takes_is_never_cut_again_and_the_others_are_learnt_anew() {
    let mut noted = Noted::new();
    let bins = bins_at(0x10_0000);
    let other = *proved::PROVED.iter().find(|&&program| program != CUT).expect("another program");
    let learnt = |noted: &mut Noted, now: u64, third: u64| {
        noted.sorted(bins, now);
        noted.gathered(1, (bins.firsts.0, COUNTS), now, true);
        noted.launched(bins.launches.0 + 2 * RECORD, CUT);
        noted.launched(bins.launches.0 + 3 * RECORD, third);
        noted.kinds[1].may_be_cut[0]
    };
    assert_eq!((learnt(&mut noted, 8, CUT), noted.moved), (0b1100, 0));
    assert_eq!((learnt(&mut noted, 16, other), noted.moved), (0, 1), "nothing is cut before all is learnt anew");
    assert_eq!((learnt(&mut noted, 24, other), noted.moved), (0b0100, 1));
    assert_eq!((learnt(&mut noted, 32, CUT), noted.moved), (0, 2));
    assert_eq!((learnt(&mut noted, 40, CUT), noted.moved), (0b0100, 2), "a place that changed stays as the title asks");
}

#[test]
fn a_set_gathered_twice_or_of_another_shape_is_left_as_it_is() {
    let mut noted = Noted::new();
    let bins = bins_at(0x10_0000);
    let known = |noted: &mut Noted, now| {
        noted.sorted(bins, now);
        noted.gathered(1, (bins.firsts.0, COUNTS), now, true);
        noted.launched(bins.launches.0 + 3 * RECORD, CUT);
        noted.sorted(bins, now + 1);
    };
    known(&mut noted, 1);
    assert!(noted.gathered(1, (bins.firsts.0 + 4, COUNTS), 2, true).is_none(), "not a set that was sorted");
    assert!(noted.gathered(1, (bins.firsts.0, (COUNTS.0, 0xffc)), 2, true).is_none(), "too few counts");
    assert!(!noted.stopped && noted.gathered(1, (bins.firsts.0, COUNTS), 2, true).is_none(), "gathered twice");
    noted.sorted(bins, 4);
    assert!(noted.gathered(1, (bins.firsts.0, COUNTS), 40, true).is_none(), "sorted long before");
    noted.sorted(bins, 41);
    assert!(noted.gathered(1, (bins.firsts.0, COUNTS), 41, true).is_some());
    assert!(noted.gathered(1, (bins.firsts.0, COUNTS), 41, true).is_none() && noted.stopped, "gathered once cut");
    noted.sorted(bins, 90);
    assert!(noted.gathered(1, (bins.firsts.0, COUNTS), 90, true).is_none(), "stopped for good");
    let holds = |change: fn(&mut Bins)| {
        let mut bins = bins;
        change(&mut bins);
        bins.holds()
    };
    assert!(holds(|_| ()));
    assert!(!holds(|bins| bins.programs = 0) && !holds(|bins| bins.programs = 513));
    assert!([0, 1, 16, 31, 33, 64, 128].into_iter().all(|points| !Bins { points, ..bins }.holds()));
    assert!(!holds(|bins| bins.cases = MOST_CASES + 1) && !holds(|bins| bins.launches.1 = 0x1fff));
    assert!(!holds(|bins| bins.firsts.1 = 0xfff) && !holds(|bins| bins.lists.1 = 0x7_ffff));
}

#[test]
fn a_set_of_as_many_programs_as_another_is_known_by_its_own() {
    let mut noted = Noted::new();
    let (first, mut second) = (bins_at(0x10_0000), bins_at(0x80_0000));
    noted.sorted(first, 1);
    noted.sorted(second, 1);
    for (kind, bins) in [(1, first), (2, second)] {
        noted.gathered(kind, (bins.firsts.0, COUNTS), 1, true);
    }
    noted.launched(first.launches.0, CUT);
    noted.launched(second.launches.0 + RECORD, CUT);
    assert_eq!([1, 2].map(|kind: usize| noted.kinds[kind].may_be_cut[0]), [1, 2]);
    second.programs = 255;
    noted.sorted(second, 2);
    assert!(noted.gathered(2, (second.firsts.0, COUNTS), 2, true).is_none(), "its programs have moved");
    assert_eq!([1, 2].map(|kind: usize| noted.kinds[kind].may_be_cut[0]), [1, 0]);
}

#[test]
fn the_switch_and_the_programs_are_the_ones_known() {
    assert_eq!([None, Some(""), Some("0"), Some(" off ")].map(mode_for), [Mode::Off; 4]);
    assert_eq!([Some("1"), Some(" on "), Some("count")].map(mode_for), [Mode::Packs, Mode::Packs, Mode::Counts]);
    assert!(proved::PROVED.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(proved::may_be_cut(CUT) && !proved::may_be_cut(LEFT));
    let kinds: Vec<usize> = GATHERS.iter().flat_map(|(_, into)| into.iter().map(|into| into.kind)).collect();
    assert_eq!(kinds, (0..KINDS).collect::<Vec<_>>());
    assert!(GATHERS.iter().all(|(program, _)| !proved::may_be_cut(*program)));
}
