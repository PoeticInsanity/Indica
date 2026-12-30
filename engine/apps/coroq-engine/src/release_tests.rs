// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use super::release::{OF_THE_NAMES, TOLD, told};

const NUMBER: &str = concat!("CARGO_PKG_", "VERSION");

fn engine() -> PathBuf {
    let own = std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| env!("CARGO_MANIFEST_DIR").into(), PathBuf::from);
    own.join("../..")
}

fn text(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
}

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())) {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn the_engine_and_its_libraries_tell_one_release() {
    let manifest = text(&engine().join("Cargo.toml"));
    let package = manifest.split_once("[workspace.package]").expect("the package of the workspace").1;
    let number = package.lines().find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"')).expect("its number");
    let release = env!("CARGO_PKG_VERSION");
    assert_eq!(release, told(number));
    assert_eq!(release, coroq_hle::RELEASE);
    let parts = [env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"), env!("CARGO_PKG_VERSION_PATCH")];
    assert_eq!(release.split('-').next(), Some(parts.join(".").as_str()));
    assert_eq!(told(OF_THE_NAMES), TOLD);
    assert!([TOLD, "1.6.2", "1.7.0-test.1"].iter().all(|other| told(other) == *other), "any other number is told as it is");
}

#[test]
fn a_number_is_read_only_where_the_release_was_told() {
    let engine = engine();
    let mut told_in = Vec::new();
    for family in ["apps", "crates"] {
        for entry in std::fs::read_dir(engine.join(family)).expect("a folder of crates") {
            let folder = entry.expect("a crate").path();
            let script = std::fs::read_to_string(folder.join("build.rs")).unwrap_or_default();
            let tells = script.contains("mod release;") && script.contains("release::tell()");
            let mut all = Vec::new();
            sources(&folder, &mut all);
            for file in all.iter().filter(|file| text(file).contains(NUMBER)) {
                assert!(tells, "{}: its build script does not tell the release", file.display());
                let alone = file.starts_with(folder.join("src")) || file.ends_with("coroq-gpu/release.rs");
                assert!(alone, "{}: only release.rs reads it before the build", file.display());
            }
            if tells {
                told_in.push(folder.file_name().expect("its name").to_string_lossy().into_owned());
            }
        }
    }
    assert_eq!(told_in, ["coroq-engine", "coroq-gpu"]);
    assert!(text(&engine.join("apps/coroq-engine/build.rs")).contains("branding::run(&release::tell())"), "the properties of the programs");
}
