// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIDevice, IDXGIFactory1,
};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GlobalMemoryStatusEx, MEMORYSTATUSEX, RelationProcessorCore,
};
use windows::core::Interface;

const SWITCH: &str = "COROQ_CHECK_ANSWER_KEPT";
const HEAD: &str = "coroq-check 1";
const NOTHING_LEFT: &str = "answer precompile-check 0";
const END: &str = "end";
const NAME: &str = "check-answer";
const PARTS: [&str; 2] = ["essential", "needed"];
const BASIC_RENDER: (u32, u32) = (0x1414, 0x008C);

pub(super) fn stands(check: &Command) -> bool {
    let Some(asked) = Asked::of(check) else {
        return false;
    };
    if asked.variables.get(SWITCH).is_some_and(|v| v == "0") {
        return false;
    }
    asked
        .place()
        .and_then(|place| std::fs::read_to_string(place).ok())
        .is_some_and(|kept| asked.still(&kept, cards_present))
}

struct Asked {
    engine: PathBuf,
    console: String,
    manifest: String,
    variables: BTreeMap<String, OsString>,
    pc: String,
}

impl Asked {
    fn of(check: &Command) -> Option<Asked> {
        let upper = |name: &std::ffi::OsStr| name.to_string_lossy().to_ascii_uppercase();
        let mut variables: BTreeMap<String, OsString> =
            std::env::vars_os().map(|(name, value)| (upper(&name), value)).collect();
        for (name, value) in check.get_envs() {
            match value {
                Some(value) => variables.insert(upper(name), value.to_owned()),
                None => variables.remove(&upper(name)),
            };
        }
        variables.retain(|name, _| name.starts_with("COROQ_"));
        let args: Vec<&str> = check.get_args().map(|arg| arg.to_str()).collect::<Option<_>>()?;
        let after = |flag: &str| args.iter().position(|arg| *arg == flag).and_then(|at| args.get(at + 1));
        Some(Asked {
            engine: check.get_program().into(),
            console: (*after("--console")?).to_owned(),
            manifest: after("--manifest").map_or_else(String::new, |path| (*path).to_owned()),
            variables,
            pc: this_pc()?,
        })
    }

    fn place(&self) -> Option<PathBuf> {
        let cache = Path::new(self.variables.get("COROQ_CACHE_DIR")?);
        let scope = self.variables.get("COROQ_PRECOMPILE_SCOPE").map(|v| v.to_string_lossy().trim().to_owned());
        let part = scope.filter(|v| PARTS.contains(&v.as_str())).map_or_else(String::new, |v| format!("-{v}"));
        let file = format!("{NAME}{part}.txt");
        Some(cache.join("pipelines").join(&self.console).join(file))
    }

    fn still(&self, kept: &str, cards: impl FnOnce() -> Option<Vec<String>>) -> bool {
        self.compare(kept, cards).is_some()
    }

    fn compare(&self, kept: &str, cards: impl FnOnce() -> Option<Vec<String>>) -> Option<()> {
        let mut lines = kept.lines();
        same(lines.next()?, HEAD)?;
        same(lines.next()?, &format!("console {}", self.console))?;
        same_place(lines.next()?.strip_prefix("manifest")?.trim_start(), &self.manifest)?;
        let besides: Vec<&str> = lines.next()?.strip_prefix("besides ")?.split(' ').collect();
        for (name, value) in self.variables.iter().filter(|(name, _)| !beside(&besides, name)) {
            same(lines.next()?, &format!("var {name}={}", value.to_str()?))?;
        }
        same(lines.next()?, &format!("cards {}", cards()?.join(" ")))?;
        same(lines.next()?, &format!("pc {}", self.pc))?;
        let (stamp, engine) = lines.next()?.strip_prefix("engine ")?.split_once(' ')?;
        same_place(engine, self.engine.to_str()?)?;
        same(stamp, &file_stamp(&self.engine)?)?;
        loop {
            let line = lines.next()?;
            let (kind, rest) = line.split_once(' ')?;
            match kind {
                "single" | "absent" => {
                    let path = if kind == "absent" { rest } else { rest.split_once(' ')?.1 };
                    same(line, &single(Path::new(path))?)?;
                }
                "text" => same(line, &text(Path::new(rest.split_once(' ')?.1))?)?,
                "folder" | "tree" => {
                    let now = folder(Path::new(rest), kind)?;
                    same(line, now.first()?)?;
                    for one in &now[1..] {
                        same(lines.next()?, one)?;
                    }
                }
                "least" => holds(rest.split_once(' ')?)?,
                "answer" => {
                    same(line, NOTHING_LEFT)?;
                    break;
                }
                _ => return None,
            }
        }
        same(lines.find(|line| !line.starts_with("answer "))?, END)?;
        lines.next().is_none().then_some(())
    }
}

fn same(kept: &str, now: &str) -> Option<()> {
    (kept == now).then_some(())
}

fn same_place(kept: &str, now: &str) -> Option<()> {
    let plain = |path: &str| dunce::simplified(Path::new(path)).to_string_lossy().to_lowercase();
    (plain(kept) == plain(now)).then_some(())
}

fn beside(besides: &[&str], name: &str) -> bool {
    besides.iter().any(|b| b.strip_suffix('*').map_or(name == *b, |head| name.starts_with(head)))
}

fn file_stamp(path: &Path) -> Option<String> {
    let meta = path.metadata().ok()?;
    let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", meta.len(), time.as_nanos()))
}

fn holds((least, path): (&str, &str)) -> Option<()> {
    (Path::new(path).metadata().ok()?.len() >= least.parse().ok()?).then_some(())
}

fn digest(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn single(path: &Path) -> Option<String> {
    let at = path.to_str()?;
    Some(match path.try_exists().ok()? {
        true => format!("single {} {at}", file_stamp(path)?),
        false => format!("absent {at}"),
    })
}

fn text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(format!("text {:016x} {}", digest(&bytes), path.to_str()?))
}

fn folder(dir: &Path, kind: &str) -> Option<Vec<String>> {
    let mut held = Vec::new();
    for entry in dir.read_dir().ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name().into_string().ok()?;
        if name.starts_with(NAME) {
            continue;
        }
        held.push(match (entry.file_type().ok()?.is_dir(), kind == "tree") {
            (true, false) => format!("sub {name}"),
            (true, true) => format!("sub {} {name}", file_stamp(&entry.path())?.split_once('-')?.1),
            (false, _) => format!("file {} {name}", file_stamp(&entry.path())?),
        });
    }
    held.sort();
    held.insert(0, format!("{kind} {}", dir.to_str()?));
    Some(held)
}

fn this_pc() -> Option<String> {
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut memory) }.ok()?;
    let mut len = 0;
    let _ = unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len) };
    let mut words = vec![0u64; (len as usize).div_ceil(8)];
    unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, Some(words.as_mut_ptr().cast()), &mut len) }.ok()?;
    let records: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let cores = cores(records.get(..len as usize)?)?;
    Some(format!("{} {cores}", (memory.ullTotalPhys + (1 << 29)) >> 30))
}

fn cores(mut records: &[u8]) -> Option<String> {
    let mut classes = BTreeMap::<std::cmp::Reverse<u8>, usize>::new();
    while !records.is_empty() {
        let size = u32::from_le_bytes(records.get(4..8)?.try_into().ok()?) as usize;
        *classes.entry(std::cmp::Reverse(*records.get(9)?)).or_default() += 1;
        records = records.get(size.max(8)..)?;
    }
    (!classes.is_empty()).then(|| classes.values().map(usize::to_string).collect::<Vec<_>>().join("+"))
}

fn cards_present() -> Option<Vec<String>> {
    let mut cards = Vec::new();
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            let desc = adapter.GetDesc1().ok()?;
            let name = desc.Description.iter().copied().take_while(|&c| c != 0);
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
                || (desc.VendorId, desc.DeviceId) == BASIC_RENDER
                || name.eq("Microsoft Basic Render Driver".encode_utf16())
            {
                continue;
            }
            let driver = adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok()?;
            cards.push(format!(
                "{:x}-{:x}-{:x}-{:x}-{driver:x}",
                desc.VendorId, desc.DeviceId, desc.SubSysId, desc.Revision
            ));
        }
    }
    cards.sort();
    cards.dedup();
    (!cards.is_empty()).then_some(cards)
}

#[cfg(test)]
mod tests;
