// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::panic::resume_unwind;
use std::thread::{Builder, available_parallelism, scope};

const MOST: usize = 8;

pub fn shares(size: usize, least: usize) -> usize {
    let processors = available_parallelism().map_or(1, usize::from);
    (size / least).clamp(1, processors.min(MOST))
}

fn share(size: usize, shares: usize, nth: usize) -> Range<usize> {
    size * nth / shares..size * (nth + 1) / shares
}

pub fn in_shares<T: Send>(size: usize, shares: usize, work: impl Fn(Range<usize>) -> T + Sync) -> Vec<T> {
    let work = |nth| work(share(size, shares, nth));
    let work = &work;
    scope(|scope| {
        let threads: Vec<_> = (1..shares)
            .map(|nth| Builder::new().name("code search".to_owned()).spawn_scoped(scope, move || work(nth)).map_err(|_| nth))
            .collect();
        let mut done = vec![work(0)];
        done.extend(threads.into_iter().map(|thread| match thread {
            Ok(thread) => thread.join().unwrap_or_else(|payload| resume_unwind(payload)),
            Err(nth) => work(nth),
        }));
        done
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shares_follow_each_other_from_the_first_to_the_last() {
        for size in [0, 1, 7, 8, 9, 100, 299_257] {
            for shares in 1..=9 {
                let parts = in_shares(size, shares, |part| part);
                assert_eq!(parts.len(), shares);
                assert_eq!((parts[0].start, parts[shares - 1].end), (0, size));
                assert!(parts.windows(2).all(|pair| pair[0].end == pair[1].start), "{parts:?}");
            }
        }
    }

    #[test]
    fn little_work_stays_on_one_thread() {
        assert_eq!((shares(0, 10), shares(19, 10)), (1, 1));
        let processors = available_parallelism().map_or(1, usize::from);
        assert_eq!(shares(20, 10), processors.min(2));
        assert_eq!(shares(usize::MAX, 10), processors.min(MOST));
    }

    #[test]
    fn a_share_that_panics_is_not_passed_over() {
        let ended = std::panic::catch_unwind(|| in_shares(9, 3, |part| assert!(!part.contains(&4))));
        assert!(ended.is_err());
    }
}
