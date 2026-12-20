// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MARKER: &str = ".coroq-moved";
const CACHE: &str = "cache";
const SESSION_LOCK: &str = "session.lock";
const FORMER_MARKERS: [&str; 1] = [".coroq-moved"];
const WINDOWS_FOLDERS: [&str; 3] = ["Coroq", "Coroq", "Kelvaroq"];
const OTHER_FOLDERS: [&str; 3] = ["coroq", "coroq", "kelvaroq"];

pub fn names() -> &'static [&'static str; 3] {
    if cfg!(windows) { &WINDOWS_FOLDERS } else { &OTHER_FOLDERS }
}

pub fn folder() -> &'static str {
    names()[0]
}

pub fn move_all() {
    if !super::renamed() {
        return;
    }
    let roots: Vec<(PathBuf, String)> = if cfg!(windows) {
        [("APPDATA", "%APPDATA%"), ("LOCALAPPDATA", "%LOCALAPPDATA%")]
            .iter()
            .filter_map(|(var, shown)| Some((PathBuf::from(std::env::var_os(var)?), (*shown).to_owned())))
            .collect()
    } else {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")));
        base.map(|base| {
            let shown = base.display().to_string();
            (base, shown)
        })
        .into_iter()
        .collect()
    };
    for (root, shown) in roots {
        if root.is_absolute() {
            move_one(&root, &shown);
        }
    }
}

fn move_one(root: &Path, shown: &str) {
    let new_name = folder();
    let sep = if cfg!(windows) { '\\' } else { '/' };
    let now = root.join(new_name);
    let Some(old_name) = names()[1..].iter().copied().find(|name| root.join(name).is_dir()) else { return };
    let old = root.join(old_name);
    if now.join(MARKER).exists() {
        return;
    }
    let (from, to) = (format!("{shown}{sep}{old_name}"), format!("{shown}{sep}{new_name}"));
    let Some(_held) = hold(&root.join(format!("{new_name}-moving.lock"))) else {
        super::say(format!("data: another program is moving {from} to {to}; the copy is tried again at the next start"));
        return;
    };
    if now.join(MARKER).exists() {
        return;
    }
    let mut failed = Vec::new();
    copy(&old, &now, true, &mut failed);
    if let Some(why) = move_cache(&old.join(CACHE), &now.join(CACHE)) {
        super::say(format!("data: the cache stays in {from}{sep}{CACHE} ({why}); it is made again"));
    }
    if let Some(first) = failed.first() {
        super::say(format!(
            "data: {} files could not be copied from {from} to {to} (first: {first}); the old folder is kept and the copy is tried again at the next start",
            failed.len()
        ));
        return;
    }
    if let Err(e) = fs::write(now.join(MARKER), format!("from {from}\n")) {
        super::say(format!("data: {to}{sep}{MARKER} could not be written ({e}); the copy is tried again at the next start"));
        return;
    }
    super::say(format!("data: settings moved from {from} to {to}; the old folder is kept until {}", super::UNTIL));
}

fn hold(path: &Path) -> Option<File> {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0).custom_flags(0x0400_0000);
        }
        match options.open(path) {
            Ok(file) => return Some(file),
            Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(250)),
            Err(_) => return None,
        }
    }
}

fn copy(from: &Path, to: &Path, top: bool, failed: &mut Vec<String>) {
    let entries = match fs::read_dir(from).and_then(|entries| fs::create_dir_all(to).map(|()| entries)) {
        Ok(entries) => entries,
        Err(e) => {
            failed.push(format!("{}: {e}", from.display()));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                failed.push(format!("{}: {e}", from.display()));
                continue;
            }
        };
        let name = entry.file_name();
        let (source, target) = (entry.path(), to.join(&name));
        if name.eq_ignore_ascii_case(SESSION_LOCK)
            || (top && (name.eq_ignore_ascii_case(CACHE) || FORMER_MARKERS.iter().any(|marker| name.eq_ignore_ascii_case(marker))))
        {
            continue;
        }
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(e) => {
                failed.push(format!("{}: {e}", source.display()));
                continue;
            }
        };
        if kind.is_symlink() {
            if fs::symlink_metadata(&target).is_err() {
                if let Err(e) = fs::rename(&source, &target) {
                    failed.push(format!("{}: {e}", source.display()));
                }
            }
            continue;
        }
        if kind.is_dir() {
            copy(&source, &target, false, failed);
            continue;
        }
        if target.exists() {
            continue;
        }
        let copied = fs::copy(&source, &target).and_then(|_| {
            let modified = fs::metadata(&source)?.modified()?;
            File::options().write(true).open(&target)?.set_modified(modified)
        });
        if let Err(e) = copied {
            failed.push(format!("{}: {e}", source.display()));
        }
    }
}

fn move_cache(old: &Path, now: &Path) -> Option<String> {
    if !old.exists() {
        return None;
    }
    if now.exists() {
        match fs::read_dir(now).map(|mut entries| entries.next().is_none()) {
            Ok(true) => {
                if let Err(e) = fs::remove_dir(now) {
                    return Some(e.to_string());
                }
            }
            Ok(false) => return Some("a cache is already in the new folder".to_owned()),
            Err(e) => return Some(e.to_string()),
        }
    }
    fs::rename(old, now).err().map(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saves(folder: &Path) -> PathBuf {
        folder.join("data").join("7952987A").join("saves")
    }

    #[test]
    fn the_newest_former_folder_is_copied_the_cache_moved_and_nothing_replaced() {
        let root = std::env::temp_dir().join(format!("coroq-move-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let [new_name, last_name, first_name] = *names();
        let (old, first, now) = (root.join(last_name), root.join(first_name), root.join(new_name));
        fs::create_dir_all(saves(&old)).unwrap();
        fs::create_dir_all(saves(&first)).unwrap();
        fs::create_dir_all(old.join(CACHE).join("series-x")).unwrap();
        fs::create_dir_all(&now).unwrap();
        fs::write(old.join("settings"), "old").unwrap();
        fs::write(old.join("graphics.json"), "{}").unwrap();
        fs::write(old.join(SESSION_LOCK), "").unwrap();
        fs::write(old.join(FORMER_MARKERS[0]), "from before").unwrap();
        fs::write(saves(&old).join("slot"), [7u8; 64]).unwrap();
        fs::write(saves(&first).join("slot"), [1u8; 64]).unwrap();
        fs::write(saves(&first).join("only-in-the-first"), "first").unwrap();
        fs::write(old.join(CACHE).join("series-x").join("image.dll"), "image").unwrap();
        fs::write(now.join("settings"), "new").unwrap();
        move_one(&root, "%TEST%");
        assert_eq!(fs::read(saves(&now).join("slot")).unwrap(), vec![7u8; 64]);
        assert!(!saves(&now).join("only-in-the-first").exists());
        assert_eq!(fs::read_to_string(now.join("settings")).unwrap(), "new");
        assert_eq!(fs::read_to_string(now.join("graphics.json")).unwrap(), "{}");
        assert_eq!(fs::read_to_string(now.join(CACHE).join("series-x").join("image.dll")).unwrap(), "image");
        assert!(!old.join(CACHE).exists());
        assert!(!now.join(SESSION_LOCK).exists());
        assert!(!now.join(FORMER_MARKERS[0]).exists());
        assert!(fs::read_to_string(now.join(MARKER)).unwrap().contains(last_name));
        assert_eq!(fs::read_to_string(old.join("settings")).unwrap(), "old");
        assert!(saves(&old).join("slot").is_file());
        assert!(saves(&first).join("slot").is_file());
        let modified = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(modified(&saves(&old).join("slot")), modified(&saves(&now).join("slot")));
        fs::write(old.join("later"), "later").unwrap();
        move_one(&root, "%TEST%");
        assert!(!now.join("later").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn without_the_newest_former_folder_the_first_one_is_copied() {
        let root = std::env::temp_dir().join(format!("coroq-move-first-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let [new_name, _, first_name] = *names();
        let (first, now) = (root.join(first_name), root.join(new_name));
        fs::create_dir_all(saves(&first)).unwrap();
        fs::create_dir_all(first.join(CACHE)).unwrap();
        fs::write(saves(&first).join("slot"), [3u8; 32]).unwrap();
        fs::write(first.join(CACHE).join("pipelines"), "p").unwrap();
        move_one(&root, "%TEST%");
        assert_eq!(fs::read(saves(&now).join("slot")).unwrap(), vec![3u8; 32]);
        assert_eq!(fs::read_to_string(now.join(CACHE).join("pipelines")).unwrap(), "p");
        assert!(fs::read_to_string(now.join(MARKER)).unwrap().contains(first_name));
        assert!(saves(&first).join("slot").is_file());
        let _ = fs::remove_dir_all(&root);
    }
}
