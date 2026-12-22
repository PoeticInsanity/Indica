// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError, TryLockError};

const TAIL_LINES: usize = 8;

pub(super) static SEH_LOG: OnceLock<std::fs::File> = OnceLock::new();
static FILE: OnceLock<PathBuf> = OnceLock::new();
static TAIL: Mutex<Tail> = Mutex::new(Tail { lines: [const { String::new() }; TAIL_LINES], written: 0 });

struct Tail {
    lines: [String; TAIL_LINES],
    written: usize,
}

impl Tail {
    fn keep(&mut self, line: &str) {
        let slot = &mut self.lines[self.written % TAIL_LINES];
        slot.clear();
        slot.push_str(line);
        self.written += 1;
    }

    fn oldest_first(&self) -> impl Iterator<Item = &str> {
        let held = self.written.min(TAIL_LINES);
        (self.written - held..self.written).map(|n| self.lines[n % TAIL_LINES].as_str())
    }
}

pub(super) fn set_file(file: PathBuf) {
    FILE.get_or_init(|| {
        started(&file, coroq_base::bounded::on());
        if let Ok(handle) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            let _ = SEH_LOG.set(handle);
        }
        file
    });
}

fn started(file: &Path, on: bool) -> bool {
    coroq_base::bounded::start_log(file, on)
}

pub(super) fn has_file() -> bool {
    FILE.get().is_some()
}

pub(super) fn append(text: &str) {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    go_on(&format!("unix time {seconds}, process {}\n{text}", std::process::id()));
}

pub(super) fn go_on(text: &str) {
    let Some(path) = FILE.get() else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(format!("{text}\n").as_bytes());
    }
}

pub(super) fn keep_title_line(line: &str) {
    TAIL.lock().unwrap_or_else(PoisonError::into_inner).keep(line);
}

pub(super) fn title_tail() -> String {
    let tail = match TAIL.try_lock() {
        Ok(tail) => tail,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => return String::new(),
    };
    tail.oldest_first().fold(String::new(), |mut text, line| {
        let _ = writeln!(text, "  title said: {line}");
        text
    })
}

pub(super) fn with_title_tail(text: &str) -> String {
    [text, "\n", &title_tail()].concat()
}
