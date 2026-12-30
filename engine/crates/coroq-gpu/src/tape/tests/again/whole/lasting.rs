// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const ONE_A_STEP: &str = "show each image, made of the one before for the most part";
const AS_LAST_WRITTEN: &str = "show each image and the one in the middle, made for the most part of what was last written";
const AS_IT_WAS_FOUND: &str = "show each image and the one in the middle, made for the most part of what the title's one found";
const HISTORIES: &str = "COROQ_MIDDLE_IMAGE_HISTORIES";

const IMAGES: u64 = 12;
const STARTS: u64 = 2;
const WAITED_FOR: u64 = 7;
const A_STEP: u64 = 40;
const POINTS_A_METRE: f64 = 100.0;
const ELSEWHERE: f64 = -100.0;
const LINES: [u64; 2] = [120, 40];
const OF_THE_CAMERA: [u32; 7] = [0, 0, 1, 1 << 24, 0, 0, 18];
const OF_NO_CAMERA: [u32; 7] = [0, 0, 1, 1 << 24, 0, 0, 1];

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    child.env_remove(HISTORIES);
    if [AS_LAST_WRITTEN, AS_IT_WAS_FOUND].contains(&role) {
        child.env(SWITCH, "1").env(FOR_TEST, "stands");
    }
    if role == AS_IT_WAS_FOUND {
        child.env(HISTORIES, "1");
    }
}

fn in_groups(tables: &[Parameter], used: &[Used], code: Vec<Vec<u32>>) -> Vec<u8> {
    let [x, y] = [0, 1].map(|n| (tables.len() as u32 + n, n));
    let placed = [x, y].map(|(group, lane)| [s_shift_left(group, group, 3), v_add_integer(lane, group, lane)].concat());
    let code = [placed.concat(), code.concat(), vec![END]].concat();
    let stage = Stage {
        at: COMPUTE,
        parameters: tables,
        used,
        data: &[
            (0x24, &((tables.len() as u32) << 1 | 3 << 7 | 1 << 11).to_le_bytes()),
            (0x28, &8u32.to_le_bytes()),
            (0x2c, &8u32.to_le_bytes()),
            (0x30, &1u32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[], &[])
}

const TABLES: [Parameter; 2] =
    [Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 }, Parameter { kind: TABLE, registers: 1, at: 1, slot: 1 }];

fn lasting() -> Vec<u8> {
    const MINUS: u32 = 32;
    const FORMER: u32 = 36;
    const A_LINE: u32 = 40;
    const LINES_A_POINT: u32 = 41;
    const LINES_A_METRE: u32 = 42;
    const TO_POINTS: u32 = 43;
    const NEW: u32 = 44;
    const OLD: u32 = 45;
    const WIDTH: u32 = 46;
    const AT: u32 = 4;
    const PART: u32 = 5;
    const LIT: u32 = 6;
    const DARK: u32 = 7;
    const DRAWN: u32 = 8;
    const BEFORE: u32 = 12;
    const KEPT: u32 = 16;
    let word = |to: u32, value: f64| s_mov_word(to, (value as f32).to_bits());
    let [apart, wide] = LINES.map(|points| points as f64);
    let blended = |n: u32| {
        let [kept, drawn] = [KEPT + n, DRAWN + n];
        [
            v_where_it_is(kept, kept, v(drawn)),
            v_mul(kept, OLD, kept),
            v_mul(PART, NEW, drawn),
            v_add(kept, v(kept), PART),
        ]
        .concat()
    };
    let camera = Used { resource: CBV, root: TABLE, offset: 0, stride: 0, words: 4, at: 1, slot: 1 };
    in_groups(&TABLES, &[view(SRV, 0, 0, 0), view(UAV, 0, 0, 8), camera], vec![
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_mov(10, 1),
        s_mov(11, number(0)),
        s_load8(16, 8, 0),
        s_load8(24, 8, 32),
        s_load4(12, 10, 0),
        s_buffer_load4(MINUS, 12, 0xC0),
        s_buffer_load4(FORMER, 12, 0x1D0),
        word(A_LINE, apart),
        word(LINES_A_POINT, 1.0 / apart),
        word(LINES_A_METRE, POINTS_A_METRE / apart),
        word(TO_POINTS, f64::from(WIDE) / 6.0),
        word(NEW, 0.02),
        word(OLD, 0.98),
        s_mov_word(WIDTH, WIDE),
        v_to_float(AT, 0),
        v_add(AT, HALF, AT),
        v_mul(AT, LINES_A_POINT, AT),
        v_mov(PART, MINUS),
        v_mul(PART, LINES_A_METRE, PART),
        v_less(AT, v(AT), PART),
        v_fract(AT, AT),
        v_mul(AT, A_LINE, AT),
        v_to_integer(AT, AT),
        v_mov(LIT, ONE),
        v_mov(DARK, number(0)),
        v_is_below(AT, number(wide as u32)),
        v_where_it_is(DRAWN, LIT, number(0)),
        v_mov(DRAWN + 1, number(0)),
        v_where_it_is(DRAWN + 2, DARK, ONE),
        v_mov(DRAWN + 3, ONE),
        v_mov(PART, FORMER),
        v_mul(PART, TO_POINTS, PART),
        v_add(PART, HALF, PART),
        v_to_integer(PART, PART),
        v_add_integer(BEFORE, v(0), PART),
        v_mov(BEFORE + 1, v(1)),
        image_load(KEPT, 16, BEFORE),
        v_is_below(BEFORE, WIDTH),
        (0..4).flat_map(blended).collect(),
        image_store(KEPT, 24, 0),
    ])
}

fn kept_for_the_next() -> Vec<u8> {
    in_groups(&TABLES[..1], &[view(SRV, 0, 0, 0), view(UAV, 0, 0, 8)], vec![
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load8(16, 8, 0),
        s_load8(24, 8, 32),
        image_load(4, 16, 0),
        image_store(4, 24, 0),
    ])
}

struct Lasting {
    images: Images,
    views: This,
    history: This,
    programs: [This; 2],
}

fn first_level_turned(list: This, texture: This, before: u32, after: u32) {
    call(list, 26, [1, at(&[0, texture as u64, u64::from(before) << 32, u64::from(after)])]);
}

fn points(image: u64) -> u64 {
    A_STEP * image.saturating_sub(STARTS)
}

impl Lasting {
    fn new() -> Lasting {
        let images = Images { picture: committed(&plane(WIDE, HIGH, TARGET | STORES)), ..Images::new() };
        let history = committed(&shaped([WIDE, HIGH, 1], 2, RGBA8, STORES));
        let views = descriptor_heap(0, 4 + PLACES as u32, true);
        let programs = [lasting(), kept_for_the_next()].map(|program| compute_pipeline(&program));
        let picture = images.picture;
        let scene = Lasting { images, views, history, programs };
        for (n, [shown, stored]) in [[history, picture], [picture, history]].into_iter().enumerate() {
            shown_view(shown, scene.pair(n));
            stored_view(stored, scene.pair(n) + VIEW);
        }
        for place in 0..PLACES {
            call(device(), 17, [at(&[START as u64 + place * PLACE + BLOCK, 512]), scene.camera(place)]);
        }
        scene
    }

    fn pair(&self, n: usize) -> u64 {
        slots(self.views) + 2 * n as u64 * VIEW
    }

    fn camera(&self, place: u64) -> u64 {
        slots(self.views) + (4 + place) * VIEW
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        turned(list, self.images.picture, COMMON, DRAWN);
        first_level_turned(list, self.history, COMMON, STORED);
        self.recorded(list, 0);
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn recorded(&self, list: This, image: u64) {
        let eye = |metres: f64| Eye::ahead_of_a_wall([metres, 0.0, 0.0]);
        let there = |image: u64| points(image) as f64 / POINTS_A_METRE;
        let former = if image == 0 { ELSEWHERE } else { there(image - 1) };
        let place = image % PLACES;
        let block = eye(there(image)).block(&eye(former));
        write(START as u64 + place * PLACE + BLOCK, &block);
        written(START as u64 + place * PLACE + BLOCK, size_of_val(&block));
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        turned(list, self.images.picture, DRAWN, STORED);
        first_level_turned(list, self.history, STORED, READ);
        let camera = if image == 0 { &OF_NO_CAMERA } else { &OF_THE_CAMERA };
        self.ran(list, 0, &[(self.pair(0), at(&ONE_SHOWN_ONE_STORED)), (self.camera(place), at(camera))]);
        turned(list, self.images.picture, STORED, READ);
        first_level_turned(list, self.history, READ, STORED);
        self.ran(list, 1, &[(self.pair(1), at(&ONE_SHOWN_ONE_STORED))]);
        turned(list, self.images.picture, READ, DRAWN);
    }

    fn ran(&self, list: This, n: usize, tables: &[(u64, u64)]) {
        call(list, 25, [self.programs[n] as u64]);
        for (slot, &(table, layout)) in tables.iter().enumerate() {
            crate::submission::tablefill::filled(table, layout);
            call(list, 35, [slot as u64, table]);
        }
        call(list, 14, [u64::from(WIDE.div_ceil(8)), u64::from(HIGH.div_ceil(8)), 1]);
    }
}

fn played(folder: &Path) {
    let scene = Lasting::new();
    crate::pipeline::wait_until_all_made();
    crate::presentation::keep_alive::off_for_test();
    let program = crate::pipeline::program_hashes(scene.programs[1]).next().expect("a program").to_owned();
    crate::host::middle::writes_over_its_last_for_test(&program);
    let host = crate::host::host().expect("a card");
    scene.begun();
    let screen = Screen::new(host, [WIDE, HIGH]);
    for image in 1..=IMAGES {
        waited(scene.images.fence, image.saturating_sub(PLACES));
        let list = scene.images.opened(image % PLACES);
        scene.recorded(list, image);
        scene.images.sent(list, image);
        if image == WAITED_FOR {
            waited(scene.images.fence, image);
        }
        let before = screen.presents();
        scene.images.shown();
        for (n, texels) in screen.last(screen.presents() - before).into_iter().enumerate() {
            let bytes: Vec<u8> = texels.into_iter().flatten().collect();
            std::fs::write(folder.join(format!("{image:02}-{n}.rgba")), bytes).expect("a picture kept");
        }
    }
    waited(scene.images.fence, IMAGES);
    host.log_messages();
}

fn wrong_in(picture: &[u8], points: u64) -> f64 {
    let [apart, wide] = LINES;
    let line = |x: u64| if (x + points) % apart < wide { [255, 0, 0, 255] } else { [0, 0, 255, 255] };
    let row: Vec<u8> = (0..u64::from(WIDE)).flat_map(line).collect();
    let rows = picture.chunks_exact(row.len());
    let wrong = rows.map(|seen| seen.chunks_exact(4).zip(row.chunks_exact(4)).filter(|(seen, line)| seen != line).count());
    100.0 * wrong.sum::<usize>() as f64 / f64::from(WIDE * HIGH)
}

#[test]
fn what_an_image_is_made_of_is_what_the_picture_before_it_left() {
    if let Some((_, folder)) = role() {
        played(&folder);
        return;
    }
    let test = "whole::lasting::what_an_image_is_made_of_is_what_the_picture_before_it_left";
    let roles = [ONE_A_STEP, AS_LAST_WRITTEN, AS_IT_WAS_FOUND];
    let once = || {
        let (told, seen) = told_and_kept(test, roles, |folders| folders.map(read));
        told.iter().for_each(|told| without_a_fault(told));
        let wrong = seen.map(|shown| {
            let of = |(pictures, image): (&Vec<Vec<u8>>, u64)| -> Vec<f64> {
                let half = if image > STARTS { A_STEP / 2 } else { 0 };
                let there = [points(image), points(image) + half];
                pictures.iter().zip(there).map(|(picture, points)| wrong_in(picture, points)).collect()
            };
            shown.iter().zip(1..=IMAGES).map(of).collect::<Vec<_>>()
        });
        (told, wrong)
    };
    let many = |image: u64| if image == WAITED_FOR { 1 } else { 2 };
    let all_there = |shown: &Vec<Vec<f64>>| shown.iter().zip(1..).all(|(pictures, image)| pictures.len() == many(image));
    let mut tries = (0..3).map(|_| once());
    let (told, wrong) = tries.find(|(_, wrong)| wrong[1..].iter().all(all_there)).expect("the PC held it up each time");
    let [alone, last_written, as_found] = &wrong;
    println!("points in a hundred that are wrong, one image a step: {alone:.1?}");
    println!("with the one in the middle, made of what was last written: {last_written:.1?}");
    println!("with the one in the middle, made of what the title's one found: {as_found:.1?}");
    assert!(alone.iter().all(|shown| shown[..] == [0.0]));
    assert!(last_written[STARTS as usize + 1..].iter().flatten().all(|&wrong| wrong > 10.0), "no trail behind what moves");
    assert!(as_found.iter().flatten().all(|&wrong| wrong == 0.0), "a trail behind what moves");
    let back = |back: u64, left: u64, ahead: u64| {
        let line = format!("{back} textures the title writes over from one image to the next back as its own image found them");
        let rest = format!(" in 1 images, {left} not, {ahead} lists sent ahead of an image to keep them ({HISTORIES})");
        told[2].matches(&(line + &rest)).count() as u64
    };
    assert_eq!([back(1, 0, 1), back(1, 0, 0)], [2, IMAGES - 3], "{}", told[2]);
}
