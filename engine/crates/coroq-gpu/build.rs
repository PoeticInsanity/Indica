// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

#[path = "../coroq-base/src/code_only.rs"]
mod code_only;
#[path = "build/design.rs"]
mod design;
#[path = "build/adapter.rs"]
mod adapter;
#[path = "build/position_copy.rs"]
mod position_copy;
#[path = "build/shadow_tiles.rs"]
mod shadow_tiles;
#[path = "build/vram_model.rs"]
mod vram_model;

fn main() {
    println!("cargo:rerun-if-changed=d3d12ma");
    println!("cargo:rerun-if-changed=native");
    code_digests();
    design_tokens();
    vram_model::generate();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    position_copy::compile();
    shadow_tiles::build();
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include("d3d12ma")
        .define("_DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR", None)
        .file("d3d12ma/D3D12MemAlloc.cpp")
        .file("d3d12ma/shim.cpp")
        .warnings(false)
        .compile("coroq_d3d12ma");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("native/antilag.cpp")
        .file("native/tests/antilag_contract.cpp")
        .compile("coroq_antilag");
    cc::Build::new().file("native/guard.c").compile("coroq_guard");
}

fn code_digests() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let code_only = root.join("../coroq-base/src/code_only.rs");
    println!("cargo:rerun-if-changed={}", code_only.display());
    println!("cargo:rerun-if-changed=build/adapter.rs");
    let mut text = String::new();
    for (name, file) in [
        ("SHADER_CACHE", "src/pipeline/shader_cache.rs"),
        ("PIPELINE_HOST", "src/pipeline/host.rs"),
        ("SAMPLER_TABLE", "src/pipeline/sampler_table.rs"),
        ("SAMPLER_ORDER", "src/pipeline/sampler_order.rs"),
        ("EMULATED", "src/pipeline/host/emulated.rs"),
        ("EMULATED_GROUPS", "src/pipeline/host/emulated/groups.rs"),
    ] {
        let path = root.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        text += &format!(
            "pub(crate) const {name}: [u8; 32] = {:?};\n",
            if name == "PIPELINE_HOST" {
                adapter::host(&root, &path)
            } else if name == "SHADER_CACHE" {
                digest_with_folder(&path)
            } else {
                digest(&path)
            }
        );
    }
    for (name, label, paths) in [
        ("TRANSLATION_PATH", "coroq translation path\0", &TRANSLATION_PATH[..]),
        ("PIPELINE_PATH", "coroq pipeline path\0", &PIPELINE_PATH[..]),
    ] {
        text += &format!("pub(crate) const {name}: [u8; 32] = {:?};\n", sources_of(&root, label, paths));
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("code_digest.rs");
    std::fs::write(&out, text).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}

const TRANSLATION_PATH: [&str; 6] = [
    "src/pipeline/translator.rs",
    "src/pipeline/translator",
    "src/pipeline/amd.rs",
    "src/pipeline/intel.rs",
    "src/pipeline/shader_cache.rs",
    "src/pipeline/shader_cache",
];

const PIPELINE_PATH: [&str; 10] = [
    "src/pipeline.rs",
    "src/pipeline/cull_first.rs",
    "src/pipeline/direct_guard.rs",
    "src/pipeline/effect_forms.rs",
    "src/pipeline/host",
    "src/pipeline/rr_strip.rs",
    "src/pipeline/screen_effects.rs",
    "src/pipeline/screen_effects",
    "src/pipeline/shader_replace.rs",
    "src/pipeline/shader_replace",
];

const DIGESTED_APART: [&str; 2] = ["src/pipeline/host/amd_roots.rs", "src/pipeline/host/emulated"];

fn sources_of(root: &Path, label: &str, paths: &[&str]) -> [u8; 32] {
    fn walk(path: &Path, files: &mut Vec<PathBuf>) {
        if path.is_dir() {
            let entries = std::fs::read_dir(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            for entry in entries {
                walk(&entry.unwrap_or_else(|e| panic!("{}: {e}", path.display())).path(), files);
            }
        } else {
            files.push(path.to_path_buf());
        }
    }
    let mut files = Vec::new();
    for rel in paths {
        let path = root.join(rel);
        println!("cargo:rerun-if-changed={}", path.display());
        walk(&path, &mut files);
    }
    let mut named: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|path| {
            let rel = path.strip_prefix(root).expect("under the crate").to_string_lossy().replace('\\', "/");
            (rel, path)
        })
        .filter(|(rel, _)| !DIGESTED_APART.iter().any(|apart| rel.starts_with(apart)))
        .collect();
    named.sort();
    let mut hash = blake3::Hasher::new();
    hash.update(label.as_bytes());
    for (rel, path) in named {
        let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let content: Vec<u8> = raw
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| (!(b == b'\r' && raw.get(i + 1) == Some(&b'\n'))).then_some(b))
            .collect();
        for bytes in [rel.as_bytes(), &content] {
            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
    }
    *hash.finalize().as_bytes()
}

fn design_tokens() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let path = root.join("../../assets/design/tokens.json");
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rerun-if-changed={}", root.join("build/design.rs").display());
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let json = design::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let code = design::rust(&json, "crate::overlay::design::Tone").unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("design_tokens.rs");
    std::fs::write(&out, code).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}

fn digest_with_folder(path: &Path) -> [u8; 32] {
    let folder = path.with_extension("");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "rs")).collect())
        .unwrap_or_default();
    files.sort();
    let mut hash = blake3::Hasher::new();
    for file in std::iter::once(path.to_path_buf()).chain(files) {
        hash.update(&digest(&file));
    }
    *hash.finalize().as_bytes()
}

fn digest(path: &Path) -> [u8; 32] {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    digest_source(&text)
}

fn digest_source(text: &str) -> [u8; 32] {
    let code = code_only::code_only(text);
    let mut hash = blake3::Hasher::new();
    hash.update(&(code.len() as u64).to_le_bytes());
    hash.update(&code);
    *hash.finalize().as_bytes()
}
