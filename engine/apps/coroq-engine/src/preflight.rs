// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::platform;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum For {
    Run,
    Precompile,
}

pub(crate) fn check(asked_for: For) {
    if let Err(why) = platform::requirements() {
        stop(asked_for, &why)
    }
}

fn stop(asked_for: For, why: &platform::Unsupported) -> ! {
    coroq_hle::settings::write_capabilities();
    tell_player(&why.summary);
    match asked_for {
        For::Run => {
            coroq_loader::report::text_code(why.code());
            coroq_loader::report::stop(coroq_loader::report::Cause::Unsupported, 0, &why.summary, &why.detail)
        }
        For::Precompile => {
            println!("precompile-unsupported {}", why.summary);
            let (said, fix) = parts(&why.summary, why.fix());
            coroq_base::problem::Problem { code: why.code(), said: &said, place: Some(&why.detail), fix: &fix, exit: 2 }.say();
            coroq_base::logging::flush();
            std::process::exit(2)
        }
    }
}

fn parts(summary: &str, fallback: &str) -> (String, String) {
    if let Some(at) = summary.find(". ") {
        return (summary[..=at].to_owned(), summary[at + 2..].trim().to_owned());
    }
    if let Some(at) = summary.rfind(": ")
        && summary[at + 2..].starts_with(|c: char| c.is_ascii_lowercase())
    {
        let mut fix = summary[at + 2..].trim().to_owned();
        fix[..1].make_ascii_uppercase();
        return (format!("{}.", &summary[..at]), fix);
    }
    (summary.to_owned(), fallback.to_owned())
}

fn tell_player(summary: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW};
    if std::env::var_os("COROQ_LAUNCHER").is_some() {
        return;
    }
    let text: Vec<u16> = summary.encode_utf16().chain([0]).collect();
    let caption: Vec<u16> = "Indica".encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST)
    };
}
