// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::beside::{a_ring, member, rewritten_by};
use super::limbs::{BODIES, BONES_BACK, BONES_TOO, Walk, hurries, next, next_is_drawn, next_is_placed, next_is_posed};
use super::*;
use crate::device::primitive::encode_half;

const LEFT_BEHIND: &str = "show each image and the one in the middle, his limbs half a step on, the cloth he wears as the title drew it";
const CLOTH_TOO: &str = "show each image and the one in the middle, his limbs and the cloth he wears half a step on";
const NOT_BACK: &str = "show the same, what each image between moved left there once the next one is drawn";
const MISSED: &str = "show the same, none in the middle after an image whose cloth is drawn again two images later";
const CUT: &str = "show the same, the camera cut before an image whose cloth is drawn from the list of the one before";
const WRITTEN_SOON: &str = "show the same, each list written over for a later image as soon as the card has ended with it";
const HALF_WAY: &str = "show each image, then the one half way to the next, its walker and his cloth going fast and slow in turns";
const BY_HIS_BONES: &str = "show each image and the one half way to the next, its walker posed as there, his cloth going with his bones";
const BY_THE_NEXT: &str = "show the same, his cloth half way to where the title writes it for the next image";
const FAILS_LATER: &str = "show the same as this, every later look refused";
const FAILS_LATER_AT_EACH_LOOK: &str = "show the same as this, every later look refused, each sheet worked out at each look";
const AT_EACH_LOOK: &str = "show the same as this, each sheet worked out at each look";
const UNFINISHED: &str = "show the same, the title still writing that cloth when the last look is over";
const CLOTH: &str = "COROQ_MIDDLE_IMAGE_CLOTH";
const NEXT_CLOTH: &str = "COROQ_MIDDLE_IMAGE_NEXT_CLOTH";
const ONCE: &str = "COROQ_MIDDLE_IMAGE_CLOTH_ONCE";
const BONES_HELD: &str = "COROQ_MIDDLE_IMAGE_BONES_HELD";

const FIRST: u64 = CLOSER + 1;
const LATE: u64 = FIRST + 3;
const HELD: u64 = LAST_ONE;
const LAST_ONE: u64 = ASIDE - 1;

const CORNERS: u64 = 0xe_8000;
const WORN: u64 = 0x3800;
const WORN_BYTES: u64 = 80;
const NODES: usize = 6;
const AMONG: u32 = 78;
const NODE: u64 = 16;
const CORNERS_OF_A_NODE: usize = 36;
const ENTRIES_OF_CLOTH: u64 = 8;
const OF_THE_CLOTH: [u32; 14] = [
    0,
    0,
    ENTRIES_OF_CLOTH as u32 | 4 << 24,
    4 << 24,
    0,
    0,
    1 << 16 | 282,
    7 << 16 | 283,
    4 << 16 | 595,
    5 << 16 | 599,
    18,
    2 << 16 | 8,
    3 << 16 | 86,
    6 << 16 | 139,
];

type Node = [u32; 4];

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    child.env_remove(CLOTH).env_remove(NEXT_CLOTH).env_remove(ONCE);
    let cloth_too = [CLOTH_TOO, NOT_BACK, MISSED, CUT, WRITTEN_SOON].contains(&role);
    if cloth_too || role == LEFT_BEHIND || goes_with_the_next(role) {
        child.env(SWITCH, "1").env(BONES_TOO, "1");
    }
    if [BY_THE_NEXT, AT_EACH_LOOK, UNFINISHED, FAILS_LATER, FAILS_LATER_AT_EACH_LOOK].contains(&role) {
        child.env(NEXT_CLOTH, "1");
    }
    if cloth_too || goes_with_the_next(role) {
        child.env(CLOTH, "1");
    }
    match role {
        NOT_BACK => child.env(BONES_BACK, "0"),
        MISSED => child.env("COROQ_MIDDLE_IMAGE_FOR_TEST", "missed"),
        CUT => child.env("COROQ_MIDDLE_IMAGE_FOR_TEST", "cut"),
        WRITTEN_SOON => child.env(BONES_HELD, "1"),
        AT_EACH_LOOK | FAILS_LATER_AT_EACH_LOOK => child.env(ONCE, "0"),
        _ => child,
    };
}

pub(super) fn hung(to: u32, node: u32, spare: u32) -> Vec<u32> {
    let pushed = |n: u32| {
        [v_shift_right(spare, node + n, 16), v_from_half(spare, spare), v_add(spare, v(spare), spare), v_add(to + n, v(to + n), spare)]
            .concat()
    };
    (0..3).flat_map(pushed).collect()
}

pub(super) fn goes_with_the_next(role: &str) -> bool {
    [BY_HIS_BONES, BY_THE_NEXT, AT_EACH_LOOK, UNFINISHED, FAILS_LATER, FAILS_LATER_AT_EACH_LOOK].contains(&role)
}

pub(super) fn hurries_too(role: &str) -> bool {
    role == HALF_WAY || goes_with_the_next(role)
}

fn hurried(t: f64) -> f64 {
    let first = FIRST as f64;
    first + 2.0 * (hurries(t) - first)
}

fn next_is_hung(finishes: bool) {
    static HUNG: AtomicU64 = AtomicU64::new(0);
    static BEGUN: AtomicU64 = AtomicU64::new(0);
    let Some(image) = next() else { return };
    let nodes = hangs(hurried(image as f64));
    let begins = HUNG.swap(image, Ordering::AcqRel) != image;
    rewritten_by(image - FIRST + 1, |at| {
        let at = at + u64::from(AMONG) * NODE;
        if begins {
            BEGUN.store(crate::host::middle::title_writes_cloth(at, u64::from(AMONG)), Ordering::Release);
            write(at, &nodes[..NODES / 2]);
        }
        if finishes {
            write(at, &nodes);
            crate::host::middle::title_wrote_cloth(BEGUN.swap(0, Ordering::AcqRel));
        }
    });
}

fn next_comes(finishes: bool) -> bool {
    static LOOKS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let Some(image) = next() else { return false };
    if LOOKS[0].swap(image, Ordering::AcqRel) != image {
        LOOKS[1].store(0, Ordering::Release);
    }
    let look = LOOKS[1].fetch_add(1, Ordering::AcqRel);
    let hangs_at = 1 + (image + 1) % 2;
    if look == hangs_at {
        next_is_hung(finishes);
    }
    if look == 1 {
        next_is_posed();
    }
    look <= hangs_at
}

fn is_a_later_look() -> bool {
    static LOOKED_AT: AtomicU64 = AtomicU64::new(0);
    static REFUSED: AtomicU64 = AtomicU64::new(0);
    let is_later = next().is_some_and(|image| LOOKED_AT.swap(image, Ordering::AcqRel) == image);
    if is_later {
        println!("later looks refused: {}", REFUSED.fetch_add(1, Ordering::AcqRel) + 1);
    }
    is_later
}

fn next_has_come() {
    next_is_drawn();
    next_is_hung(true);
}

pub(super) fn told_late(role: &str) -> Option<[fn(); 2]> {
    goes_with_the_next(role).then(|| {
        let comes: fn() -> bool = if role == UNFINISHED { || next_comes(false) } else { || next_comes(true) };
        crate::host::middle::AT_WORK_FOR_TEST.set(comes).expect("set once");
        [next_is_placed as fn(), next_has_come]
    })
}

fn hangs(t: f64) -> [Node; NODES] {
    from_fn(|n| {
        let by = (n as f64 + 1.0) * (t - FIRST as f64);
        let half = |by: f64| u32::from(encode_half((by / 2.0) as f32)) << 16;
        [half(0.01 * by), half(-0.02 * by), half(0.015 * by), 0x3C00]
    })
}

fn hung_at(image: u64, taken: Taken) -> f64 {
    match image {
        LATE => LATE as f64 - 2.0,
        HELD => HELD as f64 - 3.0,
        _ if image > LATE => image as f64 + taken.ahead() - 2.0,
        _ => image as f64 + taken.ahead(),
    }
}

fn hangs_there(sent: u64, t: f64) {
    rewritten_by(sent, |at| write(at + u64::from(AMONG) * NODE, &hangs(t)));
}

fn was_written_soon(role: &str, image: u64) -> bool {
    role == WRITTEN_SOON && (FIRST + PLACES - 1..=HELD).contains(&image) && image != LATE + 1
}

pub(super) fn is_written_soon(role: &str, fence: This, (sent, image): (u64, u64)) {
    let (later, late) = (image + PLACES - 1, sent + PLACES - 1);
    if was_written_soon(role, later) {
        waited(fence, sent);
        hangs_there(late, hung_at(later, Taken::AsItIs));
    }
}

struct Dressed {
    walk: Walk,
    views: This,
    drawing: This,
}

impl Dressed {
    fn new(role: &str) -> Dressed {
        a_ring();
        let walk = Walk::new(role);
        let limbs = walker(0, 0.0);
        assert_eq!(limbs.len(), NODES * CORNERS_OF_A_NODE);
        let of =
            |(n, [[x, y, z, _], colour]): (usize, &Corner)| [[*x, *y, *z, f32::from_bits(AMONG + (n / CORNERS_OF_A_NODE) as u32)], *colour];
        laid(START as u64 + CORNERS, &limbs.iter().enumerate().map(of).collect::<Vec<Corner>>());
        let views = descriptor_heap(0, (ENTRIES_OF_CLOTH * PLACES) as u32, true);
        let dressed = Dressed { walk, views, drawing: drawing_pipeline(&placed_corners(Placed::ByNodes), &coloured(), true) };
        let mut card = [0u32; WORN_BYTES as usize / 4];
        card[..4].fill(u32::MAX);
        (card[0], card[4], card[8], card[12]) = (AMONG, 1.0f32.to_bits(), 8, NODES as u32);
        for place in 0..PLACES {
            let at_place = START as u64 + place * PLACE + WORN;
            write(at_place, &card);
            written(at_place, WORN_BYTES as usize);
            dressed.walk.title.describes(dressed.table(place), place, WALKER as u64);
            call(device(), 17, [at(&[at_place, WORN_BYTES]), dressed.table(place) + 6 * VIEW]);
            rows_seen(START as u64 + place * PLACE + BODIES, CARD, dressed.table(place) + 7 * VIEW);
        }
        hangs_there(0, FIRST as f64 - 1.0);
        dressed
    }

    fn table(&self, place: u64) -> u64 {
        slots(self.views) + ENTRIES_OF_CLOTH * place * VIEW
    }

    fn recorded(&self, list: This, sent: u64, image: u64, taken: Taken, role: &str) {
        let by_the_title = [BY_THE_TITLE, HALF_WAY].contains(&role);
        self.walk.recorded(list, sent, image, taken, by_the_title);
        if role == HALF_WAY || goes_with_the_next(role) && image == FIRST {
            hangs_there(sent, hurried(image as f64 + taken.ahead()));
        } else if !goes_with_the_next(role) && !was_written_soon(role, image) {
            hangs_there(sent, hung_at(image, taken));
        }
        let now = match image {
            _ if hurries_too(role) => sent,
            HELD if !by_the_title => sent - 1,
            LATE if !by_the_title => sent - 2,
            _ => sent,
        };
        let table = self.table(sent % PLACES);
        for (from, entry) in [(now, 4), (now + PLACES - 1, 5)] {
            rows_seen(member(from).memory as u64, u64::from(AMONG + NODES as u32) * NODE, table + entry * VIEW);
        }
        call(list, 32, [2, at(&[self.views, self.walk.title.images.samplers])]);
        call(list, 25, [self.drawing as u64]);
        crate::submission::tablefill::filled(table, at(&OF_THE_CLOTH));
        call(list, 36, [0, table]);
        call(list, 44, [1, START as u64 + CORNERS]);
        call(list, 12, [(NODES * CORNERS_OF_A_NODE) as u64, 1, 0, 0]);
    }
}

#[test]
fn cloth_goes_half_a_step_on_with_who_wears_it() {
    if let Some((role, folder)) = role() {
        let is_next: [fn() -> bool; 2] = [|| NEXT.load(Ordering::Acquire) == LATE, || NEXT.load(Ordering::Acquire) == HELD + 1];
        crate::host::middle::MISSES_FOR_TEST.set(is_next[usize::from(role == CUT)]).expect("set once");
        let dressed = Dressed::new(&role);
        let each = if role == BY_THE_TITLE { 2 } else { 1 };
        shows(&dressed.walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..each]), |list, sent, image, taken| {
            dressed.recorded(list, sent, image, taken, &role);
        });
        return;
    }
    let test = "whole::cloth::cloth_goes_half_a_step_on_with_who_wears_it";
    let roles = [BY_THE_TITLE, LEFT_BEHIND, CLOTH_TOO, NOT_BACK, MISSED, CUT, WRITTEN_SOON];
    let (told, seen) = told_and_kept(test, roles, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let mut wrong = Vec::new();
    for image in FIRST..=LAST_ONE {
        let [title, left, too, not_back, missed, cut, soon] = seen.each_ref().map(|of| &of[image as usize - 1]);
        let ([now, half], [left_now, left], [too_now, too]) = (&title[..], &left[..], &too[..]) else {
            panic!("image {image}: {} by the title, {} and {} by the engine", title.len(), left.len(), too.len());
        };
        let [held, left, too] = [now, left, too].map(|shown| apart(shown, half));
        let [not_back, after_a_missed_one] = [not_back, missed].map(|shown| apart(&shown[0], now));
        println!(
            "image {image}: the title's own {not_back:.3} % apart when nothing goes back, {after_a_missed_one:.3} % after a missed one"
        );
        println!("image {image}: {held:.2} % apart when held; in the middle {left:.3} % without the cloth, {too:.3} % with it");
        let mut expected = |holds: bool, what: &str| {
            if !holds {
                wrong.push(format!("image {image}: {what}"))
            }
        };
        expected(now == left_now, "the title's own one is not as it draws it, without the cloth");
        expected(now == too_now, "the title's own one is not as it draws it, with the cloth");
        expected(after_a_missed_one == 0.0, "the title's own one is not as it draws it, after one that was not drawn");
        expected(cut[0] == *now, "the title's own one is not as it draws it, where the camera was cut");
        expected(soon == &seen[2][image as usize - 1], "a list written over sooner changes what is shown");
        expected((missed.len() == 1) == (image == LATE - 1), "another one was not drawn than the one asked");
        expected((cut.len() == 1) == (image == HELD), "the camera was cut elsewhere");
        expected((not_back > 0.05) == (image == LATE), "what is drawn from two images before tells whether it went back");
        match image {
            FIRST => expected(too == left && left > 0.2, "it goes on though nothing tells how it hung before"),
            HELD | LATE => expected(left.max(too) < 0.05, "it moves though it hangs still"),
            _ => {
                expected(left > 0.2, "the cloth moves too little to tell");
                expected(too < 0.05, "the cloth is not where a whole one would show it");
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let lines = |of: usize, what: &str| told[of].matches(what).count() as u64;
    assert_eq!(lines(1, CLOTH), 0, "the cloth is told of when nothing asks for it");
    assert!(lines(2, ", 1 sheets of the cloth people wear with them in 1 images (6 nodes") >= 2, "it goes on");
    assert!(lines(2, " sheets of cloth among them") > 0 && lines(3, " sheets of cloth among them") == 0, "what goes back is told");
    let back = " sheets of cloth back in place, the title had written ";
    let too_late = |told: &str| !told.starts_with("0 ");
    assert!(told[6].contains(back) && !told[6].split(back).skip(1).any(too_late), "a list goes back once the title wrote it over");
    let put_back = "; 1 put back for a title's image that draws them from the same place: COROQ_MIDDLE_IMAGE_CLOTH";
    assert_eq!(lines(2, put_back), 1, "what the title drew twice is put back once");
}

#[test]
fn cloth_goes_half_way_to_where_the_title_writes_it_for_the_next_image() {
    if let Some((role, folder)) = role() {
        let dressed = Dressed::new(&role);
        let each: &[Taken] = if role == HALF_WAY { &[Taken::AsItIs, Taken::HalfWay] } else { &EACH[..1] };
        shows(&dressed.walk.title, &role, &folder, (FIRST..=LAST_ONE, each), |list, sent, image, taken| {
            dressed.recorded(list, sent, image, taken, &role);
        });
        return;
    }
    let test = "whole::cloth::cloth_goes_half_way_to_where_the_title_writes_it_for_the_next_image";
    let (told, seen) = told_and_kept(test, [HALF_WAY, BY_HIS_BONES, BY_THE_NEXT, UNFINISHED, AT_EACH_LOOK], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let mut wrong = Vec::new();
    for image in FIRST..=LAST_ONE {
        let [title, bones, next, unfinished, at_each_look] = seen.each_ref().map(|of| &of[image as usize - 1][..]);
        let ([now, half], [bones_now, bones], [next_now, next], [unfinished_now, unfinished]) = (title, bones, next, unfinished) else {
            panic!("image {image}: {:?} shown", [title, bones, next, unfinished].map(<[_]>::len));
        };
        let [by_bones, by_next, left] = [bones, next, unfinished].map(|shown| apart(shown, half));
        let given_up = apart(unfinished, bones);
        println!(
            "image {image}: {by_bones:.3} % apart with his bones, {by_next:.3} % by the next one, {left:.3} % when it is unfinished, \
             {given_up:.3} % from the first of them"
        );
        let mut expected = |holds: bool, what: &str| {
            if !holds {
                wrong.push(format!("image {image}: {what}"))
            }
        };
        expected([bones_now, next_now, unfinished_now].iter().all(|shown| *shown == now), "the title's own one is not as it draws it");
        expected(given_up == 0.0, "cloth half written is shown");
        expected(at_each_look == [next_now.clone(), next.clone()], "cloth worked out once is not where it is when it is at each look");
        if image > FIRST + 1 {
            expected(by_bones > 0.2, "his bones tell too well where it hangs");
            expected(by_next < 0.05, "it is not half way to where the title has it");
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let half_way = |told: &str| {
        let line = |line: &str| line.split_once(" sheets of the player's went half way ")?.0.rsplit_once(' ')?.1.parse::<u64>().ok();
        told.lines().filter_map(line).sum::<u64>()
    };
    let went = told.each_ref().map(|told| half_way(told));
    println!("half way by the next one: {went:?}");
    assert_eq!([went[0], went[1], went[3]], [0; 3], "only what is whole goes there");
    let worked_out = |told: &str| {
        let line = |line: &str| line.split_once(" sheets worked out for that")?.0.rsplit_once(' ')?.1.parse::<u64>().ok();
        told.lines().filter_map(line).sum::<u64>()
    };
    let [once, at_each_look] = [2, 4].map(|of| worked_out(&told[of]));
    println!("sheets worked out: {once}, and {at_each_look} at each look");
    assert!(once <= LAST_ONE - FIRST + 1 && at_each_look > 2 * once, "it is worked out once for each image");
    assert!(went[2] >= LAST_ONE - FIRST - 1, "each image after the second goes there");
}

#[test]
fn cloth_still_goes_on_where_every_later_look_is_refused() {
    if let Some((role, folder)) = role() {
        crate::host::middle::LOOK_FAILS_FOR_TEST.set(is_a_later_look).expect("set once");
        let dressed = Dressed::new(&role);
        shows(&dressed.walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..1]), |list, sent, image, taken| {
            dressed.recorded(list, sent, image, taken, &role);
        });
        return;
    }
    let test = "whole::cloth::cloth_still_goes_on_where_every_later_look_is_refused";
    let (told, seen) = told_and_kept(test, [FAILS_LATER, FAILS_LATER_AT_EACH_LOOK], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let refused = told.each_ref().map(|told| told.matches("later looks refused: ").count() as u64);
    println!("later looks refused: {refused:?}");
    assert!(refused.iter().all(|&refused| refused >= LAST_ONE - FIRST - 1), "each image looks again");
    let mut wrong = Vec::new();
    for image in FIRST..=LAST_ONE {
        let ([now, once], [now_too, at_each_look]) = (&seen[0][image as usize - 1][..], &seen[1][image as usize - 1][..]) else {
            panic!("image {image}: {:?} shown", seen.each_ref().map(|of| of[image as usize - 1].len()));
        };
        let (apart, went) = (apart(once, at_each_look), apart(once, now));
        println!("image {image}: {apart:.3} % apart from the one worked out at each look, {went:.2} % from the title's own before it");
        if now != now_too || once != at_each_look {
            wrong.push(format!("image {image}: {apart:.3} % apart"));
        }
    }
    assert!(wrong.is_empty(), "the clothes are not where they are when worked out at each look\n{}", wrong.join("\n"));
}
