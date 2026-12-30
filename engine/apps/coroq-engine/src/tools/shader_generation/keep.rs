// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use coroq_hle::modules::graphics::d3d12x::offline::facts::{self, Choice};
use coroq_hle::modules::graphics::d3d12x::shader_cache::{self, TranslationProfile};
use coroq_shader::emit::key;

use super::names::{Lists, Named};
use super::renewed::List;
use super::version::{Form, Version, direct, vendor_of, views};
use super::{Part, Run, by_hand, of_this_engine, read};
use crate::tools::translate::digests::{SHARES, sidecar};
use crate::tools::translate::every_core;

const FACTS: &str = "facts.txt";
const FILES: &str = "shader-replace";
const NAMES: &str = "names";
const TRANSLATIONS: &str = "translations";
const ONE_IN: u64 = 16;

pub(super) struct Kept<'a>(pub &'a Path);

impl Kept<'_> {
    pub fn version(&self) -> Result<Version> {
        Version::read(&self.0.join(FACTS))
    }

    pub fn files(&self) -> PathBuf {
        self.0.join(FILES)
    }

    pub fn by_hand(&self) -> PathBuf {
        self.0.join("by-hand")
    }

    pub fn translations(&self) -> PathBuf {
        self.0.join(TRANSLATIONS)
    }

    pub fn lists(&self) -> PathBuf {
        self.0.join("lists")
    }

    pub fn names(&self, form: &Form) -> PathBuf {
        self.0.join(NAMES).join(format!("{}.txt", form_name(&form.profile, form.direct)))
    }

    pub fn wanted(&self) -> PathBuf {
        self.0.join("wanted.txt")
    }
}

pub(super) fn wanted(versions: &[&Version], renewed: &List, profile: &str) -> Result<BTreeSet<String>> {
    let vendor = vendor_of(profile)?;
    let not_the_titles = versions.iter().flat_map(|version| &version.replaced(vendor) | &version.of_our_own(vendor));
    Ok(not_the_titles.chain(renewed.of(profile)?).map(|program| format!("{program:016x}")).collect())
}

fn form_name(profile: &str, direct: bool) -> String {
    format!("{profile}-{}", views(direct))
}

pub(super) fn translations_of(folder: &Path, profile: &str, direct: bool) -> Vec<PathBuf> {
    (0..SHARES).map(|share| folder.join(format!("{}-{share}.tsv", form_name(profile, direct)))).collect()
}

struct Clock {
    began: Instant,
    minutes: Option<f32>,
    left: usize,
}

impl Clock {
    fn of(run: &Run) -> Clock {
        Clock { began: Instant::now(), minutes: run.minutes, left: 0 }
    }

    fn part(&mut self, make: impl FnOnce() -> Result<()>) -> Result<()> {
        if self.minutes.is_some_and(|minutes| self.began.elapsed().as_secs_f32() > 60.0 * minutes) {
            self.left += 1;
            return Ok(());
        }
        make()
    }

    fn end(self) -> Result<()> {
        println!("{}", if self.left == 0 { "whole".to_owned() } else { format!("{} parts left: ask again", self.left) });
        Ok(())
    }
}

pub(super) fn keep(paths: &[PathBuf], caches: &[PathBuf], renewed: &List, run: &Run) -> Result<()> {
    let (out, jobs, mut clock) = (run.out.as_path(), run.jobs.unwrap_or_else(every_core), Clock::of(run));
    coroq_base::ensure_outside_repo(out)?;
    let kept = Kept(out);
    std::fs::create_dir_all(out.join(NAMES)).with_context(|| format!("making {}", out.display()))?;
    let key = facts::key().map_err(anyhow::Error::msg)?;
    let at = out.join(FACTS);
    if !at.is_file() {
        put(&at, &of_this_engine(paths, jobs, true)?.text())?;
    }
    let version = kept.version()?;
    ensure!(version.key == key, "{} is of another version", at.display());
    eprintln!("{}: shader key {key}, {} forms, {} ranges of cards", at.display(), version.forms.len(), version.cards.len());
    let folder = facts::folder().map_err(anyhow::Error::msg)?;
    for (name, digest) in &version.package {
        let bytes = read(&folder.join(name))?;
        ensure!(blake3::hash(&bytes).as_bytes() == digest, "{name} moved meanwhile");
        place(&kept.files().join(name), &bytes)?;
    }
    of_our_own(&kept, &version)?;
    let mut left = Vec::new();
    for form in &version.forms {
        let named = Named::read(&kept.names(form)).ok().filter(|named| named.key == key);
        let mut programs = wanted(&[&version], renewed, &form.profile)?;
        programs.retain(|program| !named.as_ref().is_some_and(|named| named.programs.contains(program)));
        if named.is_none() || !programs.is_empty() {
            left.push((form, named, programs));
        }
    }
    if !left.is_empty() {
        let lists = Lists::copied(caches, &kept.lists())?;
        for (form, named, programs) in left {
            clock.part(|| {
                let profile = TranslationProfile::parse(&form.profile).context("unknown translation profile")?;
                let one_in = named.is_none().then_some(ONE_IN);
                let choice = Choice { signature: form.signature, one_in, programs: programs.iter().cloned().collect(), ..Choice::default() };
                let names = lists.names(Part::of(profile, form.direct, false, jobs), &choice, &[])?;
                eprintln!("{} {}: {} pipelines named", form.profile, views(form.direct), names.len());
                let mut named = named.unwrap_or_else(|| Named { key: key.clone(), ..Named::default() });
                named.names.extend(names);
                named.programs.extend(programs);
                put(&kept.names(form), &named.text())
            })?;
        }
    }
    let tables = key::manifest().filter(|tables| tables.sources == version.sources);
    for form in &version.forms {
        if !tables.is_some_and(|tables| tables.profiles.iter().any(|profile| profile.signature == form.signature)) {
            let profile = TranslationProfile::parse(&form.profile).context("unknown translation profile")?;
            translated(&mut clock, &kept.translations(), &Part { paths: paths.to_vec(), ..Part::of(profile, form.direct, false, jobs) })?;
        }
    }
    clock.end()
}

fn of_our_own(kept: &Kept<'_>, version: &Version) -> Result<()> {
    ensure!(version.by_hand == by_hand()?, "{FACTS} is of an engine with other programs of our own");
    let vendors: BTreeSet<u32> = version.by_hand.iter().map(|ours| ours.vendor).collect();
    for facts::ByHand { program, without, code, lists, .. } in vendors.into_iter().flat_map(facts::by_hand) {
        let folder = kept.by_hand();
        let of_the_form = without.map_or_else(|| folder.clone(), |switch| folder.join("cut").join(switch));
        place(&of_the_form.join(format!("{program}.compute.dxil")), code)?;
        for (kind, list) in ["cbvs", "srvs", "tsrvs", "tuavs"].into_iter().zip(lists) {
            place(&folder.join(format!("{program}.compute.{kind}")), list.as_bytes())?;
        }
    }
    Ok(())
}

pub(super) fn place(to: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(to.parent().context("a file without a folder")?)?;
    std::fs::write(to, bytes).with_context(|| format!("writing {}", to.display()))
}

pub(super) fn measure(paths: &[PathBuf], run: &Run) -> Result<()> {
    coroq_base::ensure_outside_repo(&run.out)?;
    let (jobs, mut clock) = (run.jobs.unwrap_or_else(every_core), Clock::of(run));
    for profile in TranslationProfile::ALL {
        for direct in [true, false] {
            let part = Part { paths: paths.to_vec(), as_before: true, ..Part::of(profile, direct, false, jobs) };
            translated(&mut clock, &run.out, &part)?;
        }
    }
    clock.end()
}

fn translated(clock: &mut Clock, out: &Path, part: &Part) -> Result<()> {
    for (share, to) in (0..SHARES).zip(translations_of(out, &part.profile, direct(&part.views)?)) {
        if !measured(&to, shader_cache::sources_digest()) {
            clock.part(|| measured_now(out, &to, Part { share: Some(share), ..part.clone() }))?;
        }
    }
    Ok(())
}

fn measured_now(out: &Path, to: &Path, part: Part) -> Result<()> {
    let fresh = out.join("part");
    std::fs::create_dir_all(&fresh).with_context(|| format!("making {}", fresh.display()))?;
    let at = fresh.join(to.file_name().context("a measurement without a name")?);
    Part { digests: Some(at.clone()), ..part }.asked_apart(&[])?;
    for suffix in [".facts", ".meta", ""] {
        std::fs::rename(sidecar(&at, suffix), sidecar(to, suffix))?;
    }
    std::fs::remove_dir(&fresh)?;
    eprintln!("{}: measured", to.display());
    Ok(())
}

fn measured(file: &Path, sources: &str) -> bool {
    let meta = std::fs::read_to_string(sidecar(file, ".meta")).unwrap_or_default();
    file.is_file() && meta.lines().any(|line| line.strip_prefix("sources=") == Some(sources))
}

fn put(at: &Path, text: &str) -> Result<()> {
    let written = at.with_extension("new");
    std::fs::write(&written, text).with_context(|| format!("writing {}", written.display()))?;
    std::fs::rename(&written, at).with_context(|| format!("writing {}", at.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_measurement_is_done_once_for_the_same_sources() {
        let folder = std::env::temp_dir().join(format!("coroq-measured-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let files = translations_of(&folder, "nvidia", false);
        let file = files[1].clone();
        assert!(files.len() == usize::from(SHARES) && file.ends_with("nvidia-lists-1.tsv") && !measured(&file, "abc"));
        std::fs::write(sidecar(&file, ".meta"), "jobs=4\nsources=abc\n").unwrap();
        assert!(!measured(&file, "abc"), "cut short");
        put(&file, "rows").unwrap();
        assert!(measured(&file, "abc") && !measured(&file, "ab"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_programs_of_our_own_are_kept_as_this_engine_runs_them() {
        let folder = std::env::temp_dir().join(format!("coroq-by-hand-{}", std::process::id()));
        let kept = Kept(&folder);
        let mut version = Version { by_hand: by_hand().unwrap(), ..Version::default() };
        of_our_own(&kept, &version).unwrap();
        assert!(version.by_hand.iter().filter(|ours| ours.without.is_none()).count() > 1);
        let unasked = version.by_hand.iter().filter(|ours| ours.unasked).map(|ours| (ours.vendor, ours.program, ours.without.as_deref()));
        let precise = "COROQ_BY_HAND_PRECISE";
        let on_a_radeon = [
            (0x940c_2635_dc13_12f4, precise),
            (0x34fb_51b8_a031_2e82, "COROQ_GI_DISOCCLUSION_FILL+COROQ_BY_HAND_PRECISE"),
            (0xf0c9_1b4d_2578_f5bf, precise),
            (0x8cb2_7ccf_2d50_c606, precise),
            (0xcf7a_9d32_8289_d2a8, precise),
            (0x191e_caed_66ee_a3b1, precise),
            (0x5772_4872_8544_d74b, precise),
            (0x3811_b073_4e38_9cd6, precise),
            (0x5964_b734_c70b_91eb, precise),
            (0x7842_e2ce_8ccd_9280, precise),
            (0x5e3d_d99e_0f06_7aee, precise),
            (0xbc6c_a78d_5425_c179, precise),
        ];
        let radeon = vendor_of("amd-rdna2").unwrap();
        let without = on_a_radeon.map(|(program, switch)| (radeon, program, Some(switch)));
        assert_eq!(Vec::from_iter(unasked), without, "what a Radeon runs without its switch");
        for ours in &version.by_hand {
            let name = format!("{:016x}.compute", ours.program);
            let code = ours.without.as_ref().map_or_else(|| format!("{name}.dxil"), |switch| format!("cut/{switch}/{name}.dxil"));
            let lists = ["cbvs", "srvs", "tsrvs", "tuavs"].map(|list| format!("{name}.{list}"));
            let mut digest = blake3::Hasher::new();
            for file in [code].iter().chain(&lists) {
                let part = read(&kept.by_hand().join(file)).unwrap();
                digest.update(&(part.len() as u64).to_le_bytes()).update(&part);
            }
            assert_eq!(*digest.finalize().as_bytes(), ours.digest, "{name} {:?}", ours.without);
        }
        let list = folder.join("nothing-renewed.txt");
        std::fs::write(&list, "").unwrap();
        let named = wanted(&[&version], &List::read(Some(&list)).unwrap(), "nvidia").unwrap();
        let ours = version.of_our_own(vendor_of("nvidia").unwrap());
        assert!(ours.len() > 1 && ours.iter().all(|ours| named.contains(&format!("{ours:016x}"))), "their pipelines have names");
        version.by_hand[0].digest[0] ^= 1;
        assert!(of_our_own(&kept, &version).is_err(), "another engine with the same key");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
