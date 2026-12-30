// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use super::one_at_a_time::Works;
use crate::host::present_queue::waits_for_what_is_read;
use crate::host::{self, PresentQueue, issue, swap_chain_queue};

const AT_MOST: Duration = Duration::from_secs(2);

static GRAPHICS: Mutex<Option<Works>> = Mutex::new(None);

pub(super) fn the_queue_that_shows() -> bool {
    swap_chain_queue().map_or_else(|| !waits_for_what_is_read() || the_graphics_queue(), PresentQueue::idle)
}

fn the_graphics_queue() -> bool {
    let Some(host) = host::made() else { return true };
    issue::drain(issue::Why::Own);
    let mut works = GRAPHICS.lock().unwrap_or_else(PoisonError::into_inner);
    if works.is_none() {
        *works = Works::of(&host.device, &[host.graphics().0]).ok();
    }
    works.as_mut().is_none_or(|works| works.mark().is_err() || works.finish_within(AT_MOST))
}
