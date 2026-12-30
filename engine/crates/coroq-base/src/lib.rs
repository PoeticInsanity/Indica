// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod binds;
pub mod bounded;
pub mod code_only;
pub mod config;
pub mod cpu_phase;
pub mod disk_stands;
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
pub mod profile_dir;
pub mod shortcuts;
pub mod store;

/// User-visible product version, derived by build.rs from the workspace package version:
/// `0.4.0-alpha.1` renders as `0.4.0 Alpha 1`; the legacy `0.3.1` workspace version renders as `0.3.3`.
pub const DISPLAY_VERSION: &str = env!("COROQ_DISPLAY_VERSION");

/// Turns a semantic prerelease (`0.3.0-rc.2`, `0.4.0-alpha.1`) into its display form
/// (`0.3.0 RC.2`, `0.4.0 Alpha 1`); stable versions are unchanged.
pub fn display_version(version: &str) -> String {
    if let Some((core, rest)) = version.split_once('-') {
        if let Some(number) = rest.strip_prefix("rc.") {
            return format!("{core} RC.{number}");
        }
        if let Some(number) = rest.strip_prefix("alpha.") {
            return format!("{core} Alpha {number}");
        }
        if let Some(number) = rest.strip_prefix("beta.") {
            return format!("{core} Beta {number}");
        }
    }
    version.to_owned()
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
    fn the_visible_version_follows_the_package_version() {
        assert!(!DISPLAY_VERSION.is_empty() && !DISPLAY_VERSION.contains('-'));
        assert_eq!(display_version("0.3.1"), "0.3.1");
        assert_eq!(display_version("0.3.0-rc.2"), "0.3.0 RC.2");
        assert_eq!(display_version("0.4.0-alpha.1"), "0.4.0 Alpha 1");
        assert_eq!(display_version("0.4.0-beta.3"), "0.4.0 Beta 3");
        assert_eq!(display_version("0.3.3"), "0.3.3");
        assert_eq!(display_version("1.2.3-rc.1"), "1.2.3 RC.1");
        assert_eq!(display_version("1.2.3"), "1.2.3");
    }
}
