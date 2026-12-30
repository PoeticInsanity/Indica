// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::*;
use crate::device::primitive::encode_half;

const STRANDS_TOO: &str = "show each image and the one in the middle, with strands that move on whoever wears them";
const GROWN_FROM_WHAT_IS_LEFT: &str = "show each image and the one in the middle, with strands made from what the image before left there";
const TO_THE_NEXT: &str = "show each image and the one half way to the camera of the next, with strands that move on whoever wears them";

const FIRST: u64 = CLOSER + 1;
const LAST_ONE: u64 = ASIDE - 1;
const RECORDS: u64 = 0x3000;
const RECORD: usize = 176;
const GROUP: usize = 336;
const OF_ONE: u64 = 0x200;
const GROWN: u64 = 0x6000;
const POINT: usize = 16;
const ENTRIES_OF_A_HEAD: u64 = 7;
const GROUPS: u64 = 5;
pub(super) const POINTS: u64 = 6;
const WEARERS: [usize; 2] = [WALKER, 4];
const OF_ONE_HEAD: [u32; 13] = [
    0,
    0,
    ENTRIES_OF_A_HEAD as u32 | 4 << 24,
    3 << 24,
    0,
    0,
    1 << 16 | 184,
    4 << 16 | 282,
    (GROUPS as u32) << 16 | 192,
    (POINTS as u32) << 16 | 253,
    18,
    2 << 16 | 8,
    3 << 16 | 86,
];

const LOW: f32 = -2.0;
const REACH: f32 = 4.0;
const CELL: f32 = REACH / 65535.0;
const STRANDS: usize = 24;
const OF_A_STRAND: usize = 36;
const TURNS: f64 = 5.0;
const RISES: f64 = 0.06;
const WHOLE: u64 = (STRANDS * OF_A_STRAND * POINT) as u64;
const PLAIN_ALONE: u64 = (STRANDS * POINT) as u64;
const OTHERS: usize = 5;
const NOWHERE: u32 = u32::MAX;
const OF_A_GUIDE: f32 = 0.125;
const AT_ONCE: u32 = 32;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [STRANDS_TOO, GROWN_FROM_WHAT_IS_LEFT, TO_THE_NEXT].contains(&role) {
        child.env(SWITCH, "1");
    }
    if role == TO_THE_NEXT {
        child.env(NEXT_CAMERA, "1");
    }
}

pub(super) fn point(corner: u32, colour: u32, part: u32) -> Vec<u32> {
    let placed = |n: u32| {
        [
            v_shift_left(part, corner + n, 16),
            v_shift_right(part, part, 16),
            v_to_float(part, part),
            v_times(part, CELL, part),
            v_add(corner + n, MINUS_TWO, part),
            v_mul(colour + n, HALF, corner + n),
            v_add(colour + n, HALF, colour + n),
        ]
        .concat()
    };
    [s_load4(36, 8, POINTS as u32 * VIEW as u32), buffer_load4(corner, 36, 0), (0..3).flat_map(placed).collect()].concat()
}

fn ring(degrees: f64, height: f64) -> Vec<[f64; 3]> {
    let strand = |n: usize| {
        let (sine, cosine) = (degrees + 360.0 * n as f64 / STRANDS as f64).to_radians().sin_cos();
        let of = boxed([0.48, -0.02, height], [0.52, 0.02, height + 0.8], [1.0; 3], &Pose::upright([0.0; 3], 0.0));
        let turned = move |[[x, y, z, _], _]: Corner| {
            let [x, y, z] = [x, y, z].map(f64::from);
            [x * cosine - y * sine, x * sine + y * cosine, z]
        };
        of.into_iter().map(turned).collect::<Vec<_>>()
    };
    (0..STRANDS).flat_map(strand).collect()
}

fn points(now: &[[f64; 3]], before: &[[f64; 3]]) -> Vec<[u32; 4]> {
    let of = |(now, before): (&[f64; 3], &[f64; 3])| {
        let cells = |n: usize| {
            let cell = ((now[n] as f32 - LOW) / CELL).round() as u32;
            cell | u32::from(encode_half((now[n] - before[n]) as f32)) << 16
        };
        [cells(0), cells(1), cells(2), 0x3c00]
    };
    now.iter().zip(before).map(of).collect()
}

fn grown_once(ahead: f64) -> This {
    let grown = points(&ring(0.0, RISES * ahead), &ring(0.0, RISES * (ahead - 1.0)));
    let kept = committed(&bytes(WHOLE + PLAIN_ALONE).with(STORES));
    write(address(kept), &grown);
    write(address(kept) + WHOLE, &grown[..STRANDS]);
    kept
}

fn group(finer: bool) -> [u32; GROUP / 4] {
    let mut group = [0x5a5a_5a5a; GROUP / 4];
    let mut put = |at: usize, word: usize| group[at / 4] = word as u32;
    let (plain, of_a_strand) = if finer { (WHOLE as usize, 1) } else { (0, OF_A_STRAND) };
    put(0x54, OF_A_STRAND << 24 | of_a_strand << 16);
    put(0x6c, plain);
    put(0x104, STRANDS - OTHERS);
    put(0x10c, OTHERS);
    put(0x110, plain + (STRANDS - OTHERS) * of_a_strand * POINT);
    put(0x7c, if finer { 0 } else { NOWHERE as usize });
    put(0x80, if finer { WHOLE as usize } else { 0 });
    let reach = u32::from(encode_half(REACH)) << 16 | u32::from(encode_half(LOW));
    (0x60..0x6c).step_by(4).for_each(|at| put(at, reach as usize));
    group
}

fn rows_kept(kept: This, len: u64, slot: u64) {
    call(device(), 18, [kept as u64, at(&[1u64 << 32, 0x1688, 0, len / POINT as u64 | (POINT as u64) << 32, 0]), slot]);
}

fn rows(card: &[f32; 16]) -> [f32; 12] {
    from_fn(|n| card[4 * (n % 4) + n / 4])
}

fn guides(at: &[[f64; 3]]) -> Vec<[u32; 4]> {
    let half = |far: f64| u32::from(encode_half(far as f32 * OF_A_GUIDE)) << 16;
    at.iter().map(|&[x, y, z]| [half(x), half(y), half(z), 0]).collect()
}

const LEFT_THERE: u32 = 4;
const TO_COME: u32 = 8;

fn over_the_strands(what: Vec<Vec<u32>>) -> Vec<u8> {
    const SHOWN: u32 = 12;
    const STORED: u32 = 16;
    let [point, stands] = [1, 2];
    let code = [
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load4(SHOWN, 8, 0),
        s_load4(STORED, 8, VIEW as u32),
        s_shift_left(2, 1, AT_ONCE.trailing_zeros()),
        s_mov_word(3, (STRANDS * OF_A_STRAND) as u32),
        v_add_integer(point, 2, 0),
        v_add_integer(stands, 3, point),
        buffer_load4(LEFT_THERE, if what.is_empty() { SHOWN } else { STORED }, point),
        buffer_load4(TO_COME, SHOWN, stands),
        what.concat(),
        buffer_store4(if what.is_empty() { LEFT_THERE } else { TO_COME }, STORED, point),
        vec![END],
    ]
    .concat();
    let view = |resource, offset| Used { resource, root: TABLE, offset, stride: POINT as u32, words: 4, at: 0, slot: 0 };
    let stage = Stage {
        at: COMPUTE,
        parameters: &[Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 }],
        used: &[view(SRV, 0), view(UAV, 8)],
        data: &[
            (0x24, &(1u32 << 1 | 1 << 7).to_le_bytes()),
            (0x28, &AT_ONCE.to_le_bytes()),
            (0x2c, &1u32.to_le_bytes()),
            (0x30, &1u32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[], &[])
}

fn leaving() -> Vec<u8> {
    over_the_strands(Vec::new())
}

fn growing() -> Vec<u8> {
    let gone = 12;
    let one_way = |n: u32| {
        let [was, now] = [LEFT_THERE + n, TO_COME + n];
        [
            v_shift_right(was, was, 16),
            v_from_half(was, was),
            v_times(was, -1.0 / OF_A_GUIDE, was),
            v_to_float(gone, now),
            v_times(gone, CELL, gone),
            v_add(gone, MINUS_TWO, gone),
            v_add(gone, v(gone), was),
            v_to_half(gone, gone),
            v_shift_left(gone, gone, 16),
            v_add_integer(now, v(gone), now),
        ]
        .concat()
    };
    over_the_strands((0..3).map(one_way).collect())
}

struct Grower {
    programs: [This; 2],
    heaps: [This; 2],
    lists: [Vec<[This; 2]>; 3],
    fence: This,
    sent: Cell<u64>,
}

impl Grower {
    fn new([buffer, samplers]: [This; 2]) -> Grower {
        let programs = [leaving(), growing()].map(|program| compute_pipeline(&program));
        let [leaves, grows] = programs.map(|program| crate::pipeline::program_hashes(program).next().expect("a program"));
        crate::host::middle::stands_for_test(&leaves);
        crate::host::middle::grows_hair_for_test(&grows);
        let views = descriptor_heap(0, 2 * PLACES as u32, true);
        for place in 0..PLACES {
            let slot = slots(views) + 2 * place * VIEW;
            rows_seen(START as u64 + place * PLACE + GROWN, 2 * WHOLE, slot);
            let strands = [1 << 32, Grower::strands(place) / POINT as u64, (STRANDS * OF_A_STRAND | POINT << 32) as u64, 0, 0];
            call(device(), 19, [buffer as u64, 0, at(&strands), slot + VIEW]);
        }
        let lists = from_fn(|_| one_for_each_place());
        Grower { programs, heaps: [views, samplers], lists, fence: fence(), sent: Cell::new(0) }
    }

    fn strands(place: u64) -> u64 {
        OWN + 0x1000 + 0x4000 * place
    }

    fn sends(&self, queue: This, [from, list]: [This; 2], record: impl FnOnce(This)) {
        self.sent.set(self.sent.get() + 1);
        call(list, 10, [from as u64, 0]);
        record(list);
        call(list, CLOSE, []);
        call(queue, 10, [1, at(&[list])]);
        queued(queue, 14, [self.fence as u64, self.sent.get()]);
        crate::host::middle::the_card_is_through_for_test();
    }

    fn runs(&self, list: This, n: usize, place: u64) {
        let table = slots(self.heaps[0]) + 2 * place * VIEW;
        call(list, 32, [2, at(&self.heaps)]);
        call(list, 25, [self.programs[n] as u64]);
        crate::submission::tablefill::filled(table, at(&ONE_SHOWN_ONE_STORED));
        call(list, 35, [0, table]);
        call(list, 14, [(STRANDS * OF_A_STRAND) as u64 / u64::from(AT_ONCE), 1, 1]);
    }

    fn grows(&self, queue: This, place: u64, [now, before]: &[Vec<[f64; 3]>; 2], seen_first: impl FnOnce(This)) {
        let told = START as u64 + place * PLACE + GROWN;
        write(told, &guides(before));
        write(told + WHOLE, &points(now, now));
        written(told, 2 * WHOLE as usize);
        let [left, first, then] = from_fn(|n| self.lists[n][place as usize]);
        self.sends(queue, left, |list| self.runs(list, 0, place));
        self.sends(queue, first, seen_first);
        self.sends(queue, then, |list| self.runs(list, 1, place));
    }
}

struct Heads {
    title: Title,
    views: This,
    drawing: This,
    grown_once: [This; 2],
    grower: Option<Grower>,
}

impl Heads {
    fn new(role: &str) -> Heads {
        let title = Title::new(role);
        let heads = Heads {
            grower: (role == GROWN_FROM_WHAT_IS_LEFT).then(|| Grower::new([title.images.buffer, title.images.samplers])),
            title,
            views: descriptor_heap(0, (ENTRIES_OF_A_HEAD * WEARERS.len() as u64 * PLACES) as u32, true),
            drawing: drawing_pipeline(&placed_corners(Placed::AsStrands), &coloured(), true),
            grown_once: [0.0, 0.5].map(grown_once),
        };
        for (place, head) in (0..PLACES).flat_map(|place| (0..WEARERS.len()).map(move |head| (place, head))) {
            let table = heads.table(place, head);
            heads.title.describes(table, place, WEARERS[head] as u64);
            rows_seen(heads.record(place, head), RECORD as u64, table + VIEW);
            seen_card(START as u64 + place * PLACE + CARDS + WEARERS[head] as u64 * CARD, table + 4 * VIEW);
            rows_seen(heads.record(place, head) + OF_ONE, GROUP as u64, table + GROUPS * VIEW);
        }
        heads
    }

    fn table(&self, place: u64, head: usize) -> u64 {
        slots(self.views) + ENTRIES_OF_A_HEAD * (WEARERS.len() as u64 * place + head as u64) * VIEW
    }

    fn record(&self, place: u64, head: usize) -> u64 {
        START as u64 + place * PLACE + RECORDS + 2 * OF_ONE * head as u64
    }

    fn recorded(&self, list: This, place: u64, image: u64, taken: Taken) {
        self.title.told_of(place, image, taken);
        let (eye, ahead) = (taken.eye(image), taken.ahead());
        let [now, before] = [image, image - 1].map(|image| things(image, ahead, &taken.eye(image)));
        self.begins(list);
        for (head, wearer) in WEARERS.into_iter().enumerate() {
            let mut record = [7.5f32; RECORD / 4];
            record[12..24].copy_from_slice(&rows(&now[wearer].card(&eye)));
            record[24..36].copy_from_slice(&rows(&before[wearer].card(&eye)));
            write(self.record(place, head), &record);
            write(self.record(place, head) + OF_ONE, &group(head == 1));
            written(self.record(place, head), OF_ONE as usize + GROUP);
            let table = self.table(place, head);
            let grown = if head == 0 {
                let turned = |image: u64| ring(TURNS * (image as f64 + ahead), 0.9);
                let turned = [image, image - 1].map(turned);
                let grown = START as u64 + self.grower.as_ref().map_or(place * PLACE + GROWN, |_| Grower::strands(place));
                rows_seen(grown, WHOLE, table + POINTS * VIEW);
                match &self.grower {
                    Some(grower) => grower.grows(self.title.images.queue, place, &turned, |list| {
                        self.begins(list);
                        self.drawn(list, table, grown);
                    }),
                    None => {
                        write(grown, &points(&turned[0], &turned[1]));
                        written(grown, WHOLE as usize);
                    }
                }
                grown
            } else {
                let kept = self.grown_once[usize::from(ahead > 0.0)];
                rows_kept(kept, WHOLE + PLAIN_ALONE, table + POINTS * VIEW);
                address(kept)
            };
            self.drawn(list, table, grown);
        }
    }

    fn begins(&self, list: This) {
        call(list, 32, [2, at(&[self.views, self.title.images.samplers])]);
        self.title.begins_to_draw(list, self.drawing);
    }

    fn drawn(&self, list: This, table: u64, grown: u64) {
        crate::submission::tablefill::filled(table, at(&OF_ONE_HEAD));
        call(list, 36, [0, table]);
        call(list, 44, [1, grown]);
        call(list, 12, [(STRANDS * OF_A_STRAND) as u64, 1, 0, 0]);
    }
}

#[test]
fn strands_go_a_part_of_their_own_step_on() {
    if let Some((role, folder)) = role() {
        let heads = Heads::new(&role);
        shows(&heads.title, &role, &folder, (FIRST..=LAST_ONE, each_shown(&role)), |list, sent, image, taken| {
            heads.recorded(list, sent % PLACES, image, taken);
        });
        return;
    }
    let test = "whole::strands::strands_go_a_part_of_their_own_step_on";
    let (told, seen) = told_and_kept(test, [BY_THE_TITLE, STRANDS_TOO, TO_THE_NEXT], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let moved = format!("{} points of hair a part of their own step on", WEARERS.len() * STRANDS * OF_A_STRAND + STRANDS);
    for told in &told[1..] {
        assert!(told.contains(&moved), "the journal does not tell of them all");
        assert!(!told.contains("left where the title has them"), "some stay behind");
    }
    assert!(told[2].contains(TOLD_AT_ONCE), "the camera of the next image is not gone to");
    follow(FIRST..=LAST_ONE, &seen, "the strands");
}

#[test]
fn strands_made_from_what_is_left_where_they_will_be_are_told_once_they_are_there() {
    if let Some((role, folder)) = role() {
        let heads = Heads::new(&role);
        shows(&heads.title, &role, &folder, (FIRST..=LAST_ONE, each_shown(&role)), |list, sent, image, taken| {
            heads.recorded(list, sent % PLACES, image, taken);
        });
        return;
    }
    let test = "whole::strands::strands_made_from_what_is_left_where_they_will_be_are_told_once_they_are_there";
    let (told, seen) = told_and_kept(test, [BY_THE_TITLE, GROWN_FROM_WHAT_IS_LEFT, TO_THE_NEXT], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let all = WEARERS.len() * STRANDS * OF_A_STRAND + STRANDS;
    follow(FIRST..=LAST_ONE, &seen, "the strands made from what was left");
    for moved in ["a part of their own step on", "told where the image before had them"] {
        assert!(told[1].contains(&format!("{all} points of hair {moved}")), "not each of the {all} points once: {moved}");
    }
}
