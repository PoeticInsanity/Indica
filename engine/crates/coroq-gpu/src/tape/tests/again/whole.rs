// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod blurred;
mod by_hand;
mod cloth;
mod farthest;
mod guessed;
mod hair;
mod lasting;
mod limbs;
mod pieces;
mod skies;
mod strands;
mod sunlit;
mod wheels;
mod world;

use std::array::from_fn;
use std::ops::RangeInclusive;

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::super::program::{CBV, DESCRIPTOR, PIXEL, POSITION_ELEMENT, SRV, TARGET_ELEMENT, VERTEX};
use super::super::shade::D32;
use super::*;
use crate::host::Screen;
use world::*;

const BY_THE_TITLE: &str = "show each image, and the whole one half a step on";
const BY_THE_ENGINE: &str = "show each image, and the one in the middle of all that moves";
const BY_HALF_ALONE: &str = "show each image, and the one in the middle by half of its last step";
const CUT_AT_ITS_EDGES: &str = "show each image and the one in the middle, nothing sent beyond the edges";
const WITH_A_MARGIN: &str = "show each image and the one in the middle, sent as far as its camera turns";
const LESS_FAR_WHEN_IT_SLOWS: &str = "show each image and the one in the middle, less far when the camera slows down";
const TO_THE_NEXT: &str = "show each image and the one half way to the camera of the next";
const TOLD_LATE: &str = "show each image and the one half way to the camera of the next, told while the card draws";
const TWO_STEPS_BEGUN: &str = "show each image and the one in the middle, the title two images ahead";
const TO_THE_NEXT_OF_TWO: &str = "show each image and the one half way to the camera of the next, the title two images ahead";
const ROLES: [&str; 10] = [
    BY_THE_TITLE,
    BY_THE_ENGINE,
    BY_HALF_ALONE,
    CUT_AT_ITS_EDGES,
    WITH_A_MARGIN,
    LESS_FAR_WHEN_IT_SLOWS,
    TO_THE_NEXT,
    TOLD_LATE,
    TWO_STEPS_BEGUN,
    TO_THE_NEXT_OF_TWO,
];
const SLOWING: &str = "COROQ_MIDDLE_IMAGE_SLOWING";
const NEXT_CAMERA: &str = "COROQ_MIDDLE_IMAGE_NEXT_CAMERA";
const NEXT_BODY: &str = "COROQ_MIDDLE_IMAGE_NEXT_BODY";
const TABLES: &str = "COROQ_MIDDLE_IMAGE_TABLES";
const KEPT: &str = "COROQ_TEST_SCENE_PICTURES";

const WIDE: u32 = 480;
const HIGH: u32 = 270;
const LEVELS: u8 = 8;
const AS_DRAWN: &str = "it is 0.00 cm and 0.0000 degrees from the one drawn";

const BLOCK: u64 = 0x1000;
const CARDS: u64 = 0x2000;
const CARD: u64 = 128;
const LIMBS: u64 = 0x4000;
const MODELS: u64 = 0x4_0000;
const CORNER: u64 = 32;
const ENTRIES: u64 = 5;
const OUTSIDE: u64 = 0x100;
const READ_BY_NONE: u64 = 0x80;
const OF_ONE_THING: [u32; 10] = [0, 0, 4 | 1 << 24, 3 << 24, 0, 0, 1 << 16 | 282, 18, 2 << 16 | 8, 3 << 16 | 86];
const TOLD_AT_ONCE: &str = ", 1 of them half way to the camera the title had chosen for the next image, 0 to one";
const TOLD_AT_WORK: &str = ", 0 of them half way to the camera the title had chosen for the next image, 1 to one";
const ALIKE_ONCE_SENT: &str = ", 0 of 1 said something else once sent";
const LEFT_OUTSIDE: &str = ", 1.0 of number 86 left as the title has it, outside its graphics heap";

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if ROLES[1..].contains(&role) {
        child.env(SWITCH, "1");
    }
    if [TO_THE_NEXT, TOLD_LATE, TO_THE_NEXT_OF_TWO].contains(&role) {
        child.env(NEXT_CAMERA, "1");
    }
    if role == TOLD_LATE {
        child.env(NEXT_BODY, "1");
    }
    if role == LESS_FAR_WHEN_IT_SLOWS {
        child.env(SLOWING, "1");
    }
    let tables = [(BY_THE_ENGINE, "check"), (TWO_STEPS_BEGUN, "0")];
    tables.into_iter().filter(|(read_so, _)| *read_so == role).for_each(|(_, asked)| _ = child.env(TABLES, asked));
    blurred::switched(child, role);
    by_hand::switched(child, role);
    farthest::switched(child, role);
    guessed::switched(child, role);
    hair::switched(child, role);
    lasting::switched(child, role);
    pieces::switched(child, role);
    skies::switched(child, role);
    strands::switched(child, role);
    sunlit::switched(child, role);
    limbs::switched(child, role);
    cloth::switched(child, role);
    wheels::switched(child, role);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placed {
    Plainly,
    ByBones,
    ByNodes,
    AsHair,
    AsStrands,
    InTheWorld,
    AtItsPlace,
    Sunlit,
    FromTheSun,
}

fn placed_corners(how: Placed) -> Vec<u8> {
    const VIEW: u32 = 20;
    const POSE: u32 = 12;
    const CORNER: u32 = 4;
    const COLOUR: u32 = 8;
    const FROM_THE_EYE: u32 = 32;
    const ON_SCREEN: u32 = 36;
    const INDEX: u32 = 40;
    const PART: u32 = 41;
    const STANDS: u32 = 44;
    const MINUS: u32 = 48;
    const BONES: u32 = 52;
    const BODY: u32 = 56;
    const BONE: u32 = 44;
    const TOLD: u32 = 56;
    const POSED: u32 = 60;
    let [by_bones, by_nodes] = [Placed::ByBones, Placed::ByNodes].map(|other| how == other);
    let [as_strands, at_its_place] = [Placed::AsStrands, Placed::AtItsPlace].map(|other| how == other);
    let in_the_world = how == Placed::InTheWorld || at_its_place;
    let as_hair = how == Placed::AsHair || as_strands;
    let stands = how == Placed::Plainly || by_bones || by_nodes || as_hair || in_the_world;
    let through = |to: u32, from: u32, columns: u32, row: fn(u32, u32) -> u32| -> Vec<u32> {
        let column = |c: u32| {
            let part = |n: u32| [v_mul(PART, row(n, c), from + n), v_add(to + c, v(to + c), PART)].concat();
            [v_mov(to + c, row(3, c)), part(0), part(1), part(2)].concat()
        };
        (0..columns).flat_map(column).collect()
    };
    let first = if as_hair { hair::ROWS_BEFORE_ITS_PLACE } else { 0 };
    let pose = |n: u32| [v_mov(INDEX, number(first + n)), buffer_load4(POSE + 4 * n, 16, INDEX)].concat();
    let seen = |n: u32| s_buffer_load4(VIEW + 4 * n, 12, 0x160 + 16 * n);
    let astray = |n: u32| [v_mov(PART, STANDS + n), v_add(PART, MINUS + n, PART), v_add(FROM_THE_EYE + n, v(PART), FROM_THE_EYE + n)].concat();
    let bone = |n: u32| [buffer_load4(BONE + 4 * n, BONES, INDEX), v_add_integer(INDEX, number(1), INDEX)].concat();
    let posed = || {
        [
            s_load4(BONES, 8, 128),
            s_load4(BODY, 8, 160),
            v_mov(INDEX, number(3)),
            buffer_load4(TOLD, BODY, INDEX),
            v_add_integer(PART, v(TOLD), CORNER + 3),
            v_shift_left(INDEX, PART, 1),
            v_add_integer(INDEX, v(INDEX), PART),
            (0..3).flat_map(bone).collect(),
            through(POSED, CORNER, 3, |row, column| v(BONE + 4 * column + row)),
        ]
        .concat()
    };
    let code = [
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load4(12, 8, 0),
        s_load4(16, 8, 32),
        (0..4).flat_map(seen).collect(),
        match stands {
            true => [s_load4(40, 8, 64), s_buffer_load4(STANDS, 40, 0), s_buffer_load4(MINUS, 12, 0xC0)].concat(),
            false => Vec::new(),
        },
        if as_strands {
            strands::point(CORNER, COLOUR, PART)
        } else {
            [
                raw_view(36, 2),
                v_shift_left(INDEX, 0, 1),
                buffer_load4(CORNER, 36, INDEX),
                v_add_integer(INDEX, number(1), INDEX),
                buffer_load4(COLOUR, 36, INDEX),
            ]
            .concat()
        },
        if by_bones { posed() } else { Vec::new() },
        if by_nodes {
            [s_load4(BONES, 8, 128), buffer_load4(BONE, BONES, CORNER + 3), cloth::hung(CORNER, BONE, PART)].concat()
        } else {
            Vec::new()
        },
        (0..4).flat_map(pose).collect(),
        match how {
            _ if as_hair => through(FROM_THE_EYE, CORNER, 3, |row, column| v(POSE + 4 * column + row)),
            Placed::AtItsPlace => (0..3).flat_map(|n| v_add(FROM_THE_EYE + n, v(CORNER + n), POSE + n)).collect(),
            Placed::InTheWorld => {
                through(FROM_THE_EYE, CORNER, 3, |row, column| v(POSE + if row == 3 { 4 * column + 3 } else { 4 * row + column }))
            }
            _ => through(FROM_THE_EYE, if by_bones { POSED } else { CORNER }, 3, |row, column| v(POSE + 4 * row + column)),
        },
        match how {
            _ if in_the_world => (0..3).flat_map(|n| v_add(FROM_THE_EYE + n, MINUS + n, FROM_THE_EYE + n)).collect(),
            _ if stands => (0..3).flat_map(astray).collect(),
            _ => Vec::new(),
        },
        through(ON_SCREEN, FROM_THE_EYE, 4, |row, column| VIEW + 4 * row + column),
        if how == Placed::Sunlit { sunlit::found_in_the_map(FROM_THE_EYE) } else { Vec::new() },
        export(POSITION, from_fn(|n| ON_SCREEN + n as u32)),
        export(PARAMETER, if how == Placed::Sunlit { sunlit::told_of_it(COLOUR) } else { from_fn(|n| COLOUR + n as u32) }),
        vec![END],
    ]
    .concat();
    let in_the_table = |resource, offset, stride| Used { resource, root: TABLE, offset, stride, words: 4, at: 0, slot: 0 };
    let used = [
        in_the_table(CBV, 0, 0),
        in_the_table(SRV, 8, 16),
        vertices(2, 1),
        in_the_table(CBV, 16, 0),
        in_the_table(SRV, 32, 16),
        in_the_table(SRV, 40, 16),
    ];
    let points = [&used[..4], &[in_the_table(SRV, strands::POINTS as u32 * 8, 16)]].concat();
    let stage = Stage {
        at: VERTEX,
        parameters: &[
            Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 },
            Parameter { kind: DESCRIPTOR, registers: 2, at: 2, slot: 1 },
        ],
        used: match how {
            Placed::FromTheSun => &used[..3],
            Placed::Plainly | Placed::AsHair | Placed::InTheWorld | Placed::AtItsPlace | Placed::Sunlit => &used[..4],
            Placed::ByNodes => &used[..5],
            Placed::ByBones => &used,
            Placed::AsStrands => &points,
        },
        data: &[(0xc8, &[6, 1, 0, 0, 0, 0]), (0x188, &[1, 0, 0, 0])],
        code: &code,
    };
    program::container(&[stage], &[], &[POSITION_ELEMENT, VARIED])
}

fn coloured() -> Vec<u8> {
    let code = [
        interpolate(4, 0, 0),
        interpolate(5, 0, 1),
        interpolate(6, 0, 2),
        v_mov(7, ONE),
        export(COLOUR, [4, 5, 6, 7]),
        vec![END],
    ]
    .concat();
    seen(&code, &[], &[])
}

fn seen(code: &[u32], parameters: &[Parameter], used: &[Used]) -> Vec<u8> {
    let stage = Stage {
        at: PIXEL,
        parameters,
        used,
        data: &[
            (0x24, &[6, 1, 15, 0, 0, 0, 0, 0]),
            (0x124, &[1, 0, 0, 0]),
            (0x134, &(2u32 | 3 << 8).to_le_bytes()),
            (0x13c, &0xfu32.to_le_bytes()),
        ],
        code,
    };
    program::container(&[stage], &[POSITION_ELEMENT, VARIED], &[TARGET_ELEMENT])
}

fn written(address: u64, len: usize) {
    fed_heap::written(address as usize, len, Event::WriteBack);
}

fn laid(address: u64, corners: &[Corner]) -> [u64; 2] {
    write(address, corners);
    written(address, size_of_val(corners));
    [address, corners.len() as u64]
}

fn cleared(list: This, target: u64) {
    type Clear = extern "system" fn(This, u64, u32, f32, u8, u32, *const [u32; 4]);
    let clear = unsafe { std::mem::transmute::<*const (), Clear>((*list).table().add(51).read()) };
    clear(list, target, 1, 0.0, 0, 0, std::ptr::null());
}

fn rows_seen(address: u64, len: u64, slot: u64) {
    let seen = [1u64 << 32, 0x1688, 0, len / 16 | 16 << 32, 0, address, 0, 0];
    call(device(), 70, [at(&bytes(len)), at(&seen), slot]);
}

fn seen_card(card: u64, slot: u64) {
    rows_seen(card, CARD, slot);
}

#[derive(Clone, Copy, PartialEq)]
enum Taken {
    AsItIs,
    HalfAStepOn,
    HalfWay,
}

impl Taken {
    fn ahead(self) -> f64 {
        if self == Taken::AsItIs { 0.0 } else { 0.5 }
    }

    fn eye_before_the_hand(self, image: u64) -> Eye {
        if self == Taken::HalfWay { eye_half_way(image) } else { eye(image, self.ahead()) }
    }

    fn eye(self, image: u64) -> Eye {
        by_hand::of_the_title(self.eye_before_the_hand(image), self == Taken::HalfWay)
    }
}

const EACH: [Taken; 3] = [Taken::AsItIs, Taken::HalfAStepOn, Taken::HalfWay];

fn each_shown(role: &str) -> &'static [Taken] {
    match role {
        BY_THE_TITLE => &EACH,
        sunlit::BY_THE_TITLE => &EACH[..2],
        _ => &EACH[..1],
    }
}

struct Title {
    images: Images,
    views: This,
    depth: This,
    target: u64,
    tested: u64,
    drawing: This,
    outside: u64,
    parts: Vec<Part>,
    models: [[u64; 2]; THINGS],
    margins: Option<fn(u64) -> [f64; 4]>,
    sun: Option<sunlit::Sun>,
}

impl Title {
    fn new(role: &str) -> Title {
        let images = Images { picture: committed(&plane(WIDE, HIGH, TARGET)), ..Images::new() };
        let depth = committed(&shaped([WIDE, HIGH, 1], 1, 39, DEPTH));
        let (target, tested) = (slots(descriptor_heap(2, 1, false)), slots(descriptor_heap(3, 1, false)));
        drawn_view(images.picture, target);
        call(device(), 21, [depth as u64, at(&[D32, 3, 0, 0, 0, 0]), tested]);
        let parts = still();
        let mut next = START as u64 + MODELS;
        let models = from_fn(|n| {
            let corners = if n == 0 { parts.iter().flat_map(|part| &part.corners).copied().collect() } else { thing(n) };
            let from = next;
            next += size_of_val(&corners[..]) as u64;
            assert!(next <= START as u64 + OWN, "no room for the models");
            laid(from, &corners)
        });
        let title = Title {
            images,
            views: descriptor_heap(0, ENTRIES as u32 * THINGS as u32 * PLACES as u32 + 1, true),
            depth,
            target,
            tested,
            drawing: match sunlit::is_lit(role) {
                true => drawing_pipeline(&placed_corners(Placed::Sunlit), &sunlit::shaded(), true),
                false => drawing_pipeline(&placed_corners(Placed::Plainly), &coloured(), true),
            },
            outside: unsafe { VirtualAlloc(std::ptr::null(), (PLACES * OUTSIDE) as usize, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as u64,
            parts,
            models,
            margins: match role {
                CUT_AT_ITS_EDGES => Some(|_| [0.0; 4]),
                WITH_A_MARGIN => Some(margins),
                _ => None,
            },
            sun: sunlit::is_lit(role).then(|| sunlit::Sun::new(role)),
        };
        for (place, n) in (0..PLACES).flat_map(|place| (0..THINGS as u64).map(move |n| (place, n))) {
            title.describes(title.table(place, n), place, n);
        }
        if let Some(sun) = &title.sun {
            sun.map_described(title.table(PLACES, 0));
        }
        title
    }

    fn describes(&self, table: u64, place: u64, thing: u64) {
        let (memory, outside) = (START as u64 + place * PLACE, self.outside + place * OUTSIDE);
        call(device(), 17, [at(&[memory + BLOCK, 512]), table]);
        seen_card(memory + CARDS + thing * CARD, table + VIEW);
        match &self.sun {
            Some(sun) => sun.described(memory, thing, table + 2 * VIEW),
            None => {
                call(device(), 17, [at(&[outside, 80]), table + 2 * VIEW]);
                call(device(), 17, [at(&[outside + READ_BY_NONE, 80]), table + 3 * VIEW]);
            }
        }
    }

    fn table(&self, place: u64, thing: u64) -> u64 {
        slots(self.views) + ENTRIES * (place * THINGS as u64 + thing) * VIEW
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        turned(list, self.images.picture, COMMON, DRAWN);
        turned(list, self.depth, COMMON, DEPTHS);
        if let Some(sun) = &self.sun {
            sun.begun(list);
        }
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn told_of(&self, place: u64, image: u64, taken: Taken) -> [u64; 2] {
        let (memory, ahead) = (START as u64 + place * PLACE, taken.ahead());
        let (eye, former) = (taken.eye(image), taken.eye(image - 1));
        write(memory + BLOCK, &eye.block(&former));
        [0, READ_BY_NONE].into_iter().for_each(|at| self.stands_outside(place, at, &eye));
        let [now, before] = match &self.sun {
            Some(sun) if sun.all_stands => [things(1, 0.0, &Taken::AsItIs.eye(1)); 2],
            _ => [image, image - 1].map(|image| things(image, ahead, &taken.eye_before_the_hand(image))),
        };
        let cards: [_; THINGS] = from_fn(|n| [now[n].card(&eye), before[n].card(&eye)]);
        write(memory + CARDS, &cards);
        written(memory + BLOCK, (CARDS - BLOCK) as usize + size_of_val(&cards));
        if let Some(sun) = &self.sun {
            sun.told_of(memory, &eye, image, &cards);
        }
        laid(memory + LIMBS, &walker(image, ahead))
    }

    fn stands_outside(&self, place: u64, at: u64, eye: &Eye) {
        write(self.outside + place * OUTSIDE + at, &eye.stands());
    }

    fn sent_of_the_still(&self, image: u64, ahead: f64) -> Vec<[u64; 2]> {
        let Some(margins) = self.margins else { return vec![[0, self.models[0][1]]] };
        let (eye, margins) = (eye(image, ahead), margins(image));
        let mut runs: Vec<[u64; 2]> = Vec::new();
        let mut first = 0;
        for part in &self.parts {
            let many = part.corners.len() as u64;
            if eye.sees(part, margins) {
                match runs.last_mut() {
                    Some([from, len]) if *from + *len == first => *len += many,
                    _ => runs.push([first, many]),
                }
            }
            first += many;
        }
        runs
    }

    fn begins_to_draw(&self, list: This, drawing: This) {
        call(list, 52, [self.target, at(&[0.45f32, 0.6, 0.85, 1.0]), 0, 0]);
        cleared(list, self.tested);
        call(list, 25, [drawing as u64]);
        call(list, 20, [4]);
        call(list, 21, [1, at(&[0.0f32, 0.0, WIDE as f32, HIGH as f32, 0.0, 1.0])]);
        call(list, 22, [1, at(&[0u32, 0, WIDE, HIGH])]);
        call(list, 50, [1, at(&[self.target]), 0, at(&[self.tested])]);
    }

    fn recorded(&self, list: This, place: u64, image: u64, taken: Taken) {
        let limbs = self.told_of(place, image, taken);
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        if let Some(sun) = &self.sun {
            let models = from_fn(|n| if n == WALKER { limbs } else { self.models[n] });
            sun.shaded_from(list, models, |thing| self.table(place, thing));
        }
        self.begins_to_draw(list, self.drawing);
        for (n, model) in self.models.into_iter().enumerate() {
            let [corners, many] = if n == WALKER { limbs } else { model };
            let table = self.table(place, n as u64);
            let layout = if self.sun.is_some() { at(&sunlit::OF_ONE_THING) } else { at(&OF_ONE_THING) };
            crate::submission::tablefill::filled(table, layout);
            call(list, 36, [0, table]);
            if self.sun.is_some() {
                sunlit::map_shown(list, self.table(PLACES, 0));
            }
            let runs = if n == 0 { self.sent_of_the_still(image, taken.ahead()) } else { vec![[0, many]] };
            for [first, many] in runs {
                call(list, 44, [1, corners + first * CORNER]);
                call(list, 12, [many, 1, 0, 0]);
            }
        }
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

fn next_is_chosen() {
    let eye = eye(NEXT.load(Ordering::Acquire), 0.0);
    crate::host::middle::title_will_draw_its_body(|| Some(crate::TitleBody::default()));
    crate::host::middle::title_chose_its_camera(eye.turned(), eye.stands(), None);
}

fn played(role: &str, folder: &Path) {
    let title = Title::new(role);
    let all = (1..=LAST, each_shown(role));
    shows(&title, role, folder, all, |list, sent, image, taken| title.recorded(list, sent % PLACES, image, taken));
}

fn shows(
    title: &Title, role: &str, folder: &Path, (images, each): (RangeInclusive<u64>, &[Taken]), recorded: impl Fn(This, u64, u64, Taken),
) {
    crate::pipeline::wait_until_all_made();
    crate::presentation::keep_alive::off_for_test();
    let told_late = match role {
        TOLD_LATE | by_hand::CHOSEN_LATE => Some([next_is_chosen as fn(); 2]),
        _ => limbs::told_late(role).or(guessed::told_late(role)).or_else(|| cloth::told_late(role)),
    };
    if let Some([meanwhile, _]) = told_late {
        crate::host::middle::MEANWHILE_FOR_TEST.set(meanwhile).expect("set once");
    }
    let before = |image: u64| {
        told_late.into_iter().for_each(|[_, at_last]| at_last());
        NEXT.store(image, Ordering::Release);
        if role != BY_HALF_ALONE {
            crate::host::middle::title_clock_moved(step(image) as f32 / 60.0);
            crate::host::middle::image_built(image);
        }
        by_hand::is_read(role);
        if role != BY_HALF_ALONE && told_late.is_none() {
            next_is_chosen();
        }
        by_hand::moves(role);
    };
    let begun = if [TWO_STEPS_BEGUN, TO_THE_NEXT_OF_TWO].contains(&role) { 2 } else { 1 };
    (0..begun).for_each(|n| before(images.start() + n));
    title.begun();
    let host = crate::host::host().expect("a card");
    let screen = Screen::new(host, [WIDE, HIGH]);
    let mut sent = 0;
    for image in images {
        before(image + begun);
        let mut shown = 0;
        for &taken in each {
            sent += 1;
            waited(title.images.fence, u64::saturating_sub(sent, PLACES));
            let list = title.images.opened(sent % PLACES);
            recorded(list, sent, image, taken);
            title.images.sent(list, sent);
            limbs::is_sent(role, sent, image);
            if by_hand::is_sent_twice(role) {
                sent += 1;
                waited(title.images.fence, u64::saturating_sub(sent, PLACES));
                let list = title.images.opened(sent % PLACES);
                recorded(list, sent - 1, image, taken);
                title.images.sent(list, sent);
            }
            title.stands_outside(sent % PLACES, 0, &eye(image + 1, 0.0));
            let before = screen.presents();
            guessed::is_read(role, image + 1);
            crate::host::middle::presents_for_test(image);
            title.images.shown();
            cloth::is_written_soon(role, title.images.fence, (sent, image));
            for texels in screen.last(screen.presents() - before) {
                let bytes: Vec<u8> = texels.into_iter().flatten().collect();
                std::fs::write(folder.join(format!("{image:02}-{shown}.rgba")), bytes).expect("a picture kept");
                shown += 1;
            }
        }
    }
    waited(title.images.fence, sent);
    host.log_messages();
}

type Shown = Vec<Vec<Vec<u8>>>;

fn read(folder: &Path) -> Shown {
    let of = |image: u64| (0..).map_while(move |n| std::fs::read(folder.join(format!("{image:02}-{n}.rgba"))).ok());
    if let Some(kept) = std::env::var_os(KEPT) {
        let kept = Path::new(&kept).join(folder.file_name().expect("a name"));
        std::fs::create_dir_all(&kept).expect("a folder for the pictures");
        for file in std::fs::read_dir(folder).expect("the pictures").flatten().filter(|file| file.path().is_file()) {
            std::fs::copy(file.path(), kept.join(file.file_name())).expect("a picture copied");
        }
    }
    (1..=LAST).map(|image| of(image).collect()).collect()
}

fn apart(one: &[u8], other: &[u8]) -> f64 {
    let far = |(a, b): (&[u8], &[u8])| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > LEVELS);
    let texels = one.chunks_exact(4).zip(other.chunks_exact(4));
    100.0 * texels.filter(|&two| far(two)).count() as f64 / f64::from(WIDE * HIGH)
}

fn at_most(image: u64, held: f64, known: bool) -> f64 {
    match image {
        image if !known && TURNS_AT_ANOTHER_SPEED.contains(&image) => f64::INFINITY,
        image if !known && FLICKS.contains(&image) => held / 2.0,
        THROWN | BOUNCES => held / 3.0,
        image if image < CLOSER => 0.5,
        _ => held / 5.0,
    }
}

fn follow(images: RangeInclusive<u64>, [title, too, next]: &[Shown; 3], what: &str) {
    let mut wrong = Vec::new();
    for image in images {
        let [title, too, next] = [title, too, next].map(|of| &of[image as usize - 1]);
        let ([now, half, half_way], [too_now, too], [next_now, next]) = (&title[..], &too[..], &next[..]) else {
            panic!("image {image}: {} by the title, {} and {} by the engine", title.len(), too.len(), next.len());
        };
        let (held, too, next) = (apart(now, half), apart(too, half), apart(next, half_way));
        println!("image {image}: {held:.2} % apart when held; in the middle {too:.3} %, half way to the next camera {next:.3} %");
        for (holds, wrongly) in [
            (now == too_now && now == next_now, "the title's own one is not as it draws it"),
            (held > 0.2, "too little moves to tell"),
            (too < held / 5.0, "not where a whole one would show it"),
            (next < held / 5.0, "not where one half way to the next camera would show it"),
        ] {
            if !holds {
                wrong.push(format!("image {image}, {what}: {wrongly}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_image_in_the_middle_shows_what_a_whole_one_would() {
    if let Some((role, folder)) = role() {
        played(&role, &folder);
        return;
    }
    let (told, seen) = told_and_kept("whole::an_image_in_the_middle_shows_what_a_whole_one_would", ROLES, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    for told in [&told[1], &told[8]] {
        assert!(told.matches(AS_DRAWN).count() as u64 >= LAST - 4, "the camera chosen for each image is not the one it is drawn with");
    }
    assert!(told[1].matches(LEFT_OUTSIDE).count() as u64 >= LAST - 4, "what no program reads outside the heap is not told of");
    assert!(told[1].matches(ALIKE_ONCE_SENT).count() as u64 >= LAST - 4, "the tables are not read as the title closes its lists");
    let often = [(6, TOLD_AT_ONCE), (7, TOLD_AT_WORK), (9, TOLD_AT_ONCE)];
    let often = often.map(|(role, line)| told[role].matches(line).count() as u64);
    assert!(often.iter().all(|&often| often >= LAST - 4), "the camera of the next image is not the one gone to: {often:?}");
    let [title, engine, by_half, edges, margin, slowing, to_the_next, late, two_begun, to_the_next_of_two] = &seen;
    assert!(engine == two_begun, "what the title has begun since, or its tables read once sent, moves the image in the middle elsewhere");
    assert!(to_the_next == to_the_next_of_two, "the camera gone to is not the one of the next image");
    let mut wrong = Vec::new();
    for (n, whole) in title.iter().enumerate() {
        let image = n as u64 + 1;
        let [now, half, half_way] = &whole[..] else { panic!("image {image}: {} shown by the title", whole.len()) };
        assert_eq!(apart(&engine[n][0], now), 0.0, "image {image}: the title's own one is not as it draws it");
        let held = apart(now, half);
        let [by_the_clock, by_half, slowing] = [engine, by_half, slowing].map(|of| of[n].get(1).map(|shown| apart(shown, half)));
        let after = to_the_next[n].get(1).map(|shown| apart(shown, half));
        let [to_the_next, late] = [to_the_next, late].map(|of| of[n].get(1).map(|shown| apart(shown, half_way)));
        let [left_out, still_out] = [edges, margin].map(|of| Some(apart(of[n].get(1)?, engine[n].get(1)?)));
        println!(
            "image {image:2}: {held:5.2} % apart when held; in the middle {by_the_clock:.2?} by the clock, \
             {by_half:.2?} by half of the last step, {slowing:.2?} less far when it slows, \
             {after:.2?} half way to the next camera, {to_the_next:.2?} from half way itself, {late:.2?} told late; \
             left out {left_out:.2?} at the edges, {still_out:.2?} with the margin"
        );
        let mut expected = |holds: bool, what: &str| if !holds { wrong.push(format!("image {image}: {what}")) };
        if [ELSEWHERE, CLOSER].contains(&image) {
            expected([by_the_clock, by_half, slowing, to_the_next, late].iter().all(Option::is_none), "an image between two shots");
            continue;
        }
        let (Some(by_the_clock), Some(left_out), Some(still_out)) = (by_the_clock, left_out, still_out) else {
            expected(false, "no image in the middle");
            continue;
        };
        expected(by_the_clock < at_most(image, held, false), "the one in the middle is not where a whole one would be");
        expected(to_the_next.is_some_and(|shown| shown < at_most(image, held, true)), "the camera of the next image does not lead there");
        expected(late == to_the_next, "a camera told while the card draws, a body waited for in vain, does not lead where it does when told before");
        expected(
            match slowing {
                None => image == NEARLY_STILL,
                Some(slowing) if SLOWS.contains(&image) => slowing < by_the_clock,
                Some(slowing) => image != NEARLY_STILL && (slowing - by_the_clock).abs() < 0.1,
            },
            "a camera that slows down is not taken less far, or another one is",
        );
        expected(still_out <= left_out, "the margin leaves out more than none");
        expected(!SPINS.contains(&image) || still_out == 0.0 && left_out > 0.0, "the margin does not cover what a steady turn uncovers");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
