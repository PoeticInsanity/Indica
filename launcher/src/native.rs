// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::preload::visual::{t, tf};
use anyhow::{Context, Result};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    os::windows::io::AsRawHandle,
    process::{Command, ExitCode},
};
use windows::{
    Win32::System::Console::{AllocConsole, FreeConsole, SetConsoleTitleW},
    Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow,
    core::w,
};

pub(crate) fn journal() -> bool {
    std::env::var_os("COROQ_LAUNCHER_UI").is_some_and(|v| v == "1")
        && std::env::var_os("COROQ_LAUNCHER_JOURNAL").is_some_and(|v| v == "1")
}

pub(crate) fn journal_state(words: &str) {
    if journal() {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "coroq-state {words}");
        let _ = out.flush();
    }
}

struct Journal;
impl Write for Journal {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut out = std::io::stdout().lock();
        out.write_all(buf)?;
        out.flush()?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        std::io::stdout().flush()
    }
}

fn session_log_path(appdata: &Path) -> std::path::PathBuf {
    appdata.join("Indica").join("session.log")
}

fn copy_session(mut input: impl Read, mut console: impl Write, path: &Path, limit: usize) {
    let open = || {
        let _ = std::fs::remove_file(path);
        File::options().write(true).create_new(true).open(path).ok()
    };
    let previous = path.with_file_name("session-previous.log");
    let rotate = || {
        let _ = std::fs::remove_file(&previous);
        let _ = std::fs::rename(path, &previous);
        open()
    };
    let mut file = if path.exists() { rotate() } else { open() };
    let mut size = 0;
    let mut buf = [0; 16384];
    while let Ok(n) = input.read(&mut buf) {
        if n == 0 {
            break;
        }
        let _ = console.write_all(&buf[..n]).and_then(|()| console.flush());
        let mut data = &buf[..n];
        while file.is_some() && !data.is_empty() {
            if size == limit {
                drop(file.take());
                file = rotate();
                size = 0;
            }
            let count = data.len().min(limit - size);
            if let Some(f) = &mut file
                && f.write_all(&data[..count]).is_err()
            {
                file = None;
            }
            data = &data[count..];
            size += count;
        }
    }
}

const TITLE_ARGS: &[&str] = &["-skipToIIS"];

const RUNTIME: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];

fn missing_runtime(folder: &Path, system: &Path) -> Vec<&'static str> {
    let there = |name: &&str| folder.join(name).is_file() || system.join(name).is_file();
    RUNTIME.into_iter().filter(|name| !there(name)).collect()
}

fn check_folder(folder: &Path) -> Result<()> {
    let shaders = folder.join("shader-replace");
    let any = std::fs::read_dir(&shaders).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("dxil"))
        })
    });
    if !any {
        return Err(crate::problem::coded(
            "start.engine-missing",
            Some(shaders.display().to_string()),
            anyhow::anyhow!("{}", tf("engineShadersMissing", &[&shaders.display()])),
        ));
    }
    let agility = folder.join("D3D12");
    if !agility.join("D3D12Core.dll").is_file() {
        return Err(crate::problem::coded(
            "start.engine-missing",
            Some(agility.display().to_string()),
            anyhow::anyhow!("{}", tf("engineAgilityMissing", &[&agility.display()])),
        ));
    }
    let system = std::env::var_os("SystemRoot").map(|root| Path::new(&root).join("System32"));
    let runtime = system.map_or_else(Vec::new, |system| missing_runtime(folder, &system));
    if !runtime.is_empty() {
        return Err(crate::problem::coded(
            "start.engine-missing",
            Some(folder.display().to_string()),
            anyhow::anyhow!("{}", tf("engineRuntimeMissing", &[&runtime.join(", ")])),
        ));
    }
    Ok(())
}

fn dll_folders(
    folder: &Path,
    set: impl Fn(&str) -> bool,
) -> Vec<(&'static str, std::path::PathBuf)> {
    [("COROQ_DLSS_PATH", "streamline"), ("COROQ_FSR_PATH", "fsr")]
        .into_iter()
        .map(|(var, name)| (var, folder.join(name)))
        .filter(|(var, dir)| dir.is_dir() && !set(var))
        .collect()
}

fn engine_args(image: &Path, console: &str, budgets: &[(&str, u64)]) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = vec!["run".into(), image.into()];
    args.extend(["--console", console].map(Into::into));
    for (flag, mb) in budgets {
        args.push((*flag).into());
        args.push(mb.to_string().into());
    }
    args.extend(["--execute", "--"].map(Into::into));
    args.extend(TITLE_ARGS.iter().map(|a| std::ffi::OsString::from(*a)));
    args
}

const ENGINE_RESTART_CODE: i32 = 3011;

fn passes_through(code: Option<i32>) -> bool {
    code == Some(ENGINE_RESTART_CODE)
}

const ENGINE: &str = "coroq-engine.exe";

pub(crate) fn find_engine(folder: &Path) -> Option<std::path::PathBuf> {
    Some(folder.join(ENGINE)).filter(|path| path.is_file())
}

pub(crate) fn run(
    engine: &Path,
    image: &Path,
    console: &str,
) -> Result<ExitCode> {
    let image = dunce::canonicalize(image).context(t("cliOpenGameExe"))?;
    let desktop = std::env::var_os("COROQ_LAUNCHER_UI").is_some_and(|v| v == "1");
    let folder = engine.parent().context(t("cliEngineFolder"))?;
    check_folder(folder)?;
    let configure = || -> Result<Command> {
        let mut game = Command::new(engine);
        let game_dir = if desktop {
            std::env::var_os("COROQ_GAME_DIR")
        } else {
            None
        }
        .unwrap_or_else(|| image.parent().unwrap_or(&image).as_os_str().to_owned());
        game.current_dir(folder)
            .env("COROQ_GAME_DIR", &game_dir)
            .envs(dll_folders(folder, |var| std::env::var_os(var).is_some()));
        if !desktop {
            game.envs(crate::preload::portable::for_the_game());
        }
        Ok(game)
    };
    let manifest = Some(folder.join("manifest").join(format!("pipelines-{console}.cqm")))
        .filter(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned());
    let mut extra = vec!["--console", console];
    if let Some(path) = &manifest {
        extra.extend(["--manifest", path.as_str()]);
    }
    let mut said = None;
    let mut passed = false;
    if std::env::var_os("COROQ_DESKTOP_LOG").is_some() {
        let began = std::time::Instant::now();
        match crate::preload_process::before_play(&configure, &extra) {
            Ok(checked) => {
                said = Some(format!("{} {}", checked.word(), began.elapsed().as_millis()));
                passed = checked == crate::preload_process::Checked::Passed;
            }
            Err(error) => eprintln!("{}", tf("cliPreloadStopped", &[&format!("{error:#}")])),
        }
    }
    let mut game = configure()?;
    if let Some(said) = said {
        game.env("COROQ_CHECK_SAID", said);
    }
    if passed {
        game.env("COROQ_SKIP_SHADERS", "1");
    }
    let budget = |var: &str| {
        std::env::var(var)
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&mb| mb > 0)
    };
    let budgets: Vec<(&str, u64)> = [
        ("--stream-budget", "COROQ_STREAM_BUDGET_MB"),
        ("--card-budget", "COROQ_CARD_BUDGET_MB"),
    ]
    .into_iter()
    .filter_map(|(flag, var)| budget(var).map(|mb| (flag, mb)))
    .collect();
    game.args(engine_args(&image, console, &budgets));
    let mut copy = None;
    let mut redirect: Option<Box<dyn AsRawHandle>> = None;
    if std::env::var_os("COROQ_DESKTOP_LOG").is_some() {
        let journal = journal();
        let log: Box<dyn Write + Send> = if journal {
            Box::new(Journal)
        } else {
            unsafe {
                let _ = FreeConsole();
                AllocConsole().context(t("cliOpenLog"))?;
                if desktop {
                    let caption = format!("Indica | {}", crate::preload::visual::t("journal"));
                    SetConsoleTitleW(&windows::core::HSTRING::from(caption))?;
                } else {
                    SetConsoleTitleW(w!("Indica | Journal du jeu"))?;
                }
            }
            Box::new(File::options().write(true).open("CONOUT$")?)
        };
        if desktop
            && [
                "COROQ_LAUNCHER_DIAGNOSTICS",
                "COROQ_LAUNCHER_SESSION_LOG",
            ]
            .iter()
            .all(|key| std::env::var_os(key).is_none_or(|v| v != "0"))
            && let Some(folder) = crate::preload::portable::appdata()
            && let Ok((reader, writer)) = std::io::pipe()
        {
            let path = session_log_path(Path::new(&folder));
            redirect = Some(Box::new(writer));
            copy = Some(std::thread::spawn(move || {
                copy_session(reader, log, &path, 4 << 20)
            }));
        } else if journal {
            redirect = Some(Box::new(std::io::stdout()));
        } else {
            let console = File::options().write(true).open("CONOUT$")?;
            redirect = Some(Box::new(console));
        }
    }
    journal_state("starting");
    let mut child = crate::engine_process::spawn(
        &mut game,
        [
            &std::io::stdin(),
            redirect.as_deref().unwrap_or(&std::io::stdout()),
            redirect.as_deref().unwrap_or(&std::io::stderr()),
        ],
        0,
    )
    .map_err(|e| {
        journal_state(&format!("refused {}", e.raw_os_error().unwrap_or(0)));
        anyhow::anyhow!(crate::preload::visual::start_refused(engine, &e))
    })?;
    drop(redirect);
    drop(game);
    journal_state(&format!("engine {}", child.id()));
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    let status = child.wait();
    if let Some(thread) = copy {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while !thread.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let status = status?;
    journal_state(&format!("stopped {}", status.code().unwrap_or(-1)));
    if passes_through(status.code()) {
        std::process::exit(ENGINE_RESTART_CODE);
    }
    if !status.success() {
        return Err(crate::problem::coded(
            crate::problem::engine_code(status.code().unwrap_or(3)),
            None,
            anyhow::anyhow!("{}", tf("cliEngineStopped", &[&status])),
        ));
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_file_beside_the_engine_or_in_windows_is_enough() {
        let root = std::env::temp_dir().join(format!("coroq-runtime-{}", std::process::id()));
        let (native, system) = (root.join("native"), root.join("System32"));
        for folder in [&native, &system] {
            std::fs::create_dir_all(folder).unwrap();
        }
        assert_eq!(missing_runtime(&native, &system), RUNTIME);
        for (folder, name) in [(&native, RUNTIME[0]), (&system, RUNTIME[1])] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        assert_eq!(missing_runtime(&native, &system), [RUNTIME[2]]);
        std::fs::write(native.join(RUNTIME[2]), "").unwrap();
        assert!(missing_runtime(&native, &system).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn session_logs_stay_in_indica_and_never_touch_legacy_folders() {
        let root = std::env::temp_dir().join(format!("indica-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Indica")).unwrap();
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            std::fs::create_dir_all(root.join(legacy)).unwrap();
            std::fs::write(root.join(legacy).join("session.log"), b"legacy").unwrap();
        }
        let path = session_log_path(&root);
        assert_eq!(path, root.join("Indica").join("session.log"));
        copy_session(&b"first run"[..], &mut Vec::new(), &path, 4096);
        copy_session(&b"second run"[..], &mut Vec::new(), &path, 4096);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second run");
        assert_eq!(std::fs::read_to_string(path.with_file_name("session-previous.log")).unwrap(), "first run");
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            assert_eq!(std::fs::read(root.join(legacy).join("session.log")).unwrap(), b"legacy");
            assert!(!root.join(legacy).join("session-previous.log").exists());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
