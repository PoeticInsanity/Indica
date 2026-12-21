// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;

use crate::host::vendor_profile::{self, Lever};

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let switch = Lever::RtFullTlas.switch();
        let on = vendor_profile::state_on(Lever::RtFullTlas, std::env::var(switch).ok().as_deref(), vendor_profile::card())
            == Some(true);
        tracing::info!(
            on,
            "host ray tracing: top-level updates {} ({switch}: 1 on, 0 off; AMD cards by default)",
            if on {
                "made full builds, the update scratch told to the title as large as a full build's, and the layer's \
                 own scratch where the title's range is shorter"
            } else {
                "made as updates where their structure allows it"
            }
        );
        on
    })
}

pub(super) static REBUILT: AtomicU64 = AtomicU64::new(0);

pub(super) static OWN_SCRATCH: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "diagnostics")]
pub(super) fn taken() -> [u64; 2] {
    use std::sync::atomic::Ordering::Relaxed;
    [REBUILT.swap(0, Relaxed), OWN_SCRATCH.swap(0, Relaxed)]
}

pub(super) fn applies(top: bool, on: bool) -> bool {
    top && on
}

pub(super) fn update_scratch(full_top: bool, full: u64, update: u64) -> u64 {
    if full_top { update.max(full) } else { update }
}

pub(super) fn own_scratch(full_top: bool, range: u64, need: u64) -> bool {
    full_top && range < need
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_top_is_told_the_larger_scratch_and_falls_back_only_when_short() {
        assert!(applies(true, true));
        assert!(!applies(false, true));
        assert!(!applies(true, false));
        assert_eq!(update_scratch(true, 1024, 512), 1024);
        assert_eq!(update_scratch(true, 1024, 2048), 2048);
        assert_eq!(update_scratch(false, 1024, 512), 512);
        assert!(own_scratch(true, 512, 1024));
        assert!(!own_scratch(false, 512, 1024));
        assert!(!own_scratch(true, 1024, 1024));
    }
}
