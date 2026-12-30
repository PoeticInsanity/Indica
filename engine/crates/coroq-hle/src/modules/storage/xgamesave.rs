// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

mod calls;
mod failure;
mod held;
mod shelf;
mod slow;
mod snapshots;
mod update;

pub use failure::enabled as failure_diagnostics;
use failure::{Failure, Phase};
use update::{
    Source, close_update, commit, create_update, submit_blob_delete, submit_blob_write,
    submit_update_async, submit_update_result,
};
pub use update::{count_saves, count_settings_saves, saves, saving, settings_saves, since_last_save};

use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::{CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use coroq_base::disk_stands::{self, Place};

use super::{local, waits};
use crate::modules::online::xuser;
use crate::modules::system::xasync::{self, AsyncBlock, E_INVALIDARG};
use crate::modules::system::xgameruntime::{
    Guid, HRESULT, Interface, Methods, Object, S_OK, add_ref, missing, put, text,
};
use crate::runtime;

pub const PROVIDER: Guid = Guid::new(
    0x704c_3f58,
    0xe629,
    0x4cc2,
    [0xb1, 0x97, 0x30, 0x51, 0x1b, 0x99, 0x6f, 0xe2],
);
pub const IID_2026: Guid = Guid::new(
    0x1bff_f3af,
    0xf14a,
    0x40a3,
    [0x8e, 0x35, 0x9a, 0xda, 0x90, 0x65, 0x93, 0xf9],
);

pub static OBJECT: Object = Object::new("game save", &VTABLE);
pub const INTERFACES: &[Interface] =
    &[(PROVIDER, PROVIDER, &OBJECT), (PROVIDER, IID_2026, &OBJECT)];

pub const E_GS_INVALID_CONTAINER_NAME: HRESULT = 0x8083_0001_u32 as i32;
pub const NO_ACCESS: HRESULT = 0x8083_0002_u32 as i32;
pub const E_GS_OUT_OF_LOCAL_STORAGE: HRESULT = 0x8083_0003_u32 as i32;
pub const E_GS_UPDATE_TOO_BIG: HRESULT = 0x8083_0005_u32 as i32;
pub const E_GS_QUOTA_EXCEEDED: HRESULT = 0x8083_0006_u32 as i32;
pub const E_GS_PROVIDED_BUFFER_TOO_SMALL: HRESULT = 0x8083_0007_u32 as i32;
pub const E_GS_BLOB_NOT_FOUND: HRESULT = 0x8083_0008_u32 as i32;

const PER_USER_LIMIT: u64 = 256 << 20;
const MANIFEST: &str = "manifest";
const OLD_DISPLAY: &str = ".display";
const READABLE: usize = 100;

static SAVES: Mutex<()> = Mutex::new(());

pub(crate) fn flush_updates() {
    update::background::drain();
}

pub fn drain_on_exit(at: &'static str) {
    update::background::drain_on_exit(at);
}

pub(crate) fn unwritten_after(limit: Duration) -> u64 {
    update::background::drain_for(limit)
}

pub(crate) fn at_orderly_exit() {
    drain_on_exit("the orderly exit");
    snapshots::on_exit();
}

fn hold_save_lock() -> std::sync::MutexGuard<'static, ()> {
    flush_updates();
    lock_storage()
}

fn lock_storage() -> std::sync::MutexGuard<'static, ()> {
    let saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    slow::wait();
    disk_stands::here(Place::Saves);
    saves
}

fn file_name(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn decode(file: &str) -> Option<String> {
    if file.contains('.') {
        return None;
    }
    let mut out = Vec::new();
    let mut bytes = file.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(coroq_base::hex::number(std::str::from_utf8(&hex).ok()?)?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

fn folder_name(name: &str) -> String {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    let mut readable = file_name(name);
    readable.truncate(READABLE);
    format!("{readable}~{hash:016x}")
}

fn locate_container(root: &Path, name: &str) -> PathBuf {
    root.join(folder_name(name))
}

fn names_a_container(folder: &str) -> bool {
    folder.rsplit_once('~').is_some_and(|(readable, hash)| {
        if readable.len() == READABLE {
            hash.len() == 16 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        } else {
            decode(readable).is_some_and(|name| folder_name(&name) == folder)
        }
    })
}

fn follows_name_rules(name: &str) -> bool {
    let (path, file) = name.rsplit_once('/').unwrap_or(("", name));
    name.len() <= 256
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'/')
        && !file.is_empty()
        && !file.ends_with('.')
        && !file.contains("..")
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

struct Version {
    dir: PathBuf,
    number: u64,
    name: String,
    display: String,
    blobs: Vec<String>,
}

fn manifest(name: &str, display: &str, blobs: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for s in [name, display].into_iter().chain(blobs.iter().copied()) {
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out
}

impl Version {
    fn blob(&self, i: usize) -> PathBuf {
        self.dir.join(i.to_string())
    }

    fn holds(&self, blobs: &[(String, Vec<u8>)]) -> bool {
        blobs.iter().all(|(name, data)| {
            let at = self.blobs.iter().position(|held| held == name);
            at.is_some_and(|i| std::fs::read(self.blob(i)).is_ok_and(|held| held == *data))
        })
    }

    fn sizes(&self) -> Vec<(String, u64)> {
        let size = |i| std::fs::metadata(self.blob(i)).map_or(0, |m| m.len());
        let blobs = self.blobs.iter().enumerate();
        blobs.map(|(i, n)| (n.clone(), size(i))).collect()
    }
}

fn read_manifest_names(bytes: &[u8]) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let (len, tail) = rest.split_first_chunk::<4>()?;
        let len = u32::from_le_bytes(*len) as usize;
        out.push(String::from_utf8(tail.get(..len)?.to_vec()).ok()?);
        rest = &tail[len..];
    }
    (out.len() >= 2).then_some(out)
}

fn current(dir: &Path) -> std::io::Result<Option<Version>> {
    let mut committed = Vec::new();
    for entry in std::fs::read_dir(dir)?.flatten() {
        let file = entry.file_name();
        let file = file.to_string_lossy();
        if file.ends_with(".new") {
            let _ = std::fs::remove_dir_all(entry.path());
        } else if let Some(n) = file.strip_prefix('v').and_then(|n| n.parse::<u64>().ok()) {
            committed.push(n);
        }
    }
    committed.sort_unstable();
    if committed.is_empty() {
        return Ok(None);
    }
    let mut last_error = None;
    for (at, &number) in committed.iter().enumerate().rev() {
        match read_version(dir, number) {
            Ok(version) => {
                for newer in &committed[at + 1..] {
                    let from = dir.join(format!("v{newer}"));
                    let mut to = dir.join(format!("broken-v{newer}"));
                    let mut n = 1;
                    while to.exists() {
                        to = dir.join(format!("broken-v{newer}-{n}"));
                        n += 1;
                    }
                    std::fs::rename(&from, &to)?;
                    tracing::warn!(
                        dir = %dir.display(),
                        used = number,
                        unreadable = newer,
                        kept_as = %to.display(),
                        "save: a newer version is unreadable; the last good one is used and the unreadable one is kept aside"
                    );
                }
                for old in &committed[..at] {
                    let _ = std::fs::remove_dir_all(dir.join(format!("v{old}")));
                }
                return Ok(Some(version));
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::NotFound) => {
                last_error = Some(e)
            }
            Err(e) => return Err(e),
        }
    }
    Err(last_error.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "bad save manifest")))
}

fn read_version(dir: &Path, number: u64) -> std::io::Result<Version> {
    let version = dir.join(format!("v{number}"));
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "bad save manifest");
    let manifest = held::retry("read_manifest", || std::fs::read(version.join(MANIFEST)))?;
    let mut names = read_manifest_names(&manifest).ok_or_else(bad)?;
    let blobs = names.split_off(2);
    let [name, display] = <[String; 2]>::try_from(names).map_err(|_| bad())?;
    if (0..blobs.len()).any(|i| !version.join(i.to_string()).is_file()) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "save version with a missing blob"));
    }
    Ok(Version {
        dir: version,
        number,
        name,
        display,
        blobs,
    })
}

fn load_named_version(dir: &Path, name: &str) -> std::io::Result<Option<Version>> {
    match current(dir) {
        Ok(v) => Ok(v.filter(|v| v.name == name)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

struct Listing {
    saves: Vec<(String, PathBuf)>,
    whole: bool,
}

fn containers(root: &Path) -> Vec<(String, PathBuf)> {
    listing(root, true).saves
}

fn listing(root: &Path, convert_old: bool) -> Listing {
    let mut out = Vec::new();
    let mut whole = true;
    let patient = Cell::new(true);
    let entries = std::fs::read_dir(root).inspect_err(|_| whole = false);
    for entry in entries.into_iter().flatten() {
        let Ok(entry) = entry.inspect_err(|_| whole = false) else { continue };
        let path = entry.path();
        let file = entry.file_name().to_string_lossy().into_owned();
        if !std::fs::metadata(&path).inspect_err(|_| whole = false).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        if file.ends_with(".gone") {
            let _ = std::fs::remove_dir_all(&path);
        } else if names_a_container(&file) {
            match current(&path) {
                Ok(Some(v)) if folder_name(&v.name) == file => out.push((v.name, path)),
                Ok(Some(v)) => say_another_save(&path, &v.name),
                Ok(None) => {}
                Err(e) => {
                    whole = false;
                    say_unreadable(&path, &e);
                }
            }
        } else if file.contains('~') || !path.join(OLD_DISPLAY).is_file() {
            leave_in_place(&path);
        } else if let Some(name) = decode(&file) {
            match convert_old.then(|| migrate(root, &name, &path, &patient)).flatten() {
                Some(dir) => out.push((name, dir)),
                None => whole = false,
            }
        }
    }
    out.sort();
    out.dedup();
    Listing { saves: out, whole }
}

fn first_look(folder: &Path) -> bool {
    static SAID: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    SAID.lock().unwrap_or_else(|e| e.into_inner()).insert(folder.to_owned())
}

fn say_another_save(folder: &Path, held: &str) {
    if first_look(folder) {
        tracing::warn!(
            folder = %folder.file_name().unwrap_or_default().display(),
            held,
            "game save: the index in this folder names another save; the game is not given it, and cannot save under this \
             folder's own name until the folder is moved away"
        );
    }
}

fn say_unreadable(folder: &Path, e: &std::io::Error) {
    if first_look(folder) {
        tracing::warn!(
            folder = %folder.file_name().unwrap_or_default().display(),
            "game save: this save cannot be read, the game does not see it for now: {e}"
        );
    }
}

fn leave_in_place(folder: &Path) -> bool {
    let first = first_look(folder);
    if first {
        tracing::info!(
            folder = %folder.file_name().unwrap_or_default().display(),
            "game save: this folder is not one of the game's saves; it is left in place"
        );
    }
    first
}

fn beside(old: &Path) -> PathBuf {
    let folder = old.file_name().unwrap_or_default().to_string_lossy();
    let mut aside = old.with_file_name(format!("{folder}~old"));
    let mut n = 1;
    while aside.exists() {
        aside = old.with_file_name(format!("{folder}~old-{n}"));
        n += 1;
    }
    aside
}

fn set_date(file: &Path, at: SystemTime) -> std::io::Result<()> {
    std::fs::File::options().write(true).open(file)?.set_modified(at)
}

fn migrate(root: &Path, name: &str, old: &Path, patient: &Cell<bool>) -> Option<PathBuf> {
    static UNLISTED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    let unlisted = || UNLISTED.lock().unwrap_or_else(|e| e.into_inner());
    let late = unlisted().contains(old);
    if late && update::open_on(&locate_container(root, name)) {
        return None;
    }
    let moved = convert(root, name, old, late, patient);
    if moved.is_none() {
        unlisted().insert(old.to_owned());
    } else if !old.exists() {
        unlisted().remove(old);
    }
    moved
}

fn convert(root: &Path, name: &str, old: &Path, late: bool, patient: &Cell<bool>) -> Option<PathBuf> {
    let started = failure::start();
    let dir = locate_container(root, name);
    let not_yet = |file: &Path, e: std::io::Error| -> Option<PathBuf> {
        if started.is_some() {
            Failure::io(Phase::Migration, &e).report(started);
        } else if first_look(file) {
            tracing::warn!(
                container = name,
                file = %file.display(),
                "game save: not moved to the versioned layout yet, it is tried again each time the game lists its saves: {e}"
            );
        }
        None
    };
    let held = match current(&dir) {
        Ok(held) => held,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return not_yet(&dir, e),
    };
    if let Some(other) = held.as_ref().filter(|version| version.name != name) {
        say_another_save(&dir, &other.name);
        return None;
    }
    let stays = |e: std::io::Error| {
        if started.is_some() {
            Failure::io(Phase::Migration, &e).report(started);
        } else if first_look(old) {
            tracing::warn!(
                container = name,
                "game save: moved to the versioned layout; its old folder cannot be moved away yet, it is tried again each \
                 time the game lists its saves: {e}"
            );
        }
    };
    let read = |file: &Path| {
        if late {
            return std::fs::read(file);
        }
        if !patient.get() {
            return held::retry_briefly("read_old_save", || std::fs::read(file));
        }
        let read = held::retry("read_old_save", || std::fs::read(file));
        patient.set(!read.as_ref().is_err_and(held::held));
        read
    };
    let text = |bytes| String::from_utf8(bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e));
    let display = match read(&old.join(OLD_DISPLAY)).and_then(text) {
        Ok(display) => display,
        Err(e) => return not_yet(&old.join(OLD_DISPLAY), e),
    };
    let mut blobs: Vec<(String, Vec<u8>)> = Vec::new();
    let mut saved_at = None;
    let mut foreign = false;
    let entries = match std::fs::read_dir(old) {
        Ok(entries) => entries,
        Err(e) => return not_yet(old, e),
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => return not_yet(old, e),
        };
        if entry.file_name() == OLD_DISPLAY {
            continue;
        }
        let blob = entry.file_name().to_str().and_then(decode);
        let Some(blob) = blob.filter(|_| !entry.file_type().is_ok_and(|t| t.is_dir())) else {
            foreign = true;
            continue;
        };
        match read(&entry.path()) {
            Ok(data) => {
                saved_at = saved_at.max(entry.metadata().and_then(|m| m.modified()).ok());
                blobs.push((blob, data));
            }
            Err(e) => return not_yet(&entry.path(), e),
        }
    }
    blobs.sort();
    match held {
        Some(version) if !version.holds(&blobs) => {
            let aside = beside(old);
            if let Err(e) = std::fs::rename(old, &aside) {
                return not_yet(old, e);
            }
            tracing::warn!(
                container = name,
                kept_as = %aside.display(),
                "game save: a folder of the old layout holds another save of this name; the game keeps the one it has been \
                 using, and the folder is kept aside"
            );
            return Some(dir);
        }
        Some(_) => {}
        None => {
            let sources: Vec<_> = blobs
                .iter()
                .map(|(n, d)| (n.as_str(), Source::Data(d)))
                .collect();
            if let Err(e) = commit(&dir, 1, name, &display, &sources) {
                return not_yet(&dir, e);
            }
            if let Some(Err(e)) = saved_at.map(|at| set_date(&dir.join("v1").join(MANIFEST), at)) {
                tracing::info!(container = name, "game save: moved to the versioned layout without its date: {e}");
            }
        }
    }
    if foreign || late {
        let aside = beside(old);
        if let Err(e) = std::fs::rename(old, &aside) {
            stays(e);
            return Some(dir);
        }
        tracing::info!(
            container = name,
            kept_as = %aside.display(),
            foreign,
            late,
            "game save: moved to the versioned layout; its old folder also held files that are not the game's, or the game \
             had already listed its saves without it, and is kept aside"
        );
        return Some(dir);
    }
    let gone = old.with_extension("gone");
    let _ = std::fs::remove_dir_all(&gone);
    if let Err(e) = std::fs::rename(old, &gone) {
        stays(e);
        return Some(dir);
    }
    let _ = std::fs::remove_dir_all(&gone);
    if started.is_none() {
        tracing::debug!(container = name, "game save: moved to the versioned layout");
    }
    Some(dir)
}

fn used_bytes(root: &Path) -> u64 {
    listing(root, false)
        .saves
        .iter()
        .filter_map(|(name, dir)| load_named_version(dir, name).ok().flatten())
        .map(|v| v.sizes().iter().map(|(_, size)| size).sum::<u64>())
        .sum()
}

struct Provider {
    root: PathBuf,
}
struct Container {
    name: String,
    dir: PathBuf,
}

fn get<'a, T>(handle: *const T) -> Option<&'a T> {
    unsafe { handle.as_ref() }
}
fn give<T>(value: T) -> *mut T {
    Box::into_raw(Box::new(value))
}
fn take<T>(handle: *mut T) {
    if !handle.is_null() {
        drop(unsafe { Box::from_raw(handle) });
    }
}

impl Provider {
    fn open(saves: &Path, config: Option<&str>) -> Result<Provider, HRESULT> {
        let config = config.filter(|c| !c.is_empty()).unwrap_or("default");
        let root = saves
            .join(format!("{:016X}", xuser::XUID))
            .join(file_name(config));
        std::fs::create_dir_all(&root).map_err(|_| NO_ACCESS)?;
        let _saves = hold_save_lock();
        containers(&root);
        shelf::opened(&root);
        Ok(Provider { root })
    }

    fn remaining(&self) -> u64 {
        slow::begins();
        if let Some(left) = shelf::remaining(&self.root) {
            return left;
        }
        let _saves = hold_save_lock();
        remaining(&self.root)
    }

    fn container(&self, name: &str) -> Container {
        Container {
            name: name.to_owned(),
            dir: locate_container(&self.root, name),
        }
    }
}

fn remaining(root: &Path) -> u64 {
    PER_USER_LIMIT
        .saturating_sub(used_bytes(root))
        .min(shelf::free_bytes(root))
}

fn report_io_error(phase: Phase, dir: &Path, e: &std::io::Error) -> Failure {
    if !failure_diagnostics() {
        tracing::warn!(dir = %dir.display(), %e, "game save: failed");
    }
    Failure::io(phase, e)
}

fn delete(root: &Path, name: &str) -> HRESULT {
    let _saves = hold_save_lock();
    let hr = delete_held(root, name);
    shelf::deleted(root, name, hr == S_OK);
    hr
}

fn delete_held(root: &Path, name: &str) -> HRESULT {
    let started = failure::start();
    let dir = locate_container(root, name);
    match load_named_version(&dir, name) {
        Ok(Some(_)) => {}
        Ok(None) => return S_OK,
        Err(e) => return report_io_error(Phase::Delete, &dir, &e).report(started),
    }
    let old = root.join(file_name(name));
    if old.join(OLD_DISPLAY).is_file() {
        let aside = beside(&old);
        if let Err(e) = held::retry("set_old_save_aside", || std::fs::rename(&old, &aside)) {
            return report_io_error(Phase::Delete, &old, &e).report(started);
        }
        tracing::info!(
            container = name,
            kept_as = %aside.display(),
            "game save: deleted by the game; its folder of the old layout was still there, and is kept aside"
        );
    }
    let gone = dir.with_extension("gone");
    let _ = std::fs::remove_dir_all(&gone);
    if let Err(e) = held::retry("delete_container", || std::fs::rename(&dir, &gone)) {
        return report_io_error(Phase::Delete, &dir, &e).report(started);
    }
    let _ = std::fs::remove_dir_all(&gone);
    S_OK
}

fn blob_size(bytes: u64) -> Result<u32, HRESULT> {
    u32::try_from(bytes).map_err(|_| NO_ACCESS)
}

fn read_payload(
    file: impl std::io::Read,
    expected: u64,
    failed: impl Fn(std::io::Error) -> HRESULT,
) -> Result<Vec<u8>, HRESULT> {
    use std::io::Read;
    let size = blob_size(expected)?;
    let mut data = Vec::new();
    data.try_reserve_exact(size as usize + 1).map_err(|_| NO_ACCESS)?;
    file.take(expected + 1).read_to_end(&mut data).map_err(failed)?;
    if data.len() != size as usize {
        return Err(NO_ACCESS);
    }
    Ok(data)
}

fn read(c: &Container, names: Option<Vec<String>>) -> Result<Vec<(String, Vec<u8>)>, HRESULT> {
    let root = c.dir.parent().unwrap_or(&c.dir);
    if let Some(read) = shelf::read(root, &c.name, names.as_deref()) {
        return read;
    }
    let started = failure::start();
    let failed = |e| report_io_error(Phase::Read, &c.dir, &e).report(started);
    let _saves = hold_save_lock();
    let version = load_named_version(&c.dir, &c.name)
        .map_err(failed)?
        .ok_or(E_GS_BLOB_NOT_FOUND)?;
    let read_at = |i, name| {
        let file = held::retry("read_blob", || std::fs::File::open(version.blob(i))).map_err(failed)?;
        let expected = file.metadata().map_err(failed)?.len();
        let data = read_payload(file, expected, failed)?;
        Ok((name, data))
    };
    let read: Result<Vec<_>, HRESULT> = match names {
        None => version
            .blobs
            .iter()
            .enumerate()
            .map(|(i, name)| read_at(i, name.clone()))
            .collect(),
        Some(names) => names
            .into_iter()
            .map(|name| {
                let i = version
                    .blobs
                    .iter()
                    .position(|b| *b == name)
                    .ok_or(E_GS_BLOB_NOT_FOUND)?;
                read_at(i, name)
            })
            .collect(),
    };
    if let Ok(blobs) = &read {
        shelf::read_from_disk(root, &c.name, version.number, blobs);
    }
    read
}

fn read_said(c: &Container, names: Option<Vec<String>>) -> Result<Vec<(String, Vec<u8>)>, HRESULT> {
    let read = read(c, names);
    calls::say("read blobs", &c.name, read.as_ref().err().copied().unwrap_or(S_OK), || {
        read.iter().flatten().map(|(name, data)| calls::Blob::whole(name, data)).collect()
    });
    read
}

const BLOB: usize = 24;

fn layout(blobs: &[(String, Vec<u8>)], base: usize) -> Result<Vec<u8>, HRESULT> {
    let headers = blobs.len().checked_mul(BLOB).ok_or(NO_ACCESS)?;
    let total = blobs
        .iter()
        .try_fold(headers, |len, (name, data)| {
            len.checked_add(name.len() + 1)?.checked_add(data.len())
        })
        .ok_or(NO_ACCESS)?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).map_err(|_| NO_ACCESS)?;
    out.resize(headers, 0);
    for (i, (name, data)) in blobs.iter().enumerate() {
        let size = blob_size(data.len() as u64)?;
        let name_at = base + out.len();
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        let data_at = base + out.len();
        out.extend_from_slice(data);
        let entry = &mut out[i * BLOB..(i + 1) * BLOB];
        entry[..8].copy_from_slice(&name_at.to_le_bytes());
        entry[8..12].copy_from_slice(&size.to_le_bytes());
        entry[16..].copy_from_slice(&data_at.to_le_bytes());
    }
    Ok(out)
}

fn names(names: *const *const c_char, count: u32) -> Option<Vec<String>> {
    if names.is_null() {
        return None;
    }
    let names = unsafe { std::slice::from_raw_parts(names, count as usize) };
    Some(names.iter().map(|&n| text(n).unwrap_or_default()).collect())
}

type This = *const Object;
type XGameSaveContainerInfoCallback =
    extern "system" fn(*const XGameSaveContainerInfo, *mut c_void) -> bool;
type XGameSaveBlobInfoCallback = extern "system" fn(*const XGameSaveBlobInfo, *mut c_void) -> bool;

#[repr(C)]
pub struct XGameSaveContainerInfo {
    pub name: *const c_char,
    pub display_name: *const c_char,
    pub blob_count: u32,
    pub total_size: u64,
    pub last_modified: i64,
    pub needs_sync: bool,
}

#[repr(C)]
pub struct XGameSaveBlobInfo {
    pub name: *const c_char,
    pub size: u32,
}

fn report(
    root: &Path,
    keep: impl Fn(&str) -> bool,
    context: *mut c_void,
    callback: XGameSaveContainerInfoCallback,
) {
    let made = |name: &str, display: &str, sizes: &[(String, u64)], modified: i64| {
        let size = sizes.iter().map(|(_, s)| s).sum();
        (make_cstring(name), make_cstring(display), sizes.len() as u32, size, modified)
    };
    let infos: Vec<(CString, CString, u32, u64, i64)> = if let Some(kept) = shelf::infos(root) {
        kept.iter().filter(|i| keep(&i.name)).map(|i| made(&i.name, &i.display, &i.sizes, i.modified)).collect()
    } else {
        let _saves = hold_save_lock();
        containers(root)
            .into_iter()
            .filter(|(name, _)| keep(name))
            .filter_map(|(name, dir)| load_named_version(&dir, &name).ok().flatten())
            .map(|v| {
                let modified = std::fs::metadata(v.dir.join(MANIFEST))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs() as i64);
                made(&v.name, &v.display, &v.sizes(), modified)
            })
            .collect()
    };
    for (name, display, blob_count, total_size, last_modified) in &infos {
        let info = XGameSaveContainerInfo {
            name: name.as_ptr(),
            display_name: display.as_ptr(),
            blob_count: *blob_count,
            total_size: *total_size,
            last_modified: *last_modified,
            needs_sync: false,
        };
        if !callback(&info, context) {
            break;
        }
    }
}

fn make_cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

static INIT_CALL: u8 = 0;
static REMAINING_CALL: u8 = 0;
static DELETE_CALL: u8 = 0;
static READ: u8 = 0;

extern "system" fn initialize_provider_async(
    _: This,
    _user: *const c_void,
    config: *const c_char,
    _sync_on_demand: bool,
    block: *mut AsyncBlock,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveInitializeProviderAsync");
    let saves = runtime::title().saves();
    let result = if saves.parent().is_none_or(|p| p.as_os_str().is_empty()) {
        Err(NO_ACCESS)
    } else {
        snapshots::start(&saves);
        Provider::open(&saves, text(config).as_deref()).map(|p| xasync::bytes(give(p)))
    };
    calls::say("initialize provider", "", result.as_ref().err().copied().unwrap_or(S_OK), Vec::new);
    xasync::finished_with(block, (&raw const INIT_CALL).cast(), result)
}
extern "system" fn initialize_provider_result(
    _: This,
    block: *mut AsyncBlock,
    out: *mut *mut Provider,
) -> HRESULT {
    xasync::result(block, (&raw const INIT_CALL).cast(), out)
}
extern "system" fn close_provider(_: This, provider: *mut Provider) {
    take(provider);
}

extern "system" fn get_remaining_quota_async(
    _: This,
    provider: *const Provider,
    block: *mut AsyncBlock,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveGetRemainingQuotaAsync");
    let result = get(provider)
        .ok_or(E_INVALIDARG)
        .map(|p| xasync::bytes(p.remaining() as i64));
    calls::say("room left", "", result.as_ref().err().copied().unwrap_or(S_OK), Vec::new);
    xasync::finished_with(block, (&raw const REMAINING_CALL).cast(), result)
}
extern "system" fn get_remaining_quota_result(
    _: This,
    block: *mut AsyncBlock,
    out: *mut i64,
) -> HRESULT {
    xasync::result(block, (&raw const REMAINING_CALL).cast(), out)
}

extern "system" fn delete_container_async(
    _: This,
    provider: *const Provider,
    name: *const c_char,
    block: *mut AsyncBlock,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveDeleteContainerAsync");
    let hr = match (get(provider), text(name)) {
        (Some(p), Some(name)) if follows_name_rules(&name) => delete(&p.root, &name),
        (Some(_), Some(_)) => E_GS_INVALID_CONTAINER_NAME,
        _ => E_INVALIDARG,
    };
    calls::say("delete container", &text(name).unwrap_or_default(), hr, Vec::new);
    xasync::finished(block, (&raw const DELETE_CALL).cast(), hr)
}
extern "system" fn delete_container_result(_: This, block: *mut AsyncBlock) -> HRESULT {
    let none = std::ptr::null_mut();
    xasync::XAsyncGetResult(block, (&raw const DELETE_CALL).cast(), 0, none, none.cast())
}

extern "system" fn get_container_info(
    _: This,
    provider: *const Provider,
    name: *const c_char,
    context: *mut c_void,
    callback: Option<XGameSaveContainerInfoCallback>,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveGetContainerInfo");
    let (Some(p), Some(name), Some(callback)) = (get(provider), text(name), callback) else {
        return E_INVALIDARG;
    };
    if !follows_name_rules(&name) {
        return E_GS_INVALID_CONTAINER_NAME;
    }
    calls::say("container info", &name, S_OK, Vec::new);
    report(&p.root, |n| n == name, context, callback);
    S_OK
}

extern "system" fn enumerate_container_info(
    _: This,
    provider: *const Provider,
    context: *mut c_void,
    callback: Option<XGameSaveContainerInfoCallback>,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveEnumerateContainerInfo");
    let (Some(p), Some(callback)) = (get(provider), callback) else {
        return E_INVALIDARG;
    };
    calls::say("every container's info", "", S_OK, Vec::new);
    report(&p.root, |_| true, context, callback);
    S_OK
}

extern "system" fn create_container(
    _: This,
    provider: *const Provider,
    name: *const c_char,
    out: *mut *mut Container,
) -> HRESULT {
    let (Some(p), Some(name)) = (get(provider), text(name)) else {
        return E_INVALIDARG;
    };
    if !follows_name_rules(&name) {
        calls::say("open container", &name, E_GS_INVALID_CONTAINER_NAME, Vec::new);
        return E_GS_INVALID_CONTAINER_NAME;
    }
    calls::say("open container", &name, S_OK, Vec::new);
    put(out, give(p.container(&name)))
}
extern "system" fn close_container(_: This, container: *mut Container) {
    take(container);
}

fn selected_blobs(blobs: Vec<(String, u64)>, prefix: &str) -> Result<Vec<(String, u32)>, HRESULT> {
    blobs.into_iter()
        .filter(|(name, _)| name.starts_with(prefix))
        .map(|(name, size)| Ok((name, blob_size(size)?)))
        .collect()
}

extern "system" fn enumerate_blob_info_by_name(
    _: This,
    container: *const Container,
    prefix: *const c_char,
    context: *mut c_void,
    callback: Option<XGameSaveBlobInfoCallback>,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveEnumerateBlobInfoByName");
    let (Some(c), Some(callback)) = (get(container), callback) else {
        return E_INVALIDARG;
    };
    let prefix = text(prefix).unwrap_or_default();
    let blobs = if let Some(sizes) = c.dir.parent().and_then(|root| shelf::sizes(root, &c.name)) {
        sizes
    } else {
        let _saves = hold_save_lock();
        let version = load_named_version(&c.dir, &c.name).ok().flatten();
        version.map(|v| v.sizes()).unwrap_or_default()
    };
    let blobs = match selected_blobs(blobs, &prefix) {
        Ok(blobs) => blobs,
        Err(hr) => return hr,
    };
    calls::say("blob info", &c.name, S_OK, || blobs.iter().map(|(n, s)| calls::Blob::sized(n, *s as usize)).collect());
    for (name, size) in blobs {
        let name = make_cstring(&name);
        let info = XGameSaveBlobInfo {
            name: name.as_ptr(),
            size,
        };
        if !callback(&info, context) {
            break;
        }
    }
    S_OK
}

extern "system" fn read_blob_data(
    _: This,
    container: *const Container,
    blob_names: *const *const c_char,
    count: *mut u32,
    size: usize,
    out: *mut u8,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveReadBlobData");
    let Some(c) = get(container) else {
        return E_INVALIDARG;
    };
    let wanted = unsafe { count.as_ref() }.copied().unwrap_or(0);
    let blobs = match read_said(c, names(blob_names, wanted)) {
        Ok(blobs) => blobs,
        Err(hr) => return hr,
    };
    let bytes = match layout(&blobs, out as usize) {
        Ok(bytes) => bytes,
        Err(hr) => return hr,
    };
    if out.is_null() || size < bytes.len() {
        return E_GS_PROVIDED_BUFFER_TOO_SMALL;
    }
    unsafe { out.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
    put(count, blobs.len() as u32)
}

extern "system" fn read_blob_data_async(
    _: This,
    container: *const Container,
    blob_names: *const *const c_char,
    count: u32,
    block: *mut AsyncBlock,
) -> HRESULT {
    let _asked = waits::Asked::call("XGameSaveReadBlobDataAsync");
    let result = match get(container) {
        Some(c) => read_said(c, names(blob_names, count)).and_then(|blobs| layout(&blobs, 0)),
        None => Err(E_INVALIDARG),
    };
    xasync::finished_with(block, (&raw const READ).cast(), result)
}
extern "system" fn read_blob_data_result(
    _: This,
    block: *mut AsyncBlock,
    size: usize,
    out: *mut u8,
    count: *mut u32,
) -> HRESULT {
    let mut used = 0;
    let hr = xasync::XAsyncGetResult(block, (&raw const READ).cast(), size, out.cast(), &mut used);
    if hr == xasync::E_NOT_SUFFICIENT_BUFFER {
        return E_GS_PROVIDED_BUFFER_TOO_SMALL;
    }
    if hr < 0 {
        return hr;
    }
    let blobs = if used == 0 {
        0
    } else {
        unsafe { out.cast::<usize>().read_unaligned() / BLOB }
    };
    for i in 0..blobs {
        for field in [0, 16] {
            unsafe {
                let p = out.add(i * BLOB + field).cast::<usize>();
                p.write_unaligned(p.read_unaligned() + out as usize);
            }
        }
    }
    put(count, blobs as u32)
}

static VTABLE: Methods<30> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),
    initialize_provider_async as *const (),
    initialize_provider_result as *const (),
    close_provider as *const (),
    missing::<7> as *const (),
    get_remaining_quota_async as *const (),
    get_remaining_quota_result as *const (),
    missing::<10> as *const (),
    delete_container_async as *const (),
    delete_container_result as *const (),
    get_container_info as *const (),
    enumerate_container_info as *const (),
    missing::<15> as *const (),
    create_container as *const (),
    close_container as *const (),
    missing::<18> as *const (),
    enumerate_blob_info_by_name as *const (),
    read_blob_data as *const (),
    read_blob_data_async as *const (),
    read_blob_data_result as *const (),
    create_update as *const (),
    close_update as *const (),
    submit_blob_write as *const (),
    submit_blob_delete as *const (),
    missing::<27> as *const (),
    submit_update_async as *const (),
    submit_update_result as *const (),
]);

#[cfg(test)]
mod blob_tests {
    use super::*;

    #[test]
    fn a_files_name_gives_its_blobs_name_back() {
        let name = "slot 1/\u{e9}t\u{e9}+";
        assert_eq!(decode(&file_name(name)).as_deref(), Some(name));
        for file in ["a%+1", "a%+f", "a%-1", "a% 1", "a%4", "a%", "a%zz", "a%\u{e9}", "a.b"] {
            assert_eq!(decode(file), None, "{file}");
        }
    }

    #[test]
    fn oversized_matches_fail_the_whole_selection() {
        let max = u64::from(u32::MAX);
        let blobs = vec![("a".to_owned(), max), ("b".to_owned(), max + 1)];
        assert_eq!(selected_blobs(blobs.clone(), "a"), Ok(vec![("a".to_owned(), u32::MAX)]));
        assert_eq!(selected_blobs(blobs, ""), Err(NO_ACCESS));
    }

    #[test]
    fn payload_must_match_the_discovered_size() {
        let read = |size| read_payload(&b"data"[..], size, |_| NO_ACCESS);
        let len = 4;
        assert_eq!(read(len).unwrap().len() as u64, len);
        for size in [len - 1, len + 1, u64::from(u32::MAX) + 1] {
            assert_eq!(read(size), Err(NO_ACCESS));
        }
    }
}

#[cfg(test)]
mod container_tests {
    use super::*;
    use std::fs;

    fn fresh_root(what: &str) -> PathBuf {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("coroq-save-{what}-{}-{unique}", std::process::id()));
        fs::create_dir(&root).unwrap();
        root
    }

    fn put_files(root: &Path, files: &[(&str, &str)]) {
        for (file, data) in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
    }

    fn copy_folder(from: &Path, to: &Path) {
        for (file, data) in every_file(from) {
            let file = to.join(file.strip_prefix(from).unwrap());
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, data).unwrap();
        }
    }

    fn every_file(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(every_file(&path));
            } else {
                let data = fs::read(&path).unwrap();
                files.push((path, data));
            }
        }
        files.sort();
        files
    }

    fn save(root: &Path, name: &str) {
        commit(&locate_container(root, name), 1, name, "Chapter 1", &[("slot", Source::Data(b"save"))]).unwrap();
    }

    fn names(root: &Path) -> Vec<String> {
        containers(root).into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn a_players_backup_folder_stays_whole() {
        let root = fresh_root("backup");
        save(&root, "SARC0000");
        put_files(
            &root,
            &[
                ("Backup/SARC0000~0123456789abcdef/v12/0", "a save"),
                ("Backup/SARC0000~0123456789abcdef/v12/manifest", "its names"),
                ("Backup/slot", "a loose copy"),
                ("Backup/notes.txt", "the player's"),
                ("My old saves/21 December/slot", "another"),
            ],
        );
        let before = every_file(&root);
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC0000"]);
            assert_eq!(every_file(&root), before);
        }

        save(&root, "Backup");
        let before = every_file(&root);
        for _ in 0..2 {
            assert_eq!(names(&root), ["Backup", "SARC0000"]);
            assert_eq!(every_file(&root), before);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_players_copy_of_a_version_stays_whole() {
        let root = fresh_root("version-copy");
        save(&root, "SARC0000");
        put_files(&root, &[("v12/0", "first"), ("v12/1", "second"), ("v12/manifest", "their names")]);
        let before = every_file(&root);
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC0000"]);
            assert_eq!(every_file(&root), before);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_players_copy_of_a_container_stays_whole() {
        let root = fresh_root("copy");
        let long = "S".repeat(READABLE + 20);
        for name in ["SARC0000", &long] {
            save(&root, name);
            let folder = folder_name(name);
            for copy in [format!("{folder} - Copie"), format!("Copie de {folder}")] {
                let copy = root.join(copy);
                copy_folder(&root.join(&folder), &copy);
                put_files(&copy, &[("v0/0", "older"), ("v2/0", "without its names"), ("v3.new/0", "half")]);
            }
        }
        let before = every_file(&root);
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC0000", &long]);
            assert_eq!(used_bytes(&root), 2 * 4);
            assert_eq!(every_file(&root), before);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_that_holds_another_save_is_said_once_and_stays_whole() {
        let root = fresh_root("another");
        save(&root, "SARC0000");
        let other = locate_container(&root, "SARC0001");
        copy_folder(&locate_container(&root, "SARC0000"), &other);
        let before = every_file(&root);
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC0000"]);
            assert_eq!(used_bytes(&root), 4);
            assert!(!first_look(&other));
            assert!(load_named_version(&other, "SARC0001").unwrap().is_none());
            assert_eq!(every_file(&root), before);
        }
        assert!(first_look(&locate_container(&root, "SARC0000")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_container_is_found_whatever_the_length_of_its_name() {
        let root = fresh_root("length");
        let mut long: Vec<String> = [READABLE - 1, READABLE, READABLE + 1, 200].map(|n| "S".repeat(n)).into();
        long.push(format!("{}.copy", "S".repeat(READABLE - 1)));
        long.push("dir/a.b-c".to_owned());
        long.iter().for_each(|name| save(&root, name));
        long.sort();
        for _ in 0..2 {
            assert_eq!(names(&root), long);
        }
        assert_eq!(used_bytes(&root), 4 * long.len() as u64);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_container_with_its_display_name_is_still_converted() {
        let root = fresh_root("old-container");
        put_files(&root, &[("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save")]);
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC 0001"]);
        }
        assert!(!root.join("SARC%200001").exists());
        let version = current(&locate_container(&root, "SARC 0001")).unwrap().unwrap();
        assert_eq!((version.display.as_str(), &version.blobs[..]), ("Chapter 2", &["slot 1".to_owned()][..]));
        assert_eq!(fs::read(version.blob(0)).unwrap(), b"old save");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_container_converted_keeps_the_date_of_its_save() {
        extern "system" fn note(info: *const XGameSaveContainerInfo, told: *mut c_void) -> bool {
            unsafe { (*told.cast::<Vec<i64>>()).push((*info).last_modified) };
            true
        }
        let root = fresh_root("old-date");
        let dates = [1_795_000_000, 1_792_000_000];
        for (name, at) in ["SARC0000", "SARC0015"].into_iter().zip(dates) {
            put_files(&root, &[(&format!("{name}/.display"), name), (&format!("{name}/slot"), name)]);
            set_date(&root.join(name).join("slot"), std::time::UNIX_EPOCH + Duration::from_secs(at)).unwrap();
        }
        let mut told: Vec<i64> = Vec::new();
        report(&root, |_| true, (&raw mut told).cast(), note);
        assert_eq!(told, dates.map(|at| at as i64));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_container_put_back_beside_the_save_in_use_is_kept_aside_whole() {
        let root = fresh_root("old-beside");
        let old = [("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save")];
        put_files(&root, &old);
        assert_eq!(names(&root), ["SARC 0001"]);
        let dir = locate_container(&root, "SARC 0001");
        commit(&dir, 2, "SARC 0001", "Chapter 5", &[("slot 1", Source::Data(b"new save"))]).unwrap();
        for kept in ["SARC%200001~old", "SARC%200001~old-1"] {
            put_files(&root, &old);
            for _ in 0..2 {
                assert_eq!(names(&root), ["SARC 0001"]);
            }
            assert!(!root.join("SARC%200001").exists());
            assert_eq!(fs::read(root.join(kept).join("slot%201")).unwrap(), b"old save");
            assert_eq!(fs::read(root.join(kept).join(".display")).unwrap(), b"Chapter 2");
        }
        let version = current(&dir).unwrap().unwrap();
        assert_eq!((version.number, version.display.as_str()), (2, "Chapter 5"));
        assert_eq!(fs::read(version.blob(0)).unwrap(), b"new save");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_is_left_of_an_old_container_already_converted_goes() {
        let root = fresh_root("old-left");
        let old = [("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save"), ("SARC%200001/slot%202", "second")];
        put_files(&root, &old);
        assert_eq!(names(&root), ["SARC 0001"]);
        put_files(&root, &old[..2]);
        assert_eq!(names(&root), ["SARC 0001"]);
        assert!(!root.join("SARC%200001").exists() && !root.join("SARC%200001~old").exists());
        let version = current(&locate_container(&root, "SARC 0001")).unwrap().unwrap();
        assert_eq!((version.number, &version.blobs[..]), (1, &["slot 1".to_owned(), "slot 2".to_owned()][..]));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_container_waits_while_its_folder_holds_another_save() {
        let root = fresh_root("old-another");
        save(&root, "SARC0000");
        let taken = locate_container(&root, "SARC 0001");
        copy_folder(&locate_container(&root, "SARC0000"), &taken);
        put_files(&root, &[("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save")]);
        let before = every_file(&root);
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC0000"]);
            assert_eq!(every_file(&root), before);
        }
        fs::remove_dir_all(&taken).unwrap();
        assert_eq!(names(&root), ["SARC 0001", "SARC0000"]);
        let version = current(&taken).unwrap().unwrap();
        assert_eq!(fs::read(version.blob(0)).unwrap(), b"old save");
        assert!(!root.join("SARC%200001").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_a_player_put_in_an_old_container_is_kept() {
        let root = fresh_root("old-foreign");
        let old = [("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save")];
        put_files(&root, &old);
        put_files(&root, &[("SARC%200001/notes.txt", "mine"), ("SARC%200001/copy/slot%201", "older save")]);
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC 0001"]);
        }
        let aside = root.join("SARC%200001~old");
        assert_eq!(fs::read(aside.join("notes.txt")).unwrap(), b"mine");
        assert_eq!(fs::read(aside.join("copy").join("slot%201")).unwrap(), b"older save");
        let version = current(&locate_container(&root, "SARC 0001")).unwrap().unwrap();
        assert_eq!((version.number, &version.blobs[..]), (1, &["slot 1".to_owned()][..]));
        assert_eq!(fs::read(version.blob(0)).unwrap(), b"old save");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_container_another_program_holds_is_said_once_and_converted_once_free() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = fresh_root("old-held");
        put_files(&root, &[("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save")]);
        let slot = root.join("SARC%200001").join("slot%201");
        let other_program = fs::OpenOptions::new().read(true).share_mode(0).open(&slot).unwrap();
        for _ in 0..2 {
            assert!(names(&root).is_empty());
            assert!(!first_look(&slot));
        }
        drop(other_program);
        assert_eq!(names(&root), ["SARC 0001"]);
        assert!(!root.join("SARC%200001").exists());
        let dir = locate_container(&root, "SARC 0001");
        commit(&dir, 2, "SARC 0001", "Chapter 1", &[("slot 1", Source::Data(b"new game"))]).unwrap();
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC 0001"]);
        }
        let aside = root.join("SARC%200001~old");
        assert_eq!(fs::read(aside.join("slot%201")).unwrap(), b"old save");
        assert_eq!(fs::read(aside.join(".display")).unwrap(), b"Chapter 2");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_container_converted_is_listed_though_its_folder_cannot_go_yet() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = fresh_root("old-stays");
        put_files(&root, &[("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save")]);
        let slot = root.join("SARC%200001").join("slot%201");
        let reader = fs::OpenOptions::new().read(true).share_mode(1).open(&slot).unwrap();
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC 0001"]);
            assert!(slot.is_file());
        }
        drop(reader);
        assert_eq!(names(&root), ["SARC 0001"]);
        assert!(!root.join("SARC%200001").exists());
        let version = current(&locate_container(&root, "SARC 0001")).unwrap().unwrap();
        assert_eq!((version.number, fs::read(version.blob(0)).unwrap()), (1, b"old save".to_vec()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_save_deleted_in_the_game_does_not_come_back_from_its_old_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = fresh_root("old-deleted");
        put_files(&root, &[("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save")]);
        let slot = root.join("SARC%200001").join("slot%201");
        let reader = fs::OpenOptions::new().read(true).share_mode(1).open(&slot).unwrap();
        assert_eq!(names(&root), ["SARC 0001"]);
        assert!(delete(&root, "SARC 0001") < 0);
        assert_eq!(names(&root), ["SARC 0001"]);
        drop(reader);
        assert_eq!(delete(&root, "SARC 0001"), S_OK);
        for _ in 0..2 {
            assert!(names(&root).is_empty());
        }
        let aside = root.join("SARC%200001~old");
        assert_eq!(fs::read(aside.join("slot%201")).unwrap(), b"old save");
        assert_eq!(fs::read(aside.join(".display")).unwrap(), b"Chapter 2");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_save_is_read_while_its_older_version_cannot_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = fresh_root("older-held");
        let dir = locate_container(&root, "SARC 0001");
        for (number, data) in [(1, b"one"), (2, b"two")] {
            commit(&dir, number, "SARC 0001", "Chapter 2", &[("slot", Source::Data(data))]).unwrap();
        }
        fs::create_dir(dir.join("v3.new")).unwrap();
        fs::write(dir.join("v3.new").join("0"), b"cut short").unwrap();
        let hold = |folder: &str| fs::OpenOptions::new().read(true).share_mode(1).open(dir.join(folder).join("0")).unwrap();
        let other_program = [hold("v1"), hold("v3.new")];
        for _ in 0..2 {
            assert_eq!(names(&root), ["SARC 0001"]);
            let version = load_named_version(&dir, "SARC 0001").unwrap().unwrap();
            assert_eq!((version.number, fs::read(version.blob(0)).unwrap()), (2, b"two".to_vec()));
        }
        drop(other_program);
        assert_eq!(names(&root), ["SARC 0001"]);
        assert!(!dir.join("v1").exists() && !dir.join("v3.new").exists() && dir.join("v2").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_save_that_cannot_be_read_is_said() {
        let root = fresh_root("unreadable");
        save(&root, "SARC0000");
        let dir = locate_container(&root, "SARC0001");
        fs::create_dir_all(dir.join("v1")).unwrap();
        fs::write(dir.join("v1").join(MANIFEST), b"cut").unwrap();
        assert_eq!(names(&root), ["SARC0000"]);
        assert!(!first_look(&dir));
        assert!(dir.join("v1").join(MANIFEST).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_container_that_cannot_be_written_anew_stays_whole_and_is_said() {
        let root = fresh_root("old-unwritten");
        put_files(&root, &[("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot", "old save")]);
        let dir = locate_container(&root, "SARC 0001");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("v1.new"), b"in the way").unwrap();
        assert!(names(&root).is_empty());
        assert!(!first_look(&dir));
        assert_eq!(fs::read(root.join("SARC%200001").join("slot")).unwrap(), b"old save");
        fs::remove_file(dir.join("v1.new")).unwrap();
        assert_eq!(names(&root), ["SARC 0001"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_second_old_container_held_for_a_moment_is_in_the_first_list() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = fresh_root("old-held-second");
        let hold = |folder: &str| {
            put_files(&root, &[(&format!("{folder}/.display"), "Chapter 2"), (&format!("{folder}/slot"), "old save")]);
            fs::OpenOptions::new().read(true).share_mode(0).open(root.join(folder).join("slot")).unwrap()
        };
        let (first, second) = (hold("SARC%200001"), hold("SARC%200002"));
        held::held_tests::at_wait(held::held_tests::EVERY_WAIT + 1, move || drop(second));
        assert_eq!(names(&root), ["SARC 0002"]);
        drop(first);
        assert_eq!(names(&root), ["SARC 0001", "SARC 0002"]);
        for (kept, there) in [("SARC%200001~old", true), ("SARC%200002~old", false), ("SARC%200002", false)] {
            assert_eq!(root.join(kept).exists(), there, "{kept}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn several_old_containers_held_are_waited_for_once_then_briefly() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = fresh_root("old-held-many");
        let mut other_program = Vec::new();
        for n in 1..=4 {
            let folder = format!("SARC%20000{n}");
            put_files(&root, &[(&format!("{folder}/.display"), "Chapter 2"), (&format!("{folder}/slot"), "old save")]);
            other_program.push(fs::OpenOptions::new().read(true).share_mode(0).open(root.join(folder).join("slot")).unwrap());
        }
        held::held_tests::waits_since_last_time();
        assert!(names(&root).is_empty());
        assert_eq!(held::held_tests::waits_since_last_time(), held::held_tests::EVERY_WAIT + 3 * held::held_tests::BRIEF_WAITS);
        drop(other_program);
        assert_eq!(names(&root), ["SARC 0001", "SARC 0002", "SARC 0003", "SARC 0004"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_container_held_for_a_moment_at_the_first_look_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = fresh_root("old-held-shortly");
        put_files(&root, &[("SARC%200001/.display", "Chapter 2"), ("SARC%200001/slot%201", "old save")]);
        for file in [".display", "slot%201"] {
            let held = root.join("SARC%200001").join(file);
            let other_program = fs::OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(200));
                drop(other_program);
            });
        }
        assert_eq!(names(&root), ["SARC 0001"]);
        assert!(!root.join("SARC%200001").exists() && !root.join("SARC%200001~old").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_left_in_place_is_said_once() {
        let folder = Path::new("saves of a test").join("Backup");
        assert!(leave_in_place(&folder));
        assert!(!leave_in_place(&folder));
        assert!(leave_in_place(&folder.with_file_name("v12")));
    }
}
