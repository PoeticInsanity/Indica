// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) type Span = (u64, u64);

pub(super) fn union(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_unstable();
    let mut joined: Vec<Span> = Vec::with_capacity(spans.len());
    for (start, end) in spans.into_iter().filter(|(start, end)| end > start) {
        match joined.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}

pub(super) fn length(spans: &[Span]) -> u64 {
    spans.iter().map(|(start, end)| end - start).sum()
}

pub(super) fn common(a: &[Span], b: &[Span]) -> u64 {
    let (mut i, mut j, mut both) = (0, 0, 0);
    while let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
        both += x.1.min(y.1).saturating_sub(x.0.max(y.0));
        if x.1 <= y.1 {
            i += 1;
        } else {
            j += 1;
        }
    }
    both
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_that_meet_are_one() {
        assert_eq!(union(vec![(10, 20), (0, 5), (18, 30), (5, 6), (40, 40)]), [(0, 6), (10, 30)]);
        assert_eq!(length(&[(0, 6), (10, 30)]), 26);
        assert_eq!(union(Vec::new()), []);
    }

    #[test]
    fn the_time_both_queues_run_is_counted_once() {
        let graphics = [(0, 10), (20, 30), (50, 60)];
        let compute = [(5, 25), (28, 55)];
        assert_eq!(common(&graphics, &compute), 5 + 5 + 2 + 5);
        assert_eq!(common(&compute, &graphics), 17);
        assert_eq!(common(&graphics, &[]), 0);
        assert_eq!(common(&graphics, &[(10, 20), (30, 50)]), 0);
    }
}
