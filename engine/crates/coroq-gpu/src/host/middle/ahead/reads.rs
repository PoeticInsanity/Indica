// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use super::held::{self, Written};
use super::{Read, Seen, lock};
use crate::diag::shown_snaps;
use crate::host::FastMap;
use crate::host::middle::pace;
use crate::memory::fed_heap::{self, frame_pages, image_heaps};
use crate::presentation::between::noted::{self, Named, OF_A_LOT};
use crate::presentation::between::Table;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_READS_HELD";
const WORD: usize = 4;
const MOST_SAID: u64 = 12;
const MOST_PROGRAMS: usize = 4;
const MOST_LENGTHS: usize = 5;

type Looks = Arc<Mutex<Looked>>;

const IMAGES: usize = 0;
const PLACES: usize = 1;
const BYTES: usize = 2;
const SENT: usize = 3;
const BY_US: usize = 4;
const BEGUN: usize = 5;
const HOLED: usize = 6;
const COUNTED: usize = 7;

static SUMS: [AtomicU64; COUNTED] = [const { AtomicU64::new(0) }; COUNTED];
static ONE_BEFORE: AtomicU64 = AtomicU64::new(0);
static WAITS: Mutex<Vec<(u64, Looks)>> = Mutex::new(Vec::new());
static KINDS: Mutex<BTreeMap<Kind, u64>> = Mutex::new(BTreeMap::new());
static UNSENT: Mutex<BTreeMap<(usize, String), (u64, u64)>> = Mutex::new(BTreeMap::new());
static SAID: Mutex<BTreeMap<Kind, u64>> = Mutex::new(BTreeMap::new());
#[cfg(test)]
pub(crate) static ONCE_MADE_FOR_TEST: OnceLock<fn()> = OnceLock::new();

thread_local! {
    static NOTED_IN: RefCell<Option<Looks>> = const { RefCell::new(None) };
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).is_ok_and(|value| value.trim() == "1");
        if on {
            noted::begins();
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: all it reads of the title's is read again as it goes and once the card has drawn \
                 it, and what the title wrote there meanwhile is told. The tables that tell where all this lies are read as \
                 a list is closed and again as it is sent, which is counted apart, and not after. What the title writes \
                 where one of the engine's own lists writes after it is not told ({SWITCH}=1, for trials, slow)"
            );
        }
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum When {
    BeforeItWasRead,
    TwiceRead,
    BeforeItWent,
    WhileItWasDrawn,
}

impl When {
    fn said(self) -> &'static str {
        match self {
            When::BeforeItWasRead => "after its list was sent, before it was read",
            When::TwiceRead => "between two reads for the same image",
            When::BeforeItWent => "after it was read, before the image in the middle went",
            When::WhileItWasDrawn => "while the card drew the image in the middle",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reaches {
    Both,
    OnlyWhatIsWorkedOut,
    OnlyTheCard,
    Nothing,
}

impl Reaches {
    fn of(when: When, is_known: bool, on_the_card: bool) -> Reaches {
        let may_be_read = when != When::WhileItWasDrawn && !is_known;
        match (may_be_read, on_the_card) {
            (true, true) => Reaches::Both,
            (true, false) => Reaches::OnlyWhatIsWorkedOut,
            (false, true) => Reaches::OnlyTheCard,
            (false, false) => Reaches::Nothing,
        }
    }

    fn said(self) -> &'static str {
        match self {
            Reaches::Both => "it may be in what was worked out, and on the card",
            Reaches::OnlyWhatIsWorkedOut => "it may be in what was worked out, not on the card",
            Reaches::OnlyTheCard => "on the card before the image was drawn",
            Reaches::Nothing => "neither in what was worked out nor on the card",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Kind {
    when: When,
    reaches: Reaches,
    number: u32,
    what: &'static str,
    zone: String,
}

#[derive(Clone, Copy, Debug)]
struct Place {
    at: u64,
    len: usize,
    from: usize,
    since: Instant,
    as_sent: bool,
}

#[derive(Default)]
struct Room {
    places: Vec<Place>,
    known: FastMap<(u64, usize), usize>,
    bytes: Vec<u8>,
}

impl Room {
    fn takes(&mut self, at: u64, bytes: &[u8]) -> Option<Place> {
        let known = *self.known.entry((at, bytes.len())).or_insert(self.places.len());
        if known < self.places.len() {
            return Some(self.places[known]);
        }
        self.places.push(Place { at, len: bytes.len(), from: self.bytes.len(), since: Instant::now(), as_sent: false });
        self.bytes.extend_from_slice(bytes);
        None
    }

    fn of(&self, place: &Place) -> &[u8] {
        &self.bytes[place.from..][..place.len]
    }

    fn sorted(&self) -> Vec<Place> {
        let mut places = self.places.clone();
        places.sort_unstable_by_key(|place| (place.at, place.len));
        places
    }
}

#[derive(Default)]
pub(super) struct Looked {
    first: Option<u64>,
    read: Room,
    sent: Room,
    names: Vec<Named>,
    tables: Vec<Table>,
    programs: Vec<(u64, u64)>,
    known_already: Vec<Range<u64>>,
    found: Vec<Found>,
}

#[derive(Clone, Debug, PartialEq)]
struct Found {
    at: u64,
    len: usize,
    first: usize,
    words: usize,
    was: [u8; WORD],
    now: [u8; WORD],
    when: When,
    was_read_whole: bool,
    after_us: u64,
}

pub(super) fn begun() -> Option<Looks> {
    on().then(Looks::default)
}

pub(super) struct Noting(Option<Looks>);

impl Drop for Noting {
    fn drop(&mut self) {
        if on() {
            notes_now(self.0.take());
        }
    }
}

pub(super) fn noting(into: Option<&Looks>) -> Noting {
    Noting(if on() { notes_now(into.cloned()) } else { None })
}

fn notes_now(into: Option<Looks>) -> Option<Looks> {
    let (known, before) = (noted::taken(), NOTED_IN.replace(into));
    before.iter().for_each(|before| lock(before).known_already.extend_from_slice(&known));
    before
}

pub(super) fn apart<T>(of: impl FnOnce() -> T) -> T {
    let _noting = noting(None);
    of()
}

pub(super) fn read(at: u64, bytes: &[u8]) {
    NOTED_IN.with_borrow(|into| {
        if let Some(into) = into {
            lock(into).takes(at, bytes);
        }
    });
}

fn otherwise(was: &[u8], now: &[u8], by_us: impl Fn(usize, &[u8]) -> bool) -> (Vec<usize>, usize) {
    let words = was.chunks(WORD).zip(now.chunks(WORD)).enumerate();
    let differ = words.filter(|(_, (was, now))| was != now).map(|(n, (_, now))| (n * WORD, by_us(n * WORD, now)));
    let (ours, theirs): (Vec<_>, Vec<_>) = differ.partition(|(_, ours)| *ours);
    (theirs.into_iter().map(|(at, _)| at).collect(), ours.len())
}

fn word(of: &[u8], at: usize) -> [u8; WORD] {
    std::array::from_fn(|n| of.get(at + n).copied().unwrap_or(0))
}

impl Looked {
    fn takes(&mut self, at: u64, bytes: &[u8]) {
        let known = self.read.takes(at, bytes);
        let Some(place) = known.filter(|place| self.read.of(place) != bytes) else { return };
        let was = self.read.of(&place).to_vec();
        self.differs(&place, &was, bytes, When::TwiceRead);
    }

    fn differs(&mut self, place: &Place, was: &[u8], now: &[u8], when: When) {
        let (theirs, ours) = held::among_written(self.first.unwrap_or(0), |lists: &[&Written]| {
            let wrote = |list: &&Written, from: usize, word: &[u8]| list.at(place.at + from as u64, word.len()) == Some(word);
            otherwise(was, now, |from, word| lists.iter().any(|list| wrote(list, from, word)))
        });
        SUMS[BY_US].fetch_add(u64::from(ours != 0), Relaxed);
        if let Some(&first) = theirs.first() {
            let ([was, now], after_us) = ([was, now].map(|of| word(of, first)), place.since.elapsed().as_micros() as u64);
            let (words, was_read_whole) = (theirs.len(), place.as_sent);
            self.found.push(Found { at: place.at, len: place.len, first, words, was, now, when, was_read_whole, after_us });
        }
    }

    fn looks_again(&mut self, when: When) {
        let mut now = Vec::new();
        for n in 0..self.read.places.len() {
            let place = self.read.places[n];
            now.resize(place.len, 0);
            if !crate::host::read_title(place.at as *const u8, &mut now) || self.read.of(&place) == &now[..] {
                continue;
            }
            let was = self.read.of(&place).to_vec();
            self.differs(&place, &was, &now, when);
            self.read.bytes[place.from..][..place.len].copy_from_slice(&now);
        }
    }

    fn compared_with_what_was_sent(&mut self) -> u64 {
        let longest = self.sent.places.iter().map(|place| place.len).max().unwrap_or(0) as u64;
        let sent = self.sent.sorted();
        let mut covered = 0;
        for n in 0..self.read.places.len() {
            let place = self.read.places[n];
            let end = place.at + place.len as u64;
            let (was, mut as_sent) = (self.read.of(&place).to_vec(), self.read.of(&place).to_vec());
            let mut told = vec![false; place.len];
            let first = sent.partition_point(|sent| sent.at + longest <= place.at);
            for sent in sent[first..].iter().take_while(|sent| sent.at < end) {
                let (from, to) = (sent.at.max(place.at), (sent.at + sent.len as u64).min(end));
                if from < to {
                    let there = (from - place.at) as usize..(to - place.at) as usize;
                    let of_it = &self.sent.of(sent)[(from - sent.at) as usize..(to - sent.at) as usize];
                    as_sent[there.clone()].copy_from_slice(of_it);
                    told[there].fill(true);
                }
            }
            let known = told.iter().filter(|told| **told).count();
            covered += known as u64;
            if known != place.len {
                let mut unsent = lock(&UNSENT);
                let (bytes, _) = unsent.entry((place.len, zone_of(place.at).0)).or_insert((0, place.at));
                *bytes += (place.len - known) as u64;
            }
            self.read.places[n].as_sent = known == place.len && as_sent == was;
            if as_sent != was {
                self.differs(&place, &as_sent, &was, When::BeforeItWasRead);
            }
        }
        covered
    }

    fn named(&self, at: u64) -> Option<&Named> {
        let holds = |named: &&Named| named.at <= at && at < named.at + named.len as u64;
        self.names.iter().filter(holds).min_by_key(|named| named.len)
    }

    fn drawn_by(&self, named: Option<&Named>, at: u64) -> Vec<(u32, String)> {
        let told_by = named.map_or(at, |named| named.told_by);
        let tables = noted::tables_that_bind(&self.tables, told_by, MOST_PROGRAMS);
        let by = |(table, number): (u64, u32)| {
            let program = self.programs.iter().find(|(of, _)| *of == table);
            let program = program.map_or_else(String::new, |(_, by)| format!("{by:016x}"));
            (number, program)
        };
        tables.into_iter().map(by).collect()
    }

    fn told(&mut self) {
        let mut holed = false;
        for found in std::mem::take(&mut self.found) {
            let at = found.at + found.first as u64;
            let named = self.named(at).copied();
            let is_known = self.known_already.iter().any(|known| known.contains(&at));
            let reaches = Reaches::of(found.when, is_known || found.was_read_whole, is_on_the_card(at, found.now));
            holed |= reaches != Reaches::Nothing;
            let (number, what) = named.map_or((0, "something not named"), |named| (named.number, named.what));
            let (zone, within) = zone_of(at);
            let kind = Kind { when: found.when, reaches, number, what, zone };
            *lock(&KINDS).entry(kind.clone()).or_default() += 1;
            let said = {
                let mut said = lock(&SAID);
                let said = said.entry(kind.clone()).or_default();
                *said += 1;
                *said
            };
            if said <= MOST_SAID {
                self.says(&found, &kind, (named, within));
            }
        }
        SUMS[HOLED].fetch_add(u64::from(holed), Relaxed);
    }

    fn says(&self, found: &Found, kind: &Kind, (named, within): (Option<Named>, u64)) {
        let at = found.at + found.first as u64;
        let since = named.map_or(found.first as u64, |named| at - named.at);
        let programs = self.drawn_by(named.as_ref(), at);
        let writes = |list: &&Written| list.at(at, WORD).is_some();
        let by_us = held::among_written(self.first.unwrap_or(0), |lists: &[&Written]| lists.iter().any(writes));
        let [was, now] = [found.was, found.now].map(|word| (u32::from_le_bytes(word), f32::from_le_bytes(word)));
        tracing::warn!(
            target: "coroq_gpu::host",
            "the image in the middle read what the title wrote over {}: {} ({}) at {at:#x}, byte {since} of it, {:#x} in {}; \
             {} of {} words read there, the first {:#010x} ({}) then {:#010x} ({}), {} us after it was read; {}; {}; drawn by \
             {:?}; image {} of the title's, {} ms on the clock of the pictures kept ({SWITCH}; the first {MOST_SAID} of a kind \
             are said)",
            kind.when.said(),
            kind.what,
            kind.number,
            within,
            kind.zone,
            found.words,
            found.len.div_ceil(WORD),
            was.0,
            was.1,
            now.0,
            now.1,
            found.after_us,
            kind.reaches.said(),
            if by_us { "our own lists write there too" } else { "our own lists do not write there" },
            programs,
            pace::shown().map_or("without a number".to_owned(), |image| image.to_string()),
            shown_snaps::clock().as_millis(),
        );
    }
}

fn is_on_the_card(at: u64, now: [u8; WORD]) -> bool {
    let mut card = [0; WORD];
    if frame_pages::holds(at, WORD as u64) || !fed_heap::holds(at, WORD as u64) {
        return true;
    }
    !fed_heap::read_from_the_card(at, &mut card) || card == now
}

fn zone_of(at: u64) -> (String, u64) {
    let mut pieces = image_heaps::pieces_in_turn(&(0..u64::MAX));
    if let Some(own) = pieces.iter().find(|piece| piece.contains(&at)).cloned() {
        let len = own.end - own.start;
        pieces.retain(|piece| piece.end - piece.start == len);
        pieces.sort_unstable_by_key(|piece| piece.start);
        let nth = 1 + pieces.iter().take_while(|piece| **piece != own).count();
        return (format!("piece {nth} of {} of the heap that turns by {len:#x}", pieces.len()), at - own.start);
    }
    let whole = |what: &str| (what.to_owned(), at);
    match (frame_pages::holds(at, WORD as u64), fed_heap::holds(at, WORD as u64)) {
        (true, _) => whole("a page of constants on the card"),
        (_, true) => whole("the heap, where nothing turns"),
        _ => whole("memory beside the heap"),
    }
}

pub(super) fn drawn_by(into: &Looks, number: u64, tables: &[Table], programs: &[(u64, u64)]) {
    let mut looked = lock(into);
    looked.first.get_or_insert_with(|| ONE_BEFORE.swap(number, Relaxed));
    looked.tables.extend_from_slice(tables);
    looked.programs.extend_from_slice(programs);
}

pub(super) fn as_they_are_sent(into: &Looks, read: &Read<'_>, seen: &Seen) {
    let names = apart(|| read.image(|image| noted::names(image, seen)));
    let mut looked = lock(into);
    let mut bytes = Vec::new();
    for named in &names {
        bytes.resize(named.len.min(OF_A_LOT), 0);
        if named.len <= OF_A_LOT && crate::host::read_title(named.at as *const u8, &mut bytes) {
            looked.sent.takes(named.at, &bytes);
        }
    }
    looked.names.extend(names);
}

pub(super) fn goes(into: Option<&Looks>) {
    let Some(into) = into else { return };
    SUMS[BEGUN].fetch_add(1, Relaxed);
    let mut looked = lock(into);
    let covered = looked.compared_with_what_was_sent();
    for (of, many) in [(PLACES, looked.read.places.len()), (BYTES, looked.read.bytes.len()), (SENT, covered as usize)] {
        SUMS[of].fetch_add(many as u64, Relaxed);
    }
    looked.looks_again(When::BeforeItWent);
    drop(looked);
    #[cfg(test)]
    ONCE_MADE_FOR_TEST.get().into_iter().for_each(|meanwhile| meanwhile());
}

pub(super) fn until(into: Option<Looks>, ends: u64) {
    into.into_iter().for_each(|into| lock(&WAITS).push((ends, into)));
}

pub(super) fn landed(done: u64) {
    if !on() {
        return;
    }
    let over: Vec<_> = lock(&WAITS).extract_if(.., |(ends, _)| *ends <= done).collect();
    for (_, looked) in over {
        let mut looked = lock(&looked);
        looked.looks_again(When::WhileItWasDrawn);
        looked.told();
        SUMS[IMAGES].fetch_add(1, Relaxed);
    }
}

pub(super) fn taken() -> String {
    let sums = SUMS.each_ref().map(|sum| sum.swap(0, Relaxed));
    if sums[BEGUN] + sums[IMAGES] == 0 {
        return String::new();
    }
    let each = |of: usize| sums[of] as f64 / sums[BEGUN].max(1) as f64;
    let kinds = std::mem::take(&mut *lock(&KINDS));
    let said = |(kind, many): (&Kind, &u64)| {
        format!("{many} {} ({}) in {}, {}, {}", kind.what, kind.number, kind.zone, kind.when.said(), kind.reaches.said())
    };
    let said: Vec<_> = kinds.iter().map(said).collect();
    let unsent = std::mem::take(&mut *lock(&UNSENT));
    let mut unsent: Vec<_> = unsent.into_iter().map(|(place, bytes)| (bytes, place)).collect();
    unsent.sort_unstable_by(|a, b| b.cmp(a));
    let said_unsent = |((bytes, at), (len, zone)): &((u64, u64), (usize, String))| {
        format!(", {:.0} KB of the rest in places of {len} bytes in {zone}, one at {at:#x}", *bytes as f64 / 1024.0)
    };
    let unsent: String = unsent.iter().take(MOST_LENGTHS).map(said_unsent).collect();
    format!(
        "; what {} images read of the title's was read again once the card had drawn them, of {} that went ({:.0} places, \
         {:.0} KB each, {:.1} % of it read as their lists were sent too{unsent}): {} of them read or drew something the title \
         wrote over meanwhile, {} places written over in all, {} more by our own lists alone{}{} ({SWITCH})",
        sums[IMAGES],
        sums[BEGUN],
        each(PLACES),
        each(BYTES) / 1024.0,
        100.0 * sums[SENT] as f64 / sums[BYTES].max(1) as f64,
        sums[HOLED],
        kinds.values().sum::<u64>(),
        sums[BY_US],
        if said.is_empty() { "" } else { ": " },
        said.join("; "),
    )
}

#[cfg(test)]
mod tests;
