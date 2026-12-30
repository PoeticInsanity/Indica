// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod alike;
pub(crate) mod by_lamp;
pub(crate) mod kept;
mod programs;
mod shorter;
mod unread;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_CLEAR_FLAGS, D3D12_CPU_DESCRIPTOR_HANDLE, D3D12_PREDICATION_OP_EQUAL_ZERO, D3D12_WRITEBUFFERIMMEDIATE_PARAMETER,
    ID3D12GraphicsCommandList, ID3D12GraphicsCommandList2, ID3D12Resource,
};
use windows::core::Interface;

use crate::device::object::This;
use crate::host::HostList;
use crate::memory::host_pools::Pool;
use crate::memory::shadow::Shadow;
use crate::pipeline::host::Stage;
use crate::textures::resource::{HostTexture, host_copy_made, shape};
pub(in crate::host) use alike::Alike;
use kept::{Keeps, Of};

use super::shared::{Class, Families};

const WORD: u64 = 8;
const STANDS_STILL: f64 = 1e-3;
const SAID: u64 = 64;
const READ_LATER_FOR: u32 = if cfg!(test) { 3 } else { 60 };

static HELD: AtomicU64 = AtomicU64::new(0);
static RUN_IN_IT_ONLY: AtomicBool = AtomicBool::new(false);
static KEPT: AtomicU64 = AtomicU64::new(0);
static SHAPES: AtomicU64 = AtomicU64::new(0);
static SHADOWS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static POSES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LIGHT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static FOG: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static PANES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static FAR: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MOVED_BY: AtomicU64 = AtomicU64::new(0);
static FILLED_ONCE: Mutex<BTreeMap<usize, Filled<HostTexture>>> = Mutex::new(BTreeMap::new());
static ON_SHARED_PAGES_FOR: AtomicU32 = AtomicU32::new(0);
static FILLED_IN_TWO_WAYS: AtomicU8 = AtomicU8::new(0);
#[cfg(test)]
pub(crate) static SHARED_FOR_TEST: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
pub(crate) static BUFFERS_SHARED_FOR_TEST: AtomicBool = AtomicBool::new(false);

struct Filled<T> {
    with: Wait,
    by: By,
    texture: Weak<T>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    WhatComesOutTheSame,
    WhatRunsOnce,
    OthersToo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Image,
    Kept,
    Shadows,
    Posed,
    Light,
    Fog,
    Panes,
    Far,
    FogKept,
}

const WAITS: usize = 8;
const HELD_IN_ALL: u64 = 1 + Wait::FogKept as u64;

struct Made(ID3D12Resource);

unsafe impl Send for Made {}
unsafe impl Sync for Made {}

#[derive(Clone, Copy)]
pub(crate) struct Word(&'static Made, u8);

impl Word {
    fn made(wait: Wait) -> Option<Word> {
        Word::at(wait as u8)
    }

    fn at(place: u8) -> Option<Word> {
        static WORDS: OnceLock<Option<Made>> = OnceLock::new();
        let bytes = (HELD_IN_ALL + by_lamp::WORDS) * WORD;
        let words = WORDS.get_or_init(|| crate::host::host()?.uav_buffer(Pool::Bind, bytes).map(Made));
        words.as_ref().map(|words| Word(words, place))
    }

    pub(in crate::host) fn buffer(self) -> &'static ID3D12Resource {
        &self.0.0
    }

    pub(in crate::host) fn offset(self) -> u64 {
        WORD * u64::from(self.place())
    }

    pub(in crate::host) fn place(self) -> u8 {
        self.1
    }

    pub(in crate::host) fn is_always_left_out(self) -> bool {
        self.1 == Wait::Image as u8
    }

    fn says(self, what: bool) -> D3D12_WRITEBUFFERIMMEDIATE_PARAMETER {
        let at = unsafe { self.buffer().GetGPUVirtualAddress() } + self.offset();
        D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: at, Value: what.into() }
    }

    #[cfg(test)]
    pub(crate) fn two_for_test(words: ID3D12Resource) -> [Word; 2] {
        let words: &'static Made = Box::leak(Box::new(Made(words)));
        [Wait::Image, Wait::Kept].map(|wait| Word(words, wait as u8))
    }
}

pub(crate) fn runs_once(list: &HostList, program: u64) -> bool {
    super::asked() && kept::of(program).is_some_and(|of| match of {
        Of::Shadows | Of::Light | Of::Fog | Of::Panes | Of::Far | Of::Levels => false,
        Of::Alike(_) => list.leaves_alike_out(),
        _ => true,
    })
}

pub(crate) fn class_of(list: &HostList, program: u64) -> Class {
    let Some(of) = super::goes_with_shared_memory().then(|| kept::of(program)).flatten() else { return Class::RUNS_AGAIN };
    let with = waits_with(of) as u8;
    match of {
        Of::Image | Of::Probes => Class::left_out(with),
        Of::Alike(_) => Class::comes_out_the_same(list.leaves_alike_out(), with),
        Of::Levels => Class::comes_out_the_same(false, with),
        Of::Rays | Of::Skins | Of::Sky | Of::Shadows | Of::Light | Of::Fog | Of::Panes | Of::Far => Class::may_be_left_out(with),
    }
}

fn waits_with(of: Of) -> Wait {
    match of {
        Of::Image | Of::Probes | Of::Alike(_) | Of::Levels => Wait::Image,
        Of::Rays | Of::Skins => Wait::Posed,
        Of::Sky => Wait::Kept,
        Of::Shadows => Wait::Shadows,
        Of::Light => Wait::Light,
        Of::Fog => Wait::Fog,
        Of::Panes => Wait::Panes,
        Of::Far => Wait::Far,
    }
}

pub(super) fn runs_again_unless(program: &str) -> Option<u8> {
    let of = kept::of(hashed(program)?)?;
    let always = !matches!(of, Of::Shadows | Of::Alike(_) | Of::Levels);
    always.then(|| waits_with(of) as u8)
}

pub(super) fn left_out_with(leaves: Families) -> Option<Word> {
    const EACH: [Wait; WAITS] =
        [Wait::Image, Wait::Kept, Wait::Shadows, Wait::Posed, Wait::Light, Wait::Fog, Wait::Panes, Wait::Far];
    (leaves.count_ones() == 1 && super::comes()).then(|| EACH.into_iter().find(|&with| leaves == 1 << with as u8))?.and_then(Word::made)
}

pub(crate) fn stores_alone(list: &HostList, program: u64) -> bool {
    runs_once(list, program) && kept::of(program) != Some(Of::Probes)
}

pub(crate) fn stands_where_read(writes: u64, reads: u64) -> bool {
    kept::of(writes).is_none_or(|of| kept::carried_with(of).is_some() && kept::of(reads) == Some(of))
}

#[cfg(test)]
pub(super) fn is_left_out(program: u64) -> bool {
    kept::of(program).is_some()
}

pub(crate) fn begins_a_list_of_marks(program: u64) -> bool {
    super::asked() && kept::begins_marks(program)
}

pub(crate) fn keeps_shapes() -> bool {
    super::asked() && kept::keeps().rays
}

pub(super) fn keeps_light() -> bool {
    super::moves() && kept::keeps().light
}

pub(super) fn with_the_light() -> Option<Word> {
    Word::made(Wait::Light)
}

pub(super) fn keeps_fog() -> bool {
    super::moves() && kept::keeps().fog
}

pub(super) fn with_the_fog() -> Option<Word> {
    Word::made(Wait::Fog)
}

pub(super) fn when_the_fog_is_kept() -> Option<Word> {
    Word::made(Wait::FogKept)
}

pub(super) fn keeps_panes() -> bool {
    super::moves() && kept::keeps().panes
}

pub(super) fn with_the_panes() -> Option<Word> {
    Word::made(Wait::Panes)
}

pub(super) fn keeps_far() -> bool {
    super::moves() && kept::keeps().far
}

pub(super) fn with_what_is_far() -> Option<Word> {
    Word::made(Wait::Far)
}

pub(super) fn whenever_it_runs_again() -> Option<Word> {
    RUN_IN_IT_ONLY.store(true, Ordering::Relaxed);
    Word::made(Wait::Image)
}

pub(crate) fn carries_over() -> bool {
    keeps_light() || keeps_fog() || keeps_far()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fills {
    Target,
    Depth,
    Stored,
}

impl Fills {
    fn said(self) -> &'static str {
        match self {
            Fills::Target => "drawn onto",
            Fills::Depth => "drawn onto as depth",
            Fills::Stored => "stored into",
        }
    }
}

pub(crate) struct Once<'a>(&'a HostList);

impl Drop for Once<'_> {
    fn drop(&mut self) {
        self.0.list.leaves_out_to_here();
    }
}

pub(crate) fn hashed(program: &str) -> Option<u64> {
    let (digits, form) = program.as_bytes().split_first_chunk::<16>()?;
    if form.first().is_some_and(|&first| first != b'.') {
        return None;
    }
    let half = |at: usize| {
        let letters = u64::from_be_bytes(std::array::from_fn(|n| digits[at + n]));
        let each = (letters & 0x0f0f_0f0f_0f0f_0f0f) + 9 * (letters >> 6 & 0x0101_0101_0101_0101);
        let pairs = (each | each >> 4) & 0x00ff_00ff_00ff_00ff;
        let fours = (pairs | pairs >> 8) & 0x0000_ffff_0000_ffff;
        (fours | fours >> 16) & 0xffff_ffff
    };
    Some(half(0) << 32 | half(8))
}

pub(crate) fn once<'a, F: IntoIterator<Item = usize>>(
    list: &'a HostList,
    stage: Option<&Stage>,
    stores: impl Fn() -> F,
) -> Option<Once<'a>> {
    if super::fog::rests::followed()
        && let Some(once) = of_the_fog_at_rest(list, stage?)
    {
        list.note_holds_no_words();
        return Some(once);
    }
    if !list.is_noted() {
        return None;
    }
    let stage = stage?;
    let program = stage.shader.hash.as_str();
    let hash = hashed(program)?;
    let Some(of) = kept::of(hash) else {
        if alike::fills_any() && stage.translated().stores_images {
            filled_by_another(list, program, stores());
        }
        super::histories::note(list, hash, stores);
        return None;
    };
    if kept::grows_hair(hash) {
        list.note_grows_hair();
    }
    filled_by(list, (of, hash, program), stores().into_iter().map(|texture| (texture, Fills::Stored)))
}

fn of_the_fog_at_rest<'a>(list: &'a HostList, stage: &Stage) -> Option<Once<'a>> {
    let program = hashed(stage.shader.hash.as_str())?;
    kept::is_of_the_fog(program).then(|| leaves_out(list, Wait::Fog, program)).flatten()
}

pub(crate) fn drawn_once<'a, F: IntoIterator<Item = (usize, Fills)>>(
    list: &'a HostList,
    stages: &[Stage],
    onto: u64,
    fills: impl FnOnce() -> F,
) -> Option<Once<'a>> {
    if !list.is_noted() {
        return None;
    }
    let mut programs = stages.iter().map(|stage| stage.shader.hash.as_str());
    let of = programs.clone().find_map(|program| {
        let hash = hashed(program)?;
        Some((kept::of(hash)?, hash, program))
    });
    let Some(of) = of else {
        let stores = || stages.iter().any(|stage| stage.translated().stores_images);
        if alike::fills_any() && !looked_at([onto, HELD.load(Ordering::Relaxed)], stores()) {
            filled_by_another(list, programs.next_back().unwrap_or_default(), fills().into_iter().map(|(texture, _)| texture));
        }
        return None;
    };
    filled_by(list, of, fills())
}

fn looked_at(now: [u64; 2], stores: bool) -> bool {
    thread_local! {
        static LAST: Cell<[u64; 2]> = const { Cell::new([0; 2]) };
    }
    LAST.replace(now) == now && !stores
}

fn filled_by_another(list: &HostList, program: &str, textures: impl IntoIterator<Item = usize>) {
    for texture in textures {
        let known = host_copy_made(texture as This).is_some_and(|made| others_too(&mut super::lock(&FILLED_ONCE), &made));
        if known {
            list.note_alike_cut();
            tracing::info!(
                target: "coroq_gpu::host",
                program,
                "the image in the middle: {:?} ({}) is filled by another program as well, so all that fills it runs again from \
                 the next image on",
                texture as This,
                shape(texture as This)
            );
        }
    }
}

fn filled_by<'a>(
    list: &'a HostList,
    (of, hash, program): (Of, u64, &str),
    fills: impl IntoIterator<Item = (usize, Fills)>,
) -> Option<Once<'a>> {
    if let Some(with) = kept::carried_with(of) {
        kept::note(of, None);
        if super::shared::follows() {
            let made = fills.into_iter().filter_map(|(texture, _)| host_copy_made(texture as This));
            made.for_each(|texture| list.follows_what_is_filled_once(&texture, with as u8));
        }
        return left_out(list, with, hash);
    }
    let made = |(texture, how)| Some((host_copy_made(texture as This)?, texture as This, how));
    let filled: Vec<_> = fills.into_iter().filter_map(made).collect();
    let shadows = of == Of::Shadows;
    if shadows && (filled.is_empty() || !filled.iter().all(|(texture, ..)| kept::keeps().shadows_onto(texture.size()))) {
        return None;
    }
    let alike = alike::kind_of(of);
    if let Some(kind) = alike {
        let shared = filled.iter().any(|(texture, ..)| shares_its_memory(texture));
        if shared || !stay_as_they_are(of, &filled) || !list.leaves_alike_out() {
            return None;
        }
        list.note_left_out_alike(kind);
    }
    kept::note(of, filled.first().map(|(texture, ..)| texture.size()));
    let with = waits_with(of);
    let by = if alike.is_some() { By::WhatComesOutTheSame } else { By::WhatRunsOnce };
    let mut shared = false;
    for (texture, this, how) in &filled {
        let with_others = shares_its_memory(texture);
        shared |= with_others;
        if with_others {
            list.follows_what_is_filled_once(texture, with as u8);
        }
        let before = known_from_now_on(&mut super::lock(&FILLED_ONCE), texture, with, by);
        match before {
            None => said(*this, *how, with_others, program),
            Some(before) if before != with => _ = FILLED_IN_TWO_WAYS.fetch_or(1 << with as u8 | 1 << before as u8, Ordering::Relaxed),
            Some(_) => {}
        }
    }
    if shared {
        list.note_fills_shared_pages();
    }
    left_out(list, with, hash)
}

fn stay_as_they_are(of: Of, filled: &[(Arc<HostTexture>, This, Fills)]) -> bool {
    let known = super::lock(&FILLED_ONCE);
    let mut by = filled.iter().map(|(texture, ..)| known.get(&(Arc::as_ptr(texture) as usize)).map(|filled| filled.by));
    match of {
        Of::Levels => !filled.is_empty() && by.all(|by| by == Some(By::WhatComesOutTheSame)),
        _ => by.all(|by| by != Some(By::OthersToo)),
    }
}

fn others_too<T>(known: &mut BTreeMap<usize, Filled<T>>, texture: &Arc<T>) -> bool {
    let filled = known.get_mut(&(Arc::as_ptr(texture) as usize)).filter(|filled| filled.by == By::WhatComesOutTheSame);
    filled.map(|filled| filled.by = By::OthersToo).is_some()
}

pub(crate) fn shares_its_memory(texture: &HostTexture) -> bool {
    #[cfg(test)]
    if SHARED_FOR_TEST.load(Ordering::Relaxed) {
        return true;
    }
    texture.shared() && !texture.keeps_on_shared_pages()
}

pub(crate) fn shares_the_memory_of_others(copy: &Shadow) -> bool {
    #[cfg(test)]
    if BUFFERS_SHARED_FOR_TEST.load(Ordering::Relaxed) {
        return true;
    }
    copy.in_a_shared_heap()
}

fn known_from_now_on<T>(known: &mut BTreeMap<usize, Filled<T>>, texture: &Arc<T>, with: Wait, by: By) -> Option<Wait> {
    let at = Arc::as_ptr(texture) as usize;
    if let Some(filled) = known.get_mut(&at) {
        if filled.by == By::WhatComesOutTheSame {
            filled.by = by;
        }
        return Some(filled.with);
    }
    known.retain(|_, filled| filled.texture.strong_count() != 0);
    known.insert(at, Filled { with, by, texture: Arc::downgrade(texture) });
    None
}

fn said(texture: This, how: Fills, with_others: bool, program: &str) {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    if COUNT.fetch_add(1, Ordering::Relaxed) < SAID {
        tracing::info!(
            target: "coroq_gpu::host",
            program,
            "the image in the middle: {texture:?} ({}{}) is {} in the title's image only (the first {SAID} are said)",
            shape(texture),
            if with_others { ", its memory shared with others" } else { "" },
            how.said()
        );
    }
}

pub(crate) fn onto_what_is_filled_once(list: &HostList, texture: This) -> Option<Once<'_>> {
    if list.is_noted() && by_lamp::asked() {
        by_lamp::filled(list, texture);
    }
    onto(list, texture)
}

pub(crate) fn onto_a_depth_cleared<'a>(
    list: &'a HostList, texture: This, view: u64, rects: Option<&[RECT]>,
) -> (Option<Once<'a>>, by_lamp::SlicesAgain) {
    let of_a_lamp = (list.is_noted() && by_lamp::asked()).then(|| by_lamp::cleared(list, texture, view, rects)).flatten();
    let (once, again) = of_a_lamp.unwrap_or_default();
    if once.is_some()
        && let Some(copy) = host_copy_made(texture)
    {
        list.note_begun_anew(Arc::as_ptr(&copy) as usize);
    }
    (once.or_else(|| onto(list, texture)), again)
}

pub(crate) fn clears_again(
    list: &ID3D12GraphicsCommandList, (view, flags): (D3D12_CPU_DESCRIPTOR_HANDLE, D3D12_CLEAR_FLAGS), to: (f32, u8),
    slices: &by_lamp::SlicesAgain,
) {
    for (word, slice) in slices {
        unsafe {
            list.SetPredication(word.buffer(), word.offset(), super::carried::IN_THE_MIDDLE);
            list.ClearDepthStencilView(view, flags, to.0, to.1, Some(&[*slice]));
        }
    }
    unsafe { list.SetPredication(None::<&ID3D12Resource>, 0, D3D12_PREDICATION_OP_EQUAL_ZERO) };
}

fn onto(list: &HostList, texture: This) -> Option<Once<'_>> {
    if !list.is_noted() {
        return None;
    }
    let texture = host_copy_made(texture)?;
    let at = Arc::as_ptr(&texture) as usize;
    let known = super::lock(&FILLED_ONCE).get(&at).map(|filled| (filled.with, filled.by));
    let Some((with, by)) = known else {
        list.note_begun_anew(at);
        return None;
    };
    let shared = shares_its_memory(&texture);
    match by {
        By::OthersToo => return None,
        By::WhatComesOutTheSame if shared || !list.leaves_alike_out() => return None,
        By::WhatComesOutTheSame => list.note_left_out_alike(alike::clear()),
        By::WhatRunsOnce if shared => list.note_fills_shared_pages(),
        By::WhatRunsOnce => {}
    }
    if shared {
        list.follows_what_is_filled_once(&texture, with as u8);
    }
    left_out(list, with, at as u64)
}

pub(super) fn filled_once(textures: &[usize]) -> bool {
    let known = super::lock(&FILLED_ONCE);
    textures.iter().any(|texture| known.get(texture).is_some_and(|filled| filled.by != By::OthersToo))
}

pub(super) fn shared_pages_filled(filled: bool) {
    let left = ON_SHARED_PAGES_FOR.load(Ordering::Relaxed).saturating_sub(1);
    ON_SHARED_PAGES_FOR.store(if filled { READ_LATER_FOR } else { left }, Ordering::Relaxed);
}

pub(super) fn on_shared_pages() -> bool {
    ON_SHARED_PAGES_FOR.load(Ordering::Relaxed) != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Carries {
    pub(super) light: bool,
    pub(super) fog: bool,
    pub(super) panes: bool,
    pub(super) far: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Left {
    kept: bool,
    shadows: bool,
    pub(super) posed: bool,
    light: bool,
    fog: bool,
    panes: bool,
    lamps: u64,
    far: bool,
}

impl Left {
    fn chosen(keeps: Keeps, widest_step: f64, bodies_go_on: bool, carries: Carries) -> Left {
        let light = keeps.light && carries.light;
        Left {
            kept: keeps.any(),
            shadows: keeps.shadows() && (keeps.moving || !bodies_go_on && widest_step <= STANDS_STILL),
            posed: keeps.poses() && (keeps.moving || !bodies_go_on || light && !keeps.skins),
            light,
            fog: keeps.fog && carries.fog,
            panes: keeps.panes && light && carries.panes,
            lamps: 0,
            far: keeps.far && carries.far,
        }
    }

    pub(super) fn with_lamps(self, lamps: u64) -> Left {
        Left { lamps, ..self }
    }

    pub(super) fn out(widest_step: f64, bodies_go_on: bool, carries: Carries) -> Left {
        let keeps = if kept::has_its_turn() { kept::keeps() } else { Keeps::default() };
        Left::chosen(keeps, widest_step, bodies_go_on, carries)
    }

    fn keeps(self) -> Keeps {
        if self.kept { kept::keeps() } else { Keeps::default() }
    }

    pub(super) fn once_aimed_again(self, widest_step: f64, bodies_go_on: bool, carries: Carries) -> Left {
        Left::chosen(self.keeps(), widest_step, bodies_go_on, carries)
    }

    pub(super) fn count(self, widest_step: f64) {
        let (keeps, Left { kept, shadows, posed, light, fog, panes, far, .. }) = (self.keeps(), self);
        if kept {
            KEPT.fetch_add(1, Ordering::Relaxed);
        }
        if keeps.poses() {
            POSES[usize::from(posed)].fetch_add(1, Ordering::Relaxed);
        }
        if keeps.light {
            LIGHT[usize::from(light)].fetch_add(1, Ordering::Relaxed);
        }
        if keeps.fog {
            FOG[usize::from(fog)].fetch_add(1, Ordering::Relaxed);
        }
        if keeps.panes {
            PANES[usize::from(panes)].fetch_add(1, Ordering::Relaxed);
        }
        if keeps.far {
            FAR[usize::from(far)].fetch_add(1, Ordering::Relaxed);
        }
        if keeps.shadows() {
            SHADOWS[usize::from(shadows)].fetch_add(1, Ordering::Relaxed);
            if !shadows {
                MOVED_BY.fetch_add((widest_step.min(1.0) * 1e6) as u64, Ordering::Relaxed);
            }
        }
    }

    fn words(self) -> [bool; WAITS] {
        [true, self.kept, self.shadows, self.posed, self.light, self.fog, self.panes, self.far]
    }

    pub(super) fn leaves(self, with: u8) -> bool {
        self.words()[usize::from(with)]
    }

    #[cfg(test)]
    pub(super) fn for_test(leaves: &[u8]) -> Left {
        let [_, kept, shadows, posed, light, fog, panes, far] = std::array::from_fn(|with| leaves.contains(&(with as u8)));
        Left { kept, shadows, posed, light, fog, panes, lamps: 0, far }
    }

    pub(super) fn cuts_a_texture_in_two(self) -> bool {
        let filled = FILLED_IN_TWO_WAYS.load(Ordering::Relaxed);
        self.words().into_iter().enumerate().any(|(wait, out)| !out && filled & 1 << wait != 0)
    }
}

fn left_out(list: &HostList, with: Wait, kind: u64) -> Option<Once<'_>> {
    if !super::comes() {
        list.note_holds_no_words();
        return None;
    }
    let once = leaves_out(list, with, kind);
    HELD.fetch_add(u64::from(once.is_some()), Ordering::Relaxed);
    once
}

fn leaves_out(list: &HostList, with: Wait, kind: u64) -> Option<Once<'_>> {
    list.list.leaves_out(Word::made(with)?, kind);
    Some(Once(list))
}

pub(super) fn fog_goes(list: &ID3D12GraphicsCommandList, left_out: bool, unkept: bool) {
    let said = [(with_the_fog(), left_out), (when_the_fog_is_kept(), unkept)];
    if let Ok(list) = list.cast::<ID3D12GraphicsCommandList2>() {
        let writes: Vec<_> = said.into_iter().filter_map(|(word, said)| word.map(|word| word.says(said))).collect();
        unsafe { list.WriteBufferImmediate(writes.len() as u32, writes.as_ptr(), None) };
    }
}

pub(super) fn holds(list: &ID3D12GraphicsCommandList, left: Option<Left>) {
    if (HELD.load(Ordering::Relaxed) != 0 || RUN_IN_IT_ONLY.load(Ordering::Relaxed))
        && let Some(word) = Word::made(Wait::Image)
        && let Ok(list) = list.cast::<ID3D12GraphicsCommandList2>()
    {
        let at = unsafe { word.buffer().GetGPUVirtualAddress() };
        let words = left.map_or([false; WAITS], Left::words);
        let each = words.into_iter().zip(0..).map(|(word, n)| D3D12_WRITEBUFFERIMMEDIATE_PARAMETER {
            Dest: at + WORD * n,
            Value: u32::from(word),
        });
        let writes: Vec<_> = each.chain(by_lamp::words(at, left.map_or(0, |left| left.lamps))).collect();
        unsafe { list.WriteBufferImmediate(writes.len() as u32, writes.as_ptr(), None) };
    }
}

pub(super) fn shapes_left_out(lists: usize) {
    SHAPES.fetch_add(lists as u64, Ordering::Relaxed);
}

pub(super) fn taken_alike() -> String {
    alike::taken() + &by_lamp::taken()
}

pub(super) fn recorded() -> String {
    let images = KEPT.swap(0, Ordering::Relaxed);
    let [again, kept] = SHADOWS.each_ref().map(|count| count.swap(0, Ordering::Relaxed));
    let by = MOVED_BY.swap(0, Ordering::Relaxed);
    let shadows = if again + kept > 0 {
        format!(
            "; the shadows of the title's image kept in {kept} of {} images, what moves most in the others goes {:.0} mm further",
            again + kept,
            by as f64 / 1e3 / again.max(1) as f64
        )
    } else {
        String::new()
    };
    let poses = POSES.each_ref().map(|count| count.swap(0, Ordering::Relaxed));
    let posed = match poses {
        [0, _] => String::new(),
        [again, kept] => format!("; the shapes and the skins of the title's image kept in {kept} of {} images, bodies go on in the others", again + kept),
    };
    let each = [
        ("the light the rays bring", &LIGHT, super::light::taken as fn() -> String),
        ("the fog", &FOG, || super::fog::PASSES.taken()),
        ("what the water and the panes mirror", &PANES, || super::panes::PASSES.taken()),
        ("the shadows the rays find far away", &FAR, || super::far::PASSES.taken()),
    ];
    let carried = each.map(|(what, counts, taken)| match counts.each_ref().map(|count| count.swap(0, Ordering::Relaxed)) {
        [0, 0] => String::new(),
        [again, kept] => format!("; {what} carried over in {kept} of {} images{}", again + kept, taken()),
    });
    let shapes = SHAPES.swap(0, Ordering::Relaxed);
    let more = if images > 0 {
        format!(
            "; {images} images took more over, {shapes} lists of shapes for the rays left out{}{posed}{shadows}{}",
            kept::noted(),
            carried.concat()
        )
    } else {
        String::new()
    };
    format!("{} launches recorded to run in the first image only{more}", HELD.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::programs::{BEGINS_MARKS, ONLY_ONCE, PROBES, STRANDS, STRANDS_GROWN};
    use super::*;

    #[test]
    fn the_programs_that_run_once_are_found() {
        for programs in ONLY_ONCE {
            assert!(!programs.is_empty() && programs.is_sorted_by(|a, b| a < b));
            assert!(programs.iter().all(|&program| kept::of(program).is_some()));
        }
        let mut all = ONLY_ONCE.concat();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count, "a program in two groups");
        assert_eq!(kept::of(0x1234), None);
        assert!(ONLY_ONCE.contains(&PROBES));
        assert!(PROBES.contains(&BEGINS_MARKS), "what begins the marks never runs again");
    }

    #[test]
    fn only_what_makes_the_points_of_the_strands_grows_hair() {
        let grown: Vec<u64> = ONLY_ONCE.concat().into_iter().filter(|&program| kept::grows_hair(program)).collect();
        assert_eq!(grown, STRANDS_GROWN);
        assert!(!STRANDS.iter().any(|&program| kept::grows_hair(program)), "what poses them leaves their points as they were");
        assert!(!kept::grows_hair(0x1234));
    }

    #[test]
    fn a_draw_is_looked_at_wherever_it_goes_elsewhere_or_stores() {
        let draws = [([8, 1], false), ([8, 1], false), ([8, 1], true), ([8, 1], true), ([8, 1], false), ([9, 1], false), ([9, 2], false)];
        assert_eq!(draws.map(|(now, stores)| looked_at(now, stores)), [false, true, false, false, true, false, false]);
    }

    #[test]
    fn what_poses_a_body_is_kept_only_while_no_body_goes_on() {
        let shown = Keeps { sky: true, sun: true, lamps: true, light: true, fog: true, panes: true, far: true, ..Keeps::default() };
        let all = Keeps { rays: true, skins: true, ..shown };
        let there = Carries { light: true, fog: true, panes: true, far: true };
        let words = |keeps, step, bodies_go_on| Left::chosen(keeps, step, bodies_go_on, there).words();
        assert_eq!(words(all, STANDS_STILL, false), [true; WAITS]);
        let limb = "a limb that goes on takes its shadow along";
        assert_eq!(words(all, STANDS_STILL, true), [true, true, false, false, true, true, true, true], "{limb}");
        assert_eq!(words(all, 2.0 * STANDS_STILL, false), [true, true, false, true, true, true, true, true]);
        assert_eq!(words(Keeps { moving: true, ..all }, 1.0, true), [true; WAITS]);
        assert_eq!(words(Keeps { sky: true, ..Keeps::default() }, 0.0, false), [true, true, false, false, false, false, false, false]);
        assert_eq!(words(Keeps { skins: true, ..Keeps::default() }, 0.0, false), [true, true, false, true, false, false, false, false]);
        let shapes = Keeps { rays: true, light: true, ..Keeps::default() };
        let not_again = "the rays that light the ground are not traced again";
        assert_eq!(words(shapes, 1.0, true), [true, true, false, true, true, false, false, false], "{not_again}");
        let traced_again = Left::chosen(shapes, 1.0, true, Carries::default()).words();
        assert_eq!(traced_again, [true, true, false, false, false, false, false, false], "they are, and meet the bodies where they went");
        assert_eq!(words(Keeps::default(), 0.0, false), [true, false, false, false, false, false, false, false]);
    }

    #[test]
    fn the_light_is_traced_again_unless_all_that_carries_it_is_there() {
        let light = Keeps { light: true, ..Keeps::default() };
        let words = |keeps, light| Left::chosen(keeps, 1.0, true, Carries { light, ..Carries::default() }).words();
        assert_eq!(words(light, true), [true, true, false, false, true, false, false, false], "whatever moves");
        assert_eq!(words(light, false), [true, true, false, false, false, false, false, false]);
        let rays = words(Keeps { rays: true, ..Keeps::default() }, true);
        assert_eq!(rays, [true, true, false, false, false, false, false, false], "only where it is asked for");
        let aimed_again = Left::chosen(light, 0.0, false, Carries { light: true, ..Carries::default() });
        assert_eq!((aimed_again.light, aimed_again.once_aimed_again(0.0, false, Carries::default()).light), (true, false));
    }

    #[test]
    fn the_fog_is_carried_over_whether_the_light_is_or_not() {
        let fog = Keeps { fog: true, ..Keeps::default() };
        let words = |keeps, light, fog| Left::chosen(keeps, 1.0, true, Carries { light, fog, ..Carries::default() }).words();
        assert_eq!(words(fog, false, true), [true, true, false, false, false, true, false, false]);
        assert_eq!(words(fog, true, false), [true, true, false, false, false, false, false, false], "not all that carries it is there");
        assert_eq!(words(Keeps { light: true, ..fog }, false, true), [true, true, false, false, false, true, false, false]);
        assert_eq!(words(Keeps { light: true, ..Keeps::default() }, true, true), [true, true, false, false, true, false, false, false]);
    }

    #[test]
    fn the_water_and_the_panes_are_carried_over_only_along_with_the_light() {
        let both = Keeps { light: true, panes: true, ..Keeps::default() };
        let words = |keeps, light, panes| Left::chosen(keeps, 1.0, true, Carries { light, panes, ..Carries::default() }).words();
        assert_eq!(words(both, true, true), [true, true, false, false, true, false, true, false], "whatever moves");
        assert_eq!(words(both, true, false), [true, true, false, false, true, false, false, false], "not all that carries them is there");
        let share = "their rays share programs with the light's";
        assert_eq!(words(both, false, true), [true, true, false, false, false, false, false, false], "{share}");
        assert_eq!(words(Keeps { panes: false, ..both }, true, true), [true, true, false, false, true, false, false, false]);
    }

    #[test]
    fn what_is_far_is_carried_over_on_its_own() {
        let far = Keeps { far: true, ..Keeps::default() };
        let words = |keeps, far| Left::chosen(keeps, 1.0, true, Carries { far, ..Carries::default() }).words();
        assert_eq!(words(far, true), [true, true, false, false, false, false, false, true], "whatever moves");
        assert_eq!(words(far, false), [true, true, false, false, false, false, false, false], "not all that carries it is there");
        assert_eq!(words(Keeps { light: true, ..Keeps::default() }, true)[7], false, "only where it is asked for");
    }

    #[test]
    fn a_texture_that_is_gone_is_forgotten_once_another_comes() {
        let mut known = BTreeMap::new();
        let [kept, gone, new] = [1u8, 2, 3].map(Arc::new);
        let mut first = |texture, with| known_from_now_on(&mut known, texture, with, By::WhatRunsOnce);
        assert_eq!([first(&kept, Wait::Kept), first(&gone, Wait::Image), first(&kept, Wait::Image)], [None, None, Some(Wait::Kept)]);
        let was = Arc::as_ptr(&gone) as usize;
        drop(gone);
        assert!(known.contains_key(&was), "its place is not given to another until then");
        assert_eq!(known_from_now_on(&mut known, &new, Wait::Shadows, By::WhatRunsOnce), None);
        let mut left = [(&kept, Wait::Kept), (&new, Wait::Shadows)].map(|(texture, with)| (Arc::as_ptr(texture) as usize, with));
        left.sort_unstable_by_key(|&(at, _)| at);
        assert_eq!(known.into_iter().map(|(at, filled)| (at, filled.with)).collect::<Vec<_>>(), left);
    }

    #[test]
    fn a_texture_comes_out_the_same_only_while_nothing_else_fills_it() {
        let mut known = BTreeMap::new();
        let [texture, other] = [1u8, 2].map(Arc::new);
        let (same, once) = (By::WhatComesOutTheSame, By::WhatRunsOnce);
        let mut filled = |with, by| {
            let with = known_from_now_on(&mut known, &texture, with, by)?;
            Some((with, known.values().next()?.by))
        };
        assert_eq!([filled(Wait::Image, same), filled(Wait::Image, same)], [None, Some((Wait::Image, same))]);
        let after = [filled(Wait::Kept, once), filled(Wait::Image, same)];
        assert_eq!(after, [Some((Wait::Image, once)); 2], "its clears are left out whatever the turn from then on");
        assert!(!others_too(&mut known, &texture) && !others_too(&mut known, &other), "nothing to run again for");
        assert_eq!(known_from_now_on(&mut known, &other, Wait::Image, same), None);
        assert_eq!([others_too(&mut known, &other), others_too(&mut known, &other)], [true, false], "said once");
        assert_eq!([same, once].map(|by| known_from_now_on(&mut known, &other, Wait::Image, by)), [Some(Wait::Image); 2]);
        assert_eq!(known[&(Arc::as_ptr(&other) as usize)].by, By::OthersToo, "from then on, whatever fills it");
    }

    #[test]
    fn a_hash_is_read_as_the_number_it_writes() {
        for program in [0, 1, 0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210, u64::MAX, 0x9146_291b_38ea_9ce1] {
            assert_eq!(hashed(&format!("{program:016x}")), Some(program));
        }
        assert_eq!([hashed(""), hashed("0123"), hashed("00123456789abcdef")], [None; 3]);
        for form in ["fp16-01", "rows", "unfolded", "prune0123abcd"] {
            assert_eq!(hashed(&format!("9146291b38ea9ce1.{form}")), Some(0x9146_291b_38ea_9ce1), "a form of the same program");
        }
    }
}
