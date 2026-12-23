// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io;
use std::sync::LazyLock;
use std::time::Duration;

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};

const HELD: [u32; 3] = [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION];
const WAITS_MS: [u64; 5] = [50, 100, 200, 400, 800];
const BRIEF: usize = 2;

fn switched_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = switched_on(std::env::var("COROQ_SAVE_HELD_RETRY").ok().as_deref());
        tracing::info!(on, "game save: a file held by another program is tried again (COROQ_SAVE_HELD_RETRY)");
        on
    });
    *ON
}

pub(super) fn held(e: &io::Error) -> bool {
    e.raw_os_error().is_some_and(|code| HELD.contains(&(code as u32)))
}

pub(super) fn retry<T>(operation: &'static str, mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    if !enabled() {
        return f();
    }
    retry_with(operation, &WAITS_MS, wait, &mut f)
}

pub(super) fn retry_briefly<T>(operation: &'static str, mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    if !enabled() {
        return f();
    }
    retry_with(operation, &WAITS_MS[..BRIEF], wait, &mut f)
}

fn wait(time: Duration) {
    #[cfg(test)]
    held_tests::waited();
    std::thread::sleep(time);
}

fn retry_with<T>(
    operation: &'static str,
    waits: &[u64],
    mut wait: impl FnMut(Duration),
    f: &mut impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let mut waits = waits.iter();
    loop {
        match f() {
            Err(e) if held(&e) => {
                let Some(&ms) = waits.next() else {
                    tracing::warn!(
                        operation,
                        os_error = e.raw_os_error(),
                        "game save: still held by another program after every try"
                    );
                    return Err(e);
                };
                tracing::warn!(
                    operation,
                    os_error = e.raw_os_error(),
                    wait_ms = ms,
                    "game save: the file is held by another program; trying again"
                );
                wait(Duration::from_millis(ms));
            }
            other => return other,
        }
    }
}

#[cfg(test)]
pub(super) mod held_tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::io::{Error, ErrorKind};

    type Then = Box<dyn FnOnce()>;

    thread_local! {
        static WAITED: Cell<usize> = const { Cell::new(0) };
        static THEN: RefCell<Option<(usize, Then)>> = const { RefCell::new(None) };
    }

    pub(super) fn waited() {
        let now = WAITED.get() + 1;
        WAITED.set(now);
        if THEN.with_borrow(|then| then.as_ref().is_some_and(|&(at, _)| at == now))
            && let Some((_, act)) = THEN.take()
        {
            act();
        }
    }

    pub(in super::super) fn waits_since_last_time() -> usize {
        WAITED.take()
    }

    pub(in super::super) fn at_wait(at: usize, act: impl FnOnce() + 'static) {
        WAITED.set(0);
        THEN.set(Some((at, Box::new(act))));
    }

    pub(in super::super) const EVERY_WAIT: usize = WAITS_MS.len();
    pub(in super::super) const BRIEF_WAITS: usize = BRIEF;

    #[test]
    fn a_held_file_is_tried_again_and_other_errors_are_not() {
        let mut waited = Vec::new();
        let mut tries = 0;
        let got = retry_with("t", &WAITS_MS, |d| waited.push(d.as_millis()), &mut || {
            tries += 1;
            if tries < 3 { Err(Error::from_raw_os_error(32)) } else { Ok(tries) }
        });
        assert_eq!(got.unwrap(), 3);
        assert_eq!(waited, [50, 100]);
        let mut waited = 0;
        let e = retry_with("t", &WAITS_MS, |_| waited += 1, &mut || Err::<(), _>(Error::from_raw_os_error(33))).unwrap_err();
        assert_eq!((e.raw_os_error(), waited), (Some(33), WAITS_MS.len()));
        let mut waited = 0;
        let e =
            retry_with("t", &WAITS_MS, |_| waited += 1, &mut || Err::<(), _>(Error::from(ErrorKind::NotFound))).unwrap_err();
        assert_eq!((e.kind(), waited), (ErrorKind::NotFound, 0));
    }

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert!(switched_on(None));
        assert!(switched_on(Some("1")));
        assert!(!switched_on(Some("0")));
        assert!(!switched_on(Some(" 0 ")));
    }
}
