// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::time::{Duration, Instant};

use crate::device::object::{self, DESCRIPTOR_HEAP, E_INVALIDARG, HRESULT, Iid, Object, Table, This, guid};
use crate::memory::fed_heap::frame_pages::{self, Way};
use crate::textures::resource::{Memory, PAGEABLE_IIDS};

mod dynamic_slots;
mod kept_views;
pub(crate) mod passes;
pub(crate) use passes::mirror_batch;
mod slot_waits;
pub(crate) use dynamic_slots::on_demand::line as dynamic_slots_line;
#[cfg(test)]
pub(crate) use dynamic_slots::on_demand::{
    counted_for_test as dynamic_slots_counted, wait_for_test as dynamic_slots_wait_for_test,
};
pub(crate) use slot_waits::LetGo;
pub(crate) mod host;
pub(crate) mod hygiene;
pub(crate) mod mesh_slot;
pub(crate) mod recorded;
pub(crate) mod stage;
pub(crate) mod written_ahead;

pub fn translate_as_host(null_slot: u32) {
    crate::pipeline::translator::set_view_heap_limit(null_slot);
    crate::pipeline::translator::set_view_title_limit(host::title_end(null_slot.saturating_add(1)));
}

const HEAP_IIDS: [Iid; 4] = [
    guid(
        0x8efb471d,
        0x616c,
        0x4f49,
        [0x90, 0xf7, 0x12, 0x7b, 0xb7, 0x63, 0xfa, 0x51],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct HeapDesc {
    kind: u32,
    count: u32,
    flags: u32,
    nodes: u32,
}

impl HeapDesc {
    fn shader_visible(&self) -> bool {
        self.flags & SHADER_VISIBLE != 0 && matches!(self.kind, VIEWS_KIND | SAMPLERS)
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Placement {
    address: u64,
    size: u64,
}

#[repr(C)]
pub(crate) struct Heap {
    object: Object,
    desc: HeapDesc,
    pub(crate) start: u64,
    memory: Option<Memory>,
    host: std::sync::OnceLock<host::HostHeap>,
    pending: std::sync::Mutex<PendingWrites>,
}

const HEAP_RETRY_AFTER: Duration = Duration::from_secs(1);

fn heap_retry() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_DESCRIPTOR_HEAP_RETRY").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "host descriptor heaps: {} (COROQ_DESCRIPTOR_HEAP_RETRY)",
            if on {
                "one that could not be made is tried again a second later, with the writes it missed"
            } else {
                "one that could not be made stays missing and the draws that bind it are dropped"
            }
        );
        on
    })
}

#[derive(Default)]
struct PendingWrites {
    slots: Vec<u32>,
    retry: Option<Box<HeapRetry>>,
}

struct HeapRetry {
    seen: crate::host::FastSet<u32>,
    next: Option<Instant>,
}

impl PendingWrites {
    fn failed(&mut self, now: Instant, again: bool) {
        if !again {
            self.slots = Vec::new();
            self.retry = Some(Box::new(HeapRetry { seen: Default::default(), next: None }));
        } else if let Some(retry) = &mut self.retry {
            retry.next = Some(now + HEAP_RETRY_AFTER);
        } else {
            let mut seen = crate::host::FastSet::default();
            self.slots.retain(|&i| seen.insert(i));
            self.retry = Some(Box::new(HeapRetry { seen, next: Some(now) }));
        }
    }

    fn waits(&self, now: Instant) -> bool {
        self.retry.as_ref().is_some_and(|retry| retry.next.is_none_or(|next| now < next))
    }

    fn queue(&mut self, index: u32) {
        match &mut self.retry {
            None => self.slots.push(index),
            Some(retry) if retry.next.is_none() => {}
            Some(retry) => {
                if retry.seen.insert(index) {
                    self.slots.push(index);
                }
            }
        }
    }
}

pub(crate) fn heap<'a>(this: This) -> &'a Heap {
    unsafe { &*this.cast::<Heap>() }
}

impl Heap {
    pub(crate) fn samplers(&self) -> bool {
        self.desc.kind == SAMPLERS
    }

    pub(crate) fn host(&self) -> Option<&host::HostHeap> {
        if let Some(h) = self.host.get() {
            return Some(h);
        }
        self.host_with(Instant::now, heap_retry(), host::HostHeap::new)
    }

    fn host_after_replay(&self) -> Option<&host::HostHeap> {
        if let Some(h) = self.host.get() {
            return Some(h);
        }
        let _pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        self.host.get()
    }

    fn host_with(
        &self,
        now: impl Fn() -> Instant,
        again: bool,
        make: impl FnOnce(bool, u32) -> Option<host::HostHeap>,
    ) -> Option<&host::HostHeap> {
        if let Some(h) = self.host.get() {
            return Some(h);
        }
        if !self.desc.shader_visible() {
            return None;
        }
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(h) = self.host.get() {
            return Some(h);
        }
        let step = u64::from(increment(self.desc.kind)?);
        if pending.waits(now()) {
            return None;
        }
        let Some(h) = make(self.samplers(), self.desc.count) else {
            pending.failed(now(), again);
            return None;
        };
        for i in std::mem::take(&mut *pending).slots {
            h.mirror(i, self.start + u64::from(i) * step, false);
        }
        Some(self.host.get_or_init(|| h))
    }

    pub(crate) fn handle(&self, index: u32) -> Option<u64> {
        let step = u64::from(increment(self.desc.kind)?);
        (index < self.desc.count).then(|| self.start + u64::from(index) * step)
    }

    #[inline]
    pub(crate) fn index(&self, handle: u64) -> Option<u32> {
        let shift = increment_shift(self.desc.kind)?;
        let at = handle.checked_sub(self.start)?;
        let index = at >> shift;
        (index < u64::from(self.desc.count)).then_some(index as u32)
    }

    pub(crate) fn end(&self) -> u64 {
        increment(self.desc.kind).map_or(self.start, |step| self.start + u64::from(step) * u64::from(self.desc.count))
    }
}

const VIEWS_KIND: u32 = 0;
const SAMPLERS: u32 = 1;
const SHADER_VISIBLE: u32 = 1;

#[cfg(test)]
pub(crate) fn test_view_heap() -> Box<Heap> {
    Box::new(Heap {
        object: Object::new(&FUNCTIONS),
        desc: HeapDesc { kind: VIEWS_KIND, count: 32, flags: SHADER_VISIBLE, nodes: 0 },
        start: 0,
        memory: None,
        host: Default::default(),
        pending: Default::default(),
    })
}

fn descriptor_reclaim() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_DESCRIPTOR_RECLAIM").is_none_or(|v| v != "0");
        tracing::info!(on, "descriptor heap snapshots and staging reclamation (COROQ_DESCRIPTOR_RECLAIM)");
        on
    })
}

static SHADER_HEAPS: ShaderHeaps = ShaderHeaps {
    ranges: std::sync::RwLock::new(Vec::new()),
    generation: std::sync::atomic::AtomicU64::new(0),
};

type HeapRanges = Vec<(u64, u64, usize)>;

#[derive(Default)]
struct ShaderHeaps {
    ranges: std::sync::RwLock<HeapRanges>,
    generation: std::sync::atomic::AtomicU64,
}

#[derive(Default)]
struct HeapSnapshot {
    ranges: HeapRanges,
    generation: u64,
}

impl ShaderHeaps {
    fn read(&self) -> std::sync::RwLockReadGuard<'_, HeapRanges> {
        self.ranges.read().unwrap_or_else(|e| e.into_inner())
    }

    fn change(&self, f: impl FnOnce(&mut HeapRanges)) {
        use std::sync::atomic::Ordering;
        let mut ranges = self.ranges.write().unwrap_or_else(|e| e.into_inner());
        f(&mut ranges);
        let next = self.generation.load(Ordering::Relaxed).saturating_add(1);
        self.generation.store(next, Ordering::Release);
    }

    fn find(&self, handle: u64, snapshot: &mut HeapSnapshot) -> Option<usize> {
        use std::sync::atomic::Ordering;
        let generation = self.generation.load(Ordering::Acquire);
        if snapshot.generation != generation || generation == u64::MAX {
            self.refresh(snapshot);
        }
        containing_heap(&snapshot.ranges, handle)
    }

    #[cold]
    fn refresh(&self, snapshot: &mut HeapSnapshot) {
        drop(self.kept(snapshot));
    }

    fn kept(&self, snapshot: &mut HeapSnapshot) -> std::sync::RwLockReadGuard<'_, HeapRanges> {
        let ranges = self.read();
        let generation = self.generation.load(std::sync::atomic::Ordering::Relaxed);
        if snapshot.generation != generation || generation == u64::MAX {
            snapshot.ranges.clone_from(&ranges);
            snapshot.generation = generation;
        }
        ranges
    }
}

fn containing_heap(ranges: &[(u64, u64, usize)], handle: u64) -> Option<usize> {
    let &(_, _, at) = ranges
        .iter()
        .find(|&&(start, end, _)| (start..end).contains(&handle))?;
    Some(at)
}

static SHADER_HEAPS_READ: std::sync::atomic::AtomicPtr<Vec<(u64, u64, usize)>> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

fn shader_heaps_change(f: impl FnOnce(&mut Vec<(u64, u64, usize)>)) {
    if descriptor_reclaim() {
        return SHADER_HEAPS.change(f);
    }
    let mut heaps = SHADER_HEAPS.ranges.write().unwrap_or_else(|e| e.into_inner());
    f(&mut heaps);
    let read = Box::leak(Box::new(heaps.clone()));
    let bytes = (size_of::<Vec<(u64, u64, usize)>>() + read.capacity() * size_of::<(u64, u64, usize)>()) as u64;
    HEAP_LISTS_KEPT[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    HEAP_LISTS_KEPT[1].fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
    SHADER_HEAPS_READ.store(read, std::sync::atomic::Ordering::Release);
}

static HEAP_LISTS_KEPT: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

static HEAP_CACHES_PURGED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn host_heap_gone(key: usize) {
    let purged = u64::from(crate::memory::by_address::heap_gone(key)) + u64::from(crate::submission::draw::heap_gone(key));
    HEAP_CACHES_PURGED.fetch_add(purged, std::sync::atomic::Ordering::Relaxed);
}

thread_local! {
    static HEAPS_HERE: std::cell::RefCell<HeapSnapshot> = const {
        std::cell::RefCell::new(HeapSnapshot { ranges: Vec::new(), generation: 0 })
    };
}

fn heaps_kept() -> Option<std::sync::RwLockReadGuard<'static, HeapRanges>> {
    HEAPS_HERE.try_with(|here| SHADER_HEAPS.kept(&mut here.borrow_mut())).ok()
}

#[cfg(test)]
pub(crate) fn a_heap_may_go_for_test() -> bool {
    SHADER_HEAPS.ranges.try_write().is_ok()
}

fn shader_slot<'a>(handle: u64) -> Option<(&'a Heap, u32)> {
    let at = if descriptor_reclaim() {
        HEAPS_HERE
            .try_with(|here| SHADER_HEAPS.find(handle, &mut here.borrow_mut()))
            .unwrap_or_else(|_| {
                containing_heap(&SHADER_HEAPS.read(), handle)
            })?
    } else {
        let heaps = unsafe { SHADER_HEAPS_READ.load(std::sync::atomic::Ordering::Acquire).as_ref() }?;
        containing_heap(heaps, handle)?
    };
    let heap = unsafe { &*(at as *const Heap) };
    Some((heap, heap.index(handle)?))
}

fn mirror(handle: u64, by: host::By) {
    mirror_in(handle, by, None);
}

fn mirror_in(handle: u64, by: host::By, batch: Option<&mut host::RemakeBatch>) {
    let Some((heap, index)) = shader_slot(handle) else {
        return;
    };
    with_host_slot(heap, index, |host| {
        host.mirror_in(index, handle, by, batch);
    });
}

fn with_host_slot(heap: &Heap, index: u32, f: impl FnOnce(&host::HostHeap)) {
    if let Some(host) = heap.host.get() {
        f(host);
        return;
    }
    let mut pending = heap.pending.lock().unwrap_or_else(|e| e.into_inner());
    match heap.host.get() {
        None => pending.queue(index),
        Some(host) => {
            drop(pending);
            f(host);
        }
    }
}

pub(crate) fn mirror_now(handle: u64) {
    mirror(handle, host::By::Drain);
}

pub(crate) fn remake_batch(handles: &[u64], by: host::By) {
    let mut batch = host::RemakeBatch::new(handles.len());
    for &handle in handles {
        let Some((heap, index)) = shader_slot(handle) else {
            continue;
        };
        if let Some(host) = heap.host.get() {
            host.remake(index, handle, by, Some(&mut batch));
        }
    }
}

pub fn view_slot_freeing(handle: u64) {
    crate::tape::note(crate::tape::Hook::SlotFreed, &[handle, 0], &[]);
    crate::textures::events::slot_freed(handle);
}

pub fn view_slot_freed(handle: u64) {
    crate::tape::note(crate::tape::Hook::SlotFreed, &[handle, 1], &[]);
    if let Some((heap, index)) = shader_slot(handle)
        && let Some(host) = heap.host_after_replay()
    {
        host.buffer_slot_freed(index);
    }
}

pub(crate) fn view_slot_returning(handle: u64) {
    if let Some((heap, index)) = shader_slot(handle)
        && let Some(host) = heap.host_after_replay()
        && (host.returned(index) || host.keeps(index))
    {
        host.mirror_in(index, handle, host::By::Drain, None);
    }
}

pub(crate) fn let_go_of(copies: &crate::host::FastMap<usize, LetGo>) -> Vec<usize> {
    let mut found = Vec::new();
    let open_lists = std::sync::Arc::new(());
    each_view_heap(|host| host.let_go_of(copies, &open_lists, &mut found));
    if !found.is_empty() {
        crate::host::retire(open_lists);
    }
    found
}

pub(crate) fn let_go_now(copies: &crate::host::FastMap<usize, LetGo>) -> usize {
    each_view_heap(host::HostHeap::unmake_ended);
    let slots = let_go_of(copies).len();
    if slots != 0 {
        each_view_heap(host::HostHeap::unmake_ended);
    }
    slots
}

pub(crate) fn clear_ended() {
    if slot_waits::an_ended_view_waits_once() {
        each_view_heap(host::HostHeap::unmake_ended);
    }
}

fn each_view_heap(mut look: impl FnMut(&host::HostHeap)) {
    for &(_, _, at) in SHADER_HEAPS.read().iter() {
        let heap = unsafe { &*(at as *const Heap) };
        if !heap.samplers()
            && let Some(host) = heap.host.get()
        {
            look(host);
        }
    }
}

pub(crate) fn remake(handle: u64, by: host::By) {
    let Some((heap, index)) = shader_slot(handle) else {
        return;
    };
    if let Some(host) = heap.host.get() {
        host.remake(index, handle, by, None);
    }
}

pub(crate) fn remake_samplers() -> u32 {
    crate::host::once_the_card_rests(remake_every_sampler)
}

fn remake_every_sampler() -> u32 {
    let heaps = SHADER_HEAPS.read();
    let Some(step) = increment(SAMPLERS) else {
        return 0;
    };
    let mut remade = 0;
    for &(start, _, at) in heaps.iter() {
        let heap = unsafe { &*(at as *const Heap) };
        if !heap.samplers() {
            continue;
        }
        let Some(host) = heap.host.get() else {
            continue;
        };
        for index in 0..heap.desc.count {
            let handle = start + u64::from(index) * u64::from(step);
            if matches!(
                view(handle),
                Some(View::Sampler(_) | View::ConsoleSampler(_))
            ) {
                host.remake(index, handle, host::By::Drain, None);
                remade += 1;
            }
        }
    }
    remade
}

pub(crate) fn structure_view_at(handle: u64) -> Option<u64> {
    shader_slot(handle)?;
    view(handle).as_ref().and_then(structure_address)
}

pub(crate) fn structure_address(view: &View) -> Option<u64> {
    match view {
        View::Shader(_, Some(d)) if d[1] == 11 => Some(u64::from(d[4]) | u64::from(d[5]) << 32),
        _ => None,
    }
}

pub(crate) fn unmake_shown(handle: u64, texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource) -> bool {
    let Some((heap, index)) = shader_slot(handle) else {
        return false;
    };
    match heap.host.get() {
        Some(host) => host.unmake_shown(index, handle, texture),
        None => false,
    }
}

#[cfg(test)]
pub(crate) fn asked_by_a_draw_for_test(handle: u64) {
    mirror(handle, host::By::Draw);
}

#[cfg(test)]
pub(crate) fn slot_held_for_test<T>(handle: u64, during: impl FnOnce() -> T) -> T {
    let (heap, index) = shader_slot(handle).expect("a slot of the title's");
    heap.host.get().expect("its heap on the card's side").slot_held_for_test(index, during)
}

#[cfg(test)]
pub(crate) fn bytes_for_test(handle: u64) -> Vec<u8> {
    let (heap, index) = shader_slot(handle).expect("a slot of a heap of views");
    heap.host.get().expect("its heap on the card's side").bytes_for_test(index)
}

#[cfg(test)]
pub(crate) fn shows_for_test(handle: u64, texture: usize) -> bool {
    shader_slot(handle).and_then(|(heap, index)| heap.host.get()?.slot_shows_now(index, texture)).unwrap_or(false)
}

#[derive(Clone, Copy)]
pub(crate) struct DynamicRun {
    heap: usize,
    serial: u64,
    first: u32,
    n: u32,
}

impl DynamicRun {
    pub(crate) fn new(heap: usize, host: &host::HostHeap, first: u32, n: u32) -> Self {
        Self {
            heap,
            serial: host.serial(),
            first,
            n,
        }
    }

    pub(crate) fn slots(&self) -> u32 {
        self.n
    }

    pub(crate) fn slots_of(&self, ring: u64) -> u32 {
        if self.serial == ring { self.n } else { 0 }
    }

    #[cfg(test)]
    pub(crate) fn has_for_test(&self, slot: u32) -> bool {
        (self.first..self.first + self.n).contains(&slot)
    }
}

pub(crate) fn release_dynamic(run: DynamicRun) {
    let heaps = SHADER_HEAPS.read();
    if heaps.iter().any(|&(_, _, h)| h == run.heap)
        && let Some(host) = unsafe { &*(run.heap as *const Heap) }.host.get()
    {
        host.release(run.serial, run.first, run.n);
    }
}

impl Drop for Heap {
    fn drop(&mut self) {
        if self.desc.shader_visible() {
            let at = std::ptr::from_ref::<Heap>(self) as usize;
            shader_heaps_change(|heaps| heaps.retain(|&(_, _, h)| h != at));
        }
        if let Some(host) = self.host.get() {
            host_heap_gone(std::ptr::from_ref(host) as usize);
        }
        if let Some(host) = self.host.take() {
            crate::host::retire(host);
        }
    }
}

fn increment(kind: u32) -> Option<u32> {
    [32, 16, 128, 128].get(kind as usize).copied()
}

#[inline]
fn increment_shift(kind: u32) -> Option<u32> {
    [5, 4, 7, 7].get(kind as usize).copied()
}

pub(crate) extern "system" fn increment_size(_: This, kind: u32) -> u32 {
    increment(kind).unwrap_or(0)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct RtvRecord {
    tag: u32,
    described: u32,
    pub(crate) resource: This,
    desc: [u32; 6],
}
unsafe impl Send for RtvRecord {}
const RTV_TAG: u32 = u32::from_le_bytes(*b"vRTV");
const _: () = assert!(size_of::<RtvRecord>() <= 112);

impl RtvRecord {
    pub(crate) fn word(&self) -> u64 {
        self.desc.iter().fold(u64::from(self.described), |h, &w| crate::submission::split_proof::mix(h, u64::from(w)))
    }

    pub(crate) fn desc(
        &self,
    ) -> Option<windows::Win32::Graphics::Direct3D12::D3D12_RENDER_TARGET_VIEW_DESC> {
        const TEXTURE_2D: u32 = 4;
        self.host_desc(TEXTURE_2D)
    }

    pub(crate) fn depth_desc(
        &self,
    ) -> Option<windows::Win32::Graphics::Direct3D12::D3D12_DEPTH_STENCIL_VIEW_DESC> {
        const TEXTURE_2D: u32 = 3;
        self.host_desc(TEXTURE_2D)
    }

    fn host_desc<T>(&self, dimension: u32) -> Option<T> {
        assert!(size_of::<T>() <= size_of::<[u32; 6]>());
        let mut words = if self.described != 0 {
            self.desc
        } else {
            [
                crate::textures::resource::view_format(self.resource)?,
                dimension,
                0,
                0,
                0,
                0,
            ]
        };
        words[0] = crate::textures::resource::target_format(crate::textures::resource::pc_format(words[0]));
        Some(unsafe { (&raw const words).cast::<T>().read_unaligned() })
    }
}

pub(crate) extern "system" fn create_rtv(
    _: This,
    resource: This,
    desc: *const [u32; 6],
    handle: u64,
) {
    if handle == 0 {
        return;
    }
    let described = unsafe { desc.as_ref() };
    let record = RtvRecord {
        tag: RTV_TAG,
        described: u32::from(described.is_some()),
        resource,
        desc: described.copied().unwrap_or_default(),
    };
    unsafe { (handle as *mut RtvRecord).write_unaligned(record) };
}

pub(crate) extern "system" fn create_dsv(
    this: This,
    resource: This,
    desc: *const [u32; 6],
    handle: u64,
) {
    create_rtv(this, resource, desc, handle);
    if handle != 0 {
        unsafe { (handle as *mut u32).write_unaligned(DSV_TAG) };
    }
}
const DSV_TAG: u32 = u32::from_le_bytes(*b"vDSV");

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum View {
    Constant(u64, u32),
    Shader(usize, Option<[u32; 10]>),
    Unordered(usize, usize, Option<[u32; 10]>),
    Sampler([u32; 13]),
    ConsoleSampler([u32; 27]),
    Placed(bool, [u32; 14], [u32; 16]),
}

impl View {
    pub(crate) fn is_buffer(&self) -> bool {
        const BUFFER: u32 = 1;
        match self {
            View::Placed(unordered, resource, _) => *unordered || resource[0] == BUFFER,
            View::Constant(..) => true,
            View::Shader(r, _) | View::Unordered(r, _, _) => {
                crate::textures::resource::buffer_bytes(*r as This).is_some()
            }
            View::Sampler(_) | View::ConsoleSampler(_) => false,
        }
    }
}

struct Views {
    list: Vec<(View, u32)>,
    index: std::collections::BTreeMap<View, u32>,
    by_resource: std::collections::BTreeMap<usize, Vec<u32>>,
    free: Vec<u32>,
    shapes: usize,
    read: Vec<std::sync::atomic::AtomicU32>,
    ownerless: hygiene::Ownerless,
    kinds: [u64; ENTRY_KINDS],
    going: Vec<u32>,
}

const EMPTY_VIEWS: Views = Views {
    list: Vec::new(),
    index: std::collections::BTreeMap::new(),
    by_resource: std::collections::BTreeMap::new(),
    free: Vec::new(),
    shapes: 0,
    read: Vec::new(),
    ownerless: hygiene::Ownerless::new(),
    kinds: [0; ENTRY_KINDS],
    going: Vec::new(),
};

static VIEWS: std::sync::RwLock<Views> = std::sync::RwLock::new(EMPTY_VIEWS);

const STANDING_PAGE: usize = 1 << 14;
const STANDING_PAGES: usize = 1 << 10;
static STANDING: [std::sync::atomic::AtomicPtr<std::sync::atomic::AtomicU32>; STANDING_PAGES] =
    [const { std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()) }; STANDING_PAGES];

fn note_standing(i: u32, generation: u32) {
    use std::sync::atomic::Ordering::{Acquire, Release};
    let Some(page) = STANDING.get(i as usize / STANDING_PAGE) else {
        return;
    };
    let mut words = page.load(Acquire);
    if words.is_null() {
        let fresh: Box<[std::sync::atomic::AtomicU32]> =
            (0..STANDING_PAGE).map(|_| std::sync::atomic::AtomicU32::new(0)).collect();
        words = Box::into_raw(fresh).cast::<std::sync::atomic::AtomicU32>();
        page.store(words, Release);
    }
    unsafe { (*words.add(i as usize % STANDING_PAGE)).store(generation, Release) };
}

pub(crate) fn table_view_again() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_TABLE_VIEW_AGAIN").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "promoted table views: a view a list bound before is bound again from its caches {} \
             (COROQ_TABLE_VIEW_AGAIN)",
            if on { "without the view table's lock" } else { "after a look-up in the view table" }
        );
        on
    })
}

pub(crate) fn entry_stands(i: u32, generation: u32) -> bool {
    match generation >> KIND_SHIFT {
        0 => {
            let Some(page) = STANDING.get(i as usize / STANDING_PAGE) else {
                return false;
            };
            let words = page.load(std::sync::atomic::Ordering::Acquire);
            !words.is_null()
                && unsafe { (*words.add(i as usize % STANDING_PAGE)).load(std::sync::atomic::Ordering::Acquire) }
                    == generation
        }
        PLACED | MIP => true,
        _ => false,
    }
}

fn views_mut() -> std::sync::RwLockWriteGuard<'static, Views> {
    VIEWS.write().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn registered_uav(resource: usize, wanted: impl Fn(Option<&[u32; 10]>) -> bool) -> bool {
    let views = VIEWS.read().unwrap_or_else(|e| e.into_inner());
    views.by_resource.get(&resource).is_some_and(|indices| {
        indices.iter().any(|&i| {
            let view = &views.list[i as usize].0;
            let View::Unordered(r, _, desc) = view else { return false };
            *r == resource && views.index.get(view) == Some(&i) && wanted(desc.as_ref())
        })
    })
}

fn view_table_shared() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_VIEW_TABLE_SHARED").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "view table: lookups by record share its lock, and a thread reads again without it the views of resource \
             objects it has read (COROQ_VIEW_TABLE_SHARED)"
        );
        on
    })
}

const ENTRY_KINDS: usize = 5;
const OF_RESOURCES: usize = 0;
const OF_PLACED: usize = 1;
const OF_CONSTANTS: usize = 2;
const OF_SAMPLERS: usize = 3;
const OF_NOTHING: usize = 4;

fn entry_kind(view: &View) -> usize {
    match view {
        View::Shader(0, _) | View::Unordered(0, ..) => OF_NOTHING,
        View::Shader(..) | View::Unordered(..) => OF_RESOURCES,
        View::Placed(..) => OF_PLACED,
        View::Constant(..) => OF_CONSTANTS,
        View::Sampler(_) | View::ConsoleSampler(_) => OF_SAMPLERS,
    }
}

fn ownerless_kind(kind: usize) -> bool {
    kind == OF_PLACED || kind == OF_CONSTANTS
}

fn strict_clock() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_VIEW_CLOCK").is_ok_and(|v| v.trim() == "1"))
}

fn age_out_cap() -> Option<usize> {
    static CAP: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    *CAP.get_or_init(|| {
        let default = if strict_clock() { hygiene::CLOCK_CAP } else { hygiene::CAP };
        let cap = match std::env::var("COROQ_VIEW_AGE_OUT").as_deref().map(str::trim) {
            Ok("0") => None,
            Ok(n) => Some(n.parse::<usize>().ok().filter(|&n| n > 1).map_or(default, |n| n.max(hygiene::CAP_LEAST))),
            Err(_) => Some(default),
        };
        match cap {
            Some(cap) if strict_clock() => tracing::info!(cap, "view table: strict second chance for ownerless entries"),
            Some(cap) => tracing::info!(
                cap,
                age_frames = hygiene::AGE_FRAMES,
                "view table: past the cap, the entries of no resource object (views of placed memory past the last \
                 shape, constant views that fit no record) are let go, the least recently read first, none read in the \
                 last frames named (COROQ_VIEW_AGE_OUT)"
            ),
            None => tracing::info!("view table: the entries of no resource object are kept for the run (COROQ_VIEW_AGE_OUT=0)"),
        }
        cap
    })
}

fn filler_cleared() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_VIEW_FILLER").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            "placed views: {} (COROQ_VIEW_FILLER)",
            if on {
                "the words D3D12 does not read (padding, the union's tail, the console's words) cleared: views that \
                 differ only there are one shape"
            } else {
                "the title's words kept whole"
            }
        );
        on
    })
}

static FILLER: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];
const FILLER_TOGETHER: u32 = 1 << 10;

thread_local! {
    static FILLER_HERE: std::cell::Cell<[u32; 2]> = const { std::cell::Cell::new([0; 2]) };
}

pub(crate) fn placed_read(unordered: bool, resource: [u32; 14], desc: [u32; 16]) -> ([u32; 14], [u32; 16]) {
    if !filler_cleared() {
        return (resource, desc);
    }
    let read = hygiene::read_words(unordered, &resource, &desc);
    let held = read != (resource, desc);
    FILLER_HERE.with(|c| {
        let [seen, filler] = c.get();
        let (seen, filler) = (seen + 1, filler + u32::from(held));
        if seen == FILLER_TOGETHER {
            FILLER[0].fetch_add(u64::from(seen), std::sync::atomic::Ordering::Relaxed);
            FILLER[1].fetch_add(u64::from(filler), std::sync::atomic::Ordering::Relaxed);
            c.set([0; 2]);
        } else {
            c.set([seen, filler]);
        }
    });
    read
}

fn use_frame() -> u64 {
    crate::submission::frame::current() + 1
}
const VIEW_TAG: u32 = u32::from_le_bytes(*b"vVIE");

const KIND_SHIFT: u32 = 30;
const GENERATIONS: u32 = (1 << KIND_SHIFT) - 1;
const CONSTANT: u32 = 1;
const PLACED: u32 = 2;
const MIP: u32 = 3;
const CONSTANT_ADDRESS_BITS: u32 = 47;
const PLACED_ADDRESS_BITS: u32 = 40;
const SHAPES: usize = 1 << (62 - PLACED_ADDRESS_BITS);

type Shape = (bool, [u32; 14], [u32; 14]);

static SHAPE_PAGES: [std::sync::OnceLock<Box<[std::sync::OnceLock<Shape>]>>; SHAPES / SHAPE_PAGE] =
    [const { std::sync::OnceLock::new() }; SHAPES / SHAPE_PAGE];
const SHAPE_PAGE: usize = 1 << 10;

fn shape_at(n: usize) -> Option<&'static Shape> {
    SHAPE_PAGES.get(n / SHAPE_PAGE)?.get()?.get(n % SHAPE_PAGE)?.get()
}

static SHAPE_INDEX: [std::sync::atomic::AtomicU32; SHAPES * 2] =
    [const { std::sync::atomic::AtomicU32::new(0) }; SHAPES * 2];

fn shape_hash(shape: &Shape) -> u64 {
    let mut h = u64::from(shape.0);
    for pair in shape.1.chunks_exact(2).chain(shape.2.chunks_exact(2)) {
        let words = u64::from(pair[0]) | (u64::from(pair[1]) << 32);
        h = (h ^ words).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h ^= h >> 29;
    }
    h
}

fn shape_indexed(shape: &Shape, h: u64) -> Result<u32, usize> {
    const _: () = assert!((SHAPES * 2).is_power_of_two());
    let mut at = (h >> (64 - (SHAPES * 2).trailing_zeros())) as usize;
    loop {
        match SHAPE_INDEX[at].load(std::sync::atomic::Ordering::Acquire) {
            0 => return Err(at),
            n if shape_at(n as usize - 1) == Some(shape) => return Ok(n - 1),
            _ => at = (at + 1) % (SHAPES * 2),
        }
    }
}

const SHAPE_NUMBERS_KEPT: usize = 1 << 12;

#[cfg(feature = "diagnostics")]
static SHAPES_NUMBERED: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

#[cfg(feature = "diagnostics")]
pub(crate) fn shapes_line(frames: f64) {
    use std::sync::atomic::Ordering::Relaxed;
    let [own, indexed, locked] = [0, 1, 2].map(|i| SHAPES_NUMBERED[i].swap(0, Relaxed) as f64 / frames);
    tracing::debug!(
        "  placed views' shapes numbered per frame: {own:.0} from the thread's own list, {indexed:.0} from the index, \
         {locked:.1} under the views' lock"
    );
}

thread_local! {
    static SHAPE_NUMBERS: std::cell::RefCell<Vec<Option<(Shape, u32)>>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn shape_number(shape: Shape) -> Option<u32> {
    #[cfg(feature = "diagnostics")]
    let had = |by: usize| SHAPES_NUMBERED[by].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let h = shape_hash(&shape);
    let at = h as usize % SHAPE_NUMBERS_KEPT;
    let known = SHAPE_NUMBERS.with_borrow(|kept| match kept.get(at) {
        Some(Some((s, n))) if *s == shape => Some(*n),
        _ => None,
    });
    if known.is_some() {
        #[cfg(feature = "diagnostics")]
        had(0);
        return known;
    }
    let n = match shape_indexed(&shape, h) {
        Ok(n) => {
            #[cfg(feature = "diagnostics")]
            had(1);
            n
        }
        Err(_) => {
            #[cfg(feature = "diagnostics")]
            had(2);
            views_mut().shape(shape, h)?
        }
    };
    SHAPE_NUMBERS.with_borrow_mut(|kept| {
        if kept.is_empty() {
            kept.resize(SHAPE_NUMBERS_KEPT, None);
        }
        kept[at] = Some((shape, n));
    });
    Some(n)
}

#[cfg(feature = "diagnostics")]
static NAMED_WHOLE: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

fn kind_words(kind: u32, payload: u64) -> [u32; 2] {
    [payload as u32, kind << KIND_SHIFT | (payload >> 32) as u32]
}

fn payload(i: u32, generation: u32) -> u64 {
    u64::from(generation & GENERATIONS) << 32 | u64::from(i)
}

fn constant_words(address: u64, size: u32) -> Option<[u32; 2]> {
    if address >> CONSTANT_ADDRESS_BITS != 0 {
        return None;
    }
    let code = if size < 1 << 14 {
        u64::from(size)
    } else if size.is_multiple_of(256) && size >> 8 < 1 << 14 {
        1 << 14 | u64::from(size >> 8)
    } else {
        return None;
    };
    Some(kind_words(CONSTANT, code << CONSTANT_ADDRESS_BITS | address))
}

#[inline]
fn constants_of(i: u32, generation: u32) -> (u64, u32) {
    let payload = payload(i, generation);
    let code = (payload >> CONSTANT_ADDRESS_BITS) as u32;
    let size = if code >> 14 == 0 { code } else { (code & 0x3fff) << 8 };
    (payload & ((1 << CONSTANT_ADDRESS_BITS) - 1), size)
}

fn constant_of(i: u32, generation: u32) -> View {
    let (address, size) = constants_of(i, generation);
    View::Constant(address, size)
}

fn shape_of(unordered: bool, resource: &[u32; 14], desc: &[u32; 16]) -> (Shape, u64) {
    let mut rest = [0u32; 14];
    rest[..10].copy_from_slice(&desc[..10]);
    rest[10..].copy_from_slice(&desc[12..]);
    (
        (unordered, *resource, rest),
        u64::from(desc[10]) | u64::from(desc[11]) << 32,
    )
}

fn placed_words(shape: u32, address: u64) -> [u32; 2] {
    kind_words(PLACED, u64::from(shape) << PLACED_ADDRESS_BITS | address)
}

fn placed_of(i: u32, generation: u32) -> Option<View> {
    let payload = payload(i, generation);
    let bits = payload & ((1 << PLACED_ADDRESS_BITS) - 1);
    let address = if generation >> KIND_SHIFT == MIP { crate::textures::mips::from_record(bits) } else { bits };
    let &(unordered, resource, rest) = shape_at((payload >> PLACED_ADDRESS_BITS) as usize)?;
    let mut desc = [0u32; 16];
    desc[..10].copy_from_slice(&rest[..10]);
    (desc[10], desc[11]) = (address as u32, (address >> 32) as u32);
    desc[12..].copy_from_slice(&rest[10..]);
    Some(View::Placed(unordered, resource, desc))
}

fn mip_words(shape: u32, handle: u64) -> [u32; 2] {
    const _: () = assert!(crate::textures::mips::RECORD_BITS == PLACED_ADDRESS_BITS);
    kind_words(MIP, u64::from(shape) << PLACED_ADDRESS_BITS | crate::textures::mips::to_record(handle))
}

impl Views {
    fn read_at(&self, i: u32, generation: u32) -> Option<&View> {
        let (view, current) = self.list.get(i as usize)?;
        if *current != generation {
            return None;
        }
        if let Some(read) = self.read.get(i as usize) {
            let now = use_frame() as u32;
            if read.load(std::sync::atomic::Ordering::Relaxed) != now {
                read.store(now, std::sync::atomic::Ordering::Relaxed);
            }
        }
        Some(view)
    }

    fn shape(&mut self, shape: Shape, h: u64) -> Option<u32> {
        let place = match shape_indexed(&shape, h) {
            Ok(n) => return Some(n),
            Err(place) => place,
        };
        if self.shapes >= SHAPES {
            return None;
        }
        let at = self.shapes;
        let page = SHAPE_PAGES[at / SHAPE_PAGE].get_or_init(|| (0..SHAPE_PAGE).map(|_| std::sync::OnceLock::new()).collect());
        let _ = page[at % SHAPE_PAGE].set(shape);
        self.shapes += 1;
        SHAPE_INDEX[place].store(at as u32 + 1, std::sync::atomic::Ordering::Release);
        Some(at as u32)
    }

    fn entry(&mut self, view: View) -> [u32; 2] {
        let mut ended = None;
        let policy = || age_out_cap().map(|cap| (cap, strict_clock()));
        self.entry_at(
            view,
            use_frame(),
            policy,
            stage::last_use,
            |i, generation| {
                let log =
                    ended.get_or_insert_with(|| ENDED.lock().unwrap_or_else(|e| e.into_inner()));
                note_ended(log, i);
                stage::forgot(i, generation);
            },
        )
    }

    fn entry_at(
        &mut self,
        view: View,
        now: u64,
        policy: impl FnOnce() -> Option<(usize, bool)>,
        staged: impl Fn(u32) -> u64,
        ended: impl FnMut(u32, u32),
    ) -> [u32; 2] {
        let kind = entry_kind(&view);
        if let Some(&i) = self.index.get(&view) {
            if ownerless_kind(kind) {
                self.read[i as usize].store(now as u32, std::sync::atomic::Ordering::Relaxed);
            }
            return [i, self.list[i as usize].1];
        }
        let mut first_read = now as u32;
        if ownerless_kind(kind)
            && let Some((cap, clock)) = policy()
        {
            if clock {
                first_read = 0;
            }
            if self.ownerless.len() >= cap {
                self.make_room(cap, now, clock, staged, ended);
            }
        }
        let i = match self.free.pop() {
            Some(i) => {
                self.list[i as usize].0 = view.clone();
                self.read[i as usize].store(first_read, std::sync::atomic::Ordering::Relaxed);
                i
            }
            None => {
                self.list.push((view.clone(), 1));
                self.read.push(std::sync::atomic::AtomicU32::new(first_read));
                note_standing(self.list.len() as u32 - 1, 1);
                self.list.len() as u32 - 1
            }
        };
        for r in view.resources().into_iter().filter(|&r| r != 0) {
            self.by_resource.entry(r).or_default().push(i);
        }
        self.index.insert(view, i);
        self.kinds[kind] += 1;
        if ownerless_kind(kind) {
            self.ownerless.made(i);
        }
        [i, self.list[i as usize].1]
    }

    fn make_room(
        &mut self,
        cap: usize,
        now: u64,
        clock: bool,
        staged: impl Fn(u32) -> u64,
        mut ended: impl FnMut(u32, u32),
    ) {
        let mut going = std::mem::take(&mut self.going);
        let read = &mut self.read;
        if clock {
            going.extend(self.ownerless.clock(
                cap,
                |j| read[j as usize].swap(0, std::sync::atomic::Ordering::Relaxed) != 0,
                |j| staged(j) != 0,
            ));
        } else {
            self.ownerless.past_cap(
                cap - 1,
                now,
                hygiene::AGE_FRAMES,
                |j| u64::from(read[j as usize].load(std::sync::atomic::Ordering::Relaxed)).max(staged(j)),
                &mut going,
            );
        }
        for &j in &going {
            if let Some(generation) = self.let_go(j) {
                ended(j, generation);
            }
        }
        going.clear();
        self.going = going;
    }

    fn let_go(&mut self, i: u32) -> Option<u32> {
        let (view, generation) = self.list.get(i as usize).cloned()?;
        let kind = entry_kind(&view);
        if !ownerless_kind(kind) || self.index.get(&view) != Some(&i) {
            return None;
        }
        self.index.remove(&view);
        self.list[i as usize].1 = ((generation + 1) & GENERATIONS).max(1);
        note_standing(i, self.list[i as usize].1);
        self.free.push(i);
        self.kinds[kind] -= 1;
        Some(generation)
    }
}

fn note_ended(ended: &mut std::collections::VecDeque<(u64, u32)>, i: u32) {
    let most = if stage::long_logs() { ENDED_LOG } else { ENDED_LOG_SHORT };
    if ended.len() >= most {
        ended.pop_front();
    }
    ended.push_back((ENDED_COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1, i));
}

fn words_for_placed(view: &View) -> [u32; 2] {
    if let View::Placed(unordered, resource, desc) = view {
        let (shape, address) = shape_of(*unordered, resource, desc);
        if crate::textures::mips::is_handle(address)
            && let Some(shape) = shape_number(shape)
        {
            return mip_words(shape, address);
        }
        if address >> PLACED_ADDRESS_BITS == 0
            && let Some(shape) = shape_number(shape)
        {
            #[cfg(feature = "diagnostics")]
            NAMED_WHOLE[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return placed_words(shape, address);
        }
    }
    recorded::entry_words(view.clone())
}

fn words_for(view: View) -> [u32; 2] {
    match &view {
        View::Constant(address, size) => {
            if let Some(words) = constant_words(*address, *size) {
                #[cfg(feature = "diagnostics")]
                NAMED_WHOLE[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return words;
            }
        }
        View::Placed(unordered, resource, desc) => {
            let (shape, address) = shape_of(*unordered, resource, desc);
            if crate::textures::mips::is_handle(address)
                && let Some(shape) = shape_number(shape)
            {
                return mip_words(shape, address);
            }
            if address >> PLACED_ADDRESS_BITS == 0
                && let Some(shape) = shape_number(shape)
            {
                #[cfg(feature = "diagnostics")]
                NAMED_WHOLE[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return placed_words(shape, address);
            }
        }
        _ => {}
    }
    recorded::entry_words(view)
}

#[cfg(feature = "diagnostics")]
pub(crate) fn views_kept() -> [u64; 8] {
    use std::sync::atomic::Ordering::Relaxed;
    let views = views_mut();
    let each = size_of::<(View, u32)>() as u64;
    let shape = size_of::<Shape>() as u64;
    let (mut constants, mut placed) = (0, 0);
    for (view, _) in &views.list {
        match view {
            View::Constant(..) => constants += 1,
            View::Placed(..) => placed += 1,
            _ => {}
        }
    }
    [
        views.list.len() as u64,
        views.free.len() as u64,
        views.list.capacity() as u64 * each
            + views.index.len() as u64 * each * 3 / 2
            + views.shapes.next_multiple_of(SHAPE_PAGE) as u64 * shape
            + (views.shapes as u64 * 4096).min(SHAPES as u64 * 8),
        constants,
        placed,
        views.shapes as u64,
        NAMED_WHOLE[0].load(Relaxed),
        NAMED_WHOLE[1].load(Relaxed),
    ]
}

pub(crate) struct ViewCensus {
    pub(crate) entries: u64,
    pub(crate) free: u64,
    pub(crate) by_kind: [u64; ENTRY_KINDS],
    pub(crate) entry_bytes: u64,
    pub(crate) table_bytes: u64,
    pub(crate) ownerless: u64,
    pub(crate) ownerless_most: u64,
    pub(crate) ownerless_made: u64,
    pub(crate) aged: u64,
    pub(crate) spared: u64,
    pub(crate) cap: Option<usize>,
    pub(crate) shapes: u64,
    pub(crate) shapes_most: u64,
    pub(crate) shape_bytes: u64,
    pub(crate) placed_seen: u64,
    pub(crate) placed_filler: u64,
    pub(crate) filler_cleared: bool,
    pub(crate) heap_lists: [u64; 2],
    pub(crate) heap_caches_purged: u64,
}

pub(crate) fn view_census() -> ViewCensus {
    use std::sync::atomic::Ordering::Relaxed;
    let each = size_of::<(View, u32)>() as u64;
    let entry_bytes = each + 4 + (size_of::<View>() as u64 + 4) * 3 / 2;
    let views = views_mut();
    let table_bytes = views.list.capacity() as u64 * each
        + views.read.capacity() as u64 * 4
        + views.free.capacity() as u64 * 4
        + views.index.len() as u64 * (size_of::<View>() as u64 + 4) * 3 / 2
        + views.ownerless.bytes();
    let shape = size_of::<std::sync::OnceLock<Shape>>() as u64;
    ViewCensus {
        entries: views.list.len() as u64,
        free: views.free.len() as u64,
        by_kind: views.kinds,
        entry_bytes,
        table_bytes,
        ownerless: views.ownerless.len() as u64,
        ownerless_most: views.ownerless.most as u64,
        ownerless_made: views.ownerless.made,
        aged: views.ownerless.aged,
        spared: views.ownerless.spared,
        cap: age_out_cap(),
        shapes: views.shapes as u64,
        shapes_most: SHAPES as u64,
        shape_bytes: views.shapes.next_multiple_of(SHAPE_PAGE) as u64 * shape
            + (views.shapes as u64 * 4096).min(size_of_val(&SHAPE_INDEX) as u64),
        placed_seen: FILLER[0].load(Relaxed),
        placed_filler: FILLER[1].load(Relaxed),
        filler_cleared: filler_cleared(),
        heap_lists: [HEAP_LISTS_KEPT[0].load(Relaxed), HEAP_LISTS_KEPT[1].load(Relaxed)],
        heap_caches_purged: HEAP_CACHES_PURGED.load(Relaxed),
    }
}

impl View {
    fn resources(&self) -> [usize; 2] {
        match *self {
            View::Shader(r, _) => [r, 0],
            View::Unordered(r, counter, _) => [r, counter],
            _ => [0, 0],
        }
    }

    fn waiting_texture(&self) -> Option<usize> {
        match *self {
            View::Shader(r, _) | View::Unordered(r, _, _)
                if crate::textures::resource::host_waits(r as This) =>
            {
                Some(r)
            }
            _ => None,
        }
    }
}

static WAITING: std::sync::Mutex<std::collections::BTreeMap<usize, Vec<u64>>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

static MADE_LATE: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

static STATED_LATE: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn stated_late(resource: usize) {
    STATED_LATE.lock().unwrap_or_else(|e| e.into_inner()).push(resource);
}

pub(crate) fn waits(resource: usize) -> bool {
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).get(&resource).is_some_and(|slots| !slots.is_empty())
}

#[cfg(feature = "diagnostics")]
pub(crate) static MAKINGS: [std::sync::atomic::AtomicU64; 5] = [const { std::sync::atomic::AtomicU64::new(0) }; 5];
#[cfg(feature = "diagnostics")]
pub(crate) const PLACED_AT_WRITE: usize = 0;
#[cfg(feature = "diagnostics")]
pub(crate) const PLACED_AT_WRITE_NULL: usize = 1;
#[cfg(feature = "diagnostics")]
pub(crate) const COPY_AT_WRITE: usize = 2;
#[cfg(feature = "diagnostics")]
pub(crate) const COPY_LEFT_BY_DRAIN: usize = 3;
#[cfg(feature = "diagnostics")]
pub(crate) const COPY_AT_STATEMENT: usize = 4;

#[cfg(feature = "diagnostics")]
pub(crate) fn makings_line() {
    let [placed, null, write, drain, statement] = MAKINGS.each_ref().map(|c| c.load(std::sync::atomic::Ordering::Relaxed));
    tracing::debug!(
        "texture views made at the title's statements since the start: {placed} slots made at the write of a view \
         placed at an object's memory ({null} of them null: the host made no view); host copies of textures the \
         title fills made because the title had stated them written: {write} at a view's write ({drain} more found \
         by a slot made inside a drain and left to the next submission), {statement} at the statement for slots \
         that waited"
    );
}

pub(crate) fn texture_made(resource: usize) {
    MADE_LATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(resource);
}

fn wait_for(resource: usize, handle: u64) {
    const MOST: usize = 64;
    let many = {
        let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        let slots = waiting.entry(resource).or_default();
        if !slots.contains(&handle) {
            slots.push(handle);
        }
        slots.len() > MOST
    };
    if many {
        let _ = crate::textures::resource::host_copy(resource as This);
    } else if !crate::textures::resource::host_waits(resource as This) {
        texture_made(resource);
    }
}

static REFUSED: std::sync::Mutex<std::collections::VecDeque<usize>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

pub(crate) fn ask_again(resource: usize) {
    let mut refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
    if !refused.contains(&resource) {
        refused.push_back(resource);
    }
}

fn ask_refused() {
    let first = REFUSED.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
    if let Some(resource) = first
        && crate::textures::resource::host_asked_again(resource as This)
    {
        ask_again(resource);
    }
}

pub(crate) fn make_waiting() {
    ask_refused();
    let stated = std::mem::take(&mut *STATED_LATE.lock().unwrap_or_else(|e| e.into_inner()));
    for resource in stated {
        crate::textures::resource::host_copy_stated(resource as This);
    }
    let made = std::mem::take(&mut *MADE_LATE.lock().unwrap_or_else(|e| e.into_inner()));
    for resource in made {
        let handles = WAITING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&resource);
        for handle in handles.into_iter().flatten() {
            let Some((heap, index)) = shader_slot(handle) else {
                continue;
            };
            let same = match view(handle) {
                Some(View::Shader(r, _) | View::Unordered(r, _, _)) => r == resource,
                _ => false,
            };
            if same && let Some(host) = heap.host.get() {
                host.mirror(index, handle, true);
            }
        }
    }
}

fn record(handle: u64, view: View) {
    if write_record(handle, view) {
        mirror(handle, host::By::Write);
    }
}

fn write_record(handle: u64, view: View) -> bool {
    if handle == 0 {
        return false;
    }
    let carried = (!matches!(view, View::Sampler(_) | View::ConsoleSampler(_))).then_some([0; 5]);
    let [i, generation] = words_for(view);
    write_words(handle, i, generation, carried);
    true
}

fn write_words(handle: u64, i: u32, generation: u32, carried: Option<[u32; 5]>) {
    let _writing = writing(handle);
    match carried {
        Some([a, b, c, d, e]) => {
            unsafe { (handle as *mut [u32; 8]).write_unaligned([VIEW_TAG, i, generation, a, b, c, d, e]) };
        }
        None => unsafe { (handle as *mut [u32; 3]).write_unaligned([VIEW_TAG, i, generation]) },
    }
    if crate::tape::replaying() {
        let words = if carried.is_some() { 8 } else { 3 };
        let written = unsafe { std::slice::from_raw_parts(handle as *const u8, words * size_of::<u32>()) };
        frame_pages::written_again(handle as usize, written);
    }
    crate::submission::tablefill::written(handle, 1);
}

#[repr(align(128))]
struct Stripe(std::sync::atomic::AtomicU64);
const STRIPES: usize = 4096;
const SPIN_STRIPES: usize = 64;
static STRIPE: [Stripe; STRIPES] = [const { Stripe(std::sync::atomic::AtomicU64::new(0)) }; STRIPES];
const STRIPE_SLEEPER: u64 = 1 << 16;
const STRIPE_WRITERS: u64 = STRIPE_SLEEPER - 1;
const STRIPE_DONE: u64 = STRIPE_SLEEPER << 1;
const READ_YIELD_AT: u32 = 64;
const READ_YIELD_EVERY: u32 = 16;
const READ_SLEEP_AT: u32 = 128;
const READ_SLEEP_MS: u32 = 1;

fn record_park() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RECORD_PARK").map_or(true, |v| v.trim() != "0");
        let how = if on {
            "yields, then sleeps until it ends; 4096 stripes"
        } else {
            "spins; 64 stripes"
        };
        tracing::info!("view records: a reader that meets a write {how} (COROQ_RECORD_PARK)");
        on
    })
}

fn yields_again() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        const MOST_WITHOUT: usize = 12;
        let on = match std::env::var("COROQ_RECORD_YIELDS").ok().as_deref().map(str::trim) {
            Some("0") => false,
            Some("1") => true,
            _ => crate::platform::processors::usable() > MOST_WITHOUT,
        };
        tracing::info!(
            "view records: a reader that still meets a write yields {} before it sleeps (COROQ_RECORD_YIELDS, 0 or 1; \
             four times by default past {MOST_WITHOUT} logical processors)",
            if on { "four times" } else { "once" }
        );
        on
    })
}

fn yields_at(tries: u32, again: impl FnOnce() -> bool) -> bool {
    tries == READ_YIELD_AT
        || (READ_YIELD_AT..READ_SLEEP_AT).contains(&tries) && tries.is_multiple_of(READ_YIELD_EVERY) && again()
}

const TOGETHER: u32 = 3;

fn together() -> u32 {
    static SHIFT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *SHIFT.get_or_init(|| {
        let on = std::env::var("COROQ_DESCRIPTOR_COARSE_STRIPES").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            on,
            "view records: writes are counted {} (COROQ_DESCRIPTOR_COARSE_STRIPES)",
            if on { "for eight slots in a row together, once for those a copy writes" } else { "for each slot apart" }
        );
        if on { TOGETHER } else { 0 }
    })
}

fn stripe_index(handle: u64, park: bool, together: u32) -> usize {
    let slots = handle >> (5 + together);
    if !park {
        return slots as usize % SPIN_STRIPES;
    }
    (slots ^ (slots >> 12) ^ (slots >> 24)) as usize % STRIPES
}

fn stripe(handle: u64) -> &'static std::sync::atomic::AtomicU64 {
    &STRIPE[stripe_index(handle, record_park(), together())].0
}

fn written_together(dst: u64, step: u64, count: u64, back: bool, together: u32, mut write: impl FnMut(u64, u64)) {
    let span = 32 << together;
    let mut left = count;
    while left != 0 {
        let next = if back { left - 1 } else { count - left };
        let within = (dst + next * step) % span;
        let more = if back { within } else { span - 1 - within } / step;
        let n = left.min(more + 1);
        write(if back { next + 1 - n } else { next }, n);
        left -= n;
    }
}

pub(crate) struct Writing(&'static std::sync::atomic::AtomicU64);

impl Drop for Writing {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering::Release;
        use windows_sys::Win32::System::Threading::WakeByAddressAll;
        let was = self.0.fetch_add(STRIPE_DONE - 1, Release);
        if was & (STRIPE_SLEEPER | STRIPE_WRITERS) == STRIPE_SLEEPER | 1 {
            self.0.fetch_and(!STRIPE_SLEEPER, Release);
            unsafe { WakeByAddressAll(self.0.as_ptr().cast()) };
        }
    }
}

pub(crate) fn writing(handle: u64) -> Writing {
    write_in(stripe(handle))
}

fn write_in(stripe: &'static std::sync::atomic::AtomicU64) -> Writing {
    use std::sync::atomic::{Ordering, fence};
    stripe.fetch_add(1, Ordering::Relaxed);
    fence(Ordering::Release);
    Writing(stripe)
}

pub(crate) fn read_record<const N: usize>(handle: u64) -> [u32; N] {
    let park = record_park();
    read_in(&STRIPE[stripe_index(handle, park, together())].0, park, || {
        read_words::<N>(handle)
    })
}

pub(crate) fn read_records_batch<T>(entries: &[T], out: &mut [[u64; 4]], handle_of: impl Fn(&T) -> u64) {
    use std::sync::atomic::{Ordering, fence};
    const CHUNK: usize = 32;
    debug_assert_eq!(entries.len(), out.len());
    let (park, together) = (record_park(), together());
    let readable = |handle: u64| handle != 0 && handle <= u64::MAX - 31;
    let mut pending = [(0u64, &STRIPE[0].0, 0u64); CHUNK];
    for (entries, out) in entries.chunks(CHUNK).zip(out.chunks_mut(CHUNK)) {
        let batch = &mut pending[..entries.len()];
        for (slot, entry) in batch.iter_mut().zip(entries) {
            let handle = handle_of(entry);
            let counter = &STRIPE[stripe_index(handle, park, together)].0;
            *slot = (handle, counter, counter.load(Ordering::Acquire));
        }
        for (&(handle, _, before), words) in batch.iter().zip(out.iter_mut()) {
            if !readable(handle) {
                *words = [0; 4];
            } else if before & STRIPE_WRITERS == 0 {
                *words = unsafe { std::mem::transmute::<[u32; 8], [u64; 4]>(read_words::<8>(handle)) };
            }
        }
        fence(Ordering::Acquire);
        for (&(handle, counter, before), words) in batch.iter().zip(out.iter_mut()) {
            if readable(handle) && (before & STRIPE_WRITERS != 0 || counter.load(Ordering::Relaxed) != before) {
                let again = read_in(counter, park, || read_words::<8>(handle));
                *words = unsafe { std::mem::transmute::<[u32; 8], [u64; 4]>(again) };
            }
        }
    }
}

pub(crate) fn read_table(table: u64, count: usize, out: &mut Vec<[u32; 8]>) {
    use std::sync::atomic::{Ordering, fence};
    let (park, together) = (record_park(), together());
    let span = 32 << together;
    out.reserve(count);
    let (mut handle, mut left) = (table, count);
    while left != 0 {
        let n = left.min((span - handle % span).div_ceil(32) as usize);
        let stripe = &STRIPE[stripe_index(handle, park, together)].0;
        let records = (0..n as u64).map(|k| handle + 32 * k);
        let (read, before) = (out.len(), stripe.load(Ordering::Acquire));
        let mut stands = before & STRIPE_WRITERS == 0;
        if stands {
            out.extend(records.clone().map(read_words::<8>));
            fence(Ordering::Acquire);
            stands = stripe.load(Ordering::Relaxed) == before;
        }
        if !stands {
            out.truncate(read);
            out.extend(records.map(|handle| read_in(stripe, park, || read_words::<8>(handle))));
        }
        handle += 32 * n as u64;
        left -= n;
    }
}

#[inline]
fn read_in<const N: usize>(
    stripe: &std::sync::atomic::AtomicU64,
    park: bool,
    mut read: impl FnMut() -> [u32; N],
) -> [u32; N] {
    use std::sync::atomic::{Ordering, fence};
    #[cfg(feature = "diagnostics")]
    let mut again = false;
    let mut tries = 0u32;
    loop {
        let before = stripe.load(Ordering::Acquire);
        let written = before & STRIPE_WRITERS != 0;
        if !written {
            let words = read();
            fence(Ordering::Acquire);
            if stripe.load(Ordering::Relaxed) == before {
                #[cfg(feature = "diagnostics")]
                if again {
                    RECORDS[READS_RETRIED].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                return words;
            }
        }
        #[cfg(feature = "diagnostics")]
        {
            again = true;
        }
        if !park {
            std::hint::spin_loop();
            continue;
        }
        tries += 1;
        if written && tries >= READ_SLEEP_AT {
            sleep_on(stripe, before);
            tries = 0;
        } else if yields_at(tries, yields_again) {
            std::thread::yield_now();
        } else {
            std::hint::spin_loop();
        }
    }
}

#[cold]
fn sleep_on(stripe: &std::sync::atomic::AtomicU64, seen: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    use windows_sys::Win32::System::Threading::WaitOnAddress;
    let marked = seen | STRIPE_SLEEPER;
    if marked != seen
        && stripe
            .compare_exchange(seen, marked, Relaxed, Relaxed)
            .is_err()
    {
        return;
    }
    unsafe {
        WaitOnAddress(
            stripe.as_ptr().cast(),
            (&raw const marked).cast(),
            size_of::<u64>(),
            READ_SLEEP_MS,
        );
    }
}

fn read_words<const N: usize>(handle: u64) -> [u32; N] {
    #[cfg(target_arch = "x86_64")]
    if handle.is_multiple_of(16) {
        let mut words = [0; N];
        for (k, part) in words.chunks_mut(4).enumerate() {
            let four: [u32; 4] = unsafe {
                std::mem::transmute(((handle + 16 * k as u64) as *const core::arch::x86_64::__m128i).read_volatile())
            };
            part.copy_from_slice(&four[..part.len()]);
        }
        return words;
    }
    unsafe { (handle as *const [u32; N]).read_unaligned() }
}

#[cfg(feature = "diagnostics")]
pub(crate) static RECORDS: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];
#[cfg(feature = "diagnostics")]
pub(crate) const READS_RETRIED: usize = 0;
#[cfg(feature = "diagnostics")]
pub(crate) const EVENT_WRITES: usize = 1;
#[cfg(feature = "diagnostics")]
pub(crate) const EVENT_WRITES_WAITED: usize = 2;
#[cfg(feature = "diagnostics")]
pub(crate) const LINGER_REFUSED: usize = 3;
#[cfg(feature = "diagnostics")]
pub(crate) const REMADE: usize = 4;
#[cfg(feature = "diagnostics")]
pub(crate) const REMADE_KEPT: usize = 5;

#[cfg(feature = "diagnostics")]
pub(crate) fn records_line(frames: f64) {
    let [retried, events, waited, refused, remade, kept] =
        RECORDS.each_ref().map(|c| c.swap(0, std::sync::atomic::Ordering::Relaxed) as f64 / frames);
    tracing::debug!(
        "  view records per frame: {retried:.2} reads read again for a write under way; {events:.1} written by \
         texture events, {waited:.2} of them after a making of their slot; {refused:.2} ends of a linger refused at \
         the null (the slot held, shown or made again since); {remade:.1} slots made again whatever their record, \
         {kept:.2} of them kept on what they showed"
    );
}

static ENDED: std::sync::Mutex<std::collections::VecDeque<(u64, u32)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
static ENDED_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const ENDED_LOG: usize = 1 << 18;
const ENDED_LOG_SHORT: usize = 1 << 14;

pub(crate) fn ended_count() -> u64 {
    ENDED_COUNT.load(std::sync::atomic::Ordering::SeqCst)
}

pub(crate) fn ended_in(after: u64, upto: u64) -> Option<Vec<u32>> {
    if upto <= after {
        return Some(Vec::new());
    }
    let log = ENDED.lock().unwrap_or_else(|e| e.into_inner());
    if log.front().is_none_or(|e| e.0 > after + 1) {
        return None;
    }
    Some(log.iter().rev().skip_while(|e| e.0 > upto).take_while(|e| e.0 > after).map(|e| e.1).collect())
}

pub(crate) fn entry_at(handle: u64) -> Option<u32> {
    if handle == 0 {
        return None;
    }
    let [tag, i, generation] = read_record::<3>(handle);
    (tag == VIEW_TAG && generation >> KIND_SHIFT == 0).then_some(i)
}

pub(crate) fn forget(resource: usize) {
    WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&resource);
    REFUSED.lock().unwrap_or_else(|e| e.into_inner()).retain(|&r| r != resource);
    let mut views = views_mut();
    let Some(entries) = views.by_resource.remove(&resource) else {
        return;
    };
    let mut ended = ENDED.lock().unwrap_or_else(|e| e.into_inner());
    let mut staged = Vec::new();
    for i in entries {
        let (view, generation) = views.list[i as usize].clone();
        if views.index.get(&view) != Some(&i) || !view.resources().contains(&resource) {
            continue;
        }
        views.index.remove(&view);
        views.list[i as usize].1 = ((generation + 1) & GENERATIONS).max(1);
        note_standing(i, views.list[i as usize].1);
        views.free.push(i);
        let kind = entry_kind(&view);
        views.kinds[kind] = views.kinds[kind].saturating_sub(1);
        note_ended(&mut ended, i);
        if stage::forgot(i, generation) {
            staged.push((i, generation));
        }
    }
    drop(ended);
    drop(views);
    stage::retire_released(&staged);
}

fn view_at(i: u32, generation: u32) -> Option<View> {
    match generation >> KIND_SHIFT {
        0 if view_table_shared() => kept_views::find(i, generation).or_else(|| {
            let view = VIEWS.read().unwrap_or_else(|e| e.into_inner()).read_at(i, generation).cloned()?;
            if !ownerless_kind(entry_kind(&view)) {
                kept_views::keep(i, generation, &view);
            }
            Some(view)
        }),
        0 => views_mut().read_at(i, generation).cloned(),
        CONSTANT => Some(constant_of(i, generation)),
        PLACED | MIP => placed_of(i, generation),
        _ => None,
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) enum Named {
    Outside,
    None(u32),
    Ended,
    View(View),
}

#[cfg(feature = "diagnostics")]
pub(crate) fn named(handle: u64) -> Named {
    if !shader_slot(handle).is_some_and(|(heap, _)| !heap.samplers()) {
        return Named::Outside;
    }
    let [tag, i, generation] = read_record::<3>(handle);
    if tag != VIEW_TAG {
        return Named::None(tag);
    }
    view_at(i, generation).map_or(Named::Ended, Named::View)
}

pub(crate) fn view(handle: u64) -> Option<View> {
    if handle == 0 {
        return None;
    }
    let [tag, i, generation] = read_record::<3>(handle);
    if tag != VIEW_TAG {
        return None;
    }
    view_at(i, generation)
}

pub(crate) fn record_words(handle: u64) -> u64 {
    let [_, i, generation] = if handle == 0 { [0; 3] } else { read_record::<3>(handle) };
    u64::from(i) | u64::from(generation) << 32
}

pub(crate) fn recorded_view(&[tag, i, generation, ..]: &[u32; 8]) -> Option<View> {
    if tag == VIEW_TAG { view_at(i, generation) } else { None }
}

pub(crate) fn mip_named([tag, i, generation]: [u32; 3]) -> Option<u64> {
    (tag == VIEW_TAG && generation >> KIND_SHIFT == MIP).then(|| payload(i, generation) & ((1 << PLACED_ADDRESS_BITS) - 1))
}

pub(crate) fn constants_named([tag, i, generation]: [u32; 3]) -> Option<(u64, u32)> {
    (tag == VIEW_TAG && generation >> KIND_SHIFT == CONSTANT).then(|| constants_of(i, generation))
}

pub(crate) fn views_from(handle: u64) -> u32 {
    shader_slot(handle).filter(|(heap, _)| !heap.samplers()).map_or(0, |(heap, index)| heap.desc.count - index)
}

pub(crate) fn placed_address(i: u32, generation: u32) -> Option<u64> {
    (generation >> KIND_SHIFT == PLACED).then(|| payload(i, generation) & ((1 << PLACED_ADDRESS_BITS) - 1))
}

pub(crate) fn place_in(words: &[u32; 8]) -> Option<(u64, u32)> {
    if !is_view(words) {
        return None;
    }
    let record = Record::of(words);
    let placed = || Some((placed_address(record.i, record.generation)?, 0));
    constants_in(words).or_else(|| stage::carried_bytes(&record)).or_else(placed)
}

pub(crate) fn bytes_in(words: &[u32; 8]) -> Option<(u64, u64)> {
    let told = place_in(words).filter(|&(_, len)| len > 0).map(|(at, len)| (at, len.into()));
    told.or_else(|| host::buffer_range(&recorded_view(words)?))
}

#[derive(Clone, Copy)]
pub(crate) struct Record {
    pub(crate) i: u32,
    pub(crate) generation: u32,
    pub(crate) carried: [u32; 5],
}

impl Record {
    #[inline]
    pub(crate) fn of(&[_, i, generation, a, b, c, d, e]: &[u32; 8]) -> Self {
        Record { i, generation, carried: [a, b, c, d, e] }
    }

    #[inline]
    pub(crate) fn words(&self) -> [u32; 8] {
        let [a, b, c, d, e] = self.carried;
        [VIEW_TAG, self.i, self.generation, a, b, c, d, e]
    }
}

pub(crate) fn staged_record(handle: u64) -> Option<Record> {
    staged_words(read_record::<8>(handle))
}

#[inline]
pub(super) fn is_view(&[tag, ..]: &[u32; 8]) -> bool {
    tag == VIEW_TAG
}

#[inline]
pub(super) fn constants_in(&[_, i, generation, ..]: &[u32; 8]) -> Option<(u64, u32)> {
    (generation >> KIND_SHIFT == CONSTANT).then(|| constants_of(i, generation))
}

#[inline]
pub(super) fn words_of(record: &[u64; 4]) -> [u32; 8] {
    unsafe { std::mem::transmute::<[u64; 4], [u32; 8]>(*record) }
}

#[inline]
pub(super) fn pairs_of(words: &[u32; 8]) -> [u64; 4] {
    unsafe { std::mem::transmute::<[u32; 8], [u64; 4]>(*words) }
}

pub(super) fn staged_words(words: [u32; 8]) -> Option<Record> {
    (is_view(&words) && words[2] >> KIND_SHIFT != CONSTANT).then(|| Record::of(&words))
}

fn words<const N: usize>(desc: *const [u32; N]) -> Option<[u32; N]> {
    (!desc.is_null()).then(|| unsafe { desc.read_unaligned() })
}

pub(crate) extern "system" fn create_cbv(_: This, desc: *const [u32; 4], handle: u64) {
    let _zone = coroq_telemetry::zone_fine!("views: the title creates a view");
    if let Some([lo, hi, size, _]) = words(desc) {
        let address = frame_pages::given(u64::from(lo) | u64::from(hi) << 32, Way::Constants);
        record(handle, View::Constant(address, size));
    }
}

pub(crate) extern "system" fn create_srv(
    _: This,
    resource: This,
    desc: *const [u32; 10],
    handle: u64,
) {
    let _zone = coroq_telemetry::zone_fine!("views: the title creates a view");
    record(handle, View::Shader(resource as usize, words(desc)));
}

pub(crate) extern "system" fn create_uav(
    _: This,
    resource: This,
    counter: This,
    desc: *const [u32; 10],
    handle: u64,
) {
    let _zone = coroq_telemetry::zone_fine!("views: the title creates a view");
    let view = View::Unordered(resource as usize, counter as usize, words(desc));
    record(handle, view);
}

pub(crate) extern "system" fn create_placed_srv(
    _: This,
    resource: *const [u32; 14],
    desc: *const [u32; 16],
    handle: u64,
) {
    let _zone = coroq_telemetry::zone_fine!("views: the title creates a view");
    if let (Some(resource), Some(desc)) = (words(resource), words(desc)) {
        let (resource, desc) = placed_read(false, resource, frame_pages::placed_given(desc));
        if crate::textures::mips::is_handle(u64::from(desc[10]) | u64::from(desc[11]) << 32) {
            crate::textures::mips::view_of(&resource, &desc, handle, true);
            return;
        }
        let view = View::Placed(false, resource, desc);
        if crate::textures::events::takes(&view) {
            crate::textures::events::placed(&view);
            if handle != 0 {
                event_record(handle, view);
            }
            return;
        }
        #[cfg(feature = "diagnostics")]
        crate::textures::events::left(&view);
        placed_record(handle, &view);
    }
}

pub(crate) fn write_mip_view(handle: u64, view: View) {
    event_record(handle, view);
}

fn event_record(handle: u64, view: View) {
    let host = view.clone();
    let [i, generation] = words_for(view);
    let carried = stage::carry(&host, i, generation);
    #[cfg(feature = "diagnostics")]
    RECORDS[EVENT_WRITES].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let in_shader_heap = apart_from_makings(handle, || {
        crate::textures::events::slot_writing(handle, u64::from(generation) << 32 | u64::from(i));
        write_words(handle, i, generation, Some(carried));
    });
    if in_shader_heap {
        crate::textures::events::slot_written(handle);
    }
}

fn apart_from_makings(handle: u64, f: impl FnOnce()) -> bool {
    let Some((heap, index)) = shader_slot(handle) else {
        f();
        return false;
    };
    if let Some(host) = heap.host.get() {
        host.apart(index, f);
        return true;
    }
    let pending = heap.pending.lock().unwrap_or_else(|e| e.into_inner());
    match heap.host.get() {
        Some(host) => {
            drop(pending);
            host.apart(index, f);
        }
        None => f(),
    }
    true
}

pub(crate) extern "system" fn create_placed_uav(
    _: This,
    resource: *const [u32; 14],
    desc: *const [u32; 16],
    handle: u64,
) {
    let _zone = coroq_telemetry::zone_fine!("views: the title creates a view");
    if let (Some(resource), Some(desc)) = (words(resource), words(desc)) {
        let (resource, desc) = placed_read(true, resource, frame_pages::placed_given(desc));
        placed_record(handle, &View::Placed(true, resource, desc));
    }
}

fn placed_record(handle: u64, view: &View) {
    if handle == 0 {
        return;
    }
    let [i, generation] = words_for_placed(view);
    let carried = stage::carry(view, i, generation);
    write_words(handle, i, generation, Some(carried));
    mirror(handle, host::By::Write);
}

pub(crate) extern "system" fn create_sampler(_: This, desc: *const [u32; 13], handle: u64) {
    if let Some(desc) = words(desc) {
        record(handle, View::Sampler(desc));
    }
}

pub(crate) extern "system" fn create_sampler_x(_: This, desc: *const [u32; 27], handle: u64) {
    if let Some(desc) = words(desc) {
        record(handle, View::ConsoleSampler(desc));
    }
}

pub(crate) extern "system" fn copy_simple(_: This, count: u32, dst: u64, src: u64, kind: u32) {
    let _zone = coroq_telemetry::zone_fine!("views: the title copies views");
    let step = u64::from(increment(kind).unwrap_or(0));
    let len = u64::from(count) * step;
    if dst != 0 && src != 0 && step != 0 {
        let back = dst > src && dst < src + len;
        written_together(dst, step, u64::from(count), back, together(), |first, n| {
            let at = first * step;
            let _writing = writing(dst + at);
            unsafe { std::ptr::copy((src + at) as *const u8, (dst + at) as *mut u8, (n * step) as usize) };
        });
        for i in 0..u64::from(count) {
            mirror(dst + i * step, host::By::Write);
        }
        if kind == VIEWS_KIND {
            crate::submission::tablefill::written(dst, len);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) extern "system" fn copy(
    _: This,
    dst_ranges: u32,
    dst_starts: *const u64,
    dst_sizes: *const u32,
    src_ranges: u32,
    src_starts: *const u64,
    src_sizes: *const u32,
    kind: u32,
) {
    let _zone = coroq_telemetry::zone_fine!("views: the title copies views");
    let Some(step) = increment(kind) else {
        return;
    };
    let ranges = |n: u32, starts: *const u64, sizes: *const u32| -> Vec<(u64, u32)> {
        (0..n as usize)
            .map(|i| {
                unsafe {
                    (
                        *starts.add(i),
                        if sizes.is_null() { 1 } else { *sizes.add(i) },
                    )
                }
            })
            .collect()
    };
    if dst_starts.is_null() || src_starts.is_null() {
        return;
    }
    let src = ranges(src_ranges, src_starts, src_sizes);
    let mut dst = ranges(dst_ranges, dst_starts, dst_sizes).into_iter();
    let (mut to, mut room) = dst.next().unwrap_or((0, 0));
    for (mut from, mut left) in src {
        while left > 0 {
            while room == 0 {
                let Some(next) = dst.next() else { return };
                (to, room) = next;
            }
            let n = left.min(room);
            copy_simple(std::ptr::null(), n, to, from, kind);
            let bytes = u64::from(n) * u64::from(step);
            (to, from, room, left) = (to + bytes, from + bytes, room - n, left - n);
        }
    }
}

pub(crate) fn rtv_record(handle: u64) -> Option<RtvRecord> {
    tagged_record(handle, RTV_TAG)
}

pub(crate) fn dsv_record(handle: u64) -> Option<RtvRecord> {
    tagged_record(handle, DSV_TAG)
}

fn tagged_record(handle: u64, tag: u32) -> Option<RtvRecord> {
    if handle == 0 {
        return None;
    }
    let record = unsafe { (handle as *const RtvRecord).read_unaligned() };
    (record.tag == tag).then_some(record)
}

pub(crate) extern "system" fn create_heap(
    _: This,
    desc_ptr: *const HeapDesc,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let Some(&desc) = (unsafe { desc_ptr.as_ref() }) else {
        return E_INVALIDARG;
    };
    let Some(size) = increment(desc.kind).map(|i| u64::from(i) * u64::from(desc.count.max(1)))
    else {
        return E_INVALIDARG;
    };
    let placement = unsafe { desc_ptr.add(1).cast::<Placement>().read_unaligned() };
    let placed = placement.address != 0 && placement.size == size;
    tracing::debug!(?desc, placed, "descriptor heap: created");
    let (start, memory) = if placed {
        (placement.address, None)
    } else {
        match Memory::zeroed(size, 64) {
            Ok(memory) => (memory.address(), Some(memory)),
            Err(hr) => return hr,
        }
    };
    let visible = desc.shader_visible();
    let heap = Box::new(Heap {
        object: Object::new(&FUNCTIONS),
        desc,
        start,
        memory,
        host: std::sync::OnceLock::new(),
        pending: Default::default(),
    });
    if visible {
        let at = std::ptr::from_ref::<Heap>(&heap) as usize;
        shader_heaps_change(|heaps| heaps.push((start, start + size, at)));
    }
    object::hand_out(DESCRIPTOR_HEAP, heap, iid, &HEAP_IIDS, out)
}

extern "system" fn query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    let found = object::is(iid, &HEAP_IIDS).then_some(this);
    object::answer(DESCRIPTOR_HEAP, iid, found, out)
}
extern "system" fn release(this: This) -> u32 {
    object::release_boxed::<Heap>(this)
}
extern "system" fn desc(this: This, out: *mut HeapDesc) {
    if !out.is_null() {
        unsafe { out.write(heap(this).desc) };
    }
}
extern "system" fn start(this: This) -> u64 {
    heap(this).start
}

static FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<DESCRIPTOR_HEAP, 24>());
    f[0] = query as *const ();
    f[2] = release as *const ();
    f[7] = object::parent_device as *const ();
    f[8] = desc as *const ();
    f[9] = start as *const ();
    f[10] = start as *const ();
    Table(f)
};

#[cfg(test)]
#[test]
fn a_reader_that_waits_yields_once_or_four_times_before_it_sleeps() {
    let yields = |again: bool| (1..READ_SLEEP_AT).filter(|&tries| yields_at(tries, || again)).collect::<Vec<_>>();
    assert_eq!(yields(false), [READ_YIELD_AT]);
    assert_eq!(yields(true), [64, 80, 96, 112]);
}

#[cfg(test)]
mod stripe_tests {
    use super::*;

    #[test]
    fn eight_slots_in_a_row_share_a_counter_and_no_more() {
        const BASE: u64 = 0x1234_0000;
        let same = |a: u64, b: u64, together: u32| stripe_index(a, true, together) == stripe_index(b, true, together);
        for i in 1..8 {
            assert!(same(BASE, BASE + i * 32, TOGETHER));
            assert!(!same(BASE, BASE + i * 32, 0));
        }
        for step in [256, 2048, 4096, 1 << 17, 1 << 20] {
            assert!(!same(BASE, BASE + step, TOGETHER) && !same(BASE, BASE + step, 0));
        }
    }

    #[test]
    fn a_copy_is_cut_where_the_counter_changes_and_keeps_its_direction() {
        for (step, together) in [(32, TOGETHER), (16, TOGETHER), (128, TOGETHER), (32, 0), (128, 0)] {
            for back in [false, true] {
                for offset in 0..16 {
                    let dst = 0x1234_0007 + offset * step;
                    let counter = |slot: u64| stripe_index(dst + slot * step, true, together);
                    for count in 0..=33 {
                        let mut slots = Vec::new();
                        let mut runs = Vec::new();
                        written_together(dst, step, count, back, together, |first, n| {
                            assert!((first..first + n).all(|slot| counter(slot) == counter(first)));
                            runs.push(counter(first));
                            let run = first..first + n;
                            if back { slots.extend(run.rev()) } else { slots.extend(run) }
                        });
                        let every: Vec<_> = if back { (0..count).rev().collect() } else { (0..count).collect() };
                        assert_eq!(slots, every);
                        assert!(runs.windows(2).all(|two| two[0] != two[1]), "two runs under one counter");
                    }
                }
            }
        }
    }

    #[test]
    fn a_copy_over_its_own_source_ends_as_one_move_of_the_whole() {
        #[repr(align(256))]
        struct Slots([u8; 48 * 32]);
        for (kind, step) in [(VIEWS_KIND, 32), (SAMPLERS, 16)] {
            for (from, to) in [(13, 14), (14, 13), (3, 14), (15, 15)] {
                let mut data = Slots(std::array::from_fn(|i| (i ^ (i >> 8)) as u8));
                let (src, dst, bytes) = (from * step + 7, to * step + 7, 21 * step);
                let mut whole = data.0;
                whole.copy_within(src..src + bytes, dst);
                let base = data.0.as_mut_ptr() as u64;
                copy_simple(std::ptr::null(), 21, base + dst as u64, base + src as u64, kind);
                assert!(data.0 == whole, "{step}-byte slots from {from} to {to}");
            }
        }
    }

    #[test]
    fn readers_never_see_half_a_copied_record() {
        #[repr(align(256))]
        struct Slots([[std::sync::atomic::AtomicU32; 8]; 24]);
        let slots = Slots([const { [const { std::sync::atomic::AtomicU32::new(0) }; 8] }; 24]);
        let sources: [[[u32; 8]; 12]; 2] = [[[0; 8]; 12], [[u32::MAX; 8]; 12]];
        let base = slots.0.as_ptr() as u64;
        let handles: [u64; 12] = std::array::from_fn(|i| base + (6 + i as u64) * 32);
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    let whole = |words: &[u64; 4]| *words == [0; 4] || *words == [u64::MAX; 4];
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        let mut out = [[1; 4]; 12];
                        read_records_batch(&handles, &mut out, |&handle| handle);
                        assert!(out.iter().all(whole));
                        let [low, high] = [0, 11].map(|i| read_record::<8>(handles[i]));
                        assert!([low, high].iter().all(|words| words.iter().all(|&w| w == words[0])));
                    }
                });
            }
            for turn in 0..20_000 {
                copy_simple(std::ptr::null(), 12, handles[0], sources[turn % 2].as_ptr() as u64, VIEWS_KIND);
            }
            done.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::{HeapSnapshot, ShaderHeaps};

    #[test]
    fn refresh_reuses_storage_and_preserves_first_match_and_bounds() {
        let heaps = ShaderHeaps::default();
        let mut snapshot = HeapSnapshot::default();
        assert_eq!(heaps.find(32, &mut snapshot), None);
        heaps.change(|ranges| ranges.extend([(32, 96, 1), (64, 128, 2)]));
        assert_eq!(heaps.find(31, &mut snapshot), None);
        assert_eq!(heaps.find(32, &mut snapshot), Some(1));
        assert_eq!(heaps.find(95, &mut snapshot), Some(1));
        assert_eq!(heaps.find(96, &mut snapshot), Some(2));
        assert_eq!(heaps.find(128, &mut snapshot), None);

        let storage = snapshot.ranges.as_ptr();
        std::thread::scope(|s| {
            s.spawn(|| heaps.change(|ranges| ranges.retain(|&(_, _, at)| at != 1)));
        });
        assert_eq!(heaps.find(32, &mut snapshot), None);
        assert_eq!(heaps.find(64, &mut snapshot), Some(2));
        heaps.change(|ranges| ranges.clear());
        assert_eq!(heaps.find(64, &mut snapshot), None);
        heaps.change(|ranges| ranges.push((32, 96, 3)));
        assert_eq!(heaps.find(64, &mut snapshot), Some(3));
        assert_eq!(snapshot.ranges.as_ptr(), storage);
    }

    #[test]
    fn readers_keep_stable_ranges_and_refresh_reused_addresses() {
        let heaps = ShaderHeaps::default();
        heaps.change(|ranges| ranges.extend([(0, 32, 1), (32, 64, 2)]));
        let ready = std::sync::Barrier::new(5);
        let published = std::sync::Barrier::new(5);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let mut snapshot = HeapSnapshot::default();
                    let first = heaps.find(32, &mut snapshot);
                    ready.wait();
                    let stable = (0..1024).all(|_| heaps.find(0, &mut snapshot) == Some(1));
                    published.wait();
                    assert_eq!(first, Some(2));
                    assert!(stable);
                    assert_eq!(heaps.find(32, &mut snapshot), Some(3));
                });
            }
            ready.wait();
            for _ in 0..128 {
                heaps.change(|ranges| ranges.push((64, 96, 4)));
                heaps.change(|ranges| ranges.truncate(2));
            }
            heaps.change(|ranges| ranges.truncate(1));
            heaps.change(|ranges| ranges.push((32, 64, 3)));
            published.wait();
        });
    }

    #[test]
    fn heaps_that_are_kept_do_not_go_and_are_found_without_the_lock() {
        let (heaps, mut snapshot) = (ShaderHeaps::default(), HeapSnapshot::default());
        heaps.change(|ranges| ranges.push((0, 32, 1)));
        assert_eq!(heaps.find(0, &mut snapshot), Some(1));
        heaps.change(|ranges| ranges[0].2 = 2);
        let kept = heaps.kept(&mut snapshot);
        assert!(heaps.ranges.try_write().is_err(), "a heap can go");
        assert_eq!(snapshot.generation, heaps.generation.load(std::sync::atomic::Ordering::Relaxed));
        assert_eq!(heaps.find(0, &mut snapshot), Some(2));
        drop(kept);
        heaps.change(|ranges| ranges.clear());
        assert_eq!(heaps.find(0, &mut snapshot), None);
    }

    #[test]
    fn saturated_generation_never_reuses_a_stale_address() {
        let mut heaps = ShaderHeaps::default();
        *heaps.generation.get_mut() = u64::MAX - 1;
        let mut snapshot = HeapSnapshot::default();
        heaps.change(|ranges| ranges.push((0, 32, 1)));
        assert_eq!(heaps.find(0, &mut snapshot), Some(1));
        heaps.change(|ranges| ranges[0].2 = 2);
        assert_eq!(heaps.find(0, &mut HeapSnapshot::default()), Some(2));
        assert_eq!(heaps.find(0, &mut snapshot), Some(2));
        heaps.change(|ranges| ranges.clear());
        assert_eq!(heaps.find(0, &mut snapshot), None);
    }
}

#[cfg(test)]
mod heap_retry_tests {
    use super::{HEAP_RETRY_AFTER, test_view_heap, with_host_slot};
    use std::time::Instant;

    #[test]
    fn failed_creation_keeps_the_queued_writes_for_a_retry() {
        let heap = test_view_heap();
        let mut attempts = 0;
        for i in [3, 5] {
            with_host_slot(&heap, i, |_| panic!("no host heap yet"));
            let made = heap.host_with(Instant::now, true, |_, _| {
                attempts += 1;
                None
            });
            assert!(made.is_none());
            assert!(heap.host_after_replay().is_none());
        }
        assert_eq!(attempts, 2);
        assert_eq!(heap.pending.lock().unwrap().slots, [3, 5]);
    }

    #[test]
    fn lasting_failure_bounds_the_tries_and_the_repeated_writes() {
        let heap = test_view_heap();
        let start = Instant::now();
        let mut attempts = 0;
        for _ in 0..1024 {
            for i in [5, 6, 3] {
                with_host_slot(&heap, i, |_| unreachable!());
            }
            let made = heap.host_with(|| start, true, |_, _| {
                attempts += 1;
                None
            });
            assert!(made.is_none());
        }
        assert_eq!(attempts, 2);
        assert_eq!(heap.pending.lock().unwrap().slots, [5, 6, 3]);
        let made = heap.host_with(|| start + HEAP_RETRY_AFTER, true, |_, _| {
            attempts += 1;
            None
        });
        assert!(made.is_none());
        assert_eq!(attempts, 3);
    }

    #[test]
    fn without_retry_a_failed_creation_is_final_and_keeps_nothing() {
        let heap = test_view_heap();
        let start = Instant::now();
        let mut attempts = 0;
        with_host_slot(&heap, 4, |_| unreachable!());
        for later in [0, 1, 3600] {
            for i in [4, 7] {
                with_host_slot(&heap, i, |_| unreachable!());
            }
            let at = start + HEAP_RETRY_AFTER * later;
            let made = heap.host_with(|| at, false, |_, _| {
                attempts += 1;
                None
            });
            assert!(made.is_none());
            assert!(heap.pending.lock().unwrap().slots.is_empty());
        }
        assert_eq!(attempts, 1);
    }
}
