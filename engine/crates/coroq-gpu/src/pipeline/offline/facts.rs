// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod kept;
mod names;

use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use coroq_shader::emit::{self, Vendor, key};

use super::super::host::mesh_fold;
use super::super::make::by_hand;
use super::super::shader_cache::{self, TranslationProfile};
use super::super::{code_digest, shader_replace, translator};
use super::build_key;
use crate::host::adapter;
use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};

pub use super::super::generation::Cards;
pub use super::super::make::by_hand::Form as ByHand;
pub use names::{Choice, Names, of_pipelines};

pub type Digest = [u8; 32];

pub const BY_CORES: bool = true;

const VIEWS: &str = "COROQ_PROMOTE_BINDINGS";
const NO_CARD: &[u8] = b"no card";
const LAST_DEVICE: u32 = 0xFFFF;
const SHARE: u32 = 0x1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub signature: [u8; 16],
    pub source: Digest,
    pub amd: u8,
    pub context: String,
    pub files: Vec<(String, Digest)>,
    pub left: Vec<String>,
}

pub fn stand_in(program: &str, profile: TranslationProfile, direct: bool, device: u32) -> Result<(), String> {
    settle(program, profile, direct, device)?;
    shader_cache::stand_in_for(profile).map_err(str::to_owned)
}

pub fn stand_in_on_the_device(program: &str, profile: TranslationProfile, direct: bool, device: u32) -> Result<(), String> {
    settle(program, profile, direct, device)?;
    profile.fixture().publish();
    if crate::host::host().is_none() {
        return Err(crate::host::host_error().map_or("no device".into(), |(_, message)| format!("no device: {message}")));
    }
    crate::raytracing::structures::queries();
    profile.fixture().publish();
    shader_cache::stand_in_views();
    Ok(())
}

fn settle(program: &str, profile: TranslationProfile, direct: bool, device: u32) -> Result<(), String> {
    if std::env::var_os(VIEWS).is_some() {
        return Err(format!("unexpected {VIEWS}"));
    }
    unsafe { std::env::set_var(VIEWS, if direct { "1" } else { "0" }) };
    let settled = emit::global_promote_bindings_enabled();
    unsafe { std::env::remove_var(VIEWS) };
    if settled != direct || !adapter::stand_in((profile.fixture().vendor_id, device)) || !super::program::stand_in(program) {
        return Err("a card, its way to the views or the program was settled before".into());
    }
    Ok(())
}

pub fn of_this_engine() -> Result<Facts, String> {
    let settings = key::effective_settings();
    if settings.custom() {
        return Err("switches of the shaders are set".into());
    }
    shader_replace::open()?;
    let folder = folder()?;
    let mut paths = installed(&folder)?;
    shader_replace::select_forms(&folder, &mut paths);
    let files = paths.iter().map(|path| Ok((name(&folder, path), digest(path)?))).collect::<Result<Vec<_>, String>>()?;
    let source = *shader_cache::build();
    Ok(Facts {
        signature: key::signature_of(&settings),
        source,
        amd: emit::amd_profile().key(),
        context: super::context_with(NO_CARD, None, &source).ok_or("no context")?,
        left: left(&files),
        files,
    })
}

pub fn key() -> Result<String, String> {
    super::exact_key().map(str::to_owned).map_err(str::to_owned)
}

pub fn key_by_maker() -> Result<Vec<(String, String)>, String> {
    let keys = super::keys_by_maker(true)?;
    Ok(keys.into_iter().map(|(maker, key)| (maker.to_owned(), key.to_owned())).collect())
}

pub fn tables() -> Option<String> {
    key::manifest().map(|tables| tables.sources.clone())
}

pub fn rules(container: &[u8]) -> Digest {
    translator::chosen().rules_for(container)
}

pub fn switches() -> Vec<&'static str> {
    translator::chosen().switches().to_vec()
}

pub fn digests() -> Vec<(&'static str, Digest)> {
    let mut kernels = blake3::Hasher::new();
    shader_replace::wave64::feed_build(&mut kernels);
    vec![
        ("amd-forms", *emit::amd_sources()),
        ("amd-roots", build_key::AMD_HOST),
        ("emulated-forms", *emit::emulated::sources()),
        ("emulated-host", code_digest::EMULATED),
        ("folded-mesh-forms", *emit::mesh_fold::sources()),
        ("folded-mesh-host", mesh_fold::CODE),
        ("pipeline-host", code_digest::PIPELINE_HOST),
        ("pipeline-path", code_digest::PIPELINE_PATH),
        ("sampler-order", code_digest::SAMPLER_ORDER),
        ("sampler-table", code_digest::SAMPLER_TABLE),
        ("lists-amd", *emit::key::lists(Vendor::Amd)),
        ("lists-intel", *emit::key::lists(Vendor::Intel)),
        ("lists-nvidia", *emit::key::lists(Vendor::Nvidia)),
        (KERNELS, *kernels.finalize().as_bytes()),
    ]
}

pub const LISTS: &str = "lists-";
pub const KERNELS: &str = "compiled-kernels";

pub fn by_hand(vendor: u32) -> Vec<ByHand> {
    by_hand::of_the_cards_of(vendor).collect()
}

pub fn folder() -> Result<PathBuf, String> {
    shader_replace::folder()
}

pub fn files_of(folder: &Path) -> Result<Vec<(String, Digest)>, String> {
    let files = build_key::files(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(files.into_iter().map(|(name, bytes)| (name, *blake3::hash(&bytes).as_bytes())).collect())
}

pub fn cards() -> Result<Vec<(u32, RangeInclusive<u32>)>, String> {
    let folder = folder()?;
    let paths = installed(&folder)?;
    let no_cut_forms = folder.join("no cut forms");
    let mut cards = Vec::new();
    for vendor in [NVIDIA, AMD, INTEL] {
        let found = ranges(|device| {
            let mut paths = paths.clone();
            shader_replace::select_forms_for(&no_cut_forms, &mut paths, |_| None, (vendor, device));
            paths
        });
        cards.extend(found.into_iter().map(|devices| (vendor, devices)));
    }
    Ok(cards)
}

fn ranges<T: PartialEq + Send>(of: impl Fn(u32) -> T + Sync) -> Vec<RangeInclusive<u32>> {
    let of = &of;
    let runs = |first: u32| {
        let mut runs = Vec::new();
        for device in first..first + SHARE {
            let files = of(device);
            if runs.last().is_none_or(|(_, held)| *held != files) {
                runs.push((device, files));
            }
        }
        runs
    };
    let mut runs: Vec<(u32, T)> = std::thread::scope(|scope| {
        let shares: Vec<_> = (0..=LAST_DEVICE).step_by(SHARE as usize).map(|first| scope.spawn(move || runs(first))).collect();
        shares.into_iter().flat_map(|share| share.join().expect("the files of a card")).collect()
    });
    runs.dedup_by(|next, before| next.1 == before.1);
    let ends = runs.iter().skip(1).map(|(first, _)| first - 1).chain([LAST_DEVICE]);
    runs.iter().zip(ends).map(|((first, _), last)| *first..=last).collect()
}

fn installed(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = folder.read_dir().map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| path.is_file()).collect();
    paths.sort();
    Ok(paths)
}

fn name(folder: &Path, path: &Path) -> String {
    path.strip_prefix(folder).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn digest(path: &Path) -> Result<Digest, String> {
    Ok(*blake3::hash(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?).as_bytes())
}

fn left(files: &[(String, Digest)]) -> Vec<String> {
    let programs: BTreeSet<(&str, &str)> = files
        .iter()
        .map(|(path, _)| path.rsplit_once('/').map_or(path.as_str(), |(_, name)| name))
        .filter(|name| !shader_replace::retired(name))
        .filter_map(|name| {
            let mut words = name.split('.');
            Some((words.next().filter(|hash| hash.len() == 16)?, words.next()?))
        })
        .collect();
    let ran = |(hash, stage): &(&str, &str)| shader_replace::stands_in(hash, stage);
    programs.iter().filter(|program| !ran(program)).map(|(hash, _)| (*hash).to_owned()).collect()
}

#[cfg(test)]
mod tests;
