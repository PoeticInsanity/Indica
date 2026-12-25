// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) mod overlap;
pub(crate) mod played;
pub(crate) mod recent;
mod spans;
mod wait;

use super::*;
use crate::diag::load_stall;
use crate::submission::frame::turn::{self, Turn};
use spans::{Closed, FrameLedger, FrameResult, SLOT_TIMESTAMPS, SLOTS, TimestampRing, Window};
pub(crate) use spans::{Mean, Times};
pub(crate) use wait::{Calibration, Early, Origin, Pace};
#[cfg(test)]
pub(crate) use wait::{Call, pace};
use wait::{Sent, Totals, Turned};

fn on() -> bool {
    std::env::var_os("COROQ_GPU_TIMING").is_none_or(|v| v != "0")
}

pub(super) fn split_enabled(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_none_or(|v| v != "0")
}

fn split_on() -> bool {
    split_enabled(std::env::var_os("COROQ_CARD_WAIT_SPLIT").as_deref())
}

fn load_sample(
    busy: u64,
    span: u64,
    wait: &wait::Wait,
    frequency: u64,
    complete_split: bool,
) -> Option<load_stall::Gpu> {
    let us = |ticks: u64| {
        u64::try_from((u128::from(ticks) * 1_000_000).checked_div(u128::from(frequency))?).ok()
    };
    let split_us = if complete_split && wait.unknown == 0 {
        Some([
            us(wait.unsent)?,
            us(wait.sent)?,
            us(wait.by[Origin::Object as usize][0])?,
        ])
    } else {
        None
    };
    Some(load_stall::Gpu {
        busy_us: us(busy)?,
        span_us: us(span)?,
        split_us,
    })
}

fn counter() -> i64 {
    let mut ticks = 0i64;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut ticks) };
    ticks
}

pub(crate) const CALIBRATION_EVERY: std::time::Duration = std::time::Duration::from_millis(500);

struct Split {
    counter_hz: i64,
    calibration: Option<Calibration>,
    calibrated: std::time::Instant,
    sends: [[Vec<Sent>; SLOTS]; 2],
    ticks: Vec<(Option<u64>, Origin)>,
    totals: Totals,
}

impl Split {
    fn new(graphics: &ID3D12CommandQueue, frequency: u64) -> Option<Split> {
        let mut counter_hz = 0i64;
        if unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut counter_hz) } == 0 || counter_hz <= 0 {
            return None;
        }
        let per_slot = || Vec::with_capacity(spans::TIMED_CALLS_MAX as usize);
        let mut split = Split {
            counter_hz,
            calibration: None,
            calibrated: std::time::Instant::now(),
            sends: [std::array::from_fn(|_| per_slot()), std::array::from_fn(|_| per_slot())],
            ticks: Vec::with_capacity(spans::TIMED_CALLS_MAX as usize),
            totals: Totals::default(),
        };
        split.calibrate(graphics, frequency);
        Some(split)
    }

    fn calibrate(&mut self, graphics: &ID3D12CommandQueue, frequency: u64) {
        let (mut card, mut cpu) = (0, 0);
        let read = unsafe { graphics.GetClockCalibration(&mut card, &mut cpu) };
        self.calibrated = std::time::Instant::now();
        if read.is_ok() {
            self.calibration = Calibration::new(card, cpu as i64, frequency, self.counter_hz);
        }
    }

    fn counter_of(&self, at: std::time::Instant) -> i64 {
        let ago = i128::try_from(at.elapsed().as_nanos()).unwrap_or(0) * i128::from(self.counter_hz) / 1_000_000_000;
        counter() - ago as i64
    }

    fn turned(&self, turn: Turn) -> Option<Turned> {
        let calibration = self.calibration?;
        let [due, came] = [turn.due, turn.came].map(|at| calibration.card_ticks(self.counter_of(at)));
        let us = |time: std::time::Duration| time.as_micros() as i64;
        let tick = crate::presentation::reflex::present_tick();
        let course = tick.map(|tick| turn.passed().saturating_duration_since(tick));
        Some(Turned {
            interval_us: us(turn.interval),
            due,
            came,
            after_us: turn.after_the_last.map(us),
            course_us: course.map(us),
        })
    }

    fn course_us(&self, course: spans::Course) -> Option<u64> {
        let ticks = self.calibration?.counter_at(course.ended) - course.began;
        u64::try_from(i128::from(ticks) * 1_000_000 / i128::from(self.counter_hz)).ok()
    }

    fn noted(&mut self, queue: usize, place: usize, first: u32, origin: Origin, lists: &[Option<ID3D12CommandList>]) {
        let sends = &mut self.sends[queue][place];
        let at = (first / 2) as usize;
        sends.truncate(at);
        sends.resize(at, Sent::default());
        let now = counter();
        sends.push(Sent { counter: now, origin });
        crate::diag::frame_chain::sent(now);
        crate::diag::frame_chain::holds(now, lists);
        crate::host::create_times::submitting_thread();
    }

    fn tell_chain(&self, queue: usize, place: usize, ticks: &[u64]) {
        let Some(calibration) = self.calibration else {
            return;
        };
        for (sent, call) in self.sends[queue][place].iter().zip(ticks.chunks_exact(2)) {
            if sent.counter != 0 {
                let [from, to] = [call[0], call[1]].map(|t| calibration.counter_at(t));
                crate::diag::frame_chain::card(queue, sent.origin, sent.counter, from, to);
            }
        }
    }

    fn converted(&mut self, queue: usize, place: usize) -> &[(Option<u64>, Origin)] {
        let calibration = self.calibration;
        let ticks = |s: &Sent| calibration.filter(|_| s.counter != 0).map(|c| c.card_ticks(s.counter));
        self.ticks.clear();
        self.ticks.extend(self.sends[queue][place].iter().map(|s| (ticks(s), s.origin)));
        &self.ticks
    }
}

struct Stamped {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    mapped: *const u64,
    kind: D3D12_COMMAND_LIST_TYPE,
    allocator: ID3D12CommandAllocator,
    lists: Vec<Option<ID3D12CommandList>>,
    resolve: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)>,
    fence: ID3D12Fence,
    signalled: u64,
}

impl Stamped {
    fn new(device: &ID3D12Device, kind: D3D12_COMMAND_LIST_TYPE) -> windows::core::Result<Stamped> {
        let count = SLOTS as u32 * SLOT_TIMESTAMPS;
        let readback = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(count) * 8,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut heap: Option<ID3D12QueryHeap> = None;
        let mut back: Option<ID3D12Resource> = None;
        let mut mapped = std::ptr::null_mut();
        unsafe {
            device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 }, &mut heap)?;
            device.CreateCommittedResource(&readback, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut back)?;
        }
        let heap = heap.ok_or_else(windows::core::Error::empty)?;
        let back = back.ok_or_else(windows::core::Error::empty)?;
        unsafe { back.Map(0, None, Some(&mut mapped))? };
        crate::memory::host_pools::committed(crate::memory::host_pools::Pool::ReadBack, &readback, &back);
        crate::memory::host_pools::query_heap(&heap, count);
        let resolve = (0..SLOTS)
            .map(|_| -> windows::core::Result<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)> {
                unsafe {
                    let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind)?;
                    let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None)?;
                    list.Close()?;
                    Ok((allocator, list))
                }
            })
            .collect::<windows::core::Result<Vec<_>>>()?;
        Ok(Stamped {
            heap,
            back,
            mapped: mapped.cast(),
            kind,
            allocator: unsafe { device.CreateCommandAllocator(kind)? },
            lists: vec![None; count as usize],
            resolve,
            fence: unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE)? },
            signalled: 0,
        })
    }

    fn list(&mut self, device: &ID3D12Device, at: u32) -> Option<ID3D12CommandList> {
        let slot = self.lists.get_mut(at as usize)?;
        if slot.is_none() {
            let list = unsafe {
                (|| -> windows::core::Result<ID3D12GraphicsCommandList> {
                    let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, self.kind, &self.allocator, None)?;
                    list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, at);
                    list.Close()?;
                    Ok(list)
                })()
            };
            *slot = list.ok()?.cast().ok();
        }
        slot.clone()
    }

    fn resolve(&mut self, queue: &ID3D12CommandQueue, place: usize, count: u32) -> (bool, Option<u64>) {
        let first = place as u32 * SLOT_TIMESTAMPS;
        let (allocator, list) = &self.resolve[place];
        let resolved = unsafe {
            (|| -> windows::core::Result<()> {
                allocator.Reset()?;
                list.Reset(allocator, None)?;
                list.ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first, count, &self.back, u64::from(first) * 8);
                list.Close()?;
                super::fence_state::send_gate("the frame's timestamps");
                let one = [Some(list.cast()?)];
                crate::host::queue_lock::serial(|| queue.ExecuteCommandLists(&one));
                Ok(())
            })()
        }
        .is_ok();
        let value = self.signalled + 1;
        let signalled = unsafe { queue.Signal(&self.fence, value) }.is_ok();
        if signalled {
            self.signalled = value;
        }
        (resolved, signalled.then_some(value))
    }

    fn read(&self, place: usize, count: u32, out: &mut Vec<u64>) {
        out.clear();
        let count = count.min(SLOT_TIMESTAMPS) as usize;
        out.reserve(count);
        unsafe {
            std::ptr::copy_nonoverlapping(self.mapped.add(place * SLOT_TIMESTAMPS as usize), out.as_mut_ptr(), count);
            out.set_len(count);
        }
    }
}

struct State {
    frame: u64,
    rings: [TimestampRing; 2],
    queues: [Option<Stamped>; 2],
    frames: FrameLedger,
    overlap: Option<overlap::Meter>,
    window: Window,
    frequency: u64,
    second: (Times<f64>, u32, u32),
    read: Vec<u64>,
    split: Option<Split>,
}

unsafe impl Send for State {}

static TIMING: OnceLock<Option<Mutex<State>>> = OnceLock::new();

fn lock(timing: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    timing.lock().unwrap_or_else(|e| e.into_inner())
}

fn same_clock(queues: &[ID3D12CommandQueue; 2], frequency: u64) -> bool {
    use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};
    let mut counter = 0i64;
    unsafe {
        if windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut counter) == 0 || counter <= 0 {
            return false;
        }
        if queues[COMPUTE].GetTimestampFrequency().ok() != Some(frequency) {
            return false;
        }
        let calibrated = |queue: &ID3D12CommandQueue| {
            let (mut card, mut cpu) = (0, 0);
            queue.GetClockCalibration(&mut card, &mut cpu).ok().map(|()| (i128::from(card), i128::from(cpu)))
        };
        let (Some((g, g_cpu)), Some((c, c_cpu))) = (calibrated(&queues[GRAPHICS]), calibrated(&queues[COMPUTE])) else {
            return false;
        };
        let expected = g + (c_cpu - g_cpu) * i128::from(frequency) / i128::from(counter);
        (c - expected).abs() <= i128::from(frequency / 1000)
    }
}

impl Host {
    fn frame_time(&self) -> Option<&'static Mutex<State>> {
        TIMING
            .get_or_init(|| {
                use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};
                if !on() {
                    tracing::info!(target: "coroq_gpu::host", "the card's frame time: not measured (COROQ_GPU_TIMING=0)");
                    return None;
                }
                let frequency = match unsafe { self.queues[GRAPHICS].GetTimestampFrequency() } {
                    Ok(f) if f > 0 => f,
                    _ => {
                        tracing::info!(target: "coroq_gpu::host", "the card's frame time: not measured (the graphics queue gives no timestamp frequency)");
                        return None;
                    }
                };
                let graphics = match Stamped::new(&self.device, D3D12_COMMAND_LIST_TYPE_DIRECT) {
                    Ok(s) => s,
                    Err(e) => {
                        tracing::warn!(target: "coroq_gpu::host", error = %e, "the card's frame time: not measured (no timestamp heap)");
                        return None;
                    }
                };
                let same = same_clock(&self.queues, frequency);
                let kind = unsafe { self.queues[COMPUTE].GetDesc() }.Type;
                let compute = if same { Stamped::new(&self.device, kind).ok() } else { None };
                tracing::info!(
                    target: "coroq_gpu::host",
                    frequency,
                    "the card's frame time: timestamps on the graphics queue{}",
                    match (same, compute.is_some()) {
                        (_, true) => " and the compute queue (one clock)",
                        (true, false) => "; the compute queue's calls not timed (no timestamp heap for it)",
                        (false, _) => "; the compute queue's calls not timed (its clock is not the graphics queue's)",
                    }
                );
                let overlap = compute.is_some().then(overlap::Meter::default);
                let mut queues = [None, None];
                queues[GRAPHICS] = Some(graphics);
                queues[COMPUTE] = compute;
                Some(Mutex::new(State {
                    frame: 0,
                    rings: Default::default(),
                    queues,
                    frames: FrameLedger::default(),
                    overlap,
                    window: Window::default(),
                    frequency,
                    second: (Times::default(), 0, 0),
                    read: Vec::with_capacity(SLOT_TIMESTAMPS as usize),
                    split: if split_on() { Split::new(&self.queues[GRAPHICS], frequency) } else { None },
                }))
            })
            .as_ref()
    }

    pub(super) unsafe fn execute_lists(&self, queue: usize, lists: &[Option<ID3D12CommandList>]) {
        unsafe { self.execute_lists_from(Origin::Title, queue, lists) };
    }

    pub(super) unsafe fn execute_lists_from(&self, origin: Origin, queue: usize, lists: &[Option<ID3D12CommandList>]) {
        crate::memory::alias_pool::tiles::ahead_of(self, queue == crate::submission::queue::host_queues::COMPUTE);
        let held = if queue == crate::submission::queue::host_queues::GRAPHICS {
            super::sends::take_held()
        } else {
            Vec::new()
        };
        let lists: Vec<Option<ID3D12CommandList>> = held.into_iter().map(Some).chain(lists.iter().cloned()).collect();
        super::issue::put(self, super::issue::Call::Lists { origin, queue, lists });
    }

    pub(super) unsafe fn execute_lists_now(&self, origin: Origin, queue: usize, lists: &[Option<ID3D12CommandList>]) {
        super::fence_state::send_gate("a send to a host queue");
        self.stamped(origin, queue, lists, |lists| unsafe { self.execute_typed(queue, lists) });
    }

    pub(super) fn stamped<R>(
        &self,
        origin: Origin,
        queue: usize,
        lists: &[Option<ID3D12CommandList>],
        send: impl FnOnce(&[Option<ID3D12CommandList>]) -> R,
    ) -> R {
        if !lists.is_empty()
            && let Some(timing) = self.frame_time()
        {
            let mut held = lock(timing);
            let state = &mut *held;
            let told_apart = origin != Origin::Generation || state.split.is_some();
            if told_apart
                && let Some(stamped) = state.queues[queue].as_mut()
                && let Some((place, first)) = state.rings[queue].stamp(state.frame)
            {
                let at = place as u32 * SLOT_TIMESTAMPS + first;
                match (stamped.list(&self.device, at), stamped.list(&self.device, at + 1)) {
                    (Some(before), Some(behind)) => {
                        if queue == crate::submission::queue::host_queues::COMPUTE
                            && let Some(meter) = &mut state.overlap
                        {
                            let native = lists.iter().flatten().all(|l| {
                                unsafe { l.GetType() == D3D12_COMMAND_LIST_TYPE_COMPUTE }
                            });
                            meter.group(state.frame, native);
                        }
                        load_stall::sending(origin.name());
                        if let Some(split) = state.split.as_mut() {
                            split.noted(queue, place, first, origin, lists);
                        }
                        let mut all = Vec::with_capacity(lists.len() + 2);
                        all.push(Some(before));
                        all.extend_from_slice(lists);
                        all.push(Some(behind));
                        return send(&all);
                    }
                    _ => state.rings[queue].spoil(),
                }
            }
        }
        if !lists.is_empty() {
            load_stall::sending(origin.name());
        }
        send(lists)
    }

    unsafe fn execute_typed(&self, queue: usize, lists: &[Option<ID3D12CommandList>]) {
        super::alone::sent(&self.queues[queue], lists, |lists| unsafe { self.execute_together(queue, lists) });
    }

    unsafe fn execute_together(&self, queue: usize, lists: &[Option<ID3D12CommandList>]) {
        let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::CardSubmit, lists.len() as u64);
        let owner = &self.queues[queue];
        if queue == crate::submission::queue::host_queues::COMPUTE && let Some(bridge) = &self.compute_queue {
            if let Err(e) = unsafe { bridge.execute(owner, lists) } {
                super::fail_hr(e.code(), format_args!("compute queue fence failed ({e})"));
            }
        } else {
            super::compute_queue::tally::called(queue);
            let send = || unsafe { owner.ExecuteCommandLists(lists) };
            if queue == crate::submission::queue::host_queues::GRAPHICS {
                super::queue_lock::graphics::call(send);
            } else {
                super::queue_lock::serial(send);
            }
        }
    }

    pub(super) fn frame_time_end(&self, title: u64, shown_later: bool) -> Option<u64> {
        let Some(timing) = self.frame_time() else {
            load_stall::end(title, None, shown_later);
            crate::diag::frame_file::frame_ended(None, shown_later);
            load_stall::report(false);
            return None;
        };
        let mut held = lock(timing);
        let state = &mut *held;
        let ended = state.frame;
        state.frame += 1;
        load_stall::end(title, Some(ended), shown_later);
        crate::diag::rested_frames::ended(ended);
        crate::diag::frame_file::frame_ended(Some(ended), shown_later);
        let frequency = state.frequency;
        if let Some(split) = state.split.as_mut()
            && split.calibrated.elapsed() >= CALIBRATION_EVERY
        {
            split.calibrate(&self.queues[crate::submission::queue::host_queues::GRAPHICS], frequency);
        }
        let mut timed_calls = false;
        for queue in 0..2 {
            let Some(stamped) = state.queues[queue].as_mut() else {
                continue;
            };
            let Some(closed) = state.rings[queue].close() else {
                continue;
            };
            timed_calls = true;
            let closed = match closed {
                Closed::Read { frame, place, count, whole } => {
                    let _turn = (queue == crate::submission::queue::host_queues::GRAPHICS)
                        .then(super::queue_lock::graphics::Turn::begin);
                    let (resolved, fence) = stamped.resolve(&self.queues[queue], place, count);
                    state.rings[queue].sent(place, frame, fence, count, whole && resolved);
                    Closed::Read { frame, place, count, whole: whole && resolved && fence.is_some() }
                }
                missed => missed,
            };
            state.frames.closed(queue, closed);
        }
        if !timed_calls {
            load_stall::card(ended, ended, || None);
            crate::diag::frame_file::card_time(ended, None, None);
        } else if SwapChain::measuring_latency()
            && let Some(split) = &state.split
            && let Some(began) = crate::presentation::reflex::present_tick()
        {
            state.frames.began(ended, split.counter_of(began));
        }
        if let Some(turn) = turn::take()
            && let Some(turned) = state.split.as_ref().and_then(|split| split.turned(turn))
        {
            state.frames.turned(ended, turned);
        }
        let mut courses_us = Vec::new();
        let longest = state.frequency;
        for queue in 0..2 {
            let Some(stamped) = state.queues[queue].as_ref() else {
                continue;
            };
            let done = unsafe { stamped.fence.GetCompletedValue() };
            let (frames, read, split, overlap) =
                (&mut state.frames, &mut state.read, &mut state.split, &mut state.overlap);
            state.rings[queue].landed(done, |place, sent| {
                stamped.read(place, sent.count, read);
                if let Some(meter) = overlap {
                    meter.read(sent.frame, queue, read);
                }
                if sent.whole
                    && crate::diag::frame_chain::on()
                    && let Some(split) = split.as_ref()
                {
                    split.tell_chain(queue, place, read);
                }
                let sends = split.as_mut().map_or(&[][..], |split| split.converted(queue, place));
                frames.read(queue, sent.frame, sent.whole, read.as_slice(), longest, sends);
            });
        }
        let ms = 1e3 / state.frequency as f64;
        let (window, second, split, overlap) =
            (&mut state.window, &mut state.second, &mut state.split, &mut state.overlap);
        state.frames.done(ended, |outcome| match outcome {
            FrameResult::Measured { frame, measure, joined, pace, early, course } => {
                courses_us.extend(course.and_then(|course| split.as_ref()?.course_us(course)));
                let load = measure.load();
                let wait::Measure { busy, span, wait, neural, generation, .. } = measure;
                let known = joined && split.as_ref().is_some_and(|s| s.calibration.is_some());
                let us = |ticks: i64| (ticks as f64 * ms * 1e3) as i64;
                if let Some(pace) = pace.filter(|_| known) {
                    recent::paced(pace.map(us));
                }
                if let Some(early) = early.filter(|_| known) {
                    recent::turned(early.map(us));
                }
                load_stall::card(frame, ended, || load_sample(busy, span, &wait, frequency, known));
                if let Some(meter) = overlap {
                    meter.finish(frame, true);
                }
                let columns = split.as_mut().and_then(|split| {
                    split.totals.add(busy, &wait, ms);
                    wait.columns_us(frequency)
                });
                let times = Times { busy, span, load, neural, generation }.map(|ticks| ticks as f64 * ms);
                let complete = columns.filter(|_| wait.from_previous);
                recent::neural(times.neural as f32);
                crate::diag::hitch_window::measured(frame, times.busy, complete);
                crate::diag::rested_frames::measured(frame, times.busy);
                crate::diag::frame_file::card_time(frame, Some(times.busy), columns);
                window.measured(times, (known && wait.unknown == 0).then(|| wait.unsent as f64 * ms));
                second.0.add(times);
                second.1 += 1;
            }
            FrameResult::Missed { frame } => {
                if let Some(meter) = overlap {
                    meter.finish(frame, false);
                }
                load_stall::card(frame, ended, || None);
                crate::diag::frame_file::card_time(frame, None, None);
                second.2 += 1;
            }
        });
        if let Some(mean) = state.window.frame(std::time::Instant::now()) {
            crate::overlay::perf::card(mean);
            recent::publish(mean.map(|m| m.times));
        }
        drop(held);
        courses_us.into_iter().for_each(SwapChain::simulation_ended_on_card);
        load_stall::report(false);
        Some(ended)
    }
}

pub(super) fn line() {
    let Some(Some(timing)) = TIMING.get() else {
        return;
    };
    let (totals, overlap, (times, measured, missed)) = {
        let mut held = lock(timing);
        let wait = held.split.as_mut().and_then(|split| split.totals.line(std::time::Instant::now()));
        let frequency = held.frequency;
        let lists = overlap::take_lists();
        let overlap = held.overlap.as_mut().and_then(|meter| meter.line(frequency, lists));
        (wait, overlap, std::mem::take(&mut held.second))
    };
    if let Some(line) = overlap {
        tracing::info!(target: "coroq_gpu::host", "{line}");
    }
    if let Some(wait) = totals {
        tracing::info!(target: "coroq_gpu::host", "{wait}");
    }
    let Times { busy, span, neural, generation, .. } = times.map(|ms| match measured {
        0 => "-".to_owned(),
        n => format!("{:.1}", ms / f64::from(n)),
    });
    tracing::info!(
        target: "coroq_gpu::host",
        "the card's time per frame by its timestamps: {busy} ms busy, {span} ms from the first list to the last; \
         {measured} frames measured, {missed} not (the title's lists and the layer's own on the host queues, DLSS 5's \
         {neural} ms among them; frame generation's {generation} ms on top of it; the copy queue's not counted)",
    );
}
