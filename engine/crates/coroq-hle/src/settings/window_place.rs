// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::editor::{self, EDIT_RETRIES, patiently};
use coroq_gpu::presentation::window::place::{self, Place};
use serde_json::{Value, json};
use std::{fs, io, path::PathBuf};

const FORMAT: &str = "coroq-window-place";
const VERSION: u64 = 1;

fn path() -> PathBuf {
    editor::path().with_file_name("window-place.json")
}

pub(crate) fn find_window_place() {
    if !place::enabled() {
        tracing::info!("window: opens centred at each start (COROQ_WINDOW_PLACE=0)");
        return;
    }
    let path = path();
    match patiently(EDIT_RETRIES, || fs::read_to_string(&path)) {
        Ok(text) => match read(&text) {
            Some(kept) => place::keep(kept),
            None => tracing::warn!("window: {} does not hold a place: the window opens centred", path.display()),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!("window: {} not read ({e}): the window opens centred", path.display()),
    }
}

pub(crate) fn keep_window_place() {
    if !place::enabled() {
        return;
    }
    let Some(left) = place::left() else { return };
    let path = path();
    match editor::replace(&path, written(&left)) {
        Ok(()) => tracing::info!("window: where it was left is kept in {}", path.display()),
        Err(e) => tracing::warn!("window: {} not written ({e}): the next start does not know where it was left", path.display()),
    }
}

fn written(place: &Place) -> String {
    let fields = json!({
        "format": FORMAT,
        "version": VERSION,
        "screen": place.screen,
        "dpi": place.dpi,
        "size_chosen": place.picture,
        "window": place.window,
    });
    serde_json::to_string_pretty(&fields).unwrap_or_default() + "\n"
}

fn read(text: &str) -> Option<Place> {
    let fields: Value = serde_json::from_str(text).ok()?;
    if fields.get("format")?.as_str()? != FORMAT || fields.get("version")?.as_u64()? != VERSION {
        return None;
    }
    let picture = match fields.get("size_chosen") {
        None | Some(Value::Null) => None,
        Some(size) => Some(numbers::<2>(size)?.map(|n| n.unsigned_abs())),
    };
    Some(Place {
        screen: numbers(fields.get("screen")?)?,
        dpi: number(fields.get("dpi")?)?.unsigned_abs(),
        picture,
        window: numbers(fields.get("window")?)?,
    })
}

fn number(value: &Value) -> Option<i32> {
    value.as_i64().filter(|n| (-32768..=32767).contains(n)).map(|n| n as i32)
}

fn numbers<const N: usize>(value: &Value) -> Option<[i32; N]> {
    let all: Option<Vec<i32>> = value.as_array()?.iter().map(number).collect();
    all?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Place = Place { screen: [2560, 1392], dpi: 96, picture: None, window: [-7, 0, 1294, 1399] };

    #[test]
    fn a_place_is_written_and_read_back_the_same() {
        for place in [LEFT, Place { picture: Some([1920, 1080]), dpi: 144, ..LEFT }] {
            assert_eq!(read(&written(&place)), Some(place));
        }
    }

    #[test]
    fn a_damaged_file_holds_no_place() {
        let good = written(&LEFT);
        assert!(read(&good).is_some());
        for (from, to) in [
            (FORMAT, "another"),
            ("\"version\": 1", "\"version\": 2"),
            ("\"dpi\": 96", "\"dpi\": \"96\""),
            ("-7", "-70000"),
            ("1399", "1399, 4"),
            ("2560,", ""),
            ("\"size_chosen\": null", "\"size_chosen\": [1920]"),
            ("\"window\"", "\"windows\""),
        ] {
            assert!(good.contains(from), "{from}");
            assert_eq!(read(&good.replacen(from, to, 1)), None, "{from}");
        }
        for text in ["", "{", "[]", "{}", "null"] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
