// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;

use super::super::transition;
use super::*;
use crate::presentation::between::rays::from_beside;
use crate::presentation::between::rays::tests::{Scene, scene, told_from_beside};

const STRUCTURE: [u32; 4] = [0x0002_0000, 0x8000, 0x1234_0000, 0x0000_0007];
const NOT_HELD: [u32; 2] = [0x0003_0000, 0x8000];
const TABLE_AT: usize = 2048;
const COPIES_AT: usize = 2304;
const TOLD_AT: usize = 4096;
const ROOM: usize = 8192;
const COPIED: u32 = 40;
const EVERY_RAY: u32 = 0xFF;
const NEVER_MOVES: u32 = 0x60;

type Words = [u32; 16];
type Pose = [f32; 12];

enum Told<'a> {
    Nothing,
    Bytes(&'a [u8]),
    Again(bool),
}

struct Card {
    queue: ID3D12CommandQueue,
    unheld: ID3D12Resource,
    out: [ID3D12Resource; 2],
    from: (ID3D12Resource, *mut u8),
    back: (ID3D12Resource, *mut u8),
    device: crate::host::SoftwareDevice,
}

impl Card {
    fn new() -> Card {
        let device = crate::host::software_device();
        let queue = unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue");
        let made = |memory: CountsMemory| make_counts(&device, memory, ROOM as u64).expect("a buffer");
        let [out, unheld] = [(); 2].map(|()| made(CountsMemory::Card).0);
        let (from, back) = (made(CountsMemory::Shared), made(CountsMemory::Shared));
        Card { queue, unheld, out: [out, made(CountsMemory::Card).0], from, back, device }
    }

    fn placed(&self, pass: &Kernel, ahead: Option<(&Ahead, Told)>, title: &[Words]) -> Vec<Words> {
        let put = |at: usize, bytes: &[u8]| unsafe { self.from.1.add(at).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        let words = |of: &[u32]| of.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<u8>>();
        put(0, &words(title.as_flattened()));
        put(TABLE_AT, &words(&STRUCTURE));
        put(COPIES_AT, &words(&[COPIED]));
        let len = (title.len() * size_of::<Words>()) as u64;
        unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let memory: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, kind, &memory, None).expect("a list");
            if let Some((ahead, told)) = &ahead {
                match told {
                    Told::Nothing => {}
                    Told::Bytes(told) => {
                        put(TOLD_AT, told);
                        list.CopyBufferRegion(&ahead.told, 0, &self.from.0, TOLD_AT as u64, told.len() as u64);
                    }
                    Told::Again(again) => says(&ahead.told, &list, *again),
                }
                if !matches!(told, Told::Nothing) {
                    let shown = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
                    list.ResourceBarrier(&[transition(&ahead.told, D3D12_RESOURCE_STATE_COPY_DEST, shown)]);
                }
            }
            pass.bind_on(&list);
            let constants = [title.len() as u32, 1, 0, 0];
            list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            for (slot, at) in [(1, 0), (2, TABLE_AT), (3, COPIES_AT)] {
                list.SetComputeRootShaderResourceView(slot, self.from.0.GetGPUVirtualAddress() + at as u64);
            }
            let into = ahead.map_or(TOLD, |(ahead, _)| ahead.bind_on(&list));
            for (slot, buffer) in (into..).zip([&self.out[0], &self.unheld, &self.out[1]]) {
                list.SetComputeRootUnorderedAccessView(slot, buffer.GetGPUVirtualAddress());
            }
            list.Dispatch(1, 1, 1);
            let (written, read) = (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list.ResourceBarrier(&[transition(&self.out[0], written, read)]);
            list.CopyBufferRegion(&self.back.0, 0, &self.out[0], 0, len);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.into())]);
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            self.queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("done");
            std::slice::from_raw_parts(self.back.1.cast::<Words>(), title.len()).to_vec()
        }
    }
}

fn mark(mask: u32, object: usize, part: usize) -> u32 {
    mask << 24 | (object as u32) << 10 | part as u32
}

fn written(pose: &Pose, mark: u32, structure: [u32; 2]) -> Words {
    let mut words = [0; 16];
    words.iter_mut().zip(pose).for_each(|(word, value)| *word = value.to_bits());
    [words[12], words[13], words[14], words[15]] = [mark, 0xC1 << 24, structure[0], structure[1]];
    words
}

fn fixed_to(whole: &Pose, at: [f32; 3]) -> Pose {
    std::array::from_fn(|n| {
        let row = &whole[n / 4 * 4..][..4];
        if n % 4 < 3 { row[n % 4] } else { row[3] + (0..3).map(|k| row[k] * at[k]).sum::<f32>() }
    })
}

#[test]
fn the_rays_meet_each_object_where_the_image_in_the_middle_draws_it() {
    let card = Card::new();
    let plain = compile_kernel(&card.device, "instances", INSTANCES, &INSTANCES_LAYOUT).expect("the pass");
    let (pass, ahead) = (pass(&card.device).expect("the pass"), Ahead::new(&card.device).expect("its memory"));
    let Scene { told, moving, still } = scene();
    let held = [STRUCTURE[0], STRUCTURE[1]];

    let back: [f32; 3] = std::array::from_fn(|n| f32::from_le_bytes(told[4 + 4 * n..][..4].try_into().expect("a number")));
    let stays = |[was, _]: [Pose; 2]| [was, std::array::from_fn(|n| if n % 4 == 3 { was[n] - back[n / 4] } else { was[n] })];
    let part = |at: [f32; 3]| moving[0].map(|whole| fixed_to(&whole, at));
    let wheels = [[1.5, -0.7, 0.2], [-1.4, -0.7, 0.2], [1.5, 0.7, 0.2], [-1.4, 0.7, 0.2]].map(part);
    let mut poses = vec![
        (wheels[0], mark(EVERY_RAY, 1, 1)),
        (wheels[1], mark(EVERY_RAY, 1, 2)),
        (moving[0], mark(EVERY_RAY, 1, 0)),
        (wheels[2], mark(EVERY_RAY, 1, 3)),
        (stays(part([0.2, 0.1, 0.0])), mark(NEVER_MOVES, 1, 4)),
        (stays(wheels[3]), mark(EVERY_RAY, 1, 5)),
    ];
    let alone = moving[1..].iter().chain(&still).enumerate();
    poses.extend(alone.map(|(n, pose)| (*pose, mark(EVERY_RAY, 2 + n, 0))));
    let mut title: Vec<Words> = poses.iter().map(|([was, _], mark)| written(was, *mark, held)).collect();
    title.extend([NOT_HELD, [0; 2]].map(|structure| written(&moving[0][0], mark(EVERY_RAY, 1, 0), structure)));

    let as_before = card.placed(&plain, None, &title);
    assert!(as_before.iter().zip(&title).all(|(placed, title)| placed[..12] == title[..12]));
    for told in [Told::Nothing, Told::Bytes(&AS_THE_TITLE_BUILDS), Told::Again(false)] {
        assert_eq!(card.placed(&pass, Some((&ahead, told)), &title), as_before);
    }
    assert_eq!(ahead.met(), [0; 3]);

    let on = card.placed(&pass, Some((&ahead, Told::Bytes(&told))), &title);
    let met = [moving.len() as u32 + 3, 2, 0];
    assert_eq!(ahead.met(), met, "each object that moves and its three wheels, and the two beside");
    let mut farthest = 0.0f32;
    for (n, (placed, ([_, now], _))) in on.iter().zip(&poses).enumerate() {
        let apart = placed.iter().zip(now).map(|(word, now)| (f32::from_bits(*word) - now).abs()).fold(0.0, f32::max);
        assert!(apart < 1e-4, "instance {n} is {apart} from where it is drawn");
        farthest = farthest.max(apart);
        assert_eq!(placed[12..], as_before[n][12..]);
    }
    assert_eq!(on[poses.len()..], as_before[poses.len()..], "no ray meets them");
    println!("{} instances, {} of them moved on, at most {farthest} from where they are drawn", poses.len(), met[0]);

    assert_eq!(card.placed(&pass, Some((&ahead, Told::Bytes(&AS_THE_TITLE_BUILDS))), &title), as_before);
    assert_eq!(ahead.met(), met);

    let beside = [0.21f32, -0.13, 0.04];
    let seen_from = from_beside(beside).expect("it goes beside");
    let turned = card.placed(&pass, Some((&ahead, Told::Bytes(&seen_from))), &title);
    for (n, (placed, title)) in turned.iter().zip(&title).enumerate() {
        let by = |k: usize| if k % 4 == 3 && title[14..] == held { beside[k / 4] } else { 0.0 };
        let off = (0..12).map(|k| (f32::from_bits(placed[k]) + by(k) - f32::from_bits(title[k])).abs()).fold(0.0, f32::max);
        assert!(off < 1e-6 && placed[12..] == as_before[n][12..], "instance {n} is {off} from where the eye beside sees it");
    }
    assert_eq!(ahead.met(), met, "the title's own image is not one that goes on");
    let from_there = card.placed(&pass, Some((&ahead, Told::Bytes(&told_from_beside(beside)))), &title);
    for (n, (one, other)) in from_there.iter().zip(&on).enumerate() {
        let off = one[..12].iter().zip(other).map(|(one, other)| (f32::from_bits(*one) - f32::from_bits(*other)).abs()).fold(0.0, f32::max);
        assert!(off < 1e-5 && one[12..] == other[12..], "instance {n} goes on from there to {off} from its place");
    }
    assert_eq!(ahead.met(), [2 * met[0], 2 * met[1], 0], "nor is it one whose table changed");
    card.placed(&pass, Some((&ahead, Told::Bytes(&seen_from))), &title);
    let nothing_goes_on = card.placed(&pass, Some((&ahead, Told::Again(true))), &title);
    for (n, (one, other)) in nothing_goes_on.iter().zip(&turned).enumerate() {
        let off = one[..12].iter().zip(other).map(|(one, other)| (f32::from_bits(*one) - f32::from_bits(*other)).abs()).fold(0.0, f32::max);
        assert!(off < 1e-5 && one[12..] == other[12..], "instance {n} is {off} from where the title's image has it");
    }
    let met = [2 * met[0], 2 * met[1], 0];
    assert_eq!(card.placed(&pass, Some((&ahead, Told::Bytes(&AS_THE_TITLE_BUILDS))), &title), as_before);

    let mut no_longer_so = title.clone();
    no_longer_so.iter_mut().for_each(|words| words.swap(0, 5));
    let changed = title.iter().zip(&no_longer_so).filter(|(one, other)| one[14..] == held && one != other).count();
    assert!(changed > poses.len() / 2);
    let placed = |told: Told, title: &[Words]| card.placed(&pass, Some((&ahead, told)), title);
    assert_eq!(placed(Told::Bytes(&told), &no_longer_so), on, "as the title's image placed them, and half a step on");
    let once = met.map(|met| met / 2);
    assert_eq!(ahead.met(), [3 * once[0], 3 * once[1], changed as u32]);

    assert_eq!(placed(Told::Bytes(&AS_THE_TITLE_BUILDS), &title), as_before);
    assert_eq!(placed(Told::Again(true), &no_longer_so), as_before, "as the title's image placed them, where nothing goes on");
    assert_eq!(ahead.met(), [3 * once[0], 3 * once[1], 2 * changed as u32]);
    let after = placed(Told::Again(false), &no_longer_so);
    assert_eq!(after, card.placed(&plain, None, &no_longer_so), "the image after reads its own table");
}
