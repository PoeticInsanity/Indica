// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::mem::offset_of;

use crate::device::object::{
    self, ALLOCATOR, E_INVALIDARG, HRESULT, Iid, LIST, Object, S_OK, Table, This, guid,
};
use crate::host::compute_queue::copy_rows::{self, Copied};
use crate::memory::fed_heap::frame_pages::{self, Way};
use crate::raytracing::structures::one_lot;
use crate::submission::draw::drops;
use crate::submission::queue::Written;
use crate::submission::split_proof;
use crate::textures::resource::PAGEABLE_IIDS;

#[cfg(test)]
pub(crate) mod compute_tests;
#[cfg(test)]
pub(crate) mod missing_tests;
#[cfg(test)]
mod constant_rows_tests;
#[cfg(test)]
mod constants_kept_tests;
#[cfg(test)]
mod held_tests;
#[cfg(test)]
mod together_tests;
#[cfg(test)]
mod whole_tests;
pub mod notes;
#[cfg(test)]
pub(crate) mod parts_tests;
mod readback_order;
pub(crate) mod rooms;

const ALLOCATOR_IIDS: [Iid; 4] = [
    guid(
        0x6102dee4,
        0xaf59,
        0x4b09,
        [0xb9, 0x99, 0xb4, 0x4d, 0x73, 0xf0, 0x9b, 0x24],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

const LIST_IIDS: [Iid; 10] = [
    guid(
        0x7116d91c,
        0xe7e4,
        0x47ce,
        [0xb8, 0xc6, 0xec, 0x81, 0x68, 0xf4, 0x37, 0xe5],
    ),
    guid(
        0x5b160d0f,
        0xac1b,
        0x4185,
        [0x8b, 0xa8, 0xb3, 0xae, 0x42, 0xa5, 0xa4, 0x55],
    ),
    guid(
        0x553103fb,
        0x1fe7,
        0x4557,
        [0xbb, 0x38, 0x94, 0x6d, 0x7d, 0x0e, 0x7c, 0xa7],
    ),
    guid(
        0x38c3e585,
        0xff17,
        0x412c,
        [0x91, 0x50, 0x4f, 0xc6, 0xf9, 0xd7, 0x2a, 0x28],
    ),
    guid(
        0x6fda83a7,
        0xb84c,
        0x4e38,
        [0x9a, 0xc8, 0xc7, 0xbd, 0x22, 0x01, 0x6b, 0x3d],
    ),
    guid(
        0x8754318e,
        0xd3a9,
        0x4541,
        [0x98, 0xcf, 0x64, 0x5b, 0x50, 0xdc, 0x48, 0x74],
    ),
    guid(
        0x55050859,
        0x4024,
        0x474c,
        [0x98, 0xcf, 0x64, 0x5b, 0x51, 0xdc, 0x48, 0x74],
    ),
    guid(
        0xc3827890,
        0x4024,
        0x474c,
        [0x98, 0xcf, 0x64, 0x5b, 0x51, 0xdc, 0x48, 0x74],
    ),
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

#[repr(C)]
struct Allocator {
    object: Object,
    kind: u32,
}

#[repr(C)]
struct List {
    object: Object,
    kind: u32,
    put: [u64; 5],
    reserved: [u32; 64],
    graphics_root_headers: [u32; 128],
    compute_root_headers: [u32; 128],
    pipeline_shadow: [u32; 8],
    newer: [u32; 256],
    notes: Option<std::sync::Arc<notes::Notes>>,
    uploads: std::sync::Mutex<Vec<crate::tape::Room>>,
    host: Option<Box<crate::host::HostList>>,
    due: Option<Box<one_lot::Due>>,
    state: std::sync::Mutex<Box<crate::submission::draw::State>>,
    earlier: Vec<Part>,
    gate: Vec<ValueWait>,
    taken: std::sync::atomic::AtomicBool,
    worked: std::sync::atomic::AtomicBool,
    syncs: std::sync::atomic::AtomicU32,
    pristine: std::sync::atomic::AtomicBool,
    recorded: crate::diag::rested_frames::Recorded,
    compute: bool,
}

struct Part {
    waits: Vec<ValueWait>,
    host: Box<crate::host::HostList>,
}
const _: () = assert!(offset_of!(List, put) == 0x18);
const _: () = assert!(offset_of!(List, pipeline_shadow) + 32 == 0x560);

pub(crate) fn with_state(this: This, f: impl FnOnce(&crate::host::HostList, &mut crate::submission::draw::State)) {
    notes::done(this);
    let Some(list) = host_list(this) else { return crate::submission::indirect::whole::left_out() };
    if crate::host::arc::commands::units() > 0 && !crate::host::arc::commands::by_call() {
        list.list.spent().add(1);
    }
    #[cfg(feature = "diagnostics")]
    let started = std::time::Instant::now();
    let state = unsafe { &(*this.cast::<List>()).state };
    f(list, &mut state.lock().unwrap_or_else(|e| e.into_inner()));
    #[cfg(feature = "diagnostics")]
    crate::diag::copy_counts::record_list_call(started);
}

pub(crate) fn read_state(this: This, f: impl FnOnce(&crate::submission::draw::State)) {
    if host_list(this).is_some() {
        let state = unsafe { &(*this.cast::<List>()).state };
        f(&state.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

pub(crate) fn tables_done(lists: &[This]) {
    for &this in lists {
        if this.is_null() {
            continue;
        }
        let list = unsafe { &*this.cast::<List>() };
        if !waits_in(list) {
            list.pristine.store(false, std::sync::atomic::Ordering::Release);
            list.state.lock().unwrap_or_else(|e| e.into_inner()).tables_done();
        }
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn host_parts(this: This) -> Vec<usize> {
    use windows::core::Interface;
    if this.is_null() {
        return Vec::new();
    }
    let list = unsafe { &*this.cast::<List>() };
    (list.earlier.iter().map(|p| &p.host).chain(list.host.as_ref()))
        .map(|h| h.list.as_raw() as usize)
        .collect()
}

pub(crate) fn claim_or_drop(lists: &[This]) -> Option<Vec<This>> {
    let mut kept: Option<Vec<This>> = None;
    let mut dropped: Vec<This> = Vec::new();
    for (i, &this) in lists.iter().enumerate() {
        let keep = this.is_null()
            || (!dropped.contains(&this) && {
                let list = unsafe { &*this.cast::<List>() };
                crate::host::list_fence::title_lists_claim(list.earlier.iter().map(|p| &*p.host).chain(list.host.as_deref()))
            });
        match (&mut kept, keep) {
            (None, true) => {}
            (None, false) => kept = Some(lists[..i].to_vec()),
            (Some(kept), true) => kept.push(this),
            (Some(_), false) => {}
        }
        if !keep {
            dropped.push(this);
        }
    }
    if !dropped.is_empty() {
        crate::submission::indirect::whole::left_out();
    }
    kept
}

pub(crate) fn recorded<'a>(this: This) -> &'a crate::diag::rested_frames::Recorded {
    unsafe { &(*this.cast::<List>()).recorded }
}

pub(crate) fn host_list<'a>(this: This) -> Option<&'a crate::host::HostList> {
    if this.is_null() {
        return None;
    }
    #[cfg(any(test, feature = "diagnostics"))]
    notes::check(this);
    builds_first(this);
    unsafe { (*this.cast::<List>()).host.as_deref() }
}

#[inline(always)]
fn builds_first(this: This) {
    if unsafe { (*this.cast::<List>()).due.is_some() } {
        builds_due(this);
    }
}

#[cold]
fn builds_due(this: This) {
    let due = unsafe { &mut *std::ptr::addr_of_mut!((*this.cast_mut().cast::<List>()).due) };
    if let Some(due) = due.take() {
        one_lot::recorded(this, *due);
    }
}

fn one_of_ours(this: This) -> bool {
    if this.is_null() {
        return false;
    }
    let table = unsafe { this.cast::<*const ()>().read() };
    let ours = [&LIST_FUNCTIONS, &NEWER_LIST_FUNCTIONS, &notes::LIST_FUNCTIONS, &notes::NEWER_LIST_FUNCTIONS];
    ours.iter().any(|functions| table == functions.0.as_ptr().cast())
}

pub(crate) fn due<'a>(this: This) -> Option<&'a mut Option<Box<one_lot::Due>>> {
    if !one_of_ours(this) {
        return None;
    }
    notes::done(this);
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    list.host.is_some().then_some(&mut list.due)
}

pub(crate) fn with_nothing_due(this: This) {
    if one_of_ours(this) {
        notes::done(this);
        builds_first(this);
    }
}

pub(crate) fn host_lists_of<'a>(this: This) -> Vec<&'a crate::host::HostList> {
    if this.is_null() {
        return Vec::new();
    }
    let list = unsafe { &*this.cast::<List>() };
    list.earlier.iter().map(|p| &*p.host).chain(list.host.as_deref()).collect()
}

pub(crate) fn with_recording<R>(
    this: This,
    f: impl FnOnce(&crate::host::HostList, &mut crate::submission::draw::State) -> R,
) -> Option<R> {
    if !one_of_ours(this) {
        return None;
    }
    notes::done(this);
    builds_first(this);
    let list = unsafe { &*this.cast::<List>() };
    let host = list.host.as_deref()?;
    list.pristine.store(false, std::sync::atomic::Ordering::Release);
    let mut state = list.state.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(host, &mut state))
}

pub(crate) struct Detached {
    host: Box<crate::host::HostList>,
    _uploads: Vec<crate::tape::Room>,
    _state: Option<Box<crate::submission::draw::State>>,
}

impl Detached {
    pub(crate) fn host(&self) -> &crate::host::HostList {
        &self.host
    }

    pub(crate) fn slots_out(&mut self, runs: &mut Vec<crate::submission::descriptor::DynamicRun>) {
        if let Some(state) = &mut self._state {
            state.slots_out(runs);
        }
    }

    pub(crate) fn slots_of(&self, ring: u64) -> u32 {
        self._state.as_ref().map_or(0, |state| state.slots_of(ring))
    }
}

struct Idle(Box<crate::host::HostList>, u64, u64);

unsafe impl Send for Idle {}

struct IdlePool {
    lists: [Vec<Idle>; 2],
    scratch: u64,
    indirect: u64,
}

impl IdlePool {
    const fn new() -> Self {
        Self { lists: [Vec::new(), Vec::new()], scratch: 0, indirect: 0 }
    }

    fn held(&self) -> usize {
        self.lists.iter().map(Vec::len).sum()
    }
}

static IDLE: std::sync::Mutex<IdlePool> = std::sync::Mutex::new(IdlePool::new());

const IDLE_MOST: (usize, u64) = (1024, 256 << 20);

const INDIRECT_HOT_MIN: u64 = 64 << 10;

static IDLE_INDIRECT_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn idle_indirect_cap() -> u64 {
    static MB: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let asked = *MB.get_or_init(|| {
        let asked = std::env::var("COROQ_IDLE_INDIRECT_CAP_MB").ok().and_then(|v| v.trim().parse::<u64>().ok());
        tracing::info!(
            "idle lists: indirect argument buffers past {} KiB kept up to {} (COROQ_IDLE_INDIRECT_CAP_MB; \
             unset: 16 MB on a card under 10240 MB, else 32 MB; =0 keeps them all)",
            INDIRECT_HOT_MIN >> 10,
            asked.map_or_else(|| "the default".to_owned(), |mb| format!("{mb} MB"))
        );
        asked
    });
    asked
        .unwrap_or_else(|| if crate::memory::card_budget::tight_budget() { 16 } else { 32 })
        .saturating_mul(1 << 20)
}

fn over_indirect_cap(retained: u64, bytes: u64, cap: u64) -> bool {
    bytes > INDIRECT_HOT_MIN && cap != 0 && retained.saturating_add(bytes) > cap
}

pub(crate) fn idle_indirect_bytes() -> u64 {
    IDLE_INDIRECT_BYTES.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod detached_tests {
    use super::*;

    #[test]
    fn a_submission_takes_a_list_and_its_draw_state_by_their_pointers() {
        assert!(size_of::<Detached>() <= 64);
    }
}

#[cfg(test)]
mod idle_indirect_tests {
    use super::*;

    #[test]
    fn idle_list_sheds_oversized_indirect_off_lock_and_retains_64kib_hot() {
        struct Probe<'a>(&'a std::sync::Mutex<IdlePool>);
        impl Drop for Probe<'_> {
            fn drop(&mut self) {
                assert!(self.0.try_lock().is_ok());
            }
        }
        let pool = std::sync::Mutex::new(IdlePool::new());
        let cap = 16 << 20;
        pool.lock().unwrap().indirect = cap;
        let (guard, excess) = idle_for_return(&pool, 4 << 20, cap, || drop(Probe(&pool)));
        assert_eq!(excess, 0);
        drop(guard);
        pool.lock().unwrap().indirect = 0;
        for (bytes, limit, expected) in [(65536, cap, 0), (cap, cap, cap), (cap, 0, cap)] {
            let (guard, excess) = idle_for_return(&pool, bytes, limit, || panic!("unexpected release"));
            assert_eq!(excess, expected);
            assert_eq!(guard.indirect, 0);
        }
    }

    #[test]
    fn the_indirect_cap_counts_only_oversized_buffers() {
        assert!(!over_indirect_cap(0, INDIRECT_HOT_MIN, 1));
        assert!(over_indirect_cap(0, INDIRECT_HOT_MIN + 1, INDIRECT_HOT_MIN));
        assert!(!over_indirect_cap(u64::MAX, 1 << 20, 0));
        assert!(!over_indirect_cap(8 << 20, 8 << 20, 16 << 20));
        assert!(over_indirect_cap(8 << 20 | 1, 8 << 20, 16 << 20));
    }
}

fn idle_for_return(
    idle: &std::sync::Mutex<IdlePool>,
    bytes: u64,
    cap: u64,
    shed: impl FnOnce(),
) -> (std::sync::MutexGuard<'_, IdlePool>, u64) {
    let excess = if bytes > INDIRECT_HOT_MIN { bytes } else { 0 };
    if !over_indirect_cap(IDLE_INDIRECT_BYTES.load(std::sync::atomic::Ordering::Relaxed), excess, cap) {
        let guard = idle.lock().unwrap_or_else(|e| e.into_inner());
        if !over_indirect_cap(guard.indirect, excess, cap) {
            return (guard, excess);
        }
    }
    shed();
    (idle.lock().unwrap_or_else(|e| e.into_inner()), 0)
}

static SPARE_STATES: std::sync::Mutex<Vec<Box<crate::submission::draw::State>>> = std::sync::Mutex::new(Vec::new());

fn spare_state() -> Box<crate::submission::draw::State> {
    let spare = SPARE_STATES.lock().unwrap_or_else(|e| e.into_inner()).pop();
    spare.unwrap_or_else(rooms::bare)
}

fn pristine_reset() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PRISTINE_RESET")
            .ok()
            .is_none_or(|v| !["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)));
        tracing::info!(
            on,
            "command lists: a reset binds only the pipeline on a draw state that came cleared from a submission \
             and was not used since (COROQ_PRISTINE_RESET)"
        );
        on
    })
}

const SPARE_ROOMY: usize = 256;

static DETACHED_ROOM: crate::room::Room<Detached> = crate::room::Room::new(32, 2048);

pub(crate) fn spare_counts() -> [usize; 2] {
    [SPARE_STATES.lock().unwrap_or_else(|e| e.into_inner()).len(), IDLE.lock().unwrap_or_else(|e| e.into_inner()).held()]
}

fn idle_list(compute: bool) -> Option<Box<crate::host::HostList>> {
    let mut idle = IDLE.lock().unwrap_or_else(|e| e.into_inner());
    let Idle(list, bytes, excess) = idle.lists[usize::from(compute)].pop()?;
    idle.scratch -= bytes;
    if excess != 0 {
        idle.indirect -= excess;
        IDLE_INDIRECT_BYTES.store(idle.indirect, std::sync::atomic::Ordering::Relaxed);
    }
    Some(list)
}

fn fresh_list(compute: bool) -> Option<Box<crate::host::HostList>> {
    fresh_part(compute, crate::host::HostList::open)
}

fn fresh_part(compute: bool, open: fn(&crate::host::HostList)) -> Option<Box<crate::host::HostList>> {
    let list = match idle_list(compute) {
        Some(list) => {
            open(&list);
            Some(list)
        }
        None => crate::host::host().and_then(|h| h.new_title_list(true, compute).ok()).map(Box::new),
    };
    if let Some(list) = &list {
        crate::host::list_fence::title_list_opened(list, true);
    }
    list
}

fn spare_list(compute: bool) -> Option<Box<crate::host::HostList>> {
    idle_list(compute).or_else(|| crate::host::host().and_then(|h| h.new_title_list(false, compute).ok()).map(Box::new))
}

pub(crate) fn recycle(mut lists: Vec<Detached>, ran: &[usize]) {
    let ran = super::recycling::Ran::new(ran, lists.len(), super::recycling::enabled());
    for (i, Detached { host, _uploads, _state }) in lists.drain(..).enumerate() {
        if let Some(mut state) = _state {
            if state.is_bare() {
                state.lets_go();
            } else {
                state.clear();
            }
            let mut spare = SPARE_STATES.lock().unwrap_or_else(|e| e.into_inner());
            if spare.len() < IDLE_MOST.0 {
                spare.push(state);
                if let Some(deep) = spare.len().checked_sub(SPARE_ROOMY + 1) {
                    spare[deep].let_list_room_go();
                }
            }
        }
        drop(_uploads);
        if !ran.contains(i) {
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::add(crate::diag::copy_counts::C::HostListsNotRun, 1);
            continue;
        }
        let keep = crate::host::arc::commands::keep();
        if !keep && IDLE.lock().unwrap_or_else(|e| e.into_inner()).held() >= IDLE_MOST.0 {
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::add(crate::diag::copy_counts::C::HostListsOver, 1);
            continue;
        }
        host.release();
        let bytes = host.scratch_kept();
        let indirect = host.indirect_bytes();
        let cap = if indirect > INDIRECT_HOT_MIN { idle_indirect_cap() } else { 0 };
        let (mut idle, excess) = idle_for_return(&IDLE, indirect, cap, || {
            if let Some((buffer, freed)) = host.take_oversized_indirect(INDIRECT_HOT_MIN) {
                drop(buffer);
                crate::host::bind_trimmed(freed);
            }
        });
        if keep || (idle.held() < IDLE_MOST.0 && idle.scratch + bytes <= IDLE_MOST.1) {
            let of_its_type = usize::from(host.list.on_compute());
            idle.lists[of_its_type].push(Idle(host, bytes, excess));
            idle.scratch += bytes;
            if excess != 0 {
                idle.indirect += excess;
                IDLE_INDIRECT_BYTES.store(idle.indirect, std::sync::atomic::Ordering::Relaxed);
            }
        } else {
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::add(crate::diag::copy_counts::C::HostListsOver, 1);
        }
    }
    DETACHED_ROOM.give(lists);
}

fn cut(this: This, wait: ValueWait) {
    waited_at(&wait);
    if this.is_null() {
        return;
    }
    builds_first(this);
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let Some(current) = list.host.as_ref() else {
        return;
    };
    crate::submission::indirect::group::stop(current);
    if current.untouched() {
        list.gate.push(wait);
        return;
    }
    let Some(fresh) = fresh_list(list.compute) else {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!("command lists: no host list for the part after a wait; the wait moves to the part's start (said once)"));
        list.gate.push(wait);
        return;
    };
    let open = crate::submission::query::hand_over(current);
    current.close();
    static CUTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if CUTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 4 {
        tracing::debug!(parts = list.earlier.len() + 2, "command lists: a list is cut at a wait for a memory value");
    }
    if let Some(done) = list.host.replace(fresh) {
        let waits = std::mem::replace(&mut list.gate, vec![wait]);
        list.earlier.push(Part { waits, host: done });
    }
    if let Some(host) = list.host.as_ref() {
        begin_part(host, list.earlier.last());
        list.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replay(host);
        crate::submission::query::take_over(host, open);
    }
}

fn begin_part(host: &crate::host::HostList, before: Option<&Part>) {
    begin_after(host, before.map(|part| &*part.host));
}

fn begin_after(host: &crate::host::HostList, before: Option<&crate::host::HostList>) {
    if let Some(before) = before {
        host.goes_on_from(before);
    }
    if crate::submission::record_workers::wide() {
        host.list.begin_direct(crate::diag::gpu_markers::on() || crate::host::arc::traces::title_records());
    }
}

static WAITED: std::sync::Mutex<Option<std::collections::HashSet<u64>>> = std::sync::Mutex::new(None);

fn waited_at(wait: &ValueWait) {
    let (address, bytes) = wait.place();
    if address == 0 {
        return;
    }
    let mut waited = WAITED.lock().unwrap_or_else(|e| e.into_inner());
    let words = waited.get_or_insert_with(Default::default);
    for word in (address as u64 & !7..address as u64 + bytes as u64).step_by(8) {
        words.insert(word);
    }
}

fn waited(address: u64, bytes: usize) -> bool {
    waited_places().meet(address, bytes)
}

pub(crate) struct WaitedPlaces(std::sync::MutexGuard<'static, Option<std::collections::HashSet<u64>>>);

pub(crate) fn waited_places() -> WaitedPlaces {
    WaitedPlaces(WAITED.lock().unwrap_or_else(|e| e.into_inner()))
}

impl WaitedPlaces {
    pub(crate) fn meet(&self, address: u64, bytes: usize) -> bool {
        let Some(words) = self.0.as_ref() else {
            return false;
        };
        (address & !7..address + bytes as u64).step_by(8).any(|word| words.contains(&word))
    }
}

fn end_at_write(this: This, address: u64, what: Written, bytes: usize) {
    use crate::submission::queue::host_queues::{WRITE_ENDED, WRITE_JOINED, WRITE_NO_LIST, write};
    builds_first(this);
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let Some(current) = list.host.as_ref() else {
        return;
    };
    if list.gate.is_empty()
        && current.untouched()
        && let Some(last) = list.earlier.last()
        && last.host.ends_at_write()
    {
        defer_write_on(&last.host, address, what, bytes);
        write(WRITE_JOINED);
        return;
    }
    defer_write_on(current, address, what, bytes);
    let Some(fresh) = fresh_list(list.compute) else {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            tracing::warn!(
                "command lists: no host list for the part after a bottom-of-pipe write; it counts when its list has run \
                 (said once)"
            )
        });
        write(WRITE_NO_LIST);
        return;
    };
    let open = crate::submission::query::hand_over(current);
    current.end_at_write();
    current.close();
    static ENDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if ENDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 4 {
        tracing::debug!(
            parts = list.earlier.len() + 2,
            address = format_args!("{address:#x}"),
            "command lists: a host list ends at a bottom-of-pipe write a queue may wait for"
        );
    }
    if let Some(done) = list.host.replace(fresh) {
        let waits = std::mem::take(&mut list.gate);
        list.earlier.push(Part { waits, host: done });
    }
    if let Some(host) = list.host.as_ref() {
        begin_part(host, list.earlier.last());
        list.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replay(host);
        crate::submission::query::take_over(host, open);
    }
    write(WRITE_ENDED);
}

pub(crate) use notes::{Place, all_done, another_buffer_over, done_all, looked_for_at, puts_off_an_end};

pub(crate) fn cut_when_long(this: This, units: u64) {
    let limit = crate::host::arc::commands::units();
    if limit == 0 || this.is_null() {
        return;
    }
    builds_first(this);
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let Some(current) = list.host.as_ref() else {
        return;
    };
    let so_far = current.list.spent().units();
    let counted = crate::host::arc::commands::counted(units);
    if !crate::host::arc::commands::goes_on(limit, so_far, units) || current.untouched() {
        current.list.spent().add(counted);
        return;
    }
    let late = crate::host::arc::commands::parts_opened_late() && crate::submission::record_workers::wide();
    let open = if late { crate::host::HostList::open_where_written } else { crate::host::HostList::open };
    let Some(fresh) = fresh_part(list.compute, open) else {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!("command lists: no host list to go on in past the Arc unit limit (said once)"));
        current.list.spent().add(counted);
        return;
    };
    let open = crate::submission::query::hand_over(current);
    current.close();
    crate::host::arc::commands::cut_made(so_far);
    if let Some(done) = list.host.replace(fresh) {
        let waits = std::mem::take(&mut list.gate);
        list.earlier.push(Part { waits, host: done });
    }
    if let Some(host) = list.host.as_ref() {
        begin_part(host, list.earlier.last());
        list.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replay(host);
        crate::submission::query::take_over(host, open);
        host.list.spent().add(counted);
    }
}

fn cut_before(this: This, units: u64) {
    if crate::host::arc::commands::besides() {
        cut_when_long(this, units);
    }
}

fn group_clamps(this: This, kind: u32, max: u32, counted: bool, record: u64) {
    builds_first(this);
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let Some(current) = list.host.as_deref() else {
        return;
    };
    if crate::submission::indirect::group::accepting(current)
        || !list.state.lock().unwrap_or_else(|e| e.into_inner()).clamps_in_parts(kind, max, counted, record)
    {
        return;
    }
    let Some(prelude) = fresh_list(list.compute) else {
        return;
    };
    let Some(fresh) = fresh_list(list.compute) else {
        prelude.close();
        list.earlier.push(Part { waits: Vec::new(), host: prelude });
        return;
    };
    let open = crate::submission::query::hand_over(current);
    current.close();
    if let Some(done) = list.host.replace(fresh) {
        let waits = std::mem::take(&mut list.gate);
        list.earlier.push(Part { waits, host: done });
    }
    if let Some(part) = list.earlier.last() {
        prelude.goes_on_from(&part.host);
    }
    let before: *const crate::host::HostList = &*prelude;
    list.earlier.push(Part { waits: Vec::new(), host: prelude });
    if let Some(host) = list.host.as_deref() {
        begin_part(host, list.earlier.last());
        list.state.lock().unwrap_or_else(|e| e.into_inner()).replay(host);
        crate::submission::query::take_over(host, open);
        crate::submission::indirect::group::opened(host, before);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direct {
    Layout,
    Clear,
    Resolve,
    Draw,
    Query,
    Texture,
    Upscaler,
}

fn on_compute(this: This) -> bool {
    host_list(this).is_some_and(|host| host.list.on_compute())
}

pub(crate) fn direct_part(this: This, why: Direct) -> bool {
    notes::done(this);
    if !on_compute(this) {
        return true;
    }
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let Some(fresh) = fresh_list(false) else {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!(?why, "command lists: no graphics list to go on in; the call is left out (said once)"));
        return false;
    };
    let Some(done) = list.host.replace(fresh) else {
        return false;
    };
    crate::host::compute_queue::tally::direct(why);
    let open = crate::submission::query::hand_over(&done);
    done.close();
    let waits = std::mem::take(&mut list.gate);
    list.earlier.push(Part { waits, host: done });
    if let Some(host) = list.host.as_ref() {
        begin_part(host, list.earlier.last());
        list.state.lock().unwrap_or_else(|e| e.into_inner()).replay(host);
        crate::submission::query::take_over(host, open);
    }
    true
}

pub(crate) struct Between {
    apart: Box<crate::host::HostList>,
    after: Box<crate::host::HostList>,
    gone_on: std::cell::Cell<bool>,
}

impl Between {
    pub(crate) fn apart(&self) -> &crate::host::HostList {
        &self.apart
    }

    pub(crate) fn goes_on(&self, from: &crate::host::HostList, state: &mut crate::submission::draw::State) -> &crate::host::HostList {
        if !self.gone_on.replace(true) {
            self.apart.goes_on_from(from);
            begin_after(&self.after, Some(&self.apart));
            state.replay(&self.after);
        }
        &self.after
    }
}

pub(crate) fn room_between(this: This) -> Option<Between> {
    host_list(this)?;
    let apart = fresh_list(false)?;
    let Some(after) = fresh_list(false) else {
        apart.close();
        return None;
    };
    Some(Between { apart, after, gone_on: Default::default() })
}

pub(crate) fn goes_between(this: This, between: Between) {
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let Some(current) = list.host.as_deref() else { return };
    between.goes_on(current, &mut list.state.lock().unwrap_or_else(|e| e.into_inner()));
    crate::submission::indirect::group::stop(current);
    let open = crate::submission::query::hand_over(current);
    current.close();
    between.apart.close();
    crate::submission::query::take_over(&between.after, open);
    let waits = std::mem::take(&mut list.gate);
    list.earlier.extend(list.host.replace(between.after).map(|host| Part { waits, host }));
    list.earlier.push(Part { waits: Vec::new(), host: between.apart });
}

fn waits_in(list: &List) -> bool {
    !list.gate.is_empty() || list.earlier.iter().any(|p| !p.waits.is_empty())
}

pub(crate) fn cut_list(this: This) -> bool {
    if this.is_null() {
        return false;
    }
    waits_in(unsafe { &*this.cast::<List>() })
}

pub(crate) type Parts = Vec<(Vec<ValueWait>, Vec<Detached>, Vec<usize>)>;

pub(crate) fn detach_parts(lists: &[This]) -> Parts {
    let mut parts: Parts = vec![(Vec::new(), Vec::new(), Vec::new())];
    let mut seen: Vec<(This, Option<(usize, Vec<usize>)>)> = Vec::new();
    for &this in lists {
        if this.is_null() {
            continue;
        }
        if let Some((_, at)) = seen.iter().find(|(t, _)| *t == this) {
            match at {
                Some((entry, places)) if entry + 1 == parts.len() => parts[*entry].2.extend_from_slice(places),
                _ => {
                    static ONCE: std::sync::Once = std::sync::Once::new();
                    ONCE.call_once(|| {
                        tracing::warn!(
                            "command lists: a list named twice by a submission that waits for memory values runs once \
                             (said once)"
                        )
                    });
                }
            }
            continue;
        }
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        let Some(fresh) = spare_list(list.compute) else {
            continue;
        };
        let Some(host) = list.host.replace(fresh) else {
            continue;
        };
        taking(list, list.earlier.first().map_or(&host, |part| &part.host));
        let earlier = std::mem::take(&mut list.earlier);
        let gate = std::mem::take(&mut list.gate);
        let uploads = std::mem::take(&mut *list.uploads.lock().unwrap_or_else(|e| e.into_inner()));
        let spare = spare_state();
        let state = std::mem::replace(&mut *list.state.lock().unwrap_or_else(|e| e.into_inner()), spare);
        list.pristine.store(true, std::sync::atomic::Ordering::Release);
        let single = gate.is_empty() && earlier.iter().all(|part| part.waits.is_empty());
        let mut pieces: Vec<(Vec<ValueWait>, Detached)> = earlier
            .into_iter()
            .map(|part| {
                (
                    part.waits,
                    Detached {
                        host: part.host,
                        _uploads: Vec::new(),
                        _state: None,
                    },
                )
            })
            .collect();
        pieces.push((
            gate,
            Detached {
                host,
                _uploads: uploads,
                _state: Some(state),
            },
        ));
        let mut places = Vec::new();
        for (waits, detached) in pieces {
            if !waits.is_empty() {
                parts.push((waits, Vec::new(), Vec::new()));
            }
            let entry = parts.len() - 1;
            let (_, taken, order) = &mut parts[entry];
            let place = taken.len();
            order.push(place);
            taken.push(detached);
            places.push(place);
        }
        seen.push((this, single.then(|| (parts.len() - 1, places))));
    }
    parts.retain(|(_, taken, _)| !taken.is_empty());
    parts
}

fn taking(list: &List, host: &crate::host::HostList) {
    use std::sync::atomic::Ordering::Relaxed;
    let again = list.taken.swap(true, Relaxed);
    if !again {
        list.worked.store(!host.untouched(), Relaxed);
    }
    host.mark(crate::host::Repeat {
        syncs: list.syncs.load(Relaxed) > 0,
        again,
        worked: again && list.worked.load(Relaxed),
    });
}

pub(crate) fn detach(lists: &[This]) -> (Vec<Detached>, Vec<usize>) {
    let mut taken: Vec<Detached> = DETACHED_ROOM.take(lists.len());
    let mut seen: Vec<(This, Vec<usize>)> = Vec::new();
    let mut order = Vec::new();
    for &this in lists {
        if this.is_null() {
            continue;
        }
        if let Some((_, places)) = seen.iter().find(|(t, _)| *t == this) {
            order.extend_from_slice(places);
            continue;
        }
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        let Some(fresh) = spare_list(list.compute) else {
            continue;
        };
        let Some(host) = list.host.replace(fresh) else {
            continue;
        };
        taking(list, list.earlier.first().map_or(&host, |part| &part.host));
        let earlier = std::mem::take(&mut list.earlier);
        let uploads = std::mem::take(&mut *list.uploads.lock().unwrap_or_else(|e| e.into_inner()));
        let spare = spare_state();
        let state = std::mem::replace(&mut *list.state.lock().unwrap_or_else(|e| e.into_inner()), spare);
        list.pristine.store(true, std::sync::atomic::Ordering::Release);
        let mut places = Vec::with_capacity(earlier.len() + 1);
        for part in earlier {
            places.push(taken.len());
            taken.push(Detached {
                host: part.host,
                _uploads: Vec::new(),
                _state: None,
            });
        }
        places.push(taken.len());
        taken.push(Detached {
            host,
            _uploads: uploads,
            _state: Some(state),
        });
        order.extend_from_slice(&places);
        seen.push((this, places));
    }
    (taken, order)
}

pub(crate) extern "system" fn create_allocator(
    _: This,
    kind: u32,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let allocator = Box::new(Allocator {
        object: Object::new(&ALLOCATOR_FUNCTIONS),
        kind,
    });
    object::hand_out(ALLOCATOR, allocator, iid, &ALLOCATOR_IIDS, out)
}

pub(crate) extern "system" fn create_list(
    _: This,
    _nodes: u32,
    kind: u32,
    allocator: This,
    pipeline: This,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    new_list(kind, allocator, pipeline, iid, out)
}

#[repr(C)]
#[derive(Debug)]
pub(crate) struct ListDesc {
    kind: u32,
    flags: u32,
    nodes: u32,
    barrier_batch: u32,
}

pub(crate) extern "system" fn create_list_x(
    _: This,
    desc: *const ListDesc,
    allocator: This,
    pipeline: This,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    tracing::debug!(?desc, "command lists: console command list made");
    new_list(desc.kind, allocator, pipeline, iid, out)
}

fn new_list(
    kind: u32,
    allocator: This,
    pipeline: This,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    if allocator.is_null() {
        return E_INVALIDARG;
    }
    tracing::debug!(kind, "command lists: made");
    let host = crate::host::host();
    let compute = kind == 2 && crate::host::compute_queue::asynchronous();
    let notes = notes::made();
    let list = Box::new(List {
        object: Object::new(match (crate::device::title_device::newer(), notes.is_some()) {
            (true, false) => &NEWER_LIST_FUNCTIONS,
            (false, false) => &LIST_FUNCTIONS,
            (true, true) => &notes::NEWER_LIST_FUNCTIONS,
            (false, true) => &notes::LIST_FUNCTIONS,
        }),
        kind,
        put: [0; 5],
        reserved: [0; 64],
        graphics_root_headers: [0; 128],
        compute_root_headers: [0; 128],
        pipeline_shadow: [0; 8],
        newer: [0; 256],
        notes,
        uploads: Default::default(),
        host: host.and_then(|h| match h.new_title_list(true, compute) {
            Ok(list) => {
                crate::host::list_fence::title_list_opened(&list, false);
                if kind == 2 {
                    list.list.begin(crate::diag::gpu_markers::on() || crate::host::arc::traces::title_records());
                } else {
                    list.list.begin_direct(crate::diag::gpu_markers::on() || crate::host::arc::traces::title_records());
                }
                Some(Box::new(list))
            }
            Err(e) => {
                tracing::warn!(error = %e, "command lists: no host command list");
                None
            }
        }),
        state: {
            let mut state = crate::submission::draw::State::default();
            state.begin_effects();
            state.set_pipeline(pipeline);
            std::sync::Mutex::new(Box::new(state))
        },
        earlier: Vec::new(),
        gate: Vec::new(),
        taken: std::sync::atomic::AtomicBool::new(false),
        worked: std::sync::atomic::AtomicBool::new(false),
        syncs: std::sync::atomic::AtomicU32::new(0),
        pristine: std::sync::atomic::AtomicBool::new(false),
        recorded: Default::default(),
        compute,
        due: None,
    });
    notes::belongs(&list);
    object::hand_out(LIST, list, iid, &LIST_IIDS, out)
}

extern "system" fn allocator_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    let found = object::is(iid, &ALLOCATOR_IIDS).then_some(this);
    object::answer(ALLOCATOR, iid, found, out)
}
extern "system" fn allocator_release(this: This) -> u32 {
    object::release_boxed::<Allocator>(this)
}
extern "system" fn allocator_reset(_: This) -> HRESULT {
    S_OK
}

extern "system" fn list_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    object::answer(LIST, iid, object::is(iid, &LIST_IIDS).then_some(this), out)
}
extern "system" fn list_release(this: This) -> u32 {
    object::release_boxed_held::<List, _>(this, || notes::gone(this))
}
extern "system" fn list_type(this: This) -> u32 {
    unsafe { (*this.cast::<List>()).kind }
}
extern "system" fn close(this: This) -> HRESULT {
    let _zone = coroq_telemetry::zone!("list: close");
    frame_pages::landed();
    if unsafe { (*this.cast::<List>()).notes.is_none() } {
        recorded(this).closed();
    }
    if crate::submission::draw::depth_again::on() {
        with_state(this, |host, state| state.depth_map_at_close(host));
    }
    if let Some(host) = host_list(this) {
        host.close_to_be_sent();
        crate::host::list_fence::title_list_closed_empty(host);
        rooms::closed(unsafe { &(*this.cast::<List>()).state });
    }
    S_OK
}
extern "system" fn reset(this: This, allocator: This, pipeline: This) -> HRESULT {
    if allocator.is_null() {
        return E_INVALIDARG;
    }
    emptied(this);
    opened(this, pipeline, true);
    S_OK
}

fn emptied(this: This) {
    coroq_telemetry::title_thread_name("title: records lists");
    let _zone = coroq_telemetry::zone!("list: reset");
    crate::presentation::framegen::dlssfg::discard_recording(this);
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    list.recorded.opened();
    list.due = None;
    list.uploads.lock().unwrap_or_else(|e| e.into_inner()).clear();
    list.earlier.clear();
    list.gate.clear();
    list.taken.store(false, std::sync::atomic::Ordering::Relaxed);
    list.worked.store(false, std::sync::atomic::Ordering::Relaxed);
    list.syncs.store(0, std::sync::atomic::Ordering::Relaxed);
}

fn opened(this: This, pipeline: This, fenced: bool) {
    let _zone = coroq_telemetry::zone!("list: open");
    let pristine = {
        let list = unsafe { &*this.cast::<List>() };
        let fresh = list.pristine.swap(false, std::sync::atomic::Ordering::AcqRel);
        (rooms::opened(&list.state) || fresh) && pristine_reset()
    };
    with_state(this, |host, state| {
        host.reset();
        if fenced {
            crate::host::list_fence::title_list_opened(host, false);
        }
        if list_type(this) == 2 {
            host.list.begin(crate::diag::gpu_markers::on() || crate::host::arc::traces::title_records());
        } else {
            host.list.begin_direct(crate::diag::gpu_markers::on() || crate::host::arc::traces::title_records());
        }
        host.list.marked(|| crate::diag::card_time::own(host, crate::diag::card_time::GUEST_LIST_OPENING));
        if pristine {
            state.begin_effects();
            state.set_pipeline(pipeline);
        } else {
            state.reset(pipeline);
        }
    });
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Barrier {
    kind: u32,
    flags: u32,
    first: This,
    second: u64,
    last: u64,
}

enum LegacyOperand {
    Global,
    Copy(std::sync::Arc<crate::textures::resource::HostTexture>),
    Twin(std::sync::Arc<crate::textures::resource::Twin>),
}

impl LegacyOperand {
    fn resolve(resource: This, uav: bool) -> Option<Self> {
        if resource.is_null() {
            return Some(Self::Global);
        }
        let made = if uav {
            crate::textures::resource::host_side(resource)
        } else {
            crate::textures::resource::made_side(resource)
        };
        let Some((copy, twin)) = made else {
            return crate::textures::resource::buffer_bytes(resource).is_none().then_some(Self::Global);
        };
        if uav && let Some(twin) = twin {
            return Some(Self::Twin(twin));
        }
        Some(if copy.rest().is_some() {
            Self::Copy(copy)
        } else {
            Self::Global
        })
    }

    fn hold(self, list: &crate::host::HostList) -> This {
        use windows::core::Interface;
        match self {
            Self::Global => std::ptr::null(),
            Self::Copy(copy) => {
                let ptr = copy.texture.as_raw();
                list.hold(Box::new(copy));
                ptr.cast()
            }
            Self::Twin(twin) => {
                list.holds_twin(&twin);
                twin.colour.texture.as_raw().cast()
            }
        }
    }
}

fn legacy_barrier<T>(
    b: &Barrier,
    resolve: impl Fn(This, bool) -> Option<T>,
    mut hold: impl FnMut(T) -> This,
) -> Option<Barrier> {
    match b.kind {
        1 => {
            let before = resolve(b.first, false)?;
            let after = resolve(b.second as This, false)?;
            Some(Barrier {
                first: hold(before),
                second: hold(after) as u64,
                ..*b
            })
        }
        2 => Some(Barrier {
            first: hold(resolve(b.first, true)?),
            ..*b
        }),
        _ => None,
    }
}

fn host_barrier(list: &crate::host::HostList, b: &Barrier) -> Option<Barrier> {
    match b.kind {
        0 => {
            const BEGIN_ONLY: u32 = 1;
            if b.flags & BEGIN_ONLY != 0 {
                return None;
            }
            if crate::textures::resource::host_side(b.first).is_some() {
                let (subresource, before) = (b.second as u32, (b.second >> 32) as u32);
                crate::submission::barriers::title_transition(list, b.first as usize, subresource, before, b.last as u32);
            }
            None
        }
        _ => legacy_barrier(b, LegacyOperand::resolve, |operand| operand.hold(list)),
    }
}

impl Barrier {
    fn moves(&self) -> Option<(usize, u32, [u32; 2])> {
        const BEGIN_ONLY: u32 = 1;
        match self.kind {
            0 if self.flags & BEGIN_ONLY != 0 => None,
            0 => Some((self.first as usize, self.second as u32, [(self.second >> 32) as u32, self.last as u32])),
            kind => Some((0, u32::MAX, [kind, 2])),
        }
    }
}

const UAV_BARRIER: Barrier = Barrier {
    kind: 2,
    flags: 0,
    first: std::ptr::null(),
    second: 0,
    last: 0,
};

fn moves_graphics_state(b: &Barrier) -> bool {
    use crate::submission::barriers::{compute_side::takes_graphics, state_layout};
    b.kind == 0 && takes_graphics(b.first, [(b.second >> 32) as u32, b.last as u32].map(state_layout))
}

fn orders_buffers(b: &Barrier) -> bool {
    let of_a_buffer = || crate::textures::resource::buffer_bytes(b.first).is_some();
    match b.kind {
        0 => of_a_buffer(),
        2 => b.first.is_null() || of_a_buffer(),
        _ => false,
    }
}

fn barriers_after_the_builds(this: This, count: u32, barriers: *const Barrier) -> bool {
    if this.is_null() || barriers.is_null() {
        return false;
    }
    let Some(due) = (unsafe { &mut *this.cast_mut().cast::<List>() }).due.as_deref_mut() else { return false };
    let barriers = unsafe { std::slice::from_raw_parts(barriers, count as usize) };
    if !barriers.iter().all(orders_buffers) {
        return false;
    }
    split_proof::transitions(this, || barriers.iter().filter_map(Barrier::moves));
    due.then_waits();
    true
}

extern "system" fn barrier(this: This, count: u32, barriers: *const Barrier) -> u32 {
    let _zone = coroq_telemetry::zone_fine!("list: barrier");
    if barriers_after_the_builds(this, count, barriers) {
        return 0;
    }
    if on_compute(this)
        && !barriers.is_null()
        && unsafe { std::slice::from_raw_parts(barriers, count as usize) }.iter().any(moves_graphics_state)
    {
        direct_part(this, Direct::Layout);
    }
    cut_before(this, crate::host::arc::commands::barriers(count as usize));
    if let Some(list) = host_list(this)
        && !barriers.is_null()
    {
        let barriers = unsafe { std::slice::from_raw_parts(barriers, count as usize) };
        split_proof::transitions(this, || barriers.iter().filter_map(Barrier::moves));
        let mut host: Vec<Barrier> = barriers
            .iter()
            .filter_map(|b| host_barrier(list, b))
            .collect();
        if barriers.iter().any(|b| {
            b.kind != 1 && !b.first.is_null() && crate::textures::resource::buffer_bytes(b.first).is_some()
        }) {
            host.push(UAV_BARRIER);
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::add(crate::diag::copy_counts::C::WaitsForBuffers, 1);
        }
        if !host.is_empty() {
            #[cfg(feature = "diagnostics")]
            crate::submission::barriers::other_barrier(list);
            use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER;
            const _: () = assert!(size_of::<Barrier>() == size_of::<D3D12_RESOURCE_BARRIER>());
            let host = unsafe {
                std::slice::from_raw_parts(
                    host.as_ptr().cast::<D3D12_RESOURCE_BARRIER>(),
                    host.len(),
                )
            };
            list.list.resource_barriers(host);
        }
    }
    0
}

#[cfg_attr(feature = "diagnostics", track_caller)]
pub(crate) fn uses(list: &crate::host::HostList, resource: This, state: u32) {
    let touch = crate::memory::alias_pool::rules::Touch::of_state(state);
    if let Some((copy, _)) = crate::memory::alias_pool::rules::touching(touch, || crate::textures::resource::host_side(resource)) {
        list.uses(resource, &copy, state);
    }
}

const COPY_DEST: u32 = 0x400;
const COPY_SOURCE: u32 = 0x800;

fn buffer_range(buffer: This, offset: u64, len: u64) -> Option<*mut u8> {
    let (data, size) = crate::textures::resource::buffer_bytes(buffer)?;
    let end = offset.checked_add(len)?;
    if end > size {
        tracing::warn!(offset, len, size, "copies: a range reaches outside its buffer");
        return None;
    }
    Some(unsafe { data.add(offset as usize) })
}

fn copy_owned(list: &crate::host::HostList, dst: u64, src: u64, len: u64) -> bool {
    let n = len as usize;
    if crate::raytracing::rested::asked() {
        crate::raytracing::rested::copied(dst, src, len);
    }
    crate::memory::buffer_objects::destination(dst as usize, n);
    let owned_side = crate::memory::regions::owned(dst as usize, n)
        || crate::memory::regions::owned(src as usize, n)
        || crate::memory::fed_heap::holds(dst, len)
        || crate::memory::fed_heap::holds(src, len)
        || crate::memory::streamed::card_pieces::holds(dst, len)
        || crate::memory::streamed::card_pieces::holds(src, len);
    if len == 0 || !(owned_side || crate::memory::buffer_objects::in_one(src as usize, n)) {
        if len > 0 && (crate::memory::regions::touches_taken(dst as usize, n) || crate::memory::regions::touches_taken(src as usize, n)) {
            crate::memory::regions::refused(crate::memory::regions::Refused::CopyPart, dst as usize, n);
        }
        return false;
    }
    let (Some(from), Some(to), Some(host)) =
        (crate::memory::shadow::find(src, len), crate::memory::shadow::find(dst, len), crate::host::host())
    else {
        if !owned_side {
            return false;
        }
        crate::memory::regions::refused(crate::memory::regions::Refused::Copy, dst as usize, n);
        return true;
    };
    if from.left(src) < len || to.left(dst) < len {
        if !owned_side {
            return false;
        }
        crate::memory::regions::refused(crate::memory::regions::Refused::Copy, dst as usize, n);
        return true;
    }
    #[cfg(feature = "diagnostics")]
    if owned_side {
        crate::memory::regions::on_card(dst as usize, src as usize, n);
        list.note_op(|| format!("title copy {src:#x} -> {dst:#x} ({len:#x} bytes) on the card, memory the GPU owns"));
    } else {
        list.note_op(|| format!("title copy {src:#x} -> {dst:#x} ({len:#x} bytes) on the card, from a buffer object's copy"));
    }
    if !copied_on_the_card(list, host, [(&to, dst), (&from, src)], len) {
        crate::memory::regions::refused(crate::memory::regions::Refused::Copy, dst as usize, n);
    }
    true
}

type OnTheCard<'a> = (&'a std::sync::Arc<crate::memory::shadow::Shadow>, u64);

pub(crate) fn copied_on_the_card(
    list: &crate::host::HostList,
    host: &crate::host::Host,
    [(to, dst), (from, src)]: [OnTheCard<'_>; 2],
    len: u64,
) -> bool {
    use crate::diag::refresh_asks::{Ask, Who};
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE};
    from.refresh(list, src, len, Ask::sized(Who::CopySource, len));
    list.follows_a_read(from);
    to.refresh(list, dst, len, Ask::sized(Who::CopyDest, len));
    to.gpu_writes(list, dst, len);
    list.copies_into(&to.buffer);
    list.note_copied(src, len);
    let (at, into) = (from.offset(src), to.offset(dst));
    if !std::sync::Arc::ptr_eq(from, to) {
        copied_at_once(list, &Copied { to: (&to.buffer, into), from: (&from.buffer, at), title: [dst, src], bytes: len });
        return true;
    }
    crate::submission::barriers::wait(list, crate::submission::barriers::Wait::CopyBefore);
    let Some(through) = transient_copy_buffer(host, len) else { return false };
    crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_BUFFER_COPIES);
    list.list.copy_buffer(&through, 0, &from.buffer, at, len);
    list.list.transition_buffer(&through, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
    crate::submission::barriers::wait(list, crate::submission::barriers::Wait::CopyBetween);
    crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_BUFFER_COPIES);
    list.list.copy_buffer(&to.buffer, into, &through, 0, len);
    list.keep(&through);
    crate::submission::barriers::wait(list, crate::submission::barriers::Wait::CopyAfter);
    true
}

pub(crate) fn copied_at_once(list: &crate::host::HostList, copy: &Copied) {
    use crate::submission::barriers::{Wait, wait};
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST};
    let rows = copy_rows::asked();
    if rows && list.list.copy_joins(copy, Wait::CopyAfter.as_barrier()) {
        #[cfg(feature = "diagnostics")]
        list.note_op(|| "  in the row of the copy before it: no wait between them".to_owned());
        return;
    }
    let ((to, into), (from, at)) = (copy.to, copy.from);
    wait(list, Wait::CopyBefore);
    crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_BUFFER_COPIES);
    list.list.copy_buffer(to, into, from, at, copy.bytes);
    list.list.transition_buffer(to, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON);
    wait(list, Wait::CopyAfter);
    if rows {
        list.list.copy_begins(copy);
    }
}

extern "system" fn copy_buffer_region(
    this: This,
    dst: This,
    dst_offset: u64,
    src: This,
    src_offset: u64,
    len: u64,
) {
    let _zone = coroq_telemetry::zone_fine!("list: copy buffer region");
    split_proof::plain(this, split_proof::COPY, || [(0, dst as u64), (0, src as u64), (0, len + 1)]);
    if size_after_the_builds(this, (dst, dst_offset), (src, src_offset), len) {
        return;
    }
    cut_before(this, crate::host::arc::commands::COPY);
    if let Some(list) = host_list(this)
        && let Some(to) = buffer_range(dst, dst_offset, len)
        && let Some(from) = buffer_range(src, src_offset, len)
    {
        copied(list, to, from, len);
    }
}

pub(crate) fn copied(list: &crate::host::HostList, to: *mut u8, from: *mut u8, len: u64) {
    crate::diag::sky_watch::copied(to as u64, from as u64, len);
    if !crate::raytracing::structures::size_copied(list, to as usize, from as usize, len)
        && !copy_owned(list, to as u64, from as u64, len)
    {
        list.defer_copy(to, from, len as usize, crate::host::StepFrom::CopyRegion);
    }
}

fn size_after_the_builds(this: This, dst: (This, u64), src: (This, u64), len: u64) -> bool {
    if this.is_null() || len != one_lot::SIZE {
        return false;
    }
    let Some(due) = (unsafe { &mut *this.cast_mut().cast::<List>() }).due.as_deref_mut() else { return false };
    let [to, from] = [dst, src].map(|(buffer, offset)| buffer_range(buffer, offset, len));
    to.zip(from).is_some_and(|(to, from)| due.then_copies(to, from))
}

fn unlike(dst: This, src: This) -> bool {
    let unlike = crate::textures::resource::stands_in(dst) != crate::textures::resource::stands_in(src);
    if unlike {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            tracing::warn!(?dst, ?src, "copies: a copy between a stand-in target and title-format texels skipped (said once)")
        });
    }
    unlike
}

fn rests_in_graphics_state(resource: This) -> bool {
    crate::textures::resource::host_copy(resource)
        .and_then(|copy| copy.rest())
        .is_some_and(|rest| crate::host::compute_state(rest) != rest)
}

fn direct_for_textures(this: This, resources: [This; 2]) {
    if on_compute(this) && resources.into_iter().any(rests_in_graphics_state) {
        direct_part(this, Direct::Texture);
    }
}

extern "system" fn copy_resource(this: This, dst: This, src: This) {
    split_proof::plain(this, split_proof::COPY, || [(dst as usize, dst as u64), (src as usize, src as u64), (0, 1)]);
    let _zone = coroq_telemetry::zone_fine!("list: copy resource");
    direct_for_textures(this, [dst, src]);
    cut_before(this, crate::host::arc::commands::COPY);
    let Some(list) = host_list(this) else {
        return;
    };
    if let (Some(to), Some(from)) = (
        crate::textures::resource::host_resource(dst),
        crate::textures::resource::host_resource(src),
    ) {
        if windows::core::Interface::as_raw(to) == windows::core::Interface::as_raw(from) || unlike(dst, src) {
            return;
        }
        #[cfg(feature = "diagnostics")]
        if crate::textures::host_copies::title_written(from) {
            crate::textures::host_copies::used(src);
        }
        uses(list, dst, COPY_DEST);
        uses(list, src, COPY_SOURCE);
        crate::textures::host_copies::host_written(dst);
        #[cfg(feature = "diagnostics")]
        list.note_op(|| format!("copy resource {src:?} to {dst:?}"));
        list.list.guard_sensitive([windows::core::Interface::as_raw(to)]);
        let (to, from) = (to.clone(), from.clone());
        crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_TEXTURE_COPIES);
        let _once = crate::host::middle::onto_what_is_filled_once(list, dst);
        list.list.call(move |l| unsafe { l.CopyResource(&to, &from) });
    } else if let (Some((to, a)), Some((from, b))) = (
        crate::textures::resource::buffer_bytes(dst),
        crate::textures::resource::buffer_bytes(src),
    ) && !copy_owned(list, to as u64, from as u64, a.min(b))
    {
        list.defer_copy(to, from, a.min(b) as usize, crate::host::StepFrom::CopyResource);
    }
}

extern "system" fn copy_resource_x(this: This, dst: This, src: This, _flags: u32) {
    copy_resource(this, dst, src);
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CopyLocation {
    resource: This,
    kind: u32,
    footprint: crate::textures::resource::PlacedFootprint,
}

fn copy_location_subresource(location: &CopyLocation) -> Option<u32> {
    (location.kind == 0).then_some(location.footprint.offset as u32)
}

fn same_subresource_copy_conflicts(
    dst_subresource: u32,
    src_subresource: u32,
    x: u32,
    y: u32,
    z: u32,
    source_box: Option<[u32; 6]>,
) -> bool {
    if dst_subresource != src_subresource {
        return false;
    }
    let Some([left, top, front, right, bottom, back]) = source_box else {
        return true;
    };
    if left >= right || top >= bottom || front >= back {
        return true;
    }
    let overlaps = |src_min: u32, src_max: u32, dst_min: u32| {
        let dst_max = u64::from(dst_min) + u64::from(src_max - src_min);
        u64::from(src_min) < dst_max && u64::from(dst_min) < u64::from(src_max)
    };
    overlaps(left, right, x) && overlaps(top, bottom, y) && overlaps(front, back, z)
}

fn rows_read_now(dst: *const CopyLocation, src: *const CopyLocation) -> bool {
    const FOOTPRINT: u32 = 1;
    let (Some(dst), Some(src)) = (unsafe { (dst.as_ref(), src.as_ref()) }) else {
        return false;
    };
    src.kind == FOOTPRINT && crate::textures::hair_tables::read_at_recording(dst.kind == FOOTPRINT, dst.resource as usize)
}

extern "system" fn copy_texture_region(
    this: This,
    dst: *const CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: *const CopyLocation,
    source_box: *const [u32; 6],
) {
    split_proof::plain(this, split_proof::COPY, || {
        let of = |l: *const CopyLocation| unsafe { l.as_ref() }.map_or(std::ptr::null(), |l| l.resource) as usize;
        [(of(dst), of(dst) as u64), (of(src), of(src) as u64), (0, 1)]
    });
    let _zone = coroq_telemetry::zone_fine!("list: copy texture region");
    use windows::Win32::Graphics::Direct3D12::{D3D12_BOX, D3D12_TEXTURE_COPY_LOCATION};
    use windows::core::Interface;
    const FOOTPRINT: u32 = 1;
    if let (Some(dst), Some(src)) = unsafe { (dst.as_ref(), src.as_ref()) } {
        direct_for_textures(this, [dst.resource, src.resource]);
    }
    cut_before(this, crate::host::arc::commands::COPY);
    let (Some(list), Some(&dst), Some(&src)) = (host_list(this), unsafe { dst.as_ref() }, unsafe {
        src.as_ref()
    }) else {
        return;
    };
    let Some(to) = crate::textures::resource::host_resource(dst.resource) else {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let made = read_back(list, dst, x, y, z, src, source_box);
        if n <= 16 || n.is_multiple_of(4096) || made.is_err() {
            static REFUSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            if made.is_err() && REFUSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 16 {
                return;
            }
            let source = crate::textures::resource::host_resource(src.resource).map(|r| {
                let d = unsafe { r.GetDesc() };
                format!("{}x{} f{} mips {}", d.Width, d.Height, d.Format.0, d.MipLevels)
            });
            tracing::debug!(
                copies = n,
                made = ?made,
                source = ?source,
                source_kind = src.kind,
                destination_kind = dst.kind,
                destination_offset = dst.footprint.offset,
                destination_bytes = ?dst.footprint.bytes(),
                "copies: a texture to buffer copy (a read back)"
            );
        }
        return;
    };
    if unlike(dst.resource, src.resource) {
        return;
    }
    let mut from = src;
    let mut from_the_card = false;
    let _upload;
    #[cfg(feature = "diagnostics")]
    let mut read = None;
    if src.kind == FOOTPRINT {
        let (Some(host), Some(bytes)) = (crate::host::host(), src.footprint.bytes()) else {
            return;
        };
        let Some(data) = buffer_range(src.resource, src.footprint.offset, bytes) else {
            return;
        };
        let (buffer, offset) = if crate::memory::regions::owned(data as usize, bytes as usize) {
            let Some(placed) = owned_footprint_source(list, host, data as u64, bytes) else {
                return;
            };
            from_the_card = true;
            placed
        } else {
            let Some(source) = list.footprint_source(host, bytes, src.footprint.row_pitch()) else {
                return;
            };
            if crate::textures::hair_tables::read_at_recording(dst.kind == FOOTPRINT, dst.resource as usize) {
                list.fill_now(source.data, data, bytes as usize, crate::host::StepFrom::FillFootprint);
            } else {
                list.defer_fill(source.data, data, bytes as usize, crate::host::StepFrom::FillFootprint);
            }
            (source.buffer, source.offset)
        };
        from.resource = buffer.as_raw().cast_const().cast();
        from.footprint.offset = offset;
        #[cfg(feature = "diagnostics")]
        {
            read = Some((unsafe { buffer.GetGPUVirtualAddress() } + offset, bytes));
        }
        _upload = buffer;
    } else {
        let Some(texture) = crate::textures::resource::host_resource(src.resource) else {
            return;
        };
        if to.as_raw() == texture.as_raw()
            && let (Some(dst_sub), Some(src_sub)) = (copy_location_subresource(&dst), copy_location_subresource(&src))
            && same_subresource_copy_conflicts(dst_sub, src_sub, x, y, z, unsafe { source_box.as_ref() }.copied())
        {
            return;
        }
        #[cfg(feature = "diagnostics")]
        if crate::textures::host_copies::title_written(texture) {
            crate::textures::host_copies::used(src.resource);
        }
        uses(list, src.resource, COPY_SOURCE);
        from.resource = texture.as_raw().cast_const().cast();
    }
    uses(list, dst.resource, COPY_DEST);
    crate::textures::host_copies::host_written(dst.resource);
    let mut to_location = dst;
    to_location.resource = to.as_raw().cast_const().cast();
    let host_box = (!source_box.is_null()).then(|| source_box.cast::<D3D12_BOX>());
    #[cfg(feature = "diagnostics")]
    {
        let text = || {
            let (d, b) = unsafe { (to.GetDesc(), host_box.map(|b| *b)) };
            format!(
                "copy to {:?} {}x{} f{} sub/kind {} at {x},{y},{z} from {:?} kind {} footprint {:?} box {b:?}",
                dst.resource,
                d.Width,
                d.Height,
                d.Format.0,
                dst.kind,
                src.resource,
                src.kind,
                (src.kind == FOOTPRINT).then_some(src.footprint)
            )
        };
        match read {
            Some(range) => list.note_read(text, range),
            None => list.note_op(text),
        }
    }
    const _: () = {
        assert!(size_of::<CopyLocation>() == size_of::<D3D12_TEXTURE_COPY_LOCATION>());
        assert!(std::mem::offset_of!(CopyLocation, footprint) == std::mem::offset_of!(D3D12_TEXTURE_COPY_LOCATION, Anonymous));
        assert!(size_of::<[u32; 6]>() == size_of::<D3D12_BOX>());
    };
    crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_TEXTURE_COPIES);
    let _once = crate::host::middle::onto_what_is_filled_once(list, dst.resource);
    unsafe { list.list.copy_texture((&raw const to_location).cast(), [x, y, z], (&raw const from).cast(), host_box) };
    if from_the_card {
        crate::submission::barriers::wait(list, crate::submission::barriers::Wait::CopyAfter);
        copied_from_the_card(to);
    }
}

fn copied_from_the_card(to: &windows::Win32::Graphics::Direct3D12::ID3D12Resource) {
    static COPIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let copies = COPIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if copies <= 32 || copies.is_power_of_two() {
        let of = unsafe { to.GetDesc() };
        tracing::info!(
            target: "coroq_gpu::host",
            copies,
            "copies: a texture of {}x{}x{}, format {}, filled from a buffer the graphics card writes; what writes that buffer next waits \
             for the copy (the first 32, then each power of two)",
            of.Width,
            of.Height,
            of.DepthOrArraySize,
            of.Format.0
        );
    }
}

fn owned_footprint_source(
    list: &crate::host::HostList,
    host: &crate::host::Host,
    data: u64,
    bytes: u64,
) -> Option<(windows::Win32::Graphics::Direct3D12::ID3D12Resource, u64)> {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT,
    };
    let Some(shadow) = crate::memory::shadow::find(data, bytes).filter(|s| s.left(data) >= bytes) else {
        crate::memory::regions::refused(crate::memory::regions::Refused::Copy, data as usize, bytes as usize);
        return None;
    };
    shadow.refresh(list, data, bytes, crate::diag::refresh_asks::Ask::sized(crate::diag::refresh_asks::Who::CopySource, bytes));
    #[cfg(feature = "diagnostics")]
    crate::memory::regions::on_card(0, data as usize, bytes as usize);
    let at = shadow.offset(data);
    crate::submission::barriers::wait(list, crate::submission::barriers::Wait::CopyBefore);
    if at.is_multiple_of(u64::from(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT)) {
        return Some((shadow.buffer.clone(), at));
    }
    let Some(through) = transient_copy_buffer(host, bytes) else {
        crate::memory::regions::refused(crate::memory::regions::Refused::Copy, data as usize, bytes as usize);
        return None;
    };
    list.list.copy_buffer(&through, 0, &shadow.buffer, at, bytes);
    list.list.transition_buffer(&through, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list.keep(&through);
    Some((through, 0))
}

fn copies_through_heaps() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_COPY_THROUGH_HEAPS").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "copies: a buffer a copy goes through {} (COROQ_COPY_THROUGH_HEAPS: on unless 0)",
            if on {
                "is placed in a card heap already made when one has room, committed otherwise"
            } else {
                "is committed for each copy"
            }
        );
        on
    })
}

fn transient_copy_buffer(
    host: &crate::host::Host,
    size: u64,
) -> Option<windows::Win32::Graphics::Direct3D12::ID3D12Resource> {
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON};
    copies_through_heaps()
        .then(|| {
            crate::memory::heaps::card_buffer_if_available(
                &host.device,
                crate::memory::host_pools::Pool::Bind,
                size,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_FLAG_NONE,
            )
        })
        .flatten()
        .or_else(|| host.uav_buffer(crate::memory::host_pools::Pool::Bind, size))
}

fn readback_extent(region: Option<[u32; 6]>, whole: impl FnOnce() -> [u32; 3]) -> Option<[u32; 3]> {
    let Some([x, y, z, right, bottom, back]) = region else { return Some(whole()) };
    (x < right && y < bottom && z < back).then(|| [right - x, bottom - y, back - z])
}

#[cfg(test)]
mod readback_extent_tests {
    use super::readback_extent;

    #[test]
    fn readback_extent_uses_source_mip_only_without_a_box() {
        assert_eq!(readback_extent(None, || [16, 8, 1]), Some([16, 8, 1]));
        assert_eq!(readback_extent(Some([9, 3, 1, 11, 5, 3]), || unreachable!()), Some([2, 2, 2]));
        assert_eq!(readback_extent(Some([9, 3, 1, 8, 5, 3]), || unreachable!()), None);
        assert_eq!(readback_extent(Some([9, 3, 1, 9, 5, 3]), || unreachable!()), None);
    }
}

#[allow(clippy::too_many_arguments)]
fn read_back(
    list: &crate::host::HostList,
    dst: CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: CopyLocation,
    source_box: *const [u32; 6],
) -> Result<(), &'static str> {
    use windows::Win32::Graphics::Direct3D12::D3D12_BOX;
    use windows::core::Interface;
    const FOOTPRINT: u32 = 1;
    if dst.kind != FOOTPRINT || src.kind == FOOTPRINT {
        return Err("not a texture subresource into a placed footprint");
    }
    let host = crate::host::host().ok_or("no host")?;
    let texture = crate::textures::resource::host_resource(src.resource).ok_or("no host texture")?;
    let region = unsafe { source_box.as_ref() }.copied();
    let Some(extent) = readback_extent(region, || {
        use windows::Win32::Graphics::Direct3D12::D3D12_PLACED_SUBRESOURCE_FOOTPRINT;
        let mut layout = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        unsafe {
            host.device.GetCopyableFootprints(
                &crate::host::desc_of(texture),
                src.footprint.offset as u32,
                1,
                0,
                Some(&mut layout),
                None,
                None,
                None,
            );
        }
        let f = layout.Footprint;
        [f.Width, f.Height, f.Depth]
    }) else {
        return Ok(());
    };
    let (footprint, size, rows) =
        dst.footprint.host_rows([x, y, z], extent).ok_or("invalid read-back footprint or box")?;
    let bytes = dst.footprint.bytes().ok_or("an unknown format")?;
    let data = buffer_range(dst.resource, dst.footprint.offset, bytes).ok_or("a destination outside its buffer")?;
    crate::memory::buffer_objects::destination(data as usize, bytes as usize);
    let owned = if crate::memory::regions::owned(data as usize, bytes as usize) {
        use windows::Win32::Graphics::Direct3D12::D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT;
        let mut title = dst.footprint;
        title.offset = 0;
        let copy = crate::memory::shadow::find(data as u64, bytes).filter(|s| s.left(data as u64) >= bytes);
        let Some(copy) = copy.filter(|c| {
            title == footprint && c.offset(data as u64).is_multiple_of(u64::from(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT))
        }) else {
            crate::memory::regions::refused(crate::memory::regions::Refused::ReadBack, data as usize, bytes as usize);
            return Err("into memory the GPU owns, with rows or an offset the host cannot copy to");
        };
        copy.refresh(list, data as u64, bytes, crate::diag::refresh_asks::Ask::sized(crate::diag::refresh_asks::Who::CopyDest, bytes as u64));
        copy.gpu_writes(list, data as u64, bytes);
        list.copies_into(&copy.buffer);
        #[cfg(feature = "diagnostics")]
        crate::memory::regions::on_card(data as usize, 0, bytes as usize);
        title.offset = copy.offset(data as u64);
        Some((copy.buffer.clone(), title))
    } else {
        None
    };
    if let Some((buffer, placed)) = owned {
        #[cfg(feature = "diagnostics")]
        if crate::textures::host_copies::title_written(texture) {
            crate::textures::host_copies::used(src.resource);
        }
        uses(list, src.resource, COPY_SOURCE);
        let mut from = src;
        from.resource = texture.as_raw().cast_const().cast();
        let mut to = dst;
        to.resource = buffer.as_raw().cast_const().cast();
        to.footprint = placed;
        let host_box = (!source_box.is_null()).then(|| source_box.cast::<D3D12_BOX>());
        crate::submission::barriers::wait(list, crate::submission::barriers::Wait::CopyBefore);
        crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_TEXTURE_COPIES);
        unsafe { list.list.copy_texture((&raw const to).cast(), [x, y, z], (&raw const from).cast(), host_box) };
        crate::submission::barriers::wait(list, crate::submission::barriers::Wait::CopyAfter);
        crate::host::read_back_ring::into_owned();
        return Ok(());
    }
    let (buffer, slot) = crate::host::read_back_ring::destination(host, size).ok_or("no read-back buffer")?;
    #[cfg(feature = "diagnostics")]
    if crate::textures::host_copies::title_written(texture) {
        crate::textures::host_copies::used(src.resource);
    }
    uses(list, src.resource, COPY_SOURCE);
    let mut from = src;
    from.resource = texture.as_raw().cast_const().cast();
    let mut to = dst;
    to.resource = buffer.as_raw().cast_const().cast();
    to.footprint = footprint;
    to.footprint.offset = slot.as_ref().map_or(0, crate::host::read_back_ring::Slot::offset);
    let host_box = (!source_box.is_null()).then(|| source_box.cast::<D3D12_BOX>());
    #[cfg(feature = "diagnostics")]
    list.note_op(|| {
        format!(
            "read back of {:?} sub {} into buffer {:?}+{:#x} at ({x},{y},{z}): footprint {bytes} bytes box {region:?} extent {extent:?}",
            src.resource, src.footprint.offset as u32, dst.resource, dst.footprint.offset
        )
    });
    crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_TEXTURE_COPIES);
    unsafe { list.list.copy_texture((&raw const to).cast(), [x, y, z], (&raw const from).cast(), host_box) };
    list.defer_read_back(crate::host::read_back_ring::Rows::new(buffer, slot, data, rows));
    Ok(())
}

pub(crate) fn copy_into_block(
    this: This,
    source: &crate::memory::copy_back::source::Source,
    subresource: u32,
    buffer: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    footprint: windows::Win32::Graphics::Direct3D12::D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    pending: Option<crate::memory::copy_back::item::Pending>,
) -> bool {
    use windows::Win32::Graphics::Direct3D12::*;
    notes::done(this);
    let Some(list) = host_list(this) else { return false };
    let Some((resource, copy)) = source.resolve() else {
        if source.aliased() {
            tracing::warn!(item = ?pending.as_ref().map(|p| p.id()), "readback item alias no longer available");
        }
        return false;
    };
    let texture = &copy.texture;
    #[cfg(feature = "diagnostics")]
    if crate::textures::host_copies::title_written(texture) {
        crate::textures::host_copies::used(resource);
    }
    let from_write = readback_write_layout();
    let (bracket, order) = if copy.rest().is_none() {
        let layout = if from_write { list.layout_for_copy(&copy, subresource) } else { list.layout_here(&copy, subresource) };
        if source.aliased() && layout == crate::submission::barriers::LAYOUT_UNDEFINED {
            tracing::warn!(subresource, "readback item alias has no defined contents");
            return false;
        }
        let bracket = block_copy_bracket(texture, subresource, layout, readback_bracket());
        let order = readback_order::for_layout(layout);
        block_copy_said(texture, subresource, layout, bracket.is_some());
        if let Some(item) = &pending {
            use crate::presentation::framegen::dlssfg;
            let recent = crate::memory::copy_back::origin::recent(&copy);
            tracing::info!(
                item = item.id(),
                frame = crate::submission::queue::presented(),
                list = list.id(),
                fsr_colour = ?recent.colour,
                fsr_output = ?recent.output,
                base_present = ?recent.base,
                generator = ?dlssfg::running(),
                generated = dlssfg::generated_each(),
                via_alias = source.aliased(),
                subresource,
                layout,
                shared = copy.shared(),
                alias = copy.reads_through(),
                bracketed = bracket.is_some(),
                ordered = order.is_some(),
                "readback item recorded"
            );
        }
        (bracket, order)
    } else {
        (None, None)
    };
    if !from_write || copy.rest().is_some() || bracket.is_none() || list.last_use(&copy).is_none() {
        list.uses(resource, &copy, COPY_SOURCE);
    }
    if let Some([there, _]) = &bracket {
        list.list.barriers(&[], std::slice::from_ref(there));
    } else if let Some([before, _]) = &order {
        list.list.barriers(std::slice::from_ref(before), &[]);
    }
    #[cfg(feature = "diagnostics")]
    list.note_op(|| format!("copy of {resource:?} sub {subresource} into a readback item's block"));
    crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_TEXTURE_COPIES);
    unsafe {
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: subresource },
        };
        list.list.copy_texture(&to, [0, 0, 0], &from, None);
    }
    if let Some([_, back]) = &bracket {
        list.list.barriers(&[], std::slice::from_ref(back));
    } else if let Some([_, after]) = &order {
        list.list.barriers(std::slice::from_ref(after), &[]);
    }
    if let Some(item) = pending {
        list.defer_texture_backs(vec![crate::memory::copy_back::Back::Item(item)]);
    }
    list.keep(buffer);
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bracket {
    Off,
    Drawn,
    Unreadable,
}

pub(crate) fn block_copy_bracket(
    texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    sub: u32,
    layout: u32,
    bracket: Bracket,
) -> Option<[crate::submission::barriers::TextureBarrier; 2]> {
    use crate::submission::barriers::{
        ACCESS_COPY_SOURCE, LAYOUT_RENDER_TARGET, LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS, around, layout_permits,
    };
    let taken = match bracket {
        Bracket::Off => false,
        Bracket::Drawn => matches!(layout, LAYOUT_RENDER_TARGET | LAYOUT_UNORDERED_ACCESS),
        Bracket::Unreadable => layout != LAYOUT_UNDEFINED && !layout_permits(layout, ACCESS_COPY_SOURCE),
    };
    taken.then(|| around(texture, [sub, 0, 0, 0, 0, 0], layout, ACCESS_COPY_SOURCE))
}

fn readback_write_layout() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_READBACK_WRITE_LAYOUT").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "readback items: a copy read in the middle of a list takes {} (COROQ_READBACK_WRITE_LAYOUT=0: the layout of \
             the last submission)",
            if on {
                "the list's own barrier for its texture, else the layout the list's last write on the card needs"
            } else {
                "the list's own barrier for its texture, else the layout of the last submission"
            }
        );
        on
    })
}

fn readback_bracket() -> Bracket {
    static ON: std::sync::OnceLock<Bracket> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let value = std::env::var("COROQ_READBACK_BRACKET").ok();
        let bracket = bracket_of(value.as_deref());
        tracing::info!(
            "readback items: {} (COROQ_READBACK_BRACKET{})",
            match bracket {
                Bracket::Off => "the title's copy reads its texture in whatever layout it stands",
                Bracket::Drawn => "the title's copy takes its texture out of a render target's or unordered access's layout only",
                Bracket::Unreadable => "the title's copy takes its texture out of any layout a copy may not read, and back",
            },
            value.map(|v| format!("={v}")).unwrap_or_default()
        );
        bracket
    })
}

fn bracket_of(value: Option<&str>) -> Bracket {
    match value.map(str::trim) {
        Some("0") => Bracket::Off,
        Some("drawn") => Bracket::Drawn,
        _ => Bracket::Unreadable,
    }
}

fn block_copy_said(texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource, sub: u32, layout: u32, bracketed: bool) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static SAID: [AtomicBool; 33] = [const { AtomicBool::new(false) }; 33];
    if SAID[(layout as usize).min(32)].swap(true, Relaxed) {
        return;
    }
    let d = unsafe { texture.GetDesc() };
    tracing::info!(
        "readback items: a copy out of a texture standing in layout {}: {} ({}x{} f{} flags {:#x}, subresource {sub}; \
         said once per layout)",
        if layout == crate::submission::barriers::LAYOUT_UNDEFINED { "UNDEFINED".to_owned() } else { layout.to_string() },
        if bracketed { "taken into COPY_SOURCE and back" } else { "read where it stands" },
        d.Width,
        d.Height,
        d.Format.0,
        d.Flags.0
    );
}

#[allow(clippy::too_many_arguments)]
extern "system" fn copy_texture_region_x(
    this: This,
    dst: *const CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: *const CopyLocation,
    source_box: *const [u32; 6],
    _flags: u32,
) {
    copy_texture_region(this, dst, x, y, z, src, source_box);
}

fn resolve_extent(
    desc: &windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC,
    shape: [u32; 3],
    sub: u32,
) -> Result<[i32; 2], &'static str> {
    let [mips, slices, planes] = shape.map(|n| n.max(1));
    if u64::from(sub) >= u64::from(mips) * u64::from(slices) * u64::from(planes) {
        return Err("a subresource index out of range");
    }
    const OVERFLOW: &str = "an extent out of range";
    let mip = sub % mips;
    let width = desc.Width.checked_shr(mip).ok_or(OVERFLOW)?;
    let height = desc.Height.checked_shr(mip).ok_or(OVERFLOW)?;
    Ok([
        i32::try_from(width.max(1)).map_err(|_| OVERFLOW)?,
        i32::try_from(height.max(1)).map_err(|_| OVERFLOW)?,
    ])
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ResolveDispatch {
    Full,
    Region(windows::Win32::Foundation::RECT),
}

fn resolve_dispatch(
    dst: &windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC,
    dst_shape: [u32; 3],
    dst_sub: u32,
    src: &windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC,
    src_shape: [u32; 3],
    src_sub: u32,
) -> Result<ResolveDispatch, &'static str> {
    use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    if src.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || dst.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D {
        return Err("a texture that is not 2D");
    }
    if src.SampleDesc.Count <= 1 || dst.SampleDesc.Count != 1 {
        return Err("sample counts that make no resolve");
    }
    let dst_extent = resolve_extent(dst, dst_shape, dst_sub)?;
    let src_extent = resolve_extent(src, src_shape, src_sub)?;
    if dst.Width == src.Width && dst.Height == src.Height && dst.DepthOrArraySize == src.DepthOrArraySize && dst_extent == src_extent {
        return Ok(ResolveDispatch::Full);
    }
    Ok(ResolveDispatch::Region(windows::Win32::Foundation::RECT {
        left: 0,
        top: 0,
        right: dst_extent[0].min(src_extent[0]),
        bottom: dst_extent[1].min(src_extent[1]),
    }))
}

extern "system" fn resolve(
    this: This,
    dst: This,
    dst_sub: u32,
    src: This,
    src_sub: u32,
    format: u32,
) {
    split_proof::plain(this, split_proof::RESOLVE, || {
        [(dst as usize, dst as u64), (src as usize, src as u64), (0, u64::from(format) << 32 | u64::from(dst_sub ^ src_sub) | 1 << 63)]
    });
    let _zone = coroq_telemetry::zone_fine!("list: resolve");
    if !direct_part(this, Direct::Resolve) {
        return;
    }
    cut_before(this, crate::host::arc::commands::WORK);
    if let Some(list) = host_list(this)
        && let (Some(to_copy), Some(from_copy)) = (
            crate::textures::resource::host_copy(dst),
            crate::textures::resource::host_copy(src),
        )
    {
        use windows::Win32::Graphics::Direct3D12::{
            D3D12_RESOLVE_MODE_AVERAGE, ID3D12GraphicsCommandList1,
        };
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
        use windows::core::Interface;
        const RESOLVE_DEST: u32 = 0x1000;
        const RESOLVE_SOURCE: u32 = 0x2000;
        if unlike(dst, src) {
            return;
        }
        let (to, from) = (&to_copy.texture, &from_copy.texture);
        let (a, b) = unsafe { (to.GetDesc(), from.GetDesc()) };
        let dispatch = match resolve_dispatch(&a, to_copy.shape(), dst_sub, &b, from_copy.shape(), src_sub) {
            Ok(dispatch) => dispatch,
            Err(reason) => {
                static SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let n = SKIPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if n.is_power_of_two() {
                    tracing::warn!(?dst, dst_sub, ?src, src_sub, skipped = n, "resolve: skipped, {reason} (said at each power of two)");
                }
                return;
            }
        };
        list.list.guard_sensitive([to.as_raw()]);
        crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_RESOLVES);
        let _native = list.list.native_section();
        uses(list, dst, RESOLVE_DEST);
        uses(list, src, RESOLVE_SOURCE);
        crate::textures::host_copies::host_written(dst);
        #[cfg(feature = "diagnostics")]
        list.note_op(|| format!("resolve {src:?} to {dst:?} format {format}"));
        let _once = crate::host::middle::onto_what_is_filled_once(list, dst);
        unsafe {
            let format = if crate::textures::resource::stands_in(dst) { a.Format } else { DXGI_FORMAT(format as i32) };
            if let ResolveDispatch::Full = dispatch {
                list.list
                    .ResolveSubresource(to, dst_sub, from, src_sub, format);
            } else if let (ResolveDispatch::Region(rect), Ok(list1)) = (dispatch, list.list.cast::<ID3D12GraphicsCommandList1>()) {
                list1.ResolveSubresourceRegion(
                    to,
                    dst_sub,
                    0,
                    0,
                    from,
                    src_sub,
                    Some(&rect),
                    format,
                    D3D12_RESOLVE_MODE_AVERAGE,
                );
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

extern "system" fn clear_rtv(
    this: This,
    handle: u64,
    color: *const [f32; 4],
    count: u32,
    rects: *const Rect,
) {
    split_proof::plain(this, split_proof::CLEAR, || {
        let target = crate::submission::descriptor::rtv_record(handle).map_or(0, |r| r.resource as usize);
        let value = unsafe { color.as_ref() }.map_or(0, |c| c.iter().fold(1, |h, v| split_proof::mix(h, u64::from(v.to_bits()))));
        [(target, target as u64), (0, value), (0, u64::from(count) + 1)]
    });
    let _zone = coroq_telemetry::zone_fine!("list: clear");
    if !direct_part(this, Direct::Clear) {
        return;
    }
    cut_before(this, crate::host::arc::commands::WORK);
    let (Some(list), Some(record)) = (host_list(this), crate::submission::descriptor::rtv_record(handle))
    else {
        return;
    };
    let (Some(texture), Some(_)) = (
        crate::textures::resource::host_resource(record.resource),
        crate::host::host(),
    ) else {
        return;
    };
    let Some(color) = (unsafe { color.as_ref() }) else {
        return;
    };
    let rects = (count > 0 && !rects.is_null()).then(|| {
        unsafe { std::slice::from_raw_parts(rects.cast(), count as usize) }
    });
    #[cfg(feature = "diagnostics")]
    crate::diag::capture::op(std::ptr::from_ref(list) as usize, || {
        let d = unsafe { texture.GetDesc() };
        format!(
            "clear colour of {:#x} {}x{} f{} to {color:?}, {count} rectangles",
            record.resource as usize, d.Width, d.Height, d.Format.0
        )
    });
    #[cfg(feature = "diagnostics")]
    crate::diag::pass_recorder::clear(list, record.resource as usize, || format!("colour to {color:?}, {count} rectangles"));
    const RENDER_TARGET: u32 = 0x4;
    list.list.guard_sensitive([windows::core::Interface::as_raw(texture)]);
    uses(list, record.resource, RENDER_TARGET);
    crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_CLEARS);
    let (texture, desc, color) = (texture.clone(), record.desc(), *color);
    let rects: Option<Vec<windows::Win32::Foundation::RECT>> = rects.map(<[_]>::to_vec);
    let _once = crate::host::middle::onto_what_is_filled_once(list, record.resource);
    list.list.call(move |l| {
        let Some(host) = crate::host::host() else { return };
        let rtv = host.rtv(0, Some(&texture), desc.as_ref());
        unsafe { l.ClearRenderTargetView(rtv, &color, rects.as_deref()) };
    });
}

fn part_to_clear(handle: u64, count: u32) -> Option<Rect> {
    if count != 0 {
        return None;
    }
    let [left, top, right, bottom] = crate::submission::clear_part::of_a_whole_clear(|| {
        let record = crate::submission::descriptor::dsv_record(handle)?;
        let desc = unsafe { crate::textures::resource::host_resource(record.resource)?.GetDesc() };
        Some([desc.Width as u32, desc.Height])
    })?;
    Some(Rect { left, top, right, bottom })
}

extern "system" fn clear_dsv(
    this: This,
    handle: u64,
    flags: u32,
    depth: f32,
    stencil: u8,
    count: u32,
    rects: *const Rect,
) {
    let _zone = coroq_telemetry::zone_fine!("list: clear");
    use windows::Win32::Graphics::Direct3D12::D3D12_CLEAR_FLAGS;
    let part = part_to_clear(handle, count);
    let (count, rects) = part.as_ref().map_or((count, rects), |part| (1, std::ptr::from_ref(part)));
    split_proof::plain(this, split_proof::CLEAR, || {
        let value = u64::from(depth.to_bits()) << 32 | u64::from(stencil) << 8 | u64::from(flags & 3) | 1 << 16;
        [(0, 1), (0, value), (0, u64::from(count) + 1)]
    });
    let clear_flags = (flags & 3) as i32;
    if clear_flags == 0 || !direct_part(this, Direct::Clear) {
        return;
    }
    cut_before(this, crate::host::arc::commands::WORK);
    let (Some(list), Some(record)) = (host_list(this), crate::submission::descriptor::dsv_record(handle))
    else {
        return;
    };
    let (Some(texture), Some(_)) = (
        crate::textures::resource::host_resource(record.resource),
        crate::host::host(),
    ) else {
        return;
    };
    let rects = (count > 0 && !rects.is_null()).then(|| {
        unsafe { std::slice::from_raw_parts(rects.cast(), count as usize) }
    });
    #[cfg(feature = "diagnostics")]
    crate::diag::capture::op(std::ptr::from_ref(list) as usize, || {
        let d = unsafe { texture.GetDesc() };
        format!(
            "clear depth of {:#x} {}x{} f{} flags {flags:#x} to {depth} stencil {stencil}, {count} rectangles",
            record.resource as usize, d.Width, d.Height, d.Format.0
        )
    });
    #[cfg(feature = "diagnostics")]
    crate::diag::pass_recorder::clear(list, record.resource as usize, || {
        format!("depth flags {flags:#x} to {depth} stencil {stencil}, {count} rectangles")
    });
    const DEPTH_WRITE: u32 = 0x10;
    uses(list, record.resource, DEPTH_WRITE);
    if crate::textures::resource::depth_and_unordered(record.resource) {
        crate::textures::resource::DEPTH_UNORDERED[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    list.list.guard_sensitive([windows::core::Interface::as_raw(texture)]);
    crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_CLEARS);
    let (texture, desc) = (texture.clone(), record.depth_desc());
    let rects: Option<Vec<windows::Win32::Foundation::RECT>> = rects.map(<[_]>::to_vec);
    let (once, again) = crate::host::middle::onto_a_depth_cleared(list, record.resource, record.word(), rects.as_deref());
    list.twin_held.changes(windows::core::Interface::as_raw(&texture) as usize);
    let slices = (!again.is_empty()).then(|| (texture.clone(), desc));
    list.list.call(move |l| {
        let Some(host) = crate::host::host() else { return };
        let dsv = host.dsv(&texture, desc.as_ref());
        unsafe { l.ClearDepthStencilView(dsv, D3D12_CLEAR_FLAGS(clear_flags), depth, stencil, rects.as_deref()) };
    });
    drop(once);
    if let Some((texture, desc)) = slices {
        list.list.call(move |l| {
            let Some(host) = crate::host::host() else { return };
            let of = (host.dsv(&texture, desc.as_ref()), D3D12_CLEAR_FLAGS(clear_flags));
            crate::host::middle::clears_again(l, of, (depth, stencil), &again);
        });
    }
}

extern "system" fn copy_memory(this: This, dst: u64, src: u64, len: u64, _flags: u32) {
    let _zone = coroq_telemetry::zone_fine!("list: copy memory");
    cut_before(this, crate::host::arc::commands::COPY);
    let [dst, src] = [dst, src].map(|address| frame_pages::given(address, Way::Buffer));
    if let Some(list) = host_list(this)
        && dst != 0
        && src != 0
        && !copy_owned(list, dst, src, len)
    {
        let len = len as usize;
        list.defer(move || {
            if crate::textures::host_copies::committed(src as *const u8, len)
                && crate::textures::host_copies::committed(dst as *const u8, len)
            {
                crate::tape::seen(src as *const u8, len);
                crate::tape::landing(dst as usize, src as *const u8, len);
                unsafe { std::ptr::copy(src as *const u8, dst as *mut u8, len) };
            }
        });
    }
}

extern "system" fn driver_hint(_: This, _feature: u64, _value: u64) -> u64 {
    0
}

#[cfg(feature = "diagnostics")]
static DISPATCH_X: std::sync::Mutex<std::collections::BTreeMap<u32, u64>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(feature = "diagnostics")]
static DISPATCH_X_RUN: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

#[cfg(feature = "diagnostics")]
pub(crate) fn note_dispatch_x(threads: u64, groups: u64) {
    DISPATCH_X_RUN[0].fetch_add(threads, std::sync::atomic::Ordering::Relaxed);
    DISPATCH_X_RUN[1].fetch_add(groups, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "diagnostics")]
pub(crate) fn dispatch_x_line(frames: f64) {
    let by = std::mem::take(&mut *DISPATCH_X.lock().unwrap_or_else(|e| e.into_inner()));
    let by: Vec<String> = by.iter().map(|(flags, n)| format!("{flags:#x}: {:.1}", *n as f64 / frames)).collect();
    let [threads, groups] =
        [0, 1].map(|k| DISPATCH_X_RUN[k].swap(0, std::sync::atomic::Ordering::Relaxed) as f64 / frames);
    tracing::debug!(
        "  DispatchX calls per frame by their flags: [{}]; those with bit 5 (x y z count threads) that ran asked for \
         {threads:.1} threads and {groups:.1} groups were dispatched (each count divided by the program's group size, \
         rounded up)",
        by.join(", ")
    );
}

const USE_THREAD_DIMENSIONS: u32 = 1 << 5;

extern "system" fn dispatch_x(this: This, x: u32, y: u32, z: u32, flags: u32) {
    let _zone = coroq_telemetry::zone_fine!("list: dispatch");
    #[cfg(feature = "diagnostics")]
    {
        *DISPATCH_X.lock().unwrap_or_else(|e| e.into_inner()).entry(flags).or_default() += 1;
    }
    state::dispatch_x(this, x, y, z, flags & USE_THREAD_DIMENSIONS != 0);
}

fn takes_query(this: This, kind: u32) -> bool {
    use crate::submission::query::{BINARY_OCCLUSION, OCCLUSION};
    !matches!(kind, OCCLUSION | BINARY_OCCLUSION) || direct_part(this, Direct::Query)
}

extern "system" fn begin_query(this: This, heap: This, kind: u32, index: u32) {
    if takes_query(this, kind)
        && let Some(host) = host_list(this)
    {
        crate::submission::query::begin(host, heap, kind, index);
    }
    split_proof::plain(this, split_proof::QUERY, || [(0, heap as u64), (0, u64::from(kind) + 1), (0, 1)]);
}

extern "system" fn end_query(this: This, heap: This, kind: u32, index: u32) {
    if takes_query(this, kind)
        && let Some(host) = host_list(this)
    {
        crate::submission::query::end(host, heap, kind, index);
    }
    split_proof::plain(this, split_proof::QUERY, || [(0, heap as u64), (0, u64::from(kind) + 1), (0, 2)]);
}

fn resolve_range_fits(offset: u64, count: u64, elem_bytes: u64, size: u64) -> bool {
    offset.is_multiple_of(8)
        && count.checked_mul(elem_bytes).and_then(|total| offset.checked_add(total)).is_some_and(|end| end <= size)
}

extern "system" fn resolve_queries(
    this: This,
    heap: This,
    kind: u32,
    first: u32,
    count: u32,
    buffer: This,
    offset: u64,
) {
    let _zone = coroq_telemetry::zone_fine!("list: resolve queries");
    use crate::submission::query::{BINARY_OCCLUSION as BINARY, OCCLUSION, PIPELINE_STATISTICS, TIMESTAMP};
    let Some((data, size)) = crate::textures::resource::buffer_bytes(buffer) else {
        return;
    };
    if let Some((answers, at)) = crate::submission::query::resolved(heap, kind, first, count) {
        if !resolve_range_fits(offset, at.len() as u64, 8, size) {
            return;
        }
        if let Some(list) = host_list(this) {
            list.queries().hold(answers);
        }
        for (i, &from) in at.iter().enumerate() {
            let to = unsafe { data.add((offset + i as u64 * 8) as usize) };
            defer_write(this, to as u64, Written::Answer(from), 8);
        }
        return;
    }
    let (what, bytes) = match kind {
        OCCLUSION => (Written::Value(1 << 20), 8),
        BINARY => (Written::Value(1), 8),
        TIMESTAMP => (Written::GpuTimestamp, 8),
        PIPELINE_STATISTICS => (Written::Value(0), 88),
        _ => (Written::Value(0), 16),
    };
    if !resolve_range_fits(offset, u64::from(count), bytes, size) {
        return;
    }
    for i in 0..u64::from(count) {
        for piece in 0..bytes / 8 {
            let at = unsafe { data.add((offset + i * bytes + piece * 8) as usize) };
            let what = if piece == 0 { what } else { Written::Value(0) };
            defer_write(this, at as u64, what, 8);
        }
    }
}

static ALLOCATOR_FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<ALLOCATOR, 24>());
    f[0] = allocator_query as *const ();
    f[2] = allocator_release as *const ();
    f[7] = object::parent_device as *const ();
    f[8] = allocator_reset as *const ();
    f[9] = object::ignore as *const ();
    Table(f)
};

extern "system" fn set_pipeline(this: This, pipeline: This) {
    let _zone = coroq_telemetry::zone_fine!("list: set pipeline");
    crate::pipeline::bound(pipeline);
    with_state(this, |_, state| state.set_pipeline(pipeline));
}

extern "system" fn sync_cache(this: This, flags: u32, control: u32, _address: u64, _size: u64) {
    #[cfg(feature = "diagnostics")]
    if let Some(list) = host_list(this) {
        crate::submission::barriers::sync_seen(list, true, flags, control, "nothing recorded");
    }
    let _ = (this, flags, control);
}

extern "system" fn sync_wait(this: This, flags: u32, control: u32, _address: u64, _size: u64) {
    if !this.is_null() {
        unsafe { &*this.cast::<List>() }.syncs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(list) = host_list(this) {
        #[cfg(feature = "diagnostics")]
        crate::submission::barriers::sync_seen(list, false, flags, control, "a global barrier ALL>ALL access COMMON>COMMON");
        crate::submission::barriers::sync_wait(list);
        #[cfg(feature = "diagnostics")]
        crate::submission::barriers::title_ordered_indirect(list);
    }
    let _ = (this, flags, control);
}

extern "system" fn reset_x(this: This, allocator: This, pipeline: This, _flags: u32) -> HRESULT {
    reset(this, allocator, pipeline)
}

extern "system" fn allocate_upload(this: This, size: u32, alignment: u32) -> *mut u8 {
    let at = upload_block(this, size, alignment);
    if !at.is_null() {
        upload_allocated(this, at as u64, size.into());
    }
    at
}

fn upload_allocated(this: This, at: u64, size: u64) {
    with_state(this, |_, s| s.upload_block(at, size));
}

fn upload_block(this: This, size: u32, alignment: u32) -> *mut u8 {
    let _zone = coroq_telemetry::zone_fine!("list: allocate upload");
    let (size, align) = (u64::from(size), (alignment as usize).max(16));
    let Some(len) = usize::try_from(size).ok().and_then(|s| s.checked_add(align)) else {
        return std::ptr::null_mut();
    };
    if this.is_null() || !align.is_power_of_two() {
        return std::ptr::null_mut();
    }
    let Ok(layout) = std::alloc::Layout::from_size_align(len, 1) else {
        return std::ptr::null_mut();
    };
    let block = crate::tape::Room::for_an_upload(layout);
    let start = block.start().as_ptr();
    let at = unsafe { start.add(start.align_offset(align)) };
    let uploads = unsafe { &(*this.cast::<List>()).uploads };
    uploads.lock().unwrap_or_else(|e| e.into_inner()).push(block);
    at
}

extern "system" fn ignored_state(_: This) {}

mod state {
    use super::{This, Way, frame_pages, with_state};
    use crate::submission::draw::{IndexView, VertexView};
    use crate::submission::split_proof;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;

    fn items<'a, T>(items: *const T, count: u32) -> &'a [T] {
        if items.is_null() || count == 0 {
            return &[];
        }
        unsafe { std::slice::from_raw_parts(items, count as usize) }
    }

    pub(super) extern "system" fn topology(this: This, topology: u32) {
        with_state(this, |list, s| s.set_topology(list, topology));
    }
    pub(super) extern "system" fn viewports(
        this: This,
        count: u32,
        viewports: *const D3D12_VIEWPORT,
    ) {
        with_state(this, |list, s| s.set_viewports(list, items(viewports, count)));
    }
    pub(super) extern "system" fn scissors(this: This, count: u32, rects: *const RECT) {
        with_state(this, |list, s| s.set_scissors(list, items(rects, count)));
    }
    pub(super) extern "system" fn blend_factor(this: This, factor: *const [f32; 4]) {
        with_state(this, |list, s| {
            s.set_blend_factor(list, unsafe { factor.as_ref() })
        });
    }
    pub(super) extern "system" fn stencil_ref(this: This, reference: u32) {
        with_state(this, |list, s| s.set_stencil_ref(list, reference));
    }
    pub(super) extern "system" fn depth_bounds(this: This, min: f32, max: f32) {
        with_state(this, |list, s| s.set_depth_bounds(list, min, max));
    }
    pub(super) extern "system" fn shading_rate(this: This, rate: u32, combiners: *const [u32; 2]) {
        let combiners = unsafe { combiners.as_ref() }.copied().unwrap_or_default();
        with_state(this, |_, s| s.set_shading_rate(rate, combiners));
    }
    pub(super) extern "system" fn quad_mask(this: This, mask: u64) {
        with_state(this, |_, s| s.set_quad_mask(mask));
    }
    pub(super) extern "system" fn heaps(this: This, count: u32, heaps: *const This) {
        with_state(this, |_, s| s.set_heaps(items(heaps, count)));
    }
    fn table_set(this: This, compute: bool, slot: u32, handle: u64) {
        with_state(this, |list, s| {
            s.set_table(compute, slot, handle);
            list.note_table(handle, s.described(compute, slot));
        });
    }
    pub(super) extern "system" fn compute_table(this: This, slot: u32, handle: u64) {
        let _zone = coroq_telemetry::zone_fine!("list: table");
        table_set(this, true, slot, handle);
    }
    pub(super) extern "system" fn graphics_table(this: This, slot: u32, handle: u64) {
        let _zone = coroq_telemetry::zone_fine!("list: table");
        table_set(this, false, slot, handle);
    }
    pub(super) extern "system" fn compute_constant(this: This, slot: u32, value: u32, offset: u32) {
        with_state(this, |_, s| s.set_constants(true, slot, &[value], offset));
    }
    pub(super) extern "system" fn graphics_constant(
        this: This,
        slot: u32,
        value: u32,
        offset: u32,
    ) {
        with_state(this, |_, s| s.set_constants(false, slot, &[value], offset));
    }
    pub(super) extern "system" fn compute_constants(
        this: This,
        slot: u32,
        count: u32,
        values: *const u32,
        offset: u32,
    ) {
        let _zone = coroq_telemetry::zone_fine!("list: constants");
        with_state(this, |_, s| {
            s.set_constants(true, slot, items(values, count), offset)
        });
    }
    pub(super) extern "system" fn graphics_constants(
        this: This,
        slot: u32,
        count: u32,
        values: *const u32,
        offset: u32,
    ) {
        let _zone = coroq_telemetry::zone_fine!("list: constants");
        with_state(this, |_, s| {
            s.set_constants(false, slot, items(values, count), offset)
        });
    }
    pub(super) extern "system" fn compute_view(this: This, slot: u32, address: u64) {
        let _zone = coroq_telemetry::zone_fine!("list: root view");
        let address = frame_pages::given(address, Way::RootView);
        #[cfg(feature = "diagnostics")]
        crate::diag::title_writers::record_root_view_bind(true, slot, address, false);
        with_state(this, |_, s| s.set_view(true, slot, address, 0));
    }
    pub(super) extern "system" fn graphics_view(this: This, slot: u32, address: u64) {
        let _zone = coroq_telemetry::zone_fine!("list: root view");
        let address = frame_pages::given(address, Way::RootView);
        #[cfg(feature = "diagnostics")]
        crate::diag::title_writers::record_root_view_bind(false, slot, address, false);
        with_state(this, |_, s| s.set_view(false, slot, address, 0));
    }
    pub(super) fn root_size(compute: bool, uav: bool, slot: u32, address: u64) -> u64 {
        let size = crate::device::root_size::bound(compute, uav, slot, address);
        #[cfg(feature = "diagnostics")]
        {
            let sizeless = crate::device::root_size::is_hooked() && address != 0 && size.is_none();
            crate::diag::title_writers::record_root_view_bind(compute, slot, address, sizeless);
        }
        size.unwrap_or(0)
    }
    pub(super) fn sized_view(this: This, compute: bool, slot: u32, address: u64, size: u64) {
        let _zone = coroq_telemetry::zone_fine!("list: root view");
        #[cfg(test)]
        super::notes::for_test::sized(this, slot, size);
        with_state(this, |_, s| s.set_view(compute, slot, address, size));
    }
    pub(super) extern "system" fn compute_srv(this: This, slot: u32, address: u64) {
        let address = frame_pages::given(address, Way::RootView);
        sized_view(this, true, slot, address, root_size(true, false, slot, address));
    }
    pub(super) extern "system" fn graphics_srv(this: This, slot: u32, address: u64) {
        let address = frame_pages::given(address, Way::RootView);
        sized_view(this, false, slot, address, root_size(false, false, slot, address));
    }
    pub(super) extern "system" fn compute_uav(this: This, slot: u32, address: u64) {
        let address = frame_pages::given(address, Way::RootView);
        sized_view(this, true, slot, address, root_size(true, true, slot, address));
    }
    pub(super) extern "system" fn graphics_uav(this: This, slot: u32, address: u64) {
        let address = frame_pages::given(address, Way::RootView);
        sized_view(this, false, slot, address, root_size(false, true, slot, address));
    }
    pub(super) extern "system" fn index_buffer(this: This, view: *const IndexView) {
        let _zone = coroq_telemetry::zone_fine!("list: index buffer");
        with_state(this, |_, s| s.set_index_buffer(unsafe { view.as_ref() }));
    }
    pub(super) extern "system" fn vertex_buffers(
        this: This,
        start: u32,
        count: u32,
        views: *const VertexView,
    ) {
        let _zone = coroq_telemetry::zone_fine!("list: vertex buffers");
        with_state(this, |_, s| {
            if views.is_null() {
                s.clear_vertex_buffers(start, count);
            } else {
                s.set_vertex_buffers(start, items(views, count));
            }
        });
    }
    pub(super) extern "system" fn targets(
        this: This,
        count: u32,
        handles: *const u64,
        one_range: i32,
        depth: *const u64,
    ) {
        let _zone = coroq_telemetry::zone_fine!("list: targets");
        each_target(count, handles, one_range, depth, |handles, depth| {
            with_state(this, |list, s| s.set_targets(list, handles, depth));
        });
    }
    pub(super) fn named_targets(
        this: This,
        handles: &[u64],
        depth: u64,
        views: &[crate::submission::descriptor::RtvRecord],
        depth_view: Option<crate::submission::descriptor::RtvRecord>,
    ) {
        let _zone = coroq_telemetry::zone_fine!("list: targets");
        with_state(this, |list, s| s.take_targets(list, handles, depth, views, depth_view));
    }
    pub(super) fn each_target<R>(
        count: u32,
        handles: *const u64,
        one_range: i32,
        depth: *const u64,
        then: impl FnOnce(&[u64], u64) -> R,
    ) -> R {
        let mut fixed = [0u64; 8];
        let more: Vec<u64>;
        let handles: &[u64] = if one_range != 0 && count != 0 && !handles.is_null() {
            let first = unsafe { *handles };
            match fixed.get_mut(..count as usize) {
                Some(fixed) => {
                    for (i, h) in fixed.iter_mut().enumerate() {
                        *h = first + 128 * i as u64;
                    }
                    fixed
                }
                None => {
                    more = (0..u64::from(count)).map(|i| first + 128 * i).collect();
                    &more
                }
            }
        } else {
            let given = items(handles, count);
            match fixed.get_mut(..given.len()) {
                Some(fixed) => {
                    fixed.copy_from_slice(given);
                    fixed
                }
                None => {
                    more = given.to_vec();
                    &more
                }
            }
        };
        then(handles, unsafe { depth.as_ref() }.copied().unwrap_or(0))
    }
    pub(super) extern "system" fn draw(
        this: This,
        vertices: u32,
        instances: u32,
        first: u32,
        first_instance: u32,
    ) {
        split_proof::command(this, split_proof::DRAW, [vertices, instances, first, first_instance]);
        let _zone = coroq_telemetry::zone_fine!("list: draw");
        super::count_draw();
        if !super::direct_part(this, super::Direct::Draw) {
            return;
        }
        super::cut_when_long(this, crate::host::arc::commands::WORK);
        with_state(this, |list, s| {
            s.interface_point(list, this);
            s.draw(list, vertices, instances, first, first_instance)
        });
    }
    pub(super) extern "system" fn dispatch(this: This, x: u32, y: u32, z: u32) {
        let _zone = coroq_telemetry::zone_fine!("list: dispatch");
        super::count_dispatch();
        split_proof::command(this, split_proof::DISPATCH, [x, y, z, 0]);
        super::cut_when_long(this, crate::host::arc::commands::WORK);
        with_state(this, |list, s| s.dispatch(list, x, y, z, false));
    }
    pub(super) fn dispatch_x(this: This, x: u32, y: u32, z: u32, threads: bool) {
        super::count_dispatch();
        split_proof::command(this, split_proof::DISPATCH, [x, y, z, u32::from(threads)]);
        super::cut_when_long(this, crate::host::arc::commands::WORK);
        with_state(this, |list, s| s.dispatch(list, x, y, z, threads));
    }
    pub(super) extern "system" fn dispatch_mesh(this: This, x: u32, y: u32, z: u32) {
        split_proof::command(this, split_proof::DRAW_MESH, [x, y, z, 0]);
        let _zone = coroq_telemetry::zone_fine!("list: mesh dispatch");
        super::count_draw();
        if y * z != 1 {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!(x, y, z, "mesh dispatches: one with y or z groups; only x is run (said once)"));
        }
        if !super::direct_part(this, super::Direct::Draw) {
            return;
        }
        super::cut_when_long(this, crate::host::arc::commands::mesh());
        with_state(this, |list, s| s.dispatch_mesh(list, x));
    }
    pub(super) extern "system" fn dispatch_mesh_x(
        this: This,
        x: u32,
        _flags: u64,
        indirect: u64,
        _payload: u64,
    ) {
        split_proof::command(this, split_proof::DRAW_MESH, [x, 1, 1, 0]);
        let _zone = coroq_telemetry::zone_fine!("list: mesh dispatch");
        super::count_draw();
        if indirect != 0 {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!("mesh dispatches: an indirect one dropped (said once)"));
            return;
        }
        if !super::direct_part(this, super::Direct::Draw) {
            return;
        }
        super::cut_when_long(this, crate::host::arc::commands::mesh());
        with_state(this, |list, s| s.dispatch_mesh(list, x));
    }
    pub(super) extern "system" fn draw_indexed(
        this: This,
        indices: u32,
        instances: u32,
        first: u32,
        base: i32,
        first_instance: u32,
    ) {
        split_proof::command(this, split_proof::DRAW_INDEXED, [indices, instances, first, first_instance]);
        let _zone = coroq_telemetry::zone_fine!("list: draw");
        super::count_draw();
        if !super::direct_part(this, super::Direct::Draw) {
            return;
        }
        super::cut_when_long(this, crate::host::arc::commands::WORK);
        with_state(this, |list, s| {
            s.interface_point(list, this);
            s.draw_indexed(list, indices, instances, first, base, first_instance)
        });
    }
}

fn indirect_record_bytes(args: &[[u32; 4]], stride: u32, max: u32) -> Option<u64> {
    let [[kind, ..]] = args else {
        return None;
    };
    let minimum = match *kind {
        0 => 16,
        1 => 20,
        2 | 10 | 105 => 12,
        _ => return None,
    };
    (max != 0 && stride >= minimum && stride.is_multiple_of(4)).then(|| u64::from(stride) * u64::from(max))
}

fn indirect_buffer_address(base: u64, width: u64, offset: u64, bytes: u64) -> Option<u64> {
    if bytes == 0 || !offset.is_multiple_of(4) || offset.checked_add(bytes)? > width {
        return None;
    }
    let address = base.checked_add(offset)?;
    address.checked_add(bytes)?;
    Some(address)
}

fn count_draw() {
    ASKED.add(ASKED_DRAWS, 1);
    crate::diag::frame_waits::count_frame_event(crate::diag::frame_waits::FrameEvent::Draw);
}

extern "system" fn execute_indirect(
    this: This,
    signature: This,
    max: u32,
    arguments: This,
    offset: u64,
    count: This,
    count_offset: u64,
) {
    let _zone = coroq_telemetry::zone_fine!("list: ExecuteIndirect");
    if max == 0 {
        return;
    }
    count_draw();
    let Some((stride, args)) = crate::device::signature::layout(signature) else {
        return crate::submission::indirect::whole::left_out();
    };
    let offset = match crate::textures::resource::buffer_bytes(arguments) {
        Some((base, _)) if frame_pages::some_in_card() => frame_pages::offset_given(base as u64, offset),
        _ => offset,
    };
    let address = indirect_record_bytes(args, stride, max).and_then(|bytes| {
        crate::textures::resource::buffer_bytes(arguments)
            .and_then(|(p, width)| indirect_buffer_address(p as u64, width, offset, bytes))
    });
    let counter = crate::textures::resource::buffer_bytes(count)
        .and_then(|(p, width)| indirect_buffer_address(p as u64, width, count_offset, 4));
    let mut ran = false;
    if let ([[kind, ..]], Some(address)) = (args, address)
        && (count.is_null() || counter.is_some())
    {
        const DISPATCH: u32 = 2;
        const DISPATCH_SINGLE: u32 = 105;
        let kind = if *kind == DISPATCH_SINGLE { DISPATCH } else { *kind };
        split_proof::command(this, split_proof::INDIRECT, [kind, max, stride, u32::from(kind == DISPATCH)]);
        const MESH: u32 = 10;
        if kind != DISPATCH && !direct_part(this, Direct::Draw) {
            return;
        }
        let units = if kind == MESH { crate::host::arc::commands::mesh() } else { crate::host::arc::commands::WORK };
        cut_when_long(this, units);
        if crate::submission::indirect::group::opens() {
            group_clamps(this, kind, max, counter.is_some(), address);
        }
        with_state(this, |list, s| {
            ran = s.execute_indirect(list, (kind, stride, max), address, counter, address.wrapping_sub(offset));
            if kind != DISPATCH {
                s.queried(list, ran);
            }
        });
    } else {
        if let [[kind, ..]] = args
            && !matches!(*kind, 2 | 105)
            && rejected_queries()
        {
            with_state(this, |list, s| s.queried(list, false));
        }
        #[cfg(feature = "diagnostics")]
        crate::pipeline::note_why(format!(
            "indirect signature {args:?}: arguments in a buffer {}, count in a buffer {}",
            address.is_some(),
            count.is_null() || counter.is_some()
        ));
    }
    if ran {
        return;
    }
    let mut left_out = None;
    if args.len() == 1 && address.is_some() && (count.is_null() || counter.is_some()) {
        read_state(this, |s| left_out = Some(s.count_dropped()));
    } else {
        drops::note(drops::Why::Numbers);
        if matches!(args, [[2 | 105, ..]]) {
            crate::submission::indirect::whole::left_out();
        }
    }
    let on_purpose = left_out == Some(drops::Why::OnPurpose);
    static LAST_ON_PURPOSE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if on_purpose {
        if LAST_ON_PURPOSE.load(std::sync::atomic::Ordering::Relaxed) == signature as usize {
            return;
        }
        LAST_ON_PURPOSE.store(signature as usize, std::sync::atomic::Ordering::Relaxed);
    }
    static SEEN: std::sync::Mutex<Vec<(usize, bool)>> = std::sync::Mutex::new(Vec::new());
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if seen.contains(&(signature as usize, on_purpose)) {
            return;
        }
        seen.push((signature as usize, on_purpose));
    }
    if on_purpose {
        tracing::info!(
            stride,
            ?args,
            max,
            "indirect execution: a program left out on purpose, such as one of ray tracing where there is none (said once \
             per signature)"
        );
        return;
    }
    let why = left_out.map_or("its numbers are in no buffer of the title", drops::Why::text);
    tracing::warn!(
        stride,
        ?args,
        max,
        address = ?address.map(|a| format!("{a:#x}")),
        counted = !count.is_null(),
        "indirect execution: dropped, {why} (said once per signature)"
    );
}

fn rejected_queries() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_INDIRECT_REJECTED_QUERIES").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "indirect execution: a draw dropped for a range outside its buffers {} (COROQ_INDIRECT_REJECTED_QUERIES)",
            if on { "is still noted, as not drawn, in the queries open around it" } else { "is left out of the open queries" }
        );
        on
    })
}

fn count_dispatch() {
    ASKED.add(ASKED_DISPATCHES, 1);
}

static ASKED: crate::submission::spread_counts::Spread<2> = crate::submission::spread_counts::Spread::new();
const ASKED_DRAWS: usize = 0;
const ASKED_DISPATCHES: usize = 1;

pub(crate) fn draws_recorded() -> u64 {
    ASKED.get(ASKED_DRAWS)
}

pub(crate) fn dispatches_recorded() -> u64 {
    ASKED.get(ASKED_DISPATCHES)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ValueWait {
    address: u64,
    comparison: u32,
    reference: u64,
    mask: Option<u32>,
}

impl ValueWait {
    #[cfg(test)]
    pub(crate) fn for_test(address: u64, comparison: u32, reference: u64, wide: bool) -> Self {
        Self { address, comparison, reference: if wide { reference } else { reference & 0xFFFF_FFFF }, mask: (!wide).then_some(u32::MAX) }
    }

    pub(crate) fn met(&self) -> bool {
        #[cfg(feature = "diagnostics")]
        let started = std::time::Instant::now();
        let met = self.holds();
        #[cfg(feature = "diagnostics")]
        {
            use crate::diag::copy_counts::{C, add};
            add(C::WaitChecks, 1);
            add(C::WaitCheckNs, started.elapsed().as_nanos() as u64);
        }
        met
    }

    fn holds(&self) -> bool {
        let bytes = self.place().1;
        if self.address == 0 {
            return !crate::host::compute_queue::asynchronous();
        }
        let mut raw = [0u8; 8];
        if !crate::host::read_into(self.address as *const u8, &mut raw[..bytes]) {
            return !crate::host::compute_queue::asynchronous();
        }
        self.holds_for(u64::from_le_bytes(raw))
    }

    pub(crate) fn now(&self) -> Option<u64> {
        let bytes = self.place().1;
        let mut raw = [0u8; 8];
        (self.address != 0 && crate::host::read_into(self.address as *const u8, &mut raw[..bytes]))
            .then(|| u64::from_le_bytes(raw))
    }

    pub(crate) fn place(&self) -> (usize, usize) {
        (self.address as usize, if self.mask.is_some() { 4 } else { 8 })
    }

    pub(crate) fn holds_for(&self, value: u64) -> bool {
        let value = self.mask.map_or(value, |mask| u64::from(value as u32 & mask));
        let reference = self.reference;
        match self.comparison {
            1 => false,
            2 => value < reference,
            3 => value == reference,
            4 => value <= reference,
            5 => value > reference,
            6 => value != reference,
            7 => value >= reference,
            8 => true,
            _ => !crate::host::compute_queue::asynchronous(),
        }
    }
}

fn wait_for(this: This, address: u64, comparison: u32, reference: u64, mask: Option<u32>) {
    let _zone = coroq_telemetry::zone_fine!("list: wait for a memory value");
    split_proof::plain(this, split_proof::WAIT, || [(0, address), (0, u64::from(comparison) + 1), (0, 1)]);
    let wait = ValueWait {
        address,
        comparison,
        reference,
        mask,
    };
    static SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 12 {
        tracing::debug!(
            address = format_args!("{address:#x}"),
            comparison,
            reference,
            ?mask,
            met = wait.met(),
            "command lists: a list waits for a memory value"
        );
    }
    #[cfg(feature = "diagnostics")]
    if let Some(host) = host_list(this) {
        crate::diag::capture::op(std::ptr::from_ref(host) as usize, || {
            format!(
                "WAIT VALUE at {address:#x} comparison {comparison} reference {reference:#x} mask {mask:#x?} met {}",
                wait.met()
            )
        });
    }
    cut(this, wait);
}
extern "system" fn wait_value(this: This, address: u64, comparison: u32, reference: u32, mask: u32, _flags: u32) {
    wait_for(this, address, comparison, u64::from(reference), Some(mask));
}
extern "system" fn wait_value64(this: This, address: u64, comparison: u32, reference: u64, _flags: u32) {
    wait_for(this, address, comparison, reference, None);
}

fn groups_after_the_builds(this: This, count: u32, groups: *const u8) -> bool {
    if this.is_null() {
        return false;
    }
    let Some(due) = (unsafe { &mut *this.cast_mut().cast::<List>() }).due.as_deref_mut() else { return false };
    if !one_lot::goes_on_past_groups() {
        return false;
    }
    let Some(after_copies) = crate::submission::barriers::turns_answers_after_copies(count, groups) else { return false };
    due.then_waits_by_group(after_copies);
    true
}

extern "system" fn barrier_groups(this: This, count: u32, groups: *const u8) {
    let _zone = coroq_telemetry::zone_fine!("list: barrier groups");
    split_proof::groups(this, count, groups);
    #[cfg(feature = "diagnostics")]
    if count > 0 {
        crate::diag::copy_counts::add(crate::diag::copy_counts::C::WaitsForGroups, 1);
    }
    if groups_after_the_builds(this, count, groups) {
        return;
    }
    let early = crate::presentation::upscale::rr::early_armed();
    if count > 0
        && on_compute(this)
        && (early || crate::submission::barriers::compute_side::needs_graphics(count, groups))
    {
        direct_part(this, Direct::Layout);
    }
    cut_before(this, crate::host::arc::commands::barriers(count as usize));
    if count > 0 && early {
        with_state(this, |list, state| crate::presentation::upscale::rr::before_discard(list, state, count, groups));
    }
    if count > 0
        && let Some(list) = host_list(this)
    {
        let _orders = crate::submission::barriers::title_groups(list, count, groups);
        #[cfg(feature = "diagnostics")]
        if _orders {
            crate::submission::barriers::title_ordered_indirect(list);
        }
    }
}

extern "system" fn write32(this: This, address: u64, value: u32, _flush: u32, _flags: u32) {
    split_proof::plain(this, split_proof::VALUE, || [(0, address), (0, 32), (0, 1)]);
    crate::submission::queue::host_queues::write(crate::submission::queue::host_queues::WRITE_VALUE32);
    value_written(this, address, u64::from(value));
    write_value(this, address, Written::Value(u64::from(value)), 4);
}
extern "system" fn write64(this: This, address: u64, value: u64, _flush: u32, flags: u32) {
    const GPU_TIMESTAMP: u32 = 1;
    const SYSTEM_TIMESTAMP: u32 = 2;
    split_proof::plain(this, split_proof::VALUE, || [(0, address), (0, 64 + u64::from(flags)), (0, 1)]);
    let what = match flags {
        GPU_TIMESTAMP => Written::GpuTimestamp,
        SYSTEM_TIMESTAMP => Written::SystemTimestamp,
        _ => Written::Value(value),
    };
    crate::submission::queue::host_queues::write(match what {
        Written::GpuTimestamp => crate::submission::queue::host_queues::WRITE_GPU_CLOCK,
        Written::SystemTimestamp => crate::submission::queue::host_queues::WRITE_SYSTEM_CLOCK,
        _ => crate::submission::queue::host_queues::WRITE_VALUE64,
    });
    if let Written::Value(value) = what {
        value_written(this, address, value);
        write_value(this, address, what, 8);
    } else {
        defer_write(this, address, what, 8);
    }
}

fn write_value(this: This, address: u64, what: Written, bytes: usize) {
    if address != 0 && crate::host::late() && host_list(this).is_some() && waited(address, bytes) {
        crate::submission::queue::host_queues::write(crate::submission::queue::host_queues::WRITE_WAITED);
        end_at_write(this, address, what, bytes);
        return;
    }
    defer_write(this, address, what, bytes);
}

fn value_written(this: This, address: u64, value: u64) {
    let _zone = coroq_telemetry::zone_fine!("list: write a value");
    if address == 0 || this.is_null() {
        return;
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = value;
    #[cfg(feature = "diagnostics")]
    if let Some(host) = host_list(this) {
        crate::diag::capture::op(std::ptr::from_ref(host) as usize, || {
            format!("WRITE VALUE at {address:#x} value {value:#x}")
        });
    }
}

fn defer_write(this: This, address: u64, what: Written, bytes: usize) {
    if address == 0 {
        return;
    }
    if let Some(list) = host_list(this) {
        defer_write_on(list, address, what, bytes);
        return;
    }
    let _ = this;
    what.write(address as *mut u8, bytes);
}

fn defer_write_on(list: &crate::host::HostList, address: u64, what: Written, bytes: usize) {
    if crate::memory::streamed::card_pieces::holds(address, bytes as u64) {
        crate::memory::streamed::card_pieces::refused(crate::memory::streamed::card_pieces::Refused::ListWrite, address, bytes as u64);
        return;
    }
    crate::memory::buffer_objects::destination(address as usize, bytes);
    if crate::memory::regions::touches_owned(address as usize, bytes) {
        crate::memory::regions::refused(crate::memory::regions::Refused::Write, address as usize, bytes);
    }
    list.defer_write(address as *mut u8, what, bytes);
}

const METHODS: [(usize, *const ()); 52] = [
    (0, list_query as *const ()),
    (2, list_release as *const ()),
    (7, object::parent_device as *const ()),
    (8, list_type as *const ()),
    (9, close as *const ()),
    (10, reset as *const ()),
    (12, state::draw as *const ()),
    (13, state::draw_indexed as *const ()),
    (14, state::dispatch as *const ()),
    (15, copy_buffer_region as *const ()),
    (16, copy_texture_region as *const ()),
    (17, copy_resource as *const ()),
    (19, resolve as *const ()),
    (20, state::topology as *const ()),
    (21, state::viewports as *const ()),
    (22, state::scissors as *const ()),
    (23, state::blend_factor as *const ()),
    (24, state::stencil_ref as *const ()),
    (25, set_pipeline as *const ()),
    (26, barrier as *const ()),
    (32, state::heaps as *const ()),
    (33, ignored_state as *const ()),
    (34, ignored_state as *const ()),
    (35, state::compute_table as *const ()),
    (36, state::graphics_table as *const ()),
    (37, state::compute_constant as *const ()),
    (38, state::graphics_constant as *const ()),
    (39, state::compute_constants as *const ()),
    (40, state::graphics_constants as *const ()),
    (41, state::compute_view as *const ()),
    (42, state::graphics_view as *const ()),
    (43, state::compute_srv as *const ()),
    (44, state::graphics_srv as *const ()),
    (45, state::compute_uav as *const ()),
    (46, state::graphics_uav as *const ()),
    (47, state::index_buffer as *const ()),
    (48, state::vertex_buffers as *const ()),
    (50, state::targets as *const ()),
    (51, clear_dsv as *const ()),
    (52, clear_rtv as *const ()),
    (59, execute_indirect as *const ()),
    (60, copy_memory as *const ()),
    (68, state::depth_bounds as *const ()),
    (69, write32 as *const ()),
    (70, write64 as *const ()),
    (71, wait_value as *const ()),
    (72, wait_value64 as *const ()),
    (73, ignored_state as *const ()),
    (83, copy_texture_region_x as *const ()),
    (84, copy_resource_x as *const ()),
    (124, state::shading_rate as *const ()),
    (127, state::dispatch_mesh as *const ()),
];
const MORE_METHODS: [(usize, *const ()); 9] = [
    (28, begin_query as *const ()),
    (29, end_query as *const ()),
    (30, resolve_queries as *const ()),
    (78, dispatch_x as *const ()),
    (98, state::dispatch_mesh_x as *const ()),
    (99, driver_hint as *const ()),
    (129, sync_cache as *const ()),
    (130, sync_wait as *const ()),
    (137, reset_x as *const ()),
];

const fn newer_slot(slot: usize) -> usize {
    if slot >= 59 { slot + 2 } else { slot }
}

const NEWER_METHODS: [(usize, *const ()); 3] = [
    (142, state::quad_mask as *const ()),
    (146, barrier_groups as *const ()),
    (148, allocate_upload as *const ()),
];

const fn list_table(newer: bool) -> [*const (); 160] {
    let mut f = object::d3d12_object(object::missing_table::<LIST, 160>());
    let mut i = 0;
    while i < METHODS.len() + MORE_METHODS.len() {
        let (slot, method) = if i < METHODS.len() {
            METHODS[i]
        } else {
            MORE_METHODS[i - METHODS.len()]
        };
        f[if newer { newer_slot(slot) } else { slot }] = method;
        i += 1;
    }
    let mut i = 0;
    while newer && i < NEWER_METHODS.len() {
        f[NEWER_METHODS[i].0] = NEWER_METHODS[i].1;
        i += 1;
    }
    f
}

static LIST_FUNCTIONS: Table<160> = Table(list_table(false));
static NEWER_LIST_FUNCTIONS: Table<160> = Table(list_table(true));

#[cfg(test)]
mod legacy_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn alias_resolution_commits_both_owners_or_neither() {
        let a = Arc::new(1u8);
        let b = Arc::new(2u8);
        let weak = [Arc::downgrade(&a), Arc::downgrade(&b)];
        let alias = Barrier {
            kind: 1,
            flags: 3,
            first: Arc::as_ptr(&a).cast(),
            second: Arc::as_ptr(&b) as u64,
            last: 7,
        };
        let mut held = Vec::new();
        let mut hold = |owner: Arc<u8>| {
            let ptr = Arc::as_ptr(&owner).cast();
            held.push(owner);
            ptr
        };
        let missing = |r, _| (r == alias.first).then(|| a.clone());
        assert!(legacy_barrier(&alias, missing, &mut hold).is_none());
        assert_eq!(Arc::strong_count(&a), 1);
        let mapped = legacy_barrier(
            &alias,
            |r, uav| {
                assert!(!uav);
                Some(if r == alias.first {
                    a.clone()
                } else {
                    b.clone()
                })
            },
            hold,
        )
        .unwrap();
        assert_eq!(
            (mapped.first, mapped.second, mapped.flags, mapped.last),
            (alias.first, alias.second, 3, 7)
        );
        drop((a, b));
        assert!(weak.iter().all(|w| w.strong_count() == 1));
        drop(held);
        assert!(weak.iter().all(|w| w.upgrade().is_none()));
    }

    #[test]
    fn only_uavs_prefer_the_twin_and_null_operands_stay_global() {
        let twin = Arc::new(1u8);
        let weak = Arc::downgrade(&twin);
        let mut held = None;
        let uav = Barrier {
            first: Arc::as_ptr(&twin).cast(),
            ..UAV_BARRIER
        };
        let mapped = legacy_barrier(
            &uav,
            |_, prefer| prefer.then(|| twin.clone()),
            |owner| {
                let ptr = Arc::as_ptr(&owner).cast();
                held = Some(owner);
                ptr
            },
        )
        .unwrap();
        assert_eq!(mapped.first, uav.first);
        drop(twin);
        assert_eq!(weak.strong_count(), 1);
        drop(held);
        assert!(weak.upgrade().is_none());
        for kind in [1, 2] {
            let global = Barrier {
                kind,
                ..UAV_BARRIER
            };
            let mapped = legacy_barrier(&global, LegacyOperand::resolve, |op| {
                assert!(matches!(op, LegacyOperand::Global));
                std::ptr::null()
            })
            .unwrap();
            assert!(mapped.first.is_null() && mapped.second == 0);
        }
        assert!(legacy_barrier::<()>(&uav, |_, _| None, |_| unreachable!()).is_none());
    }
}
