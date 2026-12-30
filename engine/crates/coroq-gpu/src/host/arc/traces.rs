// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::diag::unclean_end;
use crate::host::vendor_profile::INTEL;

const MARK: &str = "arc-traces.next";

const VERSION: &str = env!("CARGO_PKG_VERSION");

const LOST: &str = "a session lost the card";

const STOPPED: &str = "a session was stopped by a fault in the card's driver";

const FROZE: &str = "a session stopped answering";

const NO_REPORT: &str = "a session ended without its clean exit and without a report";

const LEFT_FOR_LATER: [&str; 3] = ["COROQ_ARC_DRED", "COROQ_D3D12_DRED", "COROQ_AFTER_LOSS"];

const SINCE: &str = ", traced since";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Traces {
    Now,
    Preparing,
    Later,
    Before,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Game,
    Preparation,
    Later,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    why: String,
    traces: Traces,
}

const WINDOWS: [&str; 10] = [
    "ntdll.dll", "kernelbase.dll", "kernel32.dll", "ucrtbase.dll", "vcruntime140.dll", "vcruntime140_1.dll",
    "msvcp140.dll", "win32u.dll", "d3d12.dll", "d3d12core.dll",
];

static KEPT: OnceLock<Option<Kept>> = OnceLock::new();

static TITLE_RECORDS: AtomicBool = AtomicBool::new(false);

pub(crate) fn again(vendor: u32) -> bool {
    vendor == INTEL && found().is_some_and(|kept| matches!(kept.traces, Traces::Now | Traces::Preparing))
}

pub(crate) fn look(vendor: u32) {
    if vendor == INTEL {
        found();
    }
}

pub(crate) fn title_records() -> bool {
    TITLE_RECORDS.load(Relaxed)
}

fn found() -> Option<&'static Kept> {
    KEPT.get_or_init(|| {
        let set = |switch: &str, to: &str| std::env::var(switch).is_ok_and(|v| v.trim() == to);
        let turn = match () {
            _ if LEFT_FOR_LATER.iter().any(|switch| set(switch, "0")) => Turn::Later,
            _ if coroq_base::logging::title_log_dir().is_none() => Turn::Preparation,
            _ => Turn::Game,
        };
        let kept = coroq_base::logging::log_dir().and_then(|dir| kept(dir, VERSION, unclean_end::left(), turn))?;
        let title = lasts(&kept.why) && !set("COROQ_DEFERRED_RECORD", "1");
        TITLE_RECORDS.store(title, Relaxed);
        match kept.traces {
            Traces::Now | Traces::Preparing => tracing::warn!(target: "coroq_gpu::host", "{}", said(&kept, title)),
            Traces::Later | Traces::Before => tracing::info!(target: "coroq_gpu::host", "{}", said(&kept, title)),
        }
        Some(kept)
    })
    .as_ref()
}

fn said(kept: &Kept, title: bool) -> String {
    let traces = match kept.traces {
        Traces::Now => {
            "In this session alone, each command is traced on this card (COROQ_ARC_DRED=1: in every session, 0: in none)"
        }
        Traces::Preparing => {
            "While the shaders are prepared, each command is traced on this card, and it will be in the next game, in that \
             one alone (COROQ_ARC_DRED=0: in none)"
        }
        Traces::Later => {
            "The one session that traces each command on this card is left for later (COROQ_ARC_DRED=0, COROQ_D3D12_DRED=0 \
             or COROQ_AFTER_LOSS=0)"
        }
        Traces::Before => "One session was traced since, and the traces are off again (COROQ_ARC_DRED=1: in every session)",
    };
    let lists = match (title, kept.traces) {
        (true, _) => {
            ". Until the next version of Indica, the title's own threads record its lists, traced or not \
             (COROQ_DEFERRED_RECORD=1: the engine's)"
        }
        (false, Traces::Now | Traces::Preparing) => ", and the title's own threads record its lists",
        (false, _) => "",
    };
    format!("Arc: {} with Indica {VERSION}. {traces}{lists}", kept.why)
}

fn lasts(why: &str) -> bool {
    why != NO_REPORT
}

pub(crate) fn after_a_loss(dir: &Path, vendor: u32) {
    if vendor == INTEL {
        leave(dir, VERSION, LOST, false);
    }
}

fn kept(dir: &Path, version: &str, left: Option<&str>, turn: Turn) -> Option<Kept> {
    let path = dir.join(MARK);
    let mut mark = None;
    if let Ok(text) = std::fs::read(&path) {
        let text = String::from_utf8_lossy(&text);
        match read(&text) {
            Some((of, ..)) if of != version => {
                let _ = std::fs::remove_file(&path);
                tracing::info!(
                    target: "coroq_gpu::host",
                    "Arc: what Indica {of} did after a session that ended badly on this card is left out with Indica {version}"
                );
            }
            Some((_, why, since)) => mark = Some((why.to_owned(), since)),
            None => mark = Some((LOST.to_owned(), false)),
        }
    }
    if mark.as_ref().is_none_or(|(why, since)| *since || !lasts(why))
        && let Some(why) = left.and_then(|left| ended_by_the_driver(dir, version, left))
        && (mark.is_none() || lasts(why))
    {
        mark = Some((why.to_owned(), false));
    }
    let (why, since) = mark?;
    let traces = match (since, turn) {
        (true, _) => Traces::Before,
        (false, Turn::Later) => Traces::Later,
        (false, Turn::Preparation) => Traces::Preparing,
        (false, Turn::Game) => Traces::Now,
    };
    if traces != Traces::Before {
        leave(dir, version, &why, traces == Traces::Now);
    }
    Some(Kept { why, traces })
}

fn read(mark: &str) -> Option<(&str, &str, bool)> {
    let (version, why) = mark.trim().strip_prefix("coroq ")?.split_once(": ")?;
    let before = why.strip_suffix(SINCE);
    Some((version, before.unwrap_or(why), before.is_some()))
}

fn leave(dir: &Path, version: &str, why: &str, since: bool) {
    let since = if since { SINCE } else { "" };
    if let Err(e) = std::fs::write(dir.join(MARK), format!("coroq {version}: {why}{since}\n")) {
        tracing::warn!(
            target: "coroq_gpu::host",
            error = %e,
            "Arc: {MARK} was not written; the next session will not trace the card's commands"
        );
    }
}

fn ended_by_the_driver(dir: &Path, version: &str, left: &str) -> Option<&'static str> {
    let (began, of) = unclean_end::read(left)?;
    if of != version {
        return None;
    }
    let Some(report) = report_since(dir, UNIX_EPOCH.checked_add(Duration::from_secs(began))?) else {
        return Some(NO_REPORT);
    };
    let report = std::fs::read(report).ok()?;
    blamed(&String::from_utf8_lossy(&report))
}

fn report_since(dir: &Path, began: SystemTime) -> Option<PathBuf> {
    let report = |name: &str| name.starts_with("crash-") && name.ends_with(".txt");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|file| file.file_name().to_str().is_some_and(report))
        .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path())))
        .filter(|(written, _)| *written >= began)
        .max()
        .map(|(_, path)| path)
}

fn blamed(report: &str) -> Option<&'static str> {
    match report.lines().find_map(|line| line.strip_prefix("cause: "))?.trim() {
        "device-removed" => Some(LOST),
        "hang" => Some(FROZE),
        "crash" => in_the_driver(report).then_some(STOPPED),
        _ => None,
    }
}

fn in_the_driver(report: &str) -> bool {
    report
        .lines()
        .skip_while(|line| !line.starts_with("backtrace:"))
        .skip(1)
        .map_while(|line| line.trim_start().strip_prefix('#')?.split_once(' '))
        .filter_map(|(_, place)| place.trim_start().split_once('+'))
        .map(|(module, _)| module.to_ascii_lowercase())
        .find(|module| !WINDOWS.contains(&module.as_str()))
        .is_some_and(|module| module.starts_with("igd") || module.starts_with("igc"))
}

#[cfg(test)]
mod tests;
