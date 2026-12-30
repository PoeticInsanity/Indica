// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const A_RUN: f64 = 10.0;
const JUST_FASTER: f64 = 11.5;
const FAST: f64 = 40.0;
const AS_IT_WAS: [bool; 2] = [true, false];
const NOW: [bool; 2] = [true, true];
const SHADED: Scene = Scene { hull: true, shaded: true, ..PLAIN };

fn looks_down() -> Pose {
    Pose { up: 0.24, ..at_rest() }
}

fn goes_on(turns: f64) -> impl Fn(Pose, f64) -> Pose {
    move |pose, by| Pose { right: pose.right + (turns * A_STEP).to_radians(), at: along(pose.at, [0.0, 0.0, -by * A_STEP], 1.0), ..pose }
}

fn drives_and_turns(by: f64, turns: f64) -> Step {
    let goes = goes_on(turns);
    Step::of([looks_down(), goes(looks_down(), by)], |pose| goes(pose, by))
}

fn drives(by: f64) -> Step {
    drives_and_turns(by, 0.0)
}

#[derive(Clone, Copy, Debug, Default)]
struct Shade {
    points: u32,
    left: f64,
    made: f64,
    worst: f64,
    darkest: f64,
}

fn shade_beside_it(name: &str, step: &Step, scene: &Scene, seen: &Seen, within: std::ops::Range<f64>) -> Shade {
    let [title, middle] = scene.cameras(step);
    let mut of = Shade { darkest: 1.0, ..Shade::default() };
    for (x, y) in (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y))) {
        let at = centre([x, y], WHOLE);
        let Some(met) = middle.sees(at).filter(|met| met.part == Part::Floor) else { continue };
        if !middle.world.beside_the_hull(met).is_some_and(|off| within.contains(&off)) {
            continue;
        }
        let wanted = f64::from(middle.world.lit(met)[0]);
        let made = unpacked(seen.lit[(y * SIZE[0] + x) as usize])[0] / wanted;
        let left = title.sees(at).filter(|met| met.part == Part::Floor).map_or(1.0, |met| f64::from(title.world.lit(met)[0]) / wanted);
        of.points += 1;
        of.left += 100.0 * (left - 1.0).abs();
        of.made += 100.0 * (made - 1.0).abs();
        of.worst = of.worst.max(100.0 * (made - 1.0).abs());
        of.darkest = of.darkest.min(made);
    }
    let all = f64::from(of.points.max(1));
    let of = Shade { left: of.left / all, made: of.made / all, ..of };
    println!("== {name}, {within:?} m from it: {of:.2?}");
    of
}

fn before_and_now(step: &Step, scene: &Scene) -> [Seen; 2] {
    [AS_IT_WAS, NOW].map(|beside| read_every_way("beside the car", |how| carried_so(step, scene, how, beside)))
}

#[test]
fn the_dark_under_what_goes_with_the_camera_goes_with_it() {
    for (name, step) in [("a fast drive", drives(FAST)), ("a fast drive in a bend", drives_and_turns(FAST, 10.0))] {
        let [before, now] = before_and_now(&step, &SHADED);
        let [was, is] = [&before, &now].map(|seen| shade_beside_it(name, &step, &SHADED, seen, 0.0..1.0));
        assert!(was.points > 1_000 && was.made > 20.0 && was.darkest < 0.6, "{name}: it was right before: {was:?}");
        assert!(is.made < 4.0 && is.darkest > 0.8, "{name}: {was:?} {is:?}");
        let [was, is] = [&before, &now].map(|seen| shade_beside_it(name, &step, &SHADED, seen, 1.0..4.0));
        assert!(is.made < was.made + 0.5 && is.worst < was.worst + 2.0, "{name}: {was:?} {is:?}");
        assert!(before.tally[5] == 0 && now.tally[5] > 50, "{name}: {:?} {:?}", before.tally, now.tally);
    }
}

#[test]
fn far_from_it_the_ground_keeps_its_own_light() {
    let scene = Scene { hull: true, ..PLAIN };
    let step = drives(FAST);
    let [before, now] = before_and_now(&step, &scene);
    let [_, middle] = scene.cameras(&step);
    let mut apart = [0u32; 2];
    for (x, y) in (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y))) {
        let Some(met) = middle.sees(centre([x, y], WHOLE)) else { continue };
        let hull = middle.world.hull.expect("it is there");
        let close = along(met.at, hull, -1.0);
        let off = dot(close, close).sqrt();
        let n = (y * SIZE[0] + x) as usize;
        apart[usize::from(off < 2.5 + ROUND + 1.0)] += u32::from(before.lit[n] != now.lit[n]);
    }
    println!("== lights of its own: {} points changed far from it, {} close by", apart[0], apart[1]);
    assert!(apart[0] == 0 && apart[1] > 100, "{apart:?}");
}

#[test]
fn at_a_run_or_with_nothing_that_goes_with_the_camera_nothing_changes() {
    let [walk, run] = [2.0, A_RUN].map(drives);
    let scenes = [("a walk beside it", walk, SHADED), ("a run beside it", run, SHADED), ("a fast drive with nothing", drives(FAST), PLAIN)];
    for (name, step, scene) in scenes {
        let [before, now] = before_and_now(&step, &scene);
        assert!(before.written == now.written, "{name}");
        assert!(!scene.hull || now.tally[5] == 0, "{name}: {:?}", now.tally);
    }
}

#[test]
fn it_comes_in_little_by_little() {
    let step = drives(JUST_FASTER);
    let [before, now] = before_and_now(&step, &SHADED);
    let points = (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (y * SIZE[0] + x) as usize));
    let apart = points.map(|n| {
        let [was, is] = [&before, &now].map(|seen| unpacked(seen.lit[n])[0]);
        (is - was).abs() / was.max(is).max(1.0)
    });
    let (changed, most) = apart.fold((0, 0.0f64), |(changed, most), off| (changed + u32::from(off > 0.0), most.max(off)));
    println!("== just faster than a run: {changed} points changed, by {:.1} % at the most", 100.0 * most);
    assert!(changed > 100 && most < 0.06, "{changed} {most}");
}

#[test]
fn what_it_costs_a_light_that_stays_where_it_is() {
    let scene = Scene { hull: true, ..PLAIN };
    for (by, close, farther) in [(A_RUN, 0.5, 0.5), (16.0, 3.0, 0.5), (FAST, 14.0, 1.5)] {
        let step = drives(by);
        let seen = before_and_now(&step, &scene);
        for (within, most) in [(0.0..1.5, close), (1.5..2.5, farther)] {
            let [was, is] = seen.each_ref().map(|seen| shade_beside_it(&format!("{by} m/s"), &step, &scene, seen, within.clone()));
            assert!(was.points > 1_000 && was.made < 1.0 && is.made < most, "{by} m/s: {was:?} {is:?}");
        }
    }
}
