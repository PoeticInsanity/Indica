// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

pub(super) const NOT_ANY: &str = "a program that counts on the lanes of its wave";

thread_local! {
    static NOW: Cell<bool> = const { Cell::new(false) };
    static TRIED: Cell<Option<bool>> = const { Cell::new(None) };
}

pub(super) fn now() -> bool {
    NOW.get()
}

pub(super) fn with<R>(f: impl FnOnce() -> R) -> R {
    let was = NOW.replace(true);
    let made = f();
    NOW.set(was);
    made
}

pub(super) fn trying<R>(any: bool, f: impl FnOnce() -> R) -> R {
    let was = TRIED.replace(Some(any));
    let made = f();
    TRIED.set(was);
    made
}

pub(super) fn chosen(listed: bool) -> bool {
    TRIED.get().unwrap_or_else(|| listed && super::intel_profile().any_width())
}
