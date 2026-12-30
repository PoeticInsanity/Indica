// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lit::{
    APART_IN, EYE_BYTES, FAR, KEEPS, LEFT_OF_IT, NEAR, R32_FLOAT, RAW, ROW, TABLE_OF_ALL, VIEWS_OF_ONE, WIDE, a_step_aside, counting_by, eye,
    half_bits,
};
use super::*;
use crate::host::middle::{CAMERA_FOR_TEST, MOVES_FOR_TEST, far, stands_for_the_title_s_for_test};
use crate::presentation::upscale::rr::bench::half;

const FAR_SHADOWS: &str = "COROQ_MIDDLE_IMAGE_FAR_SHADOWS";

const TRACED_AGAIN: &str = "draw an image in the middle after each, its far shadows traced again";
const TAKEN_OVER: &str = "draw an image in the middle after each, its far shadows carried over";
const IN_ANOTHER_ORDER: &str = "draw an image in the middle after each, its far shadows carried over, found in another order in some";

const R16_FLOAT: u32 = 54;
const R16_UINT: u32 = 57;
const LOW: u32 = WIDE / 2;
const EYE_AT: u64 = 0x1000;
const COUNTER_AT: u64 = 0x2000;
const COUNTER_BYTES: u64 = 0x800;
const DEPTH_AT: u64 = 0x1_0000;
const PATTERNS_AT: [u64; 2] = [0x2_0000, 0x4_0000];
const PATTERN: u64 = ROW * LOW as u64;
const PATTERNS: u64 = 4;
const COUNTED_AT: u64 = OWN;
const SUNS: usize = 4;
const LAMPS: usize = 4;
const PROGRAMS: usize = 5;
const TIMES: u32 = 5;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [TRACED_AGAIN, TAKEN_OVER, IN_ANOTHER_ORDER].contains(&role) {
        child.env(SWITCH, "moved").env(KEEPS, "").env(FAR_SHADOWS, if role == TRACED_AGAIN { "0" } else { "1" });
    }
}

struct Distant {
    images: Images,
    views: This,
    programs: [This; PROGRAMS],
    depth: This,
    shown: [This; 2],
}

fn light(image: u64, x: u32) -> f64 {
    f64::from(40 + 6 * x + 3 * (image % PATTERNS) as u32) / 255.0
}

fn said(of: usize, image: u64, x: u32) -> u16 {
    let light = light(image, x);
    if of == 0 { (TIMES << 8) as u16 | (255.0 * light + 0.5) as u16 } else { half_bits(light as f32) }
}

impl Distant {
    fn new() -> Distant {
        let texture = |format: u32, side: u32, flags: u32| committed(&shaped([side, side, 1], 1, format, flags));
        let distant = Distant {
            images: Images::new(),
            views: descriptor_heap(0, (PROGRAMS as u64 * VIEWS_OF_ONE) as u32, true),
            programs: std::array::from_fn(|n| compute_pipeline(&counting_by(1 + n as u32))),
            depth: texture(R32_FLOAT, WIDE, 0),
            shown: [R16_UINT, R16_FLOAT].map(|format| texture(format, LOW, STORES)),
        };
        (0..PROGRAMS).for_each(|n| distant.described(n));
        distant.given();
        distant
    }

    fn buffer(&self) -> u64 {
        self.images.buffer as u64
    }

    fn table(&self, program: usize, slot: usize) -> u64 {
        slots(self.views) + (program as u64 * VIEWS_OF_ONE + slot as u64 * TABLE_OF_ALL) * VIEW
    }

    fn counted_at(n: usize) -> u64 {
        COUNTED_AT + 0x40 * n as u64
    }

    fn described(&self, n: usize) {
        let counted = [1 << 32, Distant::counted_at(n) / 4, 1 | 4 << 32, 0, 0];
        call(device(), 19, [self.buffer(), 0, at(&counted), self.table(n, 0)]);
        let of = usize::from(n == LAMPS);
        let launch = &far::for_test::launches()[of];
        let place_of = |(slot, entry): (usize, u64)| self.table(n, slot) + entry * VIEW;
        shown_view(self.depth, place_of(launch.places.reads[0]));
        stored_view(self.shown[of], place_of(launch.places.writes[0]));
        for (&(place, _), (from, bytes)) in launch.places.seen.iter().zip([(EYE_AT, EYE_BYTES), (COUNTER_AT, COUNTER_BYTES)]) {
            let raw = [RAW | 1 << 32, 0x1688, from / 4, bytes / 4, 1];
            call(device(), 18, [self.buffer(), at(&raw), place_of(place)]);
        }
    }

    fn pattern_at(of: usize, image: u64) -> u64 {
        PATTERNS_AT[of] + image % PATTERNS * PATTERN
    }

    fn given(&self) {
        let memory = START as u64;
        write(memory + EYE_AT, &eye());
        let line = vec![NEAR / FAR; WIDE as usize];
        (0..u64::from(WIDE)).for_each(|y| write(memory + DEPTH_AT + y * ROW, &line));
        for (of, image) in (0..2).flat_map(|of| (0..PATTERNS).map(move |image| (of, image))) {
            let line: Vec<u16> = (0..LOW).map(|x| said(of, image, x)).collect();
            (0..u64::from(LOW)).for_each(|y| write(memory + Distant::pattern_at(of, image) + y * ROW, &line));
        }
        fed_heap::written(START, LEN, Event::WriteBack);
    }

    fn filled(&self, list: This, texture: This, (format, side): (u32, u32), from: u64) {
        let from = [self.buffer(), 1, from, u64::from(format) | u64::from(side) << 32, u64::from(side) | 1 << 32, ROW];
        call(list, 16, [at(&[texture as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(&from), 0]);
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        turned(list, self.depth, COMMON, COPIED_INTO);
        self.filled(list, self.depth, (R32_FLOAT, WIDE), DEPTH_AT);
        turned(list, self.depth, COPIED_INTO, READ);
        self.shown.iter().for_each(|&texture| turned(list, texture, COMMON, STORED));
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn runs(&self, list: This, n: usize) {
        call(list, 25, [self.programs[n] as u64]);
        crate::submission::tablefill::filled(self.table(n, 0), at(&ONE_STORED));
        (0..2).for_each(|slot| _ = call(list, 35, [slot as u64, self.table(n, slot)]));
        call(list, 14, [1, 1, 1]);
        passed(list, [SHADERS, SHADERS, STORING, STORING]);
    }

    fn recorded(&self, list: This, image: u64, role: &str) {
        for (of, format) in [R16_UINT, R16_FLOAT].into_iter().enumerate() {
            turned(list, self.shown[of], STORED, COPIED_INTO);
            self.filled(list, self.shown[of], (format, LOW), Distant::pattern_at(of, image));
            turned(list, self.shown[of], COPIED_INTO, STORED);
        }
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        self.runs(list, LAMPS);
        let turned_round = role == IN_ANOTHER_ORDER && APART_IN.contains(&image);
        (0..SUNS).for_each(|n| self.runs(list, if turned_round { SUNS - 1 - n } else { n }));
    }

    fn moved(&self, of: usize, image: u64) -> &'static str {
        let read = texels(self.shown[of]);
        let words: Vec<u16> = read.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(words.len(), (LOW * LOW) as usize);
        let by = LEFT_OF_IT / 2;
        let between = |x: u32| {
            let each = [x + by, x + by + 1].map(|x| light(image, x));
            if of == 0 { (each.map(|v| v * v).iter().sum::<f64>() / 2.0).sqrt() } else { each.iter().sum::<f64>() / 2.0 }
        };
        let is = |word: u16, wanted: f64| match of {
            0 => u32::from(word >> 8) == TIMES && (f64::from(word & 255) - 255.0 * wanted).abs() < 1.1,
            _ => (f64::from(half(word)) - wanted).abs() < 1.1 / 255.0,
        };
        let all = |wanted: &dyn Fn(u32) -> f64| {
            (0..LOW).all(|y| (0..LOW - by - 1).all(|x| is(words[(y * LOW + x) as usize], wanted(x))))
        };
        if all(&|x| light(image, x)) { "as they were" } else if all(&between) { "moved" } else { "elsewhere" }
    }
}

fn distant(role: &str) {
    let scene = Distant::new();
    crate::pipeline::wait_until_all_made();
    for (program, of_the_title) in scene.programs.iter().zip(far::for_test::programs()) {
        let program = crate::pipeline::program_hashes(*program).next().expect("a program").to_owned();
        stands_for_the_title_s_for_test(&program, of_the_title);
    }
    MOVES_FOR_TEST.set(|_, _| Vec::new()).expect("set once");
    CAMERA_FOR_TEST.set(a_step_aside).expect("set once");
    let host = crate::host::host().expect("a card");
    scene.begun();
    let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
    let said = |image: u64| {
        let word = |at: u64| read_back(host, &card, &heap.buffer, heap.offset_in(START as u64 + at).expect("inside"), 1)[0];
        let runs: [u32; PROGRAMS] = std::array::from_fn(|n| word(Distant::counted_at(n)) / (1 + n as u32) / LANES_IN_A_GROUP);
        println!("image {image} ends with sums {}, {} after {runs:?} launches", scene.moved(0, image), scene.moved(1, image));
    };
    scene.images.all(|list, image| scene.recorded(list, image, role), said);
    host.log_messages();
}

#[test]
fn the_shadows_found_far_away_go_with_the_camera_and_are_traced_once() {
    if let Some((role, _)) = role() {
        distant(&role);
        return;
    }
    let roles = [ONCE, TRACED_AGAIN, TAKEN_OVER, IN_ANOTHER_ORDER];
    let told = told_by("distant::the_shadows_found_far_away_go_with_the_camera_and_are_traced_once", roles);
    let wanted = |carried: &dyn Fn(u64) -> bool, runs: &dyn Fn(u64) -> u32| -> Vec<String> {
        let of = |image: u64| {
            let all = (1..=image).map(runs).sum::<u32>();
            let how = if carried(image) { "moved" } else { "as they were" };
            format!("{how}, {how} after {:?} launches", [all; PROGRAMS])
        };
        (1..=ONE_AT_A_TIME).chain([IMAGES]).map(of).collect()
    };
    let apart = |image: u64| APART_IN.contains(&image);
    let each = [
        wanted(&|_| false, &|_| 1),
        wanted(&|_| false, &|_| 2),
        wanted(&|_| true, &|_| 1),
        wanted(&|image| !apart(image), &|image| if apart(image) { 2 } else { 1 }),
    ];
    for ((role, told), wanted) in roles.iter().zip(&told).zip(&each) {
        assert_eq!(&ends(told), wanted, "{role}");
        without_a_fault(told);
    }
    let again = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, again, again, again]);
    let said = "the shadows the rays find far away carried over in";
    assert_eq!(told.each_ref().map(|told| told.contains(said)), [false, false, true, true]);
}
