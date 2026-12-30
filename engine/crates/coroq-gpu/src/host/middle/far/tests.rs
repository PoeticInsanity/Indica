// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::*;
use crate::host::middle::carried::{Pass, told};
use crate::host::middle::light::tests::{
    Camera, Met, Part as Surface, REST, SIZE, WHOLE, World, at_rest, centre, eye, read_as, steps, uploaded, written_as,
};
use crate::host::transition;
use crate::presentation::upscale::middle_motion::tests::{LENS, PART, Step, half_of};
use crate::presentation::upscale::rr::bench::Bench;

const HALF: [u32; 2] = [SIZE[0] / 2, SIZE[1] / 2];
const SEEN: [u32; 2] = [WHOLE[0] / 2, WHOLE[1] / 2];
const FROM_HERE_ON: f64 = 9.0;
const HELD: u16 = 1 << 13;

#[derive(Clone, Copy)]
struct Scene {
    of: Of,
    counter: u32,
    not_traced: u16,
}

const EACH: [Scene; 3] = [
    Scene { of: Of::Sun, counter: 6, not_traced: 0 },
    Scene { of: Of::Sun, counter: 7, not_traced: 255 },
    Scene { of: Of::Lamps, counter: 0, not_traced: 0 },
];

fn near(far: f64) -> f32 {
    (LENS.depth[1] / far - LENS.depth[0]) as f32
}

fn lit(met: Met) -> f64 {
    let [x, y, z] = met.at;
    let level = 0.55 + 0.4 * (0.45 * x + 0.3 * z).sin() * (0.4 * y).cos();
    if (0.3 * x - 0.4 * z).rem_euclid(4.0) < 1.0 { 0.1 * level } else { level }
}

fn cells() -> impl Iterator<Item = [u32; 2]> {
    (0..SEEN[1]).flat_map(|y| (0..SEEN[0]).map(move |x| [x, y]))
}

fn at([x, y]: [u32; 2]) -> usize {
    (y * HALF[0] + x) as usize
}

impl Scene {
    fn chosen(&self, camera: &Camera<'_>, [x, y]: [u32; 2]) -> Option<Met> {
        let all = (0..4).filter_map(|n| camera.sees(centre([2 * x + (n & 1), 2 * y + (n >> 1)], WHOLE)));
        let nearest = self.of == Of::Lamps || (self.counter ^ x ^ y) & 1 != 0;
        if nearest { all.min_by(|a, b| a.far.total_cmp(&b.far)) } else { all.max_by(|a, b| a.far.total_cmp(&b.far)) }
    }

    fn says(&self, camera: &Camera<'_>, cell: [u32; 2]) -> u16 {
        let met = self.chosen(camera, cell);
        match (self.of, met) {
            (Of::Sun, Some(met)) if met.far > FROM_HERE_ON => {
                let [times, held] = [1 + ((cell[0] / 8 + cell[1] / 8) % 15) as u16, u16::from(cell[0] % 32 < 16)];
                times << 8 | held * HELD | (255.0 * lit(met).sqrt() + 0.5) as u16
            }
            (Of::Sun, met) => met.map_or(0, |_| self.not_traced),
            (Of::Lamps, met) => half_of(met.map_or(1.0, lit) as f32),
        }
    }

    fn light(&self, word: u16) -> f64 {
        match self.of {
            Of::Sun => (f64::from(word & 255) / 255.0).powi(2),
            Of::Lamps => f64::from(from_half(word)),
        }
    }

    fn format(&self) -> DXGI_FORMAT {
        if self.of == Of::Sun { DXGI_FORMAT_R16_UINT } else { DXGI_FORMAT_R16_FLOAT }
    }

    fn asks_for(&self, met: Met) -> bool {
        self.of == Of::Lamps || met.far > FROM_HERE_ON
    }
}

fn from_half(word: u16) -> f32 {
    let (exponent, part) = (i32::from(word >> 10 & 31), f32::from(word & 1023) / 1024.0);
    if exponent == 0 { part * 2f32.powi(-14) } else { (1.0 + part) * 2f32.powi(exponent - 15) }
}

fn carried(scene: &Scene, cameras: &[Camera<'_>; 2], step: &Step) -> Vec<u16> {
    let mut bench = Bench::new();
    let of_the_step = uploaded(&bench, &told(&step.sight(), step.share() as f32));
    let pass = Pass::on(PASSES.shape(), |_| true, &bench.device, of_the_step).expect("the passes");
    let shown = bench.picture(scene.format(), HALF, |x, y| {
        if x < SEEN[0] && y < SEEN[1] { scene.says(&cameras[0], [x, y]) } else { 0x0b0b }
    });
    let depths = cameras.each_ref().map(|camera| {
        bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, y| {
            let inside = x < WHOLE[0] && y < WHOLE[1];
            if inside { camera.sees(centre([x, y], WHOLE)).map_or(0.0, |met| near(met.far)) } else { 0.5 }
        })
    });
    let kept_words = words(SIZE);
    let kept = bench.room(4 * kept_words);
    let counter: Vec<u8> = [0; COUNTER as usize - 4].into_iter().chain(scene.counter.to_le_bytes()).collect();
    let counter = uploaded(&bench, &counter);
    let eyes = cameras.each_ref().map(|camera| uploaded(&bench, &eye(camera.pose)));
    let list = &bench.list;
    unsafe { list.ResourceBarrier(&[transition(&shown, REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]) };
    for ((eye, depth), &(part, _)) in eyes.iter().zip(&depths).zip(scene.of.parts()) {
        let set = pass.next_set(scene.of as u32);
        pass.sees_kept(set, &kept, kept_words);
        read_as(depth, DXGI_FORMAT_R32_FLOAT, &pass, pass.place(set, 0));
        written_as(&shown, scene.format(), &pass, pass.place(set, READS));
        let through = [eye, &counter].map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
        pass.begins(list, set, &through, [SIZE[0], SIZE[1], 0, 0, 0]);
        pass.runs(list, part, [HALF[0].div_ceil(GROUP), HALF[1].div_ceil(GROUP), 1]);
        let all = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
        unsafe { list.ResourceBarrier(&[all]) };
    }
    unsafe { list.ResourceBarrier(&[transition(&shown, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST)]) };
    bench.read_bytes(&[(&shown, 2)])[0].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect()
}

fn seen_from(step: &Step, goes_on: f64) -> [Camera<'_>; 2] {
    [(&step.title, 0.0), (&step.middle, goes_on)].map(|(pose, steps)| Camera { pose, world: World::on(steps) })
}

#[test]
fn the_shadows_found_far_away_stay_on_what_they_fall_on() {
    let mut worse = Vec::new();
    for scene in EACH {
        for (name, step) in steps() {
            let cameras = seen_from(&step, PART);
            let made = carried(&scene, &cameras, &step);
            for surface in [Surface::Floor, Surface::Wall, Surface::Side] {
                let (mut left, mut off, mut wide, mut count) = (0.0, 0.0, 0.0, 0.0f64);
                for cell in cells() {
                    let Some(met) = scene.chosen(&cameras[1], cell).filter(|met| met.part == surface && scene.asks_for(*met)) else {
                        continue;
                    };
                    let by = |word: u16| (scene.light(word) - lit(met)).abs();
                    let made = by(made[at(cell)]);
                    left += by(scene.says(&cameras[0], cell));
                    off += made;
                    wide += f64::from(u8::from(made > 0.2));
                    count += 1.0;
                }
                let [left, off, wide] = [left, off, wide].map(|sum| 100.0 * sum / count.max(1.0));
                let of = scene.of;
                println!("== {of:?}, {name}, {surface:?}: left in place {left:.2}, carried {off:.2}, {wide:.2} % wide, {count} points");
                if off > left.max(1.0) || off > 4.0 || wide > 6.0 {
                    worse.push(format!("{of:?}, {name}, {surface:?}: left {left:.2}, made {off:.2}, wide {wide:.2}"));
                }
            }
        }
    }
    assert!(worse.is_empty(), "{worse:#?}");
}

#[test]
fn where_nothing_moves_the_far_shadows_are_those_of_the_title() {
    let step = Step::of([at_rest(); 2], |last| last);
    for scene in EACH {
        let cameras = seen_from(&step, 0.0);
        let made = carried(&scene, &cameras, &step);
        let mut counts = [[0; 2]; 2];
        let mut widest = 0;
        let mut beside = 0;
        for cell in cells() {
            let wanted = scene.says(&cameras[0], cell);
            let Some(met) = scene.chosen(&cameras[1], cell) else {
                let nothing = if scene.of == Of::Sun { 0 } else { half_of(1.0) };
                assert_eq!(made[at(cell)], nothing, "{:?}, the sky at {cell:?}", scene.of);
                continue;
            };
            let traced = scene.asks_for(met);
            let count = &mut counts[usize::from(!traced)];
            count[0] += 1;
            count[1] += u32::from(made[at(cell)] != wanted);
            widest = widest.max(made[at(cell)].abs_diff(wanted));
            let is_dark = |x: u32| {
                let word = scene.says(&cameras[0], [x, cell[1]]);
                word & HELD != 0 && scene.light(word) < 0.2
            };
            beside += u32::from(!traced && (cell[0].saturating_sub(16)..(cell[0] + 17).min(SEEN[0])).any(is_dark));
        }
        let [[traced, off], [not_traced, not_kept]] = counts;
        println!(
            "== {:?}: {off} of {traced} points are not as the title left them, by {widest} at most; {not_kept} of the {not_traced} it \
             had not traced, {beside} of them beside a dark one it had",
            scene.of
        );
        assert!(traced > 3_000 && off == 0 && not_kept == 0, "{:?}: {counts:?}", scene.of);
        assert!(scene.of == Of::Lamps || beside > 100, "{beside} points");
        let beyond = (0..HALF[1]).flat_map(|y| (0..HALF[0]).map(move |x| [x, y])).filter(|&[x, y]| x >= SEEN[0] || y >= SEEN[1]);
        assert!(beyond.into_iter().all(|cell| made[at(cell)] == 0x0b0b), "{:?}: what is outside the picture is left alone", scene.of);
    }
}

#[test]
fn what_the_title_had_not_traced_is_left_to_its_other_shadows() {
    for scene in EACH.into_iter().filter(|scene| scene.of == Of::Sun) {
        for (name, step) in steps() {
            let cameras = seen_from(&step, PART);
            let made = carried(&scene, &cameras, &step);
            let closer = |&cell: &[u32; 2]| scene.chosen(&cameras[1], cell).is_some_and(|met| met.far < FROM_HERE_ON - 1.0);
            let looked_at: Vec<_> = cells().filter(closer).collect();
            let taken = looked_at.iter().filter(|&&cell| made[at(cell)] != scene.not_traced).count();
            println!("== {name}: {taken} of {} points close by take what rays found far away", looked_at.len());
            assert!(looked_at.len() > 1_000 && taken * 200 <= looked_at.len(), "{name}: {taken} of {}", looked_at.len());
            let further = |&cell: &[u32; 2]| scene.chosen(&cameras[1], cell).is_some_and(|met| met.far > FROM_HERE_ON + 1.0);
            let looked_at: Vec<_> = cells().filter(further).collect();
            let lost = looked_at.iter().filter(|&&cell| made[at(cell)] == scene.not_traced).count();
            println!("== {name}: {lost} of {} points far away take what is close by", looked_at.len());
            assert!(looked_at.len() > 3_000 && lost * 1_000 <= looked_at.len(), "{name}: {lost} of {}", looked_at.len());
        }
    }
}

#[test]
fn the_far_shadows_are_carried_over_only_once_all_that_find_them_are_followed() {
    let sum = |all: &[usize]| all.iter().fold(Recorded::default(), |sum, &launch| one_after_the_other(sum, Recorded::one(launch, None)));
    let one_in_the_other = [0, LAMPS, 1, 2, END, LAMPS + 1];
    for all in [&[][..], &[0, 1, 2, END], &[LAMPS, LAMPS + 1], &[LAMPS, LAMPS + 1, 0, 1, 2, END], &one_in_the_other, &[2, 1, 0, END]] {
        assert!(whole(sum(all)), "{all:?}");
    }
    let twice = [LAMPS, LAMPS, LAMPS + 1, LAMPS + 1];
    let too_soon = [&[END, 0, 1, 2], &[0, 1, END, 2]];
    assert!(too_soon.into_iter().all(|not| !whole(sum(not))), "the last of them ends too soon");
    let nots = [&[0][..], &[0, 1, 2], &[END], &[1, 2, END], &[LAMPS], &[0, 1, 2, END, LAMPS], &[0, 0, 1, 2, END], &twice];
    for not in nots {
        assert!(!whole(sum(not)), "{not:?}");
    }
}

#[test]
fn only_shadows_found_at_half_the_size_are_followed() {
    for launch in &LAUNCHES {
        for (whole, half) in [([2560, 1440, 1], [1280, 720, 1]), ([1281, 721, 1], [641, 361, 1]), ([640, 368, 1], [320, 184, 1])] {
            assert_eq!(launch.written(&[whole], &[half]), Some([whole[0], whole[1]]));
            assert_eq!(launch.written(&[whole], &[whole]), None);
            assert_eq!(launch.written(&[half], &[whole]), None);
        }
        assert_eq!(launch.written(&[], &[[8, 8, 1]]), None);
        assert_eq!(launch.written(&[[0, 0, 1]], &[[0, 0, 1]]), None);
        let Launch { places, .. } = launch;
        assert!(places.reads.len() as u32 <= READS && places.writes.len() == 1 && places.seen.len() as u32 <= PASSES.shape().seen);
    }
}
