// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::sync::OnceLock;

use coroq_shader::UsedResource;
use coroq_shader::emit::UserData;

use crate::diag::turns::Turns;
use crate::pipeline::host::{BundlePlan, HostPipeline, Stage};
use crate::pipeline::zones::Lease;
use crate::submission::tablefill::{self, N};

use super::tables::{OnePass, TableRead};

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_PROGRAM_SHEETS";
static TURNS: Turns = Turns::of(SWITCH);

#[cfg(test)]
thread_local! {
    pub(super) static ON_A_SHEET: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn sheets() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).map_or(cfg!(test), |value| value.trim() == "1");
        tracing::info!(
            on,
            "programs: what a bind reads of a program is {} ({SWITCH}{})",
            if on { "kept side by side in one block" } else { "read where its making left it" },
            if on { "" } else { "=1: kept side by side in one block" }
        );
        on
    })
}

#[inline]
fn on_now() -> bool {
    #[cfg(test)]
    if !ON_A_SHEET.get() {
        return false;
    }
    sheets() && TURNS.on()
}

#[inline]
pub(super) fn of<'p>(program: &'p Lease<'_>) -> Option<&'p Sheet> {
    if !on_now() {
        return None;
    }
    let sheet = program.sheet();
    tablefill::add(if sheet.is_some() { N::SheetsRead } else { N::SheetsLacking }, 1);
    sheet
}

pub(super) type RootView = (u8, u32);
pub(super) type Constants = (u8, u32, u32);
pub(super) type RawView = (u8, u8, u32, u32, u32);
pub(super) type TableView = (u8, u8, u32, u8, u32);
pub(super) type Samplers = (u8, u32, u8, u32);
pub(super) type Together = (u8, u8, u8, u32, u8);

#[derive(Clone, Copy)]
pub(super) struct Bundle<'a> {
    pub(super) id: u64,
    pub(super) param: u32,
    pub(super) count: u8,
    pub(super) entries: &'a [Together],
}

impl<'a> From<&'a BundlePlan> for Bundle<'a> {
    #[inline]
    fn from(plan: &'a BundlePlan) -> Self {
        Bundle { id: plan.id, param: plan.param, count: plan.count, entries: &plan.entries }
    }
}

const LINE: usize = 64;
const PLACE: usize = 8;

#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct Line([MaybeUninit<u8>; LINE]);

struct Span<T> {
    at: u16,
    len: u16,
    of: PhantomData<fn() -> T>,
}

impl<T> Clone for Span<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Span<T> {}

const LISTS: u32 = 1;
const STORES: u32 = 1 << 1;
const STORES_BY_ADDRESS: u32 = 1 << 2;
const STANDS_IN: u32 = 1 << 3;
const WALKS: u32 = 1 << 4;
const MEMORY: u32 = 1 << 5;
const USER_DATA: u32 = 1 << 6;
const VOLATILE: u32 = 1 << 7;
const FEW_TABLES: u32 = 1 << 8;
const ONE_PASS: u32 = 1 << 9;
const PACKED: u32 = 1 << 10;
const DIRECT_ROWS: u32 = 1 << 11;
const BUNDLE: u32 = 1 << 12;
const WRITTEN_BUNDLE: u32 = 1 << 13;
const PROMOTES: u32 = 1 << 14;
const PROMOTES_VIEWS: u32 = 1 << 15;

#[derive(Clone, Copy)]
struct BundleHead {
    id: u64,
    param: u32,
    count: u8,
    entries: Span<Together>,
}

#[repr(C, align(64))]
struct Head {
    flags: u32,
    user_data: (u32, u32),
    words: u32,
    before: u32,
    constants: u16,
    tables: Span<TableRead>,
    bits: Span<u64>,
    direct: Span<(u32, u32, usize)>,
    direct_cbvs: Span<u32>,
    user_words: Span<UserData>,
    root_cbvs: Span<RootView>,
    root_srvs: Span<RootView>,
    root_uavs: Span<RootView>,
    promoted_cbvs: Span<Constants>,
    promoted_cbv_ends: Span<u32>,
    promoted_srvs: Span<RawView>,
    promoted_table_srvs: Span<TableView>,
    promoted_table_uavs: Span<TableView>,
    promoted_samplers: Span<Samplers>,
    promoted_slots: Span<u8>,
    biased: Span<u64>,
    table_used: Span<UsedResource>,
    bundles: [BundleHead; 2],
}

const _: () = assert!(size_of::<Head>() <= 3 * LINE && align_of::<Head>() == LINE);

pub(crate) struct Sheet {
    lines: Box<[Line]>,
    of: usize,
}

struct Writer {
    lines: Vec<Line>,
    end: usize,
}

impl Writer {
    fn put<T>(&mut self, all: &[T]) -> Option<Span<T>> {
        const { assert!(!std::mem::needs_drop::<T>() && align_of::<T>() <= PLACE) }
        let at = self.end.next_multiple_of(PLACE);
        self.write(at, all);
        Some(Span { at: u16::try_from(at / PLACE).ok()?, len: u16::try_from(all.len()).ok()?, of: PhantomData })
    }

    fn write<T>(&mut self, at: usize, all: &[T]) {
        let bytes = size_of_val(all);
        self.end = self.end.max(at + bytes);
        self.lines.resize(self.end.div_ceil(LINE), Line([MaybeUninit::uninit(); LINE]));
        unsafe { std::ptr::copy_nonoverlapping(all.as_ptr().cast::<u8>(), self.lines.as_mut_ptr().cast::<u8>().add(at), bytes) };
    }
}

impl Sheet {
    pub(crate) fn of(program: &HostPipeline) -> Option<Sheet> {
        let mut writer = Writer { lines: Vec::new(), end: program.stages.len() * size_of::<Head>() };
        for (k, stage) in program.stages.iter().enumerate() {
            let head = Head::of(stage, &mut writer)?;
            writer.write(k * size_of::<Head>(), std::slice::from_ref(&head));
        }
        let sheet = Sheet { lines: writer.lines.into_boxed_slice(), of: std::ptr::from_ref(program) as usize };
        #[cfg(test)]
        tests::tells_the_same(program, &sheet);
        Some(sheet)
    }

    pub(crate) fn is_of(&self, program: &HostPipeline) -> bool {
        self.of == std::ptr::from_ref(program) as usize
    }

    pub(super) fn bytes(&self) -> (u64, usize) {
        (self.lines.as_ptr() as u64, size_of_val(&*self.lines))
    }

    #[inline]
    fn head(&self, stage: usize) -> &Head {
        assert!((stage + 1) * size_of::<Head>() <= size_of_val(&*self.lines));
        unsafe { &*self.lines.as_ptr().cast::<Head>().add(stage) }
    }
}

impl Head {
    fn of(stage: &Stage, writer: &mut Writer) -> Option<Head> {
        let (t, plan) = (stage.translated(), &stage.plan);
        let read = StageReads::apart(stage);
        let pass = read.one_pass();
        let bundle = |writer: &mut Writer, plan: &Option<BundlePlan>| {
            let (id, param, count, entries) =
                plan.as_ref().map_or((0, 0, 0, &[][..]), |plan| (plan.id, plan.param, plan.count, &plan.entries[..]));
            Some(BundleHead { id, param, count, entries: writer.put(entries)? })
        };
        let flags = [
            (LISTS, read.lists()),
            (STORES, read.stores()),
            (STORES_BY_ADDRESS, read.stores_by_address()),
            (STANDS_IN, read.stands_in()),
            (WALKS, read.walks()),
            (MEMORY, read.memory()),
            (USER_DATA, stage.user_data.is_some()),
            (VOLATILE, read.reads_volatile()),
            (FEW_TABLES, stage.promoted_slots().is_some()),
            (ONE_PASS, pass.is_some()),
            (PACKED, pass.is_some_and(|pass| pass.packed)),
            (DIRECT_ROWS, pass.is_some_and(|pass| pass.direct_rows)),
            (BUNDLE, stage.promoted_bundle.is_some()),
            (WRITTEN_BUNDLE, stage.promoted_uav_bundle.is_some()),
            (PROMOTES, read.promotes()),
            (PROMOTES_VIEWS, read.promotes_views()),
        ];
        Some(Head {
            flags: flags.into_iter().filter(|(_, set)| *set).map(|(flag, _)| flag).sum(),
            user_data: stage.user_data.unwrap_or_default(),
            words: pass.map_or(0, |pass| pass.words),
            before: pass.map_or(0, |pass| pass.before),
            constants: pass.map_or(0, |pass| pass.constants),
            tables: writer.put(pass.map_or(&[], |pass| pass.tables))?,
            bits: writer.put(pass.map_or(&[], |pass| pass.bits))?,
            direct: writer.put(pass.map_or(&[], |pass| pass.direct))?,
            direct_cbvs: writer.put(&stage.direct_cbvs)?,
            promoted_srvs: writer.put(&stage.promoted_srvs)?,
            promoted_slots: writer.put(stage.promoted_slots().unwrap_or_default())?,
            promoted_table_srvs: writer.put(&stage.promoted_table_srvs)?,
            bundles: [bundle(writer, &stage.promoted_bundle)?, bundle(writer, &stage.promoted_uav_bundle)?],
            promoted_table_uavs: writer.put(&stage.promoted_table_uavs)?,
            promoted_cbvs: writer.put(&stage.promoted_cbvs)?,
            promoted_cbv_ends: writer.put(&stage.promoted_cbv_ends)?,
            promoted_samplers: writer.put(&stage.promoted_samplers)?,
            user_words: writer.put(if stage.user_data.is_some() { &t.host.user_data } else { &[] })?,
            root_cbvs: writer.put(&stage.root_cbvs)?,
            root_srvs: writer.put(&stage.root_srvs)?,
            root_uavs: writer.put(&stage.root_uavs)?,
            biased: writer.put(if plan.biased == [0; 4] { &[] } else { &plan.biased })?,
            table_used: writer.put(if plan.lists { &[] } else { &plan.table_used })?,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct StageReads<'a> {
    stage: &'a Stage,
    listed: Option<(&'a Head, &'a [Line])>,
}

impl<'a> StageReads<'a> {
    #[inline]
    pub(super) fn apart(stage: &'a Stage) -> Self {
        StageReads { stage, listed: None }
    }

    #[inline]
    pub(super) fn of(program: &'a HostPipeline, sheet: Option<&'a Sheet>, stage: usize) -> Self {
        StageReads { stage: &program.stages[stage], listed: sheet.map(|sheet| (sheet.head(stage), &*sheet.lines)) }
    }

    #[inline]
    pub(super) fn stage(self) -> &'a Stage {
        self.stage
    }

    #[inline]
    fn is(self, flag: u32, apart: impl FnOnce(&Stage) -> bool) -> bool {
        self.listed.map_or_else(|| apart(self.stage), |(head, _)| head.flags & flag != 0)
    }

    #[inline]
    fn all<T>(self, listed: impl FnOnce(&Head) -> Span<T>, apart: impl FnOnce(&'a Stage) -> &'a [T]) -> &'a [T] {
        let Some((head, lines)) = self.listed else { return apart(self.stage) };
        let span = listed(head);
        let (at, len) = (usize::from(span.at) * PLACE, usize::from(span.len));
        debug_assert!(at + len * size_of::<T>() <= size_of_val(lines));
        unsafe { std::slice::from_raw_parts(lines.as_ptr().cast::<u8>().add(at).cast::<T>(), len) }
    }

    #[inline]
    pub(super) fn lists(self) -> bool {
        self.is(LISTS, |stage| stage.plan.lists)
    }

    #[inline]
    pub(super) fn stores(self) -> bool {
        self.is(STORES, |stage| stage.translated().stores)
    }

    #[inline]
    pub(super) fn stores_by_address(self) -> bool {
        self.is(STORES_BY_ADDRESS, |stage| stage.translated().stores_by_address)
    }

    #[inline]
    pub(super) fn stands_in(self) -> bool {
        self.is(STANDS_IN, |stage| stage.translated().replaced)
    }

    #[inline]
    pub(super) fn walks(self) -> bool {
        self.is(WALKS, |stage| {
            stage.walks_listed || stage.heap_structures || stage.plan.memory || cfg!(feature = "diagnostics") && stage.plan.structures
        })
    }

    #[inline]
    pub(super) fn memory(self) -> bool {
        self.is(MEMORY, |stage| stage.plan.memory)
    }

    #[inline]
    pub(super) fn reads_volatile(self) -> bool {
        self.is(VOLATILE, |stage| stage.reads_volatile)
    }

    #[inline]
    pub(super) fn promotes_views(self) -> bool {
        self.is(PROMOTES_VIEWS, |stage| {
            !stage.promoted_table_srvs.is_empty()
                || stage.promoted_bundle.is_some()
                || !stage.promoted_table_uavs.is_empty()
                || stage.promoted_uav_bundle.is_some()
        })
    }

    #[inline]
    pub(super) fn promotes(self) -> bool {
        self.is(PROMOTES, |stage| {
            StageReads::apart(stage).promotes_views()
                || !stage.promoted_srvs.is_empty()
                || !stage.promoted_cbvs.is_empty()
                || !stage.promoted_samplers.is_empty()
        })
    }

    #[inline]
    pub(super) fn one_pass(self) -> Option<OnePass<'a>> {
        let Some((head, _)) = self.listed else {
            let (t, plan) = (self.stage.translated(), &self.stage.plan);
            return OnePass::of(&t.host, plan.direct_rows, t.lists_read()?, &plan.tables);
        };
        (head.flags & ONE_PASS != 0).then(|| OnePass {
            tables: self.all(|head| head.tables, |_| &[]),
            bits: self.all(|head| head.bits, |_| &[]),
            direct: self.all(|head| head.direct, |_| &[]),
            words: head.words,
            before: head.before,
            constants: head.constants,
            packed: head.flags & PACKED != 0,
            direct_rows: head.flags & DIRECT_ROWS != 0,
        })
    }

    #[inline]
    pub(super) fn table_used(self) -> &'a [UsedResource] {
        self.all(|head| head.table_used, |stage| &stage.plan.table_used)
    }

    #[inline]
    pub(super) fn direct_cbvs(self) -> &'a [u32] {
        self.all(|head| head.direct_cbvs, |stage| &stage.direct_cbvs)
    }

    #[inline]
    pub(super) fn user_data(self) -> Option<(u32, u32)> {
        match self.listed {
            Some((head, _)) => (head.flags & USER_DATA != 0).then_some(head.user_data),
            None => self.stage.user_data,
        }
    }

    #[inline]
    pub(super) fn user_words(self) -> &'a [UserData] {
        self.all(|head| head.user_words, |stage| &stage.translated().host.user_data)
    }

    #[inline]
    pub(super) fn root_cbvs(self) -> &'a [RootView] {
        self.all(|head| head.root_cbvs, |stage| &stage.root_cbvs)
    }

    #[inline]
    pub(super) fn root_srvs(self) -> &'a [RootView] {
        self.all(|head| head.root_srvs, |stage| &stage.root_srvs)
    }

    #[inline]
    pub(super) fn root_uavs(self) -> &'a [RootView] {
        self.all(|head| head.root_uavs, |stage| &stage.root_uavs)
    }

    #[inline]
    pub(super) fn biased(self, slot: u8) -> bool {
        let bits = self.all(|head| head.biased, |stage| &stage.plan.biased);
        bits.get(usize::from(slot / 64)).is_some_and(|bits| bits & 1 << (slot % 64) != 0)
    }

    #[inline]
    pub(super) fn promoted_srvs(self) -> &'a [RawView] {
        self.all(|head| head.promoted_srvs, |stage| &stage.promoted_srvs)
    }

    #[inline]
    pub(super) fn promoted_table_srvs(self) -> &'a [TableView] {
        self.all(|head| head.promoted_table_srvs, |stage| &stage.promoted_table_srvs)
    }

    #[inline]
    pub(super) fn promoted_table_uavs(self) -> &'a [TableView] {
        self.all(|head| head.promoted_table_uavs, |stage| &stage.promoted_table_uavs)
    }

    #[inline]
    pub(super) fn promoted_cbvs(self) -> &'a [Constants] {
        self.all(|head| head.promoted_cbvs, |stage| &stage.promoted_cbvs)
    }

    #[inline]
    pub(super) fn promoted_cbv_ends(self) -> &'a [u32] {
        self.all(|head| head.promoted_cbv_ends, |stage| &stage.promoted_cbv_ends)
    }

    #[inline]
    pub(super) fn promoted_samplers(self) -> &'a [Samplers] {
        self.all(|head| head.promoted_samplers, |stage| &stage.promoted_samplers)
    }

    #[inline]
    pub(super) fn promoted_slots(self) -> Option<&'a [u8]> {
        self.is(FEW_TABLES, |stage| stage.promoted_slots().is_some())
            .then(|| self.all(|head| head.promoted_slots, |stage| stage.promoted_slots().unwrap_or_default()))
    }

    #[inline]
    pub(super) fn promoted_bundle(self) -> Option<Bundle<'a>> {
        self.bundle(0, BUNDLE, |stage| &stage.promoted_bundle)
    }

    #[inline]
    pub(super) fn promoted_uav_bundle(self) -> Option<Bundle<'a>> {
        self.bundle(1, WRITTEN_BUNDLE, |stage| &stage.promoted_uav_bundle)
    }

    #[inline]
    fn bundle(self, k: usize, flag: u32, apart: impl FnOnce(&'a Stage) -> &'a Option<BundlePlan>) -> Option<Bundle<'a>> {
        let Some((head, _)) = self.listed else { return apart(self.stage).as_ref().map(Bundle::from) };
        (head.flags & flag != 0).then(|| {
            let BundleHead { id, param, count, .. } = head.bundles[k];
            Bundle { id, param, count, entries: self.all(|head| head.bundles[k].entries, |_| &[]) }
        })
    }
}
