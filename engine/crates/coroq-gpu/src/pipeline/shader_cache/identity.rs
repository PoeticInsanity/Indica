// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::super::generation::{self, Kept};
use super::super::translator::{self, Translator};
use super::policy;
use coroq_shader::emit::key;

const SWITCH: &str = "COROQ_TRANSLATION_TABLES";

pub(super) struct Identity {
    pub source: [u8; 32],
    pub signature: [u8; 16],
    pub profile: Option<u16>,
}

pub fn sources_digest() -> &'static str {
    static HEX: OnceLock<String> = OnceLock::new();
    HEX.get_or_init(|| {
        let shader = key::unhex::<32>(key::SOURCES_DIGEST).expect("the build script writes 64 hex digits");
        let mut hash = blake3::Hasher::new();
        hash.update(b"coroq translation sources\0");
        hash.update(&shader);
        hash.update(&super::super::code_digest::TRANSLATION_PATH);
        hash.finalize().to_hex().to_string()
    })
}

fn tables_asked() -> bool {
    std::env::var(SWITCH).map_or(true, |v| v.trim() != "0")
}

fn build_supported(translator: Translator) -> bool {
    key::release_build()
        && !cfg!(feature = "diagnostics")
        && translator == Translator::Current
        && !translator.counts_sites()
}

fn card_supported() -> bool {
    crate::host::made_adapter()
        .is_some_and(|(vendor, device, name)| policy::translation_supported(vendor, device, &name))
}

pub(super) fn profile_before(kept: &'static Kept) -> Option<u16> {
    static PROFILE: OnceLock<Option<u16>> = OnceLock::new();
    *PROFILE.get_or_init(|| {
        let table = key::manifest().filter(|table| table.sources == kept.package.tables)?;
        let profile = table.profiles.iter().position(|profile| profile.signature == kept.form.was)?;
        let usable = tables_asked() && build_supported(translator::chosen()) && card_supported();
        tracing::info!(
            profile = key::PROFILES.get(profile).copied().unwrap_or("none"),
            usable,
            "shader cache: the tables of the version kept name its translations"
        );
        usable.then(|| u16::try_from(profile).ok()).flatten()
    })
}

pub(super) fn identity() -> &'static Identity {
    static IDENTITY: OnceLock<Identity> = OnceLock::new();
    IDENTITY.get_or_init(|| {
        generation::kept();
        let translator = translator::chosen();
        super::announce(translator);
        let settings = key::effective_settings();
        let source = super::build_with(settings.promote_bindings);
        let signature = key::signature_of(&settings);
        let card = crate::host::made_adapter();
        let supported = card_supported();
        let host_custom = policy::host_custom();
        let table = key::manifest();
        let profile = table.and_then(|t| t.profile_for(sources_digest(), &signature, &settings.text()));
        let reason = if !tables_asked() {
            "switched off"
        } else if !build_supported(translator) || !supported {
            "host or build"
        } else if settings.diagnostics || settings.custom() || host_custom {
            "custom settings"
        } else if !matches!(settings.max_wave, 32 | 64) || settings.view_heap == 0 || settings.view_title == 0 {
            "host not ready"
        } else if table.is_none() {
            "missing or invalid tables"
        } else if profile.is_none() {
            "source or settings mismatch"
        } else {
            "verified table"
        };
        let profile = profile.filter(|_| reason == "verified table");
        let adapter = card.map_or_else(|| "none".to_owned(), |(vendor, device, name)| format!("{vendor:04x}:{device:04x} {name}"));
        tracing::info!(
            adapter,
            profile = profile.and_then(|p| key::PROFILES.get(usize::from(p)).copied()).unwrap_or("none"),
            signature = %key::hex(&signature),
            sources = &sources_digest()[..16],
            reason,
            "shader cache: translation identity (plain and quad-masked entries are kept by the release tables' \
             output digests when the sources, the settings and the card match them, else by the translator's \
             source key; {SWITCH}=0 keeps source keys)"
        );
        let [gates, wave_skip, loops, pixel] = coroq_shader::emit::lighting_gates();
        tracing::info!(
            gates,
            wave_skip,
            loops,
            pixel,
            "translator: costly private lighting, shadow and material work that only feeds selects runs behind a branch, \
             a uniform one on NVIDIA and a wave vote in compute programs (COROQ_LIGHTING_GATES=0 turns it off, \
             COROQ_WAVE_FAST_SKIP=0 drops the wave vote, COROQ_LOOP_LIGHTING_GATES=0 leaves loop bodies alone, \
             COROQ_PIXEL_WAVE_SKIP=1 lets pixel programs take uniform gates)"
        );
        Identity { source, signature, profile }
    })
}
