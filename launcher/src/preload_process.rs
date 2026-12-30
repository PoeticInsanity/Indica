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
use crate::preload::{Frame, Progress, Stage, Window, needed_only};

#[cfg(test)]
mod count_tests;
#[cfg(test)]
mod handoff_tests;
mod kept_answer;

const FINALIZING: &str = "precompile-finalizing";
const CLOSE_HOLD: Duration = Duration::from_millis(380);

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

/// The number of buildable jobs to show in the preparation window, or `None` when there is no
/// work to show (cached/kept answer, a zero count, an unsupported/failed check, or needed-only
/// scope without the needed marker). Such starts proceed straight to the launch.
fn window_total(bytes: &[u8], success: bool, needed_only: bool) -> Option<u32> {
    if needed_only && !says_needed(bytes) {
        return None;
    }
    success.then(|| needed(bytes)).flatten().filter(|&v| v > 0)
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
    let Some(total) = window_total(&bytes, status.success(), false) else {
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
        window.run(|pressed| {
            let frame = tick(pressed)?;
            if frame.stage == Stage::Skipping {
                passed = true;
            }
            if frame.progress.done != shown {
                shown = frame.progress.done;
                crate::native::journal_state(&format!(
                    "preparing {} {}",
                    frame.progress.done, frame.progress.total
                ));
            }
            Ok(frame)
        })
    });
    if std::env::var_os("COROQ_LAUNCHER_UI").is_some_and(|v| v == "1")
        && std::env::var_os("COROQ_LAUNCHER_DIAGNOSTICS").is_none_or(|v| v != "0")
        && let Some(home) = crate::preload::portable::appdata()
    {
        record_precompile(std::path::Path::new(&home), &result, total);
    }
    result.map(|made| ended(made, passed))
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

enum Said {
    Count(Progress),
    Held(bool),
}

impl Said {
    fn parse(line: &str) -> Option<Self> {
        match line.trim() {
            "precompile-held 1" => Some(Said::Held(true)),
            "precompile-held 0" => Some(Said::Held(false)),
            line => Progress::parse(line).map(Said::Count),
        }
    }

    #[allow(dead_code)]
    fn apply(self, value: &mut Progress) {
        *value = match self {
            Said::Count(now) => Progress { held: value.held, ..now },
            Said::Held(held) => Progress { held, ..*value },
        };
    }
}

enum Update {
    Progress(Progress),
    Held(bool),
    Finalizing,
}

/// Pure state of the preparation window: Building -> (Skipping | Finalizing | Failed).
/// Skip is accepted only while buildable jobs remain and the child is alive. Once every buildable
/// job is made (or the engine says it is finalizing), the window shows Finalizing with no button
/// and closes automatically after the child exits. A genuine failure requires an explicit
/// Continue press; nothing else closes it.
#[derive(Debug)]
struct Handoff {
    value: Progress,
    finalizing_marked: bool,
    skipped: bool,
    skip_requested: bool,
    exit: Option<(bool, Instant)>,
    failed_shown: bool,
    closed: bool,
}

impl Handoff {
    fn new(total: u32) -> Self {
        Self {
            value: Progress { done: 0, total, failed: 0, held: false },
            finalizing_marked: false,
            skipped: false,
            skip_requested: false,
            exit: None,
            failed_shown: false,
            closed: false,
        }
    }

    fn value(&self) -> Progress {
        self.value
    }

    fn exit(&self) -> Option<(bool, Instant)> {
        self.exit
    }

    fn progress(&mut self, mut value: Progress) {
        if self.exit.is_none() {
            value.held = self.value.held;
            self.value = value;
        }
    }

    fn held(&mut self, held: bool) {
        if self.exit.is_none() {
            self.value.held = held;
        }
    }

    fn finalizing(&mut self) {
        if self.exit.is_none() {
            self.finalizing_marked = true;
        }
    }

    fn exited(&mut self, success: bool, now: Instant) {
        if self.exit.is_none() {
            self.exit = Some((success, now));
            self.value.held = false;
        }
    }

    fn take_skip(&mut self) -> bool {
        std::mem::take(&mut self.skip_requested)
    }

    fn building_done(&self) -> bool {
        self.finalizing_marked
            || (self.value.total > 0 && self.value.done >= self.value.total && self.value.failed == 0)
    }

    fn failed(&self) -> bool {
        !self.skipped && self.exit.is_some_and(|(success, _)| !success || self.value.failed > 0)
    }

    fn step(&mut self, pressed: bool, now: Instant) -> Frame {
        if self.closed {
            let stage = if self.failed() {
                Stage::Failed
            } else if self.skipped {
                Stage::Skipping
            } else {
                Stage::Finalizing
            };
            return Frame { progress: self.value, stage, close: true };
        }
        if pressed && self.exit.is_none() && !self.skipped && !self.building_done() {
            self.skipped = true;
            self.skip_requested = true;
        }
        let stage = if self.exit.is_some() && self.failed() {
            Stage::Failed
        } else if self.skipped {
            Stage::Skipping
        } else if self.exit.is_some() || self.building_done() {
            Stage::Finalizing
        } else {
            Stage::Preparing
        };
        let close = match stage {
            Stage::Failed => {
                let go = pressed && self.failed_shown;
                self.failed_shown = true;
                go
            }
            Stage::Skipping => {
                self.failed_shown = false;
                self.exit.is_some_and(|(_, at)| {
                    now.checked_duration_since(at).unwrap_or_default() >= CLOSE_HOLD
                })
            }
            Stage::Finalizing => {
                self.failed_shown = false;
                self.exit.is_some_and(|(success, at)| {
                    success && now.checked_duration_since(at).unwrap_or_default() >= CLOSE_HOLD
                })
            }
            Stage::Preparing => {
                self.failed_shown = false;
                false
            }
        };
        if close {
            self.closed = true;
        }
        Frame { progress: self.value, stage, close }
    }
}

type Tick<'a> = dyn FnMut(bool) -> Result<Frame> + 'a;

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
            if line.trim() == FINALIZING {
                let _ = tx.send(Update::Finalizing);
            } else if let Some(said) = Said::parse(&line) {
                let _ = tx.send(match said {
                    Said::Count(value) => Update::Progress(value),
                    Said::Held(held) => Update::Held(held),
                });
            }
        }
    });
    let mut handoff = Handoff::new(total);
    let shown = show(&mut |pressed| {
        let read_all = reader.is_finished();
        for update in rx.try_iter() {
            match update {
                Update::Progress(value) => handoff.progress(value),
                Update::Held(held) => handoff.held(held),
                Update::Finalizing => handoff.finalizing(),
            }
        }
        if read_all && handoff.exit().is_none() {
            if let Some(status) = child.try_wait()? {
                handoff.exited(status.success(), Instant::now());
            }
        }
        let frame = handoff.step(pressed, Instant::now());
        if handoff.take_skip() {
            input.take();
        }
        Ok(frame)
    });
    drop(input);
    let status = child.wait()?;
    let _ = reader.join();
    shown?;
    anyhow::ensure!(status.success(), "{}", tf("cliPreloadExit", &[&status]));
    Ok(handoff.value())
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
        let progress = Progress { done: 3, total: 5, failed: 1, held: false };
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
