// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::driver_calls::{note_the_calls_of_lists, noted, the_same_calls};
use super::*;
use crate::host::TWINS_IN_PACKETS_FORCED;
use crate::submission::barriers::twin_scope;
use crate::submission::draw::title_for_test::in_a_process_with;
use crate::submission::record_workers;

const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const AT_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;

struct Kept {
    title: This,
    depth: ID3D12Resource,
    twins: Vec<ID3D12Resource>,
    parts: u32,
}

impl Kept {
    fn new([width, height, slices]: [u16; 3], format: u32) -> Self {
        let title = texture_of([width, height, slices], format, DEPTH | UNORDERED, 0);
        let planes = if format == R32G8X24_TYPELESS { 2 } else { 1 };
        if planes == 2 {
            resource::make_twin_plane(title);
        }
        let (depth, twin) = resource::host_side(title).expect("a host texture");
        let twin = twin.expect("a twin");
        let twins = [Some(&twin.colour), twin.plane_if_made()].into_iter().flatten().map(|twin| twin.texture.clone()).collect::<Vec<_>>();
        assert_eq!(twins.len(), planes, "a twin for each plane");
        Self { title, depth: depth.texture.clone(), twins, parts: u32::from(slices) }
    }

    fn moves(&self, layout: [u32; 2]) -> TextureEntry {
        let access = layout.map(|layout| match layout {
            3 => ACCESS_UAV,
            7 => 0x800,
            8 => 0x400,
            _ => ACCESS_COMMON,
        });
        entry(self.title, layout, access)
    }

    fn holds(&self, host: &crate::host::Host, card: &Card) -> Vec<Vec<Vec<u32>>> {
        let twins = self.twins.iter().flat_map(|twin| (0..self.parts).map(move |n| (twin, n, WRITTEN)));
        let planes = self.parts * self.twins.len() as u32;
        let depth = (0..planes).map(|n| (&self.depth, n, AT_REST));
        depth.chain(twins).map(|(texture, n, state)| card.read_in(host, (texture, n), state)).collect()
    }
}

#[test]
fn the_copies_of_depth_twins_go_with_the_packets_like_those_written_at_once() {
    const NAME: &str = "the_copies_of_depth_twins_go_with_the_packets_like_those_written_at_once";
    const WORK: usize = 200;
    const NEAR: u32 = 0x3e80_0000;
    const FAR: u32 = 0x3f40_0000;
    const BOTH: [u32; 2] = [0x5a5a_5a5a, 0x3f00_0000];
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[("COROQ_CARD_TIMES", "0")]);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    note_the_calls_of_lists(&host.device);
    let card = Card::new(host);
    let lamp = Kept::new([512, 256, 6], R16_TYPELESS);
    let [near, far] = [(); 2].map(|()| Kept::new([256, 128, 1], R32_TYPELESS));
    let both = Kept::new([256, 128, 1], R32G8X24_TYPELESS);
    let [one, other] = [(); 2].map(|()| texture(R32_UINT, UNORDERED, 0));
    let of_the_lamp = |n: u32| 0x1111_1111 * (n + 1);
    let work = |list: This| {
        moves(list, &[entry(one, [0, 8], [ACCESS_COMMON, 0x400]), entry(other, [0, 7], [ACCESS_COMMON, 0x800])]);
        copy_resource(list, one, other);
        moves(list, &[entry(one, [8, 0], [0x400, ACCESS_COMMON]), entry(other, [7, 0], [0x800, ACCESS_COMMON])]);
    };
    let round = |in_packets: bool| {
        TWINS_IN_PACKETS_FORCED.set(Some(in_packets));
        let junk = 0x4141_4141;
        let list = list_of(GRAPHICS_KIND);
        moves(list, &[&lamp, &near, &far, &both].map(|texture| texture.moves([0, 3])));
        landed(sent(list, GRAPHICS, "into unordered access"), "into unordered access");
        for texture in [&lamp, &near, &far, &both] {
            texture.twins.iter().for_each(|twin| (0..texture.parts).for_each(|n| card.filled_in(host, (twin, n), WRITTEN, junk)));
        }
        let list = list_of(GRAPHICS_KIND);
        moves(list, &[&lamp, &near, &far, &both].map(|texture| texture.moves([3, 0])));
        moves(list, &[&lamp, &near, &far, &both].map(|texture| texture.moves([0, 3])));
        landed(sent(list, GRAPHICS, "other contents first"), "other contents first");
        (0..lamp.parts).for_each(|n| card.filled_in(host, (&lamp.twins[0], n), WRITTEN, of_the_lamp(n)));
        card.filled_in(host, (&near.twins[0], 0), WRITTEN, NEAR);
        card.filled_in(host, (&far.twins[0], 0), WRITTEN, FAR);
        both.twins.iter().zip(BOTH).for_each(|(twin, word)| card.filled_in(host, (twin, 0), WRITTEN, word));

        let before = record_workers::stops_for_test();
        noted();
        let list = list_of(GRAPHICS_KIND);
        (0..WORK).for_each(|_| work(list));
        let sides = |first, count| TextureEntry { sub: [0, 1, first, count, 0, 1], ..lamp.moves([3, 0]) };
        moves(list, &[sides(2, 1)]);
        work(list);
        moves(list, &[sides(0, 2), sides(3, 3)]);
        moves(list, &[near.moves([3, 7]), far.moves([3, 0])]);
        moves(list, &[far.moves([0, 8])]);
        copy_resource(list, far.title, near.title);
        moves(list, &[far.moves([8, 3]), near.moves([7, 3])]);
        (0..WORK).for_each(|_| work(list));
        moves(list, &[both.moves([3, 0])]);
        work(list);
        moves(list, &[both.moves([0, 3])]);
        work(list);
        moves(list, &[far.moves([3, 0]), both.moves([3, 0]), near.moves([3, 0])]);
        work(list);
        let [stops, packets] = record_workers::stops_for_test();
        landed(sent(list, GRAPHICS, "copies among other work"), "copies among other work");
        let calls = noted();
        let holds = [&lamp, &near, &far, &both].map(|texture| texture.holds(host, &card));
        ([stops - before[0], packets - before[1]], calls, holds)
    };
    let [at_once, in_packets] = [false, true].map(round);
    let copies = at_once.0[0];
    assert!(copies >= 10 && at_once.0[1] == 0, "{:?}", at_once.0);
    assert_eq!(in_packets.0[0], 0, "the thread that records no longer waits");
    assert!(in_packets.0[1] >= 10, "{:?}", in_packets.0);

    let draws = |calls: &[Vec<String>]| calls.iter().flatten().filter(|call| call.starts_with("draw")).count();
    assert_eq!(draws(&at_once.1), 2, "the depth plane drawn from its twin");
    the_same_calls(&at_once.1, &in_packets.1);
    assert!(at_once.2 == in_packets.2, "the same bytes in every texture and every twin");
    let [of_lamp, of_near, of_far, of_both] = &in_packets.2;
    (0..6).for_each(|n| assert!(every_word(&of_lamp[n], of_the_lamp(n as u32)), "side {n}"));
    assert!(of_near.iter().chain(of_far).all(|rows| every_word(rows, NEAR)));
    assert!(every_word(&of_both[0], BOTH[1]) && every_word(&of_both[1], BOTH[0]), "both planes");
    println!("{copies} stops, then {} copies in packets; {} calls of the driver", in_packets.0[1], in_packets.1.iter().map(Vec::len).sum::<usize>());
}

fn view_as_depth(title: This) -> u64 {
    const D32_FLOAT_S8X24_UINT: u32 = 20;
    const TEXTURE_2D: u32 = 3;
    let place = Box::leak(Box::new([0u64; 32])).as_mut_ptr() as u64;
    crate::submission::descriptor::create_dsv(std::ptr::null(), title, &[D32_FLOAT_S8X24_UINT, TEXTURE_2D, 0, 0, 0, 0], place);
    place
}

#[test]
fn the_twin_of_a_stencil_plane_is_filled_again_only_where_something_else_may_have_written_it() {
    const NAME: &str = "the_twin_of_a_stencil_plane_is_filled_again_only_where_something_else_may_have_written_it";
    const BOTH: [u32; 2] = [0x5a5a_5a5a, 0x3f00_0000];
    const THROUGH_THE_TWIN: u32 = 3;
    const DRAWN_TO: u32 = 4;
    const READ: u32 = 6;
    const COPIED_INTO: u32 = 8;
    const STENCIL_ALONE: u32 = 2;
    const CLEARED_TO: u8 = 0x77;
    const CLEARED_THE_SLOW_WAY: &str = "821 ";
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[("COROQ_CARD_TIMES", "0")]);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    note_the_calls_of_lists(&host.device);
    let card = Card::new(host);
    let both = Kept::new([256, 128, 1], R32G8X24_TYPELESS);
    let view = view_as_depth(both.title);
    let [one, other] = [(); 2].map(|()| texture(R32_UINT, UNORDERED, 0));
    let into_the_twin = format!("copy {:#x} ", both.twins[0].as_raw() as usize);
    let goes = |list: This, layout: [u32; 2]| moves(list, &[both.moves(layout)]);
    let other_work = |list: This| {
        moves(list, &[entry(one, [0, 8], [ACCESS_COMMON, 0x400]), entry(other, [0, 7], [ACCESS_COMMON, 0x800])]);
        copy_resource(list, one, other);
        moves(list, &[entry(one, [8, 0], [0x400, ACCESS_COMMON]), entry(other, [7, 0], [0x800, ACCESS_COMMON])]);
    };
    let is_cleared = |list: This| {
        goes(list, [READ, DRAWN_TO]);
        clear_dsv(list, view, STENCIL_ALONE, 0.0, CLEARED_TO, 0, std::ptr::null());
        goes(list, [DRAWN_TO, READ]);
    };
    let is_bound = |list: This| with_state(list, |list, state| state.set_targets(list, &[], view));
    let may_be_copied_into = |list: This| {
        goes(list, [READ, COPIED_INTO]);
        goes(list, [COPIED_INTO, READ]);
    };
    let round = |between: Option<&dyn Fn(This)>, trusted: bool| {
        twin_scope::HELD_FORCED.set(Some(trusted));
        let list = list_of(GRAPHICS_KIND);
        goes(list, [0, THROUGH_THE_TWIN]);
        landed(sent(list, GRAPHICS, "into unordered access"), "into unordered access");
        both.twins.iter().zip(BOTH).for_each(|(twin, word)| card.filled_in(host, (twin, 0), WRITTEN, word));
        noted();
        let mut list = list_of(GRAPHICS_KIND);
        goes(list, [THROUGH_THE_TWIN, DRAWN_TO]);
        goes(list, [DRAWN_TO, READ]);
        match between {
            Some(between) => between(list),
            None => {
                landed(sent(list, GRAPHICS, "given back"), "given back");
                list = list_of(GRAPHICS_KIND);
            }
        }
        goes(list, [READ, THROUGH_THE_TWIN]);
        goes(list, [THROUGH_THE_TWIN, 0]);
        let said = said_of(sent(list, GRAPHICS, "through the twin again"), "through the twin again");
        assert!(said.iter().all(|said| said.starts_with(CLEARED_THE_SLOW_WAY)), "{said:#?}");
        let copies = noted().iter().flatten().filter(|call| call.starts_with(&into_the_twin)).count();
        (copies, both.holds(host, &card))
    };
    let cleared = u32::from_ne_bytes([CLEARED_TO; 4]);
    let cases: [(&str, Option<&dyn Fn(This)>, usize, u32); 5] = [
        ("read among other work", Some(&other_work), 0, BOTH[0]),
        ("cleared", Some(&is_cleared), 1, cleared),
        ("bound", Some(&is_bound), 1, BOTH[0]),
        ("open to copies", Some(&may_be_copied_into), 1, BOTH[0]),
        ("in another list", None, 1, BOTH[0]),
    ];
    for (what, between, copies, stencil) in cases {
        let [as_before, trusted] = [false, true].map(|trusted| round(between, trusted));
        assert_eq!([as_before.0, trusted.0], [1, copies], "{what}: copies into the twin");
        assert!(as_before.1 == trusted.1, "{what}: the same bytes in both planes and both twins");
        let [depth, plane, twin, twin_of_depth] = &trusted.1[..] else { panic!("two planes, two twins") };
        assert!(every_word(plane, stencil) && every_word(twin, stencil), "{what}: the stencil plane and its twin");
        assert!(every_word(depth, BOTH[1]) && every_word(twin_of_depth, BOTH[1]), "{what}: the depth plane and its twin");
    }
}
