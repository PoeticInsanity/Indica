// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const ONE_A_STEP: &str = "show each image of a sky its camera turns under";
const WITH_THE_MIDDLE: &str = "show each image of a sky its camera turns under, and the one in the middle";
const AS_THE_TITLE_HAS_THEM: &str = "show each image of a sky its camera turns under, and one with the title's directions";
const THROUGH_A_COPY: &str = "show each image of a sky its camera turns under, copied to the card, and the one in the middle";

const DIRECTIONS: &str = "COROQ_MIDDLE_IMAGE_DIRECTIONS";

const IMAGES: u64 = 10;
const A_STEP: [f64; 2] = [15.0, 2.0];
const TOWARD: u64 = 0x400;

#[derive(Clone, Copy)]
struct Toward {
    bytes: u64,
    first_row: u64,
    a_row: u64,
    on_the_card: bool,
    layout: &'static [u32; 8],
}

const GIVEN: Toward = Toward { bytes: 0x120, first_row: 0x10, a_row: 12, on_the_card: false, layout: &beside_the_camera(286) };
const COPIED: Toward = Toward { bytes: 0x340, first_row: 0x1B0, a_row: 16, on_the_card: true, layout: &beside_the_camera(0) };

const fn beside_the_camera(name: u32) -> [u32; 8] {
    [0, 0, 2 | 1 << 24, 1 << 24, 0, 0, 1 << 16 | name, 18]
}

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [WITH_THE_MIDDLE, AS_THE_TITLE_HAS_THEM, THROUGH_A_COPY].contains(&role) {
        child.env(SWITCH, "1");
    }
    if [WITH_THE_MIDDLE, THROUGH_A_COPY].contains(&role) {
        child.env(DIRECTIONS, "1");
    }
}

fn covering(toward: Toward) -> Vec<u8> {
    const ROWS: u32 = 20;
    const PLACE: u32 = 32;
    const CORNER: u32 = 4;
    const SEEN: u32 = 8;
    const PART: u32 = 12;
    let along = |n: u32| {
        let (row, to) = (ROWS + 4 * n, SEEN + n);
        let across = [v_mul(to, row, CORNER), v_mul(PART, row + 1, CORNER + 1), v_add(to, v(to), PART), v_add(to, row + 2, to)];
        [across.concat(), v_mul(to, HALF, to), v_mul(to, HALF, to), v_add(to, HALF, to)].concat()
    };
    let code = [
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load4(12, 8, 0),
        s_load4(16, 8, VIEW as u32),
        (0..3).flat_map(|n| s_buffer_load4(ROWS + 4 * n, 16, (toward.first_row + toward.a_row * u64::from(n)) as u32)).collect(),
        s_buffer_load4(PLACE, 12, 0xC0),
        raw_view(36, 2),
        buffer_load4(CORNER, 36, 0),
        (0..3).flat_map(along).collect(),
        v_mov(CORNER + 3, PLACE + 3),
        export(POSITION, from_fn(|n| CORNER + n as u32)),
        v_mov(SEEN + 3, ONE),
        export(PARAMETER, from_fn(|n| SEEN + n as u32)),
        vec![END],
    ]
    .concat();
    let in_the_table = |resource, offset, stride| Used { resource, root: TABLE, offset, stride, words: 4, at: 0, slot: 0 };
    let stage = Stage {
        at: VERTEX,
        parameters: &[
            Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 },
            Parameter { kind: DESCRIPTOR, registers: 2, at: 2, slot: 1 },
        ],
        used: &[in_the_table(CBV, 0, 0), in_the_table(SRV, 8, toward.bytes as u32), vertices(2, 1)],
        data: &[(0xc8, &[6, 1, 0, 0, 0, 0]), (0x188, &[1, 0, 0, 0])],
        code: &code,
    };
    program::container(&[stage], &[], &[POSITION_ELEMENT, VARIED])
}

fn under(image: f64) -> Eye {
    Eye::under_the_sky(A_STEP.map(|degrees| degrees * image))
}

struct Sky {
    toward: Toward,
    on_the_card: This,
    images: Images,
    views: This,
    target: u64,
    drawing: This,
    corners: u64,
}

impl Sky {
    fn new(toward: Toward) -> Sky {
        let images = Images { picture: committed(&plane(WIDE, HIGH, TARGET)), ..Images::new() };
        let target = slots(descriptor_heap(2, 1, false));
        drawn_view(images.picture, target);
        let over_it_all: [[f32; 4]; 3] = [[-1.0, -1.0, 0.0, 1.0], [3.0, -1.0, 0.0, 1.0], [-1.0, 3.0, 0.0, 1.0]];
        let corners = START as u64 + MODELS;
        write(corners, &over_it_all);
        written(corners, size_of_val(&over_it_all));
        let views = descriptor_heap(0, 2 * PLACES as u32, true);
        let on_the_card = committed(&bytes(toward.bytes).with(STORES));
        let drawing = drawing_pipeline(&covering(toward), &coloured(), false);
        let sky = Sky { toward, on_the_card, images, views, target, drawing, corners };
        for place in 0..PLACES {
            let (memory, table) = (START as u64 + place * PLACE + BLOCK, sky.table(place));
            call(device(), 17, [at(&[memory, 512]), table]);
            let from = if toward.on_the_card { address(on_the_card) } else { memory + TOWARD };
            let seen = [1u64 << 32, 0x1688, 0, 1 | toward.bytes << 32, 0, from, 0, 0];
            call(device(), 70, [at(&bytes(toward.bytes)), at(&seen), table + VIEW]);
        }
        sky
    }

    fn table(&self, place: u64) -> u64 {
        slots(self.views) + 2 * place * VIEW
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        turned(list, self.images.picture, COMMON, DRAWN);
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn recorded(&self, list: This, image: u64) {
        let place = image % PLACES;
        let memory = START as u64 + place * PLACE + BLOCK;
        let Toward { bytes, first_row, a_row, .. } = self.toward;
        let eye = under(image as f64);
        let mut toward = vec![0.25f32; bytes as usize / 4];
        for (n, row) in eye.directions().into_iter().enumerate() {
            let from = (first_row + a_row * n as u64) as usize / 4;
            toward[from..from + 3].copy_from_slice(&row.map(|value| value as f32));
        }
        write(memory, &eye.block(&under(image as f64 - 1.0)));
        unsafe { std::ptr::copy_nonoverlapping(toward.as_ptr(), (memory + TOWARD) as *mut f32, toward.len()) };
        written(memory, (TOWARD + bytes) as usize);
        if self.toward.on_the_card {
            turned(list, self.on_the_card, STORED, COPIED_INTO);
            call(list, 15, [self.on_the_card as u64, 0, self.images.buffer as u64, memory + TOWARD - START as u64, bytes]);
            turned(list, self.on_the_card, COPIED_INTO, STORED);
        }
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        call(list, 52, [self.target, at(&[0.0f32, 0.0, 0.0, 1.0]), 0, 0]);
        call(list, 25, [self.drawing as u64]);
        call(list, 20, [4]);
        call(list, 21, [1, at(&[0.0f32, 0.0, WIDE as f32, HIGH as f32, 0.0, 1.0])]);
        call(list, 22, [1, at(&[0u32, 0, WIDE, HIGH])]);
        call(list, 50, [1, at(&[self.target]), 0, 0]);
        crate::submission::tablefill::filled(self.table(place), at(self.toward.layout));
        call(list, 36, [0, self.table(place)]);
        call(list, 44, [1, self.corners]);
        call(list, 12, [3, 1, 0, 0]);
    }
}

fn played(toward: Toward, folder: &Path) {
    let sky = Sky::new(toward);
    crate::pipeline::wait_until_all_made();
    crate::presentation::keep_alive::off_for_test();
    sky.begun();
    let host = crate::host::host().expect("a card");
    let screen = Screen::new(host, [WIDE, HIGH]);
    for image in 1..=IMAGES {
        waited(sky.images.fence, image.saturating_sub(PLACES));
        let list = sky.images.opened(image % PLACES);
        sky.recorded(list, image);
        sky.images.sent(list, image);
        let before = screen.presents();
        sky.images.shown();
        for (n, texels) in screen.last(screen.presents() - before).into_iter().enumerate() {
            let bytes: Vec<u8> = texels.into_iter().flatten().collect();
            std::fs::write(folder.join(format!("{image:02}-{n}.rgba")), bytes).expect("a picture kept");
        }
    }
    waited(sky.images.fence, IMAGES);
    host.log_messages();
}

fn furthest_from(eye: &Eye, picture: &[u8]) -> f64 {
    let toward = eye.directions();
    let seen = |n: usize, [x, y]: [f64; 2]| 255.0 * (0.5 + 0.25 * (toward[n][0] * x + toward[n][1] * y + toward[n][2]));
    let far = |(at, texel): (usize, &[u8])| {
        let [x, y] = [at % WIDE as usize, at / WIDE as usize].map(|n| n as f64 + 0.5);
        let place = [2.0 * x / f64::from(WIDE) - 1.0, 1.0 - 2.0 * y / f64::from(HIGH)];
        (0..3).map(|n| (f64::from(texel[n]) - seen(n, place)).abs()).fold(0.0, f64::max)
    };
    picture.chunks_exact(4).enumerate().map(far).fold(0.0, f64::max)
}

#[test]
fn what_lies_beyond_everything_turns_with_the_camera_of_each_image() {
    if let Some((role, folder)) = role() {
        played(if role == THROUGH_A_COPY { COPIED } else { GIVEN }, &folder);
        return;
    }
    let test = "whole::skies::what_lies_beyond_everything_turns_with_the_camera_of_each_image";
    let roles = [ONE_A_STEP, WITH_THE_MIDDLE, AS_THE_TITLE_HAS_THEM, THROUGH_A_COPY];
    let (told, seen) = told_and_kept(test, roles, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let [once, twice, as_it_was, copied] = seen.map(|shown| {
        let far = |(n, picture): (usize, &Vec<u8>), image: usize| furthest_from(&under(image as f64 + 0.5 * n as f64), picture);
        let of = |(at, pictures): (usize, &Vec<Vec<u8>>)| pictures.iter().enumerate().map(|one| far(one, at + 1)).collect();
        shown.iter().take(IMAGES as usize).enumerate().map(of).collect::<Vec<Vec<f64>>>()
    });
    println!("levels out of 255 off, one image a step: {once:.2?}");
    println!("with the one in the middle: {twice:.2?}");
    println!("with the title's directions in both: {as_it_was:.2?}");
    println!("read from a copy on the card: {copied:.2?}");
    assert!(once.iter().all(|shown| shown.len() == 1 && shown[0] < 1.5), "{once:?}");
    for shown in twice.iter().chain(&copied) {
        assert!(shown.len() == 2 && shown.iter().all(|&far| far < 1.5), "{twice:?} {copied:?}");
    }
    assert!(as_it_was.iter().all(|shown| shown.len() == 2 && shown[0] < 1.5 && shown[1] > 8.0), "{as_it_was:?}");
    let said = |what: &str| told.each_ref().map(|told| told.matches(what).count() as u64);
    let given = said("the directions through the screen turned in 1.0 places and 0.0 blocks");
    let copied = said("the directions through the screen turned in 0.0 places and 1.0 blocks");
    println!("images whose directions are turned: {given:?} {copied:?}");
    assert!(given[1] >= IMAGES - 1 && [given[0], given[2], given[3]] == [0; 3], "{given:?}");
    assert!(copied[3] >= IMAGES - 1 && copied[..3] == [0; 3], "{copied:?}");
}
