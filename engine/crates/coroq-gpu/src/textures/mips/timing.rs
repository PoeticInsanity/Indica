// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::late;

mod awaited;
#[cfg(test)]
mod tests;

pub(super) use awaited::Awaited;

const FOLLOWED: usize = 1 << 13;
const LOOKS_IN_VAIN: u32 = 1 << 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    pub(super) handle: u64,
    pub(super) change: u64,
}

#[derive(Clone, Debug)]
struct Trace {
    key_handle: u64,
    key_change: u64,
    texinfo: usize,
    content: Option<(u32, u32)>,
    first: u32,
    requested: u64,
    read_begin: Option<u64>,
    read_end: Option<u64>,
    resident: Option<u64>,
    in_pc: bool,
    submission: Option<u64>,
    drawn: Option<u64>,
    draw_frame: Option<u64>,
    presented: Option<u64>,
    present_frame: Option<u64>,
    in_vain: u32,
}

impl Trace {
    fn new(key: Key, texinfo: usize, content: Option<(u32, u32)>, first: u32, at: u64) -> Trace {
        Trace {
            key_handle: key.handle,
            key_change: key.change,
            texinfo,
            content,
            first,
            requested: at,
            read_begin: None,
            read_end: None,
            resident: None,
            in_pc: false,
            submission: None,
            drawn: None,
            draw_frame: None,
            presented: None,
            present_frame: None,
            in_vain: 0,
        }
    }

    fn waits_for_a_draw(&self) -> bool {
        self.resident.is_some() && self.drawn.is_none()
    }
}

fn of(handle: u64) -> std::ops::RangeInclusive<Key> {
    Key { handle, change: 0 }..=Key { handle, change: u64::MAX }
}

struct Look {
    first_draw: Option<Trace>,
    waits: bool,
}

struct Registry {
    traces: BTreeMap<Key, Trace>,
    asked: VecDeque<Key>,
    drawn: Vec<(u64, Key)>,
    left_out: u64,
}

impl Registry {
    const fn new() -> Self {
        Registry {
            traces: BTreeMap::new(),
            asked: VecDeque::new(),
            drawn: Vec::new(),
            left_out: 0,
        }
    }

    fn request(
        &mut self,
        key: Key,
        texinfo: usize,
        content: Option<(u32, u32)>,
        first: u32,
        at: u64,
    ) -> Option<Trace> {
        if self.traces.contains_key(&key) {
            return None;
        }
        let trace = Trace::new(key, texinfo, content, first, at);
        self.traces.insert(key, trace.clone());
        self.asked.push_back(key);
        if self.asked.len() > FOLLOWED
            && let Some(oldest) = self.asked.pop_front()
        {
            self.leaves_out(oldest);
        }
        Some(trace)
    }

    fn leaves_out(&mut self, key: Key) {
        if self.traces.remove(&key).is_some() {
            self.left_out += 1;
            if self.left_out.is_power_of_two() {
                tracing::info!(
                    left_out = self.left_out,
                    "mip timing: levels no longer followed, for they were not drawn among the last {FOLLOWED} asked for"
                );
            }
        }
    }

    fn read_begin(&mut self, key: Key, at: u64) -> Option<Trace> {
        let trace = self.traces.get_mut(&key)?;
        if trace.read_begin.is_some() || trace.read_end.is_some() {
            return None;
        }
        trace.read_begin = Some(at);
        Some(trace.clone())
    }

    fn read_end(&mut self, key: Key, at: u64) -> Option<Trace> {
        let trace = self.traces.get_mut(&key)?;
        if trace.read_end.is_some() {
            return None;
        }
        trace.read_end = Some(at);
        Some(trace.clone())
    }

    fn resident(&mut self, key: Key, at: u64, submission: u64, in_pc: bool) -> Option<Trace> {
        let trace = self.traces.get_mut(&key)?;
        if trace.resident.is_some() {
            return None;
        }
        trace.resident = Some(at);
        trace.submission = Some(submission);
        trace.in_pc = in_pc;
        Some(trace.clone())
    }

    fn replaced_by(&mut self, key: Key) -> Vec<Trace> {
        let older: Vec<Key> = self
            .traces
            .range(of(key.handle))
            .filter(|(older, trace)| older.change < key.change && trace.waits_for_a_draw())
            .map(|(older, _)| *older)
            .collect();
        older
            .into_iter()
            .filter_map(|older| self.traces.remove(&older))
            .collect()
    }

    fn drawn(&mut self, handle: u64, shown_first: u32, frame: u64, at: u64) -> Look {
        let mut look = Look {
            first_draw: None,
            waits: false,
        };
        let mut given_up = None;
        for (key, trace) in self.traces.range_mut(of(handle)).rev() {
            looked_at();
            if !trace.waits_for_a_draw() {
                continue;
            }
            if look.first_draw.is_none() && trace.first == shown_first {
                trace.drawn = Some(at);
                trace.draw_frame = Some(frame);
                self.drawn.push((frame, *key));
                look.first_draw = Some(trace.clone());
                continue;
            }
            trace.in_vain += 1;
            if trace.in_vain >= LOOKS_IN_VAIN {
                given_up = Some(*key);
            } else {
                look.waits = true;
            }
        }
        if let Some(key) = given_up {
            self.leaves_out(key);
        }
        look
    }

    fn presented(&mut self, frame: u64, at: u64) -> Vec<Trace> {
        let traces = &mut self.traces;
        let mut shown = Vec::new();
        self.drawn.retain(|&(drawn, key)| {
            if drawn > frame {
                return true;
            }
            if let Some(mut trace) = traces.remove(&key) {
                trace.presented = Some(at);
                trace.present_frame = Some(frame);
                shown.push(trace);
            }
            false
        });
        shown
    }

    fn release(&mut self, handle: u64) -> Vec<Trace> {
        let keys: Vec<Key> = self.traces.range(of(handle)).map(|(key, _)| *key).collect();
        keys.into_iter()
            .filter_map(|key| self.traces.remove(&key))
            .collect()
    }
}

#[cfg(test)]
thread_local! {
    static LOOKED_AT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static LOCKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[inline]
fn looked_at() {
    #[cfg(test)]
    LOOKED_AT.set(LOOKED_AT.get() + 1);
}

struct Traces {
    awaited: Awaited,
    registry: Mutex<Registry>,
}

impl Traces {
    const fn new() -> Self {
        Traces {
            awaited: Awaited::new(),
            registry: Mutex::new(Registry::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Registry> {
        #[cfg(test)]
        LOCKED.set(LOCKED.get() + 1);
        self.registry.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn resident(&self, key: Key, at: u64, submission: u64, in_pc: bool) -> (Option<Trace>, Vec<Trace>) {
        let mut registry = self.lock();
        let Some(trace) = registry.resident(key, at, submission, in_pc) else {
            return (None, Vec::new());
        };
        self.awaited.set(key.handle);
        (Some(trace), registry.replaced_by(key))
    }

    fn drawn(&self, handle: u64, shown_first: u32, frame: u64, at: u64) -> Option<Trace> {
        if !self.awaited.has(handle) {
            return None;
        }
        let mut registry = self.lock();
        let look = registry.drawn(handle, shown_first, frame, at);
        if !look.waits {
            self.awaited.clear(handle);
        }
        look.first_draw
    }
}

static TRACES: Traces = Traces::new();

#[inline]
pub(crate) fn awaits_a_draw(handle: u64) -> bool {
    TRACES.awaited.has(handle) || late::awaits_a_draw(handle)
}

pub(super) fn wanted(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1"))
}

struct Modes {
    verbose: bool,
    tracking: bool,
}

fn modes() -> &'static Modes {
    static MODES: OnceLock<Modes> = OnceLock::new();
    MODES.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_MIP_TIMING").ok().as_deref());
        if on {
            tracing::info!(
                "mip timing: request, read, residency, first draw and first present are recorded (COROQ_MIP_TIMING=1)"
            );
        }
        let aggregate = late::configure();
        Modes {
            verbose: on,
            tracking: on || aggregate,
        }
    })
}

pub(crate) fn tracking() -> bool {
    modes().tracking
}

pub(super) fn enabled() -> bool {
    modes().verbose
}

pub(super) fn now() -> u64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_micros()
        .min(u128::from(u64::MAX)) as u64
}

fn offset(trace: &Trace, at: Option<u64>) -> String {
    at.map_or_else(
        || "-".into(),
        |at| at.saturating_sub(trace.requested).to_string(),
    )
}

fn say(stage: &str, trace: &Trace) {
    let content = trace
        .content
        .map_or_else(|| "-".into(), |(path, index)| format!("{path:#x}/{index}"));
    tracing::info!(
        "mip timing: {stage} handle={:#x} change={} texinfo={:#x} content={} mip={} request_us=0 read_begin_us={} read_end_us={} resident_us={} draw_us={} present_us={} pc={} submission={} draw_frame={} present_frame={}",
        trace.key_handle,
        trace.key_change,
        trace.texinfo,
        content,
        trace.first,
        offset(trace, trace.read_begin),
        offset(trace, trace.read_end),
        offset(trace, trace.resident),
        offset(trace, trace.drawn),
        offset(trace, trace.presented),
        trace.in_pc,
        trace
            .submission
            .map_or_else(|| "-".into(), |n| n.to_string()),
        trace
            .draw_frame
            .map_or_else(|| "-".into(), |n| n.to_string()),
        trace
            .present_frame
            .map_or_else(|| "-".into(), |n| n.to_string()),
    );
}

pub(crate) fn requested(
    handle: u64,
    change: u64,
    texinfo: usize,
    content: Option<(u32, u32)>,
    first: u32,
) {
    if !enabled() {
        return;
    }
    let at = now();
    let trace = TRACES
        .lock()
        .request(Key { handle, change }, texinfo, content, first, at);
    if let Some(trace) = trace {
        say("request", &trace);
    }
}

pub(crate) fn read_begin(handle: u64, change: u64) {
    if !tracking() {
        return;
    }
    let at = now();
    late::read_begin(Key { handle, change }, at);
    if !enabled() {
        return;
    }
    let trace = TRACES.lock().read_begin(Key { handle, change }, at);
    if let Some(trace) = trace {
        say("read begin", &trace);
    }
}

pub(crate) fn read_end(handle: u64, change: u64) {
    if !tracking() {
        return;
    }
    let at = now();
    late::read_end(Key { handle, change }, at);
    if !enabled() {
        return;
    }
    let trace = TRACES.lock().read_end(Key { handle, change }, at);
    if let Some(trace) = trace {
        say("read end", &trace);
    }
}

fn lazy_memory() -> bool {
    static LAZY: OnceLock<bool> = OnceLock::new();
    *LAZY.get_or_init(|| std::env::var("COROQ_MIP_LAZY_MEMORY").as_deref() != Ok("0"))
}

pub(crate) fn resident(
    handle: u64,
    change: u64,
    submission: u64,
    object: usize,
    memory: impl FnOnce() -> bool,
) {
    late::resident(Key { handle, change }, object);
    if !enabled() {
        if !lazy_memory() {
            memory();
        }
        return;
    }
    let in_pc = memory();
    let at = now();
    let (trace, replaced) = TRACES.resident(Key { handle, change }, at, submission, in_pc);
    for trace in replaced {
        say("replaced before a draw", &trace);
    }
    if let Some(trace) = trace {
        say("resident", &trace);
    }
}

pub(crate) fn drawn(handle: u64, shown_first: u32, frame: u64, object: usize) {
    if !tracking() {
        return;
    }
    let at = now();
    late::drawn(handle, shown_first, object, frame, at);
    if !enabled() {
        return;
    }
    if let Some(trace) = TRACES.drawn(handle, shown_first, frame, at) {
        say("first draw", &trace);
    }
}

pub(crate) fn presented(frame: u64) {
    if !tracking() {
        return;
    }
    let at = now();
    late::presented(frame, at);
    if !enabled() {
        return;
    }
    let traces = TRACES.lock().presented(frame, at);
    for trace in traces {
        say("first present", &trace);
    }
}

pub(crate) fn released(handle: u64) {
    late::released(handle);
    if !enabled() {
        return;
    }
    let traces = TRACES.lock().release(handle);
    for trace in traces {
        say("incomplete at release", &trace);
    }
}
