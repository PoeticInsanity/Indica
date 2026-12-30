// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, ID3D12GraphicsCommandList,
};

use super::{PICTURE_REST, Pictures, Presenting};
use crate::diag::turns::Turns;
use crate::host::frame_time::Origin;
use crate::host::own_queue::{Lane, OwnQueue, Priority, own_compute};
use crate::host::{Host, transition};
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_FSR_FG_ASYNC";

fn asked_by(value: Option<&str>) -> Option<Priority> {
    match value.map(str::trim) {
        Some("1") => Some(Priority::Normal),
        Some("high") => Some(Priority::High),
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
             like the others; high on one that goes before them; always on the graphics queue where images in the middle may be \
             generated from, their lists write what it reads)",
            if asked.is_some() { "on a compute queue, beside the title's next frame" } else { "on the graphics queue, ahead of the title's next frame" }
        );
        asked
    })
}

static ON_COMPUTE: AtomicBool = AtomicBool::new(false);

pub(crate) fn held_longer() -> usize {
    usize::from(ON_COMPUTE.load(Relaxed))
}

pub(super) struct Side {
    lane: Lane,
    pub(super) written: u64,
}

impl Default for Side {
    fn default() -> Side {
        Side { lane: Lane::new("FSR frame generation", Origin::Generation), written: 0 }
    }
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
    pub(super) fn compute_queue(&self, host: &Host, fits: bool) -> Option<&'static OwnQueue> {
        static TURNS: Turns = Turns::of(SWITCH);
        let asked = if fits { asked() } else { None };
        let with_the_middle = middle_image::generated_asked().takes_every_maker() && crate::host::middle::shown();
        let taken = asked.filter(|_| self.card.is_some() && !with_the_middle && TURNS.on());
        let queue = taken.and_then(|priority| own_compute(host, priority));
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
        queue: &OwnQueue,
        record: impl FnOnce(&ID3D12GraphicsCommandList) -> Result<(), String>,
    ) -> Result<(), String> {
        let (after, then) = (self.sent, self.sent + 1);
        let mut recorded = Ok(());
        self.side
            .lane
            .run(host, queue, &[(&self.fence, after)], (&self.fence, then), |list| recorded = record(list))
            .map_err(|e| format!("its list did not run on the compute queue ({e})"))?;
        (self.sent, self.side.written) = (then, then);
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
        assert_eq!(asked_by(Some(" 1 ")), Some(Priority::Normal));
        assert_eq!(asked_by(Some("high")), Some(Priority::High));
    }
}
