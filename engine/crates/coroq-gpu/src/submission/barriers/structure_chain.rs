// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_BARRIER_ACCESS_RAYTRACING_ACCELERATION_STRUCTURE_READ, D3D12_BARRIER_ACCESS_RAYTRACING_ACCELERATION_STRUCTURE_WRITE,
    D3D12_BARRIER_SYNC_BUILD_RAYTRACING_ACCELERATION_STRUCTURE, D3D12_BARRIER_SYNC_COPY_RAYTRACING_ACCELERATION_STRUCTURE,
};

use super::{
    ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_ALL,
    SYNC_COMPUTE_SHADING,
};
use crate::host::vendor_profile::{self, Lever};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let lever = Lever::RtParallelBlas;
        vendor_profile::state(lever, std::env::var(lever.switch()).ok().as_deref(), vendor_profile::vendor()) == Some(true)
    })
}

const SYNC_BUILD_STRUCTURE: u32 = D3D12_BARRIER_SYNC_BUILD_RAYTRACING_ACCELERATION_STRUCTURE.0 as u32;
const SYNC_COPY_STRUCTURE: u32 = D3D12_BARRIER_SYNC_COPY_RAYTRACING_ACCELERATION_STRUCTURE.0 as u32;
const ACCESS_STRUCTURE_READ: u32 = D3D12_BARRIER_ACCESS_RAYTRACING_ACCELERATION_STRUCTURE_READ.0 as u32;
const ACCESS_STRUCTURE_WRITE: u32 = D3D12_BARRIER_ACCESS_RAYTRACING_ACCELERATION_STRUCTURE_WRITE.0 as u32;

pub(crate) const AFTER: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_BUILD_STRUCTURE | SYNC_COPY_STRUCTURE | SYNC_COMPUTE_SHADING, SYNC_ALL],
    access: [
        ACCESS_STRUCTURE_WRITE | ACCESS_UNORDERED_ACCESS,
        ACCESS_STRUCTURE_READ
            | ACCESS_STRUCTURE_WRITE
            | ACCESS_UNORDERED_ACCESS
            | ACCESS_SHADER_RESOURCE
            | ACCESS_COPY_SOURCE
            | ACCESS_COPY_DEST,
    ],
};

fn span(at: u64, bytes: u64) -> (u64, u64) {
    (at, at.saturating_add(bytes.max(1)))
}

#[derive(Default)]
pub(crate) struct Access {
    writes: Vec<(u64, u64)>,
    reads: Vec<(u64, u64)>,
    guest: Vec<(u64, u64)>,
}

impl Access {
    pub(crate) fn write(&mut self, at: u64, bytes: u64) {
        if at != 0 {
            self.writes.push(span(at, bytes));
        }
    }

    pub(crate) fn read(&mut self, at: u64, bytes: u64) {
        if at != 0 {
            self.reads.push(span(at, bytes));
        }
    }

    pub(crate) fn guest_write(&mut self, at: u64, bytes: u64) {
        if at != 0 {
            self.guest.push(span(at, bytes));
        }
    }
}

#[derive(Default)]
struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    fn meets(&self, incoming: &[(u64, u64)]) -> bool {
        let (Some(&(first, _)), Some(&(_, last))) = (self.0.first(), self.0.last()) else {
            return false;
        };
        incoming.iter().any(|&(start, end)| {
            if end <= start || end <= first || start >= last {
                return false;
            }
            let at = self.0.partition_point(|&(s, _)| s < end);
            at > 0 && self.0[at - 1].1 > start
        })
    }

    fn add(&mut self, incoming: &[(u64, u64)]) {
        if incoming.is_empty() {
            return;
        }
        self.0.extend(incoming.iter().copied().filter(|&(start, end)| start < end));
        if self.0.len() <= 1 {
            return;
        }
        self.0.sort_unstable_by_key(|&(start, _)| start);
        let mut kept = 0;
        for read in 1..self.0.len() {
            let (start, end) = self.0[read];
            if start <= self.0[kept].1 {
                self.0[kept].1 = self.0[kept].1.max(end);
            } else {
                kept += 1;
                self.0[kept] = (start, end);
            }
        }
        self.0.truncate(kept + 1);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Join {
    Joined,
    Alone,
    Level,
    Meets,
}

pub(crate) struct Chain {
    top: bool,
    writes: Ranges,
    reads: Ranges,
    guest: Ranges,
}

impl Chain {
    pub(crate) fn new(top: bool, access: &Access) -> Self {
        let mut chain = Self { top, writes: Ranges::default(), reads: Ranges::default(), guest: Ranges::default() };
        chain.add(access);
        chain
    }

    pub(crate) fn top(&self) -> bool {
        self.top
    }

    pub(crate) fn join(&mut self, top: bool, access: &Access) -> Join {
        if top != self.top {
            return Join::Level;
        }
        if self.writes.meets(&access.writes)
            || self.reads.meets(&access.writes)
            || self.writes.meets(&access.reads)
            || self.guest.meets(&access.guest)
        {
            return Join::Meets;
        }
        self.add(access);
        Join::Joined
    }

    pub(crate) fn add(&mut self, access: &Access) {
        self.writes.add(&access.writes);
        self.reads.add(&access.reads);
        self.guest.add(&access.guest);
    }
}

pub(crate) mod tally {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use super::Join;

    const JOINED: usize = 0;
    const ALONE: usize = 1;
    const LEVEL: usize = 2;
    const MEETS: usize = 3;
    const BEGUN: usize = 4;
    const RECORDED_IN_PLACE: usize = 5;
    const LEN: usize = 6;
    const LINE_EVERY: u64 = 5;

    static TOTALS: [AtomicU64; LEN] = [const { AtomicU64::new(0) }; LEN];

    pub(crate) fn joined(join: Join) {
        let at = match join {
            Join::Joined => JOINED,
            Join::Alone => ALONE,
            Join::Level => LEVEL,
            Join::Meets => MEETS,
        };
        TOTALS[at].fetch_add(1, Relaxed);
    }

    pub(crate) fn begun() {
        TOTALS[BEGUN].fetch_add(1, Relaxed);
    }

    pub(crate) fn recorded_in_place() {
        TOTALS[RECORDED_IN_PLACE].fetch_add(1, Relaxed);
    }

    pub(crate) fn second(frames: f64) {
        static CALLS: AtomicU64 = AtomicU64::new(0);
        static FRAMES: AtomicU64 = AtomicU64::new(0);
        if !super::on() {
            return;
        }
        FRAMES.fetch_add(frames as u64, Relaxed);
        if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
            return;
        }
        let frames = FRAMES.swap(0, Relaxed).max(1) as f64;
        let t = TOTALS.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
        tracing::info!(
            target: "coroq_gpu::host",
            "ray tracing structure calls a frame: {:.1} ran with no barrier before them, after the calls of their \
             chain; {:.1} had no chain to join, {:.1} met a chain of the other level, {:.1} met memory of the chain; \
             {:.1} chains begun, {:.1} closing barriers recorded at once behind other pending barriers \
             (COROQ_RT_PARALLEL_BLAS)",
            t[JOINED],
            t[ALONE],
            t[LEVEL],
            t[MEETS],
            t[BEGUN],
            t[RECORDED_IN_PLACE],
        );
    }
}
