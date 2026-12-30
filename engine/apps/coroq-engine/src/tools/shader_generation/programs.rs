// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, ensure};

use crate::tools::shader::{MAX_FILE, sources};
use crate::tools::translate::digests;

pub(super) fn title_files(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    digests::title_files(&crate::default_paths(paths)?)
}

pub(super) fn each<T: Send>(
    paths: &[PathBuf],
    jobs: usize,
    ask: impl Fn(&[u8], [u8; 32]) -> Result<T> + Sync,
) -> Result<BTreeMap<[u8; 32], T>> {
    let answers = Mutex::new(BTreeMap::<[u8; 32], Option<T>>::new());
    let answers_of = || answers.lock().unwrap_or_else(|e| e.into_inner());
    for path in paths {
        let entries = walkdir::WalkDir::new(path).sort_by_file_name().into_iter().collect::<Result<Vec<_>, _>>()?;
        for file in entries.iter().filter(|entry| entry.file_type().is_file()) {
            ensure!(file.metadata()?.len() <= MAX_FILE, "oversized input {}", file.path().display());
            let data = super::read(file.path())?;
            let found = sources(&data);
            let next = AtomicUsize::new(0);
            let work = || -> Result<()> {
                while let Some(source) = found.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let container = source.bytes().with_context(|| format!("corrupt record {}", source.label()))?;
                    let program = *blake3::hash(&container).as_bytes();
                    match answers_of().entry(program) {
                        Entry::Occupied(_) => continue,
                        Entry::Vacant(place) => place.insert(None),
                    };
                    let answer = ask(&container, program)?;
                    answers_of().insert(program, Some(answer));
                }
                Ok(())
            };
            std::thread::scope(|scope| {
                let workers: Vec<_> = (0..jobs.max(1)).map(|_| scope.spawn(work)).collect();
                workers.into_iter().try_for_each(|worker| worker.join().map_err(|_| anyhow::anyhow!("a thread stopped"))?)
            })?;
        }
    }
    let answers = answers.into_inner().unwrap_or_else(|e| e.into_inner());
    ensure!(!answers.is_empty(), "no program in the paths given");
    answers.into_iter().map(|(program, answer)| Ok((program, answer.context("a program without an answer")?))).collect()
}
