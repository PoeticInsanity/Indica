// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode,
};
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW, LoadLibraryW,
};

fn dll_name(name: &str) -> bool {
    !name.contains(['/', '\\', ':'])
        && Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
}

fn mods_folder(local: &Path) -> PathBuf {
    local.join("Indica").join("mods")
}

fn qol_native_folder(local: &Path) -> PathBuf {
    local.join("Indica").join("qol").join("native")
}

fn local_app_data() -> Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is unset")?;
    let local = PathBuf::from(local);
    anyhow::ensure!(local.is_absolute(), "LOCALAPPDATA must be an absolute path");
    Ok(local)
}

fn dlls_in(folder: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let entries = std::fs::read_dir(folder).with_context(|| format!("reading {folder:?}"))?;
    let mut files = BTreeMap::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                println!("mods           could not read an entry in {folder:?}: {error}");
                continue;
            }
        };
        let name = entry.file_name();
        if let Some(name) = name.to_str().filter(|name| dll_name(name)) {
            let path = entry.path();
            if path.is_file() {
                files.entry(name.to_lowercase()).or_insert(path);
            }
        }
    }
    Ok(files)
}

fn installed() -> Result<BTreeMap<String, PathBuf>> {
    dlls_in(&mods_folder(&local_app_data()?))
}

#[cfg(test)]
fn installed_in(local: &Path) -> Result<BTreeMap<String, PathBuf>> {
    dlls_in(&mods_folder(local))
}

pub(super) fn load_library(
    path: &Path,
    load: impl FnOnce(*const u16) -> HMODULE,
) -> io::Result<HMODULE> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut previous = 0;
    let changed = unsafe {
        SetThreadErrorMode(
            SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX,
            &mut previous,
        )
    };
    let module = load(wide.as_ptr());
    let result = if module.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(module)
    };
    if changed != 0 {
        unsafe { SetThreadErrorMode(previous, std::ptr::null_mut()) };
    }
    result
}

fn own_folder_first() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_MODS_OWN_FOLDER").is_none_or(|v| v != "0");
        println!("mods           libraries a mod needs looked for in its folder first: {on} (COROQ_MODS_OWN_FOLDER)");
        on
    })
}

fn load_mod(label: &str, path: &Path) {
    let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
    let loaded = if own_folder_first() && path.is_absolute() {
        match load_library(path, |wide| unsafe { LoadLibraryExW(wide, std::ptr::null_mut(), flags) }) {
            Err(error) if error.raw_os_error() == Some(126) => load_library(path, |wide| unsafe { LoadLibraryW(wide) }),
            loaded => loaded,
        }
    } else {
        load_library(path, |wide| unsafe { LoadLibraryW(wide) })
    };
    match loaded {
        Ok(module) => {
            coroq_hle::tape::give_counter(module.cast::<u8>().cast_const());
            println!("{label:<15}{path:?} loaded");
        }
        Err(error) => println!("{label:<15}{path:?} refused: {error}"),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Act {
    Print(String),
    Load { qol: bool, path: PathBuf },
}

fn names_of(value: &OsStr) -> Vec<String> {
    value
        .to_string_lossy()
        .split(';')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Decides what to load from independent optional sources without touching the filesystem or loading DLLs:
/// user mods (COROQ_MODS basenames from %LOCALAPPDATA%\Indica\mods; "all" keeps its meaning) then QoL native
/// mods (COROQ_QOL_MODS basenames only, never "all", from the fixed %LOCALAPPDATA%\Indica\qol\native folder).
/// A basename already seen in COROQ_MODS is refused for QoL so the same DLL is never loaded twice.
fn plan_actions<FM, FQ>(
    mods_env: Option<&OsStr>,
    qol_env: Option<&OsStr>,
    mods_files: FM,
    qol_files: FQ,
) -> Vec<Act>
where
    FM: FnOnce() -> Result<BTreeMap<String, PathBuf>, String>,
    FQ: FnOnce() -> Result<BTreeMap<String, PathBuf>, String>,
{
    let mut actions = Vec::new();
    let mut seen = HashSet::new();
    if let Some(value) = mods_env {
        let names = names_of(value);
        if !names.is_empty() {
            let files = mods_files();
            if value.to_string_lossy().trim().eq_ignore_ascii_case("all") {
                match &files {
                    Ok(files) if files.is_empty() => actions.push(Act::Print("mods           no DLLs found".into())),
                    Ok(files) => {
                        for (key, path) in files {
                            seen.insert(key.clone());
                            actions.push(Act::Load { qol: false, path: path.clone() });
                        }
                    }
                    Err(error) => actions.push(Act::Print(format!("mods           could not list DLLs: {error}"))),
                }
            } else {
                for name in names {
                    let key = name.to_lowercase();
                    if !seen.insert(key.clone()) {
                        continue;
                    }
                    if !dll_name(&name) {
                        actions.push(Act::Print(format!("mod            {name:?} refused: expected a .dll file name")));
                        continue;
                    }
                    match &files {
                        Ok(found) => match found.get(&key) {
                            Some(path) => actions.push(Act::Load { qol: false, path: path.clone() }),
                            None => actions.push(Act::Print(format!("mod            {name:?} refused: file missing from mods folder"))),
                        },
                        Err(error) => actions.push(Act::Print(format!("mod            {name:?} refused: {error}"))),
                    }
                }
            }
        }
    }
    if let Some(value) = qol_env {
        let names = names_of(value);
        if !names.is_empty() {
            let files = qol_files();
            match &files {
                Err(error) => actions.push(Act::Print(format!("qol mod        no QoL native mods loaded: {error}"))),
                Ok(found) => {
                    for name in names {
                        if !dll_name(&name) {
                            actions.push(Act::Print(format!("qol mod        {name:?} refused: expected a .dll file name")));
                            continue;
                        }
                        let key = name.to_lowercase();
                        if !seen.insert(key.clone()) {
                            actions.push(Act::Print(format!("qol mod        {name:?} refused: already loaded from COROQ_MODS or listed twice")));
                            continue;
                        }
                        match found.get(&key) {
                            Some(path) => actions.push(Act::Load { qol: true, path: path.clone() }),
                            None => actions.push(Act::Print(format!("qol mod        {name:?} refused: file missing from QoL native folder"))),
                        }
                    }
                }
            }
        }
    }
    actions
}

pub(super) fn load() {
    let mods = std::env::var_os("COROQ_MODS");
    let qol = std::env::var_os("COROQ_QOL_MODS");
    let actions = plan_actions(
        mods.as_deref(),
        qol.as_deref(),
        || installed().map_err(|error| format!("{error:#}")),
        || {
            let local = local_app_data().map_err(|error| format!("{error:#}"))?;
            dlls_in(&qol_native_folder(&local)).map_err(|error| format!("{error:#}"))
        },
    );
    for action in actions {
        match action {
            Act::Print(line) => println!("{line}"),
            Act::Load { qol, path } => load_mod(if qol { "qol mod" } else { "mod" }, &path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("indica-{prefix}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn mods_load_only_from_the_indica_folder_and_leave_legacy_folders_alone() {
        let local = std::env::temp_dir().join(format!("indica-mods-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&local);
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            let dir = local.join(legacy).join("mods");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("bait.dll"), b"legacy bait").unwrap();
        }
        let folder = mods_folder(&local);
        assert_eq!(folder, local.join("Indica").join("mods"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Good.dll"), b"indica mod").unwrap();
        let files = installed_in(&local).unwrap();
        assert_eq!(files.keys().cloned().collect::<Vec<_>>(), vec!["good.dll".to_string()]);
        assert_eq!(files["good.dll"], folder.join("Good.dll"));
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            assert!(!files.values().any(|p| p.starts_with(local.join(legacy))), "{legacy}");
            assert_eq!(std::fs::read(local.join(legacy).join("mods").join("bait.dll")).unwrap(), b"legacy bait", "{legacy} bait changed");
        }
        std::fs::remove_dir_all(&local).unwrap();
    }

    #[test]
    fn qol_native_folder_is_fixed_under_indica_qol_and_separate_from_mods() {
        let local = sample_dir("qol-folder");
        let mods = mods_folder(&local);
        let native = qol_native_folder(&local);
        assert_eq!(mods, local.join("Indica").join("mods"));
        assert_eq!(native, local.join("Indica").join("qol").join("native"));
        assert_ne!(mods, native);
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::create_dir_all(native.join("Homestead")).unwrap();
        std::fs::write(mods.join("loose.dll"), b"user mod").unwrap();
        std::fs::write(native.join("Motels.dll"), b"motels").unwrap();
        std::fs::write(native.join("homestead.dll"), b"homestead").unwrap();
        std::fs::write(native.join("Motels.ini"), b"sidecar").unwrap();
        std::fs::write(native.join("notes.txt"), b"not a dll").unwrap();
        std::fs::write(native.join("Homestead").join("data.txt"), b"data").unwrap();
        let qol = dlls_in(&native).unwrap();
        assert_eq!(qol.keys().cloned().collect::<Vec<_>>(), vec!["homestead.dll".to_string(), "motels.dll".to_string()]);
        assert!(qol.values().all(|p| p.starts_with(&native)), "{qol:?}");
        let user = installed_in(&local).unwrap();
        assert_eq!(user.keys().cloned().collect::<Vec<_>>(), vec!["loose.dll".to_string()]);
        std::fs::remove_dir_all(&local).unwrap();
    }

    #[test]
    fn invalid_names_are_rejected_and_never_resolve_paths() {
        for good in ["Motels.dll", "homestead.DLL", "a.dll"] {
            assert!(dll_name(good), "{good}");
        }
        for bad in ["all", "all.dll", "", " ", ".dll", "mod.exe", "mod", "sub/mod.dll", "sub\\mod.dll", "../mod.dll", "..\\mod.dll", "C:mod.dll", "C:\\x\\mod.dll", "Motels.dll ", "Motels.dll:stream"] {
            if bad == "all.dll" {
                assert!(dll_name(bad), "all.dll is a plain file name (only the bare word all is special for COROQ_MODS)");
            } else {
                assert!(!dll_name(bad), "{bad:?}");
            }
        }
    }

    #[test]
    fn sources_are_independent_and_ordered() {
        let native = PathBuf::from(r"C:\Users\X\AppData\Local\Indica\qol\native");
        let mods = PathBuf::from(r"C:\Users\X\AppData\Local\Indica\mods");
        let qol_map = || -> Result<BTreeMap<String, PathBuf>, String> {
            Ok(BTreeMap::from([("motels.dll".to_string(), native.join("Motels.dll"))]))
        };
        let mods_map = || -> Result<BTreeMap<String, PathBuf>, String> {
            Ok(BTreeMap::from([("loose.dll".to_string(), mods.join("loose.dll"))]))
        };

        // COROQ_MODS unset + QOL set: the old early return must not skip QoL native mods.
        let only_qol = plan_actions(None, Some(OsStr::new("Motels.dll")), mods_map, qol_map);
        assert_eq!(only_qol, vec![Act::Load { qol: true, path: native.join("Motels.dll") }]);

        // COROQ_MODS set + QOL unset.
        let only_mods = plan_actions(Some(OsStr::new("loose.dll")), None, mods_map, qol_map);
        assert_eq!(only_mods, vec![Act::Load { qol: false, path: mods.join("loose.dll") }]);

        // Both set: user mods first, then QoL native mods.
        let both = plan_actions(Some(OsStr::new("loose.dll")), Some(OsStr::new("Motels.dll")), mods_map, qol_map);
        assert_eq!(both, vec![
            Act::Load { qol: false, path: mods.join("loose.dll") },
            Act::Load { qol: true, path: native.join("Motels.dll") },
        ]);

        // Both unset or empty: nothing happens and no folder is listed.
        let untouched = || -> Result<BTreeMap<String, PathBuf>, String> { panic!("folder must not be listed") };
        assert!(plan_actions(None, None, untouched, untouched).is_empty());
        assert!(plan_actions(Some(OsStr::new(" ; ")), Some(OsStr::new("  ")), untouched, untouched).is_empty());
    }

    #[test]
    fn qol_names_are_validated_and_all_is_not_special() {
        let native = PathBuf::from(r"C:\Users\X\AppData\Local\Indica\qol\native");
        let qol_map = || -> Result<BTreeMap<String, PathBuf>, String> {
            Ok(BTreeMap::from([("motels.dll".to_string(), native.join("Motels.dll"))]))
        };
        let mods_map = || -> Result<BTreeMap<String, PathBuf>, String> { Ok(BTreeMap::new()) };
        let actions = plan_actions(
            None,
            Some(OsStr::new("all;mod.exe;sub/motels.dll;..\\motels.dll;C:motels.dll;Motels.dll;")),
            mods_map,
            qol_map,
        );
        let loads: Vec<_> = actions.iter().filter(|a| matches!(a, Act::Load { .. })).collect();
        assert_eq!(loads, vec![&Act::Load { qol: true, path: native.join("Motels.dll") }]);
        let prints: Vec<_> = actions.iter().filter_map(|a| match a { Act::Print(line) => Some(line.as_str()), _ => None }).collect();
        assert_eq!(prints.len(), 5, "{prints:?}");
        assert!(prints.iter().all(|line| line.starts_with("qol mod")));
        for bad in ["\"all\"", "\"mod.exe\"", "\"sub/motels.dll\"", "\"..\\\\motels.dll\"", "\"C:motels.dll\""] {
            assert!(prints.iter().any(|line| line.contains(bad) && line.contains("expected a .dll file name")), "{bad}: {prints:?}");
        }
    }

    #[test]
    fn duplicate_basename_across_sources_is_refused_for_qol() {
        let native = PathBuf::from(r"C:\Users\X\AppData\Local\Indica\qol\native");
        let mods = PathBuf::from(r"C:\Users\X\AppData\Local\Indica\mods");
        let qol_map = || -> Result<BTreeMap<String, PathBuf>, String> {
            Ok(BTreeMap::from([("motels.dll".to_string(), native.join("Motels.dll"))]))
        };
        let mods_map = || -> Result<BTreeMap<String, PathBuf>, String> {
            Ok(BTreeMap::from([("motels.dll".to_string(), mods.join("Motels.dll"))]))
        };
        let actions = plan_actions(Some(OsStr::new("Motels.dll")), Some(OsStr::new("motels.DLL;Motels.dll")), mods_map, qol_map);
        assert_eq!(actions.len(), 3, "{actions:?}");
        assert_eq!(actions[0], Act::Load { qol: false, path: mods.join("Motels.dll") });
        assert!(matches!(&actions[1], Act::Print(line) if line.starts_with("qol mod") && line.contains("already loaded")));
        assert!(matches!(&actions[2], Act::Print(line) if line.starts_with("qol mod") && line.contains("already loaded")));
        assert!(!actions.iter().any(|a| matches!(a, Act::Load { qol: true, .. })));

        // A repeated QoL basename in the same list is refused after the first load too.
        let mods_none = || -> Result<BTreeMap<String, PathBuf>, String> { Ok(BTreeMap::new()) };
        let qol_twice = plan_actions(None, Some(OsStr::new("Motels.dll;MOTELS.DLL")), mods_none, qol_map);
        assert_eq!(qol_twice.len(), 2);
        assert_eq!(qol_twice[0], Act::Load { qol: true, path: native.join("Motels.dll") });
        assert!(matches!(&qol_twice[1], Act::Print(line) if line.contains("already loaded")));
    }

    #[test]
    fn missing_qol_folder_or_file_is_a_noop_log_line() {
        let mods_none = || -> Result<BTreeMap<String, PathBuf>, String> { Ok(BTreeMap::new()) };
        let no_folder = || -> Result<BTreeMap<String, PathBuf>, String> {
            Err(format!("reading {:?}: The system cannot find the file specified. (os error 2)", r"C:\Users\X\AppData\Local\Indica\qol\native"))
        };
        let missing = plan_actions(None, Some(OsStr::new("Motels.dll")), mods_none, no_folder);
        assert_eq!(missing.len(), 1);
        assert!(matches!(&missing[0], Act::Print(line) if line.starts_with("qol mod") && line.contains("no QoL native mods loaded") && line.contains("reading")));

        let empty = || -> Result<BTreeMap<String, PathBuf>, String> { Ok(BTreeMap::new()) };
        let missing_file = plan_actions(None, Some(OsStr::new("Motels.dll")), mods_none, empty);
        assert_eq!(missing_file.len(), 1);
        assert!(matches!(&missing_file[0], Act::Print(line) if line.starts_with("qol mod") && line.contains("\"Motels.dll\"") && line.contains("file missing from QoL native folder")));
    }

    #[test]
    fn user_mod_semantics_are_unchanged() {
        let mods = PathBuf::from(r"C:\Users\X\AppData\Local\Indica\mods");
        let two = || -> Result<BTreeMap<String, PathBuf>, String> {
            Ok(BTreeMap::from([
                ("a.dll".to_string(), mods.join("A.dll")),
                ("b.dll".to_string(), mods.join("b.dll")),
            ]))
        };
        let all = plan_actions(Some(OsStr::new("all")), None, two, || panic!("qol folder must not be listed"));
        assert_eq!(all, vec![
            Act::Load { qol: false, path: mods.join("A.dll") },
            Act::Load { qol: false, path: mods.join("b.dll") },
        ]);
        let empty = || -> Result<BTreeMap<String, PathBuf>, String> { Ok(BTreeMap::new()) };
        assert_eq!(plan_actions(Some(OsStr::new("all")), None, empty, || panic!("qol folder must not be listed")), vec![Act::Print("mods           no DLLs found".into())]);
        let failed = || -> Result<BTreeMap<String, PathBuf>, String> { Err("LOCALAPPDATA is unset".into()) };
        assert_eq!(plan_actions(Some(OsStr::new("all")), None, failed, || panic!("qol folder must not be listed")), vec![Act::Print("mods           could not list DLLs: LOCALAPPDATA is unset".into())]);
        let refused = plan_actions(Some(OsStr::new("mod.exe;missing.dll;mod.exe")), None, two, || panic!("qol folder must not be listed"));
        assert_eq!(refused, vec![
            Act::Print("mod            \"mod.exe\" refused: expected a .dll file name".into()),
            Act::Print("mod            \"missing.dll\" refused: file missing from mods folder".into()),
        ]);
    }
}
