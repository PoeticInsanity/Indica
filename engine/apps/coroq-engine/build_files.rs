// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::Path;

#[allow(clippy::incompatible_msrv)]
pub fn turn(lock: &Path) -> io::Result<File> {
    let file = File::options().create(true).truncate(false).write(true).open(lock)?;
    file.lock()?;
    Ok(file)
}

pub fn put(from: &Path, to: &Path) -> Result<bool, String> {
    let said = |e: io::Error| format!("{} -> {}: {e}", from.display(), to.display());
    let bytes = fs::read(from).map_err(said)?;
    if fs::read(to).is_ok_and(|there| there == bytes) {
        return Ok(false);
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    fs::write(&part, bytes).and_then(|()| fs::rename(&part, to)).map_err(said)?;
    Ok(true)
}

fn names(folder: &Path, ours: impl Fn(&Path) -> bool) -> Vec<OsString> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<OsString> = entries.filter(|e| ours(&e.path())).map(|e| e.file_name()).collect();
    names.sort();
    names
}

pub fn lay(folders: &[&Path], to: &Path, ours: impl Fn(&Path) -> bool) -> Result<Vec<OsString>, String> {
    fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let mut laid = Vec::new();
    for from in folders {
        for name in names(from, |path| path.is_file() && ours(path)) {
            if !laid.contains(&name) {
                put(&from.join(&name), &to.join(&name))?;
                laid.push(name);
            }
        }
    }
    Ok(laid)
}

pub fn mirror(from: &Path, to: &Path, ours: impl Fn(&Path) -> bool) -> Result<(), String> {
    if !from.is_dir() {
        let _ = fs::remove_dir_all(to);
        return Ok(());
    }
    let laid = lay(&[from], to, ours)?;
    for stale in names(to, |path| path.is_file()).iter().filter(|name| !laid.contains(name)) {
        let _ = fs::remove_file(to.join(stale));
    }
    Ok(())
}

pub fn mirror_folders(from: &Path, to: &Path, ours: impl Fn(&Path) -> bool) -> Result<(), String> {
    let wanted = names(from, Path::is_dir);
    for name in &wanted {
        mirror(&from.join(name), &to.join(name), &ours)?;
    }
    for stale in names(to, Path::is_dir).iter().filter(|name| !wanted.contains(name)) {
        let _ = fs::remove_dir_all(to.join(stale));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

    use super::*;

    struct Room(PathBuf);

    impl Room {
        fn new(name: &str) -> Room {
            let folder = std::env::temp_dir().join(format!("coroq-build-files-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Room(folder)
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let at = self.0.join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(&at, text).unwrap();
            at
        }

        fn read(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.0.join(path)).ok()
        }

        fn all(&self, folder: &str) -> Vec<String> {
            names(&self.0.join(folder), |_| true).into_iter().map(|n| n.into_string().unwrap()).collect()
        }
    }

    impl Drop for Room {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn a_shader(path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "dxil")
    }

    #[test]
    fn a_file_that_is_the_same_is_not_written_again() {
        let room = Room::new("same");
        let (from, to) = (room.write("kept/a.dxil", "one"), room.0.join("a.dxil"));
        assert_eq!(put(&from, &to), Ok(true));
        let made = fs::metadata(&to).unwrap().modified().unwrap();
        assert_eq!(put(&from, &to), Ok(false));
        assert_eq!(fs::metadata(&to).unwrap().modified().unwrap(), made, "nothing asks for another build");
        room.write("kept/a.dxil", "two");
        assert_eq!(put(&from, &to), Ok(true));
        assert_eq!(room.read("a.dxil").as_deref(), Some("two"));
        assert!(!room.0.join("a.dxil.part").exists());
        assert!(put(&room.0.join("none"), &to).unwrap_err().contains("none"));
    }

    #[test]
    fn a_folder_takes_what_is_kept_and_loses_what_is_not() {
        let room = Room::new("mirror");
        for (path, text) in [("kept/intel/a.dxil", "a"), ("kept/intel/notes.txt", "n"), ("made/intel/a.dxil", "old")] {
            room.write(path, text);
        }
        room.write("made/intel/gone.dxil", "g");
        mirror(&room.0.join("kept/intel"), &room.0.join("made/intel"), a_shader).unwrap();
        assert_eq!(room.all("made/intel"), ["a.dxil"]);
        assert_eq!(room.read("made/intel/a.dxil").as_deref(), Some("a"));

        room.write("kept/cut/ONE/a.dxil", "1");
        room.write("made/cut/ONE/b.dxil", "2");
        room.write("made/cut/TWO/a.dxil", "3");
        mirror_folders(&room.0.join("kept/cut"), &room.0.join("made/cut"), a_shader).unwrap();
        assert_eq!(room.all("made/cut"), ["ONE"]);
        assert_eq!(room.all("made/cut/ONE"), ["a.dxil"]);
        room.write("made/raw/a.dxil", "4");
        mirror(&room.0.join("kept/raw"), &room.0.join("made/raw"), a_shader).unwrap();
        assert!(!room.0.join("made/raw").exists(), "nothing of it is kept any more");
    }

    #[test]
    fn the_first_folder_that_holds_a_name_gives_it() {
        let room = Room::new("lay");
        room.write("diagnostics/a.dxil", "counts");
        room.write("kept/a.dxil", "plain");
        room.write("kept/b.dxil", "b");
        room.write("made/c.dxil", "of another build");
        let folders = [room.0.join("diagnostics"), room.0.join("kept")];
        let laid = lay(&[&folders[0], &folders[1]], &room.0.join("made"), a_shader).unwrap();
        assert_eq!(laid, ["a.dxil", "b.dxil"]);
        assert_eq!(room.read("made/a.dxil").as_deref(), Some("counts"));
        assert_eq!(room.all("made"), ["a.dxil", "b.dxil", "c.dxil"]);
    }

    #[test]
    fn builds_that_share_a_folder_take_turns() {
        let room = Room::new("turns");
        room.write("kept/a.dxil", &"x".repeat(1 << 16));
        let (inside, most, missing) = (AtomicBool::new(false), AtomicUsize::new(0), AtomicBool::new(false));
        std::thread::scope(|scope| {
            for build in 0..4 {
                let (room, inside, most, missing) = (&room, &inside, &most, &missing);
                scope.spawn(move || {
                    for _ in 0..20 {
                        let turn = turn(&room.0.join("one.lock")).unwrap();
                        assert!(!inside.swap(true, SeqCst), "build {build} came in while another was there");
                        mirror(&room.0.join("kept"), &room.0.join("made"), a_shader).unwrap();
                        missing.fetch_or(!room.0.join("made/a.dxil").is_file(), SeqCst);
                        most.fetch_add(1, SeqCst);
                        inside.store(false, SeqCst);
                        drop(turn);
                    }
                });
            }
        });
        assert_eq!((most.into_inner(), missing.into_inner()), (80, false));
    }
}
