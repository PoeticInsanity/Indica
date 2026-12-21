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
    pending: Option<(u64, u64)>,
    minute: Minute,
}

struct Minute {
    since: std::time::Instant,
    samples: u32,
    eval_us: f64,
    pass_us: f64,
    longest_us: f64,
}

impl Minute {
    fn new() -> Self {
        Self { since: std::time::Instant::now(), samples: 0, eval_us: 0.0, pass_us: 0.0, longest_us: 0.0 }
    }

    fn add(&mut self, eval_us: f64, pass_us: f64) -> Option<(u32, f64, f64, f64)> {
        self.samples += 1;
        self.eval_us += eval_us;
        self.pass_us += pass_us;
        self.longest_us = self.longest_us.max(pass_us);
        if self.since.elapsed() < std::time::Duration::from_secs(60) {
            return None;
        }
        let n = f64::from(self.samples);
        let said = (self.samples, self.eval_us / n, self.pass_us / n, self.longest_us);
        *self = Self::new();
        Some(said)
    }
}

fn timing_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("COROQ_NR_TIMING").is_ok_and(|v| v.trim() == "0"))
}

impl Timer {
    pub(super) fn new(host: &Host) -> Option<Self> {
        if !timing_on() || !tracing::enabled!(tracing::Level::DEBUG) {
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

    pub(super) fn submitted(&mut self, fence: u64, serial: u64) {
        self.pending = Some((fence, serial));
    }

    pub(super) fn reap(&mut self, finished: u64) {
        let Some((fence, serial)) = self.pending else {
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
            if let Some((samples, eval, pass, longest)) = self.minute.add(eval_us, pass_us) {
                tracing::debug!(
                    samples,
                    "DLSS 5 neural rendering: GPU time over the last minute, one evaluation in 300 timed: the evaluation \
                     {:.2} ms on average, the whole pass {:.2} ms (the longest {:.2} ms) (COROQ_NR_TIMING=0: not timed)",
                    eval / 1e3,
                    pass / 1e3,
                    longest / 1e3
                );
            }
        }
    }
}
