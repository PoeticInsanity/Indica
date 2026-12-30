// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use coroq_hle::modules::graphics::d3d12x::offline::facts::{Cards, Digest};
use coroq_hle::modules::graphics::d3d12x::shader_cache::TranslationProfile;
use coroq_shader::emit::key::{MAKERS, hex, unhex};

const HEAD: &str = "coroq shader facts 1";
const SEAL: &str = "end ";
const UNASKED: &str = "unasked";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Version {
    pub program: String,
    pub key: String,
    pub key_by_maker: Vec<(String, String)>,
    pub sources: String,
    pub tables: String,
    pub by_cores: bool,
    pub switches: Vec<String>,
    pub digests: Vec<(String, Digest)>,
    pub package: Vec<(String, Digest)>,
    pub by_hand: Vec<ByHand>,
    pub cards: Vec<Cards>,
    pub forms: Vec<Form>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ByHand {
    pub vendor: u32,
    pub program: u64,
    pub digest: Digest,
    pub without: Option<String>,
    pub unasked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Form {
    pub profile: String,
    pub direct: bool,
    pub signature: [u8; 16],
    pub source: Digest,
    pub amd: u8,
    pub contexts: Vec<(u32, String)>,
    pub rules: Rules,
    pub made: BTreeMap<u64, [Digest; 2]>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Rules {
    pub programs: usize,
    pub corpus: Digest,
    pub common: Digest,
    pub others: BTreeMap<u64, Digest>,
}

pub(super) fn views(direct: bool) -> &'static str {
    if direct { "direct" } else { "lists" }
}

pub(crate) fn direct(views: &str) -> Result<bool> {
    match views {
        "direct" => Ok(true),
        "lists" => Ok(false),
        other => bail!("{other} is no way to the views: direct or lists"),
    }
}

pub(super) fn vendor_of(profile: &str) -> Result<u32> {
    Ok(TranslationProfile::parse(profile).context("unknown translation profile")?.fixture().vendor_id)
}

pub(super) fn last(name: &str) -> &str {
    name.rsplit_once('/').map_or(name, |(_, name)| name)
}

impl Rules {
    pub fn of(programs: &BTreeMap<[u8; 32], Digest>) -> Rules {
        let mut counts = HashMap::<Digest, usize>::new();
        let mut corpus = blake3::Hasher::new();
        for (program, rules) in programs {
            corpus.update(program);
            *counts.entry(*rules).or_default() += 1;
        }
        let common = counts.into_iter().max_by_key(|&(rules, count)| (count, rules)).map(|(rules, _)| rules).unwrap_or_default();
        let others = programs.iter().filter(|(_, rules)| **rules != common);
        Rules {
            programs: programs.len(),
            corpus: *corpus.finalize().as_bytes(),
            common,
            others: others.map(|(program, rules)| (coroq_shader::emit::key::short(program), *rules)).collect(),
        }
    }

    pub fn program(&self, program: u64) -> Digest {
        self.others.get(&program).copied().unwrap_or(self.common)
    }

    pub fn unlike(&self, now: &Rules) -> Result<Vec<(u64, Digest)>> {
        ensure!(self.programs == now.programs && self.corpus == now.corpus, "the two versions were asked about other programs");
        ensure!(
            self.common == now.common || self.others.len() + now.others.len() < self.programs,
            "the rules of most programs are not those of the version kept"
        );
        ensure!(self.common == now.common, "the rules shared by most programs moved: {} is not {}", hex(&now.common), hex(&self.common));
        let programs: BTreeSet<u64> = self.others.keys().chain(now.others.keys()).copied().collect();
        Ok(programs.into_iter().map(|program| (program, self.program(program))).filter(|&(program, then)| now.program(program) != then).collect())
    }
}

fn bytes<const N: usize>(word: &str) -> Result<[u8; N]> {
    unhex(word).map_err(anyhow::Error::msg)
}

fn number(word: &str) -> Result<u32> {
    u32::from_str_radix(word, 16).with_context(|| format!("{word} is no number"))
}

impl Version {
    pub fn read(path: &Path) -> Result<Version> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Version::parse(&text).with_context(|| path.display().to_string())
    }

    pub fn parse(text: &str) -> Result<Version> {
        let (body, seal) = text.rsplit_once(SEAL).context("it has no end")?;
        ensure!(seal.trim_end() == blake3::hash(body.as_bytes()).to_hex().as_str(), "it was cut or changed");
        let mut version = Version::default();
        let lines = body.strip_prefix(HEAD).and_then(|body| body.strip_prefix('\n')).context("another kind of file")?;
        version.take_all(lines)?;
        ensure!(!version.key.is_empty() && !version.sources.is_empty() && !version.forms.is_empty(), "a part is missing");
        Ok(version)
    }

    pub fn take_all(&mut self, lines: &str) -> Result<()> {
        lines.lines().enumerate().try_for_each(|(at, line)| self.take(line).with_context(|| format!("line {}: {line}", at + 1)))
    }

    fn take(&mut self, line: &str) -> Result<()> {
        if let Some((kind, digest, name)) = line.split_once(' ').and_then(|(kind, rest)| {
            let (digest, name) = rest.split_once(' ')?;
            matches!(kind, "file" | "package").then_some((kind, digest, name))
        }) {
            let file = (name.to_owned(), bytes(digest)?);
            if kind == "package" {
                self.package.push(file);
            } else {
                self.cards.last_mut().context("a file before any card")?.files.push(file);
            }
            return Ok(());
        }
        let words: Vec<&str> = line.split(' ').collect();
        match words.as_slice() {
            ["program", name] => self.program = (*name).to_owned(),
            ["key", key] => self.key = hex(&bytes::<32>(key)?),
            ["key", maker, key] if MAKERS.contains(maker) => self.key_by_maker.push(((*maker).to_owned(), hex(&bytes::<32>(key)?))),
            ["sources", sources] => self.sources = hex(&bytes::<32>(sources)?),
            ["tables", sources] => self.tables = hex(&bytes::<32>(sources)?),
            ["views", how @ ("memory" | "cores")] => self.by_cores = *how == "cores",
            ["switches", names @ ..] => self.switches = names.iter().map(|name| (*name).to_owned()).collect(),
            ["digest", name, digest] => self.digests.push(((*name).to_owned(), bytes(digest)?)),
            ["by-hand", vendor, program, digest, without @ ..] if matches!(without, [] | [_] | [_, UNASKED]) => {
                self.by_hand.push(ByHand {
                    vendor: number(vendor)?,
                    program: u64::from_be_bytes(bytes(program)?),
                    digest: bytes(digest)?,
                    without: without.first().map(|switch| (*switch).to_owned()),
                    unasked: without.len() == 2,
                });
            }
            ["cards", vendor, first, last] => self.cards.push(Cards {
                vendor: number(vendor)?,
                devices: number(first)?..=number(last)?,
                files: Vec::new(),
                left: Vec::new(),
            }),
            ["left", program] => self.cards.last_mut().context("a program left before any card")?.left.push((*program).to_owned()),
            ["form", profile, way, signature, source, amd] => self.forms.push(Form {
                profile: (*profile).to_owned(),
                direct: direct(way)?,
                signature: bytes(signature)?,
                source: bytes(source)?,
                amd: bytes::<1>(amd)?[0],
                ..Form::default()
            }),
            _ => {
                let form = self.forms.last_mut().context("before any form")?;
                match words.as_slice() {
                    ["context", device, context] => form.contexts.push((number(device)?, (*context).to_owned())),
                    ["programs", count, corpus] => (form.rules.programs, form.rules.corpus) = (count.parse()?, bytes(corpus)?),
                    ["common", rules] => form.rules.common = bytes(rules)?,
                    ["rules", program, rules] => {
                        form.rules.others.insert(u64::from_be_bytes(bytes(program)?), bytes(rules)?);
                    }
                    ["made", program, then, now] => {
                        form.made.insert(u64::from_be_bytes(bytes(program)?), [bytes(then)?, bytes(now)?]);
                    }
                    _ => bail!("not understood"),
                }
            }
        }
        Ok(())
    }

    pub fn lines(&self) -> String {
        let mut text = String::new();
        let mut line = |words: std::fmt::Arguments<'_>| writeln!(text, "{words}").expect("a line of text");
        let words = [("program", &self.program), ("key", &self.key), ("sources", &self.sources), ("tables", &self.tables)];
        for (word, value) in words {
            if !value.is_empty() {
                line(format_args!("{word} {value}"));
            }
        }
        for (maker, key) in &self.key_by_maker {
            line(format_args!("key {maker} {key}"));
        }
        if !self.key.is_empty() {
            line(format_args!("views {}", if self.by_cores { "cores" } else { "memory" }));
            line(format_args!("switches {}", self.switches.join(" ")));
        }
        for (name, digest) in &self.digests {
            line(format_args!("digest {name} {}", hex(digest)));
        }
        for (name, digest) in &self.package {
            line(format_args!("package {} {name}", hex(digest)));
        }
        for ByHand { vendor, program, digest, without, unasked } in &self.by_hand {
            let words = without.as_deref().into_iter().chain(unasked.then_some(UNASKED));
            let without: String = words.map(|word| format!(" {word}")).collect();
            line(format_args!("by-hand {vendor:04x} {program:016x} {}{without}", hex(digest)));
        }
        for Cards { vendor, devices, files, left } in &self.cards {
            line(format_args!("cards {vendor:04x} {:04x} {:04x}", devices.start(), devices.end()));
            files.iter().for_each(|(name, digest)| line(format_args!("file {} {name}", hex(digest))));
            left.iter().for_each(|program| line(format_args!("left {program}")));
        }
        for Form { profile, direct, signature, source, amd, contexts, rules, made } in &self.forms {
            line(format_args!("form {profile} {} {} {} {amd:02x}", views(*direct), hex(signature), hex(source)));
            contexts.iter().for_each(|(device, context)| line(format_args!("context {device:04x} {context}")));
            if rules.programs > 0 {
                line(format_args!("programs {} {}", rules.programs, hex(&rules.corpus)));
                line(format_args!("common {}", hex(&rules.common)));
                rules.others.iter().for_each(|(program, rules)| line(format_args!("rules {program:016x} {}", hex(rules))));
            }
            made.iter().for_each(|(program, [then, now])| line(format_args!("made {program:016x} {} {}", hex(then), hex(now))));
        }
        text
    }

    pub fn text(&self) -> String {
        let body = format!("{HEAD}\n{}", self.lines());
        format!("{body}{SEAL}{}\n", blake3::hash(body.as_bytes()))
    }

    pub fn join(&mut self, part: Version) -> Result<()> {
        for cards in part.cards {
            match self.cards.iter().find(|known| known.vendor == cards.vendor && known.devices == cards.devices) {
                Some(known) => ensure!(
                    *known == cards,
                    "the files of the cards {:04x}:{:04x}-{:04x} are not the same for all their forms",
                    cards.vendor,
                    cards.devices.start(),
                    cards.devices.end()
                ),
                None => self.cards.push(cards),
            }
        }
        for form in part.forms {
            match self.forms.iter_mut().find(|known| known.profile == form.profile && known.direct == form.direct) {
                Some(known) => {
                    ensure!(
                        (known.signature, known.source, known.amd) == (form.signature, form.source, form.amd),
                        "{} {}: the shaders are not known by the same key on all its cards",
                        form.profile,
                        views(form.direct)
                    );
                    known.contexts.extend(form.contexts);
                    if form.rules.programs > 0 {
                        ensure!(
                            known.rules.programs == 0 || (&known.rules, &known.made) == (&form.rules, &form.made),
                            "{} {}: its programs are not the same on all its cards",
                            form.profile,
                            views(form.direct)
                        );
                        (known.rules, known.made) = (form.rules, form.made);
                    }
                }
                None => self.forms.push(form),
            }
        }
        Ok(())
    }

    pub fn form(&self, profile: &str, direct: bool) -> Option<&Form> {
        self.forms.iter().find(|form| form.profile == profile && form.direct == direct)
    }

    pub fn replaced(&self, vendor: u32) -> BTreeSet<u64> {
        let of = self.cards.iter().filter(|cards| cards.vendor == vendor);
        let names = of.flat_map(|cards| cards.files.iter().map(|(name, _)| last(name)).chain(cards.left.iter().map(String::as_str)));
        names.filter_map(|name| unhex::<8>(name.split('.').next()?).ok()).map(u64::from_be_bytes).collect()
    }

    pub fn of_our_own(&self, vendor: u32) -> BTreeSet<u64> {
        self.by_hand.iter().filter(|ours| ours.vendor == vendor).map(|ours| ours.program).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version() -> Version {
        let form = |profile: &str, direct, n| Form {
            profile: profile.into(),
            direct,
            signature: [n; 16],
            source: [n; 32],
            amd: n,
            contexts: vec![(0x2484, "c".repeat(32))],
            rules: Rules { programs: 3, corpus: [9; 32], common: [7; 32], others: BTreeMap::from([(5, [n; 32])]) },
            made: BTreeMap::from([(6, [[n; 32], [8; 32]])]),
        };
        let cards = |first, last| Cards {
            vendor: 0x10de,
            devices: first..=last,
            files: vec![("a b.compute.dxil".into(), [1; 32]), ("intel/c.compute.dxil".into(), [2; 32])],
            left: vec!["2dc364df5d3278b8".into()],
        };
        Version {
            program: "coroq-engine.exe".into(),
            key: "ab".repeat(32),
            key_by_maker: vec![("nvidia".into(), "a1".repeat(32)), ("amd".into(), "a2".repeat(32))],
            sources: "cd".repeat(32),
            tables: "ef".repeat(32),
            by_cores: true,
            switches: vec!["COROQ_A".into(), "COROQ_B".into()],
            digests: vec![("pipeline-host".into(), [3; 32])],
            package: vec![("raw/x.compute.dxil".into(), [4; 32])],
            by_hand: [(None, false), (Some("COROQ_C".to_owned()), false), (Some("COROQ_D".to_owned()), true)]
                .map(|(without, unasked)| ByHand {
                    vendor: 0x10de,
                    program: 0x002e_93a6_cc2a_a355,
                    digest: [5; 32],
                    without,
                    unasked,
                })
                .into(),
            cards: vec![cards(0, 0x25ff), cards(0x2600, 0xffff)],
            forms: vec![form("nvidia", true, 1), form("nvidia", false, 2)],
        }
    }

    #[test]
    fn what_is_written_is_read_back() {
        let version = version();
        let text = version.text();
        assert_eq!(Version::parse(&text).unwrap(), version);
        let by_hand = format!("by-hand 10de 002e93a6cc2aa355 {}", "05".repeat(32));
        assert!(text.contains(&format!("\n{by_hand}\n{by_hand} COROQ_C\n{by_hand} COROQ_D unasked\n")));
        for more in ["COROQ_C COROQ_D", "COROQ_C unasked unasked"] {
            assert!(Version::default().take(&format!("{by_hand} {more}")).is_err());
        }
        assert!(Version::parse(&text.replace("cores", "memory")).is_err(), "changed");
        assert!(Version::parse(text.split_once("form").unwrap().0).is_err(), "cut");
        assert!(Version::parse(&text.replace(HEAD, "another")).is_err());
    }

    #[test]
    fn the_programs_replaced_are_those_with_a_file_or_with_one_left_aside() {
        let mut version = version();
        version.cards[1].files.push(("intel/002e93a6cc2aa355.compute.dxil".into(), [6; 32]));
        assert_eq!(version.replaced(0x10de), [0x2dc3_64df_5d32_78b8, 0x002e_93a6_cc2a_a355].into());
        assert!(version.replaced(0x1002).is_empty());
    }

    #[test]
    fn the_parts_of_a_version_agree_or_are_refused() {
        let whole = version();
        for (maker, understood) in [("nvidia", true), ("nvidea", false), ("10de", false)] {
            let line = format!("key {maker} {}\n", "a1".repeat(32));
            assert_eq!(Version::default().take_all(&line).is_ok(), understood, "{line}");
        }
        let part = |form: usize| Version { cards: vec![whole.cards[0].clone()], forms: vec![whole.forms[form].clone()], ..Version::default() };
        let mut joined = Version::default();
        let mut first = Version::default();
        first.take_all(&part(0).lines()).unwrap();
        assert_eq!(first, part(0), "a part goes from one process to the other as lines");
        joined.join(first).unwrap();
        joined.join(part(1)).unwrap();
        assert_eq!((joined.cards.len(), joined.forms.len()), (1, 2));
        let other_card = Version {
            cards: vec![whole.cards[1].clone()],
            forms: vec![Form { contexts: vec![(0x2684, "d".repeat(32))], rules: Rules::default(), ..whole.forms[0].clone() }],
            ..Version::default()
        };
        joined.join(other_card).unwrap();
        assert_eq!((joined.cards.len(), joined.forms.len(), joined.forms[0].contexts.len()), (2, 2, 2));
        assert_eq!(joined.forms[0].rules.programs, 3, "the rules are asked once for each form");
        let mut other_files = part(0);
        other_files.cards[0].left.clear();
        assert!(joined.join(other_files).is_err());
        let mut other_key = part(0);
        other_key.forms[0].amd = 9;
        assert!(joined.join(other_key).is_err());
    }

    #[test]
    fn only_the_programs_whose_rules_moved_are_named() {
        let programs = |own: &[(u8, u8)]| {
            let rules = |id: u8| own.iter().find(|(of, _)| *of == id).map_or([7; 32], |&(_, rules)| [rules; 32]);
            Rules::of(&(0..20u8).map(|id| ([id; 32], rules(id))).collect())
        };
        let id = |id: u8| coroq_shader::emit::key::short(&[id; 32]);
        let (then, now) = (programs(&[(1, 1), (2, 2), (3, 3)]), programs(&[(1, 1), (2, 9), (4, 4)]));
        assert_eq!((then.programs, then.common, then.others.len()), (20, [7; 32], 3));
        assert_eq!(then.unlike(&now).unwrap(), [(id(2), [2; 32]), (id(3), [3; 32]), (id(4), [7; 32])]);
        assert!(then.unlike(&then).unwrap().is_empty());
        assert!(then.unlike(&Rules { corpus: [0; 32], ..now }).is_err(), "other programs");
        let moved = Rules { common: [8; 32], ..then.clone() };
        assert!(then.unlike(&moved).is_err(), "nearly all of them");
    }
}
