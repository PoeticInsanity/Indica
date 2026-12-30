// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result, ensure};
use coroq_game::sgd5;
use coroq_hle::modules::graphics::d3d12x::offline::facts;
use coroq_hle::modules::graphics::d3d12x::shader_cache::{self, Form, TranslationProfile};
use coroq_shader::emit::validator::Validator;
use coroq_shader::emit::{key, was};
use coroq_shader::{HwStage, ShaderError};

use crate::tools::shader::{MAX_FILE, Source, sources};
use crate::tools::shader_generation::PROGRAM;

pub(crate) const AS_BEFORE: &str = "as_before";
pub(crate) const SHARES: u8 = 8;

static FIXTURE: OnceLock<(String, u32, u32)> = OnceLock::new();

pub(crate) fn translator_controls() -> impl Iterator<Item = &'static str> {
    coroq_shader::SWITCHES.iter().chain(key::LATER_SWITCHES).copied().chain(key::makers_switches())
}

pub(crate) fn publish(profile: &str, direct: Option<bool>) -> Result<()> {
    if direct.is_none() {
        coroq_shader::emit::set_host_lists(true);
        ensure!(
            !coroq_shader::emit::global_promote_bindings_enabled(),
            "the tables hold the programs that read their views through lists, not the others"
        );
    }
    let selected = TranslationProfile::parse(profile).context("unknown translation profile")?;
    for name in key::EMULATION {
        ensure!(std::env::var_os(name).is_none(), "unexpected {name}");
    }
    let f = selected.fixture();
    match direct {
        Some(direct) => facts::stand_in(PROGRAM, selected, direct, f.device_id).map_err(anyhow::Error::msg)?,
        None => shader_cache::stand_in_for(selected).map_err(anyhow::Error::msg)?,
    }
    FIXTURE
        .set((profile.into(), f.vendor_id, f.device_id))
        .map_err(|_| anyhow::anyhow!("profile already selected"))?;
    Ok(())
}

pub(crate) fn forms_for(stage: Option<HwStage>, covered: bool) -> &'static [Form] {
    match (stage, covered) {
        (Some(HwStage::Ps), false) => &[Form::Base, Form::Quad, Form::BaseLean, Form::QuadLean],
        (Some(HwStage::Ps), true) => &[Form::Base, Form::Quad],
        (Some(_), false) => &[Form::Base, Form::BaseLean],
        _ => &[Form::Base],
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Plan {
    pub validate: bool,
    pub covered: bool,
    pub reversed: bool,
    pub as_before: bool,
    pub share: Option<u8>,
    pub jobs: usize,
}

fn in_share(program: &[u8; 32], share: Option<u8>) -> bool {
    share.is_none_or(|share| program[8] % SHARES == share)
}

pub(crate) fn title_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for path in paths {
        let archive = path.join("shaders.rpf");
        if !archive.is_file() {
            files.push(path.clone());
            continue;
        }
        let mut programs = Vec::new();
        for entry in std::fs::read_dir(path).with_context(|| format!("reading {}", path.display()))? {
            let file = entry?.path();
            if file.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                programs.push(file);
            }
        }
        ensure!(!programs.is_empty(), "no executable beside {}", archive.display());
        programs.sort();
        files.append(&mut programs);
        files.push(archive);
    }
    Ok(files)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Ok,
    NotDxbc,
    Malformed,
    Isa,
    Unsupported,
}

impl From<ShaderError> for Status {
    fn from(error: ShaderError) -> Self {
        match error {
            ShaderError::NotDxbc => Self::NotDxbc,
            ShaderError::Malformed(_) => Self::Malformed,
            ShaderError::Isa { .. } => Self::Isa,
            ShaderError::Unsupported { .. } => Self::Unsupported,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Validation {
    Pass,
    Fail,
    Off,
    Na,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Observation {
    pub full: [u8; 32],
    pub stage: Option<HwStage>,
    pub form: Form,
    pub status: Status,
    pub dxil: Option<[u8; 32]>,
    pub abi: Option<[u8; 32]>,
    pub body: Option<u64>,
    pub validation: Validation,
    pub live_fallback: bool,
}

#[derive(Default)]
pub(crate) struct Metadata {
    pub facts: BTreeMap<String, String>,
    pub details: BTreeMap<String, String>,
}

pub(crate) struct Inventory {
    pub rows: Vec<Observation>,
    pub meta: Metadata,
}

fn hex(full: [u8; 32]) -> String {
    blake3::Hash::from_bytes(full).to_hex().to_string()
}

fn lines(map: &BTreeMap<String, String>) -> String {
    map.iter().map(|(k, v)| format!("{}={}\n", k.escape_default(), v.escape_default())).collect()
}

pub(crate) fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

impl Inventory {
    pub fn tsv(&self) -> String {
        let mut out = String::new();
        for r in &self.rows {
            let full = hex(r.full);
            let stage = r.stage.map(|s| format!("{s:?}").to_lowercase()).unwrap_or("-".into());
            let hash = |h: Option<[u8; 32]>| h.map(hex).unwrap_or("-".into());
            writeln!(
                out,
                "{}\t{full}\t{stage}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                &full[..16],
                r.form.name(),
                format!("{:?}", r.status).to_lowercase(),
                hash(r.dxil),
                hash(r.abi),
                r.body.map(|h| format!("{h:016x}")).unwrap_or("-".into()),
                format!("{:?}", r.validation).to_lowercase(),
                u8::from(r.live_fallback)
            )
            .unwrap();
        }
        out
    }

    pub fn facts(&self) -> String {
        lines(&self.meta.facts)
    }

    pub fn write(&self, out: &Path) -> Result<()> {
        std::fs::write(sidecar(out, ".facts"), self.facts())?;
        std::fs::write(sidecar(out, ".meta"), lines(&self.meta.details))?;
        std::fs::write(out, self.tsv())?;
        Ok(())
    }
}

fn validate_copy(dxil: &[u8], validate: impl FnOnce(&mut [u8]) -> Result<(), String>) -> Result<(), String> {
    validate(&mut dxil.to_vec())
}

fn observe(
    c: &[u8],
    full: [u8; 32],
    Plan { covered, as_before, .. }: Plan,
    validator: &mut Option<Validator>,
    details: &mut BTreeMap<String, String>,
) -> Vec<Observation> {
    let stage = key::translation_stage(c);
    forms_for(stage, covered)
        .iter()
        .map(|&form| {
            let _ = shader_cache::live_quads_fell_back();
            let translate = || shader_cache::translate_form(c, form);
            let shader = if as_before { was::as_it_was(translate) } else { translate() };
            let live_fallback = shader_cache::live_quads_fell_back();
            let mut row = Observation {
                full,
                stage,
                form,
                status: Status::Ok,
                dxil: None,
                abi: None,
                body: None,
                validation: Validation::Na,
                live_fallback,
            };
            match shader {
                Ok(shader) => {
                    if let Some(folder) = std::env::var_os("COROQ_EMIT_DUMP") {
                        let name = format!("{}-{}.dxil", &hex(full)[..16], form.name());
                        let _ = std::fs::write(Path::new(&folder).join(name), &shader.dxil);
                    }
                    row.dxil = Some(*blake3::hash(&shader.dxil).as_bytes());
                    row.abi = Some(shader_cache::abi_digest(&shader));
                    row.body = Some(shader_cache::body_digest(&shader));
                    row.validation = match validator {
                        None => Validation::Off,
                        Some(v) => match validate_copy(&shader.dxil, |bytes| v.validate(bytes)) {
                            Ok(()) => Validation::Pass,
                            Err(error) => {
                                details.insert(format!("{}.{}", hex(full), form.name()), error);
                                Validation::Fail
                            }
                        },
                    };
                }
                Err(e) => {
                    details.insert(format!("{}.{}", hex(full), form.name()), e.to_string());
                    row.status = e.into();
                }
            }
            row
        })
        .collect()
}

fn file_hash(path: &Path) -> Result<String> {
    let mut h = blake3::Hasher::new();
    h.update_reader(std::fs::File::open(path)?)?;
    Ok(h.finalize().to_hex().to_string())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn pool(threads: usize, work: impl Fn() -> Result<()> + Sync) -> Result<()> {
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.max(1)).map(|_| scope.spawn(&work)).collect();
        let mut result = Ok(());
        for worker in workers {
            let done = worker.join().unwrap_or_else(|_| Err(anyhow::anyhow!("a measuring thread panicked")));
            if result.is_ok() {
                result = done;
            }
        }
        result
    })
}

fn nth<T>(list: &[T], n: usize, reversed: bool) -> Option<&T> {
    if reversed { list.iter().rev().nth(n) } else { list.get(n) }
}

pub(crate) fn collect(paths: &[PathBuf], plan: Plan) -> Result<Inventory> {
    let Plan { validate, reversed, as_before, share, jobs, .. } = plan;
    ensure!(jobs > 0, "jobs must be positive");
    let (profile, vendor, device) = FIXTURE.get().context("missing profile")?;
    let dll = validate
        .then(|| Validator::default_path().context("set COROQ_DXIL to the validator DLL"))
        .transpose()?;
    let validator_hash = dll.as_deref().map(file_hash).transpose()?.unwrap_or_default();
    let mut rows = Vec::new();
    let mut meta = Metadata::default();
    let counts = Mutex::new(BTreeMap::<[u8; 32], u64>::new());
    let mut files = 0;
    for root in paths {
        for entry in walkdir::WalkDir::new(root).sort_by_file_name() {
            let entry = entry?;
            if entry.file_type().is_dir() {
                continue;
            }
            let path = entry.path();
            ensure!(
                entry.file_type().is_file() && entry.metadata()?.len() <= MAX_FILE,
                "unsupported or oversized input {}",
                path.display()
            );
            let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
            files += 1;
            let inputs = sources(&data);
            let packed = inputs.iter().filter(|s| matches!(s, Source::Packed(_))).count();
            ensure!(packed > 0 || !data.starts_with(sgd5::SGD5_SIGNATURE), "damaged archive {}", path.display());
            if inputs.is_empty() {
                ensure!(path != root && !data.starts_with(b"DXBC"), "no valid records in {}", path.display());
                continue;
            }
            let next = AtomicUsize::new(0);
            let results = Mutex::new(Vec::new());
            pool(jobs.min(inputs.len()), || {
                let mut validator = validate.then(|| Validator::load(dll.as_deref())).transpose().map_err(anyhow::Error::msg)?;
                let mut batch = Vec::new();
                let mut details = BTreeMap::new();
                while let Some(input) = nth(&inputs, next.fetch_add(1, Ordering::Relaxed), reversed) {
                    let c = input
                        .bytes()
                        .with_context(|| format!("corrupt record {}{}", path.display(), input.label()))?;
                    let full = *blake3::hash(&c).as_bytes();
                    {
                        let mut seen = lock(&counts);
                        let n = seen.entry(full).or_default();
                        *n += 1;
                        if *n > 1 || !in_share(&full, share) {
                            continue;
                        }
                    }
                    let observed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        observe(&c, full, plan, &mut validator, &mut details)
                    }))
                    .map_err(|_| anyhow::anyhow!("translator panic for {}", hex(full)))?;
                    batch.extend(observed);
                }
                lock(&results).push((batch, details));
                Ok(())
            })?;
            for (batch, details) in results.into_inner().unwrap_or_else(|e| e.into_inner()) {
                rows.extend(batch);
                meta.details.extend(details);
            }
        }
    }
    ensure!(!rows.is_empty(), "empty inventory");
    rows.sort_unstable_by_key(|r| (r.full, r.form));
    let counts = counts.into_inner().unwrap_or_else(|e| e.into_inner());
    let mut corpus = blake3::Hasher::new();
    let mut previous = None;
    for (full, n) in &counts {
        ensure!(previous != Some(&full[..8]), "ambiguous program ID {}", hex(*full));
        previous = Some(&full[..8]);
        corpus.update(full);
        corpus.update(&n.to_le_bytes());
    }
    let occurrences = counts.values().sum::<u64>();
    let mut environment = blake3::Hasher::new();
    let host = shader_cache::host_switches();
    for name in translator_controls().chain(host.iter().copied()) {
        if let Some(value) = std::env::var_os(name) {
            environment.update(name.as_bytes());
            environment.update(&[0]);
            environment.update(value.as_encoded_bytes());
            environment.update(&[0]);
        }
    }
    if let Some(path) = &dll {
        ensure!(file_hash(path)? == validator_hash, "validator changed during measurement");
    }
    let settings = key::effective_settings();
    let facts = &mut meta.facts;
    macro_rules! record {($($name:literal => $value:expr),*$(,)?)=>{$(facts.insert($name.into(),($value).to_string());)*}}
    record!(
        "profile" => profile,
        "vendor" => format!("{vendor:#06x}"),
        "device" => format!("{device:#06x}"),
        "settings" => settings.text(),
        "environment" => environment.finalize().to_hex(),
        "toolchain" => include_str!("../../../../../rust-toolchain.toml").replace("\r\n", "\n"),
        "diagnostics" => cfg!(feature = "diagnostics"),
        "debug" => cfg!(debug_assertions),
        "validator" => validator_hash,
        "files" => files,
        "occurrences" => occurrences,
        "duplicates" => occurrences - counts.len() as u64,
        "programs" => counts.len(),
        "errors" => rows.iter().filter(|r| r.status != Status::Ok).count(),
        "skips" => 0,
        "fallbacks" => rows.iter().filter(|r| r.live_fallback).count(),
        "corpus" => corpus.finalize().to_hex(),
    );
    if as_before {
        facts.insert(AS_BEFORE.into(), as_before.to_string());
    }
    meta.details.insert("sources".into(), shader_cache::sources_digest().into());
    meta.details.insert("settings_hash".into(), key::hex(&key::settings_hash(&settings)));
    meta.details.insert("jobs".into(), jobs.to_string());
    meta.details.insert("binary".into(), file_hash(&std::env::current_exe()?)?);
    meta.details.insert("validator_path".into(), dll.unwrap_or_default().display().to_string());
    Ok(Inventory { rows, meta })
}

pub(crate) fn run(paths: Vec<PathBuf>, out: &Path, profile: &str, direct: Option<bool>, plan: Plan) -> Result<()> {
    ensure!(plan.jobs > 0, "jobs must be positive");
    let paths = title_files(&crate::default_paths(paths)?)?;
    publish(profile, direct)?;
    let inventory = collect(&paths, plan)?;
    inventory.write(out)?;
    ensure!(!inventory.rows.iter().any(|r| r.validation == Validation::Fail), "DXIL validation failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: Plan = Plan { validate: false, covered: true, reversed: false, as_before: false, share: None, jobs: 0 };

    #[test]
    fn each_program_is_in_one_share_and_in_the_whole() {
        for byte in 0..=u8::MAX {
            let program = std::array::from_fn(|at| if at == 8 { byte } else { 3 });
            assert_eq!((0..SHARES).filter(|&share| in_share(&program, Some(share))).count(), 1);
            assert!(in_share(&program, None));
        }
    }

    #[test]
    fn pixel_programs_have_four_forms_of_which_the_tables_hold_two() {
        assert_eq!(forms_for(Some(HwStage::Ps), false), [Form::Base, Form::Quad, Form::BaseLean, Form::QuadLean]);
        assert_eq!(forms_for(Some(HwStage::Ps), true), [Form::Base, Form::Quad]);
    }

    #[test]
    fn other_programs_have_two_forms_of_which_the_tables_hold_one() {
        for stage in [HwStage::Vs, HwStage::Cs, HwStage::Ms] {
            assert_eq!(forms_for(Some(stage), false), [Form::Base, Form::BaseLean]);
            assert_eq!(forms_for(Some(stage), true), [Form::Base]);
        }
        assert_eq!(forms_for(None, false), [Form::Base]);
        assert_eq!(forms_for(None, true), [Form::Base]);
    }

    #[test]
    fn a_game_folder_stands_for_its_executables_and_its_shader_archive() {
        let dir = std::env::temp_dir().join(format!("coroq-title-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        for name in ["levels.rpf", "title.exe", "appxmanifest.xml", "data/other.exe"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        assert_eq!(title_files(&[dir.clone()]).unwrap(), [dir.clone()]);
        std::fs::write(dir.join("shaders.rpf"), b"x").unwrap();
        assert_eq!(title_files(&[dir.clone()]).unwrap(), [dir.join("title.exe"), dir.join("shaders.rpf")]);
        std::fs::remove_file(dir.join("title.exe")).unwrap();
        assert!(title_files(&[dir.clone()]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_second_measurement_takes_every_program_from_the_end() {
        let list = [1, 2, 3];
        let order = |reversed| (0..5).map_while(|n| nth(&list, n, reversed).copied()).collect::<Vec<_>>();
        assert_eq!(order(false), [1, 2, 3]);
        assert_eq!(order(true), [3, 2, 1]);
    }

    #[test]
    fn the_validator_cannot_change_the_digests() {
        let dxil = vec![7u8; 16];
        validate_copy(&dxil, |bytes| {
            bytes.fill(0);
            Ok(())
        })
        .unwrap();
        assert_eq!(dxil, vec![7u8; 16]);
    }

    #[test]
    fn bad_arguments_come_before_the_stand_in() {
        assert!(run(vec![PathBuf::from("unused")], Path::new("unused"), "amd", None, PLAN).is_err());
        assert!(publish("unknown", None).is_err());
        assert!(FIXTURE.get().is_none());
    }
}
