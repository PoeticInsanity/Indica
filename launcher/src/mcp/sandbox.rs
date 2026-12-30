// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::Value;

pub const MOST_IMAGE: u64 = 16 << 20;
pub const MOST_PAGE_LINES: usize = 5000;
pub const MOST_PATH: usize = 1024;
pub const MOST_NAME: usize = 128;

fn digits(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit())
}
pub const MOST_SUFFIX: usize = 32;
fn run_folder(s: &str) -> bool {
    if !s.is_ascii() || s.len() < 15 || !digits(&s[..8], 8) || s.as_bytes()[8] != b'-' || !digits(&s[9..15], 6) {
        return false;
    }
    let rest = &s[15..];
    rest.is_empty()
        || (rest.len() >= 2
            && rest.len() <= MOST_SUFFIX + 1
            && rest.starts_with('-')
            && rest[1..].bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}
fn step_folder(s: &str) -> bool {
    ["step-", "run-", "config-"]
        .iter()
        .any(|p| s.strip_prefix(p).is_some_and(|n| !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit())))
}
pub fn run_id(id: &str) -> bool {
    let Some((kind, rest)) = id.split_once(':') else { return false };
    if kind != "run" && kind != "sweep" || id.len() > 160 {
        return false;
    }
    let mut parts = rest.split('/');
    let (Some(folder), step, None) = (parts.next(), parts.next(), parts.next()) else { return false };
    if !run_folder(folder) || step.is_some_and(|s| !step_folder(s)) {
        return false;
    }
    (kind == "sweep") == folder.ends_with("-sweep")
}
pub fn shot_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') && s.as_bytes()[0].is_ascii_alphanumeric()
}
pub fn job_id(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("job:") else { return false };
    rest.is_ascii() && rest.len() == 20 && run_folder(&rest[..15]) && rest.as_bytes()[15] == b'-' && rest[16..].bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub fn profile_name(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && s.chars().count() <= 40 && s.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_')
}
pub fn game(s: &str) -> bool {
    !s.is_empty() && s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit()) && s != "0"
}
pub fn session_id(s: &str) -> bool {
    let name = s.strip_prefix("session:").unwrap_or(s);
    !name.is_empty()
        && name.len() <= 80
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

fn named(s: &str, prefix: &str) -> bool {
    let Some(rest) = s.strip_prefix(prefix) else { return false };
    !rest.is_empty()
        && rest.len() <= 80
        && rest.as_bytes()[0].is_ascii_alphanumeric()
        && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-')
}
pub fn crash_id(s: &str) -> bool {
    named(s, "crash:")
}
pub fn save_id(s: &str) -> bool {
    named(s, "save:")
}
pub fn mod_name(s: &str) -> bool {
    !s.starts_with(['-', ' ', '.'])
        && (1..=MOST_NAME).contains(&s.chars().count())
        && !s.chars().any(|c| c.is_control() || "\\/:*?\"<>|;".contains(c))
}
pub const ROOTS: &[&str] = &["%LOCALAPPDATA%", "%APPDATA%", "%USERPROFILE%"];
pub fn local_path(s: &str) -> bool {
    let drive = s.as_bytes().first().is_some_and(|b| b.is_ascii_alphabetic()) && s.as_bytes().get(1) == Some(&b':');
    let root = ROOTS.iter().find(|r| s.get(..r.len()).is_some_and(|h| h.eq_ignore_ascii_case(r))).map(|r| r.len());
    let Some(rest) = root.or(drive.then_some(2)).and_then(|n| s.get(n..)) else { return false };
    let parts: Vec<&str> = rest.split(['\\', '/']).collect();
    s.chars().count() <= MOST_PATH
        && parts.len() >= 2
        && parts[0].is_empty()
        && parts[1..].iter().any(|p| !p.is_empty())
        && !rest.chars().any(|c| c.is_control() || "*?\"<>|:".contains(c))
        && !parts.iter().any(|p| p.ends_with('.') || p.ends_with(' '))
}
pub fn version(s: &str) -> bool {
    let (core, pre) = s.split_once('-').map_or((s, None), |(c, p)| (c, Some(p)));
    let number = |n: &str| !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = core.split('.').collect();
    s.len() <= 40
        && parts.len() == 3
        && parts.iter().all(|p| number(p))
        && pre.is_none_or(|p| {
            p.split_once('.').is_some_and(|(w, n)| !w.is_empty() && w.len() <= 16 && w.bytes().all(|b| b.is_ascii_lowercase()) && number(n))
        })
}

pub struct Masks {
    pairs: Vec<(String, &'static str)>,
}
impl Masks {
    pub fn new() -> Masks {
        let pairs = [("LOCALAPPDATA", "%LOCALAPPDATA%"), ("APPDATA", "%APPDATA%"), ("USERPROFILE", "%USERPROFILE%")]
            .into_iter()
            .filter_map(|(var, name)| std::env::var_os(var).map(|v| (v.to_string_lossy().to_string(), name)))
            .collect();
        Masks::of(pairs)
    }
    pub fn of(pairs: Vec<(String, &'static str)>) -> Masks {
        let pairs = pairs
            .into_iter()
            .map(|(v, name)| (v.trim_end_matches('\\').to_string(), name))
            .filter(|(v, _)| v.len() > 3)
            .collect();
        Masks { pairs }
    }
    pub fn text(&self, s: &str) -> String {
        let mut out = s.to_string();
        for (path, name) in &self.pairs {
            if path.is_empty() {
                continue;
            }
            let lower = out.to_lowercase();
            let needle = path.to_lowercase();
            if lower.len() != out.len() {
                out = out.replace(path.as_str(), name);
                continue;
            }
            let mut result = String::with_capacity(out.len());
            let mut from = 0;
            while let Some(at) = lower[from..].find(&needle) {
                result.push_str(&out[from..from + at]);
                result.push_str(name);
                from += at + needle.len();
            }
            result.push_str(&out[from..]);
            out = result;
        }
        out
    }
    pub fn value(&self, v: &Value) -> Value {
        match v {
            Value::String(s) => Value::String(self.text(s)),
            Value::Array(a) => Value::Array(a.iter().map(|x| self.value(x)).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), self.value(x))).collect()),
            other => other.clone(),
        }
    }
}

pub fn base64_ok(s: &str) -> bool {
    let body = s.trim_end_matches('=');
    !s.is_empty() && s.len() as u64 <= MOST_IMAGE && s.len() - body.len() <= 2 && s.len() % 4 == 0 && body.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mods_path_names_a_place_of_this_pc() {
        for good in ["C:\\Mods\\a.dll", "d:/mods/ScriptHook 1.2/x.asi", "%USERPROFILE%\\Downloads\\mod", "%localappdata%\\Coroq\\mods\\a.dll", "C:\\Été\\100% (v2).asi", "C:\\a\\"] {
            assert!(local_path(good), "{good}");
        }
        for bad in [
            "", "a.dll", "C:", "C:\\", "C:a.dll", "\\\\server\\share\\a.dll", "//server/a.dll", "\\\\?\\C:\\a.dll", "\\\\.\\pipe\\x", "C:\\a\\..\\b.dll", "C:\\.\\b.dll", "C:\\a.dll:stream", "C:\\a*.dll",
            "C:\\a?.dll", "C:\\a.dll.", "C:\\a.dll ", "C:\\a\n.dll", "%TEMP%\\a.dll", "%USERPROFILE%", "%USERPROFILE%a\\b.dll", "--replace", "1:\\a.dll", "é:\\a.dll", "file:///C:/a.dll",
        ] {
            assert!(!local_path(bad), "{bad}");
        }
        assert!(local_path(&format!("C:\\{}", "a".repeat(MOST_PATH - 3))) && !local_path(&format!("C:\\{}", "a".repeat(MOST_PATH - 2))));
    }

    #[test]
    fn the_new_ids_follow_their_patterns() {
        assert!(crash_id("crash:20261209-120000.txt") && crash_id(&format!("crash:a{}", "b".repeat(79))));
        assert!(!crash_id("crash:") && !crash_id("crash:.x") && !crash_id("crash:a/b") && !crash_id(&format!("crash:a{}", "b".repeat(80))));
        assert!(save_id("save:auto_1") && !save_id("crash:auto") && !save_id("save:a b"));
        assert!(mod_name("Lumière d’été.asi") && mod_name("[x] a&b's.dll") && !mod_name("--all") && !mod_name("a;b.dll") && !mod_name("a\nb") && !mod_name(&"a".repeat(MOST_NAME + 1)));
        assert!(mod_name("Better Light (v2)+") && !mod_name(" a") && !mod_name("a/b") && !mod_name("a\\b") && !mod_name(""));
        assert!(version("1.2.7") && version("1.2.7-test.46") && version("10.20.30-beta.1"));
        assert!(!version("v1.2.7") && !version("1.2") && !version("1.2.7-") && !version("1.2.7-Test.4") && !version("1.2.7-test") && !version("1.2.7-test.4.6"));
        let m = Masks::of(vec![("C:\\Home\\AppData\\Roaming\\".into(), "%APPDATA%"), ("C:\\Home".into(), "%USERPROFILE%"), ("C:".into(), "%X%")]);
        assert_eq!(m.text("c:\\home\\appdata\\roaming\\Code and C:\\Home\\.cursor"), "%APPDATA%\\Code and %USERPROFILE%\\.cursor");
    }
}
