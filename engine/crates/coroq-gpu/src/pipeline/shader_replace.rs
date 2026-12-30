// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use coroq_shader::emit::sites::{RTAS_VIEWS, SLOT_RT_COUNTS, SLOT_RTAS, USER_RTAS, is_rtas_slot};
use coroq_shader::emit::{
    HostShader, PROMOTED_TABLE_SRV_SPACE, ROOT_CBV_SPACE, SAMPLER_SPACE, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES,
    StaticSampler, USER_DATA_SPACE, USER_GROUP_BASE, UserData,
};
use coroq_shader::{Container, DxilProgram, FourCC, HwStage, NativeProgram, ResourceType, RootType, ShaderKind};

use crate::presentation::upscale::raw_shadows::Group;

mod before;
#[cfg(test)]
mod counted;
#[cfg(test)]
mod final_picture;
mod identity;
mod sidecars;
mod signatures;
mod wave16;
pub(super) mod wave64;

pub use identity::{identify, identify_program};

const STAGES: [(&str, ShaderKind); 4] = [
    ("vertex", ShaderKind::Vertex),
    ("pixel", ShaderKind::Pixel),
    ("compute", ShaderKind::Compute),
    ("mesh", ShaderKind::Mesh),
];

pub fn stage_name(stage: HwStage) -> Option<&'static str> {
    match stage {
        HwStage::Vs => Some("vertex"),
        HwStage::Ps => Some("pixel"),
        HwStage::Cs => Some("compute"),
        HwStage::Ms => Some("mesh"),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
struct Binding {
    kind: u32,
    space: u32,
    lower: u32,
    upper: u32,
    resource_kind: Option<u32>,
}

const RESOURCE_KIND_RTAS: u32 = 16;

impl Binding {
    fn structure(&self) -> bool {
        self.resource_kind == Some(RESOURCE_KIND_RTAS)
    }

    fn matches_shape(&self, shape: u8) -> bool {
        let dimension = shape & 0x7f;
        (self.kind == 4) == (dimension == 11) && self.resource_kind.is_none_or(|k| k == u32::from(dimension))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct View {
    k: u8,
    slot: u8,
    dword: u32,
    positions: bool,
}

impl std::fmt::Display for Binding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (class, what) = match self.kind {
            4 if self.structure() => ('t', "ray-tracing structure"),
            1 => ('s', "sampler"),
            2 => ('b', "constant buffer"),
            3 => ('t', "typed SRV"),
            4 => ('t', "raw SRV"),
            5 => ('t', "structured SRV"),
            6 => ('u', "typed UAV"),
            7 => ('u', "raw UAV"),
            8 => ('u', "structured UAV"),
            9 => ('u', "structured UAV with a counter"),
            _ => ('?', "resource of unknown type"),
        };
        write!(f, "{what} {class}{}", self.lower)?;
        if self.upper != self.lower {
            write!(f, "..{}", self.upper)?;
        }
        write!(f, " space{}", self.space)
    }
}

struct File {
    path: PathBuf,
    bytes: Vec<u8>,
    digest_set: bool,
    bindings: Vec<Binding>,
    views: Vec<View>,
    heap: bool,
    interface: Option<Interface>,
    host_wave16: bool,
    cbvs: Vec<(u8, u8, u32)>,
    srvs: Vec<(u8, u8, u32, u32)>,
    srv_shift_dword: Option<u32>,
    tsrvs: Vec<(u8, u8, u32, u8)>,
    tsrv_shift_dword: Option<u32>,
    tuavs: Vec<(u8, u8, u32, u8)>,
}

static FOLDER: OnceLock<Result<HashMap<(String, &'static str), File>, String>> = OnceLock::new();

static FAST: OnceLock<HashMap<(String, &'static str), File>> = OnceLock::new();

static SWAP_COUNT: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);
static NO_TRANSLATION_COUNT: AtomicU64 = AtomicU64::new(0);
static WITHOUT: AtomicU64 = AtomicU64::new(0);

static HEAP: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[derive(Debug, Clone, Default)]
struct Interface {
    group_base: Option<u32>,
    strides: bool,
    samplers: Vec<([u32; 4], bool)>,
}

fn file(hash: &str, stage: &str) -> Option<&'static File> {
    let stage = STAGES.iter().find(|s| s.0 == stage)?.0;
    let before = before::of(hash, stage);
    let file = match identity::alias(hash, stage).and_then(|form| fast_form(&form, stage)) {
        Some(fast) => fast,
        None => {
            let installed = before.map_or_else(|| files().get(&(hash.to_owned(), stage)), Option::as_ref);
            match installed {
                Some(narrow) if narrow.host_wave16 => narrow,
                _ => wave64::select(hash, stage, installed).or(installed)?,
            }
        }
    };
    let traces = !file.views.is_empty() || file.heap;
    if traces && !crate::pipeline::translator::chosen().host_queries() {
        return None;
    }
    if file.uses_promoted_bindings() && before.is_none() && !sidecars::usable(hash) {
        return None;
    }
    if crate::submission::draw::keeps_translation(hash) {
        return None;
    }
    if left_to_translation(hash) {
        return None;
    }
    Some(file)
}

const LEFT_TO_TRANSLATION: [(&str, &str); 1] = [("6f225b641c5b0708", "COROQ_WATER_LIGHTS_REPLACEMENT")];

fn left_to_translation(hash: &str) -> bool {
    LEFT_TO_TRANSLATION.iter().any(|&(h, switch)| h == hash && !asked_for(switch))
}

fn asked_for(switch: &str) -> bool {
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let asked = asked_by(std::env::var(switch).ok().as_deref());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.iter().any(|s| s == switch) {
        said.push(switch.to_owned());
        tracing::info!(variable = switch, asked, "shader replacements: a replacement used only when asked for");
    }
    asked
}

fn asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

pub(crate) fn stands_in(hash: &str, stage: &str) -> bool {
    file(hash, stage).is_some()
}

pub(super) fn stages_link(producer: &[u8], consumer: &[u8], mesh: bool) -> bool {
    signatures::link(producer, consumer, mesh)
}

pub fn open() -> Result<(), String> {
    FOLDER
        .get_or_init(|| {
            let _ = signatures::guard_on();
            folder().and_then(|dir| read(&dir))
        })
        .as_ref()
        .map(|_| ())
        .map_err(Clone::clone)
}

fn files() -> &'static HashMap<(String, &'static str), File> {
    FOLDER.get().and_then(|f| f.as_ref().ok()).expect("shader_replace::open succeeded at the start")
}

pub(crate) fn folder() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("COROQ_SHADER_REPLACE") {
        return Ok(PathBuf::from(dir));
    }
    let exe = std::env::current_exe()
        .map_err(|e| format!("no replacement shaders: the executable's folder is not known ({e})"))?;
    let at = exe.parent().unwrap_or(Path::new("."));
    let looked: Vec<PathBuf> =
        [Some(at), at.parent().and_then(Path::parent)].into_iter().flatten().map(|d| d.join("shader-replace")).collect();
    looked.iter().find(|d| d.is_dir()).cloned().ok_or_else(|| {
        let looked: Vec<String> = looked.iter().map(|d| d.display().to_string()).collect();
        format!(
            "no replacement shaders: none of these folders exists: {} (COROQ_SHADER_REPLACE=<folder> names another)",
            looked.join(", ")
        )
    })
}

pub(super) fn custom() -> bool {
    let set = |name: &str| std::env::var_os(name).is_some();
    let cut = folder().ok().and_then(|dir| dir.join(CUT_FOLDER).read_dir().ok()).into_iter().flatten().flatten();
    cut.map(|entry| entry.file_name()).any(|name| std::env::var_os(name).is_some())
        || [
            COMPUTE_SWITCH,
            FOG_SWITCH,
            AMD_EXCLUDE_SWITCH,
            NVIDIA_EXCLUDE_SWITCH,
            super::intel::REPLACE_EXCLUDE_SWITCH,
            identity::SWITCH,
            wave16::SWITCH,
            wave64::FENCES_SWITCH,
            wave64::MEAN_SWITCH,
            "COROQ_PREP_VARIANT_RECEIPTS",
            "COROQ_PROMOTED_REPLACEMENTS",
            "COROQ_REPLACE_SIG_GUARD",
        ]
        .into_iter()
        .chain(LEFT_TO_TRANSLATION.map(|(_, switch)| switch))
        .any(set)
}

pub(super) fn select_forms(dir: &Path, paths: &mut Vec<PathBuf>) -> usize {
    select_forms_by(dir, paths, |name| match name {
        coroq_shader::shadow_atlas::SWITCH => {
            (!coroq_shader::shadow_atlas::enabled()).then(|| "0".to_owned())
        }
        coroq_shader::wide_tiles::SWITCH => (!wide_tiles()).then(|| "0".to_owned()),
        _ => std::env::var(name).ok(),
    })
}

pub(super) fn select_forms_by(dir: &Path, paths: &mut Vec<PathBuf>, value: impl Fn(&str) -> Option<String>) -> usize {
    let narrow = wave16::wanted(value(wave16::SWITCH).as_deref(), wave16::host_vendor());
    let withdrawn = select_forms_for(dir, paths, value, crate::host::vendor_profile::card());
    wave16::forms(dir, paths, narrow);
    withdrawn
}

pub(super) fn select_forms_for(
    dir: &Path,
    paths: &mut Vec<PathBuf>,
    value: impl Fn(&str) -> Option<String>,
    card: (u32, u32),
) -> usize {
    cut_forms(dir, paths, &value);
    let before = paths.len();
    if !switch_on(value(COMPUTE_SWITCH)) {
        paths.retain(|p| !is_compute_replacement(p));
    }
    if !fog_on(value(FOG_SWITCH), card.0) {
        paths.retain(|p| !FOG_PROGRAMS.iter().any(|hash| of_program(p, hash)));
    }
    let excluded = excluded_on(value, card);
    if !excluded.is_empty() {
        paths.retain(|p| !excluded.iter().any(|hash| of_program(p, hash)));
    }
    before - paths.len()
}

pub(crate) const AMD_EXCLUDE_SWITCH: &str = "COROQ_AMD_REPLACE_EXCLUDE";

pub(crate) use super::amd::REPLACE_EXCLUDED as AMD_EXCLUDED;

pub(crate) const NVIDIA_EXCLUDE_SWITCH: &str = "COROQ_NVIDIA_REPLACE_EXCLUDE";

pub(crate) const NVIDIA_EXCLUDED: [&str; 2] = ["191ecaed66eea3b1", "2561af9577c47289"];

const RTX_40_AND_50: std::ops::RangeInclusive<u32> = 0x2600..=0x2FFF;

fn left_to_translations((vendor, device): (u32, u32)) -> Option<(&'static str, &'static [&'static str])> {
    match vendor {
        crate::host::vendor_profile::AMD => Some((AMD_EXCLUDE_SWITCH, &AMD_EXCLUDED)),
        crate::host::vendor_profile::NVIDIA => {
            let programs: &[&str] = if RTX_40_AND_50.contains(&device) { &NVIDIA_EXCLUDED } else { &[] };
            Some((NVIDIA_EXCLUDE_SWITCH, programs))
        }
        crate::host::vendor_profile::INTEL => Some((super::intel::REPLACE_EXCLUDE_SWITCH, &super::intel::REPLACE_EXCLUDED)),
        _ => None,
    }
}

pub(super) fn excluded_on(value: impl Fn(&str) -> Option<String>, card: (u32, u32)) -> Vec<String> {
    let Some((switch, programs)) = left_to_translations(card) else {
        return Vec::new();
    };
    match value(switch) {
        None => programs.iter().map(|h| (*h).to_owned()).collect(),
        Some(list) => list
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter(|h| !h.is_empty())
            .map(str::to_ascii_lowercase)
            .collect(),
    }
}

fn of_program(path: &Path, hash: &str) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    name.strip_prefix(hash).is_some_and(|rest| rest.starts_with('.'))
}

pub(crate) const COMPUTE_SWITCH: &str = "COROQ_COMPUTE_REPLACEMENTS";

pub(crate) const COMPUTE_PROGRAMS: [&str; 4] =
    ["0908c3a85098c08c", "a25ed0e3d4d521ba", "b1317a69b11072be", "eae3498e6553afa8"];

pub(crate) const FOG_SWITCH: &str = "COROQ_FOG_REPLACEMENTS";

pub(crate) const FOG_PROGRAMS: [&str; 2] = ["8bbcbda6008eaa37", "915ed81ea580a276"];

pub(super) fn fog_on(value: Option<String>, vendor: u32) -> bool {
    match value {
        None => vendor == crate::host::vendor_profile::NVIDIA,
        asked => switch_on(asked),
    }
}

fn switch_on(value: Option<String>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn is_compute_replacement(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    name.strip_suffix(".compute.dxil").is_some_and(|hash| COMPUTE_PROGRAMS.contains(&hash))
}

pub(crate) fn wide_tiles() -> bool {
    coroq_shader::wide_tiles::enabled()
        && crate::pipeline::translator::chosen() == crate::pipeline::translator::Translator::Current
}

pub(crate) const RETIRED: [&str; 7] = [
    "0873f80dd84a3c5c.compute",
    "32ed072b9f845048.compute",
    "3592426e3e9142d8.compute",
    "36f04a4ed0ad1d9b.compute",
    "b58eb3ca6ee46427.compute",
    "f22a76fcb967ee59.compute",
    "f607780aa8e502d0.compute",
];

pub(crate) fn retired(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, _)| RETIRED.contains(&stem))
}

fn read(dir: &Path) -> Result<HashMap<(String, &'static str), File>, String> {
    let mut refused = 0u64;
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("the replacement shaders' folder {} cannot be read: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    paths.sort();
    let before = paths.len();
    paths.retain(|p| !retired(p.file_name().and_then(|n| n.to_str()).unwrap_or_default()));
    if paths.len() != before {
        tracing::info!(
            files = before - paths.len(),
            "shader replacements: retired ray-walking replacements passed over; their translations run"
        );
    }
    let withdrawn = select_forms(dir, &mut paths);
    let card = crate::host::vendor_profile::card();
    let excluded = excluded_on(|name| std::env::var(name).ok(), card);
    if let Some((variable, _)) = left_to_translations(card).filter(|_| !excluded.is_empty()) {
        tracing::info!(
            variable,
            card = %format!("{:#06x} {:#06x}", card.0, card.1),
            programs = %excluded.join(","),
            "shader replacements: on this card these programs run their translations (with the variable empty, none is left out)"
        );
    }
    let compute_on = switch_on(std::env::var(COMPUTE_SWITCH).ok());
    tracing::info!(
        variable = COMPUTE_SWITCH,
        enabled = compute_on,
        programs = COMPUTE_PROGRAMS.len(),
        withdrawn,
        "shader replacements: compute replacements {}",
        if compute_on { "in use" } else { "withdrawn, their translations run" }
    );
    let fog_on = fog_on(std::env::var(FOG_SWITCH).ok(), card.0);
    tracing::info!(
        variable = FOG_SWITCH,
        enabled = fog_on,
        programs = FOG_PROGRAMS.len(),
        "shader replacements: fog and cloud programs {}",
        if fog_on { "in use" } else { "withdrawn, their translations run" }
    );
    wave16::announce(dir, &paths);
    let files = assemble(paths.clone(), |path| wave16::is_form(dir, path), shipped_folder(dir), &mut refused);
    wave16::check(&files);
    before::settle(dir, card, &paths);
    let _ = FAST.set(fast_forms(&dir.join(identity::FOLDER), &mut refused));
    REFUSED.fetch_add(refused, Relaxed);
    tracing::info!(
        folder = %dir.display(),
        usable = files.len(),
        with_structure_views = files.values().filter(|f| !f.views.is_empty()).count(),
        with_interface = files.values().filter(|f| f.interface.is_some()).count(),
        with_promoted_bindings = files.values().filter(|f| f.uses_promoted_bindings()).count(),
        refused,
        "shader replacements: folder read"
    );
    let mode = crate::presentation::upscale::raw_shadows::mode();
    let _ = RAW.set(raw_versions(dir, &files, |group| mode.covers(group)));
    Ok(files)
}

fn assemble(
    paths: Vec<PathBuf>,
    narrow: impl Fn(&Path) -> bool,
    shipped: bool,
    refused: &mut u64,
) -> HashMap<(String, &'static str), File> {
    let mut files = HashMap::new();
    let (declarations, paths): (Vec<PathBuf>, Vec<PathBuf>) =
        paths.into_iter().partition(|p| p.extension().is_some_and(|e| e == "views"));
    let (interfaces, paths): (Vec<PathBuf>, Vec<PathBuf>) =
        paths.into_iter().partition(|p| p.extension().is_some_and(|e| e == "interface"));
    let (sidecar_files, paths): (Vec<PathBuf>, Vec<PathBuf>) = paths
        .into_iter()
        .partition(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| SIDECARS.contains(&e)));
    for path in paths {
        match load(&path) {
            Ok((key, mut file)) => {
                file.host_wave16 = narrow(&path);
                files.insert(key, file);
            }
            Err(why) => {
                *refused += 1;
                tracing::warn!(file = %path.display(), "shader replacement refused: {why}; the translation is used");
            }
        }
    }
    for path in declarations {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let declared = key(name, ".views").ok_or_else(|| {
            "not named <16 lower-case hex digits>.<vertex|pixel|compute|mesh>.views".to_owned()
        });
        let declared = declared.and_then(|(hash, stage, _)| {
            let key = (hash, stage);
            if !files.contains_key(&key) {
                return Err(format!(
                    "a declaration of structure views with no usable {}.{}.dxil beside it",
                    key.0, key.1
                ));
            }
            let views = views(&path);
            match views {
                Ok((views, heap)) => {
                    let file = files.get_mut(&key).expect("checked above");
                    file.views = views;
                    file.heap = heap;
                    Ok(())
                }
                Err(why) => {
                    let name = files.remove(&key).map(|f| f.path.display().to_string()).unwrap_or_default();
                    Err(format!("{why}; the replacement {name} beside it is not used"))
                }
            }
        });
        if let Err(why) = declared {
            *refused += 1;
            tracing::warn!(file = %path.display(), "shader replacement refused: {why}; the translation is used");
        }
    }
    for path in interfaces {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let declared = key(name, ".interface")
            .ok_or_else(|| "not named <16 lower-case hex digits>.<vertex|pixel|compute|mesh>.interface".to_owned())
            .and_then(|(hash, stage, _)| {
                let key = (hash, stage);
                if !files.contains_key(&key) {
                    return Err(format!("an interface with no usable {}.{}.dxil beside it", key.0, key.1));
                }
                let interface = parse_interface_file(&path)?;
                files.get_mut(&key).expect("checked above").interface = Some(interface);
                Ok(())
            });
        if let Err(why) = declared {
            *refused += 1;
            tracing::warn!(file = %path.display(), "shader replacement interface refused: {why}");
        }
    }
    *refused += attach_sidecars(&mut files, &sidecar_files);
    files.retain(|_, file| {
        let Err(why) = file.validate_sidecars(shipped) else { return true };
        *refused += 1;
        tracing::warn!(
            file = %file.path.display(),
            "shader replacement refused: {why}; the translation is used (reinstall the shader-replace folder)"
        );
        false
    });
    files
}

fn fast_forms(dir: &Path, refused: &mut u64) -> HashMap<(String, &'static str), File> {
    let on = identity::enabled();
    let mut forms = HashMap::new();
    if on {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "dxil"))
            .collect();
        paths.sort();
        for path in paths {
            match load(&path) {
                Ok((key, file)) => {
                    forms.insert(key, file);
                }
                Err(why) => {
                    *refused += 1;
                    tracing::warn!(file = %path.display(), "shader replacement refused: {why}; the translation is used");
                }
            }
        }
    }
    tracing::info!(
        variable = identity::SWITCH,
        enabled = on,
        forms = forms.len(),
        known = identity::known_programs(),
        folder = %dir.display(),
        "shader replacements: hand-written forms chosen by the program's code identity {}",
        if on { "in use" } else { "not used, the replacement set is unchanged" }
    );
    forms
}

fn fast_form(form: &str, stage: &str) -> Option<&'static File> {
    FAST.get()?.get(&(form.to_owned(), STAGES.iter().find(|s| s.0 == stage)?.0))
}

struct RawVersion {
    file: File,
    replaced: bool,
}

struct RawVersions {
    groups: Vec<Group>,
    versions: HashMap<(String, &'static str), RawVersion>,
}

static RAW: OnceLock<RawVersions> = OnceLock::new();

fn raw_versions(dir: &Path, files: &HashMap<(String, &'static str), File>, wanted: impl Fn(Group) -> bool) -> RawVersions {
    let folder = dir.join("raw");
    let mut groups = Vec::new();
    let mut versions = HashMap::new();
    for group in Group::ALL.into_iter().filter(|&group| wanted(group)) {
        let loaded = group
            .hashes()
            .map(|hash| {
                let path = folder.join(format!("{hash}.compute.dxil"));
                load(&path).map_err(|e| format!("{}: {e}", path.display()))
            })
            .collect::<Result<Vec<_>, String>>();
        match loaded {
            Ok(loaded) => {
                let programs = loaded.len();
                versions.extend(loaded.into_iter().filter_map(|(key, file)| match files.get(&key) {
                    Some(base) if base.bytes == file.bytes => None,
                    base => Some((key, RawVersion { file, replaced: base.is_some() })),
                }));
                groups.push(group);
                tracing::info!(
                    programs,
                    "{}: raw while Ray Reconstruction upscales, with the programs in {}",
                    group.name(),
                    folder.display()
                );
            }
            Err(why) => {
                tracing::warn!("{}: as before in this run, its raw versions are not all usable: {why}", group.name());
            }
        }
    }
    RawVersions { groups, versions }
}

pub(crate) fn raw_ready(group: Group) -> bool {
    RAW.get().is_some_and(|raw| raw.groups.contains(&group))
}

pub(crate) fn raw_code(hash: &str, host: &HostShader, replaced: bool) -> Result<Option<&'static [u8]>, String> {
    let Some(raw) = RAW.get() else { return Ok(None) };
    raw_pick(raw.versions.get(&(hash.to_owned(), "compute")), host, replaced)
}

fn raw_pick<'f>(version: Option<&'f RawVersion>, host: &HostShader, replaced: bool) -> Result<Option<&'f [u8]>, String> {
    let Some(version) = version else { return Ok(None) };
    if version.replaced != replaced {
        return Err(if version.replaced {
            "the translation runs in place of the replacement".to_owned()
        } else {
            "a replacement runs where the raw version was made for the translation".to_owned()
        });
    }
    match undeclared(host, &version.file.bindings) {
        Some(b) => Err(format!(
            "{} binds {b}, which is not bound for it (the host declares: {})",
            version.file.path.display(),
            interface(host)
        )),
        None => Ok(Some(version.file.bytes.as_slice())),
    }
}

fn undeclared<'b>(host: &HostShader, bindings: &'b [Binding]) -> Option<&'b Binding> {
    bindings.iter().find(|b| {
        let unbounded = b.upper < b.lower || b.upper - b.lower >= 256;
        unbounded || (b.lower..=b.upper).any(|r| !declared(host, b, r))
    })
}

const SIDECARS: [&str; 4] = ["cbvs", "srvs", "tsrvs", "tuavs"];

fn attach_sidecars(files: &mut HashMap<(String, &'static str), File>, paths: &[PathBuf]) -> u64 {
    let mut refused = 0;
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
        let declared = key(name, &format!(".{extension}"))
            .ok_or_else(|| format!("not named <16 lower-case hex digits>.<vertex|pixel|compute|mesh>.{extension}"))
            .and_then(|(hash, stage, kind)| {
                let key = (hash, stage);
                if !files.contains_key(&key) {
                    return Err(format!("a .{extension} declaration with no usable {}.{}.dxil beside it", key.0, key.1));
                }
                let file = files.get_mut(&key).expect("checked above");
                let read = match extension {
                    "cbvs" => sidecars::read_cbvs(path).map(|cbvs| file.cbvs = cbvs),
                    "srvs" => sidecars::read_srvs(path).map(|(shift, srvs)| {
                        file.srv_shift_dword = Some(shift);
                        file.srvs = srvs;
                    }),
                    "tsrvs" => sidecars::read_tsrvs(path).map(|(shift, tsrvs)| {
                        file.tsrv_shift_dword = shift;
                        file.tsrvs = tsrvs;
                    }),
                    _ if matches!(kind, ShaderKind::Compute | ShaderKind::Pixel) => {
                        sidecars::read_tuavs(path).map(|tuavs| file.tuavs = tuavs)
                    }
                    _ => Err("table UAVs are for compute and pixel programs".to_owned()),
                };
                read.map_err(|why| {
                    let name = files.remove(&key).map(|f| f.path.display().to_string()).unwrap_or_default();
                    format!("{why}; the replacement {name} beside it is not used")
                })
            });
        if let Err(why) = declared {
            refused += 1;
            tracing::warn!(file = %path.display(), "shader replacement refused: {why}; the translation is used");
        }
    }
    refused
}

fn shipped_folder(dir: &Path) -> bool {
    if std::env::var_os("COROQ_SHADER_REPLACE").is_none() {
        return true;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let Ok(default) = exe.with_file_name("shader-replace").canonicalize() else { return false };
    dir.canonicalize().is_ok_and(|path| path == default)
}

fn key(name: &str, suffix: &str) -> Option<(String, &'static str, ShaderKind)> {
    name.strip_suffix(suffix)
        .and_then(|stem| stem.split_once('.'))
        .filter(|(hash, _)| hash.len() == 16 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .and_then(|(hash, stage)| STAGES.iter().find(|s| s.0 == stage).map(|s| (hash.to_owned(), s.0, s.1)))
}

const CUT_FOLDER: &str = "cut";

fn cut_forms(dir: &Path, paths: &mut [PathBuf], value: impl Fn(&str) -> Option<String>) -> Vec<(String, usize)> {
    let mut applied = Vec::new();
    let Ok(folders) = std::fs::read_dir(dir.join(CUT_FOLDER)) else {
        return applied;
    };
    let mut folders: Vec<PathBuf> = folders.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    folders.sort();
    for folder in folders {
        let Some(variable) = folder.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let named = variable.strip_prefix("COROQ_").is_some_and(|rest| {
            !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        });
        if !named {
            continue;
        }
        if value(variable).is_none_or(|v| v.trim() != "0") {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut cut: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "dxil"))
            .collect();
        cut.sort();
        let mut count = 0;
        for path in cut {
            match paths.iter_mut().find(|p| p.file_name() == path.file_name()) {
                Some(main) => {
                    *main = path;
                    count += 1;
                }
                None => tracing::warn!(
                    file = %path.display(),
                    "shader replacement cut form left out: the main folder has no container of that name"
                ),
            }
        }
        tracing::info!(variable, containers = count, "shader replacements: {variable}, the cut forms in place");
        applied.push((variable.to_owned(), count));
    }
    applied
}

fn views(path: &Path) -> Result<(Vec<View>, bool), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?;
    let mut views: Vec<View> = Vec::new();
    let mut heap = false;
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if line == "heap" {
            heap = true;
            continue;
        }
        let bad =
            |what: &str| format!("line {}: {what} (a line is `<k> <root parameter> <dword>` [positions])", n + 1);
        let mut words: Vec<&str> = line.split_whitespace().collect();
        let positions = words.len() == 4 && words[3] == "positions";
        if positions {
            words.pop();
        }
        let words: Vec<u32> = words
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| bad("not three decimal numbers"))?;
        let &[k, slot, dword] = words.as_slice() else {
            return Err(bad("not three numbers"));
        };
        if k >= u32::from(RTAS_VIEWS) {
            return Err(bad(&format!("structure view {k}: there are {RTAS_VIEWS} (t{SLOT_RTAS}..)")));
        }
        let slot = u8::try_from(slot).map_err(|_| bad(&format!("root parameter {slot}")))?;
        if dword % 8 != 0 {
            return Err(bad(&format!("dword {dword} is not the start of a descriptor (a multiple of 8)")));
        }
        if views.iter().any(|v| u32::from(v.k) == k) {
            return Err(bad(&format!("structure view {k} declared twice")));
        }
        views.push(View { k: k as u8, slot, dword, positions });
    }
    if views.is_empty() {
        return Err("it declares no structure view".to_owned());
    }
    Ok((views, heap))
}

fn parse_interface_file(path: &Path) -> Result<Interface, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?;
    let mut f = Interface::default();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let bad = |what: &str| format!("line {}: {what}", n + 1);
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["user", index, "group-base"] => {
                let index = index.parse().map_err(|_| bad("not a decimal user-data dword"))?;
                if f.group_base.replace(index).is_some() {
                    return Err(bad("the group base declared twice"));
                }
            }
            ["strides"] => f.strides = true,
            ["sampler", at, w @ ..] if (4..=5).contains(&w.len()) => {
                let at: usize = at.parse().map_err(|_| bad("not a decimal sampler number"))?;
                if at != f.samplers.len() {
                    return Err(bad(&format!("sampler {at} where s{} comes next", f.samplers.len())));
                }
                let compare = match w.get(4) {
                    None => false,
                    Some(&"compare") => true,
                    Some(_) => return Err(bad("the word after the sampler's four is not `compare`")),
                };
                let mut words = [0u32; 4];
                for (k, word) in w[..4].iter().enumerate() {
                    words[k] = u32::from_str_radix(word.trim_start_matches("0x"), 16)
                        .map_err(|_| bad("a sampler word that is not hex"))?;
                }
                f.samplers.push((words, compare));
            }
            _ => {
                return Err(bad(
                    "not `user <index> group-base`, `strides` or `sampler <n> <four hex words> [compare]`",
                ));
            }
        }
    }
    Ok(f)
}

fn load(path: &Path) -> Result<((String, &'static str), File), String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let Some((hash, stage, kind)) = key(name, ".dxil") else {
        return Err(
            "not named <16 lower-case hex digits>.<vertex|pixel|compute|mesh>.dxil (or .views, a declaration)".to_owned()
        );
    };
    let bytes = std::fs::read(path).map_err(|e| format!("unreadable: {e}"))?;
    Ok(((hash, stage), checked(path, bytes, stage, kind)?))
}

fn checked(path: &Path, mut bytes: Vec<u8>, stage: &str, kind: ShaderKind) -> Result<File, String> {
    let c = Container::parse(&bytes).map_err(|e| format!("its container does not parse ({e})"))?;
    if c.size != bytes.len() {
        return Err(format!("{} bytes, its container {}", bytes.len(), c.size));
    }
    let part = c.part(FourCC::DXIL).ok_or("a container without a DXIL part")?;
    let program = DxilProgram::parse(part.data).map_err(|e| format!("its DXIL part does not parse: {e}"))?;
    if program.kind != kind {
        return Err(format!("a {:?} program, named {stage}", program.kind));
    }
    if c.part(FourCC::RTS0).is_some() {
        return Err("it has a root signature of its own (RTS0); the host's is made from the translation".to_owned());
    }
    let bindings = bindings(&c)?;
    let digest = coroq_shader::emit::container_digest(&bytes);
    let digest_set = bytes[4..20] != digest;
    if digest_set {
        bytes[4..20].copy_from_slice(&digest);
    }
    let file = File {
        path: path.to_owned(),
        bytes,
        digest_set,
        bindings,
        views: Vec::new(),
        heap: false,
        interface: None,
        host_wave16: false,
        cbvs: Vec::new(),
        srvs: Vec::new(),
        srv_shift_dword: None,
        tsrvs: Vec::new(),
        tsrv_shift_dword: None,
        tuavs: Vec::new(),
    };
    Ok(file)
}

fn bindings(c: &Container) -> Result<Vec<Binding>, String> {
    let psv = c.part(FourCC::PSV0).ok_or("no PSV0 part: its bindings cannot be checked")?.data;
    let word = |at: usize| {
        psv.get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
            .ok_or_else(|| "a PSV0 part cut short".to_owned())
    };
    let info = word(0)? as usize;
    let count = word(4 + info)? as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    let stride = word(8 + info)? as usize;
    if stride < 16 {
        return Err(format!("PSV0 resource records of {stride} bytes"));
    }
    (0..count)
        .map(|i| {
            let at = 12 + info + i * stride;
            Ok(Binding {
                kind: word(at)?,
                space: word(at + 4)?,
                lower: word(at + 8)?,
                upper: word(at + 12)?,
                resource_kind: if stride >= 24 { Some(word(at + 16)?) } else { None },
            })
        })
        .collect()
}

fn declared(host: &HostShader, b: &Binding, register: u32) -> bool {
    let root = |slots: &[u8]| b.space == ROOT_CBV_SPACE && u8::try_from(register).is_ok_and(|r| slots.contains(&r));
    let table = |entries: &[(u8, u8, u32, u8)]| {
        b.space == PROMOTED_TABLE_SRV_SPACE
            && u8::try_from(register).is_ok_and(|r| entries.iter().any(|&(at, _, _, shape)| at == r && b.matches_shape(shape)))
    };
    match b.kind {
        2 => {
            (b.space == USER_DATA_SPACE && register == 0 && host.user_data_dwords() > 0) || root(&host.root_cbvs)
        }
        3 => table(&host.promoted_table_srvs),
        4 => {
            (root(&host.root_srvs) && u8::try_from(register).is_ok_and(is_rtas_slot) == b.structure())
                || table(&host.promoted_table_srvs)
        }
        6 => table(&host.promoted_table_uavs),
        7 => root(&host.root_uavs),
        1 => b.space == SAMPLER_SPACE && (register as usize) < host.static_samplers.len(),
        _ => false,
    }
}

fn interface(host: &HostShader) -> String {
    let slots = |s: &[u8]| s.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
    let user = host
        .user_data
        .iter()
        .map(|u| format!("{}:{}/{:?}/{}", u.index, u.slot, u.root, u.dword))
        .collect::<Vec<_>>()
        .join(" ");
    let (structures, raw): (Vec<u8>, Vec<u8>) = host.root_srvs.iter().partition(|&&s| is_rtas_slot(s));
    format!(
        "user data b0 space0 {} dwords [dword:root parameter/type/dword {user}]; root CBVs b space1 [{}]; raw SRVs t \
         space1 [{}]; structures t space1 [{}]; raw UAVs u space1 [{}]; immediate samplers s0..s{} space0; table \
         SRVs t space{PROMOTED_TABLE_SRV_SPACE} [{}]; table UAVs u space{PROMOTED_TABLE_SRV_SPACE} [{}]",
        host.user_data_dwords(),
        slots(&host.root_cbvs),
        slots(&raw),
        slots(&structures),
        slots(&host.root_uavs),
        host.static_samplers.len() as i64 - 1,
        slots(&host.promoted_table_srvs.iter().map(|e| e.0).collect::<Vec<_>>()),
        slots(&host.promoted_table_uavs.iter().map(|e| e.0).collect::<Vec<_>>()),
    )
}

fn format_views(views: &[View]) -> String {
    if views.is_empty() {
        return "none declared".to_owned();
    }
    let positions = |v: &View| {
        if v.positions {
            format!("+positions(u{},u{})", crate::raytracing::structures::SLOT_INSTANCES + v.k, crate::raytracing::structures::SLOT_POOL)
        } else {
            String::new()
        }
    };
    views
        .iter()
        .map(|v| format!("t{}={}/{}{}", SLOT_RTAS + v.k, v.slot, v.dword, positions(v)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn binds_position_pool(file: &File) -> bool {
    file.bindings.iter().any(|b| {
        b.kind == 7 && b.space == ROOT_CBV_SPACE && (b.lower..=b.upper).contains(&u32::from(crate::raytracing::structures::SLOT_POOL))
    })
}

pub(crate) fn reads_positions() -> bool {
    FOLDER.get().and_then(|f| f.as_ref().ok()).is_none_or(|files| files.values().any(binds_position_pool))
}

fn declare_views(host: &HostShader, views: &[View]) -> Result<HostShader, String> {
    let mut with = host.clone();
    for v in views {
        let root = RootType::Other(USER_RTAS + u32::from(v.k));
        if let Some(u) = host.user_data.iter().find(|u| u.root == root) {
            if (u.slot, u.dword) != (v.slot, v.dword) {
                return Err(format!(
                    "it declares structure view {} at root parameter {} dword {}, the translation at root parameter {} \
                     dword {}",
                    v.k, v.slot, v.dword, u.slot, u.dword
                ));
            }
        } else {
            let index = with.user_data.iter().map(|u| u.index + 1).max().unwrap_or(0);
            with.user_data.push(UserData { index, slot: v.slot, root, dword: v.dword });
        }
        let slot = SLOT_RTAS + v.k;
        if !with.root_srvs.contains(&slot) {
            with.root_srvs.push(slot);
        }
        if v.positions {
            for slot in [crate::raytracing::structures::SLOT_INSTANCES + v.k, crate::raytracing::structures::SLOT_POOL, SLOT_RT_COUNTS] {
                if !with.root_uavs.contains(&slot) {
                    with.root_uavs.push(slot);
                }
            }
        }
    }
    Ok(with)
}

pub fn apply(hash: &str, stage: &str, host: &mut HostShader) -> Option<&'static Path> {
    apply_with_original(hash, stage, host).map(|(path, _)| path)
}

pub(super) fn lists_interface(host: &HostShader) -> bool {
    host.direct_cbvs.is_empty() && !host.has_promotions() && !host.packed_shifts
}

pub fn needs_lists_form(hash: &str, stage: &str, host: &HostShader) -> bool {
    !lists_interface(host) && file(hash, stage).is_some()
}

pub(super) fn apply_with_original(hash: &str, stage: &str, host: &mut HostShader) -> Option<(&'static Path, HostShader)> {
    let file = file(hash, stage)?;
    if !lists_interface(host) {
        REFUSED.fetch_add(1, Relaxed);
        tracing::warn!(
            hash,
            stage,
            file = %file.path.display(),
            direct = host.direct_cbvs.len(),
            "shader replacement refused: its translation reads constant views of its tables through root CBVs, a \
             replacement reads every table through its list (COROQ_DIRECT_BINDINGS); the translation is used"
        );
        return None;
    }
    let with = match declare_views(host, &file.views) {
        Ok(with) => with,
        Err(why) => {
            REFUSED.fetch_add(1, Relaxed);
            tracing::warn!(
                hash,
                stage,
                file = %file.path.display(),
                "shader replacement refused: {why}; the translation is used"
            );
            return None;
        }
    };
    let mut with = match with_promoted(with, file) {
        Ok(with) => with,
        Err(why) => {
            REFUSED.fetch_add(1, Relaxed);
            tracing::warn!(hash, stage, file = %file.path.display(), "shader replacement refused: {why}; the translation is used");
            return None;
        }
    };
    if let Err(why) = with_group_base(&mut with.user_data, file.interface.as_ref().and_then(|f| f.group_base)) {
        REFUSED.fetch_add(1, Relaxed);
        tracing::warn!(hash, stage, file = %file.path.display(), "shader replacement refused: {why}; the translation is used");
        return None;
    }
    if let Some(b) = undeclared(&with, &file.bindings) {
        REFUSED.fetch_add(1, Relaxed);
        tracing::warn!(
            hash,
            stage,
            file = %file.path.display(),
            "shader replacement refused: it binds {b}, which the host does not declare for this program (it \
             declares: {}); the translation is used",
            interface(&with)
        );
        return None;
    }
    if signatures::guard_on() && !signatures::compatible(stage, &host.dxil, &file.bytes) {
        REFUSED.fetch_add(1, Relaxed);
        tracing::warn!(
            hash,
            stage,
            file = %file.path.display(),
            "shader replacement refused: its inter-stage signature differs from the translation's in a component \
             type or mask (OSG1/ISG1/PSG1, COROQ_REPLACE_SIG_GUARD); the translation is used"
        );
        return None;
    }
    let original = std::mem::replace(host, with);
    host.dxil = file.bytes.clone();
    host.half_views.clear();
    host.half_accesses = 0;
    host.slot_views = host
        .user_data
        .iter()
        .filter(|u| u.root == RootType::Table)
        .map(|u| (u.slot, coroq_shader::emit::EVERY_ENTRY))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    host.lds_meetings = [0; 2];
    SWAP_COUNT.fetch_add(1, Relaxed);
    if file.heap {
        let mut heap = HEAP.lock().unwrap_or_else(|e| e.into_inner());
        if !heap.iter().any(|h| h == hash) {
            heap.push(hash.to_owned());
        }
    }
    tracing::info!(
        hash,
        stage,
        file = %file.path.display(),
        size = file.bytes.len(),
        blake3 = %&blake3::hash(&file.bytes).to_hex()[..16],
        digest = if file.digest_set { "set (the file's did not match)" } else { "kept" },
        structure_views = %format_views(&file.views),
        heap_structures = file.heap,
        wave_lanes = ?coroq_shader::emit::pinned_wave(&file.bytes),
        positions = if binds_position_pool(file) { "read" } else { "not read" },
        interface = %interface(host),
        "shader replaced"
    );
    Some((&file.path, original))
}

fn with_group_base(user_data: &mut Vec<UserData>, group_base: Option<u32>) -> Result<(), String> {
    let Some(index) = group_base else {
        return Ok(());
    };
    let root = RootType::Other(USER_GROUP_BASE);
    if let Some(u) = user_data.iter().find(|u| u.root == root) {
        if u.index != index {
            return Err(format!("its .interface puts the group base at user-data dword {index}, the translation at {}", u.index));
        }
        return Ok(());
    }
    if user_data.iter().any(|u| u.index == index) {
        return Err(format!("user-data dword {index} is the translation's and the group base's"));
    }
    user_data.push(UserData { index, slot: 0, root, dword: 0 });
    user_data.sort_by_key(|u| u.index);
    Ok(())
}

const GROUP_BASE_DWORDS: u32 = 4;

fn with_promoted(mut with: HostShader, file: &File) -> Result<HostShader, String> {
    use coroq_shader::emit::{PROMOTED_CBV_BASE, PROMOTED_SRV_BASE, USER_PROMOTED_SRV_SHIFTS};
    let had_promotions = with.has_promotions() || with.packed_shifts;
    if !with.promoted_cbvs.is_empty() {
        with.root_cbvs.retain(|&s| s < PROMOTED_CBV_BASE);
        with.promoted_cbvs.clear();
    }
    if !with.promoted_srvs.is_empty() || !with.promoted_table_srvs.is_empty() {
        with.root_srvs.retain(|&s| !(PROMOTED_SRV_BASE..SLOT_RTAS).contains(&s));
        with.user_data.retain(|u| u.root != RootType::Other(USER_PROMOTED_SRV_SHIFTS));
        with.promoted_srvs.clear();
        with.promoted_table_srvs.clear();
    }
    with.promoted_bundle = 0;
    with.promoted_samplers.clear();
    with.promoted_table_uavs.clear();
    with.raw_uav_shift_base = 0;
    if had_promotions {
        with.packed_shifts = false;
        for slot in [SLOT_TABLES, SLOT_SHIFTS] {
            if !with.root_srvs.contains(&slot) {
                with.root_srvs.push(slot);
            }
        }
    }
    if !file.uses_promoted_bindings() {
        return Ok(with);
    }
    let binds = |slot: u8| {
        file.bindings
            .iter()
            .any(|b| b.kind == 4 && b.space == ROOT_CBV_SPACE && (b.lower..=b.upper).contains(&u32::from(slot)))
    };
    for slot in [SLOT_TABLES, SLOT_SHIFTS] {
        if !binds(slot) {
            with.root_srvs.retain(|&s| s != slot);
        }
    }
    for &(b_reg, table_slot, entry) in &file.cbvs {
        if !with.root_cbvs.contains(&b_reg) {
            with.root_cbvs.push(b_reg);
        }
        with.promoted_cbvs.push((b_reg, table_slot, entry));
    }
    if !file.srvs.is_empty() || file.tsrvs.iter().any(|&(_, _, _, shape)| shape == 11) {
        let shift = file.srv_shift_dword.or(file.tsrv_shift_dword).ok_or("raw views without a shift dword")?;
        if with.user_data.iter().any(|u| u.index == shift) {
            return Err(format!("its shift dword {shift} is a dword of the translation's user data"));
        }
        with.user_data.push(UserData { index: shift, slot: 0, root: RootType::Other(USER_PROMOTED_SRV_SHIFTS), dword: 0 });
        with.user_data.sort_by_key(|u| u.index);
    }
    for &(t_reg, table_slot, entry, max_bytes) in &file.srvs {
        if !with.root_srvs.contains(&t_reg) {
            with.root_srvs.push(t_reg);
        }
        with.promoted_srvs.push((t_reg, table_slot, entry, max_bytes));
    }
    with.promoted_table_srvs.extend_from_slice(&file.tsrvs);
    with.promoted_table_srvs.sort_unstable_by_key(|view| view.0);
    with.promoted_table_uavs.extend_from_slice(&file.tuavs);
    with.promoted_bundle = bundle_to_fit(&with)?;
    Ok(with)
}

fn bundle_to_fit(with: &HostShader) -> Result<u8, String> {
    let room = coroq_shader::emit::stage_root_cap(with.stage) - GROUP_BASE_DWORDS;
    let dwords = with.root_dwords();
    if dwords <= room {
        return Ok(0);
    }
    let bundled = dwords - room + 1;
    u8::try_from(bundled)
        .ok()
        .filter(|&n| usize::from(n) <= with.promoted_table_srvs.len())
        .ok_or_else(|| format!("its bindings take {dwords} root dwords, {room} are free, and its table views are too few to share one table"))
}

pub fn untranslated(hash: &str, stage: &str) {
    let Some(file) = file(hash, stage) else {
        return;
    };
    if file.interface.is_some() {
        return;
    }
    NO_TRANSLATION_COUNT.fetch_add(1, Relaxed);
    tracing::warn!(
        hash,
        stage,
        file = %file.path.display(),
        "shader replacement not used: the program does not translate, and its binding interface comes from the \
         translation"
    );
}

pub fn without_translation(hash: &str, stage: &str, native: &NativeProgram) -> Option<HostShader> {
    let file = file(hash, stage)?;
    let f = file.interface.as_ref()?;
    let refuse = |why: String| {
        REFUSED.fetch_add(1, Relaxed);
        tracing::warn!(hash, stage, file = %file.path.display(), "shader replacement refused: {why}");
        None
    };
    if coroq_shader::spill::is_spilled(native) {
        return refuse("the program does not translate and has a spilled user-data table".to_owned());
    }
    let mut host = HostShader {
        stage: native.stage,
        dxil: Vec::new(),
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        direct_cbvs: Vec::new(),
        promoted_cbvs: Vec::new(),
        promoted_srvs: Vec::new(),
        promoted_table_srvs: Vec::new(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: Vec::new(),
        raw_uav_shift_base: 0,
        packed_shifts: false,
    };
    for p in &native.layout {
        match p.root {
            RootType::Constants | RootType::Table => {
                for dword in 0..p.sgprs.max(1) {
                    let index = u32::from(p.user_data) + dword;
                    if !host.user_data.iter().any(|u| u.index == index) {
                        host.user_data.push(UserData { index, slot: p.slot, root: p.root, dword });
                    }
                }
            }
            RootType::Descriptor => {
                let kinds: Vec<ResourceType> =
                    native.used.iter().filter(|u| u.slot == p.slot && u.root == p.root).map(|u| u.kind).collect();
                let list = match kinds.first() {
                    Some(ResourceType::Cbv) => &mut host.root_cbvs,
                    Some(ResourceType::Srv) => &mut host.root_srvs,
                    Some(ResourceType::Uav) => &mut host.root_uavs,
                    _ => return refuse(format!("root descriptor parameter {} is read as {kinds:?}", p.slot)),
                };
                if !list.contains(&p.slot) {
                    list.push(p.slot);
                }
            }
            RootType::ImmediateSampler | RootType::ResourceHeap | RootType::SamplerHeap => {}
            RootType::Other(n) => return refuse(format!("a layout parameter of kind {n}")),
        }
    }
    let views_in_tables =
        native.used.iter().any(|u| u.root == RootType::Table && !matches!(u.kind, ResourceType::Sampler));
    if views_in_tables {
        host.root_srvs.push(SLOT_TABLES);
    }
    if f.strides {
        host.root_srvs.push(SLOT_STRIDES);
    }
    if views_in_tables || f.strides {
        host.root_srvs.push(SLOT_SHIFTS);
    }
    if let Some(index) = f.group_base {
        if host.user_data.iter().any(|u| u.index == index) {
            return refuse(format!("user-data dword {index} is the layout's and the group base's"));
        }
        host.user_data.push(UserData { index, slot: 0, root: RootType::Other(USER_GROUP_BASE), dword: 0 });
    }
    for &(words, compare) in &f.samplers {
        let s = StaticSampler::from_words_for(words, compare);
        host.samplers.push(words);
        host.static_samplers.push(s);
    }
    host.user_data.sort_by_key(|u| u.index);
    WITHOUT.fetch_add(1, Relaxed);
    tracing::debug!(
        hash,
        stage,
        file = %file.path.display(),
        interface = %interface(&host),
        "shader replacement: the program does not translate, the replacement's interface is made from the console \
         layout and its .interface file"
    );
    Some(host)
}

pub fn heap_structures(hash: &str) -> bool {
    HEAP.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|h| h == hash)
}

pub fn counts() -> [u64; 3] {
    [SWAP_COUNT.load(Relaxed), REFUSED.load(Relaxed), NO_TRANSLATION_COUNT.load(Relaxed)]
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    let [replaced, refused, untranslated] = counts();
    let without_translation = WITHOUT.load(Relaxed);
    tracing::debug!(
        replaced,
        without_translation,
        refused,
        untranslated,
        "shader replacements since the start: programs replaced, of which without a translation (an interface \
         from the layout), files refused (when the folder was read or at the program's first use), files for \
         programs that do not translate"
    );
}

#[test]
fn amdxc_replacements_are_inlineable() {
    fn check(folder: &std::path::Path) -> usize {
        let mut sources = 0;
        for entry in folder.read_dir().unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources += check(&path);
            } else if matches!(path.extension().and_then(|e| e.to_str()), Some("hlsl" | "hlsli")) {
                let text = std::fs::read_to_string(&path).unwrap().to_ascii_lowercase();
                let compact: String = text.split_whitespace().collect();
                assert!(!compact.contains("[noinline]"), "{}", path.display());
                sources += 1;
            }
        }
        sources
    }
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace");
    assert!(check(&source) > 0);
}

#[test]
fn each_brand_leaves_its_own_programs_to_their_translations() {
    use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
    let (radeon, arc) = ((AMD, 0x7550), (INTEL, 0xE20B));
    let (rtx_5080, rtx_4060, rtx_3060, gtx_1080) =
        ((NVIDIA, 0x2C02), (NVIDIA, 0x2882), (NVIDIA, 0x2504), (NVIDIA, 0x1B80));
    let left_out = |asked: Option<(&str, &str)>, card| {
        excluded_on(|name| asked.filter(|&(switch, _)| switch == name).map(|(_, value)| value.to_owned()), card)
    };
    assert_eq!(left_out(None, radeon), AMD_EXCLUDED);
    for card in [rtx_5080, rtx_4060] {
        assert_eq!(left_out(None, card), NVIDIA_EXCLUDED);
    }
    for card in [rtx_3060, gtx_1080, (NVIDIA, 0)] {
        assert!(left_out(None, card).is_empty(), "{card:x?}");
    }
    for (card, switch) in [(radeon, AMD_EXCLUDE_SWITCH), (rtx_5080, NVIDIA_EXCLUDE_SWITCH), (rtx_3060, NVIDIA_EXCLUDE_SWITCH)] {
        assert!(left_out(Some((switch, " ")), card).is_empty());
        let two = left_out(Some((switch, "A1BF269D5B19F025, 2561af9577c47289")), card);
        assert_eq!(two, ["a1bf269d5b19f025", "2561af9577c47289"]);
        for other in [radeon, rtx_5080, arc].into_iter().filter(|&(vendor, _)| vendor != card.0) {
            assert_eq!(left_out(Some((switch, "")), other), left_out(None, other));
        }
    }

    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace-dxil");
    let files = ["191ecaed66eea3b1.compute.dxil", "2561af9577c47289.compute.dxil", "a1bf269d5b19f025.compute.dxil"];
    let all: Vec<PathBuf> = files.iter().map(|name| shipped.join(name)).collect();
    assert!(all.iter().all(|path| path.is_file()));
    let kept = |value: Option<&str>, card| {
        let mut paths = all.clone();
        let switches = [AMD_EXCLUDE_SWITCH, NVIDIA_EXCLUDE_SWITCH];
        let asked = |name: &str| value.filter(|_| switches.contains(&name)).map(str::to_owned);
        let withdrawn = select_forms_for(&shipped, &mut paths, asked, card);
        assert_eq!(withdrawn + paths.len(), all.len());
        paths
    };
    assert!(kept(None, radeon).is_empty());
    assert_eq!(kept(Some("a1bf269d5b19f025"), radeon), all[..2]);
    assert_eq!(kept(Some(""), radeon), all);
    assert_eq!(kept(None, rtx_5080), all[2..]);
    assert_eq!(kept(Some(""), rtx_5080), all);
    assert_eq!(kept(None, rtx_3060), all);
    assert_eq!(kept(None, arc), all[1..]);
}

#[test]
fn retired_replacements_are_passed_over_by_name() {
    assert!(retired("3592426e3e9142d8.compute.dxil"));
    assert!(retired("b58eb3ca6ee46427.compute.views"));
    assert!(retired("0873f80dd84a3c5c.compute.interface"));
    assert!(!retired("3592426e3e9142d8.pixel.dxil"));
    assert!(!retired("aeb93e0888250bd3.compute.dxil"));
    assert!(!retired("3592426e3e9142d8"));
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders");
    for folder in ["replace", "replace-dxil"] {
        for entry in source.join(folder).read_dir().unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!retired(&name), "{folder}/{name} is retired and no longer shipped");
        }
    }
}

#[test]
fn the_fog_switch_withdraws_both_programs_and_their_lists() {
    use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
    let dir = Path::new("no-such-folder");
    let all: Vec<PathBuf> = FOG_PROGRAMS
        .iter()
        .flat_map(|hash| ["dxil", "cbvs", "srvs", "tsrvs", "tuavs"].map(|kind| dir.join(format!("{hash}.compute.{kind}"))))
        .chain([dir.join("0e64f14fae060d04.compute.dxil")])
        .collect();
    let cases = [
        (NVIDIA, None, all.len()),
        (INTEL, None, 1),
        (AMD, None, 1),
        (NVIDIA, Some("1"), all.len()),
        (INTEL, Some("1"), all.len()),
        (AMD, Some("1"), all.len()),
        (NVIDIA, Some(" 0 "), 1),
        (INTEL, Some("0"), 1),
        (AMD, Some("0"), 1),
    ];
    for (vendor, value, kept) in cases {
        let mut paths = all.clone();
        let asked = |name: &str| (name == FOG_SWITCH).then_some(value).flatten().map(str::to_owned);
        let withdrawn = select_forms_for(dir, &mut paths, asked, (vendor, 0));
        assert_eq!((paths.len(), withdrawn), (kept, all.len() - kept), "{vendor:#06x} {value:?}");
    }
}
