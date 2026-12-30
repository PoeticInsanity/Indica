// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::*;
use crate::host::middle::carried::{Pass, told};
use crate::host::middle::light::tests::{
    Camera, GOES, Met, Off, Part as Surface, REST, SIZE, WHOLE, World, along, at_rest, centre, eye, off, place_of, read_as, steps,
    turned_to_bits, unpacked, uploaded, written_as,
};
use crate::host::transition;
use crate::presentation::upscale::middle_motion::tests::{LENS, PART, Step, dot, half_of};
use crate::presentation::upscale::rr::bench::Bench;
use crate::raytracing::absent::rgb9e5;
use crate::submission::draw::Execution;
use crate::submission::indirect::{GROUPS_PER_PART, PART_STRIDE};

const HALF: [u32; 2] = [SIZE[0] / 2, SIZE[1] / 2];
const TILE: u32 = 16;
const NUMBER: u32 = 7;
const AS_IT_IS: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NEVER: [f32; 4] = [0.0, 1.0, 1.0, 0.0];

#[derive(Clone, Copy)]
struct Scene {
    of: Of,
    dark: Option<Surface>,
    fades: [f32; 4],
}

impl Scene {
    fn of(of: Of) -> Scene {
        Scene { of, dark: None, fades: NEVER }
    }

    fn has(&self, met: &Met) -> bool {
        (met.part == Surface::Floor) == (self.of == Of::Water)
    }

    fn shows(&self, met: &Met) -> bool {
        let [slope, from, by, least] = self.fades;
        self.has(met) && (slope * met.far as f32 + from).clamp(0.0, 1.0) * by + least != 0.0
    }

    fn sees(&self, camera: &Camera<'_>, x: u32, y: u32) -> Option<Met> {
        let inside = x < WHOLE[0] && y < WHOLE[1];
        inside.then(|| camera.sees(centre([x, y], WHOLE))).flatten().filter(|met| self.has(met))
    }

    fn mirrors(&self, camera: &Camera<'_>, at: [f64; 2], met: Met) -> [f32; 3] {
        let hit = camera.world.reflected(met, camera.way(at)).0;
        let dark = !self.shows(&met) || hit.is_some_and(|hit| Some(hit.part) == self.dark);
        if dark { [0.0; 3] } else { camera.world.looks(hit) }
    }

    fn at_best(&self, step: &Step) -> Vec<u32> {
        let title = Camera { pose: &step.title, world: World::on(0.0) };
        let middle = Camera { pose: &step.middle, world: World::on(PART) };
        let all = || (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y)));
        let shown = |(x, y)| self.sees(&title, x, y).map(|met| self.mirrors(&title, centre([x, y], WHOLE), met));
        let shown: Vec<Option<[f32; 3]>> = all().map(shown).collect();
        let made = |x: u32, y: u32| {
            let (met, way) = (self.sees(&middle, x, y)?, middle.way(centre([x, y], WHOLE)));
            let reach = middle.world.reflected(met, way).1;
            let there = place_of(&step.title, along(met.at, way, reach / dot(way, way).sqrt()));
            let [across, down] = [0, 1].map(|n| there[n] * f64::from(WHOLE[n]) - 0.5);
            let (mut sum, mut weight) = ([0.0; 3], 0.0);
            for [right, under] in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
                let [px, py] = [across.floor() + right, down.floor() + under];
                if px < 0.0 || py < 0.0 || px >= WHOLE[0].into() || py >= WHOLE[1].into() {
                    continue;
                }
                let Some(colour) = shown[(py as u32 * WHOLE[0] + px as u32) as usize] else { continue };
                let share = (1.0 - (across - px).abs()) * (1.0 - (down - py).abs());
                (0..3).for_each(|n| sum[n] += share * f64::from(colour[n]));
                weight += share;
            }
            (weight > 0.01).then(|| rgb9e5(sum.map(|v| (v / weight) as f32)))
        };
        let mut all_made = vec![0; (SIZE[0] * SIZE[1]) as usize];
        all().for_each(|(x, y)| all_made[(y * SIZE[0] + x) as usize] = made(x, y).unwrap_or(0));
        all_made
    }

    fn tiles(&self, camera: &Camera<'_>) -> Vec<u32> {
        let has = |x: u32, y: u32| (0..TILE * TILE).any(|n| self.sees(camera, x + n % TILE, y + n / TILE).is_some());
        let all = (0..SIZE[1].div_ceil(TILE)).flat_map(|y| (0..SIZE[0].div_ceil(TILE)).map(move |x| [x * TILE, y * TILE]));
        let unit = if self.of == Of::Water { 2 } else { 1 };
        all.filter(|&[x, y]| has(x, y)).map(|[x, y]| x / unit | (y / unit) << 16).collect()
    }

    fn off(&self, what: &str, step: &Step, surface: Surface, made: &[u32]) -> [Off; 2] {
        off(&format!("{:?}, {what}", self.of), step, surface, |camera, at, met| self.mirrors(camera, at, met), made)
    }
}

fn near(far: f64) -> f32 {
    (LENS.depth[1] / far - LENS.depth[0]) as f32
}

fn told_at(place: usize, words: [f32; 4]) -> Vec<u8> {
    let mut bytes = vec![0; place];
    bytes.extend(words.into_iter().flat_map(f32::to_le_bytes));
    bytes
}

fn ordered() -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }),
        },
        ..Default::default()
    }
}

fn words_of(bytes: &[u8]) -> Vec<u32> {
    bytes.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().expect("a word"))).collect()
}

fn bytes_of(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn carried(scene: &Scene, step: &Step) -> Vec<u32> {
    let mut bench = Bench::new();
    let of_the_step = uploaded(&bench, &told(&step.sight(), step.share() as f32));
    let pass = Pass::on(PASSES.shape(), |_| true, &bench.device, of_the_step).expect("the passes");
    let cameras = [(&step.title, 0.0), (&step.middle, PART)].map(|(pose, steps)| Camera { pose, world: World::on(steps) });
    let [title, middle] = &cameras;
    let at = |x, y| centre([x, y], WHOLE);

    let colour = bench.picture(DXGI_FORMAT_R32_UINT, SIZE, |x, y| {
        scene.sees(title, x, y).map_or(0, |met| rgb9e5(scene.mirrors(title, at(x, y), met)))
    });
    let depths = cameras.each_ref().map(|camera| {
        bench.picture(DXGI_FORMAT_R32G32_FLOAT, SIZE, |x, y| {
            let near = scene.sees(camera, x, y).map_or(0.0, |met| near(met.far));
            if scene.of == Of::Water { [near, 0.5] } else { [0.5, near] }
        })
    });
    let reached = bench.picture(DXGI_FORMAT_R16G16_FLOAT, HALF, |x, y| {
        let [x, y] = [2 * x, 2 * y];
        let hit = scene.sees(title, x, y).and_then(|met| {
            let (hit, reach) = title.world.reflected(met, title.way(at(x, y)));
            hit.map(|_| reach as f32)
        });
        [half_of(hit.unwrap_or(-1.0)), 0]
    });
    let rays = bench.picture(DXGI_FORMAT_R32_UINT, HALF, |x, y| if scene.sees(title, 2 * x, 2 * y).is_some() { 1 } else { u32::MAX });
    let up = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |_, _| turned_to_bits([0.0, 1.0, 0.0]));
    let behind = |x: u32, y: u32| {
        let from = at(x, y);
        let (point, far) = match middle.sees(from) {
            Some(met) if met.part == Surface::Card => (along(met.at, GOES, -1.0), met.far),
            Some(met) if met.part == Surface::Side => (along(step.middle.at, middle.way(from), 2.0 * met.far), 2.0 * met.far),
            Some(met) => (met.at, met.far),
            None => (along(step.middle.at, middle.way(from), 1e7), 1e7),
        };
        (place_of(&step.former, point), far)
    };
    let motion = bench.picture(DXGI_FORMAT_R32G32_FLOAT, WHOLE, |x, y| {
        let (to, from) = (behind(x, y).0, at(x, y));
        [0, 1].map(|n| (to[n] - from[n]) as f32)
    });
    let drawn = bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, y| if x < WHOLE[0] && y < WHOLE[1] { near(behind(x, y).1) } else { 0.0 });

    let kept_words = words(SIZE);
    let kept = bench.room(4 * kept_words);
    let split = uploaded(&bench, &told_at(0x520, AS_IT_IS));
    let fades = uploaded(&bench, &told_at(0x750, scene.fades));
    let seen = cameras.each_ref().map(|camera| {
        let tiles = scene.tiles(camera);
        assert!(!tiles.is_empty(), "nothing to carry over");
        (uploaded(&bench, &eye(camera.pose)), uploaded(&bench, &bytes_of(&tiles)), tiles.len() as u32)
    });
    let of_the_rays = [(&reached, DXGI_FORMAT_R16G16_FLOAT), (&rays, DXGI_FORMAT_R32_UINT)];
    let reads = |n: usize| {
        let mut reads = vec![(&depths[n], DXGI_FORMAT_R32G32_FLOAT)];
        reads.extend(of_the_rays);
        match scene.of {
            Of::Water => reads.push((&up, DXGI_FORMAT_R8G8B8A8_UNORM)),
            Of::Glass => reads.extend([(&motion, DXGI_FORMAT_R32G32_FLOAT), (&drawn, DXGI_FORMAT_R32_FLOAT)]),
        }
        reads
    };
    let list = &bench.list;
    unsafe { list.ResourceBarrier(&[transition(&colour, REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]) };
    for (n, ((eye, tiles, count), &(part, _))) in seen.iter().zip(scene.of.parts()).enumerate() {
        let set = pass.next_set(scene.of as u32);
        pass.sees_kept(set, &kept, kept_words);
        reads(n).into_iter().zip(0..).for_each(|((texture, format), at)| read_as(texture, format, &pass, pass.place(set, at)));
        written_as(&colour, DXGI_FORMAT_R32_UINT, &pass, pass.place(set, READS));
        let through = match scene.of {
            Of::Water => [eye, tiles, eye, eye],
            Of::Glass => [eye, tiles, &split, &fades],
        };
        pass.begins(list, set, &through.map(|buffer| unsafe { buffer.GetGPUVirtualAddress() }), [SIZE[0], SIZE[1], 0, NUMBER, 0]);
        pass.runs(list, part, [if scene.of == Of::Water { *count } else { 4 * count }, 1, 1]);
        unsafe { list.ResourceBarrier(&[ordered()]) };
    }
    unsafe { list.ResourceBarrier(&[transition(&colour, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST)]) };
    words_of(&bench.read_bytes(&[(&colour, 4)])[0])
}

const EACH: [(Of, &[Surface]); 2] = [(Of::Water, &[Surface::Floor]), (Of::Glass, &[Surface::Wall, Surface::Side, Surface::Card])];

#[test]
fn what_the_water_and_the_panes_mirror_goes_on_as_they_do() {
    let mut worse = Vec::new();
    for (of, surfaces) in EACH {
        let scene = Scene::of(of);
        for (name, step) in steps() {
            let (seen, at_best) = (carried(&scene, &step), scene.at_best(&step));
            for &surface in surfaces {
                let [left, made] = scene.off(name, &step, surface, &seen);
                let [_, best] = scene.off(&format!("{name}, at best"), &step, surface, &at_best);
                let as_good = made.mean < best.mean.max(2.0) + 1.0 && made.wide < best.wide.max(3.0) + 1.0;
                if !as_good || made.mean > left.mean.max(1.5) {
                    worse.push(format!("{of:?}, {name}, {surface:?}: left {left:.2?}, at best {best:.2?}, made {made:.2?}"));
                }
            }
        }
    }
    assert!(worse.is_empty(), "{worse:#?}");
}

#[test]
fn where_nothing_moves_the_water_and_the_panes_stay_as_the_title_left_them() {
    let step = Step::of([at_rest(); 2], |last| last);
    let title = Camera { pose: &step.title, world: World::on(0.0) };
    for (of, _) in EACH {
        let scene = Scene::of(of);
        let seen = carried(&scene, &step);
        let (mut apart, mut lit) = (0, 0);
        for (x, y) in (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y))) {
            let (made, at) = (seen[(y * SIZE[0] + x) as usize], centre([x, y], WHOLE));
            let Some(met) = scene.sees(&title, x, y) else {
                let card = [World::on(0.0), World::on(PART)].map(|world| Camera { pose: &step.title, world }.sees(at));
                let passes = card.iter().flatten().any(|met| met.part == Surface::Card);
                assert!(made == 0 || passes, "{of:?}: something is mirrored where there is nothing, at {x} {y}");
                continue;
            };
            if met.part == Surface::Card || title.world.reflected(met, title.way(at)).0.is_some_and(|hit| hit.part == Surface::Card) {
                continue;
            }
            lit += 1;
            let wanted = scene.mirrors(&title, at, met).map(f64::from);
            let made = unpacked(made);
            apart += u32::from((0..3).any(|n| (made[n] - wanted[n]).abs() > 0.03 * wanted[n]));
        }
        println!("== {of:?}: {apart} of {lit} points are not as the title left them");
        assert!(lit > 5_000 && apart < lit / 200, "{of:?}: {apart} of {lit}");
    }
}

#[test]
fn what_is_black_in_the_title_s_image_stays_black() {
    let (name, step) = steps()[0];
    let title = Camera { pose: &step.title, world: World::on(0.0) };
    for (of, surface, dark) in [(Of::Water, Surface::Floor, Surface::Side), (Of::Glass, Surface::Wall, Surface::Floor)] {
        let scene = Scene { dark: Some(dark), ..Scene::of(of) };
        let black = |x: u32, y: u32| {
            let met = scene.sees(&title, x, y).filter(|met| met.part == surface);
            met.is_some_and(|met| scene.mirrors(&title, centre([x, y], WHOLE), met) == [0.0; 3])
        };
        let black = (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y))).filter(|&(x, y)| black(x, y)).count();
        assert!(black > 500, "{of:?}: only {black} black points");
        let [_, made] = scene.off(&format!("{name}, {dark:?} black"), &step, surface, &carried(&scene, &step));
        assert!(made.wide < 4.0, "{of:?}: {made:?}");
    }
}

#[test]
fn a_pane_the_title_does_not_show_mirrors_nothing() {
    let step = Step::of([at_rest(); 2], |last| last);
    let scene = Scene { fades: [-1.0, 12.0, 1.0, 0.0], ..Scene::of(Of::Glass) };
    let seen = carried(&scene, &step);
    let middle = Camera { pose: &step.middle, world: World::on(PART) };
    let mut counts = [0; 2];
    for (x, y) in (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y))) {
        let Some(met) = scene.sees(&middle, x, y) else { continue };
        let made = seen[(y * SIZE[0] + x) as usize];
        if met.far > 12.1 {
            assert_eq!(made, 0, "{x} {y}, {:.1} m away", met.far);
            counts[0] += 1;
        } else if met.far < 11.5 {
            assert_ne!(made, 0, "{x} {y}, {:.1} m away", met.far);
            counts[1] += 1;
        }
    }
    assert!(counts.iter().all(|&count| count > 500), "{counts:?}");
}

#[test]
fn the_groups_are_those_of_the_title_s_launch_part_after_part() {
    let groups = [3, 5, 0, 2];
    runs_the_groups_of(&groups, Execution::in_parts(0, groups.len() as u32));
}

#[test]
fn the_groups_are_those_of_the_title_s_launch_sent_whole() {
    runs_the_groups_of(&[13], Execution::once(0));
}

fn runs_the_groups_of(groups: &[u32], run: Execution) {
    let mut bench = Bench::new();
    let step = Step::of([at_rest(); 2], |last| last);
    let of_the_step = uploaded(&bench, &told(&step.sight(), step.share() as f32));
    let pass = Pass::on(PASSES.shape(), |_| true, &bench.device, of_the_step).expect("the passes");
    let colour = bench.picture(DXGI_FORMAT_R32_UINT, SIZE, |_, _| NUMBER);
    let nothing = bench.picture(DXGI_FORMAT_R32G32_FLOAT, SIZE, |_, _| [0.0f32; 2]);

    let numbers = || (0..).zip(groups).flat_map(|(part, &count)| (0..count).map(move |group| part * GROUPS_PER_PART + group));
    let mut tiles = vec![u32::MAX; numbers().max().expect("a group") as usize / 4 + 1];
    let mut used: Vec<u32> = numbers().map(|number| number / 4).collect();
    used.dedup();
    used.iter().zip(0..).for_each(|(&tile, across)| tiles[tile as usize] = across * TILE);
    let corner = |number: u32| [tiles[number as usize / 4] + 8 * (number & 1), 8 * (number >> 1 & 1)];
    let gone: Vec<[u32; 2]> = numbers().map(corner).collect();

    let argument = D3D12_INDIRECT_ARGUMENT_DESC { Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH, ..Default::default() };
    let desc = D3D12_COMMAND_SIGNATURE_DESC { ByteStride: PART_STRIDE as u32, NumArgumentDescs: 1, pArgumentDescs: &argument, NodeMask: 0 };
    let mut signature: Option<ID3D12CommandSignature> = None;
    unsafe { bench.device.CreateCommandSignature(&desc, None::<&ID3D12RootSignature>, &mut signature) }.expect("a signature");
    let signature: &'static ID3D12CommandSignature = Box::leak(Box::new(signature.expect("a signature")));
    let sizes = uploaded(&bench, &bytes_of(&groups.iter().flat_map(|&count| [count, 1, 1]).collect::<Vec<u32>>()));
    let told = Launched { signature, run, sizes: &sizes }.told();

    let kept_words = words(SIZE);
    let kept = bench.room(4 * kept_words);
    let through = [eye(&step.middle), bytes_of(&tiles), told_at(0x520, AS_IT_IS), told_at(0x750, NEVER)];
    let buffers = through.map(|bytes| uploaded(&bench, &bytes));
    let list = &bench.list;
    let set = pass.next_set(Of::Glass as u32);
    pass.sees_kept(set, &kept, kept_words);
    read_as(&nothing, DXGI_FORMAT_R32G32_FLOAT, &pass, pass.place(set, 0));
    written_as(&colour, DXGI_FORMAT_R32_UINT, &pass, pass.place(set, READS));
    let seen = buffers.each_ref().map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
    unsafe { list.ResourceBarrier(&[transition(&colour, REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]) };
    pass.begins(list, set, &seen, [SIZE[0], SIZE[1], 0, NUMBER, 0]);
    pass.runs_as_told(&list.cast().expect("a list of today"), Of::Glass.parts()[1].0, &told);
    unsafe { list.ResourceBarrier(&[transition(&colour, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST)]) };
    let made = words_of(&bench.read_bytes(&[(&colour, 4)])[0]);
    for (x, y) in (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y))) {
        let wanted = if gone.contains(&[x & !7, y & !7]) { 0 } else { NUMBER };
        assert_eq!(made[(y * SIZE[0] + x) as usize], wanted, "at {x} {y}");
    }
}

#[test]
fn the_panes_are_carried_over_only_once_each_end_is_followed() {
    let [water, glass] = [Of::Water, Of::Glass].map(|of| of as usize);
    let tiles = |of: usize| ENDS + of;
    let sum = |all: &[usize]| all.iter().fold(Recorded::default(), |sum, &launch| Recorded::with(sum, Recorded::one(launch, None)));
    for all in [&[][..], &[water, tiles(water)], &[tiles(glass), glass], &[tiles(water), water, tiles(glass), glass]] {
        assert!(whole(sum(all)), "{all:?}");
    }
    let nots = [
        &[tiles(water)][..],
        &[glass],
        &[tiles(water), glass],
        &[tiles(water), water, tiles(glass)],
        &[tiles(water), tiles(water), water, water],
    ];
    for not in nots {
        assert!(!whole(sum(not)), "{not:?}");
    }
}

#[test]
fn only_rays_traced_at_half_the_size_are_followed() {
    let [water, glass] = &LAUNCHES;
    for (whole, half) in [([2560, 1440, 1], [1280, 720, 1]), ([1281, 721, 1], [641, 361, 1])] {
        let size = Some([whole[0], whole[1]]);
        assert_eq!(water.written(&[whole, half, half, whole], &[whole]), size);
        assert_eq!(glass.written(&[whole, half, half, half, whole], &[whole]), size, "vectors of any size");
        for not in [[whole, whole, whole, whole], [half, half, half, whole], [whole, half, whole, whole]] {
            assert_eq!(water.written(&not, &[whole]), None, "{not:?}");
        }
        assert_eq!(water.written(&[whole, half, half, whole], &[]), None);
        assert_eq!(water.written(&[whole, half], &[whole]), None);
    }
    for Launch { places, .. } in &LAUNCHES {
        assert!(places.reads.len() as u32 <= READS && places.writes.len() == 1);
        assert_eq!(places.seen.len() as u32, PASSES.shape().seen);
    }
}
