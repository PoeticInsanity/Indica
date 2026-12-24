// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::super::title_image::{self, aims_at};
use super::*;

const NOW: usize = 0xABB_EF40;
const NUMBERS: usize = 5;
const NUMBERED: usize = 6;

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, most: usize) -> usize {
        (self.next() >> 16) as usize % most
    }

    fn one_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }

    fn unit(&mut self) -> f32 {
        self.below(1 << 20) as f32 / (1 << 20) as f32
    }

    fn between(&mut self, least: f32, most: f32) -> f32 {
        if self.one_in(24) { f32::from_bits(self.next() as u32) } else { least + self.unit() * (most - least) }
    }
}

struct City {
    groups: Vec<Box<Group>>,
    long: Vec<usize>,
    _kept: Vec<Box<dyn std::any::Any>>,
}

fn kept<T: 'static>(all: &mut Vec<Box<dyn std::any::Any>>, values: Vec<T>) -> *const T {
    let at = values.as_ptr();
    all.push(Box::new(values));
    at
}

fn city(dice: &mut Dice, groups: usize, most: usize, in_turns: usize) -> City {
    let mut city = City { groups: Vec::new(), long: Vec::new(), _kept: Vec::new() };
    for _ in 0..groups {
        let long = most / 2 + 1 + dice.below(most / 2);
        let all = &mut city._kept;
        let mut halves = |usual: &mut dyn FnMut(&mut Dice) -> u16| {
            let values: Vec<u16> = (0..long).map(|_| usual(dice)).collect();
            kept(all, values)
        };
        let speed = halves(&mut |dice| match (dice.below(100) < in_turns, dice.one_in(40)) {
            (true, _) => 1 + dice.below(0x7C00) as u16,
            (_, true) => 0x7C01 + dice.below(0x8000) as u16,
            _ => 0,
        });
        let [row, column] = std::array::from_fn(|_| halves(&mut |dice| dice.next() as u16));
        let picture = halves(&mut |dice| dice.next() as u16 | if dice.one_in(2) { MOVES_BY_ITSELF } else { 0 });
        let mut rest = [0u64; 21];
        rest[NUMBERS] =
            kept(all, (0..long).map(|_| if dice.one_in(3) { u32::MAX } else { dice.next() as u32 }).collect()) as u64;
        rest[NUMBERED] = (long / 2) as u64;
        city.groups.push(Box::new(Group {
            at: kept(all, (0..long).map(|_| std::array::from_fn(|_| dice.between(-4e3, 4e3))).collect()),
            _to_color: 1,
            color: kept(all, (0..long).map(|_| dice.next() as u32).collect()),
            _to_size: 1,
            size: kept(all, (0..long).map(|_| dice.between(0.0, 200.0)).collect()),
            _to_speed: [1; 5],
            speed,
            _to_row: 1,
            row,
            _to_column: 1,
            column,
            _to_picture: 1,
            picture,
            _to_kind: rest,
            kind: dice.next() as u16,
        }));
        city.long.push(long);
    }
    city
}

fn some_lights(dice: &mut Dice, city: &City, count: usize) -> Vec<Light> {
    let mut lights = Vec::with_capacity(count);
    while lights.len() < count {
        let group = dice.below(city.groups.len());
        for index in 0..city.long[group] {
            if lights.len() < count && !dice.one_in(3) {
                lights.push(Light {
                    group: &*city.groups[group],
                    color: if dice.one_in(3) { dice.next() as u32 } else { 0 },
                    index: index as u16,
                    strength: dice.next() as u8,
                    flags: dice.next() as u8 & !(if dice.one_in(4) { 0 } else { STILL }),
                });
            }
        }
    }
    lights
}

fn bytes(corners: &[Corner]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(corners.as_ptr().cast(), size_of_val(corners)) }
}

fn none(count: usize) -> Vec<Corner> {
    vec![Corner { at: [7.0; 3], color: 7, place: 7, picture: 7 }; count]
}

fn with_rounding_of(state: u32, run: impl FnOnce()) {
    let mut before = 0u32;
    unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut before) };
    unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &raw const state) };
    run();
    unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &raw const before) };
}

fn colored(dice: &mut Dice, base: usize) {
    let tints: [f32; 16] = std::array::from_fn(|k| if k < 8 { dice.unit() * 2.0 } else { dice.unit() - 0.5 });
    title_image::write(base + TINTS, unsafe { std::slice::from_raw_parts(tints.as_ptr().cast(), 64) });
    title_image::write(base + NOW, &(dice.next() as u32).to_le_bytes());
}

#[target_feature(enable = "f16c")]
fn through_a_number(half: u16) -> (bool, u32) {
    let number = _mm_cvtph_ps(_mm_cvtsi32_si128(half.into()));
    (_mm_cvtss_f32(number) > 0.0, _mm_cvtsi128_si32(_mm_cvtps_ph::<3>(number)) as u32)
}

#[test]
fn a_half_told_as_a_number_and_back_is_what_the_processor_makes_of_it() {
    assert!(eight_at_a_time_here());
    for half in 0..=u16::MAX {
        assert_eq!((shines_by_turns(half), told_as_a_number(half)), unsafe { through_a_number(half) }, "{half:#x}");
    }
}

#[test]
fn eight_at_a_time_the_far_lights_are_those_the_title_makes() {
    assert!(eight_at_a_time_here());
    let Some((base, _turn)) = title_image::mapped_without_running() else { return };
    let title_s: Each = unsafe { std::mem::transmute(base + EACH) };
    let mut dice = Dice(0x4DD_4340_C0DE);
    let (mut made, mut given) = (0, 0);
    for state in [0x1F80u32, 0x9FC0] {
        for round in 0..400 {
            let in_turns = [0, 5, 60][round % 3];
            let city = city(&mut dice, 1 + round % 7, 300, in_turns);
            let count = if round % 40 == 0 { 4029 } else { 1 + dice.below(70) };
            let lights = some_lights(&mut dice, &city, count);
            colored(&mut dice, base);
            let (mut title, mut ours) = (none(count + 1), none(count + 1));
            with_rounding_of(state, || unsafe {
                title_s(title.as_mut_ptr(), lights.as_ptr(), count as u32);
                let tints = Tints::read((base + TINTS) as *const [f32; 4]);
                given += by_eight(ours.as_mut_ptr(), lights.as_ptr(), count, &tints, title_s);
            });
            for (at, (title, ours)) in title.iter().zip(&ours).enumerate() {
                let light = lights.get(at).map(|light| (light.color, light.index, light.strength, light.flags));
                assert_eq!(
                    bytes(std::slice::from_ref(title)),
                    bytes(std::slice::from_ref(ours)),
                    "round {round}, light {at}: {light:?}"
                );
            }
            made += count;
        }
    }
    assert!(given > 1_000 && made > 60_000, "{given} of {made} left to the title");
    println!("{made} lights, {given} of them left to the title: every byte is the same");
}

#[test]
fn both_calls_of_the_title_come_to_ours_and_the_lights_we_leave_go_back_to_it() {
    let pages = [EACH, CALLS[0].0, TINTS, ONE_APART].map(|rva| {
        let page = rva & !0xFFF;
        page..page + 0x1000
    });
    let base = title_image::with_pages(pages[3].end, &pages);
    let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
    write(EACH, &EACH_BYTES);
    let marks = [0xC7, 0x01, 0x2A, 0, 0, 0, 0x48, 0x81, 0xC4, 0x28, 0x01, 0, 0];
    let leaves = [0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0xC3];
    write(EACH + EACH_BYTES.len(), &[&marks[..], &leaves[..]].concat());
    for (rva, call) in &CALLS {
        write(rva - 4, &[&[0x48, 0x83, 0xEC, 0x28], &call[..], &[0x48, 0x83, 0xC4, 0x28, 0xC3]].concat());
    }
    let (speed, still, picture) = ([0x3C00u16, 0, 0x3C00], [0u16; 3], [0u16, 0, MOVES_BY_ITSELF | 5]);
    let group = Group {
        at: [[1.0, 2.0, 3.0]; 3].as_ptr(),
        _to_color: 0,
        color: [0xFF00_0000u32; 3].as_ptr(),
        _to_size: 0,
        size: [1.0f32; 3].as_ptr(),
        _to_speed: [0; 5],
        speed: speed.as_ptr(),
        _to_row: 0,
        row: still.as_ptr(),
        _to_column: 0,
        column: still.as_ptr(),
        _to_picture: 0,
        picture: picture.as_ptr(),
        _to_kind: [0; 21],
        kind: 6,
    };
    let lights = [0u16, 1, 2].map(|index| Light { group: &group, color: 0, index, strength: 9, flags: 0 });
    let title_s_mark = f32::from_bits(0x2A);
    let run = |rva: usize| {
        let mut corners = none(3);
        let call: Each = unsafe { std::mem::transmute(base + rva - 4) };
        unsafe { call(corners.as_mut_ptr(), lights.as_ptr(), 3) };
        [0, 1, 2].map(|at| (corners[at].at[0], corners[at].picture))
    };
    for (rva, _) in &CALLS {
        assert_eq!(run(*rva), [(title_s_mark, 7), (7.0, 7), (7.0, 7)]);
    }
    unsafe { place(base) }.expect("placed");
    for (rva, _) in &CALLS {
        assert_eq!(run(*rva), [(title_s_mark, 0x8000), (1.0, 0xBFFF), (1.0, 0x8005)]);
    }
    write(ONE_APART, &[1]);
    assert_eq!(run(CALLS[0].0), [(title_s_mark, 7), (7.0, 7), (7.0, 7)]);
    assert!(unsafe { place(base) }.is_err());
}

#[test]
fn the_places_in_the_title_are_the_right_ones() {
    title_image::assert_holds(EACH, &EACH_BYTES);
    for (rva, call) in &CALLS {
        assert_eq!(aims_at(*rva, call, 1, 0), EACH);
        title_image::assert_holds(*rva, call);
    }
    title_image::assert_aims(&[
        (TINTS + 16, 0x4DD_43B1, 0),
        (TINTS, 0x4DD_43B9, 0),
        (TINTS, 0x4DD_44D6, 0),
        (ONE_APART, 0x4DD_4823, 0),
        (NOW, 0x4DD_4842, 0),
    ]);
    assert_eq!(title_image::BUILD, IMAGE);
}

#[test]
fn the_switch_is_off_unless_asked_for() {
    assert!(["1", "on", " ON ", "true", "yes"].iter().all(|on| requested(Some(on))));
    assert!(!requested(None) && ["", "0", "off", "2"].iter().all(|off| !requested(Some(off))));
}

#[test]
#[ignore = "a measure of time, to run alone"]
fn what_a_far_light_costs() {
    let Some((base, _turn)) = title_image::mapped_without_running() else { return };
    let title_s: Each = unsafe { std::mem::transmute(base + EACH) };
    let mut dice = Dice(0x4DD_4340_C0DE);
    colored(&mut dice, base);
    let tints = unsafe { Tints::read((base + TINTS) as *const [f32; 4]) };
    let elsewhere = vec![1u8; 192 << 20];
    for (groups, most, in_turns) in [(260, 700, 0), (260, 700, 10), (6000, 30, 0), (6000, 30, 10)] {
        let city = city(&mut dice, groups, most, in_turns);
        let lights = some_lights(&mut dice, &city, 22 * 4029);
        let mut out = none(lights.len());
        for cold in [false, true] {
            let mut spent = [const { Vec::new() }; 2];
            for round in 0..24 {
                if cold {
                    std::hint::black_box(elsewhere.iter().step_by(64).map(|&b| u64::from(b)).sum::<u64>());
                }
                let from = Instant::now();
                for (piece, out) in lights.chunks(4029).zip(out.chunks_mut(4029)) {
                    unsafe {
                        if round % 2 == 0 {
                            title_s(out.as_mut_ptr(), piece.as_ptr(), piece.len() as u32);
                        } else {
                            by_eight(out.as_mut_ptr(), piece.as_ptr(), piece.len(), &tints, title_s);
                        }
                    }
                }
                spent[round % 2].push(from.elapsed().as_secs_f64() * 1e9 / lights.len() as f64);
            }
            let [title, ours] = spent.map(|mut spent| {
                spent.sort_by(f64::total_cmp);
                (spent[0], spent[spent.len() / 2])
            });
            println!(
                "groups of {most} at most, {in_turns} % shine by turns, memory {}: the title {:.1} ns a light ({:.1} at best), ours {:.1} ({:.1})",
                if cold { "read again" } else { "at hand" },
                title.1,
                title.0,
                ours.1,
                ours.0
            );
        }
    }
}
