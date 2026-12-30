// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

pub(crate) type Programs = Vec<(u64, u32)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Made {
    pub(crate) programs: Programs,
    pub(crate) blob: String,
    pub(crate) stamp: Option<String>,
    pub(crate) start: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Receipt<'a> {
    pub(crate) stamp: &'a str,
    pub(crate) start: Option<u64>,
}

#[derive(Debug, Default)]
pub(crate) struct Receipts {
    made: HashMap<String, Vec<Made>>,
    ready: HashSet<(u64, u32)>,
}

const NO_STAMP: &str = "-";

fn start_of(words: &[&str]) -> Option<Option<u64>> {
    match words {
        [] => Some(None),
        [start] => u64::from_str_radix(start, 16).ok().map(Some),
        _ => None,
    }
}

fn program_of(word: &str) -> Option<(u64, u32)> {
    let (program, revision) = word.split_once(':')?;
    Some((of_hash(program)?, revision.parse().ok()?))
}

pub(crate) fn of_hash(hash: &str) -> Option<u64> {
    (hash.len() == 16).then(|| u64::from_str_radix(hash, 16).ok()).flatten()
}

impl Receipts {
    pub(crate) fn parse(text: &str) -> Receipts {
        let mut receipts = Receipts::default();
        for line in text.split_inclusive('\n').filter_map(|line| line.strip_suffix('\n')) {
            let words: Vec<&str> = line.split(' ').collect();
            match words.as_slice() {
                ["made", key, blob, stamp, programs, start @ ..] => {
                    let programs = programs.split(',').map(program_of).collect::<Option<Programs>>();
                    let (Some(programs), Some(start)) = (programs, start_of(start)) else { continue };
                    let stamp = (*stamp != NO_STAMP).then(|| (*stamp).to_owned());
                    let made = Made { programs, blob: (*blob).to_owned(), stamp, start };
                    let of_key = receipts.made.entry((*key).to_owned()).or_default();
                    of_key.retain(|other| other.programs != made.programs);
                    of_key.push(made);
                }
                ["ready", program] => receipts.ready.extend(program_of(program)),
                _ => {}
            }
        }
        receipts
    }

    pub(crate) fn of(&self, key: &str, programs: &[(u64, u32)]) -> Option<&Made> {
        self.made.get(key)?.iter().find(|made| made.programs == programs)
    }

    pub(crate) fn ready(&self, program: (u64, u32)) -> bool {
        self.ready.contains(&program)
    }

    pub(crate) fn in_play(&self, asked: impl Fn((u64, u32)) -> bool) -> impl Iterator<Item = (&str, &Made)> {
        self.made.iter().filter_map(move |(key, made)| {
            let shown = made.iter().filter(|made| made.programs.iter().all(|&program| asked(program)));
            shown.max_by_key(|made| made.programs.len()).map(|made| (key.as_str(), made))
        })
    }
}

pub(crate) fn made_line(key: &str, blob: &str, receipt: Option<Receipt<'_>>, programs: &[(u64, u32)]) -> String {
    let programs: Vec<String> = programs.iter().map(|(program, revision)| format!("{program:016x}:{revision}")).collect();
    let Receipt { stamp, start } = receipt.unwrap_or(Receipt { stamp: NO_STAMP, start: None });
    let start = start.map_or_else(String::new, |start| format!(" {start:016x}"));
    format!("made {key} {blob} {stamp} {}{start}\n", programs.join(","))
}

pub(crate) fn ready_line((program, revision): (u64, u32)) -> String {
    format!("ready {program:016x}:{revision}\n")
}

pub(crate) struct Before<'a> {
    pub(crate) programs: &'a [(u64, u32)],
    pub(crate) made: bool,
}

pub(crate) fn blocked(pipelines: &[Before<'_>]) -> HashSet<u64> {
    let mut blocked = HashSet::new();
    loop {
        let known = blocked.len();
        for Before { programs, made } in pipelines {
            if !made || programs.iter().any(|(program, _)| blocked.contains(program)) {
                blocked.extend(programs.iter().map(|&(program, _)| program));
            }
        }
        if blocked.len() == known {
            return blocked;
        }
    }
}
