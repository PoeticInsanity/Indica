use std::{env, fs, path::PathBuf};

include!("../../crates/larp-gpu/src/retired_shaders.rs");

/// Replacement shaders dropped in from Tequila 0.4.3 (compiled DXIL + declarations, no HLSL source here).
const TEQUILA_REPLACEMENTS: &[&str] = &[
    "577248728544d74b.compute.cbvs",
    "577248728544d74b.compute.dxil",
    "577248728544d74b.compute.srvs",
    "577248728544d74b.compute.tsrvs",
    "577248728544d74b.compute.tuavs",
    "6318f669e4f17d65.pixel.cbvs",
    "6318f669e4f17d65.pixel.dxil",
    "6318f669e4f17d65.pixel.srvs",
    "6318f669e4f17d65.pixel.tsrvs",
    "776d835da5ffa646.compute.cbvs",
    "776d835da5ffa646.compute.dxil",
    "776d835da5ffa646.compute.srvs",
    "776d835da5ffa646.compute.tsrvs",
    "776d835da5ffa646.compute.tuavs",
    "8bbcbda6008eaa37.compute.cbvs",
    "8bbcbda6008eaa37.compute.dxil",
    "8bbcbda6008eaa37.compute.srvs",
    "8bbcbda6008eaa37.compute.tsrvs",
    "8bbcbda6008eaa37.compute.tuavs",
    "d9fcb8a4425fc59b.pixel.cbvs",
    "d9fcb8a4425fc59b.pixel.dxil",
    "d9fcb8a4425fc59b.pixel.srvs",
    "d9fcb8a4425fc59b.pixel.tsrvs",
    "df11dcd012cd7382.compute.cbvs",
    "df11dcd012cd7382.compute.dxil",
    "df11dcd012cd7382.compute.srvs",
    "df11dcd012cd7382.compute.tsrvs",
    "df11dcd012cd7382.compute.tuavs",
];

fn emit_shipped_shaders() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let shaders_dir = manifest_dir.join("../../shaders/replace");
    println!("cargo:rerun-if-changed=../../crates/larp-gpu/src/retired_shaders.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", shaders_dir.display());

    let mut names: Vec<String> = Vec::new();
    if let Ok(entries) = fs::read_dir(&shaders_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            let shipped = match ext.to_ascii_lowercase().as_str() {
                "hlsl" => path.with_extension("dxil"),
                "views" | "interface" | "cbvs" | "srvs" | "tsrvs" | "tuavs" => path,
                _ => continue,
            };
            if let Some(name) = shipped.file_name().and_then(|n| n.to_str()) {
                names.push(name.to_ascii_lowercase());
            }
        }
    }
    names.extend(TEQUILA_REPLACEMENTS.iter().map(|name| (*name).to_owned()));
    names.sort();
    names.dedup();

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut code = String::from("pub(crate) const SHIPPED_SHADERS: &[&str] = &[\n");
    for name in &names {
        code.push_str(&format!("    {name:?},\n"));
    }
    code.push_str("];\n");
    code.push_str("pub(crate) const RELEASE_SHADERS: &[&str] = &[\n");
    for name in &names {
        if let Some((stem, _)) = name.rsplit_once('.') && !RETIRED.contains(&stem) {
            code.push_str(&format!("    {name:?},\n"));
        }
    }
    code.push_str("];\n");
    fs::write(out_dir.join("shipped_shaders.rs"), code).unwrap();
}

/// Loads every static import from System32 (`LOAD_LIBRARY_SEARCH_SYSTEM32`),
/// never from the launcher's folder, where game mods may have left their own
/// `winmm.dll` or `dxgi.dll`. Windows applies it before `main`, which limits
/// later loads itself (see src/platform/windows/dll_search.rs).
fn limit_imports_to_system32() {
    let target = |key: &str| env::var(key).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "msvc" {
        println!("cargo:rustc-link-arg-bin=larp-launcher=/DEPENDENTLOADFLAG:0x800");
    }
}

/// The only Indica version this source line may produce.
const EXPECTED_INDICA_VERSION: &str = "0.2.0-exp.4";

/// Build-time gate for 0.2.0-exp.4. A prerelease candidate must be named
/// `0.2.0-exp.4` and built with `INDICA_UPDATE_CHANNEL=experimental`; an
/// omitted or wrong channel fails instead of silently compiling the stable
/// `feed-stable` default. Release builds also require a paired build ID.
fn build_gate() {
    let version = env!("CARGO_PKG_VERSION");
    if version != EXPECTED_INDICA_VERSION {
        panic!(
            "Indica launcher version {version} must be {EXPECTED_INDICA_VERSION} for this release line"
        );
    }
    let channel = env::var("INDICA_UPDATE_CHANNEL").unwrap_or_default();
    if channel != "experimental" {
        panic!(
            "INDICA_UPDATE_CHANNEL must be set to `experimental` when building Indica {EXPECTED_INDICA_VERSION} (got {channel:?})"
        );
    }
    if env::var("PROFILE").as_deref() == Ok("release") {
        let id = env::var("VODKA_BUILD_ID").unwrap_or_default();
        let valid = id.len() == 27
            && id.as_bytes()[12] == b'-'
            && id.as_bytes()[..12].iter().all(u8::is_ascii_hexdigit)
            && id.as_bytes()[13..].iter().all(u8::is_ascii_digit);
        if !valid {
            panic!(
                "VODKA_BUILD_ID must be set to the shared <commit12>-<yyyyMMddHHmmss> ID for a release build (got {id:?})"
            );
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.png");
    // Release identity checked by scripts/build-release.ps1 (see apps/larp/build.rs).
    println!("cargo:rerun-if-env-changed=VODKA_BUILD_ID");
    println!("cargo:rerun-if-env-changed=INDICA_UPDATE_CHANNEL");
    println!("cargo:rerun-if-env-changed=PROFILE");
    build_gate();
    let id = env::var("VODKA_BUILD_ID").ok().filter(|v| !v.is_empty());
    println!("cargo:rustc-env=VODKA_BUILD_ID={}", id.as_deref().unwrap_or("dev"));
    println!("cargo:rerun-if-env-changed=VODKA_SOURCE_COMMIT");
    let commit = env::var("VODKA_SOURCE_COMMIT").unwrap_or_else(|_| "dev".into());
    println!("cargo:rustc-env=VODKA_SOURCE_COMMIT={commit}");
    emit_shipped_shaders();
    limit_imports_to_system32();
    tauri_build::build();
}
