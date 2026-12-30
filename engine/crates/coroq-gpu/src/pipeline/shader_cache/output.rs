// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use super::super::content_cache::CacheKey;
use super::trust::Trust;
use super::{VERSION, body};
use coroq_shader::emit::key::{self, Covered, Expected, Manifest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Basis {
    Source,
    Output { profile: u16, signature: [u8; 16], digest: u64 },
}

#[derive(Clone)]
pub(super) struct Lookup {
    pub id: &'static str,
    pub key: CacheKey,
    pub source: CacheKey,
    pub basis: Basis,
    pub trust: Option<Arc<Trust>>,
    pub form: Option<Covered>,
    pub before: bool,
}

impl Lookup {
    pub(super) fn source(id: &'static str, key: CacheKey) -> Self {
        Lookup { id, key, source: key, basis: Basis::Source, trust: None, form: None, before: false }
    }

    pub(super) fn by_table(
        &mut self,
        container: &[u8],
        profile: u16,
        signature: [u8; 16],
        trust: impl FnOnce([u8; 16]) -> Arc<Trust>,
    ) {
        if let Some(form) = covered(self.id)
            && !key::translation_scoped()
            && let basis @ Basis::Output { signature, digest, .. } =
                basis(key::manifest(), profile, signature, container, form)
        {
            let trust = trust(signature);
            if trust.trusted() {
                self.key = output_key(self.id, digest, container);
                self.basis = basis;
                self.trust = Some(trust);
                self.form = Some(form);
            }
        }
    }

    pub(super) fn allowed(&self) -> bool {
        self.trust.as_ref().is_none_or(|t| t.trusted())
    }
}

pub(super) fn covered(id: &str) -> Option<Covered> {
    match id {
        "shader.dxil" => Some(Covered::Base),
        "shader-quad-mask.dxil" => Some(Covered::Quad),
        _ => None,
    }
}

pub(super) fn basis(table: Option<&Manifest>, profile: u16, signature: [u8; 16], container: &[u8], form: Covered) -> Basis {
    match table.and_then(|m| m.expected(profile, blake3::hash(container).as_bytes(), form)) {
        Some(Expected::Digest(digest)) => Basis::Output { profile, signature, digest },
        _ => Basis::Source,
    }
}

pub(super) fn output_key(id: &str, digest: u64, container: &[u8]) -> CacheKey {
    let input = [b"coroq out\0".as_slice(), &body::FORMAT.to_le_bytes(), &digest.to_be_bytes(), container].concat();
    CacheKey::for_version(id, VERSION, &input)
}
