// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use super::translation_format as format;

const ONLY_FOR_LISTS: [&str; 3] = ["emit/bitcode/emulated/walk.rs", "emit/emulated/shared.rs", "emit/emulated/shared/"];

const CHANGED: [(&str, &str, &str); 9] = [
    ("src/emit/emulated.rs", "pub mod shared;\n", ""),
    ("src/emit/emulated.rs", "    if shared::rewrite(s) {\n        return;\n    }\n", ""),
    (
        "src/emit/emulated/probe.rs",
        "\n#[path = \"shared/probe.rs\"]\nmod shared;\npub use shared::{same_shared, same_unlisted};\n",
        "",
    ),
    ("src/emit/emulated/probe.rs", "shared::first_number() + ", ""),
    ("src/emit/bitcode/emulated.rs", "mod walk;\n", ""),
    ("src/emit/bitcode/emulated.rs", "pub(crate) use walk::{Held, Place, Read, Told, Walk};\n", ""),
    ("build.rs", "mod lists_apart;\n", ""),
    ("build.rs", "    lists_apart::leave(&mut files);\n", ""),
    ("build.rs", "lists_apart::sources_digest(root, out)", "format::sources_digest(root)"),
];

fn only_for_lists(rel: &str) -> bool {
    ONLY_FOR_LISTS.iter().any(|own| if own.ends_with('/') { rel.starts_with(own) } else { rel == *own })
}

fn as_without_lists(file: &str, text: &str) -> String {
    CHANGED.iter().filter(|(of, ..)| *of == file).fold(text.replace("\r\n", "\n"), |text, (_, ours, before)| {
        assert!(text.contains(ours), "{file} no longer holds {ours:?}: the triangle lists would change every card's shader key");
        text.replace(ours, before)
    })
}

fn told_whole(files: &BTreeMap<String, String>) {
    let mut hash = blake3::Hasher::new();
    for part in files.iter().flat_map(|(rel, text)| [rel.clone(), text.replace("\r\n", "\n")]) {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("whole_sources.rs");
    fs::write(&out, format!("{:?}\n", hash.finalize().as_bytes())).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}

pub fn leave(files: &mut BTreeMap<String, String>) {
    told_whole(files);
    files.retain(|rel, _| !only_for_lists(rel));
    for (rel, text) in files {
        *text = as_without_lists(&format!("src/{rel}"), text);
    }
}

pub fn sources_digest(root: &Path, out: &Path) -> Result<[u8; 32], String> {
    let copies = out.join("without-lists");
    let copied = || -> io::Result<_> {
        if copies.exists() {
            fs::remove_dir_all(&copies)?;
        }
        let own = copies.join("crates/coroq-shader");
        for name in format::INPUTS {
            copy(root, &own, name)?;
        }
        for dir in format::SOURCE_DIRS {
            copy_all(root, &own, dir)?;
        }
        Ok(own)
    };
    format::sources_digest(&copied().map_err(|e| format!("{}: {e}", copies.display()))?)
}

fn copy_all(from: &Path, to: &Path, dir: &str) -> io::Result<()> {
    for entry in fs::read_dir(from.join(dir))? {
        let entry = entry?;
        let name = format!("{dir}/{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            copy_all(from, to, &name)?;
        } else if !name.strip_prefix("src/").is_some_and(only_for_lists) {
            copy(from, to, &name)?;
        }
    }
    Ok(())
}

fn copy(from: &Path, to: &Path, name: &str) -> io::Result<()> {
    let copied = to.join(name);
    fs::create_dir_all(copied.parent().expect("a folder above each file"))?;
    fs::write(copied, as_without_lists(name, &fs::read_to_string(from.join(name))?))
}
