// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsStr;
use std::sync::LazyLock;

use super::HRESULT;

const SWITCH: &str = "COROQ_SAVE_CALLS";

static ON: LazyLock<bool> = LazyLock::new(|| {
    let on = asked(std::env::var_os(SWITCH).as_deref());
    if on {
        tracing::info!("game save: each call of the title on its saves is said ({SWITCH}=1)");
    }
    on
});

fn asked(value: Option<&OsStr>) -> bool {
    value == Some(OsStr::new("1"))
}

fn sizes(blobs: &[(String, usize)]) -> String {
    blobs.iter().map(|(name, size)| format!("{name}:{size}")).collect::<Vec<_>>().join(" ")
}

pub(super) fn say(call: &'static str, container: &str, hr: HRESULT, blobs: impl FnOnce() -> Vec<(String, usize)>) {
    if *ON {
        tracing::info!(
            container,
            blobs = %sizes(&blobs()),
            result = format_args!("0x{:08X}", hr as u32),
            "save call: {call}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calls_are_said_only_on_request() {
        for off in [None, Some("0"), Some(""), Some("on")] {
            assert!(!asked(off.map(OsStr::new)), "{off:?}");
        }
        assert!(asked(Some(OsStr::new("1"))));
    }

    #[test]
    fn a_line_gives_each_blob_with_its_size() {
        assert_eq!(sizes(&[]), "");
        assert_eq!(sizes(&[("data".into(), 7), ("meta".into(), 0)]), "data:7 meta:0");
    }
}
