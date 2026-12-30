// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::File;

pub(crate) const SWITCH: &str = "COROQ_INTEL_RT_WAVE16";

const FOLDER: &str = "intel";

const LANES: u32 = 16;

pub(super) fn wanted(value: Option<&str>, vendor: u32) -> bool {
    vendor == crate::host::vendor_profile::INTEL && value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn host_vendor() -> u32 {
    static VENDOR: OnceLock<u32> = OnceLock::new();
    *VENDOR.get_or_init(crate::host::adapter::device_vendor)
}

pub(super) fn on() -> bool {
    wanted(std::env::var(SWITCH).ok().as_deref(), host_vendor())
}

pub(super) fn is_form(dir: &Path, path: &Path) -> bool {
    path.parent() == Some(dir.join(FOLDER).as_path())
}

pub(super) fn forms(dir: &Path, paths: &mut [PathBuf], on: bool) {
    if !on {
        return;
    }
    let folder = dir.join(FOLDER);
    for path in paths
        .iter_mut()
        .filter(|p| p.parent() == Some(dir) && p.extension().is_some_and(|e| e == "dxil"))
    {
        let narrow = path.file_name().map(|name| folder.join(name)).filter(|p| p.is_file());
        if let Some(narrow) = narrow {
            *path = narrow;
        }
    }
}

pub(super) fn summary(dir: &Path, paths: &[PathBuf]) -> (usize, usize) {
    let folder = dir.join(FOLDER);
    let forms = paths.iter().filter(|p| is_form(dir, p)).count();
    let cut = paths
        .iter()
        .filter(|p| p.starts_with(dir.join(super::CUT_FOLDER)))
        .filter(|p| p.file_name().is_some_and(|name| folder.join(name).is_file()))
        .count();
    (forms, cut)
}

pub(super) fn announce(dir: &Path, paths: &[PathBuf]) {
    let on = on();
    let (forms, cut) = summary(dir, paths);
    tracing::info!(
        variable = SWITCH,
        enabled = on,
        vendor = %format!("{:#06x}", host_vendor()),
        programs = forms,
        cut_forms_kept = cut,
        "shader replacements: 16-lane forms of the replacements that trace {} ({SWITCH}: auto on Intel cards, 0 off)",
        if on { "in use" } else { "not used" }
    );
}

pub(super) fn check(files: &HashMap<(String, &'static str), File>) {
    if !on() {
        return;
    }
    let mut wide: Vec<(&Path, u32)> = files
        .values()
        .filter(|f| !f.views.is_empty() || f.heap)
        .filter_map(|f| {
            Some((
                f.path.as_path(),
                coroq_shader::emit::pinned_wave(&f.bytes).filter(|&n| n > LANES)?,
            ))
        })
        .collect();
    wide.sort();
    for (file, lanes) in wide {
        tracing::warn!(
            file = %file.display(),
            lanes,
            "shader replacement: it traces and declares waves of {lanes} lanes on this Intel card (no 16-lane form \
             in intel/, or a cut form in place)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};

    #[test]
    fn only_intel_cards_take_the_forms() {
        for value in [None, Some("1"), Some("auto"), Some("")] {
            assert!(wanted(value, INTEL));
            assert!(!wanted(value, NVIDIA));
            assert!(!wanted(value, AMD));
            assert!(!wanted(value, 0));
        }
        assert!(!wanted(Some("0"), INTEL));
        assert!(!wanted(Some(" 0 "), INTEL));
    }

    #[test]
    fn main_containers_are_swapped_and_cut_forms_kept() {
        let dir = std::env::temp_dir().join(format!("coroq-intel-forms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cut = dir.join("cut").join("COROQ_WIDE_TILES");
        std::fs::create_dir_all(dir.join(FOLDER)).unwrap();
        std::fs::create_dir_all(&cut).unwrap();
        for name in ["a.compute.dxil", "b.compute.dxil", "a.compute.views", "c.compute.dxil"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        for name in ["a.compute.dxil", "c.compute.dxil"] {
            std::fs::write(dir.join(FOLDER).join(name), b"").unwrap();
        }
        std::fs::write(cut.join("c.compute.dxil"), b"").unwrap();
        let paths = vec![
            dir.join("a.compute.dxil"),
            dir.join("a.compute.views"),
            dir.join("b.compute.dxil"),
            cut.join("c.compute.dxil"),
        ];

        let mut kept = paths.clone();
        forms(&dir, &mut kept, false);
        assert_eq!(kept, paths);
        assert_eq!(summary(&dir, &kept), (0, 1));

        let mut swapped = paths.clone();
        forms(&dir, &mut swapped, true);
        assert_eq!(swapped[0], dir.join(FOLDER).join("a.compute.dxil"));
        assert_eq!(swapped[1..], paths[1..]);
        assert!(is_form(&dir, &swapped[0]) && !is_form(&dir, &swapped[2]));
        assert_eq!(summary(&dir, &swapped), (1, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn left_to_some_lanes(text: &str, at: usize) -> bool {
        let mut inside = 0u32;
        for (i, c) in text[..at].char_indices().rev() {
            match c {
                ')' => inside += 1,
                '(' => inside = inside.saturating_sub(1),
                ';' | '{' | '}' => return false,
                '?' if inside == 0 => return true,
                '&' | '|' if inside == 0 && text[..i].ends_with(c) => return true,
                _ => {}
            }
        }
        false
    }

    #[test]
    fn a_meeting_on_the_right_of_a_short_circuit_is_seen() {
        for (text, seen) in [
            ("x = a && (b | coroq_group32_any(c));", true),
            ("x = a || coroq_group32_any(c);", true),
            ("x = a ? coroq_group32_min(b) : 0u;", true),
            ("if (a && b) { x = coroq_group32_any(c);", false),
            ("x = f(a && b) + coroq_group32_any(c);", false),
            ("x = (a & b) | coroq_group32_any(c && d) && e;", false),
        ] {
            let at = text.find("coroq_group32_").unwrap();
            assert_eq!(left_to_some_lanes(text, at), seen, "{text}");
        }
    }

    #[test]
    fn both_halves_of_a_console_wave_come_to_each_of_their_meetings() {
        let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
        let folder = Path::new(&crate_folder).join("../../shaders/replace");
        let mut meetings = 0;
        let mut left = Vec::new();
        for file in folder.read_dir().unwrap() {
            let path = file.unwrap().path();
            if !path.extension().is_some_and(|e| e == "hlsl" || e == "hlsli") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for name in ["coroq_group32_", "COROQ_GROUP32_SYNC", "COROQ_GROUP32_TURN"] {
                for (at, _) in text.match_indices(name) {
                    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
                    let line = text[start..].lines().next().unwrap_or_default().trim();
                    if line.starts_with('#') {
                        continue;
                    }
                    meetings += 1;
                    if left_to_some_lanes(&text, at) {
                        left.push(format!("{}: {line}", path.display()));
                    }
                }
            }
        }
        assert!(meetings > 60, "{meetings} meetings read");
        assert!(left.is_empty(), "only some lanes come to these meetings: {left:#?}");
    }
}
