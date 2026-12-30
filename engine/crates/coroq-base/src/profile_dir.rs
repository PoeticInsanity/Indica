// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub const CODE: &str = "usage.profile-folder";
pub const SAID: &str =
    "COROQ_PROFILE_DIR does not hold the full path of a folder, and Coroq does not open the usual profile in its place";
pub const FIX: &str = "Give COROQ_PROFILE_DIR a full path, such as C:\\Coroq-test, or remove the variable to use the usual profile.";

pub fn refused() -> Option<String> {
    let said = std::env::var_os("COROQ_PROFILE_DIR")?.to_string_lossy().into_owned();
    (!usable(&said)).then_some(said)
}

fn usable(said: &str) -> bool {
    let said = said.trim();
    let drive = matches!(said.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
    let share = said.len() > 2 && said.starts_with("\\\\");
    (drive || share) && !said.contains(|c: char| c.is_control() || matches!(c, '<' | '>' | '|' | '"'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_path_names_a_profile() {
        for said in ["C:\\Coroq-test", "c:/Coroq-test", " C:\\a b\\c ", "C:\\", "\\\\server\\share\\coroq"] {
            assert!(usable(said), "{said}");
        }
        for said in ["", "  ", "keys\\first", "keys/first", ".", "..\\up", "\\first", "/c/first", "C:", "C:first", "1:\\first", "\\\\", "C:\\a|b", "%APPDATA%\\first"] {
            assert!(!usable(said), "{said}");
        }
    }
}
