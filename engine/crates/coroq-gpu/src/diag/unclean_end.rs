// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write as _;
use std::path::Path;
use std::sync::OnceLock;

pub(crate) const MARK: &str = "session-running.txt";

static BEFORE: OnceLock<Option<bool>> = OnceLock::new();

static LEFT: OnceLock<String> = OnceLock::new();

pub(crate) fn before() -> bool {
    BEFORE
        .get_or_init(|| {
            let dir = coroq_base::logging::title_log_dir()?;
            let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let line = format!("unix time {when}, process {}, coroq {}", std::process::id(), env!("CARGO_PKG_VERSION"));
            let found = replace_mark(dir, &line);
            super::exit_origin::record(super::exit_origin::Event::MarkAttempt(when));
            if let Some(was) = &found {
                let _ = LEFT.set(was.clone());
                tracing::info!(
                    target: "coroq_gpu::host",
                    "session: the session before ended without its clean exit ({}): a crash, its process ended from outside, \
                     or the PC stopped",
                    was.trim()
                );
            }
            Some(found.is_some())
        })
        .unwrap_or(false)
}

pub(crate) fn left() -> Option<&'static str> {
    before();
    LEFT.get().map(String::as_str)
}

pub(crate) fn read(mark: &str) -> Option<(u64, &str)> {
    let (began, rest) = mark.trim().strip_prefix("unix time ")?.split_once(", ")?;
    Some((began.parse().ok()?, rest.split_once("coroq ")?.1))
}

pub(crate) fn replace_mark(dir: &Path, line: &str) -> Option<String> {
    let path = dir.join(MARK);
    let found = std::fs::read_to_string(&path).ok();
    let left = std::fs::File::create(&path).and_then(|mut f| {
        f.write_all(format!("{line}\n").as_bytes())?;
        f.sync_all()
    });
    if let Err(e) = left {
        tracing::warn!(
            target: "coroq_gpu::host",
            error = %e,
            "session: the mark of a session under way was not written; the next session will not know if this one ends badly"
        );
    }
    found
}

pub fn clean_exit() {
    crate::overlay::live::end();
    crate::diag::gpu_markers::file::finish();
    crate::host::ended_well();
    crate::host::other_screen_ended_well();
    crate::presentation::upscale::int8::ended_well();
    if BEFORE.get().is_some_and(|left| left.is_some())
        && let Some(dir) = coroq_base::logging::title_log_dir()
    {
        remove_mark(dir);
    }
}

pub(crate) fn remove_mark(dir: &Path) {
    if let Err(e) = std::fs::remove_file(dir.join(MARK))
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(target: "coroq_gpu::host", error = %e, "session: the mark of a session under way could not be removed at the clean exit");
    }
}
