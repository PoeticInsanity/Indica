// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write as _;

use windows_sys::Win32::System::Threading::{GetCurrentThreadId, Sleep};

const SWITCH: &str = "COROQ_ABORT_NAMED";
const WATCHER_GRACE_MS: u32 = 600;

#[cold]
#[inline(never)]
pub fn lost_return(hook: &str) -> ! {
    stop(hook, "lost its return address")
}

#[cold]
#[inline(never)]
pub fn unplaced(hook: &str) -> ! {
    stop(hook, "ran before it was placed")
}

fn is_named(asked: Option<&str>) -> bool {
    asked.map(str::trim) != Some("0")
}

fn line(hook: &str, why: &str, thread: &str, id: u32) -> String {
    let thread = if thread.is_empty() { "unnamed" } else { thread };
    format!("{hook} {why}; the process stops (thread {thread}, id {id})")
}

fn stop(hook: &str, why: &str) -> ! {
    if is_named(std::env::var(SWITCH).ok().as_deref()) {
        let id = unsafe { GetCurrentThreadId() };
        let line = line(hook, why, &crate::report::lookup_thread_name(id), id);
        tracing::error!("{line}");
        crate::log_crash(&line);
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        coroq_base::last_state::ends_with(&["\nlast words: ", &line, "\n"]);
        unsafe { Sleep(WATCHER_GRACE_MS) };
    }
    std::process::abort()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hook_that_stops_the_process_is_named_unless_asked_not_to_be() {
        assert_eq!([None, Some("1"), Some(""), Some(" 0 "), Some("0")].map(is_named), [true, true, true, false, false]);
        let said = |thread| line("wide interface", "lost its return address", thread, 7);
        assert_eq!(said("Render"), "wide interface lost its return address; the process stops (thread Render, id 7)");
        assert_eq!(said(""), "wide interface lost its return address; the process stops (thread unnamed, id 7)");
    }
}
