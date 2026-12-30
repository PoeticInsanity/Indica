// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use coroq_shader::emit::{self, Vendor};

use super::super::host::mesh_fold;
use super::super::translator::Translator;
use super::super::{blobs, code_digest, created, generation, sampler_table, shader_cache, shader_replace};
use crate::host::vendor_profile::{self, Lever, Maker};

pub(super) const AMD_HOST: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/amd_host.rs"));

const PACKAGE_SWITCHES: &str = "engine-switches.txt";

const MAKERS: [Maker; 3] = [Maker::Nvidia, Maker::Amd, Maker::Intel];

const LEVERS: [Lever; 17] = [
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
    Lever::ArcWideForms,
    Lever::ArcLastWaits,
    Lever::ArcAnyWidth,
    Lever::MeshConservative,
    Lever::PrepPerExe,
];

const ONE_MAKERS_LEVERS: [(&str, Maker); 2] = [("COROQ_AMD_", Maker::Amd), ("COROQ_ARC_", Maker::Intel)];

struct Keys {
    every_card: String,
    by_maker: [(Maker, String); 3],
}

impl Keys {
    fn on(&self, maker: Maker) -> &str {
        self.by_maker.iter().find(|(of, _)| *of == maker).map_or(&self.every_card, |(_, key)| key)
    }
}

pub fn installed() -> Result<&'static str, &'static str> {
    let exact = exact()?;
    Ok(generation::package().map_or(exact, |package| package.base.as_str()))
}

pub fn exact() -> Result<&'static str, &'static str> {
    Ok(keys()?.every_card.as_str())
}

pub(super) fn installed_here() -> Result<&'static str, &'static str> {
    installed_on(here())
}

pub(super) fn exact_here() -> Result<&'static str, &'static str> {
    exact_on(here())
}

pub fn by_maker(exact: bool) -> Result<Vec<(&'static str, &'static str)>, &'static str> {
    let on: fn(Maker) -> _ = if exact { exact_on } else { installed_on };
    MAKERS.into_iter().map(|maker| Ok((maker.name(), on(maker)?))).collect()
}

fn here() -> Maker {
    Maker::of(vendor_profile::vendor())
}

fn exact_on(maker: Maker) -> Result<&'static str, &'static str> {
    Ok(keys()?.on(maker))
}

fn installed_on(maker: Maker) -> Result<&'static str, &'static str> {
    let exact = exact_on(maker)?;
    Ok(generation::package().map_or(exact, |package| package.base_on(maker.name())))
}

fn keys() -> Result<&'static Keys, &'static str> {
    static KEYS: OnceLock<Result<Keys, String>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let folder = shader_replace::folder()?;
        of(&folder).map_err(|e| {
            format!("the replacement shaders in {} or the {PACKAGE_SWITCHES} beside them do not read: {e}", folder.display())
        })
    })
    .as_ref()
    .map_err(String::as_str)
}

#[cfg(test)]
pub(in crate::pipeline) fn of_every_card(replacements: &Path) -> io::Result<String> {
    Ok(of(replacements)?.every_card)
}

fn of(replacements: &Path) -> io::Result<Keys> {
    let mut package = files(replacements)?;
    match std::fs::read(replacements.with_file_name(PACKAGE_SWITCHES)) {
        Ok(switches) => package.push((format!("../{PACKAGE_SWITCHES}"), switches)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let package = digest(package.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())));
    let key = |maker| {
        let build = build(maker);
        let parts = build.iter().map(|(name, part)| (*name, part.as_slice()));
        digest(parts.chain([("package", package.as_bytes().as_slice())])).to_hex().to_string()
    };
    Ok(Keys { every_card: key(None), by_maker: MAKERS.map(|maker| (maker, key(Some(maker)))) })
}

fn levers(maker: Option<Maker>) -> String {
    let Some(maker) = maker else {
        return LEVERS.map(|lever| lever.defaults()).join("\n");
    };
    let its = |lever: &Lever| {
        let one = ONE_MAKERS_LEVERS.iter().find(|(names, _)| lever.switch().starts_with(names));
        one.is_none_or(|(_, of)| *of == maker)
    };
    let defaults: Vec<String> = LEVERS.into_iter().filter(its).map(|lever| lever.defaults_on(maker)).collect();
    defaults.join("\n")
}

fn lists(maker: Maker) -> &'static [u8; 32] {
    emit::key::lists(match maker {
        Maker::Nvidia => Vendor::Nvidia,
        Maker::Amd => Vendor::Amd,
        Maker::Intel => Vendor::Intel,
        Maker::Other => Vendor::Other,
    })
}

fn build(maker: Option<Maker>) -> Vec<(&'static str, Vec<u8>)> {
    let mut kernels = blake3::Hasher::new();
    shader_replace::wave64::feed_build(&mut kernels);
    let mut parts = match maker {
        None => vec![
            ("translation sources", shader_cache::sources_digest().into()),
            ("lists by program", MAKERS.map(|maker| *lists(maker)).concat()),
        ],
        Some(maker) => vec![
            ("maker", maker.name().into()),
            ("translation", Translator::Current.identity_on(maker).to_vec()),
            ("lists by program", lists(maker).to_vec()),
            ("emulated forms", emit::emulated::sources().to_vec()),
            ("folded mesh forms", emit::mesh_fold::sources().to_vec()),
        ],
    };
    if maker.is_none_or(|maker| maker == Maker::Amd) {
        parts.push(("choice of the AMD forms", code_digest::AMD_FORMS.to_vec()));
        parts.push(("pipeline host with the AMD roots", AMD_HOST.to_vec()));
    }
    if maker.is_none_or(|maker| maker == Maker::Intel) {
        parts.push(("choice of the Intel forms", code_digest::INTEL_FORMS.to_vec()));
    }
    parts.extend([
        ("choice of the translator", code_digest::TRANSLATOR.to_vec()),
        ("translation cache", code_digest::SHADER_CACHE.to_vec()),
        ("next translator", Translator::Next.identity().to_vec()),
        ("pipeline host", code_digest::PIPELINE_HOST.to_vec()),
        ("emulated host", code_digest::EMULATED.to_vec()),
        ("pipeline path", code_digest::PIPELINE_PATH.to_vec()),
        ("folded mesh pipelines", mesh_fold::CODE.to_vec()),
        ("sampler table", sampler_table::version().into()),
        ("sampler table code", code_digest::SAMPLER_TABLE.to_vec()),
        ("sampler order code", code_digest::SAMPLER_ORDER.to_vec()),
        ("compiled kernels", kernels.finalize().as_bytes().to_vec()),
        ("levers by card", levers(maker).into_bytes()),
        ("translation format", emit::key::BODY_FORMAT.to_le_bytes().to_vec()),
        ("blob format", blobs::TAG.to_vec()),
        ("recorded pipelines", created::TAG.to_vec()),
        ("recorded shaders", coroq_base::store::CONTAINERS_TAG.to_vec()),
        ("shared store", coroq_base::store::MARKER_VERSION.to_le_bytes().to_vec()),
        ("packfile", coroq_pipeline::packfile::FORMAT_VERSION.to_le_bytes().to_vec()),
    ]);
    parts
}

pub(super) fn files(folder: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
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

fn digest<'a>(parts: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> blake3::Hash {
    let mut h = blake3::Hasher::new();
    h.update(b"coroq prepared shaders and pipelines\0");
    for (name, bytes) in parts {
        for field in [name.as_bytes(), bytes] {
            h.update(&(field.len() as u64).to_le_bytes());
            h.update(field);
        }
    }
    h.finalize()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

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

        fn keys(&self) -> [String; 4] {
            let Keys { every_card, by_maker } = of(&self.0).unwrap();
            let [nvidia, amd, intel] = by_maker.map(|(_, key)| key);
            [every_card, nvidia, amd, intel]
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    fn all_apart(keys: &[[String; 4]]) -> bool {
        let all: HashSet<&String> = keys.iter().flatten().collect();
        all.len() == 4 * keys.len()
    }

    #[test]
    fn the_key_is_a_digest_that_stays_the_same_for_the_same_package() {
        let (a, b) = (Folder::new("same-a"), Folder::new("same-b"));
        let keys = a.keys();
        for key in &keys {
            assert!(key.len() == 64 && key.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)), "{key}");
        }
        assert!(all_apart(std::slice::from_ref(&keys)));
        assert_eq!(keys, a.keys());
        assert_eq!(keys, b.keys(), "the folder's place is no part of it");
    }

    #[test]
    fn a_replacement_changed_added_removed_or_moved_changes_the_key() {
        let folder = Folder::new("files");
        let first = folder.keys();
        folder.write("fast/2222222222222222.compute.dxil", b"other");
        let changed = folder.keys();
        folder.write("fast/2222222222222222.compute.dxil", b"two");
        assert_eq!(first, folder.keys());
        folder.write("3333333333333333.compute.dxil", b"three");
        let added = folder.keys();
        std::fs::remove_file(folder.0.join("3333333333333333.compute.dxil")).unwrap();
        std::fs::remove_file(folder.0.join("1111111111111111.compute.views")).unwrap();
        let removed = folder.keys();
        folder.write("fast/1111111111111111.compute.views", b"k 0 0");
        let moved = folder.keys();
        assert!(all_apart(&[first, changed, added, removed, moved]));
    }

    #[test]
    fn the_switches_the_package_sets_change_the_key() {
        let folder = Folder::new("switches");
        let without = folder.keys();
        folder.write("../engine-switches.txt", b"COROQ_AMD_ROOTS=0\n");
        let one = folder.keys();
        folder.write("../engine-switches.txt", b"COROQ_AMD_ROOTS=0\nCOROQ_MESH_CONSERVATIVE=0\n");
        let two = folder.keys();
        assert!(all_apart(&[without, one, two]));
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
        let key = |build: &[(&'static str, Vec<u8>)]| digest(build.iter().map(|(name, part)| (*name, part.as_slice())));
        for maker in [None].into_iter().chain(MAKERS.map(Some)) {
            let build = build(maker);
            let first = key(&build);
            let names: HashSet<&str> = build.iter().map(|(name, _)| *name).collect();
            assert_eq!(names.len(), build.len());
            for index in 0..build.len() {
                assert!(!build[index].1.is_empty(), "{}", build[index].0);
                let mut other = build.clone();
                other[index].1[0] ^= 1;
                assert_ne!(first, key(&other), "{}", build[index].0);
                other.remove(index);
                assert_ne!(first, key(&other), "without {}", build[index].0);
            }
        }
    }

    #[test]
    fn the_code_of_one_makers_cards_counts_in_the_key_of_those_cards_alone() {
        let counted = |digest: &[u8]| MAKERS.map(|maker| build(Some(maker)).iter().any(|(_, part)| part == digest));
        assert_eq!(counted(coroq_shader::sources()), [true, false, false]);
        for amd in [emit::amd_sources(), &AMD_HOST, &code_digest::AMD_FORMS] {
            assert_eq!(counted(amd), [false, true, false]);
        }
        for intel in [emit::intel_sources(), &code_digest::INTEL_FORMS] {
            assert_eq!(counted(intel), [false, false, true]);
        }
        assert_eq!(counted(shader_cache::sources_digest().as_bytes()), [false; 3], "every line of the translator");
        for (at, maker) in MAKERS.into_iter().enumerate() {
            assert_eq!(counted(lists(maker)), [0, 1, 2].map(|of| of == at), "{}", maker.name());
        }
        for everyones in [&code_digest::PIPELINE_HOST, &code_digest::TRANSLATOR, &code_digest::SHADER_CACHE] {
            assert_eq!(counted(everyones), [true; 3]);
        }
        let format = &emit::key::BODY_FORMAT.to_le_bytes();
        assert_eq!(counted(format), [true; 3], "another format of the translations has every one of them made again");
    }

    #[test]
    fn the_makers_have_the_names_the_kept_versions_are_read_with() {
        assert_eq!(MAKERS.map(Maker::name), emit::key::MAKERS);
    }

    #[test]
    fn a_lever_of_one_makers_cards_counts_in_the_key_of_those_cards_alone() {
        let [nvidia, amd, intel] = MAKERS.map(|maker| levers(Some(maker)));
        assert!(!nvidia.contains("COROQ_AMD_") && !nvidia.contains("COROQ_ARC_") && nvidia.contains("COROQ_PREP_PER_EXE On"));
        assert!(amd.contains("COROQ_AMD_ROOTS On") && !amd.contains("COROQ_ARC_") && amd.contains("(Rdna3, Off)"), "{amd}");
        assert!(intel.contains("COROQ_ARC_TABLE_ATOMICS On") && !intel.contains("COROQ_AMD_") && !intel.contains("Rdna3"), "{intel}");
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
