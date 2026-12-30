// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::FreeLibrary;

use super::*;

mod made;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("coroq-mods-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn put(&self, name: &str, exports: &[&str], imports: &[(&str, &str)]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, made::library(exports, imports)).unwrap();
        path
    }

    fn let_go(folder: &Path) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                Folder::let_go(&path);
            }
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            let module = unsafe { GetModuleHandleW(wide.as_ptr()) };
            if !module.is_null() {
                unsafe { FreeLibrary(module) };
            }
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        Folder::let_go(&self.0);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn loaded(path: &Path) -> bool {
    in_memory(path.as_os_str()).is_some()
}

fn listed(names: &[&str]) -> Installed {
    Ok(names.iter().map(|name| (name.to_lowercase(), PathBuf::from(format!("C:\\mods\\{name}")))).collect())
}

fn said(value: &str, files: &Installed) -> Vec<String> {
    let name = |path: PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    asked(value, files).into_iter().map(|file| file.map_or_else(|refused| refused, name)).collect()
}

#[test]
fn a_mod_is_a_dll_or_a_script_by_its_name() {
    for good in ["a.dll", "Loose Files.DLL", "camera.asi", "Camera.ASI", "mod\u{e9}.asi"] {
        assert!(mod_name(good), "{good}");
    }
    for bad in ["", "dll", "asi", "a.exe", "a.asi.txt", "..\\a.asi", "sub/a.dll", "C:a.asi"] {
        assert!(!mod_name(bad), "{bad}");
    }
    assert!(is_script(Path::new("C:\\mods\\Camera.ASI")) && !is_script(Path::new("C:\\mods\\asi.dll")));
}

#[test]
fn the_mods_folder_is_the_one_named_and_else_the_one_of_the_player() {
    let folder = |named: &str, local: &str| {
        mods_folder_from(|name| match name {
            "COROQ_MODS_DIR" => Some(named.into()),
            "LOCALAPPDATA" => Some(local.into()),
            _ => None,
        })
    };
    let own = PathBuf::from("C:\\Local\\Indica\\mods");
    assert_eq!(folder("", "C:\\Local").unwrap(), own);
    assert_eq!(folder("C:\\Coroq\\portable\\Local\\Indica\\mods", "C:\\Local").unwrap(), PathBuf::from("C:\\Coroq\\portable\\Local\\Indica\\mods"));
    assert!(folder("mods", "C:\\Local").is_err() && folder("", "Local").is_err() && mods_folder_from(|_| None).is_err());
}

#[test]
fn the_list_keeps_its_order_and_says_what_it_refuses() {
    let files = listed(&["b.dll", "A.DLL", "Camera.asi"]);
    let refused = |name: &str, why: &str| format!("mod            {name:?} refused: {why}");
    assert_eq!(
        said(" camera.ASI ; b.dll;;B.DLL;a.dll;gone.asi;notes.txt", &files),
        [
            "Camera.asi".to_owned(),
            "b.dll".to_owned(),
            "A.DLL".to_owned(),
            refused("gone.asi", "file missing from mods folder"),
            refused("notes.txt", "expected a .dll or .asi file name"),
        ]
    );
    assert_eq!(said("ALL", &files), ["A.DLL", "b.dll", "Camera.asi"]);
    assert_eq!(said("all", &listed(&[])), ["mods           no DLLs found"]);
    let unreadable = Err(anyhow::anyhow!("no such folder"));
    assert_eq!(said("a.asi", &unreadable), [refused("a.asi", "no such folder")]);
}

#[test]
fn a_script_finds_the_library_of_its_loader_in_memory() {
    let folder = Folder::new("loader");
    let script = folder.put("KvScriptOne.asi", &[], &[("KvLoaderOne.dll", "kv_register"), ("KERNEL32.dll", "GetTickCount64")]);
    let refused = load_script(&script, &[]);
    assert!(refused.starts_with(&format!("mod            {script:?} refused: ")), "{refused}");
    assert!(refused.ends_with("(os error 126); missing: KvLoaderOne.dll"), "{refused}");
    assert!(!loaded(&script));

    let hook = folder.put("hook\\KvLoaderOne.dll", &["coroq_on_title_mapped", "kv_register"], &[]);
    load_library(&hook, |wide| unsafe { LoadLibraryW(wide) }).unwrap();
    assert_eq!(load_script(&script, &[hook]), format!("mod            {script:?} loaded"));
    assert!(loaded(&script));
}

#[test]
fn a_script_already_there_is_left_alone() {
    let folder = Folder::new("twice");
    let ours = folder.put("KvScriptTwo.asi", &[], &[]);
    let theirs = folder.put("hook\\plugins\\KvScriptTwo.asi", &[], &[]);
    let hook = folder.0.join("hook\\KvLoaderTwo.dll");
    let left = load_script(&ours, std::slice::from_ref(&hook));
    assert_eq!(left, format!("mod            {ours:?} left to its loader, which has {theirs:?}"));
    assert!(!loaded(&ours) && !loaded(&theirs));

    load_library(&theirs, |wide| unsafe { LoadLibraryW(wide) }).unwrap();
    let already = load_script(&ours, &[]);
    assert!(already.starts_with(&format!("mod            {ours:?} loaded already, from ")), "{already}");
    assert!(already.contains("plugins"), "{already}");
    assert!(!loaded(&ours));

    let other = folder.put("KvScriptThree.asi", &[], &[]);
    assert_eq!(load_script(&other, &[hook]), format!("mod            {other:?} loaded"));
}

#[test]
fn a_missing_library_is_named_even_behind_another() {
    let folder = Folder::new("behind");
    let imports = [("KvBeside.dll", "one"), ("KvAbsentA.dll", "two"), ("VERSION.dll", "GetFileVersionInfoW"), ("api-ms-win-none-l1-1-0.dll", "three")];
    let script = folder.put("KvScriptFour.asi", &[], &imports);
    folder.put("KvBeside.dll", &["one"], &[("KvAbsentB.dll", "four"), ("kvabsenta.dll", "two")]);
    assert_eq!(missing::libraries(&script, true), ["KvAbsentA.dll", "KvAbsentB.dll"]);
    assert_eq!(missing::libraries(&script, false), ["KvBeside.dll", "KvAbsentA.dll"]);

    let odd = folder.put("KvScriptFive.asi", &[], &[("..\\up.dll", "one"), ("two\nlines.dll", "two"), ("a;b.dll", "three")]);
    assert!(missing::libraries(&odd, true).is_empty());
    std::fs::write(&odd, b"MZ").unwrap();
    assert!(missing::libraries(&odd, true).is_empty() && missing::libraries(&folder.0.join("gone.asi"), true).is_empty());
}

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
    let native = PathBuf::from("C:\\Users\\X\\AppData\\Local\\Indica\\qol\\native");
    let mods = PathBuf::from("C:\\Users\\X\\AppData\\Local\\Indica\\mods");
    let qol_map = || -> Result<BTreeMap<String, PathBuf>, String> {
        Ok(BTreeMap::from([("motels.dll".to_string(), native.join("Motels.dll"))]))
    };
    let mods_map = || -> Result<BTreeMap<String, PathBuf>, String> {
        Ok(BTreeMap::from([("loose.dll".to_string(), mods.join("loose.dll"))]))
    };

    let only_qol = plan_actions(None, Some(OsStr::new("Motels.dll")), mods_map, qol_map);
    assert_eq!(only_qol, vec![Act::Load { qol: true, path: native.join("Motels.dll") }]);

    let only_mods = plan_actions(Some(OsStr::new("loose.dll")), None, mods_map, qol_map);
    assert_eq!(only_mods, vec![Act::Load { qol: false, path: mods.join("loose.dll") }]);

    let both = plan_actions(Some(OsStr::new("loose.dll")), Some(OsStr::new("Motels.dll")), mods_map, qol_map);
    assert_eq!(both, vec![
        Act::Load { qol: false, path: mods.join("loose.dll") },
        Act::Load { qol: true, path: native.join("Motels.dll") },
    ]);

    let untouched = || -> Result<BTreeMap<String, PathBuf>, String> { panic!("folder must not be listed") };
    assert!(plan_actions(None, None, untouched, untouched).is_empty());
    assert!(plan_actions(Some(OsStr::new(" ; ")), Some(OsStr::new("  ")), untouched, untouched).is_empty());
}

#[test]
fn qol_names_are_validated_and_all_is_not_special() {
    let native = PathBuf::from("C:\\Users\\X\\AppData\\Local\\Indica\\qol\\native");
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
    let native = PathBuf::from("C:\\Users\\X\\AppData\\Local\\Indica\\qol\\native");
    let mods = PathBuf::from("C:\\Users\\X\\AppData\\Local\\Indica\\mods");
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
        Err(format!("reading {:?}: The system cannot find the file specified. (os error 2)", "C:\\Users\\X\\AppData\\Local\\Indica\\qol\\native"))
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
    let mods = PathBuf::from("C:\\Users\\X\\AppData\\Local\\Indica\\mods");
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
        Act::Print("mod            \"mod.exe\" refused: expected a .dll or .asi file name".into()),
        Act::Print("mod            \"missing.dll\" refused: file missing from mods folder".into()),
    ]);
}
