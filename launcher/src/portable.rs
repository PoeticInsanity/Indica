// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type Variables<'a> = &'a dyn Fn(&str) -> Option<OsString>;

fn within(path: &Path, folder: &Path) -> bool {
    let plain = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    plain(path).starts_with(plain(folder))
}

fn beside(install: &Path, variable: Variables) -> Option<PathBuf> {
    let folder = install.join("portable");
    let reserved = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(|name| variable(name).filter(|value| !value.is_empty()))
        .any(|reserved| within(install, Path::new(&reserved)));
    let wanted = variable("COROQ_PORTABLE").is_none_or(|value| value != "0");
    (wanted && !reserved && ours(&folder)).then_some(folder)
}

fn ours(folder: &Path) -> bool {
    ["Roaming", "Local"].iter().any(|name| folder.join(name).is_dir())
        || std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
}

fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER.get_or_init(|| beside(std::env::current_exe().ok()?.parent()?, &|name| std::env::var_os(name))).as_deref()
}

pub(crate) fn appdata() -> Option<OsString> {
    folder().map(|portable| portable.join("Roaming").into_os_string()).or_else(|| std::env::var_os("APPDATA"))
}

#[allow(dead_code)]
pub(crate) fn for_the_game() -> Vec<(&'static str, PathBuf)> {
    folder().map_or_else(Vec::new, |portable| folders(portable, &|name| std::env::var_os(name)))
}

fn folders(portable: &Path, variable: Variables) -> Vec<(&'static str, PathBuf)> {
    let (roaming, local) = (portable.join("Roaming").join("Coroq"), portable.join("Local").join("Coroq"));
    [
        ("COROQ_LOG_DIR", roaming.clone()),
        ("COROQ_GRAPHICS_FILE", roaming.join("graphics.json")),
        ("COROQ_CACHE_DIR", local.join("cache")),
        ("COROQ_DATA_DIR", local.join("data")),
        ("COROQ_MODS_DIR", local.join("mods")),
        ("COROQ_SCREENSHOTS", portable.join("Screenshots")),
    ]
    .into_iter()
    .filter(|(name, _)| variable(name).is_none_or(|value| value.is_empty()))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_beside_the_program_turns_the_mode_on() {
        let install = std::env::temp_dir().join(format!("coroq-portable-{}", std::process::id()));
        std::fs::create_dir_all(&install).unwrap();
        let none = |_: &str| None;
        assert_eq!(beside(&install, &none), None);
        let portable = install.join("portable");
        std::fs::create_dir(&portable).unwrap();
        assert_eq!(beside(&install, &none), Some(portable.clone()));
        assert_eq!(beside(&install, &|name| (name == "COROQ_PORTABLE").then(|| "0".into())), None);
        let upper = install.to_string_lossy().to_uppercase();
        assert_eq!(beside(&install, &|name| (name == "ProgramFiles").then(|| upper.clone().into())), None);
        assert_eq!(beside(&install, &|name| (name == "ProgramFiles").then(|| format!("{upper}-2").into())), Some(portable.clone()));
        std::fs::write(portable.join("Coroq.exe"), "another copy").unwrap();
        assert_eq!(beside(&install, &none), None);
        std::fs::create_dir(portable.join("Local")).unwrap();
        assert_eq!(beside(&install, &none), Some(portable));
        std::fs::remove_dir_all(&install).unwrap();
    }

    #[test]
    fn the_game_keeps_the_folders_the_player_named() {
        let portable = Path::new("C:\\Coroq\\portable");
        let all = folders(portable, &|_| None);
        assert_eq!(all.len(), 6);
        assert!(all.iter().all(|(_, path)| path.starts_with(portable)));
        let named = folders(portable, &|name| (name == "COROQ_CACHE_DIR").then(|| "E:\\Shaders".into()));
        assert_eq!(named.len(), 5);
        assert!(named.iter().all(|(name, _)| *name != "COROQ_CACHE_DIR"));
    }
}
