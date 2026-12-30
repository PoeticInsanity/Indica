// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use coroq_base::disk_stands::{self, Place};

use super::super::blobs;

fn enabled(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = enabled(std::env::var("COROQ_FIRST_DRAWN_ASIDE").ok().as_deref());
        tracing::info!(
            on,
            "pipelines: what is drawn for the first time is written down by the thread that keeps the pipelines, not by \
             the one that records the draw (COROQ_FIRST_DRAWN_ASIDE=0: by the latter, as before)"
        );
        on
    })
}

enum Out {
    NotYet(Option<PathBuf>),
    Open(Option<File>),
}

impl Out {
    fn add(&mut self, key: &str) {
        if let Out::NotYet(path) = self {
            let open = |path| OpenOptions::new().create(true).append(true).open(path).ok();
            *self = Out::Open(path.take().and_then(open));
        }
        if let Out::Open(Some(file)) = self {
            let _ = file.write_all(format!("{key}\n").as_bytes());
        }
    }
}

#[derive(Clone)]
pub(super) struct Lines(Arc<Mutex<Out>>);

impl Lines {
    pub(super) fn of(path: Option<PathBuf>) -> Self {
        Self(Arc::new(Mutex::new(Out::NotYet(path))))
    }

    pub(super) fn add(&self, key: &str) {
        self.add_by(key, on());
    }

    fn add_by(&self, key: &str, aside: bool) {
        let (own, line) = (self.clone(), key.to_owned());
        if !aside || !blobs::aside(move || own.write(&line)) {
            self.write(key);
        }
    }

    fn write(&self, key: &str) {
        disk_stands::here(Place::FirstDrawn);
        self.0.lock().unwrap_or_else(PoisonError::into_inner).add(key);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    const KEYS: [&str; 5] = ["one", "two", "three", "four", "five"];

    fn told_while_the_file_stands(aside: bool) -> (bool, String) {
        let path = std::env::temp_dir().join(format!("coroq-first-drawn-{}-{aside}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let lines = Lines::of(Some(path.clone()));
        let stands = lines.0.lock().unwrap();
        let (told, all) = channel();
        let recorder = std::thread::spawn({
            let lines = lines.clone();
            move || {
                KEYS.iter().for_each(|key| lines.add_by(key, aside));
                told.send(()).unwrap();
            }
        });
        let went_on = all.recv_timeout(Duration::from_secs(if aside { 20 } else { 1 })).is_ok();
        drop(stands);
        recorder.join().unwrap();
        blobs::end();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        (went_on, text)
    }

    #[test]
    fn a_first_draw_never_waits_for_a_file_that_stands_and_every_key_is_kept_in_order() {
        let all = KEYS.map(|key| format!("{key}\n")).concat();
        assert_eq!(told_while_the_file_stands(true), (true, all));
    }

    #[test]
    fn without_it_the_thread_that_records_stands_with_the_file() {
        let all = KEYS.map(|key| format!("{key}\n")).concat();
        assert_eq!(told_while_the_file_stands(false), (false, all));
    }

    #[test]
    fn a_disk_made_to_stand_holds_the_line_and_not_the_one_that_records() {
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        let name = "a_disk_made_to_stand_holds_the_line_and_not_the_one_that_records";
        if !is_the_child() {
            let stands = [("COROQ_DISK_STANDS", "first-drawn:900@0,first-drawn:5000@1")];
            return in_a_process_with(module_path!(), name, false, &stands);
        }
        let took = |aside| {
            let began = std::time::Instant::now();
            Lines::of(None).add_by("one", aside);
            began.elapsed()
        };
        assert!(took(false) < Duration::from_millis(400), "nothing stands before the world is shown");
        disk_stands::begins();
        assert!(took(false) >= Duration::from_millis(400));
        std::thread::sleep(Duration::from_millis(200));
        let began = std::time::Instant::now();
        assert!(took(true) < Duration::from_millis(400));
        blobs::end();
        assert!(began.elapsed() >= Duration::from_millis(400));
    }

    #[test]
    fn a_folder_that_is_not_there_costs_nothing_but_the_lines() {
        let nowhere = std::env::temp_dir().join(format!("coroq-no-folder-{}", std::process::id())).join("keys.txt");
        for path in [None, Some(nowhere.clone())] {
            let lines = Lines::of(path);
            lines.add_by("one", true);
            lines.add_by("two", false);
            blobs::end();
        }
        assert!(!nowhere.exists());
    }

    #[test]
    fn only_a_zero_puts_it_back() {
        assert!(enabled(None) && enabled(Some("1")) && enabled(Some("")));
        assert!(!enabled(Some("0")) && !enabled(Some(" 0 ")));
    }
}
