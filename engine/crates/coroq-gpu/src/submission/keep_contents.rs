// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod announced;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::diag::turns::Turns;
use crate::memory::alias_pool::seats::{self, Said, Seat};
use crate::submission::barriers::{
    ACCESS_COMMON, ACCESS_NO_ACCESS, GlobalBarrier, LAYOUT_COMMON, LAYOUT_UNDEFINED, ORDER_ALL, SYNC_ALL, SYNC_NONE,
    SYNC_SPLIT, TextureBarrier, WHOLE,
};

pub(crate) const FLAG_DISCARD: u32 = 0x1;
const FLAG_SCOPED: u32 = 1 << 31;
const SCOPE: &str = "COROQ_KEEP_TITLE_SCOPE";

fn forced() -> Option<bool> {
    static ASKED: OnceLock<Option<bool>> = OnceLock::new();
    *ASKED.get_or_init(|| asked(std::env::var("COROQ_KEEP_CONTENTS").ok().as_deref()))
}

pub(crate) fn on() -> bool {
    let on = forced() != Some(false);
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| match (forced(), everyone()) {
        (Some(false), _) => tracing::info!(
            "COROQ_KEEP_CONTENTS=0: the title's barriers to and from UNDEFINED pass unchanged (the driver may throw \
             the contents away)"
        ),
        (_, true) => tracing::info!(
            "contents kept at the title's barriers to and from UNDEFINED, as on the console ({}): from the layout the \
             range is in, without the discard; not the alias pool's shared copies",
            if forced().is_some() { "COROQ_KEEP_CONTENTS=1" } else { "the alias pool not shared; COROQ_KEEP_CONTENTS=0 turns it off" }
        ),
        (_, false) => tracing::info!(
            "contents kept at the title's barriers to and from UNDEFINED for the textures the title reads and writes in \
             place (crate::memory::alias_pool::rules): the alias pool's host copies share memory, the others pass \
             unchanged (COROQ_KEEP_CONTENTS=1 keeps every copy of its own, =0 none)"
        ),
    });
    on
}

fn title_scope() -> bool {
    static TURNS: Turns = Turns::of(SCOPE);
    scope_asked() && TURNS.on()
}

fn scope_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = scoped_of(std::env::var(SCOPE).ok().as_deref());
        tracing::info!(
            on,
            "contents kept at the title's barriers: a texture taken into use {} (COROQ_KEEP_TITLE_SCOPE: off by default, \
             1 on)",
            if on {
                "waits for what the title asks, and for all earlier work where it was let go in the same submission"
            } else {
                "waits for all earlier work"
            }
        );
        on
    })
}

fn scoped_of(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1" | "on" | "true"))
}

pub(crate) fn drops_idle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = scope_asked() || asked(std::env::var("COROQ_DROP_IDLE_BARRIERS").ok().as_deref()) != Some(false);
        tracing::info!(
            on,
            "contents kept at the title's barriers: a texture let go with no wait and no change of layout {} \
             (COROQ_DROP_IDLE_BARRIERS: on by default, 0 off)",
            if on { "makes no barrier" } else { "still makes a barrier" }
        );
        on
    })
}

pub(crate) fn everyone() -> bool {
    forced() == Some(true) || !crate::memory::card_budget::share_pool()
}

pub(crate) fn keeps_copy(
    copy: &crate::textures::resource::HostTexture,
    layout: [u32; 2],
    flags: u32,
    key: impl FnOnce() -> Option<crate::memory::alias_pool::rules::Key>,
    what: impl FnOnce() -> String,
) -> bool {
    if everyone() || copy.keeper() {
        return true;
    }
    let touch = crate::memory::alias_pool::rules::Touch::of_barrier(layout, flags);
    if !crate::memory::alias_pool::rules::takes_at_barrier(touch, flags & FLAG_DISCARD != 0) || !copy.mark_keeper() {
        return false;
    }
    if copy.shared() {
        crate::memory::alias_pool::rules::learn(key());
        crate::memory::alias_pool::rules::missed(what);
    } else {
        crate::memory::alias_pool::rules::found_later(what);
    }
    true
}

fn asked(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("0") => Some(false),
        Some("1") => Some(true),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Left {
    Shared,
    Twinned,
    Undefined,
    Mixed,
    Used,
    Unkept,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Candidate {
    No,
    Out,
    Into,
    Left(Left),
}

pub(crate) fn candidate(layout: [u32; 2], twinned: bool, shared: bool, kept: bool) -> Candidate {
    let (from, to) = (layout[0] == LAYOUT_UNDEFINED, layout[1] == LAYOUT_UNDEFINED);
    if from == to {
        Candidate::No
    } else if shared {
        Candidate::Left(Left::Shared)
    } else if twinned {
        Candidate::Left(Left::Twinned)
    } else if !kept {
        Candidate::Left(Left::Unkept)
    } else if from {
        Candidate::Out
    } else {
        Candidate::Into
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    Nothing,
    In(u32),
    Mixed,
}

pub(crate) fn subresources(shape: [u32; 3], sub: [u32; 6]) -> Vec<u32> {
    let [mips, slices, planes] = shape.map(|n| n.max(1));
    let all = mips * slices * planes;
    if sub[1] == 0 {
        return if sub[0] == u32::MAX {
            (0..all).collect()
        } else if sub[0] < all {
            vec![sub[0]]
        } else {
            Vec::new()
        };
    }
    let mut named = Vec::new();
    for plane in sub[4]..sub[4].saturating_add(sub[5]).min(planes) {
        for slice in sub[2]..sub[2].saturating_add(sub[3]).min(slices) {
            for mip in sub[0]..sub[0].saturating_add(sub[1]).min(mips) {
                named.push(mip + slice * mips + plane * mips * slices);
            }
        }
    }
    named
}

pub(crate) struct Earlier<'a> {
    copy: &'a std::sync::Arc<crate::textures::resource::HostTexture>,
    seat: Option<&'a Seat>,
    stated: Vec<([u32; 6], u32)>,
    lost: bool,
}

impl<'a> Earlier<'a> {
    pub(crate) fn of(copy: &'a std::sync::Arc<crate::textures::resource::HostTexture>) -> Self {
        Self { copy, seat: copy.seat().filter(|_| copy.keeps_on_shared_pages()), stated: Vec::new(), lost: false }
    }

    pub(crate) fn add(
        &mut self,
        other: &std::sync::Arc<crate::textures::resource::HostTexture>,
        sub: [u32; 6],
        layout: u32,
        said: Said,
    ) {
        if std::sync::Arc::ptr_eq(other, self.copy) {
            self.lost &= !said.taken;
            if !self.lost {
                self.stated.push((sub, layout));
            }
        } else if said.written && other.seat().zip(self.seat).is_some_and(|(other, seat)| other.covers(seat)) {
            self.stated.push((WHOLE, LAYOUT_UNDEFINED));
            self.lost = true;
        }
    }

    pub(crate) fn stated(self) -> Vec<([u32; 6], u32)> {
        self.stated
    }
}

pub(crate) fn known(shape: [u32; 3], sub: [u32; 6], earlier: &[([u32; 6], u32)]) -> Known {
    if earlier.is_empty() {
        return Known::Nothing;
    }
    let mut first: Option<Option<u32>> = None;
    for index in subresources(shape, sub) {
        let here = earlier.iter().rev().find(|&&(s, _)| crate::host::range_names(s, shape, index)).map(|&(_, layout)| layout);
        match first {
            None => first = Some(here),
            Some(seen) if seen == here => {}
            Some(_) => return Known::Mixed,
        }
    }
    match first {
        Some(None) => Known::Nothing,
        Some(Some(layout)) => Known::In(layout),
        None => Known::Mixed,
    }
}

fn layout_of(pieces: &[([u32; 6], u32)], shape: [u32; 3], index: u32) -> u32 {
    pieces.iter().find(|&&(s, _)| crate::host::range_names(s, shape, index)).map_or(LAYOUT_COMMON, |&(_, layout)| layout)
}

pub(crate) fn at_start(shape: [u32; 3], sub: [u32; 6], pieces: &[([u32; 6], u32)]) -> u32 {
    let mut one = None;
    for index in subresources(shape, sub) {
        let here = layout_of(pieces, shape, index);
        match one {
            None => one = Some(here),
            Some(seen) if seen == here => {}
            Some(_) => return LAYOUT_COMMON,
        }
    }
    match one {
        Some(layout) if layout != LAYOUT_UNDEFINED => layout,
        _ => LAYOUT_COMMON,
    }
}

pub(crate) fn moves(shape: [u32; 3], sub: [u32; 6], pieces: &[([u32; 6], u32)], to: u32) -> Vec<([u32; 6], u32)> {
    if let [(whole, layout)] = pieces
        && *whole == WHOLE
    {
        return if *layout == to { Vec::new() } else { vec![(sub, *layout)] };
    }
    subresources(shape, sub)
        .into_iter()
        .map(|index| ([index, 0, 0, 0, 0, 0], layout_of(pieces, shape, index)))
        .filter(|&(_, layout)| layout != to)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keep {
    Earlier(u32),
    Start(u32),
    Left(Left),
}

pub(crate) fn decide(known: Known, used: bool, start: impl FnOnce() -> u32) -> Keep {
    match known {
        Known::In(LAYOUT_UNDEFINED) => Keep::Left(Left::Undefined),
        Known::In(layout) => Keep::Earlier(layout),
        Known::Mixed => Keep::Left(Left::Mixed),
        Known::Nothing if used => Keep::Left(Left::Used),
        Known::Nothing => Keep::Start(start()),
    }
}

pub(crate) fn apply(barrier: &mut TextureBarrier, from: u32, scoped: bool) {
    barrier.layout[0] = from;
    barrier.flags &= !FLAG_DISCARD;
    if !scoped || barrier.access[0] != ACCESS_NO_ACCESS {
        barrier.sync[0] = SYNC_ALL;
        barrier.access[0] = ACCESS_COMMON;
    }
}

pub(crate) fn hold(barrier: &mut TextureBarrier) {
    barrier.layout[1] = barrier.layout[0];
    barrier.flags &= !FLAG_DISCARD;
}

fn hold_for_others(barrier: &mut TextureBarrier) {
    hold(barrier);
    if crate::submission::barriers::stages::writes(barrier.access[0]) {
        barrier.access[1] = ACCESS_COMMON;
        if barrier.sync[1] == SYNC_NONE {
            barrier.sync[1] = SYNC_ALL;
        }
    }
}

fn waits_for_the_others(barrier: &mut TextureBarrier) {
    if barrier.sync[0] == SYNC_NONE {
        barrier.sync[0] = SYNC_ALL;
    }
}

pub(crate) fn drop_idle(textures: &mut Vec<TextureBarrier>) {
    let before = textures.len();
    textures.retain(|t| !idle(t));
    COUNT[DROPPED].fetch_add((before - textures.len()) as u64, Relaxed);
}

fn idle(t: &TextureBarrier) -> bool {
    let split = t.sync.iter().any(|sync| sync & SYNC_SPLIT != 0);
    t.sync.contains(&SYNC_NONE) && !split && t.layout[0] == t.layout[1] && t.flags == 0
}

pub(crate) fn entries(
    list: &crate::host::HostList,
    textures: &mut [TextureBarrier],
    says: &[(usize, bool)],
    copies: &[std::sync::Arc<crate::textures::resource::HostTexture>],
    candidates: &[Candidate],
) {
    let n = textures.len().min(says.len());
    for (i, &candidate) in candidates.iter().enumerate().take(n) {
        let at = says[i].0;
        match candidate {
            Candidate::No => continue,
            Candidate::Left(why) => {
                count_left(why);
                continue;
            }
            Candidate::Into => {
                if copies[at].keeps_on_shared_pages() {
                    hold_for_others(&mut textures[i]);
                } else {
                    hold(&mut textures[i]);
                }
                COUNT[HELD].fetch_add(1, Relaxed);
                continue;
            }
            Candidate::Out => {}
        }
        let copy = &copies[at];
        let shape = copy.shape();
        let sub = textures[i].sub;
        let on_shared_pages = copy.keeps_on_shared_pages();
        let mut earlier = list.earlier(copy);
        for ((t, &(other, written)), candidate) in textures[..i].iter().zip(&says[..i]).zip(candidates) {
            let said = Said { taken: *candidate == Candidate::Out, written: written || t.discards() };
            earlier.add(&copies[other], t.sub, t.layout[1], said);
        }
        let known = known(shape, sub, &earlier.stated());
        let used = known == Known::Nothing && list.used(copy);
        match decide(known, used, || at_start(shape, sub, &copy.layouts())) {
            Keep::Earlier(from) => {
                apply(&mut textures[i], from, false);
                COUNT[EARLIER].fetch_add(1, Relaxed);
                if on_shared_pages {
                    seats::taken_in_the_list(true);
                }
            }
            Keep::Start(from) => {
                let from = crate::submission::barriers::compute_side::starts_in(list, from);
                let scoped = title_scope();
                list.kept_from_start(copy, sub, from, marked(textures[i].flags, scoped));
                apply(&mut textures[i], from, scoped);
                COUNT[START].fetch_add(1, Relaxed);
            }
            Keep::Left(why) => {
                count_left(why);
                if on_shared_pages && why == Left::Undefined {
                    seats::taken_in_the_list(false);
                    waits_for_the_others(&mut textures[i]);
                }
            }
        }
    }
}

fn marked(flags: u32, scoped: bool) -> u32 {
    if scoped { flags | FLAG_SCOPED } else { flags }
}

fn waits_ahead(flags: u32, named_in: u64, submission: u64) -> bool {
    flags & FLAG_SCOPED != 0 && named_in == submission
}

pub(crate) fn ahead(
    starts: &[(std::sync::Arc<crate::textures::resource::HostTexture>, [u32; 6], u32, u32)],
    submission: u64,
) -> (Option<GlobalBarrier>, Vec<TextureBarrier>) {
    use windows::core::Interface;
    let mut barriers = Vec::new();
    let named = starts.iter().any(|(copy, _, _, flags)| waits_ahead(*flags, copy.named_in(), submission));
    let mut written_over = false;
    if named {
        COUNT[WAITED_AHEAD].fetch_add(1, Relaxed);
    }
    for (copy, sub, to, flags) in starts {
        let flags = flags & !FLAG_SCOPED;
        let mut gone = false;
        for (range, from) in moves(copy.shape(), *sub, &copy.layouts(), *to) {
            let mut barrier = onto(copy.texture.as_raw(), range, from, *to, flags);
            COUNT[MOVED].fetch_add(1, Relaxed);
            announced::moved(copy, [from, *to]);
            if from == LAYOUT_UNDEFINED {
                COUNT[MOVED_UNDEFINED].fetch_add(1, Relaxed);
                if copy.keeps_on_shared_pages() {
                    barrier.sync[0] = SYNC_ALL;
                    gone = true;
                }
            }
            barriers.push(barrier);
        }
        if copy.keeps_on_shared_pages() {
            seats::taken_at_the_start(!gone, flags & FLAG_DISCARD != 0);
        }
        written_over |= gone;
        copy.stated(*sub, *to);
    }
    ((named || written_over).then_some(ORDER_ALL), barriers)
}

pub(crate) fn onto(resource: *mut core::ffi::c_void, sub: [u32; 6], from: u32, to: u32, flags: u32) -> TextureBarrier {
    let (sync, access, flags) =
        if from == LAYOUT_UNDEFINED { (SYNC_NONE, ACCESS_NO_ACCESS, flags) } else { (SYNC_ALL, ACCESS_COMMON, 0) };
    TextureBarrier { sync: [sync, SYNC_ALL], access: [access, ACCESS_COMMON], layout: [from, to], resource, sub, flags }
}

const EARLIER: usize = 0;
const START: usize = 1;
const HELD: usize = 2;
const MOVED: usize = 3;
const MOVED_UNDEFINED: usize = 4;
const LEFT_SHARED: usize = 5;
const LEFT_TWINNED: usize = 6;
const LEFT_UNDEFINED: usize = 7;
const LEFT_MIXED: usize = 8;
const LEFT_USED: usize = 9;
const LEFT_UNKEPT: usize = 10;
const DROPPED: usize = 11;
const WAITED_AHEAD: usize = 12;
static COUNT: [AtomicU64; 13] = [const { AtomicU64::new(0) }; 13];

fn count_left(why: Left) {
    let at = match why {
        Left::Shared => LEFT_SHARED,
        Left::Twinned => LEFT_TWINNED,
        Left::Undefined => LEFT_UNDEFINED,
        Left::Mixed => LEFT_MIXED,
        Left::Used => LEFT_USED,
        Left::Unkept => LEFT_UNKEPT,
    };
    COUNT[at].fetch_add(1, Relaxed);
}

pub(crate) fn second() {
    static SECONDS: AtomicU64 = AtomicU64::new(0);
    if !on() || SECONDS.fetch_add(1, Relaxed) % 60 != 59 {
        return;
    }
    let c: [u64; 13] = std::array::from_fn(|i| COUNT[i].load(Relaxed));
    tracing::info!(
        "contents kept at the title's barriers (COROQ_KEEP_CONTENTS), since the start: out of UNDEFINED {} from an \
         earlier entry's layout and {} from the list's start, {} into UNDEFINED kept in their layout; {} ranges taken \
         to their layout ahead of a list ({} from UNDEFINED: let go in an earlier list); left as the title wrote them: \
         {} on the alias pool's shared memory, {} depth textures with a twin, {} left UNDEFINED earlier in the list, {} \
         partly named or in several layouts, {} used earlier in the list, {} on a shared pool not read first; {} entries \
         left out that neither wait nor change a layout (COROQ_DROP_IDLE_BARRIERS); with the title's own waits \
         (COROQ_KEEP_TITLE_SCOPE) {} lists behind a wait ahead of them for a texture an earlier list of their submission \
         named; {}",
        c[EARLIER],
        c[START],
        c[HELD],
        c[MOVED],
        c[MOVED_UNDEFINED],
        c[LEFT_SHARED],
        c[LEFT_TWINNED],
        c[LEFT_UNDEFINED],
        c[LEFT_MIXED],
        c[LEFT_USED],
        c[LEFT_UNKEPT],
        c[DROPPED],
        c[WAITED_AHEAD],
        crate::memory::alias_pool::rules::line(),
    );
    announced::second();
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_UINT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4};
    use windows::core::Interface;

    use super::*;
    use crate::submission::barriers::{
        ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, LAYOUT_COPY_DEST, LAYOUT_COPY_SOURCE,
        LAYOUT_UNORDERED_ACCESS, SYNC_ALL_SHADING, SYNC_COPY, record_groups,
    };

    const READ: u32 = 1;

    fn entry(sync: [u32; 2], access: [u32; 2], layout: [u32; 2], flags: u32) -> TextureBarrier {
        TextureBarrier { sync, access, layout, resource: std::ptr::null_mut(), sub: WHOLE, flags }
    }

    fn taken() -> TextureBarrier {
        entry(
            [SYNC_NONE, SYNC_ALL_SHADING],
            [ACCESS_NO_ACCESS, ACCESS_UNORDERED_ACCESS],
            [LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS],
            FLAG_DISCARD,
        )
    }

    fn let_go() -> TextureBarrier {
        entry([SYNC_ALL_SHADING, SYNC_NONE], [ACCESS_SHADER_RESOURCE, ACCESS_NO_ACCESS], [READ, LAYOUT_UNDEFINED], 0)
    }

    fn scopes(t: &TextureBarrier) -> ([u32; 2], [u32; 2], [u32; 2], u32) {
        (t.sync, t.access, t.layout, t.flags)
    }

    #[test]
    fn a_kept_texture_waits_for_everything_unless_the_titles_scope_is_asked_for() {
        assert!(!scoped_of(None) && !scoped_of(Some("0")) && scoped_of(Some(" 1 ")));
        let after = |scoped| {
            let mut t = taken();
            apply(&mut t, READ, scoped);
            scopes(&t)
        };
        let to = [READ, LAYOUT_UNORDERED_ACCESS];
        assert_eq!(
            after(false),
            ([SYNC_ALL, SYNC_ALL_SHADING], [ACCESS_COMMON, ACCESS_UNORDERED_ACCESS], to, 0)
        );
        assert_eq!(
            after(true),
            ([SYNC_NONE, SYNC_ALL_SHADING], [ACCESS_NO_ACCESS, ACCESS_UNORDERED_ACCESS], to, 0)
        );
    }

    #[test]
    fn a_list_recorded_with_the_titles_own_waits_keeps_its_wait_ahead_after_the_turn_ends() {
        for (recorded, named_in, waits) in [(true, 7, true), (true, 6, false), (false, 7, false)] {
            assert_eq!(waits_ahead(marked(FLAG_DISCARD, recorded), named_in, 7), waits, "{recorded} {named_in}");
        }
        assert_eq!(marked(FLAG_DISCARD, true) & !FLAG_SCOPED, FLAG_DISCARD);
    }

    #[test]
    fn a_wait_the_title_asks_for_stays() {
        let mut shading = TextureBarrier { sync: [SYNC_ALL_SHADING; 2], ..taken() };
        apply(&mut shading, READ, true);
        assert_eq!((shading.sync[0], shading.access[0]), (SYNC_ALL_SHADING, ACCESS_NO_ACCESS));
        let mut written = TextureBarrier { access: [ACCESS_UNORDERED_ACCESS; 2], ..shading };
        apply(&mut written, READ, true);
        assert_eq!((written.sync[0], written.access[0]), (SYNC_ALL, ACCESS_COMMON));
    }

    #[test]
    fn what_a_texture_on_shared_pages_wrote_reaches_them_when_the_title_lets_go_of_it() {
        let mut held = let_go();
        hold(&mut held);
        let mut read = let_go();
        hold_for_others(&mut read);
        assert_eq!(scopes(&read), scopes(&held), "nothing written since the last wait");
        let layout = [LAYOUT_UNORDERED_ACCESS, LAYOUT_UNDEFINED];
        let mut written = TextureBarrier { access: [ACCESS_UNORDERED_ACCESS, ACCESS_NO_ACCESS], layout, ..let_go() };
        let mut waited = TextureBarrier { sync: [SYNC_ALL_SHADING, SYNC_COPY], ..written };
        hold_for_others(&mut written);
        hold_for_others(&mut waited);
        let after = |sync| ([SYNC_ALL_SHADING, sync], [ACCESS_UNORDERED_ACCESS, ACCESS_COMMON], [LAYOUT_UNORDERED_ACCESS; 2], 0);
        assert_eq!([scopes(&written), scopes(&waited)], [after(SYNC_ALL), after(SYNC_COPY)]);
    }

    #[test]
    fn only_entries_that_neither_wait_nor_change_a_layout_are_left_out() {
        let mut held = let_go();
        hold(&mut held);
        let mut again = taken();
        apply(&mut again, LAYOUT_UNORDERED_ACCESS, true);
        let mut changed = taken();
        apply(&mut changed, READ, true);
        let split = TextureBarrier { sync: [SYNC_ALL_SHADING, SYNC_SPLIT], ..held };
        let halves = [[SYNC_NONE, SYNC_SPLIT], [SYNC_SPLIT, SYNC_NONE]].map(|sync| TextureBarrier { sync, ..held });
        let ordered = entry([SYNC_ALL_SHADING; 2], [ACCESS_UNORDERED_ACCESS; 2], [LAYOUT_UNORDERED_ACCESS; 2], 0);
        let mut textures = vec![held, changed, again, let_go(), taken(), split, halves[0], halves[1], ordered];
        drop_idle(&mut textures);
        let kept: Vec<_> = textures.iter().map(scopes).collect();
        assert_eq!(kept, [changed, let_go(), taken(), split, halves[0], halves[1], ordered].map(|t| scopes(&t)));
    }

    fn buffer(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 256,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
        made.expect("a buffer")
    }

    fn mapped<const N: usize>(buffer: &ID3D12Resource, with: impl FnOnce(&mut [u32; N])) {
        unsafe {
            let mut at = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut at)).expect("mapped");
            with(&mut *at.cast());
            buffer.Unmap(0, None);
        }
    }

    const TEXELS: [u32; 4] = [7, 11, 13, 17];

    struct Card {
        device: ID3D12Device,
        queue: ID3D12CommandQueue,
        texture: ID3D12Resource,
        given: ID3D12Resource,
        read: ID3D12Resource,
    }

    impl Card {
        fn new() -> Card {
            unsafe {
                let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
                let adapter: IDXGIAdapter1 = factory.EnumWarpAdapter().expect("WARP");
                let mut device: Option<ID3D12Device> = None;
                D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
                let device = device.expect("a device");
                let mut texture: Option<ID3D12Resource> = None;
                device
                    .CreateCommittedResource(
                        &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                        D3D12_HEAP_FLAG_NONE,
                        &D3D12_RESOURCE_DESC {
                            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                            Width: TEXELS.len() as u64,
                            Height: 1,
                            DepthOrArraySize: 1,
                            MipLevels: 1,
                            Format: DXGI_FORMAT_R32_UINT,
                            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                            ..Default::default()
                        },
                        D3D12_RESOURCE_STATE_COMMON,
                        None,
                        &mut texture,
                    )
                    .expect("a texture");
                let given = buffer(&device, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
                mapped(&given, |words| *words = TEXELS);
                Card {
                    queue: device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue"),
                    texture: texture.expect("a texture"),
                    read: buffer(&device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST),
                    given,
                    device,
                }
            }
        }

        fn on(&self, t: TextureBarrier) -> TextureBarrier {
            TextureBarrier { resource: self.texture.as_raw(), ..t }
        }

        fn copied(&self, l: &ID3D12GraphicsCommandList7, back: bool) {
            let buffer = if back { &self.read } else { &self.given };
            let texels = D3D12_TEXTURE_COPY_LOCATION {
                pResource: unsafe { std::mem::transmute_copy(buffer) },
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: DXGI_FORMAT_R32_UINT,
                            Width: TEXELS.len() as u32,
                            Height: 1,
                            Depth: 1,
                            RowPitch: 256,
                        },
                    },
                },
            };
            let place = D3D12_TEXTURE_COPY_LOCATION {
                pResource: unsafe { std::mem::transmute_copy(&self.texture) },
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let [to, from] = if back { [&texels, &place] } else { [&place, &texels] };
            unsafe { l.CopyTextureRegion(to, 0, 0, 0, from, None) };
        }

        fn hold_what_was_given(&self, lists: &[&dyn Fn(&ID3D12GraphicsCommandList7)]) {
            unsafe {
                let mut held = Vec::new();
                for record in lists {
                    let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
                    let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
                    let list: ID3D12GraphicsCommandList7 =
                        self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
                    record(&list);
                    list.Close().expect("the barriers are legal");
                    self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
                    held.push((allocator, list));
                }
                let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
                self.queue.Signal(&fence, 1).expect("signalled");
                fence.SetEventOnCompletion(1, HANDLE::default()).expect("landed");
                self.device.GetDeviceRemovedReason().expect("the device is there");
            }
            mapped(&self.read, |words| assert_eq!(std::mem::take(words), TEXELS));
        }
    }

    fn there() -> TextureBarrier {
        entry([SYNC_NONE, SYNC_COPY], [ACCESS_NO_ACCESS, ACCESS_COPY_DEST], [LAYOUT_COMMON, LAYOUT_COPY_DEST], 0)
    }

    fn again(scoped: bool) -> TextureBarrier {
        let layout = [LAYOUT_UNDEFINED, LAYOUT_COPY_SOURCE];
        let mut again = entry([SYNC_NONE, SYNC_COPY], [ACCESS_NO_ACCESS, ACCESS_COPY_SOURCE], layout, FLAG_DISCARD);
        apply(&mut again, LAYOUT_COPY_DEST, scoped);
        again
    }

    #[test]
    fn a_texture_kept_from_an_earlier_submission_holds_its_contents_with_no_wait() {
        let _alone = crate::host::software_device_alone();
        let card = Card::new();
        let given = |l: &ID3D12GraphicsCommandList7| {
            record_groups(l, &[], &[card.on(there())]);
            card.copied(l, false);
        };
        let read = |l: &ID3D12GraphicsCommandList7| {
            record_groups(l, &[], &[card.on(again(true))]);
            card.copied(l, true);
        };
        card.hold_what_was_given(&[&given, &read]);
    }

    fn control_layer() -> bool {
        let mut layer: Option<ID3D12Debug> = None;
        let there = unsafe { D3D12GetDebugInterface(&mut layer) }.is_ok();
        layer.iter().for_each(|layer| unsafe { layer.EnableDebugLayer() });
        there
    }

    fn errors(said: &ID3D12InfoQueue) -> Vec<i32> {
        let message = |i| unsafe {
            let mut size = 0;
            said.GetMessage(i, None, &mut size).ok()?;
            let mut buffer = vec![0u64; size.div_ceil(8)];
            let message = buffer.as_mut_ptr().cast::<D3D12_MESSAGE>();
            said.GetMessage(i, Some(message), &mut size).ok()?;
            Some(((*message).Severity, (*message).ID.0))
        };
        let count = unsafe { said.GetNumStoredMessages() };
        let errors = (0..count).filter_map(message).filter(|(severity, _)| severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0);
        let errors = errors.map(|(_, id)| id).collect();
        unsafe { said.ClearStoredMessages() };
        errors
    }

    #[test]
    fn a_texture_let_go_and_taken_again_in_one_submission_is_right_to_the_control_layer() {
        const CHILD: &str = "COROQ_TEST_LET_GO_CHILD";
        const NAME: &str = "::a_texture_let_go_and_taken_again_in_one_submission_is_right_to_the_control_layer";
        const USED_AFTER_IT_WAS_LET_GO: i32 = 1417;
        if std::env::var_os(CHILD).is_none() {
            let name = [module_path!(), NAME].concat();
            let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
                .args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .output()
                .expect("the test in a process of its own");
            let said = String::from_utf8_lossy(&output.stdout);
            let wrong = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success() && said.contains("1 passed"), "{}\n{said}\n{wrong}", output.status);
            return;
        }
        let watched = control_layer();
        let card = Card::new();
        let said = watched.then(|| card.device.cast::<ID3D12InfoQueue>().expect("what the layer says"));
        let layout = [LAYOUT_COPY_DEST, LAYOUT_UNDEFINED];
        let mut held = entry([SYNC_COPY, SYNC_NONE], [ACCESS_COPY_DEST, ACCESS_NO_ACCESS], layout, 0);
        hold(&mut held);
        for dropped in [false, true] {
            let mut let_go = vec![card.on(held)];
            if dropped {
                drop_idle(&mut let_go);
                assert!(let_go.is_empty());
            }
            let from = if dropped { LAYOUT_COPY_SOURCE } else { LAYOUT_COMMON };
            let first = TextureBarrier { layout: [from, LAYOUT_COPY_DEST], ..there() };
            let both = |l: &ID3D12GraphicsCommandList7| {
                record_groups(l, &[], &[card.on(first)]);
                card.copied(l, false);
                record_groups(l, &[], &let_go);
                record_groups(l, &[], &[card.on(again(false))]);
                card.copied(l, true);
            };
            card.hold_what_was_given(&[&both]);
            let errors = said.as_ref().map(errors);
            println!("dropped {dropped}: {errors:?}");
            if let Some(errors) = errors {
                assert_eq!(errors, if dropped { Vec::new() } else { vec![USED_AFTER_IT_WAS_LET_GO] });
            }
        }
    }
}
