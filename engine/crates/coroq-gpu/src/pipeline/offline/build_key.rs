// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::super::host::mesh_fold;
use super::super::translator::Translator;
use super::super::{blobs, code_digest, created, sampler_table, shader_cache, shader_replace};
use crate::host::vendor_profile::Lever;

const AMD_HOST: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/amd_host.rs"));

const PACKAGE_SWITCHES: &str = "engine-switches.txt";

const LEVERS: [Lever; 14] = [
    Lever::AmdHeapFirst,
    Lever::AmdKillExit,
    Lever::AmdFadeMask,
    Lever::AmdUavCoherence,
    Lever::AmdRoots,
    Lever::AmdCompilerGuard,
    Lever::AmdSkipUnbuilt,
    Lever::AmdIntegrated,
    Lever::ArcTableAtomics,
    Lever::ArcPermBytes,
    Lever::ArcMedianBits,
    Lever::ArcTexelMax,
    Lever::MeshConservative,
    Lever::PrepPerExe,
];

pub fn installed() -> Result<&'static str, &'static str> {
    static KEY: OnceLock<Result<String, String>> = OnceLock::new();
    KEY.get_or_init(|| {
        let folder = shader_replace::folder()?;
        of(&folder).map_err(|e| {
            format!("the replacement shaders in {} or the {PACKAGE_SWITCHES} beside them do not read: {e}", folder.display())
        })
    })
    .as_deref()
    .map_err(String::as_str)
}

fn of(replacements: &Path) -> io::Result<String> {
    let mut package = files(replacements)?;
    match std::fs::read(replacements.with_file_name(PACKAGE_SWITCHES)) {
        Ok(switches) => package.push((format!("../{PACKAGE_SWITCHES}"), switches)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    Ok(digest(&build(), &package))
}

fn build() -> Vec<(&'static str, Vec<u8>)> {
    let mut kernels = blake3::Hasher::new();
    shader_replace::wave64::feed_build(&mut kernels);
    let levers: Vec<String> = LEVERS.iter().map(|lever| lever.defaults()).collect();
    vec![
        ("translation sources", shader_cache::sources_digest().into()),
        ("next translator", Translator::Next.identity().to_vec()),
        ("pipeline host", code_digest::PIPELINE_HOST.to_vec()),
        ("pipeline host with the AMD roots", AMD_HOST.to_vec()),
        ("pipeline path", code_digest::PIPELINE_PATH.to_vec()),
        ("folded mesh pipelines", mesh_fold::CODE.to_vec()),
        ("sampler table", sampler_table::version().into()),
        ("sampler table code", code_digest::SAMPLER_TABLE.to_vec()),
        ("sampler order code", code_digest::SAMPLER_ORDER.to_vec()),
        ("compiled kernels", kernels.finalize().as_bytes().to_vec()),
        ("levers by card", levers.join("\n").into_bytes()),
        ("blob format", blobs::TAG.to_vec()),
        ("recorded pipelines", created::TAG.to_vec()),
        ("recorded shaders", coroq_base::store::CONTAINERS_TAG.to_vec()),
        ("shared store", coroq_base::store::MARKER_VERSION.to_le_bytes().to_vec()),
        ("packfile", coroq_pipeline::packfile::FORMAT_VERSION.to_le_bytes().to_vec()),
    ]
}

fn files(folder: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    fn walk(folder: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in folder.read_dir()? {
            let path = entry?.path();
            if path.is_dir() {
                walk(&path, found)?;
            } else {
                found.push(path);
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    walk(folder, &mut found)?;
    let mut read = Vec::with_capacity(found.len());
    for path in found {
        let name = path.strip_prefix(folder).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        read.push((name, std::fs::read(&path)?));
    }
    if read.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the folder is empty"));
    }
    read.sort();
    Ok(read)
}

fn digest(build: &[(&'static str, Vec<u8>)], files: &[(String, Vec<u8>)]) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"coroq prepared shaders and pipelines\0");
    let parts = build.iter().map(|(name, bytes)| (*name, bytes)).chain(files.iter().map(|(name, bytes)| (name.as_str(), bytes)));
    for (name, bytes) in parts {
        for field in [name.as_bytes(), bytes] {
            h.update(&(field.len() as u64).to_le_bytes());
            h.update(field);
        }
    }
    h.finalize().to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let package = std::env::temp_dir().join(format!("coroq-build-key-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&package);
            let folder = package.join("shader-replace");
            std::fs::create_dir_all(folder.join("fast")).unwrap();
            let folder = Self(folder);
            folder.write("1111111111111111.compute.dxil", b"one");
            folder.write("1111111111111111.compute.views", b"k 0 0");
            folder.write("fast/2222222222222222.compute.dxil", b"two");
            folder
        }

        fn write(&self, name: &str, bytes: &[u8]) {
            std::fs::write(self.0.join(name), bytes).unwrap();
        }

        fn key(&self) -> String {
            of(&self.0).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    #[test]
    fn the_key_is_a_digest_that_stays_the_same_for_the_same_package() {
        let (a, b) = (Folder::new("same-a"), Folder::new("same-b"));
        let key = a.key();
        assert!(key.len() == 64 && key.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)), "{key}");
        assert_eq!(key, a.key());
        assert_eq!(key, b.key(), "the folder's place is no part of it");
    }

    #[test]
    fn a_replacement_changed_added_removed_or_moved_changes_the_key() {
        let folder = Folder::new("files");
        let first = folder.key();
        folder.write("fast/2222222222222222.compute.dxil", b"other");
        let changed = folder.key();
        folder.write("fast/2222222222222222.compute.dxil", b"two");
        assert_eq!(first, folder.key());
        folder.write("3333333333333333.compute.dxil", b"three");
        let added = folder.key();
        std::fs::remove_file(folder.0.join("3333333333333333.compute.dxil")).unwrap();
        std::fs::remove_file(folder.0.join("1111111111111111.compute.views")).unwrap();
        let removed = folder.key();
        folder.write("fast/1111111111111111.compute.views", b"k 0 0");
        let moved = folder.key();
        let mut all = vec![first, changed, added, removed, moved];
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 5);
    }

    #[test]
    fn the_switches_the_package_sets_change_the_key() {
        let folder = Folder::new("switches");
        let without = folder.key();
        folder.write("../engine-switches.txt", b"COROQ_AMD_ROOTS=0\n");
        let one = folder.key();
        folder.write("../engine-switches.txt", b"COROQ_AMD_ROOTS=0\nCOROQ_MESH_CONSERVATIVE=0\n");
        let two = folder.key();
        assert!(without != one && one != two && without != two);
    }

    #[test]
    fn no_key_without_the_replacement_shaders() {
        let folder = Folder::new("empty");
        std::fs::remove_dir_all(&folder.0).unwrap();
        assert!(of(&folder.0).is_err(), "no folder");
        std::fs::create_dir_all(&folder.0).unwrap();
        assert!(of(&folder.0).is_err(), "an empty folder");
    }

    #[test]
    fn each_part_of_the_build_counts() {
        let build = build();
        let files = vec![("1111111111111111.compute.dxil".to_owned(), b"one".to_vec())];
        let first = digest(&build, &files);
        let mut names: Vec<&str> = build.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), build.len());
        for index in 0..build.len() {
            assert!(!build[index].1.is_empty(), "{}", build[index].0);
            let mut other = build.clone();
            other[index].1[0] ^= 1;
            assert_ne!(first, digest(&other, &files), "{}", build[index].0);
            other.remove(index);
            assert_ne!(first, digest(&other, &files), "without {}", build[index].0);
        }
    }

    #[test]
    fn the_levers_of_the_pipelines_count_with_their_default_on_each_card() {
        for (switch, defaults) in [
            ("COROQ_MESH_CONSERVATIVE", ["amd: On", "(Rdna3, Off)"]),
            ("COROQ_ARC_TABLE_ATOMICS", ["intel: On", "nvidia: Off"]),
        ] {
            let said = LEVERS.iter().find(|lever| lever.switch() == switch).expect(switch).defaults();
            assert!(defaults.iter().all(|d| said.contains(d)), "{said}");
        }
    }
}
