// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::super::*;
use super::{Command, Front, Mode, Stream};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Begun(u64);

#[derive(Clone, Copy)]
pub(super) struct Last {
    run: Begun,
    captured: u64,
}

impl Front {
    fn last_launch(&mut self) -> Option<&mut u32> {
        if self.mode != Mode::Capturing || self.native > 0 {
            return None;
        }
        match self.open.commands.last_mut() {
            Some(Command::Dispatch(groups, 1, 1)) => Some(groups),
            _ => None,
        }
    }
}

impl Stream {
    fn launches_begin(&self) -> Option<Begun> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut front = self.front();
        front.last_launch()?;
        let run = Begun(NEXT.fetch_add(1, Relaxed));
        front.launches = Some(Last { run, captured: front.captured });
        Some(run)
    }

    fn launch_joins(&self, run: Begun, more: u32) -> bool {
        let mut front = self.front();
        let captured = front.captured;
        if !front.launches.is_some_and(|last| last.run == run && last.captured == captured) {
            return false;
        }
        let Some(groups) = front.last_launch() else { return false };
        *groups += more;
        true
    }
}

impl Recording<ID3D12GraphicsCommandList> {
    pub(crate) fn launches_begin(&self) -> Option<Begun> {
        if self.has_counterpart() {
            return None;
        }
        self.stream()?.launches_begin()
    }

    pub(crate) fn launch_joins(&self, run: Begun, more: u32) -> bool {
        !self.left_out_is_over() && self.launch_goes_on(run, more)
    }

    pub(crate) fn launch_goes_on(&self, run: Begun, more: u32) -> bool {
        !self.has_pending()
            && !self.has_counterpart()
            && self.stream().is_some_and(|stream| stream.launch_joins(run, more))
    }
}
