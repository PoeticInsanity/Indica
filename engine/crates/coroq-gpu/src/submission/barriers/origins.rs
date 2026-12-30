// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::panic::Location;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

const SWITCH: &str = "COROQ_WAITS_BY_ORIGIN";
const LINE_EVERY: u64 = 5;
const MOST_SAID: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Taken {
    Refused,
    Merged,
    Alone,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Joins {
    Yes,
    First,
    WrittenInPlace,
    BarrierBetween,
    WorkBetween,
}

const JOINS: [(Joins, &str); 5] = [
    (Joins::Yes, "joined the one before"),
    (Joins::First, "first of a row or of a packet"),
    (Joins::WrittenInPlace, "in a list written in place"),
    (Joins::BarrierBetween, "with a barrier between"),
    (Joins::WorkBetween, "with other work between"),
];

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Calls {
    alone: u64,
    merged: u64,
    in_place: u64,
}

type Site = (&'static str, u32);
static SITES: Mutex<Option<HashMap<Site, Calls>>> = Mutex::new(None);
static WRITTEN: Mutex<Option<HashMap<Site, u64>>> = Mutex::new(None);
static ROWS: [AtomicU64; JOINS.len()] = [const { AtomicU64::new(0) }; JOINS.len()];

#[inline]
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(std::env::var(SWITCH).ok().as_deref().map(str::trim), Some("1" | "on" | "true"));
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "waits by origin: each barrier call that makes the card wait is counted by the place that asks for it ({SWITCH}=1)"
            );
        }
        on
    })
}

#[cold]
pub(crate) fn note(site: &'static Location<'static>, taken: Taken) {
    let mut sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
    let calls = sites.get_or_insert_with(HashMap::new).entry((site.file(), site.line())).or_default();
    match taken {
        Taken::Alone => calls.alone += 1,
        Taken::Merged => calls.merged += 1,
        Taken::Refused => calls.in_place += 1,
    }
}

#[cold]
pub(crate) fn written(site: &'static Location<'static>) {
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    *written.get_or_insert_with(HashMap::new).entry((site.file(), site.line())).or_default() += 1;
}

#[cold]
pub(crate) fn note_row(joins: Joins) {
    let at = JOINS.iter().position(|(known, _)| *known == joins).expect("every answer has its place");
    ROWS[at].fetch_add(1, Relaxed);
}

fn most_first<T>(sites: HashMap<Site, T>, calls: impl Fn(&T) -> u64, each: impl Fn(&T) -> String) -> String {
    let mut sorted: Vec<_> = sites.into_iter().collect();
    sorted.sort_by_key(|(site, n)| (std::cmp::Reverse(calls(n)), *site));
    let said = |((file, line), n): &(Site, T)| {
        let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
        format!("{file}:{line} {}", each(n))
    };
    sorted.iter().take(MOST_SAID).map(said).collect::<Vec<_>>().join(", ")
}

fn asked_said(sites: HashMap<Site, Calls>, frames: f64) -> String {
    let each = |n: &Calls| {
        let [alone, merged, in_place] = [n.alone, n.merged, n.in_place].map(|n| n as f64 / frames);
        format!("{alone:.1} + {merged:.1} + {in_place:.1}")
    };
    most_first(sites, |n| n.alone + n.merged + n.in_place, each)
}

fn written_said(sites: HashMap<Site, u64>, frames: f64) -> String {
    let all = sites.values().sum::<u64>() as f64 / frames;
    format!("{all:.1}: {}", most_first(sites, |n| *n, |n| format!("{:.1}", *n as f64 / frames)))
}

fn rows_said(rows: [u64; JOINS.len()], frames: f64) -> String {
    let each = |(n, (_, what)): (u64, &(Joins, &str))| format!("{:.1} {what}", n as f64 / frames);
    rows.into_iter().zip(&JOINS).map(each).collect::<Vec<_>>().join(", ")
}

pub(crate) fn second(frames: f64) {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !on() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if (CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        line(FRAMES.swap(0, Relaxed));
    }
}

pub(crate) fn line(frames: u64) {
    if !on() || frames == 0 {
        return;
    }
    let sites = SITES.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    let written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    let rows = ROWS.each_ref().map(|n| n.swap(0, Relaxed));
    tracing::info!(
        target: "coroq_gpu::host",
        "waits by origin, an image, over {frames} images (in a packet on their own + joined to the wait before + in a list \
         written in place): {}; written in the lists in all, by the place that writes them: {}; distant window culls: {} ({SWITCH})",
        asked_said(sites, frames as f64),
        written_said(written, frames as f64),
        rows_said(rows, frames as f64),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_the_places_that_ask_the_most_first() {
        let calls = |alone, merged, in_place| Calls { alone, merged, in_place };
        let sites = HashMap::from([
            (("src/submission/list.rs", 7), calls(2, 0, 0)),
            (("src\\submission\\draw.rs", 9), calls(4, 2, 1)),
        ]);
        assert_eq!(asked_said(sites, 2.0), "draw.rs:9 2.0 + 1.0 + 0.5, list.rs:7 1.0 + 0.0 + 0.0");
    }

    #[test]
    fn the_waits_written_are_added_up_and_said_by_the_place_that_writes_them() {
        let sites = HashMap::from([(("src/a.rs", 1), 3), (("src/b.rs", 2), 9)]);
        assert_eq!(written_said(sites, 3.0), "4.0: b.rs:2 3.0, a.rs:1 1.0");
    }

    #[test]
    fn a_row_of_culls_is_said_with_what_kept_each_apart() {
        assert_eq!(
            rows_said([4, 2, 0, 0, 1], 1.0),
            "4.0 joined the one before, 2.0 first of a row or of a packet, 0.0 in a list written in place, 0.0 with a barrier between, \
             1.0 with other work between"
        );
    }
}
