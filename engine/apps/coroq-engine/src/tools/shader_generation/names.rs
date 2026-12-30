// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use coroq_base::store;
use coroq_hle::modules::graphics::d3d12x::offline::facts::{self, Choice, Names, kept};
use coroq_hle::modules::graphics::d3d12x::shader_cache::TranslationProfile;
use coroq_shader::emit::key::{hex, unhex};

use super::version::direct;
use super::{Part, read};

const HEAD: &str = "coroq pipeline names 1";
const SEAL: &str = "end ";
const PROGRAMS: &str = "programs";
const NONE: &str = "-";
const LIST: &str = "created-pipelines.bin";
const LIST_TAG: &[u8; 8] = b"VICPSOS1";
const QUADS: &str = "quad-pipelines.txt";

fn software_card(profile: &str) -> Result<[(&'static str, &'static str); 3]> {
    let card = match TranslationProfile::parse(profile).context("unknown translation profile")? {
        TranslationProfile::Nvidia => "rtx3070",
        TranslationProfile::AmdRdna2 => "rx6700xt",
        TranslationProfile::AmdRdna3 => "rx7900xtx",
        TranslationProfile::AmdRdna4 => "rx9070xt",
        TranslationProfile::Intel => "a750",
        TranslationProfile::IntelXe2 => "b580",
    };
    Ok([("COROQ_D3D12_WARP", "1"), ("COROQ_CARD_AS", card), ("COROQ_LAUNCHER", "1")])
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Named {
    pub key: String,
    pub programs: BTreeSet<String>,
    pub names: Names,
}

impl Named {
    pub fn read(path: &Path) -> Result<Named> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Named::parse(&text).with_context(|| path.display().to_string())
    }

    fn parse(text: &str) -> Result<Named> {
        let (body, seal) = text.rsplit_once(SEAL).context("it has no end")?;
        ensure!(seal.trim_end() == blake3::hash(body.as_bytes()).to_hex().as_str(), "it was cut or changed");
        let mut lines = body.lines();
        ensure!(lines.next() == Some(HEAD), "another kind of file");
        let key = lines.next().and_then(|line| line.strip_prefix("key ")).context("no key")?.to_owned();
        let programs = lines.next().and_then(|line| line.strip_prefix(PROGRAMS)).context("no programs")?;
        let programs = programs.split_whitespace().map(str::to_owned).collect();
        let mut names = Names::new();
        lines.try_for_each(|line| take(&mut names, line))?;
        Ok(Named { key, programs, names })
    }

    pub fn text(&self) -> String {
        let programs: String = self.programs.iter().map(|program| format!(" {program}")).collect();
        let body = format!("{HEAD}\nkey {}\n{PROGRAMS}{programs}\n{}", self.key, lines(&self.names));
        format!("{body}{SEAL}{}\n", blake3::hash(body.as_bytes()))
    }
}

fn lines(names: &Names) -> String {
    names.iter().map(|(key, name)| format!("{key} {}\n", name.as_deref().unwrap_or(NONE))).collect()
}

fn take(names: &mut Names, line: &str) -> Result<()> {
    let (key, name) = line.split_once(' ').with_context(|| format!("{line} names nothing"))?;
    names.insert(key.to_owned(), (name != NONE).then(|| name.to_owned()));
    Ok(())
}

fn chosen(choice: &Choice) -> String {
    let form = format!("form {}\n", hex(&choice.signature));
    let one_in = choice.one_in.map(|one_in| format!("one-in {one_in}\n"));
    let programs = choice.programs.iter().map(|program| format!("program {program}\n"));
    let keys = choice.keys.iter().map(|key| format!("pipeline {key}\n"));
    std::iter::once(form).chain(one_in).chain(programs).chain(keys).collect()
}

fn choice(text: &str) -> Result<Choice> {
    let mut choice = Choice::default();
    for line in text.lines() {
        match line.split_once(' ') {
            Some(("form", signature)) => choice.signature = unhex(signature).map_err(anyhow::Error::msg)?,
            Some(("one-in", one_in)) => choice.one_in = Some(one_in.parse()?),
            Some(("program", program)) => drop(choice.programs.insert(program.to_owned())),
            Some(("pipeline", key)) => drop(choice.keys.insert(key.to_owned())),
            _ => bail!("{line} chooses nothing"),
        }
    }
    Ok(choice)
}

pub(super) struct Difference {
    pub alike: usize,
    pub unlike: Vec<String>,
    pub gone: usize,
}

impl Difference {
    pub fn proves(&self) -> bool {
        self.unlike.is_empty() && self.alike > 9 * self.gone
    }
}

pub(super) fn difference(then: &Names, now: &Names) -> Difference {
    let mut difference = Difference { alike: 0, unlike: Vec::new(), gone: 0 };
    for (key, name) in then.iter().filter(|(_, name)| name.is_some()) {
        match now.get(key) {
            Some(other) if other == name => difference.alike += 1,
            Some(_) => difference.unlike.push(key.clone()),
            None => difference.gone += 1,
        }
    }
    difference
}

fn pipelines(lists: &Path) -> PathBuf {
    lists.join("series-x")
}

fn shared(lists: &Path) -> PathBuf {
    lists.join(store::SHARED_NAME)
}

fn translations(lists: &Path, part: &Part) -> PathBuf {
    lists.join(format!("{}-{}", part.profile, part.views))
}

fn asked(lists: &Path, part: &Part) -> PathBuf {
    lists.join(format!("{}-{}.asked", part.profile, part.views))
}

pub(super) struct Lists(PathBuf);

impl Lists {
    pub fn copied(caches: &[PathBuf], to: &Path) -> Result<Lists> {
        let caches = if caches.is_empty() { vec![coroq_base::Config::load()?.cache_dir] } else { caches.to_vec() };
        coroq_base::ensure_outside_repo(to)?;
        std::fs::create_dir(to).with_context(|| {
            format!("making {}: if it is there, another run is at work or one was cut short; remove it in that case", to.display())
        })?;
        let lists = Lists(to.to_owned());
        for folder in [pipelines(&lists.0), shared(&lists.0)] {
            std::fs::create_dir(&folder)?;
        }
        let (mut listed, mut quads, mut containers) = (Vec::new(), Vec::new(), Vec::new());
        for cache in &caches {
            let folders = store::CONSOLES.map(|console| cache.join("pipelines").join(console));
            let folder = folders.iter().find(|folder| folder.join(LIST).is_file());
            let folder = folder.with_context(|| format!("no pipeline is listed in {}", cache.display()))?;
            listed.push(folder.join(LIST));
            quads.extend(Some(folder.join(QUADS)).filter(|quads| quads.is_file()));
            let programs = store::shared_dir(cache).map(|shared| shared.join(store::CONTAINERS)).filter(|file| file.is_file());
            let programs = programs.unwrap_or_else(|| folder.join(store::CONTAINERS));
            if !containers.contains(&programs) {
                containers.push(programs);
            }
        }
        joined(&listed, LIST_TAG, &pipelines(&lists.0).join(LIST))?;
        joined(&containers, store::CONTAINERS_TAG, &shared(&lists.0).join(store::CONTAINERS))?;
        joined(&quads, b"", &pipelines(&lists.0).join(QUADS))?;
        Ok(lists)
    }

    pub fn names(&self, part: Part, choice: &Choice, set: &[(&str, &str)]) -> Result<Names> {
        let part = Part { lists: Some(self.0.clone()), ..part };
        let translations = translations(&self.0, &part);
        let card = software_card(&part.profile)?;
        std::fs::create_dir(&translations)?;
        std::fs::write(asked(&self.0, &part), chosen(choice))?;
        let said = part.asked_apart(&[&card, set].concat());
        std::fs::remove_dir_all(&translations).with_context(|| format!("removing {}", translations.display()))?;
        let mut names = Names::new();
        said?.lines().try_for_each(|line| take(&mut names, line))?;
        let of_some_programs = choice.one_in.is_none() && choice.keys.is_empty();
        ensure!(of_some_programs || !names.is_empty(), "no pipeline of {} {} has a name", part.profile, part.views);
        Ok(names)
    }
}

impl Drop for Lists {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn joined(files: &[PathBuf], tag: &[u8], to: &Path) -> Result<()> {
    let mut out = std::fs::File::create(to).with_context(|| format!("writing {}", to.display()))?;
    out.write_all(tag)?;
    for file in files {
        let bytes = read(file)?;
        out.write_all(bytes.strip_prefix(tag).with_context(|| format!("{} is of another kind", file.display()))?)?;
    }
    Ok(())
}

pub(super) fn answer(part: &Part, lists: &Path) -> Result<String> {
    if part.kept {
        kept::settle().map_err(anyhow::Error::msg)?;
        kept::play(direct(&part.views)?).map_err(anyhow::Error::msg)?;
    }
    let choice = choice(&std::fs::read_to_string(asked(lists, part))?)?;
    let names = facts::of_pipelines(&pipelines(lists), &shared(lists), &translations(lists, part), &choice, part.jobs);
    Ok(lines(&names.map_err(anyhow::Error::msg)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(of: &[(&str, &str)]) -> Names {
        of.iter().map(|&(key, name)| (key.to_owned(), (name != NONE).then(|| name.to_owned()))).collect()
    }

    #[test]
    fn the_names_written_are_read_back_whole() {
        let programs = ["002e93a6cc2aa355", "2dc364df5d3278b8"].map(str::to_owned).into();
        let named = Named { key: "ab".repeat(32), programs, names: names(&[("a", "1"), ("b+quad", "2"), ("c", "-")]) };
        let text = named.text();
        assert_eq!(Named::parse(&text).unwrap(), named);
        let none = Named { programs: BTreeSet::new(), ..named.clone() };
        assert_eq!(Named::parse(&none.text()).unwrap(), none);
        assert!(Named::parse(&text.replace("b+quad 2", "b+quad 3")).is_err(), "changed");
        assert!(Named::parse(&text[..text.len() / 2]).is_err(), "cut");
    }

    #[test]
    fn what_is_chosen_goes_whole_from_one_process_to_the_other() {
        let of = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        let programs = of(&["2dc364df5d3278b8", "002e93a6cc2aa355"]);
        let sample = Choice { signature: [7; 16], one_in: Some(16), programs, ..Choice::default() };
        let same = Choice { keys: of(&["a", "b+quad"]), ..Choice::default() };
        for choice in [sample, same, Choice::default()] {
            assert_eq!(super::choice(&chosen(&choice)).unwrap(), choice);
        }
        assert!(super::choice("all\n").is_err() && super::choice("one-in few\n").is_err());
    }

    #[test]
    fn a_pipeline_prepared_before_is_found_by_its_name_or_is_unlike() {
        let then = names(&[("a", "1"), ("b", "2"), ("c", "3"), ("d", "-"), ("e", "5")]);
        let now = names(&[("a", "1"), ("b", "9"), ("c", "-"), ("d", "4"), ("f", "6")]);
        let difference = difference(&then, &now);
        assert_eq!((difference.alike, difference.gone), (1, 1));
        assert_eq!(difference.unlike, ["b", "c"], "d had none, f is new");
        assert!(!difference.proves());
        assert!(super::difference(&then, &then).proves());
        assert!(!super::difference(&then, &names(&[("a", "1")])).proves(), "nearly none of them was asked");
    }

    #[test]
    fn the_lists_of_two_consoles_make_one_and_the_copy_leaves_with_its_owner() {
        let at = std::env::temp_dir().join(format!("coroq-names-{}", std::process::id()));
        let cache = |console: &str| at.join(console);
        for (console, record) in [("series-x", "xx"), ("series-s", "s")] {
            let folder = cache(console).join("pipelines").join(console);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(LIST), [&LIST_TAG[..], record.as_bytes()].concat()).unwrap();
        }
        std::fs::create_dir(at.join("shared")).unwrap();
        std::fs::write(at.join("shared").join(store::CONTAINERS), [&store::CONTAINERS_TAG[..], b"programs"].concat()).unwrap();
        let lists = Lists::copied(&[cache("series-x"), cache("series-s")], &at.join("lists")).unwrap();
        assert_eq!(std::fs::read(pipelines(&lists.0).join(LIST)).unwrap(), [&LIST_TAG[..], b"xxs"].concat());
        let programs = std::fs::read(shared(&lists.0).join(store::CONTAINERS)).unwrap();
        assert_eq!(programs, [&store::CONTAINERS_TAG[..], b"programs"].concat(), "once");
        let copy = lists.0.clone();
        assert!(Lists::copied(&[cache("series-x")], &copy).is_err(), "a copy in use is left alone");
        drop(lists);
        assert!(!copy.exists() && cache("series-x").exists());
        std::fs::remove_dir_all(&at).unwrap();
    }
}
