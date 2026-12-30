use std::path::Path;

const HOOKS: &[(&str, &str)] = &[
    ("mod amd_roots;", ""),
    (
        "let access = if super::amd::roots() {
            amd_roots::prepare(&mut params, &mut bound, compute.is_some(), mesh.is_some(), g)
        } else {
            D3D12_ROOT_SIGNATURE_FLAG_NONE
        };",
        "",
    ),
    (
        "root_signature(&host.device, &params, &samplers, compute.is_some(), access)",
        "root_signature(&host.device, &params, &samplers, compute.is_some())",
    ),
    ("access: D3D12_ROOT_SIGNATURE_FLAGS,", ""),
    ("let input = input | access;", ""),
];

const EMULATION: &str = "emulated";

fn without_emulation(source: &str) -> String {
    source.split_inclusive('\n').filter(|line| !line.contains(EMULATION)).collect()
}

pub fn host(root: &Path, path: &Path) -> [u8; 32] {
    let roots = root.join("src/pipeline/host/amd_roots.rs");
    println!("cargo:rerun-if-changed={}", roots.display());
    let mut source = without_emulation(&std::fs::read_to_string(path).expect("host pipeline source"));
    let mut full = blake3::Hasher::new();
    without_mesh_fold(root, &mut source);
    full.update(&super::digest_source(&source));
    full.update(&super::digest(&roots));
    let full = *full.finalize().as_bytes();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("build output"));
    std::fs::write(out.join("amd_host.rs"), format!("{full:?}\n"))
        .expect("AMD root layout identity");
    for &(hook, ordinary) in HOOKS {
        if source.matches(hook).count() != 1 {
            return full;
        }
        source = source.replacen(hook, ordinary, 1);
    }
    super::digest_source(&source)
}

const LISTS_HOOK: &str = "pub(in crate::pipeline) mod lists;";

pub fn emulated(path: &Path) -> [u8; 32] {
    let source = std::fs::read_to_string(path).expect("emulation source");
    assert_eq!(source.matches(LISTS_HOOK).count(), 1, "{} no longer holds {LISTS_HOOK:?}", path.display());
    super::digest_source(&source.replacen(LISTS_HOOK, "", 1))
}

const MESH_FOLD_HOOKS: &[&str] = &[
    "pub(super) mod mesh_fold;",
    "Err(e) if mesh_fold::unfolds(shaders, &e) => {
                    host.log_messages();
                    return mesh_fold::unfolded(shaders, |shaders| Self::build(shaders, Some(g), quad, lean));
                }",
];

fn without_mesh_fold(root: &Path, source: &mut String) {
    let own = root.join("src/pipeline/host/mesh_fold.rs");
    println!("cargo:rerun-if-changed={}", own.display());
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("build output"));
    std::fs::write(out.join("mesh_fold_host.rs"), format!("{:?}\n", super::digest(&own)))
        .expect("folded mesh pipelines identity");
    for hook in MESH_FOLD_HOOKS {
        assert_eq!(source.matches(hook).count(), 1, "src/pipeline/host.rs no longer holds {hook:?}");
        *source = source.replacen(hook, "", 1);
    }
}

const REPLACEMENTS: &str = "src/pipeline/shader_replace.rs";

const ONE_MAKER_HOOKS: &[(&str, &str)] = &[
    (
        "pub(crate) use super::amd::REPLACE_EXCLUDED as AMD_EXCLUDED;\n",
        "pub(crate) const AMD_EXCLUDED: [&str; 2] = [\"191ecaed66eea3b1\", \"a1bf269d5b19f025\"];\n",
    ),
    ("            super::intel::REPLACE_EXCLUDE_SWITCH,\n", ""),
    (
        "        crate::host::vendor_profile::INTEL => Some((super::intel::REPLACE_EXCLUDE_SWITCH, &super::intel::REPLACE_EXCLUDED)),\n",
        "",
    ),
    ("gtx_1080, (NVIDIA, 0)] {", "gtx_1080, (NVIDIA, 0), arc] {"),
    ("assert!(kept(None, radeon).is_empty());", "assert_eq!(kept(None, radeon), all[1..2]);"),
    ("assert_eq!(kept(None, arc), all[1..]);", "assert_eq!(kept(None, arc), all);"),
];

pub fn as_on_every_card(rel: &str, content: Vec<u8>) -> Vec<u8> {
    if rel != REPLACEMENTS {
        return content;
    }
    let mut source = String::from_utf8(content).expect("replacement source");
    for &(hook, ordinary) in ONE_MAKER_HOOKS {
        assert_eq!(source.matches(hook).count(), 1, "{rel} no longer holds {hook:?}");
        source = source.replacen(hook, ordinary, 1);
    }
    for maker in ["amd::", "intel::"] {
        assert!(!source.contains(maker), "{rel}: a line for one maker would move the shader key of every card");
    }
    source.into_bytes()
}
