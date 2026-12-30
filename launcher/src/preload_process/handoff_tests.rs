// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::{CLOSE_HOLD, Checked, Handoff, Progress, Stage, ended, window_total};
use std::time::{Duration, Instant};

fn at(now: Instant, ms: u64) -> Instant {
    now + Duration::from_millis(ms)
}

#[test]
fn a_ten_thousand_job_essential_run_finalizes_then_advances_without_skip() {
    // The live R1 case: 10,115 jobs, 10,066 buildable made, 49 wait for first world entry.
    // Progress reaches 10,066 / 10,066 while workers still drain and merge: show Finalizing,
    // ignore Skip, and close automatically once the child exits.
    let start = Instant::now();
    let mut h = Handoff::new(10_066);
    h.progress(Progress { done: 5_000, total: 10_066, failed: 0, held: false });
    let frame = h.step(false, start);
    assert_eq!(frame.stage, Stage::Preparing);
    assert!(!frame.close);

    h.progress(Progress { done: 10_066, total: 10_066, failed: 0, held: false });
    let frame = h.step(false, at(start, 50));
    assert_eq!(frame.stage, Stage::Finalizing);
    assert!(!frame.close);
    assert_eq!(frame.progress.done, 10_066);
    assert_eq!(frame.progress.total, 10_066);
    assert_eq!(Stage::Finalizing.button(), None, "no Skip/Continue button while finalizing");

    // Clicking Skip (or pressing Enter/Esc/Space) during finalizing must not hurry the engine.
    let frame = h.step(true, at(start, 60));
    assert_eq!(frame.stage, Stage::Finalizing);
    assert!(!h.take_skip(), "skip is refused after build jobs complete");
    assert!(!frame.close);

    // 49 waiting pipelines remain for the title's first world entry; they do not block launch.
    let drain_done = at(start, 60_000);
    h.exited(true, drain_done);
    let frame = h.step(false, drain_done + CLOSE_HOLD - Duration::from_millis(1));
    assert_eq!(frame.stage, Stage::Finalizing);
    assert!(!frame.close);
    let frame = h.step(false, drain_done + CLOSE_HOLD);
    assert_eq!(frame.stage, Stage::Finalizing);
    assert!(frame.close, "auto-advance after finalization is safe");
    assert_eq!(h.value().done, 10_066);
}

#[test]
fn engine_finalizing_marker_enters_finalizing_without_treating_jobs_as_complete() {
    let start = Instant::now();
    let mut h = Handoff::new(10);
    h.progress(Progress { done: 10, total: 10, failed: 0, held: false });
    h.finalizing();
    assert!(h.building_done());
    let frame = h.step(true, start);
    assert_eq!(frame.stage, Stage::Finalizing);
    assert!(!h.take_skip());
    assert!(!frame.close);
}

#[test]
fn cached_or_empty_work_never_opens_the_preparation_window() {
    // Already kept answer / no work: check reports zero, so window_total returns None.
    assert_eq!(window_total(b"precompile-check 10\n", true, false), Some(10));
    assert_eq!(window_total(b"precompile-check 0\n", true, false), None);
    assert_eq!(window_total(b"precompile-check 10\n", false, false), None);
    assert_eq!(window_total(b"", true, false), None);
    // Needed-only scope without a needed marker is skipped (no window).
    assert_eq!(window_total(b"precompile-check 10\n", true, true), None);
    assert_eq!(
        window_total(b"precompile-check 10\nprecompile scope needed 10 20\n", true, true),
        Some(10)
    );
}

#[test]
fn genuine_failures_never_auto_close_and_require_an_explicit_continue() {
    let start = Instant::now();
    let mut h = Handoff::new(10);
    h.progress(Progress { done: 7, total: 10, failed: 3, held: false });
    h.exited(false, start);
    let frame = h.step(false, start);
    assert_eq!(frame.stage, Stage::Failed);
    assert!(!frame.close, "a failed run must not launch by itself");
    assert_eq!(Stage::Failed.button(), Some("continueStep"));
    // No timeout auto-closes a failure.
    let frame = h.step(false, start + Duration::from_secs(60));
    assert_eq!(frame.stage, Stage::Failed);
    assert!(!frame.close);
    // First press after the failure is shown is accepted only once the failure is visible.
    let frame = h.step(true, start + Duration::from_secs(60) + CLOSE_HOLD);
    assert_eq!(frame.stage, Stage::Failed);
    assert!(frame.close, "explicit Continue closes the failure view");
    // A second tick never asks for another launch.
    let again = h.step(true, start + Duration::from_secs(60) + CLOSE_HOLD * 2);
    assert!(again.close);

    // Success exit with reported failed jobs is also a failure requiring Continue.
    let mut h = Handoff::new(10);
    h.progress(Progress { done: 10, total: 10, failed: 2, held: false });
    h.exited(true, start);
    let frame = h.step(false, start);
    assert_eq!(frame.stage, Stage::Failed);
    assert!(!frame.close);
    let frame = h.step(true, at(start, 16));
    assert!(frame.close);

    // A non-zero engine exit with no failed count is still a genuine failure.
    let mut h = Handoff::new(10);
    h.progress(Progress { done: 5, total: 10, failed: 0, held: false });
    h.exited(false, start);
    let frame = h.step(false, start);
    assert_eq!(frame.stage, Stage::Failed);
    assert!(!frame.close);
    let frame = h.step(true, at(start, 16));
    assert!(frame.close);
}

#[test]
fn skip_during_preparing_hurries_once_and_then_auto_advances_after_exit() {
    let start = Instant::now();
    let mut h = Handoff::new(10);
    h.progress(Progress { done: 4, total: 10, failed: 0, held: false });
    let frame = h.step(true, start);
    assert_eq!(frame.stage, Stage::Skipping);
    assert!(h.take_skip(), "the first Skip press reaches the engine stdin");
    assert!(!frame.close, "skip still waits for the engine to exit cleanly");
    let frame = h.step(true, at(start, 16));
    assert_eq!(frame.stage, Stage::Skipping);
    assert!(!h.take_skip(), "repeated presses do not close twice");
    assert!(!frame.close);

    let exited = at(start, 500);
    h.exited(true, exited);
    let frame = h.step(false, exited + CLOSE_HOLD - Duration::from_millis(1));
    assert_eq!(frame.stage, Stage::Skipping);
    assert!(!frame.close);
    let frame = h.step(false, exited + CLOSE_HOLD);
    assert_eq!(frame.stage, Stage::Skipping);
    assert!(frame.close);
    assert_eq!(ended(h.value(), true), Checked::Passed);
}

#[test]
fn skip_is_refused_once_the_buildable_jobs_are_complete() {
    let start = Instant::now();
    let mut h = Handoff::new(10);
    h.progress(Progress { done: 10, total: 10, failed: 0, held: false });
    let frame = h.step(true, start);
    assert_eq!(frame.stage, Stage::Finalizing);
    assert!(!h.take_skip());
    h.exited(true, at(start, 10));
    let frame = h.step(false, at(start, 10) + CLOSE_HOLD);
    assert!(frame.close);
}

#[test]
fn a_skip_still_closes_after_the_engine_exits_with_an_error() {
    // Closing stdin hurries the engine; even if that run reports a non-zero exit, the user's
    // Skip must close the window once (follow then reports the error and the normal launch path
    // continues). It must not strand the window or ask for a second click.
    let start = Instant::now();
    let mut h = Handoff::new(10);
    h.progress(Progress { done: 3, total: 10, failed: 0, held: false });
    let frame = h.step(true, start);
    assert_eq!(frame.stage, Stage::Skipping);
    assert!(h.take_skip());
    h.exited(false, at(start, 200));
    let frame = h.step(false, at(start, 200) + CLOSE_HOLD);
    assert_eq!(frame.stage, Stage::Skipping);
    assert!(frame.close);
    assert!(!h.failed());
}
