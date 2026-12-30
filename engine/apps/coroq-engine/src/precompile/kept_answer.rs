// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use coroq_base::logging::PRECOMPILE;
use coroq_base::store::file_stamp;
use coroq_hle::modules::graphics::d3d12x::offline;

const SWITCH: &str = "COROQ_CHECK_ANSWER_KEPT";
const HEAD: &str = "coroq-check 1";
const END: &str = "end";
const NAME: &str = "check-answer";
const LIST: &str = "created-pipelines.bin";
const LIST_HEAD: u64 = 8;
const MARK: &str = "precompile-complete.txt";
const JOURNALS: &str = "warm-contexts";
const WINDOWS_CACHE: &str = "windows-cache-";

const BESIDES: &[&str] = &[
    "COROQ_ANTILAG2",
    "COROQ_CHECK_SAID",
    "COROQ_DLSS_FG_RTX2030",
    "COROQ_DLSS_PATH",
    "COROQ_DLSS_ROUTE_*",
    "COROQ_F10_EXPAND",
    "COROQ_FSR_PATH",
    "COROQ_LANGUAGE",
    "COROQ_LAUNCHER*",
    "COROQ_LIVE_FILE",
    "COROQ_LOG_DIR",
    "COROQ_MFG_UNLOCKER*",
    "COROQ_MIP_TIMING",
    "COROQ_NOTICES",
    "COROQ_NOTICE_FILE",
    "COROQ_REDUCE_TRANSPARENCY",
    "COROQ_SESSION_DIR",
    "COROQ_XELL",
];

static VARIABLES: OnceLock<Option<Vec<String>>> = OnceLock::new();

pub(crate) fn note_variables() {
    VARIABLES.get_or_init(|| variables(std::env::vars_os()));
}

fn beside(name: &str) -> bool {
    BESIDES.iter().any(|b| b.strip_suffix('*').map_or(name == *b, |head| name.starts_with(head)))
}

fn variables(all: impl Iterator<Item = (OsString, OsString)>) -> Option<Vec<String>> {
    let mut kept = BTreeMap::new();
    for (name, value) in all {
        let name = name.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("COROQ_") && !beside(&name) {
            kept.insert(name, value.into_string().ok()?);
        }
    }
    kept.into_iter().map(|(name, value)| one_line(format!("var {name}={value}"))).collect()
}

fn one_line(line: String) -> Option<String> {
    (!line.contains(['\n', '\r'])).then_some(line)
}

fn digest(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn single(path: &Path) -> Option<String> {
    let at = path.to_str()?;
    one_line(match path.try_exists().ok()? {
        true => format!("single {} {at}", file_stamp(path)?),
        false => format!("absent {at}"),
    })
}

fn text(path: &Path) -> Option<String> {
    let at = path.to_str()?;
    one_line(match std::fs::read(path) {
        Ok(bytes) => format!("text {:016x} {at}", digest(&bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => format!("absent {at}"),
        Err(_) => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Below {
    Named,
    Timed,
}

fn folder(dir: &Path, below: Below) -> Option<Vec<String>> {
    let at = dir.to_str()?;
    let entries = match dir.read_dir() {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(vec![one_line(format!("absent {at}"))?]),
        Err(_) => return None,
    };
    let mut held = Vec::new();
    for entry in entries {
        let entry = entry.ok()?;
        let name = entry.file_name().into_string().ok()?;
        if name.starts_with(NAME) {
            continue;
        }
        held.push(one_line(match (entry.file_type().ok()?.is_dir(), below) {
            (true, Below::Named) => format!("sub {name}"),
            (true, Below::Timed) => format!("sub {} {name}", file_stamp(&entry.path())?.split_once('-')?.1),
            (false, _) => format!("file {} {name}", file_stamp(&entry.path())?),
        })?);
    }
    held.sort();
    let kind = if below == Below::Timed { "tree" } else { "folder" };
    held.insert(0, one_line(format!("{kind} {at}"))?);
    Some(held)
}

fn subfolders(dir: &Path) -> Option<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in dir.read_dir().ok()? {
        let entry = entry.ok()?;
        if entry.file_type().ok()?.is_dir() {
            found.push(entry.path());
        }
    }
    found.sort();
    Some(found)
}

fn has_records(pipelines: &Path) -> bool {
    std::fs::metadata(pipelines.join(LIST)).is_ok_and(|m| m.len() > LIST_HEAD)
}

fn settled(state: &[String]) -> Vec<String> {
    let mut journals = false;
    let mut lines = Vec::with_capacity(state.len());
    for line in state {
        if let Some(path) = line.strip_prefix("folder ").or_else(|| line.strip_prefix("tree ")) {
            journals = Path::new(path).file_name().is_some_and(|name| name == JOURNALS);
        }
        let file = line.strip_prefix("file ").and_then(|rest| rest.split_once(' '));
        lines.push(match file {
            Some((_, name)) if name == MARK || name.starts_with(WINDOWS_CACHE) => continue,
            Some((stamp, name)) if journals => {
                format!("file {} {name}", stamp.split_once('-').map_or(stamp, |(length, _)| length))
            }
            _ => line.clone(),
        });
    }
    lines
}

pub(super) struct Sources {
    pub(super) pipelines: PathBuf,
    pub(super) shared: Option<PathBuf>,
    pub(super) console: &'static str,
    pub(super) manifest: Option<PathBuf>,
    pub(super) scope: offline::Scope,
}

struct Around {
    engine: PathBuf,
    settings: PathBuf,
    game: PathBuf,
    variables: Vec<String>,
    cards: fn() -> Option<Vec<String>>,
    pc: Option<String>,
}

pub(super) struct Asked {
    from: Sources,
    around: Around,
    first: Vec<String>,
    pub(super) least: Option<(u64, PathBuf)>,
}

impl Asked {
    pub(super) fn before(from: Sources) -> Option<Asked> {
        if std::env::var_os(SWITCH).is_some_and(|v| v == "0") {
            return None;
        }
        let around = Around {
            engine: std::env::current_exe().ok()?,
            settings: std::env::var_os("COROQ_GRAPHICS_FILE").filter(|v| !v.is_empty())?.into(),
            game: coroq_base::Config::load().ok()?.game_dir?,
            variables: VARIABLES.get()?.clone()?,
            cards: offline::cards_present,
            pc: coroq_hle::platform::processors::few_cores::this_pc(),
        };
        Self::of(from, around)
    }

    fn of(from: Sources, around: Around) -> Option<Asked> {
        let first = state(&from, &around)?;
        Some(Asked { from, around, first, least: None })
    }

    fn place(&self) -> PathBuf {
        let of = match self.from.scope {
            offline::Scope::Complete => String::new(),
            part => format!("-{}", part.word()),
        };
        self.from.pipelines.join(format!("{NAME}{of}.txt"))
    }

    fn with(&self, answer: &str) -> Option<String> {
        let mut said = state(&self.from, &self.around).filter(|now| settled(now) == settled(&self.first))?;
        if let Some((bytes, path)) = &self.least {
            said.push(one_line(format!("least {bytes} {}", path.to_str()?))?);
        }
        said.extend(answer.lines().map(|line| format!("answer {line}")));
        said.push(END.to_owned());
        said.push(String::new());
        Some(said.join("\n"))
    }

    pub(super) fn keep(&self, answer: &str) {
        let Some(said) = self.with(answer) else {
            tracing::info!(target: PRECOMPILE, "precompile: what this check read changed meanwhile: its answer is not kept for the next start");
            return;
        };
        let place = self.place();
        let beside = place.with_extension(format!("{}.tmp", std::process::id()));
        if let Err(error) = std::fs::write(&beside, said).and_then(|()| std::fs::rename(&beside, &place)) {
            let _ = std::fs::remove_file(&beside);
            tracing::info!(target: PRECOMPILE, %error, "precompile: the answer of this check is not kept for the next start");
        }
    }
}

fn state(from: &Sources, around: &Around) -> Option<Vec<String>> {
    if !has_records(&from.pipelines) {
        return None;
    }
    let mut lines = vec![HEAD.to_owned(), format!("console {}", from.console)];
    lines.push(match &from.manifest {
        Some(path) => one_line(format!("manifest {}", path.to_str()?))?,
        None => "manifest".to_owned(),
    });
    lines.push(format!("besides {}", BESIDES.join(" ")));
    lines.extend(around.variables.iter().cloned());
    lines.push(format!("cards {}", (around.cards)()?.join(" ")));
    lines.push(format!("pc {}", around.pc.as_ref()?));
    let engine = &around.engine;
    let beside_engine = engine.parent()?;
    lines.push(one_line(format!("engine {} {}", file_stamp(engine)?, engine.to_str()?))?);
    for name in ["build.json", "engine-switches.txt", "shader-generation.txt"] {
        lines.push(single(&beside_engine.join(name))?);
    }
    let config = coroq_base::manifest::find_title_manifest(&around.game)?;
    lines.push(single(&config)?);
    let title = std::fs::read_to_string(&config).ok()?;
    lines.push(single(&around.game.join(super::shipped::title_executable(&title)?))?);
    lines.push(text(&around.settings)?);
    for name in ["manifest", "shader-replace", "D3D12"] {
        lines.extend(folder(&beside_engine.join(name), Below::Named)?);
    }
    let consoles = from.pipelines.parent()?;
    lines.extend(folder(consoles, Below::Named)?);
    for console in subfolders(consoles)? {
        lines.extend(folder(&console, Below::Named)?);
        lines.extend(folder(&console.join(JOURNALS), Below::Named)?);
    }
    if let Some(shared) = &from.shared {
        lines.extend(folder(shared, Below::Named)?);
        for name in [coroq_base::store::BLOBS, coroq_base::store::TRANSLATIONS] {
            lines.extend(folder(&shared.join(name), Below::Timed)?);
        }
    }
    Some(lines)
}

#[cfg(test)]
mod tests;
