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
    Listed(u32),
    All,
}

const BY_DEFAULT: Mode = Mode::Listed(1);

pub(in crate::pipeline) fn mode_of(value: Option<&str>) -> Mode {
    let value = value.map(|v| v.trim().to_ascii_lowercase());
    if let Some(games) = value.as_deref().and_then(|v| v.strip_prefix("listed:")) {
        return games.trim().parse().map_or(BY_DEFAULT, |games: u32| Mode::Listed(games.max(1)));
    }
    match value.as_deref() {
        Some("0") | Some("recorded") | Some("off") => Mode::Recorded,
        Some("1") | Some("all") => Mode::All,
        Some("listed") => Mode::Listed(1),
        Some("drawn") => Mode::Drawn,
        _ => BY_DEFAULT,
    }
}

pub(in crate::pipeline) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = mode_of(std::env::var("COROQ_QUAD_PREWARM").ok().as_deref());
        tracing::info!(
            ?mode,
            "pipelines: quad mask variants (the title's dithered fade-in) made ahead, so that a fade-in does not wait \
             for its compile: those earlier runs drew, and by default also, on render targets a variant was drawn on, \
             those of the pipelines this PC drew, of the title's in-play creations and, by the preparation alone, of \
             the pipelines the shipped list knows as drawn (COROQ_QUAD_PREWARM: 0 the drawn variants only; drawn \
             without those of the shipped list; listed with them all; listed:<n> with those met in at least n of the \
             games it was made from; 1 every pipeline that can take the mask)"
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
                Mode::Drawn | Mode::Listed(_) => drawn && in_targets,
                Mode::All => true,
            })
}

pub(in crate::pipeline) fn prepared(
    mode: Mode,
    in_targets: bool,
    drawn_here: impl FnOnce() -> bool,
    listed_as_drawn: impl FnOnce() -> bool,
) -> bool {
    match mode {
        Mode::Recorded => false,
        Mode::Drawn => in_targets && drawn_here(),
        Mode::Listed(_) => in_targets && (listed_as_drawn() || drawn_here()),
        Mode::All => true,
    }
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
    use super::{BY_DEFAULT, Mode, mode_of, prepared, wanted};

    #[test]
    fn the_default_prewarms_drawn_bases_on_known_targets_without_guessing() {
        assert_eq!(mode_of(None), Mode::Listed(1));
        assert_eq!(mode_of(Some("drawn")), Mode::Drawn);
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

    #[test]
    fn the_listed_mode_can_ask_for_a_number_of_games() {
        for (value, mode) in [
            ("listed", Mode::Listed(1)),
            (" Listed:20 ", Mode::Listed(20)),
            ("listed: 5", Mode::Listed(5)),
            ("listed:0", Mode::Listed(1)),
            ("listed:", BY_DEFAULT),
            ("listed:many", BY_DEFAULT),
            ("listed:-1", BY_DEFAULT),
            ("drawn", Mode::Drawn),
        ] {
            assert_eq!(mode_of(Some(value)), mode, "{value}");
        }
    }

    #[test]
    fn only_the_listed_mode_prepares_the_variants_of_what_the_shipped_list_knows_as_drawn() {
        let of = |mode, in_targets, here, listed| prepared(mode, in_targets, || here, || listed);
        for here in [false, true] {
            for listed in [false, true] {
                assert!(!of(Mode::Recorded, true, here, listed));
                assert_eq!(of(Mode::Drawn, true, here, listed), here);
                assert_eq!(of(Mode::Listed(1), true, here, listed), here || listed);
                assert!(!of(Mode::Drawn, false, here, listed));
                assert!(!of(Mode::Listed(1), false, here, listed));
                assert!(of(Mode::All, false, here, listed));
            }
        }
    }

    #[test]
    fn in_play_the_listed_mode_makes_ahead_what_the_default_does() {
        for bits in 0..16u32 {
            let [recorded, drawn, takes, in_targets] = [1, 2, 4, 8].map(|bit| bits & bit != 0);
            assert_eq!(
                wanted(Mode::Listed(1), recorded, drawn, takes, in_targets),
                wanted(Mode::Drawn, recorded, drawn, takes, in_targets),
                "{bits:04b}"
            );
        }
    }
}
