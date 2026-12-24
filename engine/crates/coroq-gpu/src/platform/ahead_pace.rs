// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL,
};

fn pace_of(value: Option<&str>) -> i32 {
    if value.map(str::trim) == Some("0") { THREAD_PRIORITY_BELOW_NORMAL } else { THREAD_PRIORITY_NORMAL }
}

pub(crate) fn keep(what: &str, switch: &str) {
    let pace = pace_of(std::env::var(switch).ok().as_deref());
    tracing::info!(
        "{what}: the thread that makes them ahead runs {} the title's ({switch}=0: below them, as before)",
        if pace == THREAD_PRIORITY_NORMAL { "beside" } else { "below" }
    );
    unsafe { SetThreadPriority(GetCurrentThread(), pace) };
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::GetThreadPriority;

    use super::*;

    #[test]
    fn a_thread_that_makes_memory_ahead_runs_beside_the_others() {
        std::thread::spawn(|| {
            let me = unsafe { GetCurrentThread() };
            assert_ne!(unsafe { SetThreadPriority(me, THREAD_PRIORITY_BELOW_NORMAL) }, 0);
            keep("a trial", "COROQ_A_SWITCH_NOBODY_SETS");
            assert_eq!(unsafe { GetThreadPriority(me) }, THREAD_PRIORITY_NORMAL);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn only_zero_puts_it_below_them() {
        assert_eq!([None, Some(""), Some("1"), Some(" 0 ")].map(pace_of), [0, 0, 0, THREAD_PRIORITY_BELOW_NORMAL]);
    }
}
