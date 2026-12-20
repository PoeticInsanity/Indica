// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::path::PathBuf;

#[path = "../coroq-base/src/code_only.rs"]
mod code_only;
#[path = "build/key.rs"]
mod key;

const CODE_ONLY: &str = "../coroq-base/src/code_only.rs";
const KEY: &str = "build/key.rs";

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let src = root.join("src");
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", root.join(CODE_ONLY).display());
    println!("cargo:rerun-if-changed={}", root.join(KEY).display());
    println!("cargo:rerun-if-env-changed=COROQ_KEY_TESTS");
    let tests_in_key = std::env::var_os("COROQ_KEY_TESTS").is_some_and(|v| v == "1");
    let files = key::read(&src);
    let parts = key::parts(&files, tests_in_key);
    if let Some(why) = &parts.unsure {
        println!("cargo:warning=the translator's key takes the tests too: {why}");
    }
    let identity = key::digest(&files, &parts);
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let sources = out.join("sources.rs");
    std::fs::write(&sources, format!("{identity:?}\n")).unwrap_or_else(|e| panic!("{}: {e}", sources.display()));
    let mut list = String::new();
    for (rel, part) in &parts.parts {
        let _ = writeln!(list, "{} {rel}", part.word());
    }
    let listed = out.join("sources-files.txt");
    std::fs::write(&listed, list).unwrap_or_else(|e| panic!("{}: {e}", listed.display()));
}
