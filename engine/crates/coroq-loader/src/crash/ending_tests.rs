// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::time::{Duration, Instant};

use super::child::{end_without_a_window, told_by_this_test};

const CHILD: &str = "COROQ_TEST_FAILS_AT_ITS_END";
const CODE: u32 = 9;

struct Fails(fn());

impl Drop for Fails {
    fn drop(&mut self) {
        (self.0)();
    }
}

thread_local! {
    static LAST: Cell<Option<Fails>> = const { Cell::new(None) };
}

fn a_child_ends_with(fails: fn()) {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    end_without_a_window();
    coroq_base::logging::init_session().unwrap();
    crate::report::install();
    super::report_crashes();
    let quits = std::thread::spawn(move || {
        LAST.set(Some(Fails(fails)));
        tracing::info!("the work is done");
        coroq_base::logging::shutdown();
        crate::report::process_ends(CODE);
        std::process::exit(CODE as i32)
    });
    let _ = quits.join();
    unreachable!("the process went on");
}

fn ends_at_once_with_its_code() {
    let began = Instant::now();
    let told = told_by_this_test(&[(CHILD, "1".as_ref())]);
    let took = began.elapsed();
    assert_eq!(told.child.code, Some(CODE as i32), "after {took:?}\n{}\n{}", told.child.stderr, told.log);
    assert!(took < Duration::from_secs(20), "{took:?}");
    assert!(told.reports.is_empty(), "{:?}", told.reports);
    assert!(told.log.contains("  warn   quit: something failed while the process was ending, "), "{}", told.log);
}

#[test]
fn a_panic_while_the_process_ends_does_not_hold_it() {
    a_child_ends_with(|| panic!("said too late"));
    ends_at_once_with_its_code();
}

#[test]
fn a_fault_while_the_process_ends_does_not_hold_it() {
    a_child_ends_with(|| {
        unsafe { (0x10 as *const u64).read_volatile() };
    });
    ends_at_once_with_its_code();
}
