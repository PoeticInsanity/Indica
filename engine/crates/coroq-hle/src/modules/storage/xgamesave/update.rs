// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_char;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{
    AsyncBlock, Container, E_GS_OUT_OF_LOCAL_STORAGE, E_GS_QUOTA_EXCEEDED, E_GS_UPDATE_TOO_BIG,
    E_INVALIDARG, HRESULT, MANIFEST, NO_ACCESS, PER_USER_LIMIT, S_OK, This, calls, current, get,
    give, held, local, manifest, put, shelf, slow, take, text, used_bytes, waits, xasync,
};

use super::{Failure, failure, failure::Phase as FailurePhase};

mod order;
pub(super) mod background;
#[cfg(test)]
mod late_tests;
#[cfg(test)]
mod space_tests;

use order::{Attempt, Phase, Watch};

const UPDATE_LIMIT: usize = 16 << 20;
static SUBMIT: u8 = 0;

static COUNTED: OnceLock<&'static str> = OnceLock::new();
static COUNTED_SAVES: AtomicU64 = AtomicU64::new(0);

pub fn count_saves(prefix: &'static str) {
    let _ = COUNTED.set(prefix);
}

pub fn saves() -> u64 {
    COUNTED_SAVES.load(Ordering::Acquire)
}

static SETTINGS: OnceLock<&'static str> = OnceLock::new();
static SETTINGS_SAVES: AtomicU64 = AtomicU64::new(0);

pub fn count_settings_saves(container: &'static str) {
    let _ = SETTINGS.set(container);
}

pub fn settings_saves() -> u64 {
    SETTINGS_SAVES.load(Ordering::Acquire)
}

static OPEN: AtomicU64 = AtomicU64::new(0);
static OPENED_AT: AtomicU64 = AtomicU64::new(0);
static SAVED_AT: AtomicU64 = AtomicU64::new(0);

pub fn saving() -> bool {
    const SAVE_LONGEST: Duration = Duration::from_secs(30);
    OPEN.load(Ordering::Acquire) > 0
        && clock().saturating_sub(OPENED_AT.load(Ordering::Acquire)) < SAVE_LONGEST.as_millis() as u64
}

pub fn since_last_save() -> Option<Duration> {
    match SAVED_AT.load(Ordering::Acquire) {
        0 => None,
        at => Some(Duration::from_millis(clock().saturating_sub(at))),
    }
}

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

fn saved(container: &str, attempt: &mut Attempt) {
    attempt.announced();
    SAVED_AT.store(clock(), Ordering::Release);
    if COUNTED
        .get()
        .is_some_and(|prefix| container.starts_with(prefix))
    {
        COUNTED_SAVES.fetch_add(1, Ordering::AcqRel);
    }
    if SETTINGS.get().is_some_and(|name| container == *name) {
        SETTINGS_SAVES.fetch_add(1, Ordering::AcqRel);
    }
}

pub(super) struct Update {
    watch: Option<Watch>,
    pub(super) name: String,
    pub(super) dir: PathBuf,
    pub(super) display: Option<String>,
    pub(super) changes: Vec<(String, Option<Vec<u8>>)>,
    _open: Open,
}

static OPEN_ON: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn open_folders() -> MutexGuard<'static, Vec<PathBuf>> {
    OPEN_ON.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn open_on(dir: &Path) -> bool {
    open_folders().iter().any(|open| open == dir)
}

struct Open(PathBuf);

impl Open {
    fn on(dir: &Path) -> Self {
        open_folders().push(dir.to_owned());
        Self(dir.to_owned())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let mut folders = open_folders();
        if let Some(at) = folders.iter().position(|open| *open == self.0) {
            folders.swap_remove(at);
        }
    }
}

pub(super) enum Source<'a> {
    Data(&'a [u8]),
    Kept(PathBuf),
}

pub(super) fn commit(
    dir: &Path,
    number: u64,
    name: &str,
    display: &str,
    blobs: &[(&str, Source<'_>)],
) -> std::io::Result<()> {
    write_version(dir, number, name, display, blobs, &mut Attempt::default()).map_err(|(_, e)| e)
}

fn write_version(
    dir: &Path,
    number: u64,
    name: &str,
    display: &str,
    blobs: &[(&str, Source<'_>)],
    attempt: &mut Attempt,
) -> Result<(), (FailurePhase, std::io::Error)> {
    let staged = dir.join(format!("v{number}.new"));
    let mut stage = || -> std::io::Result<()> {
        attempt.enter(Phase::Write);
        if staged.exists() {
            std::fs::remove_dir_all(&staged)?;
        }
        std::fs::create_dir_all(&staged)?;
        let names: Vec<&str> = blobs.iter().map(|(n, _)| *n).collect();
        let manifest = manifest(name, display, &names);
        stage_kept(
            &staged,
            blobs,
            manifest.len(),
            |from, to| {
                held::retry("keep_blob", || {
                    let _ = std::fs::remove_file(to);
                    std::fs::hard_link(from, to)
                })
            },
            |dir| space_checked().then(|| local::host_free_bytes(dir)).filter(|&free| free != u64::MAX),
        )?;
        let mut write = |path: PathBuf, data: &[u8], last: bool| -> std::io::Result<()> {
            held::retry("write_blob", || {
                let mut file = std::fs::File::create(&path)?;
                file.write_all(data)?;
                attempt.enter(Phase::Flush);
                file.sync_all()?;
                attempt.enter(Phase::Close);
                drop(file);
                Ok(())
            })?;
            if !last {
                attempt.enter(Phase::Write);
            }
            Ok(())
        };
        for (i, (_, source)) in blobs.iter().enumerate() {
            if let Source::Data(data) = source {
                write(staged.join(i.to_string()), data, false)?;
            }
        }
        write(staged.join(MANIFEST), &manifest, true)?;
        Ok(())
    };
    stage().map_err(|e| (FailurePhase::Stage, e))?;
    attempt.enter(Phase::Confirmed);
    held::retry("commit_version", || std::fs::rename(&staged, dir.join(format!("v{number}"))))
        .map_err(|e| (FailurePhase::Publish, e))?;
    attempt.enter(Phase::Published);
    super::snapshots::committed();
    Ok(())
}

fn stage_kept(
    staged: &Path,
    blobs: &[(&str, Source<'_>)],
    manifest_len: usize,
    link: impl Fn(&Path, &Path) -> std::io::Result<()>,
    free: impl FnOnce(&Path) -> Option<u64>,
) -> std::io::Result<()> {
    let mut needed = manifest_len as u64;
    let mut copies = Vec::new();
    for (i, (_, source)) in blobs.iter().enumerate() {
        match source {
            Source::Data(data) => needed = needed.saturating_add(data.len() as u64),
            Source::Kept(from) => {
                let to = staged.join(i.to_string());
                if link(from, &to).is_err() {
                    needed = needed.saturating_add(std::fs::metadata(from)?.len());
                    copies.push((from, to));
                }
            }
        }
    }
    if !copies.is_empty()
        && let Some(free) = free(staged)
        && needed > free
    {
        tracing::warn!(needed, free, copies = copies.len(), "game save: no room to copy the unchanged blobs");
        return Err(std::io::ErrorKind::StorageFull.into());
    }
    for (from, to) in copies {
        held::retry("keep_blob", || {
            let _ = std::fs::remove_file(&to);
            copy_flushed(from, &to)
        })?;
    }
    Ok(())
}

fn copy_flushed(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut source = std::fs::File::open(from)?;
    let mut target = std::fs::File::create_new(to)?;
    std::io::copy(&mut source, &mut target)?;
    target.sync_all()
}

fn space_checked() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("COROQ_SAVE_SPACE_CHECK").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "game save: unchanged blobs are linked first, and a copy that would not fit refuses the update (COROQ_SAVE_SPACE_CHECK)"
        );
        on
    });
    *ON
}

fn no_room(written: u64, replaced: u64, used: u64, free: u64) -> Option<HRESULT> {
    if written > PER_USER_LIMIT.saturating_sub(used) + replaced {
        Some(E_GS_QUOTA_EXCEEDED)
    } else if written > free {
        Some(E_GS_OUT_OF_LOCAL_STORAGE)
    } else {
        None
    }
}

#[cfg(test)]
impl Update {
    pub(super) fn of_test(dir: &Path, name: &str, changes: Vec<(String, Option<Vec<u8>>)>) -> Self {
        Self { watch: None, name: name.to_owned(), dir: dir.to_owned(), display: None, changes, _open: Open::on(dir) }
    }

    pub(super) fn written_now(&self) -> Result<(), Failure> {
        self.submit(&mut Attempt::default())
    }
}

impl Update {
    fn submit(&self, attempt: &mut Attempt) -> Result<(), Failure> {
        let _saves = super::lock_storage();
        attempt.enter(Phase::Inspect);
        let current = match current(&self.dir) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(attempt.io_error(FailurePhase::Current, &self.dir, &e)),
        };
        if let Some(other) = current.as_ref().filter(|v| v.name != self.name) {
            super::say_another_save(&self.dir, &other.name);
            return Err(Failure::refusal(FailurePhase::Current, NO_ACCESS));
        }
        let mut blobs: Vec<(&str, Source<'_>)> = current
            .iter()
            .flat_map(|v| {
                let kept = v.blobs.iter().enumerate();
                kept.map(|(i, n)| (n.as_str(), Source::Kept(v.blob(i))))
            })
            .collect();
        for (name, data) in &self.changes {
            blobs.retain(|(n, _)| n != name);
            if let Some(data) = data {
                blobs.push((name, Source::Data(data)));
            }
        }
        blobs.sort_by(|a, b| a.0.cmp(b.0));
        let written: usize = blobs
            .iter()
            .map(|(_, s)| match s {
                Source::Data(d) => d.len(),
                Source::Kept(_) => 0,
            })
            .sum();
        attempt.enter(Phase::Capacity);
        if written > UPDATE_LIMIT {
            return Err(Failure::refusal(FailurePhase::Capacity, E_GS_UPDATE_TOO_BIG));
        }
        let replaced: u64 = current.as_ref().map_or(0, |v| {
            let sizes = v.sizes();
            let changed = sizes
                .iter()
                .filter(|(n, _)| self.changes.iter().any(|(c, _)| c == n));
            changed.map(|(_, size)| size).sum()
        });
        let root = self.dir.parent().unwrap_or(&self.dir);
        let free = shelf::free_bytes(root);
        let used = used_bytes(root);
        if let Some(hr) = no_room(written as u64, replaced, used, free) {
            return Err(Failure::refusal(FailurePhase::Capacity, hr));
        }
        let display = self.display.as_deref();
        let display = display.or(current.as_ref().map(|v| v.display.as_str()));
        let number = current.as_ref().map_or(1, |v| v.number + 1);
        if let Err((phase, e)) = write_version(
            &self.dir,
            number,
            &self.name,
            display.unwrap_or(""),
            &blobs,
            attempt,
        ) {
            return Err(attempt.io_error(phase, &self.dir, &e));
        }
        if let Some(old) = &current {
            let _ = std::fs::remove_dir_all(&old.dir);
        }
        Ok(())
    }
}

pub(super) extern "system" fn create_update(
    _: This,
    container: *const Container,
    display: *const c_char,
    out: *mut *mut Update,
) -> HRESULT {
    let Some(c) = get(container) else {
        return E_INVALIDARG;
    };
    slow::begins();
    let hr = put(
        out,
        give(Update {
            watch: Watch::new(),
            name: c.name.clone(),
            dir: c.dir.clone(),
            display: text(display),
            changes: Vec::new(),
            _open: Open::on(&c.dir),
        }),
    );
    if hr >= 0 {
        OPEN.fetch_add(1, Ordering::AcqRel);
        OPENED_AT.store(clock(), Ordering::Release);
    }
    calls::say("open update", &c.name, hr, Vec::new);
    hr
}
pub(super) extern "system" fn close_update(_: This, update: *mut Update) {
    if !update.is_null() {
        let _ = OPEN.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
    }
    take(update);
}

pub(super) extern "system" fn submit_blob_write(
    _: This,
    update: *mut Update,
    name: *const c_char,
    data: *const u8,
    size: usize,
) -> HRESULT {
    let started = failure::start();
    let refuse = |hr| Failure::refusal(FailurePhase::Write, hr).report(started);
    let Some(update) = (unsafe { update.as_mut() }) else {
        return refuse(E_INVALIDARG);
    };
    let Some(name) = text(name) else {
        return refuse(order::rejected(update.watch.as_ref(), E_INVALIDARG));
    };
    if name.is_empty() || (data.is_null() && size > 0) {
        return refuse(order::rejected(update.watch.as_ref(), E_INVALIDARG));
    }
    if size > UPDATE_LIMIT {
        return refuse(order::rejected(update.watch.as_ref(), E_GS_UPDATE_TOO_BIG));
    }
    let data = if size == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(data, size) }.to_vec()
    };
    update.changes.push((name, Some(data)));
    S_OK
}

pub(super) extern "system" fn submit_blob_delete(
    _: This,
    update: *mut Update,
    name: *const c_char,
) -> HRESULT {
    match (unsafe { update.as_mut() }, text(name)) {
        (Some(update), Some(name)) if !name.is_empty() => {
            update.changes.push((name, None));
            S_OK
        }
        _ => E_INVALIDARG,
    }
}

pub(super) extern "system" fn submit_update_async(
    _: This,
    update: *const Update,
    block: *mut AsyncBlock,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveSubmitUpdateAsync");
    let started = failure::start();
    if let Some(update) = get(update) {
        calls::say("send update", &update.name, S_OK, || {
            let blob = |(name, data): &(String, Option<Vec<u8>>)| match data {
                Some(data) => calls::Blob::whole(name, data),
                None => calls::Blob::sized(name, 0),
            };
            update.changes.iter().map(blob).collect()
        });
    }
    slow::begins();
    if background::enabled() && let Some(update) = get(update) {
        if let Some(result) = background::enqueue(update, block) {
            return result;
        }
    }
    let mut attempt = Attempt::default();
    let hr = match get(update) {
        Some(update) => {
            let turn = shelf::turn();
            if background::enabled() {
                background::drain();
            }
            shelf::sent(update);
            attempt = Attempt::begin(update.watch.as_ref());
            let hr = match update.submit(&mut attempt) {
                Ok(()) => {
                    saved(&update.name, &mut attempt);
                    S_OK
                }
                Err(error) => error.report(started),
            };
            shelf::written(&update.dir, &update.name, hr == S_OK);
            drop(turn);
            hr
        }
        None => Failure::refusal(FailurePhase::Submit, E_INVALIDARG).report(started),
    };
    attempt.submitted();
    let completing = failure::start();
    let result = xasync::finished(block, (&raw const SUBMIT).cast(), hr);
    attempt.finish(hr, result);
    if result < 0 {
        return Failure::refusal(FailurePhase::Completion, result).report(completing);
    }
    result
}
pub(super) extern "system" fn submit_update_result(_: This, block: *mut AsyncBlock) -> HRESULT {
    let none = std::ptr::null_mut();
    let hr = xasync::XAsyncGetResult(block, (&raw const SUBMIT).cast(), 0, none, none.cast());
    calls::say("result of an update", "", hr, Vec::new);
    hr
}
