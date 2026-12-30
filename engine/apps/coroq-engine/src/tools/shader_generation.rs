// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod keep;
mod names;
mod programs;
mod renewed;
mod version;
mod write;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use anyhow::{Context, Result, ensure};
use coroq_hle::modules::graphics::d3d12x::offline::facts::{self, Cards};
use coroq_hle::modules::graphics::d3d12x::shader_cache::{self, TranslationProfile};

use super::shader_manifest::release_environment;
use super::translate::digests;
use version::{ByHand, Form, Rules, Version, direct, views};

pub(crate) const PROGRAM: &str = concat!(env!("CARGO_BIN_NAME"), ".exe");

#[derive(clap::Subcommand)]
pub(crate) enum Asked {
    #[command(about = "Write down all that the next version must know of this one to keep the programs its players \
        prepared: once, by the engine as released, in its package. Asked again, it goes on from where it was")]
    Keep {
        #[arg(help = "The title's files (by default, those of the game folder)")]
        paths: Vec<PathBuf>,
        #[arg(help = "The launcher's folder of a console's shaders, whose pipelines are named on Windows' software card, \
            only read (by default, the engine's own); more than one makes one list")]
        #[arg(long)]
        cache: Vec<PathBuf>,
        #[arg(help = "The programs the next version makes again, as given to `write` (by default, this engine's own list): \
            each of their pipelines is named, and one in sixteen of the others")]
        #[arg(long)]
        renewed: Option<PathBuf>,
        #[command(flatten)]
        run: Run,
    },
    #[command(about = "Translate every program of the title as the version kept did, for every release profile and each \
        way to the views, for `shader-generation write`. Asked again, it goes on from where it was")]
    Measure {
        #[arg(help = "The title's files (by default, those of the game folder)")]
        paths: Vec<PathBuf>,
        #[command(flatten)]
        run: Run,
    },
    #[command(about = "Write shader-generation.txt beside this engine's replacement shaders: which version's programs \
        its players keep, and which few are made again. The last step of a package: any file touched after it undoes it")]
    Write(write::Asked),
    #[command(hide = true)]
    Part(Part),
}

#[derive(clap::Args)]
pub(crate) struct Run {
    #[arg(help = "The folder to write")]
    #[arg(long)]
    out: PathBuf,
    #[arg(help = "How many threads work in all (by default, one per logical core)")]
    #[arg(long)]
    jobs: Option<usize>,
    #[arg(help = "Begin no part after this many minutes")]
    #[arg(long)]
    minutes: Option<f32>,
}

#[derive(clap::Args, Clone)]
pub(crate) struct Part {
    paths: Vec<PathBuf>,
    #[arg(long)]
    profile: String,
    #[arg(long)]
    views: String,
    #[arg(long)]
    device: u32,
    #[arg(long)]
    rules: bool,
    #[arg(long, conflicts_with = "rules")]
    kept: bool,
    #[arg(long, conflicts_with = "rules")]
    lists: Option<PathBuf>,
    #[arg(long, conflicts_with_all = ["rules", "kept", "lists"])]
    digests: Option<PathBuf>,
    #[arg(long, requires = "digests")]
    as_before: bool,
    #[arg(long, requires = "digests")]
    share: Option<u8>,
    #[arg(long)]
    jobs: usize,
}

pub(crate) fn run(asked: Asked) -> Result<()> {
    release_environment()?;
    match asked {
        Asked::Keep { paths, cache, renewed, run } => {
            keep::keep(&programs::title_files(paths)?, &cache, &renewed::List::read(renewed.as_deref())?, &run)
        }
        Asked::Measure { paths, run } => keep::measure(&programs::title_files(paths)?, &run),
        Asked::Write(asked) => write::run(asked),
        Asked::Part(part) => {
            print!("{}", part.answer()?);
            Ok(())
        }
    }
}

impl Part {
    fn of(profile: TranslationProfile, direct: bool, kept: bool, jobs: usize) -> Part {
        let device = profile.fixture().device_id;
        let (profile, views) = (profile.name().to_owned(), views(direct).to_owned());
        Part {
            paths: Vec::new(),
            profile,
            views,
            device,
            rules: false,
            kept,
            lists: None,
            digests: None,
            as_before: false,
            share: None,
            jobs,
        }
    }

    fn answer(&self) -> Result<String> {
        std::thread::spawn(end_with_the_parent);
        let (direct, as_before, share) = (direct(&self.views)?, self.as_before, self.share);
        if let Some(out) = &self.digests {
            let plan = digests::Plan { validate: false, covered: true, reversed: false, as_before, share, jobs: self.jobs };
            return digests::run(self.paths.clone(), out, &self.profile, Some(direct), plan).map(|()| String::new());
        }
        let profile = TranslationProfile::parse(&self.profile).context("unknown translation profile")?;
        if let Some(lists) = &self.lists {
            facts::stand_in_on_the_device(PROGRAM, profile, direct, self.device).map_err(anyhow::Error::msg)?;
            return names::answer(self, lists);
        }
        facts::stand_in(PROGRAM, profile, direct, self.device).map_err(anyhow::Error::msg)?;
        Ok(if self.kept { write::kept(self)? } else { self.own()? }.lines())
    }

    fn own(&self) -> Result<Version> {
        let said = facts::of_this_engine().map_err(anyhow::Error::msg)?;
        let rules = if self.rules {
            Rules::of(&programs::each(&self.paths, self.jobs, |container, _| Ok(facts::rules(container)))?)
        } else {
            Rules::default()
        };
        let vendor = TranslationProfile::parse(&self.profile).map_or(0, |profile| profile.fixture().vendor_id);
        Ok(Version {
            cards: vec![Cards { vendor, devices: self.device..=self.device, files: said.files, left: said.left }],
            forms: vec![Form {
                profile: self.profile.clone(),
                direct: direct(&self.views)?,
                signature: said.signature,
                source: said.source,
                amd: said.amd,
                contexts: vec![(self.device, said.context)],
                rules,
                made: BTreeMap::new(),
            }],
            ..Version::default()
        })
    }

    fn asked_apart(&self, set: &[(&str, &str)]) -> Result<String> {
        let mut child = Command::new(std::env::current_exe()?);
        child.args(["shader-generation", "part", "--profile", &self.profile, "--views", &self.views]);
        child.args(["--device", &self.device.to_string(), "--jobs", &self.jobs.to_string()]);
        if self.rules {
            child.arg("--rules");
        }
        if self.kept {
            child.arg("--kept");
        }
        if let Some(lists) = &self.lists {
            child.arg("--lists").arg(lists);
        }
        if let Some(digests) = &self.digests {
            child.arg("--digests").arg(digests);
        }
        if self.as_before {
            child.arg("--as-before");
        }
        if let Some(share) = self.share {
            child.args(["--share", &share.to_string()]);
        }
        child.arg("--").args(&self.paths).envs(set.iter().copied());
        let mut child = child.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let while_this_one_lives = child.stdin.take();
        let said = child.wait_with_output()?;
        drop(while_this_one_lives);
        ensure!(said.status.success(), "no answer for {} {} {:04x}", self.profile, self.views, self.device);
        Ok(String::from_utf8(said.stdout)?)
    }
}

fn end_with_the_parent() {
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
    std::process::exit(1);
}

type Range = (u32, std::ops::RangeInclusive<u32>);

fn stands_for(range: &Range, profile: TranslationProfile) -> Option<u32> {
    let (vendor, devices) = range;
    let fixture = profile.fixture();
    (*vendor == fixture.vendor_id)
        .then(|| if devices.contains(&fixture.device_id) { fixture.device_id } else { *devices.start() })
}

fn parts(cards: &[Range], paths: &[PathBuf], jobs: usize, rules: bool) -> Vec<(Range, Part)> {
    let mut parts = Vec::new();
    for profile in TranslationProfile::ALL {
        for direct in [true, false] {
            let mut first = true;
            for range in cards {
                let Some(device) = stands_for(range, profile) else { continue };
                let rules = rules && std::mem::take(&mut first);
                let part = Part { paths: paths.to_vec(), device, rules, ..Part::of(profile, direct, false, jobs) };
                parts.push((range.clone(), part));
            }
        }
    }
    parts
}

fn all(parts: Vec<(Range, Part)>, at_once: usize, set: &[(&str, &str)]) -> Result<Vec<(Range, Version)>> {
    let waiting = Mutex::new(parts.into_iter().enumerate().rev().collect::<Vec<_>>());
    let done = Mutex::new(BTreeMap::new());
    let next = || waiting.lock().unwrap_or_else(|e| e.into_inner()).pop();
    let work = || -> Result<()> {
        while let Some((at, (range, part))) = next() {
            let mut version = Version::default();
            version.take_all(&part.asked_apart(set)?)?;
            done.lock().unwrap_or_else(|e| e.into_inner()).insert(at, (range, version));
        }
        Ok(())
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..at_once.max(1)).map(|_| scope.spawn(work)).collect();
        workers.into_iter().try_for_each(|worker| worker.join().map_err(|_| anyhow::anyhow!("a part stopped"))?)
    })?;
    Ok(done.into_inner().unwrap_or_else(|e| e.into_inner()).into_values().collect())
}

const AT_ONCE: usize = 3;

fn of_this_engine(paths: &[PathBuf], jobs: usize, rules: bool) -> Result<Version> {
    ensure!(jobs > 0, "jobs must be positive");
    let mut version = Version {
        program: PROGRAM.to_owned(),
        key: facts::key().map_err(anyhow::Error::msg)?,
        key_by_maker: facts::key_by_maker().map_err(anyhow::Error::msg)?,
        sources: shader_cache::sources_digest().to_owned(),
        tables: facts::tables().unwrap_or_default(),
        by_cores: facts::BY_CORES,
        switches: facts::switches().into_iter().map(str::to_owned).collect(),
        digests: facts::digests().into_iter().map(|(name, digest)| (name.to_owned(), digest)).collect(),
        package: facts::files_of(&facts::folder().map_err(anyhow::Error::msg)?).map_err(anyhow::Error::msg)?,
        by_hand: by_hand()?,
        ..Version::default()
    };
    let names: HashSet<&str> = version.digests.iter().map(|(name, _)| name.as_str()).collect();
    ensure!(names.len() == version.digests.len(), "a digest has the name of another");
    let cards = facts::cards().map_err(anyhow::Error::msg)?;
    for ((_, devices), mut part) in all(parts(&cards, paths, (jobs / AT_ONCE).max(1), rules), AT_ONCE, &[])? {
        part.cards.iter_mut().for_each(|cards| cards.devices = devices.clone());
        version.join(part)?;
    }
    Ok(version)
}

fn by_hand() -> Result<Vec<ByHand>> {
    let vendors: BTreeSet<u32> = TranslationProfile::ALL.iter().map(|profile| profile.fixture().vendor_id).collect();
    let mut all = Vec::new();
    for vendor in vendors {
        for facts::ByHand { program, without, unasked, digest, .. } in facts::by_hand(vendor) {
            let program = u64::from_str_radix(program, 16)?;
            all.push(ByHand { vendor, program, digest, without: without.map(str::to_owned), unasked });
        }
    }
    Ok(all)
}

fn read(path: &std::path::Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("reading {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_form_is_asked_for_every_range_of_its_cards_and_its_rules_once() {
        let cards = [(0x10de, 0..=0x25ff), (0x10de, 0x2600..=0x2fff), (0x1002, 0..=0xffff), (0x8086, 0..=0xffff)];
        let asked = parts(&cards, &[PathBuf::from("game")], 4, true);
        assert_eq!(asked.len(), 2 * (2 + 3 + 2));
        let of = |profile: &str, views: &str| {
            let parts = asked.iter().filter(|(_, part)| part.profile == profile && part.views == views);
            parts.map(|(_, part)| (part.device, part.rules)).collect::<Vec<_>>()
        };
        assert_eq!(of("nvidia", "direct"), [(0x2484, true), (0x2600, false)]);
        assert_eq!(of("nvidia", "lists"), [(0x2484, true), (0x2600, false)]);
        assert_eq!(of("amd-rdna3", "lists"), [(0x744c, true)]);
        assert_eq!(of("intel-xe2", "direct"), [(0xe20b, true)]);
        assert!(parts(&cards, &[], 4, false).iter().all(|(_, part)| !part.rules));
    }
}
