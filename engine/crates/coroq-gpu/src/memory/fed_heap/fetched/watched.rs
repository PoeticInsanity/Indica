// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::marks::{LINE, cleared};
use super::{EVENTS, Event, lock};
use crate::host::CopiesSent;

const WORD: usize = size_of::<u64>();
const WORDS: usize = LINE / WORD;
const SAID_APART: u64 = 4;
const LASTING: usize = 8 << 20;
const KINDS: usize = EVENTS + 1;

const TAKEN: usize = 0;
const UNDER_WAY: usize = 1;
const ENDING: usize = 2;

static CHANGED: [[AtomicU64; KINDS]; 3] = [const { [const { AtomicU64::new(0) }; KINDS] }; 3];
static NEXT_IMAGE: AtomicU64 = AtomicU64::new(0);
static FLIGHTS: AtomicU64 = AtomicU64::new(0);
static LOOKS: AtomicU64 = AtomicU64::new(0);
static LASTED: AtomicU64 = AtomicU64::new(0);
static LONGEST: AtomicU64 = AtomicU64::new(0);

const _: () = assert!(LINE == u64::BITS as usize && WORD == u8::BITS as usize);

pub(super) struct Watched {
    shown: Box<[AtomicU64]>,
    bytes: Box<[AtomicU64]>,
    kinds: Box<[AtomicU8]>,
    being_made: Mutex<Vec<(usize, usize)>>,
    follower: Option<Sender<(Flight, CopiesSent)>>,
}

struct Line {
    held: [u64; WORDS],
    bytes: u64,
    at: u32,
    kind: u8,
    read: bool,
}

pub(super) struct Flight {
    number: u64,
    lines: Vec<Line>,
    taken: Instant,
}

#[derive(Debug, PartialEq, Eq)]
struct Found {
    at: usize,
    bytes: u32,
    kind: usize,
    read: bool,
}

pub(super) fn of(title: usize, len: usize) -> Option<Watched> {
    if !std::env::var("COROQ_HEAP_FETCHED_WATCH").is_ok_and(|asked| asked.trim() == "1") {
        return None;
    }
    Some(Watched { follower: follower(title), ..Watched::new(len) })
}

fn bytes_of(line: usize, (from, to): (usize, usize)) -> u64 {
    let (first, end) = (from.max(line * LINE) % LINE, (to - line * LINE).min(LINE));
    (u64::MAX >> (LINE - (end - first))) << first
}

fn other_bytes(held: u64, now: u64) -> u64 {
    let other = (held ^ now).to_le_bytes();
    other.iter().enumerate().fold(0, |bits, (byte, other)| bits | u64::from(*other != 0) << byte)
}

fn words_with(bytes: u64) -> impl Iterator<Item = (usize, u64)> {
    (0..WORDS).map(move |k| (k, bytes >> (k * WORD) & 0xff)).filter(|(_, bytes)| *bytes != 0)
}

fn word_of(title: usize, line: usize, k: usize) -> u64 {
    unsafe { ((title + line * LINE + k * WORD) as *const u64).read_volatile() }
}

impl Watched {
    fn new(len: usize) -> Watched {
        let lines = len.div_ceil(LINE);
        Watched {
            shown: cleared(lines * WORDS),
            bytes: cleared(lines),
            kinds: (0..lines).map(|_| AtomicU8::new(0)).collect(),
            being_made: Mutex::new(Vec::new()),
            follower: None,
        }
    }

    pub(super) fn announced(&self, title: usize, range: (usize, usize), event: Event) {
        let kind = if range.1 - range.0 < LASTING { event as usize } else { EVENTS };
        for line in range.0 / LINE..range.1.div_ceil(LINE) {
            let bytes = bytes_of(line, range);
            for (k, bytes) in words_with(bytes) {
                let of_them =
                    (0..WORD).filter(|byte| bytes >> byte & 1 != 0).fold(0, |bits, byte| bits | 0xff << (8 * byte));
                let shown = &self.shown[line * WORDS + k];
                shown.fetch_xor((shown.load(Relaxed) ^ word_of(title, line, k)) & of_them, Relaxed);
            }
            self.kinds[line].store(kind as u8, Relaxed);
            self.bytes[line].fetch_or(bytes, Relaxed);
        }
    }

    pub(super) fn being_made(&self, pieces: impl Iterator<Item = (usize, usize)>) {
        let mut being_made = lock(&self.being_made);
        being_made.clear();
        being_made.extend(pieces);
    }

    pub(super) fn taken(&self, title: usize, ranges: &[(usize, usize)], number: u64) -> Flight {
        let being_made = lock(&self.being_made).clone();
        let mut lines = Vec::new();
        for line in ranges.iter().flat_map(|&(from, to)| from / LINE..to.div_ceil(LINE)) {
            let bytes = self.bytes[line].swap(0, Relaxed);
            if bytes != 0 {
                lines.push(Line {
                    held: std::array::from_fn(|k| self.shown[line * WORDS + k].load(Relaxed)),
                    bytes,
                    at: line as u32,
                    kind: self.kinds[line].load(Relaxed),
                    read: !being_made.iter().any(|&(from, to)| from <= line * LINE && line * LINE < to),
                });
            }
        }
        let mut flight = Flight { number, lines, taken: Instant::now() };
        count(TAKEN, &flight.changed(title));
        flight
    }

    pub(super) fn follow(&self, flight: Flight, sent: CopiesSent) {
        if let Some(follower) = &self.follower {
            let _ = follower.send((flight, sent));
        }
    }
}

fn count(when: usize, found: &[Found]) {
    for Found { bytes, kind, read, .. } in found {
        let count = if *read { &CHANGED[when][*kind] } else { &NEXT_IMAGE };
        count.fetch_add(u64::from(*bytes), Relaxed);
    }
}

impl Flight {
    fn changed(&mut self, title: usize) -> Vec<Found> {
        let mut found = Vec::new();
        for Line { held, bytes, at, kind, read } in &mut self.lines {
            let mut other = 0;
            for (k, _) in words_with(*bytes) {
                let now = word_of(title, *at as usize, k);
                if now != held[k] {
                    other |= other_bytes(held[k], now) << (k * WORD);
                    held[k] = now;
                }
            }
            other &= *bytes;
            if other != 0 {
                let at = *at as usize * LINE + other.trailing_zeros() as usize;
                found.push(Found { at, bytes: other.count_ones(), kind: *kind as usize, read: *read });
            }
        }
        found
    }

    fn look(&mut self, title: usize, over: impl FnOnce() -> bool) -> bool {
        let found = self.changed(title);
        let over = over();
        let lasted = self.taken.elapsed().as_micros() as u64;
        count(if over { ENDING } else { UNDER_WAY }, &found);
        LOOKS.fetch_add(1, Relaxed);
        if over {
            FLIGHTS.fetch_add(1, Relaxed);
            LASTED.fetch_add(lasted, Relaxed);
            LONGEST.fetch_max(lasted, Relaxed);
            return true;
        }
        for Found { at, bytes, kind, .. } in found.iter().filter(|found| found.read && may_say(found.kind)) {
            tracing::warn!(
                "the title's graphics heap: {} at {at:#x}, {bytes} bytes changed {lasted} us after submission {} took them, \
                 before the card had copied them (COROQ_HEAP_FETCHED_WATCH; one of each kind said every {SAID_APART} seconds)",
                named(*kind),
                self.number
            );
        }
        false
    }
}

fn may_say(kind: usize) -> bool {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    static SAID: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
    let now = 1 + BEGAN.get_or_init(Instant::now).elapsed().as_secs() / SAID_APART;
    SAID[kind].fetch_max(now, Relaxed) < now
}

fn named(kind: usize) -> String {
    use Event::*;
    let events = [
        WriteBack,
        Flip,
        TransientRelease,
        TransientKick,
        TransientRetired,
        Material,
        RecordPool,
        InstanceLists,
        Layer,
    ];
    events.get(kind).map_or("the lasting data".into(), |event| format!("{event:?}"))
}

fn follower(title: usize) -> Option<Sender<(Flight, CopiesSent)>> {
    let (line, flights) = channel();
    let made = std::thread::Builder::new().name("coroq-heap-watch".into()).spawn(move || follow(title, &flights));
    made.inspect_err(|error| tracing::warn!(%error, "the title's graphics heap: no thread to follow the card's copies"))
        .ok()
        .map(|_| line)
}

fn follow(title: usize, line: &Receiver<(Flight, CopiesSent)>) {
    let mut under_way = Vec::new();
    loop {
        if under_way.is_empty() {
            let Ok(next) = line.recv() else { return };
            under_way.push(next);
        }
        under_way.extend(line.try_iter());
        under_way.retain_mut(|(flight, sent): &mut (Flight, CopiesSent)| {
            !flight.look(title, || crate::host::host().is_none_or(|host| host.copies_over(*sent)))
        });
    }
}

pub(super) fn told() -> [[u64; KINDS]; 3] {
    CHANGED.each_ref().map(|kinds| kinds.each_ref().map(|bytes| bytes.swap(0, Relaxed)))
}

pub(super) fn line(frames: f64) {
    let [taken, under_way, ending] =
        told().map(|kinds| kinds.map(|bytes| format!("{:.2}", bytes as f64 / frames)).join(" "));
    let [flights, looks, lasted, longest, next] =
        [&FLIGHTS, &LOOKS, &LASTED, &LONGEST, &NEXT_IMAGE].map(|count| count.swap(0, Relaxed) as f64);
    tracing::info!(
        "the title's graphics heap: bytes the title changed after the submission that reads them took them and before the \
         card had copied them (COROQ_HEAP_FETCHED_WATCH) per frame, by event from the write-backs to the writes of ours, \
         then the lasting data announced whole: {under_way}; as the copy ended: {ending}; already other than announced when \
         they were taken: {taken}; of the image the title was still making, which no submission reads yet: {:.0}; {:.1} \
         submissions looked at {:.0} times each, for {:.2} ms, {:.2} at the most",
        next / frames,
        flights / frames,
        looks / flights.max(1.0),
        lasted / flights.max(1.0) / 1e3,
        longest / 1e3
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAST: usize = KINDS - 1;

    fn found(at: usize, bytes: u32, kind: usize) -> Found {
        Found { at, bytes, kind, read: true }
    }

    #[test]
    fn a_change_is_told_apart_before_and_after_the_copy_ends() {
        let title: Vec<AtomicU64> = (0..64).map(AtomicU64::new).collect();
        let at = title.as_ptr() as usize;
        let watched = Watched::new(512);
        watched.announced(at, (60, 130), Event::WriteBack);
        watched.announced(at, (256, 320), Event::Layer);
        title[33].store(!33, Relaxed);
        let mut flight = watched.taken(at, &[(0, 192), (256, 448)], 7);
        assert_eq!(flight.lines.iter().map(|line| line.at).collect::<Vec<_>>(), [0, 1, 2, 4], "what was announced");
        assert_eq!(flight.lines[0].bytes, 0xf << 60);
        assert_eq!(flight.lines[2].bytes, 0b11);
        assert_eq!(flight.changed(at), [], "what was other at the submission is told once");
        title[7].store(7 | 0xff << 24, Relaxed);
        title[17].store(!17, Relaxed);
        assert_eq!(flight.changed(at), [], "beside the bytes that were announced");
        title[7].store(7 | 0xffff << 24, Relaxed);
        title[8].store(!8, Relaxed);
        assert_eq!(flight.changed(at), [found(60, 1, 0), found(64, 8, 0)]);
        title[39].store(39 | 1 << 63, Relaxed);
        assert_eq!(flight.changed(at), [found(319, 1, Event::Layer as usize)]);
        assert!(!flight.look(at, || false));
        assert!(flight.look(at, || true));
        assert!(watched.taken(at, &[(0, 512)], 8).lines.is_empty(), "taken once");
    }

    #[test]
    fn what_the_title_is_still_making_for_the_next_image_is_told_apart() {
        let title: Vec<AtomicU64> = (0..64).map(AtomicU64::new).collect();
        let at = title.as_ptr() as usize;
        let watched = Watched::new(512);
        let announced_and_taken = || {
            watched.announced(at, (0, 512), Event::WriteBack);
            watched.taken(at, &[(0, 512)], 1)
        };
        watched.being_made([(128, 256), (320, 384)].into_iter());
        let mut flight = announced_and_taken();
        let read = flight.lines.iter().filter(|line| line.read).map(|line| line.at).collect::<Vec<_>>();
        assert_eq!(read, [0, 1, 4, 6, 7]);
        title[16].store(0, Relaxed);
        assert_eq!(flight.changed(at), [Found { read: false, ..found(128, 1, 0) }]);
        watched.being_made([(0, 128)].into_iter());
        assert_eq!(
            announced_and_taken().lines.iter().filter(|line| !line.read).count(),
            2,
            "the other of the two places"
        );
    }

    #[test]
    fn the_bytes_of_a_line_are_those_of_the_range() {
        assert_eq!(bytes_of(0, (0, 64)), u64::MAX);
        assert_eq!(bytes_of(1, (65, 67)), 0b110);
        assert_eq!(bytes_of(1, (3, 65)), 1);
        assert_eq!(bytes_of(2, (3, 1000)), u64::MAX);
        assert_eq!(bytes_of(0, (63, 200)), 1 << 63);
        assert_eq!(other_bytes(0x11_2233, 0x11_0033), 0b10);
        assert_eq!(other_bytes(0, u64::MAX), 0xff);
        assert_eq!(words_with(0x80ff_0000_0001).collect::<Vec<_>>(), [(0, 1), (4, 0xff), (5, 0x80)]);
        assert_eq!(named(LAST), "the lasting data");
        assert_eq!(named(Event::Layer as usize), "Layer");
    }
}
