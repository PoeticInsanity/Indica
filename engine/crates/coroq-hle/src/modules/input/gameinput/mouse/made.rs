// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SWITCH: &str = "COROQ_TEST_MOUSE";
const LOOKED_EVERY: Duration = Duration::from_millis(250);
const MOVES_EVERY: Duration = Duration::from_millis(1);

static PATH: LazyLock<Option<PathBuf>> = LazyLock::new(|| std::env::var_os(SWITCH).filter(|path| !path.is_empty()).map(PathBuf::from));
static MOVES: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq)]
struct Travel(Vec<(f64, [f64; 2])>);

struct Hand {
    travel: Travel,
    since: Instant,
    given: [i64; 2],
}

impl Travel {
    fn read(text: &str) -> Option<Travel> {
        let row = |line: &str| {
            let mut numbers = line.split(',').map(|cell| cell.trim().parse::<f64>().ok().filter(|number| number.is_finite()));
            let mut next = || numbers.next().flatten();
            Some((next()?, [next()?, next()?]))
        };
        let rows: Vec<_> = text.lines().filter(|line| !line.trim().is_empty()).map(row).collect::<Option<_>>()?;
        (rows.len() > 1 && rows.is_sorted_by(|a, b| a.0 < b.0)).then_some(Travel(rows))
    }

    fn at(&self, ms: f64) -> [i64; 2] {
        let after = self.0.partition_point(|row| row.0 <= ms);
        let (from, to) = (self.0[after.saturating_sub(1)], self.0[after.min(self.0.len() - 1)]);
        let part = if to.0 > from.0 { (ms - from.0) / (to.0 - from.0) } else { 0.0 };
        [0, 1].map(|n| (from.1[n] + part * (to.1[n] - from.1[n])).floor() as i64)
    }
}

impl Hand {
    fn over(travel: Travel, since: Instant) -> Hand {
        let given = travel.at(0.0);
        Hand { travel, since, given }
    }

    fn moved(&mut self, now: Instant) -> (i32, i32) {
        let counts = self.travel.at(now.saturating_duration_since(self.since).as_secs_f64() * 1e3);
        let [x, y] = [0, 1].map(|n| i32::try_from(counts[n] - self.given[n]).unwrap_or(0));
        self.given = counts;
        (x, y)
    }
}

fn there(path: &Path) -> Option<Travel> {
    Travel::read(&std::fs::read_to_string(path).ok()?)
}

fn plays(path: &Path) -> ! {
    let travel = loop {
        if let Some(travel) = there(path) {
            break travel;
        }
        std::thread::sleep(LOOKED_EVERY);
    };
    tracing::info!(rows = travel.0.len(), "mouse: a made one turns the camera from now on ({SWITCH})");
    let mut hand = Hand::over(travel, Instant::now());
    MOVES.store(true, Ordering::Relaxed);
    loop {
        std::thread::sleep(MOVES_EVERY);
        let (dx, dy) = hand.moved(Instant::now());
        if (dx, dy) != (0, 0) {
            super::add_motion(dx, dy);
        }
    }
}

pub(super) fn asked() -> bool {
    PATH.is_some()
}

pub(super) fn moves() -> bool {
    MOVES.load(Ordering::Relaxed)
}

pub(super) fn begins() {
    let Some(path) = &*PATH else { return };
    if let Err(e) = std::thread::Builder::new().name("coroq-made-mouse".into()).spawn(|| plays(path)) {
        tracing::warn!("mouse: no thread for the made one ({e}, {SWITCH})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_travel_is_a_place_at_each_time_and_goes_evenly_between_two() {
        let travel = Travel::read("0,0,0\n10, 100, -40\n\n30,100,0\n").expect("three rows");
        let at = |ms: f64| travel.at(ms);
        assert_eq!([at(-5.0), at(0.0), at(5.0), at(10.0)], [[0, 0], [0, 0], [50, -20], [100, -40]]);
        assert_eq!([at(20.0), at(30.0), at(1e9)], [[100, -20], [100, 0], [100, 0]]);
        for wrong in ["", "0,0,0", "0,0,0\n0,1,1", "0,0,0\n10,1", "0,0,0\nten,1,1", "0,0,0\n10,1,nan"] {
            assert_eq!(Travel::read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_made_mouse_loses_no_count_however_often_it_moves() {
        let since = Instant::now();
        let mut hand = Hand::over(Travel::read("0,3,0\n1000,703,-350").expect("two rows"), since);
        let mut whole = (0, 0);
        for ms in [0, 1, 7, 8, 8, 21, 333, 334, 700, 1000, 1400] {
            let (x, y) = hand.moved(since + Duration::from_millis(ms));
            whole = (whole.0 + x, whole.1 + y);
        }
        assert_eq!(whole, (700, -350));
    }

    #[test]
    fn it_begins_once_its_file_is_there() {
        let path = std::env::temp_dir().join(format!("coroq-made-mouse-{}.csv", std::process::id()));
        assert_eq!(there(&path), None);
        std::fs::write(&path, "0,0,0\n100,100,0").expect("the file");
        assert_eq!(there(&path).map(|travel| travel.0.len()), Some(2));
        std::fs::remove_file(&path).expect("the file goes");
    }
}
