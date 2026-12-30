// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use coroq_shader::emit::key::{self, Covered, Expected, Manifest};

use super::super::keep::translations_of;
use super::super::version::{Form, Version};
use crate::tools::translate::digests::{AS_BEFORE, sidecar};

type Translations = BTreeMap<[u8; 32], [Option<Expected>; 2]>;

pub(super) fn unlike(
    base: &Version,
    then: &Form,
    own: &Version,
    now: &Form,
    measured: &Path,
    base_measured: &Path,
) -> Result<Option<BTreeSet<u64>>> {
    let files = translations_of(measured, &now.profile, now.direct);
    if !files.iter().all(|file| file.is_file()) {
        return Ok(None);
    }
    let now = of_files(&files, &own.sources, &now.signature, true)?;
    let tables = key::manifest().context("this engine has no tables")?;
    let then = match tables.profiles.iter().position(|profile| profile.signature == then.signature) {
        Some(profile) => of_tables(tables, profile as u16),
        None => of_files(&translations_of(base_measured, &then.profile, then.direct), &base.sources, &then.signature, false)?,
    };
    differing(&then, &now).map(Some)
}

fn differing(then: &Translations, now: &Translations) -> Result<BTreeSet<u64>> {
    ensure!(!then.is_empty() && then.keys().eq(now.keys()), "the two versions translated other programs");
    let unlike = then.iter().filter(|(program, translated)| now[*program] != **translated);
    Ok(unlike.map(|(program, _)| key::short(program)).collect())
}

fn of_tables(tables: &Manifest, profile: u16) -> Translations {
    let of = |program| [Covered::Base, Covered::Quad].map(|shape| tables.expected(profile, program, shape));
    tables.ids().iter().map(|program| (*program, of(program))).collect()
}

fn of_files(files: &[PathBuf], sources: &str, signature: &[u8; 16], as_before: bool) -> Result<Translations> {
    let mut all = Translations::new();
    for file in files {
        for (program, translated) in of_file(file, sources, signature, as_before)? {
            ensure!(all.insert(program, translated).is_none(), "{:016x} is in two shares", key::short(&program));
        }
    }
    Ok(all)
}

fn of_file(file: &Path, sources: &str, signature: &[u8; 16], as_before: bool) -> Result<Translations> {
    let text = |suffix: &str| {
        let path = sidecar(file, suffix);
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
    };
    let (facts, meta) = (text(".facts")?, text(".meta")?);
    let said = |of: &str, name: &str| of.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned);
    ensure!(said(&meta, "sources").as_deref() == Some(sources), "{} was measured from other sources", file.display());
    let settings = said(&facts, "settings").with_context(|| format!("{}: no settings", file.display()))?;
    ensure!(key::hash_text(&settings)[..16] == *signature, "{} was measured for another form", file.display());
    ensure!(said(&facts, AS_BEFORE).is_some() == as_before, "{} was not measured as asked", file.display());
    parse(&text("")?).with_context(|| file.display().to_string())
}

fn parse(rows: &str) -> Result<Translations> {
    let mut translations = Translations::new();
    for row in rows.lines() {
        let fields: Vec<&str> = row.split('\t').collect();
        ensure!(fields.len() == 10, "{row} is no row");
        let program = key::unhex::<32>(fields[1]).map_err(anyhow::Error::msg)?;
        let translated = match fields[4] {
            "ok" => Expected::Digest(u64::from_be_bytes(key::unhex(fields[7]).map_err(anyhow::Error::msg)?)),
            "unsupported" => Expected::TranslationError,
            other => bail!("{other} for {}", fields[0]),
        };
        let shape = match fields[3] {
            "base" => 0,
            "quad" => 1,
            other => bail!("{other} is not in the tables"),
        };
        ensure!(translations.entry(program).or_default()[shape].replace(translated).is_none(), "{} is there twice", fields[0]);
    }
    Ok(translations)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u8, shape: &str, status: &str, body: u64) -> String {
        let full = format!("{id:02x}").repeat(32);
        format!("{}\t{full}\tps\t{shape}\t{status}\t-\t-\t{body:016x}\toff\t0\n", &full[..16])
    }

    #[test]
    fn a_program_whose_translation_moved_in_one_shape_is_named() {
        let then = [row(1, "base", "ok", 5), row(1, "quad", "ok", 6), row(2, "base", "ok", 7), row(3, "base", "unsupported", 0)].concat();
        let then = parse(&then).unwrap();
        assert!(differing(&then, &then).unwrap().is_empty());
        let now = [row(1, "base", "ok", 5), row(1, "quad", "ok", 9), row(2, "base", "ok", 7), row(3, "base", "ok", 8)].concat();
        let now = parse(&now).unwrap();
        assert_eq!(differing(&then, &now).unwrap(), [0x0101010101010101, 0x0303030303030303].into());
        let fewer = parse(&row(1, "base", "ok", 5)).unwrap();
        assert!(differing(&then, &fewer).is_err(), "other programs");
        assert!(differing(&Translations::new(), &Translations::new()).is_err());
        assert!(parse(&row(1, "base", "ok", 5).repeat(2)).is_err());
        assert!(parse(&row(1, "base", "panic", 5)).is_err());
        assert!(parse(&row(1, "base-lean", "ok", 5)).is_err());
    }

    #[test]
    fn a_measurement_of_other_sources_another_form_or_made_otherwise_proves_nothing() {
        let folder = std::env::temp_dir().join(format!("coroq-generation-proof-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("nvidia-lists.tsv");
        std::fs::write(&file, row(1, "base", "ok", 5)).unwrap();
        let mark = |as_before: bool| {
            let mark = if as_before { format!("{AS_BEFORE}=true\n") } else { String::new() };
            std::fs::write(sidecar(&file, ".facts"), format!("{mark}corpus=1\nsettings=settings=1 data=2\n")).unwrap();
        };
        std::fs::write(sidecar(&file, ".meta"), "jobs=4\nsources=abc\n").unwrap();
        let signature: [u8; 16] = key::hash_text("settings=1 data=2")[..16].try_into().unwrap();
        mark(true);
        assert_eq!(of_file(&file, "abc", &signature, true).unwrap().len(), 1);
        assert!(of_files(&[file.clone(), file.clone()], "abc", &signature, true).is_err(), "one share twice");
        assert!(of_file(&file, "abd", &signature, true).is_err());
        assert!(of_file(&file, "abc", &[0; 16], true).is_err());
        assert!(of_file(&file, "abc", &signature, false).is_err());
        mark(false);
        assert!(of_file(&file, "abc", &signature, true).is_err());
        assert!(of_file(&file, "abc", &signature, false).is_ok());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
