// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Dxgi::Common::*;

use super::*;

const CELLS: u32 = 8_194;
const COUNTED: Counters = Counters { slot: 0, entries: &[0, 1, 2, 3, 4, 6, 7] };

fn cells(format: DXGI_FORMAT, first: u64, stride: u32, flags: D3D12_BUFFER_UAV_FLAGS) -> [u32; 10] {
    let cells = D3D12_BUFFER_UAV {
        FirstElement: first,
        NumElements: if stride == 0 { CELLS } else { CELLS * 4 / stride },
        StructureByteStride: stride,
        CounterOffsetInBytes: 0,
        Flags: flags,
    };
    words(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Buffer: cells },
    })
}

fn a_table(title: &Title) {
    let bytes = object(&buffer(BUFFER_BYTES));
    let plane = object(&D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..texture(PLANE, 32, 1, 1) });
    let of = |object: This, desc: [u32; 10], slot: u32| title::create_uav(NOTHING, object, NOTHING, &desc, title.at(slot));
    let placed = |desc: [u32; 10], slot: u32| {
        let at = title.memory + (32 << 10);
        let mut whole = [0; 16];
        whole[..10].copy_from_slice(&desc);
        (whole[10], whole[11]) = (at as u32, (at >> 32) as u32);
        title::create_placed_uav(NOTHING, &words(&buffer(BUFFER_BYTES)), &whole, title.at(slot));
    };
    of(bytes, cells(DXGI_FORMAT_R32_UINT, 3, 0, D3D12_BUFFER_UAV_FLAG_NONE), 0);
    placed(cells(DXGI_FORMAT_R32_SINT, 6, 0, D3D12_BUFFER_UAV_FLAG_NONE), 1);
    of(bytes, cells(DXGI_FORMAT_R32_FLOAT, 5, 0, D3D12_BUFFER_UAV_FLAG_NONE), 2);
    placed(cells(DXGI_FORMAT_UNKNOWN, 1, 16, D3D12_BUFFER_UAV_FLAG_NONE), 3);
    of(bytes, cells(DXGI_FORMAT_R32_TYPELESS, 7, 0, D3D12_BUFFER_UAV_FLAG_RAW), 4);
    of(bytes, cells(DXGI_FORMAT_R32_UINT, 9, 0, D3D12_BUFFER_UAV_FLAG_NONE), 5);
    of(NOTHING, cells(DXGI_FORMAT_R32_UINT, 0, 0, D3D12_BUFFER_UAV_FLAG_NONE), 6);
    of(plane, words(&texture_uav()), 7);
}

#[test]
fn a_program_that_counts_rays_adds_to_the_same_cells_as_bytes() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_program_that_counts_rays_adds_to_the_same_cells_as_bytes", true);
    }
    on_warp();
    let (title, _objects) = Title::new(0x243F_6A88_85A3_08D3, 32, 8);
    a_table(&title);
    let layouts = vec![Layout::with(&title, 0, 8, 0..8)];
    let tables = Tables { title, layouts, kept: Vec::new() };
    tables.settle();
    let layout = &tables.layouts[0];
    let stage = |counters| Stage { counters, ..Stage::of(empty_shader(false), vec![read_table(0, Named::every(&layout.entries))]) };
    let mut side = Side::new(&tables.title, false);
    side.set_table(&tables.title, 0, tables.title.at(0), Some(layout.at));
    let mut seen = |stage: &Stage| {
        let lists = side.lists(stage, NOW);
        side.seen(&tables, &[Bound { first: 0, layout: Some(0) }], stage, lists, &mut Vec::new())
    };
    let (another, counts) = (stage(None), stage(Some(COUNTED)));
    let [before, ours, again, after] = [&another, &counts, &counts, &another].map(&mut seen);
    assert_eq!(before, after, "the lists of another program");
    assert_eq!(ours, again);
    assert_eq!(before.len(), 8);

    let written = |seen: &Seen, entry: u32| match seen[&(0, entry)].0.0 {
        Some((ledger::Written::Write(object, _, Some(desc)), shift, address)) => (object, desc, shift, address),
        other => panic!("entry {entry} is not a buffer that is written: {other:?}"),
    };
    for (entry, format) in [(0, DXGI_FORMAT_R32_UINT), (1, DXGI_FORMAT_R32_SINT)] {
        let (object, title_s, none, address) = written(&before, entry);
        let (same, bytes, shift, there) = written(&ours, entry);
        assert_eq!((title_s[0], title_s[8], none), (format.0 as u32, 0, 0));
        assert_eq!((bytes[0], bytes[8]), (DXGI_FORMAT_R32_TYPELESS.0 as u32, D3D12_BUFFER_UAV_FLAG_RAW.0 as u32));
        assert_ne!(object, 0);
        assert_eq!((object, address), (same, there));
        assert_eq!(4 * bytes[2] + shift, 4 * title_s[2], "the first cell");
        assert_eq!(4 * bytes[4], 4 * CELLS + shift, "the last cell");
        assert!(bytes[2].is_multiple_of(4) && shift != 0, "the shift is what the program adds: {shift}");
    }
    for entry in [2, 3, 4, 5, 7] {
        assert_eq!(before[&(0, entry)], ours[&(0, entry)], "entry {entry}");
    }
    assert_eq!([&before, &ours].map(|seen| written(seen, 6).0), [0; 2], "a view of nothing");
}
