// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::whole::LEAST;
use crate::host::HostList;
use crate::submission::barriers::{ACCESS_COMMON, GlobalBarrier, SYNC_ALL, SYNC_COMPUTE_SHADING};
use crate::submission::frame;

pub(crate) const SWITCH: &str = "COROQ_INDIRECT_NUMBERS";
const SLOTS: usize = 4096;
const WORDS: usize = 16;
const OVER: usize = 7;
const ACROSS: usize = 8;
pub(crate) const LANDED: u64 = 12;
const FIRST: u64 = 8;
const EVERY: u64 = 240;
const LINES: usize = 4000;
const LOST: u64 = u64::MAX;

static RESET: AtomicU64 = AtomicU64::new(0);

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "indirect launches past 65,535 groups: the number the card reads for each is noted, and said for the first \
                 {FIRST} frames after a reset of the title's renderer and after a program starts to run, for one frame in \
                 {EVERY}, whenever it is past {LEAST}, and for the last {LANDED} frames if the card is lost (0: none, or the card did \
                 not reach it; a list the layer runs twice says the larger of its two) ({SWITCH}=1)"
            );
        }
        on
    })
}

pub(super) fn renderer_made_again() {
    if on() {
        RESET.store(frame::current().max(1), Relaxed);
    }
}

struct Ring {
    buffer: ID3D12Resource,
    data: usize,
}

fn ring() -> Option<&'static Ring> {
    static RING: OnceLock<Option<Ring>> = OnceLock::new();
    RING.get_or_init(|| {
        let bytes = (SLOTS * WORDS * 4) as u64;
        let (buffer, data) = crate::host::host()?.shared_buffer(crate::memory::host_pools::Pool::Bind, bytes)?;
        crate::host::name(&buffer, || "numbers of the indirect launches".to_owned());
        Some(Ring { buffer, data: data as usize })
    })
    .as_ref()
}

struct Launch {
    frame: u64,
    since_reset: u64,
    ran: u64,
    program: u64,
    whole: bool,
    slot: usize,
}

#[cfg(test)]
pub(crate) type Said = (u64, u64, Vec<(u64, u32, bool)>);

struct Launches {
    #[cfg(test)]
    said: Vec<Said>,
    next: usize,
    waiting: VecDeque<Launch>,
    runs: BTreeMap<u64, [u64; 2]>,
    lines: usize,
}

static LAUNCHES: Mutex<Launches> = Mutex::new(Launches {
    #[cfg(test)]
    said: Vec::new(),
    next: 0,
    waiting: VecDeque::new(),
    runs: BTreeMap::new(),
    lines: 0,
});

fn launches() -> MutexGuard<'static, Launches> {
    LAUNCHES.lock().unwrap_or_else(|e| e.into_inner())
}

fn words(ring: &Ring, slot: usize) -> *mut u32 {
    (ring.data as *mut u32).wrapping_add(slot * WORDS)
}

pub(crate) fn note(list: &HostList, record: (&ID3D12Resource, u64), program: Option<u64>, whole: bool) -> bool {
    if !on() {
        return false;
    }
    let (Some(ring), Some(program)) = (ring(), program) else { return false };
    let now = frame::current();
    let mut all = launches();
    all.say(ring, now);
    if all.waiting.len() == SLOTS {
        return false;
    }
    let slot = all.next % SLOTS;
    let at = unsafe {
        words(ring, slot).write_bytes(0, WORDS);
        ring.buffer.GetGPUVirtualAddress() + (slot * WORDS * 4) as u64
    };
    let before = GlobalBarrier { sync: [SYNC_ALL, SYNC_COMPUTE_SHADING], access: [ACCESS_COMMON, ACCESS_COMMON] };
    list.list7.global_barrier(before);
    if !super::record_check(list, record, at, LEAST, 0) {
        return false;
    }
    let ran = super::whole::ran_since(&mut all.runs, program, now);
    let since_reset = now.saturating_sub(RESET.load(Relaxed));
    all.next += 1;
    all.waiting.push_back(Launch { frame: now, since_reset, ran, program, whole, slot });
    true
}

pub(crate) fn the_card_is_lost() {
    if on()
        && let Some(ring) = ring()
        && let Ok(mut all) = LAUNCHES.try_lock()
    {
        all.say(ring, LOST);
    }
}

fn told(launch: &Launch, over: bool) -> bool {
    over || launch.since_reset < FIRST || launch.ran < FIRST || launch.frame.is_multiple_of(EVERY)
}

impl Launches {
    fn say(&mut self, ring: &Ring, now: u64) {
        let lost = now == LOST;
        while let Some(first) = self.waiting.front().filter(|first| first.frame.saturating_add(LANDED) <= now) {
            let (frame, since_reset) = (first.frame, first.since_reset);
            let (mut line, mut count, mut past) = (String::new(), 0, 0);
            #[cfg(test)]
            self.said.push((frame, since_reset, Vec::new()));
            while let Some(launch) = self.waiting.pop_front_if(|launch| launch.frame == frame) {
                let word = |k: usize| unsafe { words(ring, launch.slot).add(k).read_volatile() };
                let (across, over) = (word(ACROSS), word(OVER) != 0);
                if lost || told(&launch, over) {
                    #[cfg(test)]
                    self.said.last_mut().expect("the frame").2.push((launch.program, across, over));
                    count += 1;
                    past += usize::from(over);
                    let how = if launch.whole { " whole" } else { "" };
                    let over = if over { " PAST" } else { "" };
                    let _ = write!(line, " {:016x}={across}{how}{over}", launch.program);
                }
            }
            if count > 0 && (lost || self.lines < LINES) {
                self.lines += 1;
                tracing::info!(
                    target: "coroq_gpu::host",
                    frame,
                    since_reset,
                    launches = count,
                    past,
                    "indirect numbers, as the card read them:{line}"
                );
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
