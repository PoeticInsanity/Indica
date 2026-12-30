// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::bench::{Bench, half};
use super::*;

const TRACED: u32 = 0x8000_0000;
const SAVED: u32 = 0xa000_0000;
const FAR: f32 = 65504.0;
const SIDE: u32 = 8;
const JITTER: [f32; 2] = [0.2, 0.1];

struct Card {
    bench: Bench,
    pass: Pass,
    kept: Vec<ID3D12Resource>,
    size: [u32; 2],
    held: Vec<Recorded>,
}

impl Card {
    fn of(size: [u32; 2]) -> Card {
        let mut bench = Bench::new();
        let notes = bench.room(NOTES_BYTES);
        let pass = Pass::make(&bench.device, notes).expect("the passes");
        let kept = KEPT.map(|(format, bytes)| match bytes {
            2 => bench.picture(format, size, |_, _| 0u16),
            4 => bench.picture(format, size, |_, _| 0u32),
            _ => bench.picture(format, size, |_, _| 0u64),
        });
        Card { bench, pass, kept: kept.into(), size, held: Vec::new() }
    }

    fn picture<T: std::marker::Copy>(&mut self, format: DXGI_FORMAT, texel: impl Fn(u32, u32) -> T) -> ID3D12Resource {
        self.bench.picture(format, self.size, texel)
    }

    fn floats(&self, count: usize, at: &[(usize, f32)]) -> (ID3D12Resource, u64) {
        let (made, to) = self.bench.upload(4 * count as u64);
        let to = to.cast::<f32>();
        (0..count).for_each(|n| unsafe { to.add(n).write_unaligned(0.0) });
        at.iter().for_each(|&(byte, value)| unsafe { to.add(byte / 4).write_unaligned(value) });
        let gpu = unsafe { made.GetGPUVirtualAddress() };
        (made, gpu)
    }

    fn run(&mut self, program: Program, words: &[u32], reads: &[Seen<'_>], writes: &[Option<Seen<'_>>], raw: [u64; 2]) {
        let words = std::array::from_fn(|n| words.get(n).copied().unwrap_or(0));
        let launch = Launch { program, words, reads, writes, raw, size: self.size };
        let recorded = self.pass.prepared(&launch, &self.kept, self.held.is_empty(), &mut |_| {}).expect("a launch");
        recorded.record(&self.bench.list.cast().expect("a list of today"));
        self.held.push(recorded);
    }

    fn told(&self) -> ID3D12Resource {
        self.bench.kept_back(&self.pass.notes, 0, TOLD_BYTES)
    }
}

fn red(word: u32) -> f32 {
    (word & 0x1ff) as f32 * 2f32.powi((word >> 27) as i32 - 24)
}

fn shuffled(mut x: u32) -> u32 {
    x = (x ^ (x >> 16)).wrapping_mul(0x7feb_352d);
    x = (x ^ (x >> 15)).wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

fn weights(values: &[f32], s1: f32, s2: f32, samples: usize) -> [Vec<f32>; 2] {
    let first = |x: f32| 1.0 / (1.0 + s1 * x);
    let (mut means, mut second) = (Vec::new(), Vec::new());
    for (x, &center) in values.iter().enumerate() {
        let seed = shuffled((x as u32 * 1973) ^ 17);
        let (start, stride) = (seed % 81, 11 + 3 * ((seed >> 8) & 15));
        let beside = (0..81)
            .map(|step| (start + step * stride) % 81)
            .filter(|&tap| (36..45).contains(&tap) && tap != 40)
            .filter_map(|tap| values.get((x as isize + tap as isize - 40) as usize))
            .copied()
            .take(samples - 1);
        let window: Vec<_> = std::iter::once(center).chain(beside).collect();
        let total: f32 = window.iter().map(|&y| first(y)).sum();
        means.push(total / window.len() as f32);
        second.push(1.0 / (1.0 + s2 * window.iter().map(|&y| y * first(y)).sum::<f32>() / total));
    }
    let of_all = |(x, &luma): (usize, &f32)| first(luma) / means[x] * second[x];
    [values.iter().enumerate().map(of_all).collect(), second]
}

fn weighed_twice(values: &[f32], s1: f32, s2: f32, samples: usize) -> Vec<f32> {
    averaged(values, s1, s2, samples, 1e-6)
}

fn averaged(values: &[f32], s1: f32, s2: f32, samples: usize, spread: f32) -> Vec<f32> {
    let [weight, second] = weights(values, s1, s2, samples);
    let shown = |x: usize| {
        let window = x.saturating_sub(4)..(x + 5).min(values.len());
        let mean = second[window.clone()].iter().sum::<f32>() / window.len() as f32;
        let near = |at: usize| (-0.5 * (at as f32 - x as f32).powi(2) / spread).exp();
        let light: f32 = window.clone().map(|at| near(at) * values[at] * weight[at]).sum();
        light / window.map(near).sum::<f32>() / mean
    };
    (0..values.len()).map(shown).collect()
}

#[test]
fn the_ground_is_weighed_twice_as_in_beer_and_a_point_without_its_ray_is_black_and_counted() {
    let powers = [0, 0, 3, 0, 1, 2, 0, 3, 0];
    let [s1, s2, taps] = [0.7, 0.2, 2.0];
    let ground = |rays: [u32; 9]| {
        let mut card = Card::of([9, 1]);
        let samples = card.picture(DXGI_FORMAT_R32G32B32A32_FLOAT, |x, _| [2f32.powi(powers[x as usize]); 4]);
        let words = card.picture(DXGI_FORMAT_R32_UINT, |x, _| rays[x as usize]);
        let material = card.picture(DXGI_FORMAT_R32G32B32A32_FLOAT, |_, _| [1.0f32, 251.0 / 255.0, 127.0 / 255.0, 0.5]);
        let exposure = card.picture(DXGI_FORMAT_R32_FLOAT, |_, _| 1.0f32);
        let lit = [(); 2].map(|()| card.picture(DXGI_FORMAT_R32_UINT, |_, _| 0xdead_beefu32));
        let (_scales, scales) = card.floats(2, &[(0, 1.0), (4, 1.0)]);
        let (_frame, frame) = card.floats(0x9A, &[(0x190, s1), (0x90, s2), (0x74, taps)]);
        let onto = lit.each_ref().map(|lit| Some(Seen::Own(lit, DXGI_FORMAT_R32_UINT)));
        let reads = [
            Seen::Own(&samples, DXGI_FORMAT_R32G32B32A32_FLOAT),
            Seen::Own(&words, DXGI_FORMAT_R32_UINT),
            Seen::Own(&material, DXGI_FORMAT_R32G32B32A32_FLOAT),
            Seen::Own(&exposure, DXGI_FORMAT_R32_FLOAT),
        ];
        card.run(Program::Next, &[], &[], &[], [0; 2]);
        card.run(Program::Energy, &[9, 1, 1], &reads, &onto, [scales, frame]);
        let notes = card.told();
        let Card { bench, held, pass, kept, .. } = card;
        let shown = bench.read::<u32>(&[&lit[0], &lit[1]]);
        drop((held, pass, kept, _scales, _frame));
        (shown, told(&Bench::said(&notes)))
    };
    let (shown, notes) = ground([TRACED; 9]);
    let expected = weighed_twice(&powers.map(|power| 2f32.powi(power)), s1, s2, 3);
    for (&word, expected) in shown[0].iter().zip(&expected) {
        let step = 2f32.powi((word >> 27) as i32 - 24);
        assert!((red(word) - expected).abs() <= step, "{:?} for {expected:?}", shown[0].iter().copied().map(red).collect::<Vec<_>>());
    }
    assert_eq!(shown[0], shown[1], "both of the title's targets");
    assert_eq!((notes.black, notes.without_word, notes.resolved), (0, 0, 1));

    let mut rays = [TRACED; 9];
    (rays[4], rays[6]) = (SAVED, u32::MAX);
    let (shown, notes) = ground(rays);
    assert_eq!((red(shown[0][4]), notes.black, notes.without_word), (0.0, 1, 1));
    assert!(red(shown[0][6]) > 0.0);
}

const FLOOR: [u32; 2] = [96, 80];
const MARGIN: u32 = 12;
const UP: [f32; 3] = [1.0, 251.0 / 255.0, 127.0 / 255.0];
const EYE: f32 = 3.0;

struct Floor {
    size: [u32; 2],
    light: Box<dyn Fn(u32, u32) -> f32>,
    material: Box<dyn Fn(u32) -> [f32; 4]>,
    ray: f32,
    taps: f32,
    of_this_picture: bool,
}

impl Floor {
    fn of(light: impl Fn(u32, u32) -> f32 + 'static) -> Floor {
        let material = Box::new(|_| [UP[0], UP[1], UP[2], 0.3]);
        Floor { size: FLOOR, light: Box::new(light), material, ray: 5.0, taps: 8.0, of_this_picture: true }
    }

    fn lit(part: f32, picture: u32) -> Floor {
        let drawn = move |x, y| shuffled(shuffled(y * FLOOR[0] + x + 1) ^ (picture + 1).wrapping_mul(0x9e37_79b9));
        Floor::of(move |x, y| if (drawn(x, y) >> 8) as f32 / 16_777_216.0 < part { 8.0 } else { 0.5 })
    }

    fn rough(self, roughness: f32) -> Floor {
        Floor { material: Box::new(move |_| [UP[0], UP[1], UP[2], roughness]), ..self }
    }

    fn spread(&self, roughness: f32) -> f32 {
        self.whole_spread(roughness).clamp(0.0, 6.25)
    }

    fn whole_spread(&self, roughness: f32) -> f32 {
        let part = if self.ray < 0.0 { 1.0 } else { self.ray / (self.ray + EYE) };
        let half_width = 0.5 * self.size[0] as f32 * roughness * roughness * part;
        half_width * half_width - 0.16
    }

    fn shown(&self, program: Program) -> (Vec<u32>, Told) {
        self.shown_after(&[], program)
    }

    fn shown_after(&self, before: &[Program], program: Program) -> (Vec<u32>, Told) {
        let mut card = Card::of(self.size);
        let samples = card.picture(DXGI_FORMAT_R32G32B32A32_FLOAT, |x, y| [(self.light)(x, y); 4]);
        let words = card.picture(DXGI_FORMAT_R32_UINT, |_, _| TRACED);
        let material = card.picture(DXGI_FORMAT_R32G32B32A32_FLOAT, |x, _| (self.material)(x));
        let exposure = card.picture(DXGI_FORMAT_R32_FLOAT, |_, _| 1.0f32);
        let whole = if self.ray < 0.0 { 10000.0 } else { self.ray } + EYE;
        let eye_and_ray = card.picture(DXGI_FORMAT_R32_FLOAT, |x, _| if x % 2 == 0 { -whole } else { whole });
        let ray = card.picture(DXGI_FORMAT_R32G32_FLOAT, |_, _| [self.ray, 0.0]);
        let lit = card.picture(DXGI_FORMAT_R32_UINT, |_, _| 0u32);
        let (_scales, scales) = card.floats(2, &[(0, 1.0), (4, 1.0)]);
        let (_frame, frame) = card.floats(0x9A, &[(0x190, 0.7), (0x90, 0.2), (0x74, self.taps)]);
        let (_camera, camera) = camera(&card, JITTER);
        let of_rays = [Seen::Own(&ray, DXGI_FORMAT_R32G32_FLOAT), Seen::Own(&words, DXGI_FORMAT_R32_UINT)];
        let kept = [Some(Seen::Kept(Kept::Distance)), Some(Seen::Kept(Kept::Owners))];
        let reads = [
            Seen::Own(&samples, DXGI_FORMAT_R32G32B32A32_FLOAT),
            Seen::Own(&words, DXGI_FORMAT_R32_UINT),
            Seen::Own(&material, DXGI_FORMAT_R32G32B32A32_FLOAT),
            Seen::Own(&exposure, DXGI_FORMAT_R32_FLOAT),
            Seen::Own(&eye_and_ray, DXGI_FORMAT_R32_FLOAT),
            Seen::Kept(Kept::Distance),
        ];
        for &program in before.iter().chain([&program]) {
            card.run(Program::Next, &[], &[], &[], [0; 2]);
            card.run(Program::Trace, &self.size, &of_rays, &kept, [camera, 0]);
            if !self.of_this_picture {
                card.run(Program::Next, &[], &[], &[], [0; 2]);
            }
            let onto = [Some(Seen::Own(&lit, DXGI_FORMAT_R32_UINT)), None];
            if program == Program::Wider {
                let between = Seen::Kept(Kept::Averaged);
                card.run(Program::Average, &self.size, &reads, &[Some(between), None], [scales, frame]);
                let mut averages = reads;
                averages[0] = between;
                card.run(Program::Wider, &self.size, &averages, &onto, [0; 2]);
                continue;
            }
            let reads = if program == Program::Average { &reads[..] } else { &reads[..4] };
            card.run(program, &self.size, reads, &onto, [scales, frame]);
        }
        let notes = card.told();
        let Card { bench, held, pass, kept, .. } = card;
        let shown = bench.read::<u32>(&[&lit]).remove(0);
        drop((held, pass, kept, _scales, _frame, _camera));
        (shown, told(&Bench::said(&notes)))
    }
}

fn inside(shown: &[u32]) -> Vec<f32> {
    let [width, height] = FLOOR;
    let within = |n: usize| {
        let (x, y) = (n as u32 % width, n as u32 / width);
        (MARGIN..width - MARGIN).contains(&x) && (MARGIN..height - MARGIN).contains(&y)
    };
    shown.iter().enumerate().filter(|&(n, _)| within(n)).map(|(_, &word)| red(word)).collect()
}

fn mean(of: &[f32]) -> f32 {
    of.iter().sum::<f32>() / of.len() as f32
}

fn grain(of: &[f32]) -> f32 {
    let light = mean(of);
    mean(&of.iter().map(|value| (value - light).powi(2)).collect::<Vec<_>>()).sqrt()
}

fn by_squares(of: &[f32], side: usize) -> Vec<f32> {
    let width = (FLOOR[0] - 2 * MARGIN) as usize;
    let height = of.len() / width;
    let square = |left: usize, top: usize| {
        let row = |y: usize| of[y * width + left..][..side].iter().sum::<f32>();
        (top..top + side).map(row).sum::<f32>() / (side * side) as f32
    };
    let tops = (0..height / side).map(|n| n * side);
    tops.flat_map(|top| (0..width / side).map(move |n| square(n * side, top))).collect()
}

fn averaged_again(shown: &[f32], spread: f32) -> Vec<f32> {
    let [width, height] = FLOOR.map(|side| side as i32);
    let at = |x: i32, y: i32| {
        let (mut light, mut weight) = (0.0, 0.0);
        for (across, down) in (0..25).map(|tap| (4 * (tap % 5 - 2), 4 * (tap / 5 - 2))) {
            if (0..width).contains(&(x + across)) && (0..height).contains(&(y + down)) {
                let near = (-0.5 * (across * across + down * down) as f32 / spread).exp();
                light += near * shown[((y + down) * width + x + across) as usize];
                weight += near;
            }
        }
        light / weight
    };
    (0..width * height).map(|n| at(n % width, n / width)).collect()
}

#[test]
fn the_average_is_that_of_the_rays_as_beer_weighs_them() {
    let powers = [0, 0, 3, 0, 1, 2, 0, 3, 0];
    for (ray, roughness) in [(5.0, 0.6), (1.0, 0.8), (-1.0, 0.5)] {
        let light = move |x: u32, _| 2f32.powi(powers[x as usize]);
        let floor = Floor { size: [9, 1], ray, taps: 2.0, ..Floor::of(light).rough(roughness) };
        let spread = floor.spread(roughness);
        assert!(spread > 0.1, "{spread}");
        let expected = averaged(&powers.map(|power| 2f32.powi(power)), 0.7, 0.2, 3, spread);
        let (shown, told) = floor.shown(Program::Average);
        for (at, (&word, expected)) in shown.iter().zip(&expected).enumerate() {
            let step = 2f32.powi((word >> 27) as i32 - 24);
            assert!((red(word) - expected).abs() <= step + 0.004 * expected, "point {at}, ray {ray}: {}, not {expected}", red(word));
        }
        assert_eq!((told.averaged, told.resolved), (9, 1));
    }
}

#[test]
fn a_dull_floor_loses_its_grain_and_keeps_its_light() {
    for part in [0.04, 0.12, 0.3, 0.6, 0.9] {
        let floor = Floor::lit(part, 0);
        let [raw, average] = [Program::Energy, Program::Average].map(|program| inside(&floor.shown(program).0));
        let (light, kept) = (mean(&raw), mean(&average));
        assert!((kept / light - 1.0).abs() < 0.015, "{part}: {light} of light became {kept}");
        let grain = |of: &[f32]| (of.iter().map(|value| (value - light).powi(2)).sum::<f32>() / of.len() as f32).sqrt();
        assert!(grain(&average) < 0.4 * grain(&raw), "{part}: {} of grain became {}", grain(&raw), grain(&average));
    }
}

#[test]
fn the_second_step_is_the_average_of_the_first_on_one_point_in_four() {
    for roughness in [0.4, 0.6] {
        let floor = Floor::lit(0.3, 0).rough(roughness);
        let ((once, _), (twice, told)) = (floor.shown(Program::Average), floor.shown(Program::Wider));
        let spread = (floor.whole_spread(roughness) - 6.25).clamp(0.0, 56.0);
        assert!(spread > 10.0, "{spread}");
        let once: Vec<f32> = once.into_iter().map(red).collect();
        for (at, (&word, expected)) in twice.iter().zip(averaged_again(&once, spread)).enumerate() {
            let step = 2f32.powi((word >> 27) as i32 - 24);
            assert!((red(word) - expected).abs() <= step + 0.004 * expected, "point {at}: {}, not {expected}", red(word));
        }
        assert_eq!([told.averaged, told.averaged_again], [FLOOR[0] * FLOOR[1]; 2]);
    }
}

#[test]
fn an_even_surface_stays_even_through_both_steps() {
    for light in [0.02, 3.0, 900.0] {
        let (shown, told) = Floor::of(move |_, _| light).rough(0.6).shown(Program::Wider);
        assert_eq!(told.averaged_again, FLOOR[0] * FLOOR[1]);
        let step = 2f32.powi((shown[0] >> 27) as i32 - 24);
        assert!((red(shown[0]) - light).abs() <= step, "{light} became {}", red(shown[0]));
        assert!(shown.iter().all(|&word| word == shown[0]), "{light}");
    }
}

#[test]
fn the_second_step_lessens_the_blotches_and_keeps_the_light() {
    for part in [0.04, 0.12, 0.3, 0.6, 0.9] {
        let floor = Floor::lit(part, 0).rough(0.6);
        let shown = [Program::Energy, Program::Average, Program::Wider].map(|program| inside(&floor.shown(program).0));
        let [raw, once, twice] = &shown;
        assert!((mean(twice) / mean(raw) - 1.0).abs() < 0.01, "{part}: {} of light became {}", mean(raw), mean(twice));
        assert!(grain(twice) < 0.65 * grain(once), "{part}: {} of grain became {}", grain(once), grain(twice));
        let [before, after] = [once, twice].map(|shown| grain(&by_squares(shown, 8)));
        assert!(after < 0.75 * before, "{part}: {before} of blotches became {after}");
    }
}

#[test]
fn a_bright_patch_spreads_and_keeps_its_light() {
    let lamp = |x: u32, y: u32| if x.abs_diff(48) < 8 && y.abs_diff(40) < 8 { 8.0 } else { 0.5 };
    let floor = Floor::of(lamp).rough(0.6);
    let [once, twice] = [Program::Average, Program::Wider].map(|program| inside(&floor.shown(program).0));
    assert!((mean(&twice) / mean(&once) - 1.0).abs() < 0.01, "{} of light became {}", mean(&once), mean(&twice));
    let peak = |of: &[f32]| of.iter().copied().fold(0.0, f32::max);
    assert!(peak(&twice) < peak(&once), "{} at most became {}", peak(&once), peak(&twice));
}

#[test]
fn what_spreads_its_light_no_wider_than_the_first_step_is_not_averaged_again() {
    let narrow = Floor::lit(0.3, 0).rough(0.28);
    assert!((5.0..6.25).contains(&narrow.whole_spread(0.28)));
    let mirror = Floor::lit(0.3, 0).rough(0.05);
    let contact = Floor { ray: 0.0, ..Floor::lit(0.3, 0).rough(0.6) };
    let of_another = Floor { of_this_picture: false, ..Floor::lit(0.3, 0).rough(0.6) };
    for (what, floor) in [("narrow", narrow), ("a mirror", mirror), ("a contact", contact), ("another picture", of_another)] {
        let ((once, _), (twice, told)) = (floor.shown(Program::Average), floor.shown(Program::Wider));
        assert!(once == twice, "{what}");
        assert_eq!(told.averaged_again, 0, "{what}");
    }
}

#[test]
fn a_mirror_a_contact_and_rays_of_another_picture_stay_as_beer_shows_them_to_the_bit() {
    let mirror = Floor::lit(0.3, 0).rough(0.05);
    let contact = Floor { ray: 0.0, ..Floor::lit(0.3, 0) };
    let of_another = Floor { of_this_picture: false, ..Floor::lit(0.3, 0) };
    for (what, floor) in [("a mirror", mirror), ("a contact", contact), ("rays of another picture", of_another)] {
        let ((raw, _), (shown, told)) = (floor.shown(Program::Energy), floor.shown(Program::Average));
        assert!(raw == shown, "{what}");
        assert_eq!(told.averaged, 0, "{what}");
    }
}

#[test]
fn with_the_filter_off_the_picture_is_that_of_the_rays_alone_to_the_bit() {
    use Program::{Energy, Wider};
    for (part, roughness) in [(0.04, 0.3), (0.3, 0.6), (0.9, 0.05)] {
        let floor = Floor::lit(part, 0).rough(roughness);
        let (never_on, _) = floor.shown(Energy);
        for before in [&[Wider][..], &[Energy, Wider], &[Wider, Wider, Energy]] {
            let (off, told) = floor.shown_after(before, Energy);
            assert!(off == never_on, "{part} {roughness}, {} pictures before", before.len());
            assert_eq!([told.averaged, told.averaged_again], [0; 2]);
        }
        let values: Vec<f32> = (0..FLOOR[0]).map(|x| (floor.light)(x, 0)).collect();
        let row = Floor { size: [FLOOR[0], 1], ..Floor::lit(part, 0).rough(roughness) };
        for (&word, expected) in row.shown(Energy).0.iter().zip(weighed_twice(&values, 0.7, 0.2, 9)) {
            let step = 2f32.powi((word >> 27) as i32 - 24);
            assert!((red(word) - expected).abs() <= step + 0.004 * expected, "{part} {roughness}: {}, not {expected}", red(word));
        }
    }
}

#[test]
fn turned_on_or_off_between_two_pictures_the_average_leaves_nothing_of_the_other_state() {
    use Program::{Average, Energy, Wider};
    let floor = Floor::lit(0.3, 0).rough(0.6);
    let [raw, average, twice] = [Energy, Average, Wider].map(|program| floor.shown(program).0);
    assert!(raw != average && average != twice);
    for (before, program, fresh) in [
        (&[Average][..], Energy, &raw),
        (&[Energy], Average, &average),
        (&[Average, Energy], Average, &average),
        (&[Energy, Average], Energy, &raw),
        (&[Wider], Average, &average),
        (&[Average, Wider], Energy, &raw),
        (&[Average], Wider, &twice),
        (&[Wider, Energy], Wider, &twice),
    ] {
        assert!(floor.shown_after(before, program).0 == *fresh, "{} pictures before", before.len());
    }
}

#[test]
fn the_average_goes_over_no_edge_between_two_surfaces() {
    let left = |x: u32| x < 40;
    let light = move |x: u32, _| if left(x) { 8.0 } else { 0.5 };
    for (program, roughness, again) in [(Program::Average, 0.3, 0), (Program::Wider, 0.6, FLOOR[0] * FLOOR[1])] {
        let turned = [UP[0], UP[1], 200.0 / 255.0, roughness];
        let rougher = [UP[0], UP[1], UP[2], roughness + 0.15];
        for other in [turned, rougher] {
            let material = Box::new(move |x: u32| if left(x) { [UP[0], UP[1], UP[2], roughness] } else { other });
            let floor = Floor { material, ..Floor::of(light) };
            let (shown, told) = floor.shown(program);
            assert_eq!([told.averaged, told.averaged_again], [FLOOR[0] * FLOOR[1], again]);
            for (at, &word) in shown.iter().enumerate() {
                let own = light(at as u32 % FLOOR[0], 0);
                assert!((red(word) - own).abs() <= 0.01 * own, "{other:?}, point {at}: {}, not {own}", red(word));
            }
        }
    }
}

#[test]
fn the_average_shows_no_border_of_the_groups() {
    for (program, roughness) in [(Program::Average, 0.3), (Program::Wider, 0.6)] {
        let shown: Vec<f32> = Floor::lit(0.3, 0).rough(roughness).shown(program).0.into_iter().map(red).collect();
        let [width, height] = FLOOR;
        let steps = |border: bool| {
            let each = (MARGIN..height - MARGIN).flat_map(|y| (MARGIN..width - MARGIN).map(move |x| (x, y)));
            let each = each.filter(|(x, _)| (x % 16 == 15) == border).map(|(x, y)| (y * width + x) as usize);
            mean(&each.map(|at| (shown[at] - shown[at + 1]).abs()).collect::<Vec<_>>())
        };
        assert!(steps(true) < 1.5 * steps(false), "{} at the borders, {} elsewhere", steps(true), steps(false));
    }
}

fn camera(card: &Card, jitter: [f32; 2]) -> (ID3D12Resource, u64) {
    let side = SIDE as f32;
    let word = |n: usize, value: f32| (n * 4, value);
    card.floats(
        120,
        &[
            word(0, 1.0),
            word(5, 1.0),
            word(10, 1.0),
            word(16, 1.0),
            word(21, 1.0),
            word(24, jitter[0] / (side * -0.5)),
            word(25, jitter[1] / (side * 0.5)),
            word(27, -1.0),
            word(30, 0.1),
            word(32, 1.0),
            word(37, 1.0),
            word(42, 1.0),
        ],
    )
}

fn guides(turns_since: usize, shown: [f32; 2]) -> ([Vec<[f32; 4]>; 3], Vec<f32>, Told) {
    const UP: u32 = 0x80_0800;
    let mut card = Card::of([SIDE; 2]);
    let at = |x: u32, y: u32| [x, y];
    let normals = card.picture(DXGI_FORMAT_R32G32B32A32_FLOAT, |x, y| if at(x, y) == [0; 2] { [0f32; 4] } else { [0.0, 0.0, 1.0, 0.5] });
    let [specular, albedo] = [(); 2].map(|()| card.picture(DXGI_FORMAT_R32G32B32A32_FLOAT, |_, _| [0.5f32; 4]));
    let depth = card.picture(DXGI_FORMAT_R32_FLOAT, |_, _| 0.01f32);
    let distance = card.picture(DXGI_FORMAT_R32G32_FLOAT, |x, y| match at(x, y) {
        [5, 5] => [-1.0f32, 0.0],
        [4, 4] => [100.0, 0.0],
        _ => [5.0, 0.0],
    });
    let owners = card.picture(DXGI_FORMAT_R32_UINT, |x, y| if at(x, y) == [4; 2] { SAVED } else { TRACED });
    let water = card.picture(DXGI_FORMAT_R8G8B8A8_UNORM, |x, y| if at(x, y) == [2; 2] { UP | 0x3F00_0000 } else { 0u32 });
    let near = card.picture(DXGI_FORMAT_R32_FLOAT, |_, _| 0.02f32);
    let of_water = card.picture(DXGI_FORMAT_R32G32_FLOAT, |_, _| [7.0f32, 0.0]);
    let all = card.picture(DXGI_FORMAT_R32_UINT, |_, _| TRACED);
    let pane = card.picture(DXGI_FORMAT_R32G32_UINT, |x, y| if at(x, y) == [6; 2] { [UP, 0.02f32.to_bits()] } else { [0u32; 2] });
    let of_pane = card.picture(DXGI_FORMAT_R32G32_FLOAT, |_, _| [9.0f32, 0.0]);
    let (_camera, camera) = camera(&card, JITTER);
    let (_frame, frame) = card.floats(0x9A, &[]);
    let size = [SIDE; 2];
    let words = Seen::Own(&all, DXGI_FORMAT_R32_UINT);
    let two = |picture| Seen::Own(picture, DXGI_FORMAT_R32G32_FLOAT);
    let kept = |which| Some(Seen::Kept(which));
    card.run(Program::Next, &[], &[], &[], [0; 2]);
    card.run(
        Program::Trace,
        &size,
        &[two(&distance), Seen::Own(&owners, DXGI_FORMAT_R32_UINT)],
        &[kept(Kept::Distance), kept(Kept::Owners)],
        [camera, 0],
    );
    let surface = [Seen::Own(&water, DXGI_FORMAT_R8G8B8A8_UNORM), Seen::Own(&near, DXGI_FORMAT_R32_FLOAT)];
    card.run(Program::WaterSurface, &size, &surface, &[kept(Kept::WaterSurface), kept(Kept::WaterDepth)], [frame, 0]);
    card.run(Program::WaterRays, &size, &[two(&of_water), words], &[kept(Kept::WaterDistance), kept(Kept::WaterOwners)], [0; 2]);
    let layer = [Seen::Own(&pane, DXGI_FORMAT_R32G32_UINT), two(&of_pane), words];
    card.run(Program::Glass, &size, &layer, &[kept(Kept::GlassLayer), kept(Kept::GlassDistance), kept(Kept::GlassOwners)], [0; 2]);
    for _ in 0..turns_since {
        card.run(Program::Next, &[], &[], &[], [0; 2]);
    }
    let [normal, shiny, lit] = [&normals, &specular, &albedo].map(|guide| Seen::Own(guide, DXGI_FORMAT_R32G32B32A32_FLOAT));
    let depth = Seen::Own(&depth, DXGI_FORMAT_R32_FLOAT);
    let given = [SIDE, SIDE, shown[0].to_bits(), shown[1].to_bits()];
    let hit = kept(Kept::Hit);
    let read = [normal, Seen::Kept(Kept::Distance), Seen::Kept(Kept::Owners), depth];
    card.run(Program::Distance, &given, &read, &[hit], [0; 2]);
    let read = [
        Seen::Kept(Kept::WaterSurface),
        Seen::Kept(Kept::WaterDepth),
        depth,
        Seen::Kept(Kept::WaterDistance),
        Seen::Kept(Kept::WaterOwners),
    ];
    card.run(Program::WaterGuides, &given, &read, &[Some(shiny), Some(normal), hit], [0; 2]);
    let read = [Seen::Kept(Kept::GlassLayer), depth, Seen::Kept(Kept::GlassDistance), Seen::Kept(Kept::GlassOwners)];
    card.run(Program::GlassGuides, &given, &read, &[Some(shiny), Some(normal), hit, Some(lit)], [0; 2]);
    let notes = card.told();
    let Card { bench, held, pass, kept, .. } = card;
    let pictures = [(&normals, 16), (&specular, 16), (&albedo, 16), (&kept[Kept::Hit as usize], 2)];
    let [normals, specular, albedo, hits]: [Vec<u8>; 4] = bench.read_bytes(&pictures).try_into().expect("four pictures");
    drop((held, pass));
    let texel = |bytes: &[u8]| std::array::from_fn(|n| f32::from_le_bytes(bytes[4 * n..4 * n + 4].try_into().unwrap()));
    let guide = |bytes: Vec<u8>| bytes.chunks_exact(16).map(texel).collect();
    let hits = hits.chunks_exact(2).map(|bytes| half(u16::from_le_bytes([bytes[0], bytes[1]]))).collect();
    ([normals, specular, albedo].map(guide), hits, told(&Bench::said(&notes)))
}

fn point([x, y]: [usize; 2]) -> usize {
    y * SIDE as usize + x
}

#[test]
fn the_guides_tell_how_far_the_rays_went_and_what_the_water_and_the_panes_are() {
    let ([normals, specular, albedo], hits, notes) = guides(0, JITTER);
    let expected = [([0, 0], FAR), ([1, 1], 5.0), ([4, 4], 5.0), ([5, 5], FAR), ([2, 2], 7.0), ([6, 6], 9.0), ([7, 7], 5.0)];
    for (at, distance) in expected {
        assert_eq!(hits[point(at)], distance, "{at:?}");
    }
    assert!(!notes.stale && notes.grid == [SIDE; 2], "{notes:?}");
    assert!((0..2).all(|n| (notes.traced[n] - JITTER[n]).abs() < 1e-5), "{notes:?}");
    assert_eq!([normals[point([2, 2])][3], normals[point([6, 6])][3], normals[point([1, 1])][3]], [1.0, 0.0, 0.5]);
    assert!(specular[point([2, 2])][0] < 0.1 && specular[point([6, 6])][0] < 0.1 && specular[point([1, 1])][0] == 0.5);
    let behind = albedo[point([6, 6])][0];
    assert!(0.0 < behind && behind < 0.5, "{behind}");
    assert_eq!(albedo[point([2, 2])], [0.5; 4]);
}

#[test]
fn rays_of_another_picture_or_of_another_view_tell_no_distance() {
    for (since, shown) in [(1, JITTER), (0, [JITTER[0] + 0.1, JITTER[1]]), (0, JITTER.map(|side| -side))] {
        let ([normals, ..], hits, notes) = guides(since, shown);
        assert!(notes.stale, "{since} {shown:?}: {notes:?}");
        assert_eq!(hits[point([0, 0])], FAR);
        assert!(hits[1..].iter().all(|&hit| hit == 0.0), "{since} {shown:?}: {hits:?}");
        assert_eq!(normals[point([2, 2])][3], 0.5, "the water is not of this picture");
    }
}

#[test]
fn what_the_passes_note_is_where_the_shaders_write_it() {
    let places = [
        ("TRACE_JITTER", 36),
        ("TRACE_GRID", 100),
        ("COUNTS", 112),
        ("BLACK", 112),
        ("WITHOUT_WORD", 116),
        ("RESOLVED", 120),
        ("STALE", 124),
        ("AVERAGED", 128),
        ("AVERAGED_AGAIN", 132),
        ("COUNTS_END", 136),
        ("TOLD_JITTER", 136),
    ];
    for (name, at) in places {
        assert!(NOTES.contains(&format!("static const uint {name} = {at}u;")), "{name}");
    }
}

#[test]
fn beer_keeps_46_bytes_for_each_point_and_50_with_the_averages() {
    let needs = |program| Launch { program, words: [0; WORDS], reads: &[], writes: &[], raw: [0; 2], size: [1; 2] }.needs();
    for program in Program::ALL {
        let bytes_kept = if matches!(program, Program::Average | Program::Wider) { 50_000_000 } else { 46_000_000 };
        assert_eq!(bytes([1000, 1000], needs(program)), bytes_kept, "{program:?}");
    }
    assert_eq!([Kept::Averaged as usize, KEPT_WITHOUT_AVERAGES], [KEPT.len() - 1; 2]);
    assert_eq!(Program::ALL.map(|program| program as usize), std::array::from_fn(|n| n));
}

#[test]
fn the_averages_texture_comes_beside_the_others_and_only_when_asked_for() {
    let card = Card::of([8, 8]);
    let mut kept = Textures { size: [8, 8], each: Vec::new() };
    let mut after = |needs| {
        kept.grown(&card.bench.device, needs).expect("room");
        kept.each.iter().map(|texture| texture.as_raw()).collect::<Vec<_>>()
    };
    let without = after(KEPT_WITHOUT_AVERAGES);
    assert_eq!(without.len(), 11);
    let with = after(KEPT.len());
    assert_eq!((with.len(), &with[..11]), (12, &without[..]));
    assert_eq!(after(KEPT_WITHOUT_AVERAGES), with);
}
