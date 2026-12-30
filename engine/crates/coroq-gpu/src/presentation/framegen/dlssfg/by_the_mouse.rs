// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::{TurnedByHand, title_turned_by};
use crate::presentation::between::CameraStep;
use crate::presentation::framegen::{fsrswap, streamline, xefg};

static TOLD: Mutex<Told> = Mutex::new(Told::NONE);
#[cfg(test)]
pub(super) static FOR_TEST: Mutex<Option<TurnedByHand>> = Mutex::new(None);

#[derive(Debug, PartialEq)]
struct Told {
    images: u32,
    degrees: f64,
    most: f64,
    unknown: u32,
}

impl Told {
    const NONE: Told = Told { images: 0, degrees: 0.0, most: 0.0, unknown: 0 };

    fn of(&mut self, turned: &TurnedByHand) {
        match turned {
            TurnedByHand::Not => {}
            TurnedByHand::Unknown => self.unknown += 1,
            TurnedByHand::By(step) => {
                let by = degrees(step);
                (self.images, self.degrees, self.most) = (self.images + 1, self.degrees + by, self.most.max(by));
            }
        }
    }

    fn said(&self) -> Option<String> {
        let Told { images, degrees, most, unknown } = self;
        (*images + *unknown > 0).then(|| {
            format!(
                "it was told the camera as the mouse turned it once more for {images} of the title's images, {:.2} degrees each and \
                 {most:.2} at most; it began anew for {unknown} whose turn was not known",
                degrees / f64::from((*images).max(1))
            )
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Eyes {
    title: View,
    shown: Option<View>,
    turned: bool,
}

impl Eyes {
    pub(super) fn of(title: View, turned: &TurnedByHand) -> Eyes {
        let shown = match turned {
            TurnedByHand::Not => Some(title),
            TurnedByHand::By(step) => Some(title.after(step)),
            TurnedByHand::Unknown => None,
        };
        Eyes { title, shown, turned: matches!(turned, TurnedByHand::By(_)) }
    }

    pub(super) fn of_the_title(title: View) -> Eyes {
        let turned = title_turned_by();
        #[cfg(test)]
        let turned = held(&FOR_TEST).unwrap_or(turned);
        held(&TOLD).of(&turned);
        Eyes::of(title, &turned)
    }

    pub(super) fn known(&self) -> Option<View> {
        self.shown
    }

    pub(super) fn turned(&self) -> bool {
        self.turned
    }

    pub(super) fn of_its_own(&self) -> View {
        self.title
    }

    pub(super) fn half_way(&self, step: &CameraStep) -> Option<(View, Motion)> {
        let here = self.title.after(step);
        Some((here, here.motion(Some(self.shown?), false)?))
    }
}

fn degrees(CameraStep { turned, .. }: &CameraStep) -> f64 {
    let twice = [turned[2][1] - turned[1][2], turned[0][2] - turned[2][0], turned[1][0] - turned[0][1]];
    let twice_the_sine = twice.iter().map(|x| x * x).sum::<f64>().sqrt();
    twice_the_sine.atan2(turned[0][0] + turned[1][1] + turned[2][2] - 1.0).to_degrees()
}

const PLAYED: [(Generator, u32); 3] = [(Generator::Dlss, 1), (Generator::Dlss, 3), (Generator::Fsr, 1)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WithTheMouse {
    Played,
    DlssTwice,
    Dlss,
    All,
}

impl WithTheMouse {
    pub(crate) fn asked_by(word: Option<&str>) -> Option<WithTheMouse> {
        match word.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Some(WithTheMouse::Played),
            "dlss-2x" => Some(WithTheMouse::DlssTwice),
            "dlss" => Some(WithTheMouse::Dlss),
            "1" | "on" => Some(WithTheMouse::All),
            _ => None,
        }
    }

    pub(crate) fn said(self) -> &'static str {
        match self {
            WithTheMouse::Played => "DLSS at 2x and 4x and by FSR at 2x",
            WithTheMouse::DlssTwice => "DLSS at 2x",
            WithTheMouse::Dlss => "DLSS at any multiple",
            WithTheMouse::All => "DLSS, FSR and XeSS",
        }
    }

    fn goes(self, running: Option<Generator>, (wanted, each): (Generator, u32), xess_runs: bool, another_way: bool) -> bool {
        let told = match self {
            WithTheMouse::All => true,
            WithTheMouse::Dlss => wanted == Generator::Dlss,
            WithTheMouse::DlssTwice => wanted == Generator::Dlss && each == 1,
            WithTheMouse::Played => PLAYED.contains(&(wanted, each)),
        };
        let as_wanted = if xess_runs { wanted == Generator::Xess } else { wanted != Generator::Xess && running.is_none_or(|by| by == wanted) };
        told && as_wanted && !another_way
    }
}

pub(crate) fn follows_the_mouse(with: WithTheMouse) -> bool {
    let another_way = streamline::handed() || streamline::live() || fsrswap::taken();
    let (generator, each, dynamic) = wanted_of(asked());
    with.goes(running(), (generator, if dynamic { DYNAMIC } else { each }), xefg::live(), another_way)
}

fn taken() -> Option<String> {
    std::mem::replace(&mut *held(&TOLD), Told::NONE).said()
}

pub(super) fn line() {
    if let Some(said) = taken() {
        tracing::info!(target: "coroq_gpu::host", "frame generation: {said} (COROQ_FRESH_CAMERA_GENERATED)");
    }
}

#[cfg(test)]
pub(super) fn taken_for_test() -> Option<String> {
    taken()
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINTS: [[f64; 3]; 4] = [[-3.0, 1.0, -12.0], [2.0, -1.5, -8.0], [0.5, 0.2, -30.0], [1.0, 0.0, -300.0]];

    fn view(degrees: f64, x: f64) -> View {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let to_world = [[cos, 0.0, -sin, 0.0], [0.0, 1.0, 0.0, 0.0], [sin, 0.0, cos, 0.0], [x, 0.0, 0.0, 1.0]];
        let from_world = [[cos, 0.0, sin, 0.0], [0.0, 1.0, 0.0, 0.0], [-sin, 0.0, cos, 0.0], [-x * cos, 0.0, -x * sin, 1.0]];
        let (to_clip, from_clip) = perspective(0.2, 900.0, 1.0, 16.0 / 9.0, true).expect("a lens");
        View { to_world, from_world, to_clip, from_clip, near: 0.2, far: 900.0, fov: 1.0, aspect: 16.0 / 9.0 }
    }

    fn step(degrees: f64, by: f64) -> CameraStep {
        let (sin, cos) = degrees.to_radians().sin_cos();
        CameraStep { by: [by, 0.0, 0.0], turned: [[cos, 0.0, sin], [0.0, 1.0, 0.0], [-sin, 0.0, cos]], ..CameraStep::NONE }
    }

    fn through(point: [f64; 4], matrix: &M4) -> [f64; 4] {
        std::array::from_fn(|n| (0..4).map(|k| point[k] * matrix[k][n]).sum())
    }

    fn seen(point: [f64; 3], from: &View) -> [f64; 3] {
        let [x, y, z] = point;
        let [x, y, depth, w] = through(through([x, y, z, 1.0], &from.from_world), &from.to_clip);
        [x / w, y / w, depth / w]
    }

    fn off(motion: &Motion, now: &View, before: &View) -> f64 {
        let led = |[x, y, depth]: [f64; 3], matrix: &[[f32; 4]; 4]| {
            let [x, y, _, w] = through([x, y, depth, 1.0], &matrix.map(|row| row.map(f64::from)));
            [x / w, y / w]
        };
        let apart = |[x, y]: [f64; 2], there: [f64; 3]| (x - there[0]).hypot(y - there[1]);
        let each = POINTS.iter().map(|&point| {
            let [here, earlier] = [now, before].map(|view| seen(point, view));
            apart(led(here, &motion.to_previous), earlier).max(apart(led(earlier, &motion.to_current), here))
        });
        each.fold(0.0, f64::max)
    }

    #[test]
    fn a_point_is_led_from_one_image_to_the_other_as_the_mouse_turned_both() {
        let hand = |degrees: f64, by: f64| TurnedByHand::By(step(degrees, by));
        let (first, third) = (Eyes::of(view(20.0, 4.0), &hand(1.5, 0.12)), Eyes::of(view(21.0, 4.4), &hand(-0.7, -0.09)));
        let (first_shown, middle_shown, third_shown) = (view(21.5, 4.12), view(22.3, 4.2), view(20.3, 4.31));
        let (middle, to_the_middle) = first.half_way(&step(2.3, 0.2)).expect("told");
        let to_the_third = third.known().and_then(|third| third.motion(Some(middle), false)).expect("told");
        assert!(off(&to_the_middle, &middle_shown, &first_shown) < 1e-4);
        assert!(off(&to_the_third, &third_shown, &middle_shown) < 1e-4);
        assert!(!to_the_middle.reset && !to_the_third.reset);

        let (stays, to_where_it_stays) = first.half_way(&step(2.3, 0.12)).expect("told");
        assert!(off(&to_where_it_stays, &view(22.3, 4.12), &first_shown) < 1e-4);
        assert_eq!(stays.to_world[3], first.known().expect("told").to_world[3], "it is where the image before it was seen from");
        let turned_alone = Eyes::of(view(20.0, 4.0), &hand(1.5, 0.0)).half_way(&step(2.3, 0.2)).expect("told").1;
        assert!(off(&turned_alone, &middle_shown, &first_shown) > 0.01, "an eye that goes round with the mouse goes somewhere");

        let untold = |title: f64, x: f64| Eyes::of(view(title, x), &TurnedByHand::Not);
        let (_, from_the_title) = untold(20.0, 4.0).half_way(&step(2.3, 0.2)).expect("told");
        assert!(off(&from_the_title, &middle_shown, &first_shown) > 0.02, "the image before it alone is not turned");
        let (_, hand_twice) = Eyes::of(view(21.5, 4.0), &TurnedByHand::Not).half_way(&step(2.3, 0.2)).expect("told");
        assert!(off(&hand_twice, &middle_shown, &first_shown) > 0.02, "the hand counted twice in the one between");
        let to_the_title = untold(21.0, 4.4).known().and_then(|third| third.motion(Some(middle), false)).expect("told");
        assert!(off(&to_the_title, &third_shown, &middle_shown) > 0.01, "the image itself alone is not turned");
    }

    #[test]
    fn an_image_whose_turn_is_not_known_leads_nowhere() {
        let eyes = Eyes::of(view(20.0, 4.0), &TurnedByHand::Unknown);
        assert!(eyes.known().is_none() && !eyes.turned() && eyes.half_way(&CameraStep::NONE).is_none());
        let still = Eyes::of(view(20.0, 4.0), &TurnedByHand::Not);
        assert!(still.known().is_some() && !still.turned() && Eyes::of(view(20.0, 4.0), &TurnedByHand::By(step(1.0, 0.0))).turned());
    }

    #[test]
    fn it_follows_the_mouse_with_what_is_told_the_camera_alone() {
        let (dlss, fsr, xess) = (Generator::Dlss, Generator::Fsr, Generator::Xess);
        let each_way = [WithTheMouse::Played, WithTheMouse::DlssTwice, WithTheMouse::Dlss, WithTheMouse::All];
        let goes = |running, wanted, xess_runs| each_way.map(|with| with.goes(running, (wanted, 1), xess_runs, false));
        for running in [None, Some(dlss)] {
            assert_eq!(goes(running, dlss, false), [true; 4]);
            for (each, played) in [(2, false), (3, true), (4, false), (5, false), (DYNAMIC, false)] {
                let goes = each_way.map(|with| with.goes(running, (dlss, each), false, false));
                assert_eq!(goes, [played, false, true, true], "{each} behind each image");
            }
            assert!(each_way.iter().all(|with| !with.goes(running, (dlss, 1), false, true)), "Streamline or AMD's swap chain");
        }
        for (running, wanted, xess_runs) in [(None, fsr, false), (Some(fsr), fsr, false), (None, xess, true), (Some(xess), xess, true)] {
            assert_eq!(goes(running, wanted, xess_runs), [wanted == fsr, false, false, true], "{wanted:?}, played or when all are asked for");
        }
        assert!(!WithTheMouse::Played.goes(Some(fsr), (fsr, 2), false, false), "FSR has been played at 2x alone");
        for (running, wanted, xess_runs) in [(Some(fsr), dlss, false), (Some(dlss), fsr, false), (Some(xess), dlss, true), (None, fsr, true), (None, xess, false)] {
            assert_eq!(goes(running, wanted, xess_runs), [false; 4], "{running:?} runs, {wanted:?} is asked for, Intel's: {xess_runs}");
        }
    }

    #[test]
    fn the_word_says_which_generators_the_mouse_goes_with() {
        let by_itself = [None, Some(""), Some(" Auto ")].map(WithTheMouse::asked_by);
        assert_eq!(by_itself, [Some(WithTheMouse::Played); 3], "said by nobody, those a game has been played with");
        assert_eq!(WithTheMouse::asked_by(Some(" DLSS-2x ")), Some(WithTheMouse::DlssTwice));
        assert_eq!([Some("1"), Some(" On ")].map(WithTheMouse::asked_by), [Some(WithTheMouse::All); 2]);
        assert_eq!(WithTheMouse::asked_by(Some(" DLSS ")), Some(WithTheMouse::Dlss));
        assert_eq!([Some("0"), Some("off"), Some("fsr")].map(WithTheMouse::asked_by), [None; 3]);
    }

    #[test]
    fn the_line_tells_how_many_were_turned_and_how_far() {
        let mut told = Told::NONE;
        assert_eq!(told.said(), None);
        for turned in [TurnedByHand::Not, TurnedByHand::By(step(-1.0, 0.0)), TurnedByHand::By(step(3.0, 0.0)), TurnedByHand::Unknown] {
            told.of(&turned);
        }
        assert_eq!(
            told.said().as_deref(),
            Some(
                "it was told the camera as the mouse turned it once more for 2 of the title's images, 2.00 degrees each and 3.00 at \
                 most; it began anew for 1 whose turn was not known"
            )
        );
    }
}
