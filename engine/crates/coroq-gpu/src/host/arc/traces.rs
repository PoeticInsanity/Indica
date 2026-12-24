// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::diag::unclean_end;
use crate::host::vendor_profile::INTEL;

const MARK: &str = "arc-traces.next";

const VERSION: &str = env!("CARGO_PKG_VERSION");

const LOST: &str = "a session lost the card";

const STOPPED: &str = "a session was stopped by a fault in the card's driver";

const FROZE: &str = "a session stopped answering";

const NO_REPORT: &str = "a session ended without its clean exit and without a report";

const WINDOWS: [&str; 10] = [
    "ntdll.dll", "kernelbase.dll", "kernel32.dll", "ucrtbase.dll", "vcruntime140.dll", "vcruntime140_1.dll",
    "msvcp140.dll", "win32u.dll", "d3d12.dll", "d3d12core.dll",
];

pub(crate) fn again(vendor: u32) -> bool {
    static AGAIN: OnceLock<bool> = OnceLock::new();
    vendor == INTEL
        && *AGAIN.get_or_init(|| {
            let why = coroq_base::logging::log_dir().and_then(|dir| kept(dir, VERSION, unclean_end::left()));
            if let Some(why) = &why {
                tracing::warn!(
                    target: "coroq_gpu::host",
                    "Arc: {why} with Indica {VERSION}. Until the next version of Indica, each command is traced on this \
                     card and the title's own threads record its lists ({MARK} beside this log keeps it so; \
                     COROQ_ARC_DRED=0: no longer)"
                );
            }
            why.is_some()
        })
}

pub(crate) fn after_a_loss(dir: &Path, vendor: u32) {
    if vendor == INTEL {
        leave(dir, VERSION, LOST);
    }
}

fn kept(dir: &Path, version: &str, left: Option<&str>) -> Option<String> {
    let path = dir.join(MARK);
    if let Ok(text) = std::fs::read(&path) {
        let text = String::from_utf8_lossy(&text);
        match read(&text) {
            Some((of, _)) if of != version => {
                let _ = std::fs::remove_file(&path);
                tracing::info!(
                    target: "coroq_gpu::host",
                    "Arc: the traces that Indica {of} had put back on this card are left out with Indica {version}"
                );
            }
            Some((_, why)) => return Some(why.to_owned()),
            None => {
                leave(dir, version, LOST);
                return Some(LOST.to_owned());
            }
        }
    }
    let why = ended_by_the_driver(dir, version, left?)?;
    leave(dir, version, why);
    Some(why.to_owned())
}

fn read(mark: &str) -> Option<(&str, &str)> {
    let (version, why) = mark.trim().strip_prefix("coroq ")?.split_once(": ")?;
    Some((version, why))
}

fn leave(dir: &Path, version: &str, why: &str) {
    if let Err(e) = std::fs::write(dir.join(MARK), format!("coroq {version}: {why}\n")) {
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
