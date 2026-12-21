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
const ZEN5_ENGINE: &str = "coroq-engine-znver5.exe";
const ZEN4_ENGINE: &str = "coroq-engine-znver4.exe";
const CPU_VARIANT: &str = "COROQ_CPU_VARIANT";

fn pick(asked: Option<&str>, cpu: crate::cpu_zen::Cpu, zen5_file: bool, zen4_file: bool) -> &'static str {
    let zen5 = zen5_file && cpu.zen5.instructions;
    let zen4 = zen4_file && cpu.zen4.instructions;
    match asked.map(|a| a.trim().to_ascii_lowercase()).as_deref() {
        Some("x86-64-v3") => ENGINE,
        Some("znver5") if zen5 => ZEN5_ENGINE,
        Some("znver4") if zen4 => ZEN4_ENGINE,
        Some("znver5" | "znver4") => ENGINE,
        _ if zen5 && cpu.zen5.part => ZEN5_ENGINE,
        _ if zen4 && cpu.zen4.part => ZEN4_ENGINE,
        _ => ENGINE,
    }
}

pub(crate) fn find_engine(folder: &Path) -> Option<std::path::PathBuf> {
    let asked = std::env::var(CPU_VARIANT).ok();
    let cpu = crate::cpu_zen::Cpu::read();
    let name = pick(asked.as_deref(), cpu, folder.join(ZEN5_ENGINE).is_file(), folder.join(ZEN4_ENGINE).is_file());
    Some(folder.join(name)).filter(|path| path.is_file())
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
        Ok(game)
    };
    let manifest = Some(folder.join("manifest").join(format!("pipelines-{console}.cqm")))
        .filter(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned());
    let mut extra = vec!["--console", console];
    if let Some(path) = &manifest {
        extra.extend(["--manifest", path.as_str()]);
    }
    if std::env::var_os("COROQ_DESKTOP_LOG").is_some()
        && let Err(error) = crate::preload_process::before_play(&configure, &extra)
    {
        eprintln!("{}", tf("cliPreloadStopped", &[&format!("{error:#}")]));
    }
    let mut game = configure()?;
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
                    let caption = format!("Coroq | {}", crate::preload::visual::t("journal"));
                    SetConsoleTitleW(&windows::core::HSTRING::from(caption))?;
                } else {
                    SetConsoleTitleW(w!("Coroq | Journal du jeu"))?;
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
            && let Some(folder) = std::env::var_os("APPDATA")
            && let Ok((reader, writer)) = std::io::pipe()
        {
            let path = Path::new(&folder).join("Coroq/session.log");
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
        .with_context(|| tf("cliStartEngine", &[&engine.display()]))?;
    drop(redirect);
    drop(game);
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
    use super::{ENGINE, ZEN4_ENGINE, ZEN5_ENGINE, pick};
    use crate::cpu_zen::{Build, Cpu};

    const fn cpu(zen5: (bool, bool), zen4: (bool, bool)) -> Cpu {
        Cpu {
            zen5: Build { part: zen5.0, instructions: zen5.1 },
            zen4: Build { part: zen4.0, instructions: zen4.1 },
        }
    }

    const ZEN5: Cpu = cpu((true, true), (false, true));
    const ZEN4: Cpu = cpu((false, false), (true, true));
    const OTHER_AVX512: Cpu = cpu((false, true), (false, true));
    const ZEN5_NO_OS_STATE: Cpu = cpu((true, false), (false, false));
    const ZEN4_NO_OS_STATE: Cpu = cpu((false, false), (true, false));

    #[test]
    fn zen5_takes_its_build_when_it_is_there() {
        assert_eq!(pick(None, ZEN5, true, true), ZEN5_ENGINE);
        assert_eq!(pick(Some(""), ZEN5, true, false), ZEN5_ENGINE);
        assert_eq!(pick(Some("auto"), ZEN5, true, true), ZEN5_ENGINE);
        assert_eq!(pick(None, ZEN5, false, false), ENGINE);
        assert_eq!(pick(None, ZEN5, false, true), ENGINE);
    }

    #[test]
    fn zen4_takes_its_build_when_it_is_there() {
        assert_eq!(pick(None, ZEN4, true, true), ZEN4_ENGINE);
        assert_eq!(pick(Some(""), ZEN4, false, true), ZEN4_ENGINE);
        assert_eq!(pick(Some("auto"), ZEN4, true, true), ZEN4_ENGINE);
        assert_eq!(pick(None, ZEN4, true, false), ENGINE);
    }

    #[test]
    fn other_processors_keep_the_v3_build() {
        assert_eq!(pick(None, OTHER_AVX512, true, true), ENGINE);
        assert_eq!(pick(None, ZEN5_NO_OS_STATE, true, true), ENGINE);
        assert_eq!(pick(None, ZEN4_NO_OS_STATE, true, true), ENGINE);
        assert_eq!(pick(None, Cpu::default(), true, true), ENGINE);
    }

    #[test]
    fn the_switch_forces_either_where_the_instructions_run() {
        assert_eq!(pick(Some("x86-64-v3"), ZEN5, true, true), ENGINE);
        assert_eq!(pick(Some("x86-64-v3"), ZEN4, true, true), ENGINE);
        assert_eq!(pick(Some(" ZNVER5 "), OTHER_AVX512, true, true), ZEN5_ENGINE);
        assert_eq!(pick(Some("znver5"), ZEN4, true, true), ENGINE);
        assert_eq!(pick(Some("znver5"), ZEN5, false, true), ENGINE);
        assert_eq!(pick(Some(" ZnVer4 "), ZEN5, true, true), ZEN4_ENGINE);
        assert_eq!(pick(Some("znver4"), OTHER_AVX512, true, true), ZEN4_ENGINE);
        assert_eq!(pick(Some("znver4"), ZEN4_NO_OS_STATE, true, true), ENGINE);
        assert_eq!(pick(Some("znver4"), ZEN4, true, false), ENGINE);
    }

    #[test]
    fn zen5_then_zen4_then_the_standard_build_from_cpuid() {
        let amd = |eax, znver4, znver5| Cpu::from_cpuid(b"AuthenticAMD", eax, znver4, znver5);
        let ryzen_9950x = amd(0x00B4_0F40, true, true);
        let ryzen_7800x3d = amd(0x00A6_0F12, true, false);
        let ryzen_8700g = amd(0x00A7_0F52, true, false);
        let epyc_9654 = amd(0x00A1_0F11, true, false);
        let ryzen_7800x3d_avx512_off = amd(0x00A6_0F12, false, false);
        let ryzen_5800x3d = amd(0x00A2_0F12, false, false);
        let core_i9 = Cpu::from_cpuid(b"GenuineIntel", 0x000B_0671, false, false);
        let xeon_avx512 = Cpu::from_cpuid(b"GenuineIntel", 0x0008_06F8, false, false);
        for (zen5_file, zen4_file) in [(true, true), (true, false), (false, true), (false, false)] {
            let files = (zen5_file, zen4_file);
            let five = if zen5_file { ZEN5_ENGINE } else { ENGINE };
            let four = if zen4_file { ZEN4_ENGINE } else { ENGINE };
            assert_eq!(pick(None, ryzen_9950x, zen5_file, zen4_file), five, "{files:?}");
            assert_eq!(pick(None, ryzen_7800x3d, zen5_file, zen4_file), four, "{files:?}");
            assert_eq!(pick(None, ryzen_8700g, zen5_file, zen4_file), four, "{files:?}");
            assert_eq!(pick(None, epyc_9654, zen5_file, zen4_file), four, "{files:?}");
            for other in [ryzen_7800x3d_avx512_off, ryzen_5800x3d, core_i9, xeon_avx512] {
                assert_eq!(pick(None, other, zen5_file, zen4_file), ENGINE, "{other:?} {files:?}");
            }
        }
    }
}
