// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod body;
mod canary;
mod identity;
mod measure;
mod output;
mod policy;
mod trust;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::content_cache::{Cache, CacheKey};
use super::translator::{self, Prune, Translator};
use coroq_shader::emit::HostShader;
use coroq_shader::emit::key;
use output::{Basis, Lookup};

pub use identity::sources_digest;
pub use measure::{Form, abi_digest, body_digest, live_quads_fell_back, translate_form};
pub use policy::{TranslationProfile, TranslatorPolicy, host_switches, stand_in_for, stand_in_views};

struct Opened {
    cache: Cache,
    trusts: trust::Trusts,
}

static CACHE: OnceLock<Opened> = OnceLock::new();
static CANARIES: canary::Canaries = canary::Canaries::new();
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);

pub fn use_shader_cache(dir: PathBuf) {
    match Cache::open(dir) {
        Ok(cache) => {
            let _ = CACHE.set(Opened { cache, trusts: trust::Trusts::default() });
        }
        Err(e) => tracing::warn!(error = %e, "shader cache: cannot be opened, every shader is translated afresh"),
    }
}

pub(crate) fn counts() -> (u64, u64) {
    (HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}

pub(crate) fn flush(timeout: std::time::Duration) -> bool {
    CACHE
        .get()
        .and_then(|opened| opened.cache.packfile())
        .is_none_or(|pack| matches!(pack.flush_timeout(timeout), Ok(true)))
}

pub(crate) fn merge_own_shards(tidy: bool) -> Option<anyhow::Result<super::blobs::Merged>> {
    Cache::merge_shards(CACHE.get()?.cache.root(), tidy).transpose()
}

pub(crate) fn tidy() -> Option<anyhow::Result<coroq_pipeline::CompactStats>> {
    CACHE
        .get()
        .and_then(|opened| opened.cache.packfile())
        .filter(|pack| pack.worth_compacting())
        .map(|pack| pack.compact())
}

pub fn finish_canaries() -> Result<usize, String> {
    let count = CANARIES.finish()?;
    if CACHE.get().is_some_and(|opened| opened.trusts.any_withdrawn()) {
        return Err("the translation tables were withdrawn".into());
    }
    Ok(count)
}

pub(super) fn build() -> &'static [u8; 32] {
    &identity::identity().source
}

fn announce(translator: Translator) {
    let limit = translator.loop_limit();
    if limit != translator.default_loop_limit() {
        tracing::info!(
            limit,
            "COROQ_SHADER_LOOP_LIMIT: translated loops stop sooner"
        );
    }
    if translator.mesh_early_outputs() {
        tracing::info!(
            "mesh outputs stored where their values are made (COROQ_MESH_EARLY_OUTPUTS on by default, 0 off)"
        );
    } else {
        tracing::info!("COROQ_MESH_EARLY_OUTPUTS=0: mesh outputs stored at their exports, as in test.37");
    }
    match translator.execz_wave_skip() {
        "off" => tracing::info!(
            "EXECZ regions: the scalar part stays behind the lane's test, as in test.37 \
             (COROQ_EXECZ_WAVE_SKIP off by default, auto or 1 on)"
        ),
        mode => tracing::info!(mode, "COROQ_EXECZ_WAVE_SKIP: EXECZ regions run their scalar part for the wave"),
    }
    crate::submission::descriptor::host::probe_view_limit();
}

fn build_for(translator: Translator) -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(translator.identity());
    let intel = translator.intel_forms();
    if intel != 0 {
        hash.update(b"Intel forms");
        hash.update(&[intel]);
    }
    if translator.without_doubles() {
        hash.update(b"host without double-precision float ops");
    }
    if translator.native_half() {
        hash.update(b"native f16 narrowing");
    }
    if translator.zeros_ordered() {
        hash.update(b"maximum and minimum that order the zeros");
    }
    hash.update(&super::code_digest::SHADER_CACHE);
    hash.update(&translator.loop_limit().to_le_bytes());
    hash.update(&translator.view_heap_limit().to_le_bytes());
    hash.update(&translator.view_title_limit().to_le_bytes());
    for name in translator.switches() {
        hash.update(name.as_bytes());
        hash.update(b"=");
        if let Some(value) = std::env::var_os(name) {
            hash.update(value.as_encoded_bytes());
        }
        hash.update(&[0]);
    }
    hash.update(translator::SWITCH.as_bytes());
    hash.update(b"=");
    hash.update(translator.name().as_bytes());
    hash.update(&[0]);
    hash.update(&translator.shader_opt().to_le_bytes());
    *hash.finalize().as_bytes()
}

pub(crate) fn host_shader(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| translator::chosen().translate(c).map_err(|e| e.to_string());
    translation(container, "shader.dxil", translate)
}

pub(crate) fn host_shader_quad_masked(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| translator::chosen().translate_quad_masked(c).map_err(|e| e.to_string());
    translation(container, "shader-quad-mask.dxil", translate)
}

pub(crate) fn host_shader_fp16(
    container: &[u8],
    quad_masked: bool,
    prune: Option<&Prune>,
    fp16: u8,
) -> Result<HostShader, String> {
    let p = prune.cloned();
    let translate = move |c: &[u8]| {
        let translator = translator::chosen();
        translator
            .with_fp16_exports(fp16, || {
                let made = || {
                    if quad_masked {
                        translator.translate_quad_masked(c)
                    } else {
                        translator.translate(c)
                    }
                };
                match &p {
                    Some(p) => translator.with_pruned_outputs(p, made),
                    None => made(),
                }
            })
            .map_err(|e| e.to_string())
    };
    let id = if quad_masked { "shader-quad-mask-fp16.dxil" } else { "shader-fp16.dxil" };
    let mut more = format!("16-bit float exports {fp16:#04x}").into_bytes();
    if let Some(p) = prune {
        more.extend_from_slice(&p.key());
    }
    translation_keyed(container, id, Some(&more), translate)
}

pub(crate) fn host_shader_pruned(container: &[u8], quad_masked: bool, prune: &Prune) -> Result<HostShader, String> {
    let p = prune.clone();
    let translate = move |c: &[u8]| {
        let translator = translator::chosen();
        translator
            .with_pruned_outputs(&p, || {
                if quad_masked {
                    translator.translate_quad_masked(c)
                } else {
                    translator.translate(c)
                }
            })
            .map_err(|e| e.to_string())
    };
    let id = if quad_masked { "shader-quad-mask-pruned.dxil" } else { "shader-pruned.dxil" };
    translation_keyed(container, id, Some(&prune.key()), translate)
}

pub(crate) fn host_shader_rr_stripped(
    container: &[u8],
    blend: coroq_shader::emit::RrRtBlend,
) -> Result<HostShader, String> {
    let translator = translator::chosen();
    let translate = |c: &[u8]| translator.translate(c).map_err(|e| e.to_string());
    coroq_shader::emit::with_rr_strip(blend, || translation(container, "shader-rr-strip.dxil", translate))
}

pub(crate) fn host_shader_wave_retry(container: &[u8], unpinned: bool) -> Result<HostShader, String> {
    let translator = translator::chosen();
    let translate = |c: &[u8]| translator.translate(c).map_err(|e| e.to_string());
    if unpinned {
        translator.with_wave_unpinned(|| translation(container, "shader-unpinned.dxil", translate))
    } else {
        translator.with_host_wave(32, || translation(container, "shader-host-wave32.dxil", translate))
    }
}

fn translation(
    container: &[u8],
    id: &'static str,
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    translation_keyed(container, id, None, translate)
}

thread_local! {
    static NOTHING_PROMOTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn with_nothing_promoted<R>(f: impl FnOnce() -> R) -> R {
    let was = NOTHING_PROMOTED.replace(true);
    let made = translator::chosen().with_promotions_off(f);
    NOTHING_PROMOTED.set(was);
    made
}

fn lean_id(id: &'static str) -> &'static str {
    static IDS: std::sync::Mutex<Vec<(&str, &str)>> = std::sync::Mutex::new(Vec::new());
    let mut ids = IDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(_, lean)) = ids.iter().find(|(plain, _)| *plain == id) {
        return lean;
    }
    let lean: &'static str = format!("{}-lean.dxil", id.strip_suffix(".dxil").unwrap_or(id)).leak();
    ids.push((id, lean));
    lean
}

fn translation_keyed(
    container: &[u8],
    id: &'static str,
    more: Option<&[u8]>,
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    crate::raytracing::structures::queries();
    let id = if NOTHING_PROMOTED.get() { lean_id(id) } else { id };
    let translator = translator::chosen();
    let fixed: Vec<u8>;
    let more = if translator.fixed_rows_asked() {
        fixed = [more.unwrap_or_default(), b" constant user-data rows"].concat();
        Some(&fixed[..])
    } else {
        more
    };
    let Some(opened) = CACHE.get() else {
        return translate(container);
    };
    let identity = identity::identity();
    let profile = translator.host_profile().key();
    let marks = u8::from(translator.differs_by_diagnostics(container))
        | u8::from(translator.differs_without_queries(container)) << 1;
    let rules = match more {
        Some(more) => {
            let mut h = blake3::Hasher::new();
            h.update(&translator.rules_for(container));
            h.update(more);
            *h.finalize().as_bytes()
        }
        None => translator.rules_for(container),
    };
    let input = key_input(&identity.source, profile, marks, &rules, container);
    let mut lookup = Lookup::source(id, CacheKey::for_version(id, VERSION, &input));
    if let Some(table) = identity.profile
        && more.is_none()
        && marks == 0
        && let Some(form) = output::covered(id)
        && !key::translation_scoped()
        && let basis @ Basis::Output { signature, digest, .. } =
            output::basis(key::manifest(), table, identity.signature, container, form)
    {
        let trust = opened.trusts.of(opened.cache.root(), identity::sources_digest(), signature);
        if trust.trusted() {
            lookup.key = output::output_key(id, digest, container);
            lookup.basis = basis;
            lookup.trust = Some(trust);
            lookup.form = Some(form);
        }
    }
    serve(&opened.cache, &lookup, container, translate)
}

const VERSION: u32 = 5;

#[cfg(test)]
const KEYED: usize = 32 + 1 + 1 + 32;

fn key_input(build: &[u8; 32], profile: u8, marks: u8, rules: &[u8; 32], container: &[u8]) -> Vec<u8> {
    [&build[..], &[profile], &[marks], &rules[..], container].concat()
}

#[cfg(test)]
fn cached(
    cache: &Cache,
    id: &'static str,
    build: &[u8; 32],
    profile: u8,
    marks: u8,
    rules: &[u8; 32],
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    let input = key_input(build, profile, marks, rules, container);
    debug_assert_eq!(input.len(), KEYED + container.len());
    serve(cache, &Lookup::source(id, CacheKey::for_version(id, VERSION, &input)), container, translate)
}

fn serve(
    cache: &Cache,
    lookup: &Lookup,
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String>,
) -> Result<HostShader, String> {
    if let Some(shader) = hit(cache, lookup, container, true) {
        return Ok(shader);
    }
    cache.single_flight(&lookup.key, || {
        if let Some(shader) = hit(cache, lookup, container, false) {
            return Ok(shader);
        }
        make(cache, lookup, container, translate)
    })
}

fn hit(cache: &Cache, lookup: &Lookup, container: &[u8], first: bool) -> Option<HostShader> {
    let shader = read_shader(cache, lookup, first)?;
    let _guard = lookup.trust.as_ref().map(|t| t.publication());
    if !lookup.allowed() {
        return None;
    }
    if let (Some(_), Some(form)) = (&lookup.trust, lookup.form) {
        CANARIES.enqueue(container, form, lookup, cache);
    }
    HITS.fetch_add(1, Ordering::Relaxed);
    tracing::trace!(key = %lookup.key.to_hex(), "shader cache: from the cache");
    Some(shader)
}

fn make(
    cache: &Cache,
    lookup: &Lookup,
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String>,
) -> Result<HostShader, String> {
    let shader = translate(container).inspect_err(|_| {
        if let Some(trust) = &lookup.trust {
            trust.reject(container, lookup.id, lookup.basis, None);
        }
    })?;
    MISSES.fetch_add(1, Ordering::Relaxed);
    let made = {
        let _zone = coroq_telemetry::zone!("shader cache: encode");
        body::encode(&shader)
    };
    if let (Basis::Output { digest, .. }, Some(trust)) = (lookup.basis, &lookup.trust) {
        let actual = body::digest_body_bytes(&made);
        if actual != digest {
            trust.reject(container, lookup.id, lookup.basis, Some(actual));
        }
    }
    let key = {
        let _guard = lookup.trust.as_ref().map(|t| t.publication());
        if lookup.allowed() { lookup.key } else { lookup.source }
    };
    match cache.put(&key, &body::bind(&key, made)) {
        Ok(()) => tracing::trace!(key = %key.to_hex(), "shader cache: translated and cached"),
        Err(error) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if SAID.swap(true, Ordering::Relaxed) {
                tracing::debug!(error = %format!("{error:#}"), key = %key.to_hex(), "shader cache: translation not kept");
            } else {
                tracing::warn!(
                    error = %format!("{error:#}"),
                    key = %key.to_hex(),
                    "shader cache: translation not kept (the next ones are said at the debug level)"
                );
            }
        }
    }
    Ok(shader)
}

fn read_shader(cache: &Cache, lookup: &Lookup, first: bool) -> Option<HostShader> {
    let _zone = coroq_telemetry::zone!("shader cache: read");
    let bytes = if first { cache.get(&lookup.key) } else { cache.get_bytes(&lookup.key) }?;
    let shader = body::decode(&lookup.key, &bytes).filter(|_| match lookup.basis {
        Basis::Output { digest, .. } => body::digest_body_bytes(&bytes[..bytes.len() - blake3::OUT_LEN]) == digest,
        Basis::Source => true,
    });
    if shader.is_none() && first {
        tracing::debug!(
            key = %lookup.key.to_hex(),
            "shader cache: entry unreadable or bound to another key, translated again"
        );
        cache.remove(&lookup.key);
    }
    shader.filter(|_| lookup.allowed())
}

#[cfg(test)]
mod output_tests;

#[cfg(test)]
mod tests {
    use super::{KEYED, key_input};
    use coroq_shader::emit::{HostProfile, Vendor};

    #[test]
    fn the_key_tells_every_host_profile_apart() {
        let (build, rules, container) = ([7; 32], [9; 32], b"DXBC and the rest".as_slice());
        let mut keys = std::collections::HashSet::new();
        for vendor in Vendor::ALL {
            for wave32 in [false, true] {
                let profile = HostProfile { vendor, wave32 }.key();
                let key = key_input(&build, profile, 0, &rules, container);
                assert_eq!(key.len(), KEYED + container.len());
                assert_eq!(&key[KEYED..], container);
                assert_eq!(key, key_input(&build, profile, 0, &rules, container), "{vendor:?}, waves of 32 {wave32}");
                assert!(keys.insert(key), "{vendor:?}, waves of 32 {wave32}: a key another profile has");
            }
        }
        assert_eq!(keys.len(), 8);
    }

    fn made_by(k: u8) -> coroq_shader::emit::HostShader {
        coroq_shader::emit::HostShader {
            stage: coroq_shader::HwStage::Cs,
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

    #[test]
    fn the_two_translators_never_share_an_entry() {
        use crate::pipeline::content_cache::Cache;
        use crate::pipeline::translator::Translator;
        use std::sync::atomic::{AtomicU32, Ordering};
        let keys = [Translator::Current, Translator::Next].map(super::build_for);
        assert_ne!(keys[0], keys[1]);
        let dir = std::env::temp_dir().join(format!("coroq-two-translators-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = Cache::open(&dir).expect("a cache folder");
        let container = b"DXBC and a console program".as_slice();
        let made = [AtomicU32::new(0), AtomicU32::new(0)];
        let read = |k: u8| {
            let translate = |_: &[u8]| {
                made[usize::from(k)].fetch_add(1, Ordering::Relaxed);
                Ok(made_by(k))
            };
            super::cached(&cache, "shader.dxil", &keys[usize::from(k)], 0, 0, &[0; 32], container, translate)
                .expect("translated or read back")
        };
        for _ in 0..3 {
            assert_eq!(read(0), made_by(0));
            assert_eq!(read(1), made_by(1));
        }
        assert_eq!([0, 1].map(|k: usize| made[k].load(Ordering::Relaxed)), [1, 1]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
