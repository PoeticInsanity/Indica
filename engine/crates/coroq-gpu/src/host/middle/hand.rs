// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{next_camera, pace};
use crate::presentation::between::Goes;
use crate::presentation::framewarp::input::Input;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hand {
    pub(crate) between: Option<[Input; 2]>,
    pub(crate) part: f64,
}

pub(crate) fn presented() -> Option<Input> {
    pace::presenting().and_then(next_camera::hand_of)
}

pub(super) fn half_way(aimed: Option<[Input; 2]>, goes: Goes, ahead: f32) -> Hand {
    match aimed {
        Some(between) => Hand { between: Some(between), part: goes.towards_the_next().unwrap_or(0.5) },
        None => half_way_of(pace::next(), goes, ahead, next_camera::hand_of),
    }
}

fn half_way_of(next: Option<u32>, goes: Goes, ahead: f32, hand_of: impl Fn(u32) -> Option<Input>) -> Hand {
    let from = |back: u32| {
        let first = next?.wrapping_sub(back);
        Some([hand_of(first)?, hand_of(first.wrapping_add(1))?])
    };
    let to_the_next = goes.towards_the_next().and_then(|part| Some(Hand { between: Some(from(1)?), part }));
    to_the_next.unwrap_or_else(|| Hand { between: from(2), part: 1.0 + f64::from(ahead) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_aimed_by_the_mouse_keeps_what_aimed_it() {
        let aimed = [100_000, 128_000].map(|time_us| Input { time_us, ..Input::default() });
        for goes in [Goes::ToTheNext, Goes::AsItWent] {
            assert_eq!(half_way(Some(aimed), goes, 0.75), Hand { between: Some(aimed), part: 0.5 }, "whatever was read since");
        }
    }

    #[test]
    fn what_was_read_goes_the_way_the_camera_went() {
        let read = |image: u32| Input { time_us: 1_000 * u64::from(image), ..Input::default() };
        let hand = |next, goes, ahead| half_way_of(next, goes, ahead, |image| (image < 8).then(|| read(image)));
        let of = |first: u32, part| Hand { between: Some([read(first), read(first + 1)]), part };
        assert_eq!(hand(Some(7), Goes::ToTheNext, 0.75), of(6, 0.5), "half way to the next, however long its step is");
        assert_eq!(hand(Some(7), Goes::ShortOfTheNext { part: 0.375, left: 2.0 }, 0.75), of(6, 0.375), "as far as the camera goes");
        assert_eq!(hand(Some(7), Goes::AsItWent, 0.75), of(5, 1.75));
        assert_eq!(hand(Some(7), Goes::LessFar, 0.25), of(5, 1.25));
        assert_eq!(hand(Some(8), Goes::AsItWent, 0.5), of(6, 1.5));
        assert_eq!(hand(Some(8), Goes::ToTheNext, 0.5), of(6, 1.5), "nothing was read for the next");
        for next in [Some(9), None] {
            assert_eq!(hand(next, Goes::ToTheNext, 0.5), Hand { between: None, part: 1.5 }, "{next:?}");
        }
    }
}
