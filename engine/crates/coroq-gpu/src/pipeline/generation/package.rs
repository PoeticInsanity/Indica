// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::io::ErrorKind;
use std::ops::RangeInclusive;
use std::path::Path;

use coroq_shader::emit::key::{MAKERS, hex, unhex};
use coroq_shader::emit::was;

pub const FILE: &str = "shader-generation.txt";

const HEAD: &str = "coroq shader generation 1";
const SEAL: &str = "end ";

pub type Digest = [u8; 32];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    pub signature: [u8; 16],
    pub was: [u8; 16],
    pub source: Digest,
    pub amd: u8,
    pub rules: HashMap<u64, Digest>,
    pub renewed: HashMap<u64, u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cards {
    pub vendor: u32,
    pub devices: RangeInclusive<u32>,
    pub files: Vec<(String, Digest)>,
    pub left: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Package {
    pub here: String,
    pub base: String,
    pub base_by_maker: Vec<(String, String)>,
    pub tables: String,
    pub by_cores: bool,
    pub switches: Vec<String>,
    pub forms: Vec<Form>,
    pub digests: Vec<(Digest, Digest)>,
    pub cards: Vec<Cards>,
}

pub(super) fn open(replacements: &Path, exact: &str) -> Result<Option<Package>, String> {
    let text = match std::fs::read_to_string(replacements.with_file_name(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("it does not read: {e}")),
    };
    let package = Package::parse(&text)?;
    if package.here != exact {
        return Err(format!("it was made for {}, and this engine with these files is {exact}", package.here));
    }
    Ok(Some(package))
}

pub fn revision(what: &blake3::Hasher) -> u32 {
    let [a, b, c, d, ..] = *what.finalize().as_bytes();
    u32::from_le_bytes([a, b, c, d]).max(1)
}

impl Form {
    pub(crate) fn settle(&self, package: &Package) -> bool {
        was::settle(was::Before { digests: package.digests.clone(), amd: Some(self.amd), rules: self.rules.clone() })
    }
}

fn key_of(word: &str) -> Result<String, String> {
    unhex::<32>(word).map(|_| word.to_owned())
}

impl Package {
    pub fn parse(text: &str) -> Result<Package, String> {
        let text = text.replace("\r\n", "\n");
        let (body, seal) = text.rsplit_once(SEAL).ok_or("it has no end")?;
        if !body.ends_with('\n') || seal.strip_suffix('\n') != Some(blake3::hash(body.as_bytes()).to_hex().as_str()) {
            return Err("it was cut or changed".into());
        }
        let mut lines = body.lines().enumerate();
        if lines.next().map(|(_, line)| line) != Some(HEAD) {
            return Err("another kind of file".into());
        }
        let mut package = Package::default();
        let mut views = None;
        for (number, line) in lines {
            package.take(line, &mut views).map_err(|why| format!("line {}: {why}", number + 1))?;
        }
        package.by_cores = views.ok_or("it does not say how the views were chosen")?;
        if [&package.here, &package.base, &package.tables].iter().any(|key| key.is_empty()) || package.forms.is_empty() {
            return Err("a part is missing".into());
        }
        Ok(package)
    }

    fn take(&mut self, line: &str, views: &mut Option<bool>) -> Result<(), String> {
        let once = |slot: &mut String, word: &str| {
            if !slot.is_empty() {
                return Err("said twice".to_owned());
            }
            *slot = key_of(word)?;
            Ok(())
        };
        if let Some((digest, name)) = line.strip_prefix("file ").and_then(|file| file.split_once(' ')) {
            let cards = self.cards.last_mut().ok_or("a file before any card")?;
            cards.files.push((name.to_owned(), unhex(digest)?));
            return Ok(());
        }
        let words: Vec<&str> = line.split(' ').collect();
        match words.as_slice() {
            ["here", key] => once(&mut self.here, key)?,
            ["base", key] => once(&mut self.base, key)?,
            ["base", maker, key] if MAKERS.contains(maker) => {
                if self.base_by_maker.iter().any(|(other, _)| other == maker) {
                    return Err("said twice".into());
                }
                self.base_by_maker.push(((*maker).to_owned(), key_of(key)?));
            }
            ["tables", key] => once(&mut self.tables, key)?,
            ["views", how @ ("memory" | "cores")] if views.is_none() => *views = Some(*how == "cores"),
            ["switches", names @ ..] if self.switches.is_empty() => {
                self.switches = names.iter().map(|name| (*name).to_owned()).collect();
            }
            ["form", signature, was, source, amd] => {
                let form = Form {
                    signature: unhex(signature)?,
                    was: unhex(was)?,
                    source: unhex(source)?,
                    amd: unhex::<1>(amd)?[0],
                    rules: HashMap::new(),
                    renewed: HashMap::new(),
                };
                if self.forms.iter().any(|other| other.signature == form.signature) {
                    return Err("a form said twice".into());
                }
                self.forms.push(form);
            }
            ["was", now, then] => {
                let pair = (unhex(now)?, unhex(then)?);
                if self.digests.iter().any(|(digest, _)| *digest == pair.0) {
                    return Err("a digest said twice".into());
                }
                self.digests.push(pair);
            }
            ["cards", vendor, first, last] => {
                let number = |word: &str| u32::from_str_radix(word, 16).map_err(|e| e.to_string());
                self.cards.push(Cards {
                    vendor: number(vendor)?,
                    devices: number(first)?..=number(last)?,
                    files: Vec::new(),
                    left: Vec::new(),
                });
            }
            ["left", program] => {
                unhex::<8>(program)?;
                self.cards.last_mut().ok_or("a program left before any card")?.left.push((*program).to_owned());
            }
            ["rules", program, then] => {
                let program = u64::from_be_bytes(unhex(program)?);
                let form = self.forms.last_mut().ok_or("the rules of a program before any form")?;
                if form.rules.insert(program, unhex(then)?).is_some() {
                    return Err("the rules of a program said twice".into());
                }
            }
            ["renewed", program, revision] => {
                let program = u64::from_be_bytes(unhex(program)?);
                let revision = revision.parse::<u32>().ok().filter(|&n| n > 0).ok_or("a revision that is no number")?;
                let form = self.forms.last_mut().ok_or("a renewed program before any form")?;
                if form.renewed.insert(program, revision).is_some() {
                    return Err("a program said twice".into());
                }
            }
            _ => return Err("not understood".into()),
        }
        Ok(())
    }

    pub fn text(&self) -> String {
        let by_maker: String = self.base_by_maker.iter().map(|(maker, key)| format!("base {maker} {key}\n")).collect();
        let mut text = format!(
            "{HEAD}\nhere {}\nbase {}\n{by_maker}tables {}\nviews {}\n",
            self.here,
            self.base,
            self.tables,
            if self.by_cores { "cores" } else { "memory" }
        );
        let mut line = |words: std::fmt::Arguments<'_>| writeln!(text, "{words}").expect("a line of text");
        if !self.switches.is_empty() {
            line(format_args!("switches {}", self.switches.join(" ")));
        }
        for Form { signature, was, source, amd, rules, renewed } in &self.forms {
            line(format_args!("form {} {} {} {amd:02x}", hex(signature), hex(was), hex(source)));
            let rules: BTreeMap<_, _> = rules.iter().collect();
            for (program, then) in rules {
                line(format_args!("rules {program:016x} {}", hex(then)));
            }
            let renewed: BTreeMap<_, _> = renewed.iter().collect();
            for (program, revision) in renewed {
                line(format_args!("renewed {program:016x} {revision}"));
            }
        }
        for (now, then) in &self.digests {
            line(format_args!("was {} {}", hex(now), hex(then)));
        }
        for Cards { vendor, devices, files, left } in &self.cards {
            line(format_args!("cards {vendor:04x} {:04x} {:04x}", devices.start(), devices.end()));
            for (name, digest) in files {
                line(format_args!("file {} {name}", hex(digest)));
            }
            for program in left {
                line(format_args!("left {program}"));
            }
        }
        let seal = blake3::hash(text.as_bytes());
        let _ = writeln!(text, "{SEAL}{seal}");
        text
    }

    pub fn base_on(&self, maker: &str) -> &str {
        self.base_by_maker.iter().find(|(of, _)| of == maker).map_or(&self.base, |(_, key)| key)
    }

    pub(crate) fn form(&self, signature: [u8; 16]) -> Option<&Form> {
        self.forms.iter().find(|form| form.signature == signature)
    }

    pub(crate) fn cards_with(&self, (vendor, device): (u32, u32)) -> Option<&Cards> {
        self.cards.iter().find(|cards| cards.vendor == vendor && cards.devices.contains(&device))
    }
}
