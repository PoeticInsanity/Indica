// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::engine_process::{self, Child};
use anyhow::Result;
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Read};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{sync::mpsc, thread};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::preload::visual::tf;
use crate::preload::{Progress, Window, needed_only};

#[cfg(test)]
mod count_tests;
mod kept_answer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Checked {
    Skipped,
    Kept,
    Read,
    Made,
    Passed,
}

impl Checked {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Checked::Skipped => "skipped",
            Checked::Kept => "kept",
            Checked::Read => "read",
            Checked::Made => "made",
            Checked::Passed => "passed",
        }
    }
}

fn needed(bytes: &[u8]) -> Option<u32> {
    std::str::from_utf8(bytes).ok()?.lines().find_map(|line| {
        line.trim()
            .strip_prefix("precompile-check ")?
            .trim()
            .parse()
            .ok()
    })
}

fn says_needed(bytes: &[u8]) -> bool {
    String::from_utf8_lossy(bytes).lines().any(|line| line.trim().starts_with("precompile scope needed "))
}

fn skipped(get: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    get("COROQ_PIPELINE_PRECOMPILE").is_some_and(|v| v == "0")
        || get("COROQ_SKIP_PRELOAD").is_some_and(|v| v == "1")
}

pub(crate) fn before_play(configure: &impl Fn() -> Result<Command>, extra: &[&str]) -> Result<Checked> {
    if skipped(|key| std::env::var_os(key)) {
        return Ok(Checked::Skipped);
    }
    kept_apart(|| prepare(configure, extra))
}

fn kept_apart<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("the preparation window failed")))
}

fn prepare(configure: &impl Fn() -> Result<Command>, extra: &[&str]) -> Result<Checked> {
    let mut check = configure()?;
    check.args(["precompile", "--check"]).args(extra);
    if kept_answer::stands(&check) {
        return Ok(Checked::Kept);
    }
    let mut check = worker(check)?;
    drop(check.input);
    let mut bytes = Vec::new();
    check.output.read_to_end(&mut bytes)?;
    let status = check.child.wait()?;
    if needed_only() && !says_needed(&bytes) {
        return Ok(Checked::Skipped);
    }
    let Some(total) = status
        .success()
        .then(|| needed(&bytes))
        .flatten()
        .filter(|&v| v > 0)
    else {
        return Ok(Checked::Read);
    };
    let mut window = Window::open()?;
    let mut command = configure()?;
    command.arg("precompile").args(extra);
    let child = worker(command)?;
    crate::native::journal_state(&format!("preparing 0 {total}"));
    let mut shown = 0;
    let mut passed = false;
    let result = follow(child, total, |tick| {
        window.run(|skip| {
            passed |= skip;
            let (progress, close) = tick(skip)?;
            if progress.done != shown {
                shown = progress.done;
                crate::native::journal_state(&format!(
                    "preparing {} {}",
                    progress.done, progress.total
                ));
            }
            Ok((progress, close))
        })
    });
    if std::env::var_os("COROQ_LAUNCHER_UI").is_some_and(|v| v == "1")
        && std::env::var_os("COROQ_LAUNCHER_DIAGNOSTICS").is_none_or(|v| v != "0")
        && let Some(home) = std::env::var_os("APPDATA")
    {
        record_precompile(std::path::Path::new(&home), &result, total);
    }
    result.map(|_| Checked::Made)
}

fn record_precompile(home: &std::path::Path, result: &anyhow::Result<Progress>, total: u32) {
    let path = home.join("Indica").join("precompile.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::remove_file(&path);
    if let Ok(mut file) = std::fs::File::options()
        .create_new(true)
        .write(true)
        .open(&path)
    {
        use std::io::Write;
        match result {
            Ok(p) => {
                let _ = writeln!(
                    file,
                    "precompile done={} total={} failed={}",
                    p.done, p.total, p.failed
                );
            }
            Err(_) => {
                let _ = writeln!(file, "precompile total={total} exit=failed");
            }
        }
    }
    result.map(|made| ended(made, passed))
}

fn ended(made: Progress, passed: bool) -> Checked {
    if passed && made.done < made.total { Checked::Passed } else { Checked::Made }
}

struct Worker {
    child: Child,
    input: PipeWriter,
    output: PipeReader,
}

fn worker(mut command: Command) -> std::io::Result<Worker> {
    let (stdin, input) = std::io::pipe()?;
    let (output, stdout) = std::io::pipe()?;
    let stderr = std::fs::File::create("NUL")?;
    let child =
        engine_process::spawn(&mut command, [&stdin, &stdout, &stderr], CREATE_NO_WINDOW.0)?;
    Ok(Worker {
        child,
        input,
        output,
    })
}

type Tick<'a> = dyn FnMut(bool) -> Result<(Progress, bool)> + 'a;

fn follow(
    worker: Worker,
    total: u32,
    show: impl FnOnce(&mut Tick<'_>) -> Result<()>,
) -> Result<Progress> {
    let Worker {
        mut child,
        input,
        output,
    } = worker;
    let mut input = Some(input);
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Some(value) = Progress::parse(&line) {
                let _ = tx.send(value);
            }
        }
    });
    let mut value = Progress {
        done: 0,
        total,
        failed: 0,
    };
    let mut finished = None;
    let shown = show(&mut |skip| {
        if skip {
            input.take();
        }
        let read_all = reader.is_finished();
        for update in rx.try_iter() {
            value = update;
        }
        if finished.is_none() && read_all && child.try_wait()?.is_some() {
            finished = Some(Instant::now());
        }
        let close = finished.is_some_and(|t| skip || t.elapsed() > Duration::from_millis(380));
        Ok((value, close))
    });
    drop(input);
    let status = child.wait()?;
    let _ = reader.join();
    shown?;
    anyhow::ensure!(status.success(), "{}", tf("cliPreloadExit", &[&status]));
    Ok(rx.try_iter().last().unwrap_or(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_of_the_window_does_not_stop_the_launch() {
        assert!(kept_apart(|| Ok(())).is_ok());
        assert_eq!(kept_apart::<()>(|| anyhow::bail!("no window")).unwrap_err().to_string(), "no window");
        assert!(kept_apart::<()>(|| panic!("a text is missing")).is_err());
    }

    #[test]
    fn the_precompile_log_stays_in_indica_and_never_touches_legacy_folders() {
        let root = std::env::temp_dir().join(format!("indica-precompile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            std::fs::create_dir_all(&root.join(legacy)).unwrap();
            std::fs::write(root.join(legacy).join("precompile.log"), b"legacy").unwrap();
        }
        let progress = Progress { done: 3, total: 5, failed: 1 };
        record_precompile(&root, &Ok(progress), 5);
        let path = root.join("Indica").join("precompile.log");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "precompile done=3 total=5 failed=1\n");
        record_precompile(&root, &Err(anyhow::anyhow!("stopped")), 7);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "precompile total=7 exit=failed\n");
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            assert_eq!(std::fs::read(root.join(legacy).join("precompile.log")).unwrap(), b"legacy");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
