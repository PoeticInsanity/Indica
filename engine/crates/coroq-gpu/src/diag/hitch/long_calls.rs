// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::Activity;
use crate::memory::host_pools::Place;

const LEAST_US: u64 = 20_000;
const LINES: u32 = 400;

static SAID: AtomicU32 = AtomicU32::new(0);

fn let_go(kind: Activity) -> bool {
    matches!(
        kind,
        Activity::ResidencyPriorities
            | Activity::RetiresInPlace
            | Activity::RetiresApart
            | Activity::DropsInPlace
            | Activity::DropsApart
    )
}

#[inline]
pub(super) fn of(kind: Activity, micros: u64) {
    if micros >= LEAST_US && let_go(kind) {
        say(kind.label(), micros, "");
    }
}

#[inline]
pub(crate) fn note(what: &'static str, micros: u64) {
    made(what, micros, None);
}

#[inline]
pub(crate) fn made(what: &'static str, micros: u64, heap: Option<(u64, Place)>) {
    if micros >= LEAST_US {
        say(what, micros, &heap.map_or_else(String::new, |(bytes, place)| lies(bytes, place)));
    }
}

fn lies(bytes: u64, place: Place) -> String {
    format!(", {} MB {}", bytes >> 20, if place == Place::Card { "on the card" } else { "in the PC" })
}

const OBJECT_US: u64 = 5_000;

#[inline]
pub(crate) fn one_object(named: &str, bytes: u64, micros: u64, batch: u64) {
    if micros >= OBJECT_US {
        say_object(named, bytes, micros, batch);
    }
}

#[cold]
fn say_object(named: &str, bytes: u64, micros: u64, batch: u64) {
    static OBJECTS: AtomicU32 = AtomicU32::new(0);
    if super::on() && OBJECTS.fetch_add(1, Relaxed) < LINES {
        let current = std::thread::current();
        let line = object_line(named, bytes, micros, batch, current.name());
        tracing::info!(target: "coroq_gpu::host", "{line}");
    }
}

fn object_line(named: &str, bytes: u64, micros: u64, batch: u64, thread: Option<&str>) -> String {
    let ms = micros as f64 / 1e3;
    let size = if bytes == 0 { "no size known".to_owned() } else { format!("{} KB", bytes.div_ceil(1024)) };
    format!(
        "one object let go took {ms:.1} ms, now over, in a batch of {batch}: {named}, {size} (thread {})",
        thread.unwrap_or("without a name")
    )
}

#[test]
fn the_object_that_was_long_to_let_go_is_said_with_its_size() {
    let said = object_line("Arc<Shadow>", 1_376_256, 98_740, 843, Some("coroq-drops"));
    let text = "one object let go took 98.7 ms, now over, in a batch of 843: Arc<Shadow>, 1344 KB (thread coroq-drops)";
    assert_eq!(said, text);
    let unknown = object_line("Fenced", 0, 5_000, 1, None);
    assert_eq!(unknown, "one object let go took 5.0 ms, now over, in a batch of 1: Fenced, no size known (thread without a name)");
}

#[cold]
fn say(what: &str, micros: u64, lies: &str) {
    if super::on()
        && let Some(line) = line(what, micros, std::thread::current().name(), lies, SAID.fetch_add(1, Relaxed))
    {
        tracing::info!(target: "coroq_gpu::host", "{line}");
    }
}

fn line(what: &str, micros: u64, thread: Option<&str>, lies: &str, before: u32) -> Option<String> {
    let last = match (before + 1).cmp(&LINES) {
        std::cmp::Ordering::Less => "",
        std::cmp::Ordering::Equal => "; the last one said",
        std::cmp::Ordering::Greater => return None,
    };
    let ms = micros as f64 / 1e3;
    let thread = thread.unwrap_or("without a name");
    Some(format!("long call: {ms:.1} ms, now over, {what} (thread {thread}){lies}{last}"))
}

#[test]
fn a_long_call_is_said_with_its_thread_and_only_so_many_are() {
    let heap = lies(128 << 20, Place::Pc);
    let said = |before| line("copies' fresh heaps", 57_440, Some("coroq-placed-heap-ahead"), &heap, before);
    let text = "long call: 57.4 ms, now over, copies' fresh heaps (thread coroq-placed-heap-ahead), 128 MB in the PC";
    assert_eq!(said(0).as_deref(), Some(text));
    assert_eq!(said(LINES - 1), Some(format!("{text}; the last one said")));
    assert_eq!([said(LINES), said(u32::MAX - 1)], [None, None]);
    assert_eq!(lies(32 << 20, Place::Card), ", 32 MB on the card");
    let unnamed = line("an execute call", LEAST_US, None, "", 0);
    assert_eq!(unnamed.as_deref(), Some("long call: 20.0 ms, now over, an execute call (thread without a name)"));
}

#[test]
fn a_present_that_waits_for_the_screen_is_no_long_call() {
    assert!([Activity::DropsApart, Activity::RetiresApart, Activity::ResidencyPriorities].into_iter().all(let_go));
    let others = [Activity::Presents, Activity::HostCompiles, Activity::StorageReads, Activity::HeapPasses];
    assert!(!others.into_iter().any(let_go));
}
