// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Synthetic E2E probe for the Indica 0.4.0 achievements pipeline.
//! Reads disposable temp paths from env vars set by `indica_beta_e2e.py`,
//! drives the deterministic capture core, and prints one summary line.
//! It never touches live game/launcher paths.

use std::fs;
use std::path::PathBuf;

use coroq_hle::achievements_capture::{CaptureState, capture_to_bridge};

const URL: &str =
    "https://achievements.xboxlive.com/users/xuid(2810000000000000)/achievements/7952987A/update";

#[test]
fn indica_beta_e2e_capture_probe() {
    let Ok(fixture) = std::env::var("INDICA_BETA_E2E_FIXTURE") else {
        return;
    };
    if fixture.is_empty() {
        return;
    }
    let bridge = PathBuf::from(std::env::var("INDICA_BETA_E2E_BRIDGE").expect("bridge"));
    let session = std::env::var("INDICA_BETA_E2E_SESSION").expect("session");
    let observed = std::env::var("INDICA_BETA_E2E_OBSERVED").expect("observed");
    let body = fs::read(&fixture).expect("fixture readable");
    let mut state = CaptureState::default();
    let first = capture_to_bridge(
        "POST",
        URL,
        &body,
        &observed,
        &session,
        &bridge,
        &mut state,
    );
    let mut second = 0usize;
    if let Ok(fixture2) = std::env::var("INDICA_BETA_E2E_FIXTURE2") {
        if !fixture2.is_empty() {
            let observed2 = std::env::var("INDICA_BETA_E2E_OBSERVED2").expect("observed2");
            let body2 = fs::read(&fixture2).expect("second fixture readable");
            second = capture_to_bridge(
                "POST",
                URL,
                &body2,
                &observed2,
                &session,
                &bridge,
                &mut state,
            );
        }
    }
    println!(
        "INDICA_BETA_E2E_CAPTURE written={} written_first={} written_second={}",
        first + second,
        first,
        second
    );
}
