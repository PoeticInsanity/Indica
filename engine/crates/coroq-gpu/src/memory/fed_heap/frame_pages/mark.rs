// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

const OF: &str = concat!("coroq ", env!("CARGO_PKG_VERSION"), ": ");

pub(in super::super) fn leave(mark: &str, what: &str) {
    if let Some(dir) = coroq_base::logging::title_log_dir() {
        leave_in(&dir.join(mark), what);
    }
}

pub(super) fn found(mark: &str) -> Option<String> {
    coroq_base::logging::title_log_dir().and_then(|dir| found_in(&dir.join(mark)))
}

fn leave_in(path: &Path, what: &str) {
    if let Err(error) = std::fs::write(path, format!("{OF}{what}\n")) {
        tracing::warn!(%error, "what the title writes in the card's memory: the next start will not know to copy it");
    }
}

fn found_in(path: &Path) -> Option<String> {
    let line = std::fs::read_to_string(path).ok()?;
    let what = line.trim().strip_prefix(OF).map(str::to_owned);
    if what.is_none() {
        let _ = std::fs::remove_file(path);
    }
    what
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_kept_for_this_version_and_forgotten_by_another() {
        let dir = std::env::temp_dir().join(format!("coroq-frame-pages-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let [mark, another] = ["a.txt", "b.txt"].map(|name| dir.join(name));
        assert_eq!(found_in(&mark), None);
        leave_in(&mark, "something was written elsewhere");
        for _ in 0..2 {
            assert_eq!(found_in(&mark).as_deref(), Some("something was written elsewhere"));
            assert_eq!(found_in(&another), None, "each lever has its own");
        }
        std::fs::write(&mark, "coroq 0.0.0: something else\n").expect("a mark");
        assert_eq!(found_in(&mark), None);
        assert!(!mark.exists(), "another version starts anew");
        std::fs::remove_dir(&dir).expect("nothing left in the folder");
    }
}
