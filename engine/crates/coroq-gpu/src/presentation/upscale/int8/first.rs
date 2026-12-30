// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use coroq_base::logging::title_log_dir;

use super::Choice;
use super::desk::Desk;

const LINE: &str = concat!("coroq ", env!("CARGO_PKG_VERSION"), ": the first pictures with these kernels were under way");
const PICTURES: u64 = 300;
const AT_MOST: Duration = Duration::from_secs(60);

const LIGHTER: [Choice; 2] = [Choice::Precision, Choice::Performance];

static UNDER_WAY: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

fn mark(dir: &Path, choice: Choice) -> PathBuf {
    dir.join(format!("dlss-int8-{}.txt", choice.word()))
}

fn leave(path: &Path) -> io::Result<()> {
    let mut file = File::create(path)?;
    writeln!(file, "{LINE}")?;
    file.sync_all()
}

fn found(path: &Path) -> bool {
    let Ok(line) = std::fs::read_to_string(path) else { return false };
    let of_this_version = line.trim() == LINE;
    if !of_this_version {
        let _ = std::fs::remove_file(path);
    }
    of_this_version
}

pub(super) fn ended_badly(choice: Choice) -> bool {
    title_log_dir().is_some_and(|dir| found(&mark(dir, choice)))
}

pub(super) fn forget() {
    if let Some(dir) = title_log_dir() {
        for choice in LIGHTER {
            let _ = std::fs::remove_file(mark(dir, choice));
        }
    }
}

pub(super) fn ended_well() {
    for (choice, under_way) in LIGHTER.into_iter().zip(&UNDER_WAY) {
        if under_way.swap(false, Relaxed)
            && let Some(dir) = title_log_dir()
            && let Err(error) = std::fs::remove_file(mark(dir, choice))
        {
            tracing::warn!(%error, "DLSS in INT8: the mark of its first pictures was not removed; the next start will leave it out");
        }
    }
}

pub(super) fn card_lost() {
    for under_way in &UNDER_WAY {
        under_way.store(false, Relaxed);
    }
}

pub(super) fn watch(desk: &Desk, performance: bool) {
    desk.wait_for_a_picture(performance);
    let at = usize::from(performance);
    if let Some(dir) = title_log_dir() {
        match leave(&mark(dir, LIGHTER[at])) {
            Ok(()) => UNDER_WAY[at].store(true, Relaxed),
            Err(error) => tracing::warn!(
                %error,
                "DLSS in INT8: the mark of its first pictures was not written; the next start will not know if they stopped the card"
            ),
        }
    }
    desk.open(performance);
    let began = Instant::now();
    while began.elapsed() < AT_MOST && desk.pictures(performance) < PICTURES && desk.counts().refused.is_none() {
        std::thread::sleep(Duration::from_millis(200));
    }
    ended_well();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_known_by_the_version_that_left_it() {
        let dir = std::env::temp_dir().join(format!("coroq-int8-first-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let [precision, performance] = LIGHTER.map(|choice| mark(&dir, choice));
        assert_ne!(precision, performance);
        assert!(!found(&precision));
        leave(&precision).expect("a mark");
        assert!(found(&precision) && found(&precision) && !found(&performance), "each choice has its own");
        std::fs::write(&precision, "coroq 0.0.0: something else\n").expect("a mark");
        assert!(!found(&precision));
        assert!(!precision.exists(), "another version starts anew");
        std::fs::remove_dir(&dir).expect("nothing left in the folder");
    }
}
