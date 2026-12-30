// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{fmt, io};

use anyhow::Result;
use coroq_base::logging::PRECOMPILE;
use coroq_hle::modules::graphics::d3d12x::offline;

const CHILD_VAR: &str = "COROQ_PRECOMPILE_FIRST_BUILDS";
const ENGINE: &str = concat!(env!("CARGO_PKG_VERSION"), " ", env!("COROQ_COMMIT"));
const LIMIT: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(50);
const LEAVE: Duration = Duration::from_secs(2);
const PARENT_GONE: i32 = 4;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(super) fn is_child() -> bool {
    std::env::var_os(CHILD_VAR).is_some_and(|v| !v.is_empty())
}

pub(super) fn child() -> Result<()> {
    std::thread::Builder::new().name("the preparation's end".to_owned()).spawn(|| {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        std::process::exit(PARENT_GONE)
    })?;
    let said = offline::first_builds().map_err(anyhow::Error::msg)?;
    tracing::info!(target: PRECOMPILE, "precompile: ray tracing ahead of the game: {said}");
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum End {
    Exited(Option<i32>),
    OutOfTime,
    Stopped,
    Failed(io::ErrorKind),
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited(Some(code)) => write!(f, "exit code {code:#x}"),
            Self::Exited(None) => f.write_str("ended without a code"),
            Self::OutOfTime => write!(f, "not ended in {} s, stopped", LIMIT.as_secs()),
            Self::Stopped => f.write_str("stopped with the preparation"),
            Self::Failed(why) => write!(f, "not started, {why}"),
        }
    }
}

fn start() -> io::Result<Child> {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(std::env::args_os().skip(1))
        .env(CHILD_VAR, "1")
        .env("COROQ_PRECOMPILE_PROGRESS", "0")
        .env("COROQ_PRECOMPILE_BATCH", "0")
        .env_remove(super::RELAUNCHED)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    super::quiet::for_copy(&mut command);
    command.spawn()
}

fn left(child: &mut Child, end: End) -> End {
    let _ = child.kill();
    let since = Instant::now();
    while matches!(child.try_wait(), Ok(None)) && since.elapsed() < LEAVE {
        std::thread::sleep(LOOK);
    }
    end
}

fn watched(mut child: Child, limit: Duration, stop: &AtomicBool) -> End {
    let began = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return End::Exited(status.code()),
            Ok(None) if stop.load(Ordering::Acquire) => return left(&mut child, End::Stopped),
            Ok(None) if began.elapsed() >= limit => return left(&mut child, End::OutOfTime),
            Ok(None) => std::thread::sleep(LOOK),
            Err(e) => return left(&mut child, End::Failed(e.kind())),
        }
    }
}

pub(super) fn run(stop: &AtomicBool) {
    let Some(ahead) = offline::first_builds_ahead(ENGINE) else { return };
    let switch = ahead.switch;
    let began = Instant::now();
    let end = start().map_or_else(|e| End::Failed(e.kind()), |child| watched(child, LIMIT, stop));
    let seconds = began.elapsed().as_secs_f64();
    if end == End::Exited(Some(0)) {
        let again = ahead.done().err().map_or(String::new(), |e| format!("; no note of it ({e}), done again next time"));
        tracing::info!(
            target: PRECOMPILE,
            "precompile: the driver built the title's kinds of ray-tracing structures once, ahead of the game, in a \
             process of its own: {seconds:.1} s{again} ({switch}: once per driver and engine on AMD cards, 1 at each \
             preparation on every card, 0 off)"
        );
    } else {
        tracing::warn!(
            target: PRECOMPILE,
            "precompile: ray-tracing structures not built ahead of the game after {seconds:.1} s ({end}): the \
             driver meets them in the game, as before; nothing else is lost ({switch}=0: not tried)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACT: &str = "COROQ_TEST_FIRST_BUILDS_ACT";

    fn child(act: &str) -> Child {
        Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "precompile::first_builds::tests::a_child_ends_as_it_is_told"])
            .env(ACT, act)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("a child")
    }

    #[test]
    fn a_child_ends_as_it_is_told() {
        match std::env::var(ACT).as_deref() {
            Ok("hang") => std::thread::sleep(Duration::from_secs(90)),
            Ok(code) => std::process::exit(code.parse().expect("a code")),
            Err(_) => {}
        }
    }

    #[test]
    fn a_child_that_fails_hangs_or_is_stopped_gives_the_preparation_back() {
        let stop = AtomicBool::new(false);
        assert_eq!(watched(child("0"), LIMIT, &stop), End::Exited(Some(0)));
        assert_eq!(watched(child("3"), LIMIT, &stop), End::Exited(Some(3)));
        let began = Instant::now();
        assert_eq!(watched(child("hang"), Duration::from_millis(300), &stop), End::OutOfTime);
        stop.store(true, Ordering::Release);
        assert_eq!(watched(child("hang"), LIMIT, &stop), End::Stopped);
        assert!(began.elapsed() < Duration::from_secs(60), "{:?}", began.elapsed());
    }

    #[test]
    fn every_end_says_itself() {
        let failed = [End::Exited(Some(0xC000_0005_u32 as i32)), End::Exited(None), End::OutOfTime];
        let said: Vec<String> =
            failed.into_iter().chain([End::Stopped, End::Failed(io::ErrorKind::NotFound)]).map(|end| end.to_string()).collect();
        assert_eq!(said[0], "exit code 0xc0000005");
        assert_eq!(said[2], "not ended in 120 s, stopped");
        assert!(said.iter().all(|line| !line.is_empty()));
    }
}
