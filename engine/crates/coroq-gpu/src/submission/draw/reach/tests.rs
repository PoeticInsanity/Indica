// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::title_for_test::{
    Dice, buffer, in_a_process_of_its_own, in_a_process_with, is_the_child, object, on_warp, stream, stream_again, texture, texture_srv,
    texture_uav, view_heap, words,
};
use super::super::picked::studied_for_test;
use super::*;
use crate::host::pass_order::programs::LISTED;
use crate::host::pass_order::tally::{self, Made};
use crate::host::pass_order::PLACED;
use crate::pipeline::Shader;
use crate::submission::barriers::DISPATCH_TO_DISPATCH;
use crate::submission::descriptor;
use crate::submission::list::compute_tests::{landed, list_of, sent};
use crate::submission::list::missing_tests::{program_that_reads_blocks, program_that_uses};
use crate::submission::queue::host_queues::GRAPHICS;
use crate::textures::resource::host_side;

const AT: u64 = 0x35_0000_0000;
const PLANE: D3D12_RESOURCE_DIMENSION = D3D12_RESOURCE_DIMENSION_TEXTURE2D;

fn by_address(unordered: bool, resource: &D3D12_RESOURCE_DESC, view: [u32; 10], at: u64) -> View {
    let mut whole = [0; 16];
    whole[..10].copy_from_slice(&view);
    (whole[10], whole[11]) = (at as u32, (at >> 32) as u32);
    View::Placed(unordered, words(resource), whole)
}

fn read(view: &View, known: bool) -> Result<Vec<Touch>, Unread> {
    PLACED.set(known);
    let mut out = Vec::new();
    let read = touch(view, false, &mut out);
    PLACED.set(false);
    read.map(|()| out)
}

fn structures(first: u64, count: u32, bytes: u32) -> [u32; 10] {
    words(&D3D12_SHADER_RESOURCE_VIEW_DESC {
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV {
                FirstElement: first,
                NumElements: count,
                StructureByteStride: bytes,
                ..Default::default()
            },
        },
        ..Default::default()
    })
}

fn written(first: u64, count: u32) -> [u32; 10] {
    words(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R32_UINT,
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_UAV { FirstElement: first, NumElements: count, ..Default::default() },
        },
    })
}

#[test]
fn a_buffer_given_by_its_address_is_known_by_the_bytes_its_view_shows() {
    let whole = buffer(1 << 16);
    let write = by_address(true, &whole, written(16, 64), AT);
    let reads = [(0, 4), (4, 4), (19, 1), (20, 1)].map(|(first, count)| by_address(false, &whole, structures(first, count, 16), AT));
    for view in reads.iter().chain([&write]) {
        assert_eq!(read(view, false), Err(Unread::Placed), "known without being asked for");
    }
    let one = |view: &View| read(view, true).map(|touches| <[Touch; 1]>::try_from(touches).expect("one touch")[0]);
    let write = one(&write).unwrap();
    assert_eq!(write, Touch::bytes(AT + 64, 256, true));
    let reads = reads.map(|view| one(&view).unwrap());
    assert_eq!(reads[1], Touch::bytes(AT + 64, 64, false));
    assert_eq!(reads.map(|read| read.meets(&write)), [false, true, true, false]);
    let of_the_same_bytes = View::Constant(AT + 256, 256);
    assert!(one(&of_the_same_bytes).unwrap().meets(&write));
}

#[test]
fn what_a_view_by_address_does_not_tell_stays_unknown() {
    let nothing = by_address(false, &buffer(1 << 16), structures(0, 0, 16), AT);
    assert_eq!(read(&nothing, true), Err(Unread::UnknownBytes));
    let mut lit = structures(0, 4, 16);
    lit[1] = STRUCTURE;
    assert_eq!(read(&by_address(false, &buffer(1 << 16), lit, AT), true), Err(Unread::Structures));
    let written = by_address(true, &texture(PLANE, 64, 1, 1), words(&texture_uav()), AT);
    assert_eq!(read(&written, true), Err(Unread::Placed));
}

#[test]
fn a_texture_given_by_its_address_is_the_one_its_view_shows() {
    const NAME: &str = "a_texture_given_by_its_address_is_the_one_its_view_shows";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    on_warp();
    let mut dice = Dice(1);
    let memory = Box::leak(vec![0u8; 8 << 20].into_boxed_slice()).as_ptr() as u64;
    let (handle, of) = stream(&mut dice, memory.next_multiple_of(1 << 16));
    let shown = words(&texture_srv(&mut dice, &of));
    assert_eq!(read(&by_address(false, &of, shown, handle ^ 1 << 23), true), Err(Unread::NotMade), "nobody was given this one");
    let streamed = by_address(false, &of, shown, handle);
    let first = read(&streamed, true).expect("the texture it was given with");
    let hosted = stream_again((handle, of));
    assert_eq!(read(&streamed, true), Err(Unread::NotMade), "another takes its place and has no texture yet");
    let second = vec![Touch::texture(hosted.texture(events::Maker::Slot).expect("a texture"), false)];
    assert_ne!(first, second);
    assert_eq!(read(&streamed, true), Ok(second));
    assert_eq!(read(&streamed, false), Err(Unread::Placed));

    let plain = texture(PLANE, 64, 1, 1);
    let drawn = object(&D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..plain });
    let (copy, _) = host_side(drawn).expect("a texture");
    let write = View::Unordered(drawn as usize, 0, Some(words(&texture_uav())));
    let at = place_of(drawn);
    assert_eq!(read(&write, false), Ok(vec![Touch::texture(&copy.texture, true)]));
    let write = read(&write, true).unwrap();
    assert_eq!(write, [Touch::texture(&copy.texture, true), Touch::place(at, true).unwrap()]);
    let its_place = Touch::place(at, false).unwrap();
    assert!(write.iter().any(|touch| touch.meets(&its_place)), "the same place under two names is not told");
    let same = by_address(false, &plain, words(&texture_srv(&mut dice, &plain)), at);
    assert!(!events::takes(&same));
    assert_eq!(read(&same, true), Err(Unread::Placed), "known by an object it may only follow");
}

#[test]
fn a_program_nobody_has_proved_or_kept_by_name_is_launched_where_the_title_has_it() {
    const NAME: &str = "a_program_nobody_has_proved_or_kept_by_name_is_launched_where_the_title_has_it";
    const CASE: &str = "COROQ_TEST_KEPT_IN_ORDER";
    const PROGRAMS: [u64; 7] = [0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6, 0x107];
    const WITH_A_WAIT: u64 = 0x214c_ae4f_6e1e_f745;
    const IN_PACKETS: [(&str, &str); 3] = [("COROQ_CARD_TIMES", "0"), ("COROQ_D3D12_DRED", "0"), ("COROQ_GPU_MARKERS", "0")];
    if !is_the_child() {
        let named = "00000000000000d4";
        for (case, order, keep) in [
            ("all", "1", ""),
            ("cut", "1", named),
            ("cut", "1,every", named),
            ("nobody proved it", "1", ""),
            ("every", "1,every", ""),
            ("a wait of its own", "1,every", ""),
        ] {
            let asked = [(CASE, case), ("COROQ_PASS_ORDER", order), ("COROQ_PASS_ORDER_KEEP", keep), ("COROQ_ALIAS_SHARE", "0")];
            in_a_process_with(module_path!(), NAME, true, &[&asked[..], &IN_PACKETS].concat());
        }
        return;
    }
    on_warp();
    let case = std::env::var(CASE).expect("the case");
    LISTED.set(match case.as_str() {
        "all" | "cut" => Some(&PROGRAMS),
        "nobody proved it" => Some(&[0xa1, 0xb2, 0xc3, 0xe5, 0xf6, 0x107]),
        _ => None,
    });
    let heap = view_heap(PROGRAMS.len() as u32, true);
    let table = descriptor::heap(heap).handle(0).expect("a place of the heap");
    let nothing = std::ptr::null();
    assert!(crate::host::arc::exposure::waited_for(&format!("{WITH_A_WAIT:016x}")));
    let programs = [0, 1, 2, 3, 4, 5, 6].map(|k: u32| {
        let number = if k == 3 && case == "a wait of its own" { WITH_A_WAIT } else { PROGRAMS[k as usize] };
        let of = object(&D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..buffer(1 << 16) });
        descriptor::create_uav(nothing, of, nothing, &written(0, 64), table + u64::from(k) * 32);
        let used = UsedResource {
            kind: ResourceType::Uav,
            root: RootType::Table,
            table_offset_dwords: k * 8,
            lower_bound: k,
            stride: 4,
            dwords: 4,
            user_data: 4,
            slot: 0,
        };
        studied_for_test(number, &[]);
        let source = "[numthreads(1, 1, 1)] void main() {}";
        let shader = program_that_uses(number, source, Vec::new(), vec![used]);
        Shader::pipeline_for_test(vec![shader], None).expect("a pipeline")
    });
    let title_s = list_of(0);
    let list = crate::submission::list::host_list(title_s).expect("a list");
    let mut state = State::default();
    state.set_heaps(&[heap]);
    state.set_table(true, 0, table);
    tally::taken();
    for (k, &program) in programs.iter().enumerate() {
        if k > 0 {
            list.list7.global_barrier(DISPATCH_TO_DISPATCH);
        }
        state.set_pipeline(program);
        state.dispatch(list, 1, 1, 1, false);
    }
    landed(sent(title_s, GRAPHICS, "seven launches"), "seven launches");
    let Made { runs, ordered, passes, waits_before, waits, .. } = tally::taken();
    let whole = matches!(case.as_str(), "all" | "every");
    let expected = if whole { [1, 1, 7, 6, 2] } else { [2, 2, 6, 6, 4] };
    assert_eq!([runs, ordered, passes, waits_before, waits], expected, "{case}: {}; {}", line(), tally::line(1));
}

#[test]
fn a_place_a_program_writes_that_holds_a_view_to_read_leaves_it_unknown() {
    const NAME: &str = "a_place_a_program_writes_that_holds_a_view_to_read_leaves_it_unknown";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    on_warp();
    let heap = view_heap(1, true);
    let table = descriptor::heap(heap).handle(0).expect("a place of the heap");
    let nothing = std::ptr::null();
    let of = object(&D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..buffer(1 << 16) });
    let used = |kind| UsedResource {
        kind,
        root: RootType::Table,
        table_offset_dwords: 0,
        lower_bound: 0,
        stride: 4,
        dwords: 4,
        user_data: 4,
        slot: 0,
    };
    let list = crate::submission::list::host_list(list_of(0)).expect("a list");
    let mut state = State::default();
    state.set_heaps(&[heap]);
    state.set_table(true, 0, table);
    let mut read = |number, kind: Option<ResourceType>, found: &[(u8, u32, bool)], written_to: bool| {
        match written_to {
            true => descriptor::create_uav(nothing, of, nothing, &written(0, 64), table),
            false => descriptor::create_srv(nothing, of, &structures(0, 16, 16), table),
        }
        studied_for_test(number, found);
        let used = kind.map(used).into_iter().collect();
        let shader = program_that_uses(number, "[numthreads(1, 1, 1)] void main() {}", Vec::new(), used);
        let program = Shader::pipeline_for_test(vec![shader], None).expect("a pipeline");
        state.set_pipeline(program);
        state.dispatch(list, 1, 1, 1, false);
        let mut out = Vec::new();
        let made = crate::pipeline::host_pipeline(program).expect("a pipeline of the card");
        state.reach(&made, &mut out).map(|()| out.iter().map(|touch| touch.writes).collect::<Vec<_>>())
    };
    let (reads, writes) = (Some(ResourceType::Srv), Some(ResourceType::Uav));
    assert_eq!(read(1, writes, &[], true), Ok(vec![true]));
    assert_eq!(read(2, reads, &[], false), Ok(vec![false]));
    assert_eq!(read(3, reads, &[], true), Ok(vec![true]), "what the title lets it write counts as written");
    assert_eq!(read(4, writes, &[], false), Err(Unread::WrittenAsRead));
    assert_eq!(read(5, None, &[(0, 0, false)], false), Ok(vec![false]));
    assert_eq!(read(6, None, &[(0, 0, true)], true), Ok(vec![true]));
    assert_eq!(read(7, None, &[(0, 0, true)], false), Err(Unread::WrittenAsRead), "found in its code, further down the table");
    assert_eq!(read(8, reads, &[(0, 0, true)], false), Err(Unread::WrittenAsRead), "named as read, and its code writes there");
}

#[test]
fn a_block_of_constants_read_at_a_place_worked_out_reaches_as_far_as_a_block_can() {
    const NAME: &str = "a_block_of_constants_read_at_a_place_worked_out_reaches_as_far_as_a_block_can";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    on_warp();
    let heap = view_heap(2, true);
    let table = descriptor::heap(heap).handle(0).expect("a place of the heap");
    let block = AT + 0x300;
    let desc = [block as u32, (block >> 32) as u32, 256, 0];
    descriptor::create_cbv(std::ptr::null(), &desc, table + 32);
    let used = UsedResource {
        kind: ResourceType::Cbv,
        root: RootType::Table,
        table_offset_dwords: 8,
        lower_bound: 0,
        stride: 0,
        dwords: 4,
        user_data: 4,
        slot: 0,
    };
    let list = crate::submission::list::host_list(list_of(0)).expect("a list");
    let mut state = State::default();
    state.set_heaps(&[heap]);
    state.set_table(true, 0, table);
    let mut read = |number, end, worked_out| {
        studied_for_test(number, &[]);
        let shader = program_that_reads_blocks(number, vec![used], vec![(0, 8, end, worked_out)]);
        let program = Shader::pipeline_for_test(vec![shader], None).expect("a pipeline");
        state.set_pipeline(program);
        state.dispatch(list, 1, 1, 1, false);
        let mut out = Vec::new();
        let made = crate::pipeline::host_pipeline(program).expect("a pipeline of the card");
        state.reach(&made, &mut out).map(|()| out)
    };
    let behind = [Touch::bytes(block + 256, 16, true)];
    let near = |touches: Vec<Touch>| touches.iter().any(|touch| touch.from < behind[0].to && behind[0].from < touch.to);
    assert_eq!(read(1, 256, 0).map(near), Ok(false), "read at fixed places, all of them in the block");
    assert_eq!(read(2, 64, 3).map(near), Ok(true), "read at a place worked out, which nothing holds in the block");
    assert_eq!(read(3, 260, 0).map(near), Ok(true), "read at a fixed place past the end of the block");
}

#[test]
fn a_buffer_read_through_the_whole_heap_reaches_past_its_end() {
    const NAME: &str = "a_buffer_read_through_the_whole_heap_reaches_past_its_end";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    on_warp();
    let heap = view_heap(1, true);
    let place = descriptor::heap(heap).handle(0).expect("a place of the heap");
    let nothing = std::ptr::null();
    descriptor::create_srv(nothing, object(&buffer(1 << 16)), &structures(0, 16, 16), place);
    let view = descriptor::view(place).expect("a view");
    let far = |touches: &[Touch]| touches.iter().any(|touch| touch.from == AT && touch.to == AT + 512 + (1 << 16) && !touch.writes);
    let read = || {
        let mut out = Vec::new();
        shown_at(place, &view, &mut out).map(|()| far(&out))
    };
    assert_eq!(read(), Ok(false), "read through a view of its own, which ends where it ends");
    let words = place as *mut [u32; 8];
    let [_, i, generation, ..] = unsafe { *words };
    let carried = descriptor::stage::recorded::carrying_bytes(i, generation, AT, 512).carried;
    unsafe { (&mut *words)[3..].copy_from_slice(&carried) };
    assert_eq!(read(), Ok(true), "read by its place in the heap, which nothing ends");
}
