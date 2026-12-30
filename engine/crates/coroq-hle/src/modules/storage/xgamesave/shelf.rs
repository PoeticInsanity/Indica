// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::update::{Update, background};
use super::{
    E_GS_BLOB_NOT_FOUND, HRESULT, MANIFEST, PER_USER_LIMIT, Version, listing, load_named_version, local, locate_container,
    lock_storage, read_payload,
};

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_SAVE_ANSWERS_KEPT";
const DATA_MOST: u64 = 64 << 20;
const LOOK_AGAIN: Duration = Duration::from_secs(5);

type Blobs = Vec<(String, Vec<u8>)>;

static SHELVES: Mutex<BTreeMap<PathBuf, Shelf>> = Mutex::new(BTreeMap::new());
static TURN: Mutex<()> = Mutex::new(());

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn on() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref()) && background::ready();
        tracing::info!(
            on,
            "game save: what the title asks about its saves is answered from memory, what it has just sent included, and \
             no longer waits for the disk; the writes themselves are as before ({SWITCH}: on unless 0)"
        );
        on
    });
    *ON
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Info {
    pub name: String,
    pub display: String,
    pub modified: i64,
    pub sizes: Vec<(String, u64)>,
}

struct Blob {
    name: String,
    size: u64,
    data: Option<Arc<[u8]>>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Mark {
    number: u64,
    written: Option<SystemTime>,
}

#[derive(Default)]
struct Kept {
    display: String,
    modified: i64,
    blobs: Vec<Blob>,
    mark: Mark,
    sent: u64,
    waiting: u32,
    doubt: bool,
}

struct Shelf {
    saves: BTreeMap<String, Kept>,
    unreadable: bool,
    free: u64,
    looked: Instant,
    queued: bool,
}

fn seconds(at: Option<SystemTime>) -> i64 {
    at.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

fn shelves() -> MutexGuard<'static, BTreeMap<PathBuf, Shelf>> {
    SHELVES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn free_bytes(root: &Path) -> u64 {
    #[cfg(test)]
    if tests::full(root) {
        return 0;
    }
    local::host_free_bytes(root)
}

impl Kept {
    fn on_disk(version: &Version) -> std::io::Result<Self> {
        let written = Some(std::fs::metadata(version.dir.join(MANIFEST))?.modified()?);
        let blob = |(i, name): (usize, &String)| {
            let size = std::fs::metadata(version.blob(i))?.len();
            Ok(Blob { name: name.clone(), size, data: None })
        };
        Ok(Self {
            display: version.display.clone(),
            modified: seconds(written),
            blobs: version.blobs.iter().enumerate().map(blob).collect::<std::io::Result<_>>()?,
            mark: Mark { number: version.number, written },
            ..Self::default()
        })
    }

    fn with_data_of(mut self, held: &mut Self) -> Self {
        for blob in &mut self.blobs {
            let same = held.blobs.iter_mut().find(|b| b.name == blob.name && b.size == blob.size);
            blob.data = same.and_then(|b| b.data.take());
        }
        self
    }

    fn read(&self, names: Option<&[String]>) -> Option<Result<Blobs, HRESULT>> {
        let all: Vec<&Blob> = match names {
            None => self.blobs.iter().collect(),
            Some(names) => {
                let mut wanted = Vec::with_capacity(names.len());
                for name in names {
                    match self.blobs.iter().find(|b| b.name == *name) {
                        Some(blob) => wanted.push(blob),
                        None => return Some(Err(E_GS_BLOB_NOT_FOUND)),
                    }
                }
                wanted
            }
        };
        let blobs = all.into_iter().map(|b| Some((b.name.clone(), b.data.as_ref()?.to_vec())));
        blobs.collect::<Option<Vec<_>>>().map(Ok)
    }
}

impl Shelf {
    fn sure(&self) -> bool {
        !self.unreadable && self.saves.values().all(|held| !held.doubt)
    }

    fn used(&self) -> u64 {
        self.saves.values().flat_map(|held| &held.blobs).map(|b| b.size).sum()
    }

    fn trim(&mut self) {
        let blobs = || self.saves.values().flat_map(|held| &held.blobs);
        if blobs().filter(|b| b.data.is_some()).map(|b| b.size).sum::<u64>() > DATA_MOST {
            self.saves.values_mut().flat_map(|held| &mut held.blobs).for_each(|b| b.data = None);
        }
    }

    fn settle(&mut self, name: &str, found: std::io::Result<Option<Kept>>) {
        let Some(held) = self.saves.get_mut(name) else {
            match found {
                Ok(Some(fresh)) => _ = self.saves.insert(name.to_owned(), fresh),
                Ok(None) => {}
                Err(_) => self.unreadable = true,
            }
            return;
        };
        if held.waiting > 0 {
            return;
        }
        match found {
            Ok(Some(fresh)) => {
                let ours = if held.sent == 0 { fresh.mark == held.mark } else { fresh.mark.number == held.mark.number + held.sent };
                *held = if ours && !held.doubt { fresh.with_data_of(held) } else { fresh };
            }
            Ok(None) => {
                self.saves.remove(name);
            }
            Err(_) => held.doubt = true,
        }
    }
}

fn kept(root: &Path, name: &str) -> std::io::Result<Option<Kept>> {
    load_named_version(&locate_container(root, name), name)?.as_ref().map(Kept::on_disk).transpose()
}

pub(super) fn fill(root: &Path) {
    let listed = listing(root, true);
    let mut found: BTreeMap<String, std::io::Result<Option<Kept>>> =
        listed.saves.into_iter().map(|(name, _)| (kept(root, &name), name)).map(|(k, n)| (n, k)).collect();
    let known: Vec<String> = shelves().get(root).map(|s| s.saves.keys().cloned().collect()).unwrap_or_default();
    for name in known {
        found.entry(name).or_insert_with_key(|name| kept(root, name));
    }
    let unreadable = !listed.whole || found.values().any(Result::is_err);
    let free = free_bytes(root);
    let mut shelves = shelves();
    let shelf = shelves.entry(root.to_owned()).or_insert_with(|| Shelf {
        saves: BTreeMap::new(),
        unreadable,
        free,
        looked: Instant::now(),
        queued: false,
    });
    for (name, found) in found {
        shelf.settle(&name, found);
    }
    (shelf.unreadable, shelf.free, shelf.looked) = (unreadable, free, Instant::now());
}

pub(super) fn opened(root: &Path) {
    if on() {
        fill(root);
        look_later(root, true);
    }
}

fn look_later(root: &Path, whole: bool) {
    {
        let mut shelves = shelves();
        let Some(shelf) = shelves.get_mut(root) else { return };
        if shelf.queued || !(whole || shelf.looked.elapsed() >= LOOK_AGAIN) {
            return;
        }
        shelf.queued = true;
    }
    let at = root.to_owned();
    if !background::aside(Box::new(move || look(&at, whole)))
        && let Some(shelf) = shelves().get_mut(root)
    {
        shelf.queued = false;
    }
}

fn look(root: &Path, whole: bool) {
    if let Some(shelf) = shelves().get_mut(root) {
        shelf.queued = false;
    }
    {
        let _saves = lock_storage();
        fill(root);
    }
    if !whole {
        return;
    }
    let mut read = 0;
    let names: Vec<String> = shelves().get(root).map(|s| s.saves.keys().cloned().collect()).unwrap_or_default();
    for name in names {
        let _saves = lock_storage();
        let Ok(Some(version)) = load_named_version(&locate_container(root, &name), &name) else { continue };
        read += version.sizes().iter().map(|(_, size)| size).sum::<u64>();
        if read > DATA_MOST {
            return;
        }
        let blobs = version.blobs.iter().enumerate().filter_map(|(i, blob)| {
            let file = std::fs::File::open(version.blob(i)).ok()?;
            let size = file.metadata().ok()?.len();
            Some((blob.clone(), read_payload(file, size, |_| super::NO_ACCESS).ok()?))
        });
        read_from_disk(root, &name, version.number, &blobs.collect::<Vec<_>>());
    }
}

fn answer<T>(root: &Path, of: impl FnOnce(&Shelf) -> Option<T>) -> Option<T> {
    if !on() {
        return None;
    }
    let answer = shelves().get(root).and_then(of);
    look_later(root, false);
    answer
}

pub(super) fn infos(root: &Path) -> Option<Vec<Info>> {
    answer(root, |shelf| {
        shelf.sure().then(|| {
            let infos = shelf.saves.iter().map(|(name, held)| Info {
                name: name.clone(),
                display: held.display.clone(),
                modified: held.modified,
                sizes: held.blobs.iter().map(|b| (b.name.clone(), b.size)).collect(),
            });
            infos.collect()
        })
    })
}

pub(super) fn remaining(root: &Path) -> Option<u64> {
    answer(root, |shelf| shelf.sure().then(|| PER_USER_LIMIT.saturating_sub(shelf.used()).min(shelf.free)))
}

pub(super) fn sizes(root: &Path, name: &str) -> Option<Vec<(String, u64)>> {
    answer(root, |shelf| match shelf.saves.get(name) {
        Some(held) if held.doubt => None,
        Some(held) => Some(held.blobs.iter().map(|b| (b.name.clone(), b.size)).collect()),
        None => (!shelf.unreadable).then(Vec::new),
    })
}

pub(super) fn read(root: &Path, name: &str, names: Option<&[String]>) -> Option<Result<Blobs, HRESULT>> {
    answer(root, |shelf| match shelf.saves.get(name) {
        Some(held) if held.doubt => None,
        Some(held) => held.read(names),
        None => (!shelf.unreadable).then_some(Err(E_GS_BLOB_NOT_FOUND)),
    })
}

pub(super) fn read_from_disk(root: &Path, name: &str, number: u64, blobs: &[(String, Vec<u8>)]) {
    let mut shelves = shelves();
    let Some(shelf) = shelves.get_mut(root) else { return };
    let Some(held) = shelf.saves.get_mut(name) else { return };
    if held.waiting > 0 || held.doubt || held.mark.number != number {
        return;
    }
    for (name, data) in blobs {
        if let Some(blob) = held.blobs.iter_mut().find(|b| b.name == *name && b.size == data.len() as u64) {
            blob.data = Some(data.as_slice().into());
        }
    }
    shelf.trim();
}

pub(super) fn sent(update: &Update) {
    let Some(root) = update.dir.parent().filter(|_| on()) else { return };
    let mut shelves = shelves();
    let Some(shelf) = shelves.get_mut(root) else { return };
    let held = shelf.saves.entry(update.name.clone()).or_default();
    if let Some(display) = &update.display {
        held.display.clone_from(display);
    }
    for (name, data) in &update.changes {
        held.blobs.retain(|b| b.name != *name);
        if let Some(data) = data {
            let size = data.len() as u64;
            shelf.free = shelf.free.saturating_sub(size);
            held.blobs.push(Blob { name: name.clone(), size, data: Some(data.as_slice().into()) });
        }
    }
    held.blobs.sort_by(|a, b| a.name.cmp(&b.name));
    held.modified = seconds(Some(SystemTime::now()));
    held.waiting += 1;
    held.sent += 1;
    shelf.trim();
}

pub(super) fn written(dir: &Path, name: &str, whole: bool) {
    let Some(root) = dir.parent().filter(|_| on()) else { return };
    {
        let mut shelves = shelves();
        let Some(held) = shelves.get_mut(root).and_then(|s| s.saves.get_mut(name)) else { return };
        held.waiting = held.waiting.saturating_sub(1);
        held.doubt |= !whole;
        if held.waiting > 0 {
            return;
        }
    }
    let _saves = lock_storage();
    let (found, free) = (kept(root, name), free_bytes(root));
    if let Some(shelf) = shelves().get_mut(root) {
        shelf.settle(name, found);
        shelf.free = free;
    }
}

pub(super) fn deleted(root: &Path, name: &str, gone: bool) {
    let mut shelves = shelves();
    let Some(shelf) = shelves.get_mut(root) else { return };
    match shelf.saves.get_mut(name) {
        Some(held) if !gone || held.waiting > 0 => held.doubt = true,
        _ => {
            shelf.saves.remove(name);
        }
    }
}
