// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod ahead;
mod fifo;

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::diag::{frame_chain, long_send};

const MOST: usize = 4096;

fn spin() -> std::time::Duration {
    static SPIN: OnceLock<std::time::Duration> = OnceLock::new();
    *SPIN.get_or_init(|| spin_from(std::env::var("COROQ_SUBMIT_THREAD_SPIN_US").ok().as_deref()))
}

fn spin_from(value: Option<&str>) -> std::time::Duration {
    let us = value.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(15).min(1_000);
    std::time::Duration::from_micros(us)
}

pub(crate) fn on() -> bool {
    if arc::inline_batches() {
        return false;
    }
    #[cfg(test)]
    match FORCED.load(Ordering::Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = asked(std::env::var_os("COROQ_SUBMIT_THREAD").as_deref());
        let timed = crate::diag::card_time::takes_times();
        let on = asked && !timed;
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            asked,
            spin_us = spin().as_micros() as u64,
            "submissions: the calls of the title's submissions to the card's queues are made on a thread of their own, \
             in order, everything they read prepared before on the title's thread (COROQ_SUBMIT_THREAD=0: on the \
             title's thread, as before; off while lists take the card's times)"
        );
        on
    })
}

fn asked(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_none_or(|v| v != "0")
}

pub(crate) fn records() -> bool {
    #[cfg(test)]
    match FORCED_RECORD.load(Ordering::Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var_os("COROQ_SUBMIT_THREAD_RECORD").as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "submissions: the lists of the copy queue's and the scatter queue's sends are recorded on the thread of the \
             card's calls when the sends go there (COROQ_SUBMIT_THREAD_RECORD=0: recorded on the title's thread, \
             only sent there)"
        );
        on
    })
}

#[cfg(test)]
pub(super) static FORCED_RECORD: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[cfg(test)]
pub(super) static FORCED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[cfg(test)]
pub(super) static SLOW_US: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static SECTIONS: Cell<u32> = const { Cell::new(0) };
    static RUNNER: Cell<bool> = const { Cell::new(false) };
}

static LINE: fifo::Line<Call> = fifo::Line::new(MOST);

pub(super) struct Section {
    open: bool,
}

impl Section {
    pub(super) fn enter(wanted: bool, why: Why) -> Section {
        if wanted && on() && !RUNNER.get() {
            started();
            SECTIONS.set(SECTIONS.get() + 1);
            Section { open: true }
        } else {
            if !lining() {
                drain(why);
            }
            Section { open: false }
        }
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        if self.open {
            SECTIONS.set(SECTIONS.get().saturating_sub(1));
        }
    }
}

pub(super) fn lining() -> bool {
    SECTIONS.get() > 0 && !RUNNER.get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    Present = 0,
    Submission = 1,
    ReadNow = 2,
    Own = 3,
    Relay = 4,
    Exit = 5,
    Call = 6,
    Unlined = 7,
}

const WHYS: usize = 8;

static DRAINS: [[AtomicU64; 2]; WHYS] = [const { [const { AtomicU64::new(0) }; 2] }; WHYS];

pub(super) fn drain(why: Why) {
    if RUNNER.get() {
        return;
    }
    let chained = frame_chain::mark();
    let _part = crate::diag::long_present::inside(crate::diag::long_present::Part::CardCalls);
    if let Some(waited) = LINE.drain() {
        frame_chain::waited(chained, frame_chain::key::RAN);
        let slot = &DRAINS[why as usize];
        slot[0].fetch_add(1, Ordering::Relaxed);
        slot[1].fetch_add(waited.as_micros() as u64, Ordering::Relaxed);
        crate::diag::hitch::note_us(crate::diag::hitch::Activity::LineWaits, waited.as_micros() as u64);
    }
}

pub(super) fn unlined_call() {
    if lining() {
        UNLINED.fetch_add(1, Ordering::Relaxed);
        drain(Why::Unlined);
    }
}

static UNLINED: AtomicU64 = AtomicU64::new(0);

pub(super) enum Call {
    Prepare(ahead::Job),
    Lists { origin: super::frame_time::Origin, queue: usize, lists: Vec<Option<ID3D12CommandList>> },
    One { on: ID3D12CommandQueue, list: ID3D12CommandList, gate: &'static str },
    Signal { on: ID3D12CommandQueue, fence: ID3D12Fence, value: u64, failed: &'static str },
    Wait { on: ID3D12CommandQueue, fence: ID3D12Fence, value: u64, failed: &'static str },
    ClockWait { queue: usize, value: u64 },
    CardSent(usize, super::clock::ClockMark),
    Tiles(Box<dyn FnOnce(&ID3D12CommandQueue) + Send>),
    CopyTiles(Box<dyn FnOnce(&ID3D12CommandQueue) + Send>),
    Detile(Box<crate::textures::events::Detile>),
    Copies { number: u64, send: super::copy_queue::recorded::Copies },
    CopyFlush,
    Scatter { number: u64, send: super::copy_queue::recorded::Scatter },
    HeapExecuted(u64),
}

unsafe impl Send for Call {}

const SLOW_CALL_US: u64 = 2_000;

const KINDS: [&str; 14] = [
    "a submission's preparation",
    "an execute call",
    "an execute call of one list",
    "a signal",
    "a wait",
    "a clock wait",
    "a clock mark",
    "tile mappings",
    "tile mappings on the copy queue",
    "a detile",
    "copies",
    "a copy flush",
    "a scatter",
    "the fed heap's executed mark",
];

impl Call {
    fn kind(&self) -> usize {
        match self {
            Call::Prepare(_) => 0,
            Call::Lists { .. } => 1,
            Call::One { .. } => 2,
            Call::Signal { .. } => 3,
            Call::Wait { .. } => 4,
            Call::ClockWait { .. } => 5,
            Call::CardSent(..) => 6,
            Call::Tiles(_) => 7,
            Call::CopyTiles(_) => 8,
            Call::Detile(_) => 9,
            Call::Copies { .. } => 10,
            Call::CopyFlush => 11,
            Call::Scatter { .. } => 12,
            Call::HeapExecuted(_) => 13,
        }
    }

    fn run(self, host: &Host) {
        #[cfg(test)]
        self.kept_for_test();
        match self {
            Call::Prepare(job) => job.run(host),
            Call::Lists { origin, queue, lists } => {
                unsafe { host.execute_lists_now(origin, queue, &lists) }
            }
            Call::One { on, list, gate } => {
                fence_state::send_gate(gate);
                let one = [Some(list)];
                let copy = (on.as_raw() == host.copy_queue.as_raw()).then(std::time::Instant::now);
                super::alone::sent(&on, &one, |one| {
                    crate::host::queue_lock::serial(|| {
                        let _long = long_send::inside(long_send::Call::Execute, "copy", gate, one.len());
                        unsafe { on.ExecuteCommandLists(one) }
                    });
                });
                if let Some(start) = copy {
                    super::copy_queue::batch::submitted(start.elapsed());
                }
            }
            Call::Signal { on, fence, value, failed } => {
                let signalled = {
                    let _long = long_send::inside(long_send::Call::Signal, "", "", 0);
                    unsafe { on.Signal(&fence, value) }
                };
                if let Err(e) = signalled {
                    let reason = super::removal::removal_reason(unsafe { host.device.GetDeviceRemovedReason() }, e.code());
                    if reason.is_some() {
                        fence_state::report(host, format_args!("{failed} ({e})"), reason);
                    }
                    finish_failure(Some(host), format!("{failed} ({e})"), None, &[], super::mesh_trail::Scope::Flights(&[]));
                }
                super::queue_trail::signal(&on, &fence, value);
            }
            Call::Wait { on, fence, value, failed } => {
                if let Err(e) = unsafe { on.Wait(&fence, value) } {
                    fail_hr(e.code(), format_args!("{failed} ({e})"));
                }
                super::queue_trail::wait(&on, &fence, value);
            }
            Call::ClockWait { queue, value } => host.clock_wait(queue, value),
            Call::CardSent(queue, mark) => host.card_mark_now(queue, mark),
            Call::Detile(job) => job.run(),
            Call::Tiles(send) => {
                one_mapping_at_a_time(|| send(&host.queues[crate::submission::queue::host_queues::GRAPHICS]));
            }
            Call::CopyTiles(send) => {
                one_mapping_at_a_time(|| crate::host::queue_lock::serial(|| send(&host.copy_queue)));
            }
            Call::Copies { number, send } => host.copies_now(number, send),
            Call::CopyFlush => host.copies_flush_now(),
            Call::Scatter { number, send } => host.scatter_now(number, send),
            Call::HeapExecuted(number) => crate::memory::fed_heap::executed(number),
        }
    }
}

fn one_mapping_at_a_time(send: impl FnOnce()) {
    static MAPPING: Mutex<()> = Mutex::new(());
    let _alone = MAPPING.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(test)]
    MAPPED_FROM.lock().unwrap_or_else(|e| e.into_inner()).insert(std::thread::current().name().map(str::to_owned));
    crate::diag::submit_zones::time_engine_call(send);
}

#[cfg(test)]
static MAPPED_FROM: Mutex<std::collections::BTreeSet<Option<String>>> = Mutex::new(std::collections::BTreeSet::new());

pub(super) fn put_from_any_thread(host: &Host, call: Call) {
    if on() && !RUNNER.get() {
        started();
        frame_chain::wakes(frame_chain::key::LINED);
        LINE.put_at_once(call);
        LINED.fetch_add(1, Ordering::Relaxed);
    } else {
        call.run(host);
    }
}

pub(super) fn put(host: &Host, call: Call) {
    if lining() {
        line_up(call);
    } else {
        drain(Why::Call);
        call.run(host);
    }
}

pub(super) fn record(host: &Host, call: Call) {
    if lining() && records() {
        line_up(call);
    } else {
        call.run(host);
    }
}

pub(super) fn signal(on: &ID3D12CommandQueue, fence: &ID3D12Fence, value: u64, failed: &'static str) -> windows::core::Result<()> {
    if lining() {
        line_up(Call::Signal { on: on.clone(), fence: fence.clone(), value, failed });
        return Ok(());
    }
    drain(Why::Call);
    #[cfg(test)]
    keep_for_test(Ran::Signal { on: on.as_raw() as usize, fence: fence.as_raw() as usize, value });
    let signalled = {
        let _long = long_send::inside(long_send::Call::Signal, "", "", 0);
        unsafe { on.Signal(fence, value) }
    };
    if signalled.is_ok() {
        super::queue_trail::signal(on, fence, value);
    }
    signalled
}

pub(super) fn wait(host: &Host, on: &ID3D12CommandQueue, fence: &ID3D12Fence, value: u64, failed: &'static str) {
    put(host, Call::Wait { on: on.clone(), fence: fence.clone(), value, failed });
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ran {
    Lists { on: usize, lists: usize },
    Signal { on: usize, fence: usize, value: u64 },
    Wait { on: usize, fence: usize, value: u64 },
}

#[cfg(test)]
static RAN: Mutex<Vec<Ran>> = Mutex::new(Vec::new());

#[cfg(test)]
fn keep_for_test(ran: Ran) {
    RAN.lock().unwrap_or_else(|e| e.into_inner()).push(ran);
}

#[cfg(test)]
impl Call {
    fn kept_for_test(&self) {
        keep_for_test(match self {
            Call::Lists { queue, lists, .. } if !lists.is_empty() => Ran::Lists { on: *queue, lists: lists.len() },
            Call::Signal { on, fence, value, .. } => {
                Ran::Signal { on: on.as_raw() as usize, fence: fence.as_raw() as usize, value: *value }
            }
            Call::Wait { on, fence, value, .. } => {
                Ran::Wait { on: on.as_raw() as usize, fence: fence.as_raw() as usize, value: *value }
            }
            _ => return,
        });
    }
}

#[cfg(test)]
impl Host {
    pub(crate) fn ran_for_test(&self) -> Vec<Ran> {
        drain(Why::Call);
        let queue = |raw: usize| self.queues.iter().position(|q| q.as_raw() as usize == raw).unwrap_or(raw);
        let of = |raw: usize| self.fences.iter().position(|f| f.as_raw() as usize == raw).unwrap_or(raw);
        let ran = std::mem::take(&mut *RAN.lock().unwrap_or_else(|e| e.into_inner()));
        let told = |ran| match ran {
            Ran::Lists { .. } => ran,
            Ran::Signal { on, fence, value } => Ran::Signal { on: queue(on), fence: of(fence), value },
            Ran::Wait { on, fence, value } => Ran::Wait { on: queue(on), fence: of(fence), value },
        };
        ran.into_iter().map(told).collect()
    }

    pub(crate) fn landed_for_test(&self, queue: usize) -> u64 {
        unsafe { self.fences[queue].GetCompletedValue() }
    }

    pub(crate) fn hold_queue(&self, queue: usize, gate: &ID3D12Fence, value: u64) {
        wait(self, &self.queues[queue], gate, value, "a host queue could not be told to wait for the test's gate");
    }

    pub(crate) fn makes_each_call_late(&self, us: u64) {
        SLOW_US.store(us, Ordering::Relaxed);
    }

    pub(crate) fn mapped_from(&self) -> Vec<Option<String>> {
        MAPPED_FROM.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }
}

fn line_up(call: Call) {
    started();
    frame_chain::wakes(frame_chain::key::LINED);
    let waited = LINE.put(call);
    LINED.fetch_add(1, Ordering::Relaxed);
    if !waited.is_zero() {
        crate::diag::hitch::note_us(crate::diag::hitch::Activity::LineWaits, waited.as_micros() as u64);
        ahead::pressure(waited);
        ROOM[0].fetch_add(1, Ordering::Relaxed);
        ROOM[1].fetch_add(waited.as_micros() as u64, Ordering::Relaxed);
    }
}

static LINED: AtomicU64 = AtomicU64::new(0);
static RUNS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static ROOM: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn started() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        if let Err(e) = std::thread::Builder::new().name("coroq-card-calls".into()).spawn(run_line) {
            fail(format_args!("no thread to make the submissions' calls to the card's queues: {e}"));
        }
    });
}

fn run_line() {
    RUNNER.set(true);
    frame_thread();
    let _priority = super::landing::priority::enter();
    let mut batch: Vec<(Call, std::time::Instant)> = Vec::with_capacity(64);
    let mut idle = fifo::Idle::new();
    loop {
        let chained = frame_chain::mark();
        LINE.take(&mut batch, spin(), &mut idle);
        crate::platform::processors::apart::settle();
        frame_chain::waited(chained, frame_chain::key::LINED);
        let Some(host) = host() else {
            fail(format_args!("the submissions' calls to the card's queues have no device"));
        };
        let calls = frame_chain::span(frame_chain::Kind::CardCalls);
        let began = std::time::Instant::now();
        let n = batch.len();
        let (mut lag, mut longest) = (0u64, 0u64);
        for (call, at) in batch.drain(..) {
            let waited = began.saturating_duration_since(at).as_micros() as u64;
            lag += waited;
            longest = longest.max(waited);
            #[cfg(test)]
            std::thread::sleep(std::time::Duration::from_micros(SLOW_US.load(Ordering::Relaxed)));
            let kind = call.kind();
            let started = std::time::Instant::now();
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call.run(host)));
            slow_call(kind, started.elapsed().as_micros() as u64);
            if let Err(panic) = ran {
                let what = panic
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                fail(format_args!("a call to the card's queues failed on their thread: {what}"));
            }
        }
        RUNS[0].fetch_add(1, Ordering::Relaxed);
        RUNS[1].fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
        RUNS[2].fetch_add(lag, Ordering::Relaxed);
        RUNS[3].fetch_max(longest, Ordering::Relaxed);
        drop(calls);
        frame_chain::wakes(frame_chain::key::RAN);
        LINE.ran(n);
    }
}

static LONGEST_CALL: AtomicU64 = AtomicU64::new(0);

fn slow_call(kind: usize, us: u64) {
    if us < SLOW_CALL_US {
        return;
    }
    crate::diag::hitch::note_us(crate::diag::hitch::Activity::SlowCardCalls, us);
    crate::diag::hitch::long_calls::note(KINDS[kind], us);
    LONGEST_CALL.fetch_max(longest_of(us, kind), Ordering::Relaxed);
}

fn longest_of(us: u64, kind: usize) -> u64 {
    (us.min(u64::MAX >> 8) << 8) | kind as u64
}

fn longest_said(packed: u64) -> Option<(f64, &'static str)> {
    (packed != 0).then(|| ((packed >> 8) as f64 / 1e3, KINDS.get((packed & 0xff) as usize).copied().unwrap_or("?")))
}

pub(super) fn call_counts() -> (u64, u64) {
    (LINE.done_count(), LINE.put_count())
}

pub(crate) fn line(frames: f64) {
    let lined = LINED.swap(0, Ordering::Relaxed);
    let runs = RUNS.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    let room = ROOM.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    let drains: [[u64; 2]; WHYS] = std::array::from_fn(|w| DRAINS[w].each_ref().map(|c| c.swap(0, Ordering::Relaxed)));
    let unlined = UNLINED.swap(0, Ordering::Relaxed);
    let deepest = LINE.deepest();
    let longest_call = longest_said(LONGEST_CALL.swap(0, Ordering::Relaxed));
    ahead::line(frames.max(1.0), runs[1], deepest, room[1]);
    if lined == 0 && unlined == 0 && drains.iter().all(|d| d[0] == 0) {
        return;
    }
    let f = frames.max(1.0);
    let per = |v: u64| v as f64 / f;
    let ms = |v: u64| v as f64 / 1e3 / f;
    let d = |w: Why| (per(drains[w as usize][0]), ms(drains[w as usize][1]));
    let (present, submission, read_now, own, relay, exit, call) =
        (d(Why::Present), d(Why::Submission), d(Why::ReadNow), d(Why::Own), d(Why::Relay), d(Why::Exit), d(Why::Call));
    tracing::info!(
        target: "coroq_gpu::host",
        "the card's calls on a thread of their own (COROQ_SUBMIT_THREAD) per frame over {f:.0} frames: {:.1} calls \
         lined, run in {:.1} batches, the thread busy {:.3} ms, a call run {:.3} ms after its lining on average \
         (longest {:.3} ms), the line {deepest} deep at most; drains that waited (ms): at the present {:.2} ({:.3}), \
         submissions calling the queues {:.2} ({:.3}), mip read backs {:.2} ({:.3}), own lists {:.2} ({:.3}), the \
         landing's fetches {:.2} ({:.3}), the exit {:.2} ({:.3}), other calls {:.2} ({:.3}); waits for room {:.2} \
         ({:.3}); calls made outside the line by a lining thread {:.2} (must be 0); the longest call {}",
        per(lined),
        per(runs[0]),
        ms(runs[1]),
        if lined > 0 { runs[2] as f64 / 1e3 / lined as f64 } else { 0.0 },
        runs[3] as f64 / 1e3,
        present.0,
        present.1,
        submission.0,
        submission.1,
        read_now.0,
        read_now.1,
        own.0,
        own.1,
        relay.0,
        relay.1,
        exit.0,
        exit.1,
        call.0,
        call.1,
        per(room[0]),
        ms(room[1]),
        per(unlined),
        longest_call.map_or_else(|| "under 2 ms".to_owned(), |(ms, kind)| format!("{ms:.3} ms ({kind})")),
    );
}

#[test]
fn the_longest_slow_call_keeps_its_time_and_kind() {
    assert_eq!(longest_said(0), None);
    let packed = longest_of(192_848, 1).max(longest_of(4_000, 7));
    assert_eq!(longest_said(packed), Some((192.848, "an execute call")));
    assert_eq!(longest_said(longest_of(2_500, 7)), Some((2.5, "tile mappings")));
}

#[test]
fn optional_detiling_fits_the_scatter_call_budget() {
    let payload = size_of::<super::copy_queue::recorded::Scatter>() + size_of::<u64>();
    assert!(size_of::<Call>() <= payload + size_of::<usize>());
}
