// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{BLOCK_BYTES, FIRST_BLOCK_BYTES};

const LOOKS: u32 = 10;
const STAY: usize = 2;
const MOST_AT_ONCE: u64 = 16 << 20;
const SIZES: [u64; 2] = [FIRST_BLOCK_BYTES, BLOCK_BYTES];

#[derive(Default)]
pub(super) struct Cold {
    unused: [usize; 2],
    least: [usize; 2],
    over: [usize; 2],
    looks: u32,
}

impl Cold {
    pub(super) fn taken(&mut self, size: u64) {
        let i = usize::from(size == BLOCK_BYTES);
        self.unused[i] = self.unused[i].saturating_sub(1);
        self.least[i] = self.least[i].min(self.unused[i]);
    }

    pub(super) fn given(&mut self, size: u64) {
        self.unused[usize::from(size == BLOCK_BYTES)] += 1;
    }

    pub(super) fn emptied(&mut self) {
        *self = Self::default();
    }

    pub(super) fn look(&mut self) -> [usize; 2] {
        self.looks += 1;
        if self.looks >= LOOKS {
            self.looks = 0;
            self.over = self.least;
            self.least = self.unused;
        }
        let mut most = MOST_AT_ONCE;
        let mut go = [0; 2];
        for i in [1, 0] {
            go[i] = self.over[i].min(self.least[i]).saturating_sub(STAY).min((most / SIZES[i]) as usize);
            most -= go[i] as u64 * SIZES[i];
            for count in [&mut self.unused, &mut self.least, &mut self.over] {
                count[i] = count[i].saturating_sub(go[i]);
            }
        }
        go
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_no_list_took_for_ten_looks_goes_a_little_at_a_time() {
        let mut cold = Cold::default();
        (0..32).for_each(|_| cold.given(BLOCK_BYTES));
        let mut left = 32;
        for look in 1..40 {
            (0..5).for_each(|_| cold.taken(BLOCK_BYTES));
            (0..5).for_each(|_| cold.given(BLOCK_BYTES));
            let [small, whole] = cold.look();
            assert!(small == 0 && whole <= 4, "16 MB at the most");
            assert!(whole == 0 || look >= 2 * LOOKS, "a whole window went by first");
            left -= whole;
        }
        assert_eq!(left, 5 + STAY, "the five in turn at each look, and two more");
    }

    #[test]
    fn a_rise_stops_it_at_once() {
        let mut cold = Cold::default();
        (0..32).for_each(|_| cold.given(BLOCK_BYTES));
        let gone: usize = (0..2 * LOOKS).map(|_| cold.look()[1]).sum();
        assert_eq!(gone, 4);
        (0..28).for_each(|_| cold.taken(BLOCK_BYTES));
        (0..28).for_each(|_| cold.given(BLOCK_BYTES));
        assert!((0..LOOKS - 1).all(|_| cold.look() == [0; 2]), "all were just used");
        cold.emptied();
        assert!((0..3 * LOOKS).all(|_| cold.look() == [0; 2]));
    }

    #[test]
    fn the_small_ones_go_too() {
        let mut cold = Cold::default();
        (0..100).for_each(|_| cold.given(FIRST_BLOCK_BYTES));
        (0..3).for_each(|_| cold.given(BLOCK_BYTES));
        let gone = (0..2 * LOOKS).fold([0; 2], |sum: [usize; 2], _| {
            let [small, whole] = cold.look();
            [sum[0] + small, sum[1] + whole]
        });
        assert_eq!(gone, [48, 1], "one of 4 MB and 48 of 256 KB make 16 MB");
    }
}
