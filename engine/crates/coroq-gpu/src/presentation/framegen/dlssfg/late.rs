// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList;

use super::{InputCopies, Over, Pictures, Presenting, copy_in};
use crate::host::Host;
use crate::host::own_queue::{Mark, OwnQueue, own_graphics};
use crate::presentation::upscale::nr;
use crate::submission::queue::host_queues::GRAPHICS;

static REFUSED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
pub(super) struct Late<'a> {
    queue: &'static OwnQueue,
    answer: &'a Mark,
}

pub(super) fn refused(why: &str) {
    if !REFUSED.swap(true, Relaxed) {
        tracing::warn!(
            "DLSS frame generation: no longer behind DLSS 5's answer on a graphics queue of the layer's own: {why}; the title's \
             graphics queue waits for that answer for the rest of the run"
        );
    }
}

#[cfg(test)]
pub(super) fn is_refused() -> bool {
    REFUSED.load(Relaxed)
}

impl Presenting {
    pub(super) fn late_queue<'a>(&self, host: &Host, answer: &'a Mark, fits: bool) -> Option<Late<'a>> {
        let serves = fits && self.card.is_some() && !REFUSED.load(Relaxed);
        let queue = serves.then_some(host).and_then(own_graphics);
        if queue.is_none() {
            host.queue_after(GRAPHICS, &answer.0, answer.1);
        }
        queue.map(|queue| Late { queue, answer })
    }

    pub(super) fn run_late(
        &mut self,
        host: &Host,
        Late { queue, answer }: Late,
        (pictures, over, guides): (&Pictures, &[Over], &InputCopies),
        record: impl FnOnce(&ID3D12GraphicsCommandList),
    ) -> bool {
        if !over.is_empty() && self.run_over_picture(host, |list| copy_in(list, None, pictures, over)).is_none() {
            return false;
        }
        let Some(card) = &self.card else { return false };
        let (before, then) = (self.sent, self.sent + 1);
        let shown = card.read_until(pictures, !self.warps.is_empty());
        let after = [(&answer.0, answer.1), (&self.fence, before), (&card.queue.fence, shown)];
        if let Err(error) = self.late.run(host, queue, &after, (&self.fence, then), record) {
            tracing::warn!(%error, "DLSS frame generation: a list did not run on a graphics queue of the layer's own");
            return false;
        }
        (self.sent, self.side.written) = (then, then);
        guides.read_beside(&self.fence, then);
        nr::answer_read_by((self.fence.clone(), then));
        true
    }
}
