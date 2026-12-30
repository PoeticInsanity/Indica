// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::{GIVES_NOTHING_BACK_FOR_TEST, stands_for_test};
use crate::memory::alias_pool::tiles::tests::{HALF, colour_at, one_memory_at_two_addresses};

const FOLLOWED: &str = "COROQ_MIDDLE_IMAGE_SHARED";
const SHARE: &str = "COROQ_ALIAS_SHARE";

const SHARES: &str = "draw each image once, what is filled in it sharing its memory";
const NOT_FOLLOWED: &str = "draw each image again, what is filled once sharing its memory";
const KEPT_APART: &str = "draw each image again, what is filled once sharing its memory and kept apart";
const NOT_GIVEN_BACK: &str = "draw each image again, what is filled once sharing its memory, kept aside and not given back";
const OF_ITS_OWN: &str = "draw each image again, what is filled once with memory of its own";

const MB: usize = 1 << 20;
const PATTERNS: u64 = 4;
const LEARNS: u64 = 1;
const PATTERNS_AT: u64 = 0x1_0000;
const ROW: u64 = 4 * SIDE as u64;
const BYTES: u64 = ROW * SIDE as u64;
const LARGE: u32 = 2 * SIDE;
const GROUPS_OF_ONE: u64 = SIDE as u64 / 8;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    child.env_remove(FOLLOWED).env_remove(SHARE);
    if ![SHARES, NOT_FOLLOWED, KEPT_APART, NOT_GIVEN_BACK, OF_ITS_OWN].contains(&role) {
        return;
    }
    child.env(SHARE, if role == OF_ITS_OWN { "0" } else { "1" });
    if role != SHARES {
        child.env(SWITCH, "price").env(FOR_TEST, "");
    }
    if [KEPT_APART, NOT_GIVEN_BACK].contains(&role) {
        child.env(FOLLOWED, "1");
    }
}

#[derive(Clone, Copy)]
enum Goes {
    Across,
    IntoBuffer,
    OutOfBuffer,
}

fn program(goes: Goes, mark: u32) -> Vec<u8> {
    let start = [
        s_shift_left(6, 6, 3),
        s_shift_left(7, 7, 3),
        v_add_integer(0, 6, 0),
        v_add_integer(1, 7, 1),
        v_shift_left(10, 1, 7),
        v_add_integer(10, v(0), 10),
        v_mov(11, number(mark)),
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load8(12, 8, 0),
        s_load8(20, 8, 32),
        raw_view(36, 4),
    ]
    .concat();
    let rest = match goes {
        Goes::Across => [image_load(2, 12, 0), image_store(2, 20, 0)],
        Goes::IntoBuffer => [image_load(2, 12, 0), buffer_store4(2, 36, 10)],
        Goes::OutOfBuffer => [buffer_load4(2, 36, 10), image_store(2, 20, 0)],
    };
    let buffer = |resource: u8| Used { resource, root: DESCRIPTOR, offset: 0, stride: 16, words: 4, at: 4, slot: 2 };
    let [read, stored] = [view(SRV, 0, 0, 0), view(UAV, 0, 0, 8)];
    let used = match goes {
        Goes::Across => [read, stored],
        Goes::IntoBuffer => [read, buffer(UAV)],
        Goes::OutOfBuffer => [stored, buffer(SRV)],
    };
    in_groups_of_eight(&[start, rest.concat(), vec![END]].concat(), &used)
}

struct Apart {
    images: Images,
    views: This,
    given: [This; PATTERNS as usize],
    once: [This; 2],
    always: [This; 2],
    texture: This,
    buffer: This,
    over: [This; 2],
    out: [This; 2],
}

fn given_at(pattern: u64, x: u32, y: u32) -> [u8; 4] {
    [(2 * x) as u8 | 1, (2 * y) as u8 | 1, 40 + 50 * pattern as u8, 255]
}

impl Apart {
    fn new() -> Apart {
        a_card();
        newer_device();
        let images = Images::made();
        let base = one_memory_at_two_addresses();
        let picture = || committed(&plane(SIDE, SIDE, STORES));
        let made = |goes: Goes, mark: u32| compute_pipeline(&program(goes, mark));
        let apart = Apart {
            images,
            views: descriptor_heap(0, 2 * Apart::TABLES as u32, true),
            given: std::array::from_fn(|_| picture()),
            once: [made(Goes::Across, 1), made(Goes::IntoBuffer, 1)],
            always: [made(Goes::Across, 2), made(Goes::OutOfBuffer, 2)],
            texture: colour_at(base, SIDE.into(), SIDE),
            buffer: at_address((base + MB) as u64, &bytes(4 * BYTES).with(STORES)),
            over: [0, MB].map(|at| colour_at(base + HALF + at, LARGE.into(), LARGE)),
            out: std::array::from_fn(|_| picture()),
        };
        for (n, &given) in (0..).zip(&apart.given) {
            apart.describes(n, given, apart.texture);
            apart.describes(PATTERNS + n, given, apart.over[0]);
            apart.describes(2 * PATTERNS + n, given, apart.over[1]);
        }
        apart.describes(Apart::OUT, apart.texture, apart.out[0]);
        apart.describes(Apart::OUT + 1, apart.given[0], apart.out[1]);
        for (pattern, y) in (0..PATTERNS).flat_map(|pattern| (0..SIDE).map(move |y| (pattern, y))) {
            let line: Vec<[u8; 4]> = (0..SIDE).map(|x| given_at(pattern, x, y)).collect();
            write(START as u64 + PATTERNS_AT + pattern * BYTES + u64::from(y) * ROW, &line);
        }
        fed_heap::written(START, LEN, Event::WriteBack);
        apart
    }

    const OUT: u64 = 3 * PATTERNS;
    const TABLES: u64 = Apart::OUT + 2;

    fn table(&self, n: u64) -> u64 {
        slots(self.views) + 2 * n * VIEW
    }

    fn describes(&self, n: u64, read: This, stored: This) {
        shown_view(read, self.table(n));
        stored_view(stored, self.table(n) + VIEW);
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        for (n, &given) in (0..).zip(&self.given) {
            turned(list, given, COMMON, COPIED_INTO);
            let size = [u64::from(RGBA8) | u64::from(SIDE) << 32, u64::from(SIDE) | 1 << 32, ROW];
            let from = [self.images.buffer as u64, 1, PATTERNS_AT + n * BYTES, size[0], size[1], size[2]];
            call(list, 16, [at(&[given as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(&from), 0]);
            turned(list, given, COPIED_INTO, READ);
        }
        self.out.into_iter().for_each(|out| turned(list, out, COMMON, STORED));
        for texture in [self.texture, self.over[0], self.over[1]] {
            taken(list, texture, AS_DRAWN);
            turned(list, texture, DRAWN, GONE);
        }
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn runs(&self, list: This, pipeline: This, table: u64, buffer: Option<usize>, groups: u64) {
        call(list, 25, [pipeline as u64]);
        call(list, 35, [0, self.table(table)]);
        if let Some(root) = buffer {
            call(list, root, [2, address(self.buffer)]);
        }
        call(list, 14, [groups, groups, 1]);
    }

    fn recorded(&self, list: This, image: u64) {
        const READ_FROM: usize = 43;
        const STORED_INTO: usize = 45;
        let (now, other) = (image % PATTERNS, (image + 1) % PATTERNS);
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        taken(list, self.texture, AS_STORED);
        self.runs(list, self.once[0], now, None, GROUPS_OF_ONE);
        self.runs(list, self.once[1], now, Some(STORED_INTO), GROUPS_OF_ONE);
        turned(list, self.texture, STORED, READ);
        passed(list, [SHADERS, SHADERS, STORING, READING]);
        self.runs(list, self.always[0], Apart::OUT, None, GROUPS_OF_ONE);
        self.runs(list, self.always[1], Apart::OUT + 1, Some(READ_FROM), GROUPS_OF_ONE);
        turned(list, self.texture, READ, GONE);
        for (n, over) in (0..).zip(self.over) {
            taken(list, over, AS_STORED);
            self.runs(list, self.always[0], (1 + n) * PATTERNS + other, None, 2 * GROUPS_OF_ONE);
            turned(list, over, STORED, GONE);
        }
        passed(list, [SHADERS, SHADERS, STORING, STORING]);
    }

    fn shown(&self, out: This) -> String {
        let texels = texels(out);
        assert_eq!(texels.len() as u64, BYTES);
        let holds = |pattern: &u64| {
            let of = (0..SIDE).flat_map(|y| (0..SIDE).flat_map(move |x| given_at(*pattern, x, y)));
            of.eq(texels.iter().copied())
        };
        (0..PATTERNS).find(holds).map_or("another".to_owned(), |pattern| pattern.to_string())
    }
}

const READING: u32 = 0x80;
const AS_DRAWN: [u32; 3] = [0x40, 0x8, 2];
const AS_STORED: [u32; 3] = [SHADERS, STORING, 3];

fn taken(list: This, resource: This, [stage, access, layout]: [u32; 3]) {
    let pair = |before: u32, after: u32| u64::from(before) | u64::from(after) << 32;
    let barrier = [pair(0, stage), pair(GONE_FROM, access), pair(GONE, layout), resource as u64, u32::MAX.into(), 0, 0, 1];
    call(list, 146, [1, at(&[1 | 1 << 32, at(&barrier)])]);
}

const GONE_FROM: u32 = 0x8000_0000;

fn apart(role: &str) {
    let scene = Apart::new();
    crate::pipeline::wait_until_all_made();
    for pipeline in scene.once {
        stands_for_test(crate::pipeline::program_hashes(pipeline).next().expect("a program"));
    }
    GIVES_NOTHING_BACK_FOR_TEST.store(role == NOT_GIVEN_BACK, Ordering::Relaxed);
    scene.begun();
    let said = |image: u64| println!("image {image} ends with sums {} {}", scene.shown(scene.out[0]), scene.shown(scene.out[1]));
    scene.images.all(|list, image| scene.recorded(list, image), said);
    let copy = |texture: This| crate::textures::resource::host_side(texture).expect("a host texture").0;
    let shares = [scene.texture, scene.over[0], scene.over[1]].map(|texture| copy(texture).shared());
    println!("the textures share their memory: {shares:?}");
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn what_is_filled_once_is_found_in_the_image_in_the_middle_though_its_memory_is_written_over() {
    if let Some((role, _)) = role() {
        apart(&role);
        return;
    }
    let test = "apart::what_is_filled_once_is_found_in_the_image_in_the_middle_though_its_memory_is_written_over";
    let told = told_by(test, [SHARES, NOT_FOLLOWED, KEPT_APART, NOT_GIVEN_BACK, OF_ITS_OWN]);
    let said = |texture: &dyn Fn(u64) -> String| -> Vec<String> {
        (1..=ONE_AT_A_TIME).chain([IMAGES]).map(|image| format!("{} {}", texture(image), image % PATTERNS)).collect()
    };
    let right = said(&|image| (image % PATTERNS).to_string());
    let lost = said(&|image| if image > LEARNS { "another".to_owned() } else { (image % PATTERNS).to_string() });
    assert_eq!(told.each_ref().map(|told| ends(told)), [&right, &right, &right, &lost, &right].map(|said| said.iter().collect::<Vec<_>>()));
    let again = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, 1, again - LEARNS, again - LEARNS, again]);
    let shares = |told: &String| told.matches("the textures share their memory: [true, true, true]").count();
    assert_eq!(told.each_ref().map(shares), [1, 1, 1, 1, 0]);
    let line = format!(" {LEARNS} as it reads what the title's image only fills, whose memory others share, and that was not kept apart yet");
    assert_eq!(told.each_ref().map(|told| told.contains(&line)), [false, false, true, true, false]);
    told.iter().for_each(|told| without_a_fault(told));
}
