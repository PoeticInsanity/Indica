// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub const OF_THE_NAMES: &str = "1.6.0";
pub const TOLD: &str = "1.6.1";

pub fn told(version: &str) -> &str {
    if version == OF_THE_NAMES { TOLD } else { version }
}

#[allow(dead_code)]
pub fn tell() -> String {
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let release = told(&version);
    println!("cargo:rustc-env=CARGO_PKG_VERSION={release}");
    for (name, part) in ["MAJOR", "MINOR", "PATCH"].into_iter().zip(release.split(['.', '-'])) {
        println!("cargo:rustc-env=CARGO_PKG_VERSION_{name}={part}");
    }
    release.to_owned()
}
