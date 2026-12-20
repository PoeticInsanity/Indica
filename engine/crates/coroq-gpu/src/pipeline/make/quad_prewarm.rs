// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::Pending;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::pipeline) enum Mode {
    Recorded,
    Drawn,
    All,
}

pub(in crate::pipeline) fn mode_of(value: Option<&str>) -> Mode {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0") | Some("recorded") | Some("off") => Mode::Recorded,
        Some("1") | Some("all") => Mode::All,
        _ => Mode::Drawn,
    }
}

pub(in crate::pipeline) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = mode_of(std::env::var("COROQ_QUAD_PREWARM").ok().as_deref());
        tracing::info!(
            ?mode,
            "pipelines: quad mask variants (the title's dithered fade-in) made ahead: those earlier runs drew, and \
             by default also those of the pipelines this PC drew and of the title's in-play creations that can take \
             the mask on render targets a variant was drawn on, so that a fade-in does not wait for its compile \
             (COROQ_QUAD_PREWARM: 0 the drawn variants only, 1 every pipeline that can take the mask)"
        );
        mode
    })
}

static TARGETS: OnceLock<HashSet<String>> = OnceLock::new();

pub(super) fn set_targets(targets: &HashSet<String>) {
    let _ = TARGETS.set(targets.clone());
}

pub(in crate::pipeline) fn wanted(mode: Mode, recorded: bool, drawn: bool, takes: bool, in_targets: bool) -> bool {
    recorded
        || (takes
            && match mode {
                Mode::Recorded => false,
                Mode::Drawn => drawn && in_targets,
                Mode::All => true,
            })
}

fn takes_and_targets(p: &Pending) -> Option<(bool, bool)> {
    let g = p.graphics.as_deref()?;
    let in_targets = TARGETS.get().is_some_and(|t| t.contains(&g.target_set()));
    Some((g.takes_quad_mask(), in_targets))
}

static DRAWN: AtomicU64 = AtomicU64::new(0);
static CREATED: AtomicU64 = AtomicU64::new(0);

pub(super) fn for_drawn(p: &Pending) -> bool {
    if p.base.is_some() || p.computes() || mode() == Mode::Recorded {
        return false;
    }
    let Some((takes, in_targets)) = takes_and_targets(p) else {
        return false;
    };
    let on = wanted(mode(), false, super::drawn_here(&p.key), takes, in_targets);
    if on {
        DRAWN.fetch_add(1, Relaxed);
    }
    on
}

pub(super) fn for_created(p: &Pending) -> bool {
    if p.base.is_some() || p.computes() || mode() == Mode::Recorded {
        return false;
    }
    let Some((takes, in_targets)) = takes_and_targets(p) else {
        return false;
    };
    let on = wanted(mode(), false, true, takes, in_targets);
    if on {
        CREATED.fetch_add(1, Relaxed);
    }
    on
}

pub(in crate::pipeline) fn counts() -> [u64; 2] {
    [DRAWN.load(Relaxed), CREATED.load(Relaxed)]
}

#[cfg(test)]
mod tests {
    use super::{Mode, mode_of, wanted};

    #[test]
    fn the_default_prewarms_drawn_bases_on_known_targets_without_guessing() {
        assert_eq!(mode_of(None), Mode::Drawn);
        assert_eq!(mode_of(Some(" 0 ")), Mode::Recorded);
        assert_eq!(mode_of(Some("ALL")), Mode::All);
        assert!(wanted(Mode::Recorded, true, false, false, false));
        assert!(!wanted(Mode::Recorded, false, true, true, true));
        assert!(wanted(Mode::Drawn, false, true, true, true));
        assert!(!wanted(Mode::Drawn, false, false, true, true));
        assert!(!wanted(Mode::Drawn, false, true, false, true));
        assert!(!wanted(Mode::Drawn, false, true, true, false));
        assert!(wanted(Mode::All, false, false, true, false));
        assert!(!wanted(Mode::All, false, false, false, false));
    }
}
