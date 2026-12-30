// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::super::generation::{self, Before, Kept, Made, Programs, Receipt, Receipts};
use super::{Entry, NO_BLOB, blobs, created, keys};

const FOLDER: &str = "warm-contexts";

pub(in crate::pipeline) fn journal(dir: &Path, context: &str) -> PathBuf {
    dir.join(FOLDER).join(format!("{context}.renewed"))
}

pub(in crate::pipeline) fn noted(dir: &Path, context: &str) -> usize {
    let text = std::fs::read_to_string(dir.join(FOLDER).join(format!("{context}.keys"))).unwrap_or_default();
    noted_in(&text, context)
}

fn noted_in(text: &str, context: &str) -> usize {
    let noted: HashSet<&str> = text
        .lines()
        .filter_map(|line| {
            let mut words = line.split_ascii_whitespace();
            let key = words.next().filter(|key| key.len() == 32)?;
            (words.next() == Some(context)).then_some(key)
        })
        .collect();
    noted.len()
}

pub(super) fn entry(made: &Made, entries: &Path) -> Entry {
    Entry {
        blob: made.blob.clone(),
        path: blobs::path_of(entries, &made.blob),
        stamp: made.stamp.clone(),
        start: made.start,
        ready: OnceLock::new(),
    }
}

pub(super) struct Renewed {
    kept: &'static Kept,
    records: HashMap<usize, Programs>,
    pipelines: Vec<(usize, String)>,
    receipts: Receipts,
    entries: PathBuf,
    path: PathBuf,
}

fn had(key: &str) -> bool {
    keys().get(key).is_some_and(|e| e.blob != NO_BLOB && (e.verified() || (e.stamp.is_none() && e.ready())))
}

fn read(path: &Path) -> Receipts {
    Receipts::parse(&std::fs::read_to_string(path).unwrap_or_default())
}

impl Renewed {
    pub(super) fn of(list: &[created::Listed]) -> Option<Renewed> {
        let kept = generation::kept()?;
        let records = list.iter().enumerate().filter_map(|(record, item)| {
            let programs = kept.programs_of(item.shaders.iter().map(|(_, hash)| hash.as_str()));
            (!programs.is_empty()).then_some((record, programs))
        });
        let path = journal(blobs::dir()?, kept.context());
        Some(Renewed {
            kept,
            records: records.collect(),
            pipelines: Vec::new(),
            receipts: read(&path),
            entries: blobs::entries()?,
            path,
        })
    }

    pub(super) fn made(&mut self, record: usize, key: &str) -> Option<bool> {
        let programs = self.records.get(&record)?;
        self.pipelines.push((record, key.to_owned()));
        Some(self.receipts.of(key, programs).is_some_and(|made| entry(made, &self.entries).verified()))
    }

    pub(super) fn waits(&self, record: usize, key: &str) -> bool {
        self.records.contains_key(&record) && had(key)
    }

    pub(super) fn line(&self, record: usize, key: &str, blob: &str, receipt: Option<Receipt<'_>>) -> Option<String> {
        Some(generation::made_line(key, blob, receipt, self.records.get(&record)?))
    }

    pub(super) fn write(&self, line: &str) -> io::Result<()> {
        OpenOptions::new().create(true).append(true).open(&self.path)?.write_all(line.as_bytes())
    }

    pub(super) fn settle(&self) -> io::Result<usize> {
        let receipts = read(&self.path);
        let made = |key: &str, programs: &Programs| {
            let made = receipts.of(key, programs).filter(|made| made.blob != NO_BLOB);
            made.is_some_and(|made| entry(made, &self.entries).verified())
        };
        let before: Vec<Before<'_>> = self
            .pipelines
            .iter()
            .filter(|(_, key)| had(key))
            .filter_map(|(record, key)| {
                let programs = self.records.get(record)?;
                Some(Before { programs, made: made(key, programs) })
            })
            .collect();
        let ready = newly_ready(self.records.values(), &before, &receipts);
        if !ready.is_empty() {
            self.write(&ready.iter().map(|&program| generation::ready_line(program)).collect::<String>())?;
        }
        tracing::info!(
            target: super::PRECOMPILE,
            context = self.kept.context(),
            met = self.records.len(),
            prepared_before = before.len(),
            made_again = before.iter().filter(|b| b.made).count(),
            newly_ready = ready.len(),
            "precompile: the renewed programs: the game takes one once all its pipelines prepared before are made again"
        );
        Ok(ready.len())
    }
}

fn newly_ready<'a>(
    met: impl Iterator<Item = &'a Programs>,
    before: &[Before<'_>],
    receipts: &Receipts,
) -> Programs {
    let blocked = generation::blocked(before);
    let mut ready: Programs =
        met.flatten().copied().filter(|program| !blocked.contains(&program.0) && !receipts.ready(*program)).collect();
    ready.sort_unstable();
    ready.dedup();
    ready
}

#[cfg(test)]
mod tests;
