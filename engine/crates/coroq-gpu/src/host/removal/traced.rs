// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write as _;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MARK: &str = "dred-next-session.txt";

const SWITCH: &str = "COROQ_DRED_SESSIONS";

const LATER_SWITCH: &str = "COROQ_AFTER_LOSS";

const LEAST_SWITCH: &str = "COROQ_DRED_LEAST_MINUTES";

const LEAST_MINUTES: u64 = 20;

const ENDS: [(bool, &str); 2] = [(false, ", lost after "), (true, ", standing after ")];

const OURS: &str = "ours: ";

const FLOW: &str = "flow";

const SHADERS: &str = "shaders";

const NONE: &str = "none";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Kept {
    lost_after: Duration,
    traced: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ours {
    pub(super) flow: bool,
    pub(super) shaders: bool,
}

impl Ours {
    pub(super) const ALL: Ours = Ours { flow: true, shaders: true };

    pub(super) const NOTHING: Ours = Ours { flow: false, shaders: false };

    fn read(line: &str) -> Option<Self> {
        let said: Vec<&str> = line.trim().strip_prefix(OURS)?.split_whitespace().collect();
        let known = !said.is_empty() && said.iter().all(|word| [FLOW, SHADERS, NONE].contains(word));
        known.then(|| Ours { flow: said.contains(&FLOW), shaders: said.contains(&SHADERS) })
    }

    fn told(self) -> String {
        let words: Vec<&str> = [(self.flow, FLOW), (self.shaders, SHADERS)].into_iter().filter_map(|(it, word)| it.then_some(word)).collect();
        format!("{OURS}{}", if words.is_empty() { NONE.to_owned() } else { words.join(" ") })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Lost {
    was: String,
    stood: bool,
    kept: Option<Kept>,
    ours: Option<Ours>,
}

static BEGAN: OnceLock<(Instant, Option<Duration>)> = OnceLock::new();

struct Marks {
    lost: bool,
    before_it_stood: Option<Option<String>>,
}

static MARKS: Mutex<Marks> = Mutex::new(Marks::new());

impl Lost {
    fn read(mark: &str) -> Self {
        let (mark, after) = mark.trim().split_once('\n').unwrap_or((mark.trim(), ""));
        let (mark, ours) = (mark.trim_end(), Ours::read(after));
        let end = ENDS.iter().find_map(|&(stood, words)| Some((stood, mark.split_once(words)?)));
        let Some((stood, (was, rest))) = end else {
            return Lost { was: mark.to_owned(), stood: false, kept: None, ours };
        };
        let kept = rest.split_once(" s, traced ").and_then(|(seconds, traced)| {
            Some(Kept { lost_after: Duration::from_secs(seconds.parse().ok()?), traced: traced.parse().ok()? })
        });
        Lost { was: was.to_owned(), stood, kept, ours }
    }

    fn now(stood: bool, ours: Option<Ours>) -> Self {
        let when = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let lost_after = BEGAN.get().map_or(Duration::ZERO, |(began, _)| began.elapsed());
        let was = format!("unix time {when}, coroq {}", env!("CARGO_PKG_VERSION"));
        Lost { was, stood, kept: Some(Kept { lost_after, traced: 0 }), ours }
    }

    fn write(&self, dir: &Path) {
        let kept = self.kept.map_or_else(String::new, |Kept { lost_after, traced }| {
            format!("{}{} s, traced {traced}", ENDS[usize::from(self.stood)].1, lost_after.as_secs())
        });
        let ours = self.ours.map_or_else(String::new, |ours| ours.told() + "\n");
        if let Err(e) = put(dir, &format!("{}{kept}\n{ours}", self.was)) {
            tracing::warn!(target: "coroq_gpu::host", error = %e, "device removal: the mark that tells the next session of it was not written");
        }
    }

    pub(super) fn just_before(&self) -> bool {
        self.kept.is_none_or(|kept| kept.traced == 0)
    }

    pub(super) fn ours(&self) -> Ours {
        self.ours.unwrap_or(Ours::ALL)
    }

    pub(super) fn why(&self) -> String {
        let [did, end] = if self.stood { ["saw the card stop", "stopped"] } else { ["lost the card", "lost"] };
        match self.kept {
            Some(Kept { lost_after, traced: 1.. }) => format!(
                "a session {did} after {} min ({}), and none of {} min or more has ended well since",
                lost_after.as_secs() / 60,
                self.was,
                long_enough(lost_after).as_secs().div_ceil(60)
            ),
            _ => format!("the session before ended with the card {end} ({})", self.was),
        }
    }
}

fn most(asked: Option<&str>) -> Option<u32> {
    asked.and_then(|v| v.trim().parse::<u32>().ok()).map(|n| n.max(1))
}

pub(super) fn by_itself() -> bool {
    most(std::env::var(SWITCH).ok().as_deref()).is_some()
}

pub(super) fn folder() -> Option<&'static Path> {
    if by_itself() { coroq_base::logging::log_dir() } else { coroq_base::logging::title_log_dir() }
}

fn left_for_later(asked: Option<&str>) -> bool {
    asked.is_some_and(|v| v.trim() == "0")
}

fn least(asked: Option<&str>) -> Duration {
    let minutes = asked.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(LEAST_MINUTES);
    Duration::from_secs(minutes.saturating_mul(60))
}

fn long_enough(lost_after: Duration) -> Duration {
    lost_after.max(least(std::env::var(LEAST_SWITCH).ok().as_deref()))
}

pub(super) fn begin() -> Option<Lost> {
    let most = most(std::env::var(SWITCH).ok().as_deref()).unwrap_or(1);
    let later = left_for_later(std::env::var(LATER_SWITCH).ok().as_deref());
    let lost = folder().filter(|_| !later).and_then(|dir| taken(dir, most));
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

impl Marks {
    const fn new() -> Self {
        Marks { lost: false, before_it_stood: None }
    }

    fn lost(&mut self, dir: &Path) {
        *self = Marks { lost: true, before_it_stood: None };
        Lost::now(false, None).write(dir);
    }

    fn stands(&mut self, dir: &Path, ours: Ours) {
        if !self.lost && self.before_it_stood.is_none() {
            self.before_it_stood = Some(std::fs::read_to_string(dir.join(MARK)).ok());
            Lost::now(true, Some(ours)).write(dir);
        }
    }

    fn goes_on(&mut self, dir: &Path) {
        match self.before_it_stood.take() {
            Some(Some(mark)) => {
                let _ = put(dir, &mark);
            }
            Some(None) => remove(dir),
            None => {}
        }
    }

    fn ended_well(&self, dir: &Path) {
        if !self.lost && self.before_it_stood.is_none() {
            remove(dir);
        }
    }
}

fn marks() -> MutexGuard<'static, Marks> {
    MARKS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn leave(dir: &Path, ours: impl FnOnce() -> Ours) {
    marks().lost(dir);
    let ours = ours();
    let _alone = marks();
    Lost::now(false, Some(ours)).write(dir);
}

pub(super) fn leave_standing(dir: &Path, ours: Ours) {
    marks().stands(dir, ours);
}

pub(super) fn forget_standing(dir: &Path) {
    marks().goes_on(dir);
}

pub(crate) fn ended_well() {
    if let Some((began, Some(lost_after))) = BEGAN.get()
        && began.elapsed() >= long_enough(*lost_after)
        && let Some(dir) = folder()
    {
        marks().ended_well(dir);
    }
}

fn put(dir: &Path, mark: &str) -> std::io::Result<()> {
    let mut file = std::fs::File::create(dir.join(MARK))?;
    file.write_all(mark.as_bytes())?;
    file.sync_all()
}

fn remove(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MARK));
}

#[cfg(test)]
mod tests;
