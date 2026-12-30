// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;

const IMAGES: usize = 4;

#[derive(Debug, Default)]
pub(super) struct Lately(VecDeque<i64>);

impl Lately {
    pub(super) const fn new() -> Self {
        Self(VecDeque::new())
    }

    pub(super) fn add(&mut self, us: i64) {
        if self.0.len() == 2 * IMAGES {
            self.0.pop_front();
        }
        self.0.push_back(us);
    }

    pub(super) fn mean(&self) -> Option<i64> {
        let before = self.0.len().saturating_sub(IMAGES);
        let most = self.0.iter().take(before).max().map_or(i64::MAX, |longest| longest + longest.abs() / 2);
        let last = self.0.iter().skip(before);
        let images = last.len() as i64;
        (images > 0).then(|| last.map(|&us| us.min(most)).sum::<i64>() / images)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(lengths: &[i64]) -> Option<i64> {
        let mut lately = Lately::new();
        lengths.iter().for_each(|&us| lately.add(us));
        lately.mean()
    }

    #[test]
    fn it_is_the_mean_of_the_last_four_and_a_new_length_counts_for_half_more_than_the_longest_before_them() {
        assert_eq!(after(&[]), None);
        assert_eq!(after(&[7]), Some(7));
        assert_eq!(after(&[9_000, 9_000, 1_000, 2_000, 3_000, 4_000]), Some(2_500));
        assert_eq!(after(&[20_000, 20_000, 20_000, 20_000, 900_000]), Some(22_500));
        assert_eq!(after(&[20_000, 20_000, 20_000, 20_000, 40_000, 40_000, 40_000, 40_000]), Some(30_000));
        assert_eq!(after(&[-1_000, -1_000, -1_000, -1_000, 6_000]), Some(-875), "a length below nothing leaves room too");
    }
}
