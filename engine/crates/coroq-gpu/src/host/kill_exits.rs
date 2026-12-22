// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::Vendor;

pub(super) fn line(setting: Option<&str>, leaves: bool, goes_on: bool, vendor: Vendor) -> String {
    const WORDS: [&str; 5] = ["0", "1", "go-on", "rdna-exclusions", "quad-exclusions"];
    let setting = setting
        .and_then(|v| WORDS.into_iter().find(|w| v.trim().eq_ignore_ascii_case(w)))
        .unwrap_or("auto");
    let maker = match vendor {
        Vendor::Amd => "AMD",
        Vendor::Nvidia => "NVIDIA",
        Vendor::Intel => "Intel",
        Vendor::Other => "other",
    };
    let outcome = match (leaves, goes_on) {
        (true, _) => "on",
        (false, true) => "go-on",
        (false, false) => "off",
    };
    format!("kill exits: {setting} -> {outcome} ({maker})")
}

#[test]
fn the_line_names_the_word_that_was_asked_for() {
    let asked = |v: Option<&str>| line(v, false, true, Vendor::Amd);
    assert_eq!(asked(None), "kill exits: auto -> go-on (AMD)");
    assert_eq!(asked(Some("else")), "kill exits: auto -> go-on (AMD)");
    assert_eq!(asked(Some(" Quad-Exclusions ")), "kill exits: quad-exclusions -> go-on (AMD)");
    assert_eq!(line(Some("1"), true, false, Vendor::Intel), "kill exits: 1 -> on (Intel)");
}
