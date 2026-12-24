// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::editor::{EDIT_RETRIES, START_RETRIES, patiently, replace};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

const FOLDER: &str = "settings-apart";

static CARRIED: LazyLock<bool> =
    LazyLock::new(|| std::env::var("COROQ_SETTINGS_CARRIED").map_or(true, |v| v.trim() != "0"));

struct Lines(Mutex<Option<Vec<String>>>);

static BEFORE_THE_LOG: Lines = Lines(Mutex::new(Some(Vec::new())));

impl Lines {
    fn say(&self, line: String, log: impl Fn(&str)) {
        match self.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            Some(kept) => kept.push(line),
            None => log(&line),
        }
    }

    fn open(&self, log: impl Fn(&str)) {
        let kept = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        kept.into_iter().flatten().for_each(|line| log(&line));
    }
}

fn warn(line: String) {
    BEFORE_THE_LOG.say(line, |line| tracing::warn!("{line}"));
}

pub(super) fn log_opened() {
    BEFORE_THE_LOG.open(|line| tracing::warn!("{line}"));
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub asked: PathBuf,
    pub used: PathBuf,
}

impl Place {
    pub(super) fn of(asked: PathBuf, name: &str) -> Place {
        Place::found(asked, name, &data(), *CARRIED)
    }

    fn found(asked: PathBuf, name: &str, data: &Path, carried: bool) -> Place {
        let Err(why) = usable(&asked, if carried { START_RETRIES } else { 0 }) else { return Place::same(asked) };
        if !carried {
            let used = data.join(name);
            said(&asked, &used, &why, "");
            return Place::same(used);
        }
        if held(&why) {
            warn(format!(
                "settings: {} is held by another program ({why}): it is read again once it is free, and each choice is tried again",
                asked.display()
            ));
            return Place::same(asked);
        }
        let used = match game_of(&asked) {
            Some(game) => data.join(FOLDER).join(game).join(name),
            None => data.join(name),
        };
        let text = match patiently(EDIT_RETRIES, || fs::read(&asked)) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => {
                said(&asked, &used, &why, ", without the settings of that file: it cannot be read either");
                return Place { asked, used };
            }
        };
        match carry(text.as_deref(), &used) {
            Ok(true) => said(&asked, &used, &why, ", which starts as a copy of that file"),
            Ok(false) => said(&asked, &used, &why, ", with the choices already kept there for that file"),
            Err(e) => {
                warn(format!(
                    "settings: {} cannot be changed ({why}) and {} neither ({e}): the settings are read, no choice is kept",
                    asked.display(),
                    used.display()
                ));
                return Place::same(asked);
            }
        }
        Place { asked, used }
    }

    fn same(file: PathBuf) -> Place {
        Place { asked: file.clone(), used: file }
    }

    pub(super) fn refused(&self) -> Option<&Path> {
        (self.used != self.asked).then_some(self.asked.as_path())
    }
}

fn said(asked: &Path, used: &Path, why: &io::Error, start: &str) {
    warn(format!("settings: {} cannot be used ({why}); the choices are kept in {} instead{start}", asked.display(), used.display()));
}

fn data() -> PathBuf {
    std::env::var_os("COROQ_DATA_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| data_under(Path::new(&d))))
        .unwrap_or_else(|| std::env::temp_dir().join(coroq_base::names::folder()))
}

fn data_under(local: &Path) -> PathBuf {
    local.join(coroq_base::names::folder()).join("data")
}

fn held(e: &io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    matches!(e.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION))
}

fn game_of(file: &Path) -> Option<&str> {
    let folder = file.parent()?;
    let game = folder.file_name()?.to_str()?;
    let key = game.len() == 16 && game.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (key && folder.parent()?.file_name()?.eq_ignore_ascii_case("games")).then_some(game)
}

fn usable(path: &Path, retries: u32) -> io::Result<()> {
    if path.is_dir() {
        return Err(io::Error::other("a folder has this name"));
    }
    if let Ok(file) = fs::metadata(path) {
        let retries = if file.permissions().readonly() { 0 } else { retries };
        patiently(retries, || fs::File::open(path))?;
        patiently(retries, || fs::OpenOptions::new().append(true).open(path))?;
    }
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".coroq-{}.probe", std::process::id()));
    patiently(retries, || fs::OpenOptions::new().write(true).create_new(true).open(&probe))?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

fn start_of(used: &Path) -> PathBuf {
    let kind = used.extension().and_then(|e| e.to_str()).unwrap_or_default();
    used.with_extension(format!("start.{kind}"))
}

fn carry(text: Option<&[u8]>, used: &Path) -> io::Result<bool> {
    let (start, now) = (start_of(used), text.unwrap_or_default());
    if used.exists() && fs::read(&start).is_ok_and(|before| before == now) {
        return Ok(false);
    }
    match text {
        Some(text) => replace(used, text)?,
        None if used.exists() => fs::remove_file(used)?,
        None => {}
    }
    replace(&start, now)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_line_said_before_the_log_opens_is_written_once_it_is_open() {
        let (lines, written) = (Lines(Mutex::new(Some(Vec::new()))), RefCell::new(Vec::new()));
        let log = |line: &str| written.borrow_mut().push(line.to_owned());
        lines.say("held".into(), log);
        assert!(written.borrow().is_empty());
        lines.open(log);
        lines.open(log);
        lines.say("free".into(), log);
        assert_eq!(*written.borrow(), ["held", "free"]);
    }

    #[test]
    fn the_game_data_folder_is_indica_and_leaves_legacy_folders_alone() {
        let local = std::env::temp_dir().join(format!("indica-apart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&local);
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            let dir = local.join(legacy).join("data");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("settings.ini"), b"legacy").unwrap();
        }
        let folder = data_under(&local);
        assert_eq!(folder, local.join(coroq_base::names::folder()).join("data"));
        assert!(!folder.starts_with(local.join("Coroq")) && !folder.starts_with(local.join("Kelvaroq")) && !folder.starts_with(local.join("VODKA")));
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            assert_eq!(std::fs::read(local.join(legacy).join("data").join("settings.ini")).unwrap(), b"legacy");
        }
        std::fs::remove_dir_all(&local).unwrap();
    }
}
