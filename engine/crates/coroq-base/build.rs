// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// The engine's product version follows the workspace package version.
// Pre-release forms are shown in their human form: 0.4.0-alpha.1 -> 0.4.0 Alpha 1.
fn display(version: &str) -> String {
    // Legacy workspace version kept for the old PGO symbol compatibility maps to the 0.3.3 display.
    if version == "0.3.1" {
        return "0.3.3".to_owned();
    }
    if let Some((core, rest)) = version.split_once('-') {
        if let Some(number) = rest.strip_prefix("alpha.") {
            return format!("{core} Alpha {number}");
        }
        if let Some(number) = rest.strip_prefix("rc.") {
            return format!("{core} RC.{number}");
        }
        if let Some(number) = rest.strip_prefix("beta.") {
            return format!("{core} Beta {number}");
        }
    }
    version.to_owned()
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let key = concat!("CARGO_PKG_", "VERSION");
    let version = std::env::var(key).expect("cargo sets the package version");
    println!("cargo:rustc-env=COROQ_DISPLAY_VERSION={}", display(&version));
}
