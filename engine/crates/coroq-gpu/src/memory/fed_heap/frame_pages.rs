// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::{__m256i, _mm256_storeu_si256, _mm256_stream_load_si256};
use std::mem::{MaybeUninit, offset_of};
use std::panic::Location;
use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize, Ordering::AcqRel, Ordering::Acquire, Ordering::Relaxed, Ordering::Release,
};

use super::Event;
use super::image_heaps::in_card as heaps;
use super::lasting::in_card as lasting;
use super::tally::Tally;
use crate::presentation::middle_image;

pub(super) mod mark;
mod sample;
mod watched;

use sample::Sample;
use watched::Watched;

const SWITCH: &str = "COROQ_FRAME_PAGES_IN_CARD";
const MARK: &str = "frame-pages-copied.txt";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Auto,
    No,
    InCard,
    Watched,
}

fn asked_in(value: Option<&str>) -> Asked {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => Asked::No,
        Some("1" | "on" | "true" | "yes") => Asked::InCard,
        Some("2") => Asked::Watched,
        _ => Asked::Auto,
    }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_in(middle_image::given(SWITCH).as_deref());
        tracing::info!(
            on = asked != Asked::No,
            watched = asked == Asked::Watched,
            "the title's pages of constants, filled anew every frame, {} ({SWITCH}=0 copies them, 1 asks for it wherever the \
             processor reaches the card's memory; 2 also looks for writes and addresses that nothing tells of)",
            match asked {
                Asked::Auto => "are the card's own memory on cards of 8 GB or more with Resizable BAR",
                Asked::No => "are copied to the card",
                Asked::InCard | Asked::Watched => "are the card's own memory, which the title writes",
            }
        );
        asked
    })
}

pub fn wanted() -> bool {
    asked() != Asked::No
}

#[repr(C, align(64))]
pub struct Sides {
    card: AtomicUsize,
    len: AtomicUsize,
    title: AtomicUsize,
}

pub static BLOCK: Sides = Sides::new();
pub static SIDES: Sides = Sides::new();
pub static LASTING: Sides = Sides::new();
pub const CARD_AT: usize = offset_of!(Sides, card);
pub const LEN_AT: usize = offset_of!(Sides, len);
pub const TITLE_AT: usize = offset_of!(Sides, title);

impl Sides {
    const fn new() -> Sides {
        Sides { card: AtomicUsize::new(0), len: AtomicUsize::new(0), title: AtomicUsize::new(0) }
    }

    pub(super) fn set(&self, title: usize, card: usize, len: usize) {
        self.title.store(title, Relaxed);
        self.card.store(card, Relaxed);
        self.len.store(len, Release);
    }

    #[inline(always)]
    pub(super) fn handed_over(&self) -> bool {
        self.len.load(Relaxed) != 0
    }

    #[inline(always)]
    pub(super) fn title_side(&self, address: usize) -> Option<usize> {
        let len = self.len.load(Acquire);
        let within = address.wrapping_sub(self.card.load(Relaxed));
        (within < len).then(|| self.title.load(Relaxed) + within)
    }

    #[inline(always)]
    pub(super) fn card_side(&self, address: usize, bytes: usize) -> Option<usize> {
        let len = self.len.load(Acquire);
        let within = address.wrapping_sub(self.title.load(Relaxed));
        (within < len && bytes <= len - within).then(|| self.card.load(Relaxed) + within)
    }

    pub(super) fn part_inside(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let len = self.len.load(Acquire);
        let title = self.title.load(Relaxed);
        let part = (from.max(title), to.min(title + len));
        (part.0 < part.1).then_some(part)
    }

    fn sent_again(&self, at: usize, len: usize) {
        if let Some((from, to)) = self.part_inside(at, at.saturating_add(len))
            && let Some(card) = self.card_side(from, to - from)
        {
            unsafe { std::ptr::copy_nonoverlapping(from as *const u8, card as *mut u8, to - from) };
        }
    }
}

static WATCHED: OnceLock<Watched> = OnceLock::new();
static SAMPLE: Sample = Sample::new();
static REPAIRED: AtomicBool = AtomicBool::new(false);

#[cold]
fn repair(what: &str) {
    if asked() == Asked::Watched || crate::tape::replaying() || REPAIRED.swap(true, AcqRel) {
        return;
    }
    let len = SIDES.len.load(Acquire);
    let _ = WATCHED.set(Watched::new(SIDES.title.load(Relaxed), SIDES.card.load(Relaxed), len));
    mark::leave(MARK, what);
    tracing::warn!(
        "the title's pages of constants: {what}; until the end of this session every page is compared when the title lets it \
         go, and what it wrote in its own memory is copied to the card; from the next start on they are copied as before \
         ({SWITCH}=1 asks for them in the card all the same)"
    );
}

pub fn repaired() -> bool {
    REPAIRED.load(Acquire)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    RootView,
    Buffer,
    Constants,
    View,
    Arguments,
}

const WAYS: usize = 5;
const TABLES: usize = WAYS;
const READS: usize = WAYS + 2;
const OURS: usize = WAYS + 4;
const LOST: usize = WAYS + 6;
const OUTSIDE: usize = WAYS + 7;
const COUNTS_LEN: usize = WAYS + 8;

static COUNTS: Tally<COUNTS_LEN> = Tally::new();

fn count(at: usize, n: u64) {
    COUNTS.add(at, n);
}

#[inline]
pub fn handed_over() -> bool {
    SIDES.handed_over()
}

#[inline]
pub(crate) fn some_in_card() -> bool {
    BLOCK.handed_over()
}

#[inline]
pub fn on_the_cards_side(address: usize) -> bool {
    BLOCK.title_side(address).is_some()
}

pub fn on_either_side(address: usize) -> bool {
    on_the_cards_side(address) || on_card(address, 1).is_some()
}

#[inline]
pub(crate) fn on_card(address: usize, bytes: usize) -> Option<usize> {
    SIDES.card_side(address, bytes).or_else(|| LASTING.card_side(address, bytes)).or_else(|| heaps::card_side(address, bytes))
}

fn part_on_card(from: usize, to: usize) -> Option<(usize, usize)> {
    let part = [&SIDES, &LASTING].iter().find_map(|sides| sides.part_inside(from, to));
    part.or_else(|| heaps::part_inside(from, to))
}

#[inline]
pub fn title_side(address: usize) -> usize {
    BLOCK.title_side(address).unwrap_or(address)
}

#[inline]
pub(crate) fn given(address: u64, way: Way) -> u64 {
    let Some(title) = BLOCK.title_side(address as usize) else { return address };
    if SIDES.card_side(title, 1).is_some() {
        count(way as usize, 1);
    } else if LASTING.card_side(title, 1).is_some() {
        lasting::given();
    } else {
        heaps::given();
    }
    title as u64
}

pub(crate) fn offset_given(buffer: u64, offset: u64) -> u64 {
    given(buffer.wrapping_add(offset), Way::Arguments).wrapping_sub(buffer)
}

#[inline]
pub(crate) fn placed_given(mut desc: [u32; 16]) -> [u32; 16] {
    if some_in_card() {
        let address = given(u64::from(desc[10]) | u64::from(desc[11]) << 32, Way::View);
        (desc[10], desc[11]) = (address as u32, (address >> 32) as u32);
    }
    desc
}

pub(super) fn meets(at: usize, len: usize) -> bool {
    some_in_card() && part_on_card(at, at + len).is_some()
}

#[inline]
pub(crate) fn holds(address: u64, len: u64) -> bool {
    on_card(address as usize, len as usize).is_some()
}

pub fn hand_over(title: usize, len: usize) -> Option<usize> {
    if !wanted() || len == 0 || handed_over() {
        return None;
    }
    let refused = |why: &str| {
        if asked() == Asked::Auto {
            tracing::info!("the title's pages of constants stay in its own memory and are copied: {why} ({SWITCH})");
        } else {
            tracing::warn!(
                "the title's pages of constants {title:#x}+{len:#x} stay in its own memory and are copied: {why} ({SWITCH})"
            );
        }
        None
    };
    let card = match card_window(title, len, asked() == Asked::Auto, MARK) {
        Ok(card) => card,
        Err(why) => return refused(&why),
    };
    if asked() == Asked::Watched {
        let _ = WATCHED.set(Watched::new(title, card, len));
    }
    unsafe { std::ptr::copy_nonoverlapping(title as *const u8, card as *mut u8, len) };
    SIDES.set(title, card, len);
    tracing::info!(
        kb = len >> 10,
        watched = WATCHED.get().is_some(),
        "the title's pages of constants {title:#x} are the card's own memory at {card:#x}: the title writes them, nothing \
         copies them; the tables of views in them stay in its memory"
    );
    Some(card)
}

pub(super) fn card_window(title: usize, len: usize, auto: bool, mark: &str) -> Result<usize, String> {
    let (card, from) = block_window(title, len, auto, mark)?;
    if !super::direct::copies_landed(from, from + len) {
        return Err("copies into them have not landed".to_owned());
    }
    Ok(card)
}

pub(super) fn block_window(title: usize, len: usize, auto: bool, mark: &str) -> Result<(usize, usize), String> {
    if crate::tape::on() {
        return Err("images are being recorded".to_owned());
    }
    let Some(shadow) = crate::memory::shadow::find(title as u64, len as u64).filter(|shadow| shadow.fed()) else {
        return Err("they are not in the fed graphics heap".to_owned());
    };
    let Some(mapped) = shadow.fed_mapping() else {
        return Err("the processor does not reach the card's memory (no Resizable BAR, or no room)".to_owned());
    };
    if auto && !crate::host::gpu_upload::fed_heap_direct_on_eight_gb() {
        return Err("the other way is on by default on cards of 8 GB or more with Resizable BAR only".to_owned());
    }
    if let Some(what) = auto.then(|| mark::found(mark)).flatten() {
        return Err(format!("in an earlier session {what}"));
    }
    let from = shadow.offset(title as u64) as usize;
    let (start, bytes) = shadow.span();
    BLOCK.set(start as usize, mapped as usize + shadow.offset(start) as usize, bytes as usize);
    Ok((mapped as usize + from, from))
}

pub fn table(at: usize, bytes: usize) -> usize {
    let Some(title) = SIDES.title_side(at) else { return at };
    count(TABLES, 1);
    count(TABLES + 1, bytes as u64);
    match WATCHED.get() {
        Some(watched) => watched.table(title, bytes),
        None => SAMPLE.table(title, bytes),
    }
    title
}

pub fn watching() -> bool {
    WATCHED.get().is_some()
}

pub fn looks_at_this_batch() -> bool {
    watching() || SAMPLE.looks_at_this_batch()
}

pub fn released(memory: usize, len: usize) {
    let title = title_side(memory);
    match WATCHED.get() {
        Some(watched) if repaired() => _ = watched.sent_from_the_title(title, len, true),
        Some(watched) => _ = watched.released(title, len),
        None => {
            let Some(card) = SIDES.card_side(title, len) else { return };
            let found = SAMPLE.let_go(title, card, len);
            if found != 0 {
                repair(&format!("{found} blocks of a page were written in the title's own memory beside its tables"));
            }
        }
    }
}

pub fn kept(memory: usize, len: usize) {
    if let Some(watched) = WATCHED.get().filter(|_| repaired()) {
        watched.sent_from_the_title(title_side(memory), len, false);
    }
}

pub(super) fn told((at, len): (usize, usize), event: Event, beside: impl Fn(usize, usize)) -> bool {
    if !handed_over() {
        return false;
    }
    if let Some(watched) = WATCHED.get() {
        let (from, to) = match super::published() {
            (start, stop) if stop != 0 && crate::tape::replaying() => (at.max(start), at.saturating_add(len).min(stop)),
            _ => (at, at.saturating_add(len)),
        };
        let shut = LASTING.part_inside(from, to).filter(|_| !crate::tape::replaying()).unwrap_or((to, to));
        for (from, to) in [(from, shut.0), (shut.1, to)] {
            watched.addresses_in(from, to.saturating_sub(from));
        }
    }
    let Some((from, to)) = SIDES.part_inside(at, at.saturating_add(len)) else {
        return false;
    };
    if at < from {
        beside(at, from);
    }
    if to < at.saturating_add(len) {
        beside(to, at + len);
    }
    let (at, len) = (from, to - from);
    let Some(card) = SIDES.card_side(at, len) else {
        return true;
    };
    if crate::tape::replaying() && event != Event::Layer {
        if let Some(watched) = WATCHED.get() {
            watched.same(at, len);
        }
        return true;
    }
    count(OURS + usize::from(event != Event::Layer), 1);
    if event != Event::Layer {
        if let Some(watched) = WATCHED.get().filter(|_| repaired()) {
            watched.sent_from_the_title(at, len, false);
            return true;
        }
        repair("the title told of bytes written in its own memory");
    }
    unsafe { std::ptr::copy_nonoverlapping(at as *const u8, card as *mut u8, len) };
    match WATCHED.get() {
        Some(watched) if event == Event::Layer => watched.ours(at, len),
        None if event == Event::Layer => SAMPLE.ours(at, len),
        _ => {}
    }
    true
}

pub(crate) fn written_again(at: usize, bytes: &[u8]) {
    if let Some(card) = on_card(at, bytes.len()) {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), card as *mut u8, bytes.len()) };
        if let Some(watched) = WATCHED.get() {
            watched.played(bytes.len());
        }
    }
}

pub(super) fn sent_again(at: usize, len: usize) {
    [&SIDES, &LASTING].iter().for_each(|sides| sides.sent_again(at, len));
}

pub(crate) fn layer_wrote_in(at: usize, (first, end): (usize, usize), runs: impl Iterator<Item = (usize, usize)>) {
    if part_on_card(at + first, at + end).is_some() {
        runs.for_each(|(from, to)| super::layer_wrote(at + from, to - from));
    } else {
        super::layer_wrote(at + first, end - first);
    }
}

pub(crate) fn of_a_page(address: u64, len: u64, event: u64) -> Option<(usize, usize)> {
    const PAGES: [Event; 3] = [Event::TransientRelease, Event::TransientKick, Event::TransientRetired];
    let of_a_page = PAGES.iter().any(|&page| page as u64 == event);
    of_a_page.then(|| (address as usize, (address + len) as usize))
}

pub(crate) fn table_filled_again(table: u64, bytes: usize) {
    if let Some(watched) = WATCHED.get() {
        watched.table(table as usize, bytes);
    }
}

pub(crate) fn as_given(address: u64) -> u64 {
    on_card(address as usize, 1).map_or(address, |card| card as u64)
}

#[inline]
pub(crate) fn read(src: usize, dst: *mut u8, len: usize) -> bool {
    if !some_in_card() {
        return false;
    }
    let Some(card) = SIDES.card_side(src, len) else {
        if let Some(card) = LASTING.card_side(src, len) {
            lasting::read(card, dst, len);
            return true;
        }
        if let Some(card) = heaps::card_side(src, len) {
            heaps::read(card, dst, len);
            return true;
        }
        return match part_on_card(src, src.saturating_add(len)) {
            Some(inside) => unsafe { read_across(src, dst, len, inside) },
            None => false,
        };
    };
    count(READS, 1);
    count(READS + 1, len as u64);
    unsafe { read_card(card, dst, len) };
    true
}

#[cold]
unsafe fn read_across(src: usize, dst: *mut u8, len: usize, (from, to): (usize, usize)) -> bool {
    count(OUTSIDE, 1);
    let part = |a: usize, b: usize| {
        let there = unsafe { std::slice::from_raw_parts_mut(dst.add(a - src), b - a) };
        a == b || crate::host::read_title(a as *const u8, there)
    };
    part(src, from) && part(from, to) && part(to, src + len)
}

pub(crate) struct Together {
    times: u64,
    bytes: u64,
}

#[inline]
pub(crate) fn read_together() -> Option<Together> {
    some_in_card().then(|| {
        unsafe { std::arch::x86_64::_mm_mfence() };
        Together { times: 0, bytes: 0 }
    })
}

impl Together {
    #[cfg(any(test, feature = "diagnostics"))]
    pub(crate) fn read(&mut self, src: usize, dst: *mut u8, len: usize) -> bool {
        let Some(card) = on_card(src, len) else { return false };
        self.seen(src, len);
        unsafe { read_lines(card, dst, len) };
        true
    }

    fn seen(&mut self, src: usize, len: usize) {
        crate::tape::seen(src as *const u8, len);
        self.times += 1;
        self.bytes += len as u64;
    }

    pub(crate) fn read_all(&mut self, pieces: &mut Vec<(usize, usize, usize)>) {
        unsafe { read_asked(pieces, on_card) };
        pieces.retain(|&(_, src, len)| {
            let read = on_card(src, len).is_some();
            if read {
                self.seen(src, len);
            }
            !read
        });
    }
}

unsafe fn read_asked(pieces: &[(usize, usize, usize)], on_card: impl Fn(usize, usize) -> Option<usize>) {
    let mut lines = [const { MaybeUninit::<__m256i>::uninit() }; LINES];
    let mut from = 0;
    while from < pieces.len() {
        let to = (from + unsafe { ask(&pieces[from..], &on_card, &mut lines) }).max(from + 1);
        let mut at = lines.as_ptr().cast::<u8>();
        for &(dst, src, len) in &pieces[from..to] {
            let Some(card) = on_card(src, len) else { continue };
            let (first, count) = lines_of(card, len);
            unsafe {
                if count > LINES {
                    read_lines(card, dst as *mut u8, len);
                } else {
                    std::ptr::copy_nonoverlapping(at.add(card - first), dst as *mut u8, len);
                    at = at.add(count * LINE);
                }
            }
        }
        from = to;
    }
}

fn lines_of(card: usize, len: usize) -> (usize, usize) {
    let first = card & !(LINE - 1);
    (first, (card - first + len).div_ceil(LINE))
}

unsafe fn ask(
    pieces: &[(usize, usize, usize)],
    on_card: impl Fn(usize, usize) -> Option<usize>,
    lines: &mut [MaybeUninit<__m256i>; LINES],
) -> usize {
    let mut used = 0;
    for (n, &(_, src, len)) in pieces.iter().enumerate() {
        let Some(card) = on_card(src, len) else { continue };
        let (first, count) = lines_of(card, len);
        if used + count > LINES {
            return n;
        }
        for (k, line) in lines[used..used + count].iter_mut().enumerate() {
            line.write(unsafe { _mm256_stream_load_si256((first + k * LINE) as *const __m256i) });
        }
        used += count;
    }
    pieces.len()
}

impl Drop for Together {
    fn drop(&mut self) {
        if self.times != 0 {
            count(READS, self.times);
            count(READS + 1, self.bytes);
        }
    }
}

const LINE: usize = 32;
const LINES: usize = 128;

pub(super) unsafe fn read_card(src: usize, dst: *mut u8, len: usize) {
    use std::arch::x86_64::_mm_mfence;
    unsafe {
        _mm_mfence();
        read_lines(src, dst, len);
        _mm_mfence();
    }
}

unsafe fn read_lines(src: usize, dst: *mut u8, len: usize) {
    let mut done = 0;
    unsafe {
        while done < len {
            let at = src + done;
            let (line, skip) = (at & !(LINE - 1), at & (LINE - 1));
            let bytes = _mm256_stream_load_si256(line as *const __m256i);
            let n = (LINE - skip).min(len - done);
            if n == LINE {
                _mm256_storeu_si256(dst.add(done).cast(), bytes);
            } else {
                let mut whole = [0u8; LINE];
                _mm256_storeu_si256(whole.as_mut_ptr().cast(), bytes);
                std::ptr::copy_nonoverlapping(whole.as_ptr().add(skip), dst.add(done), n);
            }
            done += n;
        }
    }
}

#[inline]
pub(crate) fn landed() {
    if some_in_card() {
        unsafe { std::arch::x86_64::_mm_sfence() };
    }
}

#[track_caller]
#[inline]
pub(crate) fn asked_for(address: u64) -> Option<u64> {
    let title = BLOCK.title_side(address as usize)?;
    let by = Location::caller();
    if SIDES.card_side(title, 1).is_some() {
        lost(address, by);
    } else if LASTING.card_side(title, 1).is_some() {
        lasting::lost(address, by);
    } else {
        heaps::lost(address, by);
    }
    Some(title as u64)
}

#[cold]
fn lost(address: u64, by: &Location<'_>) {
    count(LOST, 1);
    static SAID: AtomicU64 = AtomicU64::new(0);
    if SAID.fetch_add(1, Relaxed) < 16 {
        tracing::warn!(
            "the title's pages of constants: an address in the card's own memory, {address:#x}, reached {by} as it is \
             ({SWITCH}; the first 16 are said)"
        );
        repair("an address in the card's own memory came by a way that was not known");
    }
}

pub(super) fn line(frames: f64) {
    static SAID: [AtomicU64; COUNTS_LEN] = [const { AtomicU64::new(0) }; COUNTS_LEN];
    if !handed_over() {
        return;
    }
    let so_far: [u64; COUNTS_LEN] = std::array::from_fn(|i| COUNTS.total(i));
    let c: [u64; COUNTS_LEN] = std::array::from_fn(|i| so_far[i] - SAID[i].swap(so_far[i], Relaxed));
    let n = |i: usize| c[i] as f64 / frames;
    let kb = |i: usize| c[i] as f64 / 1e3 / frames;
    let by = |way: Way| n(way as usize);
    tracing::info!(
        "the title's pages of constants, in the card's own memory, per frame: {:.0} tables of views ({:.0} KB) left in the \
         title's; addresses the title gave as it writes them: root views {:.1}, vertices and indices {:.1}, constants {:.1}, \
         views {:.1}, arguments {:.1}; read back by the processor {:.1} times ({:.2} KB); our own writes {:.2}; \
         to be none: told of in the title's memory {}, addresses nothing knows {}, reads across their ends {} since the \
         start; pages compared one at a time since then {}",
        n(TABLES),
        kb(TABLES + 1),
        by(Way::RootView),
        by(Way::Buffer),
        by(Way::Constants),
        by(Way::View),
        by(Way::Arguments),
        n(READS),
        kb(READS + 1),
        n(OURS),
        so_far[OURS + 1],
        so_far[LOST],
        so_far[OUTSIDE],
        SAMPLE.compared(),
    );
    if let Some(watched) = WATCHED.get() {
        watched.line(frames);
    }
}

#[cfg(test)]
#[derive(Debug)]
pub(crate) struct Told {
    pub(crate) given: u64,
    pub(crate) astray: u64,
    pub(crate) compared: u64,
    pub(crate) differing: u64,
}

#[cfg(test)]
pub(crate) fn told_for_test() -> Option<Told> {
    let [compared, differing] = WATCHED.get()?.differing();
    let sum = |of: std::ops::Range<usize>| of.map(|what| COUNTS.total(what)).sum();
    Some(Told { given: sum(0..WAYS), astray: sum(LOST..COUNTS_LEN), compared, differing })
}

#[cfg(test)]
mod tests;
