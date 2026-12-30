// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::driver_calls::{note_the_calls_of_lists, noted, one_barrier_at_a_time, the_same_calls};
use super::*;
use crate::host::compute_queue::TargetSet;
use crate::submission::descriptor::create_rtv;
use crate::submission::draw::city::Said;
use crate::submission::draw::title_for_test::in_a_process_with;
use crate::submission::{record_workers, sensitive};

const R8G8B8A8_UNORM: u32 = 28;
const RED: ([f32; 4], u32) = ([1.0, 0.0, 0.0, 1.0], 0xff00_00ff);
const GREEN: ([f32; 4], u32) = ([0.0, 1.0, 0.0, 1.0], 0xff00_ff00);
const BLUE: ([f32; 4], u32) = ([0.0, 0.0, 1.0, 1.0], 0xffff_0000);

fn part_of_a_copy(resource: This) -> CopyLocation {
    CopyLocation { resource, kind: 0, footprint: unsafe { std::mem::zeroed() } }
}

fn turned(picture: This, layout: [u32; 2]) -> TextureEntry {
    let access = layout.map(|layout| match layout {
        2 => 0x8,
        7 => 0x800,
        8 => 0x400,
        _ => ACCESS_COMMON,
    });
    entry(picture, layout, access)
}

#[test]
fn a_list_that_writes_the_shown_picture_goes_with_the_packets_to_its_end() {
    const NAME: &str = "a_list_that_writes_the_shown_picture_goes_with_the_packets_to_its_end";
    const WORK: usize = 200;
    const DRAWN: u32 = 0x1234_5678;
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[("COROQ_CARD_TIMES", "0")]);
    }
    Said::aloud();
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    note_the_calls_of_lists(&host.device);
    let card = Card::new(host);
    let of_the_host = |title: This| resource::host_resource(title).expect("a host texture").clone();
    let [shown, drawn, kept] = [(); 3].map(|()| texture(R8G8B8A8_UNORM, TARGET, 0));
    let [picture, source, copy] = [shown, drawn, kept].map(of_the_host);
    let [one, other] = [(); 2].map(|()| texture(R32_UINT, UNORDERED, 0));
    let mut view = [0u64; 16];
    create_rtv(std::ptr::null(), shown, std::ptr::null(), view.as_mut_ptr() as u64);
    let view = view.as_ptr() as u64;
    let clear = |list: This, colour: [f32; 4], part: Option<Rect>| {
        clear_rtv(list, view, &colour, part.iter().count() as u32, part.as_ref().map_or(std::ptr::null(), std::ptr::from_ref));
    };
    let work = |list: This| {
        moves(list, &[entry(one, [0, 8], [ACCESS_COMMON, 0x400]), entry(other, [0, 7], [ACCESS_COMMON, 0x800])]);
        copy_resource(list, one, other);
        moves(list, &[entry(one, [8, 0], [0x400, ACCESS_COMMON]), entry(other, [7, 0], [0x800, ACCESS_COMMON])]);
    };
    let round = |(asked, upscaled): (bool, bool)| {
        sensitive::ASKED_AND_UPSCALED_FORCED.set(Some((asked, upscaled)));
        for (texture, word) in [(&picture, 0x4141_4141), (&copy, 0x4242_4242), (&source, DRAWN)] {
            card.filled_in(host, (texture, 0), D3D12_RESOURCE_STATE_COMMON, word);
        }
        sensitive::presented([&picture]);
        let before = record_workers::ends_for_test();
        noted();

        let after_other_work = list_of(GRAPHICS_KIND);
        (0..WORK).for_each(|_| work(after_other_work));
        moves(after_other_work, &[turned(shown, [0, 2])]);
        let set = TargetSet { colours: vec![(Some(picture.clone()), None)], depth: None };
        host_list(after_other_work).expect("a list").list.targets(set);
        clear(after_other_work, RED.0, None);
        (0..WORK).for_each(|_| work(after_other_work));
        clear(after_other_work, GREEN.0, Some(Rect { left: 0, top: 0, right: 256, bottom: 32 }));
        moves(after_other_work, &[turned(shown, [2, 8]), turned(drawn, [0, 7])]);
        let [to, from] = [shown, drawn].map(part_of_a_copy);
        copy_texture_region(after_other_work, &to, 0, 64, 0, &from, &[0, 0, 0, 256, 32, 1]);
        moves(after_other_work, &[turned(shown, [8, 0]), turned(drawn, [7, 0])]);
        work(after_other_work);

        let from_the_first_call = list_of(GRAPHICS_KIND);
        moves(from_the_first_call, &[turned(shown, [0, 2])]);
        clear(from_the_first_call, BLUE.0, Some(Rect { left: 0, top: 96, right: 256, bottom: 128 }));
        (0..WORK).for_each(|_| work(from_the_first_call));
        moves(from_the_first_call, &[turned(shown, [2, 0])]);

        let that_only_reads = list_of(GRAPHICS_KIND);
        (0..WORK).for_each(|_| work(that_only_reads));
        moves(that_only_reads, &[turned(shown, [0, 7]), turned(kept, [0, 8])]);
        copy_resource(that_only_reads, kept, shown);
        moves(that_only_reads, &[turned(shown, [7, 0]), turned(kept, [8, 0])]);

        for (list, what) in [
            (after_other_work, "the shown picture after other work"),
            (from_the_first_call, "the shown picture from the first call"),
            (that_only_reads, "the shown picture read"),
        ] {
            landed(sent(list, GRAPHICS, what), what);
        }
        let after = record_workers::ends_for_test();
        let calls = noted();
        let holds = [&picture, &copy].map(|texture| card.read_in(host, (texture, 0), D3D12_RESOURCE_STATE_COMMON));
        ([0, 1, 2].map(|n| after[n] - before[n]), calls, holds)
    };
    let [at_once, with_an_upscaler, in_packets] = [(false, false), (true, true), (true, false)].map(round);
    assert_eq!(at_once.0, [1, 1, 0], "finished by the thread that records: after other work, from the first call");
    assert_eq!(with_an_upscaler.0, at_once.0, "as before where there is an upscaler");
    assert_eq!(in_packets.0, [0, 0, 2], "the thread that records no longer waits");

    the_same_calls(&at_once.1, &with_an_upscaler.1);
    the_same_calls(&one_barrier_at_a_time(&at_once.1), &one_barrier_at_a_time(&in_packets.1));
    let clears = in_packets.1.iter().flatten().filter(|call| call.starts_with("clear")).count();
    assert_eq!((in_packets.1.len(), clears), (3, 3), "what the driver is told");
    assert!(at_once.2 == in_packets.2 && at_once.2 == with_an_upscaler.2, "the same bytes in the picture");
    let [of_picture, of_copy] = &in_packets.2;
    for (rows, word) in [(0..32, GREEN.1), (32..64, RED.1), (64..96, DRAWN), (96..128, BLUE.1)] {
        assert!(every_word(&of_picture[rows.clone()], word), "rows {rows:?}");
    }
    assert!(of_copy == of_picture, "read after it is written");
    println!("{:?} ends of captures, then {:?}; {} calls of the driver", at_once.0, in_packets.0, in_packets.1.iter().map(Vec::len).sum::<usize>());
}
