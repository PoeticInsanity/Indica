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
