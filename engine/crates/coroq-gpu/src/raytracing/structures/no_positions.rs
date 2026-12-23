// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

fn skipping() -> bool {
    static SKIPPING: OnceLock<bool> = OnceLock::new();
    *SKIPPING.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_NO_POSITIONS").ok().as_deref());
        let read = crate::pipeline::shader_replace::reads_positions();
        let skipping = skips(on, read);
        tracing::info!(
            on,
            read,
            "host ray tracing: the bottom levels' triangle positions {} (COROQ_RT_NO_POSITIONS)",
            if skipping {
                "are not copied: no replacement in use reads the pool"
            } else if read {
                "are copied into the pool: replacements in use read them"
            } else {
                "are copied into the pool"
            }
        );
        skipping
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn skips(on: bool, read: bool) -> bool {
    on && !read
}

static ASKED: AtomicBool = AtomicBool::new(false);

pub(super) fn copied_triangles(triangles: u64) -> u64 {
    if skipping() && !ASKED.load(Ordering::Relaxed) && !crate::tape::telling() { 0 } else { triangles }
}

pub(super) fn pool_asked() {
    if !skipping() || ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    tracing::warn!(
        "host ray tracing: a shader reads the triangle positions' pool while no replacement in use was known to \
         (COROQ_RT_NO_POSITIONS): bottom levels copy their positions again from their next build"
    );
}

#[cfg(test)]
mod tests {
    use super::{skips, wanted};

    #[test]
    fn on_unless_switched_off() {
        assert!(wanted(None));
        assert!(wanted(Some("1")));
        assert!(wanted(Some("")));
        for off in ["0", " off ", "FALSE", "no"] {
            assert!(!wanted(Some(off)), "{off:?}");
        }
    }

    #[test]
    fn skipped_only_when_on_and_unread() {
        assert!(skips(true, false));
        assert!(!skips(true, true));
        assert!(!skips(false, false));
        assert!(!skips(false, true));
    }
}
