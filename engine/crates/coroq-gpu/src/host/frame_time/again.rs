// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::wait::{Call, Origin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Again<T = u64> {
    pub whole: T,
    pub busy: T,
    pub first_busy: T,
    pub first_span: T,
    pub first_end: T,
}

impl<T> Again<T> {
    pub(crate) fn map<U>(self, of: impl Fn(T) -> U) -> Again<U> {
        Again {
            whole: of(self.whole),
            busy: of(self.busy),
            first_busy: of(self.first_busy),
            first_span: of(self.first_span),
            first_end: of(self.first_end),
        }
    }
}

pub(super) struct Second {
    calls: Vec<Call>,
    pub(super) end: u64,
}

pub(super) fn taken_out(calls: &mut Vec<Call>) -> Option<Second> {
    let again: Vec<Call> = calls.extract_if(.., |call| call.origin == Origin::Again).collect();
    let end = again.iter().map(|call| call.end).max()?;
    Some(Second { calls: again, end })
}

fn covered(calls: &[Call], from: u64, to: u64) -> u64 {
    let (mut covered, mut edge) = (0, from);
    for call in calls {
        let (start, end) = (call.start.max(edge), call.end.min(to));
        if end > start {
            covered += end - start;
            edge = end;
        }
    }
    covered
}

impl Second {
    pub(super) fn price(&self, others: &[Call], free: u64, [first_busy, first_span]: [u64; 2]) -> Option<Again> {
        let whole = self.end.checked_sub(free)?;
        Some(Again {
            whole: whole - covered(others, free, self.end),
            busy: covered(&self.calls, free, self.end),
            first_busy,
            first_span,
            first_end: free,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(start: u64, end: u64, origin: Origin) -> Call {
        Call { start, end, sent: None, origin }
    }

    #[test]
    fn the_second_image_is_counted_from_the_end_of_the_first_waits_included() {
        let mut calls = vec![
            call(105, 110, Origin::Again),
            call(130, 180, Origin::Again),
            call(170, 200, Origin::Again),
            call(200, 260, Origin::Title),
        ];
        let second = taken_out(&mut calls).unwrap();
        assert_eq!((calls.len(), second.end), (1, 200));
        let price = second.price(&calls, 100, [90, 95]);
        assert_eq!(price, Some(Again { whole: 100, busy: 75, first_busy: 90, first_span: 95, first_end: 100 }));
        assert_eq!(second.price(&calls, 201, [90, 95]), None);
    }

    #[test]
    fn what_another_image_takes_in_between_is_not_counted() {
        let mut calls = vec![call(90, 112, Origin::Texture), call(110, 120, Origin::Again), call(150, 160, Origin::Small), call(155, 200, Origin::Again)];
        let second = taken_out(&mut calls).unwrap();
        assert_eq!(second.price(&calls, 100, [1, 1]).map(|price| price.whole), Some(100 - 12 - 10));
        assert!(taken_out(&mut calls).is_none());
    }
}
