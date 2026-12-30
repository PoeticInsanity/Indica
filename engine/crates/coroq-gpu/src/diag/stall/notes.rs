// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use coroq_base::disk_stands::{self, Place};

type Job = Box<dyn FnOnce() + Send>;

pub(super) const HUNG_WAITS: Duration = Duration::from_secs(5);

static STARTED: AtomicBool = AtomicBool::new(false);

fn apart_by(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

fn writer() -> Option<&'static Sender<Job>> {
    static WRITER: OnceLock<Option<Sender<Job>>> = OnceLock::new();
    WRITER
        .get_or_init(|| {
            if !apart_by(std::env::var("COROQ_STALL_NOTES_APART").ok().as_deref()) {
                tracing::info!("stall watch: it writes what it sees itself, and looks no more meanwhile (COROQ_STALL_NOTES_APART=0)");
                return None;
            }
            let (give, jobs) = channel::<Job>();
            let write = move || jobs.into_iter().for_each(|job| job());
            std::thread::Builder::new().name("coroq-stall-notes".into()).spawn(write).ok()?;
            STARTED.store(true, Relaxed);
            tracing::info!(
                "stall watch: what it sees is named and written by a thread of its own, so that it goes on looking while \
                 the disk stands (COROQ_STALL_NOTES_APART=0: by itself, as before)"
            );
            Some(give)
        })
        .as_ref()
}

pub(super) fn start() {
    let _ = writer();
}

pub(super) fn later(job: impl FnOnce() + Send + 'static) {
    let job = move || {
        disk_stands::here(Place::Notes);
        job();
    };
    match writer() {
        Some(writer) => {
            if let Err(back) = writer.send(Box::new(job)) {
                back.0();
            }
        }
        None => job(),
    }
}

pub(super) fn within<T: Send + 'static>(most: Duration, job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (give, take) = channel();
    later(move || _ = give.send(job()));
    take.recv_timeout(most).ok()
}

#[cfg(test)]
pub(super) fn apart() -> bool {
    STARTED.load(Relaxed)
}

#[cfg(test)]
#[test]
fn the_notes_are_written_apart_unless_it_is_said() {
    assert_eq!([None, Some(""), Some("1"), Some(" 0 "), Some("0")].map(apart_by), [true, true, true, false, false]);
}

#[cfg(test)]
#[test]
fn a_disk_made_to_stand_holds_the_notes_and_not_the_watch() {
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
    let name = "a_disk_made_to_stand_holds_the_notes_and_not_the_watch";
    if !is_the_child() {
        return in_a_process_with(module_path!(), name, false, &[("COROQ_DISK_STANDS", "notes:900@0")]);
    }
    disk_stands::begins();
    let began = std::time::Instant::now();
    assert_eq!(within(Duration::from_millis(200), || 1), None);
    assert!(began.elapsed() < Duration::from_millis(700));
    assert_eq!(within(Duration::from_secs(20), || 2), Some(2));
}
