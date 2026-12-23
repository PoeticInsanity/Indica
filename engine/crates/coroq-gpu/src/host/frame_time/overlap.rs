// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

const FRAMES_KEPT: u64 = 16;

static LISTS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn sent(lists: usize) {
    LISTS.fetch_add(lists as u64, Ordering::Relaxed);
}

pub(super) fn take_lists() -> u64 {
    LISTS.swap(0, Ordering::Relaxed)
}

#[derive(Default)]
struct Frame {
    native: Vec<bool>,
    stamps: [Vec<u64>; 2],
}

#[derive(Default, Debug, PartialEq)]
struct Totals {
    frames: u64,
    rejected: u64,
    sends: [u64; 2],
    ticks: [u64; 2],
    overlap: u64,
}

#[derive(Default)]
pub(super) struct Meter {
    pending: BTreeMap<u64, Frame>,
    before: Option<(u64, [Vec<u64>; 2])>,
    latest: Option<u64>,
    totals: Totals,
}

fn beside(compute: &[u64], graphics: &[u64]) -> u64 {
    let mut graphics = graphics.chunks_exact(2).peekable();
    let mut both = 0;
    for c in compute.chunks_exact(2) {
        while let Some(g) = graphics.peek() {
            both += c[1].min(g[1]).saturating_sub(c[0].max(g[0]));
            if g[1] > c[1] {
                break;
            }
            graphics.next();
        }
    }
    both
}

impl Meter {
    pub(super) fn group(&mut self, frame: u64, native: bool) {
        self.latest = self.latest.max(Some(frame));
        self.pending.entry(frame).or_default().native.push(native);
    }

    pub(super) fn read(&mut self, frame: u64, queue: usize, stamps: &[u64]) {
        let near = self.latest.is_some_and(|latest| frame <= latest + 1);
        let row = if near { Some(self.pending.entry(frame).or_default()) } else { self.pending.get_mut(&frame) };
        if let Some(row) = row {
            row.stamps[queue].extend_from_slice(stamps);
        }
    }

    pub(super) fn finish(&mut self, frame: u64, measured: bool) {
        let row = self.pending.remove(&frame).unwrap_or_default();
        self.pending = self.pending.split_off(&frame.saturating_sub(FRAMES_KEPT));
        let whole = |s: &Vec<u64>| s.is_sorted() && s.len().is_multiple_of(2);
        if !measured || row.native.len() * 2 != row.stamps[COMPUTE].len() || !row.stamps.iter().all(whole) {
            self.totals.rejected += 1;
            return;
        }
        self.totals.frames += 1;
        for (c, native) in row.stamps[COMPUTE].chunks_exact(2).zip(row.native) {
            self.totals.sends[usize::from(native)] += 1;
            self.totals.ticks[usize::from(native)] += c[1] - c[0];
        }
        self.totals.overlap += beside(&row.stamps[COMPUTE], &row.stamps[GRAPHICS]);
        if let Some((at, before)) = &self.before
            && at + 1 == frame
        {
            self.totals.overlap += beside(&row.stamps[COMPUTE], &before[GRAPHICS]);
            self.totals.overlap += beside(&before[COMPUTE], &row.stamps[GRAPHICS]);
        }
        self.before = Some((frame, row.stamps));
    }

    pub(super) fn line(&mut self, frequency: u64, lists: u64) -> Option<String> {
        let t = std::mem::take(&mut self.totals);
        let frames = t.frames + t.rejected;
        if frames == 0 || (lists == 0 && t.sends == [0, 0]) {
            return None;
        }
        let measured = t.frames.max(1) as f64;
        let ms = |ticks: u64| ticks as f64 * 1000.0 / frequency as f64 / measured;
        Some(format!(
            "the title's asynchronous compute per frame: {:.1} lists in {:.1} sends, {:.2} ms on the card, {:.2} ms of \
             it while the graphics queue worked too; on a compute queue {:.1} of the sends and {:.2} ms, on a second \
             graphics queue the rest; {} frames measured, {} not",
            lists as f64 / frames as f64,
            (t.sends[0] + t.sends[1]) as f64 / measured,
            ms(t.ticks[0] + t.ticks[1]),
            ms(t.overlap),
            t.sends[1] as f64 / measured,
            ms(t.ticks[1]),
            t.frames,
            t.rejected,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(meter: &mut Meter, at: u64, sends: &[(bool, [u64; 2])], graphics: &[u64]) {
        for (native, _) in sends {
            meter.group(at, *native);
        }
        meter.read(at, GRAPHICS, graphics);
        meter.read(at, COMPUTE, &sends.iter().flat_map(|(_, s)| *s).collect::<Vec<_>>());
        meter.finish(at, true);
    }

    #[test]
    fn a_send_on_a_second_graphics_queue_counts_as_one_on_a_compute_queue() {
        let mut meter = Meter::default();
        frame(&mut meter, 4, &[(false, [100, 300]), (true, [400, 500])], &[0, 250, 450, 900]);
        assert_eq!(
            meter.totals,
            Totals { frames: 1, rejected: 0, sends: [1, 1], ticks: [200, 100], overlap: 150 + 50 }
        );
    }

    #[test]
    fn work_that_crosses_into_the_next_frame_counts_on_both_sides() {
        let mut meter = Meter::default();
        frame(&mut meter, 1, &[(true, [800, 1200])], &[0, 900]);
        frame(&mut meter, 2, &[(true, [1250, 1300])], &[1000, 1100, 1260, 1290]);
        assert_eq!(meter.totals.overlap, 100 + 100 + 30);
        frame(&mut meter, 4, &[(true, [1400, 1500])], &[1400, 1500]);
        assert_eq!(meter.totals.overlap, 230 + 100);
    }

    #[test]
    fn a_frame_without_a_send_still_lends_its_graphics_to_its_neighbours() {
        let mut meter = Meter::default();
        frame(&mut meter, 1, &[(true, [0, 10])], &[20, 30]);
        frame(&mut meter, 2, &[], &[40, 60]);
        frame(&mut meter, 3, &[(true, [50, 80])], &[90, 100]);
        assert_eq!((meter.totals.frames, meter.totals.overlap), (3, 10));
    }

    #[test]
    fn nothing_is_kept_nor_said_while_the_title_sends_none() {
        let mut meter = Meter::default();
        for at in 0..100 {
            meter.read(at, GRAPHICS, &[at * 10, at * 10 + 5]);
            assert!(meter.pending.is_empty());
            meter.finish(at, true);
        }
        assert_eq!(meter.totals.frames, 100);
        assert_eq!(meter.line(1_000_000, 0), None);
        assert_eq!(meter.line(1_000_000, 7), None);
    }

    #[test]
    fn a_frame_that_misses_a_time_is_set_aside_and_leaves_nothing_behind() {
        let mut meter = Meter::default();
        meter.group(1, true);
        meter.finish(1, true);
        meter.group(2, true);
        meter.read(2, COMPUTE, &[9, 3]);
        meter.finish(2, true);
        meter.group(3, true);
        meter.read(3, COMPUTE, &[3, 9]);
        meter.finish(3, false);
        assert_eq!(meter.totals, Totals { rejected: 3, ..Totals::default() });
        meter.group(4, true);
        meter.read(3, GRAPHICS, &[1, 2]);
        frame(&mut meter, 30, &[], &[]);
        assert!(meter.pending.is_empty());
    }

    #[test]
    fn the_line_gives_what_one_frame_has() {
        let mut meter = Meter::default();
        frame(&mut meter, 1, &[(true, [0, 3000]), (false, [3000, 4000])], &[1000, 2000]);
        frame(&mut meter, 2, &[], &[]);
        let line = meter.line(1_000_000, 14).unwrap();
        assert_eq!(
            line,
            "the title's asynchronous compute per frame: 7.0 lists in 1.0 sends, 2.00 ms on the card, 0.50 ms of it \
             while the graphics queue worked too; on a compute queue 0.5 of the sends and 1.50 ms, on a second graphics \
             queue the rest; 2 frames measured, 0 not"
        );
        assert_eq!(meter.line(1_000_000, 0), None);
    }

    #[test]
    fn lists_are_counted_from_several_threads() {
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| (0..1000).for_each(|_| sent(3)));
            }
        });
        assert!(take_lists() >= 24_000);
    }
}
