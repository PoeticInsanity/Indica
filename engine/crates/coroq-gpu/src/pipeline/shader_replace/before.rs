// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::{File, STAGES, assemble, retired};
use crate::pipeline::generation::{self, Cards};

type Program = (String, &'static str);
type Named = BTreeSet<(String, [u8; 32])>;

static BEFORE: OnceLock<HashMap<Program, Option<File>>> = OnceLock::new();

pub(super) fn of(hash: &str, stage: &'static str) -> Option<&'static Option<File>> {
    let before = BEFORE.get()?.get(&(hash.to_owned(), stage))?;
    generation::holds(hash).then_some(before)
}

pub(super) fn settle(dir: &Path, card: (u32, u32), paths: &[PathBuf]) {
    let Some(cards) = generation::package().and_then(|package| package.cards_with(card)) else { return };
    let before = files_before(dir, cards, paths);
    tracing::info!(
        programs = before.len(),
        written = before.values().flatten().count(),
        "shader replacements: programs that ran otherwise in the version kept, as they ran there until they are renewed"
    );
    let _ = BEFORE.set(before);
}

fn program_of(name: &str) -> Option<Program> {
    let mut words = name.split('.');
    let (hash, stage) = (words.next()?, words.next()?);
    let stage = STAGES.iter().find(|s| s.0 == stage)?.0;
    (hash.len() == 16).then(|| (hash.to_owned(), stage))
}

fn name_of(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn by_program(files: impl IntoIterator<Item = (String, [u8; 32])>) -> HashMap<Program, Named> {
    let mut programs: HashMap<Program, Named> = HashMap::new();
    for (name, digest) in files.into_iter().filter(|(name, _)| !retired(name)) {
        if let Some(program) = program_of(&name) {
            programs.entry(program).or_default().insert((name, digest));
        }
    }
    programs
}

fn digest_of(path: &Path) -> Option<[u8; 32]> {
    Some(*blake3::hash(&std::fs::read(path).ok()?).as_bytes())
}

fn named(dir: &Path, names: &HashSet<&str>, found: &mut Vec<PathBuf>) {
    for entry in dir.read_dir().into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            named(&path, names, found);
        } else if path.file_name().and_then(|name| name.to_str()).is_some_and(|name| names.contains(name)) {
            found.push(path);
        }
    }
}

pub(super) fn files_before(dir: &Path, cards: &Cards, paths: &[PathBuf]) -> HashMap<Program, Option<File>> {
    let here = paths.iter().filter_map(|path| Some((path.file_name()?.to_str()?.to_owned(), digest_of(path)?)));
    let here = by_program(here);
    let there = by_program(cards.files.iter().map(|(path, digest)| (name_of(path).to_owned(), *digest)));
    let left = |program: &Program| cards.left.contains(&program.0);
    let mut before: HashMap<Program, Option<File>> = here
        .keys()
        .chain(there.keys())
        .filter(|program| left(program) || here.get(program) != there.get(program))
        .map(|program| (program.clone(), None))
        .collect();
    let written: HashSet<(&str, &[u8; 32])> = cards
        .files
        .iter()
        .map(|(path, digest)| (name_of(path), digest))
        .filter(|(name, _)| program_of(name).is_some_and(|program| before.contains_key(&program) && !left(&program)))
        .collect();
    let names: HashSet<&str> = written.iter().map(|(name, _)| *name).collect();
    let mut found = Vec::new();
    if !names.is_empty() {
        named(dir, &names, &mut found);
    }
    found.sort();
    let mut taken = HashSet::new();
    found.retain(|path| {
        let digest = digest_of(path);
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        digest.is_some_and(|digest| written.contains(&(name, &digest)) && taken.insert((name.to_owned(), digest)))
    });
    if taken.len() < written.len() {
        tracing::warn!(
            missing = written.len() - taken.len(),
            "shader replacements: files of the version kept are not in this package, their programs run as in this version"
        );
        let there: HashSet<String> = taken.iter().map(|(name, _)| name.clone()).collect();
        before.retain(|program, _| {
            left(program)
                || !names.iter().any(|name| !there.contains(*name) && program_of(name).as_ref() == Some(program))
        });
    }
    let narrow: HashSet<&str> =
        cards.files.iter().filter(|(path, _)| path.starts_with("intel/")).map(|(path, _)| name_of(path)).collect();
    let is_narrow = |path: &Path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| narrow.contains(name));
    let mut refused = 0;
    for (program, file) in assemble(found, is_narrow, false, &mut refused) {
        if let Some(place) = before.get_mut(&program) {
            *place = Some(file);
        }
    }
    before
}

#[cfg(test)]
mod tests;
