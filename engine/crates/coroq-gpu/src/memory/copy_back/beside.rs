// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use super::buffers::Lines;
use crate::diag::turns::Turns;
use crate::host::Host;
use crate::host::own_queue::{OwnQueue, own_copy};
use crate::memory::host_pools::Pool;

pub(crate) const SWITCH: &str = "COROQ_READBACKS_BESIDE";
const PLACE: u64 = D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as u64;
const STAGES: usize = 6;
const LINE_EVERY: u64 = 5;
const LANDS_WITHIN: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
enum Count {
    Images,
    Copies,
    Bytes,
    Straight,
    NoStage,
    Waits,
    WaitedUs,
    GivenUp,
    Behind,
}

static COUNTS: [AtomicU64; Count::Behind as usize + 1] = [const { AtomicU64::new(0) }; Count::Behind as usize + 1];
static STAGED: AtomicU64 = AtomicU64::new(0);
static MADE: AtomicUsize = AtomicUsize::new(0);
static REFUSED: AtomicBool = AtomicBool::new(false);

fn add(what: Count, n: u64) {
    COUNTS[what as usize].fetch_add(n, Relaxed);
}

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(std::env::var(SWITCH).ok().as_deref().map(str::trim), Some("1" | "on" | "true"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "textures the processor reads back: {} ({SWITCH}: off by default, 1 on)",
            if on {
                "copied within the card's memory behind the lists, and from there to the PC's memory on a copy queue of \
                 the layer's own, while the card goes on"
            } else {
                "copied to the PC's memory behind the lists, and what follows waits"
            }
        );
        on
    })
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fault {
    None,
    Queue,
    Landing,
    Event,
    Refused,
}

#[cfg(test)]
static LEFT_OUT: Mutex<Fault> = Mutex::new(Fault::None);

#[cfg(test)]
pub(crate) fn leaves_out(fault: Fault) {
    *LEFT_OUT.lock().unwrap_or_else(|e| e.into_inner()) = fault;
}

#[cfg(test)]
fn left_out(fault: Fault) -> bool {
    *LEFT_OUT.lock().unwrap_or_else(|e| e.into_inner()) == fault
}

#[cfg(test)]
pub(crate) fn reached_for_test() -> [u64; 2] {
    let Some(Some(beside)) = BESIDE.get() else { return [0; 2] };
    [beside.done(), beside.sent.load(Acquire)]
}

#[cfg(test)]
pub(crate) fn held_for_test() -> u64 {
    STAGED.load(Relaxed)
}

#[cfg(test)]
pub(crate) fn takes_a_place_and_drops_it(host: &Host) -> bool {
    beside(host).and_then(|beside| beside.stage(host, PLACE)).is_some()
}

struct Stage {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    held: Option<(ID3D12Resource, u64)>,
    until: u64,
}

impl Drop for Stage {
    fn drop(&mut self) {
        MADE.fetch_sub(1, Relaxed);
        STAGED.fetch_sub(self.held.as_ref().map_or(0, |(_, size)| *size), Relaxed);
    }
}

struct Event(HANDLE);

unsafe impl Send for Event {}

struct Beside {
    queue: &'static OwnQueue,
    fence: ID3D12Fence,
    sent: AtomicU64,
    stages: Mutex<Vec<Stage>>,
    event: Mutex<Event>,
}

unsafe impl Send for Beside {}
unsafe impl Sync for Beside {}

static BESIDE: OnceLock<Option<Beside>> = OnceLock::new();

fn beside(host: &Host) -> Option<&'static Beside> {
    let made = || {
        let queue = own_copy(host)?;
        let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.ok()?;
        let event = Event(unsafe { CreateEventW(None, false, false, None) }.ok()?);
        crate::host::name(&fence, || "the end of the copies to the PC's memory".to_owned());
        Some(Beside { queue, fence, sent: AtomicU64::new(0), stages: Mutex::default(), event: Mutex::new(event) })
    };
    BESIDE.get_or_init(made).as_ref()
}

fn list(host: &Host) -> windows::core::Result<Stage> {
    let device = &host.device;
    unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY)?;
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &allocator, None)?;
        list.Close()?;
        MADE.fetch_add(1, Relaxed);
        Ok(Stage { allocator, list, held: None, until: 0 })
    }
}

impl Beside {
    fn done(&self) -> u64 {
        unsafe { self.fence.GetCompletedValue() }
    }

    fn stage(&self, host: &Host, bytes: u64) -> Option<Stage> {
        let done = self.done();
        let taken = {
            let mut stages = self.stages.lock().unwrap_or_else(|e| e.into_inner());
            match stages.iter().position(|stage| stage.until <= done) {
                Some(at) => Some(stages.swap_remove(at)),
                None if MADE.load(Relaxed) < STAGES => None,
                None => return None,
            }
        };
        let mut stage = match taken {
            Some(stage) => stage,
            None => list(host).ok()?,
        };
        if stage.held.as_ref().is_none_or(|(_, size)| *size < bytes) {
            let size = bytes.next_multiple_of(D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT as u64);
            let before = stage.held.take().map_or(0, |(_, size)| size);
            STAGED.fetch_sub(before, Relaxed);
            let buffer = host.uav_buffer(Pool::Bind, size)?;
            crate::host::name(&buffer, || format!("textures on their way to the PC's memory {size:#x}"));
            STAGED.fetch_add(size, Relaxed);
            stage.held = Some((buffer, size));
        }
        Some(stage)
    }

    fn over(&self, number: u64) -> bool {
        if self.done() >= number {
            return true;
        }
        let began = Instant::now();
        let event = self.event.lock().unwrap_or_else(|e| e.into_inner());
        let mut asked = unsafe { self.fence.SetEventOnCompletion(number, event.0) }.is_ok();
        while asked && self.done() < number {
            let left = LANDS_WITHIN.saturating_sub(began.elapsed()).as_millis() as u32;
            asked = left > 0 && unsafe { WaitForSingleObject(event.0, left) } == WAIT_OBJECT_0;
            #[cfg(test)]
            if asked && left_out(Fault::Event) {
                return true;
            }
        }
        drop(event);
        let over = self.done() >= number;
        add(Count::Waits, 1);
        add(Count::WaitedUs, began.elapsed().as_micros() as u64);
        if !over {
            add(Count::GivenUp, 1);
            tracing::warn!(target: "coroq_gpu::host", number, "copies to the PC's memory: not over after 2 s ({SWITCH})");
        }
        over
    }
}

#[derive(Default)]
pub(crate) struct Ticket {
    number: AtomicU64,
    lost: AtomicBool,
}

impl Ticket {
    pub(super) fn lands(&self) -> bool {
        #[cfg(test)]
        if left_out(Fault::Landing) {
            return true;
        }
        let number = self.number.load(Acquire);
        match BESIDE.get() {
            Some(Some(beside)) if number > 0 => beside.over(number),
            _ => !self.lost.load(Acquire),
        }
    }
}

pub(crate) struct Waiting {
    stage: Stage,
    ticket: Arc<Ticket>,
}

pub(super) struct Plan {
    waiting: Waiting,
    pub(super) buffer: ID3D12Resource,
    pub(super) at: Vec<u64>,
}

impl Plan {
    pub(super) fn ticket(&self) -> Arc<Ticket> {
        self.waiting.ticket.clone()
    }

    pub(super) fn waits(self) -> Waiting {
        self.waiting
    }
}

fn placed(lines: &[Lines]) -> (Vec<u64>, u64) {
    let mut end = 0u64;
    let at = lines
        .iter()
        .map(|of| {
            let at = end.next_multiple_of(PLACE);
            end = at + of.bytes();
            at
        })
        .collect();
    (at, end)
}

fn recorded(stage: &Stage, buffer: &ID3D12Resource, at: &[u64], lines: &[Lines]) -> windows::core::Result<()> {
    unsafe {
        stage.allocator.Reset()?;
        stage.list.Reset(&stage.allocator, None)?;
        for (of, &at) in lines.iter().zip(at) {
            for [from, bytes] in of.runs() {
                stage.list.CopyBufferRegion(of.buffer, of.offset + from, buffer, at + from, bytes);
            }
        }
        stage.list.Close()
    }
}

pub(super) fn plan(host: &Host, lines: &[Option<Lines>]) -> Option<Plan> {
    static TURNS: Turns = Turns::of(SWITCH);
    if !asked() || !TURNS.on() || lines.is_empty() || REFUSED.load(Relaxed) {
        return None;
    }
    let made = (|| {
        let lines: Vec<Lines> = lines.iter().copied().collect::<Option<_>>()?;
        let beside = beside(host)?;
        let (at, bytes) = placed(&lines);
        let stage = beside.stage(host, bytes)?;
        let buffer = stage.held.as_ref()?.0.clone();
        recorded(&stage, &buffer, &at, &lines).ok()?;
        add(Count::Images, 1);
        add(Count::Copies, lines.len() as u64);
        add(Count::Bytes, bytes);
        Some(Plan { waiting: Waiting { stage, ticket: Arc::default() }, buffer, at })
    })();
    if made.is_none() {
        add(Count::NoStage, 1);
    }
    made
}

pub(super) fn straight(host: &Host, queue: usize, copies: usize) {
    if copies == 0 || !asked() {
        return;
    }
    add(Count::Straight, copies as u64);
    if let Some(Some(beside)) = BESIDE.get() {
        let sent = beside.sent.load(Acquire);
        if sent > 0 && host.queue_after(queue, &beside.fence, sent) {
            add(Count::Behind, 1);
        }
    }
}

impl Waiting {
    pub(crate) fn goes(self, fence: &ID3D12Fence, value: u64) {
        let Waiting { mut stage, ticket } = self;
        let Some(Some(beside)) = BESIDE.get() else { return };
        let mut stages = beside.stages.lock().unwrap_or_else(|e| e.into_inner());
        let number = beside.sent.load(Acquire) + 1;
        let after: &[(&ID3D12Fence, u64)] = &[(fence, value)];
        #[cfg(test)]
        let after = if left_out(Fault::Queue) { &[] } else { after };
        let runs = || beside.queue.run(&stage.list, after, (&beside.fence, number));
        #[cfg(test)]
        let ran = if left_out(Fault::Refused) { Err(windows::core::Error::empty()) } else { runs() };
        #[cfg(not(test))]
        let ran = runs();
        if let Err(e) = ran {
            ticket.lost.store(true, Release);
            REFUSED.store(true, Relaxed);
            std::mem::forget(stage);
            tracing::warn!(
                target: "coroq_gpu::host",
                error = %e,
                "copies to the PC's memory: the card did not take them beside; from now on they go behind the lists ({SWITCH})"
            );
            return;
        }
        beside.sent.store(number, Release);
        ticket.number.store(number, Release);
        stage.until = number;
        stages.push(stage);
    }
}

pub(crate) fn second(frames: f64) {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !asked() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    let frames = FRAMES.swap(0, Relaxed);
    let count = COUNTS.each_ref().map(|count| count.swap(0, Relaxed));
    let of = |what: Count| count[what as usize];
    if of(Count::Copies) + of(Count::Straight) > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            "textures read back, {frames} images: {} copies in {} sends beside the title's queues, {:.2} MB, {:.1} MB of \
             the card's memory held for them; {} copied straight behind the lists, {} sends with no place beside, {} that \
             waited for copies beside; the title's fences waited for {} of them, {} us, {} given up ({SWITCH})",
            of(Count::Copies),
            of(Count::Images),
            of(Count::Bytes) as f64 / 1e6,
            STAGED.load(Relaxed) as f64 / 1e6,
            of(Count::Straight),
            of(Count::NoStage),
            of(Count::Behind),
            of(Count::Waits),
            of(Count::WaitedUs),
            of(Count::GivenUp),
        );
    }
}
