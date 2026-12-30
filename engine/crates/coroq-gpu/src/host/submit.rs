// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port adding the finish-recording zone marker
// (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use super::*;
use super::behind_flights::{
    CARD_ORDER, FILL_LATE, PLANNED, Planned, blocked_by, join_copy_ranges, join_ranges,
    late_blocked, plan_card_order, recheck_plan, stale_under_flights, touches,
};
use super::card_copies::QUEUE_ORDER;
use super::clock::{stood, working};
use super::deferred::{Batch, Step};
use super::flights::{
    Flight, LATE_STATS, LINE_MOVED, Late, Line, RELAY_MOVED, SWEEP_SETTLE_MS, Sent,
    WHY_READ, WHY_ROOM, WHY_STALE, closed_in_line, closed_ranges, flying, in_air_changed, late_most, line,
    relay_wait,
};
use super::landing::{declarations, hand_back, late_threads, read_backs};
use super::objects::bury;
use super::queue_order::{PreludeNotes, Touch};
use super::removal::submitting;
use crate::diag::long_present::{self, Part};
use crate::diag::long_send::{self, Call};
use crate::overlay::bench::drain;
#[cfg(feature = "diagnostics")]
use super::flights::{READ_SETTLES, ReadSettle, unfinished_flights};

fn signal_result<T, E: std::fmt::Display, D>(
    result: Result<T, E>,
    what: &str,
    status: impl FnOnce(&E) -> Option<D>,
    fatal: impl FnOnce(String, Option<D>) -> T,
) -> T {
    match result {
        Ok(sent) => sent,
        Err(e) => {
            let reason = status(&e);
            fatal(format!("{what} ({e})"), reason)
        }
    }
}

impl Host {
    fn submission_result<T>(
        &self,
        result: windows::core::Result<T>,
        what: &str,
        runs: &[&HostList],
        submission: u64,
    ) -> T {
        signal_result(
            result,
            what,
            |e| removal::removal_reason(unsafe { self.device.GetDeviceRemovedReason() }, e.code()),
            |text, reason| finish_failure(Some(self), text, reason, runs, mesh_trail::Scope::Direct(submission)),
        )
    }
}

mod behind;
mod fold;
mod preparation;
pub(super) mod turn;
use preparation::Preparation;
use turn::Turn;

struct HeapCut<S: FnMut(u64)> {
    send: S,
    number: u64,
    fired: bool,
}

fn cut_at_the_send() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FED_HEAP_LATE_CUT").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the fed graphics heap: writes in place stop just before a submission is sent (COROQ_FED_HEAP_LATE_CUT=0: as \
             soon as its copies are taken, before its lists are finished)"
        );
        on
    })
}

impl<S: FnMut(u64)> HeapCut<S> {
    fn of(cut: bool, number: u64, send: S) -> Option<Self> {
        cut.then(|| HeapCut { send, number, fired: false })
    }

    fn fire(&mut self) {
        if !self.fired {
            self.fired = true;
            (self.send)(self.number);
        }
    }
}

impl<S: FnMut(u64)> Drop for HeapCut<S> {
    fn drop(&mut self) {
        self.fire();
    }
}

fn cut_heap(host: &Host, number: u64) -> Option<HeapCut<impl FnMut(u64)>> {
    HeapCut::of(crate::memory::fed_heap::cut(number), number, |cut| {
        super::issue::put(host, super::issue::Call::HeapExecuted(cut));
    })
}

pub(super) static STARTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(super) static FINISHED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DONE_ON_CARD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn submissions() -> (u64, u64) {
    (STARTED.load(Ordering::Acquire), FINISHED.load(Ordering::Acquire))
}

fn forced_sweep(waited: std::time::Duration) {
    static FORCED: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];
    let ms = waited.as_millis() as u64;
    let count = FORCED[0].fetch_add(1, Ordering::Relaxed) + 1;
    let longest = FORCED[1].fetch_max(ms, Ordering::Relaxed).max(ms);
    if ms >= FORCED_SWEEP_SAID_MS {
        tracing::info!(
            target: "coroq_gpu::host",
            ms,
            count,
            longest_ms = longest,
            "submissions: the sweep drained the batches in flight (forced every {} s while the line never empties)",
            SWEEP_SETTLE_MS / 1000
        );
    }
}

const FORCED_SWEEP_SAID_MS: u64 = 20;

fn sweep_settle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SWEEP_SETTLE").is_ok_and(|v| v.trim() == "1");
        tracing::info!(target: "coroq_gpu::host", drain = on, "submissions: sweep behind flights (COROQ_SWEEP_SETTLE=1 drains first)");
        on
    })
}

static LAST_SWEEP_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn sweep_now() {
    sweep();
    LAST_SWEEP_MS.store(now_ms(), Ordering::Relaxed);
}

fn sweep() {
    tick();
    crate::submission::descriptor::stage::sweep();
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = now_ms();
    let last = LAST.load(Ordering::Relaxed);
    if now < last + 1000
        || LAST
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        return;
    }
    crate::pipeline::save_lists_soon();
    crate::memory::staging::sweep(now);
    crate::memory::shadow::let_go_idle();
    super::bind_trim::trim_idle_bind_spares();
    crate::memory::heaps::slab_sweep();
    crate::memory::direct_slab::reclaim();
    crate::raytracing::structures::trim_stale_snapshot();
    crate::raytracing::structures::trim_spare_slabs(false);
    crate::memory::alias_pool::trim_layouts();
}

#[cfg(test)]
pub(crate) static SAID_LATE_FOR_TEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn finished() -> u64 {
    let finished = FINISHED.load(Ordering::Acquire);
    #[cfg(test)]
    let finished = as_said_for_test(finished);
    finished
}

pub(super) fn title_told_after(submission: u64) {
    DONE_ON_CARD.fetch_max(submission, Ordering::AcqRel);
}

pub(crate) fn done_on_card() -> u64 {
    let done = DONE_ON_CARD.load(Ordering::Acquire).max(FINISHED.load(Ordering::Acquire));
    #[cfg(test)]
    let done = as_said_for_test(done);
    done
}

#[cfg(test)]
thread_local! {
    static SAID_DONE_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn as_said_for_test(done: u64) -> u64 {
    let done = done.saturating_sub(SAID_LATE_FOR_TEST.load(Ordering::Relaxed));
    if SAID_DONE_FOR_TEST.get() { done.max(started().saturating_sub(1)) } else { done }
}

#[cfg(test)]
pub(crate) fn said_done_for_test(meanwhile: impl FnOnce()) {
    SAID_DONE_FOR_TEST.set(true);
    meanwhile();
    SAID_DONE_FOR_TEST.set(false);
}

pub(crate) fn started() -> u64 {
    STARTED.load(Ordering::Acquire)
}

pub(super) static SUBMISSION_US: [std::sync::atomic::AtomicU64; 2] =
    [std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0)];

pub(super) static COPY_BACK: [std::sync::atomic::AtomicU64; 2] =
    [std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0)];

#[cfg(feature = "diagnostics")]
pub(super) fn timing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_GPU_TIMING").is_some_and(|v| v != "0"))
}

#[cfg(feature = "diagnostics")]
pub(crate) fn timing_run() -> bool {
    timing()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prologue {
    Textures,
    ChecksAndOpenUses,
    OpenUses,
    BarrierChecks,
    SmallCopies,
    Readbacks,
    FedHeap,
}

fn prologue_steps(copies_first: bool) -> &'static [Prologue] {
    use Prologue::*;
    if copies_first {
        &[OpenUses, SmallCopies, FedHeap, Textures, BarrierChecks, SmallCopies, Readbacks, FedHeap]
    } else {
        &[Textures, ChecksAndOpenUses, SmallCopies, Readbacks, FedHeap]
    }
}

fn copies_first() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_COPIES_FIRST").is_none_or(|v| v != "0");
        tracing::info!(on, "submissions: copies sent before the texture events (COROQ_COPIES_FIRST=0: after them)");
        on
    })
}

fn open_uses(runs: &[&HostList], check: bool) {
    #[cfg(not(feature = "diagnostics"))]
    let _ = check;
    let mut once = crate::memory::buffer_objects::SendOnce::new(crate::memory::buffer_objects::send_once());
    for l in runs.iter() {
        #[cfg(feature = "diagnostics")]
        if check {
            crate::submission::barriers::submitted(l);
        }
        let used = l.claim_open_uses();
        for object in used.iter().filter(|o| o.in_class()) {
            crate::memory::buffer_objects::lock_event(object);
            if !once.admit(std::sync::Arc::as_ptr(object) as usize, object.len) {
                continue;
            }
            if let crate::memory::buffer_objects::Closed::Sent(bytes) = crate::memory::shadow::object_written(object) {
                once.sent(bytes);
                crate::memory::buffer_objects::sent_at_submission(bytes);
            }
        }
        #[cfg(feature = "diagnostics")]
        if !used.is_empty() {
            crate::memory::buffer_objects::submitting(used);
        }
    }
    #[cfg(feature = "diagnostics")]
    crate::memory::buffer_objects::check::sweep();
}

struct GroupPlan<'a> {
    submitted: Turn<'a>,
    bounds: Vec<usize>,
    scratch: Box<early::Scratch>,
    limited: bool,
}

impl Host {
    pub(crate) fn execute(&self, runs: &[&HostList]) {
        let _releases = super::objects::release::ReleaseScope::enter();
        let _ = self.submit(runs, false, false, crate::submission::queue::host_queues::GRAPHICS, [0; 2], None);
    }

    pub(super) fn signal(&self, submitted: &mut [u64; 2], queue: usize) -> windows::core::Result<u64> {
        submitted[queue] += 1;
        let value = submitted[queue];
        super::compute_queue::tally::signalled(queue);
        super::issue::signal(&self.queues[queue], &self.fences[queue], value, "a host queue's fence could not be signalled")?;
        self.signalled[queue].store(value, Ordering::Release);
        super::present_queue::sent(self, queue, value);
        Ok(value)
    }

    pub(super) fn execute_and_signal(
        &self,
        submitted: &mut [u64; 2],
        queue: usize,
        lists: &[Option<ID3D12CommandList>],
    ) -> windows::core::Result<u64> {
        if !lists.is_empty() || super::sends::held_pending() {
            crate::diag::card_time::record_send(self, queue);
            unsafe { self.execute_lists(queue, lists) };
        }
        #[cfg(feature = "diagnostics")]
        {
            let other = crate::submission::queue::host_queues::other(queue);
            let waited = self.waited.lock().unwrap_or_else(|e| e.into_inner())[queue];
            let done = unsafe { self.fences[other].GetCompletedValue() };
            crate::submission::queue::host_queues::sent(queue, self.signalled[other].load(Ordering::Acquire) > waited.max(done));
        }
        #[cfg(not(feature = "diagnostics"))]
        crate::submission::queue::host_queues::sent(queue, false);
        self.signal(submitted, queue)
    }

    fn send_groups(
        &self,
        submitted: &mut [u64; 2],
        queue: usize,
        lists: &[Option<ID3D12CommandList>],
        ends: &[usize],
        split: bool,
    ) -> windows::core::Result<(Vec<u64>, u64, bool)> {
        let mut marks = Vec::with_capacity(ends.len() + 1);
        let split = split
            && queue == crate::submission::queue::host_queues::GRAPHICS
            && !lists.is_empty()
            && super::sends::held_pending();
        if split {
            crate::diag::card_time::record_send(self, queue);
            unsafe { self.execute_lists(queue, &[]) };
            marks.push(self.signal(submitted, queue)?);
            crate::submission::queue::host_queues::marked(queue);
            super::compute_queue::prelude_split();
        }
        let mut start = 0;
        for &end in ends {
            crate::diag::card_time::record_send(self, queue);
            unsafe { self.execute_lists(queue, &lists[start..end]) };
            marks.push(self.signal(submitted, queue)?);
            crate::submission::queue::host_queues::marked(queue);
            start = end;
        }
        let last = self.execute_and_signal(submitted, queue, &lists[start..])?;
        Ok((marks, last, split))
    }

    pub(crate) fn execute_late(&self, lists: Vec<crate::submission::list::Detached>, order: Vec<usize>, queue: usize, after: [u64; 2]) {
        let _releases = super::objects::release::ReleaseScope::enter();
        drop(self.execute_late_in(lists, order, queue, after, None, None));
    }

    fn execute_late_in<'a>(
        &'a self,
        lists: Vec<crate::submission::list::Detached>,
        order: Vec<usize>,
        queue: usize,
        after: [u64; 2],
        held: Option<Turn<'a>>,
        seen: Option<&mut early::Seen>,
    ) -> Option<Turn<'a>> {
        if order.is_empty() {
            crate::submission::list::recycle(lists, &order);
            return held;
        }
        let _zones = crate::diag::submit_zones::enter_zone(crate::diag::submit_zones::SubmitZone::Join);
        late_threads();
        let sent = {
            let runs: Vec<&HostList> = order.iter().map(|&i| lists[i].host()).collect();
            self.submit(&runs, true, false, queue, after, held)
        };
        let Some((submitted, sent)) = sent else {
            crate::submission::list::recycle(lists, &order);
            return None;
        };
        super::mesh_lifetime::submitted(self, &sent, &lists, &order);
        let sweep_after = sent.sweep_after;
        if let Some(seen) = seen {
            seen.queue = sent.queue;
            seen.fence = sent.fence;
            seen.wrote.clear();
            join_ranges(
                &mut seen.wrote,
                sent.back
                    .iter()
                    .flat_map(|(_, ranges)| ranges.iter().copied())
                    .chain(sent.backs.iter().copied())
                    .chain(closed_in_line(&sent.closed).map(|(_, a, b)| (a, b)))
                    .chain(sent.writes.iter().map(|&(at, _, bytes, _)| (at, at.saturating_add(bytes)))),
            );
        }
        let most = {
            let mut line = line();
            let Line { line: items, written, by_copy, lists: flying, .. } = &mut *line;
            join_ranges(
                written,
                sent.back
                    .iter()
                    .flat_map(|(_, ranges)| ranges.iter().copied())
                    .chain(sent.backs.iter().copied())
                    .chain(closed_in_line(&sent.closed).map(|(_, a, b)| (a, b))),
            );
            join_copy_ranges(
                by_copy,
                sent.back
                    .iter()
                    .flat_map(|(shadow, ranges)| {
                        let owner = std::sync::Arc::as_ptr(shadow) as usize;
                        ranges.iter().map(move |&(a, b)| (owner, a, b))
                    })
                    .chain(sent.backs.iter().map(|&(a, b)| (0, a, b)))
                    .chain(closed_in_line(&sent.closed)),
            );
            in_air_changed(written, by_copy);
            *flying += order.len();
            turn::in_the_air(*flying);
            super::submit_check::sent(sent.number, sent.queue, sent.fence, order.len());
            items.push(Late::Run(Flight {
                bench: drain::batch(),
                number: sent.number,
                queue: sent.queue,
                fence: sent.fence,
                copies: sent.copies,
                lists,
                order,
                card: sent.card,
                back: sent.back,
                closed: sent.closed,
                backs: sent.backs,
                touch: sent.touch,
                layers: sent.layers,
                sent_at: sent.sent_at,
            }));
            items.extend(sent.writes.into_iter().map(|(at, what, bytes, mark)| Late::Write(at, what, bytes, mark)));
            *flying >= late_most()
        };
        LATE_STATS[0].fetch_add(1, Ordering::Relaxed);
        crate::diag::frame_chain::wakes(crate::diag::frame_chain::key::RELAYED);
        RELAY_MOVED.notify_one();
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Most);
        if most && !turn::stands_last() {
            early::waited();
            turn::stand();
        } else {
            LINE_MOVED.notify_one();
        }
        if sweep_after {
            crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Sweep);
            sweep_now();
        }
        Some(submitted)
    }

    pub(crate) fn send_in_groups(&self, lists: &[crate::device::object::This], queue: usize) -> bool {
        let mode = early::mode();
        if mode == early::Mode::Off || lists.len() < 2 || !early::TURNS.on() {
            return false;
        }
        early::looked();
        let sent = self.signalled[queue].load(Ordering::Acquire);
        if !early::should_split(sent, early::max_inflight(), || unsafe { self.fences[queue].GetCompletedValue() }) {
            early::busy();
            return false;
        }
        if early::named_twice(lists) {
            early::refused(early::Why::Twice);
            return false;
        }
        let _releases = super::objects::release::ReleaseScope::enter();
        let planned = {
            let hosts: Vec<Vec<&HostList>> = lists.iter().map(|&l| crate::submission::list::host_lists_of(l)).collect();
            self.plan_groups(&hosts, early::least(), queue)
        };
        let Some(plan) = planned else {
            return false;
        };
        if mode == early::Mode::Plan {
            return false;
        }
        self.send_planned(plan, queue, |a, b| {
            crate::submission::list::detach(&lists[a..b])
        });
        true
    }

    fn plan_groups<'a>(
        &'a self,
        hosts: &[Vec<&HostList>],
        least: u64,
        queue: usize,
    ) -> Option<GroupPlan<'a>> {
        let stride = super::arc::load::target(queue, hosts.iter().map(Vec::len))
            .filter(|_| early::mode() == early::Mode::Live);
        let weight: u64 = hosts.iter().flatten().map(|&h| early::weight(h)).sum();
        if weight < least && stride.is_none() {
            early::planned(std::time::Instant::now(), true, 0);
            return None;
        }
        let all: Vec<&HostList> = hosts.iter().flatten().copied().collect();
        Preparation::start(&all);
        super::middle::goes_first();
        let submitted = turn::take(&self.submitted);
        let started = std::time::Instant::now();
        let mut scratch = early::Scratch::take();
        {
            let line = line();
            scratch.written.extend_from_slice(&line.written);
            scratch.by_copy.extend_from_slice(&line.by_copy);
        }
        scratch.fill(hosts);
        let lots = scratch.lots();
        let (mut bounds, missed) = early::cut(lots, early::groups(), least, early::refused);
        let limited = stride.is_some_and(|step| {
            early::subdivide(lots, &mut bounds, step, hosts.iter().map(Vec::len))
        });
        early::planned(started, false, missed);
        if bounds.len() <= 2 {
            scratch.keep();
            return None;
        }
        Some(GroupPlan {
            submitted,
            bounds,
            scratch,
            limited,
        })
    }

    fn send_planned<'a>(
        &'a self,
        plan: GroupPlan<'a>,
        queue: usize,
        mut take: impl FnMut(usize, usize) -> (Vec<crate::submission::list::Detached>, Vec<usize>),
    ) -> Vec<(usize, u64)> {
        let GroupPlan {
            submitted,
            bounds,
            scratch,
            limited,
        } = plan;
        let lots = scratch.lots();
        let mut call = early::Call::begin();
        let mut held = Some(submitted);
        let mut groups = Vec::with_capacity(bounds.len() - 1);
        for (g, w) in bounds.windows(2).enumerate() {
            let (taken, order) = take(w[0], w[1]);
            let mut seen = early::Seen::default();
            held = self.execute_late_in(taken, order, queue, [0; 2], held, Some(&mut seen));
            if seen.fence > 0 {
                call.sent(g, &seen, &lots[w[1]..]);
                groups.push((seen.queue, seen.fence));
            }
        }
        drop(held);
        if limited && groups.len() > 1 {
            super::arc::load::limited(lots.len(), groups.len());
        }
        scratch.keep();
        groups
    }

    pub(crate) fn run_own(&self, list: &ID3D12GraphicsCommandList, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        self.send_own(None, list, fence, value).map(drop)
    }

    pub(crate) fn run_over_picture(
        &self,
        origin: super::frame_time::Origin,
        list: &ID3D12GraphicsCommandList,
        fence: &ID3D12Fence,
        value: u64,
    ) -> windows::core::Result<()> {
        let _submitted = self.picture_finished();
        self.send_own(Some(origin), list, fence, value).map(drop)
    }

    pub(crate) fn run_for_present_over_picture(
        &self,
        list: &ID3D12GraphicsCommandList,
        fence: &ID3D12Fence,
        value: u64,
    ) -> windows::core::Result<super::queue_lock::graphics::Turn> {
        let _submitted = self.picture_finished();
        self.run_for_present(list, fence, value)
    }

    #[cfg(test)]
    pub(crate) fn turn_for_test(&self) -> impl Sized + '_ {
        turn::take(&self.submitted)
    }

    #[cfg(test)]
    pub(crate) fn a_title_list_begins_for_test(&self, before: impl FnOnce()) {
        let _submitted = turn::take(&self.submitted);
        before();
        super::middle::begins(started() + 1, true, true, crate::submission::queue::host_queues::GRAPHICS);
    }

    fn picture_finished(&self) -> Turn<'_> {
        let submitted = turn::take(&self.submitted);
        let _part = long_present::inside(Part::WorkBefore);
        self.graphics_send(crate::submission::queue::host_queues::SEND_LAYER_PASSES, |_| false);
        submitted
    }

    pub(crate) fn nr_adapter(&self) -> Option<windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_DESC1> {
        unsafe { self.adapter.as_ref()?.GetDesc1() }.ok()
    }

    pub(crate) fn run_for_present(
        &self,
        list: &ID3D12GraphicsCommandList,
        fence: &ID3D12Fence,
        value: u64,
    ) -> windows::core::Result<super::queue_lock::graphics::Turn> {
        self.send_own(Some(super::frame_time::Origin::Generation), list, fence, value)
    }

    fn send_own(
        &self,
        timed: Option<super::frame_time::Origin>,
        list: &ID3D12GraphicsCommandList,
        fence: &ID3D12Fence,
        value: u64,
    ) -> windows::core::Result<super::queue_lock::graphics::Turn> {
        use super::queue_lock::graphics;
        let before = long_present::inside(Part::WorkBefore);
        crate::memory::alias_pool::tiles::ahead_of(self, false);
        super::issue::drain(super::issue::Why::Own);
        super::fence_state::send_gate("a list of the layer's own");
        drop(before);
        let at = crate::submission::queue::host_queues::GRAPHICS;
        let one = [Some(list.cast()?)];
        let whose = timed.unwrap_or(super::frame_time::Origin::Other);
        let of = whose.name();
        super::queue_trail::sends::sending_our_own(whose);
        let send = |lists: &[Option<ID3D12CommandList>]| {
            let turn = graphics::Turn::begin();
            let _part = long_present::inside(Part::Lists);
            let together = |lists: &[Option<ID3D12CommandList>]| unsafe {
                crate::host::queue_lock::serial(|| {
                    let _long = long_send::inside(Call::Execute, "graphics", of, lists.len());
                    self.queues[at].ExecuteCommandLists(lists);
                });
            };
            super::alone::sent(&self.queues[at], lists, together);
            let _long = long_send::inside(Call::Signal, "graphics", of, 0);
            unsafe { self.queues[at].Signal(fence, value)? };
            Ok::<_, windows::core::Error>(turn)
        };
        let turn = match timed.filter(|_| !graphics::inside()) {
            Some(origin) => self.stamped(origin, at, &one, send)?,
            None => send(&one)?,
        };
        drain::signalled(drain::Queue::Graphics, fence, value);
        let mark = super::clock::ClockMark::Private(fence.clone(), value);
        if turn.held() {
            self.card_mark_now(at, mark);
        } else {
            self.card_mark(at, mark);
        }
        Ok(turn)
    }

    pub(crate) fn signal_own(&self, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        super::issue::drain(super::issue::Why::Own);
        if let Some(queue) = super::present_queue::swap_chain_queue() {
            return queue.signal(fence, value);
        }
        self.signal_graphics(fence, value)
    }

    pub(crate) fn signal_graphics(&self, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        super::issue::drain(super::issue::Why::Own);
        let _long = long_send::inside(Call::Signal, "graphics", "a fence of ours", 0);
        unsafe { self.queues[crate::submission::queue::host_queues::GRAPHICS].Signal(fence, value) }
    }

    pub(crate) fn graphics(&self) -> (&ID3D12CommandQueue, &ID3D12Fence) {
        let at = crate::submission::queue::host_queues::GRAPHICS;
        (&self.queues[at], &self.fences[at])
    }

    pub(crate) fn execute_own(&self, list: &HostList) -> (u64, u64) {
        late_threads();
        let _releases = super::objects::release::ReleaseScope::enter();
        let Some((submitted, sent)) = self.submit(&[list], true, true, crate::submission::queue::host_queues::GRAPHICS, [0; 2], None) else {
            return (0, 0);
        };
        let (number, behind) = (sent.number, sent.fence);
        {
            let mut line = line();
            let Line { line: items, written, by_copy, lists: flying, .. } = &mut *line;
            join_ranges(
                written,
                sent.back
                    .iter()
                    .flat_map(|(_, ranges)| ranges.iter().copied())
                    .chain(sent.backs.iter().copied())
                    .chain(closed_in_line(&sent.closed).map(|(_, a, b)| (a, b))),
            );
            join_copy_ranges(
                by_copy,
                sent.back
                    .iter()
                    .flat_map(|(shadow, ranges)| {
                        let owner = std::sync::Arc::as_ptr(shadow) as usize;
                        ranges.iter().map(move |&(a, b)| (owner, a, b))
                    })
                    .chain(sent.backs.iter().map(|&(a, b)| (0, a, b)))
                    .chain(closed_in_line(&sent.closed)),
            );
            in_air_changed(written, by_copy);
            *flying += 1;
            super::submit_check::sent(number, sent.queue, sent.fence, 0);
            items.push(Late::Run(Flight {
                bench: drain::batch(),
                number,
                queue: sent.queue,
                fence: sent.fence,
                copies: sent.copies,
                lists: Vec::new(),
                order: Vec::new(),
                card: sent.card,
                back: sent.back,
                closed: sent.closed,
                backs: sent.backs,
                touch: sent.touch,
                layers: sent.layers,
                sent_at: sent.sent_at,
            }));
            items.extend(sent.writes.into_iter().map(|(at, what, bytes, mark)| Late::Write(at, what, bytes, mark)));
        }
        LATE_STATS[0].fetch_add(1, Ordering::Relaxed);
        LINE_MOVED.notify_one();
        crate::diag::frame_chain::wakes(crate::diag::frame_chain::key::RELAYED);
        RELAY_MOVED.notify_one();
        drop(submitted);
        (number, behind)
    }

    fn flush_folded(
        &self,
        number: u64,
        compute: bool,
        runs: &[&HostList],
        work: &mut Vec<fold::Work>,
        lists: &mut Vec<Option<ID3D12CommandList>>,
    ) {
        if work.is_empty() {
            return;
        }
        let work = std::mem::take(work);
        let of_compute = |w: &fold::Work| match w {
            fold::Work::Sync => true,
            fold::Work::Folded { at, .. } => runs[*at].list.on_compute(),
        };
        if let Some(list) = self.record_folded(number, &work, compute && work.iter().all(of_compute)) {
            lists.push(Some(list));
            fold::tally::recorded(&work);
            super::objects::retire(work);
            return;
        }
        fold::tally::sent_after_all(&work);
        for w in &work {
            match w {
                fold::Work::Sync => {
                    if let Some(sync) = self.record_waits_again(number, compute) {
                        lists.push(Some(sync));
                    }
                }
                fold::Work::Folded { at, .. } => {
                    runs[*at].join_recording();
                    lists.push(Some(sent_for(&self.device, runs[*at])));
                }
            }
        }
    }

    fn record_folded(&self, number: u64, work: &[fold::Work], compute: bool) -> Option<ID3D12CommandList> {
        let (lease, small) = self.open_small_list(compute)?;
        let name = if work.iter().all(|w| matches!(w, fold::Work::Sync)) {
            "layer: title's waits for earlier work, recorded again"
        } else {
            "layer: barriers of title lists left out"
        };
        crate::diag::card_time::open_engine_list_timing(&small, false, name);
        let recorded = fold::record(&small, work).is_ok();
        if recorded {
            crate::diag::card_time::close_engine_list_timing(&small);
        }
        let closed = unsafe { small.Close() }.is_ok();
        let out = if recorded && closed { small.cast().ok() } else { None };
        super::sends::park_prologue(number, (lease, small), Vec::new());
        out
    }

    fn submit<'a>(
        &'a self,
        runs: &[&HostList],
        late: bool,
        own: bool,
        queue: usize,
        after: [u64; 2],
        held: Option<Turn<'a>>,
    ) -> Option<(Turn<'a>, Sent)> {
        let queue = if late { queue } else { crate::submission::queue::host_queues::GRAPHICS };
        let mut preparation = Preparation::start(runs);
        empty_list(&self.device);
        let _zones = crate::diag::submit_zones::open_submission_zone();
        #[cfg(feature = "diagnostics")]
        let called = std::time::Instant::now();
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::mark_submission_entry();
        let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::Begin);
        let mut submitted = held.unwrap_or_else(|| {
            if !own {
                super::middle::goes_first();
            }
            turn::take(&self.submitted)
        });
        crate::submission::draw::heap_refresh_ahead(runs);
        let _calls = super::issue::Section::enter(
            preparation.threaded(late, own, queue),
            super::issue::Why::Submission,
        );
        let _retire = crate::submission::retire::submitting();
        #[cfg(feature = "diagnostics")]
        let locked = std::time::Instant::now();
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Plan);
        let was_working = working(true);
        submitting(1, runs.len());
        if late {
            plan_card_order(runs);
        } else {
            PLANNED.with(|p| p.borrow_mut().clear());
        }
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Blocked);
        if !late {
            self.settle(&mut submitted, WHY_SYNC);
        } else if let Some(why) = late_blocked(runs) {
            early::waited();
            if why == WHY_READ {
                #[cfg(feature = "diagnostics")]
                let read_settle = ReadSettle::begin(runs);
                relay_wait(why, |line| blocked_by(&line.written, &line.by_copy, runs, false).is_none());
                #[cfg(feature = "diagnostics")]
                read_settle.end();
            } else {
                self.settle(&mut submitted, why);
            }
        }
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Sweep);
        tick();
        let behind = late && flying();
        let drains = behind && sweep_settle();
        let every = if drains { SWEEP_SETTLE_MS } else { 1000 };
        let due = !behind || now_ms() > LAST_SWEEP_MS.load(Ordering::Relaxed) + every;
        let sweep_after = due && late && !drains && !own;
        if due && !late {
            sweep_now();
        } else if due && drains {
            early::waited();
            let waiting = std::time::Instant::now();
            self.settle(&mut submitted, WHY_SYNC);
            forced_sweep(waiting.elapsed());
            #[cfg(feature = "diagnostics")]
            {
                READ_SETTLES[6].fetch_add(1, Ordering::Relaxed);
                READ_SETTLES[7].fetch_add(waiting.elapsed().as_micros() as u64, Ordering::Relaxed);
            }
            sweep_now();
        }
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Begin);
        let behind = late && flying();
        crate::submission::descriptor::make_waiting();
        crate::submission::slotfree::send();
        let this_submission = STARTED.fetch_add(1, Ordering::AcqRel) + 1;
        super::list_fence::submitted(runs, this_submission);
        super::middle::begins(this_submission, !own, late, queue);
        if !late && !own {
            super::middle::goes_at_once(runs);
        }
        if queue == crate::submission::queue::host_queues::GRAPHICS {
            self.order(crate::submission::queue::host_queues::GRAPHICS, after[crate::submission::queue::host_queues::COMPUTE], crate::submission::queue::host_queues::WHY_TITLE);
        }
        let floor = self.title_ordered(queue, after);
        crate::submission::queue::host_queues::submitted(queue);
        super::compute_queue::submitted(queue);
        if !own && queue == crate::submission::queue::host_queues::COMPUTE {
            super::frame_time::overlap::sent(runs.len());
        }
        let compute = super::compute_queue::takes_compute_lists(queue);
        let setup = runs.iter().any(|r| r.repeat().syncs);
        for r in runs {
            let repeat = r.repeat();
            if repeat.again {
                crate::submission::queue::host_queues::repeated(queue, repeat.syncs, repeat.worked);
            }
        }
        if setup && queue == crate::submission::queue::host_queues::GRAPHICS {
            self.order(crate::submission::queue::host_queues::GRAPHICS, submitted[crate::submission::queue::host_queues::COMPUTE], crate::submission::queue::host_queues::WHY_SETUP);
        }
        let _uploads = super::sends::uploads_in_call().then(|| preparation.hold_prologue(self, queue));
        self.object_send(this_submission);
        crate::memory::shadow::preparing(this_submission);
        let started = std::time::Instant::now();
        #[cfg(feature = "diagnostics")]
        let (lock, before) = ((locked - called).as_micros() as u64, (started - locked).as_micros() as u64);
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::add(crate::diag::copy_counts::C::Submissions, 1);
        let mut native_compute = Vec::new();
        let mut lists: Vec<Option<ID3D12CommandList>> = Vec::with_capacity(2 * runs.len());
        let mut firsts = Vec::with_capacity(runs.len());
        let mut batch = Batch::of_a_submission();
        let mut settled = std::time::Duration::ZERO;
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::AskOnce);
        crate::diag::vm_calls::set(crate::diag::vm_calls::SubmissionPhase::AskOnce);
        {
            let mut spans: FastMap<usize, (usize, usize)> = FastMap::default();
            for list in runs {
                for step in &list.deferred().copies {
                    if let Step::Refresh(shadow, address, len, _) = step
                        && !shadow.unwatched()
                    {
                        let span = spans
                            .entry(std::sync::Arc::as_ptr(shadow) as usize)
                            .or_insert((*address, *address + *len));
                        *span = (span.0.min(*address), span.1.max(*address + *len));
                    }
                }
            }
            PLANNED.with(|p| {
                let one_pass = plan_reads::one_pass();
                for planned in p.borrow().values() {
                    let mut add = |shadow: &std::sync::Arc<crate::memory::shadow::Shadow>, a: usize, b: usize| {
                        if shadow.unwatched() {
                            return;
                        }
                        let span = spans.entry(std::sync::Arc::as_ptr(shadow) as usize).or_insert((a, b));
                        *span = (span.0.min(a), span.1.max(b));
                    };
                    if one_pass {
                        plan_reads::planned_reads(planned).for_each(|(shadow, a, b)| add(shadow, a, b));
                        continue;
                    }
                    let pieces: Vec<(&std::sync::Arc<crate::memory::shadow::Shadow>, usize, usize)> = match planned {
                        Planned::Copy(source, _, src, len, _) => vec![(source, *src, *src + *len)],
                        Planned::Refresh(pieces) => pieces.iter().map(|(w, a, b)| (w, *a, *b)).collect(),
                        Planned::Wait(..) => Vec::new(),
                    };
                    for (shadow, a, b) in pieces {
                        add(shadow, a, b);
                    }
                }
            });
            let ranges: Vec<(usize, usize)> = spans.into_values().collect();
            crate::memory::watch::ask_once(&ranges);
            if late && recheck_plan() && late_blocked(runs) == Some(WHY_READ) {
                early::waited();
                let settling = std::time::Instant::now();
                {
                    let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::RelayWait);
                    relay_wait(WHY_READ, |line| blocked_by(&line.written, &line.by_copy, runs, false).is_none());
                }
                let waited = settling.elapsed();
                CARD_ORDER[7].fetch_add(waited.as_micros() as u64, Ordering::Relaxed);
                settled += waited;
                crate::memory::watch::ask_once(&ranges);
            }
            if behind && stale_under_flights(runs) {
                early::waited();
                let settling = std::time::Instant::now();
                self.settle(&mut submitted, WHY_STALE);
                settled += settling.elapsed();
                crate::memory::watch::ask_once(&ranges);
            }
        }
        crate::diag::vm_calls::set(crate::diag::vm_calls::SubmissionPhase::Refresh);
        let mut noted = PreludeNotes::default();
        let mut pending_lists = Vec::new();
        let mut census = list_census::Census::default();
        let folding = folding_on(own);
        let graphics = queue == crate::submission::queue::host_queues::GRAPHICS;
        let mut behind_lists = behind::Behind::of(runs, late && graphics && may_differ(own));
        let mut folded: Vec<fold::Work> = Vec::new();
        let mut left_out = 0u64;
        let mut ends: Vec<usize> = Vec::new();
        let mut groups_of: Vec<usize> = Vec::with_capacity(runs.len());
        let waits_by_list = plan_reads::one_pass().then(|| {
            PLANNED.with(|p| {
                let waits = p.borrow();
                let waits = waits.values().filter_map(|v| match *v {
                    Planned::Wait(l, a, b) => Some((l, a, b)),
                    _ => None,
                });
                plan_reads::waits_by_list(waits, runs.len())
            })
        });
        for (i, list) in runs.iter().enumerate() {
            crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Steps);
            let scanned: Vec<(usize, usize)>;
            let waits: &[(usize, usize)] = match &waits_by_list {
                Some(by) => by.as_ref().map_or(&[][..], |by| &by[i][..]),
                None => {
                    scanned = PLANNED.with(|p| {
                        p.borrow().values().filter_map(|v| match v {
                            &Planned::Wait(l, a, b) if l == i => Some((a, b)),
                            _ => None,
                        }).collect()
                    });
                    &scanned
                }
            };
            if !waits.is_empty() {
                let met = |line: &Line| waits.iter().any(|&(a, b)| touches(&line.written, a, b));
                if met(&line()) {
                    early::waited();
                    let waiting = std::time::Instant::now();
                    {
                        let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::RelayWait);
                        relay_wait(WHY_READ, |line| !met(line));
                    }
                    let waited = waiting.elapsed();
                    FILL_LATE[1].fetch_add(1, Ordering::Relaxed);
                    FILL_LATE[2].fetch_add(waited.as_micros() as u64, Ordering::Relaxed);
                    crate::host::fill_way(crate::host::FILL_WAITED);
                    settled += waited;
                }
            }
            list.run_deferred(&mut batch);
            crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Preludes);
            firsts.push(lists.len());
            let repeat = list.repeat();
            if repeat.again && repeat.syncs {
                if folding {
                    folded.push(fold::Work::Sync);
                } else if let Some(sync) = self.record_waits_again(this_submission, compute) {
                    lists.push(Some(sync));
                }
            }
            crate::diag::card_time::place_engine_lists(i, queue);
            if list.released() {
                crate::submission::allocators::skipped();
                census.released();
            } else {
                #[cfg(feature = "diagnostics")]
                if list.untouched() {
                    crate::submission::allocators::sent_untouched();
                }
                let counted = list_census::census_on() || list_census::skip_on();
                let facts = (counted || folding).then(|| list.facts());
                if counted && let Some(facts) = facts {
                    census.list(list_census::classify(facts));
                }
                let idle = list_census::skip_on() && facts.is_some_and(list_census::is_idle);
                if !own {
                    super::middle::goes(list);
                }
                let made = self.guides_ahead(this_submission, list);
                let (ahead, apart) = self.keep_ahead(this_submission, list, made.is_some());
                let goes_behind = !idle
                    && !apart
                    && made.is_none()
                    && ahead.is_none()
                    && folded.is_empty()
                    && behind_lists.takes(i, runs, &lists, &ends);
                let barriers_only = folding
                    && !goes_behind
                    && !idle
                    && !apart
                    && made.is_none()
                    && ahead.is_none()
                    && facts.is_some_and(|f| list_census::classify(f) == list_census::Class::Barrier);
                let items = if barriers_only
                    && fold::can_fold_here(!folded.is_empty(), || {
                        let next = runs.get(i + 1).filter(|next| !next.released())?;
                        let repeat = next.repeat();
                        Some(fold::Next {
                            barriers: list_census::classify(next.facts()) == list_census::Class::Barrier
                                && next.list.foldable(),
                            repeat_sync: repeat.again && repeat.syncs,
                        })
                    }) {
                    list.list.folded()
                } else {
                    None
                };
                if items.is_none() && (made.is_some() || ahead.is_some() || !idle) {
                    self.flush_folded(this_submission, compute, runs, &mut folded, &mut lists);
                }
                if let Some(made) = made {
                    lists.push(Some(made));
                }
                if let Some(ahead) = ahead {
                    lists.push(Some(ahead));
                }
                if apart && !idle && lists.len() > ends.last().copied().unwrap_or(0) {
                    ends.push(lists.len());
                }
                list.layouts_submitted(this_submission);
                list.twins_submitted();
                if crate::memory::alias_pool::contents::watched() {
                    crate::memory::alias_pool::contents::submitted(list.id());
                }
                crate::diag::gpu_markers::submitted(list.markers.list.load(Ordering::Relaxed), queue, this_submission);
                if let Some(items) = items {
                    list.join_left_out();
                    folded.push(fold::Work::Folded { at: i, items });
                } else if idle {
                    list.join_left_out();
                    left_out += 1;
                } else if !goes_behind {
                    list.hair_trace.submitted(list, queue, this_submission, i);
                    if late && queue == crate::submission::queue::host_queues::COMPUTE
                        && let Some(candidate) = list.list.compute_list()
                    {
                        native_compute.push((lists.len(), candidate));
                    }
                    if crate::submission::record_workers::enabled() {
                        behind_lists.sent(i, list, lists.len());
                        pending_lists.push((lists.len(), *list));
                        lists.push(None);
                    } else {
                        lists.push(Some(sent_for(&self.device, list)));
                    }
                }
            }
            groups_of.push(ends.len());
            if late && list.ends_at_write() {
                self.flush_folded(this_submission, compute, runs, &mut folded, &mut lists);
                ends.push(lists.len());
            }
        }
        if late && !own {
            batch.fills_done();
            super::middle::begins_to_tell((this_submission, queue), runs);
        }
        self.flush_folded(this_submission, compute, runs, &mut folded, &mut lists);
        behind_lists.finish(&pending_lists);
        list_census::record(census, left_out);
        let drawn = lists.len();
        let declarations = declarations::prepare(runs);
        let mut copies_beside = None;
        if !own {
            let copies = crate::memory::copy_back::behind(self, runs, this_submission, (late, queue), &mut noted.moves);
            if let Some((behind, beside)) = copies {
                lists.push(Some(behind));
                copies_beside = beside;
            }
        }
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Flush);
        batch.flush();
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Snapshots);
        crate::memory::watch::ask_once_end();
        crate::diag::vm_calls::set(crate::diag::vm_calls::SubmissionPhase::Snapshot);
        {
            #[cfg(feature = "diagnostics")]
            let snapshots = std::time::Instant::now();
            crate::memory::shadow::take_snapshots();
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::add(crate::diag::copy_counts::C::SnapshotUs, snapshots.elapsed().as_micros() as u64);
        }
        crate::diag::vm_calls::set(crate::diag::vm_calls::SubmissionPhase::CardBefore);
        let flown = late;
        if flown && self.card_results_low() {
            early::waited();
            let settling = std::time::Instant::now();
            self.settle(&mut submitted, WHY_ROOM);
            settled += settling.elapsed();
        }
        let gate_from = std::time::Instant::now();
        let pass_ended = preparation.before_uploads();
        settled += gate_from.elapsed();
        if pass_ended {
            crate::submission::descriptor::make_waiting();
        }
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::PiecesSend);
        self.pieces_send(this_submission);
        let _prologue = preparation.hold_prologue(self, queue);
        self.send_held_if_idle();
        let mut readbacks = Vec::new();
        for &step in prologue_steps(copies_first()) {
            match step {
                Prologue::Textures => {
                    self.copies_early();
                    crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::TextureSend);
                    self.texture_send(this_submission);
                }
                Prologue::ChecksAndOpenUses => open_uses(runs, true),
                Prologue::OpenUses => open_uses(runs, false),
                Prologue::BarrierChecks =>
                {
                    #[cfg(feature = "diagnostics")]
                    for l in runs.iter() {
                        crate::submission::barriers::submitted(l);
                    }
                }
                Prologue::SmallCopies => {
                    crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::SmallSend);
                    if crate::memory::shadow::owned_sends_waiting() {
                        readbacks.extend(self.small_send_copies(this_submission));
                    }
                }
                Prologue::Readbacks => {
                    crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::SmallSend);
                    self.small_send_readbacks(this_submission, std::mem::take(&mut readbacks));
                }
                Prologue::FedHeap => {
                    if crate::memory::fed_heap::queued() {
                        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::FedHeap);
                        crate::memory::fed_heap::send(self, this_submission);
                        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::SmallSend);
                    }
                }
            }
        }
        self.copies_flush();
        let early_cut = if cut_at_the_send() { None } else { cut_heap(self, this_submission) };
        crate::memory::sparse::send(self);
        crate::memory::sparse::gives_way::send(self, this_submission);
        crate::memory::sparse::to_card::send(self, this_submission);
        crate::memory::sparse::by_use::send(self, this_submission);
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::CardBefore);
        let card = self.card_before(runs, flown, compute);
        if let Some(check) = card.as_ref().and_then(|c| c.check.clone()) {
            lists.push(Some(check));
        }
        let prologue_held = late && super::sends::held_pending();
        let sends_behind_call = if prologue_held {
            self.sends_made.swap(false, Ordering::Relaxed)
        } else {
            self.sends_signal(&mut submitted, late);
            false
        };
        if !pending_lists.is_empty() {
            crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Recordings);
            self.send_held_if_idle();
            crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::FinishRecording);
            let wait = std::time::Instant::now();
            let helps = super::compute_queue::helps();
            let promote = crate::submission::record_workers::promote_on();
            if (helps || promote) && pending_lists.len() > 1 {
                let compute = queue == crate::submission::queue::host_queues::COMPUTE;
                let waiting: Vec<(usize, bool, usize)> = pending_lists
                    .iter()
                    .enumerate()
                    .map(|(at, (_, list))| (at, compute, list.waiting_commands()))
                    .collect();
                let order = super::compute_queue::work_first(&waiting);
                if promote {
                    let tags: Vec<usize> = order
                        .iter()
                        .skip(usize::from(helps))
                        .filter_map(|&at| pending_lists[at].1.recording_tag())
                        .collect();
                    crate::submission::record_workers::streams().promote(&tags, 1 + u8::from(compute));
                }
                if helps {
                    for at in order {
                        pending_lists[at].1.help_recording();
                    }
                }
            }
            for (slot, list) in pending_lists {
                list.join_recording();
                lists[slot] = Some(sent_for(&self.device, list));
                if list.given_up() {
                    native_compute.retain(|(at, _)| *at != slot);
                    let lost = behind_lists.lost_with(slot);
                    if !lost.is_empty()
                        && let Some(barriers) = self.record_folded(this_submission, &lost, false)
                    {
                        lists[slot] = Some(barriers);
                        super::objects::retire(lost);
                    }
                }
            }
            crate::submission::record_workers::waited(wait);
            crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::CardBefore);
            behind_lists.waited(wait);
        }
        #[cfg(feature = "diagnostics")]
        if let Some(frame) = crate::diag::capture::diffuse::traced_frame() {
            for (position, list) in runs.iter().enumerate() {
                tracing::info!(
                    frame, submission = this_submission, queue, position, list = list.id(),
                    dropped = list.given_up(), "diffuse trace: list order"
                );
            }
        }
        let prepared = std::time::Instant::now();
        if super::ahead::enabled() {
            super::ahead::prepared((prepared - started).saturating_sub(settled));
        }
        let whole = super::compute_queue::in_use();
        let touch = late.then(|| Box::new(Touch::of(runs, card.as_ref(), &noted, submitted[queue], whole)));
        if let Some(t) = &touch {
            if queue == crate::submission::queue::host_queues::GRAPHICS {
                self.order_graphics_submission(t, floor);
            } else {
                self.order_compute_submission(t, after[crate::submission::queue::host_queues::GRAPHICS], floor, setup);
            }
        }
        if late {
            crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Execute);
            let split = sends_behind_call && super::compute_queue::split_async_prelude();
            let mut heap_cut = early_cut.or_else(|| cut_heap(self, this_submission));
            let mut copies = CopiesSent::default();
            let signalled = crate::diag::submit_zones::time_engine_call(|| {
                let _order = (queue == crate::submission::queue::host_queues::COMPUTE).then(|| {
                    let order = QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner());
                    self.behind_fetch();
                    order
                });
                ends.retain(|&end| end < lists.len());
                copies = self.behind_copies(queue);
                super::compute_queue::select_groups(&mut lists, &ends, &native_compute);
                if !own {
                    super::middle::sends(self, (this_submission, queue), runs, &lists[..drawn], &ends);
                    if queue == crate::submission::queue::host_queues::GRAPHICS {
                        lists.extend(super::middle::reads_behind(self, this_submission).map(Some));
                    }
                    super::middle::fog::rests::sends(self, (this_submission, queue), runs);
                }
                self.send_groups(&mut submitted, queue, &lists, &ends, split)
            });
            if let Some(cut) = heap_cut.as_mut() {
                cut.fire();
            }
            early::on_queue();
            crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::After);
            let (marks, fence, split) = self.submission_result(
                signalled,
                "a submission sent ahead could not be followed by a signal",
                runs,
                this_submission,
            );
            let (sends_mark, marks) = submission_marks(&marks, fence, split);
            self.card_sent_at(queue, fence);
            if let Some(copies) = copies_beside {
                copies.goes(&self.fences[queue], fence);
            }
            if let Some(trace) = super::batch_lifetime::active() {
                trace.sent(
                    self,
                    this_submission,
                    queue,
                    runs,
                    &lists,
                    [marks.first().copied().unwrap_or(fence), fence],
                );
            }
            if sends_behind_call {
                self.sends_at.store(sends_mark, Ordering::Release);
            }
            let back = declarations::collect(runs, declarations);
            let closed = closed_ranges(runs);
            let backs: Vec<(usize, usize)> = runs
                .iter()
                .flat_map(|l| {
                    l.deferred()
                        .backs
                        .iter()
                        .filter_map(super::read_back_ring::Rows::title_range)
                        .collect::<Vec<_>>()
                })
                .collect();
            let writes = runs
                .iter()
                .zip(&groups_of)
                .flat_map(|(l, &group)| {
                    let mark = marks.get(group).copied().unwrap_or(fence);
                    l.deferred().writes.iter().map(|&(at, what, bytes)| (at, what, bytes, mark)).collect::<Vec<_>>()
                })
                .collect();
            SUBMISSION_US[0].fetch_add((prepared - started).saturating_sub(settled).as_micros() as u64, Ordering::Relaxed);
            submitting(0, 0);
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::mark_submission_exit(lock, before);
            let sent = Sent {
                number: this_submission,
                queue,
                fence,
                copies,
                card,
                back,
                closed,
                backs,
                writes,
                touch,
                layers: crate::diag::card_time::take_engine_lists(runs.len(), queue),
                sent_at: crate::diag::card_time::take_send_record(),
                sweep_after,
            };
            working(was_working);
            return Some((submitted, sent));
        }
        #[cfg(feature = "diagnostics")]
        let groups: Vec<&[Option<ID3D12CommandList>]> = if timing() {
            firsts
                .iter()
                .zip(firsts.iter().skip(1).chain([&lists.len()]))
                .map(|(&a, &b)| &lists[a..b])
                .collect()
        } else {
            vec![&lists[..]]
        };
        #[cfg(not(feature = "diagnostics"))]
        let groups = [&lists[..]];
        crate::diag::submit_zones::to(crate::diag::submit_zones::SubmitZone::Sync);
        submitting(2, runs.len());
        crate::diag::vm_calls::set(crate::diag::vm_calls::SubmissionPhase::Card);
        self.behind_copies(crate::submission::queue::host_queues::GRAPHICS);
        if !own {
            super::middle::fog::rests::sends(self, (this_submission, queue), runs);
        }
        let mut heap_cut = early_cut.or_else(|| cut_heap(self, this_submission));
        for (i, group) in groups.iter().enumerate() {
            let _zone = coroq_telemetry::zone!("synchronous submission: run and wait");
            let started = std::time::Instant::now();
            unsafe {
                let waited = self.execute_and_signal(&mut submitted, crate::submission::queue::host_queues::GRAPHICS, group).and_then(|value| {
                    if let Some(trace) = super::batch_lifetime::active() {
                        let recorded = if groups.len() > 1 { &runs[i..=i] } else { runs };
                        trace.sent(self, this_submission, queue, recorded, group, [value; 2]);
                    }
                    self.card_sent_at(crate::submission::queue::host_queues::GRAPHICS, value);
                    self.fences[crate::submission::queue::host_queues::GRAPHICS].SetEventOnCompletion(value, self.event)
                });
                self.submission_result(
                    waited,
                    "a synchronous submission could not be sent and waited for",
                    if groups.len() > 1 { &runs[i..=i] } else { runs },
                    this_submission,
                );
                working(false);
                #[cfg(feature = "diagnostics")]
                let _waiting = crate::diag::submit_zones::enter_inner_zone(crate::diag::submit_zones::Kind::Landings);
                let chained = crate::diag::frame_chain::mark();
                let soon = card_set_soon(self.event);
                #[cfg(feature = "diagnostics")]
                if !soon && WaitForSingleObject(self.event, 5000) == windows::Win32::Foundation::WAIT_TIMEOUT {
                    let held = if timing() { &runs[i..=i] } else { &runs[..] };
                    tracing::warn!(target: "coroq_gpu::host", lists = held.len(), submission = this_submission, "host submission: not finished after 5 s; its lists follow");
                    for (n, run) in held.iter().enumerate() {
                        let pipelines = removal::pipelines(run);
                        tracing::warn!(target: "coroq_gpu::host", "  unfinished list {n}: pipelines {pipelines}");
                        if let Some(notes) = try_snapshot(&run.notes, |notes| {
                            notes.iter().take(400).map(|note| note.0.clone()).collect::<Vec<_>>()
                        }) {
                            for note in notes {
                                tracing::warn!(target: "coroq_gpu::host", "  unfinished list {n} command: {}", note.chars().take(6000).collect::<String>());
                            }
                        }
                    }
                    finish_slow_wait(self.event, "a host submission");
                    tracing::warn!(target: "coroq_gpu::host", ms = started.elapsed().as_millis(), submission = this_submission, "host submission: finished after all");
                }
                #[cfg(not(feature = "diagnostics"))]
                if !soon {
                    let _waiting = crate::diag::submit_zones::enter_inner_zone(crate::diag::submit_zones::Kind::Landings);
                    WaitForSingleObject(self.event, INFINITE);
                }
                crate::diag::frame_chain::waited(chained, crate::diag::frame_chain::key::CARD);
                stood(started);
                working(true);
            }
            #[cfg(feature = "diagnostics")]
            if timing() {
                let frequency = unsafe { self.queues[crate::submission::queue::host_queues::GRAPHICS].GetTimestampFrequency() }.unwrap_or(1);
                let mut timed = 0.0;
                for (ms, op) in runs[i].slowest(frequency, usize::MAX) {
                    timed += ms;
                    crate::diag::copy_counts::record_command_time(&op, ms);
                }
                use crate::diag::copy_counts::C;
                let outside = (started.elapsed().as_secs_f64() * 1e3 - timed).max(0.0);
                crate::diag::copy_counts::add(C::TimedGroups, 1);
                crate::diag::copy_counts::add(if i == 0 { C::TimedOutsideFirstUs } else { C::TimedOutsideUs }, (outside * 1e3) as u64);
                let notes = runs[i].notes.lock().unwrap_or_else(|e| e.into_inner()).len();
                crate::diag::copy_counts::add(C::UntimedCommands, notes.saturating_sub(STAMPS as usize - 1) as u64);
            }
            #[cfg(feature = "diagnostics")]
            if timing() && started.elapsed() > std::time::Duration::from_millis(50) {
                let frequency = unsafe { self.queues[crate::submission::queue::host_queues::GRAPHICS].GetTimestampFrequency() }.unwrap_or(1);
                let commands = runs[i].notes.lock().unwrap_or_else(|e| e.into_inner()).len();
                tracing::debug!(target: "coroq_gpu::host", ms = started.elapsed().as_millis(), commands, "host lists: a slow one (timing run)");
                for (ms, op) in runs[i].slowest(frequency, 6) {
                    tracing::debug!(target: "coroq_gpu::host", "  slow list command, {ms:.1} ms: {op}");
                }
            }
            let _ = (i, started);
        }
        if let Some(cut) = heap_cut.as_mut() {
            cut.fire();
        }
        let _ = &firsts;
        crate::diag::card_time::skip_engine_lists();
        FINISHED.store(this_submission, Ordering::Release);
        super::sends::landed();
        let gpu = prepared.elapsed();
        SUBMISSION_US[0].fetch_add((prepared - started).as_micros() as u64, Ordering::Relaxed);
        SUBMISSION_US[1].fetch_add(gpu.as_micros() as u64, Ordering::Relaxed);
        crate::presentation::reflex::note_gpu_wait(gpu.as_micros() as u64);
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::record_gpu_wait(gpu.as_micros() as u64, || {
            let pipelines: std::collections::BTreeSet<String> = runs
                .iter()
                .flat_map(|l| try_snapshot(&l.pipelines, |names| names.all()).unwrap_or_default())
                .collect();
            let text = format!("{} lists, pipelines {pipelines:?}", runs.len());
            text.chars().take(1200).collect()
        });
        if gpu > std::time::Duration::from_millis(250) {
            let pipelines: std::collections::BTreeSet<String> = runs
                .iter()
                .flat_map(|l| try_snapshot(&l.pipelines, |names| names.all()).unwrap_or_default())
                .collect();
            tracing::warn!(target: "coroq_gpu::host", ms = gpu.as_millis(), lists = runs.len(), ?pipelines, "host submission: slow, over 250 ms");
        }
        if let Err(reason) = unsafe { self.device.GetDeviceRemovedReason() } {
            for (n, run) in runs.iter().enumerate() {
                let pipelines = removal::pipelines(run);
                tracing::error!(target: "coroq_gpu::host", "the submission at the removal, list {n} of {}: pipelines {pipelines}", runs.len());
            }
            let text = format!("host GPU device removed after a submission of {} lists", runs.len());
            finish_failure(Some(self), text, Some(reason), runs, mesh_trail::Scope::Direct(this_submission));
        }
        submitting(3, runs.len());
        crate::diag::vm_calls::set(crate::diag::vm_calls::SubmissionPhase::Back);
        let copying = std::time::Instant::now();
        if let Some(card) = &card {
            self.card_back(card, &mut submitted, &mut std::collections::HashSet::new());
        }
        let back = declarations::collect(runs, declarations);
        hand_back(&back);
        if let Some(card) = card {
            self.card_done(card);
        }
        #[cfg(feature = "diagnostics")]
        if !back.is_empty() {
            crate::diag::copy_counts::add(crate::diag::copy_counts::C::BackSubmissions, 1);
        }
        #[cfg(feature = "diagnostics")]
        if back.is_empty() && runs.iter().all(|l| l.deferred().writes.is_empty()) {
            use crate::diag::copy_counts::{C, add};
            add(C::NothingBack, 1);
            add(C::NothingBackUs, gpu.as_micros() as u64);
        }
        COPY_BACK[0].fetch_add(copying.elapsed().as_micros() as u64, Ordering::Relaxed);
        for list in runs {
            read_backs(list);
            for &(at, what, bytes) in &list.deferred().writes {
                what.write(at as *mut u8, bytes);
            }
        }
        self.log_messages();
        submitting(0, 0);
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::mark_submission_exit(lock, before);
        if crate::host::late() {
            crate::memory::shadow::relay_fetched(*QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner()));
        }
        drop(submitted);
        bury(this_submission);
        working(was_working);
        None
    }
}

fn submission_marks(marks: &[u64], fence: u64, split: bool) -> (u64, &[u64]) {
    (marks.first().copied().unwrap_or(fence), &marks[usize::from(split)..])
}

#[cfg(feature = "diagnostics")]
fn finish_slow_wait(event: HANDLE, what: &str) {
    loop {
        if unsafe { WaitForSingleObject(event, 1000) } != windows::Win32::Foundation::WAIT_TIMEOUT {
            return;
        }
        if let Some(host) = host()
            && let Err(reason) = unsafe { host.device.GetDeviceRemovedReason() }
        {
            finish_failure(
                Some(host),
                format!("host GPU device removed while {what} waited for the card"),
                Some(reason),
                &[],
                mesh_trail::Scope::Flights(&[]),
            );
        }
    }
}

pub(super) fn wait_card(event: HANDLE, what: &'static str) {
    let started = std::time::Instant::now();
    let chained = crate::diag::frame_chain::mark();
    wait_card_for(event, what);
    crate::diag::frame_chain::waited(chained, crate::diag::frame_chain::key::CARD);
    crate::presentation::framegen::dlssfg::card_waited(started.elapsed());
}

const CARD_SPIN: std::time::Duration = std::time::Duration::from_micros(20);

fn card_set_soon(event: HANDLE) -> bool {
    crate::device::fence::spin_until(
        || unsafe { WaitForSingleObject(event, 0) } == windows::Win32::Foundation::WAIT_OBJECT_0,
        CARD_SPIN,
    )
}

fn wait_card_for(event: HANDLE, what: &'static str) {
    if card_set_soon(event) {
        return;
    }
    let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::CardWait, 0);
    #[cfg(feature = "diagnostics")]
    {
        let started = std::time::Instant::now();
        if unsafe { WaitForSingleObject(event, 10_000) } != windows::Win32::Foundation::WAIT_TIMEOUT {
            return;
        }
        tracing::warn!(target: "coroq_gpu::host", what, "card wait: not ended after 10 s");
        unfinished_flights();
        finish_slow_wait(event, what);
        tracing::warn!(target: "coroq_gpu::host", what, ms = started.elapsed().as_millis() as u64, "card wait: ended after all");
    }
    #[cfg(not(feature = "diagnostics"))]
    {
        let _ = what;
        unsafe { WaitForSingleObject(event, INFINITE) };
    }
}

mod plan_reads;

pub(super) mod early;

pub(crate) fn send_early_said() -> String {
    early::said()
}

struct Empty {
    list: ID3D12CommandList,
    _allocator: ID3D12CommandAllocator,
}

unsafe impl Send for Empty {}
unsafe impl Sync for Empty {}

static EMPTY: std::sync::OnceLock<Option<Empty>> = std::sync::OnceLock::new();

fn make_empty(device: &ID3D12Device) -> Option<Empty> {
    unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).ok()?;
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).ok()?;
        list.Close().ok()?;
        Some(Empty { list: list.cast().ok()?, _allocator: allocator })
    }
}

fn empty_list(device: &ID3D12Device) -> Option<ID3D12CommandList> {
    EMPTY.get_or_init(|| make_empty(device)).as_ref().map(|e| e.list.clone())
}

static GIVEN_UP_SENT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn folding_on(own: bool) -> bool {
    super::compute_queue::folded::on() && may_differ(own)
}

fn may_differ(own: bool) -> bool {
    let may = !own && !super::removal::dred_on();
    #[cfg(feature = "diagnostics")]
    let may = may && !timing() && crate::diag::capture::capture_folder().is_none() && !crate::diag::pass_recorder::on();
    may
}

pub(super) fn fold_second(frames: f64) {
    fold::tally::second(frames);
    super::compute_queue::behind::tally::second(frames);
    super::pass_order::tally::second(frames);
}

fn sent_for(device: &ID3D12Device, list: &HostList) -> ID3D12CommandList {
    let own = list.list.direct_list();
    if !list.given_up() {
        super::alone::named(&own, list);
        return own;
    }
    GIVEN_UP_SENT.fetch_add(1, Ordering::Relaxed);
    empty_list(device).unwrap_or_else(|| {
        fail(format_args!(
            "a command list given up for want of memory has no empty list to stand in its place"
        ))
    })
}

#[test]
fn async_prelude_exposes_the_sends_mark_without_advancing_title_writes() {
    assert_eq!(submission_marks(&[41, 42], 43, true), (41, &[42][..]));
    assert_eq!(submission_marks(&[41], 42, true), (41, &[][..]));
    assert_eq!(submission_marks(&[42], 43, false), (42, &[42][..]));
    assert_eq!(submission_marks(&[], 42, false), (42, &[][..]));
}

#[test]
fn only_a_heap_that_was_cut_is_said_to_be_sent_and_once() {
    let sent = std::cell::RefCell::new(Vec::new());
    let cut = |cut, number| HeapCut::of(cut, number, |n| sent.borrow_mut().push(n));
    assert!(cut(false, 7).is_none());
    assert!(sent.borrow().is_empty());
    let mut fired = cut(true, 8).unwrap();
    fired.fire();
    drop(fired);
    drop(cut(true, 9));
    assert_eq!(*sent.borrow(), [8, 9]);
}

#[test]
fn signal_failure_queries_the_failed_call_once() {
    let sent = signal_result(
        Ok::<_, &str>(42), "signal", |_| -> Option<()> { panic!("queried") }, |_, _| panic!("failed"),
    );
    assert_eq!(sent, 42);
    for reason in [None, Some("lost")] {
        let mut queries = 0;
        let (text, reported) = signal_result(
            Err("error"),
            "signal",
            |e| {
                assert_eq!(*e, "error");
                queries += 1;
                reason
            },
            |text, reason| (text, reason),
        );
        assert_eq!(queries, 1);
        assert_eq!(reported, reason);
        assert_eq!(text, "signal (error)");
    }
}
