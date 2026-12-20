// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::translator;
use super::body;
use coroq_shader::ShaderError;
use coroq_shader::emit::HostShader;
use coroq_shader::emit::key::Covered;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    Base,
    Quad,
    BaseLean,
    QuadLean,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Quad => "quad",
            Self::BaseLean => "base-lean",
            Self::QuadLean => "quad-lean",
        }
    }

    pub fn of(covered: Covered) -> Self {
        match covered {
            Covered::Base => Self::Base,
            Covered::Quad => Self::Quad,
        }
    }
}

pub fn translate_form(container: &[u8], form: Form) -> Result<HostShader, ShaderError> {
    let translator = translator::chosen();
    let made = || match form {
        Form::Quad | Form::QuadLean => translator.translate_quad_masked(container),
        Form::Base | Form::BaseLean => translator.translate(container),
    };
    match form {
        Form::BaseLean | Form::QuadLean => coroq_shader::emit::with_promotions_off(made),
        Form::Base | Form::Quad => made(),
    }
}

pub fn body_digest(shader: &HostShader) -> u64 {
    body::digest_body_bytes(&body::encode(shader))
}

pub fn abi_digest(shader: &HostShader) -> [u8; 32] {
    let mut abi = shader.clone();
    abi.dxil.clear();
    let mut hash = blake3::Hasher::new();
    hash.update(b"kelvaroq translation abi\0");
    hash.update(&body::encode(&abi));
    *hash.finalize().as_bytes()
}

pub fn live_quads_fell_back() -> bool {
    translator::chosen().live_quads_fell_back().is_some()
}
