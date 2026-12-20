// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(dead_code)]

use std::path::{Path, PathBuf};

pub const VARIABLES: &str = "COROQ_";
pub const UNTIL: &str = "1.4";
const OLD_VARIABLES: [&str; 2] = ["COROQ_", "KELVAROQ_"];
const NEW_VARIABLES: &str = "COROQ_";
const FAMILIES: [&str; 3] = ["coroq-", "coroq-", "kelvaroq-"];
const MANIFESTS: [&str; 3] = ["cqm", "cvm", "kvm"];

pub fn renamed() -> bool {
    !OLD_VARIABLES.contains(&VARIABLES)
}

pub fn environment() -> Vec<String> {
    let mut said = Vec::new();
    if !renamed() {
        return said;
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
            match std::env::var_os(&name) {
                None => {
                    unsafe { std::env::set_var(&name, &value) };
                    said.push(format!("env: {key} is read under its old name; use {name}. The old name stops working in {UNTIL}"));
                }
                Some(now) if now == value => {}
                Some(_) => said.push(format!("env: {name} and {key} are both set; {name} is used")),
            }
        }
    }
    said
}

pub fn warn_environment() {
    for line in environment() {
        eprintln!("{line}");
    }
}

pub fn is_variable(name: &str) -> bool {
    [NEW_VARIABLES, OLD_VARIABLES[0], OLD_VARIABLES[1]]
        .iter()
        .any(|p| name.get(..p.len()).is_some_and(|head| head.eq_ignore_ascii_case(p)))
}

fn rest<'a>(text: &'a str) -> Option<&'a str> {
    FAMILIES.iter().find_map(|family| text.strip_prefix(family))
}

pub fn same_format(read: &str, format: &str) -> bool {
    read == format || rest(format).is_some_and(|mine| rest(read) == Some(mine))
}

pub fn manifest(folder: &Path, stem: &str) -> Option<PathBuf> {
    MANIFESTS.iter().map(|kind| folder.join(format!("{stem}.{kind}"))).find(|path| path.is_file())
}
