// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicBool;
use std::sync::{MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use super::flights::{
    BATCH_RETIRED, Flight, LINE, LINE_MOVED, Late, Line, RELAY_MOVED, oldest, say_lost,
};
use super::removal::thread_id;
use super::*;

mod reached;

pub(super) use reached::card_memory_mapped;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_FENCE_LOST").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "a lost card at a fence read: the sends stop, the waits end, one report \
             (COROQ_FENCE_LOST=0: a fence at u64::MAX counts as reached, as before)"
        );
        on
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Reach {
    Reached,
    Running,
    Lost,
}

static LOST: AtomicBool = AtomicBool::new(false);

static DECLARED: AtomicBool = AtomicBool::new(false);

const DECLARED_AS: windows::core::HRESULT = windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED;

const DECLARED_BY: &str = "declared lost by this process alone, for a test: the card works and was asked nothing";

static FIRST: OnceLock<(u32, String)> = OnceLock::new();

static REPORTER: AtomicU32 = AtomicU32::new(0);

static MET: AtomicU32 = AtomicU32::new(0);

const DRED_WAIT: Duration = Duration::from_millis(2500);

pub(super) const LINE_WAIT: Duration = Duration::from_millis(250);

static WRITTEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static WRITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) struct Turn {
    pub(super) note: Option<&'static str>,
    _writer: Option<Writer>,
}

impl Turn {
    fn note(note: &'static str) -> Turn {
        Turn { note: Some(note), _writer: None }
    }
}

struct Writer;

impl Drop for Writer {
    fn drop(&mut self) {
        WRITING.set(false);
        WRITTEN.store(true, Ordering::Release);
    }
}

pub(super) fn lost() -> bool {
    LOST.load(Ordering::Acquire)
}

pub(super) fn declared() -> bool {
    DECLARED.load(Ordering::Acquire)
}

fn standing(done: Option<u64>, value: u64) -> Reach {
    match done {
        None => Reach::Lost,
        Some(done) if done >= value => Reach::Reached,
        Some(_) => Reach::Running,
    }
}

pub(super) fn completed(device: &ID3D12Device, fence: &ID3D12Fence) -> Option<u64> {
    if declared() {
        return None;
    }
    let done = unsafe { fence.GetCompletedValue() };
    (done != u64::MAX || !removed(device)).then_some(done)
}

#[cold]
fn removed(device: &ID3D12Device) -> bool {
    if !on() {
        return false;
    }
    if lost() {
        return true;
    }
    match unsafe { device.GetDeviceRemovedReason() } {
        Ok(()) => false,
        Err(e) => {
            lost_at(e.code().0 as u32, e.message().trim());
            true
        }
    }
}

pub(super) fn removed_reason(device: &ID3D12Device) -> Option<windows::core::Error> {
    unsafe { device.GetDeviceRemovedReason() }
        .err()
        .or_else(|| declared().then(|| windows::core::Error::new(DECLARED_AS, DECLARED_BY)))
}

pub(super) fn lost_at(code: u32, message: &str) {
    if !on() || FIRST.set((code, message.to_owned())).is_err() {
        return;
    }
    claim_report();
    tell();
}

pub(super) fn lose_for_test(host: &Host, software: bool) -> bool {
    if !software {
        return declare(host);
    }
    match host.device.cast::<ID3D12Device5>() {
        Ok(device) => {
            unsafe { device.RemoveDevice() };
            true
        }
        Err(_) => false,
    }
}

fn declare(host: &Host) -> bool {
    if !on() {
        return false;
    }
    let began = Instant::now();
    let mut submitted = host.submitted.lock().unwrap_or_else(|e| e.into_inner());
    let rests = host.drained(&mut submitted) && super::present_queue::drained() && super::own_queue::drained();
    let took = began.elapsed();
    if FIRST.set((DECLARED_AS.0 as u32, DECLARED_BY.to_owned())).is_err() {
        return false;
    }
    DECLARED.store(true, Ordering::Release);
    tracing::warn!(
        target: "coroq_gpu::host",
        rests,
        ms = took.as_secs_f64() * 1e3,
        "the card is {DECLARED_BY}; what the title had sent it was waited for first, nothing more of the title's is sent and nothing let go"
    );
    tell();
    true
}

fn tell() {
    LOST.store(true, Ordering::Release);
    let spawned = std::thread::Builder::new()
        .name("coroq-card-lost".into())
        .spawn(after_loss);
    if let Err(e) = spawned {
        tracing::error!(
            target: "coroq_gpu::host",
            error = %e,
            "the card lost: no thread of its own, the waits woken from here and nothing let go"
        );
        notify();
    }
}

pub(super) fn first_reason() -> Option<(u32, String)> {
    FIRST.get().cloned()
}

fn after_loss() {
    drop(line_within(Duration::from_millis(100)));
    notify();
    if !declared() {
        super::objects::bury(u64::MAX);
    }
}

fn notify() {
    BATCH_RETIRED.notify_all();
    LINE_MOVED.notify_all();
    RELAY_MOVED.notify_all();
}

pub(super) fn line_within(most: Duration) -> Option<MutexGuard<'static, Line>> {
    within(&LINE, most)
}

pub(super) fn within<T>(lock: &Mutex<T>, most: Duration) -> Option<MutexGuard<'_, T>> {
    let until = Instant::now() + most;
    loop {
        match lock.try_lock() {
            Ok(held) => return Some(held),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(TryLockError::WouldBlock) => return None,
        }
    }
}

fn claim_report() -> bool {
    if !on() {
        return true;
    }
    let me = thread_id();
    match REPORTER.compare_exchange(0, me, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => true,
        Err(owner) => owner == me,
    }
}

fn turn(most: Duration) -> Turn {
    if WRITING.get() {
        return Turn::note("; DRED already in progress on this thread");
    }
    let me = thread_id();
    match REPORTER.compare_exchange(0, me, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {}
        Err(owner) if owner == me => {}
        Err(_) => return wait_for_writer(most),
    }
    WRITING.set(true);
    Turn { note: None, _writer: Some(Writer) }
}

fn wait_for_writer(most: Duration) -> Turn {
    let start = Instant::now();
    while !WRITTEN.load(Ordering::Acquire) {
        if start.elapsed() >= most {
            return Turn::note("; timed out waiting for DRED on another thread");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Turn::note("; another thread handled DRED")
}

#[inline]
pub(super) fn send_gate(what: &str) {
    if lost() {
        stop(what);
    }
}

#[cold]
pub(super) fn stop(what: &str) -> ! {
    MET.fetch_add(1, Ordering::Relaxed);
    let Some(host) = made() else {
        fail(format_args!("host GPU device removed, found at a fence read ({what})"));
    };
    report(host, format_args!("host GPU device removed, found at a fence read ({what})"), removed_reason(&host.device))
}

fn reporting(reason: &windows::core::Error) -> Turn {
    if !lost() {
        lost_at(reason.code().0 as u32, reason.message().trim());
    }
    turn(DRED_WAIT)
}

pub(super) fn report(host: &Host, what: std::fmt::Arguments, reason: Option<windows::core::Error>) -> ! {
    report_with(host, what, reason, &[], super::mesh_trail::Scope::Flights(&[]))
}

pub(super) fn report_with(
    host: &Host,
    what: std::fmt::Arguments,
    reason: Option<windows::core::Error>,
    in_hand: &[&HostList],
    scope: super::mesh_trail::Scope<'_>,
) -> ! {
    let turn = match &reason {
        Some(e) => reporting(e),
        None => turn(DRED_WAIT),
    };
    let items = turn.note.is_none().then(|| line_within(LINE_WAIT).map(|mut line| std::mem::take(&mut line.line)));
    if matches!(items, Some(None)) {
        oldest::not_read();
    }
    let items = items.flatten();
    let flights: Vec<&Flight> = items
        .iter()
        .flatten()
        .filter_map(|item| match item {
            Late::Run(flight) => Some(flight),
            _ => None,
        })
        .collect();
    let flying = flights.iter().flat_map(|f| f.order.iter().map(|&i| f.lists[i].host()));
    let runs: Vec<&HostList> = in_hand.iter().copied().chain(flying).collect();
    if items.is_some() {
        say_lost(&flights, oldest::Seen::AtLoss, "in the line at the loss");
    }
    let text = format!(
        "{what}; {} submissions in flight of {} lists; threads of ours stopped at it: {}",
        flights.len(),
        runs.len() - in_hand.len(),
        MET.load(Ordering::Relaxed)
    );
    let scope = super::mesh_trail::Scope::Then(&scope, in_hand.len(), &flights);
    finish_with(Some(host), text, reason, Some(turn), &runs, scope)
}

impl Host {
    pub(super) fn reach(&self, fence: &ID3D12Fence, value: u64) -> Reach {
        let done = completed(&self.device, fence);
        if let Some(done) = done {
            super::queue_trail::seen(self, fence, done);
        }
        standing(done, value)
    }

    pub(super) fn completed(&self, fence: &ID3D12Fence) -> Option<u64> {
        completed(&self.device, fence)
    }
}

#[cfg(test)]
pub(super) mod tests;
