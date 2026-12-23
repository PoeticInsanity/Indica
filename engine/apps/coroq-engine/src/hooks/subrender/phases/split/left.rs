// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell, UnsafeCell};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits;

use super::order::{self, Marks, UNSTARTED_MOST};
use super::waits::For;
use super::{Part, base, sites, switches, sync, thread_block};
use crate::hooks::trees::read_into;

pub(super) const LIGHTING: usize = 0;
pub(super) const P11: usize = 1;
const CUTS: usize = 3;

const THREAD_CONTEXT: usize = 0x12A8;
const PLATFORM: usize = 0x12780;
const VIEWS: usize = 0x40;
const WRITTEN_VIEWS: usize = 0x39C0;
const CONSTANTS: usize = 0x5540;
const VIEW_SIZES: usize = 0x6200;
const CONSTANT_SIZES: usize = 0x70C0;
const CONTEXT_SIZE: usize = 0x4_8000;

const FIRST_WRITTEN: usize = (WRITTEN_VIEWS - VIEWS) / 8;
const FIRST_CONSTANTS: usize = (CONSTANTS - VIEWS) / 8;
const NAMES: usize = (VIEW_SIZES - VIEWS) / 8;
const MASKS: usize = NAMES.div_ceil(64);

const SHARED_LAYOUT: usize = 8;
const LAYOUT_ENTRIES: usize = 0x18;
const ENTRY_NAME: u32 = 0x7FF;

const VIEW_DESCRIPTOR: usize = 0x18 / 8;
const CONSTANTS_DESCRIPTOR: usize = 0x38 / 8;

struct Blank([Option<&'static [u64; 4]>; 8]);

static BLANK: Blank = {
    static NONE: [u64; 4] = [0; 4];
    let mut words = [None; 8];
    words[VIEW_DESCRIPTOR] = Some(&NONE);
    words[CONSTANTS_DESCRIPTOR] = Some(&NONE);
    Blank(words)
};

fn untouched() -> usize {
    (&raw const BLANK.0).addr()
}

fn size_at(name: usize) -> Option<usize> {
    match name {
        0..FIRST_WRITTEN => Some(VIEW_SIZES + name * 2),
        FIRST_CONSTANTS..NAMES => Some(CONSTANT_SIZES + (name - FIRST_CONSTANTS) * 2),
        _ => None,
    }
}

fn descriptor_at(name: usize) -> usize {
    if name < FIRST_CONSTANTS { VIEW_DESCRIPTOR } else { CONSTANTS_DESCRIPTOR }
}

fn readable(object: usize, name: usize) -> bool {
    read_words::<1>(object + descriptor_at(name) * 8).is_some_and(|[at]| read_words::<4>(at).is_some())
}

fn bit(name: usize) -> u64 {
    1 << (name % 64)
}

unsafe fn replace(context: usize, name: usize, from: usize, to: usize) {
    let bound = (context + VIEWS + name * 8) as *mut usize;
    unsafe {
        if bound.read() == from {
            bound.write(to);
        }
    }
}

unsafe fn replace_all(context: usize, from: usize, to: usize) {
    for name in 0..NAMES {
        unsafe { replace(context, name, from, to) };
    }
}

type Given = Vec<(usize, usize)>;

unsafe fn give_back(context: usize, given: &mut Given) {
    for (name, at) in given.drain(..) {
        unsafe { replace(context, name, at, untouched()) };
    }
}

unsafe fn fill_in(
    context: usize,
    layout: usize,
    shared: bool,
    given: &mut Given,
    mut value: impl FnMut(usize) -> (usize, u16),
) {
    let byte = |at: usize| usize::from(unsafe { ((layout + at) as *const u8).read() });
    let more = |at: usize| if shared { byte(at) } else { 0 };
    let runs = [(more(0xA) + byte(0xB), 0), (more(0xC) + byte(0xD), FIRST_WRITTEN), (byte(0xF), FIRST_CONSTANTS)];
    let mut entry = (layout + LAYOUT_ENTRIES) as *const u32;
    for (count, first) in runs {
        for _ in 0..count {
            let name = first + (unsafe { entry.read() } & ENTRY_NAME) as usize;
            entry = unsafe { entry.add(1) };
            let bound = (context + VIEWS + name * 8) as *mut usize;
            if name < NAMES && unsafe { bound.read() } == untouched() {
                let (at, size) = value(name);
                given.push((name, at));
                unsafe { bound.write(at) };
                if let Some(of) = size_at(name).filter(|_| size != 0) {
                    unsafe { ((context + of) as *mut u16).write(size) };
                }
            }
        }
    }
}

fn read_words<const N: usize>(at: usize) -> Option<[usize; N]> {
    let mut words = [0usize; N];
    let bytes = unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), size_of_val(&words)) };
    read_into(at, bytes).then_some(words)
}

fn own_stack() -> Range<usize> {
    let (mut low, mut high) = (0, 0);
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    low..high
}

struct Made {
    object: [usize; 8],
    descriptor: [usize; 4],
}

struct Left {
    names: [usize; NAMES],
    sizes: [u16; NAMES],
    made: Vec<Made>,
    data: Vec<u8>,
}

impl Left {
    const DATA_MOST: usize = 512 << 10;

    fn new() -> Box<Left> {
        Box::new(Left {
            names: [0; NAMES],
            sizes: [0; NAMES],
            made: Vec::with_capacity(NAMES),
            data: Vec::with_capacity(Self::DATA_MOST),
        })
    }

    unsafe fn read(&mut self, context: usize) {
        self.made.clear();
        self.data.clear();
        self.sizes.fill(0);
        unsafe { std::ptr::copy_nonoverlapping((context + VIEWS) as *const usize, self.names.as_mut_ptr(), NAMES) };
        let stack = own_stack();
        for name in 0..NAMES {
            let at = self.names[name];
            if at == 0 || at == untouched() {
                continue;
            }
            let size = size_at(name).map_or(0, |of| unsafe { ((context + of) as *const u16).read() });
            if size != 0 {
                self.sizes[name] = size;
                self.names[name] = self.data_of(at, size.into());
            } else if at.wrapping_sub(context) < CONTEXT_SIZE {
                self.names[name] = self.made_of(unsafe { object_at(at, descriptor_at(name)) });
            } else if stack.contains(&at) {
                self.names[name] = object_there(at, descriptor_at(name)).map_or(0, |made| self.made_of(made));
            }
        }
    }

    fn data_of(&mut self, at: usize, size: usize) -> usize {
        let from = self.data.len().next_multiple_of(16);
        if from + size > Self::DATA_MOST {
            return 0;
        }
        self.data.resize(from + size, 0);
        if read_into(at, &mut self.data[from..]) { self.data[from..].as_ptr() as usize } else { 0 }
    }

    fn made_of(&mut self, (made, descriptor_at): (Made, usize)) -> usize {
        self.made.push(made);
        let made = self.made.last_mut().expect("just added");
        made.object[descriptor_at] = made.descriptor.as_ptr() as usize;
        made.object.as_ptr() as usize
    }
}

unsafe fn object_at(at: usize, descriptor_at: usize) -> (Made, usize) {
    let object = unsafe { (at as *const [usize; 8]).read() };
    let descriptor = match object[descriptor_at] {
        0 => [0; 4],
        p => unsafe { (p as *const [usize; 4]).read_unaligned() },
    };
    (Made { object, descriptor }, descriptor_at)
}

fn object_there(at: usize, descriptor_at: usize) -> Option<(Made, usize)> {
    let object = read_words::<8>(at)?;
    let descriptor = read_words::<4>(object[descriptor_at])?;
    Some((Made { object, descriptor }, descriptor_at))
}

struct Cut {
    left: UnsafeCell<Option<Box<Left>>>,
    epoch: AtomicU64,
    ever: [AtomicU64; MASKS],
    unasked: [AtomicU64; MASKS],
}

unsafe impl Sync for Cut {}

impl Cut {
    const fn new() -> Self {
        Self {
            left: UnsafeCell::new(None),
            epoch: AtomicU64::new(0),
            ever: [const { AtomicU64::new(0) }; MASKS],
            unasked: [const { AtomicU64::new(0) }; MASKS],
        }
    }

    unsafe fn keep(&self, context: usize, epoch: u64, first: bool) -> Option<usize> {
        let left = unsafe { &mut *self.left.get() }.get_or_insert_with(Left::new);
        unsafe { left.read(context) };
        let as_it_was = if first { 0 } else { untouched() };
        let mut missed = None;
        for (word, names) in left.names.chunks(64).enumerate() {
            let touched = names.iter().enumerate().fold(0, |mask, (k, &at)| mask | u64::from(at != as_it_was) << k);
            let new = touched & !self.ever[word].load(Ordering::Relaxed);
            if new != 0 {
                self.ever[word].fetch_or(new, Ordering::SeqCst);
                let late = new & self.unasked[word].load(Ordering::SeqCst);
                if late != 0 {
                    missed.get_or_insert(word * 64 + late.trailing_zeros() as usize);
                }
            }
        }
        self.epoch.store(epoch, Ordering::Release);
        missed
    }

    fn never_touched(&self, name: usize) -> bool {
        let (word, bit) = (name / 64, bit(name));
        if self.ever[word].load(Ordering::Relaxed) & bit != 0 {
            return false;
        }
        self.unasked[word].fetch_or(bit, Ordering::SeqCst);
        self.ever[word].load(Ordering::SeqCst) & bit == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Nothing,
    Bound { at: usize, size: u16, by: usize },
    Lost { by: usize },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reached {
    Yes,
    NotNeeded,
    No,
}

fn find(cuts: &[Cut; CUTS], name: usize, earlier: u8, epoch: u64, mut reached: impl FnMut(usize) -> Reached) -> Found {
    for by in (0..CUTS).rev().filter(|by| earlier & 1 << by != 0) {
        match reached(by) {
            Reached::Yes => {}
            Reached::NotNeeded => continue,
            Reached::No => return Found::Nothing,
        }
        let cut = &cuts[by];
        if cut.epoch.load(Ordering::Acquire) != epoch {
            continue;
        }
        let Some(left) = (unsafe { (*cut.left.get()).as_deref() }) else { continue };
        let (at, size) = (left.names[name], left.sizes[name]);
        return match at {
            0 if size != 0 => Found::Lost { by },
            0 => Found::Nothing,
            at if at == untouched() => continue,
            at => Found::Bound { at, size, by },
        };
    }
    Found::Nothing
}

struct Once([[AtomicU64; MASKS]; 4]);

impl Once {
    const fn new() -> Self {
        Self([const { [const { AtomicU64::new(0) }; MASKS] }; 4])
    }

    fn first(&self, part: u8, name: usize) -> bool {
        self.0[usize::from(part)][name / 64].fetch_or(bit(name), Ordering::Relaxed) & bit(name) == 0
    }
}

struct Group {
    marks: Marks,
    epoch: AtomicU64,
    cuts: [Cut; CUTS],
    asked: Once,
    taken: Once,
    waited: Once,
}

impl Group {
    const fn new() -> Self {
        Self {
            marks: Marks::new(),
            epoch: AtomicU64::new(0),
            cuts: [const { Cut::new() }; CUTS],
            asked: Once::new(),
            taken: Once::new(),
            waited: Once::new(),
        }
    }

    fn start(&self) {
        for unasked in self.cuts.iter().flat_map(|c| &c.unasked) {
            unasked.store(0, Ordering::Relaxed);
        }
        self.marks.start(self.epoch.fetch_add(1, Ordering::AcqRel) + 1);
    }
}

static GROUPS: [Group; 2] = [const { Group::new() }; 2];
static PLACED: AtomicBool = AtomicBool::new(false);
static TABLE_AFTER_EARLIER: AtomicBool = AtomicBool::new(false);
static SHARED_FILL: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    group: u8,
    part: u8,
    earlier: u8,
    epoch: u64,
    body: usize,
}

thread_local! {
    static HERE: Cell<Option<Place>> = const { Cell::new(None) };
    static GIVEN: RefCell<Given> = const { RefCell::new(Vec::new()) };
    static TABLE_IN_ORDER: Cell<bool> = const { Cell::new(false) };
}

fn place_of(part: Part, tier: u8, epoch_of: impl Fn(usize) -> u64) -> Place {
    let (group, part, earlier) = match (part, tier) {
        (Part::LightA, _) => (LIGHTING, 0, 0),
        (Part::LightA2, _) => (LIGHTING, 1, 0b001),
        (Part::LightB, 4) => (LIGHTING, 2, 0b011),
        (Part::LightB, _) => (LIGHTING, 2, 0b001),
        (Part::LightC, 4) => (LIGHTING, 3, 0b111),
        (Part::LightC, _) => (LIGHTING, 3, 0b101),
        (Part::P11A, _) => (P11, 0, 0),
        (Part::P11B, _) => (P11, 1, 0b001),
    };
    Place { group: group as u8, part, earlier, epoch: epoch_of(group), body: 0 }
}

fn cut_mark(part: usize) -> u8 {
    1 << part
}

fn part_says(group: usize, part: usize) -> &'static str {
    match group {
        LIGHTING => ["lighting part A1", "lighting part A2", "lighting part B", "lighting part C"][part % 4],
        _ => ["phase 11 part A", "phase 11 part B"][part % 2],
    }
}

pub(super) fn name_says(name: usize) -> String {
    match name {
        0..FIRST_WRITTEN => format!("view {name:#x}"),
        FIRST_WRITTEN..FIRST_CONSTANTS => format!("written view {:#x}", name - FIRST_WRITTEN),
        _ => format!("constants {:#x}", name - FIRST_CONSTANTS),
    }
}

fn place_says(p: Place) -> String {
    let part = part_says(p.group.into(), p.part.into());
    match p.body {
        0 => part.to_owned(),
        body => {
            let after = unsafe { ((body - 8) as *const usize).read_volatile() }.wrapping_sub(base());
            format!("{part} (in the call before title+{after:#x})")
        }
    }
}

fn context() -> Option<usize> {
    Some(unsafe { ((thread_block() + THREAD_CONTEXT) as *const usize).read() }).filter(|&c| c != 0)
}

pub(super) unsafe fn place(base: usize) {
    if !switches().left_bound {
        return;
    }
    let (at, hook) = (base + sites::SHARED_FILL, shared_filled as *const () as usize);
    match unsafe { coroq_loader::detour(at, &sites::SHARED_FILL_ENTRY, &[], hook, &SHARED_FILL) } {
        Ok(()) => PLACED.store(true, Ordering::Release),
        Err(why) => tracing::warn!(
            "render phases: each part starts with nothing bound, the fill of the shared tables not redirected: {why}"
        ),
    }
}

pub(super) fn second_context(base: usize) -> bool {
    static TOLD: std::sync::Once = std::sync::Once::new();
    let runs = switches().left_bound && unsafe { ((base + sites::ASYNC_COMPUTE) as *const u8).read_volatile() } != 0;
    if runs {
        TOLD.call_once(|| {
            tracing::warn!(
                "render phases: each phase stays whole, the title's asynchronous compute runs: its lists have a \
                 context of their own, and what a part leaves bound there is not handed on (COROQ_SPLIT_LEFT_BOUND)"
            );
        });
    }
    runs
}

pub(super) fn start(group: usize) {
    GROUPS[group].start();
}

pub(super) fn began(part: Part, tier: u8) {
    if PLACED.load(Ordering::Acquire) {
        HERE.set(Some(place_of(part, tier, |group| GROUPS[group].epoch.load(Ordering::Acquire))));
    }
}

pub(super) fn own_code_starts(body: usize) {
    if let (Some(p), Some(context)) = (HERE.get().filter(|p| p.earlier != 0), context()) {
        HERE.set(Some(Place { body, ..p }));
        GIVEN.with_borrow_mut(Vec::clear);
        unsafe { replace_all(context, 0, untouched()) };
    }
}

pub(super) fn own_code_ends() {
    let Some(p) = HERE.get() else { return };
    let group = usize::from(p.group);
    if let (Some(cut), Some(context)) = (GROUPS[group].cuts.get(usize::from(p.part)), context()) {
        GIVEN.with_borrow_mut(|given| unsafe { give_back(context, given) });
        let missed = unsafe { cut.keep(context, p.epoch, p.earlier == 0) };
        unsafe { replace_all(context, untouched(), 0) };
        if let Some(name) = missed {
            let (by, name) = (part_says(group, p.part.into()), name_says(name));
            order::told(&format!("{by} changed {name} for the first time, after a later part had read it"));
        }
    }
    GROUPS[group].marks.mark(cut_mark(p.part.into()));
}

pub(super) fn body_ended() {
    if let (Some(_), Some(context)) = (HERE.get().filter(|p| p.earlier != 0), context()) {
        unsafe { replace_all(context, untouched(), 0) };
    }
}

pub(super) fn ended() {
    if let Some(p) = HERE.take() {
        GROUPS[usize::from(p.group)].marks.mark(cut_mark(p.part.into()));
    }
}

pub(in crate::hooks) fn before_fill(block: u64, layout: u64) {
    if PLACED.load(Ordering::Relaxed)
        && let Some(p) = HERE.get().filter(|p| p.earlier != 0 && layout != 0)
    {
        let context = block as usize - PLATFORM;
        GIVEN.with_borrow_mut(|given| unsafe { fill_in(context, layout as usize, false, given, |n| taken_over(p, n)) });
    }
}

extern "system" fn shared_filled(context: usize, table: usize) -> u64 {
    let original: extern "system" fn(usize, usize) -> u64 =
        unsafe { std::mem::transmute(SHARED_FILL.load(Ordering::Acquire)) };
    if let Some(p) = HERE.get().filter(|p| p.earlier != 0) {
        let layout = unsafe { ((table + SHARED_LAYOUT) as *const usize).read() } & !3;
        GIVEN.with_borrow_mut(|given| unsafe { fill_in(context, layout, true, given, |n| taken_over(p, n)) });
    }
    original(context, table)
}

pub(super) fn table_in_order<R>(fill: impl FnOnce() -> R) -> R {
    if let Some(p) = HERE.get()
        && TABLE_AFTER_EARLIER.load(Ordering::Relaxed)
        && !coroq_hle::table_binds::binding()
    {
        for by in (0..CUTS).filter(|by| p.earlier & 1 << by != 0) {
            wait_for_cut(p, by, None);
        }
    }
    TABLE_IN_ORDER.set(true);
    let filled = fill();
    TABLE_IN_ORDER.set(false);
    filled
}

fn wait_for_cut(p: Place, by: usize, name: Option<usize>) -> bool {
    static LATE: AtomicU64 = AtomicU64::new(0);
    let marks = &GROUPS[usize::from(p.group)].marks;
    if marks.has(cut_mark(by)) {
        return true;
    }
    let start = sync::now_us();
    let in_time = marks.wait(p.epoch, cut_mark(by), 0, UNSTARTED_MOST);
    sync::blocked(start, wait_of(p), For::Cut { by, name });
    if !in_time {
        let what = format!("{} went on without what {} leaves bound", place_says(p), part_says(p.group.into(), by));
        order::went_on(whole_of(p), &LATE, &what, UNSTARTED_MOST);
    }
    in_time
}

fn whole_of(p: Place) -> &'static order::Whole {
    if usize::from(p.group) == LIGHTING { &order::LIGHTING_WHOLE } else { &order::P11_WHOLE }
}

fn taken_over(p: Place, name: usize) -> (usize, u16) {
    let group = usize::from(p.group);
    let g = &GROUPS[group];
    let here = || place_says(p);
    let first_ask = g.asked.first(p.part, name);
    let reached = |by: usize| {
        static EARLY: AtomicU64 = AtomicU64::new(0);
        if g.marks.has(cut_mark(by)) {
            return Reached::Yes;
        }
        let shared = coroq_hle::table_binds::binding();
        if (shared || !first_ask) && g.cuts[by].never_touched(name) {
            return Reached::NotNeeded;
        }
        let before = part_says(group, by);
        if shared && TABLE_IN_ORDER.get() {
            TABLE_AFTER_EARLIER.store(true, Ordering::Relaxed);
            order::unsure(whole_of(p), &EARLY, &format!("{} filled a shared table before {before} ended", here()));
            return Reached::No;
        }
        if !first_ask && g.waited.first(p.part, name) && may_tell() {
            let (here, name) = (here(), name_says(name));
            if shared {
                tracing::info!("render phases: {here} fills a table any phase may fill, without {name} of {before}");
            } else {
                tracing::info!("render phases: {here} waits for the end of {before}, which changes {name}");
            }
        }
        if !shared && wait_for_cut(p, by, Some(name)) { Reached::Yes } else { Reached::No }
    };
    match find(&g.cuts, name, p.earlier, p.epoch, reached) {
        Found::Nothing => (0, 0),
        Found::Bound { at, size, by } if size != 0 || readable(at, name) => {
            if g.taken.first(p.part, name) && may_tell() {
                let (name, by) = (name_says(name), part_says(group, by));
                tracing::info!("render phases: {} reads {name} as {by} left it bound", here());
            }
            (at, size)
        }
        Found::Bound { by, .. } | Found::Lost { by } => {
            static LOST: AtomicU64 = AtomicU64::new(0);
            let (here, name, by) = (here(), name_says(name), part_says(group, by));
            order::unsure(whole_of(p), &LOST, &format!("{here} reads {name} as {by} left it, and its data is gone"));
            (0, 0)
        }
    }
}

fn wait_of(p: Place) -> &'static AtomicU64 {
    match (usize::from(p.group), p.part) {
        (P11, _) => &sync::PROFILE_P11_B_WAIT_US,
        (_, 1) => &sync::PROFILE_A2_WAIT_US,
        (_, 2) => &sync::PROFILE_B_WAIT_US,
        _ => &sync::PROFILE_C_WAIT_US,
    }
}

fn may_tell() -> bool {
    const LINES_MOST: usize = 80;
    static LINES: AtomicUsize = AtomicUsize::new(0);
    LINES.fetch_add(1, Ordering::Relaxed) < LINES_MOST
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::hooks::title_image;

    const SKY: usize = 0x31;
    const WATER: usize = FIRST_WRITTEN + 0x12;
    const FOG: usize = FIRST_CONSTANTS + 0x25;

    struct Context(Box<[usize]>);

    impl Context {
        fn new() -> Context {
            Context(vec![0; CONTEXT_SIZE / 8].into())
        }

        fn of_a_later_part() -> Context {
            let context = Context::new();
            unsafe { replace_all(context.at(), 0, untouched()) };
            context
        }

        fn at(&self) -> usize {
            self.0.as_ptr() as usize
        }

        fn bind(&mut self, name: usize, to: usize) {
            self.0[VIEWS / 8 + name] = to;
        }

        fn bound(&self, name: usize) -> usize {
            self.0[VIEWS / 8 + name]
        }

        fn size(&mut self, name: usize) -> &mut u16 {
            unsafe { &mut *((self.at() + size_at(name).unwrap()) as *mut u16) }
        }

        fn take_over(&self, cuts: &[Cut; CUTS], layout: &[u32], shared: bool, earlier: u8) -> Given {
            let mut given = Given::new();
            let value = |name| match find(cuts, name, earlier, 1, |_| Reached::Yes) {
                Found::Bound { at, size, .. } => (at, size),
                _ => (0, 0),
            };
            unsafe { fill_in(self.at(), layout.as_ptr() as usize, shared, &mut given, value) };
            given
        }
    }

    fn cuts() -> [Cut; CUTS] {
        [const { Cut::new() }; CUTS]
    }

    fn keep(cuts: &[Cut; CUTS], by: usize, context: &Context, epoch: u64) -> Option<usize> {
        unsafe { cuts[by].keep(context.at(), epoch, by == 0) }
    }

    fn bound(at: usize, by: usize) -> Found {
        Found::Bound { at, size: 0, by }
    }

    fn layout(counts: [usize; 5], names: &[usize]) -> Vec<u32> {
        assert_eq!(counts.iter().sum::<usize>(), names.len());
        let mut head = [0u8; LAYOUT_ENTRIES];
        for (at, n) in [0xA, 0xB, 0xC, 0xD, 0xF].into_iter().zip(counts) {
            head[at] = n as u8;
        }
        let slot = |name: usize| match name {
            0..FIRST_WRITTEN => name,
            FIRST_WRITTEN..FIRST_CONSTANTS => name - FIRST_WRITTEN,
            _ => name - FIRST_CONSTANTS,
        };
        let entries = names.iter().enumerate().map(|(entry, &name)| (entry as u32) << 16 | 0x800 | slot(name) as u32);
        head.chunks(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).chain(entries).collect()
    }

    #[test]
    fn a_part_reads_what_the_last_part_before_it_left() {
        let cuts = cuts();
        let mut first = Context::new();
        first.bind(SKY, 0x1000);
        first.bind(WATER, 0x2000);
        first.bind(FOG, 0x3000);
        keep(&cuts, 0, &first, 1);
        let mut second = Context::of_a_later_part();
        second.bind(SKY, 0x4000);
        second.bind(FOG, 0);
        keep(&cuts, 1, &second, 1);
        let find = |name, earlier| find(&cuts, name, earlier, 1, |_| Reached::Yes);
        assert_eq!([SKY, WATER, FOG].map(|n| find(n, 0b01)), [bound(0x1000, 0), bound(0x2000, 0), bound(0x3000, 0)]);
        assert_eq!(find(SKY, 0b11), bound(0x4000, 1));
        assert_eq!(find(WATER, 0b11), bound(0x2000, 0));
        assert_eq!(find(FOG, 0b11), Found::Nothing, "the second part took it away itself");
        assert_eq!(find(SKY + 1, 0b11), Found::Nothing, "nobody bound it");
    }

    #[test]
    fn a_table_takes_over_only_the_names_its_part_did_not_touch() {
        let cuts = cuts();
        let mut before = Context::new();
        let names = [SKY, SKY + 1, SKY + 2, WATER, WATER + 1, FOG];
        for (name, to) in names.into_iter().zip([0x1000, 0x1100, 0x1200, 0x2000, 0x2100, 0x5000]) {
            before.bind(name, to);
        }
        keep(&cuts, 0, &before, 1);
        for (shared, counts) in [(false, [0, 4, 0, 1, 1]), (true, [3, 1, 1, 0, 1])] {
            let mut context = Context::of_a_later_part();
            context.bind(SKY + 1, 0x9900);
            context.bind(SKY + 2, 0);
            let layout = layout(counts, &[SKY, SKY + 1, SKY + 2, SKY + 3, WATER, FOG]);
            context.take_over(&cuts, &layout, shared, 0b001);
            let names = [SKY, SKY + 1, SKY + 2, SKY + 3, WATER, FOG];
            assert_eq!(names.map(|n| context.bound(n)), [0x1000, 0x9900, 0, 0, 0x2000, 0x5000]);
            assert_eq!(context.bound(WATER + 1), untouched(), "a name the table does not hold stays as it was");
        }
    }

    #[test]
    fn a_name_a_part_only_took_over_is_still_the_one_the_part_before_left() {
        let cuts = cuts();
        let mut first = Context::new();
        first.bind(SKY, 0x1000);
        first.bind(WATER, 0x2000);
        keep(&cuts, 0, &first, 1);
        let mut second = Context::of_a_later_part();
        let mut given =
            second.take_over(&cuts, &layout([0, 2, 0, 1, 1], &[SKY, SKY + 1, WATER, FOG]), false, 0b01);
        assert_eq!([SKY, SKY + 1, WATER, FOG].map(|n| second.bound(n)), [0x1000, 0, 0x2000, 0]);
        second.bind(WATER, 0x9000);
        unsafe { give_back(second.at(), &mut given) };
        keep(&cuts, 1, &second, 1);
        assert_eq!([SKY, SKY + 1, WATER, FOG].map(|n| cuts[1].never_touched(n)), [true, true, false, true]);
        let third = |name| find(&cuts, name, 0b11, 1, |_| Reached::Yes);
        assert_eq!([SKY, WATER, FOG].map(third), [bound(0x1000, 0), bound(0x9000, 1), Found::Nothing]);
    }

    #[test]
    fn a_part_that_did_not_reach_its_cut_leaves_nothing() {
        let cuts = cuts();
        let mut context = Context::new();
        context.bind(SKY, 0x1000);
        keep(&cuts, 0, &context, 1);
        assert_eq!(find(&cuts, SKY, 0b01, 2, |_| Reached::Yes), Found::Nothing, "kept by another frame");
        assert_eq!(find(&cuts, SKY, 0b01, 1, |_| Reached::No), Found::Nothing);
    }

    #[test]
    fn a_name_a_part_never_touched_is_not_waited_for() {
        let group = Group::new();
        group.start();
        let asked = [(2, FOG), (2, FOG), (3, FOG), (2, SKY)].map(|(part, name)| group.asked.first(part, name));
        assert_eq!(asked, [true, false, true, true]);
        let mut second = Context::of_a_later_part();
        second.bind(SKY, 0x1000);
        second.bind(WATER, 0);
        assert_eq!(keep(&group.cuts, 1, &second, 1), None);
        let never = |name| group.cuts[1].never_touched(name);
        assert_eq!([SKY, WATER, FOG].map(never), [false, false, true], "taking a name away touches it too");
        second.bind(FOG, 0x5000);
        assert_eq!(keep(&group.cuts, 1, &second, 1), Some(FOG), "read by a later part before its first bind: told");
        assert!(!never(FOG), "and waited for from then on");
        assert_eq!(keep(&group.cuts, 1, &second, 1), None);
        assert!(never(SKY + 1));
        group.start();
        second.bind(SKY + 1, 0x1000);
        assert_eq!(keep(&group.cuts, 1, &second, 2), None, "the frame before does not count");
        assert_eq!(find(&group.cuts, SKY, 0b10, 2, |_| Reached::NotNeeded), Found::Nothing);
    }

    #[test]
    fn a_view_made_inside_the_context_outlives_it() {
        let cuts = cuts();
        let view = (SKY, 0x3_21A0 + SKY * 32, VIEW_DESCRIPTOR);
        for (name, inside, at) in [view, (FOG, 0x7440 + 0x25 * 64, CONSTANTS_DESCRIPTOR)] {
            let mut context = Context::new();
            let mut descriptor = [1u64, 2, 3, 4];
            context.0[inside / 8 + at] = descriptor.as_ptr() as usize;
            context.0[inside / 8 + 1] = 0x7777;
            let object = context.at() + inside;
            context.bind(name, object);
            keep(&cuts, 0, &context, 1);
            context.0.fill(0);
            descriptor.fill(9);
            std::hint::black_box(&descriptor);
            let found = find(&cuts, name, 0b01, 1, |_| Reached::Yes);
            let Found::Bound { at: kept, size: 0, by: 0 } = found else { panic!("{name:#x}: {found:?}") };
            assert_ne!(kept, object);
            let object = unsafe { (kept as *const [usize; 8]).read() };
            assert_eq!(object[1], 0x7777);
            assert_eq!(unsafe { (object[at] as *const [u64; 4]).read() }, [1, 2, 3, 4]);
        }
    }

    #[test]
    fn a_view_made_on_the_stack_of_a_part_outlives_it_too() {
        let cuts = cuts();
        let mut context = Context::new();
        let mut descriptor = [5u64, 6, 7, 8];
        let mut object = [0usize; 8];
        object[VIEW_DESCRIPTOR] = descriptor.as_ptr() as usize;
        context.bind(SKY, object.as_ptr() as usize);
        context.bind(SKY + 1, object[4..].as_ptr() as usize);
        assert!(own_stack().contains(&context.bound(SKY)));
        keep(&cuts, 0, &context, 1);
        (object, descriptor) = ([9; 8], [9; 4]);
        std::hint::black_box((&object, &descriptor));
        let Found::Bound { at, .. } = find(&cuts, SKY, 0b01, 1, |_| Reached::Yes) else { panic!("nothing left") };
        let object = unsafe { (at as *const [usize; 8]).read() };
        assert_eq!(unsafe { (object[VIEW_DESCRIPTOR] as *const [u64; 4]).read() }, [5, 6, 7, 8]);
        assert_eq!(find(&cuts, SKY + 1, 0b01, 1, |_| Reached::Yes), Found::Nothing, "no view there any more");
    }

    #[test]
    fn data_no_draw_has_read_yet_goes_along_as_it_was_at_the_cut() {
        let cuts = cuts();
        let mut row = [7u8; 0x40];
        let mut before = Context::new();
        before.bind(FOG, row.as_ptr() as usize);
        *before.size(FOG) = 0x40;
        before.bind(SKY, 0x10);
        *before.size(SKY) = 0x20;
        keep(&cuts, 0, &before, 1);
        row.fill(9);
        std::hint::black_box(&row);
        let mut context = Context::of_a_later_part();
        context.take_over(&cuts, &layout([0, 1, 0, 0, 1], &[SKY, FOG]), false, 0b001);
        assert_eq!(*context.size(FOG), 0x40, "the title still copies it itself");
        assert_eq!(unsafe { (context.bound(FOG) as *const [u8; 0x40]).read() }, [7; 0x40]);
        assert_eq!(find(&cuts, SKY, 0b01, 1, |_| Reached::Yes), Found::Lost { by: 0 }, "nothing readable there");
        assert_eq!((context.bound(SKY), *context.size(SKY)), (0, 0));
        let mut object = [0usize; 8];
        assert!(!readable(object.as_ptr() as usize, SKY) && !readable(0x10, SKY));
        object[VIEW_DESCRIPTOR] = row.as_ptr() as usize;
        assert!(readable(object.as_ptr() as usize, SKY) && !readable(object.as_ptr() as usize, FOG));
    }

    #[test]
    fn a_part_waits_for_the_cut_of_the_part_it_reads_from() {
        let group = Arc::new(Group::new());
        group.start();
        let mut context = Context::new();
        context.bind(SKY, 0x1000);
        let later = std::thread::spawn({
            let group = group.clone();
            move || {
                find(&group.cuts, SKY, 0b01, 1, |by| {
                    match group.marks.wait(1, cut_mark(by), 0, Duration::from_secs(20)) {
                        true => Reached::Yes,
                        false => Reached::No,
                    }
                })
            }
        });
        std::thread::sleep(Duration::from_millis(30));
        assert!(!later.is_finished());
        keep(&group.cuts, 0, &context, 1);
        group.marks.mark(cut_mark(0));
        assert_eq!(later.join().unwrap(), bound(0x1000, 0));
        assert!(!group.marks.wait(1, cut_mark(1), 0, Duration::from_millis(5)), "a wait has a limit");
    }

    #[test]
    fn a_part_waits_only_for_a_name_the_part_before_it_changes() {
        use coroq_hle::table_binds::first_bind;
        let group = &GROUPS[P11];
        let place = || place_of(Part::P11B, 0, |_| group.epoch.load(Ordering::Acquire));
        let ends = |context: &Context| {
            unsafe { group.cuts[0].keep(context.at(), place().epoch, true) };
            group.marks.mark(cut_mark(0));
        };
        let descriptor = Box::new([0u64; 4]);
        let mut view = Box::new([0usize; 8]);
        view[VIEW_DESCRIPTOR] = descriptor.as_ptr() as usize;
        let object = view.as_ptr() as usize;
        let mut first = Context::new();
        first.bind(SKY, object);
        group.start();
        ends(&first);
        assert_eq!([SKY, SKY + 1].map(|name| taken_over(place(), name)), [(object, 0), (0, 0)]);
        group.start();
        let started = std::time::Instant::now();
        assert_eq!(taken_over(place(), SKY + 1), (0, 0), "part A never touched it");
        assert_eq!(first_bind(0x30, || taken_over(place(), SKY)), (0, 0), "any phase may fill that table first");
        assert!(started.elapsed() < UNSTARTED_MOST && !order::P11_WHOLE.holds());
        let later = std::thread::spawn({
            let place = place();
            move || taken_over(place, SKY)
        });
        std::thread::sleep(Duration::from_millis(30));
        assert!(!later.is_finished(), "part A changes it and has not ended");
        ends(&first);
        assert_eq!(later.join().unwrap(), (object, 0));
        group.start();
        assert_eq!(table_in_order(|| first_bind(0x30, || taken_over(place(), SKY))), (0, 0));
        assert!(order::P11_WHOLE.holds(), "that table is always filled after part A: the phase stays whole");
        assert!(TABLE_AFTER_EARLIER.load(Ordering::Relaxed), "and the next one waits for part A");
        while order::P11_WHOLE.holds() {}
    }

    #[test]
    fn a_phase_stays_whole_while_the_title_binds_on_a_second_context() {
        const THREAD_MADE: usize = 0x043C_39A8;
        let reads_switch = [0x8A, 0x0D, 0xAB, 0xFF, 0x57, 0x06];
        title_image::assert_holds(THREAD_MADE, &reads_switch);
        assert_eq!(title_image::aims_at(THREAD_MADE, &reads_switch, 2, 0), sites::ASYNC_COMPUTE);
        let page = sites::ASYNC_COMPUTE & !0xFFF;
        let base = title_image::with_pages(page + 0x1000, &[page..page + 0x1000]);
        assert!(!second_context(base));
        title_image::write(base + sites::ASYNC_COMPUTE, &[1]);
        assert!(second_context(base));
    }

    #[test]
    fn each_part_comes_after_the_parts_the_title_runs_before_it() {
        let place = |part, tier| place_of(part, tier, |_| 0);
        let earlier = |part, tier| place(part, tier).earlier;
        let four = [Part::LightA, Part::LightA2, Part::LightB, Part::LightC];
        assert_eq!(four.map(|p| earlier(p, 4)), [0, 0b001, 0b011, 0b111]);
        assert_eq!([Part::LightA, Part::LightB, Part::LightC].map(|p| earlier(p, 3)), [0, 0b001, 0b101]);
        assert_eq!([Part::LightA, Part::LightB].map(|p| earlier(p, 2)), [0, 0b001]);
        assert_eq!([Part::P11A, Part::P11B].map(|p| earlier(p, 0)), [0, 0b001]);
        for part in [Part::LightA, Part::LightA2, Part::LightB, Part::P11A] {
            assert!(usize::from(place(part, 4).part) < CUTS);
        }
        assert_eq!([0, 1, 2, 3].map(cut_mark), [1, 2, 4, 8]);
    }

    #[test]
    fn a_table_is_filled_from_the_places_read_here() {
        const FILL: usize = 0x04D9_EFD0;
        let from_platform = |at: usize| (at as i32 - PLATFORM as i32).to_le_bytes();
        title_image::assert_holds(FILL + 0x10, &[0x80, 0x7A, 0x0B, 0x00]);
        title_image::assert_holds(FILL + 0x24, &[0x4C, 0x8D, 0x62, LAYOUT_ENTRIES as u8]);
        title_image::assert_holds(FILL + 0x46, &[0x41, 0x81, 0xE7, 0xFF, 0x07, 0x00, 0x00]);
        assert_eq!(ENTRY_NAME.to_le_bytes(), [0xFF, 0x07, 0x00, 0x00]);
        title_image::assert_holds(FILL + 0xE8, &[0x80, 0x7F, 0x0D, 0x00]);
        title_image::assert_holds(FILL + 0xEE, &[0x80, 0x7F, 0x0F, 0x00]);
        let views = [(0x55, VIEW_SIZES), (0x62, VIEWS), (0x1B2, WRITTEN_VIEWS)];
        for (at, place) in views.into_iter().chain([(0x114, CONSTANT_SIZES), (0x125, CONSTANTS)]) {
            title_image::assert_holds(FILL + at, &from_platform(place));
        }
        title_image::assert_holds(FILL + 0x6F, &[0x48, 0x83, 0xC0, (VIEW_DESCRIPTOR * 8) as u8]);
        title_image::assert_holds(FILL + 0x129, &[0x48, 0x8D, 0x50, (CONSTANTS_DESCRIPTOR * 8) as u8]);
    }

    #[test]
    fn a_shared_table_is_filled_from_the_same_places() {
        const FILL: usize = sites::SHARED_FILL;
        title_image::assert_holds(FILL, &sites::SHARED_FILL_ENTRY);
        title_image::assert_holds(FILL + 0xE, &[0x4C, 0x8B, 0x7A, SHARED_LAYOUT as u8]);
        title_image::assert_holds(FILL + 0x18, &[0x49, 0x83, 0xE7, 0xFC]);
        for (at, count) in [(0x1C, 0xA), (0x21, 0xB), (0x67, 0xC), (0x6C, 0xD), (0x9B, 0xF)] {
            title_image::assert_holds(FILL + at + 4, &[count]);
        }
        title_image::assert_holds(FILL + 0x26, &[0x49, 0x8D, 0x5F, LAYOUT_ENTRIES as u8]);
        for (at, place) in [(0x42, VIEW_SIZES), (0x8A, WRITTEN_VIEWS), (0xBE, CONSTANT_SIZES), (0xCB, CONSTANTS)] {
            title_image::assert_holds(FILL + at, &(place as u32).to_le_bytes());
        }
        title_image::assert_holds(FILL + 0x4F, &[0x4E, 0x8B, 0x44, 0xF7, VIEWS as u8]);
    }
}
