// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::by_the_mouse::{FOR_TEST, taken_for_test};
use super::*;
use crate::host::middle::{Around, Guides, TurnedByHand};
use crate::presentation::between::CameraStep;
use crate::presentation::upscale::ngx_for_test::{Eye, eyes_told};

const SWITCHES: [(&str, &str); 4] =
    [(SOFTWARE, "1"), ("COROQ_MIDDLE_IMAGE", "1"), ("COROQ_MIDDLE_IMAGE_GENERATED", "1"), ("COROQ_MIDDLE_IMAGE_GENERATED_LENS", "1")];
const ALIKE: f32 = 1e-4;
const ARM: [f64; 3] = [0.4, -0.05, 2.7];
const WALKS: f64 = 0.12;

#[derive(Clone, Copy, Debug)]
struct Step {
    shown: f64,
    by_hand: f64,
    middle: f64,
}

const STEPS: [Step; 6] = [
    Step { shown: 10.0, by_hand: 0.0, middle: 10.5 },
    Step { shown: 11.5, by_hand: 1.2, middle: 12.0 },
    Step { shown: 13.0, by_hand: -0.8, middle: 12.5 },
    Step { shown: 12.0, by_hand: 2.0, middle: 13.5 },
    Step { shown: 14.0, by_hand: 0.0, middle: 14.6 },
    Step { shown: 15.0, by_hand: -1.6, middle: 15.2 },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turns {
    TheTitle,
    TheHand,
    TheHandWithoutItsPlace,
    TheHandUntold,
}

#[derive(Clone, Copy)]
struct Stands {
    degrees: f64,
    walked: f64,
}

impl Stands {
    fn of_the_title(n: u32, degrees: f64) -> Stands {
        Stands { degrees, walked: f64::from(n) * WALKS }
    }

    fn half_a_step_on(self, degrees: f64) -> Stands {
        Stands { degrees, walked: self.walked + 0.5 * WALKS }
    }

    fn axes(self) -> [[f64; 3]; 3] {
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        [[cos, 0.0, -sin], [0.0, 1.0, 0.0], [sin, 0.0, cos]]
    }

    fn place(self) -> [f64; 3] {
        let axes = self.axes();
        std::array::from_fn(|n| f64::from(u8::from(n == 0)) * self.walked + (0..3).map(|axis| ARM[axis] * axes[axis][n]).sum::<f64>())
    }

    fn matrix(self) -> [[f32; 4]; 4] {
        let ([right, up, back], at) = (self.axes(), self.place());
        [(right, 0.0), (up, 0.0), (back, 0.0), (at, 1.0)].map(|([x, y, z], w)| [x, y, z, w].map(|x| x as f32))
    }

    fn goes_to(self, there: Stands) -> CameraStep {
        let (sin, cos) = (there.degrees - self.degrees).to_radians().sin_cos();
        let (from, to) = (self.place(), there.place());
        let turned = [[cos, 0.0, sin], [0.0, 1.0, 0.0], [-sin, 0.0, cos]];
        CameraStep { by: std::array::from_fn(|n| to[n] - from[n]), turned, ..CameraStep::NONE }
    }
}

fn tells(title: &Title, n: u32, step: &Step, turns: Turns) -> Guides {
    let by_hand = if turns == Turns::TheTitle { 0.0 } else { step.by_hand };
    let [chosen, shown] = [step.shown - by_hand, step.shown].map(|degrees| Stands::of_the_title(n, degrees));
    let turned = chosen.goes_to(shown);
    *held(&FOR_TEST) = Some(match (turns, by_hand) {
        (Turns::TheHandUntold, _) => TurnedByHand::Unknown,
        (_, 0.0) => TurnedByHand::Not,
        (Turns::TheHandWithoutItsPlace, _) => TurnedByHand::By(CameraStep { by: [0.0; 3], ..turned }),
        _ => TurnedByHand::By(turned),
    });
    let inputs = title.inputs();
    let camera = inputs.camera.map(|camera| Camera { matrix: chosen.matrix(), ..camera });
    *held(&SUBMITTED) = Some(Some(Inputs { camera, reset: n == 0, ..inputs }));
    Guides {
        vectors: Some(title.copies.vectors.clone()),
        leads_to_the_title: true,
        ..Guides::for_test(chosen.goes_to(chosen.half_a_step_on(step.middle)))
    }
}

fn shows(title: &mut Title, n: u32, step: &Step, turns: Turns) -> [bool; 2] {
    title.draws((n % 2) as usize, None, n as i32, &vectors);
    let guides = tells(title, n, step, turns);
    let generated = title.presents_among(n, Around { one_before: n > 0, one_after: true });
    let between = present_middle(title.host, &title.shown[(n % 2) as usize], title.over().as_slice(), &guides).is_ok();
    title.landed();
    title.settled();
    [generated, between]
}

fn plays() {
    let mut title = generating_with_a_stand_in();
    title.apart = true;
    title.settled();
    for each in [2, 1] {
        ask(each);
        let follows = [WithTheMouse::Played, WithTheMouse::DlssTwice].map(follows_the_mouse);
        assert_eq!(follows, [true; 2], "{each} asked for, DLSS generates one here behind each image, called by the engine itself");
    }
    let mut seen = |turns: Turns| {
        eyes_told();
        for (n, step) in (0..).zip(&STEPS) {
            assert_eq!(shows(&mut title, n, step, turns), [true; 2], "{turns:?}, {step:?}");
        }
        eyes_told()
    };
    let chosen = seen(Turns::TheTitle);
    assert_eq!(chosen.len(), 2 * STEPS.len());
    assert_eq!(taken_for_test(), None, "the mouse turned none");
    let by_hand = seen(Turns::TheHand);
    let told = taken_for_test().expect("the images the mouse turned are counted");
    assert!(told.contains("for 4 of the title's images, 1.40 degrees each and 2.00 at most; it began anew for 0 "), "{told}");
    for (n, (by_hand, chosen)) in by_hand.iter().zip(&chosen).enumerate() {
        assert!(by_hand.apart(chosen) < ALIKE, "picture {n}, seen from the same place:\n{by_hand:?}\n{chosen:?}");
        assert_eq!(by_hand.reset, n == 0, "picture {n}");
    }
    let turned = |n: usize| chosen[n].apart(&chosen[n - 1]);
    assert!((2..chosen.len()).all(|n| turned(n) > 10.0 * ALIKE), "the trial tells two views apart");
    let elsewhere = seen(Turns::TheHandWithoutItsPlace);
    taken_for_test();
    let by_the_hand = (0..).zip(&STEPS).filter(|(_, step)| step.by_hand != 0.0).map(|(n, _)| 2 * n);
    for n in by_the_hand {
        assert!(elsewhere[n].apart(&chosen[n]) > 100.0 * ALIKE, "picture {n}, an eye that goes round is somewhere else");
    }
    with_a_depth_of_its_own(&mut title);
    unknown(&mut title);
    a_runtime_of_its_own_is_told_the_same(&title);
    a_runtime_of_its_own_is_told_the_lens(&title);
    *held(&FOR_TEST) = None;
    title.ends();
}

fn with_a_depth_of_its_own(title: &mut Title) {
    let its_own = texture(&crate::host::desc_of(&title.copies.depth), INPUT_REST).expect("a depth");
    for own in [None, Some(&its_own)] {
        eyes_told();
        title.draws(0, None, 0, &vectors);
        let told = |title: &Title| Guides { depth: own.cloned(), ..tells(title, 0, &STEPS[0], Turns::TheTitle) };
        let guides = told(title);
        assert!(title.presents_among(0, Around { one_before: false, one_after: true }));
        assert!(present_middle(title.host, &title.shown[0], title.over().as_slice(), &guides).is_ok());
        title.landed();
        title.settled();
        let [of_the_title, given] = [&title.copies.depth, own.unwrap_or(&title.copies.depth)].map(|depth| depth.as_raw() as usize);
        assert_eq!(eyes_told().iter().map(|eye| eye.depth).collect::<Vec<_>>(), [of_the_title, given], "the depth each was drawn with");
        let guides = told(title);
        let its_own = handed(false).expect("the title's image has a camera");
        assert_eq!(handed_again(its_own, &guides).map(|given| given.depth.as_raw() as usize).ok(), Some(given), "a runtime of its own too");
    }
}

fn unknown(title: &mut Title) {
    assert_eq!(shows(title, 0, &STEPS[0], Turns::TheHand), [true; 2]);
    eyes_told();
    assert_eq!(shows(title, 1, &STEPS[1], Turns::TheHandUntold), [true, false], "none leads on from an image whose turn is not known");
    assert_eq!(shows(title, 2, &STEPS[2], Turns::TheHand), [true; 2]);
    assert_eq!(eyes_told().iter().map(|eye| eye.reset).collect::<Vec<_>>(), [true, true, false], "it, and the one after it, begin anew");
    let told = taken_for_test().expect("counted");
    assert!(told.contains("it began anew for 1 whose turn was not known"), "{told}");
    let step = &STEPS[3];
    title.draws(1, None, 3, &vectors);
    let chosen = Stands::of_the_title(3, step.shown - step.by_hand);
    *held(&FOR_TEST) = Some(TurnedByHand::By(chosen.goes_to(Stands::of_the_title(3, step.shown))));
    *held(&SUBMITTED) = Some(Some(title.inputs()));
    assert!(title.presents_among(3, Around { one_before: true, one_after: true }));
    let guides = Guides::for_test(chosen.goes_to(chosen.half_a_step_on(step.middle)));
    let between = present_middle(title.host, &title.shown[1], title.over().as_slice(), &guides).is_ok();
    assert!(!between, "a part of the title's motion does not lead to an image the mouse turned");
    title.landed();
    title.settled();
}

type Told = (Vec<f32>, bool);

fn given_to_a_runtime(title: &Title, n: u32, step: &Step, turns: Turns) -> (Told, Result<Told, NotAgain>) {
    let told = |given: Handed| {
        let cells = [given.world_to_view, given.clip_to_earlier, given.earlier_to_clip].into_iter().flatten().flatten();
        (cells.chain(given.axes.into_iter().flatten()).collect(), given.reset)
    };
    let guides = tells(title, n, step, turns);
    let its_own = handed(false).expect("the title's image has a camera");
    (told(its_own.clone()), handed_again(its_own, &guides).map(told))
}

fn a_runtime_of_its_own_is_told_the_same(title: &Title) {
    let seen = |turns: Turns| -> Vec<Told> {
        let each = (0..).zip(&STEPS).map(|(n, step)| given_to_a_runtime(title, n, step, turns));
        each.flat_map(|(its_own, between)| [its_own, between.expect("the image in the middle leads on")]).collect()
    };
    let apart = |a: &Told, b: &Told| a.0.iter().zip(&b.0).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    let chosen = seen(Turns::TheTitle);
    let by_hand = seen(Turns::TheHand);
    for (n, (by_hand, chosen)) in by_hand.iter().zip(&chosen).enumerate() {
        assert!(apart(by_hand, chosen) < ALIKE, "image {n}, seen from the same place:\n{by_hand:?}\n{chosen:?}");
        assert_eq!([by_hand.1, chosen.1], [n == 0; 2], "image {n}");
    }
    let elsewhere = seen(Turns::TheHandWithoutItsPlace);
    for (n, _) in STEPS.iter().enumerate().filter(|(_, step)| step.by_hand != 0.0) {
        assert!(apart(&elsewhere[2 * n], &chosen[2 * n]) > 100.0 * ALIKE, "image {n}, an eye that goes round is somewhere else");
    }
    given_to_a_runtime(title, 0, &STEPS[0], Turns::TheHand).1.expect("it leads on");
    let (untold, between) = given_to_a_runtime(title, 1, &STEPS[1], Turns::TheHandUntold);
    assert!(untold.1 && between.is_err_and(|why| why == NotAgain::Camera), "it begins anew, and none leads on from it");
    let (after, between) = given_to_a_runtime(title, 2, &STEPS[2], Turns::TheHand);
    assert!(after.1 && between.is_ok_and(|between| !between.1), "the one after it begins anew too");
    let guides = Guides { leads_to_the_title: false, ..tells(title, 3, &STEPS[3], Turns::TheHand) };
    let its_own = handed(false).expect("the title's image has a camera");
    assert!(handed_again(its_own, &guides).is_err_and(|why| why == NotAgain::Motion), "a part of the title's motion does not lead to it");
}

fn a_runtime_of_its_own_is_told_the_lens(title: &Title) {
    use super::super::super::middle_lens::taken_for_test;
    taken_for_test();
    let step = &STEPS[0];
    let told = |zoom: [f64; 2]| {
        let guides = tells(title, 0, step, Turns::TheTitle);
        let guides = Guides { camera: CameraStep { zoom, ..guides.camera }, ..guides };
        let its_own = handed(false).expect("the title's image has a camera");
        let between = handed_again(its_own.clone(), &guides).expect("it leads on");
        [its_own, between].map(|given| ([given.view_to_clip, given.clip_to_view], [given.fov, given.aspect, given.given_fov]))
    };
    let [its_own, between] = told([1.0; 2]);
    assert_eq!(its_own, between, "the title's lens where its zoom does not change");
    assert_eq!(taken_for_test(), None);
    let by = 1.02;
    let [its_own, between] = told([by; 2]);
    let ([to_clip, from_clip], [fov, aspect, given_fov]) = between;
    let near = |a: f32, b: f64| (f64::from(a) - b).abs() < 1e-5;
    for n in 0..2 {
        let [was_to, was_from] = its_own.0.map(|lens| f64::from(lens[n][n]));
        assert!(near(to_clip[n][n], was_to * by) && near(from_clip[n][n], was_from / by), "{its_own:?} {between:?}");
    }
    let opening = 2.0 * ((f64::from(its_own.1[0]) / 2.0).tan() / by).atan();
    assert!(near(fov, opening) && near(given_fov, opening) && near(aspect, f64::from(its_own.1[1])), "{its_own:?} {between:?}");
    assert!(taken_for_test().is_some_and(|told| told.contains("the lens of 1 images") && told.contains("up to 1.96 %")));
}

impl Eye {
    fn apart(&self, other: &Eye) -> f32 {
        let cells = |eye: &Eye| {
            let ways = [eye.to_previous, eye.to_current].into_iter().flatten().flatten();
            ways.chain(eye.stands).chain(eye.looks).collect::<Vec<_>>()
        };
        cells(self).into_iter().zip(cells(other)).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }
}

#[test]
fn a_generator_is_told_both_images_from_where_the_mouse_turned_them() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "a_generator_is_told_both_images_from_where_the_mouse_turned_them";
    let (_, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", &SWITCHES);
    assert!(ended_well);
}
