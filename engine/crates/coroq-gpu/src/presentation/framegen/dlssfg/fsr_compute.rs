// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE_COMPUTE, D3D12_QUERY_HEAP_DESC, D3D12_QUERY_HEAP_TYPE_TIMESTAMP, D3D12_QUERY_TYPE_TIMESTAMP,
    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, ID3D12GraphicsCommandList, ID3D12QueryHeap,
    ID3D12Resource,
};

use super::{OwnList, PICTURE_REST, Pictures, Presenting};
use crate::diag::turns::Turns;
use crate::host::own_compute::{OwnCompute, Priority, own_compute};
use crate::host::{Host, transition};

const SWITCH: &str = "COROQ_FSR_FG_ASYNC";

fn asked_by(value: Option<&str>) -> Option<Priority> {
    match value.map(str::trim) {
        Some("1") => Some(Priority::High),
        Some("normal") => Some(Priority::Normal),
        _ => None,
    }
}

fn asked() -> Option<Priority> {
    static ASKED: OnceLock<Option<Priority>> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on = asked.is_some(),
            priority = ?asked,
            "FSR frame generation: the generated picture is made {} ({SWITCH}: off; 1 on a compute queue of the layer's own, \
             before the others; normal on one like the others)",
            if asked.is_some() { "on a compute queue, beside the title's next frame" } else { "on the graphics queue, ahead of the title's next frame" }
        );
        asked
    })
}

static ON_COMPUTE: AtomicBool = AtomicBool::new(false);

pub(crate) fn held_longer() -> usize {
    usize::from(ON_COMPUTE.load(Relaxed))
}

const TIMED: usize = 8;
const REPORT_EVERY: u32 = 600;

struct Clock {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    mapped: *const [u64; 2],
    ticks_per_ms: f64,
    pictures: u32,
    sum_ms: f64,
    longest_ms: f64,
}

impl Clock {
    fn new(host: &Host, queue: &OwnCompute) -> Option<Clock> {
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2 * TIMED as u32, NodeMask: 0 };
        let mut heap: Option<ID3D12QueryHeap> = None;
        unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.ok()?;
        let heap = heap?;
        crate::memory::host_pools::query_heap(&heap, desc.Count);
        let back = host.read_back_buffer(crate::memory::host_pools::Pool::FrameGen, (TIMED * size_of::<[u64; 2]>()) as u64)?;
        let mut mapped = std::ptr::null_mut();
        unsafe { back.Map(0, None, Some(&mut mapped)) }.ok()?;
        Some(Clock {
            heap,
            back,
            mapped: mapped.cast_const().cast(),
            ticks_per_ms: queue.ticks_per_ms()?,
            pictures: 0,
            sum_ms: 0.0,
            longest_ms: 0.0,
        })
    }

    fn start(&self, list: &ID3D12GraphicsCommandList, at: usize) {
        if at < TIMED {
            unsafe { list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * at as u32) };
        }
    }

    fn end(&self, list: &ID3D12GraphicsCommandList, at: usize) {
        if at < TIMED {
            let first = 2 * at as u32;
            unsafe {
                list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first + 1);
                list.ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first, 2, &self.back, (at * size_of::<[u64; 2]>()) as u64);
            }
        }
    }

    fn read(&mut self, at: usize) {
        if at >= TIMED {
            return;
        }
        let [start, end] = unsafe { self.mapped.add(at).read_volatile() };
        let ms = end.saturating_sub(start) as f64 / self.ticks_per_ms;
        self.sum_ms += ms;
        self.longest_ms = self.longest_ms.max(ms);
        self.pictures += 1;
        if self.pictures == REPORT_EVERY {
            tracing::info!(
                target: "coroq_gpu::host",
                pictures = self.pictures,
                mean_ms = format_args!("{:.2}", self.sum_ms / f64::from(self.pictures)),
                longest_ms = format_args!("{:.2}", self.longest_ms),
                "FSR frame generation: the card's time on the compute queue for each generated picture"
            );
            (self.pictures, self.sum_ms, self.longest_ms) = (0, 0.0, 0.0);
        }
    }
}

#[derive(Default)]
pub(super) struct Side {
    lists: Vec<OwnList>,
    clock: Option<Clock>,
    pub(super) written: u64,
}

impl Pictures {
    pub(super) fn bring_to_rest(&self, list: &ID3D12GraphicsCommandList) {
        if !self.uses.on_compute.load(Relaxed) {
            return;
        }
        let kept = transition(&self.kept, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, PICTURE_REST);
        let generated = self.generated.iter().map(|g| transition(g, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, PICTURE_REST));
        let barriers: Vec<_> = std::iter::once(kept).chain(generated).collect();
        unsafe { list.ResourceBarrier(&barriers) };
    }

    pub(super) fn left(&self, on_compute: bool) {
        self.uses.on_compute.store(on_compute, Relaxed);
    }
}

impl Presenting {
    pub(super) fn compute_queue(&self, host: &Host, fits: bool) -> Option<&'static OwnCompute> {
        static TURNS: Turns = Turns::of(SWITCH);
        let asked = if fits { asked() } else { None };
        let queue = asked.filter(|_| self.card.is_some() && TURNS.on()).and_then(|priority| own_compute(host, priority));
        ON_COMPUTE.store(queue.is_some(), Relaxed);
        queue
    }

    pub(super) fn graphics_waits(&self, pictures: &Pictures, turned_late: bool) -> windows::core::Result<()> {
        let Some(card) = &self.card else { return Ok(()) };
        card.before_drawing(pictures, turned_late || !self.warps.is_empty())?;
        match self.side.written {
            0 => Ok(()),
            written => card.queue.graphics_after(&self.fence, written),
        }
    }

    pub(super) fn run_on_compute(
        &mut self,
        host: &Host,
        queue: &OwnCompute,
        record: impl FnOnce(&ID3D12GraphicsCommandList) -> Result<(), String>,
    ) -> Result<(), String> {
        let finished = unsafe { self.fence.GetCompletedValue() };
        let side = &mut self.side;
        if side.clock.is_none() && side.lists.is_empty() {
            side.clock = Clock::new(host, queue);
        }
        let at = match side.lists.iter().position(|l| l.sent <= finished) {
            Some(at) => at,
            None => {
                side.lists.push(OwnList::new(host, D3D12_COMMAND_LIST_TYPE_COMPUTE).map_err(|e| format!("no compute list ({e})"))?);
                side.lists.len() - 1
            }
        };
        let own = &mut side.lists[at];
        if own.sent != 0
            && let Some(clock) = &mut side.clock
        {
            clock.read(at);
        }
        let (after, then) = (self.sent, self.sent + 1);
        let mut recorded = Ok(());
        let ran = unsafe {
            (|| -> windows::core::Result<()> {
                own.allocator.Reset()?;
                own.list.Reset(&own.allocator, None)?;
                if let Some(clock) = &side.clock {
                    clock.start(&own.list, at);
                }
                recorded = record(&own.list);
                if let Some(clock) = &side.clock {
                    clock.end(&own.list, at);
                }
                own.list.Close()?;
                queue.run(&own.list, &self.fence, after, then)
            })()
        };
        ran.map_err(|e| format!("its list did not run on the compute queue ({e})"))?;
        (self.sent, own.sent, side.written) = (then, then, then);
        recorded
    }
}

#[cfg(test)]
mod played;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compute_queue_is_taken_only_when_asked_for() {
        assert_eq!(asked_by(None), None);
        assert_eq!(asked_by(Some("0")), None);
        assert_eq!(asked_by(Some("")), None);
        assert_eq!(asked_by(Some(" 1 ")), Some(Priority::High));
        assert_eq!(asked_by(Some("normal")), Some(Priority::Normal));
    }
}
