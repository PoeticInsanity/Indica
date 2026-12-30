// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::*;
use crate::host::middle::carried::{Pass, WORDS, Written, left_aside_words, through, told};
use crate::host::transition;
use crate::presentation::upscale::middle_motion::over_pixels;
use crate::presentation::upscale::middle_motion::tests::{LENS, PART, Pose, Step, V, dot, half_of};
use crate::presentation::upscale::rr::bench::{Bench, half};
use crate::raytracing::absent::rgb9e5;

mod holes;
pub(in crate::host::middle) mod prices;
mod rested;
mod rides;

pub(in crate::host::middle) const WHOLE: [u32; 2] = [320, 184];
pub(in crate::host::middle) const SIZE: [u32; 2] = [328, 192];
const TRACED: [u32; 2] = [160, 92];
const FARTHEST: f32 = 9_000.0;
const NOTHING_MET: f64 = 1_000.0;
const MISSED: f64 = 10_000.0;
const EYE_BYTES: usize = 288;
const A_STEP: f64 = 0.027;
pub(in crate::host::middle) const GOES: V = [2.0 * A_STEP, 0.0, 0.0];
const COMES: V = [0.0, 0.0, 5.0];
const HULL: V = [0.35, -1.8, -3.4];
const ROUND: f64 = 0.9;
const OF_A_SLAT: V = [0.8, 0.0, 0.6];
pub(in crate::host::middle) const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(0x40);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::host::middle) enum Part {
    Floor,
    Wall,
    Side,
    Card,
    Hull,
}

const PARTS_OF_IT: [Part; 4] = [Part::Floor, Part::Wall, Part::Side, Part::Card];

impl Part {
    fn plane(self) -> (V, f64) {
        match self {
            Part::Floor => ([0.0, 1.0, 0.0], 0.0),
            Part::Wall => ([0.0, 0.0, 1.0], -24.0),
            Part::Side => ([-1.0, 0.0, 0.0], -7.0),
            Part::Card => ([0.0, 0.0, 1.0], -9.0),
            Part::Hull => unreachable!("it is round"),
        }
    }

    fn classed(self) -> u8 {
        [1, 4, 64, 2, 1][self as usize]
    }

    fn kind(self) -> u8 {
        [1, 0, 3, 2, 1][self as usize]
    }

    fn marked(self) -> u8 {
        [1, 8, 0, 4, 1][self as usize]
    }

    fn mirrors(self) -> bool {
        matches!(self, Part::Floor | Part::Hull)
    }
}

#[derive(Clone, Copy)]
pub(in crate::host::middle) struct Met {
    pub(in crate::host::middle) part: Part,
    pub(in crate::host::middle) at: V,
    pub(in crate::host::middle) far: f64,
    n: V,
}

pub(in crate::host::middle) fn along(from: V, way: V, by: f64) -> V {
    from_fn(|n| from[n] + by * way[n])
}

#[derive(Clone, Copy)]
pub(in crate::host::middle) struct World {
    card: V,
    hull: Option<V>,
    slats: bool,
    shaded: bool,
}

impl World {
    pub(in crate::host::middle) fn on(steps: f64) -> World {
        World::with(GOES, steps)
    }

    fn with(goes: V, steps: f64) -> World {
        World { card: along([-1.0, 0.0, 0.0], goes, steps), hull: None, slats: false, shaded: false }
    }

    fn met_round(&self, from: V, way: V) -> Option<Met> {
        let hull = self.hull?;
        let [x, z] = [from[0] - hull[0], from[2] - hull[2]];
        let [a, b, c] = [way[0] * way[0] + way[2] * way[2], x * way[0] + z * way[2], x * x + z * z - ROUND * ROUND];
        let far = (-b - (b * b - a * c).max(0.0).sqrt()) / a;
        let at = along(from, way, far);
        let n = [(at[0] - hull[0]) / ROUND, 0.0, (at[2] - hull[2]) / ROUND];
        (b * b > a * c && far > 1e-6 && (0.5..1.5).contains(&at[1])).then_some(Met { part: Part::Hull, at, far, n })
    }

    fn met(&self, from: V, way: V) -> Option<Met> {
        let meets = |part: Part| {
            let (n, off) = part.plane();
            let off = if part == Part::Card { off + self.card[2] } else { off };
            let far = (off - dot(n, from)) / dot(n, way);
            let at = along(from, way, far);
            let inside = match part {
                Part::Card => (at[0] - self.card[0]).abs() < 1.3 && (0.0..2.7).contains(&at[1]),
                Part::Side => at[1] < 9.0,
                Part::Wall => at[1] < 14.0,
                Part::Floor | Part::Hull => true,
            };
            let turned = self.slats && part == Part::Wall && at[0].rem_euclid(1.6) < 0.35;
            let faces = if turned { OF_A_SLAT } else { n };
            (dot(n, way) < 0.0 && far > 1e-6 && inside).then_some(Met { part, at, far, n: faces })
        };
        PARTS_OF_IT.into_iter().filter_map(meets).chain(self.met_round(from, way)).min_by(|a, b| a.far.total_cmp(&b.far))
    }

    fn own(&self, met: Met) -> V {
        match (met.part, self.hull) {
            (Part::Card, _) => along(met.at, self.card, -1.0),
            (Part::Hull, Some(hull)) => along(met.at, hull, -1.0),
            _ => met.at,
        }
    }

    fn beside_the_hull(&self, met: Met) -> Option<f64> {
        let hull = self.hull?;
        Some(((met.at[0] - hull[0]).hypot(met.at[2] - hull[2]) - ROUND).max(0.0))
    }

    fn lit(&self, met: Met) -> [f32; 3] {
        if let Some(off) = self.beside_the_hull(met).filter(|_| self.shaded && met.part == Part::Floor) {
            let open = 1.0 - 0.85 * (-(off / 0.6).powi(2)).exp();
            return [1.2, 0.9, 1.6].map(|v| (open * v) as f32);
        }
        let [x, y, z] = self.own(met);
        let level = 1.0 + 0.6 * (0.9 * x + 0.5 * z + met.part as u8 as f64).sin() * (0.8 * y).cos();
        let shade = if met.n == OF_A_SLAT { 0.1 } else { 1.0 };
        [level, 0.6 * level + 0.2, 1.4 * level].map(|v| (shade * v) as f32)
    }

    pub(in crate::host::middle) fn looks(&self, met: Option<Met>) -> [f32; 3] {
        let Some(met) = met else { return [2.0, 3.0, 5.0] };
        let [x, y, z] = self.own(met);
        let level = 1.0 + 0.7 * (1.3 * x + 1.1 * z).sin() * (1.7 * y + 0.4).cos();
        [level, 2.0 * level, 0.5 * level].map(|v| v as f32)
    }

    pub(in crate::host::middle) fn reflected(&self, met: Met, way: V) -> (Option<Met>, f64) {
        let n = met.n;
        let size = dot(way, way).sqrt();
        let back = 2.0 * dot(way, n);
        let bounce: V = from_fn(|k| (way[k] - back * n[k]) / size);
        let hit = self.met(met.at, bounce);
        (hit, hit.map_or(NOTHING_MET, |hit| hit.far))
    }
}

pub(in crate::host::middle) struct Camera<'a> {
    pub(in crate::host::middle) pose: &'a Pose,
    pub(in crate::host::middle) world: World,
}

impl Camera<'_> {
    pub(in crate::host::middle) fn way(&self, [x, y]: [f64; 2]) -> V {
        let [across, up] = [2.0 * x - 1.0, 1.0 - 2.0 * y];
        let [right, above, back] = self.pose.axes();
        let [across, up] = [(across + LENS.off[0]) / LENS.scale[0], (up + LENS.off[1]) / LENS.scale[1]];
        from_fn(|n| across * right[n] + up * above[n] - back[n])
    }

    pub(in crate::host::middle) fn sees(&self, at: [f64; 2]) -> Option<Met> {
        self.world.met(self.pose.at, self.way(at))
    }

    fn mirrored(&self, at: [f64; 2]) -> [f32; 3] {
        match self.sees(at) {
            Some(met) if met.part.mirrors() => self.world.looks(self.world.reflected(met, self.way(at)).0),
            Some(met) if met.part == Part::Card => self.world.lit(met).map(|v| 0.3 * v),
            _ => [0.0; 3],
        }
    }
}

fn reach_seen(camera: &Camera<'_>, at: [f64; 2]) -> f64 {
    camera.sees(at).filter(|met| met.part.mirrors()).map_or(0.0, |met| camera.world.reflected(met, camera.way(at)).1)
}

pub(in crate::host::middle) fn place_of(pose: &Pose, point: V) -> [f64; 2] {
    let v = pose.seen(point);
    let [x, y] = [0, 1].map(|n| LENS.scale[n] * v[n] / -v[2] - LENS.off[n]);
    [0.5 * (1.0 + x), 0.5 * (1.0 - y)]
}

pub(in crate::host::middle) fn centre([x, y]: [u32; 2], size: [u32; 2]) -> [f64; 2] {
    [(f64::from(x) + 0.5) / f64::from(size[0]), (f64::from(y) + 0.5) / f64::from(size[1])]
}

fn inside([x, y]: [u32; 2]) -> bool {
    x < WHOLE[0] && y < WHOLE[1]
}

pub(in crate::host::middle) fn unpacked(light: u32) -> [f64; 3] {
    let scale = 2f64.powi((light >> 27) as i32 - 24);
    [light & 511, light >> 9 & 511, light >> 18 & 511].map(|channel| f64::from(channel) * scale)
}

pub(in crate::host::middle) fn turned_to_bits(n: V) -> [u8; 4] {
    let sum: f64 = n.iter().map(|v| v.abs()).sum();
    let [x, y, z] = n.map(|v| v / sum);
    let under = (-z).max(0.0);
    let folded = [x, y].map(|v| if v >= 0.0 { v + under } else { v - under });
    let [x, y] = folded.map(|v| ((0.5 * v + 0.5) * 4095.0 + 0.5) as u32);
    let bits = x | y << 12;
    [bits as u8, (bits >> 8) as u8, (bits >> 16) as u8, 40]
}

pub(in crate::host::middle) fn eye(pose: &Pose) -> Vec<u8> {
    let ([right, above, back], [wide, high], [off, up]) = (pose.axes(), LENS.scale, LENS.off);
    let mut bytes = vec![0u8; EYE_BYTES];
    let mut put = |at: usize, value: f64| bytes[at..at + 4].copy_from_slice(&(value as f32).to_le_bytes());
    put(8, -LENS.depth[1]);
    put(12, -1.0 - LENS.depth[0]);
    for n in 0..3 {
        let row = [right[n] / wide, above[n] / high, right[n] * off / wide + above[n] * up / high - back[n]];
        (0..).zip(row).for_each(|(k, value)| put(16 + 4 * (3 * n + k), value));
    }
    put(56, FARTHEST.into());
    put(68, WHOLE[0].into());
    put(72, WHOLE[1].into());
    put(76, 1.0);
    put(80, 1.0);
    bytes
}

struct Seen {
    lit: Vec<u32>,
    mirrored: Vec<u32>,
    notes: Vec<u8>,
    said: Vec<u16>,
    far: Vec<f32>,
    spread: Vec<u16>,
    reach: Vec<f32>,
    written: Vec<Vec<u8>>,
    tally: filled::Counts,
}

pub(in crate::host::middle) fn uploaded(bench: &Bench, bytes: &[u8]) -> ID3D12Resource {
    let (made, at) = bench.upload(bytes.len().next_multiple_of(256) as u64);
    unsafe { at.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
    made
}

pub(in crate::host::middle) fn read_as(texture: &ID3D12Resource, format: DXGI_FORMAT, pass: &Pass, place: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
    };
    unsafe { pass.device.CreateShaderResourceView(texture, Some(&view), place) };
}

pub(in crate::host::middle) fn written_as(texture: &ID3D12Resource, format: DXGI_FORMAT, pass: &Pass, place: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let view = D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D, ..Default::default() };
    unsafe { pass.device.CreateUnorderedAccessView(texture, None::<&ID3D12Resource>, Some(&view), place) };
}

#[derive(Clone, Copy)]
struct Scene {
    card_goes: V,
    hull: bool,
    slats: bool,
    shaded: bool,
    unread: bool,
}

const PLAIN: Scene = Scene { card_goes: GOES, hull: false, slats: false, shaded: false, unread: false };

impl Scene {
    fn cameras<'a>(&self, step: &'a Step) -> [Camera<'a>; 2] {
        [(&step.title, 0.0), (&step.middle, PART)].map(|(pose, on)| {
            let hull = self.hull.then(|| along(pose.at, HULL, 1.0));
            Camera { pose, world: World { hull, slats: self.slats, shaded: self.shaded, ..World::with(self.card_goes, on) } }
        })
    }

    fn goes(&self, part: Part, from: &Pose, to: &Pose, steps: f64) -> V {
        match part {
            Part::Card => self.card_goes.map(|v| steps * v),
            Part::Hull => along(to.at, from.at, -1.0),
            _ => [0.0; 3],
        }
    }
}

fn carried(step: &Step) -> Seen {
    carried_with(step, &PLAIN, Reads::OneByOne)
}

fn carried_with(step: &Step, scene: &Scene, reads: Reads) -> Seen {
    carried_as(step, scene, reads, true)
}

fn read_every_way(name: &str, carried: impl Fn(Reads) -> Seen) -> Seen {
    let one_by_one = carried(Reads::OneByOne);
    for how in [Reads::AtOnce, Reads::SideBySide] {
        let other = carried(how);
        let apart = |(one, other): (&Vec<u8>, &Vec<u8>)| one.iter().zip(other).filter(|(one, other)| one != other).count();
        let apart: Vec<usize> = one_by_one.written.iter().zip(&other.written).map(apart).collect();
        assert_eq!(apart, [0; 9], "{name}, {how:?}: bytes that differ, a picture after the other");
        assert_eq!(one_by_one.tally, other.tally, "{name}, {how:?}");
    }
    one_by_one
}

fn carried_as(step: &Step, scene: &Scene, how: Reads, beside: bool) -> Seen {
    carried_so(step, scene, how, [beside; 2])
}

fn carried_so(step: &Step, scene: &Scene, how: Reads, beside: [bool; 2]) -> Seen {
    carried_from(&LAUNCHES[1], step, scene, how, beside)
}

fn traced_by(launch: &Launch) -> [u32; 2] {
    if launch.traced.is_some_and(|traced| traced.every_point) { WHOLE } else { TRACED }
}

fn noted_by(launch: &Launch) -> bool {
    launch.told() & WITHOUT_A_NOTE == 0
}

fn noted(title: &Camera<'_>, [x, y]: [u32; 2]) -> u16 {
    let met = title.sees(centre([x, y], WHOLE)).filter(|met| inside([x, y]) && met.part.mirrors());
    met.map_or(0, |met| u16::from(met.part.classed()) << 13 | 7 << 10 | 100)
}

fn carried_from(mirrors: &Launch, step: &Step, scene: &Scene, how: Reads, beside: [bool; 2]) -> Seen {
    let traced = traced_by(mirrors);
    let mut bench = Bench::new();
    let of_the_step = uploaded(&bench, &told(&step.sight(), step.share() as f32));
    let pass = Pass::on(PASSES.shape(), |reads| [Reads::OneByOne, how].contains(&reads), &bench.device, of_the_step).expect("the passes");
    let [title, middle] = scene.cameras(step);
    let at = |x, y| centre([x, y], WHOLE);
    let of = |camera: &Camera<'_>, x: u32, y: u32| camera.sees(at(x, y)).filter(|_| inside([x, y]));
    let far = |met: Option<Met>| met.map_or(FARTHEST, |met| if met.part == Part::Card { -met.far as f32 } else { met.far as f32 });

    let light = bench.picture(DXGI_FORMAT_R32_UINT, SIZE, |x, y| of(&title, x, y).map_or(0, |met| rgb9e5(title.world.lit(met))));
    let gloss = bench.picture(DXGI_FORMAT_R32_UINT, SIZE, |x, y| match of(&title, x, y) {
        Some(met) if met.part == Part::Wall => rgb9e5(title.world.lit(met).map(|v| 2.0 * v)),
        _ => 0,
    });
    let depth = bench.picture(DXGI_FORMAT_R16_FLOAT, SIZE, |x, y| half_of(far(of(&title, x, y))));
    let note = bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |x, y| of(&title, x, y).map_or(0, |met| met.part.kind() << 6 | 15));
    let normal = bench.picture(DXGI_FORMAT_R8G8_UNORM, SIZE, |_, _| [0u8; 2]);
    let spread = bench.picture(DXGI_FORMAT_R16_UINT, SIZE.map(|side| side / 2), |x, y| (x & 63 | (y & 31) << 6) as u16);
    let mirror = bench.picture(DXGI_FORMAT_R32_UINT, SIZE, |x, y| if inside([x, y]) { rgb9e5(title.mirrored(at(x, y))) } else { 0 });
    let said = bench.picture(DXGI_FORMAT_R16_UINT, SIZE, |x, y| noted(&title, [x, y]));
    let facing = |camera: &Camera<'_>, x, y| of(camera, x, y).map_or([0; 4], |met| turned_to_bits(met.n));
    let normal_of_the_title = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |x, y| facing(&title, x, y));
    let from_the_eye = hit::measured(&format!("{:016x}", mirrors.program)) == hit::MeasuredFrom::TheEye;
    let hit_of = |x: u32, y: u32| {
        let low = centre([x, y], traced);
        let Some(met) = title.sees(low).filter(|met| met.part.mirrors()) else { return [0u16; 4] };
        let (hit, reach) = title.world.reflected(met, title.way(low));
        let went = hit.map_or([0.0; 3], |hit| scene.goes(hit.part, &step.title, &step.middle, PART));
        let told = match hit {
            _ if !from_the_eye => reach,
            Some(_) => met.far + reach,
            None => met.far + MISSED,
        };
        [told, went[0], went[1], went[2]].map(|v| half_of(v as f32))
    };
    let own_or_a_neighbour_s = |x: u32, y: u32| hit_of(x, y)[0] | ((x ^ y) as u16 & 1) << 15;
    let (hit, how_far) = match mirrors.says_what_goes {
        true => (bench.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, traced, hit_of), DXGI_FORMAT_R16G16B16A16_FLOAT),
        false => (bench.picture(DXGI_FORMAT_R16_FLOAT, traced, own_or_a_neighbour_s), DXGI_FORMAT_R16_FLOAT),
    };
    let reach = bench.picture(DXGI_FORMAT_R16_FLOAT, traced, |x, y| half_of(reach_seen(&title, centre([x, y], traced)) as f32));

    let near_of = |met: Option<Met>| met.map_or(0.0, |met| (LENS.depth[1] / met.far - LENS.depth[0]) as f32);
    let [near_of_the_title, near] =
        [&title, &middle].map(|camera| bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, y| near_of(of(camera, x, y))));
    let classed = |camera: &Camera<'_>, x, y| [0, of(camera, x, y).map_or(0, |met| met.part.classed())];
    let kinds_of_the_title = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, y| classed(&title, x, y));
    let kinds = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, y| classed(&middle, x, y));
    let marks = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, y| [0, of(&middle, x, y).map_or(0, |met| met.part.marked())]);
    let normal_of_the_middle = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |x, y| facing(&middle, x, y));
    let motion = bench.picture(DXGI_FORMAT_R32G32_FLOAT, WHOLE, |x, y| {
        let from = at(x, y);
        let point = middle.sees(from).map_or(along(step.middle.at, middle.way(from), 1e7), |met| {
            along(met.at, scene.goes(met.part, &step.former, &step.middle, 1.0), -1.0)
        });
        let to = place_of(&step.former, point);
        [0, 1].map(|n| (to[n] - from[n]) as f32)
    });

    let kept_words = words(SIZE, traced) + left_aside_words(SIZE);
    let kept = bench.room(4 * kept_words);
    let set_of = |of: Of, reads: &[(&ID3D12Resource, DXGI_FORMAT)], writes: &[(&ID3D12Resource, DXGI_FORMAT)]| {
        let set = pass.next_set(of as u32);
        pass.sees_kept(set, &kept, kept_words);
        reads.iter().zip(0..).for_each(|(&(texture, format), at)| read_as(texture, format, &pass, pass.place(set, at)));
        writes.iter().zip(READS..).for_each(|(&(texture, format), at)| written_as(texture, format, &pass, pass.place(set, at)));
        set
    };
    let writes_of_the_ground = [
        (&light, DXGI_FORMAT_R32_UINT),
        (&gloss, DXGI_FORMAT_R32_UINT),
        (&depth, DXGI_FORMAT_R16_FLOAT),
        (&note, DXGI_FORMAT_R8_UINT),
        (&normal, DXGI_FORMAT_R8G8_UNORM),
        (&spread, DXGI_FORMAT_R16_UINT),
    ];
    let writes_of_the_mirrors = [(&mirror, DXGI_FORMAT_R32_UINT), (&said, DXGI_FORMAT_R16_UINT), (&reach, DXGI_FORMAT_R16_FLOAT)];
    let read = |near, kinds, normal| {
        [
            (near, DXGI_FORMAT_R32_FLOAT),
            (kinds, DXGI_FORMAT_R8G8_UINT),
            (&motion, DXGI_FORMAT_R32G32_FLOAT),
            (normal, DXGI_FORMAT_R8G8B8A8_UNORM),
            (&marks, DXGI_FORMAT_R8G8_UINT),
            (&hit, how_far),
        ]
    };
    let list = &bench.list;
    let written = writes_of_the_ground.iter().chain(&writes_of_the_mirrors);
    let turns = |from, to| written.clone().map(|(texture, _)| transition(texture, from, to)).collect::<Vec<_>>();
    let ordered = || D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }),
        },
        ..Default::default()
    };
    let runs = |of: Of, set: u32, eye: &ID3D12Resource, only: D3D12_PREDICATION_OP| {
        let read = (!scene.unread).then_some(());
        let told = looks(beside) | if of == Of::Mirrors { mirrors.told() | left_unread(Some(&read), || true) } else { 0 };
        if of == Of::Mirrors && !noted_by(mirrors) {
            pass.writes_nothing(set, READS + 1);
        }
        pass.begins(list, set, &[unsafe { eye.GetGPUVirtualAddress() }], [SIZE[0], SIZE[1], traced[0], traced[1], told]);
        for &(part, _) in of.parts(how).iter().filter(|(_, op)| *op == only) {
            pass.runs(list, part, [SIZE[0].div_ceil(GROUP), SIZE[1].div_ceil(GROUP), 1]);
            unsafe { list.ResourceBarrier(&[ordered()]) };
        }
    };
    let eyes = [&step.title, &step.middle].map(|pose| uploaded(&bench, &eye(pose)));
    unsafe { list.ResourceBarrier(&turns(REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)) };
    let set = set_of(Of::Mirrors, &read(&near_of_the_title, &kinds_of_the_title, &normal_of_the_title), &writes_of_the_mirrors);
    runs(Of::Mirrors, set, &eyes[0], IN_THE_TITLE_S);
    let ground = set_of(Of::Ground, &read(&near, &kinds, &normal_of_the_middle)[..5], &writes_of_the_ground);
    runs(Of::Ground, ground, &eyes[1], IN_THE_MIDDLE);
    let set = set_of(Of::Mirrors, &read(&near, &kinds, &normal_of_the_middle), &writes_of_the_mirrors);
    runs(Of::Mirrors, set, &eyes[1], IN_THE_MIDDLE);
    unsafe { list.ResourceBarrier(&turns(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST)) };
    let told = bench.kept_back(&kept, 4 * tally_at(SIZE), 4 * filled::TALLY);

    let pictures = [(&light, 4), (&mirror, 4), (&note, 1), (&said, 2), (&depth, 2), (&spread, 2), (&reach, 2), (&gloss, 4), (&normal, 2)];
    let written = bench.read_bytes(&pictures);
    let [light, mirror, note, said, depth, spread, reach, _, _] = written.clone().try_into().expect("nine pictures");
    let words = |bytes: Vec<u8>| bytes.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().expect("a word"))).collect();
    let halves = |bytes: Vec<u8>| bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>();
    Seen {
        lit: words(light),
        mirrored: words(mirror),
        notes: note,
        said: halves(said),
        far: halves(depth).into_iter().map(half).collect(),
        spread: halves(spread),
        reach: halves(reach).into_iter().map(half).collect(),
        written,
        tally: Bench::said(&told),
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::host::middle) struct Off {
    pub(in crate::host::middle) mean: f64,
    pub(in crate::host::middle) wide: f64,
}

fn lit(camera: &Camera<'_>, _: [f64; 2], met: Met) -> [f32; 3] {
    camera.world.lit(met)
}

fn mirrored(camera: &Camera<'_>, at: [f64; 2], _: Met) -> [f32; 3] {
    camera.mirrored(at)
}

pub(in crate::host::middle) fn off(
    what: &str, step: &Step, part: Part, wanted: impl Fn(&Camera<'_>, [f64; 2], Met) -> [f32; 3], made: &[u32],
) -> [Off; 2] {
    off_with(what, step, &PLAIN, part, wanted, made)
}

fn off_with(
    what: &str, step: &Step, scene: &Scene, part: Part, wanted: impl Fn(&Camera<'_>, [f64; 2], Met) -> [f32; 3], made: &[u32],
) -> [Off; 2] {
    let [title, middle] = scene.cameras(step);
    let (mut all, mut count) = ([Off::default(); 2], 0.0f64);
    for (x, y) in (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y))) {
        let at = centre([x, y], WHOLE);
        let Some(met) = middle.sees(at).filter(|met| met.part == part) else { continue };
        let left = title.sees(at).map_or([0.0; 3], |met| wanted(&title, at, met).map(f64::from));
        let made = unpacked(made[(y * SIZE[0] + x) as usize]);
        let wanted = wanted(&middle, at, met).map(f64::from);
        count += 1.0;
        for (all, seen) in all.iter_mut().zip([left, made]) {
            let far = (0..3).map(|n| (seen[n] - wanted[n]).abs() / wanted[n].max(0.05)).fold(0.0, f64::max);
            all.mean += far;
            all.wide += f64::from(u8::from(far > 0.1));
        }
    }
    let all = all.map(|all| Off { mean: 100.0 * all.mean / count.max(1.0), wide: 100.0 * all.wide / count.max(1.0) });
    println!("== {what}, {part:?}: left in place {:.2?}, carried {:.2?}, over {count} points", all[0], all[1]);
    all
}

pub(in crate::host::middle) fn at_rest() -> Pose {
    Pose { right: 0.12, up: -0.06, at: [0.4, 1.8, 0.0] }
}

pub(in crate::host::middle) fn turning(by: f64) -> impl Fn(Pose) -> Pose {
    move |pose| Pose { right: pose.right + (by * A_STEP).to_radians(), up: pose.up + (0.2 * by * A_STEP).to_radians(), ..pose }
}

fn forward(by: f64) -> impl Fn(Pose) -> Pose {
    move |pose| Pose { at: along(pose.at, pose.axes()[2], -by * A_STEP), ..pose }
}

pub(in crate::host::middle) fn steps() -> [(&'static str, Step); 5] {
    let rest = [at_rest(); 2];
    let driven = |by: f64| [at_rest(), forward(by)(at_rest())];
    [
        ("a turn begins", Step::of(rest, turning(90.0))),
        ("a turn goes on", Step::of([at_rest(), turning(90.0)(at_rest())], turning(90.0))),
        ("a walk", Step::of(driven(2.0), forward(2.0))),
        ("a drive", Step::of(driven(25.0), forward(25.0))),
        ("a drive into a bend", Step::of(driven(25.0), |pose| forward(25.0)(turning(40.0)(pose)))),
    ]
}

#[test]
fn the_light_goes_with_what_it_lights() {
    let still = Step::of([at_rest(); 2], |last| last);
    let seen = carried(&still);
    for part in PARTS_OF_IT {
        let [_, made] = off("nothing but the card moves", &still, part, lit, &seen.lit);
        assert!(made.mean < 0.8 && made.wide < 1.0, "{part:?}: {made:?}");
    }
    for (name, step) in steps() {
        let seen = carried(&step);
        for part in PARTS_OF_IT {
            let [left, made] = off(&format!("the light, {name}"), &step, part, lit, &seen.lit);
            assert!(made.mean < 1.5 && made.wide < 2.0, "{name}, {part:?}: {made:?}");
            assert!(made.mean < left.mean, "{name}, {part:?}: {left:?} {made:?}");
        }
    }
}

#[test]
fn what_a_mirror_shows_goes_on_as_the_mirror_does() {
    let still = Step::of([at_rest(); 2], |last| last);
    let seen = carried(&still);
    for part in [Part::Floor, Part::Card] {
        let [_, made] = off("a mirror, nothing but the card moves", &still, part, mirrored, &seen.mirrored);
        assert!(made.mean < 1.5 && made.wide < 2.0, "{part:?}: {made:?}");
    }
    for (name, step) in steps() {
        let seen = carried(&step);
        for part in [Part::Floor, Part::Card] {
            let [left, made] = off(&format!("a mirror, {name}"), &step, part, mirrored, &seen.mirrored);
            assert!(made.mean < 3.0 && made.wide < 4.0, "{name}, {part:?}: {made:?}");
            assert!(made.mean < left.mean, "{name}, {part:?}: {left:?} {made:?}");
        }
    }
}

fn mirrored_from(launch: &Launch, name: &str, step: &Step, how: &[Reads]) -> Seen {
    let carried = |how| carried_from(launch, step, &PLAIN, how, [true; 2]);
    let seen = if how.len() > 1 { read_every_way(name, carried) } else { carried(how[0]) };
    let title = Camera { pose: &step.title, world: World::on(0.0) };
    if !noted_by(launch) {
        let all = (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| [x, y]));
        assert!(all.zip(&seen.said).all(|(at, &said)| said == noted(&title, at)), "{name}: a note where the title writes none");
    }
    seen
}

#[test]
fn whatever_the_title_makes_its_mirrors_with_they_go_on_as_they_do() {
    const ONE: &[Reads] = &[Reads::OneByOne];
    let still = Step::of([at_rest(); 2], |last| last);
    for (name, step) in [("nothing but the card moves", still)].into_iter().chain(steps()) {
        let known = carried(&step);
        let of_known = [Part::Floor, Part::Card].map(|part| off(&format!("a mirror, {name}"), &step, part, mirrored, &known.mirrored)[1]);
        for launch in &OTHER_MIRRORS {
            let program = launch.program;
            let how = if name == "a drive into a bend" { &prices::WAYS[..] } else { ONE };
            let seen = mirrored_from(launch, name, &step, how);
            assert!(seen.lit == known.lit && seen.notes == known.notes, "{name}, {program:016x}: the light of the ground is another");
            for (part, known) in [Part::Floor, Part::Card].into_iter().zip(of_known) {
                let [_, made] = off(&format!("a mirror, {name}, {program:016x}"), &step, part, mirrored, &seen.mirrored);
                assert!(made.mean < 3.0 && made.wide < 4.0, "{name}, {program:016x}, {part:?}: {made:?}");
                assert!(made.mean < 1.1 * known.mean + 0.1, "{name}, {program:016x}, {part:?}: {made:?}, and {known:?} for the one known");
            }
        }
    }
}

#[test]
fn what_a_round_mirror_that_rides_along_shows_goes_by_smoothly() {
    let scene = Scene { hull: true, ..PLAIN };
    let all = steps().map(|(name, step)| {
        let seen = read_every_way(name, |how| carried_with(&step, &scene, how));
        (name, off_with(&format!("a round mirror, {name}"), &step, &scene, Part::Hull, mirrored, &seen.mirrored))
    });
    for (name, [left, made]) in all {
        assert!(made.mean < 4.0 && made.wide < 10.0, "{name}: {left:?} {made:?}");
    }
}

#[test]
fn what_comes_nearer_keeps_its_own_light() {
    let still = Step::of([at_rest(); 2], |last| last);
    let comes = Scene { card_goes: COMES, ..PLAIN };
    let seen = read_every_way("what comes nearer", |how| carried_with(&still, &comes, how));
    let [_, light] = off_with("the light of what comes nearer", &still, &comes, Part::Card, lit, &seen.lit);
    let [_, mirror] = off_with("a mirror that comes nearer", &still, &comes, Part::Card, mirrored, &seen.mirrored);
    assert!(light.mean < 5.0 && light.wide < 10.0, "{light:?}");
    assert!(mirror.mean < 5.0 && mirror.wide < 10.0, "{mirror:?}");
}

fn as_it_is_given(traced: [u32; 2], reaches: &[f64], on: &[Option<Part>]) -> Vec<f64> {
    let [wide, high] = traced.map(|side| side as i32);
    let around = |x: i32, y: i32| {
        let places = (-1..=1).flat_map(|down| (-1..=1).map(move |right| (right, down)));
        let inside = places.filter(move |(right, down)| (0..wide).contains(&(x + right)) && (0..high).contains(&(y + down)));
        let of = move |(right, down): (i32, i32)| (((y + down) * wide + x + right) as usize, f64::from(4 >> (right.abs() + down.abs())));
        inside.map(of).filter(move |&(n, _)| on[n] == on[(y * wide + x) as usize]).map(|(n, weight)| (reaches[n], weight))
    };
    let given = |(x, y): (i32, i32)| {
        let met = around(x, y).filter(|&(reach, _)| reach > 0.0 && reach < NOTHING_MET);
        let (sum, weight) = met.fold((0.0, 0.0), |(sum, all), (reach, weight)| (sum + weight * reach, all + weight));
        let nothing = around(x, y).any(|(reach, _)| reach >= NOTHING_MET);
        match reaches[(y * wide + x) as usize] {
            own if own >= NOTHING_MET => NOTHING_MET,
            _ if weight > 0.0 => sum / weight,
            _ => f64::from(u8::from(nothing)) * NOTHING_MET,
        }
    };
    (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))).map(given).collect()
}

fn reaches_off(name: &str, step: &Step, traced: [u32; 2], made: &[f32]) -> [Off; 2] {
    let title = Camera { pose: &step.title, world: World::on(0.0) };
    let middle = Camera { pose: &step.middle, world: World::on(PART) };
    let places = || (0..traced[1]).flat_map(move |y| (0..traced[0]).map(move |x| centre([x, y], traced)));
    let of = |camera: &Camera<'_>| places().map(|at| reach_seen(camera, at)).collect::<Vec<_>>();
    let (wanted, left, made) = (of(&middle), of(&title), made.iter().map(|&reach| f64::from(reach)).collect::<Vec<_>>());
    let on_a_mirror = |n: &usize| wanted[*n] > 0.0;
    let count = (0..wanted.len()).filter(on_a_mirror).count() as f64;
    let apart = |wanted: &[f64], seen: &[f64]| {
        let far = |n: usize| ((seen[n] - wanted[n]).abs() / wanted[n]).min(1.0);
        let all = (0..wanted.len()).filter(on_a_mirror).map(far);
        let (mean, wide) = all.fold((0.0, 0.0), |(mean, wide), far| (mean + far, wide + f64::from(u8::from(far > 0.1))));
        Off { mean: 100.0 * mean / count, wide: 100.0 * wide / count }
    };
    println!(
        "== how far what a mirror shows is, {name}, point by point: left in place {:.2?}, moved {:.2?}, over {count} points, none at {}",
        apart(&wanted, &left),
        apart(&wanted, &made),
        (0..wanted.len()).filter(on_a_mirror).filter(|&n| made[n] == 0.0).count(),
    );
    let on = places().map(|at| middle.sees(at).map(|met| met.part)).collect::<Vec<_>>();
    let given = as_it_is_given(traced, &wanted, &on);
    let all = [left, made].map(|seen| apart(&given, &as_it_is_given(traced, &seen, &on)));
    println!("== the same, as it is given: left in place {:.2?}, moved {:.2?}", all[0], all[1]);
    all
}

#[test]
fn how_far_what_a_mirror_shows_is_goes_with_what_it_shows() {
    let still = Step::of([at_rest(); 2], |last| last);
    for launch in [&LAUNCHES[1], &OTHER_MIRRORS[0], &OTHER_MIRRORS[2]] {
        let (program, traced) = (launch.program, traced_by(launch));
        let off = |name: &str, step: &Step| {
            let made = carried_from(launch, step, &PLAIN, Reads::OneByOne, [true; 2]).reach;
            reaches_off(&format!("{name}, {program:016x}"), step, traced, &made)
        };
        let [_, stays] = off("nothing but the card moves", &still);
        assert!(stays.mean < 1.0 && stays.wide < 2.0, "{program:016x}: {stays:?}");
        for (name, step) in steps() {
            let [left, made] = off(name, &step);
            assert!(made.mean < 4.0 && made.wide < 7.0, "{name}, {program:016x}: {made:?}");
            assert!(made.wide < 2.0f64.max(0.5 * left.wide), "{name}, {program:016x}: {left:?} {made:?}");
        }
    }
}

#[test]
fn how_far_a_mirror_reaches_alone_is_left_out_where_nothing_reads_it() {
    const HOW_FAR: usize = 6;
    let unread = Scene { unread: true, ..PLAIN };
    let still = Step::of([at_rest(); 2], |last| last);
    let steps = || [("nothing but the card moves", still)].into_iter().chain(steps());
    for launch in [&LAUNCHES[1], &OTHER_MIRRORS[0], &OTHER_MIRRORS[2]] {
        let given: Vec<f32> = {
            let title = Camera { pose: &still.title, world: World::on(0.0) };
            let traced = traced_by(launch);
            let at = (0..traced[1]).flat_map(|y| (0..traced[0]).map(move |x| centre([x, y], traced)));
            at.map(|at| half(half_of(reach_seen(&title, at) as f32))).collect()
        };
        for (name, step) in steps().filter(|(name, _)| ["nothing but the card moves", "a drive into a bend"].contains(name)) {
            for how in prices::WAYS {
                let [all, less] = [&PLAIN, &unread].map(|scene| carried_from(launch, &step, scene, how, [true; 2]));
                let said = format!("{name}, {:016x}, {how:?}", launch.program);
                assert!(all.written[HOW_FAR] != less.written[HOW_FAR], "{said}: worked out all the same");
                let apart: Vec<usize> = (0..all.written.len()).filter(|&n| all.written[n] != less.written[n]).collect();
                assert_eq!(apart, [HOW_FAR], "{said}: another picture changes");
                assert_eq!(all.tally, less.tally, "{said}");
                assert!(name != "nothing but the card moves" || less.reach == given, "{said}: written where nothing reads it");
            }
        }
    }
}

#[test]
fn only_a_mirror_nothing_reads_the_reach_of_is_told_so() {
    let asked = || -> bool { panic!("nothing to ask for") };
    assert_eq!(left_unread::<()>(None, asked), 0, "it is no mirror");
    assert_eq!(left_unread(Some(&Some(())), asked), 0, "it is read");
    assert_eq!([true, false].map(|on| left_unread::<()>(Some(&None), || on)), [HOW_FAR_UNREAD, 0]);
    let others = LAUNCHES.iter().chain(&OTHER_MIRRORS).fold(looks([true; 2]), |all, launch| all | launch.told());
    assert_eq!(others & HOW_FAR_UNREAD, 0, "a bit of its own");
}

#[test]
fn where_nothing_moves_all_stays_as_the_title_left_it() {
    let step = Step::of([at_rest(); 2], |last| last);
    let (seen, title) = (carried(&step), Camera { pose: &step.title, world: World::on(0.0) });
    let middle = World::on(PART);
    let mut apart = [0u32; 6];
    for (x, y) in (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y))) {
        let (n, at) = ((y * SIZE[0] + x) as usize, centre([x, y], WHOLE));
        let met = title.sees(at).filter(|_| inside([x, y]));
        let stays = |met: Option<Met>| met.is_none_or(|met| met.part != Part::Card);
        if !stays(met) || !stays(middle.met(step.title.at, title.way(at))) {
            continue;
        }
        let floor = met.is_some_and(|met| met.part == Part::Floor);
        let shown = title.mirrored(at);
        let far = met.filter(|_| inside([x, y])).map_or(FARTHEST, |met| met.far as f32);
        let near = |made: f64, wanted: f64, by: f64| (made - wanted).abs() <= by * wanted.abs();
        let wanted = [
            met.map_or(0, |met| rgb9e5(title.world.lit(met))) == seen.lit[n],
            near(seen.far[n].into(), far.into(), 2e-3),
            met.map_or(0, |met| met.part.kind() << 6 | 15) == seen.notes[n],
            (x | y) & 1 == 1 || !inside([x, y]) || seen.spread[n_of_half(x, y)] == (x >> 1 & 63 | (y >> 1 & 31) << 6) as u16,
            !floor || (0..3).all(|k| near(unpacked(seen.mirrored[n])[k], shown[k].into(), 0.03)),
            !floor || seen.said[n] == 1 << 13 | 7 << 10 | 100,
        ];
        apart.iter_mut().zip(wanted).for_each(|(apart, alike)| *apart += u32::from(!alike));
    }
    println!("== not as the title left them, of {} points: {apart:?}", SIZE[0] * SIZE[1]);
    let least = SIZE[0] * SIZE[1] / 200;
    assert!(apart.iter().all(|&apart| apart < least), "{apart:?}");
    assert_eq!([apart[1], apart[2]], [0; 2]);
}

#[test]
fn however_it_is_read_the_light_is_the_same() {
    let still = Step::of([at_rest(); 2], |last| last);
    let mut uncovered = 0;
    for (name, step) in [("nothing but the card moves", still)].into_iter().chain(steps()) {
        let seen = read_every_way(name, |how| carried_with(&step, &PLAIN, how));
        uncovered += seen.notes.iter().filter(|&note| note & 15 == 1).count();
    }
    assert!(uncovered > 100, "what had to be looked for around: {uncovered} points");
}

#[test]
fn however_it_is_read_the_same_passes_run() {
    for of in [Of::Ground, Of::Mirrors] {
        let [one_by_one, at_once, side_by_side] = [Reads::OneByOne, Reads::AtOnce, Reads::SideBySide].map(|how| of.parts(how));
        let (last, before) = side_by_side.split_last().expect("its passes");
        assert!(PASSES.shape().both_alike(one_by_one, at_once), "{of:?}");
        assert!(PASSES.shape().both_alike(one_by_one, before), "{of:?}");
        assert!(PASSES.shape().all_read(side_by_side, Reads::SideBySide), "{of:?}");
        assert!(PASSES.shape().both_alike(&one_by_one[one_by_one.len() - 1..], &[*last]), "{of:?}: the points left aside come last");
    }
}

fn n_of_half(x: u32, y: u32) -> usize {
    ((y >> 1) * (SIZE[0] / 2) + (x >> 1)) as usize
}

#[test]
fn the_title_s_camera_is_told_in_the_axes_of_the_world() {
    for (name, step) in steps() {
        let sight = step.sight();
        let [seen, gaze] = through(&sight);
        let to_title = over_pixels(&sight.lens, [1; 2], &sight.to_title, sight.lens.scale);
        let line = |row: [f64; 4], at: [f64; 4]| (0..4).map(|n| row[n] * at[n]).sum::<f64>();
        for (x, y) in (0..9).flat_map(|y| (0..16).map(move |x| (x, y))) {
            let at = centre([x, y], [16, 9]);
            for far in [0.6, 4.0, 60.0, 4_000.0] {
                let way = Camera { pose: &step.middle, world: World::on(PART) }.way(at);
                let spot = way.map(|v| far * v);
                let wanted = place_of(&step.title, along(step.middle.at, way, far));
                let from = [spot[0], spot[1], spot[2], 1.0];
                let deep = line(seen[2], from);
                let there = [line(seen[0], from) / deep, line(seen[1], from) / deep];
                let near = LENS.depth[1] / far - LENS.depth[0];
                let from = [at[0], at[1], 1.0, near];
                let deeper = line(to_title[2], from);
                let through_pixels = [0, 1].map(|n| at[n] + (line(to_title[n], from) - at[n] * deeper) / (1.0 + deeper));
                for made in [there, through_pixels] {
                    assert!((0..2).all(|n| (made[n] - wanted[n]).abs() < 1e-5), "{name}, {at:?}, {far} m: {made:?} for {wanted:?}");
                }
            }
            let title = Camera { pose: &step.title, world: World::on(0.0) };
            let ray = gaze.map(|row| line(row, [at[0], at[1], 1.0, 0.0]));
            assert!((0..3).all(|n| (ray[n] - title.way(at)[n]).abs() < 1e-9), "{name}: {ray:?}");
        }
        let gone = along(step.middle.at, step.title.at, -1.0);
        assert!((0..3).all(|n| (gaze[n][3] - gone[n]).abs() < 1e-9), "{name}");
        assert_eq!(told(&sight, 0.5).len(), 4 * WORDS);
    }
}

#[test]
fn the_light_is_carried_over_only_once_all_of_it_is_there() {
    let (one, other) = ((0x1000, [1712, 960]), (0x2000, [1712, 960]));
    let of = |launch, onto| Recorded::<2>::one(launch, Some(onto));
    let (ground, mirrors) = (of(0, one), of(1, one));
    let whole = |all: &[Recorded<2>]| all.iter().fold(Recorded::default(), |sum, one| sum.with(*one)).whole();
    assert!(whole(&[ground, mirrors]) && whole(&[mirrors, Recorded::default(), ground]));
    for not in [&[][..], &[ground], &[mirrors], &[ground, mirrors, mirrors], &[ground, ground, mirrors]] {
        assert!(!whole(not), "{not:?}");
    }
    assert!(!whole(&[ground, of(1, other)]), "kept in two places");
    assert!(!whole(&[ground, of(1, (one.0, [1920, 1080]))]), "of two sizes");
    let kept = |side_by_side, moved| Written { at: one.0, side_by_side, moved };
    for side_by_side in [false, true] {
        let as_before = kept(side_by_side, false);
        assert!(whole(&[ground.kept_as(as_before), mirrors.kept_as(as_before)]));
        assert!(!whole(&[ground.kept_as(as_before), mirrors.kept_as(kept(!side_by_side, false))]), "written one way and the other");
        assert!(!whole(&[ground.kept_as(as_before), mirrors.kept_as(kept(side_by_side, true))]), "the image before wrote it the other way");
    }
}

#[test]
fn only_textures_as_wide_as_what_is_written_are_followed() {
    let [ground, mirrors] = &LAUNCHES;
    let (whole, half) = ([1712, 960], [856, 480]);
    let six = [whole, whole, whole, whole, whole, half];
    assert_eq!(ground.written(&[whole; 5], &six), Some(whole));
    assert_eq!(mirrors.written(&[whole, whole, whole, whole, whole, half], &[whole; 2]), Some(whole));
    assert_eq!(ground.written(&[whole, whole, half, whole, whole], &six), Some(whole), "vectors of any size");
    assert_eq!(ground.written(&[half; 5], &six), None);
    assert_eq!(ground.written(&[whole; 5], &[whole, half, whole, whole, whole, half]), None);
    assert_eq!(mirrors.written(&[whole; 6], &[[0, 0]; 2]), None);
    for launch in for_test::launches() {
        let last = if launch.of == Of::Ground { READS - 1 } else { READS };
        assert!(launch.places.reads.len() as u32 == last && launch.places.writes.len() as u32 <= WRITES);
    }
    for other in &OTHER_MIRRORS {
        assert_eq!(other.written(&[whole; 6], &vec![whole; other.places.writes.len()]), Some(whole));
        assert_eq!(other.written(&[whole, whole, whole, half, whole, whole], &[whole]), None);
    }
}

#[test]
fn every_launch_that_ends_what_the_ground_mirrors_is_followed() {
    let named = |program: u64| format!("{program:016x}");
    for launch in for_test::launches() {
        let known = LAUNCHES.iter().any(|one| one.program == launch.program);
        let found = [false, true].map(|every| followed(launch.program, || every).map(|found| found.program));
        assert_eq!(found, [known.then_some(launch.program), Some(launch.program)]);
        let hit = (launch.of == Of::Mirrors).then(|| launch.places.reads[READS as usize - 1]);
        assert_eq!(hit::view(&named(launch.program)), hit, "{:016x}: how far its rays went is somewhere else", launch.program);
    }
    assert_eq!(hit::for_test::resolves_of_the_ground().len(), for_test::launches().count() - 1);
    assert_eq!(LAUNCHES.each_ref().map(Launch::told), [0; 2]);
    let told = [ONLY_HOW_FAR, ONLY_HOW_FAR | WITHOUT_A_NOTE];
    let eye = told.map(|told| told | FROM_THE_EYE);
    assert_eq!(OTHER_MIRRORS.each_ref().map(Launch::told), [told[0], told[1], eye[0], eye[0], eye[1]]);
    for launch in for_test::launches() {
        let measured = hit::measured(&named(launch.program));
        assert_eq!(launch.told() & FROM_THE_EYE != 0, measured == hit::MeasuredFrom::TheEye, "{:016x}", launch.program);
    }
    assert!(followed(0x0123_4567_89ab_cdef, || true).is_none());
}
