// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub const ENV: &str = "COROQ_RAIN_FIX";

static ON: AtomicBool = AtomicBool::new(false);
static HOOKED: AtomicBool = AtomicBool::new(false);

pub fn set_hooked() {
    HOOKED.store(true, Ordering::Release);
}

pub fn hooked() -> bool {
    HOOKED.load(Ordering::Acquire)
}

pub fn set(on: bool) {
    if ON.swap(on, Ordering::AcqRel) != on {
        tracing::info!(on, "rain fix: the setting");
    }
}

pub fn setting() -> bool {
    ON.load(Ordering::Acquire)
}

fn forced_of(value: Option<&str>) -> Option<bool> {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if matches!(v.as_str(), "1" | "on" | "true" | "yes") => Some(true),
        Some(v) if matches!(v.as_str(), "0" | "off" | "false" | "no") => Some(false),
        _ => None,
    }
}

pub fn forced() -> Option<bool> {
    static FORCED: OnceLock<Option<bool>> = OnceLock::new();
    *FORCED.get_or_init(|| forced_of(std::env::var(ENV).ok().as_deref()))
}

pub fn on() -> bool {
    forced().unwrap_or_else(setting)
}

#[cfg(test)]
mod tests {
    use super::forced_of;

    #[test]
    fn the_variable_forces_either_way_or_leaves_the_setting() {
        assert_eq!(forced_of(None), None);
        assert_eq!(forced_of(Some(" 1 ")), Some(true));
        assert_eq!(forced_of(Some("ON")), Some(true));
        assert_eq!(forced_of(Some("0")), Some(false));
        assert_eq!(forced_of(Some("off")), Some(false));
        assert_eq!(forced_of(Some("")), None);
        assert_eq!(forced_of(Some("maybe")), None);
    }
}
