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

pub(super) struct Blob {
    name: String,
    size: usize,
    print: Option<u32>,
}

impl Blob {
    pub(super) fn sized(name: &str, size: usize) -> Self {
        Self { name: name.to_owned(), size, print: None }
    }

    pub(super) fn whole(name: &str, data: &[u8]) -> Self {
        Self { print: Some(zlib_rs::crc32::crc32(0, data)), ..Self::sized(name, data.len()) }
    }

    fn said(&self) -> String {
        let print = self.print.map_or_else(String::new, |print| format!(":{print:08x}"));
        format!("{}:{}{print}", self.name, self.size)
    }
}

fn told(blobs: &[Blob]) -> String {
    blobs.iter().map(Blob::said).collect::<Vec<_>>().join(" ")
}

pub(super) fn say(call: &'static str, container: &str, hr: HRESULT, blobs: impl FnOnce() -> Vec<Blob>) {
    if *ON {
        tracing::info!(
            container,
            blobs = %told(&blobs()),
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
    fn a_line_gives_each_blob_with_its_size_and_the_print_of_what_it_holds() {
        assert_eq!(told(&[]), "");
        assert_eq!(told(&[Blob::sized("data", 7), Blob::sized("meta", 0)]), "data:7 meta:0");
        assert_eq!(told(&[Blob::whole("data", b"123456789"), Blob::sized("gone", 0)]), "data:9:cbf43926 gone:0");
    }
}
