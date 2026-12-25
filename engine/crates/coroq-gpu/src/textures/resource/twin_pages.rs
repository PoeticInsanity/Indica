// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Resource};

use crate::memory::sparse::{Class, Span, Sparse};
use crate::submission::barriers::{LAYOUT_UNDEFINED, WHOLE, unordered_layout};
use crate::submission::keep_contents::FLAG_DISCARD;

const MOST_PARTS: u32 = u64::BITS;
const KEPT_FOR_MS: u64 = 10_000;

fn on_from(setting: Option<&str>, up_to_ten_gb: bool) -> bool {
    match setting.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => up_to_ten_gb,
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let setting = std::env::var("COROQ_TWIN_PAGES").ok();
        let up_to_ten_gb = crate::memory::card_budget::up_to_ten_gb();
        let on = on_from(setting.as_deref(), up_to_ten_gb);
        tracing::info!(
            on,
            asked = setting,
            up_to_ten_gb,
            "depth twins: their memory is {} (COROQ_TWIN_PAGES: 1 on every card, 0 on none; unless set, on cards up to \
             10 GB)",
            if on {
                "taken from shared pages while the title writes through them, and given back 10 s after, a few twins at each \
                 submission (COROQ_TWIN_PAGES_BACK: 8 unless set, 0 all of them at once)"
            } else {
                "kept for as long as the depth texture lives"
            },
        );
        on
    })
}

fn parts_of(sub: [u32; 6], [mips, slices]: [u32; 2]) -> u64 {
    let every = u64::MAX >> (MOST_PARTS - mips * slices);
    let bit = |mip: u32, slice: u32| 1u64 << (mip + slice * mips);
    match sub {
        [u32::MAX, 0, ..] => every,
        [index, 0, ..] if index < mips * slices => 1 << index,
        [_, 0, ..] => 0,
        [mip, count, slice, across, ..] => (slice..slice.saturating_add(across).min(slices))
            .flat_map(|slice| (mip..mip.saturating_add(count).min(mips)).map(move |mip| (mip, slice)))
            .fold(0, |parts, (mip, slice)| parts | bit(mip, slice)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Into,
    IntoAsItWas,
    OutOf,
}

pub(crate) fn entry([from, to]: [u32; 2], flags: u32) -> Option<Entry> {
    match (unordered_layout(from), unordered_layout(to)) {
        (false, true) if from == LAYOUT_UNDEFINED && flags & FLAG_DISCARD == 0 => Some(Entry::IntoAsItWas),
        (false, true) => Some(Entry::Into),
        (true, false) if to != LAYOUT_UNDEFINED => Some(Entry::OutOf),
        (false, false) if from == LAYOUT_UNDEFINED => Some(Entry::OutOf),
        _ => None,
    }
}

struct Open<P> {
    parts: u64,
    pages: Option<P>,
    left_at: Option<u64>,
    takes: u64,
    unfilled: u64,
}

impl<P> Default for Open<P> {
    fn default() -> Self {
        Self { parts: 0, pages: None, left_at: None, takes: 0, unfilled: 0 }
    }
}

impl<P> Open<P> {
    fn taken(&mut self, fresh: bool) {
        if fresh {
            self.takes += 1;
            self.unfilled = u64::MAX;
        }
    }

    fn fills(&mut self, parts: u64) -> bool {
        let gone = self.takes > 1 && self.unfilled & parts != 0;
        self.unfilled &= !parts;
        gone
    }

    fn enters(&mut self, parts: u64, pages: impl FnOnce() -> Option<P>) {
        self.parts |= parts;
        self.left_at = None;
        if self.pages.is_none() {
            self.pages = pages();
        }
    }

    fn leaves(&mut self, parts: u64, now: u64) -> bool {
        self.parts &= !parts;
        let left = self.parts == 0 && self.pages.is_some() && self.left_at.is_none();
        if left {
            self.left_at = Some(now);
        }
        left
    }

    fn gives_back(&mut self, left_at: u64) -> Option<P> {
        if self.left_at != Some(left_at) {
            return None;
        }
        self.left_at = None;
        self.pages.take()
    }
}

pub(crate) struct Pages {
    memory: Arc<Sparse>,
    shape: [u32; 2],
    open: Mutex<Open<Span>>,
}

static LEFT: Mutex<VecDeque<(u64, Weak<Pages>)>> = Mutex::new(VecDeque::new());

fn lock<T>(of: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Pages {
    pub(super) fn make(
        desc: &D3D12_RESOURCE_DESC,
        state: D3D12_RESOURCE_STATES,
        open: bool,
    ) -> Option<(ID3D12Resource, Arc<Pages>)> {
        let shape = [u32::from(desc.MipLevels), u32::from(desc.DepthOrArraySize)];
        if !on() || !(1..=MOST_PARTS).contains(&(shape[0] * shape[1])) {
            return None;
        }
        let memory = Sparse::texture(desc, state, Class::DepthTwins)?;
        COUNT[MADE].fetch_add(1, Relaxed);
        COUNT[WHOLE_BYTES].fetch_add(memory.size(), Relaxed);
        let pages = Arc::new(Pages { memory, shape, open: Mutex::default() });
        if open {
            pages.moves(WHOLE, Entry::Into);
        }
        (!open || pages.held() != 0).then(|| (pages.memory.resource().clone(), pages))
    }

    fn take(&self, open: &mut Open<Span>) -> Option<Span> {
        let pages = self.memory.whole();
        open.taken(pages.as_ref().is_some_and(Span::fresh));
        pages
    }

    pub(crate) fn for_a_list(&self) -> Option<Span> {
        self.take(&mut lock(&self.open))
    }

    pub(crate) fn recorded(&self, sub: [u32; 6], entry: Entry, can_bring_back: bool) -> (Option<Span>, bool) {
        if entry == Entry::OutOf {
            return (None, false);
        }
        let mut open = lock(&self.open);
        let pages = self.take(&mut open);
        let gone = open.fills(parts_of(sub, self.shape)) && entry == Entry::IntoAsItWas;
        COUNT[AS_IT_WAS].fetch_add(u64::from(entry == Entry::IntoAsItWas), Relaxed);
        COUNT[if can_bring_back { BROUGHT_BACK } else { LOST }].fetch_add(u64::from(gone), Relaxed);
        (pages, gone && can_bring_back)
    }

    pub(crate) fn moves(self: &Arc<Self>, sub: [u32; 6], entry: Entry) {
        let parts = parts_of(sub, self.shape);
        let mut open = lock(&self.open);
        if entry == Entry::OutOf {
            let now = crate::host::now_ms();
            let left = open.leaves(parts, now);
            drop(open);
            if left {
                lock(&LEFT).push_back((now, Arc::downgrade(self)));
            }
            return;
        }
        let pages = if open.pages.is_none() { self.take(&mut open) } else { None };
        open.enters(parts, || pages);
    }

    pub(super) fn held(&self) -> u64 {
        self.memory.held()
    }

    pub(crate) fn open(&self) -> bool {
        lock(&self.open).parts != 0
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        COUNT[MADE].fetch_sub(1, Relaxed);
        COUNT[WHOLE_BYTES].fetch_sub(self.memory.size(), Relaxed);
    }
}

pub(crate) fn second() {
    give_back(crate::host::now_ms().saturating_sub(KEPT_FOR_MS));
}

pub(crate) fn give_back(due: u64) {
    loop {
        let next = {
            let mut left = lock(&LEFT);
            if left.front().is_none_or(|&(at, _)| at > due) {
                return;
            }
            left.pop_front()
        };
        if let Some((at, pages)) = next
            && let Some(pages) = pages.upgrade()
        {
            let back = lock(&pages.open).gives_back(at);
            drop(back);
        }
    }
}

const MADE: usize = 0;
const WHOLE_BYTES: usize = 1;
const AS_IT_WAS: usize = 2;
const BROUGHT_BACK: usize = 3;
const LOST: usize = 4;

static COUNT: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

pub(crate) fn text() -> String {
    let [made, whole, as_it_was, brought_back, lost] = COUNT.each_ref().map(|n| n.load(Relaxed));
    if made == 0 {
        return String::new();
    }
    let [held, most, maps] = crate::memory::sparse::held(Class::DepthTwins);
    format!(
        "; {made} twins on shared pages: {} MB held now in {} MB of heaps, {} MB at the most, {} MB had each kept its \
         own, mapped {maps} times; {as_it_was} times the title went on from UNDEFINED with what a twin held, whose \
         pages had gone back {brought_back} times when the depth texture gave it again, {lost} when it could not",
        held >> 20,
        crate::memory::heaps::made_of(crate::memory::heaps::Kind::CardTextureTiles) >> 20,
        most >> 20,
        whole >> 20
    )
}

#[cfg(test)]
mod tests;
