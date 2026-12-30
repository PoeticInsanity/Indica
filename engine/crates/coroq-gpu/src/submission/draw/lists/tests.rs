// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::emulated::samples::Pixels;
use coroq_shader::emit::emulated::shared::{
    BOUNDED, COPIES_AT, Copies, Counted, LIST_AT, NAMED, NO_NAMES, Names, Of, UNLISTED, triangle,
};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::canvas_for_test::{Canvas, device, words_of};
use super::super::title_for_test::{Dice, in_a_process_of_its_own, in_a_process_with, is_the_child, on_warp};
use super::*;
use crate::memory::host_pools::Pool;
use crate::pipeline::translator;
use crate::submission::barriers::{ACCESS_COMMON, GlobalBarrier, SYNC_ALL};
use crate::submission::frame;
use crate::submission::indirect::lists::{AT_ONCE, ROOM_BYTES};

const KEY: usize = 1;
const LISTS_AT: u32 = 1;
const NAMED_BY_ITSELF: u32 = 64;
const HELD: u32 = 1100;
const MOST_AT_A_TIME: u32 = 900;
const SHIFTS: usize = 4096;
const WORDS_AT: u32 = 5000;
const EVERYTHING: GlobalBarrier = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] };

struct Drawn {
    reads: Reads,
    word: u32,
    given: [u32; 3],
    mesh: Vec<u32>,
    names: Vec<u32>,
    list: u32,
    counted: u32,
    values: Vec<u32>,
    at: u32,
    told: bool,
}

fn some_mesh(dice: &mut Dice, pieces: u32, power: u32) -> Vec<u32> {
    let most = 128 >> power;
    let (mut rows, mut corners) = (Vec::new(), Vec::new());
    let mut some_counts = || {
        let own = 3 + dice.below(most - 2);
        let [vertices, triangles] = [own, most].map(|sane| if dice.one_in(9) { 128 } else { sane });
        (own, vertices, 1 + dice.below(triangles))
    };
    let counts: Vec<_> = (0..if power == 0 { pieces } else { 1 }).map(|_| some_counts()).collect();
    for piece in 0..pieces as usize {
        let (own, vertices, triangles) = counts[piece % counts.len()];
        let (first, noise) = (corners.len() as u32, dice.roll() as u32);
        rows.extend([vertices - 1 | triangles - 1 << 7 | noise << 16, first << 16 | noise >> 16, noise, !noise]);
        corners.extend((0..triangles).map(|_| {
            let [a, b, c] = [(); 3].map(|()| dice.below(own));
            a | b << 7 | c << 14 | dice.below(1 << 11) << 21
        }));
    }
    let noise = [dice.roll() as u32, dice.roll() as u32];
    [pieces | dice.below(1 << 15) << 17].into_iter().chain(noise).chain(rows).chain(corners).collect()
}

impl Drawn {
    fn some(dice: &mut Dice, n: u32) -> Drawn {
        let names = Names {
            user: dice.one_in(2).then_some(3),
            kind: dice.of(&[None, Some(how::FLOATS), Some(how::NUMBERS)]),
            below_zero: dice.one_in(2),
        };
        let words = Entry { user: 2, entry: 7 + dice.below(3) };
        let list = (Entry { user: 2, entry: 40 + dice.below(3) }, dice.one_in(2));
        let reads = Reads {
            mesh: Entry { user: 1, entry: dice.below(6) },
            word: Some(0),
            wraps: dice.one_in(2),
            copies: Copies::Any,
            names: Some(names),
            skips_names: false,
            counted: Some(Counted { words, list: Some(list) }),
        };
        let power = if dice.one_in(3) { 1 + dice.below(3) } else { 0 };
        let pieces = if power != 0 && !dice.one_in(3) { 1 } else { 1 + dice.below(9) };
        let groups = if dice.one_in(12) { 0 } else { 1 + dice.below(24) };
        let (named, bounded) = (!dice.one_in(3), dice.one_in(2));
        let (list, from) = (NAMED_BY_ITSELF + n, 16 * dice.below(60));
        let own = if bounded { dice.below(200) } else { list | from << 6 };
        let limit = ((groups << power) + 3).saturating_sub(dice.below(6));
        let some_name = |_| {
            let instance = if dice.one_in(8) { 0x8000 } else { 0 } | dice.below(0x8000);
            instance << 16 | dice.below(pieces)
        };
        let names = (0..from + (groups + 1 << power)).map(some_name).collect();
        Drawn {
            reads,
            word: power << COPIES_AT | own | if named { NAMED } else { 0 } | if bounded { BOUNDED } else { 0 },
            given: [groups, if dice.one_in(15) { 0 } else { 1 }, 1],
            mesh: some_mesh(dice, pieces, power),
            names,
            list,
            counted: limit << 15 | if dice.one_in(5) { NO_NAMES } else { from >> 4 },
            values: Vec::new(),
            at: 0,
            told: n != 0 && dice.one_in(3),
        }
    }

    fn groups(&self) -> u32 {
        let none = self.given[1] == 0 || self.given[0] > 65_535 || self.mesh[0] & PIECES == 0;
        if none { 0 } else { self.given[0] }
    }

    fn triangles(&self) -> Vec<[u32; 3]> {
        let told = |group, thread| {
            triangle(&self.reads, self.word, [group, thread], &mut |of, at| match of {
                Of::Mesh => self.mesh[at as usize / 4],
                Of::Names(list) => {
                    assert_eq!(list, self.list);
                    self.names.get(at as usize).copied().unwrap_or(0)
                }
                Of::Words => self.counted,
                Of::List => self.list,
            })
        };
        let numbered = |group, corners: [u32; 3]| corners.map(|corner| group << 7 | corner);
        (0..self.groups()).flat_map(|group| (0..128).filter_map(move |thread| Some(numbered(group, told(group, thread)?)))).collect()
    }
}

struct Memory {
    words: Vec<u32>,
    views: Vec<(u32, u32, u32, DXGI_FORMAT)>,
    shifts: Vec<u32>,
    lists: Vec<u32>,
    held: u32,
}

impl Memory {
    fn new() -> Memory {
        translator::set_view_title_limit(WORDS_AT - 1);
        translator::set_view_heap_limit(WORDS_AT);
        Memory { words: Vec::new(), views: Vec::new(), shifts: vec![0; SHIFTS], lists: Vec::new(), held: HELD }
    }

    fn placed(&mut self, words: &[u32], of: usize, more: usize) -> u32 {
        self.words.resize(self.words.len().next_multiple_of(of / 4) + more, 0xdead_beef);
        let at = self.words.len() as u32 * 4;
        self.words.extend_from_slice(words);
        at
    }

    fn raw(&mut self, slot: u32, words: &[u32], dice: &mut Dice) {
        let more = dice.below(64);
        let at = self.placed(words, 256, more as usize);
        self.shifts[slot as usize] = 4 * more;
        self.views.push((slot, at - 4 * more, words.len() as u32 + more, DXGI_FORMAT_R32_TYPELESS));
    }

    fn typed(&mut self, slot: u32, words: &[u32], format: DXGI_FORMAT, dice: &mut Dice) {
        let at = self.placed(words, 4, dice.below(7) as usize);
        self.shifts[slot as usize] = dice.below(1000);
        self.views.push((slot, at, words.len() as u32, format));
    }

    fn slot(&mut self) -> u32 {
        self.held += 1;
        self.held - 1
    }

    fn holds(&mut self, words: &[u32], dice: &mut Dice) -> u32 {
        if dice.one_in(2) {
            return 1 << 31 | self.placed(words, 16, 0) >> 4;
        }
        let slot = self.slot();
        self.raw(slot, words, dice);
        slot
    }

    fn keep(&mut self, d: &mut Drawn, dice: &mut Dice) {
        let Reads { mesh, names: Some(names), counted: Some(Counted { words, list: Some((list, constants)) }), .. } = d.reads else {
            panic!("a draw that reads all")
        };
        let table = self.lists.len() as u32;
        let own = 1100;
        self.lists.resize(self.lists.len() + 100 + own, u32::MAX);
        d.values = [d.word, table, table + 10, table + 100].into_iter().enumerate().map(|(n, at)| if n == 0 { at } else { at << 5 }).collect();
        self.lists[(table + mesh.entry) as usize] = self.holds(&d.mesh, dice);
        let mut counts: Vec<u32> = (0..210).map(|_| dice.roll() as u32).collect();
        counts[(d.word & 0xff) as usize % 210] = d.counted;
        self.lists[(table + 10 + words.entry) as usize] = self.holds(&counts, dice);
        let mut of_the_list: Vec<u32> = (0..512).map(|_| dice.roll() as u32).collect();
        of_the_list[LIST_AT as usize / 4] = d.list;
        self.lists[(table + 10 + list.entry) as usize] = if constants {
            let (slot, at) = (self.slot(), self.placed(&of_the_list, 256, 0));
            self.views.push((slot, at, 512, DXGI_FORMAT_UNKNOWN));
            slot
        } else {
            self.holds(&of_the_list, dice)
        };
        let slot = if names.user.is_some() { self.slot() } else { d.list };
        if names.user.is_some() {
            self.lists[(table + 100 + d.list) as usize] = slot;
        }
        match names.kind {
            None => self.raw(slot, &d.names, dice),
            Some(how::FLOATS) => self.typed(slot, &d.names, DXGI_FORMAT_R32_FLOAT, dice),
            Some(_) => self.typed(slot, &d.names, DXGI_FORMAT_R32_UINT, dice),
        }
    }
}

fn uploaded(words: &[u32]) -> ID3D12Resource {
    let host = crate::host::made().expect("a device");
    let (buffer, data) = host.upload_buffer(Pool::Geometry, size_of_val(words) as u64).expect("a buffer");
    unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), data.cast::<u32>(), words.len()) };
    buffer
}

struct Held {
    heap: ID3D12DescriptorHeap,
    shifts: ID3D12Resource,
    _memory: [ID3D12Resource; 2],
}

fn address(of: &ID3D12Resource) -> u64 {
    unsafe { of.GetGPUVirtualAddress() }
}

fn shown(memory: &Memory) -> Held {
    let device = device();
    let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    let desc = D3D12_DESCRIPTOR_HEAP_DESC {
        Type: kind,
        NumDescriptors: WORDS_AT + 1,
        Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
        NodeMask: 0,
    };
    let heap: ID3D12DescriptorHeap = unsafe { device.CreateDescriptorHeap(&desc) }.expect("a heap");
    let (start, step) = unsafe { (heap.GetCPUDescriptorHandleForHeapStart().ptr, device.GetDescriptorHandleIncrementSize(kind)) };
    let [words, lists, shifts] = [&memory.words, &memory.lists, &memory.shifts].map(|words| uploaded(words));
    let show = |of: &ID3D12Resource, (slot, at, many, format): (u32, u32, u32, DXGI_FORMAT)| {
        let to = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + slot as usize * step as usize };
        if format == DXGI_FORMAT_UNKNOWN {
            let desc = D3D12_CONSTANT_BUFFER_VIEW_DESC { BufferLocation: address(of) + u64::from(at), SizeInBytes: 4 * many };
            return unsafe { device.CreateConstantBufferView(Some(&desc), to) };
        }
        let raw = format == DXGI_FORMAT_R32_TYPELESS;
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    FirstElement: u64::from(at / 4),
                    NumElements: many,
                    StructureByteStride: 0,
                    Flags: if raw { D3D12_BUFFER_SRV_FLAG_RAW } else { D3D12_BUFFER_SRV_FLAG_NONE },
                },
            },
        };
        unsafe { device.CreateShaderResourceView(of, Some(&desc), to) };
    };
    memory.views.iter().for_each(|&view| show(&words, view));
    show(&words, (WORDS_AT, 0, memory.words.len() as u32, DXGI_FORMAT_R32_TYPELESS));
    show(&lists, (LISTS_AT, 0, memory.lists.len() as u32, DXGI_FORMAT_R32_TYPELESS));
    Held { heap, shifts, _memory: [words, lists] }
}

struct Listed {
    arguments: Vec<[u32; 5]>,
    corners: Vec<u32>,
}

struct Recorded {
    list: HostList,
    read: ID3D12Resource,
    draws: usize,
}

const ALL_THE_LISTS: u64 = (lists::ROOMS + 1) * ROOM_BYTES;

fn place(groups_before: u32) -> u32 {
    384 * (1 + groups_before)
}

const PIECES: u32 = 0x1_ffff;
const NOTHING: [u32; 5] = [0, 1, 0, 0, 0];

fn alone(groups: u32) -> [u32; 5] {
    [384, groups, 0, 0, 0]
}

fn arguments_of(draws: usize) -> u64 {
    u64::from(AT_ONCE.max(draws as u32) * INDEXED_STRIDE).next_multiple_of(256)
}

fn recorded(held: &Held, records: &ID3D12Resource, draws: &[&Drawn], anew_every: usize) -> Recorded {
    let host = crate::host::made().expect("a device");
    let list = host.new_list().expect("a list");
    let heap = Some(held.heap.clone());
    list.list.call(move |l| unsafe { l.SetDescriptorHeaps(std::slice::from_ref(&heap)) });
    let bytes = arguments_of(draws.len());
    let read = host.read_back_buffer(Pool::Bind, bytes + ALL_THE_LISTS).expect("a buffer to read");
    let mut places = Vec::new();
    for (n, d) in draws.iter().enumerate() {
        if n % anew_every == 0 {
            list.list.notes().lists.close();
        }
        let from = if d.told { Groups::Told(d.given[0]) } else { Groups::Written(records, d.at.into()) };
        if !lists::takes(&list, from, KEY) {
            lists::opens(&list, from, (KEY, address(&held.shifts)), true).expect("a series");
        }
        let asked = asked(&d.reads, (LISTS_AT, &d.values)).expect("what the draw reads");
        places.push(lists::asks(&list, from, KEY, asked).expect("a place in the series"));
    }
    list.list7.global_barrier(EVERYTHING);
    for (n, (from, at)) in places.iter().enumerate() {
        list.list.copy_buffer(&read, n as u64 * u64::from(INDEXED_STRIDE), from, *at, INDEXED_STRIDE.into());
    }
    list.list.copy_buffer(&read, bytes, lists::written(), 0, ALL_THE_LISTS);
    Recorded { list, read, draws: draws.len() }
}

impl Recorded {
    fn told(&self) -> Listed {
        let words = words_of(&self.read, 0, self.draws * 5);
        Listed {
            arguments: words.chunks_exact(5).map(|w| w.try_into().expect("five words")).collect(),
            corners: words_of(&self.read, arguments_of(self.draws), ALL_THE_LISTS as usize / 4),
        }
    }
}

fn listed(canvas: &mut Canvas, held: &Held, records: &ID3D12Resource, draws: &[&Drawn]) -> Listed {
    let recorded = recorded(held, records, draws, usize::MAX);
    canvas.sent_and_done(&recorded.list);
    recorded.told()
}

fn in_both_lengths(name: &str) {
    ["0", "1"].into_iter().for_each(|long| in_a_process_with(module_path!(), name, true, &[(lists::LONG_SWITCH, long)]));
}

fn some_draws(dice: &mut Dice, many: u32) -> (Vec<Drawn>, Memory, Vec<u32>) {
    draws_but(dice, many, |_, _| ())
}

fn draws_but(dice: &mut Dice, many: u32, but: impl Fn(u32, &mut Drawn)) -> (Vec<Drawn>, Memory, Vec<u32>) {
    let mut memory = Memory::new();
    let mut records: Vec<u32> = Vec::new();
    let draws = (0..many)
        .map(|n| {
            let mut d = Drawn::some(dice, n);
            but(n, &mut d);
            d.told &= d.given[0] <= 65_535 && d.given[1..] == [1, 1];
            memory.keep(&mut d, dice);
            records.extend((0..dice.below(4)).map(|_| 0x7bad_0bad));
            d.at = 4 * records.len() as u32;
            records.extend(if d.told { [0x7bad_0bad; 3] } else { d.given });
            d
        })
        .collect();
    (draws, memory, records)
}

fn apart(corners: &[u32]) -> Option<[u32; 3]> {
    let [a, b, c] = corners.try_into().expect("three corners");
    (a != b && b != c && a != c).then_some([a, b, c])
}

#[test]
fn the_card_lists_the_triangles_of_the_mesh_programs_in_their_order() {
    if !is_the_child() {
        return in_both_lengths("the_card_lists_the_triangles_of_the_mesh_programs_in_their_order");
    }
    on_warp();
    let mut canvas = Canvas::of(Pixels::Bits);
    let (mut all, mut most) = (0, 0);
    let long = lists::at_once() == lists::LONG;
    let (rounds, counts) = if long { (10u32, [1, 7, 300, 1536, 1700]) } else { (24, [1, 7, 90, 256, 300]) };
    for round in 0..rounds {
        let dice = &mut Dice(0x9e37_79b9_7f4a_7c15 ^ u64::from(round) << 17 | 1);
        let many = counts[round as usize % 5];
        let (draws, memory, records) = some_draws(dice, (many as u32).min(MOST_AT_A_TIME));
        let draws: Vec<_> = draws.iter().cycle().take(many).collect();
        let (held, records) = (shown(&memory), uploaded(&records));
        frame::pass_for_test(1);
        let (first, second) = draws.split_at(draws.len() * 2 / 3);
        for part in [first, second] {
            let mut used = 0;
            lists::most_since_the_last_line();
            let Listed { arguments, corners } = listed(&mut canvas, &held, &records, part);
            for (n, (d, arguments)) in part.iter().zip(arguments).enumerate() {
                let what = format!("round {round}, draw {n}, word {:#x}, {:?}", d.word, d.reads);
                if d.groups() == 0 {
                    assert_eq!(arguments, NOTHING, "{what}");
                    continue;
                }
                let [many, instances, from, base, start] = arguments;
                assert_eq!([instances, from, base, start], [1, place(used), 0, 0], "{what}");
                used += d.groups();
                assert!(many % 3 == 0 && from + many <= place(used), "{what}: {many} corners");
                let ours: Vec<_> = corners[from as usize..][..many as usize].chunks_exact(3).filter_map(apart).collect();
                assert_eq!(ours, d.triangles(), "{what}");
                all += ours.len();
            }
            most = most.max(used);
            assert_eq!(lists::told(), Some([most, 0, 0, 0]));
            let series = part.len().div_ceil(if long { 1024 } else { 256 });
            assert_eq!(lists::most_since_the_last_line()[1], series as u64, "round {round}, {} draws", part.len());
            frame::pass_for_test(1);
        }
        assert!(lists::runs());
    }
    println!("{all} triangles listed by the card as the mesh programs give them, {most} groups in a list at most");
    assert!(all > 100_000);
}

#[test]
fn the_same_lists_gone_again_take_the_room_anew_and_give_the_same_triangles() {
    if !is_the_child() {
        return in_both_lengths("the_same_lists_gone_again_take_the_room_anew_and_give_the_same_triangles");
    }
    on_warp();
    let mut canvas = Canvas::of(Pixels::Bits);
    let mut dice = Dice(0x51ed_270b);
    let mut most = 0;
    for round in 0..4 {
        let (draws, memory, records) = some_draws(&mut dice, 300);
        let (held, records) = (shown(&memory), uploaded(&records));
        frame::pass_for_test(1);
        let draws: Vec<_> = draws.iter().collect();
        let (first, second) = draws.split_at(280);
        let parts = [first, second].map(|part| (part, recorded(&held, &records, part, usize::MAX)));
        for again in [false, true] {
            let mut now = 0;
            for (draws, part) in &parts {
                let mut used = 0;
                if again { canvas.goes(&part.list) } else { canvas.sent_and_done(&part.list) }
                let Listed { arguments, corners } = part.told();
                for (n, (d, arguments)) in draws.iter().zip(arguments).enumerate() {
                    let what = format!("round {round}, again {again}, draw {n}");
                    if d.groups() == 0 {
                        assert_eq!(arguments, NOTHING, "{what}");
                        continue;
                    }
                    let [many, _, from, ..] = arguments;
                    assert_eq!(from, place(used), "{what}");
                    used += d.groups();
                    let ours: Vec<_> = corners[from as usize..][..many as usize].chunks_exact(3).filter_map(apart).collect();
                    assert_eq!(ours, d.triangles(), "{what}");
                }
                most = most.max(used);
                assert_eq!(lists::told(), Some([most, 0, 0, 0]), "round {round}, again {again}");
                now = now.max(used);
            }
            let [lately, series] = lists::most_since_the_last_line();
            let first = [now.into(), if lists::at_once() == lists::LONG { 2 } else { 3 }];
            assert_eq!([lately, series], if again { [0, 0] } else { first }, "round {round}, again {again}");
        }
    }
}

#[test]
fn an_image_of_more_than_the_room_is_listed_whole_series_after_series() {
    if !is_the_child() {
        return in_both_lengths("an_image_of_more_than_the_room_is_listed_whole_series_after_series");
    }
    on_warp();
    let mut canvas = Canvas::of(Pixels::Bits);
    let mut dice = Dice(0x2f6e_2b1);
    for (round, groups) in [(0u32, 6000), (1, 10_900), (2, 8000), (3, 10_400)] {
        let (draws, memory, records) = draws_but(&mut dice, 16, |_, d| d.given = [groups, 1, 1]);
        assert!(u64::from(groups * 16) > 2 * lists::ROOMS);
        frame::pass_for_test(1);
        let (held, records) = (shown(&memory), uploaded(&records));
        let part = recorded(&held, &records, &draws.iter().collect::<Vec<_>>(), 4);
        canvas.sent_and_done(&part.list);
        let Listed { arguments, corners } = part.told();
        for (n, (d, [many, _, from, ..])) in draws.iter().zip(arguments).enumerate() {
            let what = format!("round {round}, draw {n}, {groups} groups");
            assert_eq!(from, place(groups * (n as u32 % 4)), "{what}");
            if n >= 12 {
                let ours: Vec<_> = corners[from as usize..][..many as usize].chunks_exact(3).filter_map(apart).collect();
                assert_eq!(ours, d.triangles(), "{what}");
            }
        }
        assert!(lists::runs(), "round {round}");
        assert_eq!(lists::most_since_the_last_line(), [u64::from(groups * 4), 4], "round {round}");
    }
    assert_eq!(lists::told().map(|t| [t[1], t[2], t[3]]), Some([0; 3]));
}

#[test]
fn a_draw_past_the_room_goes_without_a_list_and_the_others_keep_theirs() {
    if !is_the_child() {
        return in_both_lengths("a_draw_past_the_room_goes_without_a_list_and_the_others_keep_theirs");
    }
    on_warp();
    let mut canvas = Canvas::of(Pixels::Bits);
    let mut dice = Dice(77);
    let mut before = [0; 3];
    let first = |many: u32, groups: u32| move |n: u32| if n < many { [groups, 1, 1] } else { [3, 1, 1] };
    let one = |at: u32, given: [u32; 3]| move |n: u32| if n == at { given } else { [3, 1, 1] };
    let not_written = |n| [[3, 1, 1], [65_536, 1, 1], [u32::MAX; 3]][n as usize % 3];
    let rounds: [(&dyn Fn(u32) -> [u32; 3], &[u32], &[usize], u32); 9] = [
        (&first(2, 20_000), &[], &[], 0),
        (&first(3, 20_000), &[], &[2, 3, 4, 5, 6, 7], 0),
        (&first(8, 20_000), &[], &[2, 3, 4, 5, 6, 7], 0),
        (&first(0, 0), &[], &[], 0),
        (&first(3, 20_000), &[1, 6], &[], 0),
        (&first(8, 20_000), &[4, 7], &[2, 3, 5, 6], 0),
        (&one(5, [65_535, 1, 1]), &[], &[5, 6, 7], 0),
        (&not_written, &[], &[], 5),
        (&one(2, [4, 2, 1]), &[], &[2], 1),
    ];
    for (round, (given, no_piece, without, strange)) in rounds.into_iter().enumerate() {
        let (draws, memory, records) = draws_but(&mut dice, 8, |n, d| {
            d.given = given(n);
            d.mesh[0] &= if no_piece.contains(&n) { !PIECES } else { u32::MAX };
        });
        frame::pass_for_test(1);
        assert_eq!(lists::runs(), before[2] == 0, "round {round}");
        let draws: Vec<_> = draws.iter().collect();
        let Listed { arguments, corners } = listed(&mut canvas, &shown(&memory), &uploaded(&records), &draws);
        let numbers: Vec<_> = (0..384).map(|corner| UNLISTED | corner).collect();
        assert_eq!(corners[..384], numbers, "round {round}");
        let (mut used, mut groups) = (0, 0);
        for (n, (d, arguments)) in draws.iter().zip(arguments).enumerate() {
            let what = format!("round {round}, draw {n}");
            if without.contains(&n) {
                assert_eq!(arguments, alone(d.given[0]), "{what}");
                groups += d.given[0];
                continue;
            }
            if d.groups() == 0 {
                assert_eq!(arguments, NOTHING, "{what}");
                continue;
            }
            let [many, instances, from, ..] = arguments;
            assert_eq!([instances, from], [1, place(used)], "{what}");
            let ours: Vec<_> = corners[from as usize..][..many as usize].chunks_exact(3).filter_map(apart).collect();
            assert_eq!(ours, d.triangles(), "{what}");
            used += d.given[0];
        }
        before = [before[0] + without.len() as u32, before[1] + groups, before[2] + strange];
        let [_, unlisted, wrong, groups] = lists::told().expect("what the passes tell");
        assert_eq!([unlisted, groups, wrong], before, "round {round}");
    }
    assert!(!lists::runs() && !lists::runs(), "a record of another kind ends the lists");
}

#[test]
fn a_long_series_past_the_room_lists_what_fits_and_leaves_the_rest_to_the_mesh_programs() {
    const ROOM: u32 = 1000;
    if !is_the_child() {
        let name = "a_long_series_past_the_room_lists_what_fits_and_leaves_the_rest_to_the_mesh_programs";
        let play = |long| in_a_process_with(module_path!(), name, true, &[(lists::LONG_SWITCH, long), (lists::ROOM_SWITCH, "1000")]);
        return ["0", "1"].into_iter().for_each(play);
    }
    on_warp();
    assert_eq!(lists::rooms(), u64::from(ROOM));
    let mut canvas = Canvas::of(Pixels::Bits);
    let mut dice = Dice(0x4c95_7f2d);
    let at_once = lists::at_once() as usize;
    let mut before = [0; 2];
    let rounds: [(u32, u32, [usize; 2]); 6] = [
        (250, 500, [333, 250]),
        (255, 235, [256, 256]),
        (255, 236, [333, 255]),
        (256, 233, [333, 256]),
        (300, 200, [333, 300]),
        (512, 1, [334, 333]),
    ];
    for (round, (other, groups, fits)) in rounds.into_iter().enumerate() {
        let (draws, memory, records) = draws_but(&mut dice, 600, |n, d| d.given = [if n == other { groups } else { 3 }, 1, 1]);
        frame::pass_for_test(1);
        let draws: Vec<_> = draws.iter().collect();
        let Listed { arguments, corners } = listed(&mut canvas, &shown(&memory), &uploaded(&records), &draws);
        let (mut used, mut asked, mut start, mut with) = (0, 0, 0, 0);
        for (n, (d, arguments)) in draws.iter().zip(arguments).enumerate() {
            let what = format!("round {round}, draw {n}");
            if n % at_once == 0 {
                (start, asked) = (used, 0);
            }
            asked += d.groups();
            if start + asked > ROOM {
                assert_eq!(arguments, alone(d.groups()), "{what}");
                before = [before[0] + 1, before[1] + d.groups()];
                continue;
            }
            let [many, instances, from, ..] = arguments;
            assert_eq!([instances, from], [1, place(used)], "{what}");
            let ours: Vec<_> = corners[from as usize..][..many as usize].chunks_exact(3).filter_map(apart).collect();
            assert_eq!(ours, d.triangles(), "{what}");
            used = start + asked;
            with += 1;
        }
        assert_eq!(with, fits[usize::from(at_once > 256)], "round {round}");
        let [_, unlisted, wrong, groups] = lists::told().expect("what the passes tell");
        assert_eq!([unlisted, groups, wrong], [before[0], before[1], 0], "round {round}");
        assert!(lists::runs(), "round {round}");
    }
}

#[test]
fn a_series_is_long_unless_told_not_to_be() {
    if !is_the_child() {
        let name = "a_series_is_long_unless_told_not_to_be";
        return ["", "0", "1"].into_iter().for_each(|long| in_a_process_with(module_path!(), name, true, &[(lists::LONG_SWITCH, long)]));
    }
    on_warp();
    let most = if std::env::var(lists::LONG_SWITCH).as_deref() == Ok("0") { AT_ONCE } else { lists::LONG };
    assert_eq!(lists::at_once(), most);
}

#[test]
fn a_card_without_room_for_the_lists_keeps_its_mesh_programs() {
    if !is_the_child() {
        let name = "a_card_without_room_for_the_lists_keeps_its_mesh_programs";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), (lists::ROOM_SWITCH, "0")]);
    }
    on_warp();
    assert!(on());
    for _ in 0..3 {
        assert!(!lists::runs());
        report();
    }
    assert_eq!((lists::told(), lists::index_view().is_none()), (None, true));
    assert_eq!(lists::rooms(), 0);
}

#[test]
fn the_switch_takes_the_phases_that_gain_those_it_names_or_every_draw() {
    let of = |which, at_once| Taken { which, at_once };
    let gain = || Which::Phases(GAIN.into());
    for (value, by_itself, taken) in [
        (None, false, of(Which::None, false)),
        (None, true, of(gain(), false)),
        (Some("0"), false, of(Which::None, false)),
        (Some("0"), true, of(Which::None, false)),
        (Some("1"), false, of(gain(), false)),
        (Some(" on "), false, of(gain(), false)),
        (Some("67, 77"), true, of(Which::Phases(vec![67, 77]), false)),
        (Some("77,now"), false, of(Which::Phases(vec![77]), true)),
        (Some("all"), true, of(Which::All, false)),
        (Some("1,now"), false, of(gain(), true)),
        (Some("all, now"), false, of(Which::All, true)),
        (Some("now"), true, of(gain(), true)),
        (Some("now"), false, of(Which::None, true)),
        (Some("yes"), false, of(Which::None, false)),
    ] {
        assert_eq!(Taken::asked(value, by_itself), taken, "{value:?}, {by_itself}");
    }
}

#[test]
fn the_log_takes_no_memory_for_lists_that_no_draw_asked_for() {
    if !is_the_child() {
        let name = "the_log_takes_no_memory_for_lists_that_no_draw_asked_for";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "1")]);
    }
    on_warp();
    assert!(on());
    report();
    assert!(!lists::opened(), "the room of the lists on a card without mesh shaders");
    assert!(lists::runs() && lists::opened());
    report();
}

#[test]
fn the_lists_come_by_themselves_on_a_geforce_of_ten_gigabytes_or_more() {
    let gigabytes = |n: f64| (n * 1000.0) as u64 * (1 << 20);
    let geforce = (0x10de, 0x2c02);
    for (card, memory, comes) in [
        (geforce, gigabytes(16.0), true),
        ((0x10de, 0x2206), gigabytes(10.0), true),
        ((0x10de, 0x2484), 8 << 30, false),
        (geforce, gigabytes(6.0), false),
        (geforce, 0, false),
        ((0x1002, 0x744c), 24 << 30, false),
        ((0x8086, 0xe20b), 12 << 30, false),
        ((0x1414, 0x8c), 16 << 30, false),
        ((0, 0), 16 << 30, false),
    ] {
        assert_eq!(comes_by_itself(card, memory, 16), comes, "{card:04x?}, {} MB", memory >> 20);
        assert!(!comes_by_itself(card, memory, 12), "{card:04x?}, {} MB, six cores", memory >> 20);
    }
    assert!(comes_by_itself(geforce, gigabytes(16.0), 14));
}

#[test]
fn the_software_card_keeps_its_mesh_programs() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_software_card_keeps_its_mesh_programs", true);
    }
    on_warp();
    assert!(!on());
}

#[test]
fn a_phase_that_gains_takes_the_lists_and_the_trees_do_not() {
    let drawn = [
        Some("phase 67: g-buffer"),
        Some("phase 70: g-buffer, lod"),
        Some("phase 73: g-buffer, cutout"),
        Some("phase 76: g-buffer, trees"),
        Some("phase 77: g-buffer, grass"),
        None,
    ];
    for (value, takes) in [
        ("1", [true, true, false, false, true, false]),
        ("76,77", [false, false, false, true, true, false]),
        ("all", [true; 6]),
        ("0", [false; 6]),
    ] {
        let taken = Taken::asked(Some(value), false);
        assert_eq!(drawn.map(|phase| taken.has(phase)), takes, "{value}");
    }
    assert_eq!(drawn.map(in_long_series), [true, true, false, false, false, false]);
    assert!(!in_long_series(Some("phase 68: g-buffer")));
}

#[test]
fn the_far_trees_are_two_programs_and_no_other_tree() {
    assert!(FAR_TREES.iter().all(|mesh| is_far(Some(mesh))));
    assert!(["adc5c689b0552cc2", "903776ba469c8bac", ""].iter().all(|mesh| !is_far(Some(mesh))));
    assert!(!is_far(None));
    assert!(!GAIN.contains(&TREES));
    if !is_the_child() {
        let name = "the_far_trees_are_two_programs_and_no_other_tree";
        assert!(!far(), "off unless asked for");
        return in_a_process_with(module_path!(), name, true, &[(FAR, "1")]);
    }
    assert!(far());
}

#[test]
fn a_draw_asks_for_the_entries_its_program_reads() {
    let mesh = Entry { user: 1, entry: 4 };
    let plain = Reads { mesh, word: None, wraps: true, copies: Copies::None, names: None, skips_names: false, counted: None };
    let values = [NAMED | 5, 3 << 5, 9 << 5];
    let of = |reads: Reads| asked(&reads, (77, &values));
    assert_eq!(of(plain), Ok(Asked { word: 0, lists: 77, mesh: 7, how: how::WRAPS, ..Asked::default() }));
    let word = Some(0);
    assert_eq!(of(Reads { word, ..plain }), Err(Why::Names), "a word that names its pieces for a program that does not read names");
    let names = Some(Names { user: None, kind: Some(how::FLOATS), below_zero: true });
    let how = how::NAMES_AS_FLOATS | how::NAMES_IN_THE_HEAP | how::BELOW_ZERO_TOO;
    let named = Reads { word, wraps: false, names, ..plain };
    assert_eq!(of(named), Ok(Asked { word: values[0], lists: 77, mesh: 7, how, ..Asked::default() }));
    let names = Some(Names { user: Some(2), kind: None, below_zero: false });
    let by_table = Reads { names, ..named };
    assert_eq!(of(by_table), Ok(Asked { word: values[0], lists: 77, mesh: 7, names: 9, ..Asked::default() }));
    let names = Some(Names { user: Some(2), kind: Some(0x209), below_zero: false });
    assert_eq!(of(Reads { names, ..named }), Err(Why::Tables), "names of a kind the pass does not read");
    assert_eq!(of(Reads { mesh: Entry { user: 9, entry: 0 }, ..plain }), Err(Why::Tables), "a table past the words of the draw");
    let copied = [1 << COPIES_AT | 5, 3 << 5, 9 << 5];
    assert_eq!(asked(&Reads { word, ..plain }, (77, &copied)), Err(Why::Copies));
    let skips = Reads { word, skips_names: true, ..plain };
    let unnamed = Asked { word: 5, lists: 77, mesh: 7, how: how::WRAPS, ..Asked::default() };
    assert_eq!(of(skips), Ok(unnamed), "names that the program never looks at");
    let counted = Some(Counted { words: Entry { user: 2, entry: 0 }, list: None });
    let packed = |reads: Reads, bits: u32| {
        let values = [1 << COPIES_AT | bits | 5, 3 << 5, 9 << 5];
        asked(&reads, (77, &values)).map(|asked| asked.word)
    };
    let one = 1 << COPIES_AT | BOUNDED | 5;
    let grass = Reads { copies: Copies::Bounded, counted, ..skips };
    let all = [NAMED | BOUNDED, BOUNDED, NAMED].map(|bits| packed(grass, bits));
    assert_eq!(all, [Ok(one), Ok(one), Err(Why::Copies)]);
    let list = Some((Entry { user: 2, entry: 1 }, false));
    let counted = counted.map(|counted| Counted { list, ..counted });
    let scenery = Reads { copies: Copies::BoundedAndNamed, counted, skips_names: false, ..by_table };
    assert_eq!([packed(scenery, NAMED | BOUNDED), packed(scenery, BOUNDED)], [Ok(one | NAMED), Err(Why::Copies)]);
}
