// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_shader::emit::{key, was};

use super::super::super::generation;
pub use super::super::super::generation::{FILE, Form, Package, SWITCH, revision};
use super::{Digest, NO_CARD};

static SETTLED: OnceLock<&'static Form> = OnceLock::new();

pub fn package() -> Option<&'static Package> {
    generation::package()
}

pub fn settle() -> Result<&'static Form, String> {
    let package = package().ok_or_else(|| format!("{FILE} is not in force ({SWITCH})"))?;
    let signature = key::signature_of(&key::effective_settings());
    let form = package.form(signature).ok_or_else(|| format!("no proof for the form {}", key::hex(&signature)))?;
    if SETTLED.set(form).is_err() || !form.settle(package) {
        return Err("another form was settled before".into());
    }
    Ok(form)
}

pub fn play(direct: bool) -> Result<(), String> {
    let form = SETTLED.get().ok_or("no form is settled")?;
    if !generation::stand_in(form, direct, context().ok_or("no context")?) {
        return Err("what is kept was settled before".into());
    }
    Ok(())
}

pub fn context() -> Option<String> {
    let form = SETTLED.get()?;
    was::before(|| super::super::context_with(NO_CARD, package(), &form.source))
}

pub fn rules(container: &[u8]) -> Digest {
    was::before(|| super::rules(container))
}
