// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const ENDS_US: [u64; 4] = [5, 20, 100, 500];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Bucket {
    pub(super) stretches: u64,
    pub(super) ticks: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Work {
    buckets: [Bucket; ENDS_US.len() + 1],
}

impl Work {
    pub(super) const NONE: Work = Work { buckets: [Bucket { stretches: 0, ticks: 0 }; ENDS_US.len() + 1] };

    pub(super) fn list(&mut self, marks: impl Iterator<Item = (bool, u64)>, hz: u64) {
        let mut open = None;
        for (barriers, ticks) in marks {
            if barriers {
                self.close(open.take(), hz);
            } else {
                *open.get_or_insert(0) += ticks;
            }
        }
        self.close(open, hz);
    }

    fn close(&mut self, ticks: Option<u64>, hz: u64) {
        let Some(ticks) = ticks else { return };
        let us = (u128::from(ticks) * 1_000_000 / u128::from(hz.max(1))) as u64;
        let bucket = &mut self.buckets[ENDS_US.iter().position(|&end| us < end).unwrap_or(ENDS_US.len())];
        bucket.stretches += 1;
        bucket.ticks += ticks;
    }

    pub(super) fn all(&self) -> Bucket {
        self.buckets.iter().fold(Bucket::default(), |all, b| Bucket {
            stretches: all.stretches + b.stretches,
            ticks: all.ticks + b.ticks,
        })
    }

    pub(super) fn text(&self, ms: impl Fn(u64) -> f64, frames: f64) -> String {
        let parts: Vec<String> = self
            .buckets
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (stretches, ms) = (b.stretches as f64 / frames, ms(b.ticks) / frames);
                match (i, ENDS_US.get(i)) {
                    (0, Some(end)) => format!("under {end} us {ms:.3} ms in {stretches:.1}"),
                    (_, Some(end)) => format!("{} to {end} us {ms:.3} ms in {stretches:.1}", ENDS_US[i - 1]),
                    (_, None) => format!("{} us or more {ms:.3} ms in {stretches:.1}", ENDS_US[i - 1]),
                }
            })
            .collect();
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_is_cut_where_the_barriers_are() {
        let mut work = Work::default();
        work.list([(false, 3), (false, 1), (true, 9), (false, 30), (true, 2), (true, 2), (false, 700)].into_iter(), 1_000_000);
        work.list([(true, 5)].into_iter(), 1_000_000);
        let counted = work.buckets.map(|b| (b.stretches, b.ticks));
        assert_eq!(counted, [(1, 4), (0, 0), (1, 30), (0, 0), (1, 700)]);
        assert_eq!(work.all(), Bucket { stretches: 3, ticks: 734 });
        let text = work.text(|ticks| ticks as f64 / 1000.0, 1.0);
        assert!(text.starts_with("under 5 us 0.004 ms in 1.0, 5 to 20 us 0.000 ms in 0.0, 20 to 100 us 0.030 ms in 1.0"), "{text}");
        assert!(text.ends_with("500 us or more 0.700 ms in 1.0"), "{text}");
    }
}
