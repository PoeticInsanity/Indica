// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use coroq_hle::modules::graphics::d3d12x::offline::facts::kept;
use coroq_hle::modules::graphics::d3d12x::shader_cache::{self, TranslationProfile};
use coroq_shader::emit::key::{self, Covered, Expected, Manifest, hex};

use crate::tools::translate::digests::{self, sidecar, translator_controls};

fn check_environment(release: bool, diagnostics: bool, present: impl Fn(&str) -> bool) -> Result<()> {
    ensure!(release && !diagnostics, "requires a release host build without diagnostics");
    let host = shader_cache::host_switches();
    for name in translator_controls().chain(key::EMULATION.iter().copied()).chain(host.iter().copied()) {
        ensure!(!present(name), "unexpected translator control {name}");
    }
    Ok(())
}

pub(crate) fn release_environment() -> Result<()> {
    check_environment(key::release_build(), cfg!(feature = "diagnostics"), |n| std::env::var_os(n).is_some())
}

fn without_validation(rows: &str) -> Vec<String> {
    rows.lines()
        .map(|line| line.split('\t').enumerate().filter(|(i, _)| *i != 8).map(|(_, field)| field).collect::<Vec<_>>().join("\t"))
        .collect()
}

fn checked_equal(rows: &str, facts: &str, other: &str, other_facts: &str) -> Result<()> {
    let translated = |facts: &str| -> Vec<String> {
        facts.lines().filter(|line| !line.starts_with("validator=")).map(str::to_owned).collect()
    };
    let (left, right) = (without_validation(rows), without_validation(other));
    let differ = left.iter().zip(&right).filter(|(a, b)| a != b).map(|(a, _)| a.as_str()).take(4).collect::<Vec<_>>();
    ensure!(!left.is_empty() && left == right, "the two measurements differ: {}", differ.join("; "));
    ensure!(!facts.is_empty() && translated(facts) == translated(other_facts), "the two measurements' facts differ");
    Ok(())
}

fn measured_twice(paths: &[PathBuf], profile: &str, jobs: usize, first: &Path) -> Result<()> {
    digests::publish(profile, None)?;
    let plan = digests::Plan { validate: true, covered: true, reversed: false, as_before: false, share: None, jobs };
    digests::collect(paths, plan)?.write(first)?;
    let status = Command::new(std::env::current_exe()?)
        .args(["translate", "--profile", profile, "--covered", "--reversed", "--digests"])
        .arg(sidecar(first, ".child"))
        .arg("--jobs")
        .arg((jobs - 1).max(1).to_string())
        .arg("--")
        .args(paths)
        .status()?;
    ensure!(status.success(), "independent measurement failed for {profile}");
    Ok(())
}

pub(crate) fn check_profile(paths: &[PathBuf], profile: &str, jobs: usize, scratch: &Path) -> Result<()> {
    release_environment()?;
    coroq_shader::emit::set_host_lists(true);
    ensure!(!key::effective_settings().custom(), "unexpected translation override");
    ensure!(jobs > 0 && !paths.is_empty(), "missing paths or zero jobs");
    fs::create_dir_all(scratch)?;
    measured_twice(paths, profile, jobs, &scratch.join(format!("{profile}.tsv")))?;
    let measured = checked(scratch, profile)?;
    if measured.oversized > 0 {
        eprintln!("{profile}: {} mesh programs go past the validator's limit of output per group", measured.oversized);
    }
    Ok(())
}

struct Measured {
    programs: Population,
    rows: String,
    oversized: usize,
    settings: String,
    corpus: String,
}

fn checked(scratch: &Path, profile: &str) -> Result<Measured> {
    let first = scratch.join(format!("{profile}.tsv"));
    let second = sidecar(&first, ".child");
    let read = |measurement: &Path, suffix: &str| {
        let path = sidecar(measurement, suffix);
        fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
    };
    let stamp = format!("sources={}", shader_cache::sources_digest());
    for measurement in [&first, &second] {
        ensure!(read(measurement, ".meta")?.lines().any(|line| line == stamp), "{profile} was measured from other sources");
    }
    let (tsv, facts) = (read(&first, "")?, read(&first, ".facts")?);
    checked_equal(&tsv, &facts, &read(&second, "")?, &read(&second, ".facts")?)?;
    let (programs, rows, oversized) = pack_rows(&tsv, &read(&first, ".meta")?)?;
    require_stage_coverage(&tsv)?;
    let fact = |name: &str| facts.lines().find_map(|line| line.strip_prefix(name)).map(str::to_owned);
    let settings = fact("settings=").context("missing settings")?;
    let corpus = fact("corpus=").context("missing corpus hash")?;
    Ok(Measured { programs, rows, oversized, settings, corpus })
}

fn require_stage_coverage(tsv: &str) -> Result<()> {
    for stage in ["vs", "ps", "cs", "ms"] {
        let validated = |line: &str| {
            let fields: Vec<_> = line.split('\t').collect();
            fields[2] == stage && fields[3] == "base" && fields[8] == "pass"
        };
        ensure!(tsv.lines().any(validated), "missing validated {stage} coverage");
    }
    Ok(())
}

fn past_the_output_limit(details: &str, full: &str, form: &str) -> bool {
    let name = format!("{full}.{form}=");
    details.lines().find_map(|line| line.strip_prefix(&name)).is_some_and(|refusal| {
        refusal.matches("error:").count() == 1
            && refusal.contains("vertex plus primitive output size is greater than 32768.")
    })
}

type Population = Vec<([u8; 32], String)>;

fn pack_rows(tsv: &str, details: &str) -> Result<(Population, String, usize)> {
    ensure!(tsv.ends_with('\n') && tsv.is_ascii() && !tsv.contains('\r'), "noncanonical inventory");
    let mut lines = tsv.lines();
    let mut programs = Vec::<([u8; 32], String)>::new();
    let mut text = String::new();
    let mut successes = 0;
    let mut oversized = 0;
    while let Some(first) = lines.next() {
        let mut first_fields = first.split('\t');
        let id = first_fields.next().unwrap();
        let full = first_fields.next().context("missing full ID")?;
        let hash = key::unhex::<32>(full).map_err(anyhow::Error::msg)?;
        ensure!(
            id == &full[..16] && programs.last().is_none_or(|(last, _)| key::short(last) < key::short(&hash)),
            "duplicate or mismatched ID {id}"
        );
        let stage = first_fields.next().context("missing stage")?;
        let forms: &[&str] = match stage {
            "ps" => &["base", "quad"],
            "vs" | "cs" | "ms" | "-" => &["base"],
            _ => anyhow::bail!("unknown stage {stage}"),
        };
        programs.push((hash, stage.into()));
        text.push_str(id);
        for (i, form) in forms.iter().enumerate() {
            let line = if i == 0 { first } else { lines.next().context("missing translation form")? };
            let fields: Vec<_> = line.split('\t').collect();
            ensure!(
                fields.len() == 10 && fields[..4] == [id, full, stage, *form] && matches!(fields[9], "0" | "1"),
                "invalid form for {id}"
            );
            let value = match fields[4] {
                "ok" => {
                    let past = stage == "ms" && fields[8] == "fail" && past_the_output_limit(details, full, form);
                    ensure!(stage != "-" && (past || fields[8] == "pass"), "unvalidated translation {id}");
                    oversized += usize::from(past);
                    for hash in &fields[5..7] {
                        key::unhex::<32>(hash).map_err(anyhow::Error::msg)?;
                    }
                    let d = key::unhex::<8>(fields[7]).map_err(anyhow::Error::msg)?;
                    ensure!(u64::from_be_bytes(d) > 1, "reserved digest {id}");
                    successes += 1;
                    fields[7]
                }
                "unsupported" => {
                    ensure!(fields[5..9] == ["-", "-", "-", "na"], "invalid error {id}");
                    "E"
                }
                status => anyhow::bail!("unreviewed {status} for {id}"),
            };
            write!(text, " {value}")?;
        }
        writeln!(text, " # {full}")?;
    }
    ensure!(successes > 0, "no successful translations");
    Ok((programs, text, oversized))
}

fn unique_directory(parent: &Path) -> Result<PathBuf> {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let dir = parent.join(format!("coroq-manifest-{}-{nonce}", std::process::id()));
    fs::create_dir(&dir)?;
    Ok(dir)
}

fn publish_set(out: &Path, header: &str, files: &[String]) -> Result<()> {
    let (manifest, _, _) = key::assemble(header, files).map_err(anyhow::Error::msg)?;
    fs::create_dir_all(out)?;
    let staging = unique_directory(out)?;
    let mut names = Vec::new();
    for (name, data) in key::PROFILES.iter().zip(files) {
        let file = format!("{name}.digests");
        fs::write(staging.join(&file), data)?;
        names.push(file);
    }
    fs::write(staging.join("manifest.txt"), &manifest)?;
    key::read_directory(&staging).map_err(anyhow::Error::msg)?;
    names.push("manifest.txt".into());
    for name in names {
        fs::rename(staging.join(&name), out.join(name))?;
    }
    fs::remove_dir(staging)?;
    let (written, _, _) = key::read_directory(out).map_err(anyhow::Error::msg)?;
    ensure!(written == manifest, "another writer changed the translation table");
    Ok(())
}

pub(crate) fn run(
    paths: Vec<PathBuf>,
    out: &Path,
    scratch: Option<PathBuf>,
    check: bool,
    jobs: Option<usize>,
) -> Result<()> {
    ensure!(check, "shader-manifest requires --check");
    release_environment()?;
    let jobs = jobs.unwrap_or_else(crate::tools::translate::every_core);
    ensure!(jobs > 0, "jobs must be positive");
    let paths = digests::title_files(&crate::default_paths(paths)?)?;
    let scratch = scratch.map_or_else(|| unique_directory(&std::env::temp_dir()), Ok)?;
    eprintln!("checked inventories: {}", scratch.display());
    let mut header = format!("format {}\nsources {}\n", key::MANIFEST_FORMAT, shader_cache::sources_digest());
    let mut population = None;
    let mut files = Vec::new();
    let exe = std::env::current_exe()?;
    for profile in TranslationProfile::ALL {
        let name = profile.name();
        let measured = if let Ok(before) = checked(&scratch, name) {
            eprintln!("{name}: measured and checked before");
            before
        } else {
            let started = Instant::now();
            let status = Command::new(&exe)
                .args(["shader-manifest", "--check", "--worker", name, "--jobs"])
                .arg(jobs.to_string())
                .arg("--out")
                .arg(&scratch)
                .arg("--")
                .args(&paths)
                .status()
                .with_context(|| format!("spawning worker for {name}"))?;
            ensure!(status.success(), "profile check failed for {name}");
            eprintln!("{name}: measured twice in {:.0} s", started.elapsed().as_secs_f64());
            checked(&scratch, name)?
        };
        let sig = hex(&key::hash_text(&measured.settings)[..16]);
        writeln!(header, "profile {name} {sig} {}", measured.settings)?;
        let current = (measured.programs, measured.corpus);
        if let Some(previous) = &population {
            ensure!(previous == &current, "unequal profile populations");
        } else {
            population = Some(current);
        }
        files.push(measured.rows);
    }
    let (programs, _) = population.context("missing profiles")?;
    writeln!(header, "programs {}", programs.len())?;
    publish_set(out, &header, &files)
}

fn compare(old: &Manifest, new: &Manifest) -> bool {
    if old.sources != new.sources {
        println!("sources {} -> {}", old.sources, new.sources);
    }
    let all: BTreeSet<_> = old.ids().iter().chain(new.ids()).collect();
    for (p, (a, b)) in old.profiles.iter().zip(&new.profiles).enumerate() {
        if a != b {
            println!("{} signature {} -> {}", a.name, hex(&a.signature), hex(&b.signature));
        }
        for id in &all {
            for form in [Covered::Base, Covered::Quad] {
                let left = old.expected(p as u16, id, form);
                let right = new.expected(p as u16, id, form);
                if left != right {
                    let change = match (left, right) {
                        (None, _) => "added",
                        (_, None) => "removed",
                        (Some(Expected::TranslationError), _) | (_, Some(Expected::TranslationError)) => "status",
                        _ => "changed",
                    };
                    println!("{} {} {form:?} {change} {left:?} -> {right:?}", a.name, hex(*id));
                }
            }
        }
    }
    old == new
}

pub(crate) fn key(diff: Option<PathBuf>, require_equal: bool) -> Result<()> {
    let table = key::manifest().context("missing or invalid embedded translation manifest")?;
    let kept = kept::package().is_some_and(|package| package.tables == table.sources);
    ensure!(kept || table.sources == shader_cache::sources_digest(), "stale embedded translation manifest");
    if let Some(dir) = diff {
        let (text, packed, ids) = key::read_directory(&dir).map_err(anyhow::Error::msg)?;
        let previous = Manifest::parse(&text, &packed, &ids).map_err(anyhow::Error::msg)?;
        let equal = compare(&previous, table);
        ensure!(!require_equal || equal, "manifest comparison failed");
        if !equal {
            return Ok(());
        }
    }
    println!(
        "key manifest {} profiles {} programs {}{}",
        &table.sources[..16],
        key::PROFILES.join(","),
        table.programs,
        if kept { ", of the version whose programs are kept" } else { "" }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> String {
        let id = "12".repeat(32);
        ["base", "quad"]
            .iter()
            .enumerate()
            .map(|(i, form)| format!("{}\t{id}\tps\t{form}\tok\t{id}\t{id}\t{:016x}\tpass\t0\n", &id[..16], i + 2))
            .collect()
    }

    #[test]
    fn digests_text_round_trips_and_packs() {
        let (ids, text, _) = pack_rows(&rows(), "").unwrap();
        assert_eq!(ids.len(), 1);
        let parsed = key::parse_rows(&text).unwrap();
        assert_eq!(parsed[0].base, Expected::Digest(2));
        assert_eq!(parsed[0].quad, Some(Expected::Digest(3)));
        let mut header = format!("format 1\nsources {}\n", "ab".repeat(32));
        for (index, name) in key::PROFILES.iter().enumerate() {
            let mut settings = key::effective_settings();
            settings.max_wave = index as u32;
            writeln!(header, "profile {name} {} {}", hex(&key::signature_of(&settings)), settings.text()).unwrap();
        }
        header.push_str("programs 1\n");
        let dir = unique_directory(&std::env::temp_dir()).unwrap();
        assert!(key::read_directory(&dir).is_err());
        let files = vec![text; key::PROFILES.len()];
        publish_set(&dir, &header, &files).unwrap();
        publish_set(&dir, &header, &files).unwrap();
        let (text, packed, ids) = key::read_directory(&dir).unwrap();
        let table = Manifest::parse(&text, &packed, &ids).unwrap();
        assert!(compare(&table, &table));
        assert_eq!(table.expected(0, &[0x12; 32], Covered::Quad), Some(Expected::Digest(3)));
        fs::remove_file(dir.join("amd-rdna3.digests")).unwrap();
        assert!(key::read_directory(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn duplicate_program_id_bails() {
        assert!(pack_rows(&rows().repeat(2), "").is_err());
        assert!(pack_rows("", "").is_err());
        assert!(pack_rows(&rows().replace("quad", "base"), "").is_err());
        assert!(pack_rows(&rows().replace("quad", "quad-lean"), "").is_err());
        for bad in ["fail", "off", "na"] {
            assert!(pack_rows(&rows().replace("pass", bad), "").is_err());
        }
        for status in ["skipped", "isa", "malformed", "panic", "unsupported"] {
            assert!(pack_rows(&rows().replace("\tok\t", &format!("\t{status}\t")), "").is_err());
        }
    }

    #[test]
    fn only_the_limit_of_output_per_group_may_be_passed_and_only_by_a_mesh_program() {
        let id = "34".repeat(32);
        let row = |stage: &str| format!("{}\t{id}\t{stage}\tbase\tok\t{id}\t{id}\t{:016x}\tfail\t0\n", &id[..16], 5);
        let limit = "error: For shader main, vertex plus primitive output size is greater than 32768.";
        let detail = |message: &str| format!("{id}.base=Function: main: {message}\\nValidation failed.\n");
        assert_eq!(pack_rows(&row("ms"), &detail(limit)).unwrap().2, 1);
        assert!(pack_rows(&row("cs"), &detail(limit)).is_err());
        assert!(pack_rows(&row("ms"), "").is_err());
        assert!(pack_rows(&row("ms"), &detail("error: Instructions must not reference reserved opcodes.")).is_err());
        assert!(pack_rows(&row("ms"), &detail(&format!("{limit}\\nerror: Entry function is missing."))).is_err());
    }

    #[test]
    fn refuses_translator_environment() {
        let host = shader_cache::host_switches();
        for name in translator_controls().chain(key::EMULATION.iter().copied()).chain(host.iter().copied()) {
            assert!(check_environment(true, false, |n| n == name).is_err(), "{name}");
        }
        assert!(check_environment(true, false, |n| n == "COROQ_PRECOMPILE_THREADS").is_ok());
    }

    #[test]
    fn refuses_diagnostics_build() {
        assert!(check_environment(true, true, |_| false).is_err());
        assert!(check_environment(false, false, |_| false).is_err());
    }

    #[test]
    fn check_child_mismatch_bails() {
        assert!(checked_equal("a", "f", "b", "f").is_err());
        assert!(checked_equal("a", "f", "a", "g").is_err());
        assert!(checked_equal("a\na", "f", "a", "f").is_err());
        assert!(checked_equal("", "f", "", "f").is_err());
        let again = rows().replace("\tpass\t", "\toff\t");
        let facts = |validator: &str| format!("corpus=1\nvalidator={validator}\nvendor=2\n");
        assert!(checked_equal(&rows(), &facts("12"), &again, &facts("")).is_ok());
        assert!(checked_equal(&rows(), &facts("12"), &again.replace("\tok\t", "\tisa\t"), &facts("")).is_err());
    }

    #[test]
    fn a_run_cut_short_goes_on_from_the_profiles_measured_twice_with_the_same_sources() {
        let scratch = unique_directory(&std::env::temp_dir()).unwrap();
        let rows: String = ["ps", "vs", "cs", "ms"]
            .iter()
            .enumerate()
            .flat_map(|(n, stage)| {
                let id = format!("{:02x}", n + 1).repeat(32);
                let forms: &[&str] = if *stage == "ps" { &["base", "quad"] } else { &["base"] };
                let row = |form: &&str| format!("{}\t{id}\t{stage}\t{form}\tok\t{id}\t{id}\t{:016x}\tpass\t0\n", &id[..16], n + 2);
                forms.iter().map(row).collect::<Vec<_>>()
            })
            .collect();
        let write = |suffix: &str, rows: &str, sources: &str| {
            let path = scratch.join(format!("intel.tsv{suffix}"));
            fs::write(&path, rows).unwrap();
            fs::write(sidecar(&path, ".facts"), "corpus=1\nsettings=settings=1 data=2\n").unwrap();
            fs::write(sidecar(&path, ".meta"), format!("sources={sources}\n")).unwrap();
        };
        let (own, again) = (shader_cache::sources_digest(), rows.replace("\tpass\t", "\toff\t"));
        assert!(checked(&scratch, "intel").is_err());
        write("", &rows, own);
        assert!(checked(&scratch, "intel").is_err());
        write(".child", &again, own);
        let measured = checked(&scratch, "intel").unwrap();
        assert_eq!((measured.programs.len(), measured.settings.as_str()), (4, "settings=1 data=2"));
        assert!(checked(&scratch, "nvidia").is_err());
        write(".child", &again, &"0".repeat(64));
        assert!(checked(&scratch, "intel").is_err());
        write(".child", &again.replace("0002\t", "0003\t"), own);
        assert!(checked(&scratch, "intel").is_err());
        write(".child", &again, own);
        write("", &rows.replace("\tms\t", "\tcs\t"), own);
        assert!(checked(&scratch, "intel").is_err());
        fs::remove_dir_all(scratch).unwrap();
    }

    fn write_sources(root: &Path, version: &str, dependency: &str, code: &str) {
        let shader = root.join("crates/shader");
        for dir in ["src", "build"] {
            fs::create_dir_all(shader.join(dir)).unwrap();
        }
        for (file, text) in [
            ("Cargo.toml", "[package]\nversion.workspace = true\n".to_owned()),
            ("build.rs", String::new()),
            ("translation_format.rs", String::new()),
            ("src/lib.rs", code.to_owned()),
            (
                "../../Cargo.toml",
                format!("[workspace.package]\nversion = \"{version}\"\n\n[workspace.dependencies]\nblake3 = \"{dependency}\"\n"),
            ),
            (
                "../../Cargo.lock",
                format!(
                    "version = 4\n\n[[package]]\nname = \"blake3\"\nversion = \"{dependency}\"\nsource = \"registry\"\n\n\
                     [[package]]\nname = \"shader\"\nversion = \"{version}\"\ndependencies = [\n \"blake3\",\n]\n"
                ),
            ),
            ("../../rust-toolchain.toml", String::new()),
        ] {
            fs::write(shader.join(file), text).unwrap();
        }
    }

    #[test]
    fn the_sources_stand_for_the_code_and_its_dependencies_not_for_the_release_number() {
        let root = unique_directory(&std::env::temp_dir()).unwrap();
        let digest = |version: &str, dependency: &str, code: &str| {
            write_sources(&root, version, dependency, code);
            key::sources_digest(&root.join("crates/shader")).unwrap()
        };
        let first = digest("1.2.9", "1.8.7", "a");
        assert_eq!(first, digest("1.3.0", "1.8.7", "a"));
        assert_eq!(first, digest("1.3.0", "1.8.7", "a"));
        assert_ne!(first, digest("1.2.9", "1.8.8", "a"));
        assert_ne!(first, digest("1.2.9", "1.8.7", "b"));
        fs::remove_dir_all(root).unwrap();
    }
}
