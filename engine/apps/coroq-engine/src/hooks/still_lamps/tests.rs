// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_image::{assert_aims, assert_holds, with_pages, write};
use super::same_map::{COUNT, Given, OF_ITS_LAMP, as_before};
use super::told::TOLD_EVERY;
use super::*;

const PAGES: [Range<usize>; 7] = [
    0xC6_3000..0xC6_4000,
    0x183_D000..0x183_E000,
    0x200_E000..0x200_F000,
    0x25F_C000..0x25F_D000,
    0x849_B000..0x849_C000,
    0x84B_E000..0x84D_0000,
    0xABB_E000..0xABB_F000,
];

#[test]
fn the_title_sorts_and_draws_its_lamps_as_it_is_read_here() {
    KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
    let read: [(usize, &[u8]); 30] = [
        (0x25F_C3FA, &[0x48, 0x8B, 0x49, 0x10]),
        (0x25F_C8AC, &[0x49, 0x8B, 0x59, 0x08]),
        (0x25F_C93F, &[0x48, 0x8D, 0x5C, 0x01, 0x20]),
        (0x25F_C98C, &[0x4C, 0x89, 0x20]),
        (0x25F_C994, &[0x4C, 0x89, 0x40, 0x08]),
        (0x25F_C99E, &[0x66, 0x89, 0x48, 0x12]),
        (0x25F_C9A2, &[0x89, 0x50, 0x14]),
        (0x25F_C9AA, &[0x66, 0x44, 0x89, 0x68, 0x1C]),
        (0x25F_C9AF, &[0x66, 0x89, 0x70, 0x1E]),
        (0x32A_EDF2, &[0x88, 0x8E, 0x20, 0x16, 0x00, 0x00]),
        (0x32A_EFA5, &[0x88, 0x86, 0x21, 0x16, 0x00, 0x00]),
        (0xC6_3137, &[0xFF, 0x50, 0x60]),
        (0x80_4AF6, &[0xFF, 0x50, 0x60]),
        (0x200_E94E, &[0x80, 0xA4, 0x08, 0x40, 0x02, 0x00, 0x00, 0xFE]),
        (0x55B_CAF0, &[0x8A, 0x84, 0x08, 0x40, 0x02, 0x00, 0x00]),
        (0x50E_C956, &[0x43, 0x8B, 0x8C, 0x35, 0x40, 0x02, 0x00, 0x00]),
        (0x55_EF70, &[0x83, 0xC2, 0x54]),
        (0x55_EF73, &[0x66, 0x89, 0x91, 0x46, 0x02, 0x00, 0x00]),
        (0x55_EF7A, &[0x66, 0x44, 0x89, 0x81, 0x44, 0x02, 0x00, 0x00]),
        (0x31_2A27, &[0xC6, 0x81, 0x1C, 0x01, 0x00, 0x00, 0x00]),
        (0x63_36B9, &[0xC5, 0xF8, 0x13, 0x96, 0xE8, 0x00, 0x00, 0x00]),
        (0x55_F3DD, &[0xC5, 0xFA, 0x11, 0xB1, 0x08, 0x01, 0x00, 0x00]),
        (0x55_F728, &[0x48, 0x89, 0x86, 0x10, 0x01, 0x00, 0x00]),
        (0x55_F72F, &[0xC5, 0xFA, 0x11, 0x86, 0x0C, 0x01, 0x00, 0x00]),
        (0x55_EF47, &[0xC5, 0xFA, 0x11, 0xB4, 0x08, 0x38, 0x01, 0x00, 0x00]),
        (0x10_B849, &[0x41, 0xC6, 0x87, 0x54, 0x02, 0x00, 0x00, 0x02]),
        (0x10_B88F, &[0xC5, 0xF9, 0x7E, 0x84, 0x08, 0x38, 0x01, 0x00, 0x00]),
        (0x183_D0FF, &[0x0F, 0xBF, 0x8E, 0x46, 0x02, 0x00, 0x00]),
        (0x3E_26F4, &[0x4D, 0x0F, 0xBF, 0x88, 0x46, 0x02, 0x00, 0x00]),
        (0x50C_ABC4, &[0xC4, 0xA1, 0x7A, 0x10, 0xB4, 0x30, 0x38, 0x01, 0x00, 0x00]),
    ];
    read.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
    let methods: [(usize, u64); 2] = [(0x60, 0x55B_CAD0), (0x68, DRAW as u64)];
    methods.into_iter().for_each(|(at, method)| assert_holds(0x63D_E130 + at, &(0x1_4000_0000 + method).to_le_bytes()));
    assert_aims(&[
        (SORT, 0x3D_D532, 0),
        (VIEWS, 0xC6_309C, 0),
        (0x10_B1D0, 0x151_9BE7, 0),
        (GIVEN, 0x151_9BEF, 0),
        (COUNT, 0x183_D04C, 0),
        (IN_ORDER, 0x200_E91F, 0),
        (IN_ORDER, 0x55B_CADA, 0),
        (SHEETS, 0x200_E94A, 0),
        (SHEETS, 0x55B_CAE5, 0),
        (PLACES, 0x50E_C9A9, 0),
        (PICTURES - 4, 0x151_8DE4, 0),
    ]);
}

fn a_title() -> usize {
    let base = with_pages(PAGES[6].end, &PAGES);
    let back = [0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0xC3];
    KNOWN.into_iter().for_each(|(rva, bytes)| write(base + rva, bytes));
    write(base + SORT + 19, &[&[0x48, 0x81, 0xC4, 0xD8, 0x00, 0x00, 0x00][..], &back].concat());
    write(base + GIVEN + 19, &[&[0x48, 0x81, 0xC4, 0x48, 0x0A, 0x00, 0x00][..], &back].concat());
    write(base + VIEWS + 18, &[0x5B, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5E, 0x41, 0x5F, 0x5D, 0xC3]);
    write(base + DRAW + DRAW_ENTRY.len(), &[0x48, 0x83, 0xC4, 0x30, 0x5E, 0xC3]);
    (0..LAMPS).for_each(|slot| write(base + IN_ORDER + 4 * slot, &(slot as i32).to_le_bytes()));
    (0..LAMPS).for_each(|map| write(record(base, map), &size(map).map(u16::to_le_bytes).concat()));
    base
}

fn record(base: usize, map: usize) -> usize {
    base + PLACES + (FIRST_MAP + map) * PLACE_LEN
}

fn size(map: usize) -> [u16; 3] {
    [[0, 2, 1], [3, 5, 4], [6, 8, 7]][usize::from(map >= 2) + usize::from(map >= 12)]
}

struct Lamp {
    view: Vec<u8>,
    lists: Vec<u64>,
    entries: Vec<Entry>,
    handle: Vec<u8>,
    object: Vec<u64>,
    sheet: Sheet,
}

fn put(sheet: &mut Sheet, at: usize, word: u32) {
    sheet.0[at / 4] = word;
}

impl Lamp {
    fn of(slot: usize) -> Lamp {
        let mut sheet = Sheet([0; 0xBC]);
        put(&mut sheet, 0, 1);
        put(&mut sheet, LAMP, 0x1100_0000 + slot as u32);
        put(&mut sheet, MARKS, TO_DRAW | 6);
        put(&mut sheet, PLACE, (7 + slot) as u32 | ((FIRST_MAP + slot) as u32) << 16);
        put(&mut sheet, FACES, 0x0F);
        put(&mut sheet, 0x120, 1000f32.to_bits());
        let mut view = vec![0; 0x1640];
        view[SLOT..SLOT + 4].copy_from_slice(&(slot as i32).to_le_bytes());
        view[KEPT_PART] = AS_IT_WAS;
        let mut handle = vec![0; KIND + 1];
        (handle[WHAT_IT_IS], handle[KIND]) = (LAID, 6);
        let lists = vec![0; (0x20 + FACES_OF_A_LAMP * LISTS_OF_A_FACE * size_of::<List>()) / 8];
        Lamp { view, lists, entries: Vec::new(), handle, object: vec![5; 0x14], sheet }
    }

    fn map(&self) -> usize {
        self.sheet.map().expect("it has a map")
    }

    fn goes_to(&mut self, map: usize) {
        self.sheet.0[PLACE / 4] = self.sheet.0[PLACE / 4] & 0xFFFF | ((FIRST_MAP + map) as u32) << 16;
    }

    fn sees(&mut self, face: usize, marks: u16) {
        let (object, handle) = (self.object.as_ptr() as usize, self.handle.as_ptr() as usize);
        self.entries.push(Entry { object, handle, _place: 0xFFFF, marks, flags: 4, _distance: 9.0, fades: 0, detail: 2 });
        let list = (0x20 + (face * LISTS_OF_A_FACE + 3) * size_of::<List>()) / 8;
        self.lists[list] = 8 | (self.entries.len() as u64) << 32;
        self.lists[list + 1] = self.entries.as_ptr() as u64;
    }
}

fn picture(base: usize, lamps: &[Lamp], number: u32) -> Vec<usize> {
    let [sort, views, draw, given] = [SORT, VIEWS, DRAW, GIVEN].map(|rva| base + rva);
    let sort: extern "system" fn(*const Order, u64) = unsafe { std::mem::transmute(sort) };
    let [views, draw, given]: [extern "system" fn(usize); 3] = unsafe { std::mem::transmute([views, draw, given]) };
    write(base + PICTURES, &number.to_le_bytes());
    write(base + COUNT, &(lamps.len() as i32).to_le_bytes());
    let sheet_at = |slot: usize| base + SHEETS + slot * size_of::<Sheet>();
    for (slot, lamp) in lamps.iter().enumerate() {
        unsafe { (sheet_at(slot) as *mut Sheet).write_unaligned(lamp.sheet) };
        write(record(base, lamp.map()) + OF_ITS_LAMP, &lamp.sheet.lamp()[0].to_le_bytes());
    }
    given(base);
    for (slot, lamp) in lamps.iter().enumerate() {
        let map = unsafe { read::<Sheet>(sheet_at(slot)) }.map().expect("it has a map");
        let of_its_lamp: u32 = unsafe { read(record(base, map) + OF_ITS_LAMP) };
        assert_eq!((size(map), of_its_lamp), (size(lamp.map()), lamp.sheet.lamp()[0]));
        sort(&Order { _first: 0, lists: lamp.lists.as_ptr() as usize, view: lamp.view.as_ptr() as usize }, 1);
    }
    views(base + SHEETS);
    let mut drawn = Vec::new();
    for (slot, lamp) in lamps.iter().enumerate() {
        if unsafe { read::<Sheet>(sheet_at(slot)) }.to_draw() {
            draw(lamp.view.as_ptr() as usize);
            drawn.push(slot);
        }
    }
    drawn
}

#[test]
fn a_lamp_rests_until_it_or_what_it_lights_changes() {
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    let mut lamps: Vec<Lamp> = (0..3).map(Lamp::of).collect();
    lamps[2].sees(1, 0);
    let mut number = 3;
    let mut next = |lamps: &[Lamp]| {
        number += if number % A_TURN == A_TURN - 1 { 4 } else { 1 };
        picture(base, lamps, number)
    };
    assert_eq!([next(&lamps), next(&lamps)], [[0, 1, 2], [0, 1, 2]], "nothing is known of any map yet");
    assert!(next(&lamps).is_empty() && next(&lamps).is_empty(), "nothing has changed");

    lamps[2].object[8] += 1;
    assert_eq!([next(&lamps), next(&lamps)], [[0, 2], [0, 2]], "an object moved; the first lamp plays the copies of all");
    assert!(next(&lamps).is_empty());

    put(&mut lamps[1].sheet, 0x120, 1001f32.to_bits());
    assert_eq!([next(&lamps), next(&lamps)], [[0, 1], [0, 1]], "the lamp moved");
    assert!(next(&lamps).is_empty());

    for (at, word) in [(0xE8, 3), (0xEC, 4), (0x108, 5), (0x10C, 6), (0x110, 7), (0x114, 8), (FACES, SOFTENED | 0x07)] {
        put(&mut lamps[2].sheet, at, word);
    }
    assert!(next(&lamps).is_empty(), "its colour, its softness and how much it matters are not in its map");
    put(&mut lamps[2].sheet, FACES, 0x1F);
    assert_eq!([next(&lamps), next(&lamps)], [[0, 2], [0, 2]], "a side never drawn is in the picture");
    assert!(next(&lamps).is_empty());

    let counted = || lock(&HELD).told.as_ref().expect("pictures were made").nearly;
    let more = |before: [usize; nearly::WAYS]| std::array::from_fn(|way| counted()[way] - before[way]);
    for (at, words, expected) in [(0xF0, [0.1f32, 0.2, 0.3], [8, 8]), (0xE0, [0.4, 0.5, 0.6], [0, 8])] {
        let before = counted();
        for word in words {
            put(&mut lamps[1].sheet, at, word.to_bits());
            assert_eq!(next(&lamps), [0, 1], "+{at:#x}: it is counted, and drawn as before");
        }
        assert_eq!([next(&lamps), next(&lamps)], [vec![0, 1], vec![]]);
        assert_eq!(more(before), expected, "+{at:#x}: that lamp and the first, in four pictures");
    }

    lamps[2].handle[WHAT_IT_IS] = 0;
    assert_eq!([(); 3].map(|_| next(&lamps)), [[0, 2]; 3], "what lives is drawn in every picture");
    lamps[2].handle[WHAT_IT_IS] = LAID;
    assert_eq!([next(&lamps), next(&lamps)], [[0, 2], [0, 2]], "and when it is gone");
    assert!(next(&lamps).is_empty());
    assert_eq!([0, 1, 2, 3].map(|turn| picture(base, &lamps, 8 * A_TURN + turn)), [vec![0], vec![0, 1], vec![0, 2], vec![]]);

    [1, 0].into_iter().zip(&mut lamps).for_each(|(map, lamp)| lamp.goes_to(map));
    assert!(picture(base, &lamps, 8 * A_TURN + 4).is_empty(), "each lamp keeps its map when the title trades them");
    [1, 2, 0].into_iter().zip(&mut lamps).for_each(|(map, lamp)| lamp.goes_to(map));
    let next = [5, 6, 7].map(|turn| picture(base, &lamps, 8 * A_TURN + turn));
    assert_eq!(next, [vec![0, 1, 2], vec![0, 1, 2], vec![]], "a map of another size is another map");
}

#[test]
fn a_lamp_finds_its_map_again_among_those_the_title_gives() {
    let who = |lamp: u32| Who { lamp: [lamp, 7], which: 0 };
    let last: [Option<Who>; LAMPS] = std::array::from_fn(|map| Some(who(map as u32)));
    let told = |given: &[(u32, usize)]| {
        let of = |&(lamp, map): &(u32, usize)| Given { who: who(lamp), map, size: size(map) };
        let given = std::array::from_fn(|rank| given.get(rank).map(of));
        as_before(&given, &last).map(|to| to.into_iter().flatten().collect::<Vec<_>>())
    };
    assert_eq!(told(&[(14, 19), (19, 18), (18, 14)]), Some(vec![14, 19, 18]), "each has its own back");
    assert_eq!(told(&[(90, 19), (19, 18), (18, 17)]), Some(vec![17, 19, 18]), "a new lamp takes what the others leave");
    assert_eq!(told(&[(90, 19), (91, 18), (16, 17)]), Some(vec![19, 18, 17]), "a map the title does not use stays unused");
    assert_eq!(told(&[(1, 11), (11, 1)]), Some(vec![11, 1]), "a map of another size is no use to it");
    assert_eq!(told(&[(3, 5), (5, 5)]), None, "two lamps on one map: the title knows why");
    assert_eq!(told(&[]), Some(vec![]));
    let second = [who(4), Who { which: 2, ..who(4) }].map(Some);
    let given = std::array::from_fn(|rank| {
        let who = (*second.get(rank)?)?;
        Some(Given { who, map: 5 - rank, size: size(5) })
    });
    let mut last = last;
    (last[4], last[5]) = (second[0], second[1]);
    assert_eq!(as_before(&given, &last).map(|to| [to[0], to[1]]), Some([Some(4), Some(5)]), "a lamp may have two maps");
}

fn made(sheet: Sheet, things: Things) -> Made {
    Made { sheet: sheet.as_drawn(), faces: sheet.faces(), place_marks: 0x10, things, twice: true, nearly_twice: [true; nearly::WAYS] }
}

#[test]
fn a_map_stands_only_for_the_same_lamp_and_the_same_things() {
    let sheet = Lamp::of(4).sheet;
    let held = |made: Made| {
        let mut held = Held::new();
        held.maps[4] = Some(made);
        held
    };
    let things = Ok([1, 2, 3, 4, 0, 0]);
    let sight = Sight { things, kept_again: false, times: 1 };
    let before = held(made(sheet, things));
    let why = |now: Made, sight: Sight, picture: u32| before.why(4, &now, Some(sight), picture);
    let now = made(sheet, things);
    assert_eq!(why(now, sight, 5), Ok(()));
    assert_eq!(why(now, sight, 4), Err(Why::Turn));
    assert_eq!(why(now, sight, 4 + A_TURN), Err(Why::Turn));
    assert_eq!(why(now, Sight { kept_again: true, ..sight }, 5), Err(Why::Kept));
    assert_eq!(why(now, Sight { times: 2, ..sight }, 5), Err(Why::Unseen));
    assert_eq!(before.why(4, &now, None, 5), Err(Why::Unseen));
    assert_eq!(before.why(3, &now, Some(sight), 5), Err(Why::New));
    assert_eq!(held(Made { twice: false, ..now }).why(4, &now, Some(sight), 5), Err(Why::Again));
    assert_eq!(why(Made { place_marks: 0, ..now }, sight, 5), Err(Why::Kept));
    assert_eq!(why(Made { faces: 0x1F, ..now }, sight, 5), Err(Why::Faces));
    assert_eq!(why(Made { things: Ok([1, 2, 3, 5, 0, 0]), ..now }, sight, 5), Err(Why::Things));
    let unseen_side = Made { faces: 0x07, things: Ok([1, 2, 3, 5, 0, 0]), ..now };
    assert_eq!(why(unseen_side, sight, 5), Ok(()), "a side that is not in the picture may wait");
    for awake in [Awake::Tree, Awake::Alive(1)] {
        assert_eq!(why(Made { things: Err(awake), ..now }, sight, 5), Err(Why::Awake(awake)));
        assert_eq!(held(made(sheet, Err(awake))).why(4, &now, Some(sight), 5), Err(Why::Things));
    }
    let changed = |at: usize| {
        let mut other = sheet;
        other.0[at / 4] ^= 0x10;
        why(made(other, things), sight, 5)
    };
    assert_eq!(changed(LAMP), Err(Why::New));
    let in_the_map = [0x0, 0x4, 0xC, 0x10, 0x4C, 0x50, 0xCC, 0xD0, 0xD8, 0xE0, 0x118, 0x120, 0x130, 0x140, 0x16C, MARKS, PLACE];
    in_the_map.into_iter().for_each(|at| assert_eq!(changed(at), Err(Why::Changed(at)), "+{at:#x}"));
    [0xE8, 0xEC, 0x108, 0x114, 0x178, 0x260].into_iter().for_each(|at| assert_eq!(changed(at), Ok(()), "+{at:#x}"));
}

#[test]
fn a_lamp_that_only_these_words_keep_drawing_is_counted() {
    let mut sheet = Lamp::of(4).sheet;
    put(&mut sheet, 0xE0, 0.5f32.to_bits());
    let things = Ok([1, 2, 3, 4, 0, 0]);
    let sight = Sight { things, kept_again: false, times: 1 };
    let mut held = Held::new();
    held.maps[4] = Some(Made { twice: false, ..made(sheet, things) });
    let now = |words: &[(usize, f32)]| {
        let mut other = sheet;
        words.iter().for_each(|&(at, word)| put(&mut other, at, word.to_bits()));
        made(other, things)
    };
    let nearly = |now: &Made| held.nearly_rests(4, now, Some(sight), 5);
    for at in [0xF0, 0xF4, 0xF8, 0xFC] {
        assert_eq!(held.why(4, &now(&[(at, 0.3)]), Some(sight), 5), Err(Why::Changed(at)));
        assert_eq!(nearly(&now(&[(at, 0.3)])), [true, true], "+{at:#x}");
    }
    assert_eq!(held.why(4, &now(&[]), Some(sight), 5), Err(Why::Again), "these words changed in the picture before");
    assert_eq!(nearly(&now(&[])), [true, true]);
    assert_eq!(nearly(&now(&[(0xE0, 0.6)])), [false, true]);
    assert_eq!(nearly(&now(&[(0xE0, 0.6), (0xF4, 0.3)])), [false, true]);
    assert_eq!(nearly(&now(&[(0xE0, 1.0)])), [false, false], "what the lamp keeps is drawn again when its fade ends");
    for at in [0xC, 0x10, 0x14, 0xDC, 0x100, 0x120] {
        assert_eq!(nearly(&now(&[(0xF0, 0.3), (at, 0.3)])), [false, false], "+{at:#x}");
    }
    let alive = Made { things: Err(Awake::Alive(6)), ..now(&[(0xF0, 0.3)]) };
    assert_eq!(nearly(&alive), [false, false]);
    assert_eq!(held.nearly_rests(4, &now(&[]), Some(sight), 4), [false, false], "its turn");
    assert_eq!(held.nearly_rests(3, &now(&[]), Some(sight), 5), [false, false], "another map");

    let before = made(sheet, things);
    assert_eq!(before.nearly_stands(&now(&[(0xF0, 0.3)])), [true, true]);
    assert_eq!(before.nearly_stands(&now(&[(0xE0, 0.6)])), [false, true]);
    held.maps[4] = Some(Made { nearly_twice: [false, true], ..before });
    assert_eq!(held.nearly_rests(4, &now(&[(0xF0, 0.3)]), Some(sight), 5), [false, true], "a change is drawn twice there too");
}

#[test]
fn the_count_says_how_many_more_would_rest() {
    let sheet = Lamp::of(0).sheet;
    let asked = |why: Result<(), Why>, nearly_rests: [bool; nearly::WAYS]| {
        Some(Asked { sheet_at: 0, map: 0, made: made(sheet, Ok([0; FACES_OF_A_LAMP])), why, nearly_rests })
    };
    let more = |lamps: &[Option<Asked>]| {
        let mut held = Held::new();
        held.asked[..lamps.len()].copy_from_slice(lamps);
        held.more_would_rest()
    };
    let [rests, towards, fade, drawn] = [
        asked(Ok(()), [true, true]),
        asked(Err(Why::Changed(0xF0)), [true, true]),
        asked(Err(Why::Changed(0xE0)), [false, true]),
        asked(Err(Why::New), [false, false]),
    ];
    assert_eq!(more(&[]), [0, 0]);
    assert_eq!(more(&[drawn, rests, towards, towards, fade]), [2, 3]);
    assert_eq!(more(&[towards, rests, fade]), [0, 2], "the first lamp plays the copies of all while another draws");
    assert_eq!(more(&[rests, rests, towards]), [2, 2], "and rests with the last of them");
    assert_eq!(more(&[rests, rests, None]), [0, 0], "what rests already is not counted again");
}

#[test]
fn only_the_objects_and_the_planes_in_use_are_compared() {
    let mut sheet = Lamp::of(0).sheet;
    put(&mut sheet, 0x16C, 2);
    put(&mut sheet, 0x2E0, 1);
    let differs = |at: usize| {
        let mut other = sheet;
        other.0[at / 4] = 9;
        sheet.as_drawn().differs_at(&other.as_drawn())
    };
    assert_eq!([0x170, 0x17C, 0x180, 0x230].map(differs), [Some(0x170), Some(0x17C), None, None]);
    assert_eq!([0x260, 0x26C, 0x270, 0x2DC].map(differs), [Some(0x260), Some(0x26C), None, None]);
    put(&mut sheet, 0x16C, u32::MAX);
    assert_eq!(sheet.as_drawn().0[0x238 / 4], sheet.0[0x238 / 4], "a count that cannot be leaves the rest alone");
}

#[test]
fn what_is_drawn_once_for_all_pictures_is_left_to_the_title() {
    let mut lamp = Lamp::of(0);
    lamp.sees(0, BUILDING);
    let lists = unsafe { lamp.lists.as_ptr().byte_add(0x20) }.cast::<List>();
    let of = |faces: u8, placed: bool| unsafe { things(lists, faces, placed) };
    assert_eq!(of(1, true), Ok([0; FACES_OF_A_LAMP]), "it is in the part the lamp keeps");
    assert_ne!(of(1, false), Ok([0; FACES_OF_A_LAMP]));
    assert_eq!(of(0b10, false), Ok([0; FACES_OF_A_LAMP]));
    lamp.handle[WHAT_IT_IS] = TREE;
    assert_eq!([of(1, true), of(1, false)], [Ok([0; FACES_OF_A_LAMP]), Err(Awake::Tree)]);
    lamp.handle[WHAT_IT_IS] = 0;
    assert!(of(1, false).is_ok(), "a building needs no mark of its own");
}

#[test]
fn it_tells_every_ten_seconds_how_many_lamps_rested_and_why_the_others_did_not() {
    let start = Instant::now();
    let (mut told, spent) = (Told::new(start), AtomicU64::new(3_000_000));
    for _ in 0..2 {
        let drawn = [Why::Awake(Awake::Alive(1)), Why::Awake(Awake::Alive(1)), Why::Changed(0xE0), Why::First];
        told.picture(5, 3, drawn.into_iter());
        told.nearly([1, 3]);
    }
    assert_eq!(told.when_due(start + TOLD_EVERY / 2, &spent), None);
    let line = told.when_due(start + TOLD_EVERY, &spent).expect("ten seconds have passed");
    let begins = "still lamps: 5.00 shadow maps left as they were and 4.00 drawn a picture, in 2 pictures at 0.2 a second; \
                  3.00 lamps a picture kept from going to another map; drawn because: a living thing in its light 2.00, ";
    assert!(line.starts_with(begins), "{line}");
    assert!(line.contains("; living things: kind 0x1 2.00; fields that changed: +0xe0 1.00; looking took 1.500 ms"), "{line}");
    let ends = "a picture; 1.00 more a picture would have been left but for the words at +0xf0 to +0xff alone, \
                3.00 but for those and the fade at +0xe0";
    assert!(line.ends_with(ends), "{line}");
    assert_eq!(told.when_due(start + TOLD_EVERY, &spent), None, "it starts again");
}
