// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const SIZE: [usize; 2] = [40, 24];

fn cells(one: impl Fn(usize, usize) -> i32) -> Vec<u8> {
    (0..SIZE[0] * SIZE[1]).map(|i| one(i % SIZE[0], i / SIZE[0]).clamp(0, 255) as u8).collect()
}

fn scene(moved: usize, extra: impl Fn(usize, usize) -> i32) -> Vec<u8> {
    cells(|x, y| extra(x, y) + if (x + moved) / 6 % 2 == 0 { 60 } else { 140 })
}

fn alone(pictures: [Vec<u8>; 3]) -> usize {
    changed_alone(&pictures[0], &pictures[1], &pictures[2], SIZE[0])
}

#[test]
fn a_scene_that_slides_by_a_cell_a_picture_does_not_flicker() {
    assert_eq!(alone([0, 1, 2].map(|t| scene(t, |_, _| 0))), 0);
    assert_eq!(alone([0, 0, 0].map(|t| scene(t, |_, _| 0))), 0);
    assert_eq!(alone([4, 3, 2].map(|t| scene(t, |_, _| 0))), 0);
}

#[test]
fn a_patch_that_lights_up_for_one_picture_is_counted_with_its_size() {
    let patch = |by: i32| move |x: usize, y: usize| if (8..18).contains(&x) && (5..11).contains(&y) { by } else { 0 };
    let flat = |by: i32| cells(|x, y| 100 + patch(by)(x, y));
    assert_eq!(alone([flat(0), flat(30), flat(0)]), 60);
    assert_eq!(alone([flat(0), flat(-30), flat(0)]), 60);
    assert_eq!(alone([flat(0), flat(i32::from(LEVEL)), flat(0)]), 60);
    assert_eq!(alone([flat(0), flat(i32::from(LEVEL) - 1), flat(0)]), 0);
    assert_eq!(alone([flat(0), flat(30), flat(30)]), 0);
    assert_eq!(alone([flat(30), flat(0), flat(0)]), 0);
    assert!(alone([scene(0, patch(0)), scene(1, patch(120)), scene(2, patch(0))]) > 20);
}

#[test]
fn a_cell_on_its_own_is_left_out() {
    let dot = |x: usize, y: usize| if (x, y) == (20, 10) { 90 } else { 0 };
    assert_eq!(alone([scene(0, |_, _| 0), scene(0, dot), scene(0, |_, _| 0)]), 0);
}

#[test]
fn a_picture_missing_in_between_is_not_compared_across() {
    let mut follow = Follow::default();
    for present in [1, 2, 3, 5, 6, 7, 8] {
        follow.picture(present as i64, present, vec![0; 12], 4);
    }
    assert_eq!(follow.seen.iter().map(|s| s.present).collect::<Vec<_>>(), [2, 6, 7]);
}

#[test]
fn a_flight_is_told_in_its_parts() {
    let second = 1_000_000_000;
    let mut follow = Follow::default();
    follow.parts = vec![(2, "first half of the flight", 10 * second), (2, "second half of the flight", 40 * second)];
    for i in 0..200i64 {
        let share = if i == 120 { 250.0 } else { 0.5 };
        follow.seen.push(Seen { ns: 5 * second + i * second / 4, present: 1000 + i as u64, share });
    }
    let flight = follow.over(50 * second);
    let told = flight.told;
    assert_eq!((told.len(), flight.rows.lines().count()), (2, 160));
    assert!(flight.rows.starts_with("2,0,0.000,1020,0.50\n2,0,0.250,1021,0.50\n"));
    assert!(flight.rows.contains("\n2,0,25.000,1120,250.00\n"));
    assert!(flight.rows.ends_with("\n2,1,9.750,1179,0.50\n"));
    assert_eq!(
        told[0],
        "zone 2, first half of the flight: 120 rendered pictures; the part of a picture that changes for that picture alone: \
         0.50 per mille at the median, 0.50 at the 99th percentile, 250.0 at most (present 1120, 25.00 s); 1 pictures at 5 or \
         more: 25.00 s (250)"
    );
    assert!(told[1].starts_with("zone 2, second half of the flight: 40 rendered pictures"));
    assert!(told[1].ends_with("0 pictures at 5 or more"));
    assert!(follow.seen.is_empty() && follow.parts.is_empty());
}

#[test]
fn a_picture_that_flickers_is_kept_beside_its_neighbours() {
    let second = 1_000_000_000;
    let patched = |x: usize, y: usize| if (8..18).contains(&x) && (5..11).contains(&y) { 90 } else { 0 };
    let mut follow = Follow::default();
    follow.parts = vec![(3, "first half of the flight", second)];
    for t in 0..10 {
        let one = if t == 6 { scene(t, patched) } else { scene(t, |_, _| 0) };
        follow.picture(second + t as i64 * second / 50, t as u64, one, SIZE[0]);
    }
    let flight = follow.over(2 * second);
    let [(name, raw)] = flight.pictures.as_slice() else { panic!("{} pictures", flight.pictures.len()) };
    assert_eq!(name, "zone3-0-6.png");
    let row = 9 * SIZE[0] + 1;
    assert_eq!(raw.len(), row * SIZE[1]);
    for (i, t) in [5, 6, 7].into_iter().enumerate() {
        let one = if t == 6 { scene(t, patched) } else { scene(t, |_, _| 0) };
        for (y, line) in raw.chunks_exact(row).enumerate() {
            assert_eq!(line[0], 0);
            for (x, p) in line[1 + 3 * SIZE[0] * i..][..3 * SIZE[0]].chunks_exact(3).enumerate() {
                assert_eq!(p, [one[y * SIZE[0] + x]; 3]);
            }
        }
    }
}

#[test]
fn small_pictures_come_back_from_their_own_places() {
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::*;
    let _alone = crate::host::software_device_alone();
    let gray = |slot: usize, x: usize, y: usize| (slot * 20 + x * 3 + y) as u8;
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
        let device = device.expect("WARP device");
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
        let pictures = Pictures::new(&device, [90, 50]).expect("small pictures");
        assert_eq!(pictures.size, [12, 7]);
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let desc = pictures.read.GetDesc();
        let mut drawn: Option<ID3D12Resource> = None;
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut drawn)
            .expect("upload");
        let drawn = drawn.expect("upload");
        let mut at = std::ptr::null_mut();
        drawn.Map(0, None, Some(&mut at)).expect("mapped");
        for (slot, y, x) in (0..SLOTS).flat_map(|s| (0..7).flat_map(move |y| (0..12).map(move |x| (s, y, x)))) {
            let g = gray(slot, x, y);
            let place = slot * pictures.bytes + y * pitch(12) as usize + 4 * x;
            at.byte_add(place).cast::<[u8; 4]>().write_unaligned([g, g, g, 255]);
        }
        drawn.Unmap(0, None);
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
        for expected in 0..SLOTS {
            let slot = pictures.take().expect("a free place");
            assert_eq!(slot, expected);
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&pictures.small),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&drawn),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: pictures.footprint(slot) },
            };
            list.ResourceBarrier(&[transition(&pictures.small, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.ResourceBarrier(&[transition(&pictures.small, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            pictures.copy(&list, slot);
        }
        assert_eq!(pictures.take(), None);
        list.Close().expect("closed");
        queue.ExecuteCommandLists(&[Some(windows::core::Interface::cast(&list).expect("a list"))]);
        queue.Signal(&fence, 1).expect("signalled");
        while fence.GetCompletedValue() < 1 {
            std::thread::sleep(Duration::from_millis(1));
        }
        for slot in 0..SLOTS {
            let expected: Vec<u8> = (0..7).flat_map(|y| (0..12).map(move |x| gray(slot, x, y))).collect();
            assert!(pictures.cells(slot).expect("mapped") == expected, "place {slot}");
        }
        pictures.give_back(5);
        assert_eq!(pictures.take(), Some(5));
        assert_eq!(pictures.take(), None);
    }
}
