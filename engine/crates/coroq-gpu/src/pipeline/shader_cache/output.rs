// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use super::super::content_cache::CacheKey;
use super::trust::Trust;
use super::{VERSION, body};
use coroq_shader::emit::key::{Covered, Expected, Manifest};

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
}

impl Lookup {
    pub(super) fn source(id: &'static str, key: CacheKey) -> Self {
        Lookup { id, key, source: key, basis: Basis::Source, trust: None, form: None }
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

pub(super) fn output_key(
    id: &str,
    signature: &[u8; 16],
    digest: u64,
    profile: u8,
    marks: u8,
    rules: &[u8; 32],
    container: &[u8],
) -> CacheKey {
    let input = [
        b"kelvaroq out\0".as_slice(),
        &body::FORMAT.to_le_bytes(),
        signature,
        &digest.to_be_bytes(),
        &[profile, marks],
        rules,
        container,
    ]
    .concat();
    CacheKey::for_version(id, VERSION, &input)
}
