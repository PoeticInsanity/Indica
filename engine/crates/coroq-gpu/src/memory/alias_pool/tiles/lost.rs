// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const MARK: &str = "pool-pages.next";

const VERSION: &str = env!("CARGO_PKG_VERSION");

static IN_PAGES: AtomicBool = AtomicBool::new(false);

pub(super) fn in_pages() {
    IN_PAGES.store(true, Relaxed);
}

pub(crate) fn after_a_loss(dir: &Path) {
    if IN_PAGES.load(Relaxed) {
        leave(dir, VERSION);
    }
}

pub(super) fn before() -> bool {
    static BEFORE: OnceLock<bool> = OnceLock::new();
    *BEFORE.get_or_init(|| {
        let lost = coroq_base::logging::log_dir().is_some_and(|dir| kept(dir, VERSION));
        if lost {
            tracing::warn!(
                "alias pool tiles: a session of coroq {VERSION} lost the card while the textures that share memory were \
                 mapped in pages: they take blocks until the next version of Coroq ({MARK} beside this log keeps it so; \
                 COROQ_ALIAS_TILES=1: pages all the same)"
            );
        }
        lost
    })
}

fn kept(dir: &Path, version: &str) -> bool {
    let path = dir.join(MARK);
    let Ok(mark) = std::fs::read(&path) else { return false };
    let mark = String::from_utf8_lossy(&mark);
    match mark.trim().strip_prefix("coroq ") {
        Some(of) if of != version => {
            let _ = std::fs::remove_file(&path);
            false
        }
        Some(_) => true,
        None => {
            leave(dir, version);
            true
        }
    }
}

fn leave(dir: &Path, version: &str) {
    if let Err(e) = std::fs::write(dir.join(MARK), format!("coroq {version}\n")) {
        tracing::warn!(error = %e, "alias pool tiles: {MARK} was not written; the next session will map its pool in pages again");
    }
}

#[cfg(test)]
mod tests;
