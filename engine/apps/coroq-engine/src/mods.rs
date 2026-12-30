// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    LoadLibraryExW, LoadLibraryW,
};

mod missing;
#[cfg(test)]
mod tests;

#[cfg(test)]
type Installed = Result<BTreeMap<String, PathBuf>>;

fn is_script(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("asi"))
}

fn dll_name(name: &str) -> bool {
    !name.contains(['/', '\\', ':'])
        && Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
}

fn mod_name(name: &str) -> bool {
    let path = Path::new(name);
    !name.contains(['/', '\\', ':']) && (is_script(path) || dll_name(name))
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

fn mods_folder_from(variable: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf> {
    if let Some(named) = variable("COROQ_MODS_DIR").filter(|named| !named.is_empty()) {
        let named = PathBuf::from(named);
        anyhow::ensure!(named.is_absolute(), "COROQ_MODS_DIR must be an absolute path");
        return Ok(named);
    }
    let local = PathBuf::from(variable("LOCALAPPDATA").context("LOCALAPPDATA is unset")?);
    anyhow::ensure!(local.is_absolute(), "LOCALAPPDATA must be an absolute path");
    Ok(mods_folder(&local))
}

fn user_mods_folder() -> Result<PathBuf> {
    mods_folder_from(|name| std::env::var_os(name))
}

fn files_in(folder: &Path, accepted: fn(&str) -> bool) -> Result<BTreeMap<String, PathBuf>> {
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
        if let Some(name) = name.to_str().filter(|name| accepted(name)) {
            let path = entry.path();
            if path.is_file() {
                files.entry(name.to_lowercase()).or_insert(path);
            }
        }
    }
    Ok(files)
}

fn dlls_in(folder: &Path) -> Result<BTreeMap<String, PathBuf>> {
    files_in(folder, dll_name)
}

fn mods_in(folder: &Path) -> Result<BTreeMap<String, PathBuf>> {
    files_in(folder, mod_name)
}

fn installed() -> Result<BTreeMap<String, PathBuf>> {
    mods_in(&user_mods_folder()?)
}

#[cfg(test)]
fn installed_in(local: &Path) -> Result<BTreeMap<String, PathBuf>> {
    mods_in(&mods_folder(local))
}

#[cfg(test)]
fn asked(value: &str, files: &Installed) -> Vec<Result<PathBuf, String>> {
    if value.trim().eq_ignore_ascii_case("all") {
        return match files {
            Ok(files) if files.is_empty() => vec![Err("mods           no DLLs found".to_owned())],
            Ok(files) => files.values().cloned().map(Ok).collect(),
            Err(error) => vec![Err(format!("mods           could not list DLLs: {error:#}"))],
        };
    }
    let mut seen = HashSet::new();
    value
        .split(';')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .filter(|name| seen.insert(name.to_lowercase()))
        .map(|name| {
            let refused = |why: &str| format!("mod            {name:?} refused: {why}");
            if !mod_name(name) {
                return Err(refused("expected a .dll or .asi file name"));
            }
            let files = files.as_ref().map_err(|error| refused(&format!("{error:#}")))?;
            files.get(&name.to_lowercase()).cloned().ok_or_else(|| refused("file missing from mods folder"))
        })
        .collect()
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

fn load_mod(label: &str, path: &Path) -> String {
    let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
    let own_folder = own_folder_first() && path.is_absolute();
    let loaded = if own_folder {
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
            format!("{label:<15}{path:?} loaded")
        }
        Err(error) => format!("{label:<15}{path:?} refused: {}", why(path, &error, own_folder)),
    }
}

pub(super) fn why(path: &Path, error: &io::Error, own_folder: bool) -> String {
    let missing = match error.raw_os_error() {
        Some(126) => missing::libraries(path, own_folder),
        _ => Vec::new(),
    };
    if missing.is_empty() {
        return error.to_string();
    }
    format!("{error}; missing: {}", missing.join(", "))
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
/// user mods (COROQ_MODS basenames from COROQ_MODS_DIR or %LOCALAPPDATA%\Indica\mods; "all" keeps its meaning,
/// .dll files loaded now and .asi scripts returned for `load_scripts`) then QoL native mods (COROQ_QOL_MODS
/// basenames only, never "all", from the fixed %LOCALAPPDATA%\Indica\qol\native folder). A basename already seen
/// in COROQ_MODS is refused for QoL so the same file is never loaded twice.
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
    let mut script_names = HashSet::new();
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
                            if is_script(path) {
                                script_names.insert(key.clone());
                            }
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
                    if !mod_name(&name) {
                        actions.push(Act::Print(format!("mod            {name:?} refused: expected a .dll or .asi file name")));
                        continue;
                    }
                    match &files {
                        Ok(found) => match found.get(&key) {
                            Some(path) => {
                                if is_script(path) {
                                    script_names.insert(key);
                                }
                                actions.push(Act::Load { qol: false, path: path.clone() });
                            }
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
                        if !seen.insert(key.clone()) || script_names.contains(&key) {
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

pub(super) fn load() -> Vec<PathBuf> {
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
    let mut scripts = Vec::new();
    for action in actions {
        match action {
            Act::Print(line) => println!("{line}"),
            Act::Load { qol: false, path } if is_script(&path) => scripts.push(path),
            Act::Load { qol, path } => println!("{}", load_mod(if qol { "qol mod" } else { "mod" }, &path)),
        }
    }
    scripts
}

fn in_memory(name: &OsStr) -> Option<PathBuf> {
    let wide: Vec<u16> = name.encode_wide().chain([0]).collect();
    let module = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if module.is_null() {
        return None;
    }
    let mut buffer = [0; 1024];
    let length = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    Some(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

fn load_script(path: &Path, hooks: &[PathBuf]) -> String {
    let name = path.file_name().unwrap_or_default();
    if let Some(from) = in_memory(name) {
        return format!("mod            {path:?} loaded already, from {from:?}");
    }
    let plugin = |hook: &PathBuf| Some(hook.parent()?.join("plugins").join(name));
    match hooks.iter().filter_map(plugin).find(|plugin| plugin.is_file()) {
        Some(plugin) => format!("mod            {path:?} left to its loader, which has {plugin:?}"),
        None => load_mod("mod", path),
    }
}

pub(super) fn load_scripts(scripts: &[PathBuf], hooks: &[PathBuf]) {
    for path in scripts {
        println!("{}", load_script(path, hooks));
    }
}
