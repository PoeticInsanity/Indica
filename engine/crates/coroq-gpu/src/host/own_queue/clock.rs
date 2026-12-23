// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_QUERY_HEAP_DESC, D3D12_QUERY_HEAP_TYPE_TIMESTAMP, D3D12_QUERY_TYPE_TIMESTAMP, ID3D12GraphicsCommandList, ID3D12QueryHeap,
    ID3D12Resource,
};

use super::OwnQueue;
use crate::diag::frame_chain;
use crate::host::Host;
use crate::host::frame_time::{CALIBRATION_EVERY, Calibration, Origin};
use crate::memory::host_pools::{Pool, query_heap};

const TIMED: usize = 8;
const REPORT_EVERY: u32 = 600;

pub(crate) struct Clock {
    of: &'static str,
    on: &'static str,
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    mapped: *const [u64; 2],
    ticks_per_ms: f64,
    pictures: u32,
    sum_ms: f64,
    longest_ms: f64,
    chained: Option<Chained>,
}

struct Chained {
    origin: Origin,
    sent: [i64; TIMED],
    calibration: Option<Calibration>,
    calibrated: Instant,
}

impl Chained {
    fn new(queue: &OwnQueue, origin: Origin) -> Chained {
        Chained { origin, sent: [0; TIMED], calibration: queue.calibration(), calibrated: Instant::now() }
    }

    fn tells(&self, queue: &OwnQueue, at: usize, ticks: [u64; 2]) {
        if let Some(calibration) = self.calibration {
            let [from, to] = ticks.map(|ticks| calibration.counter_at(ticks));
            frame_chain::card(queue.place(), self.origin, self.sent[at], from, to);
        }
    }
}

impl Clock {
    pub(super) fn new(host: &Host, queue: &OwnQueue, (of, origin): (&'static str, Origin)) -> Option<Clock> {
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2 * TIMED as u32, NodeMask: 0 };
        let mut heap: Option<ID3D12QueryHeap> = None;
        unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.ok()?;
        let heap = heap?;
        query_heap(&heap, desc.Count);
        let back = host.read_back_buffer(Pool::FrameGen, (TIMED * size_of::<[u64; 2]>()) as u64)?;
        let mut mapped = std::ptr::null_mut();
        unsafe { back.Map(0, None, Some(&mut mapped)) }.ok()?;
        Some(Clock {
            of,
            on: queue.word(),
            heap,
            back,
            mapped: mapped.cast_const().cast(),
            ticks_per_ms: queue.ticks_per_ms()?,
            pictures: 0,
            sum_ms: 0.0,
            longest_ms: 0.0,
            chained: frame_chain::on().then(|| Chained::new(queue, origin)),
        })
    }

    pub(super) fn start(&self, list: &ID3D12GraphicsCommandList, at: usize) {
        if at < TIMED {
            unsafe { list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * at as u32) };
        }
    }

    pub(super) fn end(&self, list: &ID3D12GraphicsCommandList, at: usize) {
        if at < TIMED {
            let first = 2 * at as u32;
            unsafe {
                list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first + 1);
                list.ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first, 2, &self.back, (at * size_of::<[u64; 2]>()) as u64);
            }
        }
    }

    pub(super) fn sent(&mut self, queue: &OwnQueue, at: usize) {
        if let Some(chained) = self.chained.as_mut().filter(|_| at < TIMED) {
            if chained.calibrated.elapsed() >= CALIBRATION_EVERY {
                (chained.calibration, chained.calibrated) = (queue.calibration(), Instant::now());
            }
            chained.sent[at] = frame_chain::mark();
        }
    }

    pub(super) fn read(&mut self, queue: &OwnQueue, at: usize) -> Option<f64> {
        if at >= TIMED {
            return None;
        }
        let [start, end] = unsafe { self.mapped.add(at).read_volatile() };
        if let Some(chained) = &self.chained {
            chained.tells(queue, at, [start, end]);
        }
        let ms = end.saturating_sub(start) as f64 / self.ticks_per_ms;
        self.sum_ms += ms;
        self.longest_ms = self.longest_ms.max(ms);
        self.pictures += 1;
        if self.pictures == REPORT_EVERY {
            tracing::info!(
                target: "coroq_gpu::host",
                pictures = self.pictures,
                mean_ms = format_args!("{:.2}", self.mean_ms().unwrap_or_default()),
                longest_ms = format_args!("{:.2}", self.longest_ms),
                "{}: the card's time on the layer's own {} queue for each picture",
                self.of,
                self.on
            );
            self.starts_over();
        }
        Some(ms)
    }

    pub(crate) fn mean_ms(&self) -> Option<f64> {
        (self.pictures > 0).then(|| self.sum_ms / f64::from(self.pictures))
    }

    pub(crate) fn starts_over(&mut self) {
        (self.pictures, self.sum_ms, self.longest_ms) = (0, 0.0, 0.0);
    }
}
