// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use super::super::driver_cache;
use super::{build_key, program};

const SWITCH: &str = "COROQ_PREP_WINDOWS_CACHE";
const NAME: &str = "windows-cache";
const HEAD: &str = "coroq-windows-cache 1";
const END: &str = "end";
const WORTH: u64 = 64 << 20;
const TIMES: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    id: u64,
    bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    made_for: String,
    held: Held,
    emptied: u32,
}

impl Record {
    fn text(&self) -> String {
        let Held { id, bytes } = self.held;
        format!("{HEAD}\nfor {}\nfile {id:016x} {bytes}\nemptied {}\n{END}\n", self.made_for, self.emptied)
    }

    fn of(text: &str) -> Option<Record> {
        let mut lines = text.lines();
        (lines.next()? == HEAD).then_some(())?;
        let made_for = lines.next()?.strip_prefix("for ")?.to_owned();
        let (id, bytes) = lines.next()?.strip_prefix("file ")?.split_once(' ')?;
        let held = Held { id: u64::from_str_radix(id, 16).ok()?, bytes: bytes.parse().ok()? };
        let emptied = lines.next()?.strip_prefix("emptied ")?.parse().ok()?;
        (lines.next()? == END).then_some(Record { made_for, held, emptied })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    First,
    Same,
    Another,
    Emptied,
    EmptiedAgain,
}

impl Seen {
    fn words(self) -> &'static str {
        match self {
            Seen::First => "looked at for the first time with this driver and these shaders",
            Seen::Same => "the file the shaders were prepared in",
            Seen::Another => "another file than the last time, with nothing lost",
            Seen::Emptied => "emptied since the shaders were prepared, so they are prepared again",
            Seen::EmptiedAgain => "emptied once more, but the shaders were already prepared again for it with this driver: left as it is",
        }
    }
}

fn seen(before: Option<&Record>, made_for: &str, now: Held) -> Seen {
    let Some(before) = before.filter(|r| r.made_for == made_for) else {
        return Seen::First;
    };
    let was = before.held;
    if was.id == now.id {
        Seen::Same
    } else if was.bytes < WORTH || now.bytes >= was.bytes / 2 {
        Seen::Another
    } else if before.emptied < TIMES {
        Seen::Emptied
    } else {
        Seen::EmptiedAgain
    }
}

fn recorded(place: &Path) -> io::Result<Option<Record>> {
    match std::fs::read_to_string(place) {
        Ok(text) => Ok(Record::of(&text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn write(place: &Path, record: &Record) -> io::Result<()> {
    let beside = place.with_extension(format!("{}.tmp", std::process::id()));
    let written = std::fs::write(&beside, record.text()).and_then(|()| std::fs::rename(&beside, place));
    if written.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    written
}

fn compare(place: &Path, made_for: &str, now: Held, prepared: bool) -> io::Result<Seen> {
    let before = recorded(place)?;
    let seen = match seen(before.as_ref(), made_for, now) {
        Seen::Emptied | Seen::EmptiedAgain if prepared => Seen::Another,
        seen => seen,
    };
    let was = before.as_ref().map_or(0, |r| r.held.bytes);
    let as_it_was = (was / 2..=was.saturating_mul(2)).contains(&now.bytes);
    if seen == Seen::Same && as_it_was && !prepared {
        return Ok(seen);
    }
    let emptied = match (seen, &before) {
        (Seen::First, _) | (_, None) => 0,
        (seen, Some(before)) => before.emptied + u32::from(seen == Seen::Emptied),
    };
    let after = Record { made_for: made_for.to_owned(), held: now, emptied };
    if before.as_ref() != Some(&after) {
        write(place, &after)?;
    }
    Ok(seen)
}

fn held(file: &Path) -> Option<(Held, PathBuf)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle, GetFinalPathNameByHandleW,
    };
    let open = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(file)
        .ok()?;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(open.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    let mut name = [0u16; 1024];
    let n = unsafe { GetFinalPathNameByHandleW(open.as_raw_handle(), name.as_mut_ptr(), name.len() as u32, 0) } as usize;
    let path = match name.get(..n) {
        Some(name) if n > 0 => String::from_utf16(name).ok()?.into(),
        _ => file.to_owned(),
    };
    let both = |high: u32, low: u32| (u64::from(high) << 32) | u64::from(low);
    let held = Held {
        id: both(info.nFileIndexHigh, info.nFileIndexLow),
        bytes: both(info.nFileSizeHigh, info.nFileSizeLow),
    };
    Some((held, path))
}

fn of_the_card(mapped: &str, (vendor, device): (u32, u32)) -> Option<&str> {
    let lower = mapped.to_ascii_lowercase();
    let file = lower.strip_suffix("-shm").or_else(|| lower.strip_suffix("-wal")).unwrap_or(&lower);
    let (_, name) = file.split_once("\\d3dscache\\")?;
    (file.ends_with(".dxcache") && name.contains(&format!("_ven_{vendor:x}&dev_{device:x}&"))).then(|| &mapped[..file.len()])
}

fn only_one(mapped: &[String], card: (u32, u32)) -> Option<&str> {
    let mut files = mapped.iter().filter_map(|path| of_the_card(path, card));
    let first = files.next()?;
    files.all(|other| other.eq_ignore_ascii_case(first)).then_some(first)
}

fn file(asked: Option<String>, card: impl FnOnce() -> (u32, u32)) -> Option<PathBuf> {
    match asked {
        Some(path) => Some(path.into()),
        None => only_one(&driver_cache::mapped_files(), card()).map(|path| format!("\\\\?\\GLOBALROOT{path}").into()),
    }
}

fn asked() -> Option<String> {
    let value = std::env::var(SWITCH).ok()?.trim().to_owned();
    (!matches!(value.as_str(), "" | "0" | "1")).then_some(value)
}

fn record_name(mark: &str, (vendor, device): (u32, u32)) -> String {
    format!("{NAME}-{mark}-{vendor:04x}-{device:04x}.txt")
}

fn place() -> Option<&'static Path> {
    static PLACE: OnceLock<Option<PathBuf>> = OnceLock::new();
    PLACE
        .get_or_init(|| {
            if !program::on() || !program::per_folder() || std::env::var(SWITCH).is_ok_and(|v| v.trim() == "0") {
                return None;
            }
            let mark = program::mark_of(&std::env::current_exe().ok()?)?;
            Some(super::blobs::store()?.join(record_name(&mark, crate::host::adapter::device_card())))
        })
        .as_deref()
}

fn made_for() -> Option<String> {
    Some(format!("{} {}", crate::host::adapter_identity()?, build_key::installed_here().unwrap_or("-")))
}

fn times_of(place: &Path, made_for: &str) -> u32 {
    recorded(place).ok().flatten().filter(|r| r.made_for == made_for).map_or(0, |r| r.emptied)
}

pub(super) fn times() -> u32 {
    place().zip(made_for()).map_or(0, |(place, made_for)| times_of(place, &made_for))
}

pub(super) fn feed(h: &mut blake3::Hasher, times: u32) {
    if times > 0 {
        h.update(b"driver cache emptied ");
        h.update(&times.to_le_bytes());
    }
}

static LEAST: Mutex<Option<(u64, PathBuf)>> = Mutex::new(None);

fn least_of(now: Held, path: PathBuf) -> Option<(u64, PathBuf)> {
    (now.bytes >= WORTH).then_some((now.bytes / 2, path))
}

pub(super) fn least() -> Option<(u64, PathBuf)> {
    LEAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(super) fn look(prepared: bool) -> Option<String> {
    let place = place()?;
    let made_for = made_for()?;
    let Some((now, path)) = file(asked(), crate::host::adapter::device_card).and_then(|file| held(&file)) else {
        return Some(format!(
            "Windows' shader cache of this program and card: no file of it is open here, not looked at ({SWITCH})"
        ));
    };
    *LEAST.lock().unwrap_or_else(|e| e.into_inner()) = least_of(now, path);
    let said = if !prepared && super::CONTEXT.get().is_some() {
        "looked at too late in this process, not compared".to_owned()
    } else {
        match compare(place, &made_for, now, prepared) {
            Ok(seen) => seen.words().to_owned(),
            Err(e) => format!("its record does not read or write ({e}), not compared"),
        }
    };
    Some(format!(
        "Windows' shader cache of this program and card, where the driver's half of each pipeline is, holds {} MB: {said} \
         ({SWITCH}=0: not looked at; {TIMES} times at most for a driver)",
        now.bytes >> 20
    ))
}

#[cfg(test)]
mod tests;
