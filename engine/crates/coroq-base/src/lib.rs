// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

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
pub mod shortcuts;
pub mod store;

/// User-visible product version; workspace package metadata stays 0.3.1 solely for PGO profile symbol compatibility.
pub const DISPLAY_VERSION: &str = "0.3.2";

/// Turns a semantic prerelease (`0.3.0-rc.2`) into its display form (`0.3.0 RC.2`); stable versions are unchanged.
pub fn display_version(version: &str) -> String {
    match version.split_once("-rc.") {
        Some((core, number)) => format!("{core} RC.{number}"),
        None => version.to_owned(),
    }
}

pub use code_only::code_only;
pub use config::Config;
pub use policy::{PolicyError, ensure_outside_repo};

pub fn prefer_high_reserve() -> bool {
    static HIGH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HIGH.get_or_init(|| std::env::var_os("COROQ_HIGH_RESERVE").is_none_or(|v| v != "0"))
}

#[cfg(test)]
mod display_version_tests {
    use super::{DISPLAY_VERSION, display_version};

    #[test]
    fn the_visible_version_is_indica_0_3_2() {
        assert_eq!(DISPLAY_VERSION, "0.3.2");
        // Workspace package metadata stays 0.3.1 solely for PGO profile symbol compatibility; the display version is 0.3.2.
        assert_eq!(display_version("0.3.1"), "0.3.1");
        assert_eq!(display_version("0.3.0-rc.2"), "0.3.0 RC.2");
        assert_eq!(display_version("0.3.2"), "0.3.2");
        assert_eq!(display_version("1.2.3-rc.1"), "1.2.3 RC.1");
        assert_eq!(display_version("1.2.3"), "1.2.3");
    }
}
