// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::path::PathBuf;

#[path = "../coroq-base/src/code_only.rs"]
mod code_only;
#[path = "build/key.rs"]
mod key;
#[path = "build/adapter.rs"]
mod adapter;
#[allow(dead_code)]
mod translation_format;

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
    println!("cargo:rerun-if-changed=build/adapter.rs");
    let mut files = key::read(&src);
    let parts = key::parts(&files, tests_in_key);
    if let Some(why) = &parts.unsure {
        println!("cargo:warning=the translator's key takes the tests too: {why}");
    }
    let full = key::digest(&files, &parts);
    let emulated = key::digest(&adapter::emulation(&files), &parts);
    let mesh_fold = key::digest(&adapter::mesh_fold(&files), &parts);
    let split = !tests_in_key
        && parts.unsure.is_none()
        && adapter::without_emulation(&mut files)
        && adapter::without_mesh_fold(&mut files);
    let identity =
        |files: &std::collections::BTreeMap<String, String>,
         strip: fn(&mut std::collections::BTreeMap<String, String>) -> bool| {
            let mut files = files.clone();
            if split && strip(&mut files) {
                key::digest(&files, &parts)
            } else {
                full
            }
        };
    let amd = identity(&files, adapter::without_intel);
    let intel = identity(&files, adapter::without_amd);
    let digest = if split && adapter::common(&mut files) {
        key::digest(&files, &parts)
    } else {
        full
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    std::fs::write(out.join("amd_sources.rs"), format!("{amd:?}\n"))
        .expect("AMD translator identity");
    std::fs::write(out.join("intel_sources.rs"), format!("{intel:?}\n"))
        .expect("Intel translator identity");
    std::fs::write(out.join("emulated_sources.rs"), format!("{emulated:?}\n"))
        .expect("emulation identity");
    std::fs::write(out.join("mesh_fold_sources.rs"), format!("{mesh_fold:?}\n"))
        .expect("mesh fold identity");
    let sources = out.join("sources.rs");
    std::fs::write(&sources, format!("{digest:?}\n")).unwrap_or_else(|e| panic!("{}: {e}", sources.display()));
    let mut list = String::new();
    for (rel, part) in &parts.parts {
        let _ = writeln!(list, "{} {rel}", part.word());
    }
    let listed = out.join("sources-files.txt");
    std::fs::write(&listed, list).unwrap_or_else(|e| panic!("{}: {e}", listed.display()));
    translation_tables(&root, &out);
}

fn translation_tables(root: &std::path::Path, out: &std::path::Path) {
    use translation_format as format;
    let tables = if root.join("translation").is_dir() { "translation" } else { "." };
    for input in format::INPUTS.into_iter().chain(format::SOURCE_DIRS).chain([tables]) {
        println!("cargo:rerun-if-changed={input}");
    }
    let digest = format::sources_digest(root).expect("translator sources");
    println!("cargo:rustc-env=COROQ_SHADER_SOURCES_DIGEST={}", format::hex(&digest));
    let release = std::env::var("PROFILE").as_deref() == Ok("release")
        && std::env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-msvc")
        && std::env::var_os("CARGO_FEATURE_HOST").is_some()
        && std::env::var_os("CARGO_FEATURE_DIAGNOSTICS").is_none();
    println!("cargo:rustc-env=COROQ_SHADER_RELEASE={}", u8::from(release));
    let dir = root.join("translation");
    let (text, packed, ids) = if dir.is_dir() {
        format::read_directory(&dir).unwrap_or_else(|err| {
            println!("cargo:warning=translation tables unreadable ({err}): every translation keeps its source key");
            Default::default()
        })
    } else {
        Default::default()
    };
    for (name, bytes) in
        [("translation-manifest.txt", text.into_bytes()), ("translation-digests.bin", packed), ("translation-ids.bin", ids)]
    {
        let path = out.join(name);
        std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
}
