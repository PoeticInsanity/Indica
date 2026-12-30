// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_PREDICATION_OP_EQUAL_ZERO, D3D12_RESOURCE_DESC, ID3D12GraphicsCommandList7, ID3D12Resource,
};
use windows::core::Interface;

use super::carried::{IN_THE_MIDDLE, IN_THE_TITLE_S};
use super::still::{self, Word};
use super::{histories, lock};
use crate::host::{FastMap, HostList};
use crate::memory::card_budget;
use crate::memory::shadow::Shadow;
use crate::submission::barriers::{LAYOUT_COPY_DEST, LAYOUT_COPY_SOURCE, TextureBarrier, WHOLE, record_on};
use crate::submission::draw::Writer;
use crate::submission::keep_contents::onto;
use crate::textures::resource::HostTexture;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_SHARED";
const SAID: u64 = 48;
pub(super) type Families = u16;

const EVERY_IMAGE: Families = 1 << (Families::BITS - 1);
const UNORDERED_ACCESS: u32 = 0x8;

static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static SPARE: Mutex<Vec<Spare>> = Mutex::new(Vec::new());
#[cfg(test)]
pub(crate) static GIVES_NOTHING_BACK_FOR_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Copy)]
enum Count {
    Followed,
    Moved,
    MovedBytes,
    Aside,
    AsideBytes,
    Refused,
}

fn count(what: Count, by: u64) {
    COUNTS[what as usize].fetch_add(by, Ordering::Relaxed);
}

pub(crate) fn asked_for() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| asked_by(std::env::var(SWITCH).ok().as_deref()))
}

fn asked_by(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub(crate) fn follows() -> bool {
    asked_for() && super::asked() && card_budget::pool_shared() == Some(true)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Class {
    reads: Families,
    leaves: Families,
    alike: bool,
}

impl Class {
    pub(crate) const RUNS_AGAIN: Class = Class { reads: EVERY_IMAGE, leaves: 0, alike: false };

    pub(super) const fn left_out(with: u8) -> Class {
        Class { reads: 0, leaves: 1 << with, alike: false }
    }

    pub(super) const fn may_be_left_out(with: u8) -> Class {
        Class { reads: 1 << with, leaves: 1 << with, alike: false }
    }

    pub(super) const fn comes_out_the_same(left_out: bool, with: u8) -> Class {
        Class { reads: EVERY_IMAGE, leaves: if left_out { 1 << with } else { 0 }, alike: true }
    }

    fn leaves_of_a_texture(self) -> Families {
        if self.alike { 0 } else { self.leaves }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Seen {
    leaves: Families,
    read: Families,
    written: bool,
    first: bool,
    back: bool,
    lasting: bool,
    needs: bool,
}

fn misses(leaves: Families, read: Families) -> bool {
    let by_a_family = |family: u32| read & 1 << family != 0 && leaves & !(1 << family) != 0;
    leaves != 0 && (read & EVERY_IMAGE != 0 || (0..Families::BITS - 1).any(by_a_family))
}

impl Seen {
    fn reads(&mut self, by: Families, as_it_was: bool) {
        self.first |= as_it_was && by != 0 && !self.written;
        self.needs |= misses(self.leaves, by);
        if !self.back {
            self.read |= by;
        }
    }

    fn reads_at_any_time(&mut self) {
        self.reads(EVERY_IMAGE, false);
        self.lasting = true;
    }

    fn writes(&mut self, leaves: Families) {
        self.written = true;
        self.leaves |= leaves;
        self.needs |= self.lasting && leaves != 0;
    }

    fn comes_back(&mut self) {
        (self.leaves, self.back) = (0, true);
    }

    fn then(self, after: Seen) -> Seen {
        Seen {
            leaves: if after.back { after.leaves } else { self.leaves | after.leaves },
            read: self.read | if self.back { 0 } else { after.read },
            written: self.written | after.written,
            first: self.first | (after.first && !self.written),
            back: self.back | after.back,
            lasting: self.lasting | after.lasting,
            needs: self.needs | after.needs | misses(self.leaves, after.read),
        }
    }
}

#[derive(Clone)]
enum Member {
    Buffer(Arc<Shadow>),
    Texture(Arc<HostTexture>),
}

#[derive(Default)]
pub(in crate::host) struct Followed {
    members: FastMap<usize, (Member, Seen)>,
    unknown: bool,
}

impl Followed {
    fn seen(&mut self, at: usize, member: impl FnOnce() -> Member) -> &mut Seen {
        &mut self.members.entry(at).or_insert_with(|| (member(), Seen::default())).1
    }

    pub(super) fn then(&mut self, after: &mut Followed) {
        self.unknown |= std::mem::take(&mut after.unknown);
        for (at, (member, seen)) in after.members.drain() {
            let before = self.seen(at, || member);
            *before = before.then(seen);
        }
    }

    pub(in crate::host) fn clear(&mut self) {
        self.members.clear();
        self.unknown = false;
    }
}

impl HostList {
    fn follows_buffer(&self, copy: &Arc<Shadow>, note: impl FnOnce(&mut Seen)) {
        let mut work = self.deferred();
        note(work.followed.seen(Arc::as_ptr(copy) as usize, || Member::Buffer(copy.clone())));
    }

    fn follows_texture(&self, copy: &Arc<HostTexture>, note: impl FnOnce(&mut Seen)) {
        let mut work = self.deferred();
        note(work.followed.seen(Arc::as_ptr(copy) as usize, || Member::Texture(copy.clone())));
    }

    #[inline]
    pub(crate) fn follows_a_hold(&self, copy: &Arc<Shadow>) {
        if still::shares_the_memory_of_others(copy) && follows() {
            let by = Writer::now().class.reads;
            self.follows_buffer(copy, |seen| seen.reads(by, false));
        }
    }

    pub(crate) fn follows_a_read(&self, copy: &Arc<Shadow>) {
        if still::shares_the_memory_of_others(copy) && follows() {
            let by = Writer::now().class.reads;
            self.follows_buffer(copy, |seen| seen.reads(by, true));
        }
    }

    pub(crate) fn follows_a_copy_of(&self, copy: &Arc<Shadow>) {
        if still::shares_the_memory_of_others(copy) && follows() {
            self.follows_buffer(copy, |seen| seen.reads(EVERY_IMAGE, true));
        }
    }

    pub(crate) fn follows_reads_at_any_time(&self, copies: &[(Arc<Shadow>, u64, u64)]) {
        if follows() {
            for (copy, ..) in copies.iter().filter(|(copy, ..)| still::shares_the_memory_of_others(copy)) {
                self.follows_buffer(copy, Seen::reads_at_any_time);
            }
        }
    }

    pub(in crate::host) fn follows_a_store(&self, copy: &Arc<Shadow>) {
        if still::shares_the_memory_of_others(copy) && follows() {
            let leaves = Writer::now().class.leaves;
            self.follows_buffer(copy, |seen| seen.writes(leaves));
            if leaves != 0 && copy.is_filled_once_from_now_on() {
                self.deferred().followed.unknown = true;
            }
        }
    }

    #[inline]
    pub(in crate::host) fn follows_a_use(&self, copy: &Arc<HostTexture>, wanted: u32, writes: bool) {
        if copy.shared() && follows() && still::shares_its_memory(copy) {
            self.follows_what_is_used(copy, wanted, writes);
        }
    }

    fn follows_what_is_used(&self, copy: &Arc<HostTexture>, wanted: u32, writes: bool) {
        let class = Writer::now().class;
        if !writes {
            self.follows_texture(copy, |seen| seen.reads(class.reads, true));
            return;
        }
        let leaves = class.leaves_of_a_texture();
        self.follows_texture(copy, |seen| {
            if wanted == UNORDERED_ACCESS {
                seen.reads(class.reads, false);
            }
            seen.writes(leaves);
        });
        self.follows_what_is_left(copy, leaves);
    }

    fn follows_what_is_left(&self, copy: &Arc<HostTexture>, leaves: Families) {
        if leaves != 0 && copy.is_filled_once_from_now_on() {
            self.deferred().followed.unknown = true;
        }
    }

    pub(super) fn follows_what_is_filled_once(&self, copy: &Arc<HostTexture>, with: u8) {
        if follows() && still::shares_its_memory(copy) {
            self.follows_texture(copy, |seen| seen.writes(1 << with));
            self.follows_what_is_left(copy, 1 << with);
        }
    }

    pub(super) fn follows_what_is_carried(&self, textures: &[usize]) {
        if follows() {
            let mut work = self.deferred();
            for at in textures {
                if let Some((_, seen)) = work.followed.members.get_mut(at) {
                    seen.comes_back();
                }
            }
        }
    }

    fn left_in(&self, copy: &Arc<HostTexture>) -> Option<Word> {
        let leaves = self.deferred().followed.members.get(&(Arc::as_ptr(copy) as usize))?.1.leaves;
        still::left_out_with(leaves)
    }
}

pub(crate) fn asks_each_time(filled_once: bool) -> bool {
    filled_once && follows()
}

type Shape = (i32, u64, u32, u16, u16, i32, u32);

fn shape_of(desc: &D3D12_RESOURCE_DESC) -> Shape {
    let D3D12_RESOURCE_DESC { Dimension, Width, Height, DepthOrArraySize, MipLevels, Format, SampleDesc, .. } = *desc;
    (Dimension.0, Width, Height, DepthOrArraySize, MipLevels, Format.0, SampleDesc.Count)
}

struct Spare(Shape, ID3D12Resource);

unsafe impl Send for Spare {}

struct Lent(Option<Spare>);

impl Drop for Lent {
    fn drop(&mut self) {
        lock(&SPARE).extend(self.0.take());
    }
}

fn lent(texture: &HostTexture) -> Option<Lent> {
    let shape = shape_of(&unsafe { texture.texture.GetDesc() });
    {
        let mut spare = lock(&SPARE);
        if let Some(at) = spare.iter().position(|spare| spare.0 == shape) {
            return Some(Lent(Some(spare.swap_remove(at))));
        }
    }
    let made = histories::made_like(crate::host::host()?, texture, ("of what shares its memory and is filled in the title's image only", SWITCH))?;
    count(Count::Aside, 1);
    count(Count::AsideBytes, texture.host_bytes());
    Some(Lent(Some(Spare(shape, made))))
}

pub(crate) struct Aside {
    texture: Arc<HostTexture>,
    layout: u32,
    word: Word,
}

pub(crate) fn keeps_aside<'a>(
    list: &HostList,
    turned: impl Iterator<Item = (&'a Arc<HostTexture>, [u32; 6], u32)>,
) -> Vec<Aside> {
    let mut aside = Vec::<Aside>::new();
    for (texture, sub, layout) in turned.filter(|(texture, ..)| texture.goes_aside()) {
        if !is_whole(sub, texture.shape()) || aside.iter().any(|one| Arc::ptr_eq(&one.texture, texture)) {
            continue;
        }
        if let Some(word) = list.left_in(texture) {
            aside.push(Aside { texture: texture.clone(), layout, word });
        }
    }
    aside
}

fn is_whole(sub: [u32; 6], shape: [u32; 3]) -> bool {
    let all = shape.map(|side| side.max(1));
    if sub[1] == 0 {
        return sub[0] == WHOLE[0] || all == [1; 3];
    }
    (0..3).all(|n| sub[2 * n] == 0 && sub[2 * n + 1] >= all[n])
}

impl Aside {
    pub(crate) fn goes(self, list: &HostList) {
        let Some(lent) = lent(&self.texture) else { return };
        let Some(Spare(_, copy)) = lent.0.as_ref() else { return };
        let (copy, texture, layout, word) = (copy.clone(), self.texture.texture.clone(), self.layout, self.word);
        list.follows_texture(&self.texture, Seen::comes_back);
        list.hold(Box::new(lent));
        list.list.call(move |list| kept_and_given_back(list, [&texture, &copy], layout, word));
    }
}

fn kept_and_given_back(list: &ID3D12GraphicsCommandList7, [texture, copy]: [&ID3D12Resource; 2], layout: u32, word: Word) {
    let turned = |of: &ID3D12Resource, from: u32, to: u32| -> Option<TextureBarrier> {
        (from != to).then(|| onto(of.as_raw(), WHOLE, from, to, 0))
    };
    let turns = |all: [Option<TextureBarrier>; 2]| {
        let all: Vec<TextureBarrier> = all.into_iter().flatten().collect();
        if !all.is_empty() {
            record_on(list, &[], &all);
        }
    };
    turns([turned(texture, layout, LAYOUT_COPY_SOURCE), None]);
    unsafe {
        list.SetPredication(word.buffer(), word.offset(), IN_THE_TITLE_S);
        list.CopyResource(copy, texture);
    }
    turns([turned(texture, LAYOUT_COPY_SOURCE, LAYOUT_COPY_DEST), turned(copy, LAYOUT_COPY_DEST, LAYOUT_COPY_SOURCE)]);
    unsafe {
        list.SetPredication(word.buffer(), word.offset(), IN_THE_MIDDLE);
        if !gives_nothing_back() {
            list.CopyResource(texture, copy);
        }
        list.SetPredication(None::<&ID3D12Resource>, 0, D3D12_PREDICATION_OP_EQUAL_ZERO);
    }
    turns([turned(texture, LAYOUT_COPY_DEST, layout), turned(copy, LAYOUT_COPY_SOURCE, LAYOUT_COPY_DEST)]);
}

fn gives_nothing_back() -> bool {
    #[cfg(test)]
    return GIVES_NOTHING_BACK_FOR_TEST.load(Ordering::Relaxed);
    #[cfg(not(test))]
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Judged {
    pub(super) fits: bool,
    pub(super) reads_the_last: bool,
}

pub(super) fn judged(followed: Followed) -> Judged {
    let mut judged = Judged { fits: !followed.unknown, reads_the_last: false };
    COUNTS[Count::Followed as usize].store(followed.members.len() as u64, Ordering::Relaxed);
    for (member, seen) in followed.members.into_values() {
        let first = seen.first && seen.written;
        if !(seen.needs || first) {
            continue;
        }
        judged.fits = false;
        match &member {
            Member::Buffer(copy) => {
                let (start, bytes) = copy.range();
                if crate::memory::alias_pool::unwritten::keep_apart(start, bytes) {
                    count(Count::Moved, 1);
                    count(Count::MovedBytes, bytes);
                }
            }
            Member::Texture(copy) => {
                judged.reads_the_last |= first;
                let again = seen.needs && !copy.goes_aside_from_now_on();
                if first || again {
                    said(copy, first);
                }
            }
        }
    }
    count(Count::Refused, u64::from(!judged.fits));
    judged
}

fn said(copy: &HostTexture, first: bool) {
    static SO_FAR: AtomicU64 = AtomicU64::new(0);
    if !copy.is_said_to_stay() && SO_FAR.fetch_add(1, Ordering::Relaxed) < SAID {
        let desc = unsafe { copy.texture.GetDesc() };
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: it would read a texture of {}x{}x{}, {} levels, format {}, whose memory others share, {} \
             ({SWITCH}; the first {SAID} are said)",
            desc.Width,
            desc.Height,
            desc.DepthOrArraySize,
            desc.MipLevels,
            desc.Format.0,
            if first { "as the image before left it" } else { "and which could not be kept aside where the title ends writing it" }
        );
    }
}

pub(super) fn taken() -> String {
    if !follows() {
        return String::new();
    }
    let at = |of: Count| COUNTS[of as usize].load(Ordering::Relaxed);
    let refused = COUNTS[Count::Refused as usize].swap(0, Ordering::Relaxed);
    format!(
        "; {} that share their memory followed, {} buffers of {} MB given memory of their own, {} copies of {} MB for \
         textures kept aside, {refused} images left out for one that was not yet",
        at(Count::Followed),
        at(Count::Moved),
        at(Count::MovedBytes) >> 20,
        at(Count::Aside),
        at(Count::AsideBytes) >> 20
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: Class = Class::left_out(0);
    const POSED: Class = Class::may_be_left_out(3);
    const LIGHT: Class = Class::may_be_left_out(4);
    const EVERY: Class = Class::RUNS_AGAIN;

    #[derive(Clone, Copy)]
    enum Does {
        Reads(Class),
        Writes(Class),
        Holds,
        Back,
    }
    use Does::{Back, Holds, Reads, Writes};

    fn after(all: &[Does]) -> Seen {
        let mut seen = Seen::default();
        for does in all {
            match does {
                Reads(by) => seen.reads(by.reads, true),
                Writes(by) => seen.writes(by.leaves),
                Holds => seen.reads_at_any_time(),
                Back => seen.comes_back(),
            }
        }
        seen
    }

    const CASES: [(&[Does], bool, bool); 14] = [
        (&[Writes(IMAGE), Reads(EVERY)], true, false),
        (&[Writes(IMAGE), Reads(IMAGE)], false, false),
        (&[Writes(IMAGE), Reads(IMAGE), Reads(EVERY)], true, false),
        (&[Writes(EVERY), Reads(EVERY)], false, false),
        (&[Reads(EVERY), Writes(IMAGE)], false, true),
        (&[Reads(IMAGE), Writes(IMAGE)], false, false),
        (&[Writes(IMAGE), Reads(LIGHT)], true, false),
        (&[Writes(LIGHT), Reads(LIGHT)], false, false),
        (&[Writes(LIGHT), Reads(POSED)], true, false),
        (&[Writes(LIGHT), Back, Reads(EVERY)], false, false),
        (&[Writes(IMAGE), Back, Reads(EVERY), Writes(IMAGE), Reads(EVERY)], true, false),
        (&[Holds, Writes(IMAGE)], true, false),
        (&[Writes(EVERY), Writes(IMAGE), Writes(EVERY), Reads(EVERY)], true, false),
        (&[Writes(EVERY), Reads(EVERY), Writes(IMAGE)], false, false),
    ];

    #[test]
    fn what_the_image_in_the_middle_would_miss_is_found_in_the_order_of_the_title() {
        for (n, (all, needs, first)) in CASES.into_iter().enumerate() {
            let seen = after(all);
            assert_eq!((seen.needs, seen.first), (needs, first), "{n}");
        }
    }

    #[test]
    fn lists_put_one_after_the_other_say_what_one_list_would() {
        for (n, (all, needs, first)) in CASES.into_iter().enumerate() {
            if matches!(all[0], Holds) {
                continue;
            }
            for cut in 0..=all.len() {
                let (one, other) = all.split_at(cut);
                let seen = after(one).then(after(other));
                assert_eq!((seen.needs, seen.first), (needs, first), "{n}, cut at {cut}");
            }
        }
    }

    #[test]
    fn a_barrier_is_whole_when_it_names_every_part() {
        assert!(is_whole(WHOLE, [4, 1, 1]) && is_whole([0, 0, 0, 0, 0, 0], [1, 1, 1]) && is_whole([0, 4, 0, 2, 0, 1], [4, 2, 1]));
        assert!(!is_whole([0, 0, 0, 0, 0, 0], [4, 1, 1]) && !is_whole([1, 3, 0, 2, 0, 1], [4, 2, 1]) && !is_whole([0, 4, 0, 1, 0, 1], [4, 2, 1]));
    }

    #[test]
    fn it_is_asked_for_by_name_only() {
        assert_eq!([None, Some(""), Some("0"), Some("on"), Some(" 1 ")].map(asked_by), [false, false, false, false, true]);
    }
}
