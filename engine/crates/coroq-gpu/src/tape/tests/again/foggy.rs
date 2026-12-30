// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lit::{
    APART_IN, EYE_BYTES, FAR, KEEPS, LEFT_OF_IT, NEAR, R32_FLOAT, R32_UINT, RAW, ROW, TABLE_OF_ALL, VIEWS_OF_ONE, WIDE, a_step_aside,
    counting_by, eye,
};
use super::*;
use crate::host::middle::fog::rests::{self, Fog};
use crate::host::middle::{CAMERA_FOR_TEST, MOVES_FOR_TEST, fog, kept_for_test};
use crate::presentation::middle_image::{self, Player};
use crate::submission::list::notes;

const MADE_AGAIN: &str = "draw an image in the middle after each, its fog made again";
const CARRIED: &str = "draw an image in the middle after each, its fog carried over";
const MADE_TWICE: &str = "draw an image in the middle after each, its fog carried over, a part of it made twice in some";
const NOT_FOLLOWED: &str = "draw an image in the middle after each, its fog carried over, a view of it gone in some";
const TOLD_APART: &str = "draw an image in the middle after each, its fog carried over, nothing known of the camera";
const SIDE_BY_SIDE: &str = "draw an image in the middle after each, its fog carried over, what is kept of a point side by side";

const AT_REST: &str = "draw each image once, its fog at rest in some";
const AT_REST_AND_APART: &str = "draw each image once, its fog at rest in some, a view of it gone in others";
const TURNED: &str = "draw an image in the middle after some, the fog at rest in others while there is none";
const TURNED_UNDER_WAY: &str = "draw an image in the middle after some, turned on while the calls of one may still be carried out";
const FOLLOWED_BY_ONE: [u64; 4] = [0, 1, 4, 9];
const TURNED_ON_LATE: u64 = 8;

const R10G10B10A2_UNORM: u32 = 24;
const R11G11B10_FLOAT: u32 = 26;

const PICTURE: [u32; 3] = [WIDE, 16, 1];
const CELLS: [u32; 3] = [WIDE, 8, 24];
const AS_FAR: u32 = 8;
const SHARES: f32 = 1023.0;
const NUMBERS: [(usize, f32); 2] = [(0x1b8, WIDE as f32), (0x1bc, PICTURE[1] as f32)];
const NUMBERS_BYTES: u64 = 3424;

const EYE_AT: u64 = 0x400;
const BRIGHTENED_AT: u64 = 0x800;
const AWAY_AT: u64 = 0x900;
const WANTED_AT: u64 = 0xa00;
const NUMBERS_AT: u64 = 0x1000;
const DEPTHS_AT: u64 = 0x2000;
const PICTURES_AT: u64 = 0x2_0000;
const VOLUMES_AT: u64 = 0x4_0000;
const PATTERNS: u64 = 4;
const LAUNCHES: usize = 3;
const INDIRECT: usize = 1;

const PICTURES: usize = 6;
const GLOW: usize = PICTURES + 1;
const WRITTEN: usize = PICTURES + 2;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if role == SIDE_BY_SIDE {
        child.env("COROQ_MIDDLE_IMAGE_SIDE_BY_SIDE", "1");
    }
    if [CARRIED, MADE_TWICE, NOT_FOLLOWED, TOLD_APART, TURNED, TURNED_UNDER_WAY, SIDE_BY_SIDE].contains(&role) {
        child.env(SWITCH, "moved").env(KEEPS, "fog");
    } else if role == MADE_AGAIN {
        child.env(SWITCH, "moved").env(KEEPS, "");
    } else if rests(role) {
        child.env(SWITCH, "0");
    }
    if turned_on_late(role) {
        child.env("COROQ_MIDDLE_IMAGE_FOG_RESTS", "1");
    }
}

fn rests(role: &str) -> bool {
    [AT_REST, AT_REST_AND_APART].contains(&role)
}

fn turned_on_late(role: &str) -> bool {
    [TURNED, TURNED_UNDER_WAY].contains(&role)
}

fn chosen(image: u64) -> Fog {
    match image {
        2 | 5 | 9 | 11 => Fog::Keeps,
        7 => Fog::Runs,
        _ => Fog::Rests,
    }
}

fn turns_with(image: u64) -> Fog {
    let followed = FOLLOWED_BY_ONE.contains(&image);
    middle_image::turn(if followed { Player::Always } else { Player::Never });
    match image {
        _ if !rests::may_rest() => Fog::Off,
        2 | 6 | 10 => Fog::Keeps,
        _ => Fog::Rests,
    }
}

fn farthest() -> f32 {
    FAR * SHARES / ((10.0 * (AS_FAR as f32 + 0.5) / CELLS[2] as f32).exp2() - 1.0)
}

fn as_told() -> String {
    format!("{:?}", Some(farthest().round()))
}

fn numbers() -> Vec<u8> {
    let cells = (0..3).map(|n| (0x1d0 + 4 * n, CELLS[n] as f32));
    let told = [(0x258, SHARES), (0x25c, 0.1), (0x404, 10.0), (0x408, 1.0 / SHARES), (0x4b4, farthest())];
    let mut bytes = vec![0; NUMBERS_BYTES as usize];
    for (at, value) in NUMBERS.into_iter().chain(cells).chain(told) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn pattern(of: usize, image: u64, [x, y, z]: [u32; 3]) -> u32 {
    let turn = (image % PATTERNS) as u32;
    let [r, g, b] = [256 + 3 * x, 256 + 8 * y + z, 256 + 40 * turn + of as u32];
    match of {
        GLOW => (15 << 6 | x) | (15 << 6 | 4 * y + z % 4) << 11 | (15 << 5 | 4 * turn + z % 4) << 22,
        1 | 3 | 5 => r | g << 9 | b << 18 | 16 << 27,
        _ => r | g << 10 | b << 20 | 3 << 30,
    }
}

fn read_as(of: usize, word: u32) -> [f64; 3] {
    let (by, most) = if of % 2 == 1 { (9, 512.0) } else { (10, 1023.0) };
    let scale = if of % 2 == 1 { 2f64.powi((word >> 27) as i32 - 16) } else { 1.0 };
    std::array::from_fn(|n| f64::from(word >> (by * n as u32) & ((1 << by) - 1)) * scale / most)
}

fn glows_as(word: u32) -> [f64; 3] {
    let value = |at: u32, bits: u32| {
        let (part, power) = (word >> at & ((1 << bits) - 1), word >> (at + bits) & 31);
        (1.0 + f64::from(part) / f64::from(1 << bits)) * 2f64.powi(power as i32 - 15)
    };
    [value(0, 6), value(11, 6), value(22, 5)]
}

fn as_seen(of: usize, word: u32, [x, y]: [u32; 2]) -> [f64; 3] {
    let across = |at: u32, all: u32| (2.0 * f64::from(at) + 1.0) / f64::from(all) - 1.0;
    let (x, y, aside) = (across(x, WIDE), across(y, PICTURE[1]), 2.0 * f64::from(LEFT_OF_IT) / f64::from(WIDE));
    let length = |x: f64| (x * x + y * y + 1.0).sqrt();
    let nearer = length(x) / length(x + aside);
    read_as(of, word).map(|value| if of % 2 == 1 { value * nearer } else { value.powf(nearer) })
}

struct Texture {
    is: This,
    format: u32,
    size: [u32; 3],
}

impl Texture {
    fn new(format: u32, size: [u32; 3], flags: u32) -> Texture {
        let shape = shaped([size[0], size[1], 1], 1, format, flags);
        let deep = size[2] as u16;
        Texture { is: committed(&if deep > 1 { shape.in_depth(deep, 1) } else { shape }), format, size }
    }

    fn bytes(&self) -> u64 {
        ROW * u64::from(self.size[1]) * u64::from(self.size[2])
    }

    fn texels(&self) -> impl Iterator<Item = [u32; 3]> + use<> {
        let [width, height, deep] = self.size;
        (0..deep).flat_map(move |z| (0..height).flat_map(move |y| (0..width).map(move |x| [x, y, z])))
    }
}

struct Foggy {
    images: Images,
    views: This,
    launches: [This; LAUNCHES],
    dispatches: This,
    numbers: This,
    all: Vec<Texture>,
}

impl Foggy {
    fn new() -> Foggy {
        let images = Images::new();
        let pictures = [R10G10B10A2_UNORM, R32_UINT].repeat(PICTURES / 2).into_iter().map(|format| Texture::new(format, PICTURE, STORES));
        let volumes = [R10G10B10A2_UNORM, R11G11B10_FLOAT].map(|format| Texture::new(format, CELLS, STORES));
        let foggy = Foggy {
            images,
            views: descriptor_heap(0, (2 * LAUNCHES as u64 * VIEWS_OF_ONE) as u32, true),
            launches: [1, 2, 3].map(|by| compute_pipeline(&counting_by(by))),
            dispatches: command_signature(2, 3),
            numbers: committed(&bytes(NUMBERS_BYTES)),
            all: pictures.chain(volumes).chain([R32_FLOAT; 2].map(|format| Texture::new(format, PICTURE, 0))).collect(),
        };
        (0..2 * LAUNCHES).for_each(|n| foggy.described(n));
        foggy.given();
        foggy
    }

    fn table(&self, set: usize, slot: usize) -> u64 {
        slots(self.views) + (set as u64 * VIEWS_OF_ONE + slot as u64 * TABLE_OF_ALL) * VIEW
    }

    fn described(&self, set: usize) {
        let (n, one_gone) = (set % LAUNCHES, set >= LAUNCHES);
        let places = &fog::for_test::launches()[n].places;
        let place_of = |(slot, entry): (usize, u64)| self.table(set, slot) + entry * VIEW;
        let writes = [&self.all[PICTURES..PICTURES + 1], &self.all[..PICTURES], &self.all[GLOW..WRITTEN]][n];
        let there = places.writes.len() - usize::from(one_gone);
        places.writes.iter().zip(writes).take(there).for_each(|(&place, texture)| stored_view(texture.is, place_of(place)));
        places.reads.iter().zip(&self.all[WRITTEN..]).for_each(|(&place, texture)| shown_view(texture.is, place_of(place)));
        let (buffer, [through, grid]) = (self.images.buffer as u64, [places.seen[0].0, places.seen[1].0]);
        call(device(), 18, [buffer, at(&[RAW | 1 << 32, 0x1688, EYE_AT / 4, EYE_BYTES / 4, 1]), place_of(through)]);
        call(device(), 17, [at(&[address(self.numbers), NUMBERS_BYTES]), place_of(grid)]);
        let more = fog::for_test::at_rest()[n].places.seen.iter().skip(places.seen.len());
        for (&(place, bytes), told) in more.zip([BRIGHTENED_AT, AWAY_AT]) {
            call(device(), 17, [at(&[START as u64 + told, bytes.next_multiple_of(256)]), place_of(place)]);
        }
        call(device(), 19, [buffer, 0, at(&[1 << 32, counted_by(n) / 4, 1 | 4 << 32, 0, 0]), self.table(set, 0)]);
    }

    fn given(&self) {
        let memory = START as u64;
        write(memory + EYE_AT, &eye());
        write(memory + BRIGHTENED_AT, &[1.0f32, 1.5]);
        write(memory + AWAY_AT + 0xc0, &[-120.0f32, 35.0, -8.0]);
        write(memory + WANTED_AT, &[1u32, 1, 1]);
        write(memory + NUMBERS_AT, &numbers());
        for (n, texture) in self.all.iter().enumerate() {
            assert_eq!(ROW, 4 * u64::from(texture.size[0]));
            for image in 0..if n < WRITTEN { PATTERNS } else { 1 } {
                let texel = |at: [u32; 3]| match n {
                    ..WRITTEN => pattern(n, image, at),
                    WRITTEN => FAR.to_bits(),
                    _ => if at[0] < WIDE / 2 { -NEAR } else { FAR }.to_bits(),
                };
                let texels: Vec<u32> = texture.texels().map(texel).collect();
                write(memory + self.from_of(n, image), &texels);
            }
        }
        fed_heap::written(START, LEN, Event::WriteBack);
    }

    fn from_of(&self, n: usize, image: u64) -> u64 {
        let (first, of, image) = match n {
            ..PICTURES => (PICTURES_AT, n, image % PATTERNS),
            ..WRITTEN => (VOLUMES_AT, n - PICTURES, image % PATTERNS),
            _ => (DEPTHS_AT, n - WRITTEN, 0),
        };
        let each = if n < WRITTEN { PATTERNS } else { 1 };
        first + (of as u64 * each + image) * self.all[n].bytes()
    }

    fn filled(&self, list: This, n: usize, image: u64) {
        let Texture { is, format, size: [width, height, deep] } = self.all[n];
        let pair = |low: u32, high: u32| u64::from(low) | u64::from(high) << 32;
        let from = [self.images.buffer as u64, 1, self.from_of(n, image), pair(format, width), pair(height, deep), ROW];
        call(list, 16, [at(&[is as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(&from), 0]);
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        call(list, 15, [self.numbers as u64, 0, self.images.buffer as u64, NUMBERS_AT, NUMBERS_BYTES]);
        for (n, texture) in self.all.iter().enumerate() {
            turned(list, texture.is, COMMON, COPIED_INTO);
            self.filled(list, n, 0);
            turned(list, texture.is, COPIED_INTO, if n < WRITTEN { STORED } else { READ });
        }
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn runs(&self, list: This, n: usize, set: usize) {
        call(list, 25, [self.launches[n] as u64]);
        crate::submission::tablefill::filled(self.table(set, 0), at(&ONE_STORED));
        (0..2).for_each(|slot| _ = call(list, 35, [slot as u64, self.table(set, slot)]));
        if n == INDIRECT {
            listed(list, 59, [self.dispatches as u64, 1, self.images.buffer as u64, WANTED_AT, 0, 0]);
        } else {
            call(list, 14, [1, 1, 1]);
        }
        passed(list, [SHADERS, SHADERS, STORING, STORING]);
    }

    fn recorded(&self, list: This, image: u64, role: &str) {
        rests::choose(if turned_on_late(role) { turns_with(image) } else { chosen(image) });
        for (n, texture) in self.all[..WRITTEN].iter().enumerate() {
            turned(list, texture.is, STORED, COPIED_INTO);
            self.filled(list, n, image);
            turned(list, texture.is, COPIED_INTO, STORED);
        }
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        for n in 0..LAUNCHES {
            let apart = |of: &str| role == of && apart_in(image) == Some(n);
            let set = if apart(NOT_FOLLOWED) || apart(AT_REST_AND_APART) { LAUNCHES + n } else { n };
            (0..if apart(MADE_TWICE) { 2 } else { 1 }).for_each(|_| self.runs(list, n, set));
        }
        if turned_on_late(role) && image == TURNED_ON_LATE {
            if role == TURNED {
                notes::all_done();
            }
            middle_image::turn(Player::Always);
        }
    }

    fn words(&self, of: usize) -> Vec<u32> {
        let texture = &self.all[of];
        let words: Vec<u32> = texels(texture.is).chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().expect("a word"))).collect();
        assert_eq!(words.len(), texture.size.iter().product::<u32>() as usize);
        words
    }

    fn made_in(&self, of: usize, image: u64) -> Option<u64> {
        let words = self.words(of);
        let read = |word| if of == GLOW { glows_as(word) } else { read_as(of, word) };
        let there = |[x, y, _]: [u32; 3]| y < self.all[of].size[1] - 1 && x % (WIDE / 2) < WIDE / 2 - LEFT_OF_IT;
        let near = |word, from, at| {
            let both = read(word).into_iter().zip(read(pattern(of, from, at)));
            both.into_iter().all(|(one, other)| (one - other).abs() < 0.0025)
        };
        let looked_at: Vec<_> = self.all[of].texels().zip(words).filter(|(at, _)| there(*at)).collect();
        let made = |from: u64| looked_at.iter().all(|&(at, word)| near(word, from, at));
        (1..=image).rev().take(PATTERNS as usize).find(|&from| made(from))
    }

    fn aside(&self, of: usize, image: u64) -> Option<u32> {
        let [width, height, deep] = self.all[of].size;
        let words = self.words(of);
        let (z, half) = (if deep > 1 { AS_FAR } else { 0 }, WIDE / 2 - LEFT_OF_IT);
        let compared = || (0..height).flat_map(|y| (0..half).chain(WIDE / 2..WIDE / 2 + half).map(move |x| (x, y)));
        let there = |x: u32, y: u32| words[((z * height + y) * width + x) as usize];
        let carried = |by: u32, x: u32, y: u32| {
            let wanted = as_seen(of, pattern(of, image, [x + by, y, z]), [x, y]);
            read_as(of, there(x, y)).into_iter().zip(wanted).all(|(there, wanted)| (there - wanted).abs() < 0.0025)
        };
        let as_it_was = || compared().all(|(x, y)| there(x, y) == pattern(of, image, [x, y, z]));
        if as_it_was() {
            return Some(0);
        }
        (1..=LEFT_OF_IT).find(|&by| of < PICTURES && compared().all(|(x, y)| carried(by, x, y)))
    }
}

fn reaches(told: &str) -> Option<&str> {
    told.lines().find_map(|line| line.split_once("the volume reaches ")).map(|(_, reach)| reach)
}

fn counted_by(launch: usize) -> u64 {
    OWN + 0x100 * launch as u64
}

fn apart_in(image: u64) -> Option<usize> {
    APART_IN.clone().position(|apart| apart == image)
}

fn foggy(role: &str) {
    if rests(role) || turned_on_late(role) {
        rests::asks();
    }
    let scene = Foggy::new();
    crate::pipeline::wait_until_all_made();
    for (n, launch) in scene.launches.into_iter().enumerate() {
        let program = crate::pipeline::program_hashes(launch).next().expect("a program").to_owned();
        kept_for_test(&program, "fog");
        fog::for_test::foggy(&program, n);
    }
    MOVES_FOR_TEST.set(|_, _| Vec::new()).expect("set once");
    if role != TOLD_APART {
        CAMERA_FOR_TEST.set(a_step_aside).expect("set once");
    }
    let host = crate::host::host().expect("a card");
    scene.begun();
    let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
    let said = |image: u64| {
        let aside = (0..WRITTEN).map(|of| {
            let carried = !rests(role) && (!turned_on_late(role) || FOLLOWED_BY_ONE.contains(&image));
            let by = if carried { scene.aside(of, image).map(u64::from) } else { scene.made_in(of, image) };
            by.map_or("elsewhere".to_owned(), |by| by.to_string())
        });
        let word = |at: u64| read_back(host, &card, &heap.buffer, heap.offset_in(START as u64 + at).expect("inside"), 1)[0];
        let runs = (0..LAUNCHES).map(|n| (word(counted_by(n)) / ((n as u32 + 1) * LANES_IN_A_GROUP)).to_string());
        println!("image {image} ends with sums {} after {}", aside.collect::<Vec<_>>().join(" "), runs.collect::<Vec<_>>().join(" "));
    };
    scene.images.all(|list, image| scene.recorded(list, image, role), said);
    println!("the volume reaches {:?}", fog::for_test::reach());
    host.log_messages();
}

#[test]
fn the_fog_goes_with_the_camera_and_is_made_once() {
    if let Some((role, _)) = role() {
        foggy(&role);
        return;
    }
    let roles = [ONCE, MADE_AGAIN, CARRIED, SIDE_BY_SIDE, MADE_TWICE, NOT_FOLLOWED, TOLD_APART];
    let told = told_by("foggy::the_fog_goes_with_the_camera_and_is_made_once", roles);
    let wanted = |carried: &dyn Fn(u64) -> bool, runs: &dyn Fn(u64) -> [u64; LAUNCHES]| -> Vec<String> {
        let of = |image: u64| {
            let runs = (1..=image).map(runs).fold([0; LAUNCHES], |sum, runs| std::array::from_fn(|n| sum[n] + runs[n]));
            let aside = |of: usize| if carried(image) && of < PICTURES { LEFT_OF_IT } else { 0 }.to_string();
            let asides: Vec<String> = (0..WRITTEN).map(aside).collect();
            format!("{} after {}", asides.join(" "), runs.map(|runs| runs.to_string()).join(" "))
        };
        (1..=ONE_AT_A_TIME).chain([IMAGES]).map(of).collect()
    };
    let whole = |image: u64| apart_in(image).is_none();
    let twice = |image: u64| std::array::from_fn(|n| if apart_in(image) == Some(n) { 4 } else { 2 });
    let each = [
        wanted(&|_| false, &|_| [1; LAUNCHES]),
        wanted(&|_| false, &|_| [2; LAUNCHES]),
        wanted(&|_| true, &|_| [1; LAUNCHES]),
        wanted(&|_| true, &|_| [1; LAUNCHES]),
        wanted(&whole, &|image| if whole(image) { [1; LAUNCHES] } else { twice(image) }),
        wanted(&whole, &|image| if whole(image) { [1; LAUNCHES] } else { [2; LAUNCHES] }),
        wanted(&|_| false, &|_| [2; LAUNCHES]),
    ];
    for ((role, told), wanted) in roles.iter().zip(&told).zip(&each) {
        assert_eq!(&ends(told), wanted, "{role}");
        without_a_fault(told);
    }
    let again = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, again, again, again, again, again, again]);
    let [once, _, carried, side_by_side, ..] = told.each_ref().map(|told| reaches(told));
    let as_told = as_told();
    assert_eq!([once, carried, side_by_side], [Some("None"), Some(&*as_told), Some(&*as_told)], "how far the title's volume goes");
}

#[test]
fn the_fog_at_rest_is_the_one_of_the_image_that_kept_it() {
    if let Some((role, _)) = role() {
        foggy(&role);
        return;
    }
    let roles = [AT_REST, AT_REST_AND_APART];
    let told = told_by("foggy::the_fog_at_rest_is_the_one_of_the_image_that_kept_it", roles);
    let wanted = |of: [[u64; 2]; ONE_AT_A_TIME as usize + 1]| {
        let each = |of: u64, many: usize| vec![of.to_string(); many].join(" ");
        of.map(|[made_in, runs]| format!("{} after {}", each(made_in, WRITTEN), each(runs, LAUNCHES)))
    };
    let each = [
        wanted([[1, 1], [2, 2], [2, 2], [2, 2], [5, 3], [5, 3], [11, 7]]),
        wanted([[1, 1], [2, 2], [2, 2], [4, 3], [5, 4], [6, 5], [11, 9]]),
    ];
    for ((role, told), wanted) in roles.iter().zip(&told).zip(&each) {
        assert_eq!(ends(told), wanted, "{role}");
        without_a_fault(told);
        assert_eq!(images_drawn_again(told), 0, "{role}");
        assert_eq!(reaches(told), Some(as_told().as_str()), "{role}: how far the title's volume goes");
    }
}

#[test]
fn the_fog_rests_while_the_player_wants_no_image_in_the_middle() {
    if let Some((role, _)) = role() {
        foggy(&role);
        return;
    }
    let test = "foggy::the_fog_rests_while_the_player_wants_no_image_in_the_middle";
    let [turned, under_way] = told_by(test, [TURNED, TURNED_UNDER_WAY]);
    let carried = |runs: u64| (0..WRITTEN).map(|of| if of < PICTURES { LEFT_OF_IT } else { 0 }).map(|by| (by.to_string(), runs)).collect();
    let made_in = |image: u64, runs: u64| vec![(image.to_string(), runs); WRITTEN];
    let wanted = |made_as_it_is_turned_on: u64| {
        let each: [Vec<(String, u64)>; ONE_AT_A_TIME as usize + 1] =
            [carried(1), made_in(2, 2), made_in(2, 2), carried(3), made_in(5, 4), made_in(6, 5), made_in(10, 7 + made_as_it_is_turned_on)];
        each.map(|all| {
            let runs = vec![all[0].1.to_string(); LAUNCHES].join(" ");
            format!("{} after {runs}", all.into_iter().map(|(by, _)| by).collect::<Vec<_>>().join(" "))
        })
    };
    let followed = FOLLOWED_BY_ONE.len() as u64;
    assert_eq!(ends(&turned), wanted(u64::from(super::in_groups())));
    assert_eq!(images_drawn_again(&turned), followed);
    let told = ends(&under_way);
    let made_once_at_most = (0..=1).find(|&made| told == wanted(made));
    let made = made_once_at_most.unwrap_or_else(|| panic!("other pictures, or made more than once as it is turned on: {told:?}"));
    assert!((followed..=followed + made).contains(&images_drawn_again(&under_way)), "an image in the middle whose fog was not made");
    [&turned, &under_way].into_iter().for_each(|told| without_a_fault(told));
}
