// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::submission::spread_counts::Spread;

const PLACE: u64 = 1 << 20;
const PLACES: usize = 192;
const PAST: usize = PLACES;
const OUTSIDE: usize = PLACES + 1;
const KINDS: usize = PLACES + 2;
const EVERY: Duration = Duration::from_secs(30);
const NAMED: usize = 8;

static COPIED: Spread<KINDS> = Spread::new();

fn place(offset: u64) -> usize {
    ((offset / PLACE) as usize).min(PLACES - 1)
}

pub(super) fn in_heap(offset: u64) {
    COPIED.add(place(offset), 1);
}

pub(super) fn read_past() {
    COPIED.add(PAST, 1);
}

pub(super) fn outside() {
    COPIED.add(OUTSIDE, 1);
}

struct Since {
    at: Instant,
    frames: f64,
    counts: [u64; KINDS],
}

pub(crate) fn second(frames: f64) {
    static SINCE: Mutex<Option<Since>> = Mutex::new(None);
    let mut since = SINCE.lock().unwrap_or_else(|e| e.into_inner());
    let since = since.get_or_insert_with(|| Since { at: Instant::now(), frames: 0.0, counts: [0; KINDS] });
    since.frames += frames;
    if since.at.elapsed() < EVERY || since.frames < 1.0 {
        return;
    }
    let now: [u64; KINDS] = std::array::from_fn(|k| COPIED.get(k));
    let copied = std::array::from_fn(|k| now[k].wrapping_sub(since.counts[k]));
    if let Some(line) = words(&copied, since.frames) {
        tracing::info!(target: "coroq_gpu::host", "{line}");
    }
    *since = Since { at: Instant::now(), frames: 0.0, counts: now };
}

fn words(copied: &[u64; KINDS], frames: f64) -> Option<String> {
    if copied.iter().all(|&n| n == 0) {
        return None;
    }
    let an_image = |n: u64| n as f64 / frames;
    let mut places: Vec<(usize, u64)> = copied[..PLACES].iter().copied().enumerate().filter(|&(_, n)| n > 0).collect();
    let in_heap = places.iter().map(|&(_, n)| n).sum();
    places.sort_by_key(|&(k, n)| (std::cmp::Reverse(n), k));
    let named: Vec<String> = places.iter().take(NAMED).map(|&(k, n)| format!("+{k} MB {:.0}", an_image(n))).collect();
    Some(format!(
        "constants copied for a shader, an image: {:.0} of the title's graphics heap for not lying on 256 bytes ({}), {:.0} \
         read past their size, {:.0} outside that heap (COROQ_CONSTANTS_ON_256)",
        an_image(in_heap),
        if named.is_empty() { "nowhere".to_owned() } else { named.join(", ") },
        an_image(copied[PAST]),
        an_image(copied[OUTSIDE]),
    ))
}

#[cfg(test)]
mod tests {
    use super::{KINDS, OUTSIDE, PAST, PLACE, PLACES, place, words};

    #[test]
    fn a_copy_is_counted_at_its_place_in_the_heap() {
        assert_eq!([0, PLACE - 1, PLACE, 31 * PLACE + 16].map(place), [0, 0, 1, 31]);
        assert_eq!(place(u64::MAX), PLACES - 1);
    }

    #[test]
    fn the_line_names_the_fullest_places_first() {
        let mut copied = [0; KINDS];
        assert_eq!(words(&copied, 60.0), None);
        copied[OUTSIDE] = 600;
        assert!(words(&copied, 60.0).unwrap().contains("bytes (nowhere), 0 read past their size, 10 outside that heap"));
        (copied[3], copied[31], copied[44], copied[PAST]) = (60, 6_000, 1_200, 120);
        let said = words(&copied, 60.0).unwrap();
        assert!(said.contains("an image: 121 of the title's graphics heap"), "{said}");
        assert!(said.contains("(+31 MB 100, +44 MB 20, +3 MB 1), 2 read past their size, 10 outside"), "{said}");
    }
}
