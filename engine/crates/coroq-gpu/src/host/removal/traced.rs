// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MARK: &str = "dred-next-session.txt";

const SWITCH: &str = "COROQ_DRED_SESSIONS";

const SESSIONS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Kept {
    lost_after: Duration,
    traced: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Lost {
    was: String,
    kept: Option<Kept>,
}

static BEGAN: OnceLock<(Instant, Option<Duration>)> = OnceLock::new();

static LOST_NOW: AtomicBool = AtomicBool::new(false);

impl Lost {
    fn read(mark: &str) -> Self {
        let mark = mark.trim();
        let Some((was, rest)) = mark.split_once(", lost after ") else {
            return Lost { was: mark.to_owned(), kept: None };
        };
        let kept = rest.split_once(" s, traced ").and_then(|(seconds, traced)| {
            Some(Kept { lost_after: Duration::from_secs(seconds.parse().ok()?), traced: traced.parse().ok()? })
        });
        Lost { was: was.to_owned(), kept }
    }

    fn write(&self, dir: &Path) {
        let kept = self.kept.map_or_else(String::new, |Kept { lost_after, traced }| {
            format!(", lost after {} s, traced {traced}", lost_after.as_secs())
        });
        if let Err(e) = std::fs::write(dir.join(MARK), format!("{}{kept}\n", self.was)) {
            tracing::warn!(target: "coroq_gpu::host", error = %e, "device removal: the mark that turns DRED on for the next session was not written");
        }
    }

    pub(super) fn just_before(&self) -> bool {
        self.kept.is_none_or(|kept| kept.traced == 0)
    }

    pub(super) fn why(&self) -> String {
        match self.kept {
            Some(Kept { lost_after, traced: 1.. }) => format!(
                "a session lost the card after {} min ({}), and no session as long has ended well since",
                lost_after.as_secs() / 60,
                self.was
            ),
            _ => format!("the session before ended with the card lost ({})", self.was),
        }
    }
}

fn most(asked: Option<&str>) -> u32 {
    asked.and_then(|v| v.trim().parse::<u32>().ok()).map_or(SESSIONS, |n| n.max(1))
}

pub(super) fn begin() -> Option<Lost> {
    let most = most(std::env::var(SWITCH).ok().as_deref());
    let lost = coroq_base::logging::log_dir().and_then(|dir| taken(dir, most));
    BEGAN.get_or_init(|| (Instant::now(), lost.as_ref().and_then(|lost| lost.kept).map(|kept| kept.lost_after)));
    lost
}

fn taken(dir: &Path, most: u32) -> Option<Lost> {
    let lost = Lost::read(&std::fs::read_to_string(dir.join(MARK)).ok()?);
    match lost.kept {
        Some(Kept { lost_after, traced }) if traced.saturating_add(1) < most => {
            Lost { kept: Some(Kept { lost_after, traced: traced + 1 }), ..lost.clone() }.write(dir);
        }
        _ => remove(dir),
    }
    Some(lost)
}

pub(super) fn leave(dir: &Path) {
    LOST_NOW.store(true, Relaxed);
    let when = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let lost_after = BEGAN.get().map_or(Duration::ZERO, |(began, _)| began.elapsed());
    let was = format!("unix time {when}, coroq {}", env!("CARGO_PKG_VERSION"));
    Lost { was, kept: Some(Kept { lost_after, traced: 0 }) }.write(dir);
}

pub(crate) fn ended_well() {
    if let Some((began, Some(lost_after))) = BEGAN.get()
        && began.elapsed() >= *lost_after
        && !LOST_NOW.load(Relaxed)
        && let Some(dir) = coroq_base::logging::log_dir()
    {
        remove(dir);
    }
}

fn remove(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MARK));
}

#[cfg(test)]
mod tests;
