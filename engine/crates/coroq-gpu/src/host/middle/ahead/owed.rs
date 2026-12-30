// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::borrow::Borrow;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12CommandList;

use super::{Copies, Last, Patch, Pieces, Read, as_posed, end, held, left_of, lock, places_of};
use crate::diag::turns::Turns;
use crate::host::Host;
use crate::memory::fed_heap::{self, shut};
use crate::presentation::between::{self, Drawn, Steps};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_BONES_BACK";
const NAME: &str = "layer: the bones it moved, back as the title posed them";

static OWED: Mutex<(Vec<Patch>, Option<Under>)> = Mutex::new((Vec::new(), None));
static BEFORE: Mutex<Option<Begun>> = Mutex::new(None);

const IMAGES: usize = 0;
const PLACES: usize = 1;
const BYTES: usize = 2;
const DRAWN: usize = 3;
const REFILLED: usize = 4;
const NOT_SHUT: usize = 5;
const PAGES: usize = 6;
const TO_SHUT: usize = 7;
const TO_READ: usize = 8;
const TO_WRITE: usize = 9;
const NO_ROOM: usize = 10;
const SHEETS: usize = 11;
static SUMS: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];

#[cfg(test)]
pub(crate) static ONCE_READ_FOR_TEST: OnceLock<fn()> = OnceLock::new();

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| std::env::var(SWITCH).map_or(true, |asked| asked.trim() != "0"))
}

fn says_it_is_on() {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: the bones it moved are back as the title posed them once the title's next image is \
             drawn, whether that one draws them or not ({SWITCH}=0: as before)"
        );
    });
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Begun {
    back: bool,
    own: bool,
}

pub(super) fn begins() -> Begun {
    static TURNS: Turns = Turns::of(SWITCH);
    Begun { back: asked() && TURNS.on(), own: between::moves_only_its_own() }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Side {
    #[default]
    Without,
    With,
    Across,
}

impl Side {
    pub(super) const ALL: usize = 3;

    pub(super) fn said(self) -> &'static str {
        match self {
            Side::Without => "off",
            Side::With => "on",
            Side::Across => "changed",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Under {
    begun: Begun,
    owes: bool,
    pub(super) side: Side,
}

impl Under {
    pub(super) fn of(begun: Begun, steps: Option<&Steps>) -> Under {
        let own = steps.map_or(begun.own, Steps::only_its_own);
        Under::drawn(asked(), (begun, own), *lock(&BEFORE))
    }

    fn drawn(asked: bool, (begun, own): (Begun, bool), before: Option<Begun>) -> Under {
        let changed = own != begun.own || before.is_some_and(|before| before != begun);
        let side = match own && (begun.back || !asked) {
            _ if changed => Side::Across,
            true => Side::With,
            false => Side::Without,
        };
        Under { begun, owes: begun.back && begun.own && own, side }
    }
}

pub(super) fn leaves(last: Option<(&Last, Under)>) {
    let left = last.filter(|(_, under)| under.owes).and_then(|(last, _)| last.drawn()).map(Drawn::bones_left);
    let left = left.unwrap_or_default();
    if !left.is_empty() {
        says_it_is_on();
    }
    let under = last.map(|(_, under)| under);
    if let Some(under) = under {
        *lock(&BEFORE) = Some(under.begun);
    }
    *lock(&OWED) = (left, under);
}

pub(super) fn begun() -> (Vec<Patch>, Under) {
    let (owed, under) = std::mem::take(&mut *lock(&OWED));
    (owed, under.unwrap_or_else(|| Under::of(begins(), None)))
}

pub(super) fn is_of_a_body(patch: &Patch) -> bool {
    fed_heap::holds(patch.at, patch.was.len() as u64)
}

fn but<'a>(owed: impl Iterator<Item = Patch> + 'a, laid: &'a [Patch]) -> impl Iterator<Item = Patch> + 'a {
    owed.flat_map(|patch| {
        let left = left_of(&patch, &patch.was, laid);
        left.into_iter().map(|(at, was)| Patch { at, was: was.into(), now: was.into() }).collect::<Vec<_>>()
    })
}

pub(super) fn some(owed: &[Patch], told: &[Patch]) -> bool {
    owed.iter().any(|patch| !left_of(patch, &patch.was, told).is_empty())
}

pub(super) fn may_go(patch: &Patch) -> bool {
    !shut::on() || !is_of_a_body(patch) || shut::may_close(patch.at, patch.was.len())
}

pub(super) fn left(owed: &[Patch], told: &[Patch], moved: &[Patch]) -> Vec<Patch> {
    but(but(owed.iter().cloned(), told), moved).collect()
}

pub(super) fn apart_from(told: Vec<Patch>, owed: &[Patch], may_go: impl Fn(&Patch) -> bool) -> (Vec<Patch>, Vec<Patch>) {
    let goes_back = |patch: &Patch| {
        let place = owed.partition_point(|owed| end(owed) <= patch.at);
        let owed = owed.get(place).filter(|owed| patch.stays() && owed.at <= patch.at && end(patch) <= end(owed))?;
        if !may_go(owed) {
            SUMS[NOT_SHUT].fetch_add(1, Relaxed);
            return None;
        }
        let was = &owed.was[(patch.at - owed.at) as usize..][..patch.now.len()];
        (*was == patch.now[..]).then(|| Patch { at: patch.at, was: was.into(), now: was.into() })
    };
    let (mut rest, mut back) = (Vec::with_capacity(told.len()), Vec::new());
    for patch in told {
        match goes_back(&patch) {
            Some(patch) => back.push(patch),
            None => rest.push(patch),
        }
    }
    (rest, back)
}

pub(super) fn drawn_from(
    owed: &[Patch], told: [&[Patch]; 3], drawn: Vec<Range<u64>>, may_go: impl Fn(&Patch) -> bool,
) -> [Vec<Patch>; 2] {
    let drawn = apart(drawn);
    let is_drawn = |patch: &&Patch| {
        let after = drawn.partition_point(|part| part.end <= patch.at);
        drawn.get(after).is_some_and(|part| part.start < end(patch))
    };
    let again = but(but(but(owed.iter().filter(is_drawn).cloned(), told[0]), told[1]), told[2]).collect();
    let again = as_the_title_has_them(again);
    SUMS[DRAWN].fetch_add(again.len() as u64, Relaxed);
    let (shut, open): (Vec<_>, Vec<_>) = again.into_iter().partition(may_go);
    SUMS[NOT_SHUT].fetch_add(open.len() as u64, Relaxed);
    [shut, open]
}

fn apart(mut parts: Vec<Range<u64>>) -> Vec<Range<u64>> {
    parts.sort_unstable_by_key(|part| part.start);
    let mut apart: Vec<Range<u64>> = Vec::with_capacity(parts.len());
    for part in parts {
        match apart.last_mut() {
            Some(last) if part.start <= last.end => last.end = last.end.max(part.end),
            _ => apart.push(part),
        }
    }
    apart
}

fn as_the_title_has_them<P: Borrow<Patch>>(mut owed: Vec<P>) -> Vec<P> {
    let title = Read { tables: &[], copied: &[], told: &[], over: [&[]; 2], filled: &[] };
    let asked: Vec<_> = owed.iter().map(|patch| patch.borrow()).map(|patch| (patch.at, patch.was.len())).collect();
    let mut now = vec![0; asked.iter().map(|(_, len)| len).sum()];
    if owed.is_empty() || !title.all(&asked, &mut now) {
        return Vec::new();
    }
    let mut from = 0;
    owed.retain(|patch| {
        let patch = patch.borrow();
        from += patch.was.len();
        now[from - patch.was.len()..from] == patch.was[..]
    });
    owed
}

pub(super) fn goes_back(host: &Host, number: u64, owed: &[Patch]) -> Option<ID3D12CommandList> {
    if owed.is_empty() {
        return None;
    }
    let since = Instant::now();
    let all = owed.len();
    let owed: Vec<_> = owed.iter().filter(|patch| may_go(patch)).collect();
    SUMS[NOT_SHUT].fetch_add((all - owed.len()) as u64, Relaxed);
    let pages = shut::closes(owed.iter().map(|patch| (patch.at, patch.was.len())), number);
    let (is_shut, all) = (Instant::now(), owed.len());
    let left = as_the_title_has_them(owed);
    SUMS[REFILLED].fetch_add((all - left.len()) as u64, Relaxed);
    let is_read = Instant::now();
    #[cfg(test)]
    ONCE_READ_FOR_TEST.get().into_iter().for_each(|meanwhile| meanwhile());
    let (places, bytes) = (left.len(), left.iter().map(|patch| patch.was.len()).sum::<usize>());
    let mut copies = Copies::default().and_staying(places_of(left.iter().copied()).collect());
    let was = Pieces::of(left.iter().map(|patch| as_posed(patch)), &mut copies, &mut Vec::new())?;
    let Ok(list) = was.copied(host, (number, NAME), &[], Side::With) else {
        SUMS[NO_ROOM].fetch_add(places as u64, Relaxed);
        return None;
    };
    copies.go_up_again();
    let sheets = left.iter().filter(|patch| !is_of_a_body(patch)).count();
    held::goes_back(left);
    let took = [is_shut - since, is_read - is_shut, is_read.elapsed()].map(|took| took.as_nanos() as usize);
    let sums = [(IMAGES, 1), (PLACES, places - sheets), (SHEETS, sheets), (BYTES, bytes), (PAGES, pages)];
    let times = [TO_SHUT, TO_READ, TO_WRITE].into_iter().zip(took);
    sums.into_iter().chain(times).for_each(|(of, many)| _ = SUMS[of].fetch_add(many as u64, Relaxed));
    Some(list)
}

pub(super) fn taken() -> String {
    let [images, places, bytes, drawn, refilled, not_shut, pages, to_shut, to_read, to_write, no_room, sheets] =
        SUMS.each_ref().map(|sum| sum.swap(0, Relaxed));
    if images + drawn + refilled + not_shut + no_room == 0 {
        return String::new();
    }
    let each = |sum: u64| sum as f64 / images.max(1) as f64;
    let us = |sum: u64| each(sum) / 1e3;
    let cloth = if sheets == 0 { String::new() } else { format!(", {sheets} sheets of cloth among them") };
    format!(
        "; the bones it moved back as the title posed them once the title's next image was drawn, {images} times, {:.0} \
         bodies and {:.1} KB each{cloth}, {drawn} more before that image drew them, {refilled} left as the title had written there \
         since, {not_shut} met where the title writes in the card's own memory, {no_room} not for want of room for the list; \
         {:.0} pages of 4 KB{}; {:.1} us \
         to shut them, {:.1} to read them again and {:.1} to write the list, each time ({SWITCH})",
        each(places),
        each(bytes) / 1024.0,
        each(pages),
        shut::taken(),
        us(to_shut),
        us(to_read),
        us(to_write),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(at: u64, len: usize, of: u8) -> Patch {
        Patch { at, was: vec![of; len].into(), now: vec![of; len].into() }
    }

    #[test]
    fn what_was_told_or_moves_again_is_not_put_back() {
        let owed = [patch(100, 40, 1), patch(200, 40, 2), patch(300, 40, 3)];
        let (told, moved) = ([patch(100, 40, 9)], [patch(190, 30, 8), patch(310, 10, 7)]);
        let left: Vec<_> = but(but(owed.iter().cloned(), &told), &moved).collect();
        assert_eq!(left, [patch(220, 20, 2), patch(300, 10, 3), patch(320, 20, 3)]);
        assert!(some(&owed, &told) && !some(&owed[..1], &told));
    }

    #[test]
    fn parts_that_meet_are_one() {
        assert_eq!(apart(vec![40..50, 0..10, 10..12, 5..8, 45..60]), [0..12, 40..60]);
    }

    #[test]
    fn a_body_the_title_wrote_since_stays_as_it_is_there() {
        let memory: Vec<u8> = (0..64).collect();
        let at = memory.as_ptr() as u64;
        let as_it_is = |from: usize| {
            let bytes = memory[from..from + 16].to_vec();
            Patch { at: at + from as u64, was: (&bytes[..]).into(), now: bytes.into() }
        };
        let owed = [as_it_is(0), Patch { was: vec![7; 16].into(), ..as_it_is(16) }, as_it_is(48)];
        assert_eq!(as_the_title_has_them(left(&owed, &[], &[])), [as_it_is(0), as_it_is(48)]);
        let drawn = |may_go: bool| drawn_from(&owed, [&[]; 3], vec![at + 50..at + 52, at + 16..at + 20], |_| may_go);
        let whole = "a part of a body is drawn from there: the whole of it goes back, but not over what the title wrote since";
        assert_eq!(drawn(true), [vec![as_it_is(48)], Vec::new()], "{whole}");
        assert_eq!(drawn(false), [Vec::new(), vec![as_it_is(48)]], "its page cannot be shut");
    }

    #[test]
    fn what_an_image_is_told_of_bones_it_draws_again_goes_back_as_they_were_posed() {
        let stays = |at: u64, of: u8| Patch { was: Default::default(), ..patch(at, 40, of) };
        let owed = [patch(100, 40, 1), patch(200, 80, 2)];
        let told = vec![stays(100, 1), patch(120, 8, 4), stays(240, 2), stays(260, 2), stays(400, 5)];
        let (rest, back) = apart_from(told.clone(), &owed, |_| true);
        assert_eq!(back, [patch(100, 40, 1), patch(240, 40, 2)]);
        assert_eq!(rest, [told[1].clone(), told[3].clone(), told[4].clone()]);
        let written_since = vec![stays(100, 1), stays(200, 7)];
        let (rest, back) = apart_from(written_since.clone(), &owed, |_| true);
        assert_eq!((rest, back), (written_since[1..].to_vec(), vec![patch(100, 40, 1)]), "the later pose is the one told");
        let (rest, back) = apart_from(told.clone(), &owed, |owed| owed.at != 200);
        assert_eq!((rest, back), (told[1..].to_vec(), vec![patch(100, 40, 1)]), "its page cannot be shut: told as before");
        assert_eq!(apart_from(told.clone(), &[], |_| true), (told, Vec::new()), "nothing is owed: all is told as it was");
    }

    #[test]
    fn an_image_that_began_under_the_former_setting_ends_under_it() {
        let (on, off) = (Begun { back: true, own: true }, Begun::default());
        let drawn = |begun: Begun, own: bool, before: Begun| {
            let under = Under::drawn(true, (begun, own), Some(before));
            (under.owes, under.side)
        };
        assert_eq!([drawn(on, true, on), drawn(off, false, off)], [(true, Side::With), (false, Side::Without)]);
        assert_eq!([drawn(on, true, off), drawn(off, false, on)], [(true, Side::Across), (false, Side::Across)]);
        assert_eq!([drawn(on, false, on), drawn(off, true, off)], [(false, Side::Across); 2], "it changed on the way");
        let [back, own] = [Begun { back: true, own: false }, Begun { back: false, own: true }];
        assert_eq!([drawn(back, false, back), drawn(own, true, own)], [(false, Side::Without); 2], "one of the two is off");
        let alone = |own: bool| Under::drawn(false, (Begun { back: false, own }, own), None);
        assert_eq!([true, false].map(|own| alone(own).side), [Side::With, Side::Without], "only the other one is asked for");
    }
}
