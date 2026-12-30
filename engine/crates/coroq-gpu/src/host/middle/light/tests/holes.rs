// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const STAYS: V = [0.0; 3];
const PASSES_BY: V = [3.5, 0.0, 0.0];
const STANDS: V = [-1.0, 0.0, -9.0];
const ROUND: f64 = 0.8;

fn before_it() -> Pose {
    Pose { right: 0.0, up: -0.02, at: [-1.0, 1.0, -4.5] }
}

fn around(pose: Pose, by: f64) -> Pose {
    let (s, c) = by.sin_cos();
    let [x, y, z] = along(pose.at, STANDS, -1.0);
    Pose { right: pose.right + by, at: along([c * x - s * z, y, s * x + c * z], STANDS, 1.0), ..pose }
}

fn round_a_body(by: f64) -> Step {
    let start = around(before_it(), -2.25 * by);
    Step::of([start, around(start, by)], move |pose| around(pose, by))
}

fn uncovered() -> [(&'static str, Step, V); 3] {
    let still = Step::of([before_it(); 2], |last| last);
    [
        ("the camera goes round a body", round_a_body(ROUND), STAYS),
        ("the camera goes round a body, the other way", round_a_body(-ROUND), STAYS),
        ("a body passes by", still, PASSES_BY),
    ]
}

#[derive(Default)]
struct Hole {
    on_the_wall: u32,
    lit_as_what_hid_them: u32,
    on_the_floor: u32,
    mirror_nothing: u32,
    on_the_hull: u32,
    hull_mirrors_nothing: u32,
}

fn hole(step: &Step, scene: &Scene, seen: &Seen) -> Hole {
    let [title, middle] = scene.cameras(step);
    let near = |made: [f64; 3], wanted: [f64; 3]| (0..3).all(|n| (made[n] - wanted[n]).abs() < 0.02 * wanted[n]);
    let mut hole = Hole::default();
    for (x, y) in (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y))) {
        let Some(met) = middle.sees(centre([x, y], WHOLE)) else { continue };
        let place = place_of(&step.title, along(met.at, scene.goes(met.part, &step.title, &step.middle, PART), -1.0));
        let inside = place.iter().all(|side| (0.0..1.0).contains(side));
        let Some(hid) = title.sees(place).filter(|hid| hid.part == Part::Card && inside) else { continue };
        let at = (y * SIZE[0] + x) as usize;
        match met.part {
            Part::Wall => {
                hole.on_the_wall += 1;
                hole.lit_as_what_hid_them += u32::from(near(unpacked(seen.lit[at]), title.world.lit(hid).map(f64::from)));
            }
            Part::Floor => {
                hole.on_the_floor += 1;
                hole.mirror_nothing += u32::from(seen.mirrored[at] == 0);
            }
            Part::Hull => {
                hole.on_the_hull += 1;
                hole.hull_mirrors_nothing += u32::from(seen.mirrored[at] == 0);
            }
            _ => {}
        }
    }
    hole
}

#[test]
fn what_a_body_hid_is_lit_and_mirrors_as_what_is_beside_it() {
    let seen = uncovered().map(|(name, step, card_goes)| {
        let scene = Scene { card_goes, ..PLAIN };
        let [before, now] = [false, true].map(|beside| read_every_way(name, |how| carried_as(&step, &scene, how, beside)));
        let seen = [before, now].map(|seen| (hole(&step, &scene, &seen), seen.tally));
        for (when, (hole, told)) in ["as it was", "beside it"].into_iter().zip(&seen) {
            let Hole { on_the_wall, lit_as_what_hid_them, on_the_floor, mirror_nothing, .. } = hole;
            println!(
                "== {name}, {when}: {on_the_wall} points of the wall come into view, {lit_as_what_hid_them} lit as what hid them; \
                 {on_the_floor} of the floor, {mirror_nothing} mirror nothing; told {told:?}"
            );
        }
        (name, seen)
    });
    let part = |some: u32, all: u32| f64::from(some) / f64::from(all);
    for (name, [(before, told_before), (now, told)]) in seen {
        assert!(before.on_the_wall > 1_000 && before.on_the_floor > 300, "{name}: too little comes into view");
        assert!(part(before.lit_as_what_hid_them, before.on_the_wall) > 0.15, "{name}: the light was right before");
        assert!(part(before.mirror_nothing, before.on_the_floor) > 0.05, "{name}: the mirror was right before");
        assert_eq!(told_before[1..], [0; 5], "{name}: switched off, nothing is looked for");
        assert!(part(now.lit_as_what_hid_them, now.on_the_wall) < 0.08, "{name}: lit as what hid them");
        assert!(part(now.mirror_nothing, now.on_the_floor) < 0.01, "{name}: mirrors nothing");
        let [images, lit, not_lit, mirror, ..] = told;
        assert!(images == 1 && lit > now.on_the_wall / 5 && not_lit < lit / 50 && mirror > now.on_the_floor / 20, "{name}: {told:?}");
    }
}

fn going(title: Pose, goes: V) -> Step {
    let on = |by: f64| Pose { at: along(title.at, goes, by), ..title };
    Step::of([on(-2.0), on(-1.0)], |pose| Pose { at: along(pose.at, goes, 1.0), ..pose })
}

#[test]
fn what_is_close_by_and_rides_along_keeps_its_own_light() {
    let step = going(Pose { right: 0.0, up: -0.02, at: [-1.0, 1.3, -7.5] }, [0.0, 0.0, -0.8]);
    let scene = Scene { card_goes: [0.3, 0.0, -0.8], ..PLAIN };
    let seen = [false, true].map(|beside| read_every_way("rides along", |how| carried_as(&step, &scene, how, beside)));
    let [light, mirror] = [
        [0, 1].map(|n| off_with("the light of what is close by", &step, &scene, Part::Card, lit, &seen[n].lit)[1]),
        [0, 1].map(|n| off_with("a mirror close by", &step, &scene, Part::Card, mirrored, &seen[n].mirrored)[1]),
    ];
    for [before, now] in [light, mirror] {
        assert!(now.wide < 10.0 && now.wide < before.wide + 1.0 && now.mean < before.mean + 1.0, "{before:?} {now:?}");
    }
}

#[test]
fn a_hull_that_rides_along_mirrors_where_a_body_has_just_passed_before_it() {
    let step = going(Pose { right: 0.0, up: -0.02, at: [0.12, 1.0, -7.2] }, [0.5, 0.0, 0.0]);
    let scene = Scene { card_goes: [-1.0, 0.0, 0.0], hull: true, ..PLAIN };
    let seen = [false, true].map(|beside| read_every_way("rides along", |how| carried_as(&step, &scene, how, beside)));
    let [before, now] = [0, 1].map(|n| hole(&step, &scene, &seen[n]));
    println!(
        "== a hull that rides along: {} of its points come into view; {} mirror nothing as it was, {} beside it",
        now.on_the_hull, before.hull_mirrors_nothing, now.hull_mirrors_nothing
    );
    assert!(now.on_the_hull > 1_000, "too little comes into view");
    assert!(before.hull_mirrors_nothing > now.on_the_hull / 10, "the mirror was right before");
    assert!(now.hull_mirrors_nothing < now.on_the_hull / 100, "mirrors nothing");
}

fn slats(step: &Step, scene: &Scene, seen: &Seen) -> [f64; 4] {
    let [title, middle] = scene.cameras(step);
    let uncovered = |x: u32, y: u32| {
        let met = middle.sees(centre([x, y], WHOLE)).filter(|met| met.n == OF_A_SLAT)?;
        title.sees(place_of(&step.title, met.at)).filter(|hid| hid.part == Part::Card)?;
        Some(unpacked(seen.lit[(y * SIZE[0] + x) as usize])[1] / f64::from(middle.world.lit(met)[1]))
    };
    let all: Vec<(u32, u32)> = (0..WHOLE[1]).flat_map(|y| (1..WHOLE[0]).map(move |x| (x, y))).collect();
    let off: Vec<f64> = all.iter().filter_map(|&(x, y)| uncovered(x, y)).collect();
    let steps: Vec<f64> = all
        .iter()
        .filter_map(|&(x, y)| Some((uncovered(x, y)?, uncovered(x - 1, y)?)))
        .map(|(here, left)| 200.0 * (here - left).abs() / (here + left))
        .collect();
    let part = |far: f64| 100.0 * off.iter().filter(|v| **v > far || **v < 1.0 / far).count() as f64 / off.len() as f64;
    [off.len() as f64, part(2.0), part(5.0), steps.iter().sum::<f64>() / steps.len() as f64]
}

#[test]
fn the_dark_sides_of_slats_come_into_view_evenly() {
    let seen = uncovered().map(|(name, step, card_goes)| {
        let scene = Scene { card_goes, slats: true, ..PLAIN };
        let seen = slats(&step, &scene, &read_every_way(name, |how| carried_as(&step, &scene, how, true)));
        println!("== {name}, slats: {seen:.1?} points, % twice off, % five times off, % from one point to the next");
        seen
    });
    for ([points, twice, _, steps], most) in seen.into_iter().zip([2.0, 15.0, 3.0]) {
        assert!(points > 300.0 && twice < most && steps < 10.0, "{twice} for {most}, {steps}");
    }
}

#[test]
fn how_many_points_were_filled_is_said_by_image() {
    assert_eq!(filled::said([0; 6]), "");
    let said = filled::said([4, 40_000, 8, 400, 0, 12]);
    assert!(said.starts_with(" (10000 points an image") && said.contains(", 2 with nothing to go by; 100 mirror "), "{said}");
    assert!(said.ends_with(" beside them, 0 nothing; 3 squares of 64 points look beside what goes with the camera)"), "{said}");
    assert_eq!(filled::said([u32::MAX, 5, 5, 5, 5, 5]), "", "a buffer made anew does not count from where the last one stopped");
}
