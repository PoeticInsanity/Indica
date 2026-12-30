// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const ONE_A_STEP: &str = "show each image, blurred as its camera moves";
const AS_THE_TITLE_HAS_IT: &str = "show each image and the one in the middle, blurred as far as their vectors go";
const ONE_PICTURE_LONG: &str = "show each image and the one in the middle, blurred as far as the picture before";
const BLUR: &str = "COROQ_MIDDLE_IMAGE_BLUR";

const IMAGES: u64 = 10;
const A_STEP: f64 = 40.0;
const POINTS_A_METRE: f64 = 100.0;
const AWAY: f64 = 3.0;
const APART: f64 = 1.2;
const LINES: std::ops::Range<i32> = -8..16;
const BLURS: u64 = 0x400;
const SCALE: usize = 0x60 / 4;
const OF_THE_CAMERA: [u32; 7] = [0, 0, 1, 1 << 24, 0, 0, 18];
const OF_THE_BLUR: [u32; 7] = [0, 0, 1, 1 << 24, 0, 0, 135];

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    child.env_remove(BLUR);
    if [AS_THE_TITLE_HAS_IT, ONE_PICTURE_LONG].contains(&role) {
        child.env(SWITCH, "1");
    }
    if role == ONE_PICTURE_LONG {
        child.env(BLUR, "1");
    }
}

fn trailing() -> Vec<u8> {
    const VIEW: u32 = 20;
    const FORMER: u32 = 44;
    const SCALE: u32 = 60;
    const MINUS: u32 = 64;
    const CORNER: u32 = 4;
    const NOW: u32 = 12;
    const THEN: u32 = 16;
    const RED: u32 = 24;
    const PART: u32 = 28;
    const TRAILS: u32 = 29;
    const LESS: u32 = 243;
    let rows = |to: u32, at: u32| (0..4).flat_map(move |n| s_buffer_load4(to + 4 * n, 12, at + 16 * n)).collect::<Vec<_>>();
    let through = |to: u32, rows: u32| -> Vec<u32> {
        let column = |c: u32| {
            let part = |n: u32| [v_mul(PART, rows + 4 * n + c, CORNER + n), v_add(to + c, v(to + c), PART)].concat();
            [v_mov(to + c, rows + 12 + c), part(0), part(1), part(2)].concat()
        };
        (0..4).flat_map(column).collect()
    };
    let trails = |c: u32| {
        let further = [v_mul(PART, LESS, NOW + c), v_add(PART, v(THEN + c), PART), v_mul(PART, v(TRAILS), PART)].concat();
        [further, v_add(NOW + c, v(NOW + c), PART)].concat()
    };
    let code = [
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_mov(10, 1),
        s_mov(11, number(0)),
        s_load4(12, 8, 0),
        s_load4(40, 10, 0),
        rows(VIEW, 0x160),
        rows(FORMER, 0x1A0),
        s_buffer_load4(MINUS, 12, 0xC0),
        s_buffer_load4(SCALE, 40, 0x60),
        raw_view(36, 2),
        buffer_load4(CORNER, 36, 0),
        (0..3).flat_map(|n| v_add(CORNER + n, MINUS + n, CORNER + n)).collect(),
        through(NOW, VIEW),
        through(THEN, FORMER),
        v_mul(TRAILS, SCALE, CORNER + 3),
        (0..4).flat_map(trails).collect(),
        export(POSITION, from_fn(|n| NOW + n as u32)),
        v_mov(RED, ONE),
        v_mov(RED + 1, number(0)),
        v_mov(RED + 2, number(0)),
        v_mov(RED + 3, ONE),
        export(PARAMETER, from_fn(|n| RED + n as u32)),
        vec![END],
    ]
    .concat();
    let in_the_table = |at| Used { resource: CBV, root: TABLE, offset: 0, stride: 0, words: 4, at, slot: at };
    let stage = Stage {
        at: VERTEX,
        parameters: &[
            Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 },
            Parameter { kind: TABLE, registers: 1, at: 1, slot: 1 },
            Parameter { kind: DESCRIPTOR, registers: 2, at: 2, slot: 2 },
        ],
        used: &[in_the_table(0), in_the_table(1), vertices(2, 2)],
        data: &[(0xc8, &[6, 1, 0, 0, 0, 0]), (0x188, &[1, 0, 0, 0])],
        code: &code,
    };
    program::container(&[stage], &[], &[POSITION_ELEMENT, VARIED])
}

struct Wall {
    images: Images,
    views: This,
    target: u64,
    drawing: This,
    lines: [u64; 2],
}

impl Wall {
    fn new() -> Wall {
        let images = Images { picture: committed(&plane(WIDE, HIGH, TARGET)), ..Images::new() };
        let target = slots(descriptor_heap(2, 1, false));
        drawn_view(images.picture, target);
        let line = |n: i32| {
            let corner = |[up, trails]: [f32; 2]| [(f64::from(n) * APART) as f32, AWAY as f32, up, trails];
            [[-1.0, 0.0], [1.0, 0.0], [1.0, 1.0], [-1.0, 0.0], [1.0, 1.0], [-1.0, 1.0]].map(corner)
        };
        let corners: Vec<[f32; 4]> = LINES.flat_map(line).collect();
        let lines = [START as u64 + MODELS, corners.len() as u64];
        write(lines[0], &corners);
        written(lines[0], size_of_val(&corners[..]));
        let views = descriptor_heap(0, 2 * PLACES as u32, true);
        let wall = Wall { images, views, target, drawing: drawing_pipeline(&trailing(), &coloured(), false), lines };
        for place in 0..PLACES {
            let [camera, blur] = wall.tables(place);
            for (block, len, entry) in [(BLOCK, 512, camera), (BLOCK + BLURS, 256, blur)] {
                call(device(), 17, [at(&[START as u64 + place * PLACE + block, len]), entry]);
            }
        }
        wall
    }

    fn tables(&self, place: u64) -> [u64; 2] {
        let first = slots(self.views) + 2 * place * VIEW;
        [first, first + VIEW]
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        turned(list, self.images.picture, COMMON, DRAWN);
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn recorded(&self, list: This, image: u64) {
        let eye = |image: u64| Eye::ahead_of_a_wall([image as f64 * A_STEP / POINTS_A_METRE, 0.0, 0.0]);
        let place = image % PLACES;
        let memory = START as u64 + place * PLACE + BLOCK;
        let mut blur = [0.0f32; 64];
        (blur[SCALE], blur[SCALE + 1]) = (1.0, 16.0);
        write(memory, &eye(image).block(&eye(image - 1)));
        write(memory + BLURS, &blur);
        written(memory, BLURS as usize + size_of_val(&blur));
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        call(list, 52, [self.target, at(&[0.45f32, 0.6, 0.85, 1.0]), 0, 0]);
        call(list, 25, [self.drawing as u64]);
        call(list, 20, [4]);
        call(list, 21, [1, at(&[0.0f32, 0.0, WIDE as f32, HIGH as f32, 0.0, 1.0])]);
        call(list, 22, [1, at(&[0u32, 0, WIDE, HIGH])]);
        call(list, 50, [1, at(&[self.target]), 0, 0]);
        let [camera, blur] = self.tables(place);
        crate::submission::tablefill::filled(camera, at(&OF_THE_CAMERA));
        call(list, 36, [0, camera]);
        crate::submission::tablefill::filled(blur, at(&OF_THE_BLUR));
        call(list, 36, [1, blur]);
        call(list, 44, [2, self.lines[0]]);
        call(list, 12, [self.lines[1], 1, 0, 0]);
    }
}

fn played(folder: &Path) {
    let wall = Wall::new();
    crate::pipeline::wait_until_all_made();
    crate::presentation::keep_alive::off_for_test();
    wall.begun();
    let host = crate::host::host().expect("a card");
    let screen = Screen::new(host, [WIDE, HIGH]);
    for image in 1..=IMAGES {
        waited(wall.images.fence, image.saturating_sub(PLACES));
        let list = wall.images.opened(image % PLACES);
        wall.recorded(list, image);
        wall.images.sent(list, image);
        let before = screen.presents();
        wall.images.shown();
        for (n, texels) in screen.last(screen.presents() - before).into_iter().enumerate() {
            let bytes: Vec<u8> = texels.into_iter().flatten().collect();
            std::fs::write(folder.join(format!("{image:02}-{n}.rgba")), bytes).expect("a picture kept");
        }
    }
    waited(wall.images.fence, IMAGES);
    host.log_messages();
}

fn blur_in(picture: &[u8]) -> [usize; 2] {
    let wide = WIDE as usize;
    let row = &picture[4 * wide * (HIGH as usize / 2)..][..4 * wide];
    let red: Vec<bool> = row.chunks_exact(4).map(|texel| texel[0] > 200 && texel[1] < 60).collect();
    let starts = (1..wide).filter(|&x| red[x] && !red[x - 1]);
    let runs = starts.filter_map(|x| Some([x % 120, (x..wide).position(|x| !red[x])?]));
    let runs: std::collections::BTreeSet<[usize; 2]> = runs.collect();
    assert_eq!(runs.len(), 1, "not the same blur everywhere: {runs:?}");
    runs.into_iter().next().expect("a line")
}

#[test]
fn both_images_are_blurred_as_far_as_the_picture_before_them() {
    if let Some((_, folder)) = role() {
        played(&folder);
        return;
    }
    let roles = [ONE_A_STEP, AS_THE_TITLE_HAS_IT, ONE_PICTURE_LONG];
    let test = "whole::blurred::both_images_are_blurred_as_far_as_the_picture_before_them";
    let (told, seen) = told_and_kept(test, roles, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let [once, by_its_vectors, one_picture] = seen.map(|shown| {
        let of = |pictures: &Vec<Vec<u8>>| pictures.iter().map(|picture| blur_in(picture)).collect::<Vec<_>>();
        shown.iter().take(IMAGES as usize).map(of).collect::<Vec<_>>()
    });
    println!("[where it starts, how long it is] in points, one image a step: {once:?}");
    println!("with the one in the middle, as far as their vectors go: {by_its_vectors:?}");
    println!("with the one in the middle, as far as the picture before: {one_picture:?}");
    let wanted = |first: &[usize], later: &[usize]| -> Vec<Vec<[usize; 2]>> {
        let shown = |image: u64| if image == 1 { first } else { later };
        let start = |image: u64, n: usize| (2_640 - 40 * image as usize - 20 * n) % 120;
        (1..=IMAGES).map(|image| shown(image).iter().enumerate().map(|(n, &long)| [start(image, n), long]).collect()).collect()
    };
    assert_eq!(once, wanted(&[40], &[40]));
    assert_eq!(by_its_vectors, wanted(&[40, 60], &[20, 40]), "the title's own blur, twice as long in one picture out of two");
    let after_a_whole_step = "a step and a half since the title's image before, blurred as far as between the two beside it";
    assert_eq!(one_picture, wanted(&[40, 30], &[20, 20]), "{after_a_whole_step}");
    assert!(told[2].contains("the title's motion blur as long as one picture shown in 1 of them (COROQ_MIDDLE_IMAGE_BLUR)"));
}
