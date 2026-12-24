// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::Value;
use std::fmt::Write as _;
use std::io::{IsTerminal as _, Write as _};
use std::sync::OnceLock;

pub(crate) const REGISTRY: &str = include_str!("launcher/contract/error-codes.json");

pub(crate) fn registry() -> &'static Value {
    static DOC: OnceLock<Value> = OnceLock::new();
    DOC.get_or_init(|| serde_json::from_str(REGISTRY).unwrap_or(Value::Null))
}

#[derive(Debug)]
pub(crate) struct Coded {
    pub(crate) code: &'static str,
    pub(crate) place: Option<String>,
    pub(crate) error: anyhow::Error,
}

impl std::fmt::Display for Coded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.error)
    }
}

impl std::error::Error for Coded {}

pub(crate) fn coded(code: &'static str, place: Option<String>, error: impl Into<anyhow::Error>) -> anyhow::Error {
    anyhow::Error::new(Coded { code, place, error: error.into() })
}

pub(crate) fn engine_code(exit: i32) -> &'static str {
    match exit as u32 {
        1 => "start.failed",
        2 => "host.unsupported",
        3 => "crash.engine",
        4 => "gpu.device-lost",
        5 => "hang.no-frame",
        6 => "memory.exhausted",
        7 => "prepare.capped",
        8 => "prepare.not-saved",
        9 => "prepare.cancelled",
        0x4E4F_4350 => "host.cpu-unsupported",
        _ => "crash.engine",
    }
}

pub(crate) fn family(code: &str) -> &str {
    code.split('.').next().unwrap_or(code)
}

pub(crate) fn fix(code: &str) -> Option<&'static str> {
    let doc = registry();
    doc["codes"][code]["fix"].as_str().or_else(|| doc["families"][family(code)]["fix"].as_str())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Colour {
    Auto,
    Always,
    Never,
}

static CHOICE: OnceLock<Colour> = OnceLock::new();

pub(crate) fn choose(said: Option<&str>) {
    let _ = CHOICE.set(match said {
        Some("always") => Colour::Always,
        Some("never") => Colour::Never,
        _ => Colour::Auto,
    });
}

pub(crate) fn chosen() -> Colour {
    *CHOICE.get().unwrap_or(&Colour::Auto)
}

pub(crate) fn colour(terminal: bool) -> bool {
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    match chosen() {
        Colour::Never => false,
        Colour::Always => true,
        Colour::Auto => terminal && virtual_terminal(),
    }
}

#[cfg(windows)]
fn virtual_terminal() -> bool {
    use windows::Win32::System::Console::{
        CONSOLE_MODE, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_ERROR_HANDLE, SetConsoleMode,
    };
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| unsafe {
        let Ok(handle) = GetStdHandle(STD_ERROR_HANDLE) else { return false };
        let mut mode = CONSOLE_MODE(0);
        if GetConsoleMode(handle, &mut mode).is_err() {
            return false;
        }
        mode.contains(ENABLE_VIRTUAL_TERMINAL_PROCESSING)
            || SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING).is_ok()
    })
}

#[cfg(not(windows))]
fn virtual_terminal() -> bool {
    std::env::var_os("TERM").is_some_and(|t| t != "dumb")
}

pub(crate) struct Paint {
    pub(crate) red: &'static str,
    pub(crate) cyan: &'static str,
    pub(crate) bold: &'static str,
    pub(crate) grey: &'static str,
    pub(crate) reset: &'static str,
}

impl Paint {
    pub(crate) fn new(on: bool) -> Paint {
        if on {
            Paint { red: "\x1b[31m", cyan: "\x1b[36m", bold: "\x1b[1m", grey: "\x1b[90m", reset: "\x1b[0m" }
        } else {
            Paint { red: "", cyan: "", bold: "", grey: "", reset: "" }
        }
    }
}

pub(crate) fn sentence(said: &str) -> String {
    let said = said.trim();
    let mut chars = said.chars();
    let Some(first) = chars.next() else { return String::new() };
    let mut out = String::with_capacity(said.len() + 1);
    if first.is_ascii_lowercase() && !said.starts_with("--") {
        out.push(first.to_ascii_uppercase());
        out.push_str(chars.as_str());
    } else {
        out.push_str(said);
    }
    if !out.ends_with(['.', '?', ')', ':']) {
        out.push('.');
    }
    out
}

pub(crate) fn text(code: &str, said: &str, place: Option<&str>, exit: u8, colour: bool, terminal: bool) -> String {
    let p = Paint::new(colour);
    let fix = fix(code).unwrap_or("");
    let mut said = sentence(said);
    if !fix.is_empty()
        && let Some(cut) = said.len().checked_sub(fix.len())
        && said.is_char_boundary(cut)
        && said[cut..].eq_ignore_ascii_case(fix)
        && said[..cut].trim_end().ends_with('.')
    {
        said.truncate(cut);
        said.truncate(said.trim_end().len());
    }
    let mut out = String::with_capacity(256);
    let _ = writeln!(out, "{}error[{code}]{}: {}", p.red, p.reset, said.replace("\r\n", "\n").replace('\n', "\n  "));
    if let Some(place) = place.filter(|p| !p.is_empty()) {
        let _ = writeln!(out, "  {}where{}  {place}", p.cyan, p.reset);
    }
    if !fix.is_empty() {
        let _ = writeln!(out, "  {}fix{}    {fix}", p.cyan, p.reset);
    }
    let _ = writeln!(out, "  {}more{}   {}coroq-cli explain {code}{}", p.cyan, p.reset, p.bold, p.reset);
    if terminal {
        let _ = writeln!(out, "{}exit {exit} ({}){}", p.grey, family(code), p.reset);
    }
    out
}

static JSON: OnceLock<bool> = OnceLock::new();

pub(crate) fn answer_in_json(asked: bool) {
    let _ = JSON.set(asked);
}

pub(crate) fn line(code: &str, said: &str, place: Option<&str>) -> Value {
    let said = match place.filter(|p| !p.is_empty()) {
        Some(place) => sentence(&format!("{} ({place})", said.trim().trim_end_matches('.'))),
        None => sentence(said),
    };
    serde_json::json!({ "event": "error", "message": said, "error_code": code })
}

pub(crate) fn say(code: &str, said: &str, place: Option<&str>, exit: u8) {
    if *JSON.get().unwrap_or(&false) {
        let _ = writeln!(std::io::stdout().lock(), "{}", line(code, said, place));
        return;
    }
    let terminal = std::io::stderr().is_terminal();
    let out = text(code, said, place, exit, colour(terminal), terminal);
    let _ = std::io::stderr().lock().write_all(out.as_bytes());
}

pub(crate) fn report(error: &anyhow::Error, exit: u8) {
    match error.downcast_ref::<Coded>() {
        Some(c) => say(c.code, &format!("{:#}", c.error), c.place.as_deref(), exit),
        None => say("failed.unexpected", &format!("{error:#}"), None, exit),
    }
}

pub(crate) fn usage(error: &clap::Error) -> (&'static str, String) {
    let code = match error.kind() {
        clap::error::ErrorKind::InvalidSubcommand => "usage.unknown-command",
        _ => "usage.bad-argument",
    };
    let rendered = error.render().to_string();
    let mut lines = rendered.lines();
    let first = lines.next().unwrap_or("").trim();
    let mut said = first.strip_prefix("error:").unwrap_or(first).trim().to_owned();
    let more: Vec<&str> = lines.take_while(|l| !l.trim().is_empty()).map(str::trim).collect();
    if !more.is_empty() {
        if !said.ends_with(':') {
            said.push(':');
        }
        said.push(' ');
        said.push_str(&more.join(", "));
    }
    (code, said)
}

pub(crate) fn explain(code: Option<&str>, json: bool) -> Result<String, String> {
    let doc = registry();
    let codes = doc["codes"].as_object().ok_or_else(|| "the error code list is missing from this build".to_owned())?;
    let terminal = std::io::stdout().is_terminal();
    let p = Paint::new(colour(terminal) && !json);
    let Some(code) = code else {
        if json {
            return Ok(serde_json::to_string_pretty(doc).unwrap_or_default());
        }
        let mut out = String::from("Error codes. coroq-cli explain <code> says what one means and how to repair it.\n");
        for (name, entry) in codes {
            let _ = writeln!(out, "  {}{name:<34}{} {}{}{}", p.cyan, p.reset, p.grey, exits(&entry["exit"]), p.reset);
        }
        return Ok(out);
    };
    let fam = family(code);
    if let Some(entry) = codes.get(code) {
        if json {
            let mut said = entry.clone();
            if let Some(map) = said.as_object_mut() {
                map.insert("code".to_owned(), Value::from(code));
                map.insert("family".to_owned(), Value::from(fam));
            }
            return Ok(serde_json::to_string_pretty(&said).unwrap_or_default());
        }
        let mut out = String::new();
        let _ = writeln!(out, "{}{code}{} {}· {} · family {fam}{}", p.bold, p.reset, p.grey, exits(&entry["exit"]), p.reset);
        let _ = writeln!(out, "{}", entry["about"].as_str().unwrap_or(""));
        let _ = writeln!(out, "Repair: {}", lower_first(entry["fix"].as_str().unwrap_or("")));
        return Ok(out);
    }
    match doc["families"].get(fam) {
        Some(family) if code.contains('.') => {
            let mut out = String::new();
            let _ = writeln!(out, "{}{code}{} {}· not a listed code · family {fam}{}", p.bold, p.reset, p.grey, p.reset);
            let _ = writeln!(out, "{}", family["about"].as_str().unwrap_or(""));
            let _ = writeln!(out, "Repair: {}", lower_first(family["fix"].as_str().unwrap_or("")));
            Ok(out)
        }
        _ => Err(format!("No error code is named {code}.")),
    }
}

fn exits(exit: &Value) -> String {
    let Some(map) = exit.as_object() else { return "no exit code".to_owned() };
    let said: Vec<String> = map.iter().map(|(tool, n)| format!("exit {n} ({tool})")).collect();
    if said.is_empty() { "no exit code".to_owned() } else { said.join(", ") }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match (chars.next(), chars.clone().next()) {
        (Some(first), Some(second)) if first.is_ascii_uppercase() && !second.is_ascii_uppercase() => {
            first.to_ascii_lowercase().to_string() + chars.as_str()
        }
        _ => text.to_owned(),
    }
}

pub(crate) fn styles() -> clap::builder::Styles {
    use clap::builder::styling::{AnsiColor, Effects};
    clap::builder::Styles::styled()
        .header(Effects::BOLD.into())
        .usage(Effects::BOLD.into())
        .literal(AnsiColor::Cyan.on_default())
        .placeholder(AnsiColor::BrightBlack.on_default())
        .error(AnsiColor::Red.on_default())
        .valid(AnsiColor::Green.on_default())
        .invalid(AnsiColor::Yellow.on_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_reads_and_names_every_family() {
        let doc = registry();
        assert_eq!(doc["format"], "coroq-error-codes");
        let families = doc["families"].as_object().unwrap();
        for (code, entry) in doc["codes"].as_object().unwrap() {
            assert!(families.contains_key(family(code)), "{code}");
            assert!(entry["about"].as_str().is_some_and(|a| a.ends_with('.')), "{code}");
            assert!(entry["fix"].as_str().is_some_and(|f| !f.is_empty()), "{code}");
            for (tool, n) in entry["exit"].as_object().unwrap() {
                assert_eq!(doc["tools"][tool][n.to_string()].is_string(), true, "{code} {tool} {n}");
            }
        }
        for exit in [1, 2, 3, 4, 5, 6, 7, 8, 9, 0x4E4F_4350] {
            assert!(doc["codes"][engine_code(exit)].is_object(), "{exit}");
        }
    }

    #[test]
    fn an_error_reads_as_the_book() {
        let said = text(
            "start.engine-missing",
            "the engine is missing",
            Some("D:\\Indica\\native\\coroq-engine.exe"),
            1,
            false,
            true,
        );
        assert_eq!(
            said,
            "error[start.engine-missing]: The engine is missing.\n  where  D:\\Indica\\native\\coroq-engine.exe\n  fix    Extract the \
             complete package into one folder.\n  more   coroq-cli explain start.engine-missing\nexit 1 (start)\n"
        );
        let twice = text(
            "start.engine-missing",
            "The engine's DirectX 12 runtime is missing (x). Extract the complete package into one folder.",
            None,
            1,
            false,
            false,
        );
        assert!(twice.starts_with("error[start.engine-missing]: The engine's DirectX 12 runtime is missing (x).\n  fix    Extract"));
    }

    #[test]
    fn explain_one_code() {
        let said = explain(Some("start.engine-missing"), false).unwrap();
        assert!(said.starts_with("start.engine-missing · exit 1 (coroq-cli) · family start\n"));
        assert!(said.ends_with("Repair: extract the complete package into one folder.\n"));
        assert!(explain(Some("busy.nothing"), false).unwrap().contains("not a listed code"));
        assert!(explain(Some("nonsense"), false).is_err());
    }
}
