// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub const DISPLAY_VERSION: &str = "0.3.0 RC.1";

pub fn display_version(version: &str) -> String {
    if let Some((core, rest)) = version.split_once('-')
        && let Some(number) = rest.strip_prefix("rc.")
    {
        return format!("{core} RC.{number}");
    }
    version.to_owned()
}

#[cfg(test)]
mod version_tests {
    #[test]
    fn the_user_facing_version_is_the_rc_label() {
        assert_eq!(super::DISPLAY_VERSION, "0.3.0 RC.1");
        assert_eq!(super::display_version(env!("CARGO_PKG_VERSION")), super::DISPLAY_VERSION);
        assert_eq!(super::display_version("1.2.3-rc.2"), "1.2.3 RC.2");
        assert_eq!(super::display_version("1.2.3"), "1.2.3");
    }
}

pub mod bounded;
pub mod code_only;
pub mod config;
pub mod cpu_phase;
pub mod hex;
pub mod last_state;
pub mod names;
pub mod logging;
pub mod manifest;
pub mod out;
pub mod overlays;
pub mod policy;
pub mod privacy;
pub mod problem;
pub mod store;

pub use code_only::code_only;
pub use config::Config;
pub use policy::{PolicyError, ensure_outside_repo};

pub fn prefer_high_reserve() -> bool {
    static HIGH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HIGH.get_or_init(|| std::env::var_os("COROQ_HIGH_RESERVE").is_none_or(|v| v != "0"))
}
