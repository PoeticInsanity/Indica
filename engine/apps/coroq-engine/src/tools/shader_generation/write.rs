// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod proof;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use coroq_hle::modules::graphics::d3d12x::offline::facts::kept::{self, FILE, Package, SWITCH};
use coroq_hle::modules::graphics::d3d12x::offline::facts::{self, Cards, Choice, Digest, KERNELS, LISTS};
use coroq_hle::modules::graphics::d3d12x::shader_cache::{self, Form as Shape, TranslationProfile};
use coroq_shader::emit::was;
use coroq_shader::{HwStage, emit::key};

use super::keep::{Kept, place, wanted};
use super::names::{Lists, Named, difference};
use super::renewed::List;
use super::version::{Form, Rules, Version, last, vendor_of, views};
use super::{AT_ONCE, Part, all, of_this_engine, programs, read, stands_for};

const BEFORE: &str = "before";
const NEVER_PLAYED_AGAIN: [&str; 2] = ["fast/", "raw/"];
const MOST_UNLIKE: usize = 64;
const KEPT: (&str, &str) = (SWITCH, "1");

#[derive(clap::Args)]
pub(crate) struct Asked {
    paths: Vec<PathBuf>,
    #[arg(help = "The folder `shader-generation keep` wrote for the version kept")]
    #[arg(long)]
    kept: PathBuf,
    #[arg(help = "The programs made again, a line each: `<program> [<profile> ...]` (by default, this engine's own list)")]
    #[arg(long)]
    renewed: Option<PathBuf>,
    #[arg(help = "The folder `shader-generation measure` wrote with this engine: a form without its measurement, or one of \
        whose pipelines has another name than in the version kept, is left out, and its players make every program again")]
    #[arg(long)]
    measured: Option<PathBuf>,
    #[arg(help = "The launcher's folders of shaders that `shader-generation keep` was given")]
    #[arg(long, requires = "measured")]
    cache: Vec<PathBuf>,
    #[arg(help = "Every form without a proof: for a trial, never for a release")]
    #[arg(long, hide = true, conflicts_with = "measured")]
    unproven: bool,
    #[arg(help = "How many threads work in all (by default, one per logical core)")]
    #[arg(long)]
    jobs: Option<usize>,
}

pub(super) fn run(asked: Asked) -> Result<()> {
    ensure!(asked.unproven || asked.measured.is_some(), "no proof: a release needs --measured");
    let kept_there = Kept(&asked.kept);
    let base = kept_there.version()?;
    let renewed = List::read(asked.renewed.as_deref())?;
    let folder = facts::folder().map_err(anyhow::Error::msg)?;
    let at = folder.with_file_name(FILE);
    let _ = std::fs::remove_file(&at);
    let paths = programs::title_files(asked.paths)?;
    let jobs = asked.jobs.unwrap_or_else(crate::tools::translate::every_core);
    let brought = bring_back(&base, &kept_there.files(), &folder)?;
    let own = of_this_engine(&paths, jobs, false)?;
    let mut package = begun(&base, &own)?;
    if asked.measured.is_some() {
        every_one_named(&kept_there, &base, &own, &renewed)?;
    }
    for then in &base.forms {
        let name = format!("{} {}", then.profile, views(then.direct));
        let now = own.form(&then.profile, then.direct).with_context(|| format!("{name}: no such form in this engine"))?;
        let mut again = renewed.of(&then.profile)?;
        if let Some(measured) = &asked.measured {
            let Some(unlike) = proof::unlike(&base, then, &own, now, measured, &kept_there.translations())? else {
                eprintln!("{name}: NOT PROVEN, its players make every program again");
                continue;
            };
            let more: BTreeSet<u64> = unlike.difference(&again).copied().collect();
            ensure!(more.len() <= MOST_UNLIKE, "{name}: {} programs are not translated as before", more.len());
            for program in &more {
                eprintln!("{name}: {program:016x} is not translated as before: made again too");
            }
            again.extend(more);
        }
        package.forms.push(kept::Form {
            signature: now.signature,
            was: then.signature,
            source: then.source,
            amd: then.amd,
            rules: HashMap::new(),
            renewed: again.into_iter().map(|program| (program, 1)).collect(),
        });
    }
    ensure!(!package.forms.is_empty(), "no form is proven");
    let settled = settle(&at, &base, &own, &mut package, &paths, jobs).and_then(|()| match asked.unproven {
        true => Ok(()),
        false => named_as_before(&at, &base, &mut package, &kept_there, &asked.cache, jobs),
    });
    if settled.is_err() {
        let _ = std::fs::remove_file(&at);
    }
    settled?;
    say_the_others(&base, &own, &package, &renewed);
    eprintln!("{}: {} forms, {brought} files of the version kept in {}", at.display(), package.forms.len(), folder.join(BEFORE).display());
    Ok(())
}

fn every_one_named(kept: &Kept<'_>, base: &Version, own: &Version, renewed: &List) -> Result<()> {
    let (mut list, mut unnamed) = (BTreeMap::<String, BTreeSet<&str>>::new(), BTreeSet::new());
    for then in &base.forms {
        let named = Named::read(&kept.names(then))?;
        for program in wanted(&[base, own], renewed, &then.profile)? {
            if !named.programs.contains(&program) {
                unnamed.insert(program.clone());
            }
            list.entry(program).or_default().insert(&then.profile);
        }
    }
    if unnamed.is_empty() {
        return Ok(());
    }
    let at = kept.wanted();
    let line = |(program, profiles): (&String, &BTreeSet<&str>)| format!("{program} {}\n", Vec::from_iter(profiles.iter().copied()).join(" "));
    std::fs::write(&at, list.iter().map(line).collect::<String>()).with_context(|| format!("writing {}", at.display()))?;
    bail!(
        "programs made again or replaced whose pipelines are not named for the version kept: {}. Ask that version's \
         `shader-generation keep` again, with --renewed {}",
        unnamed.len(),
        at.display()
    )
}

fn settle(at: &Path, base: &Version, own: &Version, package: &mut Package, paths: &[PathBuf], jobs: usize) -> Result<()> {
    put(at, package)?;
    let answers = kept_answers(base, package, paths, jobs)?;
    for (form, answer) in package.forms.iter_mut().zip(answers) {
        let then = base.forms.iter().find(|then| then.signature == form.was).context("a form without its version")?;
        if let Some(program) = form.renewed.keys().find(|program| !answer.made.contains_key(program)) {
            bail!("{program:016x} is no program of the title");
        }
        form.rules = then.rules.unlike(&answer.rules)?.into_iter().collect();
        form.renewed = revisions(base, own, then, &answer)?;
        eprintln!(
            "{} {}: {} programs made again, {} under other rules before",
            then.profile,
            views(then.direct),
            form.renewed.len(),
            form.rules.len()
        );
    }
    put(at, package)?;
    if package.forms.iter().any(|form| !form.rules.is_empty()) {
        for (form, answer) in package.forms.iter().zip(kept_answers(base, package, paths, jobs)?) {
            let then = base.forms.iter().find(|then| then.signature == form.was).context("a form without its version")?;
            ensure!(then.rules.unlike(&answer.rules)?.is_empty(), "{}: the rules are not those of the version kept", then.profile);
        }
    }
    ensure!(own.key == package.here && printed_key(&["--exact"])? == own.key, "a file moved while the package was made");
    ensure!(printed_key(&[])? == base.key, "the key printed is not the one of the version kept");
    for line in printed_key(&["--by-maker"])?.lines() {
        let its = line.split_once(' ').is_some_and(|(maker, key)| package.base_on(maker) == key);
        ensure!(its, "{line}: not the key of the version kept on these cards");
    }
    Ok(())
}

fn named_as_before(at: &Path, base: &Version, package: &mut Package, kept: &Kept<'_>, caches: &[PathBuf], jobs: usize) -> Result<()> {
    let lists = Lists::copied(caches, &kept.lists())?;
    let mut proven = Vec::new();
    for form in std::mem::take(&mut package.forms) {
        let then = base.forms.iter().find(|then| then.signature == form.was).context("a form without its version")?;
        let name = format!("{} {}", then.profile, views(then.direct));
        let before = Named::read(&kept.names(then))?;
        ensure!(before.key == base.key, "{name}: the names are those of another version");
        let profile = TranslationProfile::parse(&then.profile).context("unknown translation profile")?;
        let same = Choice { signature: form.signature, keys: before.names.keys().cloned().collect(), ..Choice::default() };
        let said = difference(&before.names, &lists.names(Part::of(profile, then.direct, true, jobs), &same, &[KEPT])?);
        let counts = format!("{} pipelines found by their names, {} unlike, {} not asked", said.alike, said.unlike.len(), said.gone);
        if said.proves() {
            eprintln!("{name}: {counts}");
            proven.push(form);
        } else {
            eprintln!("{name}: NOT PROVEN, its players make every program again: {counts} {:?}", &said.unlike[..said.unlike.len().min(8)]);
        }
    }
    package.forms = proven;
    ensure!(!package.forms.is_empty(), "no form is proven");
    put(at, package)
}

pub(super) fn kept(part: &Part) -> Result<Version> {
    let form = kept::settle().map_err(anyhow::Error::msg)?;
    let context = kept::context().context("no context of the version before")?;
    let answers = programs::each(&part.paths, part.jobs, |container, program| {
        let made = form.renewed.contains_key(&key::short(&program)).then(|| translated(container)).transpose()?;
        Ok((kept::rules(container), made))
    })?;
    let made = answers.iter().filter_map(|(program, (_, made))| Some((key::short(program), (*made)?))).collect();
    let rules = Rules::of(&answers.into_iter().map(|(program, (rules, _))| (program, rules)).collect());
    Ok(Version {
        forms: vec![Form {
            profile: part.profile.clone(),
            direct: super::direct(&part.views)?,
            signature: form.was,
            source: form.source,
            amd: form.amd,
            contexts: vec![(part.device, context)],
            rules,
            made,
        }],
        ..Version::default()
    })
}

fn translated(container: &[u8]) -> Result<[Digest; 2]> {
    let shapes: &[Shape] = match key::translation_stage(container) {
        Some(HwStage::Ps) => &[Shape::Base, Shape::Quad],
        _ => &[Shape::Base],
    };
    let digest = || {
        let mut all = blake3::Hasher::new();
        for &shape in shapes {
            match shader_cache::translate_form(container, shape) {
                Ok(shader) => {
                    all.update(&[1]).update(blake3::hash(&shader.dxil).as_bytes()).update(&shader_cache::abi_digest(&shader));
                }
                Err(_) => {
                    all.update(&[0]);
                }
            }
        }
        *all.finalize().as_bytes()
    };
    Ok([was::as_it_was(digest), digest()])
}

fn kept_answers(base: &Version, package: &Package, paths: &[PathBuf], jobs: usize) -> Result<Vec<Form>> {
    let mut parts = Vec::new();
    let forms = || package.forms.iter().filter_map(|form| base.forms.iter().find(|then| then.signature == form.was));
    for then in forms() {
        let profile = TranslationProfile::parse(&then.profile).context("unknown translation profile")?;
        for cards in &base.cards {
            let range = (cards.vendor, cards.devices.clone());
            let Some(device) = stands_for(&range, profile) else { continue };
            let part = Part::of(profile, then.direct, true, (jobs / AT_ONCE).max(1));
            parts.push((range, Part { paths: paths.to_vec(), device, ..part }));
        }
    }
    let mut answers = Version::default();
    for (_, answer) in all(parts, AT_ONCE, &[KEPT])? {
        answers.join(answer)?;
    }
    for (answer, then) in answers.forms.iter().zip(forms()) {
        ensure!(
            answer.signature == then.signature && answer.contexts == then.contexts,
            "{} {}: its pipelines are not known as in the version kept: {:?} is not {:?}",
            then.profile,
            views(then.direct),
            answer.contexts,
            then.contexts
        );
    }
    ensure!(answers.forms.len() == package.forms.len(), "a form without an answer");
    Ok(answers.forms)
}

fn begun(base: &Version, own: &Version) -> Result<Package> {
    ensure!(base.program == own.program, "{} is not the name of the version kept, {}", own.program, base.program);
    ensure!(own.tables == base.sources, "the tables in this engine are those of {}, not of the version kept", own.tables);
    for part in NEVER_PLAYED_AGAIN {
        let of = |version: &Version| -> Vec<(String, Digest)> {
            version.package.iter().filter(|(name, _)| name.starts_with(part)).cloned().collect()
        };
        ensure!(of(base) == of(own), "the files of {part} moved: what was prepared with them cannot be kept");
    }
    let mut digests = Vec::new();
    for (name, then) in &base.digests {
        let (_, now) = own.digests.iter().find(|(other, _)| other == name).with_context(|| format!("no digest named {name}"))?;
        if now == then && !name.starts_with(LISTS) {
            continue;
        }
        ensure!(name != KERNELS, "the kernels compiled into the engine moved: what was prepared with them cannot be kept");
        match digests.iter().find(|(other, _)| other == now) {
            Some((_, other)) => ensure!(other == then, "{name}: one digest now, two before"),
            None => digests.push((*now, *then)),
        }
    }
    Ok(Package {
        here: own.key.clone(),
        base: base.key.clone(),
        base_by_maker: base.key_by_maker.clone(),
        tables: base.sources.clone(),
        by_cores: base.by_cores,
        switches: base.switches.clone(),
        forms: Vec::new(),
        digests,
        cards: base.cards.clone(),
    })
}

fn bring_back(base: &Version, files: &Path, folder: &Path) -> Result<usize> {
    let here = facts::files_of(folder).map_err(anyhow::Error::msg)?;
    let (kept, own): (Vec<_>, Vec<_>) = here.into_iter().partition(|(name, _)| name.starts_with(BEFORE));
    let own: BTreeSet<(&str, Digest)> = own.iter().map(|(name, digest)| (last(name), *digest)).collect();
    let needed: BTreeMap<&str, Digest> = base
        .cards
        .iter()
        .flat_map(|cards| &cards.files)
        .filter(|(name, digest)| !own.contains(&(last(name), *digest)))
        .map(|(name, digest)| (name.as_str(), *digest))
        .collect();
    for (name, _) in &kept {
        let wanted = name.strip_prefix(BEFORE).and_then(|name| name.strip_prefix('/')).is_some_and(|name| needed.contains_key(name));
        ensure!(wanted, "{name} is of no use: remove the folder {BEFORE} first");
    }
    for (name, digest) in &needed {
        let bytes = read(&files.join(name))?;
        ensure!(blake3::hash(&bytes).as_bytes() == digest, "{name} is not the file of the version kept");
        place(&folder.join(BEFORE).join(name), &bytes)?;
    }
    Ok(needed.len())
}

type Files<'a> = (bool, BTreeSet<(&'a str, Digest)>);

fn of_program(cards: &[Cards], vendor: u32, device: u32, program: u64) -> Files<'_> {
    let program = format!("{program:016x}");
    let Some(cards) = cards.iter().find(|cards| cards.vendor == vendor && cards.devices.contains(&device)) else {
        return Files::default();
    };
    if cards.left.contains(&program) {
        return Files::default();
    }
    let named = cards.files.iter().filter(|(name, _)| last(name).split('.').next() == Some(&program));
    let files: BTreeSet<_> = named.map(|(name, digest)| (last(name), *digest)).collect();
    (!files.is_empty(), files)
}

fn runs<'a>(cards: &'a [Cards], vendor: u32, program: u64, at: &BTreeSet<u32>) -> Vec<(u32, Files<'a>)> {
    let mut runs: Vec<(u32, Files<'a>)> = at.iter().map(|&device| (device, of_program(cards, vendor, device, program))).collect();
    runs.dedup_by(|next, before| next.1 == before.1);
    runs
}

fn starts(cards: &[Cards], vendor: u32) -> BTreeSet<u32> {
    cards.iter().filter(|cards| cards.vendor == vendor).map(|cards| *cards.devices.start()).collect()
}

fn files_moved(base: &Version, own: &Version, vendor: u32, program: u64) -> bool {
    let at = &starts(&base.cards, vendor) | &starts(&own.cards, vendor);
    runs(&base.cards, vendor, program, &at) != runs(&own.cards, vendor, program, &at)
}

fn revisions(base: &Version, own: &Version, then: &Form, answer: &Form) -> Result<HashMap<u64, u32>> {
    let vendor = vendor_of(&then.profile)?;
    let moved = answer.made.iter().filter(|(program, [before, now])| before != now || files_moved(base, own, vendor, **program));
    Ok(moved.map(|(&program, [_, now])| (program, revision(own, vendor, program, now))).collect())
}

fn revision(own: &Version, vendor: u32, program: u64, now: &Digest) -> u32 {
    let mut h = blake3::Hasher::new();
    h.update(now);
    for (device, (_, files)) in runs(&own.cards, vendor, program, &starts(&own.cards, vendor)) {
        h.update(&device.to_le_bytes());
        for (name, digest) in files {
            h.update(name.as_bytes()).update(&[0]).update(&digest);
        }
    }
    kept::revision(&h)
}

fn say_the_others(base: &Version, own: &Version, package: &Package, renewed: &List) {
    for then in &base.forms {
        let (Ok(vendor), Ok(listed)) = (vendor_of(&then.profile), renewed.of(&then.profile)) else { continue };
        let Some(form) = package.forms.iter().find(|form| form.was == then.signature) else { continue };
        for program in &base.replaced(vendor) | &own.replaced(vendor) {
            if !form.renewed.contains_key(&program) && !listed.contains(&program) && files_moved(base, own, vendor, program) {
                eprintln!("{} {}: {program:016x} has other files now, and stays as before", then.profile, views(then.direct));
            }
        }
    }
}

fn put(at: &Path, package: &Package) -> Result<()> {
    let text = package.text();
    let written = at.with_extension("new");
    std::fs::write(&written, &text).with_context(|| format!("writing {}", written.display()))?;
    std::fs::rename(&written, at)?;
    let back = Package::parse(&std::fs::read_to_string(at)?).map_err(anyhow::Error::msg)?;
    ensure!(back == *package, "{} does not say what was written", at.display());
    Ok(())
}

fn printed_key(more: &[&str]) -> Result<String> {
    let said = Command::new(std::env::current_exe()?).args(["shader-key", "--print"]).args(more).envs([KEPT]).output()?;
    ensure!(said.status.success(), "no key printed");
    Ok(String::from_utf8(said.stdout)?.trim().to_owned())
}

#[cfg(test)]
mod tests;
