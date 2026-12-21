// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::bind_trim::TrimPressure;

pub(in crate::host) const GRACE: u64 = 90;

pub(in crate::host) fn most_under(cap: u64, pressure: TrimPressure) -> u64 {
    match pressure {
        TrimPressure::Calm => cap,
        TrimPressure::Target => cap / 4,
        TrimPressure::OverBudget => 0,
    }
}

struct Parked<T> {
    buffer: T,
    size: u64,
    frame: u64,
    card: bool,
}

pub(in crate::host) struct Surplus<T> {
    parked: Vec<Parked<T>>,
    pub(in crate::host) bytes: u64,
    pub(in crate::host) card_bytes: u64,
    most: u64,
    card_most: u64,
    last: u64,
}

impl<T> Surplus<T> {
    pub(in crate::host) const fn new(most: u64, card_most: u64) -> Self {
        Surplus { parked: Vec::new(), bytes: 0, card_bytes: 0, most, card_most, last: 0 }
    }

    pub(in crate::host) fn bound(&mut self, most: u64, card_most: u64) {
        (self.most, self.card_most) = (most, card_most);
    }

    pub(in crate::host) fn park(
        &mut self,
        turned_away: &mut Vec<(T, u64)>,
        frame: u64,
        fits: impl Fn(u64) -> bool,
        card: impl Fn(&T) -> bool,
    ) {
        let frame = frame.max(self.last);
        self.last = frame;
        let (bytes, card_bytes, most, card_most) = (&mut self.bytes, &mut self.card_bytes, self.most, self.card_most);
        let kept = turned_away.extract_if(.., |(buffer, size)| {
            let (size, card) = (*size, card(buffer));
            if !fits(size)
                || size > most.saturating_sub(*bytes)
                || (card && size > card_most.saturating_sub(*card_bytes))
            {
                return false;
            }
            *bytes += size;
            if card {
                *card_bytes += size;
            }
            true
        });
        for (buffer, size) in kept {
            let card = card(&buffer);
            self.parked.push(Parked { buffer, size, frame, card });
        }
    }

    pub(in crate::host) fn take(&mut self, size: u64) -> Option<T> {
        let at = self.parked.iter().rposition(|p| p.size == size)?;
        let taken = self.parked.remove(at);
        self.bytes -= size;
        if taken.card {
            self.card_bytes -= size;
        }
        Some(taken.buffer)
    }

    pub(in crate::host) fn sweep(&mut self, frame: u64, grace: u64) -> Vec<(T, u64)> {
        let mut leave = self.parked.partition_point(|p| frame.saturating_sub(p.frame) >= grace);
        let (mut stays, mut card_stays) = (self.bytes, self.card_bytes);
        for p in &self.parked[..leave] {
            stays -= p.size;
            if p.card {
                card_stays -= p.size;
            }
        }
        while (stays > self.most || card_stays > self.card_most) && leave < self.parked.len() {
            let p = &self.parked[leave];
            stays -= p.size;
            if p.card {
                card_stays -= p.size;
            }
            leave += 1;
        }
        if leave == 0 {
            return Vec::new();
        }
        (self.bytes, self.card_bytes) = (stays, card_stays);
        self.parked.drain(..leave).map(|p| (p.buffer, p.size)).collect()
    }

    #[cfg(test)]
    pub(in crate::host) fn frames(&self) -> Vec<u64> {
        self.parked.iter().map(|p| p.frame).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_returner_with_an_older_frame_cannot_break_the_age_order() {
        let mut surplus = Surplus::new(u64::MAX, u64::MAX);
        surplus.park(&mut vec![(1, 8)], 100, |_| true, |_| false);
        surplus.park(&mut vec![(2, 8)], 40, |_| true, |_| true);
        surplus.park(&mut vec![(3, 8)], 101, |_| true, |_| false);
        assert_eq!(surplus.frames(), [100, 100, 101]);
        assert_eq!((surplus.bytes, surplus.card_bytes), (24, 8));
        assert!(surplus.sweep(40, GRACE).is_empty());
        assert!(surplus.sweep(100 + GRACE - 1, GRACE).is_empty());
        assert_eq!(surplus.sweep(100 + GRACE, GRACE), [(1, 8), (2, 8)]);
        assert_eq!((surplus.bytes, surplus.card_bytes), (8, 0));
        assert_eq!(surplus.sweep(101 + GRACE, GRACE), [(3, 8)]);
        assert_eq!((surplus.bytes, surplus.card_bytes), (0, 0));
    }

    #[test]
    fn pressure_bounds_what_a_pool_may_park() {
        let cap = 32 << 20;
        assert_eq!(most_under(cap, TrimPressure::Calm), cap);
        assert_eq!(most_under(cap, TrimPressure::Target), cap / 4);
        assert_eq!(most_under(cap, TrimPressure::OverBudget), 0);
    }

    #[test]
    fn card_buffers_stop_at_their_own_bound_and_leave_oldest_first() {
        let mut surplus = Surplus::new(100, 16);
        let mut returned = vec![(0, 8), (1, 8), (2, 8), (3, 8), (4, 8)];
        surplus.park(&mut returned, 5, |_| true, |b| b % 2 == 0);
        assert_eq!(returned, [(4, 8)]);
        assert_eq!((surplus.bytes, surplus.card_bytes), (32, 16));
        assert_eq!(surplus.take(8), Some(3));
        surplus.bound(100, 8);
        assert_eq!(surplus.sweep(6, GRACE), [(0, 8)]);
        assert_eq!((surplus.bytes, surplus.card_bytes), (16, 8));
        assert_eq!(surplus.take(4), None);
        surplus.bound(0, 0);
        assert_eq!(surplus.sweep(7, GRACE), [(1, 8), (2, 8)]);
        assert_eq!((surplus.bytes, surplus.card_bytes), (0, 0));
    }

    #[test]
    fn a_size_the_pool_does_not_hand_out_is_never_parked() {
        let mut surplus = Surplus::new(u64::MAX, u64::MAX);
        let mut returned = vec![(1, 8), (2, 4096)];
        surplus.park(&mut returned, 0, |size| size == 8, |_| true);
        assert_eq!(returned, [(2, 4096)]);
        assert_eq!(surplus.bytes, 8);
    }
}
