// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod folders;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const VARIABLES: &str = "COROQ_";
pub const CRATES: &str = "coroq_";
pub const UNTIL: &str = "1.4";
const OLD_VARIABLES: [&str; 2] = ["COROQ_", "KELVAROQ_"];
const NEW_VARIABLES: &str = "COROQ_";
const FAMILIES: [&str; 3] = ["coroq-", "coroq-", "kelvaroq-"];
const MANIFESTS: [&str; 3] = ["cqm", "cvm", "kvm"];
const CRATE_FAMILIES: [&str; 3] = ["coroq_", "coroq_", "kelvaroq_"];
pub const STORE_MARKERS: [&str; 3] = ["coroq shared store", "coroq shared store", "kelvaroq shared store"];
const FOLDERS: [&str; 3] = ["Coroq", "Coroq", "Kelvaroq"];
const IMAGES: [&str; 3] = ["coroq-image-", "coroq-image-", "kelvaroq-image-"];

static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn renamed() -> bool {
    !OLD_VARIABLES.contains(&VARIABLES)
}

pub fn environment() {
    if !renamed() {
        return;
    }
    for prefix in OLD_VARIABLES {
        let mut old: Vec<(String, std::ffi::OsString)> = std::env::vars_os()
            .filter_map(|(k, v)| {
                let k = k.into_string().ok()?;
                (k.len() > prefix.len() && k.get(..prefix.len())?.eq_ignore_ascii_case(prefix)).then_some((k, v))
            })
            .collect();
        old.sort();
        for (key, value) in old {
            let name = format!("{VARIABLES}{}", &key[prefix.len()..]);
            let read = format!("env: {key} is read under its old name; use {name}. The old name stops working in {UNTIL}");
            match std::env::var_os(&name) {
                None => {
                    unsafe { std::env::set_var(&name, &value) };
                    say(read);
                }
                Some(now) if now == value => keep(read),
                Some(_) => say(format!("env: {name} and {key} are both set; {name} is used")),
            }
            unsafe { std::env::remove_var(&key) };
        }
    }
}

fn keep(line: String) {
    if let Ok(mut said) = SAID.lock() {
        said.push(line);
    }
}

pub fn say(line: String) {
    eprintln!("{line}");
    keep(line);
}

pub fn log_said() {
    let lines = SAID.lock().map(|mut said| std::mem::take(&mut *said)).unwrap_or_default();
    for line in lines {
        tracing::warn!("{line}");
    }
}

pub fn is_variable(name: &str) -> bool {
    variable_rest(name).is_some()
}

pub fn variable_rest(name: &str) -> Option<&str> {
    [NEW_VARIABLES, OLD_VARIABLES[0], OLD_VARIABLES[1]]
        .iter()
        .find_map(|p| name.get(..p.len()).filter(|head| head.eq_ignore_ascii_case(p)).map(|_| &name[p.len()..]))
}

fn rest(text: &str) -> Option<&str> {
    FAMILIES.iter().find_map(|family| text.strip_prefix(family))
}

pub fn same_format(read: &str, format: &str) -> bool {
    read == format || rest(format).is_some_and(|mine| rest(read) == Some(mine))
}

pub fn manifest(folder: &Path, stem: &str) -> Option<PathBuf> {
    MANIFESTS.iter().map(|kind| folder.join(format!("{stem}.{kind}"))).find(|path| path.is_file())
}

pub fn manifest_kinds() -> &'static [&'static str] {
    &MANIFESTS
}

pub fn log_filter(directives: &str) -> String {
    let mut text = directives.to_owned();
    for family in CRATE_FAMILIES.iter().filter(|family| **family != CRATES) {
        text = text.replace(family, CRATES);
    }
    text
}

pub fn former_images(name: &str) -> Vec<String> {
    name.strip_prefix(IMAGES[0]).map_or_else(Vec::new, |rest| IMAGES[1..].iter().map(|image| format!("{image}{rest}")).collect())
}

pub fn cached_image(local: &Path, console: &str, hash: &str) -> Option<PathBuf> {
    FOLDERS
        .iter()
        .flat_map(|folder| IMAGES.iter().map(move |image| (folder, image)))
        .map(|(folder, image)| local.join(folder).join("cache").join(console).join("images").join(format!("{image}{hash}.dll")))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_former_names_are_read_beside_the_new_ones() {
        assert!(same_format("kelvaroq-graphics", "coroq-graphics"));
        assert!(same_format("coroq-graphics", "coroq-graphics"));
        assert!(same_format("coroq-graphics", "coroq-graphics"));
        assert!(!same_format("kelvaroq-graphics", "coroq-capabilities"));
        assert!(!same_format("coroq-graphics", "coroq-capabilities"));
        assert!(!same_format("graphics", "coroq-graphics"));
        assert_eq!(variable_rest("KELVAROQ_GAME_DIR"), Some("GAME_DIR"));
        assert_eq!(variable_rest("COROQ_GAME_DIR"), Some("GAME_DIR"));
        assert_eq!(variable_rest("coroq_game_dir"), Some("game_dir"));
        assert_eq!(variable_rest("GAME_DIR"), None);
        assert_eq!(log_filter("info,kelvaroq_gpu::host=debug"), "info,coroq_gpu::host=debug");
        assert_eq!(log_filter("info,coroq_gpu::host=debug,coroq_hle=trace"), "info,coroq_gpu::host=debug,coroq_hle=trace");
        assert!(STORE_MARKERS.contains(&"kelvaroq shared store"));
        assert!(STORE_MARKERS.contains(&"coroq shared store"));
        assert_eq!(
            former_images("coroq-image-0123456789abcdef.dll"),
            ["coroq-image-0123456789abcdef.dll", "kelvaroq-image-0123456789abcdef.dll"]
        );
        assert!(former_images("other.dll").is_empty());
        assert_eq!(manifest_kinds(), ["cqm", "cvm", "kvm"]);
    }
}
