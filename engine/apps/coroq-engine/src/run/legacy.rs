// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, File};
use std::io;
use std::path::Path;

use anyhow::{Context, Result};

const ZERO_TITLE: &str = "00000000";
const ZERO_SCID: &str = "00000000-0000-0000-0000-000000000000";
const COPIED_MARK: &str = "saves-from-00000000.txt";

#[derive(PartialEq)]
enum Kind {
    Missing,
    File,
    Directory,
    Skip,
}

#[cfg(windows)]
fn is_reparse_point(attributes: u32) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

fn kind(path: &Path) -> io::Result<Kind> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Kind::Missing),
        Err(e) => return Err(e),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if is_reparse_point(meta.file_attributes()) {
            return Ok(Kind::Skip);
        }
    }
    Ok(if meta.is_file() {
        Kind::File
    } else if meta.is_dir() {
        Kind::Directory
    } else {
        Kind::Skip
    })
}

fn has_files(dir: &Path) -> io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        match kind(&path)? {
            Kind::File => return Ok(true),
            Kind::Directory if has_files(&path)? => return Ok(true),
            _ => {}
        }
    }
    Ok(false)
}

fn copy_file(src: &Path, dst: &Path) -> io::Result<()> {
    let mut input = File::open(src)?;
    let mut output = File::create_new(dst)?;
    if let Err(error) = io::copy(&mut input, &mut output) {
        drop(output);
        let _ = fs::remove_file(dst);
        return Err(error);
    }
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path) -> io::Result<usize> {
    match kind(dst)? {
        Kind::Missing => fs::create_dir(dst)?,
        Kind::Directory => {}
        _ => return Ok(0),
    }
    let mut copied = 0;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let result = match kind(&from)? {
            Kind::Directory => copy_tree(&from, &to),
            Kind::File if kind(&to)? == Kind::Missing => copy_file(&from, &to).map(|_| 1),
            _ => continue,
        };
        match result {
            Ok(count) => copied += count,
            Err(error) => tracing::warn!(from = %from.display(), to = %to.display(), %error, "zero-id data: a file did not copy"),
        }
    }
    Ok(copied)
}

fn target_scid(title_id: u32) -> String {
    format!("00000000-0000-0000-0000-0000{title_id:08x}")
}

fn copy_saves_tree(src: &Path, dst: &Path, scid: &str, depth: usize, missed: &mut usize) -> io::Result<usize> {
    match kind(dst)? {
        Kind::Missing => fs::create_dir(dst)?,
        Kind::Directory => {}
        _ => return Ok(0),
    }
    let mut copied = 0;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let file_name = entry.file_name();
        let mapped = if depth == 1 && file_name.to_string_lossy().eq_ignore_ascii_case(ZERO_SCID) {
            dst.join(scid)
        } else {
            dst.join(&file_name)
        };
        let result = match kind(&from)? {
            Kind::Directory => copy_saves_tree(&from, &mapped, scid, depth + 1, missed),
            Kind::File if kind(&mapped)? == Kind::Missing => copy_file(&from, &mapped).map(|_| 1),
            _ => {
                *missed += 1;
                continue;
            }
        };
        match result {
            Ok(count) => copied += count,
            Err(error) => {
                *missed += 1;
                tracing::warn!(from = %from.display(), to = %mapped.display(), %error, "zero-id data: a save file did not copy")
            }
        }
    }
    Ok(copied)
}

fn empty_or_missing(dst: &Path) -> Result<bool> {
    Ok(match kind(dst)? {
        Kind::Missing => true,
        Kind::Directory => !has_files(dst)?,
        _ => false,
    })
}

fn copy_saves_if_empty(legacy: &Path, target: &Path, scid: &str, missed: &mut usize) -> Result<usize> {
    let src = legacy.join("saves");
    let dst = target.join("saves");
    if !empty_or_missing(&dst)? || kind(&src)? != Kind::Directory || !has_files(&src)? {
        return Ok(0);
    }
    coroq_base::ensure_outside_repo(target)?;
    if kind(target)? == Kind::Missing {
        fs::create_dir(target)?;
    }
    Ok(copy_saves_tree(&src, &dst, scid, 0, missed)?)
}

fn copy_if_empty(legacy: &Path, target: &Path, name: &str) -> Result<usize> {
    let src = legacy.join(name);
    let dst = target.join(name);
    if !empty_or_missing(&dst)? || kind(&src)? != Kind::Directory || !has_files(&src)? {
        return Ok(0);
    }
    coroq_base::ensure_outside_repo(target)?;
    if kind(target)? == Kind::Missing {
        fs::create_dir(target)?;
    }
    Ok(copy_tree(&src, &dst)?)
}

fn recover_zero_scids(saves_dir: &Path, title_id: u32, scid: &str) -> Result<()> {
    if kind(saves_dir)? != Kind::Directory {
        return Ok(());
    }
    for profile in fs::read_dir(saves_dir)? {
        let profile = profile?.path();
        if kind(&profile)? != Kind::Directory {
            continue;
        }
        let dst = profile.join(scid);
        if !empty_or_missing(&dst)? {
            continue;
        }
        let zero = fs::read_dir(&profile)?.find_map(|entry| {
            let entry = entry.ok()?;
            entry.file_name().to_string_lossy().eq_ignore_ascii_case(ZERO_SCID).then(|| entry.path())
        });
        let Some(src) = zero else { continue };
        if kind(&src)? != Kind::Directory || !has_files(&src)? {
            continue;
        }
        coroq_base::ensure_outside_repo(&dst)?;
        let copied = copy_tree(&src, &dst)?;
        if copied > 0 {
            tracing::warn!(
                "zero-id data: {copied} save file(s) copied from {ZERO_SCID} to {scid} under {title_id:08X}, the \
                 original folder kept"
            );
        }
    }
    Ok(())
}

fn mark_copied(target: &Path, copied: usize) {
    let text = format!("{ZERO_TITLE}\n{copied}\n");
    if let Err(error) = fs::write(target.join(COPIED_MARK), text) {
        tracing::warn!(%error, "zero-id data: the copy's mark was not written; the launcher keeps showing {ZERO_TITLE}");
    }
}

pub(super) fn preserve(root: &Path, title_id: u32) -> Result<()> {
    if title_id == 0 || !root.is_dir() {
        return Ok(());
    }
    let legacy = root.join(ZERO_TITLE);
    let target = root.join(format!("{title_id:08X}"));
    let scid = target_scid(title_id);
    if !matches!(kind(&target)?, Kind::Directory | Kind::Missing) {
        return Ok(());
    }
    let mut missed = 0;
    let copied = if kind(&legacy)? == Kind::Directory {
        copy_saves_if_empty(&legacy, &target, &scid, &mut missed).context("copying the saves")?
    } else {
        0
    };
    if copied > 0 {
        tracing::warn!("zero-id data: saves copied from {ZERO_TITLE} to {title_id:08X}, the {ZERO_TITLE} folder kept as it is");
        if missed == 0 {
            mark_copied(&target, copied);
        } else {
            tracing::warn!(missed, "zero-id data: some saves did not copy; the launcher keeps showing {ZERO_TITLE}");
        }
        if let Err(error) = copy_if_empty(&legacy, &target, "storage") {
            tracing::warn!(%error, "zero-id data: the storage folder did not copy");
        }
        let settings = legacy.join("settings.ini");
        let dst = target.join("settings.ini");
        if kind(&settings)? == Kind::File && kind(&dst)? == Kind::Missing {
            copy_file(&settings, &dst).context("copying settings.ini")?;
        }
    }
    recover_zero_scids(&target.join("saves"), title_id, &scid).context("moving the zero SCID saves")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const ID: u32 = 0x7952_987A;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("coroq-zero-title-{}-{nonce}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, name: &str, value: &str) {
            let file = self.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, value).unwrap();
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }

        fn legacy() -> Self {
            let f = Self::new();
            f.write("00000000/saves/user/slot", "progress");
            f.write("00000000/storage/folder/file", "data");
            f.write("00000000/settings.ini", "original");
            f
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(windows)]
    #[test]
    fn reparse_points_are_skipped_for_files_and_folders() {
        for attrs in [0x10, 0x20, 0x21, 0x12] {
            assert!(!is_reparse_point(attrs));
            assert!(is_reparse_point(attrs | 0x400));
        }
    }

    #[test]
    fn scid_names_the_title_in_lower_case() {
        assert_eq!(target_scid(ID), "00000000-0000-0000-0000-00007952987a");
    }

    #[test]
    fn zero_id_is_never_a_target() {
        let f = Fixture::legacy();
        preserve(&f.0, 0).unwrap();
        assert_eq!(fs::read_dir(&f.0).unwrap().count(), 1);
    }

    #[test]
    fn empty_profile_takes_saves_and_storage_but_keeps_its_settings() {
        let f = Fixture::legacy();
        fs::create_dir_all(f.0.join("7952987A/saves/user")).unwrap();
        f.write("7952987A/settings.ini", "launcher");
        preserve(&f.0, ID).unwrap();
        assert_eq!(f.read("7952987A/saves/user/slot"), "progress");
        assert_eq!(f.read("7952987A/storage/folder/file"), "data");
        assert_eq!(f.read("7952987A/settings.ini"), "launcher");
        assert_eq!(f.read("00000000/saves/user/slot"), "progress");
        assert_eq!(f.read("00000000/storage/folder/file"), "data");
        assert_eq!(f.read("00000000/settings.ini"), "original");
        assert_eq!(f.read("7952987A/saves-from-00000000.txt"), "00000000\n1\n");
    }

    #[test]
    fn missing_profile_takes_the_settings_once() {
        let f = Fixture::legacy();
        preserve(&f.0, ID).unwrap();
        assert_eq!(f.read("7952987A/settings.ini"), "original");
        assert_eq!(f.read("7952987A/saves/user/slot"), "progress");
        f.write("7952987A/saves/user/slot", "new progress");
        f.write("00000000/saves/extra", "old");
        preserve(&f.0, ID).unwrap();
        assert_eq!(f.read("7952987A/saves/user/slot"), "new progress");
        assert!(!f.0.join("7952987A/saves/extra").exists());
    }

    #[test]
    fn any_save_already_in_the_profile_stops_the_copy() {
        let f = Fixture::legacy();
        f.write("7952987A/saves/other/nested/data", "new");
        preserve(&f.0, ID).unwrap();
        assert_eq!(f.read("7952987A/saves/other/nested/data"), "new");
        for name in ["saves/user/slot", "storage", "settings.ini", COPIED_MARK] {
            assert!(!f.0.join("7952987A").join(name).exists());
        }
    }

    #[test]
    fn filled_storage_is_never_merged() {
        let f = Fixture::legacy();
        f.write("7952987A/storage/other/file", "new");
        preserve(&f.0, ID).unwrap();
        assert_eq!(f.read("7952987A/saves/user/slot"), "progress");
        assert_eq!(f.read("7952987A/storage/other/file"), "new");
        assert!(!f.0.join("7952987A/storage/folder").exists());
    }

    #[test]
    fn empty_zero_id_saves_copy_nothing() {
        let f = Fixture::new();
        fs::create_dir_all(f.0.join("00000000/saves/empty")).unwrap();
        f.write("00000000/settings.ini", "legacy");
        preserve(&f.0, ID).unwrap();
        assert!(!f.0.join("7952987A").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_save_leaves_nothing_behind_and_is_retried() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = Fixture::legacy();
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(f.0.join("00000000/saves/user/slot")).unwrap();
        preserve(&f.0, ID).unwrap();
        assert!(!f.0.join("7952987A/saves/user/slot").exists());
        assert!(!f.0.join("7952987A/settings.ini").exists());
        assert!(!f.0.join("7952987A").join(COPIED_MARK).exists());
        drop(lock);
        preserve(&f.0, ID).unwrap();
        assert_eq!(f.read("7952987A/saves/user/slot"), "progress");
    }

    #[test]
    fn zero_scid_folders_move_to_the_title_scid() {
        let f = Fixture::new();
        f.write("00000000/saves/0009000000000001/00000000-0000-0000-0000-000000000000/SARC0001/v1/0", "story-slot");
        preserve(&f.0, ID).unwrap();
        assert_eq!(
            f.read("7952987A/saves/0009000000000001/00000000-0000-0000-0000-00007952987a/SARC0001/v1/0"),
            "story-slot"
        );
        assert!(!f.0.join("7952987A/saves/0009000000000001/00000000-0000-0000-0000-000000000000").exists());
        assert_eq!(
            f.read("00000000/saves/0009000000000001/00000000-0000-0000-0000-000000000000/SARC0001/v1/0"),
            "story-slot"
        );

        let manual = Fixture::new();
        manual.write("7952987A/saves/0009000000000001/00000000-0000-0000-0000-000000000000/SARC0002/v1/0", "manual-copy");
        preserve(&manual.0, ID).unwrap();
        assert_eq!(
            manual.read("7952987A/saves/0009000000000001/00000000-0000-0000-0000-00007952987a/SARC0002/v1/0"),
            "manual-copy"
        );
        manual.write("7952987A/saves/0009000000000001/00000000-0000-0000-0000-000000000000/SARC0003/v1/0", "extra");
        preserve(&manual.0, ID).unwrap();
        assert!(
            !manual.0.join("7952987A/saves/0009000000000001/00000000-0000-0000-0000-00007952987a/SARC0003/v1/0").exists()
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_partial_copy_leaves_no_mark() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = Fixture::legacy();
        f.write("00000000/saves/user/other", "second");
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(f.0.join("00000000/saves/user/slot")).unwrap();
        preserve(&f.0, ID).unwrap();
        drop(lock);
        assert_eq!(f.read("7952987A/saves/user/other"), "second");
        assert!(!f.0.join("7952987A/saves/user/slot").exists());
        assert!(!f.0.join("7952987A").join(COPIED_MARK).exists());
        assert_eq!(f.read("00000000/saves/user/slot"), "progress");
    }
}
