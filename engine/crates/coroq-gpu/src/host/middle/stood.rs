// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

pub(super) const MOST: u32 = 3;
pub(super) const WITHIN: Duration = Duration::from_secs(5);
const TWICE_AS_LONG_AT_MOST: u32 = 3;

pub(super) struct Stood {
    images: u32,
    from: Option<Instant>,
    rests: u32,
}

impl Stood {
    pub(super) const fn new() -> Stood {
        Stood { images: 0, from: None, rests: 0 }
    }

    pub(super) fn rests(&self, now: Instant) -> bool {
        self.from.is_some_and(|from| now < from)
    }

    pub(super) fn one_more(&mut self, now: Instant) -> Option<Duration> {
        if self.rests(now) {
            return None;
        }
        if self.from.is_none_or(|from| now.saturating_duration_since(from) >= WITHIN) {
            *self = Stood { images: 0, from: Some(now), rests: 0 };
        }
        self.images += 1;
        if self.images < MOST {
            return None;
        }
        let rest = WITHIN * (1 << self.rests);
        *self = Stood { images: MOST - 1, from: Some(now + rest), rests: (self.rests + 1).min(TWICE_AS_LONG_AT_MOST) };
        Some(rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Told {
        stood: Stood,
        start: Instant,
    }

    impl Told {
        fn new() -> Told {
            Told { stood: Stood::new(), start: Instant::now() }
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        fn one_more(&mut self, ms: u64) -> Option<u64> {
            let now = self.at(ms);
            self.stood.one_more(now).map(|rest| rest.as_secs())
        }

        fn rests(&self, ms: u64) -> bool {
            self.stood.rests(self.at(ms))
        }
    }

    #[test]
    fn a_title_that_stands_still_now_and_then_is_drawn_again_all_along() {
        let mut told = Told::new();
        assert!(!told.rests(0));
        for ms in [0, 4_900, 5_000, 9_900, 10_100, 60_000] {
            assert_eq!(told.one_more(ms), None, "{ms} ms");
            assert!(!told.rests(ms));
        }
    }

    #[test]
    fn a_title_that_stands_still_behind_each_image_is_left_alone_for_longer_each_time_but_never_for_good() {
        let mut told = Told::new();
        assert_eq!([0, 60, 120].map(|ms| told.one_more(ms)), [None, None, Some(5)]);
        assert!(told.rests(121) && told.rests(5_119) && !told.rests(5_120));
        assert_eq!(told.one_more(3_000), None, "it rests already");
        assert!(!told.rests(5_120));
        assert_eq!(told.one_more(5_200), Some(10), "one is enough");
        assert!(told.rests(15_199) && !told.rests(15_200));
        assert_eq!(told.one_more(15_300), Some(20));
        assert_eq!(told.one_more(35_400), Some(40));
        assert_eq!(told.one_more(75_500), Some(40));
        assert!(told.rests(115_499) && !told.rests(115_500));
        assert_eq!([120_500, 120_600].map(|ms| told.one_more(ms)), [None; 2], "it went well for five seconds: all is forgotten");
        assert_eq!(told.one_more(120_700), Some(5));
    }
}
