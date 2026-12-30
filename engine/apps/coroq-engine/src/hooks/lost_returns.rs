// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::Command;

use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};

type Returned = unsafe extern "C" fn(u64, *mut u64);

const CHILD: &str = "COROQ_TEST_LOSES_ITS_RETURN";

pub(super) fn are_named(hooks: &[(Returned, &str)]) {
    if let Some(at) = std::env::var(CHILD).ok().and_then(|at| at.parse::<usize>().ok()) {
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
        unsafe { (hooks[at].0)(0, std::ptr::null_mut()) };
        unreachable!("the process went on");
    }
    for (at, (_, name)) in hooks.iter().enumerate() {
        for (asked, says) in [("1", true), ("0", false)] {
            let mut child = Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", std::thread::current().name().unwrap(), "--nocapture", "--test-threads=1"]);
            let ended = child.env(CHILD, at.to_string()).env("COROQ_ABORT_NAMED", asked).output().unwrap();
            let stderr = String::from_utf8_lossy(&ended.stderr);
            assert_eq!(ended.status.code(), Some(0xC000_0409_u32 as i32), "{name}: {stderr}");
            let line = format!("{name} lost its return address; the process stops (thread ");
            assert_eq!(stderr.contains(&line), says, "{name}, COROQ_ABORT_NAMED={asked}: {stderr}");
        }
    }
}
