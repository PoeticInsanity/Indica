// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_loader::hook_stop;

#[cold]
#[inline(never)]
pub(super) fn lost_return(site: &'static str) -> ! {
    hook_stop::lost_return(&format!("input hook {site}"))
}

#[cold]
#[inline(never)]
pub(super) fn unplaced(site: &'static str) -> ! {
    hook_stop::unplaced(&format!("input hook {site}"))
}
