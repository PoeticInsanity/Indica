// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::HostList;
use crate::pipeline::host::HostPipeline;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_READBACK, D3D12_QUERY_HEAP_DESC, D3D12_QUERY_HEAP_TYPE,
    D3D12_QUERY_HEAP_TYPE_TIMESTAMP, D3D12_QUERY_TYPE_TIMESTAMP, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER,
    D3D12_RESOURCE_STATE_COPY_DEST, D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ID3D12GraphicsCommandList, ID3D12GraphicsCommandList7,
    ID3D12QueryHeap, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{IUnknown, Interface};

#[cfg(test)]
pub(crate) mod costs;
mod drawn;
mod families;
mod frequencies;
pub(crate) mod named;
mod pictures;
mod pixels;
mod spans;
mod stretches;
pub(crate) mod unread;

pub(crate) use frequencies::report as log_frequencies;
pub(crate) use pictures::{a_layer_goes_again, goes_again, is_of_the_middle};

pub(crate) const GUEST_LIST_OPENING: &str = "list start, before a draw or dispatch";

const LAYER: &str = "layer: ";
const COPIES: &str = "title: ";
const BARRIERS: &str = "barriers: ";

pub(crate) const CLAMPS: &str = "layer: clamps of indirect records";
const LISTS: [&str; 2] = ["layer: lists of triangles", "layer: lists of triangles, other form"];

pub(crate) const TITLE_TEXTURE_COPIES: &str = "title: copies of textures";
pub(crate) const TITLE_BUFFER_COPIES: &str = "title: copies of buffers on the card";
pub(crate) const TITLE_CLEARS: &str = "title: clears of targets";
pub(crate) const TITLE_RESOLVES: &str = "title: resolves";

pub(crate) const TITLE_TRANSITIONS: &str = "barriers: the title's, a texture's layout changed behind earlier work";
pub(crate) const TITLE_LAYOUTS: &str = "barriers: the title's, a texture's layout changed, no work on one side";
pub(crate) const TITLE_LET_GO: &str = "barriers: the title's, textures let go of alone";
pub(crate) const TITLE_KEPT: &str = "barriers: the title's, waiting for the contents we keep alone";
pub(crate) const TITLE_BEHIND_WRITES: &str = "barriers: the title's, behind writes";
pub(crate) const TITLE_BEHIND_READS: &str = "barriers: the title's, behind reads alone";
pub(crate) const TITLE_NO_WAIT: &str = "barriers: the title's, no work on one side";
pub(crate) const TITLE_WAITS: &str = "barriers: the title's waits for earlier work";
pub(crate) const COPY_WAITS: &str = "barriers: the layer's, around a copy on the card";
pub(crate) const CLAMP_WAITS: &str = "barriers: the layer's, behind a clamp of an indirect record";
pub(crate) const DRAWN_WAITS: &str = "barriers: the layer's, for the work before a clamp of indirect records";

#[inline]
pub(crate) fn times() -> bool {
    coroq_telemetry::frame_waits::card_times()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Profile {
    Passes,
    Pipelines,
    Pixels,
    Barriers,
}

#[inline]
pub(crate) fn read_profile_mode() -> Option<Profile> {
    static PROFILE_MODE: OnceLock<Option<Profile>> = OnceLock::new();
    *PROFILE_MODE.get_or_init(|| {
        let value = std::env::var("COROQ_GPU_PROFILE").ok()?;
        let mode = match value.trim() {
            "" | "0" => return None,
            "pass" | "passes" => Profile::Passes,
            "barrier" | "barriers" => Profile::Barriers,
            "pixel" | "pixels" => Profile::Pixels,
            _ => Profile::Pipelines,
        };
        tracing::info!(
            "the card's time by pass and pipeline (COROQ_GPU_PROFILE={}): on; {}; a few lines every five seconds",
            value.trim(),
            match mode {
                Profile::Passes => Cow::Borrowed(
                    "draws marked where their targets or the title's phase change, dispatches where their program changes"
                ),
                Profile::Pipelines => Cow::Borrowed(
                    "draws marked where their pipeline, their targets or the title's phase change, dispatches where their \
                     program changes"
                ),
                Profile::Pixels => Cow::Owned(pixels::rule()),
                Profile::Barriers => Cow::Borrowed(
                    "marks only before the barriers and behind them, the work between two of them named by its first pass, so \
                     that passes with none between them still run together"
                ),
            }
        );
        Some(mode)
    })
}

pub fn profile_on() -> bool {
    read_profile_mode().is_some()
}

#[inline(always)]
fn sums() -> bool {
    times() || read_profile_mode().is_some()
}

pub(crate) fn measured() -> bool {
    sums()
}

#[inline(always)]
fn by_barriers() -> bool {
    read_profile_mode() == Some(Profile::Barriers)
}

#[inline(always)]
pub(crate) fn on() -> bool {
    takes_times() || named::on()
}

#[inline(always)]
pub(crate) fn takes_times() -> bool {
    coroq_telemetry::ON || sums()
}

#[inline(always)]
pub(crate) fn splits_draws_by_pipeline() -> bool {
    times()
}

fn max_marks_per_list() -> usize {
    if sums() { 4095 } else { 255 }
}

static DROPPED_MARKS: AtomicU64 = AtomicU64::new(0);

static PROFILE_DROPPED_MARKS: AtomicU64 = AtomicU64::new(0);

static FRAMES_SINCE_REPORT: AtomicU64 = AtomicU64::new(0);

static FRAMES_SINCE_PROFILE_REPORT: AtomicU64 = AtomicU64::new(0);

static FRAMES_WRITTEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[inline(always)]
pub(crate) fn count_timed_frame() {
    if times() {
        FRAMES_SINCE_REPORT.fetch_add(1, Ordering::Relaxed);
    }
    if read_profile_mode().is_some() {
        FRAMES_SINCE_PROFILE_REPORT.fetch_add(1, Ordering::Relaxed);
        drawn::next_frame();
    }
}

pub(crate) fn count_written_frame(other_form: bool) {
    if read_profile_mode().is_some() {
        FRAMES_WRITTEN[usize::from(other_form)].fetch_add(1, Ordering::Relaxed);
    }
}

fn frames_by_turn(shown: f64) -> [f64; 2] {
    let [without, with] = FRAMES_WRITTEN.each_ref().map(|frames| frames.swap(0, Ordering::Relaxed) as f64);
    match super::turns::other_form() {
        _ if with + without > 0.0 => [with, without],
        true => [shown, 0.0],
        false => [0.0, shown],
    }
}

thread_local! {
    static GUEST_PHASE: Cell<Option<&'static str>> = const { Cell::new(None) };
}

pub fn name_guest_phase(what: Option<&'static str>) -> Option<&'static str> {
    crate::tape::note(crate::tape::Hook::Phase, &[], &[(0, what.unwrap_or_default().as_bytes())]);
    GUEST_PHASE.replace(what)
}

pub(crate) fn guest_phase() -> Option<&'static str> {
    GUEST_PHASE.get()
}

pub(crate) struct QueryHeap {
    pub(crate) heap: ID3D12QueryHeap,
    pub(crate) back: ID3D12Resource,
    pub(crate) at: *const u64,
    count: u32,
}

struct TimingMark {
    scope: Option<&'static str>,
    name: Cow<'static, str>,
    pass: Option<&'static str>,
    calls: u32,
    waits: u32,
}

impl TimingMark {
    fn barriers(&self) -> bool {
        self.pass.is_none() && self.name.starts_with(BARRIERS)
    }
}

#[derive(Default)]
struct TimingRecord {
    stamps: Option<QueryHeap>,
    drawn: Option<drawn::Queries>,
    marks: Vec<TimingMark>,
    on: bool,
    named: bool,
    counts: bool,
    closed: usize,
    probed: bool,
    first: Vec<u64>,
}

unsafe impl Send for TimingRecord {}

impl TimingRecord {
    fn end_counts(&mut self, zones: &ListTiming, waits: u32) {
        let calls = zones.calls.swap(0, Ordering::Relaxed);
        if let Some(last) = self.marks.last_mut() {
            (last.calls, last.waits) = (calls, waits);
        }
    }

    fn start_counts(&mut self) {
        self.counts = self.on && read_profile_mode().is_some() && drawn::now();
        if self.counts && self.drawn.is_none() {
            self.drawn = crate::host::host().and_then(|host| drawn::Queries::new(&host.device));
        }
        if let Some(drawn) = &mut self.drawn {
            drawn.clear();
        }
    }

    fn counting(&mut self) -> Option<&mut drawn::Queries> {
        self.drawn.as_mut().filter(|_| self.counts)
    }
}

#[derive(Default)]
pub(crate) struct ListTiming {
    key: AtomicU64,
    run: AtomicU64,
    open: AtomicU64,
    calls: AtomicU32,
    within: AtomicBool,
    marks: Mutex<TimingRecord>,
}

impl ListTiming {
    fn marks(&self) -> std::sync::MutexGuard<'_, TimingRecord> {
        self.marks.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn reset(&self) {
        if !on() {
            return;
        }
        self.key.store(0, Ordering::Relaxed);
        self.end_run();
        self.calls.store(0, Ordering::Relaxed);
        self.within.store(false, Ordering::Relaxed);
        let mut m = self.marks();
        m.marks.clear();
        m.first.clear();
        (m.on, m.named, m.closed, m.probed) = (false, false, 0, false);
    }

    fn end_run(&self) {
        self.run.store(0, Ordering::Relaxed);
        self.open.store(0, Ordering::Relaxed);
    }

    fn joins_the_work_before(&self) -> bool {
        by_barriers() && self.within.swap(true, Ordering::Relaxed)
    }
}

pub(crate) fn stamps(count: u32) -> Option<QueryHeap> {
    queries(D3D12_QUERY_HEAP_TYPE_TIMESTAMP, count)
}

pub(crate) fn queries(kind: D3D12_QUERY_HEAP_TYPE, count: u32) -> Option<QueryHeap> {
    let device = &crate::host::host()?.device;
    let mut heap: Option<ID3D12QueryHeap> = None;
    let mut back: Option<ID3D12Resource> = None;
    let readback = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: u64::from(count) * 8 * 2,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut at = std::ptr::null_mut();
    unsafe {
        device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: kind, Count: count, NodeMask: 0 }, &mut heap).ok()?;
        device
            .CreateCommittedResource(&readback, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut back)
            .ok()?;
        back.as_ref()?.Map(0, None, Some(&mut at)).ok()?;
    }
    crate::memory::host_pools::committed(crate::memory::host_pools::Pool::Diagnostics, &readback, back.as_ref()?);
    crate::memory::host_pools::query_heap(heap.as_ref()?, count);
    Some(QueryHeap { heap: heap?, back: back?, at: at.cast(), count })
}

#[inline(always)]
pub(crate) fn mark(list: &HostList, what: u64, name: impl FnOnce() -> Cow<'static, str>) {
    if !on() {
        return;
    }
    let key = scoped(what);
    if list.zones.key.load(Ordering::Relaxed) != key {
        turns_to(list, key, name(), None);
    }
}

fn last_name(list: &HostList) -> Option<Cow<'static, str>> {
    list.zones.marks().marks.last().map(|mark| mark.name.clone())
}

#[inline(always)]
fn scoped(what: u64) -> u64 {
    (what ^ GUEST_PHASE.get().map_or(0, |s| (s.as_ptr() as u64).rotate_left(32))) | 1
}

#[inline(always)]
pub(crate) fn own(list: &HostList, name: &'static str) {
    if !on() {
        return;
    }
    mark(list, name.as_ptr() as u64, || Cow::Borrowed(name));
    list.zones.within.store(false, Ordering::Relaxed);
    list.zones.calls.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn lists_of_triangles(list: &HostList) {
    if on() {
        own(list, LISTS[usize::from(super::turns::other_form())]);
    }
}

#[inline(always)]
pub(crate) fn title_work(list: &HostList, name: &'static str) {
    if !on() {
        return;
    }
    if !list.zones.joins_the_work_before() {
        mark(list, name.as_ptr() as u64, || Cow::Borrowed(name));
    }
    list.zones.calls.fetch_add(1, Ordering::Relaxed);
}

static WAITED: Mutex<Option<std::collections::HashMap<usize, u32>>> = Mutex::new(None);

fn identity(list: &impl Interface) -> usize {
    list.cast::<IUnknown>().map_or(0, |list| list.as_raw() as usize)
}

#[inline(always)]
#[track_caller]
pub(crate) fn waited(list: &ID3D12GraphicsCommandList7, waits: impl FnOnce() -> bool) {
    let by_origin = crate::submission::barriers::origins::on();
    if (by_origin || read_profile_mode().is_some()) && waits() {
        if by_origin {
            crate::submission::barriers::origins::written(std::panic::Location::caller());
        }
        if read_profile_mode().is_some() {
            count_wait(list);
        }
    }
}

#[cold]
fn count_wait(list: &ID3D12GraphicsCommandList7) {
    let mut waited = WAITED.lock().unwrap_or_else(|e| e.into_inner());
    *waited.get_or_insert_with(Default::default).entry(identity(list)).or_default() += 1;
}

fn take_waits(list: &ID3D12GraphicsCommandList) -> u32 {
    let mut waited = WAITED.lock().unwrap_or_else(|e| e.into_inner());
    waited.as_mut().and_then(|waited| waited.remove(&identity(list))).unwrap_or(0)
}

#[inline(always)]
pub(crate) fn barriers(list: &HostList, name: impl FnOnce() -> &'static str) {
    if by_barriers() {
        mark_barriers(list, name());
    }
}

#[cold]
fn mark_barriers(list: &HostList, name: &'static str) {
    const BETWEEN_WORK: u64 = u64::MAX;
    list.zones.within.store(false, Ordering::Relaxed);
    if list.zones.key.load(Ordering::Relaxed) != BETWEEN_WORK {
        turns_to(list, BETWEEN_WORK, Cow::Borrowed(name), None);
    }
}

const DISPATCHES: [&str; 2] = ["dispatches", "dispatches, other form"];

#[inline(always)]
pub(crate) fn mark_pass(
    list: &HostList,
    pipeline: u64,
    targets: u64,
    compute: bool,
    name: impl FnOnce() -> Cow<'static, str>,
    targets_name: impl FnOnce() -> Cow<'static, str>,
) {
    open_pass(list, pipeline, targets, compute, name, targets_name);
    list.zones.calls.fetch_add(1, Ordering::Relaxed);
}

#[inline(always)]
fn open_pass(
    list: &HostList,
    pipeline: u64,
    targets: u64,
    compute: bool,
    name: impl FnOnce() -> Cow<'static, str>,
    targets_name: impl FnOnce() -> Cow<'static, str>,
) {
    if list.zones.joins_the_work_before() {
        return;
    }
    if !compute && read_profile_mode() == Some(Profile::Pixels) {
        open_run(list, pipeline, targets, name, targets_name);
        return;
    }
    let by_pipeline = compute || times() || read_profile_mode() == Some(Profile::Pipelines);
    let what = match (compute, by_pipeline) {
        (true, _) => pipeline,
        (false, true) => pipeline ^ targets.rotate_left(29),
        (false, false) => targets,
    };
    let key = scoped(what);
    if list.zones.key.load(Ordering::Relaxed) == key {
        return;
    }
    let dispatches = || DISPATCHES[usize::from(super::turns::other_form())];
    let pass = if compute { dispatches() } else { pass_name(targets, targets_name) };
    let name = if by_pipeline { name() } else { Cow::Borrowed(pass) };
    turns_to(list, key, name, Some(pass));
}

fn open_run(
    list: &HostList,
    pipeline: u64,
    targets: u64,
    name: impl FnOnce() -> Cow<'static, str>,
    targets_name: impl FnOnce() -> Cow<'static, str>,
) {
    let zones = &list.zones;
    let key = scoped(pipeline ^ targets.rotate_left(29));
    if zones.key.swap(key, Ordering::Relaxed) == key {
        return;
    }
    let of = |name: &'static str| scoped(targets ^ (name.as_ptr() as u64).rotate_left(29));
    let program = pixels::program(pipeline, name);
    let run = of(program);
    if zones.run.swap(run, Ordering::Relaxed) == run {
        return;
    }
    let pass = pass_name(targets, targets_name);
    let name = if pixels::timed(pass, program) || zones.marks().counts { program } else { pixels::SHORT };
    if zones.open.load(Ordering::Relaxed) == of(name) {
        return;
    }
    turns_to(list, key, Cow::Borrowed(name), Some(pass));
    zones.run.store(run, Ordering::Relaxed);
    zones.open.store(of(name), Ordering::Relaxed);
}

fn pass_name(targets: u64, make: impl FnOnce() -> Cow<'static, str>) -> &'static str {
    let names = || PASS_NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&name) = names().as_ref().and_then(|(by_key, _)| by_key.get(&targets)) {
        return name;
    }
    let text = make();
    let mut names = names();
    let (by_key, by_text) = names.get_or_insert_with(Default::default);
    let name = match by_text.get(text.as_ref()) {
        Some(&name) => name,
        None => {
            let name: &'static str = Box::leak(text.as_ref().to_owned().into_boxed_str());
            by_text.insert(name.to_owned(), name);
            name
        }
    };
    by_key.insert(targets, name);
    name
}

type PassNames = (std::collections::HashMap<u64, &'static str>, std::collections::HashMap<String, &'static str>);
static PASS_NAMES: Mutex<Option<PassNames>> = Mutex::new(None);

fn turns_to(list: &HostList, key: u64, name: Cow<'static, str>, pass: Option<&'static str>) {
    let (zones, scope) = (&list.zones, GUEST_PHASE.get());
    if named::on() {
        let ends = std::mem::replace(&mut zones.marks().named, true);
        list.list.names_pass(ends, Some(&named::text(scope, &name)));
    }
    if takes_times() {
        record_mark(list.list.for_a_timestamp(), zones, key, scope, name, pass);
    } else {
        zones.key.store(key, Ordering::Relaxed);
        zones.end_run();
    }
}

fn record_mark(
    list: &ID3D12GraphicsCommandList,
    zones: &ListTiming,
    key: u64,
    scope: Option<&'static str>,
    name: Cow<'static, str>,
    pass: Option<&'static str>,
) {
    zones.key.store(key, Ordering::Relaxed);
    zones.end_run();
    let mut m = zones.marks();
    if m.marks.is_empty() {
        m.on = sums() || coroq_telemetry::connected();
        if m.on && m.stamps.is_none() {
            m.stamps = stamps(max_marks_per_list() as u32 + 2);
            m.on = m.stamps.is_some();
        }
        m.start_counts();
    }
    if !m.on {
        return;
    }
    if m.marks.len() == max_marks_per_list() {
        DROPPED_MARKS.fetch_add(1, Ordering::Relaxed);
        PROFILE_DROPPED_MARKS.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let at = m.marks.len() as u32;
    if let Some(stamps) = &m.stamps {
        unsafe { list.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, at) };
    }
    if let Some(drawn) = m.counting() {
        drawn.turn(list, pass.filter(|pass| !DISPATCHES.contains(pass)).map(|_| at as usize));
    }
    m.end_counts(zones, take_waits(list));
    m.marks.push(TimingMark { scope, name, pass, calls: 0, waits: 0 });
}

pub(crate) fn close(list: &HostList) {
    if !on() {
        return;
    }
    if std::mem::take(&mut list.zones.marks().named) {
        list.list.names_pass(true, None);
    }
    if takes_times() {
        resolve_list_stamps(&list.list, &list.zones);
    }
}

fn resolve_list_stamps(list: &ID3D12GraphicsCommandList, zones: &ListTiming) {
    let mut m = zones.marks();
    let count = m.marks.len() as u32;
    if !m.on || count == 0 {
        return;
    }
    m.end_counts(zones, take_waits(list));
    if let Some(drawn) = m.counting() {
        drawn.resolve(list);
    }
    let Some(stamps) = &m.stamps else {
        return;
    };
    stamps.forget(count as usize + 2);
    let probed = times() && CLOSES_SEEN.fetch_add(1, Ordering::Relaxed) % PROBE_EVERY == 0;
    unsafe {
        list.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, count);
        if probed {
            let half = u64::from(stamps.count) * 8;
            list.ResolveQueryData(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, count + 1, &stamps.back, half);
            list.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, count + 1);
        }
        list.ResolveQueryData(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, count + 1 + u32::from(probed), &stamps.back, 0);
    }
    (m.closed, m.probed) = (count as usize + 1, probed);
}

const PROBE_EVERY: u64 = 8;

static CLOSES_SEEN: AtomicU64 = AtomicU64::new(0);

static RESOLVE_COSTS: [Mutex<Sum>; 2] = [const { Mutex::new(Sum { stretches: 0, ticks: 0, longest: 0, calls: 0, waits: 0 }) }; 2];

pub(crate) struct EngineListTiming {
    list: usize,
    zones: ListTiming,
    queue: usize,
    ahead: bool,
    at: Option<usize>,
    sent: SendRecord,
    picture: usize,
}

thread_local! {
    static ENGINE_LISTS: RefCell<Vec<EngineListTiming>> = const { RefCell::new(Vec::new()) };
}

static SPARE_ENGINE_TIMINGS: Mutex<Vec<EngineListTiming>> = Mutex::new(Vec::new());

pub(crate) fn open_engine_list_timing(list: &ID3D12GraphicsCommandList, ahead: bool, name: &'static str) {
    crate::host::name(list, || name.to_owned());
    if named::on() {
        named::opens(list, name);
    }
    if !takes_times() || !(sums() || coroq_telemetry::connected()) {
        return;
    }
    let spare = SPARE_ENGINE_TIMINGS.lock().unwrap_or_else(|e| e.into_inner()).pop();
    let mut timing = match spare {
        Some(timing) => timing,
        None => {
            let Some(stamps) = stamps(4) else {
                return;
            };
            let zones = ListTiming::default();
            zones.marks().stamps = Some(stamps);
            let (sent, picture) = (SendRecord::default(), pictures::THE_TITLES);
            EngineListTiming { list: 0, zones, queue: 0, ahead: false, at: None, sent, picture }
        }
    };
    timing.zones.reset();
    (timing.list, timing.queue, timing.ahead, timing.at) = (list.as_raw() as usize, crate::submission::queue::host_queues::GRAPHICS, ahead, None);
    (timing.sent, timing.picture) = (SendRecord::default(), pictures::THE_TITLES);
    record_mark(list, &timing.zones, name.as_ptr() as u64 | 1, None, Cow::Borrowed(name), None);
    ENGINE_LISTS.with(|l| l.borrow_mut().push(timing));
}

pub(crate) fn split_engine_list_timing(list: &ID3D12GraphicsCommandList, name: &'static str) {
    if named::on() {
        named::splits(list, name);
    }
    if !takes_times() {
        return;
    }
    let at = list.as_raw() as usize;
    ENGINE_LISTS.with(|layers| {
        let mut layers = layers.borrow_mut();
        let Some(timing) = layers.iter_mut().rev().find(|x| x.list == at && x.zones.marks().closed == 0) else { return };
        let marks = timing.zones.marks().marks.len();
        if marks == 1 {
            record_mark(list, &timing.zones, name.as_ptr() as u64 | 1, None, Cow::Borrowed(name), None);
        }
    });
}

pub(crate) fn close_engine_list_timing(list: &ID3D12GraphicsCommandList) {
    if named::on() {
        named::closes(list);
    }
    if !takes_times() {
        return;
    }
    let at = list.as_raw() as usize;
    ENGINE_LISTS.with(|layers| {
        if let Some(timing) = layers.borrow_mut().iter_mut().rev().find(|x| x.list == at && x.zones.marks().closed == 0) {
            resolve_list_stamps(list, &timing.zones);
            if timing.ahead
                && sums()
                && let Some(host) = crate::host::host()
            {
                timing.sent = SendRecord::now(host, crate::submission::queue::host_queues::GRAPHICS);
            }
        }
    });
}

pub(crate) const WAIT_ON_COPY_QUEUE: u8 = 1;
pub(crate) const WAIT_ON_OTHER_QUEUE: u8 = 2;
pub(crate) const WAIT_ON_RELAY_FETCH: u8 = 4;

static PENDING_WAITS: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];

pub(crate) fn behind(queue: usize, what: u8) {
    if sums() {
        PENDING_WAITS[queue].fetch_or(what, Ordering::Relaxed);
    }
}

fn describe_waits(behind: u8) -> &'static str {
    match behind {
        0 => "no wait put on the queue",
        WAIT_ON_COPY_QUEUE => "behind a wait for the copy queue",
        WAIT_ON_OTHER_QUEUE => "behind a wait for the other queue",
        WAIT_ON_RELAY_FETCH => "behind a wait for the relay's fetch",
        _ => "behind waits of several kinds",
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SendRecord {
    submission: u64,
    clock: u64,
    behind: u8,
}

impl SendRecord {
    fn now(host: &crate::host::Host, queue: usize) -> Self {
        static SEND_NUMBERS: AtomicU64 = AtomicU64::new(0);
        SendRecord {
            submission: SEND_NUMBERS.fetch_add(1, Ordering::Relaxed) + 1,
            clock: host.queue_clock(queue).map_or(0, |(now, _)| now),
            behind: PENDING_WAITS[queue].swap(0, Ordering::Relaxed),
        }
    }
}

thread_local! {
    static CURRENT_SEND: Cell<SendRecord> = const { Cell::new(SendRecord { submission: 0, clock: 0, behind: 0 }) };
}

pub(crate) fn record_send(host: &crate::host::Host, queue: usize) {
    if !sums() {
        return;
    }
    if CURRENT_SEND.get().submission == 0 {
        CURRENT_SEND.set(SendRecord::now(host, queue));
    } else {
        PENDING_WAITS[queue].store(0, Ordering::Relaxed);
    }
}

pub(crate) fn take_send_record() -> SendRecord {
    CURRENT_SEND.take()
}

pub(crate) fn place_engine_lists(run: usize, queue: usize) {
    if !on() {
        return;
    }
    ENGINE_LISTS.with(|layers| {
        for timing in layers.borrow_mut().iter_mut().filter(|x| !x.ahead && x.at.is_none()) {
            (timing.at, timing.queue) = (Some(run), queue);
        }
    });
}

pub(crate) fn take_engine_lists(runs: usize, queue: usize) -> Vec<EngineListTiming> {
    if !on() {
        return Vec::new();
    }
    place_engine_lists(runs, queue);
    let mut layers = ENGINE_LISTS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    layers.sort_by_key(|l| (l.at.unwrap_or(0), !l.ahead));
    layers
}

pub(crate) fn skip_engine_lists() {
    if !on() {
        return;
    }
    CURRENT_SEND.take();
    let layers = ENGINE_LISTS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    SPARE_ENGINE_TIMINGS.lock().unwrap_or_else(|e| e.into_inner()).extend(layers);
}

pub(crate) fn retire_engine_lists(layers: &mut Vec<EngineListTiming>, run: usize, sent: SendRecord) {
    if layers.is_empty() {
        return;
    }
    let n = layers.iter().take_while(|l| l.at.unwrap_or(0) <= run).count();
    let done: Vec<EngineListTiming> = layers.drain(..n).collect();
    for timing in &done {
        read_list_stamps(timing.queue, &timing.zones, if timing.ahead { timing.sent } else { sent }, timing.picture);
    }
    SPARE_ENGINE_TIMINGS.lock().unwrap_or_else(|e| e.into_inner()).extend(done);
}

struct Row {
    row: coroq_telemetry::CardRow,
    synced: Mutex<std::time::Instant>,
}

fn row(queue: usize) -> Option<&'static coroq_telemetry::CardRow> {
    static QUEUE_ROWS: [OnceLock<Option<Row>>; 2] = [const { OnceLock::new() }; 2];
    let host = crate::host::host()?;
    let row = QUEUE_ROWS[queue]
        .get_or_init(|| {
            let made = host.queue_clock(queue).and_then(|(now, hz)| {
                let name = ["card: graphics queue", "card: compute queue"][queue];
                coroq_telemetry::CardRow::new(name, now as i64, (1e9 / hz.max(1) as f64) as f32)
            });
            if made.is_none() {
                tracing::warn!(queue, "card time zones: none for this queue; its clock could not be read against ours");
            }
            made.map(|row| Row { row, synced: Mutex::new(std::time::Instant::now()) })
        })
        .as_ref()?;
    let mut synced = row.synced.lock().unwrap_or_else(|e| e.into_inner());
    if synced.elapsed().as_secs() >= 1
        && let Some((now, _)) = host.queue_clock(queue)
    {
        row.row.sync(now as i64);
        *synced = std::time::Instant::now();
    }
    Some(&row.row)
}

pub(crate) fn retire_guest_list(queue: usize, list: &HostList, sent: SendRecord) {
    if !on() {
        return;
    }
    read_list_stamps(queue, &list.zones, sent, pictures::THE_TITLES);
}

fn read_list_stamps(queue: usize, zones: &ListTiming, sent: SendRecord, whose: usize) {
    let m = zones.marks();
    let Some(t) = m.told_by_the_card() else {
        return;
    };
    let both = pictures::both(&m.first, t);
    if read_profile_mode().is_some() {
        both.iter().enumerate().for_each(|(picture, t)| t.iter().for_each(|t| profiled(picture.max(whose), queue, &m.marks, t)));
        if let Some(drawn) = m.drawn.as_ref().filter(|_| m.counts) {
            drawn::add(&m.marks, drawn);
        }
    }
    if times() {
        sum(queue, &m.marks, t);
    }
    if sums() {
        for (t, sent) in both.into_iter().zip([sent, SendRecord::default()]).filter_map(|(t, sent)| Some((t?, sent))) {
            let mut end = t[m.closed - 1];
            if m.probed {
                RESOLVE_COSTS[queue].lock().unwrap_or_else(|e| e.into_inner()).add(t[m.closed].saturating_sub(end));
                end = end.max(t[m.closed]);
            }
            RETIRED_SPANS[queue].lock().unwrap_or_else(|e| e.into_inner()).spans.push(RetiredSpan {
                start: t[0],
                end,
                sent,
                last: m.marks[m.marks.len() - 1].name.clone(),
            });
        }
    }
    if !coroq_telemetry::ON || !coroq_telemetry::connected() {
        return;
    }
    let Some(row) = row(queue) else {
        return;
    };
    let same = |a: Option<&str>, b: Option<&str>| a.map(str::as_ptr) == b.map(str::as_ptr);
    let mut i = 0;
    while i < m.marks.len() {
        let scope = m.marks[i].scope;
        let end = (i + 1..m.marks.len()).find(|&j| !same(m.marks[j].scope, scope)).unwrap_or(m.marks.len());
        if let Some(scope) = scope {
            row.begin(scope, t[i] as i64);
        }
        for k in i..end {
            row.begin(&m.marks[k].name, t[k] as i64);
            row.end(t[k + 1] as i64);
        }
        if scope.is_some() {
            row.end(t[end] as i64);
        }
        i = end;
    }
}

#[derive(Default, Clone, Copy)]
struct Sum {
    stretches: u64,
    ticks: u64,
    longest: u64,
    calls: u64,
    waits: u64,
}

static KIND_SUMS: [Mutex<Option<std::collections::HashMap<String, Sum>>>; 2] = [const { Mutex::new(None) }; 2];

fn sum(queue: usize, marks: &[TimingMark], t: &[u64]) {
    let mut sums = KIND_SUMS[queue].lock().unwrap_or_else(|e| e.into_inner());
    let sums = sums.get_or_insert_with(Default::default);
    for (k, mark) in marks.iter().enumerate() {
        let ticks = t[k + 1].saturating_sub(t[k]);
        let s = match sums.get_mut(mark.name.as_ref()) {
            Some(s) => s,
            None => sums.entry(mark.name.as_ref().to_owned()).or_default(),
        };
        s.stretches += 1;
        s.ticks += ticks;
        s.longest = s.longest.max(ticks);
    }
}

type ByPass = std::collections::HashMap<(Option<&'static str>, Option<&'static str>), Sum>;

type Profiled = Mutex<Option<std::collections::HashMap<String, ByPass>>>;

static PROFILED: [[Profiled; 2]; 2] = [const { [const { Mutex::new(None) }; 2] }; 2];

static WORK: [Mutex<stretches::Work>; 2] = [const { Mutex::new(stretches::Work::NONE) }; 2];

fn frequency(queue: usize) -> Option<u64> {
    static FREQUENCIES: [OnceLock<u64>; 2] = [const { OnceLock::new() }; 2];
    let host = crate::host::host()?;
    let hz = *FREQUENCIES[queue].get_or_init(|| host.queue_clock(queue).map_or(0, |(_, hz)| hz));
    (hz != 0).then_some(hz)
}

fn profiled(picture: usize, queue: usize, marks: &[TimingMark], t: &[u64]) {
    if by_barriers()
        && picture == pictures::THE_TITLES
        && let Some(hz) = frequency(queue)
    {
        let stretches = marks.iter().enumerate().map(|(k, mark)| (mark.barriers(), t[k + 1].saturating_sub(t[k])));
        WORK[queue].lock().unwrap_or_else(|e| e.into_inner()).list(stretches, hz);
    }
    if read_profile_mode() == Some(Profile::Pixels)
        && picture == pictures::THE_TITLES
        && let Some(hz) = frequency(queue)
    {
        let runs = marks.iter().enumerate().filter_map(|(k, mark)| {
            let (Some(pass), &Cow::Borrowed(program)) = (mark.pass, &mark.name) else { return None };
            let timed = !DISPATCHES.contains(&pass) && program != pixels::SHORT;
            timed.then(|| (pass, program, mark.calls, t[k + 1].saturating_sub(t[k])))
        });
        pixels::read(runs, hz);
    }
    let mut sums = PROFILED[picture][queue].lock().unwrap_or_else(|e| e.into_inner());
    let sums = sums.get_or_insert_with(Default::default);
    for (k, mark) in marks.iter().enumerate() {
        let ticks = t[k + 1].saturating_sub(t[k]);
        let by_pass = match sums.get_mut(mark.name.as_ref()) {
            Some(s) => s,
            None => sums.entry(mark.name.as_ref().to_owned()).or_default(),
        };
        let s = by_pass.entry((mark.scope, mark.pass)).or_default();
        s.stretches += 1;
        s.ticks += ticks;
        s.longest = s.longest.max(ticks);
        s.calls += u64::from(mark.calls);
        s.waits += u64::from(mark.waits);
    }
}

const PROFILE_PASSES: usize = 30;
const PROFILE_IN_PASS: usize = 3;
const PROFILE_PIPELINES: usize = 40;

fn rows(usual: usize) -> usize {
    static ASKED: OnceLock<Option<usize>> = OnceLock::new();
    ASKED.get_or_init(|| rows_asked(std::env::var("COROQ_GPU_PROFILE_ROWS").ok().as_deref())).unwrap_or(usual)
}

fn rows_asked(value: Option<&str>) -> Option<usize> {
    value?.trim().parse().ok().filter(|&rows| rows > 0)
}

pub(crate) const OTHER_FORM: &str = ", other form";
const QUEUES: [&str; 2] = ["", " (compute queue)"];

fn pass_label(scope: Option<&str>, pass: Option<&str>, name: &str, tag: &str) -> String {
    format!("{} / {}{tag}", scope.unwrap_or("no phase named"), pass.unwrap_or(name))
}

fn pass_names_forgotten() {
    if let Some((by_key, _)) = PASS_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        by_key.clear();
    }
}

pub(crate) fn passes_taken() -> std::collections::HashMap<String, f64> {
    pass_names_forgotten();
    let mut passes = std::collections::HashMap::new();
    for (queue, tag) in QUEUES.into_iter().enumerate() {
        let sums = PROFILED[pictures::THE_TITLES][queue].lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(hz) = frequency(queue) else { continue };
        for (name, by_pass) in sums.into_iter().flatten() {
            for ((scope, pass), s) in by_pass {
                *passes.entry(pass_label(scope, pass, &name, tag)).or_default() += s.ticks as f64 * 1e3 / hz as f64;
            }
        }
    }
    passes
}

fn says_it_marks(mode: Profile) -> &'static str {
    match mode {
        Profile::Passes => "pass: draws not split by pipeline",
        Profile::Pipelines => "pipeline",
        Profile::Pixels => "pixel program, short runs of draws together",
        Profile::Barriers => "stretch between barriers, each named by its first pass",
    }
}

fn by_turns<'a>(
    passes: impl Iterator<Item = &'a str>,
    of: impl Fn(&str) -> Option<(f64, families::Counts)>,
    [with, without]: [f64; 2],
) -> Vec<String> {
    let told = |label: &str, turns: f64| {
        let (ms, families::Counts(counts)) = of(label).unwrap_or_default();
        let share = (with + without) / turns.max(1.0);
        format!("{:.4} ms ({})", ms * share, families::Counts(counts.map(|n| n * share)))
    };
    let other = passes.filter(|label| label.contains(OTHER_FORM));
    let pass = |label: &str| label.replacen(OTHER_FORM, "", 1);
    other.map(|label| format!("{} against {} {}", told(label, with), told(&pass(label), without), pass(label))).collect()
}

fn in_both_forms(made: Option<[u64; 2]>) -> String {
    let Some([draw, compute]) = made else { return String::new() };
    let nothing = if draw + compute == 0 { ": the same programs were timed against themselves" } else { "" };
    format!(", {draw} draw and {compute} compute pipelines made in both forms{nothing}")
}

pub(crate) fn profile_report() {
    let Some(mode) = read_profile_mode() else {
        return;
    };
    let frames = FRAMES_SINCE_PROFILE_REPORT.swap(0, Ordering::Relaxed).max(1) as f64;
    let by_turn = frames_by_turn(frames);
    let full = PROFILE_DROPPED_MARKS.swap(0, Ordering::Relaxed) as f64 / frames;
    let mut qpc = 0i64;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut qpc) };
    pass_names_forgotten();
    let between = passes_report(pictures::THE_TITLES, mode, (frames, by_turn), full, qpc);
    passes_report(pictures::IN_THE_MIDDLE, mode, (frames, by_turn), full, qpc);
    around_the_passes_report(says_it_marks(mode), frames, qpc, between);
}

fn passes_report(picture: usize, mode: Profile, (frames, by_turn): (f64, [f64; 2]), full: f64, qpc: i64) -> [String; 2] {
    use std::collections::HashMap;
    let told = &pictures::TOLD[picture];
    let (told_passes, told_ours, told_pipelines) = (told.passes, told.ours, told.pipelines);
    let (phases, families) = (told.phases, told.families);
    #[derive(Default)]
    struct Total {
        ms: f64,
        counts: families::Counts,
        longest: f64,
        pipelines: HashMap<String, f64>,
    }
    impl Total {
        fn add(&mut self, ms: f64, counts: families::Counts, longest: f64) {
            self.ms += ms;
            self.counts.add(counts);
            self.longest = self.longest.max(longest);
        }
    }
    let mut passes: HashMap<String, Total> = HashMap::new();
    let mut pipelines: HashMap<String, Total> = HashMap::new();
    let mut table = families::Table::default();
    let mut between = [const { String::new() }; 2];
    let mut queues = [0.0f64; 2];
    for (queue, total) in queues.iter_mut().enumerate() {
        let Some(sums) = PROFILED[picture][queue].lock().unwrap_or_else(|e| e.into_inner()).take() else {
            continue;
        };
        let Some(hz) = frequency(queue) else {
            continue;
        };
        let ms = |ticks: u64| ticks as f64 * 1e3 / hz as f64;
        let tag = QUEUES[queue];
        if by_barriers() && picture == pictures::THE_TITLES {
            let barriers = sums.iter().filter(|(name, _)| name.starts_with(BARRIERS)).flat_map(|(_, by_pass)| by_pass.values());
            let (ticks, stretches) = barriers.fold((0, 0), |all, s| (all.0 + s.ticks, all.1 + s.stretches));
            let work = std::mem::replace(&mut *WORK[queue].lock().unwrap_or_else(|e| e.into_inner()), stretches::Work::NONE);
            let all = work.all();
            between[queue] = format!(
                "{:.3} ms in {:.1} runs of barriers{tag}, {:.3} ms in {:.1} stretches of work between them ({})",
                ms(ticks) / frames,
                stretches as f64 / frames,
                ms(all.ticks) / frames,
                all.stretches as f64 / frames,
                work.text(ms, frames),
            );
        }
        for (name, by_pass) in sums {
            let pipeline = format!("{name}{tag}");
            for ((scope, pass), s) in by_pass {
                let (m, longest) = (ms(s.ticks) / frames, ms(s.longest));
                let n = families::Counts([s.stretches, s.calls, s.waits].map(|n| n as f64 / frames));
                *total += m;
                table.add(scope, &name, pass, tag, m, n);
                let by_pipeline = pass != Some(name.as_str());
                if by_pipeline {
                    pipelines.entry(pipeline.clone()).or_default().add(m, n, longest);
                }
                let p = passes.entry(pass_label(scope, pass, &name, tag)).or_default();
                p.add(m, n, longest);
                if by_pipeline {
                    *p.pipelines.entry(pipeline.clone()).or_default() += m;
                }
            }
        }
    }
    if picture != pictures::THE_TITLES && passes.is_empty() {
        return between;
    }
    let of = |label: &str| passes.get(label).map(|pass| (pass.ms, pass.counts));
    let in_turns = by_turns(passes.keys().map(String::as_str), of, by_turn);
    if !in_turns.is_empty() {
        tracing::info!(
            "{} (COROQ_TURNS), {:.0} frames with the switch against {:.0} without{}, to qpc {qpc}, in ms a frame of each \
             (stretches a frame, draws in them, barriers that wait in them) => {}",
            told.turns,
            by_turn[0],
            by_turn[1],
            in_both_forms(HostPipeline::in_two_forms().then(HostPipeline::made_in_two_forms)),
            in_turns.join(" | ")
        );
    }
    let heaviest = |all: HashMap<String, Total>, n: usize| {
        let count = all.len();
        let mut all: Vec<(String, Total)> = all.into_iter().collect();
        all.sort_by(|a, b| b.1.ms.total_cmp(&a.1.ms));
        all.truncate(n);
        (all, count)
    };
    let by_pixels = mode == Profile::Pixels && picture == pictures::THE_TITLES;
    let mode = says_it_marks(mode);
    let (top, count) = heaviest(passes, rows(PROFILE_PASSES));
    let entries: Vec<String> = top
        .into_iter()
        .map(|(label, t)| {
            let mut inside: Vec<(String, f64)> = t.pipelines.into_iter().collect();
            inside.sort_by(|a, b| b.1.total_cmp(&a.1));
            let inside: Vec<String> =
                inside.into_iter().take(rows(PROFILE_IN_PASS)).map(|(name, ms)| format!("{ms:.3} {name}")).collect();
            if inside.is_empty() {
                format!("{:.3} ms ({}) {label}", t.ms, t.counts)
            } else {
                format!("{:.3} ms ({}) {label} < {} >", t.ms, t.counts, inside.join(" ; "))
            }
        })
        .collect();
    tracing::info!(
        "{told_passes} (COROQ_GPU_PROFILE, by {mode}), per frame over {frames:.0} frames to qpc {qpc}: \
         graphics queue {:.2} ms, compute queue {:.2} ms in marked stretches, {full:.1} marks not taken (list full); \
         the heaviest {} of {count} passes (the title's phase / the draws' targets, the dispatches or the layer's \
         work) as ms a frame (stretches a frame, draws, dispatches, copies and clears in them, barriers that wait in them), \
         each with its heaviest pipelines < ms a frame and programs > => {}",
        queues[0],
        queues[1],
        entries.len(),
        entries.join(" | ")
    );
    let runs: Vec<(&str, f64, f64)> = pipelines.iter().map(|(name, t)| (name.as_str(), t.ms, t.counts.0[0])).collect();
    let ours = by_hand_runs(&runs);
    if !ours.is_empty() {
        tracing::info!(
            "{told_ours} (COROQ_GPU_PROFILE, by {mode}), over {frames:.0} frames to qpc {qpc}, in \
             ms for one run, against the title's own where they take turns (COROQ_TURNS=COROQ_BY_HAND:16f): {}",
            ours.join(" | ")
        );
    }
    let (top, count) = heaviest(pipelines, rows(PROFILE_PIPELINES));
    let entries: Vec<String> = top
        .into_iter()
        .map(|(name, t)| format!("{:.3} ms ({}, {:.3}) {name}", t.ms, t.counts, t.longest))
        .collect();
    tracing::info!(
        "{told_pipelines} (COROQ_GPU_PROFILE, by {mode}), per frame over {frames:.0} frames to qpc \
         {qpc}: the heaviest {} of {count} (draws by their pipeline's programs, dispatches by their program, the \
         layer's work by name) as ms a frame (stretches a frame, draws, dispatches, copies and clears in them, barriers that \
         wait in them, the longest stretch in ms) => {}",
        entries.len(),
        entries.join(" | ")
    );
    if by_pixels && let Some(hz) = frequency(crate::submission::queue::host_queues::GRAPHICS) {
        tracing::info!(
            "the card's time by pixel program (COROQ_GPU_PROFILE), per frame over {frames:.0} frames to qpc {qpc}, the time of \
             the runs left out taken from the timed ones: {}",
            pixels::line(hz, frames)
        );
    }
    tracing::info!(
        "{phases} (COROQ_GPU_PROFILE, by {mode}), per frame over {frames:.0} frames to qpc {qpc}: \
         {}; each phase in ms a frame (stretches a frame, draws, dispatches, copies and clears in them, barriers that wait in \
         them), in the same order inside => {}",
        table.kinds(),
        table.phases()
    );
    tracing::info!(
        "{families} (COROQ_GPU_PROFILE, by {mode}), per frame over {frames:.0} frames to qpc {qpc}: the file \
         of a dispatch's program (or its name, when it is made for each material), the targets of the draws, the layer's work by \
         name, as ms a frame (stretches a frame, draws, dispatches, copies and clears in them, barriers that wait in them) => {}",
        table.families()
    );
    between
}

fn around_the_passes_report(mode: &str, frames: f64, qpc: i64, between: [String; 2]) {
    if let Some(made) = drawn::line() {
        tracing::info!(
            "what the draws make (COROQ_GPU_PROFILE_COUNTS), by {mode}, to qpc {qpc}, {made}; vertices: runs of the vertex or mesh \
             programs, left: triangles behind the clipping, kept: samples that pass every test"
        );
    }
    tracing::info!(
        "the ray tracing structures the card builds (COROQ_GPU_PROFILE), per frame over {frames:.0} frames to qpc {qpc}: {}",
        crate::raytracing::structures::built::line(frames)
    );
    tracing::info!(
        "the textures the card writes that nothing reads (COROQ_GPU_PROFILE), over {frames:.0} frames to qpc {qpc}, each with \
         how often a frame a list turns to writing it, and in which pass: {}",
        unread::line(frames)
    );
    if by_barriers() {
        tracing::info!(
            "the card between two passes (COROQ_GPU_PROFILE, by {mode}), per frame over {frames:.0} frames to qpc {qpc}: from \
             the end of the work before a barrier to the start of the work behind it => {}",
            between.iter().filter(|text| !text.is_empty()).cloned().collect::<Vec<_>>().join("; ")
        );
    }
    if !times() {
        let hz = [0, 1].map(frequency);
        let retired = [0, 1].map(|queue| measure_idle_gaps(queue, hz[queue].map_or(0, |hz| hz * SENT_LATE_MS / 1000)));
        let mut stood = Vec::new();
        for (queue, tag) in ["graphics queue", "compute queue"].into_iter().enumerate() {
            let Some(hz) = hz[queue].filter(|_| retired[queue].0.all.stretches > 0) else { continue };
            let part = |s: Sum| format!("{:.3} ms in {:.1}", s.ticks as f64 * 1e3 / hz as f64 / frames, s.stretches as f64 / frames);
            let gaps = &retired[queue].0;
            tracing::info!(
                "the card's {tag} between lists (COROQ_GPU_PROFILE), per frame over {frames:.0} frames to qpc {qpc}: {} gaps; \
                 lists of one submission {}, a submission not yet sent {}, a submission sent and not begun {}, not known {}",
                part(gaps.all),
                part(gaps.inside),
                part(gaps.unsent),
                part(gaps.sent),
                part(gaps.unknown),
            );
            stood.extend(gaps.stood(QUEUES[queue], hz, frames));
        }
        log_stood("COROQ_GPU_PROFILE", &stood, frames);
        log_queues("COROQ_GPU_PROFILE", retired.map(|(_, work)| work), frames);
    }
}

fn log_queues(asked: &str, work: [Vec<spans::Span>; 2], frames: f64) {
    let [graphics, compute] = work;
    if compute.is_empty() {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let [Some(to), Some(from)] = [0, 1].map(|queue| host.queue_calibration(queue)) else { return };
    let mut processor = 0;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut processor) };
    let ahead = |tick: u64| from.onto(&to, tick, processor as u64);
    let graphics = spans::union(graphics);
    let compute = spans::union(compute.into_iter().map(|(start, end)| (ahead(start), ahead(end))).collect());
    let ms = |ticks: u64| ticks as f64 * 1e3 / to.hz.max(1) as f64 / frames;
    tracing::info!(
        "the card's two queues ({asked}), per frame over {frames:.0} frames: the graphics queue's lists ran {:.3} ms, the \
         compute queue's {:.3} ms, both at once {:.3} ms",
        ms(spans::length(&graphics)),
        ms(spans::length(&compute)),
        ms(spans::common(&graphics, &compute)),
    );
}

const BETWEEN: &str = "between lists";

struct RetiredSpan {
    start: u64,
    end: u64,
    sent: SendRecord,
    last: Cow<'static, str>,
}

struct QueueSpans {
    spans: Vec<RetiredSpan>,
    reach: u64,
    last: Cow<'static, str>,
    submission: u64,
}

static RETIRED_SPANS: [Mutex<QueueSpans>; 2] =
    [const { Mutex::new(QueueSpans { spans: Vec::new(), reach: 0, last: Cow::Borrowed(""), submission: 0 }) }; 2];

#[derive(Default)]
struct IdleGaps {
    all: Sum,
    inside: Sum,
    unsent: Sum,
    sent: Sum,
    sent_behind: [Sum; 8],
    sent_late: [Sum; 8],
    sent_lead: [Sum; 8],
    unknown: Sum,
    after: std::collections::HashMap<String, Sum>,
}

impl Sum {
    fn add(&mut self, ticks: u64) {
        if ticks > 0 {
            self.stretches += 1;
            self.ticks += ticks;
            self.longest = self.longest.max(ticks);
        }
    }
}

const SENT_LATE_MS: u64 = 1;

impl IdleGaps {
    fn stood(&self, tag: &str, hz: u64, frames: f64) -> Vec<String> {
        let ms = |ticks: u64| ticks as f64 * 1e3 / hz as f64;
        let mut stood = Vec::new();
        for (behind, s) in self.sent_behind.iter().enumerate().filter(|(_, s)| s.stretches > 0) {
            let (late, lead) = (&self.sent_late[behind], &self.sent_lead[behind]);
            stood.push(format!(
                "{}{tag} {:.3} ms in {:.1} stretches, of them {:.3} ms in {:.1} before a submission sent under {SENT_LATE_MS} \
                 ms before the list ahead of it ended or after; {:.1} were sent before that, by {:.2} ms on average and {:.2} \
                 at most",
                describe_waits(behind as u8),
                ms(s.ticks) / frames,
                s.stretches as f64 / frames,
                ms(late.ticks) / frames,
                late.stretches as f64 / frames,
                lead.stretches as f64 / frames,
                ms(lead.ticks) / lead.stretches.max(1) as f64,
                ms(lead.longest),
            ));
        }
        stood
    }
}

fn measure_idle_gaps(queue: usize, late: u64) -> (IdleGaps, Vec<spans::Span>) {
    let mut spans = RETIRED_SPANS[queue].lock().unwrap_or_else(|e| e.into_inner());
    let mut sorted_spans = std::mem::take(&mut spans.spans);
    sorted_spans.sort_unstable_by_key(|s| s.start);
    let work = sorted_spans.iter().map(|s| (s.start, s.end)).collect();
    let mut gaps = IdleGaps::default();
    for s in sorted_spans {
        if spans.reach != 0 && s.start > spans.reach {
            let gap = s.start - spans.reach;
            gaps.all.add(gap);
            let had = if s.sent.submission != 0 && s.sent.submission == spans.submission {
                gaps.inside.add(gap);
                gap
            } else if s.sent.clock == 0 {
                gaps.unknown.add(gap);
                0
            } else {
                let cut = s.sent.clock.clamp(spans.reach, s.start);
                gaps.unsent.add(cut - spans.reach);
                gaps.sent.add(s.start - cut);
                let behind = usize::from(s.sent.behind & 7);
                gaps.sent_behind[behind].add(s.start - cut);
                let lead = spans.reach.saturating_sub(s.sent.clock);
                gaps.sent_lead[behind].add(lead);
                if lead < late {
                    gaps.sent_late[behind].add(s.start - cut);
                }
                s.start - cut
            };
            if had > 0 {
                match gaps.after.get_mut(spans.last.as_ref()) {
                    Some(sum) => sum.add(had),
                    None => gaps.after.entry(spans.last.as_ref().to_owned()).or_default().add(had),
                }
            }
        }
        if s.end >= spans.reach {
            (spans.reach, spans.last, spans.submission) = (s.end, s.last, s.sent.submission);
        }
    }
    (gaps, work)
}

pub(crate) fn log_kind_sums() {
    if !times() {
        return;
    }
    let frames = FRAMES_SINCE_REPORT.swap(0, Ordering::Relaxed).max(1) as f64;
    let mut all: Vec<(f64, f64, f64, String)> = Vec::new();
    let mut queues = [(0.0, 0); 2];
    let mut last_stage: std::collections::HashMap<String, f64> = Default::default();
    let mut stood: Vec<String> = Vec::new();
    let mut ran = [const { Vec::new() }; 2];
    for queue in 0..2 {
        let hz = frequency(queue);
        let (gaps, work) = measure_idle_gaps(queue, hz.map_or(0, |hz| hz * SENT_LATE_MS / 1000));
        ran[queue] = work;
        let Some(sums) = KIND_SUMS[queue].lock().unwrap_or_else(|e| e.into_inner()).take() else {
            continue;
        };
        let Some(hz) = hz else {
            continue;
        };
        let ms = |ticks: u64| ticks as f64 * 1e3 / hz as f64;
        queues[queue] = (sums.values().map(|s| ms(s.ticks)).sum::<f64>() / frames, sums.len());
        let tag = QUEUES[queue];
        for (name, s) in &sums {
            if let Some(programs) = name.strip_prefix(DRAWS) {
                let last = programs.rsplit(" + ").next().unwrap_or(programs);
                *last_stage.entry(last.to_owned()).or_default() += ms(s.ticks) / frames;
            }
        }
        all.extend(
            sums.into_iter()
                .map(|(name, s)| (ms(s.ticks) / frames, s.stretches as f64 / frames, ms(s.longest), format!("{name}{tag}"))),
        );
        let mut gap = |s: Sum, name: String| {
            if s.stretches > 0 {
                all.push((ms(s.ticks) / frames, s.stretches as f64 / frames, ms(s.longest), name));
            }
        };
        gap(gaps.all, format!("{BETWEEN}{tag}"));
        gap(gaps.inside, format!("{BETWEEN}: lists of one submission{tag}"));
        gap(gaps.unsent, format!("{BETWEEN}: a submission not yet sent{tag}"));
        gap(gaps.sent, format!("{BETWEEN}: a submission sent and not begun{tag}"));
        stood.extend(gaps.stood(tag, hz, frames));
        for (behind, s) in gaps.sent_behind.into_iter().enumerate() {
            gap(s, format!("{BETWEEN}: a submission sent and not begun, {}{tag}", describe_waits(behind as u8)));
        }
        gap(gaps.unknown, format!("{BETWEEN}: when a submission was sent not read{tag}"));
        let mut read = std::mem::take(&mut *RESOLVE_COSTS[queue].lock().unwrap_or_else(|e| e.into_inner()));
        (read.ticks, read.stretches) = (read.ticks * PROBE_EVERY, read.stretches * PROBE_EVERY);
        gap(read, format!("{BETWEEN}: the lists' read-backs of their timestamps, by one in {PROBE_EVERY} measured{tag}"));
        if queue == crate::submission::queue::host_queues::GRAPHICS {
            let mut after: Vec<(String, Sum)> = gaps.after.into_iter().collect();
            after.sort_by_key(|(_, s)| std::cmp::Reverse(s.ticks));
            for (name, s) in after.into_iter().take(3) {
                gap(s, format!("{BETWEEN}: a list the queue had and not begun, after {name}"));
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let heaviest: Vec<String> =
        all.iter().take(40).map(|(ms, n, longest, name)| format!("{name} {ms:.3} ({n:.1}, {longest:.3})")).collect();
    let mut last_stage: Vec<(String, f64)> = last_stage.into_iter().collect();
    last_stage.sort_by(|a, b| b.1.total_cmp(&a.1));
    let draws: Vec<String> = last_stage.iter().take(30).map(|(name, ms)| format!("{name} {ms:.3}")).collect();
    tracing::info!(
        "the card's time by what ran (COROQ_CARD_TIMES), per frame over {frames:.0} frames: graphics queue {:.2} ms in {} kinds, compute \
         queue {:.2} ms in {} kinds, {:.1} marks not taken (list full); the heaviest as ms a frame (stretches a \
         frame, the longest stretch in ms): {}; the draws of all pipelines by their last stage's program (the pixel \
         program where there is one), the heaviest thirty of {} as ms a frame: {}",
        queues[0].0,
        queues[0].1,
        queues[1].0,
        queues[1].1,
        DROPPED_MARKS.swap(0, Ordering::Relaxed) as f64 / frames,
        heaviest.join("; "),
        last_stage.len(),
        draws.join("; ")
    );
    let overlay: Vec<String> = all
        .iter()
        .filter(|(_, _, _, name)| name.starts_with("layer: the overlay") || name.starts_with("layer: the present's copy"))
        .map(|(ms, n, longest, name)| format!("{name} {ms:.3} ({n:.1}, {longest:.3})"))
        .collect();
    if !overlay.is_empty() {
        tracing::info!(
            "the card's time of the present's copy and of the overlay over it (COROQ_CARD_TIMES), per frame over {frames:.0} \
             frames, as ms a frame (stretches a frame, the longest stretch in ms): {}",
            overlay.join("; ")
        );
    }
    log_queues("COROQ_CARD_TIMES", ran, frames);
    crate::diag::frame_waits::log_frame_waits(frames);
    crate::submission::tablefill::report(frames);
    crate::submission::descriptor::stage::ways::report(frames);
    log_stood("COROQ_CARD_TIMES", &stood, frames);
}

fn log_stood(asked: &str, stood: &[String], frames: f64) {
    if !stood.is_empty() {
        tracing::info!(
            "the time submissions stood sent and not begun ({asked}), per frame over {frames:.0} frames, by the waits put on \
             their queue ahead of them: {}",
            stood.join("; ")
        );
    }
}

const DRAWS: &str = "draws: ";
const BY_HAND: &str = ", by hand";
const TOGETHER: &str = ", together";

fn by_hand_runs(all: &[(&str, f64, f64)]) -> Vec<String> {
    let mut said: Vec<String> = all
        .iter()
        .filter_map(|&(name, ms, runs)| {
            let way = [BY_HAND, TOGETHER].into_iter().find(|&way| name.contains(way))?;
            let title = name.replacen(way, "", 1);
            let ours = format!("{title}: ours {:.4} ms ({runs:.2} runs a frame)", ms / runs);
            Some(match all.iter().find(|(other, ..)| *other == title) {
                Some(&(_, ms, runs)) => format!("{ours}, the title's {:.4} ({runs:.2})", ms / runs),
                None => ours,
            })
        })
        .collect();
    said.sort();
    said
}

pub(crate) fn pipeline(p: &crate::pipeline::host::HostPipeline) -> Cow<'static, str> {
    Cow::Borrowed(p.card_name.get_or_init(|| {
        let programs: Vec<Cow<'static, str>> = p.stages.iter().map(|s| name_program(s.shader.stage, &s.shader.hash)).collect();
        let text = match (p.compute, programs.is_empty()) {
            (true, true) => "dispatches".to_owned(),
            (true, false) => programs.join(" + "),
            (false, true) => "draws".to_owned(),
            (false, false) => format!("{DRAWS}{}", programs.join(" + ")),
        };
        let text = if p.is_by_hand() { format!("{text}{BY_HAND}") } else { text };
        Box::leak(text.into_boxed_str())
    }))
}

pub(crate) fn pipeline_together(p: &crate::pipeline::host::HostPipeline) -> Cow<'static, str> {
    Cow::Owned(format!("{}{TOGETHER}", pipeline(p)))
}

pub(crate) fn name_program(stage: &str, hash: &str) -> Cow<'static, str> {
    static PROGRAM_NAMES: OnceLock<std::collections::HashMap<String, String>> = OnceLock::new();
    let names = PROGRAM_NAMES.get_or_init(|| {
        let text = std::env::var_os("COROQ_SHADER_NAMES").and_then(|path| std::fs::read_to_string(path).ok());
        text.iter()
            .flat_map(|t| t.lines())
            .filter_map(|line| {
                let mut columns = line.split('\t');
                let (hash, name) = (columns.next()?, columns.next()?);
                (!name.is_empty()).then(|| (hash.to_owned(), name.to_owned()))
            })
            .collect()
    });
    match names.get(hash) {
        Some(name) if sums() || named::on() => Cow::Owned(format!("{name} [{stage} {hash}]")),
        Some(name) => Cow::Owned(name.clone()),
        None => Cow::Owned(format!("{stage} {hash}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_drawn_by_turns_is_told_by_the_frames_of_each_turn() {
        assert!([DISPATCHES, LISTS].iter().all(|[one, other]| *other == (*one).to_owned() + OTHER_FORM));
        let counts = |draws| families::Counts([1.0, draws, 0.0]);
        let seen = [("city / trees, other form", (0.25, counts(2.0))), ("city / trees", (0.9, counts(6.0)))];
        let seen = std::collections::HashMap::from([seen[0], seen[1], ("city / light", (4.0, counts(0.0)))]);
        let said = by_turns(seen.keys().copied(), |label| seen.get(label).copied(), [10.0, 30.0]);
        assert_eq!(said, ["1.0000 ms (4.0, 8.0, 0.0) against 1.2000 ms (1.3, 8.0, 0.0) city / trees"]);
        assert_eq!(in_both_forms(Some([3, 1])), ", 3 draw and 1 compute pipelines made in both forms");
        assert!(in_both_forms(Some([0; 2])).ends_with("in both forms: the same programs were timed against themselves"));
        assert_eq!(in_both_forms(None), "");
    }

    #[test]
    fn frames_shown_later_in_one_form_than_in_the_other_are_as_many_in_each_turn() {
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        if !is_the_child() {
            let name = "frames_shown_later_in_one_form_than_in_the_other_are_as_many_in_each_turn";
            let turns = [("COROQ_GPU_PROFILE", "pass"), ("COROQ_TURNS", "COROQ_ONE:8f")];
            return in_a_process_with(module_path!(), name, false, &turns);
        }
        crate::diag::turns::of_a_replay(0);
        let mut shown = 0;
        for frame in 0..160 {
            let later = if crate::diag::turns::other_form() { 1 } else { 3 };
            while shown + later <= frame {
                count_timed_frame();
                shown += 1;
            }
            crate::diag::turns::next_frame();
        }
        assert_eq!(frames_by_turn(f64::from(shown)), [80.0; 2]);
        assert_eq!(frames_by_turn(5.0), [5.0, 0.0], "a replay writes no frame, and shows them all in one form");
    }

    #[test]
    fn a_submission_that_stood_is_told_by_the_wait_ahead_of_it() {
        let mut gaps = IdleGaps::default();
        let copy = usize::from(WAIT_ON_COPY_QUEUE);
        [3_000, 1_000].into_iter().for_each(|ticks| gaps.sent_behind[copy].add(ticks));
        gaps.sent_late[copy].add(1_000);
        gaps.sent_lead[copy].add(500);
        assert_eq!(
            gaps.stood(" (compute queue)", 1_000_000, 2.0),
            ["behind a wait for the copy queue (compute queue) 2.000 ms in 1.0 stretches, of them 0.500 ms in 0.5 before a \
              submission sent under 1 ms before the list ahead of it ended or after; 0.5 were sent before that, by 0.50 ms on \
              average and 0.50 at most"]
        );
        assert!(IdleGaps::default().stood("", 1_000_000, 2.0).is_empty());
    }

    #[test]
    fn a_table_has_as_many_rows_as_asked_or_as_usual() {
        assert_eq!([None, Some(""), Some("0"), Some("-1"), Some("all")].map(rows_asked), [None; 5]);
        assert_eq!([Some("900"), Some(" 1 ")].map(rows_asked), [Some(900), Some(1)]);
    }

    #[test]
    fn our_programs_are_told_beside_the_titles() {
        let all = [
            ("gather [compute 1]", 0.122, 0.5),
            ("blur [compute 2]", 0.3, 1.0),
            ("gather [compute 1], by hand", 0.075, 0.5),
            ("windows [compute 3], together", 0.02, 0.5),
            ("windows [compute 3]", 0.06, 0.5),
        ];
        assert_eq!(
            by_hand_runs(&all),
            [
                "gather [compute 1]: ours 0.1500 ms (0.50 runs a frame), the title's 0.2440 (0.50)",
                "windows [compute 3]: ours 0.0400 ms (0.50 runs a frame), the title's 0.1200 (0.50)",
            ]
        );
        assert!(by_hand_runs(&all[..2]).is_empty());
    }
}
