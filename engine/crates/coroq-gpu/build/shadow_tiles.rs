// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port adding the COROQ_SMOOTH_LAMPS shadow kernel
// build (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use crate::position_copy::compiler;
use std::path::{Path, PathBuf};

const STORED: &str = "build/kernels";

const FLAGS: [&str; 9] = [
    "-nologo",
    "-T",
    "cs_6_6",
    "-E",
    "main",
    "-HV",
    "2021",
    "-O3",
    "-Qstrip_reflect",
];

fn ieee_strict(from: &Path) -> bool {
    let text = std::fs::read_to_string(from).unwrap_or_default();
    let folder = from.parent();
    let included = text.lines().map(str::trim).filter(|l| l.starts_with("#include")).filter_map(|line| {
        let name = line.split('"').nth(1).filter(|n| n.ends_with(".hlsli") && !n.contains(['/', '\\']))?;
        std::fs::read_to_string(folder?.join(name)).ok()
    });
    !std::iter::once(text.clone()).chain(included).any(|t| t.contains("min16"))
}

fn compile_to_dxil(from: &Path, to: &Path, defines: &[&str], strict: bool) -> Result<(), String> {
    let part = to.with_extension("dxil.part");
    let run = compiler()
        .args(FLAGS)
        .args((strict && ieee_strict(from)).then_some("-Gis"))
        .args(defines.iter().flat_map(|d| ["-D", *d]))
        .arg(from)
        .arg("-Fo")
        .arg(&part)
        .output()
        .map_err(|e| {
            format!(
                "dxc did not start for {}: {e}; name the compiler in DXC",
                from.display()
            )
        })?;
    if !run.status.success() {
        return Err(format!(
            "{}:\n{}",
            from.display(),
            String::from_utf8_lossy(&run.stderr)
        ));
    }
    std::fs::rename(&part, to).map_err(|e| format!("{}: {e}", to.display()))
}

pub fn build() {
    let dir = Path::new("src/pipeline/shader_replace/wave64");
    let sources = Path::new("../../shaders/replace");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    println!("cargo:rerun-if-env-changed=DXC");
    println!("cargo:rerun-if-changed=build/shadow_tiles.rs");
    println!("cargo:rerun-if-changed={STORED}");
    println!("cargo:rerun-if-changed={}", dir.display());
    println!("cargo:rerun-if-changed={}", sources.display());

    let available = compiler()
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !available {
        println!("cargo:warning=no dxc: the whole-tile shadow kernels are copied from {STORED}");
    }
    let compile = |source: &Path, name: &str, defines: &[&str]| {
        let path = out.join(name);
        if available {
            let strict = source.starts_with(sources);
            compile_to_dxil(source, &path, defines, strict).unwrap_or_else(|why| panic!("{why}"));
        } else {
            let stored = Path::new(STORED).join(name);
            std::fs::copy(&stored, path).unwrap_or_else(|e| panic!("{}: {e}", stored.display()));
        }
    };
    let exact = "COROQ_WAVE64_EXACT";
    let full = sources.join("07c93bfb77fecebb.compute.hlsl");
    compile(&full, "full.dxil", &[exact]);
    compile(
        &full,
        "full_legacy.dxil",
        &[exact, "COROQ_CUT_SHADOW_ATLAS_ORDER"],
    );
    compile(
        &sources.join("4e816e1ef600ddcf.compute.hlsl"),
        "fullres.dxil",
        &[exact],
    );
    for hash in ["96ccb14ef981fd85", "0e64f14fae060d04"] {
        compile(
            &sources.join(format!("{hash}.compute.hlsl")),
            &format!("{hash}_fenced.dxil"),
            &["COROQ_LDS_FENCES"],
        );
    }
    for hash in ["b1eb5db361c10621", "c07823591d4c66c0"] {
        compile(
            &sources.join(format!("{hash}.compute.hlsl")),
            &format!("{hash}_mean.dxil"),
            &["COROQ_SHADOW_NINE_MEAN"],
        );
    }
    compile(
        &sources.join("b1eb5db361c10621.compute.hlsl"),
        "b1eb5db361c10621_smooth.dxil",
        &["COROQ_SHADOW_NINE_MEAN", "COROQ_SMOOTH_LAMPS"],
    );
    compile(&dir.join("probe.hlsl"), "tile_probe.dxil", &[]);
    compile(
        &dir.join("probe.hlsl"),
        "lighting_probe.dxil",
        &["LIGHTING"],
    );
}
