// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use coroq_hle::modules::graphics::d3d12x::shader_replace;
use coroq_shader::emit::host::offline::Offline;
use coroq_shader::emit::host::stub_ps;
use coroq_shader::emit::{self, AmdProfile, HostShader, ROOT_SIGNATURE_DWORDS, Vendor};
use coroq_shader::{Container, FourCC, ShaderError};

use super::{Tally, lock};

const WHOLE: Duration = Duration::from_secs(60 * 60 * 24);

pub(super) struct Maker {
    compiler: Offline,
    chip: String,
    pixel: HostShader,
    folder: PathBuf,
    part: String,
    done: HashSet<String>,
    table: Mutex<File>,
    began: Instant,
    limit: Duration,
    left: AtomicUsize,
    code: Option<PathBuf>,
    ours: bool,
}

fn given(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

fn features(dxil: &[u8]) -> u64 {
    let container = Container::parse(dxil).ok();
    let part = container.as_ref().and_then(|c| c.part(FourCC::SFI0));
    part.and_then(|part| part.data.first_chunk()).map_or(0, |&asked| u64::from_le_bytes(asked))
}

fn title(bytes: &[u8]) -> Result<HostShader, ShaderError> {
    let shader = emit::translate(bytes)?;
    if shader.root_dwords() <= ROOT_SIGNATURE_DWORDS { Ok(shader) } else { emit::with_promotions_off(|| emit::translate(bytes)) }
}

fn ours(hash: &str, bytes: &[u8]) -> Result<Option<HostShader>, ShaderError> {
    let mut shader = emit::with_lists_only(|| emit::translate(bytes))?;
    let stage = shader_replace::stage_name(shader.stage);
    let file = stage.and_then(|stage| shader_replace::apply(hash, stage, &mut shader));
    Ok(file.map(|_| shader))
}

pub(super) fn open() -> Result<Option<Maker>> {
    let Some(plugin) = given("COROQ_OFFLINE_PLUGIN") else { return Ok(None) };
    let compiler = given("COROQ_OFFLINE_COMPILER").context("COROQ_OFFLINE_COMPILER: the path of D3D12StateObjectCompiler.dll")?;
    let Ok(family) = std::env::var("COROQ_OFFLINE_FAMILY") else {
        let names = Offline::families(&compiler, &plugin).map_err(anyhow::Error::msg)?;
        bail!("COROQ_OFFLINE_FAMILY: one of {}", names.join(" "));
    };
    if std::env::var_os("COROQ_OFFLINE_NO_RAYS").is_some_and(|value| value == "1") {
        emit::set_host_queries(false);
        emit::set_amd_profile(AmdProfile::default().with_rdna(emit::host_vendor() == Vendor::Amd));
    }
    let folder = given("COROQ_OFFLINE_OUT").context("COROQ_OFFLINE_OUT: the folder of the results")?;
    std::fs::create_dir_all(&folder)?;
    let part = std::env::var("COROQ_OFFLINE_PART").unwrap_or_default();
    let chip = family.replace(':', "_");
    let table = folder.join(format!("{chip}{part}.tsv"));
    let done = std::fs::read_to_string(&table).unwrap_or_default();
    let done = done.lines().filter_map(|line| line.split('\t').next()).map(str::to_owned).collect();
    let database = folder.join(format!("{chip}{part}.psdb"));
    let limit = std::env::var("COROQ_OFFLINE_SECONDS").ok().and_then(|s| s.trim().parse().ok());
    Ok(Some(Maker {
        compiler: Offline::open(&compiler, &plugin, &family, &database).map_err(anyhow::Error::msg)?,
        chip,
        pixel: stub_ps(),
        folder,
        part: if part.is_empty() { "now".to_owned() } else { format!("{}.now", part.trim_start_matches('-')) },
        done,
        table: Mutex::new(OpenOptions::new().create(true).append(true).open(&table)?),
        began: Instant::now(),
        limit: limit.map_or(WHOLE, Duration::from_secs),
        left: AtomicUsize::new(0),
        code: given("COROQ_OFFLINE_CODE"),
        ours: std::env::var_os("COROQ_OFFLINE_REPLACED").is_some_and(|value| value == "1"),
    }))
}

impl Maker {
    pub(super) fn print(&self) {
        let left = self.left.load(Ordering::Relaxed);
        if left > 0 {
            println!("stopped at the time limit: {left} programs left, run it again to go on");
        }
    }

    pub(super) fn check(&self, bytes: &[u8], hash: &str, site: &dyn Fn() -> String, t: &mut Tally) {
        if self.done.contains(hash) {
            return;
        }
        if self.began.elapsed() > self.limit {
            self.left.fetch_add(1, Ordering::Relaxed);
            return;
        }
        emit::take_fired();
        let shader = match if self.ours { ours(hash, bytes) } else { title(bytes).map(Some) } {
            Ok(Some(shader)) => shader,
            Ok(None) => return,
            Err(error) => return t.fail(format!("emit: {error}"), site),
        };
        let mark = self.folder.join(format!("{hash}.{}.{}", self.chip, self.part));
        let _ = std::fs::write(&mark, "");
        let made = self.compiler.compile(hash, &shader, &self.pixel);
        let _ = std::fs::remove_file(&mark);
        let (time, size, what) = match &made {
            Ok(made) => (made.time.as_millis().to_string(), made.code.len().to_string(), "made"),
            Err(why) => (String::new(), String::new(), why.as_str()),
        };
        let (stage, from, asked) = (shader.stage, shader.dxil.len(), features(&shader.dxil));
        let line = format!("{hash}\t{stage:?}\t{time}\t{from}\t{size}\t{what}\t{asked:x}");
        let _ = writeln!(lock(&self.table), "{line}");
        if let (Some(folder), Ok(made)) = (&self.code, &made) {
            let _ = std::fs::create_dir_all(folder);
            let _ = std::fs::write(folder.join(format!("{hash}.{}.code", self.chip)), &made.code);
        }
        match made {
            Ok(_) => t.pipelines += 1,
            Err(why) => t.fail(format!("{}: {why}", self.chip), site),
        }
    }
}
