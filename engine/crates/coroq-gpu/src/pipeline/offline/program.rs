// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::OnceLock;

use coroq_shader::emit::was;

use super::{build_key, windows_cache};
use crate::host::vendor_profile::{self, Lever};

const FOLDER_SWITCH: &str = "COROQ_PREP_PER_FOLDER";
const FIRST_FOLDER: &str = "program-folder.txt";

pub(super) fn name_of(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?.trim();
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
}

static NAME: OnceLock<Option<String>> = OnceLock::new();

pub(super) fn stand_in(file: &str) -> bool {
    NAME.set(name_of(Path::new(file))).is_ok()
}

fn name() -> Option<&'static str> {
    NAME.get_or_init(|| name_of(&std::env::current_exe().ok()?)).as_deref()
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let value = std::env::var(Lever::PrepPerExe.switch()).ok();
        vendor_profile::state(Lever::PrepPerExe, value.as_deref(), vendor_profile::vendor()) == Some(true)
    })
}

pub(super) fn mark_of(program: &Path) -> Option<String> {
    let path = program.to_str()?.trim();
    (!path.is_empty()).then(|| blake3::hash(path.to_lowercase().as_bytes()).to_hex()[..16].to_owned())
}

fn moved(prepared: &Path, mark: &str) -> bool {
    let file = prepared.join(FIRST_FOLDER);
    match std::fs::read_to_string(&file) {
        Ok(first) => !first.trim().is_empty() && first.trim() != mark,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if let Ok(mut new) = std::fs::OpenOptions::new().write(true).create_new(true).open(&file) {
                let _ = new.write_all(mark.as_bytes());
            }
            false
        }
        Err(_) => false,
    }
}

pub(super) fn per_folder() -> bool {
    !std::env::var(FOLDER_SWITCH).is_ok_and(|v| v.trim() == "0")
}

fn other_folder() -> Option<&'static str> {
    static OTHER: OnceLock<Option<String>> = OnceLock::new();
    OTHER
        .get_or_init(|| {
            if !per_folder() {
                return None;
            }
            let mark = mark_of(&std::env::current_exe().ok()?)?;
            moved(super::blobs::dir()?, &mark).then_some(mark)
        })
        .as_deref()
}

pub(super) fn feed_context(h: &mut blake3::Hasher) {
    let kept = on();
    let program = name();
    let folder = if kept { other_folder() } else { None };
    let emptied = if kept { windows_cache::times() } else { 0 };
    if let (true, Some(program)) = (kept, program) {
        h.update(b"driver cache program ");
        h.update(program.as_bytes());
        h.update(&[0]);
        if let Ok(key) = if was::held() { build_key::installed_here() } else { build_key::exact_here() } {
            h.update(key.as_bytes());
        }
        if let Some(folder) = folder {
            h.update(b"driver cache folder ");
            h.update(folder.as_bytes());
        }
        windows_cache::feed(h, emptied);
    }
    static SAID: OnceLock<()> = OnceLock::new();
    SAID.get_or_init(|| {
        tracing::info!(
            on = kept,
            program = program.unwrap_or("-"),
            other_folder = folder.is_some(),
            emptied,
            "pipelines: the preparation is kept per engine program, the name the NVIDIA driver keys its own shader \
             cache on: a program of another name is prepared again, and so is another shader key (shader-key \
             --print --by-maker), at which the launcher empties the driver's cache; every pipeline is loaded from its \
             blob in that program so that the driver fills its cache for it ({}: on on NVIDIA cards, 0 off, 1 on); \
             Windows keeps the driver's work per folder of the program, so the same program in another folder than the \
             first is prepared again too ({FOLDER_SWITCH}=0: not), and so is one whose folder Windows emptied since \
             (emptied: how many times)",
            Lever::PrepPerExe.switch()
        );
    });
}

#[cfg(test)]
mod tests {
    use super::{FIRST_FOLDER, mark_of, moved, name_of};
    use std::path::Path;

    #[test]
    fn the_program_is_its_file_name_in_lower_case() {
        assert_eq!(name_of(Path::new(r"C:\x\native\Coroq-Engine-Test.exe")).as_deref(), Some("coroq-engine-test.exe"));
        assert_ne!(name_of(Path::new(r"C:\x\native\coroq-engine-test.exe")), name_of(Path::new(r"C:\x\native\coroq-engine.exe")));
        assert_eq!(name_of(Path::new("C:\\Users\\a\\Desktop\\b\\native\\coroq-engine.exe")).as_deref(), Some("coroq-engine.exe"));
        assert_eq!(
            name_of(Path::new(r"C:\one\coroq-engine.exe")),
            name_of(Path::new(r"E:\two\other\COROQ-ENGINE.EXE"))
        );
        assert_eq!(name_of(Path::new(r"\")), None);
    }

    #[test]
    fn the_same_program_in_another_folder_is_prepared_again() {
        let prepared = std::env::temp_dir().join(format!("coroq-program-folder-{}", std::process::id()));
        std::fs::create_dir_all(&prepared).unwrap();
        let mark = |path: &str| mark_of(Path::new(path)).unwrap();
        let (one, two) = (mark(r"C:\one\native\coroq-engine.exe"), mark(r"C:\two\native\coroq-engine.exe"));
        assert_ne!(one, two);
        assert_eq!(one, mark(r"c:\ONE\Native\Coroq-Engine.exe"));

        assert!(!moved(&prepared, &one), "the first folder is the one the shaders were prepared in");
        assert_eq!(std::fs::read_to_string(prepared.join(FIRST_FOLDER)).unwrap(), one);
        assert!(!moved(&prepared, &one));
        assert!(moved(&prepared, &two));
        assert!(!moved(&prepared, &one), "back in the first folder, its shaders are still ready");
        assert_eq!(std::fs::read_to_string(prepared.join(FIRST_FOLDER)).unwrap(), one);

        std::fs::write(prepared.join(FIRST_FOLDER), "").unwrap();
        assert!(!moved(&prepared, &two), "a record cut short makes nothing again");
        std::fs::remove_dir_all(&prepared).unwrap();
        assert!(!moved(&prepared, &two), "nothing prepared yet");
        assert!(!prepared.exists());
    }
}
