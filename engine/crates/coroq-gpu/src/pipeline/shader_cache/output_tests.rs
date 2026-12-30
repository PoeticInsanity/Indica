// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::content_cache::{Cache, CacheKey};
use super::super::generation;
use super::output::{self, Basis, Lookup};
use super::trust::Trusts;
use super::{VERSION, body, serve, translation_keyed, use_shader_cache};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
use coroq_shader::HwStage;
use coroq_shader::emit::key::Covered;
use coroq_shader::emit::HostShader;
use coroq_shader::emit::tried::{FEWER_WAITS, FORKS, KEEP, Switches, trying};

fn shader(k: u8) -> HostShader {
    HostShader {
        stage: HwStage::Cs,
        dxil: vec![k; 8],
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        direct_cbvs: Vec::new(),
        promoted_cbvs: Vec::new(),
        promoted_srvs: Vec::new(),
        promoted_table_srvs: Vec::new(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: Vec::new(),
        raw_uav_shift_base: 0,
        packed_shifts: false,
    }
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("coroq-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

const CONTAINER: &[u8] = b"DXBC and a console program";
const SOURCES: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn output_lookup(cache: &Cache, trusts: &Trusts, digest: u64) -> Lookup {
    let signature = [5; 16];
    let source = CacheKey::for_version("shader.dxil", VERSION, b"source key input");
    Lookup {
        id: "shader.dxil",
        key: output::output_key("shader.dxil", digest, CONTAINER),
        source,
        basis: Basis::Output { profile: 0, signature, digest },
        trust: Some(trusts.of(cache.root(), SOURCES, signature)),
        form: Some(Covered::Base),
        before: false,
    }
}

#[test]
fn the_output_key_moves_with_the_digest_and_never_meets_a_source_key() {
    let key = |digest| output::output_key("shader.dxil", digest, CONTAINER);
    assert_eq!(key(7), key(7));
    assert_ne!(key(7), key(8));
    assert_ne!(output::output_key("shader-quad-mask.dxil", 7, CONTAINER), key(7));
    assert_ne!(output::output_key("shader.dxil", 7, b"another program"), key(7));
    let source = CacheKey::for_version("shader.dxil", VERSION, &[[0; 32].as_slice(), &[2, 0], &[1; 32], CONTAINER].concat());
    assert_ne!(source, key(7));
    assert_eq!(output::covered("shader.dxil"), Some(Covered::Base));
    assert_eq!(output::covered("shader-quad-mask.dxil"), Some(Covered::Quad));
    assert_eq!(output::covered("shader-fp16.dxil"), None);
}

#[test]
fn a_translation_that_breaks_the_table_is_kept_under_its_source_key_and_withdraws_it() {
    let dir = folder("table-withdrawn");
    let cache = Cache::open(&dir).expect("a cache folder");
    let trusts = Trusts::default();
    let promised = body::digest_body_bytes(&body::encode(&shader(1)));
    let lookup = output_lookup(&cache, &trusts, promised ^ 1);
    let made = serve(&cache, &lookup, CONTAINER, |_| Ok(shader(1))).expect("translated");
    assert_eq!(made, shader(1));
    assert!(!lookup.allowed());
    assert!(cache.contains(&lookup.source));
    assert!(!cache.contains(&lookup.key));
    let later = Trusts::default();
    assert!(!later.of(cache.root(), SOURCES, [5; 16]).trusted(), "the withdrawal outlives the start");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unchanged_translation_is_served_to_a_release_with_other_sources_and_settings() {
    let dir = folder("table-next-release");
    let cache = Cache::open(&dir).expect("a cache folder");
    let trusts = Trusts::default();
    let digest = body::digest_body_bytes(&body::encode(&shader(3)));
    let lookup = output_lookup(&cache, &trusts, digest);
    assert_eq!(serve(&cache, &lookup, CONTAINER, |_| Ok(shader(3))), Ok(shader(3)));
    let next = [9; 16];
    let lookup = Lookup {
        source: CacheKey::for_version("shader.dxil", VERSION, b"the next release's source key input"),
        basis: Basis::Output { profile: 3, signature: next, digest },
        trust: Some(Trusts::default().of(cache.root(), &SOURCES.replace('0', "f"), next)),
        ..lookup
    };
    assert_eq!(serve(&cache, &lookup, CONTAINER, |_| Err("not translated again".into())), Ok(shader(3)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_output_entry_is_served_only_while_its_body_gives_the_digest() {
    let dir = folder("table-kept");
    let cache = Cache::open(&dir).expect("a cache folder");
    let trusts = Trusts::default();
    let digest = body::digest_body_bytes(&body::encode(&shader(2)));
    let lookup = output_lookup(&cache, &trusts, digest);
    assert_eq!(serve(&cache, &lookup, CONTAINER, |_| Ok(shader(2))), Ok(shader(2)));
    assert!(lookup.allowed());
    assert!(cache.contains(&lookup.key));
    assert_eq!(serve(&cache, &lookup, CONTAINER, |_| Err("not translated again".into())), Ok(shader(2)));
    let forged = output_lookup(&cache, &trusts, digest ^ 1);
    let entry = body::bind(&forged.key, body::encode(&shader(2)));
    cache.put(&forged.key, &entry).expect("written");
    assert_eq!(serve(&cache, &forged, CONTAINER, |_| Err("refused".into())), Err("refused".to_owned()));
    assert!(!forged.trust.as_ref().is_some_and(|t| t.trusted()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_form_that_takes_turns_is_never_read_in_the_place_of_the_program() {
    if !is_the_child() {
        let name = "a_form_that_takes_turns_is_never_read_in_the_place_of_the_program";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let dir = folder("turns");
    use_shader_cache(dir.clone());
    let read = |new: u8| {
        let made = |k| translation_keyed(CONTAINER, "shader.dxil", None, move |_| Ok(shader(k))).expect("made").dxil[0];
        let tried = |switches: Switches, k| trying(switches, || made(k));
        [tried(&[KEEP], new), made(new + 1), tried(&[FORKS], new + 2), tried(&[KEEP, FEWER_WAITS], new + 3)]
    };
    assert_eq!([read(1), read(5)], [[1, 2, 3, 4]; 2]);
    generation::tests::keep(&[]);
    assert_eq!([read(9), read(13)], [[9, 10, 11, 12]; 2], "with the programs of the version before");
    let _ = std::fs::remove_dir_all(&dir);
}
