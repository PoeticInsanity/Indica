// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{
    D3D12_QUERY_HEAP_DESC, D3D12_QUERY_HEAP_TYPE_TIMESTAMP, D3D12_QUERY_TYPE_TIMESTAMP, D3D12_RANGE,
    ID3D12GraphicsCommandList, ID3D12QueryHeap, ID3D12Resource,
};

use crate::host::Host;

pub(super) struct Timer {
    heap: ID3D12QueryHeap,
    readback: ID3D12Resource,
    hz: u64,
    pending: Option<(u64, u64, bool)>,
    minute: Minute,
}

struct Minute {
    since: std::time::Instant,
    samples: u32,
    eval_us: f64,
    pass_us: f64,
    longest_us: f64,
    own: [(u32, f64); 2],
}

impl Minute {
    fn new() -> Self {
        Self { since: std::time::Instant::now(), samples: 0, eval_us: 0.0, pass_us: 0.0, longest_us: 0.0, own: [(0, 0.0); 2] }
    }

    fn add(&mut self, eval_us: f64, pass_us: f64, lights: bool) {
        self.samples += 1;
        self.eval_us += eval_us;
        self.pass_us += pass_us;
        self.longest_us = self.longest_us.max(pass_us);
        let (timed, us) = &mut self.own[usize::from(lights)];
        *timed += 1;
        *us += pass_us - eval_us;
    }

    fn said(&mut self) -> Option<Minute> {
        (self.since.elapsed() >= std::time::Duration::from_secs(60)).then(|| std::mem::replace(self, Self::new()))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Timing {
    Off,
    Quiet,
    Often,
}

fn timing() -> Timing {
    static ASKED: std::sync::OnceLock<Timing> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| match std::env::var("COROQ_NR_TIMING").unwrap_or_default().trim() {
        "0" => Timing::Off,
        "1" => Timing::Often,
        _ if tracing::enabled!(tracing::Level::DEBUG) => Timing::Quiet,
        _ => Timing::Off,
    })
}

pub(super) fn one_in() -> u64 {
    if timing() == Timing::Often { 7 } else { 300 }
}

impl Timer {
    pub(super) fn new(host: &Host) -> Option<Self> {
        if timing() == Timing::Off {
            return None;
        }
        let hz = host
            .queue_clock(crate::submission::queue::host_queues::GRAPHICS)
            .map(|(_, hz)| hz)
            .filter(|&hz| hz > 0)?;
        let desc = D3D12_QUERY_HEAP_DESC {
            Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
            Count: 4,
            NodeMask: 0,
        };
        let mut heap = None;
        unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.ok()?;
        crate::memory::host_pools::query_heap(heap.as_ref()?, desc.Count);
        Some(Self {
            heap: heap?,
            readback: host.read_back_buffer(crate::memory::host_pools::Pool::FrameGen, 32)?,
            hz,
            pending: None,
            minute: Minute::new(),
        })
    }

    pub(super) fn idle(&self) -> bool {
        self.pending.is_none()
    }

    pub(super) fn mark(&self, list: &ID3D12GraphicsCommandList, index: u32) {
        unsafe {
            list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, index);
            if index == 3 {
                list.ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 4, &self.readback, 0);
            }
        }
    }

    pub(super) fn submitted(&mut self, fence: u64, serial: u64, lights: bool) {
        self.pending = Some((fence, serial, lights));
    }

    pub(super) fn reap(&mut self, finished: u64) {
        let Some((fence, serial, lights)) = self.pending else {
            return;
        };
        if finished < fence || finished == u64::MAX {
            return;
        }
        self.pending = None;
        let range = D3D12_RANGE { Begin: 0, End: 32 };
        let mut data = std::ptr::null_mut();
        let ticks = unsafe {
            if self.readback.Map(0, Some(&range), Some(&mut data)).is_err() || data.is_null() {
                return;
            }
            let ticks = data.cast::<[u64; 4]>().read_unaligned();
            self.readback.Unmap(0, Some(&D3D12_RANGE::default()));
            ticks
        };
        if ticks.is_sorted() {
            let us = |ticks: u64| ticks as f64 * 1_000_000.0 / self.hz as f64;
            let (eval_us, pass_us) = (us(ticks[2] - ticks[1]), us(ticks[3] - ticks[0]));
            tracing::debug!(serial, gpu_eval_us = eval_us, gpu_pass_us = pass_us, "DLSS 5 neural rendering: GPU timing");
            self.minute.add(eval_us, pass_us, lights);
            if let Some(minute) = self.minute.said() {
                let n = f64::from(minute.samples);
                let [without, with] = minute.own.map(|(timed, us)| (timed, us / f64::from(timed.max(1)) / 1e3));
                let said = format!(
                    "DLSS 5 neural rendering: GPU time over the last minute, one evaluation in {} timed, {}: the evaluation \
                     {:.2} ms on average, the whole pass {:.2} ms (the longest {:.2} ms); the layer's own two passes {:.3} ms \
                     with the lights given back ({} timed), {:.3} ms without ({} timed) (COROQ_NR_TIMING=0: not timed)",
                    one_in(),
                    minute.samples,
                    minute.eval_us / n / 1e3,
                    minute.pass_us / n / 1e3,
                    minute.longest_us / 1e3,
                    with.1,
                    with.0,
                    without.1,
                    without.0
                );
                if timing() == Timing::Often {
                    tracing::info!("{said}");
                } else {
                    tracing::debug!("{said}");
                }
            }
        }
    }
}
