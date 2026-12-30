// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle;

const AS_FAR: &str = "show each image and the one in the middle, turned by the mouse, its pieces sorted as far as the title looked";
const AS_COPIED: &str = "show each image and the one in the middle, turned by the mouse, its pieces sorted from where the title looked";
const AS_THE_IMAGE: &str = "show each image and the one in the middle, turned by the mouse, its pieces sorted by the image's own edges";
const AT_REST: &str = "show each image and the one in the middle, turned by the mouse, its pieces sorted where the title looked no farther";
const SHUTS: &str = "show each image and the one in the middle, turned by the mouse, its pieces sorted as a margin opens and shuts";
const SHUTS_COPIED: &str = "show each image and the one in the middle, turned by the mouse, its pieces copied as a margin opens and shuts";
const SORTS_AS_FAR: &str = "COROQ_VIEW_MARGIN_PIECES";
const FOR_TEST: &str = "COROQ_MIDDLE_IMAGE_FOR_TEST";
const FOR_EACH: [(&str, &str); 2] = [(AS_COPIED, "pieces stay"), (SHUTS_COPIED, "pieces are always copied")];
const SORTED: &str = "the pieces of objects sorted ";
const TURNED_SINCE: &str = " of them turned by the hand once copied, 2.";

const TURNED: RangeInclusive<u64> = 2..=6;
const OPEN: RangeInclusive<u64> = 1..=2;
const GONE_FROM: u64 = 4;
const PICTURES_KEPT: usize = 8;
const PIECES: usize = 256;
const EACH_WAY: usize = PIECES / 4;
const ON_ONE_EDGE: usize = EACH_WAY / 4;
const ASKED: u64 = 0x8_0000;
const ANSWERED: u64 = 0x9_0000;
const ROOM: u64 = 0x1000;
const A_HAIR: f64 = 0.03;
const TOO_FAR: f64 = 21.0;
const AWAY: f64 = 100.0;
const MINUS: u32 = 243;
const LAYOUT: [u32; 9] = [0, 0, 3 | 1 << 24, 1 << 8 | 1 << 24, 0, 0, 1 << 16 | 1001, 2 << 16 | 1002, 18];

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if is_one(role) {
        child.env(SORTS_AS_FAR, if role == AS_THE_IMAGE { "0" } else { "1" });
    }
    FOR_EACH.into_iter().filter(|(of, _)| *of == role).for_each(|(_, how)| _ = child.env(FOR_TEST, how));
}

pub(super) fn is_one(role: &str) -> bool {
    [AS_FAR, AS_COPIED, AS_THE_IMAGE, AT_REST, SHUTS, SHUTS_COPIED].contains(&role)
}

fn looks(role: &str, image: u64) {
    let shut = role == AT_REST || [SHUTS, SHUTS_COPIED].contains(&role) && !OPEN.contains(&image);
    let sides = if shut { [0.0; 4] } else { by_hand::AS_FAR_AS };
    for _ in 0..if shut && image == GONE_FROM { PICTURES_KEPT } else { 1 } {
        middle::title_looks_from(eye(image, 0.0).turned(), None, sides, 0.0);
    }
}

#[derive(Clone, Copy)]
enum Through {
    TheLens,
    TheProduct,
}

const EACH_THROUGH: [Through; 2] = [Through::TheLens, Through::TheProduct];

fn sorting(through: Through) -> Vec<u8> {
    let seen = |to: u32, by: u32| {
        [v_mul(to, by, 2), v_mul(14, by + 4, 3), v_add(to, v(to), 14), v_mul(14, by + 8, 4), v_add(to, v(to), 14)].concat()
    };
    let placed = |to: u32, axis: u32, scale: u32, off: u32| [v_mul(to, scale, axis), v_mul(14, off, 8), v_add(to, v(to), 14)].concat();
    let rows = |to: u32, at: u32| (0..3).flat_map(|n| s_buffer_load4(to + 4 * n, 12, at + 16 * n)).collect::<Vec<_>>();
    let [across, above, ahead] = [9, 10, 11];
    let code = [
        s_shift_left(1, 1, 6),
        v_add_integer(1, 1, 0),
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load4(12, 8, 0),
        s_load4(16, 8, 32),
        s_load4(20, 8, 64),
        buffer_load4(2, 16, 1),
        match through {
            Through::TheLens => [
                rows(24, 0x00),
                rows(36, 0x40),
                seen(6, 24),
                seen(7, 25),
                seen(8, 26),
                placed(across, 6, 36, 44),
                placed(above, 7, 41, 45),
                v_mul(ahead, 47, 8),
            ]
            .concat(),
            Through::TheProduct => [rows(24, 0x160), seen(across, 24), seen(above, 25), seen(ahead, 27)].concat(),
        },
        v_add(16, v(ahead), across),
        v_mul(12, MINUS, across),
        v_add(17, v(ahead), 12),
        v_mul(12, MINUS, above),
        v_add(18, v(ahead), 12),
        v_add(19, v(ahead), above),
        buffer_store4(16, 20, 1),
        vec![END],
    ]
    .concat();
    let used = |resource: u8, offset: u32, stride: u32| Used { resource, root: TABLE, offset, stride, words: 4, at: 0, slot: 0 };
    let stage = Stage {
        at: COMPUTE,
        parameters: &[Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 }],
        used: &[used(CBV, 0, 0), used(SRV, 8, 16), used(UAV, 16, 16)],
        data: &[
            (0x24, &(1u32 << 1 | 1 << 7).to_le_bytes()),
            (0x28, &LANES_IN_A_GROUP.to_le_bytes()),
            (0x2c, &1u32.to_le_bytes()),
            (0x30, &1u32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[], &[])
}

fn along_its_edges(eye: &Eye, beyond: f64) -> Vec<[f32; 4]> {
    let seen = eye.directions();
    let [across, up, ahead]: [[f64; 3]; 3] = from_fn(|k| seen.map(|axis| axis[k]));
    let wide = |tangent: f64| ((tangent.atan().to_degrees() + beyond).to_radians()).tan() / tangent;
    let [x, y] = [across, up].map(|way| wide(way.iter().map(|n| n * n).sum::<f64>().sqrt()));
    let on = |[a, b]: [f64; 2]| from_fn(|n| if n == 3 { 1.0 } else { (AWAY * (ahead[n] + a * across[n] + b * up[n])) as f32 });
    let part = if beyond > 0.0 { 0.2 } else { 1.0 };
    let steps = (0..ON_ONE_EDGE).map(|n| part * (2.0 * n as f64 / (ON_ONE_EDGE - 1) as f64 - 1.0));
    steps.flat_map(|n| [[-x, n * y], [x, n * y], [n * x, y], [n * x, -y]]).map(on).collect()
}

struct Sorted {
    role: String,
    title: Title,
    views: This,
    sorting: [This; 2],
}

impl Sorted {
    fn new(role: &str) -> Sorted {
        let sorted = Sorted {
            role: role.to_owned(),
            title: Title::new(role),
            views: descriptor_heap(0, 6 * (*WALKS.end() as u32 + 1), true),
            sorting: EACH_THROUGH.map(|through| compute_pipeline(&sorting(through))),
        };
        for pipeline in sorted.sorting {
            let program = crate::pipeline::program_hashes(pipeline).next().expect("a program").to_owned();
            middle::stands_for_test(&program);
            middle::pieces::for_test::sorts(&program);
        }
        sorted
    }

    fn sorts(&self, list: This, place: u64, image: u64) {
        looks(&self.role, image);
        let between = eye_half_way(image).turned_by_hand(by_hand::turned_by()[1], [0.0; 3]);
        let shown = eye(image, 0.0).turned_by_hand(by_hand::turned_by()[0], [0.0; 3]);
        let asked = [(&between, -A_HAIR), (&shown, -A_HAIR), (&shown, A_HAIR), (&shown, TOO_FAR)];
        let asked = asked.map(|(eye, beyond)| along_its_edges(eye, beyond)).concat();
        let from = START as u64 + ASKED + image * ROOM;
        write(from, &asked);
        written(from, size_of_val(&asked[..]));
        call(list, 32, [2, at(&[self.views, self.title.images.samplers])]);
        for (n, sorting) in self.sorting.into_iter().enumerate() {
            let table = slots(self.views) + 3 * (2 * image + n as u64) * VIEW;
            call(device(), 17, [at(&[START as u64 + place * PLACE + BLOCK, 512]), table]);
            rows_seen(from, 16 * PIECES as u64, table + VIEW);
            let stored = [1u64 << 32, answered(image, n) / 16, PIECES as u64 | 16 << 32, 0, 0];
            call(device(), 19, [self.title.images.buffer as u64, 0, at(&stored), table + 2 * VIEW]);
            call(list, 25, [sorting as u64]);
            crate::submission::tablefill::filled(table, at(&LAYOUT));
            call(list, 35, [0, table]);
            call(list, 14, [PIECES as u64 / u64::from(LANES_IN_A_GROUP), 1, 1]);
        }
    }

    fn kept(&self, folder: &Path) {
        let host = crate::host::host().expect("a card");
        let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
        for (image, n) in WALKS.flat_map(|image| [(image, 0), (image, 1)]) {
            let from = heap.offset_in(START as u64 + answered(image, n)).expect("inside");
            let words = read_back(host, &card, &heap.buffer, from, 4 * PIECES);
            let kept: Vec<u8> = words.chunks(4).map(|piece| u8::from(piece.iter().all(|&word| f32::from_bits(word) > 0.0))).collect();
            std::fs::write(folder.join(format!("{image:02}-{n}.kept")), kept).expect("the pieces kept");
        }
    }
}

fn answered(image: u64, n: usize) -> u64 {
    ANSWERED + (2 * image + n as u64) * ROOM
}

fn kept_of_each(folder: &Path) -> [Vec<[usize; 4]>; 2] {
    let counted = |image: u64, n: usize| {
        let kept = std::fs::read(folder.join(format!("{image:02}-{n}.kept"))).expect("the pieces kept");
        from_fn(|way| kept[way * EACH_WAY..(way + 1) * EACH_WAY].iter().filter(|kept| **kept == 1).count())
    };
    from_fn(|n| TURNED.map(|image| counted(image, n)).collect())
}

fn every_piece(folder: &Path) -> Vec<Vec<u8>> {
    let of = |(image, n): (u64, usize)| std::fs::read(folder.join(format!("{image:02}-{n}.kept"))).expect("the pieces kept");
    WALKS.flat_map(|image| [(image, 0), (image, 1)]).map(of).collect()
}

fn copies(told: &str) -> [u64; 2] {
    let line = told.lines().find_map(|line| line.find(SORTED).map(|at| &line[at..])).expect("what was sorted is told");
    let before = |what: &str| line[..line.find(what).expect("told")].rsplit(' ').next().and_then(|times| times.parse().ok());
    [" times as far as", " times without a margin"].map(|what| before(what).expect("a number"))
}

fn sorted(role: &str, folder: &Path) {
    by_hand::turns_the_title(false, 0);
    let sorted = Sorted::new(role);
    shows(&sorted.title, role, folder, (WALKS, &EACH[..1]), |list, sent, image, taken| {
        sorted.sorts(list, sent % PLACES, image);
        sorted.title.recorded(list, sent % PLACES, image, taken);
    });
    println!("{}", crate::host::middle::pieces_sorted_since_the_last_line().unwrap_or_default());
    sorted.kept(folder);
}

#[test]
fn nothing_is_copied_for_a_sort_while_the_title_looks_no_farther() {
    if let Some((role, folder)) = role() {
        return sorted(&role, &folder);
    }
    let test = "whole::pieces::nothing_is_copied_for_a_sort_while_the_title_looks_no_farther";
    let roles = [AT_REST, AS_THE_IMAGE, SHUTS, SHUTS_COPIED];
    let kept = |folder: &Path| (every_piece(folder), read(folder));
    let (told, [rests, own, shuts, copied]) = told_and_kept(test, roles, |folders| folders.map(kept));
    told.iter().for_each(|told| without_a_fault(told));
    let made = [0, 2, 3].map(|n| copies(&told[n]));
    println!("copies wider, and without a margin: {made:?}");
    let each_image = EACH_THROUGH.len() as u64;
    let [open, shut] = [OPEN.count() as u64, WALKS.end() - OPEN.end()].map(|images| images * each_image);
    let until_gone = (GONE_FROM - OPEN.end() - 1) * each_image;
    assert_eq!(made, [[0, 0], [open, until_gone], [open, shut]]);
    for (what, one, other) in [("at rest", &rests, &own), ("once shut", &shuts, &copied)] {
        assert!(one.0 == other.0, "{what}: not the same pieces");
        assert!(one.1 == other.1, "{what}: not the same pictures");
    }
    assert!(shuts.0 != own.0, "the margin that was open kept nothing more");
}

#[test]
fn a_sort_goes_as_far_and_sees_through_the_camera_the_hand_turned() {
    if let Some((role, folder)) = role() {
        return sorted(&role, &folder);
    }
    let test = "whole::pieces::a_sort_goes_as_far_and_sees_through_the_camera_the_hand_turned";
    let (told, [far, copied, own]) = told_and_kept(test, [AS_FAR, AS_COPIED, AS_THE_IMAGE], |folders| folders.map(kept_of_each));
    told.iter().for_each(|told| without_a_fault(told));
    for (role, [lens, product]) in [(AS_FAR, &far), (AS_COPIED, &copied), (AS_THE_IMAGE, &own)] {
        println!("kept inside the one between, inside the title's, outside it, far from it: {lens:?}, by its product {product:?}, {role}");
    }
    assert!(told[0].contains(TURNED_SINCE), "{}", told[0]);
    let [_, left_behind] = &copied;
    assert!(left_behind.iter().all(|&[_, inside, ..]| inside < EACH_WAY), "{left_behind:?}");
    let [lens, product] = &far;
    assert!(lens.iter().all(|kept| *kept == [EACH_WAY, EACH_WAY, EACH_WAY, 0]), "{lens:?}");
    assert!(product.iter().all(|&[_, inside, outside, far]| [inside, outside, far] == [EACH_WAY, 0, 0]), "{product:?}");
}
