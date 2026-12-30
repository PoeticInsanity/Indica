// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::lamps::{Lamps, Stance as Shines, TABLE, TitleLamp};
use super::super::super::{Drawn, objects};
use super::*;

const CARDS: [u64; 2] = [0x100_0000, 0x110_0000];
const LAMPS_AT: u64 = 0x120_0000;
const ENTRY: usize = 0x80;
const AIM: usize = 0x10;
const HANDS: [[f64; 2]; 3] = [[0.0; 2], [0.03, -0.01], [-0.05, 0.02]];
const UNTURNED: Spin = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const STEPS_SEEN: [f64; 3] = [-1.0, 0.0, 0.5];

#[derive(Clone, Copy, Debug)]
struct Thing {
    axes: Spin,
    place: Wide,
}

impl Thing {
    fn carries(&self, axes: &Spin, at: Wide) -> Thing {
        let out = |v: Wide| from_fn(|n| (0..3).map(|k| v[k] * self.axes[k][n]).sum());
        let by = out(at);
        Thing { axes: axes.map(out), place: from_fn(|n| self.place[n] + by[n]) }
    }

    fn sees(&self, other: &Thing) -> [Wide; 2] {
        let within = |v: Wide| self.axes.map(|axis| dot(v, axis));
        [within(from_fn(|n| other.place[n] - self.place[n])), within(other.axes[0])]
    }

    fn card(&self, eye: Wide) -> objects::Pose {
        objects::Pose::standing(self.axes.map(narrow), from_fn(|n| self.place[n] - eye[n]))
    }

    fn shines(&self) -> Shines {
        Shines { place: narrow(self.place), aim: narrow(self.axes[0]), across: narrow(self.axes[1]) }
    }
}

fn eye(pose: &Pose) -> Thing {
    Thing { axes: from_fn(|n| pose.axis(n)), place: pose.place }
}

fn about_up(angle: f64) -> Spin {
    let (sine, cosine) = angle.sin_cos();
    [[cosine, sine, 0.0], [-sine, cosine, 0.0], [0.0, 0.0, 1.0]]
}

fn weapon(step: f64) -> Thing {
    let hold = [[0.05, 0.1, -0.99373], [0.99875, 0.0, 0.05025], [0.00502, -0.99499, -0.09987]];
    eye(&at(step)).carries(&hold, [0.35, -0.3, -2.4])
}

fn car(step: f64) -> Thing {
    Thing { axes: about_up(0.7 + 0.03 * step), place: [655.0 + 0.4 * step, -1_262.0 - 0.2 * step, 30.0] }
}

fn torch(step: f64) -> Thing {
    weapon(step).carries(&UNTURNED, [0.25, 0.0, 0.05])
}

fn headlight(step: f64) -> Thing {
    car(step).carries(&UNTURNED, [1.9, 0.7, 0.2])
}

fn beacon(step: f64) -> Thing {
    car(step).carries(&about_up(0.9 * step), [0.0, 0.0, 1.2])
}

const THINGS: [fn(f64) -> Thing; 2] = [weapon, car];
const SHINE: [fn(f64) -> Thing; 3] = [torch, headlight, beacon];

struct Shown {
    things: [Thing; 2],
    lamps: [Thing; 3],
    entries: Vec<u8>,
    held: [usize; 2],
}

fn given_all() -> (Scene, Lamps) {
    let [former, now, _] = STEPS_SEEN;
    let mut made = scene(&at(now), &at(former));
    for (card, thing) in CARDS.into_iter().zip(THINGS) {
        let bytes = [thing(now), thing(former)].map(|thing| thing.card(at(now).place).bytes()).concat();
        made.seen.objects.push((objects::NAMES[0], Block { at: card, len: bytes.len() as u32 }, MAIN));
        assert!(made.memory.insert(card, bytes).is_none());
    }
    let lamp = |(rank, shines): (usize, fn(f64) -> Thing)| TitleLamp { rank, now: shines(now).shines(), before: shines(former).shines() };
    let taken: Vec<_> = SHINE.into_iter().enumerate().map(lamp).collect();
    let mut table = vec![0xA5u8; ENTRY * taken.len()];
    for (entry, lamp) in table.chunks_exact_mut(ENTRY).zip(&taken) {
        put(entry, 0, &lamp.now.place);
        put(entry, AIM, &lamp.now.aim);
    }
    made.seen.views.push((TABLE, Block { at: LAMPS_AT, len: table.len() as u32 }, 0));
    made.memory.insert(LAMPS_AT, table);
    (made, Lamps { taken, halos: Vec::new() })
}

fn read_back(memory: &Memory, eye: Wide, held: [usize; 2]) -> Shown {
    let things = CARDS.map(|card| {
        let pose = objects::Pose::of(&memory[&card]);
        Thing { axes: from_fn(|n| wide(pose.axis(n))), place: from_fn(|n| pose.place()[n] + eye[n]) }
    });
    let entries = memory[&LAMPS_AT].clone();
    let lamps = from_fn(|n| Thing { axes: [wide(row(&entries, ENTRY * n + AIM)), [0.0; 3], [0.0; 3]], place: wide(row(&entries, ENTRY * n)) });
    Shown { things, lamps, entries, held }
}

fn in_the_middle(by_hand: [f64; 2], arm: Wide, as_held: bool) -> Shown {
    let (mut made, lamps) = given_all();
    let hand = ByHand { half_way: by_hand, arm, ..ByHand::NONE };
    let next = Next { drawn: stance(&at(0.0)), next: stance(&at(1.0)), scales: None, by_hand: hand, lasts: 1.0 };
    let (out, count, camera) = view(&made.memory, &[], |image| {
        let (out, drawn): (_, Drawn) = between::patches(image, &made.seen, 0.5, (None, None), None, Some((&next, None)), None).unwrap();
        let (out, count) = drawn.with_lamps(image, &made.seen, std::slice::from_ref(&lamps), out, as_held);
        (out, count.expect("the lamps of this image"), drawn.camera)
    });
    assert_eq!((camera.goes, count.lamps), (Goes::ToTheNext, SHINE.len()));
    let turned = by_the_hand(&at(0.5), by_hand, arm);
    assert!(turn::angle(&camera.now, &turned.turn.map(narrow)) < 1e-3, "the view itself follows the mouse");
    apply(&mut made.memory, &out);
    read_back(&made.memory, from_fn(|n| at(0.0).place[n] + f64::from(camera.shift[n])), [count.held, count.turned])
}

fn off([place, aim]: [Wide; 2], [other, other_aim]: [Wide; 2]) -> [f64; 2] {
    let apart = |a: Wide, b: Wide| turn::length(from_fn(|n| a[n] - b[n]));
    [apart(place, other), apart(aim, other_aim)]
}

fn is_nothing([metres, turned]: [f64; 2]) -> bool {
    metres < 2e-3 && turned < 1e-3
}

#[test]
fn a_lamp_stays_with_the_weapon_that_holds_it_where_the_mouse_turns_the_view() {
    let on_it = weapon(0.0).sees(&torch(0.0));
    for (arm, by_hand) in ARMS.into_iter().flat_map(|arm| HANDS.map(|by_hand| (arm, by_hand))) {
        let [with_the_view, as_held] = [false, true].map(|as_held| in_the_middle(by_hand, arm, as_held));
        let turns = by_hand != [0.0; 2];
        for shown in [&with_the_view, &as_held] {
            let from_where_it_goes = off(eye(&at(0.0)).sees(&shown.things[0]), eye(&at(0.0)).sees(&weapon(0.5)));
            assert!(is_nothing(from_where_it_goes), "{by_hand:?}: the weapon is where it was going without the mouse: {from_where_it_goes:?}");
            assert_eq!(shown.held, [1, usize::from(turns)]);
        }
        let held = off(as_held.things[0].sees(&as_held.lamps[0]), on_it);
        assert!(is_nothing(held), "{arm:?} {by_hand:?}: {held:?}");
        let [_, turned] = off(with_the_view.things[0].sees(&with_the_view.lamps[0]), on_it);
        assert!((turned > 0.02) == turns, "{arm:?} {by_hand:?}: it turned with the view, by {turned}");
    }
}

#[test]
fn the_lamps_of_a_car_go_with_it_whatever_the_mouse_does() {
    let alone = in_the_middle([0.0; 2], ARMS[0], false);
    for (n, shines) in SHINE.into_iter().enumerate().skip(1) {
        let apart = off(alone.things[1].sees(&alone.lamps[n]), car(0.5).sees(&shines(0.5)));
        assert!(is_nothing(apart), "lamp {n}: {apart:?}");
    }
    for (arm, by_hand) in ARMS.into_iter().flat_map(|arm| HANDS.map(|by_hand| (arm, by_hand))) {
        for as_held in [false, true] {
            let shown = in_the_middle(by_hand, arm, as_held);
            assert!(shown.entries[ENTRY..] == alone.entries[ENTRY..], "{arm:?} {by_hand:?} {as_held}: to the bit");
            let apart = off(alone.things[1].sees(&shown.things[1]), alone.things[1].sees(&alone.things[1]));
            assert!(is_nothing(apart), "{by_hand:?}: the car does not follow the mouse: {apart:?}");
        }
    }
}

#[test]
fn the_title_s_own_image_leaves_the_weapon_and_its_lamp_where_they_were() {
    for (arm, by_hand) in ARMS.into_iter().flat_map(|arm| HANDS.map(|by_hand| (arm, by_hand))) {
        let (mut made, lamps) = given_all();
        let here = stance(&at(0.0));
        let next = Next { drawn: here, next: here, scales: None, by_hand: ByHand { half_way: by_hand, arm, ..ByHand::NONE }, lasts: 1.0 };
        let (out, standing) = view(&made.memory, &[], |image| between::stands(image, &made.seen, None, None, &next)).unwrap();
        let drawn = standing.drawn();
        let turned = by_the_hand(&at(0.0), by_hand, arm);
        assert!(turn::angle(&drawn.camera.now, &turned.turn.map(narrow)) < 1e-3, "the view follows the mouse");
        for as_held in [false, true] {
            let (kept, count) = view(&made.memory, &[], |image| drawn.with_lamps(image, &made.seen, std::slice::from_ref(&lamps), out.clone(), as_held));
            assert!(count.is_none() && kept == out);
        }
        let table = made.memory[&LAMPS_AT].clone();
        apply(&mut made.memory, &out);
        let shown = read_back(&made.memory, from_fn(|n| at(0.0).place[n] + f64::from(drawn.camera.shift[n])), [0; 2]);
        assert_eq!(shown.entries, table);
        for (n, thing) in THINGS.into_iter().enumerate() {
            let apart = off(eye(&at(0.0)).sees(&shown.things[n]), eye(&at(0.0)).sees(&thing(0.0)));
            assert!(is_nothing(apart), "{arm:?} {by_hand:?}, thing {n}: {apart:?}");
        }
    }
}
