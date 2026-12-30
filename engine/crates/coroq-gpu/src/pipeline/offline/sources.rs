// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

pub fn new_by_key<'a>(own: impl IntoIterator<Item = &'a str>, added: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    let mut seen: HashSet<&str> = own.into_iter().collect();
    added.into_iter().enumerate().filter(|&(_, key)| seen.insert(key)).map(|(i, _)| i).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: usize,
    pub buildable: usize,
    pub waiting: usize,
}

pub fn count<'a>(records: impl IntoIterator<Item = &'a [u32]>, present: &[bool]) -> Counts {
    let mut counts = Counts::default();
    for shaders in records {
        counts.total += 1;
        if shaders.iter().all(|&s| present.get(s as usize).copied().unwrap_or(false)) {
            counts.buildable += 1;
        } else {
            counts.waiting += 1;
        }
    }
    counts
}

pub fn packaged(exe_dir: &Path, console: &str) -> Vec<PathBuf> {
    let stem = &format!("pipelines-{console}");
    let folders = &[exe_dir.join("manifest"), exe_dir.join("native").join("manifest")];
    folders.iter().map(|folder| folder.join(format!("{stem}.{}", coroq_base::names::MANIFEST))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token<'a> {
    None,
    Used(&'a str),
    Refused(&'a str),
}

impl fmt::Display for Token<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::None => write!(f, "manifest none"),
            Token::Used(digest) => write!(f, "manifest used {digest}"),
            Token::Refused(digest) => write!(f, "manifest refused {digest}"),
        }
    }
}

pub fn without(host: &str, left_out: Option<u64>) -> std::borrow::Cow<'_, str> {
    left_out.map_or(host.into(), |set| format!("{host}-without-{set:016x}").into())
}

const START: &str = "-start-";

pub fn since(host: &str, start: Option<u64>) -> std::borrow::Cow<'_, str> {
    start.map_or(host.into(), |start| format!("{host}{START}{start:016x}").into())
}

pub fn start_of(saved: &str) -> (std::borrow::Cow<'_, str>, Option<u64>) {
    let found = saved.split_once(START).and_then(|(host, rest)| {
        let (start, rest) = rest.split_at_checked(16)?;
        Some((format!("{host}{rest}").into(), Some(u64::from_str_radix(start, 16).ok()?)))
    });
    found.unwrap_or((saved.into(), None))
}

pub fn completion(host: &str, stamp: &str, token: Token<'_>) -> String {
    format!("{host} {} {token}", stamp.trim_end())
}

pub fn completes(saved: &str, host: &str, stamp: &str, digest: Option<&str>) -> bool {
    match digest {
        None => saved == completion(host, stamp, Token::None),
        Some(d) => [Token::Used(d), Token::Refused(d)].into_iter().any(|t| saved == completion(host, stamp, t)),
    }
}

pub fn shares(mut groups: Vec<(u64, Vec<usize>)>, parts: usize) -> Vec<Vec<usize>> {
    groups.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut bins: Vec<(u64, Vec<usize>)> = vec![(0, Vec::new()); parts.clamp(1, groups.len().max(1))];
    for (weight, jobs) in groups {
        if let Some(bin) = bins.iter_mut().min_by_key(|bin| bin.0) {
            bin.0 += weight;
            bin.1.extend(jobs);
        }
    }
    bins.into_iter()
        .filter(|bin| !bin.1.is_empty())
        .map(|(_, mut jobs)| {
            jobs.sort_unstable();
            jobs
        })
        .collect()
}
