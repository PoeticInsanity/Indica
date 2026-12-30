// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::MutexGuard;
use std::sync::atomic::{AtomicU8, AtomicUsize};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST,
    D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATES, ID3D12Resource,
};

use super::*;
use crate::host::HostList;
use crate::memory::host_pools::Pool;
use crate::memory::shadow;
use crate::submission::barriers::{self, Wait};

const SWITCH: &str = "COROQ_SKY_CARD";
const EVERY: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(1) };
const SETTLES: u64 = 8;
const LOST_AFTER: u64 = 600;
const KEPT: usize = 256;
const PROVEN: u32 = 3;
const PLACE: u64 = 512;
const PLACES: u64 = 2;
const SLOT: u64 = PLACE * (1 + PLACES);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Of {
    Air,
    Lights,
    Eye,
    Sun,
}

pub(super) const KINDS: usize = 4;

const GIVEN_ONES: usize = COPIED + 1;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Open(u8);

type GivenAt = Option<(u64, u64, usize, u64)>;

struct Place {
    own: bool,
    ours: bool,
    moves: bool,
    buffer: ID3D12Resource,
    offset: u64,
}

struct Sent {
    of: Of,
    slot: usize,
    number: u32,
    image: u64,
    seen: Option<u64>,
    at: [u64; 2],
    title: Vec<u8>,
    own: SmallVec<[bool; PLACES as usize]>,
}

#[derive(Default)]
struct Card {
    sparse: bool,
    turn: usize,
    turned_at: Option<Instant>,
    near: [bool; KINDS],
    doubted: u64,
    images: u64,
    number: u32,
    there: Option<(ID3D12Resource, usize)>,
    looked_at: [Option<Instant>; KINDS],
    marks: [VecDeque<(u64, u64)>; KINDS],
    alike: [u32; KINDS],
    again: [bool; KINDS],
    sent: Vec<Sent>,
    left: [u32; KINDS],
    looked: u64,
    apart: u64,
    lost: u64,
    unfound: u64,
    copied_again: u64,
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);
static OPEN: AtomicU8 = AtomicU8::new(0);
static HOUR_AT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static GIVEN: [Cell<GivenAt>; GIVEN_ONES] = const { [const { Cell::new(None) }; GIVEN_ONES] };
}

fn locked() -> MutexGuard<'static, Option<Card>> {
    CARD.lock().unwrap_or_else(|e| e.into_inner())
}

fn asked_by(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("0" | "off" | "false") => None,
        Some("look") => Some(false),
        _ => Some(true),
    }
}

pub fn title_hour_is_at(address: usize) {
    HOUR_AT.store(address, Relaxed);
}

pub(super) fn hour() -> String {
    let (at, mut time) = (HOUR_AT.load(Relaxed), [[0u8; 4]; 3]);
    if at == 0 || !crate::host::read_title(at as *const u8, time.as_flattened_mut()) {
        return "at an hour of the title not known".to_owned();
    }
    let [hour, minute, second] = time.map(i32::from_le_bytes);
    format!("at {hour:02}:{minute:02}:{second:02} in the title")
}

impl Open {
    pub(super) const ALL: Open = Open((1 << KINDS) - 1);

    pub(super) fn now() -> Open {
        Open(OPEN.load(Relaxed))
    }

    pub(super) fn kept(self) {
        OPEN.store(self.0, Relaxed);
    }

    pub(super) fn none(self) -> bool {
        self.0 == 0
    }

    pub(super) fn has(self, of: Of) -> bool {
        self.holds(of as usize)
    }

    fn holds(self, kind: usize) -> bool {
        self.0 & 1 << kind != 0
    }
}

pub(super) fn opens_again(was: Open, now: Instant) {
    locked().get_or_insert_with(Card::new).opens(was, now).kept();
}

pub(super) fn asked() -> Option<bool> {
    static ASKED: OnceLock<Option<bool>> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            "sky watch: what the card holds of the air, of the light, of the planet and of the sun for the sky is {} ({SWITCH}: 0 off, \
             look, 1 to copy again as well)",
            match asked {
                None => "not looked at",
                Some(false) => "held against the title's once a second",
                Some(true) => "held against the title's once a second, and copied again when it is another",
            }
        );
        asked
    })
}

fn mark(words: impl Iterator<Item = u32>) -> u64 {
    words.fold(0xcbf2_9ce4_8422_2325, |mark, word| (mark ^ u64::from(word)).wrapping_mul(0x100_0000_01b3).rotate_left(23))
}

pub(super) fn mark_of<const N: usize>(values: &[f32; N]) -> u64 {
    mark(values.iter().map(|value| value.to_bits()))
}

fn words(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    bytes.as_chunks::<4>().0.iter().map(|word| u32::from_le_bytes(*word))
}

fn takes_copies(buffer: &ID3D12Resource) -> bool {
    let mut heap = D3D12_HEAP_PROPERTIES::default();
    unsafe { buffer.GetHeapProperties(Some(&mut heap), None) }.is_ok() && heap.Type != D3D12_HEAP_TYPE_UPLOAD
}

fn named(buffer: usize) -> Option<ID3D12Resource> {
    let raw = buffer as *mut std::ffi::c_void;
    unsafe { ID3D12Resource::from_raw_borrowed(&raw) }.cloned()
}

fn rest(list: &HostList, places: &[Place], which: fn(&Place) -> bool, from: D3D12_RESOURCE_STATES) {
    let mut buffers: SmallVec<[&ID3D12Resource; PLACES as usize]> =
        places.iter().filter(|place| which(place)).map(|place| &place.buffer).collect();
    buffers.dedup();
    for buffer in buffers {
        list.list.transition_buffer(buffer, from, D3D12_RESOURCE_STATE_COMMON);
    }
}

impl Of {
    fn name(self) -> &'static str {
        match self {
            Of::Air => "the air",
            Of::Lights => "the light of the sun and of the moon",
            Of::Eye => "the place of the planet it is seen from",
            Of::Sun => "where the sky has its sun and what tints it",
        }
    }

    fn taken(self) -> Option<(usize, u64)> {
        match self {
            Of::Air => Some((0, 0)),
            Of::Lights | Of::Sun => None,
            Of::Eye => Some((1, EYE_FROM)),
        }
    }

    fn given_as(self) -> Option<usize> {
        match self {
            Of::Sun => Some(COPIED),
            _ => self.taken().map(|(taken, _)| taken),
        }
    }

    fn held_by(self, at: u64) -> Option<std::sync::Arc<shadow::Shadow>> {
        shadow::find(at, self.bytes()).filter(|copy| copy.left(at) >= self.bytes() && (self != Of::Sun || copy.fed()))
    }

    fn bytes(self) -> u64 {
        match self {
            Of::Air => AIR_BYTES,
            Of::Lights => 4 * LIGHTS_WORDS as u64,
            Of::Eye => 4 * EYE_WORDS as u64,
            Of::Sun => u64::from(SUN_BYTES),
        }
    }

    fn mended(self) -> bool {
        self != Of::Sun
    }

    fn compared(self, bytes: Vec<u8>) -> Vec<u8> {
        match self {
            Of::Sun => SUN.iter().flat_map(|&word| bytes[4 * word..][..4].iter().copied()).collect(),
            _ => bytes,
        }
    }

    fn told(self, compared: &[u8]) -> String {
        let words: Vec<f32> = words(compared).map(f32::from_bits).collect();
        let told: &[usize] = match self {
            Of::Air => &AIR,
            Of::Lights => &LIGHTS,
            Of::Eye => &EYE,
            Of::Sun => return listed(&words),
        };
        listed(&told.iter().map(|&word| words[word]).collect::<Vec<_>>())
    }

    fn at(self, table: u64) -> Option<[u64; 2]> {
        let (at, inside) = match (self.taken(), self) {
            (Some((taken, inside)), _) => (TAKEN[taken].sides(table)?, inside),
            (None, Of::Sun) => ([sun_at(table)?; 2], 0),
            (None, _) => ([lights_at(table)?; 2], 0),
        };
        at.iter().all(|&at| at != 0).then_some(at.map(|at| at + inside))
    }

    fn places(self, list: &HostList, at: u64, given: GivenAt) -> SmallVec<[Place; PLACES as usize]> {
        let mut places = SmallVec::new();
        if let Some(copy) = self.held_by(at)
            && let Some(offset) = copy.offset_in(at)
        {
            list.hold_copy(&copy);
            let moves = takes_copies(&copy.buffer);
            places.push(Place { own: true, ours: moves && copy.stands_apart(), moves, buffer: copy.buffer.clone(), offset });
        }
        let inside = self.taken().map_or(0, |(_, inside)| inside);
        if let Some((recording, address, buffer, offset)) = given
            && (recording, address + inside) == (list.id(), at)
            && let offset = offset + inside
            && barriers::card_copy::scoped()
            && !places.iter().any(|place: &Place| place.buffer.as_raw() as usize == buffer && place.offset == offset)
            && let Some(buffer) = named(buffer)
        {
            let moves = takes_copies(&buffer);
            places.push(Place { own: false, ours: moves, moves, buffer, offset });
        }
        places
    }
}

impl Card {
    fn new() -> Card {
        let sparse = watched() == Watched::OnceASecond;
        Card { left: [if sparse { once::MOST_SAID } else { MOST_SAID }; KINDS], sparse, ..Card::default() }
    }

    fn opens(&mut self, was: Open, now: Instant) -> Open {
        if was.holds(self.turn) {
            self.turn = (self.turn + 1) % KINDS;
            self.turned_at = Some(now);
        }
        let rested = self.turned_at.is_none_or(|at| now.duration_since(at) >= EVERY)
            && self.sent.iter().all(|sent| self.near[sent.of as usize]);
        Open((0..KINDS).filter(|&kind| self.near[kind] || rested && kind == self.turn).fold(0, |open, kind| open | 1 << kind))
    }

    fn free(&mut self, of: Of, now: Instant) -> Option<usize> {
        let before = self.marks[of as usize].back().is_some_and(|(image, _)| *image == self.images);
        if self.near[of as usize] && !before {
            return None;
        }
        let looked_at = &mut self.looked_at[of as usize];
        if looked_at.is_some_and(|at| now.duration_since(at) < EVERY) {
            return None;
        }
        let slot = of as usize;
        if self.sent.iter().any(|sent| sent.slot == slot) {
            return None;
        }
        *looked_at = Some(now);
        Some(slot)
    }

    fn there(&mut self) -> Option<&(ID3D12Resource, usize)> {
        if self.there.is_none() {
            let buffer = crate::host::host()?.read_back_buffer(Pool::Diagnostics, SLOT * KINDS as u64)?;
            let mut data = std::ptr::null_mut();
            unsafe { buffer.Map(0, None, Some(&mut data)) }.ok()?;
            self.there = (!data.is_null()).then_some((buffer, data as usize));
        }
        self.there.as_ref()
    }

    fn sends(&mut self, list: &HostList, (of, slot): (Of, usize), at: [u64; 2], title: &[u8], places: &[Place]) -> Option<()> {
        let number = self.number.wrapping_add(1).max(1);
        let base = SLOT * slot as u64;
        let (there, _) = self.there()?;
        let (from, offset, _, to) = list.scratch_view(4)?;
        unsafe { to.cast::<u32>().write_unaligned(number) };
        for (place, n) in places.iter().zip(1..) {
            list.list.copy_buffer(there, base + PLACE * n, &place.buffer, place.offset, of.bytes());
        }
        list.list.copy_buffer(there, base, &from, offset, 4);
        rest(list, places, |place| place.moves, D3D12_RESOURCE_STATE_COPY_SOURCE);
        self.number = number;
        self.sent.push(Sent {
            of,
            slot,
            number,
            image: self.images + 1,
            seen: None,
            at,
            title: of.compared(title.to_vec()),
            own: places.iter().map(|place| place.own).collect(),
        });
        Some(())
    }

    fn copies_again(&mut self, list: &HostList, title: &[u8], places: &[Place]) -> Option<()> {
        let (from, offset, _, to) = list.scratch_view(title.len() as u64)?;
        unsafe { std::ptr::copy_nonoverlapping(title.as_ptr(), to, title.len()) };
        for place in places.iter().filter(|place| place.ours) {
            list.list.copy_buffer(&place.buffer, place.offset, &from, offset, title.len() as u64);
        }
        rest(list, places, |place| place.ours, D3D12_RESOURCE_STATE_COPY_DEST);
        self.copied_again += 1;
        Some(())
    }

    fn holds(&self, slot: usize, place: usize, bytes: u64) -> Vec<u8> {
        let mut held = vec![0; bytes as usize];
        if let Some((_, there)) = self.there {
            let at = there + (SLOT * slot as u64) as usize + place * PLACE as usize;
            unsafe { std::ptr::copy_nonoverlapping(at as *const u8, held.as_mut_ptr(), held.len()) };
        }
        held
    }

    fn image(&mut self, image: u64, marks: [Option<u64>; KINDS], mends: bool) -> Vec<String> {
        self.images = image;
        for (kept, mark) in self.marks.iter_mut().zip(marks) {
            kept.extend(mark.map(|mark| (image, mark)));
            if kept.len() > KEPT {
                kept.pop_front();
            }
        }
        for n in 0..self.sent.len() {
            if self.sent[n].seen.is_none() && words(&self.holds(self.sent[n].slot, 0, 4)).eq([self.sent[n].number]) {
                self.sent[n].seen = Some(image);
            }
        }
        let over: Vec<Sent> = self
            .sent
            .extract_if(.., |sent| match sent.seen {
                Some(seen) => image >= seen + SETTLES,
                None => image >= sent.image + LOST_AFTER,
            })
            .collect();
        over.into_iter().filter_map(|sent| self.judges(sent, mends)).collect()
    }

    fn judges(&mut self, sent: Sent, mends: bool) -> Option<String> {
        if sent.seen.is_none() {
            self.lost += 1;
            return None;
        }
        self.looked += 1;
        let of = sent.of as usize;
        let marks = &self.marks[of];
        let held: Vec<(bool, Vec<u8>)> =
            sent.own.iter().zip(1..).map(|(&own, place)| (own, sent.of.compared(self.holds(sent.slot, place, sent.of.bytes())))).collect();
        let to_the_byte = held.iter().all(|(_, held)| *held == sent.title);
        let others: Vec<(bool, Vec<u8>, Option<u64>)> = held
            .into_iter()
            .filter_map(|(own, held)| {
                let mark = mark(words(&held));
                let when = |near: bool| marks.iter().rev().find(|(image, one)| *one == mark && (!near || image.abs_diff(sent.image) <= 1));
                (held != sent.title && when(true).is_none()).then(|| (own, held, when(false).map(|(image, _)| *image)))
            })
            .collect();
        if others.is_empty() {
            self.alike[of] = self.alike[of].saturating_add(1);
            self.again[of] &= !to_the_byte;
            self.near[of] = self.again[of];
            return None;
        }
        let known = |image: u64| marks.iter().any(|(one, _)| *one == image);
        if self.sparse && !(known(sent.image - 1) && known(sent.image + 1)) {
            self.near[of] = true;
            self.doubted += 1;
            return None;
        }
        self.apart += 1;
        self.near[of] = true;
        self.again[of] = mends && sent.of.mended() && self.alike[of] >= PROVEN;
        let may = self.left[of] > 0;
        self.left[of] -= u32::from(may);
        may.then(|| self.told(&sent, &others))
    }

    fn told(&self, sent: &Sent, others: &[(bool, Vec<u8>, Option<u64>)]) -> String {
        let held = others.iter().map(|(own, held, when)| {
            let place = if *own { "in the card's copy of its memory" } else { "where the sky's program reads it" };
            let age = match when {
                Some(image) => format!("the title's {} images before", sent.image.saturating_sub(*image)),
                None => format!("the title's in none of the last {} images", self.marks[sent.of as usize].len()),
            };
            format!("{} {place} ({age})", sent.of.told(held))
        });
        format!(
            "the card's copy differs, {}, image {} {}: {}; {} in the title's memory; read at {:#x}, written at {:#x}; {}",
            sent.of.name(),
            sent.image,
            hour(),
            held.collect::<Vec<_>>().join("; "),
            sent.of.told(&sent.title),
            sent.at[0],
            sent.at[1],
            if self.again[sent.of as usize] { "copied again until it is the title's" } else { "not copied again" }
        )
    }
}

pub(crate) fn given(list: &HostList, (address, size): (u64, u32), buffer: &ID3D12Resource, offset: u64) {
    if Open::now().none() {
        return;
    }
    let taken = TAKEN.iter().position(|taken| taken.goes_to.load(Relaxed) == address);
    if let Some(one) = taken.or((size == SUN_BYTES).then_some(COPIED)) {
        GIVEN.with(|given| given[one].set(Some((list.id(), address, buffer.as_raw() as usize, offset))));
    }
}

#[cfg(test)]
pub(crate) fn the_sun_is_looked_at_there(at: u64) -> bool {
    Of::Sun.held_by(at).is_some_and(|copy| copy.offset_in(at).is_some())
}

pub(super) fn looks(list: &HostList, of: Of, table: u64) {
    let given = of.given_as().and_then(|one| GIVEN.with(|given| given[one].take()));
    if asked().is_none() || crate::tape::replaying() {
        return;
    }
    let mut card = locked();
    let card = card.get_or_insert_with(Card::new);
    let (slot, again) = (card.free(of, Instant::now()), card.again[of as usize]);
    if slot.is_none() && !again {
        return;
    }
    let mut title = vec![0; of.bytes() as usize];
    let found = of.at(table).filter(|at| crate::host::read_title(at[1] as *const u8, &mut title));
    let places = found.map_or_else(SmallVec::new, |at| of.places(list, at[0], given));
    let Some(at) = found.filter(|_| !places.is_empty()) else {
        card.unfound += 1;
        card.near[of as usize] = card.again[of as usize];
        return;
    };
    barriers::wait(list, Wait::CopyBefore);
    if let Some(slot) = slot {
        card.sends(list, (of, slot), at, &title, &places);
    }
    if again {
        barriers::wait(list, Wait::CopyBetween);
        card.copies_again(list, &title, &places);
    }
    barriers::wait(list, Wait::CopyAfter);
}

pub(super) fn image(image: u64, marks: [Option<u64>; KINDS]) -> Vec<String> {
    let Some(mends) = asked() else { return Vec::new() };
    locked().as_mut().map_or_else(Vec::new, |card| card.image(image, marks, mends))
}

pub(super) fn line(left: u32) -> String {
    let mut card = locked();
    let Some(card) = card.as_mut() else { return String::new() };
    card.left = [left; KINDS];
    format!(
        "; the card's copies looked at {} times since the start: {} others than the title's, {} not landed, {} not found, {} looked at \
         again from nearer, copied again in {} images",
        card.looked, card.apart, card.lost, card.unfound, card.doubted, card.copied_again
    )
}

#[cfg(test)]
mod tests;
