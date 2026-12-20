// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{Placement, lock_records};

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_KEPT_PLACE").ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: {} (COROQ_RT_KEPT_PLACE)",
            if on {
                "a structure made again at its name and size in the title's structure memory keeps its buffer and \
                 span, without the arena's lock or a new span"
            } else {
                "every placement looks the title's range up and maps its span again"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

static KEPT: AtomicU64 = AtomicU64::new(0);

pub(super) fn kept(dest: u64, need: u64) -> Option<Placement> {
    if !on() {
        return None;
    }
    let m = lock_records();
    let s = m.as_ref()?.get(&dest)?;
    if !standing_fits(s.lease.is_none(), s.gpu, s.size, dest, need) {
        return None;
    }
    let place = Placement::Block(s.resource.clone(), need, s.span.clone());
    drop(m);
    KEPT.fetch_add(1, Ordering::Relaxed);
    Some(place)
}

fn standing_fits(in_block: bool, gpu: u64, size: u64, dest: u64, need: u64) -> bool {
    in_block && gpu == dest && size == need && need != 0
}

#[cfg(feature = "diagnostics")]
pub(super) fn taken() -> u64 {
    KEPT.swap(0, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_block_structure_of_the_same_name_and_size_keeps_its_place() {
        assert!(standing_fits(true, 0x1000, 4096, 0x1000, 4096));
        assert!(!standing_fits(false, 0x1000, 4096, 0x1000, 4096));
        assert!(!standing_fits(true, 0x2000, 4096, 0x1000, 4096));
        assert!(!standing_fits(true, 0x1000, 8192, 0x1000, 4096));
        assert!(!standing_fits(true, 0x1000, 0, 0x1000, 0));
        assert!(wanted(None) && wanted(Some("1")) && !wanted(Some(" off ")));
    }
}
