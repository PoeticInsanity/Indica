// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=assets/launcher");
    println!("cargo:rerun-if-changed=scripts/build_desktop.py");
    println!("cargo:rerun-if-changed=design");
    println!("cargo:rerun-if-env-changed=COROQ_TESTER_BUILD");
    println!("cargo:rerun-if-env-changed=COROQ_TICKET_PUBLIC");
    println!("cargo:rerun-if-env-changed=COROQ_RELEASE_PDB");
    for old in ["COROQ_TESTER_BUILD", "COROQ_TICKET_PUBLIC", "COROQ_RELEASE_PDB", "KELVAROQ_TESTER_BUILD", "KELVAROQ_TICKET_PUBLIC", "KELVAROQ_RELEASE_PDB"] {
        println!("cargo:rerun-if-env-changed={old}");
    }
    let version = env!("CARGO_PKG_VERSION");
    let channel = if version.contains("-test.") {
        "testers"
    } else if version.contains("-beta.") {
        "beta"
    } else {
        "stable"
    };
    println!("cargo:rustc-env=COROQ_CHANNEL={channel}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let status = Command::new("python")
        .arg("scripts/build_desktop.py")
        .arg(&out)
        .arg(env!("CARGO_PKG_VERSION"))
        .status()
        .expect("building Windows desktop resources requires Python 3");
    assert!(status.success(), "Windows desktop resource build failed");
    println!(
        "cargo:rustc-link-arg-bin=coroq-launcher={}",
        out.join("launcher.res").display()
    );
    println!("cargo:rustc-link-arg-bin=coroq-launcher=/MANIFEST:NO");
    println!("cargo:rustc-link-arg-bin=coroq-launcher=/DEPENDENTLOADFLAG:0xA00");
    println!("cargo:rustc-link-arg-bin=coroq-cli={}", out.join("cli.res").display());
    println!("cargo:rustc-link-arg-bin=coroq-cli=/MANIFEST:NO");
}
