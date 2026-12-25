// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../preload.rs"]
mod preload;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    system_dlls_only();
    match launcher::run() {
        Ok(code) => code,
        Err(error) => {
            if manual_run() {
                launcher::error_box(&format!("{error:#}"));
            } else {
                eprintln!("{error:#}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn system_dlls_only() {
    use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
    if std::env::var_os("COROQ_LAUNCHER_SYSTEM_DLLS").is_some_and(|v| v == "0") {
        return;
    }
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

#[cfg(windows)]
fn manual_run() -> bool {
    let quiet = ["--capture", "--cli", "--preload-demo"];
    !std::env::args_os().skip(1).any(|arg| quiet.iter().any(|q| arg == *q))
        && ["COROQ_LAUNCHER", "COROQ_LAUNCHER_UI"].iter().all(|name| std::env::var_os(name).is_none())
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("The desktop launcher requires Windows.");
    std::process::ExitCode::FAILURE
}

#[cfg(windows)]
mod launcher {
    use anyhow::{Context, Result, anyhow, bail};
    use std::{
        ffi::{OsStr, OsString},
        os::windows::{ffi::OsStringExt, process::CommandExt},
        path::{Path, PathBuf},
        process::{Command, ExitCode, Stdio},
    };
    use windows::{
        Win32::{
            Foundation::{ERROR_CANCELLED, HWND, LPARAM, LRESULT, RECT, WPARAM},
            Graphics::{
                Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
                Gdi::{COLOR_BTNFACE, CreateFontIndirectW, DEFAULT_GUI_FONT, DeleteObject, GetStockObject, GetSysColorBrush, HFONT},
            },
            System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::DETACHED_PROCESS},
            UI::{
                Input::KeyboardAndMouse::SetFocus,
                Shell::{Common::COMDLG_FILTERSPEC, *},
                WindowsAndMessaging::*,
            },
        },
        core::{Error, HRESULT, HSTRING, w},
    };

    use crate::preload::visual::tf;

    const PICK_FILE: usize = 101;
    const PICK_FOLDER: usize = 102;

    fn workspace_enabled(setting: Option<&OsStr>) -> bool {
        setting != Some(OsStr::new("0"))
    }

    pub(super) fn run() -> Result<ExitCode> {
        let mut args = std::env::args_os().skip(1).peekable();
        if args.next_if(|a| a == "--preload-demo").is_some() {
            if args.next_if(|a| a == "--capture").is_some() {
                let folder = args.next().context("Capture folder missing")?;
                anyhow::ensure!(args.next().is_none(), "Only one folder expected.");
                crate::preload::capture_demo(Path::new(&folder))?;
                return Ok(ExitCode::SUCCESS);
            }
            let percent = args
                .next()
                .map(|v| v.to_string_lossy().parse::<u32>())
                .transpose()?;
            anyhow::ensure!(
                args.next().is_none() && percent.is_none_or(|n| n <= 100),
                "Percentage expected between 0 and 100."
            );
            crate::preload::demo(percent)?;
            return Ok(ExitCode::SUCCESS);
        }
        if args.peek().is_some_and(|a| a == "--ui-demo")
            || (args.peek().is_some_and(|a| a == "--dump-logs")
                && workspace_enabled(std::env::var_os("COROQ_LAUNCHER_DIAGNOSTICS").as_deref()))
            || workspace_enabled(std::env::var_os("COROQ_LAUNCHER_V2").as_deref())
        {
            let launcher = std::env::current_exe()?;
            let desktop = desktop(&launcher)?;
            let args: Vec<_> = args.collect();
            let status = Command::new(&desktop)
                .env("COROQ_LAUNCHER_EXE", &launcher)
                .args(&args)
                .status()
                .map_err(|e| anyhow!(crate::preload::visual::start_refused(&desktop, &e)))?;
            if status.success()
                && args.len() == 3
                && args[0] == "--ui-demo"
                && args[1] == "--capture"
            {
                for language in ["en", "fr"] {
                    for (theme, dark) in [("light", "0"), ("dark", "1")] {
                        let folder = Path::new(&args[2]).join(language).join(theme);
                        let result = Command::new(&launcher)
                            .args(["--preload-demo", "--capture"])
                            .arg(&folder)
                            .env("COROQ_LAUNCHER_UI", "1")
                            .env("COROQ_LANGUAGE", language)
                            .env("COROQ_LAUNCHER_DARK", dark)
                            .status()?;
                        anyhow::ensure!(result.success(), "--preload-demo ({result})");
                    }
                }
            }
            return Ok(ExitCode::from(status.code().unwrap_or(1) as u8));
        }
        let argument = args.next();
        if args.next().is_some() {
            bail!("Open one folder or .exe file at a time.");
        }
        let image = match argument {
            Some(path) => PathBuf::from(path),
            None => match choose()? {
                Some(path) => path,
                None => return Ok(ExitCode::SUCCESS),
            },
        };
        let cli = companion(&std::env::current_exe()?)?;
        let mut play = Command::new(&cli);
        play.env("COROQ_DESKTOP_LOG", "1").arg("play");
        let result = play
            .arg("--")
            .arg(&image)
            .creation_flags(DETACHED_PROCESS.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| anyhow!(crate::preload::visual::start_refused(&cli, &e)))?;
        match result.status.code() {
            Some(0) => Ok(ExitCode::SUCCESS),
            Some(2) => Ok(ExitCode::from(2)),
            _ => {
                let detail = String::from_utf8_lossy(&result.stderr);
                let description = detail.trim();
                if description.is_empty() {
                    bail!(
                        "The engine left the session ({}) for {}.",
                        result.status,
                        image.display()
                    );
                }
                bail!(
                    "Cannot finish the session for {}.\n\n{description}",
                    image.display()
                )
            }
        }
    }

    fn desktop(launcher: &Path) -> Result<PathBuf> {
        const NAME: &str = "coroq-desktop.exe";
        let folder = launcher.parent().context("Launcher folder not found")?;
        let desktop = folder.join(NAME);
        if desktop.is_file() {
            return Ok(desktop);
        }
        let aside = std::fs::read_dir(folder)?
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".indica-backup-"))
            .map(|entry| entry.path().join(NAME))
            .find(|file| file.is_file());
        if aside.is_some_and(|file| std::fs::rename(file, &desktop).is_ok()) {
            return Ok(desktop);
        }
        bail!(if alone(folder) {
            tf("desktopAlone", &[&folder.display()])
        } else {
            tf("desktopMissing", &[&folder.display()])
        })
    }

    fn alone(folder: &Path) -> bool {
        !["coroq-cli.exe", "indica-files.json", "native"].iter().any(|name| folder.join(name).exists())
    }

    fn companion(launcher: &Path) -> Result<PathBuf> {
        let directory = launcher.parent().context("Launcher folder not found")?;
        let packaged = directory.join("coroq-cli.exe");
        if packaged.is_file() {
            return Ok(packaged);
        }
        let development = directory.join("coroq-cli.exe");
        if launcher
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(OsStr::new("coroq-launcher.exe")))
            && development.is_file()
        {
            return Ok(development);
        }
        bail!(
            "The engine coroq-cli.exe is missing from {}. Extract the whole package into one folder.",
            directory.display()
        )
    }

    pub(super) fn error_box(text: &str) {
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(text),
                w!("Indica"),
                MB_OK | MB_ICONERROR,
            );
        }
    }

    struct Font(HFONT);

    impl Drop for Font {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                let _ = unsafe { DeleteObject(self.0.into()) };
            }
        }
    }

    fn message_font() -> HFONT {
        unsafe {
            let mut metrics = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
            if SystemParametersInfoW(
                SPI_GETNONCLIENTMETRICS,
                metrics.cbSize,
                Some((&raw mut metrics).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
            {
                let font = CreateFontIndirectW(&metrics.lfMessageFont);
                if !font.is_invalid() {
                    return font;
                }
            }
            HFONT(GetStockObject(DEFAULT_GUI_FONT).0)
        }
    }

    fn dress(window: HWND) {
        let round = DWMWCP_ROUND;
        let _ = unsafe {
            DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), size_of_val(&round) as u32)
        };
    }

    struct Apartment;

    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    struct Form(HWND);

    impl Drop for Form {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    fn choose() -> Result<Option<PathBuf>> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let _apartment = Apartment;
            let instance = GetModuleHandleW(None)?.into();
            let class = w!("CoroqLaunchForm");
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
            let cls = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassW(&cls) == 0 {
                return Err(Error::from_thread().into());
            }
            let mut size = RECT {
                right: 352,
                bottom: 120,
                ..Default::default()
            };
            AdjustWindowRectEx(&mut size, style, false, WS_EX_DLGMODALFRAME)?;
            let width = size.right - size.left;
            let height = size.bottom - size.top;
            let font = Font(message_font());
            let form = Form(CreateWindowExW(
                WS_EX_DLGMODALFRAME,
                class,
                w!("Indica — Ouvrir"),
                style,
                (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
                (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
                width,
                height,
                None,
                None,
                Some(instance),
                None,
            )?);
            dress(form.0);
            for (id, label, top) in [
                (PICK_FILE, w!("Choose an .exe file…"), 14),
                (PICK_FOLDER, w!("Choose a folder…"), 66),
            ] {
                let button = CreateWindowExW(
                    Default::default(),
                    w!("BUTTON"),
                    label,
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                    16,
                    top,
                    320,
                    40,
                    Some(form.0),
                    Some(HMENU(id as *mut _)),
                    Some(instance),
                    None,
                )?;
                SendMessageW(button, WM_SETFONT, Some(WPARAM(font.0.0 as usize)), Some(LPARAM(1)));
            }
            let _ = ShowWindow(form.0, SW_SHOW);
            let _ = SetFocus(Some(GetDlgItem(Some(form.0), PICK_FILE as i32)?));
            let mut msg = MSG::default();
            loop {
                match GetMessageW(&mut msg, None, 0, 0).0 {
                    -1 => return Err(Error::from_thread().into()),
                    0 => return Ok(None),
                    _ => {}
                }
                if msg.hwnd == form.0 && msg.message == WM_APP {
                    if let Some(path) = pick(form.0, msg.wParam.0 == PICK_FOLDER)? {
                        return Ok(Some(path));
                    }
                } else if !IsDialogMessageW(form.0, &msg).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    unsafe extern "system" fn window_proc(
        window: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        unsafe {
            if msg == WM_CLOSE || msg == WM_COMMAND && wp.0 == IDCANCEL.0 as usize {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            if msg == WM_COMMAND && matches!(wp.0, PICK_FILE | PICK_FOLDER) {
                let _ = PostMessageW(Some(window), WM_APP, wp, LPARAM(0));
                return LRESULT(0);
            }
            DefWindowProcW(window, msg, wp, lp)
        }
    }

    fn pick(owner: HWND, folder: bool) -> Result<Option<PathBuf>> {
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
            if folder {
                dialog.SetTitle(w!("Choose a folder"))?;
                dialog.SetOptions(options | FOS_PICKFOLDERS)?;
                if let Ok(start) = std::env::current_dir()
                    && ["MicrosoftGame.config", "MicrosoftGame.Config.txt"]
                        .iter()
                        .any(|name| start.join(name).is_file())
                {
                    let item: IShellItem =
                        SHCreateItemFromParsingName(&HSTRING::from(start.as_os_str()), None)?;
                    dialog.SetFolder(&item)?;
                }
            } else {
                dialog.SetTitle(w!("Choose an executable"))?;
                dialog.SetOptions(options | FOS_FILEMUSTEXIST)?;
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("Executables (*.exe)"),
                    pszSpec: w!("*.exe"),
                }])?;
            }
            match dialog.Show(Some(owner)) {
                Err(error) if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(None),
                Err(error) => Err(error.into()),
                Ok(()) => {
                    let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                    let path = OsString::from_wide(name.as_wide());
                    CoTaskMemFree(Some(name.0.cast()));
                    Ok(Some(PathBuf::from(path)))
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn missing_desktop_comes_back_from_a_cut_update() {
            let root = std::env::temp_dir().join(format!("indica-bootstrap-{}", std::process::id()));
            let aside = root.join(".indica-backup-1.2.8");
            std::fs::create_dir_all(&aside).unwrap();
            let launcher = root.join("Indica.exe");
            assert!(super::alone(&root));
            let alone = super::desktop(&launcher).unwrap_err().to_string();
            std::fs::write(root.join("indica-files.json"), "{}").unwrap();
            assert!(!super::alone(&root));
            let refused = super::desktop(&launcher).unwrap_err().to_string();
            assert!([&alone, &refused].iter().all(|said| said.contains(&root.display().to_string())) && alone != refused, "{alone} {refused}");
            std::fs::write(aside.join("coroq-desktop.exe"), "old").unwrap();
            let desktop = super::desktop(&launcher).unwrap();
            assert_eq!(desktop, root.join("coroq-desktop.exe"));
            assert_eq!(std::fs::read_to_string(&desktop).unwrap(), "old");
            assert!(!aside.join("coroq-desktop.exe").exists());
            std::fs::remove_dir_all(&root).unwrap();
        }
    }
}
