// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::*;

pub(in crate::host::middle) const WAYS: [Reads; 3] = [Reads::OneByOne, Reads::AtOnce, Reads::SideBySide];
const MARKS: u32 = 128;
const BEHIND: f64 = -12.0;
const BEFORE_IT: f64 = 3.0;
const REACH: f32 = 5.0;
const HIDDEN: [u32; 2] = [96, 64];

pub(in crate::host::middle) struct Clock {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    stamps: ID3D12QueryHeap,
    read: ID3D12Resource,
}

pub(in crate::host::middle) struct Round<'a> {
    pub(in crate::host::middle) list: &'a ID3D12GraphicsCommandList,
    stamps: &'a ID3D12QueryHeap,
    next: Cell<u32>,
}

pub(in crate::host::middle) fn ordered() -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }),
        },
        ..Default::default()
    }
}

impl Round<'_> {
    fn stamp(&self) {
        let at = self.next.replace(self.next.get() + 1);
        assert!(at < MARKS, "too many parts in a round");
        unsafe { self.list.EndQuery(self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, at) };
    }

    pub(in crate::host::middle) fn times(&self, part: impl FnOnce()) {
        unsafe { self.list.ResourceBarrier(&[ordered()]) };
        self.stamp();
        part();
        unsafe { self.list.ResourceBarrier(&[ordered()]) };
        self.stamp();
    }

    pub(in crate::host::middle) fn restores(&self, textures: &[(ID3D12Resource, ID3D12Resource)], written: D3D12_RESOURCE_STATES) {
        let turns = |from, to| textures.iter().map(|(made, _)| transition(made, from, to)).collect::<Vec<_>>();
        unsafe {
            self.list.ResourceBarrier(&turns(written, D3D12_RESOURCE_STATE_COPY_DEST));
            textures.iter().for_each(|(made, whole)| self.list.CopyResource(made, whole));
            self.list.ResourceBarrier(&turns(D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
        }
    }
}

impl Clock {
    pub(in crate::host::middle) fn on(device: &ID3D12Device) -> Clock {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(MARKS) * 8,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let stamps = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: MARKS, NodeMask: 0 };
        let (mut read, mut queries): (Option<ID3D12Resource>, Option<ID3D12QueryHeap>) = (None, None);
        unsafe {
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut read)
                .expect("read back");
            device.CreateQueryHeap(&stamps, &mut queries).expect("queries");
        }
        let queue = unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue");
        Clock { device: device.clone(), queue, stamps: queries.expect("queries"), read: read.expect("read back") }
    }

    pub(in crate::host::middle) fn sends(&self, list: &ID3D12GraphicsCommandList) {
        unsafe {
            list.Close().expect("closed");
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            self.queue.ExecuteCommandLists(&[Some(windows::core::Interface::cast(list).expect("a list"))]);
            self.queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
            self.device.GetDeviceRemovedReason().expect("the device is still there");
        }
    }

    pub(in crate::host::middle) fn round(&self, record: impl FnOnce(&Round<'_>)) -> Vec<f64> {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let allocator: ID3D12CommandAllocator = unsafe { self.device.CreateCommandAllocator(kind) }.expect("an allocator");
        let list: ID3D12GraphicsCommandList = unsafe { self.device.CreateCommandList(0, kind, &allocator, None) }.expect("a list");
        let round = Round { list: &list, stamps: &self.stamps, next: Cell::new(0) };
        record(&round);
        let count = round.next.get();
        unsafe { list.ResolveQueryData(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, count, &self.read, 0) };
        self.sends(&list);
        let each = 1e6 / unsafe { self.queue.GetTimestampFrequency() }.expect("a frequency") as f64;
        let stamps: [u64; MARKS as usize] = Bench::said(&self.read);
        stamps[..count as usize].chunks_exact(2).map(|pair| pair[1].saturating_sub(pair[0]) as f64 * each).collect()
    }
}

pub(in crate::host::middle) fn middle_of(rounds: &[Vec<f64>]) -> Vec<f64> {
    let of = |n: usize| {
        let mut all: Vec<f64> = rounds.iter().map(|round| round[n]).collect();
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    };
    (0..rounds.first().map_or(0, Vec::len)).map(of).collect()
}

pub(in crate::host::middle) fn rounds() -> usize {
    std::env::var("COROQ_TEST_ROUNDS").ok().and_then(|said| said.parse().ok()).unwrap_or(1).max(1)
}

pub(in crate::host::middle) fn as_large_as(whole: [u32; 2], small: [u32; 2]) -> [u32; 2] {
    if std::env::var("COROQ_D3D12_WARP").is_ok_and(|said| said == "1") { small } else { whole }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Sky,
    Mat,
    Rough,
    Flat,
    Bumpy,
    Hidden,
}

const KINDS: [Kind; 6] = [Kind::Sky, Kind::Mat, Kind::Rough, Kind::Flat, Kind::Bumpy, Kind::Hidden];

impl Kind {
    fn marked(self) -> u8 {
        match self {
            Kind::Sky | Kind::Mat => 0,
            Kind::Rough => 4,
            Kind::Flat | Kind::Bumpy | Kind::Hidden => 1,
        }
    }

    fn turned(self, [x, y]: [u32; 2]) -> [u8; 4] {
        let hash = (x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D);
        let off = |by: u32| if self == Kind::Bumpy { 0.04 * (f64::from(hash >> by & 255) / 255.0 - 0.5) } else { 0.0 };
        turned_to_bits([off(8), off(16), 1.0])
    }

    fn hides(self, [x, y]: [u32; 2]) -> bool {
        self == Kind::Hidden && x % 640 < HIDDEN[0] && y % 360 < HIDDEN[1]
    }
}

fn far_from(pose: &Pose, at: [f64; 2]) -> f64 {
    let way = Camera { pose, world: World::on(0.0) }.way(at);
    (BEHIND - pose.at[2]) / way[2]
}

const NAMES: [&str; 7] = ["notes", "keeps", "carries", "around", "keeps mirrors", "mirrors", "around"];

fn prices(device: &ID3D12Device, clock: &Clock, size: [u32; 2], kind: Kind) -> [Vec<Vec<f64>>; 3] {
    let traced = size.map(|side| side / 2);
    let mut bench = Bench::on(device.clone());
    let [_, _, (_, step), ..] = steps();
    let of_the_step = uploaded(&bench, &told(&step.sight(), step.share() as f32));
    let pass = Pass::on(PASSES.shape(), |_| true, device, of_the_step).expect("the passes");
    let sky = kind == Kind::Sky;
    let at = |x, y| centre([x, y], size);
    let title = |x, y| if kind.hides([x, y]) { BEFORE_IT } else { far_from(&step.title, at(x, y)) };
    let signed = |far: f64| half_of(if kind == Kind::Rough { -far } else { far } as f32);
    let half = size.map(|side| side.div_ceil(2));
    let mut twice = |format, size: [u32; 2], texel: &dyn Fn(u32, u32) -> [u8; 4]| {
        let made = [(); 2].map(|()| match format {
            DXGI_FORMAT_R8_UINT => bench.picture(format, size, |x, y| texel(x, y)[0]),
            DXGI_FORMAT_R8G8_UNORM | DXGI_FORMAT_R16_UINT | DXGI_FORMAT_R16_FLOAT => bench.picture(format, size, |x, y| {
                let [low, high, ..] = texel(x, y);
                [low, high]
            }),
            _ => bench.picture(format, size, texel),
        });
        let [made, whole] = made;
        (made, whole)
    };
    let colour = |x: u32, y: u32| rgb9e5([1.0 + (x & 31) as f32 / 31.0, 1.0 + (y & 31) as f32 / 31.0, 1.5]).to_le_bytes();
    let two = |v: u16| [v.to_le_bytes()[0], v.to_le_bytes()[1], 0, 0];
    let kept_apart = [
        twice(DXGI_FORMAT_R32_UINT, size, &colour),
        twice(DXGI_FORMAT_R32_UINT, size, &|_, _| [0; 4]),
        twice(DXGI_FORMAT_R16_FLOAT, size, &|x, y| two(signed(title(x, y)))),
        twice(DXGI_FORMAT_R8_UINT, size, &|x, y| [if kind.hides([x, y]) { 2 << 6 | 15 } else { 1 << 6 | 15 }, 0, 0, 0]),
        twice(DXGI_FORMAT_R8G8_UNORM, size, &|_, _| [0; 4]),
        twice(DXGI_FORMAT_R16_UINT, half, &|_, _| [0; 4]),
        twice(DXGI_FORMAT_R32_UINT, size, &colour),
        twice(DXGI_FORMAT_R16_UINT, size, &|x, y| two(if kind.hides([x, y]) { 0 } else { 1 << 13 | 7 << 10 | 100 })),
        twice(DXGI_FORMAT_R16_FLOAT, traced, &|_, _| two(half_of(REACH))),
    ];
    let normal = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, size, |x, y| kind.turned([x, y]));
    let hit = bench.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, traced, |_, _| [half_of(REACH), 0u16, 0, 0]);
    let near = bench.picture(DXGI_FORMAT_R32_FLOAT, size, |x, y| {
        if sky { 0.0 } else { (LENS.depth[1] / far_from(&step.middle, at(x, y)) - LENS.depth[0]) as f32 }
    });
    let kinds = bench.picture(DXGI_FORMAT_R8G8_UINT, size, |_, _| [0u8, 1]);
    let marks = bench.picture(DXGI_FORMAT_R8G8_UINT, size, |_, _| [0u8, kind.marked()]);
    let motion = bench.picture(DXGI_FORMAT_R32G32_FLOAT, size, |x, y| {
        let from = at(x, y);
        let way = Camera { pose: &step.middle, world: World::on(0.0) }.way(from);
        let to = place_of(&step.former, along(step.middle.at, way, far_from(&step.middle, from)));
        [0, 1].map(|n| (to[n] - from[n]) as f32)
    });
    clock.sends(&bench.list);

    let kept_words = words(size, traced) + left_aside_words(size);
    let kept = bench.room(4 * kept_words);
    let reads = [
        (&near, DXGI_FORMAT_R32_FLOAT),
        (&kinds, DXGI_FORMAT_R8G8_UINT),
        (&motion, DXGI_FORMAT_R32G32_FLOAT),
        (&normal, DXGI_FORMAT_R8G8B8A8_UNORM),
        (&marks, DXGI_FORMAT_R8G8_UINT),
        (&hit, DXGI_FORMAT_R16G16B16A16_FLOAT),
    ];
    let set_of = |of: Of| {
        let set = pass.next_set(of as u32);
        pass.sees_kept(set, &kept, kept_words);
        let (first, count) = if of == Of::Ground { (0, 6) } else { (6, 3) };
        reads.iter().zip(0..).for_each(|(&(texture, format), at)| read_as(texture, format, &pass, pass.place(set, at)));
        let writes = kept_apart[first..first + count].iter().zip(READS..);
        writes.for_each(|((texture, _), at)| written_as(texture, unsafe { texture.GetDesc() }.Format, &pass, pass.place(set, at)));
        set
    };
    let sets = [Of::Ground, Of::Mirrors].map(set_of);
    let eyes = [&step.title, &step.middle].map(|pose| {
        let mut bytes = eye(pose);
        (0..).step_by(4).zip(size).for_each(|(at, side)| bytes[68 + at..72 + at].copy_from_slice(&(side as f32).to_le_bytes()));
        uploaded(&bench, &bytes)
    });
    let groups = [size[0].div_ceil(GROUP), size[1].div_ceil(GROUP), 1];
    let launches = [(Of::Mirrors, IN_THE_TITLE_S), (Of::Ground, IN_THE_MIDDLE), (Of::Mirrors, IN_THE_MIDDLE)];
    let one = |state: D3D12_RESOURCE_STATES, how: Reads| {
        clock.round(|round| {
            round.restores(&kept_apart, state);
            for (of, only) in launches {
                let eye = &eyes[usize::from(only == IN_THE_MIDDLE)];
                let each = [size[0], size[1], traced[0], traced[1], 1];
                pass.begins(round.list, sets[of as usize], &[unsafe { eye.GetGPUVirtualAddress() }], each);
                for &(part, _) in of.parts(how).iter().filter(|(_, op)| *op == only) {
                    round.times(|| pass.runs(round.list, part, groups));
                }
            }
        })
    };
    let mut all: [Vec<Vec<f64>>; 3] = Default::default();
    let mut state = REST;
    for round in 0..=rounds() {
        for turn in 0..WAYS.len() {
            let n = (round + turn) % WAYS.len();
            let times = one(state, WAYS[n]);
            state = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
            if round > 0 {
                all[n].push(times);
            }
        }
    }
    all
}

#[test]
#[ignore = "times what the light carried over costs by kind of point, on a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
fn what_the_light_carried_over_costs_the_card_by_kind_of_point() {
    let host = crate::host::host().expect("a card");
    let size = as_large_as([2560, 1440], [640, 368]);
    let clock = Clock::on(&host.device);
    println!("== {size:?}, {} rounds, microseconds, the middle one of each part", rounds());
    for kind in KINDS {
        for (how, rounds) in WAYS.into_iter().zip(prices(&host.device, &clock, size, kind)) {
            let parts = middle_of(&rounds);
            let names = NAMES.into_iter().filter(|name| parts.len() == NAMES.len() || *name != "around");
            let said: Vec<String> = names.zip(&parts).map(|(name, time)| format!("{name} {time:.0}")).collect();
            println!("== {kind:?}, {how:?}: {:.0} in all; {}", parts.iter().sum::<f64>(), said.join(", "));
            assert!(parts.iter().all(|time| *time >= 0.0) && !parts.is_empty());
        }
    }
}
