// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const SWITCH: &str = "COROQ_ARC_EARLY_LOSS";

const MARK: &str = "arc-early-loss.next";

const VERSION: &str = env!("CARGO_PKG_VERSION");

const FIRST: &str = "a session lost the card in its first minute";

const AGAIN: &str = "a session lost the card in its first minute with these lists too";

const EARLY: Duration = Duration::from_secs(60);

static BEGAN: OnceLock<Instant> = OnceLock::new();

static TAKEN: OnceLock<bool> = OnceLock::new();

pub(super) fn look() {
    BEGAN.get_or_init(Instant::now);
    TAKEN.get_or_init(|| {
        let Some(why) = asked().then(coroq_base::logging::log_dir).flatten().and_then(|dir| kept(dir, VERSION)) else {
            return false;
        };
        let taken = why == FIRST;
        if taken {
            tracing::warn!(
                target: "coroq_gpu::host",
                "Arc: {why} with coroq {VERSION}. Until the next version of Coroq, this card's command lists are made as \
                 those of a B580: each has command memory of its own, and a long one is cut. This is a trial, not a known \
                 remedy, and it may cost FPS ({SWITCH}=0: as before; {MARK} beside this log keeps it so)"
            );
        } else {
            tracing::info!(
                target: "coroq_gpu::host",
                "Arc: {why}, with coroq {VERSION}: they did not help, and the lists are as before until the next version"
            );
        }
        taken
    });
}

pub(super) fn taken() -> bool {
    TAKEN.get() == Some(&true)
}

pub(crate) fn after_a_loss(dir: &Path) {
    if let Some(began) = BEGAN.get().filter(|_| asked() && super::commands::on_alchemist()) {
        let these_lists = super::commands::per_list() && super::commands::units() > 0;
        lost(dir, VERSION, began.elapsed(), these_lists);
    }
}

fn asked() -> bool {
    !std::env::var(SWITCH).is_ok_and(|value| value.trim() == "0")
}

fn lost(dir: &Path, version: &str, after: Duration, these_lists: bool) {
    if after > EARLY {
        return;
    }
    let why = if these_lists || kept(dir, version).is_some_and(|why| why == AGAIN) { AGAIN } else { FIRST };
    if let Err(e) = std::fs::write(dir.join(MARK), format!("coroq {version}: {why}\n")) {
        tracing::warn!(
            target: "coroq_gpu::host",
            error = %e,
            "Arc: {MARK} was not written; the next session will make its command lists as before"
        );
    }
}

fn kept(dir: &Path, version: &str) -> Option<&'static str> {
    let path = dir.join(MARK);
    let mark = std::fs::read_to_string(&path).ok()?;
    let (of, why) = mark.trim().strip_prefix("coroq ")?.split_once(": ")?;
    if of != version {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    [FIRST, AGAIN].into_iter().find(|&known| known == why)
}

#[cfg(test)]
mod tests;
