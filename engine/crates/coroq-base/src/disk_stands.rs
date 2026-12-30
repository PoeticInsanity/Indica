// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const SWITCH: &str = "COROQ_DISK_STANDS";
const SHORTEST_MS: u64 = 100;
const LONGEST_MS: u64 = 40_000;
const LATEST_S: u64 = 3_600;

static ASKED: OnceLock<Vec<Stand>> = OnceLock::new();
static BEGAN: OnceLock<Instant> = OnceLock::new();
static MISREAD: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Saves,
    Files,
    Reads,
    Store,
    Blobs,
    FirstDrawn,
    Settings,
    Notes,
    Log,
}

impl Place {
    const ALL: [(Self, &'static str); 9] = [
        (Self::Saves, "saves"),
        (Self::Files, "files"),
        (Self::Reads, "reads"),
        (Self::Store, "store"),
        (Self::Blobs, "blobs"),
        (Self::FirstDrawn, "first-drawn"),
        (Self::Settings, "settings"),
        (Self::Notes, "notes"),
        (Self::Log, "log"),
    ];

    fn name(self) -> &'static str {
        Self::ALL.iter().find(|(place, _)| *place == self).map_or("", |(_, name)| name)
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, its)| *its == name).map(|(place, _)| *place)
    }
}

struct Stand {
    place: Place,
    from: Duration,
    held: Duration,
    calls: AtomicU64,
    first: AtomicU64,
}

impl Stand {
    fn asked(one: &str) -> Option<Self> {
        let (place, when) = one.trim().split_once(':')?;
        let (ms, from) = when.split_once('@')?;
        let ms = ms.parse().ok().filter(|ms| (SHORTEST_MS..=LONGEST_MS).contains(ms))?;
        let from = from.parse().ok().filter(|s| *s <= LATEST_S)?;
        Some(Self {
            place: Place::named(place)?,
            from: Duration::from_secs(from),
            held: Duration::from_millis(ms),
            calls: AtomicU64::new(0),
            first: AtomicU64::new(0),
        })
    }

    fn left(&self, place: Place, since: Duration) -> Option<Duration> {
        if self.place != place || since < self.from {
            return None;
        }
        (self.from + self.held).checked_sub(since).filter(|left| !left.is_zero())
    }

    fn met(&self, since: Duration) {
        if self.calls.fetch_add(1, Relaxed) == 0 {
            self.first.store((since - self.from).as_millis() as u64, Relaxed);
        }
    }
}

fn all(value: &str) -> Option<Vec<Stand>> {
    let mut stands = value.split(',').map(Stand::asked).collect::<Option<Vec<_>>>()?;
    stands.sort_by_key(|stand| stand.from);
    stands.windows(2).all(|two| two[0].from + two[0].held <= two[1].from).then_some(stands)
}

fn asked() -> &'static [Stand] {
    ASKED.get_or_init(|| {
        let Some(value) = std::env::var(SWITCH).ok().filter(|v| !v.trim().is_empty() && v.trim() != "0") else {
            return Vec::new();
        };
        all(&value).unwrap_or_else(|| {
            MISREAD.store(true, Relaxed);
            Vec::new()
        })
    })
}

fn longest(stands: &[Stand], place: Place, since: Duration) -> Option<Duration> {
    stands.iter().find_map(|stand| stand.left(place, since).inspect(|_| stand.met(since)))
}

pub fn here(place: Place) {
    let stands = asked();
    if stands.is_empty() {
        return;
    }
    if let Some(left) = BEGAN.get().and_then(|began| longest(stands, place, began.elapsed())) {
        std::thread::sleep(left);
    }
}

pub fn begins() {
    let stands = asked();
    if MISREAD.swap(false, Relaxed) {
        tracing::warn!(
            "disk trial: {SWITCH} is not understood, nothing stands: <place>:<ms>@<seconds>, one after the other, \
             {SHORTEST_MS} to {LONGEST_MS} ms each"
        );
    }
    if stands.is_empty() || BEGAN.set(Instant::now()).is_err() {
        return;
    }
    let told = std::thread::Builder::new().name("coroq-disk-stands".into()).spawn(move || tell(stands));
    tracing::info!(
        stands = stands.len(),
        told = told.is_ok(),
        "disk trial: from now on the disk is made to stand, one place at a time, nothing written for it ({SWITCH})"
    );
}

fn tell(stands: &[Stand]) {
    let Some(began) = BEGAN.get() else { return };
    let until = |at: Duration| std::thread::sleep(at.saturating_sub(began.elapsed()));
    for stand in stands {
        until(stand.from);
        let (place, ms) = (stand.place.name(), stand.held.as_millis() as u64);
        tracing::info!(place, ms, "disk trial: it stands");
        until(stand.from + stand.held);
        let calls = stand.calls.load(Relaxed);
        tracing::info!(place, ms, calls, first_ms = stand.first.load(Relaxed), "disk trial: it goes again");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn a_list_is_understood_whole_or_not_at_all() {
        let told = |value| all(value).map(|l| l.iter().map(|s| (s.place, s.held, s.from)).collect::<Vec<_>>());
        let (files, log) = ((Place::Files, S(3), S(10)), (Place::Log, S(30), S(20)));
        assert_eq!(told("files:3000@10"), Some(vec![files]));
        assert_eq!(told(" log:30000@20, files:3000@10"), Some(vec![files, log]));
        for bad in ["", "files", "files:3000", "files@10", "file:3000@10", "files:99@10", "files:40001@10", "files:x@1"] {
            assert_eq!(told(bad), None, "{bad}");
        }
        assert_eq!(told("files:3000@10,log:1000@12"), None, "two at once would not say which one the image waits for");
        for (place, name) in Place::ALL {
            assert_eq!((place.name(), Place::named(name)), (name, Some(place)));
        }
    }

    #[test]
    fn only_its_place_stands_and_only_until_its_end() {
        let stands = all("saves:300@5,files:12000@10").unwrap();
        for (place, since, left) in [
            (Place::Files, S(9), None),
            (Place::Files, S(10), Some(S(12))),
            (Place::Files, S(21), Some(S(1))),
            (Place::Files, S(22), None),
            (Place::Reads, S(12), None),
            (Place::Saves, S(12), None),
            (Place::Saves, Duration::from_millis(5_100), Some(Duration::from_millis(200))),
        ] {
            assert_eq!(longest(&stands, place, since), left, "{place:?} {since:?}");
        }
        let met: Vec<_> = stands.iter().map(|s| (s.calls.load(Relaxed), s.first.load(Relaxed))).collect();
        assert_eq!(met, [(1, 100), (2, 0)]);
    }

    #[test]
    fn nothing_stands_unless_asked() {
        begins();
        let before = Instant::now();
        Place::ALL.iter().for_each(|(place, _)| here(*place));
        assert!(BEGAN.get().is_none() && before.elapsed() < S(1));
    }
}
