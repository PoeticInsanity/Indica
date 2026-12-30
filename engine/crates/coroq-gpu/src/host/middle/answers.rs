// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use super::lock;
use crate::overlay::latency::SinceTheLook;

#[derive(Clone, Copy)]
struct Sum {
    images: u32,
    since_the_step_ms: f64,
    since_the_camera_ms: f64,
    shown: u32,
    until_shown_ms: f64,
}

const NONE: Sum = Sum { images: 0, since_the_step_ms: 0.0, since_the_camera_ms: 0.0, shown: 0, until_shown_ms: 0.0 };

type Sums = [Sum; 2];

static SUMS: Mutex<Sums> = Mutex::new([NONE; 2]);

impl Sum {
    fn add(&mut self, [step, camera]: [f64; 2]) {
        self.images += 1;
        self.since_the_step_ms += step;
        self.since_the_camera_ms += camera;
    }

    fn said(&self) -> String {
        let each = |sum: f64| sum / f64::from(self.images);
        let until_shown = match self.shown {
            0 => String::new(),
            shown => format!(" ({:.1} ms from the mouse until it is given to the screen)", self.until_shown_ms / f64::from(shown)),
        };
        let [camera, step] = [self.since_the_camera_ms, self.since_the_step_ms].map(each);
        format!("{camera:.1} ms and {step:.1} ms over {} images{until_shown}", self.images)
    }
}

fn adds(sums: &mut Sums, since_its_step_and_its_camera_ms: [Option<f64>; 2], one_in_the_middle: bool) {
    if let [Some(step), Some(camera)] = since_its_step_and_its_camera_ms {
        sums[usize::from(one_in_the_middle)].add([step, camera]);
    }
}

fn said([without, with]: Sums) -> String {
    let sides = [(with, "with one in the middle"), (without, "without")];
    let told: Vec<String> = sides.iter().filter(|(sum, _)| sum.images > 0).map(|(sum, side)| format!("{} {side}", sum.said())).collect();
    if told.is_empty() {
        return String::new();
    }
    format!(
        "; from the mouse, read with the camera, and from the keys and the pad, read as the step begins, to the end of the \
         title's image on the card: {}",
        told.join("; ")
    )
}

pub(in crate::host) fn answered(since_its_step_and_its_camera_ms: [Option<f64>; 2], one_in_the_middle: bool) {
    adds(&mut lock(&SUMS), since_its_step_and_its_camera_ms, one_in_the_middle);
}

pub(in crate::host) fn answered_on_the_screen(SinceTheLook { ms, one_in_the_middle }: SinceTheLook) {
    let mut sums = lock(&SUMS);
    let sum = &mut sums[usize::from(one_in_the_middle)];
    (sum.shown, sum.until_shown_ms) = (sum.shown + 1, sum.until_shown_ms + ms);
}

pub(super) fn taken() -> String {
    said(std::mem::replace(&mut *lock(&SUMS), [NONE; 2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_and_the_keys_are_told_apart_with_and_without_one_in_the_middle() {
        let mut sums = [NONE; 2];
        adds(&mut sums, [Some(70.0), None], true);
        assert_eq!(said(sums), "", "its camera is not known");
        for (step, camera, middle) in [(66.0, 37.0, true), (68.0, 39.0, true), (42.0, 28.0, false)] {
            adds(&mut sums, [Some(step), Some(camera)], middle);
        }
        let told = said(sums);
        assert!(told.ends_with("38.0 ms and 67.0 ms over 2 images with one in the middle; 28.0 ms and 42.0 ms over 1 images without"), "{told}");
        (sums[1].shown, sums[1].until_shown_ms) = (2, 94.0);
        let told = said(sums);
        let shown = "over 2 images (47.0 ms from the mouse until it is given to the screen) with one in the middle; 28.0";
        assert!(told.contains(shown), "{told}");
    }
}
