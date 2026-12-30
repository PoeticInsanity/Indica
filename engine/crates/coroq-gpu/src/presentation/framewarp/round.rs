// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::collections::VecDeque;
use std::sync::OnceLock;

use super::pose::Motion;
use crate::diag::turns::Turns;
use crate::presentation::between::{Foresight, Stance, Went};
use crate::presentation::framegen::dlssfg::View;

const SWITCH: &str = "COROQ_FRAME_WARP_ROUND";
const THIRD_PERSON: &str = "COROQ_FRAME_WARP_THIRD_PERSON";
const SHORTEST: f64 = 0.5;
const SURE: f64 = 0.5;

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = super::switch_of(std::env::var(SWITCH).ok().as_deref(), false);
        tracing::info!(
            on = asked,
            "frame warp: in third person, a picture is turned {} ({SWITCH})",
            if asked {
                "round what the title's camera goes round, by the distance of each point: the body stays where the title drew it"
            } else {
                "about the eye, the body with the rest"
            }
        );
        asked
    })
}

fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && TURNS.on()
}

fn turns_the_body_by(value: Option<&str>) -> bool {
    super::switch_of(value, cfg!(test))
}

fn turns_the_body() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(THIRD_PERSON);
    *ON.get_or_init(|| {
        let on = turns_the_body_by(std::env::var(THIRD_PERSON).ok().as_deref());
        tracing::info!(
            on,
            "frame warp: in third person, a picture that could only be turned about the eye, the body with the rest, is {} \
             ({THIRD_PERSON}: off unless 1)",
            if on { "turned" } else { "shown as the title drew it" }
        );
        on
    }) && TURNS.on()
}

fn leaves(first_person: bool, round: bool, turns_the_body: impl FnOnce() -> bool) -> bool {
    !first_person && !round && !turns_the_body()
}

pub(super) fn leaves_the_body(motion: &Motion) -> bool {
    leaves(motion.current.input.first_person, motion.round.is_some(), turns_the_body)
}

pub(super) fn leaves_whatever_is_drawn(first_person: bool) -> bool {
    leaves(first_person, on(), turns_the_body)
}

#[derive(Debug)]
pub(super) struct Eye {
    foresight: Foresight,
    went: VecDeque<Went>,
    images: u32,
    sure: bool,
}

fn sure(was: bool, known: f64) -> bool {
    known > 0.0 && (was || known >= SURE)
}

impl Default for Eye {
    fn default() -> Self {
        Self { foresight: Foresight::NEW, went: VecDeque::new(), images: 0, sure: false }
    }
}

fn stance(view: &View) -> Stance {
    Stance {
        turn: from_fn(|world| from_fn(|eye| view.to_world[eye][world] as f32)),
        place: from_fn(|world| view.to_world[3][world] as f32),
    }
}

impl Eye {
    pub(super) fn goes_round(&mut self, motion: &Motion) -> Option<[f64; 3]> {
        if !asked() || super::backend() == super::Backend::Ngx {
            return None;
        }
        self.sees(motion);
        self.arm(motion).filter(|_| on())
    }

    fn arm(&self, motion: &Motion) -> Option<[f64; 3]> {
        let long = |arm: &[f64; 3]| arm.iter().map(|along| along * along).sum::<f64>().sqrt() >= SHORTEST;
        self.foresight.whole_arm().filter(long).filter(|_| self.sure).filter(|_| !motion.current.input.first_person)
    }

    fn sees(&mut self, motion: &Motion) {
        if motion.cut {
            self.went.clear();
        }
        self.images = self.images.wrapping_add(1);
        self.went.push_back(Went { stance: stance(&motion.current.view), by_hand: [0.0; 2], seconds: motion.frame_seconds() });
        if self.went.len() > 3 {
            self.went.pop_front();
        }
        if let [first, second, third] = &*self.went.make_contiguous() {
            self.foresight.sees(self.images, [first, second, third]);
            self.sure = sure(self.sure, self.foresight.known());
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::input::Input;
    use super::super::pose::tests::yaw_view;
    use super::super::pose::{Stamp, with_basis};
    use super::*;

    pub(in crate::presentation::framewarp) const ARM: [f64; 3] = [0.45, 0.2, 3.2];

    pub(in crate::presentation::framewarp) fn round_a_body([yaw, pitch]: [f64; 2], body: [f64; 3]) -> View {
        let view = yaw_view(yaw);
        let [right, up, back]: [[f64; 3]; 3] = from_fn(|n| from_fn(|i| view.to_world[n][i]));
        let (sin, cos) = pitch.sin_cos();
        let axes = [right, from_fn(|i| cos * up[i] + sin * back[i]), from_fn(|i| cos * back[i] - sin * up[i])];
        with_basis(view, axes, from_fn(|i| body[i] + (0..3).map(|n| ARM[n] * axes[n][i]).sum::<f64>()))
    }

    fn seen(eye: &mut Eye, images: std::ops::Range<u64>, looks: impl Fn(f64) -> [f64; 2], first_person: bool) -> Option<[f64; 3]> {
        let stamp = |n: u64| {
            let at = 0.025 * n as f64;
            let view = round_a_body(looks(at), [100.0 + 1.6 * at, 200.0, 30.0]);
            Stamp { view, input: Input { time_us: 1_000_000 + 25_000 * n, gameplay: true, first_person, ..Input::default() } }
        };
        let mut arm = None;
        for n in images.clone() {
            let motion = Motion::new(stamp(n.saturating_sub(1)), stamp(n), &mut [0.0; 2], n == images.start);
            eye.sees(&motion);
            arm = eye.arm(&motion);
        }
        arm
    }

    #[test]
    fn in_third_person_a_picture_is_turned_round_the_body_or_not_at_all() {
        assert_eq!(["1", "0", "yes", "off"].map(|word| turns_the_body_by(Some(word))), [true, false, true, false]);
        let left = |first_person, round| [true, false].map(|asked| leaves(first_person, round, || asked));
        assert_eq!(left(true, false), [false; 2], "in first person there is no body to leave");
        assert_eq!(left(false, true), [false; 2], "round the body it stays where it is");
        assert_eq!(left(false, false), [false, true], "about the eye it would go with the rest");
    }

    #[test]
    fn a_doubt_does_not_change_what_a_picture_is_turned_about_at_each_image() {
        let goes = |known: &[f64]| known.iter().scan(false, |was, &known| { *was = sure(*was, known); Some(*was) }).collect::<Vec<_>>();
        assert_eq!(goes(&[0.1, 0.0, 0.1, 0.2, 0.1, 0.0, 0.1]), [false; 7]);
        assert_eq!(goes(&[0.4, 0.5, 0.4, 0.1, 0.2, 0.0, 0.1]), [false, true, true, true, true, false, false]);
    }

    #[test]
    fn what_the_camera_goes_round_is_learnt_from_the_title_s_own_images() {
        let mut eye = Eye::default();
        assert_eq!(seen(&mut eye, 1..40, |_| [0.3, 0.1], false), None, "a camera that never turned tells nothing");
        let hand = |at: f64| [0.2 * (9.0 * at).sin(), 0.1 * (7.0 * at).sin()];
        let arm = seen(&mut eye, 40..160, hand, false).expect("known once it turned");
        assert!((0..3).all(|n| (arm[n] - ARM[n]).abs() < 0.1), "{arm:?}, not {ARM:?}");
        let after = seen(&mut eye, 400..402, |_| [1.0, 0.0], false).expect("still known after a cut");
        assert!((0..3).all(|n| (after[n] - ARM[n]).abs() < 0.1), "{after:?}, not {ARM:?}");
        assert_eq!(seen(&mut eye, 402..410, hand, true), None, "in first person nothing is gone round");
    }
}
